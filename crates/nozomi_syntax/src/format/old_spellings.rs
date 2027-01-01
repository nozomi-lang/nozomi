//! One pass for each old spelling that a newer one replaced.

use super::view::View;
use super::*;
use crate::parser::capitalised;

/// The modules of the library that Rust has in small letters, or a newcomer writes so.
const LIBRARY: &[&str] = &["Env", "Fs", "Json", "Math", "Net", "Path", "Process", "Random", "Time"];

/// `Status::Pending` is `Status.Pending`, and `fs::read` is `Fs.read`. The name of a crate, and of a
/// module that the file names in small letters, stays as it is.
pub(super) fn path_dots(source: &str) -> String {
    let lexed = lex(source);
    let tokens = &lexed.tokens;
    let text = |i: usize| tokens.get(i).map_or("", |t: &Token| &source[t.range.clone()]);
    let mut edits: Vec<(usize, usize, String)> = Vec::new();

    for i in 0..tokens.len() {
        if text(i) != "::" {
            continue;
        }

        let before = source[..tokens[i].range.start].trim_end_matches([' ', '\t']);
        let start = if before.ends_with('\n') { tokens[i].range.start } else { before.len() };
        let after = &source[tokens[i].range.end..];
        let end = source.len() - after.trim_start_matches([' ', '\t']).len();
        let dot = if text(i + 1) == "<" { "" } else { "." };
        edits.push((start, end, dot.to_string()));

        if i > 0 && is_module(text(i - 1)) && starts_lower(text(i + 1)) {
            let is_whole_path = (i < 2 || !matches!(text(i - 2), "::" | "." | "use")) && text(i + 2) != "::";

            let name = capitalised(text(i - 1));
            let declares =
                |name: &str| source.lines().any(|l| l.strip_prefix("mod ").is_some_and(|m| m.trim() == name));
            let is_known = declares(&name) || LIBRARY.contains(&&*name) && !declares(text(i - 1));

            if is_whole_path && is_known {
                edits.push((tokens[i - 1].range.start, tokens[i - 1].range.end, name));
            }
        }
    }

    apply_edits(source, edits)
}

fn starts_lower(name: &str) -> bool {
    name.starts_with(|c: char| c.is_lowercase())
}

/// `fs`, but not `u32` or `self`.
fn is_module(name: &str) -> bool {
    let is_number = name.starts_with(['i', 'u', 'f']) && name[1..].starts_with(|c: char| c.is_ascii_digit());
    let other = ["usize", "isize", "bool", "char", "str", "self", "super", "crate", "std", "core", "alloc"];
    starts_lower(name) && !is_number && !other.contains(&name)
}

/// `for x in &mut xs` is `for mut x in xs`.
pub(super) fn mutable_loops(source: &str) -> String {
    let view = View::new(source);
    let mut edits = Vec::new();

    for loop_ in view.all(NodeKind::ForStmt) {
        let kids = view.kids(loop_);
        let Some(pattern) = kids.iter().position(|&c| view.is(c, NodeKind::Pattern)) else { continue };
        let Some(&items) = kids.get(pattern + 2) else { continue };
        let name = view.kids(kids[pattern]);
        let borrow = view.kids(items);
        let is_name = name.len() == 1 && view.is(name[0], NodeKind::Token) && view.token(name[0]) != "_";

        if !is_name || !view.is(items, NodeKind::Prefix) || !view.tokens(&borrow).starts_with(&["&", "mut"]) {
            continue;
        }

        let (Some((start, _)), Some(place)) = (view.span(name[0]), borrow.get(2).and_then(|&c| view.span(c))) else {
            continue;
        };

        let from = view.node(borrow[0]).range.start;

        // A comment would have no place to go.
        if source[from..place.0].trim_start_matches(['&', ' ']).trim_end() != "mut" {
            continue;
        }

        if pattern > 0 && view.token(kids[pattern - 1]) != "mut" {
            edits.push((start, start, "mut "));
        }

        edits.push((from, place.0, ""));
    }

    apply_edits(source, edits)
}

/// `return Err e` is `fail e`.
pub(super) fn fail_spelling(source: &str) -> String {
    let view = View::new(source);
    let mut edits = Vec::new();

    for jump in view.all(NodeKind::Jump) {
        let kids = view.kids(jump);
        let [word, err, arg, ..] = kids[..] else { continue };

        if view.token(word) != "return" || !view.is(err, NodeKind::Path) || view.text(err) != "Err" {
            continue;
        }

        if !view.is(arg, NodeKind::Arg) {
            continue;
        }

        let (start, end) = (view.node(word).range.start, view.span(err).unwrap().1);

        if source[start + "return".len()..end].trim() == "Err" {
            edits.push((start, end, "fail"));
        }
    }

    apply_edits(source, edits)
}

