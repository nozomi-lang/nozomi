//! Writes a program in another way: spaces, lines, brackets that do nothing, and comments in odd
//! places. The parser reads the same in it as before.

use super::Rng;
use nozomi_syntax::lexer::{lex, Lexed, Punct, TokenKind};
use std::path::{Path, PathBuf};

/// What starts a line or a type in another language.
pub const OTHER_WORDS: &[&str] = &[
    "append",
    "auto",
    "char",
    "def",
    "define",
    "double",
    "elif",
    "elsif",
    "export",
    "float",
    "fn",
    "func",
    "import",
    "include",
    "int",
    "interface",
    "long",
    "loop",
    "make",
    "map",
    "print",
    "pub",
    "short",
    "static",
    "string",
    "switch",
    "typedef",
    "unsigned",
    "var",
    "void",
];

/// The programs in these folders of the repository.
pub fn programs(folders: &[&str]) -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let (mut out, mut folders) = (Vec::new(), folders.iter().map(|f| root.join(f)).collect::<Vec<_>>());

    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();

            if path.is_dir() && !path.ends_with("target") {
                folders.push(path);
            } else if path.extension().is_some_and(|e| e == "nz" || e == "nzi") {
                out.push(path);
            }
        }
    }

    // It is about a `()` that does nothing, which `fmt` leaves out.
    out.retain(|path| !path.ends_with("already_called.nz"));
    out.sort();
    out
}

/// What the compiler reads, or nothing if it can't.
pub fn meaning(source: &str) -> Option<String> {
    let (file, errors) = nozomi_syntax::parser::parse_file(source);
    errors.is_empty().then(|| without_places(&format!("{:?}", file.items)))
}

/// `Name { name: "x", span: 12..13 }` without the `12..13`, and without the comments above `main`.
pub fn without_places(tree: &str) -> String {
    let main = tree.split_once("docs: [\"").map(|(before, after)| (before, after.split_once("\"]")));
    let shorter = main.and_then(|(before, after)| Some(format!("{before}docs: []{}", after?.1)));
    let tree = shorter.as_deref().unwrap_or(tree);
    let mut out = String::with_capacity(tree.len());
    let mut rest = tree;

    while let Some(at) = rest.find("..") {
        let (before, after) = (&rest[..at], &rest[at + 2..]);
        let start = before.trim_end_matches(|c: char| c.is_ascii_digit());
        let end = after.trim_start_matches(|c: char| c.is_ascii_digit());

        out.push_str(if start.len() < before.len() && end.len() < after.len() { start } else { before });
        rest = end;
    }

    out + rest
}

/// The spaces between two tokens of a line, or after the last one. What is in an attribute is
/// Rust.
fn spaces(text: &str) -> Vec<std::ops::Range<usize>> {
    let lexed = lex(text);
    let mut found = Vec::new();
    let mut i = 0;

    while i < lexed.tokens.len() {
        if lexed.tokens[i].text(text) == "#" {
            let line = lexed.tokens[i].line;
            i = match matching(&lexed, i + 1) {
                Some(end) => end,
                // `# …` can be a comment of another language.
                None => lexed.tokens.iter().rposition(|t| t.line == line).unwrap_or(i),
            };
        }

        let start = lexed.tokens[i].range.end;
        let rest = &text[start..];
        let end = start + rest.len() - rest.trim_start_matches([' ', '\t']).len();
        let goes_on = !text[end..].starts_with('/') || lexed.tokens.get(i + 1).is_some_and(|t| t.range.start == end);
        found.extend((end > start && goes_on).then_some(start..end));
        i += 1;
    }

    found
}

/// A space that a line doesn't need.
pub fn needless_space(text: &str) -> Option<String> {
    let is_needless = |s: &std::ops::Range<usize>| &text[s.clone()] != " " || text[s.end..].starts_with('\n');
    let space = spaces(text).into_iter().find(is_needless)?;
    let start = text[..space.start].rfind('\n').map_or(0, |at| at + 1);
    text[start..].lines().next().map(String::from)
}

/// The same program with more space wherever there is some.
pub fn wider(rng: &mut Rng, source: &str) -> String {
    let mut text = source.to_string();

    for space in spaces(source).into_iter().rev() {
        text.replace_range(space, ["  ", " ", "\t", "     "][rng.below(4)]);
    }

    text
}

