//! `textDocument/completion`: what can be written at the cursor.
//!
//! The line at the cursor is rarely finished, so the program is checked with a
//! stand-in for the word there, and what surrounds that says what fits.

use crate::lsp::hover::format_builtin_val;
use crate::lsp::nav::{
    behind, doc_above, doc_comment, find_source_file, find_variant_span, format_fn_val, has_items, is_cursor,
    resolve_at, self_type, types_of, vals_of_param, Fields, LocalEntry, Place, Resolved, SymbolIndex, TypeFormatter,
    CURSOR,
};
use crate::lsp::position::{LineIndex, PositionEncoding};
use crate::lsp::references::is_in_hole;
use crate::lsp::signature::labels_left;
use crate::lsp::std_cache::StdCache;
use crate::lsp::usual;
use nozomi_compiler::ast::*;
use nozomi_compiler::build::{self, Analysis};
use nozomi_compiler::builtins::steps::{gives_steps, is_of_chain};
use nozomi_compiler::builtins::PRELUDE;
use nozomi_compiler::check::{builtin_members, changes_builtin, traits_by_hand, Ty, DERIVABLE, ORDERINGS, STD_TRAITS};
use nozomi_compiler::eval::type_last_name;
use nozomi_compiler::json::Json;
use nozomi_compiler::link::shared_names::{is_of_trait, without_traits};
use nozomi_compiler::link::{self, short_name, ModuleScope, UseTarget};
use nozomi_compiler::program::main_file_with;
use nozomi_compiler::rust_crates::{is_by_use, with_all_methods_of};
use nozomi_syntax::lexer::{lex, Keyword, Lexed, TokenKind};
use nozomi_syntax::parser::is_made_up;
use nozomi_syntax::table::{HashMap, HashSet, New};
use std::path::{Path, PathBuf};

// The numbers of `CompletionItemKind`.
const METHOD: i64 = 2;
const FUNCTION: i64 = 3;
const FIELD: i64 = 5;
const VARIABLE: i64 = 6;
const TRAIT: i64 = 8;
const MODULE: i64 = 9;
const ENUM: i64 = 13;
const KEYWORD: i64 = 14;
const VARIANT: i64 = 20;
const CONSTANT: i64 = 21;
const STRUCT: i64 = 22;

pub const BUILT_IN_TYPES: &[&str] = &[
    "Vector", "Map", "String", "Option", "Result", "Range", "Lazy", "Atomic", "Ptr", "Task", "Io", "bool", "char",
    "u8", "u16", "u32", "u64", "u128", "usize", "i8", "i16", "i32", "i64", "i128", "isize", "f32", "f64", "Error",
];

pub const KEYWORDS: &[&str] = &[
    "let", "rec", "mut", "and", "use", "mod", "struct", "enum", "trait", "impl", "const", "type", "match", "with",
    "when", "if", "then", "else", "for", "while", "in", "par", "fun", "function", "return", "continue", "break",
    "default", "extern", "fail", "move", "unsafe", "async", "await", "try", "true", "false", "val", "select",
];

/// The words that most lines start with.
const STARTS: &[&str] = &[
    "let", "if", "for", "while", "match", "return", "break", "continue", "use", "mod", "struct", "enum", "trait",
    "impl", "const", "type", "val", "fail", "try",
];

/// Methods that need not be written: a loop takes the values themselves.
const NEEDLESS: &[&str] = &["iter", "collect", "count"];

fn is_type(item: &Item) -> bool {
    [STRUCT, ENUM].contains(&item.kind)
}

#[derive(Clone)]
struct Item {
    label: String,
    kind: i64,
    /// The type, or the `val` line.
    detail: Option<String>,
    doc: Option<String>,
    /// What is nearest comes first.
    rank: u8,
    /// The place among those with the same rank, or how usual the name is.
    order: Order,
}

#[derive(Clone, Copy)]
enum Order {
    /// As the program declares them.
    At(usize),
    /// After a dot.
    UsualMember,
    UsualWord,
}

/// One after the other, as they are here.
fn in_order(items: impl Iterator<Item = Item>) -> impl Iterator<Item = Item> {
    items.enumerate().map(|(i, item)| Item { order: Order::At(i), ..item })
}

pub fn complete(
    path: &Path,
    text: &str,
    offset: usize,
    open: &HashMap<PathBuf, String>,
    std_cache: &StdCache,
    encoding: PositionEncoding,
) -> Vec<Json> {
    let is_part = |c: char| c.is_alphanumeric() || c == '_';
    let start = text[..offset].trim_end_matches(is_part).len();
    let end = offset + text[offset..].len() - text[offset..].trim_start_matches(is_part).len();

    let lexed = lex(text);

    if text[start..].starts_with(|c: char| c.is_ascii_digit()) || is_quiet(text, &lexed, start) {
        return Vec::new();
    }

    let line = text[..start].rfind('\n').map_or(0, |i| i + 1);
    let tokens = &lexed.tokens[..lexed.tokens.partition_point(|t| t.range.start < start)];
    let words: Vec<&str> = tokens.iter().filter(|t| t.range.start >= line).map(|t| &text[t.range.clone()]).collect();
    // `default val area : …` is like the same without the first word.
    let words = match &words[..] {
        ["default" | "ignorable", rest @ ..] => rest,
        all => all,
    };

    let above = head_above(text, line);
    let head = first_word(above);

    if is_new_name(head, words) {
        return Vec::new();
    }

    let (mut items, is_all) = match head {
        "enum" => Default::default(),
        _ => of_language(words, text[line..].starts_with(' ')),
    };
    items.retain(|i| i.label.starts_with(&text[start..offset]));
    // `let Point { x, y } = …` starts with a type. Before there is more, it can still be a `Some`.
    let has_more = text[offset..].lines().next().is_some_and(|rest| !rest.is_empty());
    let is_of_type = words.last() == Some(&"let") && is_capital(&text[start..offset]) && (items.is_empty() || has_more);

    if let Some(path_before) = text[line..start].trim_start().strip_prefix("use ") {
        let before = path_before.trim();
        items.extend(after_use(before));

        // `Crate.Shapes.`, and `Crate.Shapes.{Circle, `.
        let of = before.split('{').next().and_then(|of| of.strip_suffix('.'));

        if let Some(of) = of.filter(|of| items.is_empty() && !of.starts_with("Rust")) {
            items.extend(in_module(path, text, line, of, open, std_cache));
        }
    } else if words == ["mod"] {
        items.extend(files_beside(path));
    }

    if items.is_empty() && !is_all || is_of_type || words.first().is_some_and(|w| *w == "val") {
        items.extend(at_cursor(path, text, line, start..end, open, std_cache));
    }

    // `f` is for a `for` there, and seldom for a name that the program has.
    if words.is_empty() && start < offset {
        let starts = items.iter_mut().filter(|i| i.kind == KEYWORD && STARTS.contains(&i.label.as_str()));
        starts.for_each(|i| i.rank = 0);
    }

    // Each program needs one.
    let is_main = || main_file_with(path, open).is_none_or(|main| main == path);
    let has_main = || text.lines().any(|l| l.starts_with("let main") || l.starts_with("let async main"));

    if words == ["let"] && !text[line..].starts_with(' ') && "main".starts_with(&text[start..offset]) {
        let main =
            || Item { label: "main".into(), kind: FUNCTION, detail: None, doc: None, rank: 0, order: Order::At(0) };
        items.iter_mut().for_each(|i| i.order = Order::At(1));
        items.extend((!has_main() && is_main()).then(main));
    }

    // No module of the library has a trait.
    let has_traits = |i: &Item| i.kind == TRAIT || i.kind == MODULE && i.rank < 4;
    let type_of_program =
        |name: &str| Item { label: name.into(), kind: STRUCT, detail: None, doc: None, rank: 1, order: Order::At(0) };
    let of_language = |tr: &'static str| Item {
        label: tr.into(),
        kind: TRAIT,
        detail: None,
        doc: None,
        rank: 4,
        order: Order::At(0),
    };

    if words.last() == Some(&"dyn") {
        items.retain(has_traits);
        items.extend(["Debug", "Display"].map(of_language));
    } else if takes_trait(words) {
        items.retain(|i| has_traits(i) && !words.contains(&i.label.as_str()));
        items.extend(STD_TRAITS.iter().filter(|tr| !words.contains(tr)).map(|tr| of_language(tr)));
    } else if matches!(words[..], ["impl"] | ["impl", .., "." | ">"]) {
        // A type gets methods where it is declared, so none of the library fits.
        let has_type = text[end..].lines().next().is_some_and(|rest| rest.contains(" for "));
        items.retain(|i| has_traits(i) || !has_type && is_type(i) && i.rank < 4 && i.label != "Self");

        if words.last() != Some(&".") {
            items.extend(traits_by_hand().map(of_language));
        }
    } else if words.first() == Some(&"impl") || is_in_type(words) || is_in_declared_type(head, words) {
        let is_word = |i: &Item| i.kind == KEYWORD && ["self", "mut", "for"].contains(&i.label.as_str());
        items.retain(|i| is_type(i) && i.label != "Self" || i.kind == MODULE || is_word(i));

        items.extend(own_types(text, line, start).into_iter().map(type_of_program));
        items.extend(["impl", "trait"].contains(&head).then(|| type_of_program("Self")));
    } else if words.last() != Some(&".") && is_capital(&text[start..offset]) {
        // `T.name` is a value.
        items.extend(own_types(text, line, start).into_iter().map(type_of_program));
    }

    let lines = LineIndex::new(text);
    let range = lines.span_to_range(&(start..offset), encoding).to_json();
    let mut seen = HashSet::new();
    items.into_iter().filter(|i| seen.insert(i.label.clone())).map(|i| to_json(i, &range)).collect()
}

