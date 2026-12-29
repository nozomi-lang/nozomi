//! The lossless syntax tree.
//!
//! Every byte of the source belongs to exactly one node: tokens are leaves,
//! trivia (whitespace and comments) is a leaf too, and every structural node
//! covers the span of its children. `Tree::to_text` therefore reconstructs
//! the source byte for byte, so the formatter can work on broken code without
//! the tree losing anything.
//!
//! The tree is data-oriented: nodes live in a flat `Vec`, children live in a
//! second flat `Vec`, and a node points at its children by index range.
//! Nothing is linked, and no allocation happens per node beyond the two
//! vectors, which grow together.

use crate::lexer::{Lexed, TriviaKind};

/// What a node is.
///
/// Kinds cover the whole grammar, as the programs in `tests/fixtures/` use it.
/// Leaves are `Token` and `Trivia`; everything else wraps children.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeKind {
    /// A leaf: a token, whose text is `source[range]`.
    Token,
    /// A leaf: a whitespace or comment span.
    Trivia(TriviaKind),

    // ---- files and items ----
    /// A whole source file.
    File,
    /// `#[attr(args)]`.
    Attribute,
    /// `use path`.
    UseItem,
    /// `extern "sqlite3" as Sqlite`, and the lines under it.
    ExternItem,
    /// `struct Name [generics]`.
    StructItem,
    /// `enum Name`.
    EnumItem,
    /// `| Variant …`.
    EnumVariant,
    /// `trait Name`.
    TraitItem,
    /// `impl Name` or `impl Trait for Name`.
    ImplItem,
    /// `const NAME: Type = expr`.
    ConstItem,
    /// `type Name = …` or `distinct`.
    TypeAlias,
    /// A `val` line in an interface.
    ValLine,
    /// A field line inside a struct.
    Field,

    // ---- definitions ----
    /// `let [rec] [async] binding {and binding}`.
    Def,
    /// One binding: name, params, type, body.
    Binding,
    /// `[rec]` / `[async]` / `package` / `default` modifiers.
    Modifiers,
    /// `name [generics]`.
    DefName,
    /// A generic list `<…>`.
    Generics,
    /// One parameter: receiver, pattern, labelled or default.
    Param,
    /// `self`, `&self`, `&mut self`.
    Receiver,
    /// `~name[: type] [= const]`.
    LabeledParam,
    /// `(pattern: type)`.
    TypedParam,
    /// The `: type` annotation of a binding.
    TypeAnnot,
    /// The `= body` of a binding.
    DefBody,

    // ---- statements ----
    /// `let [mut] pattern [: type] = body [in in_body]`.
    LetStmt,
    /// `place assign_op expr`.
    AssignStmt,
    /// `for [move] pattern in expr` + body.
    ForStmt,
    /// `while expr` + body.
    WhileStmt,
    /// `if expr then … [else …]`.
    IfStmt,
    /// `match expr with` arms.
    MatchExpr,
    /// `select` arms.
    SelectStmt,
    /// `return`, `break`, `continue`, optionally guarded by `if`.
    Jump,
    /// The `if` guard after a jump.
    Guard,
    /// The body of `let … in`.
    InBody,
    /// A block: the indented statements under a header.
    Block,

    // ---- expressions ----
    /// A juxtaposed call: callee, arguments, trailing `.await`.
    Call,
    /// One argument, labelled with `~name:` or not.
    Arg,
    /// `~name: value`.
    LabelledArg,
    /// `.member` or `.method(args)`.
    Member,
    /// `[expr]`.
    Index,
    /// `.Variant`.
    Variant,
    /// `a::b::c`.
    Path,
    /// A binary operation, including `|>`.
    BinOp,
    /// Prefix `-`, `!` or `*`.
    Prefix,
    /// `( expr )`.
    Parens,
    /// `(a, b)`.
    Tuple,
    /// `[a, b]`.
    Array,
    /// `Name { … }`.
    StructLit,
    /// `Name { ..base, field }`.
    RecordUpdate,
    /// `[move] fun params -> body`, or `function` with arms.
    Closure,
    /// One closure or match arm.
    Arm,
    /// `(+)` and friends.
    OperatorRef,
    /// `unsafe body`.
    Unsafe,
    /// `await expr` or a `.await` suffix.
    Await,
    /// `try call` and its `else` label.
    Try,

    // ---- types ----
    /// A type expression: name, generics, `&`, `->`, `?`, `[…]`.
    Type,
    /// `&T` / `&mut T`.
    TypeRef,
    /// `*mut T` / `*const T`: a raw pointer.
    TypePtr,
    /// `{ log }`: the field view of a receiver.
    FieldView,
    /// `[T]` / `[T; n]`.
    TypeArray,
    /// `(A, B)` / `()`.
    TypeTuple,
    /// `A -> B`: the arrow chains a function type to the right.
    TypeArrow,
    /// `T?`: an optional type.
    TypeOptional,

    // ---- patterns ----
    /// A pattern, with its tokens and nested patterns.
    Pattern,
    /// `(a, b)` / `(a, b) as name`.
    TuplePattern,
    /// `A | B`.
    OrPattern,
    /// `{ a, b, .. }`.
    RecordPattern,
    /// `(a, b) as name` — binding the whole tuple.
    AsPattern,
    /// A parenthesised parameter group: `(a, b)`, `(mut order)`, `()`.
    Params,

    /// A recovered fragment: the parser could not place these tokens, but kept
    /// them so the text still reconstructs.
    Error,
}

