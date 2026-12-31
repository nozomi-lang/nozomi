//! The layout pass: physical lines become a token stream with
//! NEWLINE, INDENT and DEDENT events.
//!
//! The rules:
//!
//! * A line that ends with `=`, `->`, `then`, `else`, `with` or `in` opens a
//!   block when the next line is deeper.
//! * A `for`, `while`, `par for`, `impl`, `trait`, `struct` or `enum` line
//!   opens a block when the next line is deeper — unless it ends with a
//!   binary operator or a bracket is still open, in which case it continues
//!   (a loop header is one logical line). `select` is an ident, not a
//!   keyword, but counts as such a header (its arms indent below it).
//! * A line ending with `function` opens a block: its `| …` arms sit one
//!   per line, indented.
//! * Any other deeper line continues the line above, so a long juxtaposed
//!   call can be broken across lines.
//! * A line at the same indentation starts a new statement — except a line
//!   starting with `.method`, which continues the chain above.
//! * After the DEDENTs that close blocks, another NEWLINE means a new
//!   statement; without one, the statement the blocks were in goes on.
//! * Inside brackets, newlines never end a line.

use crate::lexer::{Keyword, Lexed, Punct, Token, TokenKind};

/// `else if` in other languages.
pub(crate) const ELIF: [&str; 3] = ["elif", "elsif", "elseif"];

/// What a layout event is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventKind {
    /// A real token; `Event::token` indexes into `Lexed::tokens`.
    Token,
    /// End of a logical line.
    Newline,
    /// A block opens at `Event::column`.
    Indent,
    /// A block closes at `Event::column`.
    Dedent,
}

/// One layout event.
#[derive(Debug, Clone, Copy)]
pub struct Event {
    pub kind: EventKind,
    /// Token index for `EventKind::Token`; `NO_TOKEN` otherwise.
    pub token: u32,
    /// The indentation column, for Newline, Indent and Dedent.
    pub column: u32,
}

/// No token index.
pub const NO_TOKEN: u32 = u32::MAX;

/// A layout error: indentation that matches no open block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayoutError {
    /// Byte range of the first token of the offending line.
    pub range: std::ops::Range<usize>,
    pub message: String,
    pub help: &'static str,
}

/// The layouted token stream.
#[derive(Debug)]
pub struct Layouted {
    pub events: Vec<Event>,
    pub errors: Vec<LayoutError>,
}

/// Layout `lexed`.
pub fn layout(lexed: &Lexed) -> Layouted {
    Layout::new(lexed).run()
}

/// A run of tokens on one physical line.
#[derive(Debug, Clone, Copy)]
struct Line {
    /// Index of the first token in `Lexed::tokens`.
    first: u32,
    /// One past the index of the last token.
    end: u32,
    /// Indentation column of the first token.
    indent: u32,
}

struct Layout<'a> {
    lexed: &'a Lexed,
    events: Vec<Event>,
    errors: Vec<LayoutError>,
    /// Open blocks: their column, and how many brackets were open where
    /// they started. The first entry is the file.
    blocks: Vec<(u32, u32)>,
    /// Open brackets.
    depth: u32,
    /// The first token of the logical line.
    head: u32,
    /// The `if` or `match` of the logical line that has no `then` or `with`
    /// yet.
    open_word: Option<Keyword>,
}

