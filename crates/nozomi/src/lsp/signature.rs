//! `textDocument/signatureHelp`: the parameters of the function that is being called.
//!
//! The call is found in the tree that keeps every byte, since the line is rarely finished. What
//! the function is comes from the check that also made the errors, so a request checks nothing.

use crate::lsp::hover::describe;
use crate::lsp::nav::{
    core_type_for, doc_comment, find_source_file, fn_type, fn_val_parts, locals_of_lost_line, resolve_at,
    resolve_member_on_type, LocalEntry, Resolved, SymbolIndex,
};
use crate::lsp::std_cache::StdCache;
use crate::lsp::symbols::first_token;
use nozomi_compiler::ast::*;
use nozomi_compiler::build::Analysis;
use nozomi_compiler::builtins::is_builtin_type;
use nozomi_compiler::check::Ty;
use nozomi_compiler::eval::type_last_name;
use nozomi_compiler::json::Json;
use nozomi_compiler::link::short_name;
use nozomi_syntax::lexer::{lex, Punct, TokenKind};
use nozomi_syntax::parser::{hole_end, parse_type};
use nozomi_syntax::tree::{NodeKind, Tree};
use std::cell::LazyCell;
use std::path::Path;

/// A call around the cursor.
pub struct Call {
    /// `item`, `tags` and `push` of `item.tags.push`, or only the last if something else is before it.
    path: Vec<Span>,
    /// Is this all of what is called, so that `path` starts with a variable or a type?
    is_whole: bool,
    /// `x |> f`: the first argument is on the left.
    is_piped: bool,
    /// The labels of the arguments, or `None` for one without.
    before: Vec<Option<String>>,
    after: Vec<Option<String>>,
    at: At,
}

/// Where the cursor is in a call.
enum At {
    Argument,
    Label(String),
    /// Between two arguments, or after the last.
    Next,
}

/// The calls around a place, from the inside out. It stops at a block: that has its own lines.
pub fn calls_at(text: &str, cursor: usize) -> Vec<Call> {
    let tree = nozomi_syntax::parse(text).tree;

    let is_in_comment = tree.nodes.iter().any(|n| {
        let is_after = cursor > n.range.end || cursor == n.range.end && text[n.range.clone()].ends_with("*/");
        matches!(n.kind, NodeKind::Trivia(kind) if kind.is_comment()) && n.range.start < cursor && !is_after
    });

    if is_in_comment {
        return Vec::new();
    }

    // Down to the last token that starts before the cursor.
    let mut path = vec![tree.root];
    let is_before = |id: &&u32| first_token(&tree, **id).is_some_and(|start| start < cursor);

    while let Some(&next) = tree.child_ids(path[path.len() - 1]).iter().rev().find(is_before) {
        path.push(next);
    }

    let last = tree.node(path[path.len() - 1]).range.clone();
    let mut calls = Vec::new();

    if let Some(hole) = hole_at(&text[last.clone()], cursor - last.start) {
        let start = last.start + hole.start;
        calls = calls_at(&text[start..last.start + hole.end], cursor - start);

        for span in calls.iter_mut().flat_map(|call| &mut call.path) {
            *span = span.start + start..span.end + start;
        }
    }

    let around = Around { tree: &tree, cursor, path };
    calls.extend(around.calls());
    calls
}

/// The `#{…}` of a text that this place in it is in.
fn hole_at(literal: &str, at: usize) -> Option<Span> {
    let mut chars = literal.contains('"').then(|| literal.char_indices())?;

    while let Some((i, c)) = chars.next() {
        if c == '\\' {
            chars.next();
        } else if literal[i..].starts_with("#{") {
            let hole = i + 2..hole_end(literal.as_bytes(), i + 2);

            if hole.start <= at && at <= hole.end {
                return Some(hole);
            }

            chars.by_ref().find(|(i, _)| *i >= hole.end);
        }
    }

    None
}

struct Around<'a> {
    tree: &'a Tree,
    cursor: usize,
    /// From the file down to the last token before the cursor.
    path: Vec<u32>,
}