/// One node of the tree.
#[derive(Debug, Clone)]
pub struct Node {
    pub kind: NodeKind,
    /// Byte range the node covers: its children, or the tokens it recovered.
    pub range: std::ops::Range<usize>,
    /// Index range of this node's children in `Tree::children`.
    pub children: std::ops::Range<u32>,
}

/// The tree: nodes, children, and the source they were built from.
#[derive(Debug)]
pub struct Tree {
    pub source: String,
    pub nodes: Vec<Node>,
    pub children: Vec<u32>,
    pub root: u32,
}

impl Tree {
    /// The node `id` points at.
    pub fn node(&self, id: u32) -> &Node {
        &self.nodes[id as usize]
    }

    /// The children of the node `id` points at.
    pub fn child_ids(&self, id: u32) -> &[u32] {
        let range = self.node(id).children.clone();
        &self.children[range.start as usize..range.end as usize]
    }

    /// Reconstruct the source byte for byte.
    pub fn to_text(&self) -> String {
        let mut out = String::with_capacity(self.source.len());
        // Explicit stack of (node, next-child-to-visit): a deeply nested
        // expression must not blow the call stack.
        let mut stack: Vec<(u32, usize)> = vec![(self.root, 0)];

        while let Some((id, index)) = stack.pop() {
            let children = self.node(id).children.clone();

            if children.is_empty() {
                // A leaf: a token or a trivia span.
                let range = self.node(id).range.clone();
                out.push_str(&self.source[range]);
                continue;
            }

            let total = (children.end - children.start) as usize;

            if index + 1 < total {
                stack.push((id, index + 1));
            }

            let child = self.children[(children.start + index as u32) as usize];
            stack.push((child, 0));
        }

        out
    }
}

/// A parse error. Errors never stop the parse.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    pub range: std::ops::Range<usize>,
    pub message: String,
    pub help: Option<String>,
    /// Changes to the text that make it right.
    pub edits: Vec<(std::ops::Range<usize>, String)>,
}

impl ParseError {
    pub fn new(range: std::ops::Range<usize>, message: impl Into<String>) -> ParseError {
        ParseError { range, message: message.into(), help: None, edits: Vec::new() }
    }
}

/// A finished parse: the tree and every error found along the way.
#[derive(Debug)]
pub struct Parse {
    pub tree: Tree,
    pub errors: Vec<ParseError>,
}