/// Is this in a comment, a text or a number?
fn is_quiet(text: &str, lexed: &Lexed, start: usize) -> bool {
    if lexed.trivia.iter().any(|t| t.kind.is_comment() && t.range.start < start && start <= t.range.end) {
        return true;
    }

    let tokens = &lexed.tokens;
    let next = tokens.partition_point(|t| t.range.start < start);
    let Some(before) = next.checked_sub(1).map(|i| &tokens[i]) else { return false };

    if before.kind == TokenKind::Literal {
        if start < before.range.end {
            return !is_in_hole(&text[before.range.clone()], start - before.range.start);
        }

        return start == before.range.end;
    }

    // `1.` is the beginning of a number, but a text has methods, and so has the `pair.1` of a tuple.
    if &text[before.range.clone()] == "." && next >= 2 {
        let base = &tokens[next - 2];
        let is_number = text[base.range.clone()].starts_with(|c: char| c.is_ascii_digit());
        let is_part = text[..base.range.start].ends_with('.') && !text[..base.range.start].ends_with("..");
        return base.range.end == before.range.start && is_number && !is_part;
    }

    false
}

/// What the language itself has after these words of a line, such as `mut` or `Some` after `let`.
/// Is that all that fits there, because the program has only a new name to add?
fn of_language(before: &[&str], is_indented: bool) -> (Vec<Item>, bool) {
    let some = |labels: &[&str], kind: i64| {
        let items = labels.iter().map(|l| Item {
            label: l.to_string(),
            kind,
            detail: None,
            doc: None,
            rank: 0,
            order: Order::At(0),
        });
        items.collect::<Vec<_>>()
    };
    let words = |labels: &[&str]| some(labels, KEYWORD);
    let variants = || some(&["Some", "Ok", "Err"], VARIANT);

    let is_name = |w: &str| w.starts_with(|c: char| c.is_alphabetic() || c == '_') && Keyword::of(w).is_none();
    let is_whole = |w: &str| is_name(w) || w.starts_with(|c| ")]}>\"0123456789".contains(c));

    match before {
        ["struct" | "enum", _, .., last] if before.contains(&"deriving") => {
            let is_new = |tr: &&str| !before.contains(tr);
            let traits: Vec<&str> = DERIVABLE.into_iter().filter(is_new).collect();
            (some(&traits, TRAIT), ["deriving", ","].contains(last))
        }
        ["struct" | "enum", .., last] if is_whole(last) => (words(&["deriving"]), true),

        ["let"] => ([words(&["mut", "async", "rec"]), variants()].concat(), true),
        [.., "let"] => (variants(), true),
        ["let", name] | ["let", "async", name] if is_indented && is_name(name) => (words(&["self"]), true),
        ["let", name, "&"] | ["let", "async", name, "&"] if is_name(name) => (words(&["mut", "self"]), true),
        ["let", name, "&", "mut"] | ["let", "async", name, "&", "mut"] if is_name(name) => (words(&["self"]), true),
        // The parameters of a function.
        ["let", head @ ..] if is_name(head[0]) && !before.contains(&"=") && !is_in_type(before) => {
            let is_open = head.ends_with(&["("]) || head.ends_with(&[")"]) || head.ends_with(&["~"]);
            (Vec::new(), is_open || head.iter().all(|w| is_name(w)))
        }
        ["val", .., "&"] => (words(&["mut", "self"]), false),
        ["val", .., "&", "mut"] => (words(&["self"]), false),

        ["impl", .., "for"] => (Vec::new(), false),
        ["impl", name] if is_name(name) => (words(&["for"]), true),
        [.., "for"] => (words(&["mut"]), true),
        ["for", .., last] | ["par", "for", .., last] if !before.contains(&"in") && is_whole(last) => {
            (words(&["in"]), true)
        }
        ["|", .., last] if !before.contains(&"->") && !before.contains(&"when") && is_whole(last) => {
            (words(&["when", "as"]), false)
        }

        // `&mut …`, and `*mut …` in a type.
        [.., "&" | "*", "mut"] | [.., "*", "const"] => (Vec::new(), false),
        [.., "rec" | "mut" | "struct" | "enum" | "trait" | "const" | "type" | "val" | "fun" | "and"] => {
            (Vec::new(), true)
        }
        _ => (Vec::new(), false),
    }
}

/// What `mod` can name: `Order` for the file `order.nz` in this folder.
fn files_beside(path: &Path) -> Vec<Item> {
    let own = path.file_stem().unwrap_or_default().to_string_lossy();
    let folder = path.parent().and_then(|folder| std::fs::read_dir(folder).ok());

    let modules = folder.into_iter().flatten().flatten().filter_map(|entry| {
        let file = entry.file_name().into_string().ok()?;
        let name = file.strip_suffix(".nz").filter(|name| *name != own && *name != "main")?;
        let is_name = name.starts_with(|c: char| c.is_ascii_lowercase()) && !name.contains(['.', '-']);
        let parts = name.split('_').map(|part| part[..1.min(part.len())].to_uppercase() + part.get(1..).unwrap_or(""));
        is_name.then(|| Item {
            label: parts.collect(),
            kind: MODULE,
            detail: None,
            doc: None,
            rank: 0,
            order: Order::At(0),
        })
    });
    modules.collect()
}