impl Around<'_> {
    fn calls(&self) -> Vec<Call> {
        let mut calls = Vec::new();
        // Does a bracket that is still open go on to the cursor, or a closure?
        let (mut in_bracket, mut in_closure) = (false, false);
        // `&mut ` is the beginning of an argument.
        let before = self.tree.source[..self.cursor].trim_end();
        let in_borrow = before.strip_suffix("mut").map_or(before, str::trim_end).ends_with('&');

        for depth in (1..self.path.len()).rev() {
            let node = self.tree.node(self.path[depth]);

            if node.kind == NodeKind::Block {
                break;
            }

            in_bracket |= self.is_open(self.path[depth]);
            in_closure |= node.kind == NodeKind::Closure;
            let is_in = in_bracket || in_closure || in_borrow || self.cursor <= node.range.end;
            let call = self.with_parentheses(depth).or_else(|| self.call(depth, is_in));
            calls.extend(call.filter(|call| in_bracket || self.is_same_line(call)));
        }

        calls
    }

    /// The call that the node at this depth is a part of.
    fn call(&self, depth: usize, is_in: bool) -> Option<Call> {
        let id = self.path[depth];
        let parts = self.parts(self.path[depth - 1]);
        let at = parts.iter().position(|&part| part == id)?;
        let is_argument = |&part: &u32| self.kind(part) == NodeKind::Arg && !self.is_step(part);

        let head = match is_argument(&id) {
            true => parts[..at].iter().rposition(|part| !is_argument(part))?,
            false if is_in || !self.takes_arguments(depth) => return None,
            false => at,
        };

        let labels = |parts: &[u32]| parts.iter().map(|&part| self.label(part)).collect::<Vec<_>>();
        let after = parts[at + 1..].iter().take_while(|part| is_argument(part)).copied().collect::<Vec<_>>();
        let given = if is_in { head + 1..at } else { head + 1..at + 1 };

        let place = match self.label(id) {
            _ if !is_in => At::Next,
            Some(label) => At::Label(label),
            None => At::Argument,
        };

        let (path, is_whole) = self.callee(parts[head])?;
        let is_step = !is_whole && self.source(&path[0]).starts_with(|c: char| !c.is_uppercase());

        Some(Call {
            is_piped: !is_step && self.is_after_pipe(first_token(self.tree, parts[head])?),
            path,
            is_whole,
            before: labels(&parts[given]),
            after: labels(&after),
            at: place,
        })
    }

    /// `f(a, b)`, as other languages write it. That is a mistake, but this can still help.
    fn with_parentheses(&self, depth: usize) -> Option<Call> {
        let (id, parent) = (self.path[depth], self.path[depth - 1]);
        let is_over = self.cursor >= self.tree.node(id).range.end && !self.is_open(id);

        if is_over || !self.is_group(id) || !matches!(self.kind(parent), NodeKind::Path | NodeKind::Member) {
            return None;
        }

        // `xs.push(1)`: the name is in a node of its own.
        let whole = if self.kind(parent) == NodeKind::Member { self.path[depth - 2] } else { parent };
        let (path, is_whole) = self.callee(whole)?;
        let commas = self.tokens(id).filter(|t| t.start < self.cursor && self.source(t) == ",").count();
        let before = vec![None; commas];
        Some(Call { path, is_whole, is_piped: false, before, after: Vec::new(), at: At::Argument })
    }

    /// The names in `item.tags.push`, and whether there is nothing else.
    fn callee(&self, id: u32) -> Option<(Vec<Span>, bool)> {
        if self.kind(id) == NodeKind::Arg {
            // `.fold` on a line of its own.
            let (path, _) = self.callee(*self.parts(id).first()?)?;
            return Some((path, false));
        }

        if self.kind(id) != NodeKind::Path {
            return None;
        }

        let mut path = Vec::new();
        let mut is_whole = true;

        for part in self.parts(id) {
            let name = match self.kind(part) {
                NodeKind::Token => Some(self.tree.node(part).range.clone()),
                NodeKind::Member | NodeKind::Variant => self.tokens(part).nth(1),
                NodeKind::Generics | NodeKind::Type => continue,
                NodeKind::Arg if self.is_group(part) => continue,
                _ => None,
            };
            let name = name.filter(|n| self.source(n).starts_with(|c: char| c.is_alphabetic() || c == '_'));
            is_whole &= name.is_some() && self.kind(part) != NodeKind::Variant;

            match name {
                Some(name) => path.push(name),
                None => path.clear(),
            }
        }

        // `f(1)(2)` and `xs[0]` have no name at the end.
        let last = path.last()?.clone();
        Some(if is_whole { (path, true) } else { (vec![last], false) })
    }

    /// Can arguments follow this, or is it an argument itself, as the `f` of `map f`?
    fn takes_arguments(&self, depth: usize) -> bool {
        if self.is_step(self.path[depth]) {
            return true;
        }

        for at in (1..depth).rev() {
            let id = self.path[at];

            match self.kind(id) {
                NodeKind::Path | NodeKind::Unsafe => {}
                NodeKind::Prefix if self.first(id) != "&" => {}
                NodeKind::Prefix => return false,
                NodeKind::Arg => {
                    let is_value = self.is_group(id) || self.is_group(self.path[at - 1]);
                    let before = self.tree.source[..first_token(self.tree, id).unwrap_or(0)].trim_end();
                    // `assert` takes all that follows it.
                    return is_value || before.ends_with("assert");
                }
                _ => return true,
            }
        }

        true
    }

    /// Is the cursor on the line of the call, or on one that it goes on in?
    fn is_same_line(&self, call: &Call) -> bool {
        let text = &self.tree.source;
        let last = self.tree.node(self.path[self.path.len() - 1]).range.end;
        let Some(line) = text[last.min(self.cursor)..self.cursor].rfind('\n') else { return true };
        let start = text[..call.path[0].start].rfind('\n').map_or(0, |i| i + 1);
        let indent = text[start..].len() - text[start..].trim_start_matches(' ').len();
        self.cursor - (last + line + 1) > indent
    }

    /// `|> f`, `|> try await f`
    fn is_after_pipe(&self, start: usize) -> bool {
        let mut before = self.tree.source[..start].trim_end();

        while let Some(rest) = before.strip_suffix("try").or_else(|| before.strip_suffix("await")) {
            before = rest.trim_end();
        }

        before.ends_with("|>")
    }

    /// `.fold` at the start of a line, which goes on with what is above.
    fn is_step(&self, id: u32) -> bool {
        let first = |id: u32| self.parts(id).first().copied();
        let path = first(id).filter(|&path| self.kind(id) == NodeKind::Arg && self.kind(path) == NodeKind::Path);
        path.and_then(first).is_some_and(|member| self.kind(member) == NodeKind::Member)
    }

    /// Between the parentheses of `f(a, b)`.
    fn is_group(&self, id: u32) -> bool {
        self.kind(id) == NodeKind::Arg && self.tokens(id).next().is_some_and(|t| self.source(&t) == "(")
    }

    /// Does this start with a bracket that nothing closes?
    fn is_open(&self, id: u32) -> bool {
        let count = |brackets: [&str; 3]| self.tokens(id).filter(|t| brackets.contains(&self.source(t))).count();
        count(["(", "[", "{"]) > count([")", "]", "}"])
    }

    /// The `loud` of `~loud:true`, and nothing after a `~` alone.
    fn label(&self, id: u32) -> Option<String> {
        let mut tokens = self.tokens(id);
        let tilde = tokens.next().filter(|t| self.source(t) == "~")?;
        let name = tokens.next().filter(|name| name.start == tilde.end);
        Some(name.map_or(String::new(), |name| self.source(&name).to_string()))
    }

    fn kind(&self, id: u32) -> NodeKind {
        self.tree.node(id).kind
    }

    fn parts(&self, id: u32) -> Vec<u32> {
        let is_code = |id: &u32| !matches!(self.kind(*id), NodeKind::Trivia(_));
        self.tree.child_ids(id).iter().copied().filter(is_code).collect()
    }

    fn tokens(&self, id: u32) -> impl Iterator<Item = Span> + '_ {
        let nodes = self.tree.child_ids(id).iter().map(|&c| self.tree.node(c));
        nodes.filter(|n| n.kind == NodeKind::Token).map(|n| n.range.clone())
    }

    fn first(&self, id: u32) -> &str {
        self.tokens(id).next().map_or("", |t| self.source(&t))
    }

    fn source(&self, span: &Span) -> &str {
        &self.tree.source[span.clone()]
    }
}