/// Builds a tree while the parser walks the layout events.
///
/// The parser opens and closes nodes and pushes tokens; the builder attaches
/// the trivia that lies before each token, so nothing is ever dropped.
pub struct Builder<'a> {
    source: &'a str,
    lexed: &'a Lexed,
    nodes: Vec<Node>,
    /// Closed child lists, flat: every node's `children` indexes into it.
    children: Vec<u32>,
    /// Children of the frames still open, innermost last.
    buffer: Vec<u32>,
    errors: Vec<ParseError>,
    /// Open nodes, innermost last.
    stack: Vec<Frame>,
    /// Next unconsumed trivia span.
    trivia: usize,
    /// Offset just past the last leaf attached to the tree.
    cursor: usize,
    /// The outermost node, which always spans the whole source.
    root: u32,
}

/// One open node.
struct Frame {
    kind: NodeKind,
    /// Where this node's children start in `Builder::buffer`.
    mark: u32,
    /// Offset where the node was opened, for an empty node.
    start: usize,
    /// The outermost frame, which becomes the tree's root when it closes.
    root: bool,
}

impl<'a> Builder<'a> {
    pub fn new(source: &'a str, lexed: &'a Lexed) -> Builder<'a> {
        // Pre-reserve the flat vectors. The leaves (tokens + trivia)
        // are known after lexing; every token typically gains at least one
        // wrapper node (a `Path` around it, its statement node, …), so the
        // token count is a fair estimate for the internal nodes. Without this
        // the vectors grow by doubling, which copies about twice the final
        // size in memcpys — the largest single cost of a 1M-line parse. A
        // slight over-reservation is cheaper than one doubling.
        let leaves = lexed.tokens.len() + lexed.trivia.len();
        let estimate = leaves + lexed.tokens.len();
        Builder {
            source,
            lexed,
            nodes: Vec::with_capacity(estimate),
            children: Vec::with_capacity(estimate),
            buffer: Vec::new(),
            errors: Vec::new(),
            stack: Vec::new(),
            trivia: 0,
            cursor: 0,
            root: 0,
        }
    }

    /// Open a node of `kind`. The node itself is only written when it
    /// closes (one write per node instead of a placeholder at open
    /// and a rewrite at close), so `open` returns nothing.
    pub fn open(&mut self, kind: NodeKind) {
        let root = self.stack.is_empty();
        self.stack.push(Frame { kind, mark: self.buffer.len() as u32, start: self.cursor, root });
    }

    /// Close the innermost open node, writing it and returning its id.
    ///
    /// The node takes over the buffer entries collected since it was opened,
    /// and the parent's buffer keeps only the node itself. That is what makes
    /// a nested child invisible to the parent, and the tree lossless.
    pub fn close(&mut self) -> u32 {
        let frame = self.stack.pop().expect("close without an open node");
        let base = self.children.len() as u32;
        // No temporary Vec: copy the frame's buffer entries straight into
        // `children` and truncate the buffer back to the frame's mark.
        self.children.extend_from_slice(&self.buffer[frame.mark as usize..]);
        self.buffer.truncate(frame.mark as usize);
        let children = base..self.children.len() as u32;

        let range = if children.is_empty() {
            frame.start..frame.start
        } else {
            let first = self.children[children.start as usize] as usize;
            let last = *self.children.last().unwrap() as usize;
            self.nodes[first].range.start..self.nodes[last].range.end
        };

        let id = self.nodes.len() as u32;
        self.nodes.push(Node { kind: frame.kind, range, children });

        if frame.root {
            self.root = id;
        }

        self.buffer.push(id);
        id
    }

    /// Attach token `index` as a leaf under the innermost open node.
    pub fn token(&mut self, index: u32) {
        let range = self.lexed.tokens[index as usize].range.clone();
        self.flush_trivia(range.start);
        self.push_leaf(NodeKind::Token, range.clone());
        self.cursor = range.end;
    }

    /// Record an error at `range`.
    pub fn error(&mut self, range: std::ops::Range<usize>, message: impl Into<String>) {
        self.errors.push(ParseError::new(range, message));
    }

    /// Close the tree, attaching whatever trivia is left, and hand it back.
    pub fn finish(&mut self) -> Parse {
        self.flush_trivia(self.source.len() + 1);

        while self.stack.len() > 1 {
            self.close();
        }

        if !self.stack.is_empty() {
            self.close();
        } else if !self.buffer.is_empty() {
            // Trivia found after the root was closed still belongs to it.
            // Every frame is closed by now, so the first buffer entry is the
            // root's own id (pushed by `close`) and the rest is trivia flushed
            // after that. Append the trivia to the root's existing children:
            // they are the last entries in `self.children`, so the range stays
            // contiguous.
            let mut taken = std::mem::take(&mut self.buffer);
            let trivia = taken.split_off(1);
            let range = self.nodes[self.root as usize].children.clone();
            self.children.extend_from_slice(&trivia);
            self.nodes[self.root as usize].children = range.start..self.children.len() as u32;
        }

        let root = self.root;
        let children = self.nodes[root as usize].children.clone();

        let range = if children.is_empty() {
            0..self.source.len()
        } else {
            let first = self.children[children.start as usize] as usize;
            let last = *self.children.last().unwrap() as usize;
            self.nodes[first].range.start..self.nodes[last].range.end
        };

        self.nodes[root as usize].range = range;
        Parse {
            tree: Tree {
                source: self.source.to_string(),
                nodes: std::mem::take(&mut self.nodes),
                children: std::mem::take(&mut self.children),
                root,
            },
            errors: std::mem::take(&mut self.errors),
        }
    }

    /// Attach every trivia span that lies before `before`.
    fn flush_trivia(&mut self, before: usize) {
        while self.trivia < self.lexed.trivia.len() {
            let span = self.lexed.trivia[self.trivia].range.clone();

            if span.start >= before {
                break;
            }

            self.trivia += 1;
            self.push_leaf(NodeKind::Trivia(self.lexed.trivia[self.trivia - 1].kind), span.clone());
            self.cursor = self.cursor.max(span.end);
        }
    }

    fn push_leaf(&mut self, kind: NodeKind, range: std::ops::Range<usize>) {
        let id = self.nodes.len() as u32;
        self.nodes.push(Node { kind, range, children: 0..0 });
        // The leaf hangs off the innermost open node. The parser opens the
        // file node before anything else, so there is always a frame.
        self.buffer.push(id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::lex;

    /// Leaves tile the source exactly.
    fn leaves_tile(source: &str) -> bool {
        let lexed = lex(source);
        let mut builder = Builder::new(source, &lexed);
        builder.open(NodeKind::File);

        for index in 0..lexed.tokens.len() as u32 {
            builder.token(index);
        }

        builder.close();
        let parse = builder.finish();
        parse.tree.to_text() == source && parse.errors.is_empty()
    }

    #[test]
    fn leaves_reconstruct_the_source() {
        for source in ["", "// only a comment\n", "let x = 1", "f x.len()\n\n  // trailing\n", "\"a\n  b\""] {
            assert!(leaves_tile(source), "not lossless: {source:?}");
        }
    }

    #[test]
    fn nested_nodes_cover_their_children() {
        let source = "f a";
        let lexed = lex(source);
        let mut builder = Builder::new(source, &lexed);
        builder.open(NodeKind::File);
        builder.open(NodeKind::Call);
        builder.token(0);
        builder.token(1);
        builder.close();
        builder.close();
        let parse = builder.finish();
        // Nodes are written at close, innermost first: the File root is the
        // last node pushed.
        let root = parse.tree.root;
        assert_eq!(parse.tree.node(root).children.len(), 1);
        assert_eq!(parse.tree.to_text(), source);
        let call = parse.tree.child_ids(root)[0];
        assert_eq!(parse.tree.node(call).range, 0..3, "call range");
    }

    #[test]
    fn empty_node_is_lossless() {
        let source = "// c\n";
        let lexed = lex(source);
        let mut builder = Builder::new(source, &lexed);
        builder.open(NodeKind::File);
        builder.open(NodeKind::Error);
        builder.close();
        builder.close();
        let parse = builder.finish();
        assert_eq!(parse.tree.to_text(), source);
    }
}