/// The program after many small changes, and the comments that are new in it.
pub fn changed(rng: &mut Rng, source: &str, tries: usize) -> (String, Vec<String>) {
    let mut text = source.to_string();
    let mut comments = Vec::new();
    let Some(wanted) = meaning(source) else { return (text, comments) };

    for i in 0..tries {
        let comment = format!("c{i}c");
        let Some(new) = change(rng, &text, &comment) else { continue };

        if new != text && glued_tuples(&new) <= glued_tuples(&text) && meaning(&new).is_some_and(|m| m == wanted) {
            comments.extend(new.contains(&comment).then_some(comment));
            text = new;
        }
    }

    (text, comments)
}

/// How many tuples touch what is in front of them. The parser takes `f(a, b)` for `f (a, b)`,
/// but `fmt` reads two arguments of another language, which is another program.
fn glued_tuples(text: &str) -> usize {
    let lexed = lex(text);
    let tokens = &lexed.tokens;

    let is_glued = |i: usize| {
        let before = tokens[i - 1].text(text);
        let can_be_called = before.ends_with(|c: char| c.is_alphanumeric() || "_)]?".contains(c));
        tokens[i].text(text) == "(" && tokens[i].touches(&tokens[i - 1]) && can_be_called && holds_comma(&lexed, i)
    };

    (1..tokens.len()).filter(|i| is_glued(*i)).count()
}

/// Whether the bracket at `open` has a comma of its own.
fn holds_comma(lexed: &Lexed, open: usize) -> bool {
    let Some(close) = matching(lexed, open) else { return false };
    let mut at = open + 1;

    while at < close {
        if lexed.tokens[at].kind == TokenKind::Punct(Punct::Comma) {
            return true;
        }

        at = matching(lexed, at).unwrap_or(at) + 1;
    }

    false
}

/// One change, which can be wrong.
pub fn change(rng: &mut Rng, text: &str, comment: &str) -> Option<String> {
    let lexed = lex(text);
    let tokens = &lexed.tokens;
    let i = rng.below(tokens.len().checked_sub(2)?);
    let gap = tokens[i].range.end..tokens[i + 1].range.start;
    let is_blank = text[gap.clone()].trim().is_empty();
    let indent = " ".repeat(lexed.line_indent(&tokens[i]) as usize + 2 * rng.below(4));
    let with = |range: std::ops::Range<usize>, new: &str| {
        let mut out = text.to_string();
        out.replace_range(range, new);
        Some(out)
    };

    // `x.f()` is what other languages write for `x.f`, so `fmt` doesn't take it for a call with `()`.
    let is_unit = tokens[i + 1].text(text) == "(" && tokens[i + 2].text(text) == ")";
    let next = tokens[i + 1].text(text);

    // `...` and `???` are several tokens, but nobody writes a space into them.
    if gap.is_empty() && matches!(next.trim_matches(['.', '?']), "") && next.starts_with(tokens[i].text(text)) {
        return None;
    }

    match rng.below(12) {
        0..=4 if next == "." && in_type_params(&lexed, text, i + 1) => None,
        7 | 8 if in_type_params(&lexed, text, i + 1) => None,
        0 | 1 if is_blank && is_unit => None,
        0 | 1 if is_blank => with(gap, " ".repeat(rng.below(4)).as_str()),
        2 if is_blank => with(gap, &format!("\n{indent}")),
        3 if is_blank => with(gap, &format!(" // {comment}\n{indent}")),
        4 => with(gap.start..gap.start, &format!(" /* {comment} */{}", " ".repeat(rng.below(2)))),
        5 => {
            let line = text[..gap.start].rfind('\n').map_or(0, |at| at + 1);
            let mark = if rng.chance(1, 4) { "///" } else { "//" };
            with(line..line, &format!("{indent}{mark} {comment}\n"))
        }
        6 => {
            let end = text[gap.start..].find('\n')? + gap.start;
            with(end..end, if rng.chance(1, 2) { "\n" } else { "  // " }).map(|out| match out.get(end..end + 5) {
                Some("  // ") => out[..end + 5].to_string() + comment + &out[end + 5..],
                _ => out,
            })
        }
        7 | 8 => {
            let last = closing(&lexed, i + 1, rng)?;
            let (start, end) = (tokens[i + 1].range.start, tokens[last].range.end);
            let inside = &text[start..end];
            // `f(x)`
            let start = if is_blank && rng.chance(1, 2) { gap.start } else { start };
            let pad = if rng.chance(1, 4) { " " } else { "" };
            with(start..end, &format!("({pad}{inside}{pad})"))
        }
        9 | 10 => {
            let open = tokens.iter().skip(i).position(|t| t.kind == TokenKind::Punct(Punct::LParen))? + i;
            let close = matching(&lexed, open)?;
            let inside = &text[tokens[open].range.end..tokens[close].range.start];
            let is_glued = open > 0 && tokens[open].touches(&tokens[open - 1]);
            let space = if is_glued { " " } else { "" };
            with(tokens[open].range.start..tokens[close].range.end, &format!("{space}{inside}"))
        }
        11 => {
            let is_close =
                |k: &TokenKind| matches!(k, TokenKind::Punct(Punct::RBracket | Punct::RParen | Punct::RBrace));
            is_close(&tokens[i + 1].kind).then(|| with(gap.start..gap.start, ","))?
        }
        _ => None,
    }
}