/// Do the words of a line end within the type of a parameter, or in what a function returns?
fn is_in_type(before: &[&str]) -> bool {
    let is_head = ["let", "val"].iter().any(|w| before.first() == Some(w));
    let mut open = Vec::new();
    // How many brackets were open at the last `:`.
    let mut colon = None;

    for word in before {
        match *word {
            "(" | "[" | "{" => open.push(*word),
            ")" | "]" | "}" => {
                open.pop();
                colon = colon.filter(|at| *at <= open.len());
            }
            // `let Point { x: a, …` has a name there.
            ":" if open.last() == Some(&"{") => {}
            ":" => colon = Some(open.len()),
            // After the head there is the value.
            "=" if open.is_empty() => return false,
            "=" => colon = None,
            _ => {}
        }
    }

    is_head && colon.is_some() && before.last() != Some(&".")
}

/// The line that this one belongs to: `enum Status` for `  | Left u32`.
fn head_above(text: &str, line: usize) -> &str {
    let is_head = |l: &&str| l.starts_with(|c: char| !c.is_whitespace() && c != '/');
    let is_within = text[line..].starts_with(' ');
    text[..line].lines().rev().find(is_head).filter(|_| is_within).unwrap_or("")
}

fn first_word(line: &str) -> &str {
    line.split(|c: char| !c.is_alphabetic()).next().unwrap_or("")
}

/// Does the program give a new name here: a field or a variant of a type?
fn is_new_name(head: &str, before: &[&str]) -> bool {
    match (head, before) {
        ("struct", []) | ("enum", ["|"]) => true,
        ("enum", ["|", .., last]) => {
            let count = |w: &str| before.iter().filter(|b| **b == w).count();
            count("{") > count("}") && ["{", ","].contains(last) && count("<") <= count(">")
        }
        _ => false,
    }
}

/// Is this after the `:` of a field, in the values of a variant or after `type Item =`?
fn is_in_declared_type(head: &str, before: &[&str]) -> bool {
    let is_type = match before {
        ["type", .., _] => before.contains(&"="),
        ["|", _, ..] => head == "enum",
        _ => head == "struct" && before.contains(&":"),
    };
    is_type && before.last() != Some(&".")
}

fn is_capital(word: &str) -> bool {
    word.starts_with(char::is_uppercase)
}

/// Where the last `let` of a text starts, and not the end of `of_let (x: u32)`.
fn last_let(text: &str) -> Option<usize> {
    let is_word = |at: &usize| !text[..*at].ends_with(|c: char| c.is_alphanumeric() || c == '_');
    text.rmatch_indices("let ").map(|found| found.0).find(is_word)
}

/// Is the end of this part of a line in a pattern: of an arm, or after a `let`?
fn is_in_pattern(before: &str) -> bool {
    if before.trim_start().starts_with('|') {
        return !before.contains("->") && !before.contains(" when ");
    }

    // `let (a, b): (u8, …` has its type there.
    let has_type = |pattern: &str| {
        let mut open = 0;
        pattern.chars().any(|c| {
            open += i32::from("([{".contains(c)) - i32::from(")]}".contains(c));
            c == ':' && open == 0
        })
    };

    let after_let = last_let(before).map(|at| &before[at + 4..]);
    after_let.is_some_and(|p| {
        !p.contains('=') && !has_type(p) && (p.is_empty() || p.starts_with(['(', '.', '[']) || is_capital(p))
    })
}

/// Do the words of a line end where a trait has to be: after `T:` in `let largest<T: Ord + …`,
/// or after `trait Shape:`?
fn takes_trait(before: &[&str]) -> bool {
    let is_after = |w: &str| matches!(w, ":" | "+");

    match before {
        ["trait", _, ":", ..] => before.last().is_some_and(|w| is_after(w)),
        ["let" | "val" | "struct" | "enum" | "trait" | "impl", .., last] if is_after(last) => {
            let bounds = before.iter().rposition(|w| *w == "<").map(|open| &before[open..]);
            bounds.is_some_and(|b| b.iter().all(|w| !matches!(*w, ">" | "=" | "(")))
        }
        _ => false,
    }
}

/// The type parameters at this place: of this line, and of each one around it.
fn own_types(text: &str, line: usize, at: usize) -> Vec<&str> {
    let depth = |line: &str| line.len() - line.trim_start().len();
    let mut names = parameters(&text[line..at]);
    let mut inside = depth(text[line..].lines().next().unwrap_or(""));

    for above in text[..line].lines().rev().filter(|l| !l.trim().is_empty()) {
        if depth(above) < inside {
            inside = depth(above);
            names.extend(parameters(above));
        }
    }

    names
}

/// The `T` of `let largest<T: Ord> (a: &…`.
fn parameters(line: &str) -> Vec<&str> {
    let tokens = lex(line).tokens;
    let head: Vec<&str> = tokens.iter().map(|t| &line[t.range.clone()]).collect();
    let Some(start) = head.iter().position(|w| *w == "<").filter(|i| *i <= 3) else { return Vec::new() };
    let part = head[start..].iter().take_while(|w| **w != "(").collect::<Vec<_>>();
    let names = part.windows(2).filter(|w| [&"<", &","].contains(&w[0]) && w[1].starts_with(char::is_uppercase));
    names.map(|w| *w[1]).collect()
}

/// The brackets that this part of a line leaves open: `)` for `Some (a, `.
fn closing(part: &str) -> String {
    let lexed = lex(part);
    let mut open = Vec::new();

    for token in &lexed.tokens {
        match &part[token.range.clone()] {
            "(" => open.push(')'),
            "[" => open.push(']'),
            "{" => open.push('}'),
            ")" | "]" | "}" => _ = open.pop(),
            _ => {}
        }
    }

    open.iter().rev().collect()
}

fn needs_use(module: &str) -> bool {
    !link::library_names().any(|name| name == (module, None))
}

/// `use Nozomi.…`
fn after_use(before: &str) -> Vec<Item> {
    let module =
        |name: &str| Item { label: name.into(), kind: MODULE, detail: None, doc: None, rank: 1, order: Order::At(0) };

    match before {
        "" => ["Crate", "Nozomi", "Rust"].map(module).into(),
        // `Json` is there without a `use`, and only `Json.Value` needs one.
        "Nozomi." => {
            let all = link::library_modules();
            all.map(|name| Item { rank: if needs_use(name) { 1 } else { 4 }, ..module(name) }).collect()
        }
        _ => Vec::new(),
    }
}

/// What a `use` can take out of the module `of`: `Crate`, `Crate.Shapes` or `Nozomi.Json`.
fn in_module(
    path: &Path,
    text: &str,
    line: usize,
    of: &str,
    open: &HashMap<PathBuf, String>,
    std_cache: &StdCache,
) -> Vec<Item> {
    let rest = text[line..].find('\n').map_or("", |i| &text[line + i..]);
    let whole = if of == "Crate" { String::new() } else { format!("use {of}") };
    let source = format!("{}{whole}{rest}", &text[..line]);
    let mut files = open.clone();
    files.insert(path.to_path_buf(), source.clone());

    let analysis = build::analyze_while(&path.to_string_lossy(), &source, &files, || false);
    let idx = SymbolIndex::build(&analysis.file);
    let Some((file, _)) = find_source_file(&analysis, path, std_cache) else { return Vec::new() };
    let finder = Finder::new(&analysis, &idx, file.start + line);

    let name = of.strip_prefix("Crate").or(of.strip_prefix("Nozomi")).unwrap_or(of).trim_start_matches('.');
    let is_own = |m: &&ModuleScope| !analysis.file.library.iter().any(|part| part.contains(&m.range.start));
    let inside = analysis.module_scopes.iter().filter(is_own).filter_map(|m| match name {
        "" => Some(m.name.as_str()),
        _ => m.name.strip_prefix(name)?.strip_prefix('.'),
    });
    let modules = inside.filter(|m| !m.is_empty() && *m != "Main" && !m.contains('.'));
    let mut items: Vec<Item> = modules.map(|m| finder.simple(m, MODULE, 1)).collect();

    // What the main file has is for the other files.
    if !name.is_empty() || finder.scope.is_some_and(|s| !matches!(s.name.as_str(), "" | "Main")) {
        items.extend(finder.items_in(name, None));
    }
    items
}