/// `#[derive(A, B)]` above a type is `deriving A, B` after its name.
pub(super) fn deriving_spelling(source: &str) -> String {
    let view = View::new(source);
    let mut edits: Vec<(usize, usize, String)> = Vec::new();

    for attribute in view.all(NodeKind::Attribute) {
        let tokens = view.kids(attribute);
        let words = view.tokens(&tokens);
        let ["#", "[", "derive", "(", names @ .., ")", "]"] = &words[..] else { continue };
        let item = view.after(attribute).into_iter().find(|&c| !view.is(c, NodeKind::Attribute));
        let Some(item) = item.filter(|&c| view.is(c, NodeKind::StructItem) || view.is(c, NodeKind::EnumItem)) else {
            continue;
        };
        let (start, end) = (view.node(tokens[0]).range.start, view.node(tokens[tokens.len() - 1]).range.end);
        let line = source[..start].rfind('\n').map_or(0, |i| i + 1);
        let rest = &source[end..];
        let is_own_line = source[line..start].trim().is_empty() && rest.starts_with('\n');

        if !is_own_line || source[start..end].contains("/*") || source[start..end].contains("//") {
            continue;
        }

        // No list after `deriving` has parentheses in it.
        if names.contains(&"(") {
            continue;
        }

        if edits.iter().any(|e| e.0 > end && Some(e.0) == header_end(&view, item)) {
            continue;
        }

        let Some(header) = header_end(&view, item) else { continue };
        let has_some = view.kids(item).iter().any(|&c| view.token(c) == "deriving");
        let names: String = names.iter().map(|w| if *w == "," { ", " } else { w }).collect();
        let names = names.trim_end_matches([',', ' ']);

        if !names.is_empty() {
            let word = if has_some { "," } else { " deriving" };
            edits.push((header, header, format!("{word} {names}")));
        }

        edits.push((line, end + 1, String::new()));
    }

    apply_edits(source, edits)
}

/// Where the first line of a `struct` or `enum` ends, before its lines.
fn header_end(view: &View, item: u32) -> Option<usize> {
    let kids = view.kids(item);
    let is_header = |&&c: &&u32| view.is(c, NodeKind::Token) || view.is(c, NodeKind::Generics);
    kids.iter().take_while(is_header).last().and_then(|&c| view.span(c)).map(|s| s.1)
}

/// A last `Ok ()` after a statement goes: the function ends with it anyway.
/// After a call it stays, since the call could have a result. It also
/// stays where nothing can fail: only a `try` or a `fail` makes it needless.
pub(super) fn needless_ok(source: &str) -> String {
    let view = View::new(source);
    let mut edits = Vec::new();

    for body in view.all(NodeKind::DefBody) {
        let Some(def) = view.parent(body) else { continue };
        let result = view.kids(def).into_iter().find(|&c| view.is(c, NodeKind::TypeAnnot));
        let is_fallible = result.is_some_and(|c| view.text(c).replace(' ', "").starts_with("Result<(),"));
        let block = view.kids(body).into_iter().next().filter(|&c| view.is(c, NodeKind::Block));
        let Some(block) = block.filter(|_| is_fallible) else { continue };
        let statements = view.kids(block);
        let [.., before, ok, unit] = statements[..] else { continue };
        let ends_in_statement = matches!(
            view.node(before).kind,
            NodeKind::ForStmt | NodeKind::WhileStmt | NodeKind::AssignStmt | NodeKind::Jump
        );

        if !ends_in_statement || !can_fail(&view, body) || view.text(ok) != "Ok" || view.text(unit) != "()" {
            continue;
        }

        let (start, end) = (view.span(before).unwrap().1, view.span(unit).unwrap().1);

        if source[start..end].split_whitespace().eq(["Ok", "()"]) {
            edits.push((start, end, ""));
        }
    }

    apply_edits(source, edits)
}

/// Is there a `try` or a `fail` in this body, outside its closures?
fn can_fail(view: &View, body: u32) -> bool {
    let is_function = |id| matches!(view.node(id).kind, NodeKind::Closure | NodeKind::Def | NodeKind::SelectStmt);
    let leaves = |id: u32| view.is(id, NodeKind::Try) || view.tokens(&view.kids(id)).first() == Some(&"fail");
    let kids = view.kids(body);
    kids.into_iter().any(|id| match view.node(id).kind {
        NodeKind::Token => false,
        NodeKind::Try | NodeKind::Jump if leaves(id) => true,
        _ => !is_function(id) && can_fail(view, id),
    })
}