/// Is the token at `at` in the `<T: Named>` of a new function or type, or before the `=` in the first
/// line of a trait or of a `type`? Names stand there, and no brackets around them.
fn in_type_params(lexed: &Lexed, text: &str, at: usize) -> bool {
    let word = |i: usize| lexed.tokens.get(i).map_or("", |t| t.text(text));
    let starts = |i: &usize| matches!(word(*i), "let" | "and" | "val" | "struct" | "enum" | "trait" | "impl" | "type");
    let Some(start) = (0..at).rev().find(starts) else { return false };

    if matches!(word(start), "trait" | "type") {
        return !(start..at).any(|i| word(i) == "=");
    }

    let Some(open) = (start + 1..at).take(4).find(|i| word(*i) == "<") else { return false };
    let mut depth = 0;

    for i in open..at {
        depth += i32::from(word(i) == "<") - i32::from(word(i) == ">");

        if depth == 0 {
            return false;
        }
    }

    true
}

/// The token that ends a part which starts at `first`: one, or several with whole brackets.
fn closing(lexed: &Lexed, first: usize, rng: &mut Rng) -> Option<usize> {
    let mut last = first;

    for _ in 0..rng.below(5) + 1 {
        last = matching(lexed, last).unwrap_or(last);

        if rng.chance(1, 3) || last + 2 >= lexed.tokens.len() {
            break;
        }

        last += 1;
    }

    Some(matching(lexed, last).unwrap_or(last))
}

/// Where the bracket closes that opens here.
fn matching(lexed: &Lexed, open: usize) -> Option<usize> {
    let mut depth = 0;

    for (i, token) in lexed.tokens.iter().enumerate().skip(open) {
        depth += match token.kind {
            TokenKind::Punct(Punct::LParen | Punct::LBracket | Punct::LBrace) => 1,
            TokenKind::Punct(Punct::RParen | Punct::RBracket | Punct::RBrace) => -1,
            _ => 0,
        };

        if depth <= 0 {
            return (i > open).then_some(i);
        }
    }

    None
}

/// The names that a `let` or a `fun` gives, and those with a type.
pub fn names(source: &str) -> Vec<&str> {
    let lexed = lex(source);
    let words: Vec<&str> = lexed.tokens.iter().map(|t| t.text(source)).collect();
    let is_name = |word: &str| word.len() > 1 && word.chars().all(|c| c.is_ascii_lowercase() || c == '_');
    let is_new = |w: &&[&str]| matches!(w[0], "let" | "fun") && w[1] != "rec" && w[1] != "mut" || w[2] == ":";
    let mut names: Vec<&str> = words.windows(3).filter(is_new).map(|w| w[1]).filter(|word| is_name(word)).collect();
    names.retain(|name| !matches!(*name, "self" | "main" | "async" | "true" | "false"));
    names.sort();
    names.dedup();
    names
}

pub fn renamed(source: &str, name: &str, new: &str) -> String {
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let (mut out, mut at) = (String::new(), 0);

    for (start, _) in source.match_indices(name) {
        let end = start + name.len();

        if start >= at && !source[..start].ends_with(is_word) && !source[end..].starts_with(is_word) {
            out += &source[at..start];
            out += new;
            at = end;
        }
    }

    out + &source[at..]
}