impl Call {
    /// The parameter that the cursor is at. A number past the last one marks none: the argument
    /// there fits nowhere. `None` if the call has all it takes.
    fn active(&self, params: &[Param]) -> Option<usize> {
        let without_label = self.before.iter().filter(|label| label.is_none()).count() + usize::from(self.is_piped);
        let mut open = (0..params.len()).filter(|&i| params[i].label.is_none());
        let next = open.nth(without_label);

        let is_given = |label: &String| self.before.iter().chain(&self.after).flatten().any(|given| given == label);
        let labelled = |start: &str| {
            let label = |i: &usize| params[*i].label.as_ref().filter(|l| l.starts_with(start) && !is_given(l));
            (0..params.len()).find(|i| label(i).is_some())
        };

        match &self.at {
            At::Next => next.or_else(|| labelled("")),
            At::Argument => Some(next.unwrap_or(params.len())),
            At::Label(name) => {
                let exact = params.iter().position(|p| p.label.as_ref() == Some(name));
                Some(exact.or_else(|| labelled(name)).unwrap_or(params.len()))
            }
        }
    }
}

struct Param {
    label: Option<String>,
    /// Where it is in the line of its function.
    at: Span,
}

/// The line that hover shows for a function, and the parameters in it.
struct Signature {
    line: String,
    params: Vec<Param>,
    doc: Option<String>,
}