impl<'a> Layout<'a> {
    fn new(lexed: &'a Lexed) -> Layout<'a> {
        Layout {
            lexed,
            events: Vec::new(),
            errors: Vec::new(),
            blocks: vec![(0, 0)],
            depth: 0,
            head: 0,
            open_word: None,
        }
    }

    fn run(mut self) -> Layouted {
        let lines = self.group_lines();

        for (index, line) in lines.iter().enumerate() {
            if index == 0 {
                self.head = line.first;
                self.open_first(line);
            } else {
                self.boundary(&lines[index - 1], line);
            }

            self.emit_tokens(line);
        }

        // Close every open block at end of file. The DEDENTs are the last
        // events; a file that ends inside a block gets no trailing NEWLINE.
        let had_blocks = self.blocks.len() > 1;

        while self.blocks.len() > 1 {
            let (column, _) = self.blocks.pop().unwrap();
            self.push_event(EventKind::Dedent, NO_TOKEN, column);
        }

        if !had_blocks && self.events.last().is_some_and(|e| e.kind != EventKind::Newline) {
            let column = lines.last().map(|l| l.indent).unwrap_or(0);
            self.push_event(EventKind::Newline, NO_TOKEN, column);
        }

        Layouted { events: self.events, errors: self.errors }
    }

    /// Group tokens into physical lines. Comment-only lines have no tokens
    /// and drop out; a multi-line token keeps the lines it spans together.
    fn group_lines(&self) -> Vec<Line> {
        let mut lines: Vec<Line> = Vec::new();
        let mut last_line = 0;

        for (index, token) in self.lexed.tokens.iter().enumerate() {
            let index = index as u32;

            match lines.last_mut() {
                Some(line) if token.line == last_line => line.end = index + 1,
                _ => lines.push(Line { first: index, end: index + 1, indent: self.lexed.line_indent(token) }),
            }

            last_line = self.lexed.last_line(token);
        }

        lines
    }

    fn open_first(&mut self, line: &Line) {
        if line.indent > 0 {
            self.blocks.push((line.indent, 0));
            self.push_event(EventKind::Indent, NO_TOKEN, line.indent);
        }
    }

    /// Decide what happens between two consecutive lines.
    fn boundary(&mut self, prev: &Line, line: &Line) {
        let prev_tokens = &self.lexed.tokens[prev.first as usize..prev.end as usize];
        let head = &self.lexed.tokens[self.head as usize];
        let (top, _) = *self.blocks.last().unwrap();
        let deeper = line.indent > top;
        let opens = deeper
            && (self.opens_block(head, prev_tokens)
                || self.lacks_word(prev_tokens, line)
                || self.is_loop(prev_tokens)
                || self.is_def(prev_tokens));

        if opens {
            self.push_event(EventKind::Newline, NO_TOKEN, prev.indent);
            self.blocks.push((line.indent, self.depth));
            self.push_event(EventKind::Indent, NO_TOKEN, line.indent);
            self.start_line(line);
            return;
        }

        if deeper {
            return; // the line above continues
        }

        let blocks = self.blocks.len();
        self.close_blocks(prev, |column, depth, open| line.indent < column && depth >= open);
        let closed = self.blocks.len() < blocks;
        let (top, top_depth) = *self.blocks.last().unwrap();
        let closing = matches!(
            self.lexed.tokens[line.first as usize].kind,
            TokenKind::Punct(Punct::RParen | Punct::RBracket | Punct::RBrace)
        );

        if self.depth > top_depth || closing || self.starts_chain(line) {
            return; // inside a bracket, or a chain that goes on
        }

        if line.indent > top {
            // Between two blocks: only a line that can't start a statement
            // goes on with the line that opened the inner block.
            let first = &self.lexed.tokens[line.first as usize];
            let continues = ends_with_binop(std::slice::from_ref(first))
                || matches!(
                    first.kind,
                    TokenKind::Keyword(Keyword::Else | Keyword::Then | Keyword::In | Keyword::With)
                );
            if closed && !continues {
                let range = first.range.clone();
                let (message, help) = if self.mixes_tabs(range.start) {
                    (
                        "some lines of this file start with a tab, and others with spaces",
                        "indent all of them with spaces, two for each step",
                    )
                } else {
                    (
                        "no line above this one starts in the same column",
                        "indent it as far as the line that it belongs under",
                    )
                };
                self.errors.push(LayoutError { range, message: message.into(), help });
            }

            return;
        }

        if closed && self.lexed.tokens[line.first as usize].kind == TokenKind::Keyword(Keyword::In) {
            return; // the `in` of a `let` whose value was a block
        }

        self.push_event(EventKind::Newline, NO_TOKEN, prev.indent);
        self.start_line(line);
    }

    /// Is the line around `at` indented with a tab, and one before it with a space, or the other
    /// way round?
    fn mixes_tabs(&self, at: usize) -> bool {
        let mut lines = self.lexed.source[..at].lines().filter_map(|l| l.chars().next());
        let first = lines.next_back();
        lines.any(|c| (c == ' ' || c == '\t') && Some(c) != first)
    }

    fn start_line(&mut self, line: &Line) {
        self.head = line.first;
        let is_elif = self.is_foreign(&self.lexed.tokens[line.first as usize], &ELIF);
        self.open_word = is_elif.then_some(Keyword::If);
    }

    /// `def total(xs):` of Python: the parser reports it.
    fn is_def(&self, line: &[Token]) -> bool {
        let first = &self.lexed.tokens[self.head as usize..];
        let word = if first[0].kind == TokenKind::Keyword(Keyword::Async) { first.get(1) } else { first.first() };
        word.is_some_and(|word| word.text(&self.lexed.source) == "def")
            && line.last().is_some_and(|last| last.kind == TokenKind::Punct(Punct::Colon))
            && self.depth == self.blocks.last().unwrap().1
    }

    /// `loop` as in Rust, alone on its line: the parser reports it.
    fn is_loop(&self, line: &[Token]) -> bool {
        let is_alone = match line {
            [_] => true,
            [_, last] => last.kind == TokenKind::Punct(Punct::Colon),
            _ => false,
        };
        is_alone && self.is_foreign(&line[0], &["loop"])
    }

    /// Is this one of these words of other languages? A program that has it anywhere but
    /// at the start of a line may use it as a name.
    fn is_foreign(&self, token: &Token, words: &[&str]) -> bool {
        let text = |t: &Token| t.text(&self.lexed.source);

        token.kind == TokenKind::Ident
            && words.contains(&text(token))
            && self
                .lexed
                .tokens
                .windows(2)
                .all(|t| self.lexed.last_line(&t[0]) != t[1].line || text(&t[1]) != text(token))
    }

    /// Is this deeper line the block of an `if` without `then`, or of a
    /// `match` without `with`? The parser reports it, and goes on as if the
    /// word were there.
    fn lacks_word(&self, prev: &[Token], line: &Line) -> bool {
        let (top, top_depth) = *self.blocks.last().unwrap();
        let tokens = &self.lexed.tokens;

        if self.depth != top_depth || ends_with_binop(prev) {
            return false;
        }

        let first = &tokens[line.first as usize];

        if self.open_word == Some(Keyword::Match) {
            return first.kind == TokenKind::Punct(Punct::Pipe) && first.text(&self.lexed.source) == "|";
        }

        if self.open_word != Some(Keyword::If)
            || first.kind == TokenKind::Punct(Punct::Dot)
            || ends_with_binop(std::slice::from_ref(first))
        {
            return false;
        }

        // The condition may go on here: then a `then` follows.
        let (mut depth, mut open, mut last_line) = (0, 1, first.line);

        for index in line.first as usize..tokens.len() {
            let token = &tokens[index];

            if token.line != last_line && self.lexed.line_indent(token) <= top {
                break;
            }

            last_line = token.line;

            match token.kind {
                TokenKind::Punct(Punct::LParen | Punct::LBracket | Punct::LBrace) => depth += 1,
                TokenKind::Punct(Punct::RParen | Punct::RBracket | Punct::RBrace) => depth -= 1,
                TokenKind::Keyword(Keyword::If) if depth == 0 && self.takes_then(index) => open += 1,
                TokenKind::Keyword(Keyword::Then) if depth == 0 => open -= 1,
                _ => {}
            }

            if open == 0 || depth < 0 {
                return open != 0;
            }
        }

        true
    }

    /// Not the `if` of `break if late`.
    fn takes_then(&self, index: usize) -> bool {
        let token = &self.lexed.tokens[index];
        let Some(before) = index.checked_sub(1).map(|i| &self.lexed.tokens[i]) else { return true };
        self.lexed.last_line(before) != token.line
            || matches!(
                before.kind,
                TokenKind::Keyword(Keyword::Else | Keyword::Then)
                    | TokenKind::Punct(Punct::Assign | Punct::Arrow | Punct::LParen)
            )
    }

    /// Close blocks from the innermost out while `close(column, depth,
    /// brackets)` holds: one NEWLINE, then the DEDENTs.
    fn close_blocks(&mut self, line: &Line, close: impl Fn(u32, u32, u32) -> bool) {
        let mut first = true;

        while self.blocks.len() > 1 {
            let (column, depth) = *self.blocks.last().unwrap();

            if !close(column, depth, self.depth) {
                break;
            }

            if first {
                self.push_event(EventKind::Newline, NO_TOKEN, line.indent);
                first = false;
            }

            self.blocks.pop();
            self.push_event(EventKind::Dedent, NO_TOKEN, column);
        }
    }

    fn emit_tokens(&mut self, line: &Line) {
        for index in line.first..line.end {
            match self.lexed.tokens[index as usize].kind {
                TokenKind::Punct(Punct::LParen | Punct::LBracket | Punct::LBrace) => self.depth += 1,
                TokenKind::Punct(Punct::RParen | Punct::RBracket | Punct::RBrace) => {
                    // The blocks inside a bracket end with it.
                    self.close_blocks(line, |_, depth, open| depth >= open && open > 0);
                    self.depth = self.depth.saturating_sub(1);
                }
                TokenKind::Keyword(word) if self.depth == self.blocks.last().unwrap().1 => match word {
                    Keyword::If if self.takes_then(index as usize) => self.open_word = Some(word),
                    Keyword::Match => self.open_word = Some(word),
                    Keyword::Then | Keyword::With => self.open_word = None,
                    _ => {}
                },
                _ => {}
            }

            self.push_event(EventKind::Token, index, line.indent);
        }
    }

    fn push_event(&mut self, kind: EventKind, token: u32, column: u32) {
        self.events.push(Event { kind, token, column });
    }
}

impl<'a> Layout<'a> {
    /// Does the previous line open a block? A line ending with `=`, `->`,
    /// `then`, `else`, `with` or `in`, or a header line that does not end
    /// with a binary operator.
    fn opens_block(&self, head: &Token, tokens: &[Token]) -> bool {
        let prev_last = tokens.last().unwrap();

        match prev_last.kind {
            TokenKind::Punct(Punct::Assign) | TokenKind::Punct(Punct::Arrow) => true,
            // `function` takes indented `| …` arms like `fun … ->` takes an
            // indented body, so it opens a block too.
            TokenKind::Keyword(Keyword::Function) => true,
            TokenKind::Keyword(Keyword::Then | Keyword::Else | Keyword::With | Keyword::In | Keyword::Unsafe) => true,
            // `else:`, which the parser reports.
            TokenKind::Punct(Punct::Colon) => {
                self.is_header(head)
                    || tokens.iter().rev().nth(1).is_some_and(|t| t.kind == TokenKind::Keyword(Keyword::Else))
            }
            // `for x in [` goes on up to its `]`.
            _ => self.is_header(head) && !ends_with_binop(tokens) && self.depth == self.blocks.last().unwrap().1,
        }
    }