fn at_cursor(
    path: &Path,
    text: &str,
    line: usize,
    word: Span,
    open: &HashMap<PathBuf, String>,
    std_cache: &StdCache,
) -> Vec<Item> {
    let before = &text[..word.start];
    let is_member = before.ends_with('.') && !before.ends_with("..");
    // Not for `(.Left` and `[.Left`.
    let has_base =
        is_member && before[..before.len() - 1].ends_with(|c: char| c.is_alphanumeric() || "_)]}>\"'?".contains(c));
    // A variant starts with a capital, and a field or a method doesn't.
    let variant = CURSOR[..1].to_uppercase() + &CURSOR[1..];
    let is_pattern = !is_member && first_word(head_above(text, line)) != "enum" && is_in_pattern(&before[line..]);
    let is_capital = is_capital(&text[word.clone()]);
    let mut tries = Vec::new();

    let is_step = before.trim_end_matches('.').trim_end().ends_with("|>");

    if is_member && !has_base && !is_step || is_pattern && is_capital {
        tries.push(format!("{before}{variant}{}", &text[word.end..]));
    }

    tries.push(format!("{before}{CURSOR}{}", &text[word.end..]));

    // `if order.` has no `then` yet: what is before the dot can stand alone.
    if has_base {
        let base = chain_before(before);
        let indent = text[line..].len() - text[line..].trim_start_matches(' ').len();
        let rest = text[word.end..].find('\n').map_or("", |i| &text[word.end + i..]);
        tries.push(format!("{}{}{base}{CURSOR}{rest}", &text[..line], " ".repeat(indent)));
    }

    // An arm that isn't finished: `| .Left`.
    let rest = &text[word.end..];
    let rest_of_line = rest.lines().next().unwrap_or("");

    let is_arm = text[line..].trim_start().starts_with('|') && !text[line..].lines().next().unwrap().contains("->");
    // `let Some (.Left`, before its value.
    let pattern = last_let(&before[line..]).filter(|at| !before[line + at..].contains('='));
    let is_let = is_member && !has_base && pattern.is_some() && !rest_of_line.contains('=');

    if is_arm || is_let {
        let word = if is_member && !has_base || is_capital { &variant } else { CURSOR };
        let closing = closing(&format!("{}{rest_of_line}", &before[line..]));
        let is_if = before[line..].trim_start().starts_with("if ") || before[line..].contains("else if ");

        let end = match (is_arm, is_if) {
            (true, _) => " -> ...",
            (_, true) => " = ... then ...",
            _ => " = ...",
        };
        tries.insert(0, format!("{before}{word}{rest_of_line}{closing}{end}{}", &rest[rest_of_line.len()..]));
    }

    let mut items = Vec::new();

    let look = |source: &str, types: Vec<String>, items: &mut Vec<Item>| -> Option<Vec<String>> {
        let mut files = open.clone();
        files.insert(path.to_path_buf(), source.to_string());
        let check = || build::analyze_while(&path.to_string_lossy(), source, &files, || false);
        let analysis = with_all_methods_of(types, check);
        let idx = SymbolIndex::build(&analysis.file);
        let (file, checked) = find_source_file(&analysis, path, std_cache)?;
        let at = checked.to_ascii_lowercase().find(CURSOR)?;
        let finder = Finder::new(&analysis, &idx, file.start + at);
        let mut of_crates = Vec::new();

        if before.ends_with('~') {
            let labels = labels_left(&analysis, path, checked, at + CURSOR.len(), std_cache);
            let named =
                |(name, about): (String, String)| Item { detail: Some(about), ..finder.simple(&name, VARIABLE, 0) };
            items.extend(in_order(labels.into_iter().map(named)));
            return None;
        }

        match resolve_at(&analysis, &idx, path, at, std_cache) {
            Some(Resolved::Cursor { place, locals }) => {
                of_crates = finder.crate_types(&place);
                let place = match place {
                    Place::Variant(of) if is_pattern => Place::Pattern(of.map(|of| Ty::Con(of, Vec::new()))),
                    place => place,
                };
                let is_first = is_pattern && (is_capital || before.trim_end().ends_with(['|', '(', ',']));

                if let (Place::Pattern(ty), true) = (&place, is_first) {
                    items.extend(finder.paths_to(ty.as_ref(), is_capital));
                }

                items.extend(finder.fitting(place, &locals, is_first));

                // What no other arm takes comes first.
                let written = before[line..].trim_start();

                if written.starts_with('|') && !["(", "[", "->", " when "].iter().any(|s| written.contains(s)) {
                    let taken = taken_variants(text, line);
                    let is_taken =
                        |i: &&mut Item| i.kind == VARIANT && taken.contains(&i.label.trim_start_matches('.'));
                    items.iter_mut().filter(is_taken).for_each(|i| i.rank = 1);
                }
            }
            _ if is_pattern => {}
            _ if has_base => {
                if let Some(base) = chain_before(before).strip_suffix('.') {
                    items.extend(finder.of_item(base));
                    // `Self.Item`
                    let types =
                        types_of(&analysis, &idx, base, file.start + at).into_iter().map(|def| def.name.as_str());
                    let of_language = has_items(&analysis, base, file.start + at).then_some("Item");
                    items.extend(types.chain(of_language).map(|name| finder.simple(name, STRUCT, 0)));
                }
            }
            _ if !is_member => {
                items.extend(finder.types_in(before));
                items.extend(finder.names(&[]));
                let before = before.trim_end();

                let before = before.strip_suffix("mut").filter(|b| b.ends_with('&')).unwrap_or(before);
                let is_borrowed = before.ends_with('&') && !text[..word.start].trim_end().ends_with("mut");
                let before = before.trim_end_matches('&').trim_end();

                if before.ends_with([':', '<']) || before.ends_with("->") {
                    items.retain(|i| [STRUCT, ENUM, TRAIT, MODULE].contains(&i.kind));
                    items.extend(is_borrowed.then(|| finder.simple("mut", KEYWORD, 0)));
                }
            }
            _ => {}
        }

        Some(of_crates)
    };

    for source in tries {
        let of_crates = look(&source, Vec::new(), &mut items).unwrap_or_default();

        if !of_crates.is_empty() {
            look(&source, of_crates, &mut items);
        }

        if !items.is_empty() && (has_base || !is_member) {
            break;
        }
    }

    items
}