impl Signature {
    fn new(head: String, parts: &[String], between: &str, doc: Option<String>) -> Self {
        let mut line = head;
        let mut params = Vec::new();

        for (i, part) in parts.iter().enumerate() {
            line += if i > 0 { between } else { "" };
            let label = part.strip_prefix('~').and_then(|part| part.split(':').next());
            params.push(Param { label: label.map(String::from), at: line.len()..line.len() + part.len() });
            line += part;
        }

        Signature { line, params, doc }
    }

    /// `val area : u32 -> u32 -> u32`. The `self` of a method is before the dot, except in
    /// `Item.cost item 2`.
    fn of_arrows(head: String, parts: &[String], is_static: bool, doc: Option<String>) -> Self {
        let mut signature = Signature::new(head, parts, " -> ", doc);
        signature.params.pop(); // the result
        let first = parts[0].trim_start_matches('&').trim_start_matches("mut ");
        let has_self = first == "self" || first.starts_with("self {");

        if first == "()" || has_self && !is_static {
            signature.params.drain(..signature.params.len().min(1));
        }

        signature
    }
}

/// `val area : ` and the types between the arrows.
fn split_arrows(line: &str) -> Option<(String, Vec<String>)> {
    let (mut depth, mut start) = (0, None);
    let mut parts = Vec::new();

    for token in lex(line).tokens {
        let TokenKind::Punct(punct) = token.kind else { continue };

        match punct {
            Punct::LParen | Punct::LBracket | Punct::LBrace | Punct::Lt => depth += 1,
            Punct::RParen | Punct::RBracket | Punct::RBrace | Punct::Gt => depth -= 1,
            Punct::ShiftRight => depth -= 2,
            Punct::Colon if depth == 0 && start.is_none() => start = Some((token.range.end, token.range.end)),
            Punct::Arrow if depth == 0 => {
                let (_, from) = start.as_mut()?;
                parts.push(line[*from..token.range.start].trim().to_string());
                *from = token.range.end;
            }
            _ => {}
        }
    }

    let (head, from) = start?;
    parts.push(line[from..].trim().to_string());
    Some((format!("{} ", &line[..head]), parts))
}

pub struct Checks<'a> {
    pub newest: &'a Analysis,
    /// The last one of a program without errors in its syntax, if the newest has some.
    pub before: Option<&'a Analysis>,
}