    /// Does the line start a header: `for`, `while`, `par for`, `impl`,
    /// `trait`, `struct`, `enum`, `extern "c"` or `select`? `select` is an ident, not a
    /// keyword, but its arms are indented below it like a loop's body, so
    /// it is a header for layout (and for the formatter's indentation).
    fn is_header(&self, prev_first: &Token) -> bool {
        is_header(prev_first, &self.lexed.source)
    }

    /// The token after a line's first token, if any.
    fn next_on_line(&self, line: &Line) -> Option<&crate::lexer::Token> {
        self.lexed.tokens.get(line.first as usize + 1)
    }

    /// A line starting with `.method` continues the chain above, even at the
    /// same indentation.
    fn starts_chain(&self, line: &Line) -> bool {
        let first = &self.lexed.tokens[line.first as usize];

        if first.kind != TokenKind::Punct(Punct::Dot) {
            return false;
        }

        self.next_on_line(line).is_some_and(|t| {
            t.kind == TokenKind::Ident
                && t.range.start == first.range.end
                && self.lexed.source.as_bytes()[t.range.start].is_ascii_lowercase()
        })
    }
}

/// See `Layout::is_header`.
pub(crate) fn is_header(first: &Token, source: &str) -> bool {
    let is_extern = || {
        // Not a word of the language: `extern "c" as LibC`.
        first.text(source) == "extern" && source[first.range.end..].trim_start_matches(' ').starts_with('"')
    };

    matches!(
        first.kind,
        TokenKind::Keyword(
            Keyword::For
                | Keyword::While
                | Keyword::Par
                | Keyword::Impl
                | Keyword::Trait
                | Keyword::Struct
                | Keyword::Enum
        )
    ) || (first.kind == TokenKind::Ident && (first.text(source) == "select" || is_extern()))
}

/// Does the line end with a binary operator? Such a line continues when the
/// next line is deeper, which is how a loop header stays one logical line.
/// A trailing `<` or `>` that opens or closes generics in the same line is
/// not a binary operator: `struct Parser<'src>` ends its generics, so the
/// indented lines below it open a block (Ownership and Borrowing fixture).
fn ends_with_binop(tokens: &[Token]) -> bool {
    let last = tokens.last().unwrap();

    if matches!(last.kind, TokenKind::Punct(Punct::Lt) | TokenKind::Punct(Punct::Gt)) {
        // Balanced angles in one line are generics, not comparisons.
        let mut angle = 0i32;

        for token in tokens {
            match token.kind {
                TokenKind::Punct(Punct::Lt) => angle += 1,
                TokenKind::Punct(Punct::Gt) => angle -= 1,
                _ => {}
            }
        }

        if angle == 0 {
            return false;
        }
    }

    matches!(
        last.kind,
        TokenKind::Punct(
            Punct::Plus
                | Punct::Minus
                | Punct::Star
                | Punct::Slash
                | Punct::Percent
                | Punct::StarPercent
                | Punct::PlusPercent
                | Punct::MinusPercent
                | Punct::Caret
                | Punct::ShiftLeft
                | Punct::ShiftLeftPercent
                | Punct::ShiftRight
                | Punct::PipeArrow
                | Punct::EqEq
                | Punct::NotEq
                | Punct::Lt
                | Punct::LtEq
                | Punct::Gt
                | Punct::GtEq
                | Punct::DoubleAmp
                | Punct::Pipe
                | Punct::Comma
        )
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::lex;

    fn layout_of(source: &str) -> (Vec<Event>, Vec<LayoutError>) {
        let lexed = lex(source);
        let layouted = layout(&lexed);
        (layouted.events, layouted.errors)
    }

    fn shapes(events: &[Event]) -> Vec<&'static str> {
        events
            .iter()
            .map(|e| match e.kind {
                EventKind::Token => "T",
                EventKind::Newline => "NL",
                EventKind::Indent => "IND",
                EventKind::Dedent => "DED",
            })
            .collect()
    }

    #[test]
    fn flat_file() {
        let (events, errors) = layout_of("a\nb\n");
        assert!(errors.is_empty());
        // One NEWLINE per logical line, including the last.
        assert_eq!(shapes(&events), vec!["T", "NL", "T", "NL"]);
    }

    #[test]
    fn deeper_line_continues_the_call() {
        // `add_tax price` / `0.25` is one call, not a block.
        let (events, _) = layout_of("let x = add_tax price\n  0.25\n");
        assert_eq!(shapes(&events), vec!["T", "T", "T", "T", "T", "T", "NL"]);
    }

    #[test]
    fn trailing_opener_opens_a_block() {
        let (events, _) = layout_of("let f x =\n  x + 1\n");
        assert_eq!(shapes(&events), vec!["T", "T", "T", "T", "NL", "IND", "T", "T", "T", "DED"]);
    }

    #[test]
    fn loop_header_takes_the_deeper_line_as_body() {
        let (events, _) = layout_of("for order in pending\n  ship order\n");
        assert_eq!(shapes(&events), vec!["T", "T", "T", "T", "NL", "IND", "T", "T", "DED"]);
    }

    #[test]
    fn header_continues_only_after_a_trailing_operator() {
        // `for x in a +` / `b` is one header; the next deeper line is the body.
        let (events, _) = layout_of("for x in a +\n  b\n  body()\n");
        assert_eq!(shapes(&events), vec!["T", "T", "T", "T", "T", "T", "NL", "IND", "T", "T", "T", "DED"]);
    }

    #[test]
    fn header_continues_inside_brackets() {
        let (events, _) = layout_of("for x in [\n  a,\n]\n  body\n");
        assert_eq!(shapes(&events), vec!["T", "T", "T", "T", "T", "T", "T", "NL", "IND", "T", "DED"]);
    }

    #[test]
    fn brackets_swallow_newlines() {
        let (events, _) = layout_of("f(a,\n  b)\ng\n");
        assert_eq!(shapes(&events), vec!["T", "T", "T", "T", "T", "T", "NL", "T", "NL"]);
    }

    #[test]
    fn a_deeper_paren_is_one_more_argument() {
        // Every deeper line that opens no block continues the line above.
        let (events, _) = layout_of("let x = f a\n  (g b)\n");
        assert_eq!(shapes(&events), vec!["T", "T", "T", "T", "T", "T", "T", "T", "T", "NL"]);
    }

    #[test]
    fn chain_lines_continue_at_the_same_indent() {
        let (events, _) = layout_of("let x = orders\n  .filter(f)\n  .map(g)\n");
        // `let x = orders` (4) + `.filter(f)` (5) + `.map(g)` (5) = 14 tokens,
        // one logical line (`.method` lines continue the chain).
        let mut expected = vec!["T"; 14];
        expected.push("NL");
        assert_eq!(shapes(&events), expected);
    }

    #[test]
    fn else_lines_up_with_if() {
        let (events, _) = layout_of("if x then\n  a\nelse\n  b\n");
        assert_eq!(
            shapes(&events),
            vec!["T", "T", "T", "NL", "IND", "T", "NL", "DED", "NL", "T", "NL", "IND", "T", "DED"]
        );
    }

    #[test]
    fn inconsistent_indent_is_an_error() {
        let (_, errors) = layout_of("if x then\n  a\n b\n");
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].message, "no line above this one starts in the same column");
    }

    #[test]
    fn tabs_beside_spaces_are_named() {
        for text in ["if x then\n  a\n\tb\n", "if x then\n\t\ta\n b\n"] {
            let (_, errors) = layout_of(text);
            assert_eq!(errors.len(), 1, "{text:?}");
            assert!(errors[0].message.contains("start with a tab"), "{text:?}: {}", errors[0].message);
        }
    }

    #[test]
    fn blocks_close_at_eof() {
        let (events, _) = layout_of("let f x =\n  x\n");
        assert_eq!(events.last().unwrap().kind, EventKind::Dedent);
    }

    #[test]
    fn nested_blocks() {
        let (events, _) = layout_of("let f x =\n  let y =\n    x\n  y\n");
        // Every logical line ends with NEWLINE, then any
        // DEDENTs (Python's rule), also when only an inner block closes.
        assert_eq!(
            shapes(&events),
            vec!["T", "T", "T", "T", "NL", "IND", "T", "T", "T", "NL", "IND", "T", "NL", "DED", "NL", "T", "DED",]
        );
    }

    #[test]
    fn comment_only_lines_do_not_affect_layout() {
        let (events, _) = layout_of("a\n// hi\nb\n");
        assert_eq!(shapes(&events), vec!["T", "NL", "T", "NL"]);
    }

    #[test]
    fn match_arms_open_a_block() {
        let (events, _) = layout_of("match x with\n  | A -> 1\n  | B -> 2\n");
        // `match x with` (3), then each arm is 4 tokens (`|`, `A`, `->`, `1`).
        assert_eq!(
            shapes(&events),
            vec!["T", "T", "T", "NL", "IND", "T", "T", "T", "T", "NL", "T", "T", "T", "T", "DED"]
        );
    }
}