/// The variants that the other arms of a `match` take whole: `| .Left n ->`, but not `| .Left 1 ->`.
fn taken_variants(text: &str, line: usize) -> Vec<&str> {
    let depth = |line: &str| line.len() - line.trim_start().len();
    let end = text[line..].find('\n').map_or(text.len(), |i| line + i);
    let own = depth(&text[line..end]);
    // The arms are on lines of this depth, with what they do below them.
    let is_within =
        move |l: &&str| l.trim().is_empty() || depth(l) > own || depth(l) == own && l.trim_start().starts_with('|');
    let above = text[..line].lines().rev().take_while(is_within);
    let below = text[end..].lines().skip(1).take_while(is_within);

    let arms = above.chain(below).filter(|l| depth(l) == own).filter_map(|l| l.split_once("->"));
    let patterns = arms.filter(|(pattern, _)| !pattern.contains(" when ")).flat_map(|(pattern, _)| pattern.split('|'));

    let taken = patterns.filter_map(|pattern| {
        let (name, rest) = pattern.trim().split_once(' ').unwrap_or((pattern.trim(), ""));
        let is_any = !rest.contains(|c: char| c.is_ascii_digit() || c.is_uppercase() || "\"'.[".contains(c));
        is_any.then_some(name.trim_start_matches('.'))
    });
    taken.collect()
}

/// The `order.lines[0].` at the end of a text.
fn chain_before(text: &str) -> &str {
    let mut start = text.len();
    let mut open = 0;

    for (i, c) in text.char_indices().rev() {
        match c {
            ')' | ']' => open += 1,
            '(' | '[' if open == 0 => break,
            '(' | '[' => open -= 1,
            '\n' => break,
            _ if open > 0 || c.is_alphanumeric() || c == '_' || c == '.' => {}
            _ => break,
        }

        start = i;
    }

    text[start..].trim_start_matches("..")
}

struct Finder<'a> {
    analysis: &'a Analysis,
    idx: &'a SymbolIndex<'a>,
    scope: Option<&'a ModuleScope>,
    at: usize,
}

impl<'a> Finder<'a> {
    fn new(analysis: &'a Analysis, idx: &'a SymbolIndex<'a>, at: usize) -> Self {
        let is_around = |range: &Span| range.contains(&at);
        let is_in = |s: &&ModuleScope| is_around(&s.range) || s.interface_range.as_ref().is_some_and(is_around);
        let scope = analysis.module_scopes.iter().find(is_in);
        Finder { analysis, idx, scope, at }
    }