/// The function of the innermost of these calls that something can still be written in.
pub fn help(
    checks: Checks,
    doc_path: &Path,
    text: &str,
    calls: &[Call],
    std_cache: &StdCache,
    with_offsets: bool,
) -> Option<Json> {
    // After a newer edit, the places would be wrong. The editor asks again.
    let newest = Finder::new(checks.newest, doc_path, std_cache).filter(|f| f.text == text)?;
    let before = LazyCell::new(|| Finder::new(checks.before?, doc_path, std_cache));

    let (signature, active) = calls.iter().find_map(|call| {
        // `items.map f |> .fold` had a type before the `(` that broke the line.
        let has_same_start = |f: &&Finder| call.path.last().is_some_and(|name| f.text.starts_with(&text[..name.end]));
        let from_before = || before.as_ref().filter(has_same_start).and_then(|f| f.signature(call));
        let signature = newest.signature(call).or_else(from_before).filter(|s| !s.params.is_empty())?;
        let active = call.active(&signature.params)?;
        Some((signature, active))
    })?;

    Some(to_json(signature, active, with_offsets))
}

/// The `~name`s that the call around the cursor doesn't have yet, each with its type.
pub fn labels_left(
    analysis: &Analysis,
    doc_path: &Path,
    text: &str,
    cursor: usize,
    std_cache: &StdCache,
) -> Vec<(String, String)> {
    let Some(finder) = Finder::new(analysis, doc_path, std_cache) else { return Vec::new() };

    let labels = calls_at(text, cursor).into_iter().find_map(|call| {
        let signature = finder.signature(&call)?;
        let is_given = |label: &String| call.before.iter().chain(&call.after).flatten().any(|given| given == label);
        let left = signature.params.into_iter().filter_map(|p| {
            let label = p.label.filter(|l| !is_given(l))?;
            Some((label, signature.line[p.at].to_string()))
        });
        Some(left.collect::<Vec<_>>()).filter(|left| !left.is_empty())
    });
    labels.unwrap_or_default()
}

struct Finder<'a> {
    analysis: &'a Analysis,
    idx: SymbolIndex<'a>,
    /// Where `text` is in the program.
    file: Span,
    text: &'a str,
    doc_path: &'a Path,
    std_cache: &'a StdCache,
}

impl<'a> Finder<'a> {
    fn new(analysis: &'a Analysis, doc_path: &'a Path, std_cache: &'a StdCache) -> Option<Self> {
        let (file, text) = find_source_file(analysis, doc_path, std_cache)?;
        Some(Finder { analysis, idx: SymbolIndex::build(&analysis.file), file, text, doc_path, std_cache })
    }

    fn signature(&self, call: &Call) -> Option<Signature> {
        let resolved = self.resolve(call)?;
        let is_static = call.is_whole && call.path.len() > 1 && self.is_type(&call.path[call.path.len() - 2]);

        match resolved {
            Resolved::Fn { def, owner, .. } => {
                let (head, parts) = fn_val_parts(self.analysis, def, owner);
                Some(Signature::of_arrows(head, &parts, is_static, doc_comment(self.analysis, &def.span)))
            }
            Resolved::Variant { enum_def, variant, .. } => {
                let VariantPayload::Tuple(types) = &variant.payload else { return None };
                let parts: Vec<String> = types.iter().map(nozomi_compiler::print::ty).collect();
                let head = format!("{}.{} ", short_name(&enum_def.name), variant.name);
                let (_, doc, _) = describe(self.analysis, resolved)?;
                Some(Signature::new(head, &parts, " ", doc))
            }
            Resolved::Local { .. }
            | Resolved::Field { .. }
            | Resolved::Const { .. }
            | Resolved::TraitVal { .. }
            | Resolved::BuiltinMethod { .. }
            | Resolved::TypeParam { .. }
            | Resolved::Language { .. } => {
                let (line, doc, _) = describe(self.analysis, resolved)?;
                let (head, parts) = split_arrows(&line)?;
                Some(Signature::of_arrows(head, &parts, is_static, doc))
            }
            _ => None,
        }
    }

    fn resolve(&self, call: &Call) -> Option<Resolved<'a>> {
        let last = call.path.last()?;
        let lost = locals_of_lost_line(self.analysis, &self.idx, &self.file, self.text, last.start);

        let first = &self.text[call.path[0].clone()];
        let local = lost.iter().flatten().find(|local| local.name == first && call.is_whole);

        let found = match (local, call.path.len()) {
            (Some(local), 1) => Some(local.resolved(self.global(last))),
            (Some(_), _) => self.member(call, local),
            (None, _) => self.at(last).or_else(|| self.member(call, None)),
        };