    fn fitting(&self, place: Place, locals: &[LocalEntry<'a>], is_pattern: bool) -> Vec<Item> {
        match place {
            Place::Name => self.names(locals),
            Place::MemberOf(t) => self.members(&t),
            Place::ItemOf(name) => self.of_item(&name),
            // `Order { total }` needs a variable of that name too, so nothing else fits.
            Place::FieldOf(name, variant, others) => {
                let mut items = match variant.and_then(|variant| self.variant(&name, &variant)) {
                    Some(fields) => self.shown_fields(fields, None),
                    None => self.fields(&name, None),
                };
                items.retain(|i| !others.contains(&i.label));
                items
            }
            Place::Variant(Some(of)) => self.variants(Some(&of), ""),
            // `trains.map .` has the fields of a train too, and they fit.
            Place::Variant(None) => self.variants(None, "").into_iter().map(|i| Item { rank: 3, ..i }).collect(),
            Place::Pattern(Some(Ty::Con(of, _))) if is_pattern => {
                let dot = if matches!(of.as_str(), "Option" | "Result") { "" } else { "." };
                self.variants(Some(&of), dot)
            }
            Place::Pattern(_) | Place::LostLine => Vec::new(),
        }
    }

    /// The types of crates whose methods can be here.
    fn crate_types(&self, place: &Place) -> Vec<String> {
        let types = match place {
            Place::MemberOf(t) => std::iter::successors(Some(t.clone()), |t| behind(self.idx, t)).take(8),
            Place::ItemOf(name) => return self.meant_by(name).into_iter().filter(|n| self.is_of_crate(n)).collect(),
            _ => return Vec::new(),
        };

        let names = types.into_iter().filter_map(|t| if let Ty::Con(name, _) = t { Some(name) } else { None });
        names.filter(|n| self.is_of_crate(n)).collect()
    }

    /// Is this in the program, and not in the library?
    fn is_own(&self, span: &Span) -> bool {
        !self.analysis.file.library.iter().any(|part| part.contains(&span.start))
    }

    fn is_own_type(&self, name: &str) -> bool {
        !name.starts_with("Rust.") && (self.idx.structs.contains_key(name) || self.idx.enums.contains_key(name))
    }

    fn is_of_crate(&self, name: &str) -> bool {
        name.starts_with("Rust.") && (self.idx.structs.contains_key(name) || self.idx.enums.contains_key(name))
    }

    fn simple(&self, label: &str, kind: i64, rank: u8) -> Item {
        let order = match kind {
            _ if rank < 2 => Order::At(0),
            METHOD => Order::UsualMember,
            _ => Order::UsualWord,
        };
        Item { label: label.to_string(), kind, detail: None, doc: None, rank, order }
    }

    fn show(&self, t: &Ty, written: Option<&Type>) -> String {
        TypeFormatter::new(self.analysis, self.at..self.at, &[]).format_ty_with_borrow(t, written)
    }

    /// Everything that a line can start with, or an expression.
    fn names(&self, locals: &[LocalEntry<'a>]) -> Vec<Item> {
        let mut items = Vec::new();

        for l in locals.iter().filter(|l| !is_made_up(l.name) && !is_cursor(l.name)) {
            let (kind, detail) = match l.fn_def {
                Some(f) => (FUNCTION, Some(format_fn_val(self.analysis, f, None))),
                None => (VARIABLE, l.ty.as_ref().map(|t| self.show(t, l.written_ty.as_deref()))),
            };

            items.push(Item { detail, ..self.simple(l.name, kind, 1) });
        }

        let own = self.scope.map_or("", |s| s.name.as_str());
        let part = self.scope.map(|s| &s.range).filter(|range| range.contains(&self.at));
        items.extend(self.items_in(own, part));

        if let Some(scope) = self.scope {
            for (name, target) in &scope.uses {
                match target {
                    UseTarget::Module(_) | UseTarget::RustModule => items.push(self.simple(name, MODULE, 3)),
                    UseTarget::Item(full) => {
                        items.extend(self.item(full, None).map(|i| Item { label: name.clone(), ..i }))
                    }
                }
            }

            items.extend(scope.mods.keys().map(|name| self.simple(name, MODULE, 3)));
        }

        if self_type(self.analysis, self.at).is_some() {
            items.push(self.simple("Self", STRUCT, 3));
        }

        for (name, sig) in PRELUDE {
            items.push(Item { detail: Some(format!("val {name} : {sig}")), ..self.simple(name, FUNCTION, 3) });
        }

        for name in ["Some", "None", "Ok", "Err"] {
            items.push(self.simple(name, VARIANT, 3));
        }

        // `Gen` is one only after `use Nozomi.Test`.
        let is_there =
            |module: &str| !needs_use(module) || self.scope.is_some_and(|scope| scope.uses.contains_key(module));

        for (name, module) in link::library_names().filter(|name| name.1.is_none_or(is_there)) {
            let kind = match (module, name.starts_with(char::is_uppercase)) {
                (None, _) => MODULE,
                (_, true) => STRUCT,
                _ => FUNCTION,
            };

            items.push(self.simple(name, kind, 4));
        }

        items.extend(BUILT_IN_TYPES.iter().map(|t| self.simple(t, STRUCT, 4)));
        items.extend(KEYWORDS.iter().map(|k| self.simple(k, KEYWORD, 5)));
        items
    }

    /// The functions, types and constants that a module declares, or only
    /// those in one part of the program.
    fn items_in(&self, module: &str, part: Option<&Span>) -> Vec<Item> {
        let idx = self.idx;
        let names = idx.free_fns.keys().chain(idx.consts.keys()).chain(idx.structs.keys());
        let names = names.chain(idx.enums.keys()).chain(idx.traits.keys()).chain(idx.types.keys());

        let is_in = |full: &&&str| match full.rsplit_once('.') {
            Some((of, _)) if module.is_empty() => of == "Main",
            Some((of, _)) => of == module,
            None => module.is_empty() || module == "Main",
        };

        names.filter(is_in).filter_map(|full| self.item(full, part)).collect()
    }

    fn item(&self, full: &str, part: Option<&Span>) -> Option<Item> {
        let resolved = self.idx.resolve_item(full, 0..0)?;

        let (kind, span, detail) = match &resolved {
            Resolved::Fn { def, .. } => (FUNCTION, def.span.clone(), Some(format_fn_val(self.analysis, def, None))),
            Resolved::Const { def_span, .. } => (CONSTANT, def_span.clone(), None),
            Resolved::Struct { def, .. } => (STRUCT, def.span.clone(), None),
            Resolved::Enum { def, .. } => (ENUM, def.span.clone(), None),
            Resolved::Trait { def, .. } => (TRAIT, def.span.clone(), None),
            Resolved::TypeAlias { def, .. } => (STRUCT, def.span.clone(), None),
            _ => return None,
        };

        let name = short_name(full);

        if full == "main" || is_made_up(name) || is_cursor(name) {
            return None;
        }

        if part.is_some_and(|p| !p.contains(&span.start)) || self.analysis.is_item_hidden(full, span.start, self.at) {
            return None;
        }

        let detail = detail.or_else(|| self.analysis.sources.text(&span).lines().next().map(|l| l.trim().to_string()));
        let order = if self.is_own(&span) { Order::At(0) } else { Order::UsualWord };
        Some(Item { detail, doc: doc_comment(self.analysis, &span), order, ..self.simple(name, kind, 2) })
    }

    /// The full names that this one can have here, the likeliest first.
    fn meant_by(&self, name: &str) -> Vec<String> {
        let own = self.scope.map_or("", |s| s.name.as_str());
        let module_at = |span: &Span| self.analysis.module_scopes.iter().find(|m| m.range.start == span.start);

        let target = self.scope.and_then(|s| match s.uses.get(name) {
            Some(UseTarget::Module(span)) => module_at(span).map(|m| m.name.clone()),
            Some(UseTarget::Item(full)) => Some(full.clone()),
            Some(UseTarget::RustModule) => None,
            None => s.mods.get(name).and_then(module_at).map(|m| m.name.clone()),
        });

        let mut candidates = vec![name.to_string(), format!("{own}.{name}"), format!("Main.{name}")];
        candidates
            .extend(self.analysis.module_scopes.iter().map(|m| &m.name).filter(|m| short_name(m) == name).cloned());
        candidates.splice(0..0, target);
        candidates
    }

    /// The `Item` of `Container<Item = u32>`, for the text before it.
    fn types_in(&self, before: &str) -> Vec<Item> {
        let Some((head, given)) = before.rsplit_once('<').filter(|(_, given)| !given.contains(['>', '\n'])) else {
            return Vec::new();
        };
        let name = head.rsplit(|c: char| !c.is_alphanumeric() && !"_.".contains(c)).next().unwrap_or(head);
        let is_first = given.is_empty() || given.trim_end().ends_with(',');
        let of = self.meant_by(name).into_iter().filter(|_| is_first);
        let items = of.filter_map(|full| self.idx.traits.get(full.as_str())).flat_map(|tr| &tr.items);
        let types = items.filter_map(|item| if let Stmt::Type(def) = item { Some(&def.name) } else { None });
        let of_language = (is_first && name == "Iterator").then(|| self.simple("Item", STRUCT, 0));
        types.map(|name| self.simple(name, STRUCT, 0)).chain(of_language).collect()
    }

    /// What comes after `Json.`, `Status.` or `Vector.`.
    fn of_item(&self, name: &str) -> Vec<Item> {
        let mut items = Vec::new();

        let is_module = |full: &str| self.analysis.module_scopes.iter().any(|m| m.name == full);

        for full in self.meant_by(name) {
            items.extend(self.variants_of(&full, ""));
            items.extend(self.functions_of(&full));

            // `Order` is the module, and the type `Order` in it.
            let short = short_name(&full);
            items.extend(self.functions_of(&format!("{full}.{short}")).into_iter().filter(|_| is_module(&full)));
            let of_type = full.strip_suffix(&format!(".{short}")).filter(|of| short_name(of) == short);

            // `Heat.level kettle`
            if self.idx.traits.contains_key(full.as_str()) {
                let mut vals = self.idx.vals_of(&full);
                vals.retain(|v| v.receiver.is_some());
                items.extend(self.of_traits(vals));
            }

            for module in [Some(&full[..]), of_type].into_iter().flatten().filter(|m| is_module(m)) {
                items.extend(self.items_in(module, None));
            }

            if !items.is_empty() {
                break;
            }
        }

        // `Square.area`, which a trait asks for.
        if let Some(full) = self.meant_by(name).into_iter().find(|full| self.is_own_type(full)) {
            let from_traits = self.of_traits(self.idx.methods_from_traits(&full)).into_iter();
            // After an enum come its variants.
            let is_struct = self.idx.structs.contains_key(full.as_str());
            let (cmp, clone) = self.of_all(&Ty::Con(full, Vec::new()));
            let of_all = cmp.into_iter().chain([clone]).filter(|_| is_struct);
            items.extend(from_traits.chain(of_all).map(|i| Item { kind: FUNCTION, rank: 3, ..i }));
        }

        // `T.name`, and `Self.name` in a trait.
        items.extend(self.of_traits(vals_of_param(self.analysis, self.idx, name, self.at)));

        // `names.map String.trim` can take a method too.
        for (is_method, rank) in [(false, 1), (true, 3)] {
            let built_in = builtin_members(name, !is_method).filter(|m| !NEEDLESS.contains(&m.0));
            items.extend(built_in.map(|(n, sig)| Item {
                detail: Some(format!("val {n} : {sig}")),
                order: Order::UsualMember,
                ..self.simple(n, if n.starts_with(char::is_uppercase) { CONSTANT } else { FUNCTION }, rank)
            }));
        }

        items.extend(self.library_methods(name).into_iter().map(|i| Item { kind: FUNCTION, rank: 3, ..i }));

        // The only type of a module that is in the compiler.
        if name == "Io" {
            items.push(self.simple("Error", STRUCT, 2));
        }

        items
    }

    /// The functions of a type, and its methods, which can be used as functions: `Order.total`.
    fn functions_of(&self, full: &str) -> Vec<Item> {
        let all =
            self.idx.methods.get(full).into_iter().flatten().filter(|(f, from)| f.name != "drop" || from.is_none());
        let all = all.filter(|(f, _)| f.receiver.is_none() || !full.starts_with("Rust."));
        let items = all.filter_map(|(f, _)| {
            // `names.map Order.total` can take a method too.
            let rank = if f.receiver.is_some() { 3 } else { 1 };
            Some(Item { rank, ..self.method(full, f, FUNCTION)? })
        });
        self.as_declared(items)
    }

    /// The methods of a type of the program, which come as they are declared.
    fn as_declared(&self, items: impl Iterator<Item = Item>) -> Vec<Item> {
        let place = |(i, item): (usize, Item)| match item.order {
            Order::At(_) => Item { order: Order::At(i), ..item },
            _ => item,
        };
        items.enumerate().map(place).collect()
    }

    fn method(&self, of: &str, f: &FnDef, kind: i64) -> Option<Item> {
        if is_cursor(&f.name) || self.analysis.is_hidden(of, &f.name, false, self.at) || !self.is_offered(of, f) {
            return None;
        }

        let name = f.name.split('#').next().unwrap_or(&f.name);

        // What a loop over a value of a crate takes is called `(item)`.
        if name.starts_with('(') {
            return None;
        }

        let detail = Some(format_fn_val(self.analysis, f, None));
        let (rank, order) = if self.is_own(&f.span) { (1, Order::At(0)) } else { (2, Order::UsualMember) };
        Some(Item { detail, doc: doc_comment(self.analysis, &f.span), order, ..self.simple(name, kind, rank) })
    }

    /// A method that is only there with a `use` of its trait needs that in this file. Others with a
    /// number have the name of one that is offered already.
    fn is_offered(&self, of: &str, f: &FnDef) -> bool {
        let tr = self.analysis.file.trait_methods.get(&format!("{of}.{}", f.name));
        let is_named = tr.is_some_and(|tr| tr.files.iter().any(|file| file.contains(&self.at)));

        // The `read` of an `Arc` is there for files, and hides the one of a lock in it.
        if tr.is_some_and(|tr| tr.name.starts_with("Rust.std.io.") && !is_named) {
            return false;
        }

        !f.name.contains('#') || is_of_trait(&f.name) || is_by_use(&f.name) && is_named
    }

    /// What comes after a value and a dot.
    fn members(&self, t: &Ty) -> Vec<Item> {
        let (cmp, clone) = self.of_all(t);

        let (of, args) = match t {
            Ty::Con(of, args) if of == LAZY => return self.of_chain(t, args),
            Ty::Con(of, args) => (of, args),
            Ty::Param(p) => {
                let methods = self.of_traits(self.idx.bound_methods(self.analysis, *p));
                let steps = if self.idx.is_iterator(self.analysis, *p) { self.of_items(None) } else { Vec::new() };
                return methods.into_iter().chain(cmp).chain([clone]).chain(steps).collect();
            }
            Ty::Tuple(parts) => {
                let part = |(i, t): (usize, &Ty)| Item {
                    detail: Some(self.show(t, None)),
                    ..self.simple(&i.to_string(), FIELD, 0)
                };
                return in_order(parts.iter().enumerate().map(part)).chain([clone]).chain(cmp).collect();
            }
            _ => return Vec::new(),
        };

        let mut items = self.fields(of, Some(args));
        items.extend(cmp);
        let methods = self.idx.methods_for(of, args).into_iter();
        // The one that a `for` or the end of a scope calls.
        let methods = methods.filter(|(f, from)| f.receiver.is_some() && (f.name != "drop" || from.is_none()));
        items.extend(self.as_declared(methods.filter_map(|(f, _)| self.method(of, f, METHOD))));

        items.extend(self.of_traits(self.idx.methods_from_traits(of)));

        for (name, sig) in builtin_members(of, false).filter(|m| !NEEDLESS.contains(&m.0)) {
            items.push(self.built_in(of, name, &self.with_types(sig, t, args)));
        }

        items.extend(self.library_methods(of));

        let item = match of.as_str() {
            "Vector" | "Range" => args.first().cloned(),
            "Map" => Some(Ty::Tuple(args.clone())),
            _ => None,
        };

        if let Some(item) = item {
            let detail = Some(format!("val lazy : &self -> Lazy<{}>", self.show(&item, None)));
            items.push(Item { detail, ..self.simple("lazy", METHOD, 2) });
        }

        // Every value of the program can be copied.
        if !["Rust.", "dyn ", "Atomic"].iter().any(|other| of.starts_with(other)) {
            items.push(clone);
        }

        // Nothing can change a Range.
        if of == "Range" {
            let changes = |i: &Item| i.detail.as_ref().is_some_and(|line| line.contains("&mut self"));
            items.retain(|i| !changes(i) && !changes_builtin("Vector", &i.label));
        }

        let has = |name: &str| self.idx.find_method(of, name).is_some_and(|(f, _)| f.receiver.is_some());

        // `cities.map f`, where `cities` is a `Set` or has a `next` of its own.
        if !of.starts_with("Rust.") && (has("iter") || has("next")) && of != "Vector" {
            items.extend(self.of_items(None));
        }

        // The first one with a name counts.
        items.extend(behind(self.idx, t).into_iter().flat_map(|t| self.members(&t)));
        items
    }

    /// `cmp` of a value that has an order, and `clone`.
    fn of_all(&self, t: &Ty) -> (Option<Item>, Item) {
        let shown = self.show(t, None);
        let method = |name: &str, line: String| Item { detail: Some(line), ..self.simple(name, METHOD, 2) };
        let has_order = self.idx.has_order(self.analysis, t);
        (
            has_order.then(|| method("cmp", format!("val cmp : &self -> {shown} -> i32"))),
            method("clone", format!("val clone : &self -> {shown}")),
        )
    }

    /// What comes after `orders.lazy.`.
    fn of_chain(&self, chain: &Ty, args: &[Ty]) -> Vec<Item> {
        let clone = Item {
            detail: Some(format!("val clone : &self -> {}", self.show(chain, None))),
            ..self.simple("clone", METHOD, 2)
        };
        let steps = self.of_items(args.first()).into_iter().map(|item| {
            let detail = item.detail.map(|d| match d.rsplit_once("-> Vector<") {
                Some((before, rest)) if gives_steps(&item.label) => format!("{before}-> Lazy<{rest}"),
                _ => d,
            });
            Item { detail, ..item }
        });
        steps.chain([clone]).collect()
    }

    /// The methods of a Vector that only go through its items, which all that has items has.
    fn of_items(&self, item: Option<&Ty>) -> Vec<Item> {
        let shown = item.map_or("T".into(), |t| self.show(t, None));
        let lazy =
            Item { detail: Some(format!("val lazy : &self -> Lazy<{shown}>")), ..self.simple("lazy", METHOD, 2) };

        let built_in = builtin_members("Vector", false).filter(|m| is_of_chain(m.0)).map(|(name, sig)| {
            let sig = item.map_or(sig.to_string(), |t| self.with_types(sig, t, std::slice::from_ref(t)));
            self.built_in("Vector", name, &sig)
        });

        let library = self.library_methods("Vector").into_iter();
        let library = library.filter(|m| m.detail.as_ref().is_some_and(|d| !d.contains("&mut self")));
        [lazy].into_iter().chain(built_in).chain(library).collect()
    }

    /// A method of a built-in type, with the types that `sig` has here.
    fn built_in(&self, of: &str, name: &str, sig: &str) -> Item {
        let core = self.idx.find_method(of, name).map(|m| m.0);
        let doc = link::built_in_doc(of, name).or_else(|| doc_comment(self.analysis, &core?.span));
        Item { detail: Some(format_builtin_val(name, sig, false, core)), doc, ..self.simple(name, METHOD, 2) }
    }

    /// `Vector<T> -> T?` on a `Vector<u32>` is `Vector<u32> -> u32?`.
    fn with_types(&self, sig: &str, t: &Ty, args: &[Ty]) -> String {
        let receiver = sig.split(" -> ").next().unwrap_or(sig);
        let is_letter = |w: &&str| w.len() == 1 && w.starts_with(char::is_uppercase);
        let letters: Vec<&str> = receiver.split(|c: char| !c.is_alphanumeric()).filter(is_letter).collect();
        let types = if args.is_empty() { std::slice::from_ref(t) } else { args };
        let shown: Vec<String> = types.iter().map(|t| self.show(t, None)).collect();

        let words = sig.split_inclusive(|c: char| !c.is_alphanumeric()).map(|part| {
            let word = part.trim_end_matches(|c: char| !c.is_alphanumeric());

            match letters.iter().position(|l| *l == word).and_then(|i| shown.get(i)) {
                Some(ty) => format!("{ty}{}", &part[word.len()..]),
                None => part.to_string(),
            }
        });
        words.collect()
    }

    /// The methods in `std/vector.nz` and the like, which a program reads only
    /// when it uses them.
    fn library_methods(&self, of: &str) -> Vec<Item> {
        let lines = link::library_methods(of).unwrap_or("").lines();

        let methods = lines.filter_map(|line| {
            let head = line.strip_prefix("  let ")?;
            let name = head.split([' ', '<']).next()?;
            let detail = head.rsplit_once(" =").map_or(head, |(head, _)| head);
            head.contains("self").then(|| (name, format!("let {detail}")))
        });
        let item = |(name, detail): (&str, String)| Item {
            detail: Some(detail),
            doc: link::built_in_doc(of, name),
            ..self.simple(name, METHOD, 2)
        };
        methods.map(item).collect()
    }

    fn of_traits(&self, vals: Vec<&ValDef>) -> Vec<Item> {
        let sources = &self.analysis.sources;

        let items = vals.into_iter().map(|v| Item {
            detail: Some(sources.text(&v.span).trim().to_string()),
            doc: doc_above(sources, &v.span),
            order: if self.is_own(&v.span) { Order::At(0) } else { Order::UsualMember },
            ..self.simple(&without_traits(&v.name), METHOD, if self.is_own(&v.span) { 1 } else { 2 })
        });
        self.as_declared(items)
    }

    /// The fields of a struct, with the type that each has here.
    fn fields(&self, of: &str, args: Option<&[Ty]>) -> Vec<Item> {
        let Some(def) = self.idx.find_struct(of).filter(|d| d.name == of) else { return Vec::new() };

        if self.analysis.is_hidden(of, "", true, self.at) {
            return Vec::new();
        }

        self.shown_fields(Fields::Struct(def), args.map(|args| (&def.generics[..], args)))
    }

    fn variant(&self, of: &str, name: &str) -> Option<Fields<'a>> {
        let def = *self.idx.enums.get(of)?;
        Some(Fields::Variant(def, def.variants.iter().find(|v| v.name == name)?))
    }

    fn shown_fields(&self, of: Fields, given: Option<(&[String], &[Ty])>) -> Vec<Item> {
        let sources = &self.analysis.sources;

        let fields = of.all().iter().filter(|(name, _)| !is_cursor(name)).map(|(name, ty)| {
            // `value: T` in a `Box<u32>` is a `u32`.
            let whole = given.into_iter().flat_map(|(generics, args)| args.iter().zip(generics));
            let whole =
                whole.filter(|(_, g)| nozomi_compiler::print::ty(ty) == **g).map(|(t, _)| self.show(t, None)).next();
            let doc = of.place(sources, name).and_then(|span| doc_above(sources, &span));
            let detail = Some(whole.unwrap_or_else(|| nozomi_compiler::print::ty(ty)));
            Item { detail, doc, ..self.simple(name, FIELD, 0) }
        });
        in_order(fields).collect()
    }

    /// What a pattern for a value of this type can start with: `Point { x }`, or `Shapes.Circle r`
    /// once a part of it is written.
    fn paths_to(&self, ty: Option<&Ty>, is_written: bool) -> Vec<Item> {
        let of = match ty {
            // `Option.None`
            Some(Ty::Con(of, _)) if matches!(of.as_str(), "Option" | "Result") => {
                return if is_written { vec![self.simple(of, ENUM, 1)] } else { Vec::new() };
            }
            Some(Ty::Con(of, _)) => Some(of.as_str()),
            _ => None,
        };

        if !is_written && !of.is_some_and(|of| self.idx.structs.contains_key(of)) {
            return Vec::new();
        }

        let mut items = self.names(&[]);
        items.retain(|i| i.rank < 4 && (is_type(i) || i.kind == MODULE) && i.label != "Self");
        // `type Way = Direction`
        let is_alias = |name: &str, of: &str| {
            let def = self.meant_by(name).into_iter().find_map(|full| self.idx.types.get(full.as_str()));
            def.and_then(|def| type_last_name(def.ty.as_ref()?)).is_some_and(|to| to == of)
        };
        items.retain(|i| of.is_none_or(|of| of.split('.').any(|part| part == i.label) || is_alias(&i.label, of)));

        if of.is_none() {
            items.extend(["Option", "Result"].map(|name| self.simple(name, ENUM, 4)));
        }

        items
    }

    /// The variants of this enum, or of all that the program has. Without one of its own, those
    /// of the language.
    fn variants(&self, of: Option<&str>, dot: &str) -> Vec<Item> {
        if let Some(of) = of {
            return self.variants_of(of, dot);
        }

        let is_own = |e: &&&EnumDef| !self.analysis.file.library.iter().any(|part| part.contains(&e.span.start));
        let mut enums: Vec<_> = self.idx.enums.values().filter(is_own).collect();
        enums.sort_by_key(|e| e.span.start);
        let own: Vec<Item> = in_order(enums.iter().flat_map(|e| self.variants_of(&e.name, dot))).collect();

        if own.is_empty() {
            return in_order(["Option", "Result"].iter().flat_map(|of| self.variants_of(of, dot))).collect();
        }

        own
    }

    fn variants_of(&self, of: &str, dot: &str) -> Vec<Item> {
        let of_language: &[&str] = match of {
            "Option" => &["Some", "None"],
            "Result" => &["Ok", "Err"],
            "Ordering" => &ORDERINGS,
            _ => &[],
        };

        if !of_language.is_empty() {
            let items = of_language.iter().map(|name| self.simple(&format!("{dot}{name}"), VARIANT, 0));
            return in_order(items).collect();
        }

        let Some(def) = self.idx.enums.get(of) else { return Vec::new() };
        let sources = &self.analysis.sources;

        let variants = def.variants.iter().filter(|v| !is_cursor(&v.name)).map(|v| {
            let span = find_variant_span(sources, &def.span, &v.name);
            let line =
                span.as_ref().map(|s| sources.whole()[s.start..].lines().next().unwrap_or("").trim().to_string());
            let doc = span.and_then(|s| doc_above(sources, &s));
            let detail = line.map(|l| format!("{}.{l}", short_name(of)));
            Item { detail, doc, ..self.simple(&format!("{dot}{}", v.name), VARIANT, 0) }
        });
        in_order(variants).collect()
    }
}

fn to_json(item: Item, range: &Json) -> Json {
    let name = item.label.trim_start_matches('.');
    let place = match item.order {
        Order::At(place) => place,
        Order::UsualMember => usual::place(name, true),
        Order::UsualWord => usual::place(name, false),
    };
    // What the program doesn't have itself comes as usual as it is.
    let sort = format!("{}{place:04}{name}", item.rank.min(3));
    let edit = vec![("range".into(), range.clone()), ("newText".into(), Json::Str(item.label.clone()))];

    let mut fields = vec![
        ("label".into(), Json::Str(item.label)),
        ("kind".into(), Json::Int(item.kind)),
        ("sortText".into(), Json::Str(sort)),
        ("textEdit".into(), Json::Object(edit)),
    ];

    if let Some(detail) = item.detail {
        fields.push(("detail".into(), Json::Str(detail)));
    }

    if let Some(doc) = item.doc {
        let doc = vec![("kind".into(), Json::Str("markdown".into())), ("value".into(), Json::Str(doc))];
        fields.push(("documentation".into(), Json::Object(doc)));
    }

    Json::Object(fields)
}