        match found? {
            Resolved::Both { local, .. } => Some(*local),
            other => Some(other),
        }
    }

    fn at(&self, name: &Span) -> Option<Resolved<'a>> {
        resolve_at(self.analysis, &self.idx, self.doc_path, name.start, self.std_cache)
    }

    fn global(&self, span: &Span) -> Span {
        self.file.start + span.start..self.file.start + span.end
    }

    fn is_type(&self, name: &Span) -> bool {
        match self.at(name) {
            Some(found) => {
                matches!(found, Resolved::Struct { .. } | Resolved::Enum { .. } | Resolved::TypeAlias { .. })
            }
            None => is_builtin_type(&self.text[name.clone()]),
        }
    }

    /// The `push` of `item.tags.push` in a line that the parser had to leave out, from the types
    /// of what is before it.
    fn member(&self, call: &Call, local: Option<&LocalEntry<'a>>) -> Option<Resolved<'a>> {
        let (first, rest) = call.path.split_first().filter(|_| call.is_whole)?;
        let (last, between) = rest.split_last()?;
        let name = &self.text[first.clone()];

        let mut of = match local {
            Some(local) => type_name(local.ty.as_ref()?)?,
            None if name == "self" => self.type_of_self(first)?,
            None => match self.at(first) {
                Some(Resolved::Struct { def, .. }) if core_type_for(name).is_none() => def.name.clone(),
                Some(Resolved::Enum { def, .. }) => def.name.clone(),
                _ => name.to_string(),
            },
        };
        let mut is_static = local.is_none() && name != "self";

        for part in between {
            of = match self.member_of(&of, part, is_static)? {
                Resolved::Field { field_ty, .. } => written_type_name(field_ty)?,
                Resolved::Fn { def, .. } => match fn_type(self.analysis, def) {
                    Some(Ty::Fn(_, result)) => type_name(result)?,
                    _ => written_type_name(def.ret.as_ref()?)?,
                },
                Resolved::BuiltinMethod { sig, .. } => match parse_type(sig).ok()? {
                    Type::Fn { ret, .. } => written_type_name(&ret)?,
                    _ => return None,
                },
                _ => return None,
            };
            is_static = false;
        }

        self.member_of(&of, last, is_static)
    }

    fn member_of(&self, of: &str, name: &Span, is_static: bool) -> Option<Resolved<'a>> {
        let member = &self.text[name.clone()];
        resolve_member_on_type(&self.idx, of, member, is_static, self.global(name), None)
    }

    /// The type that the `impl` around this place is for.
    fn type_of_self(&self, at: &Span) -> Option<String> {
        let at = self.global(at).start;
        self.analysis.file.items.iter().find_map(|item| match item {
            Stmt::Impl(imp) if imp.span.contains(&at) => type_last_name(&imp.ty),
            _ => None,
        })
    }
}

fn type_name(ty: &Ty) -> Option<String> {
    match ty {
        Ty::Con(name, _) => Some(name.clone()),
        _ => None,
    }
}

fn written_type_name(ty: &Type) -> Option<String> {
    match ty {
        Type::Option(_) => Some("Option".into()),
        ty => type_last_name(ty),
    }
}

fn to_json(signature: Signature, active: usize, with_offsets: bool) -> Json {
    let Signature { line, params, doc } = signature;
    // These count as UTF-16, whatever the positions do.
    let units = |end: usize| Json::Int(line[..end].encode_utf16().count() as i64);

    let as_json = |p: &Param| {
        let label = match with_offsets {
            true => Json::Array(vec![units(p.at.start), units(p.at.end)]),
            false => Json::Str(line[p.at.clone()].into()),
        };
        Json::Object(vec![("label".into(), label)])
    };
    let params = params.iter().map(as_json).collect();
    let mut fields = vec![("label".into(), Json::Str(line.clone())), ("parameters".into(), Json::Array(params))];

    if let Some(doc) = doc {
        let doc = vec![("kind".into(), Json::Str("markdown".into())), ("value".into(), Json::Str(doc))];
        fields.push(("documentation".into(), Json::Object(doc)));
    }

    Json::Object(vec![
        ("signatures".into(), Json::Array(vec![Json::Object(fields)])),
        ("activeSignature".into(), Json::Int(0)),
        ("activeParameter".into(), Json::Int(active as i64)),
    ])
}
