//! `textDocument/completion`: what can be written at the cursor.
//!
//! The line at the cursor is rarely finished, so the program is checked with a
//! stand-in for the word there, and what surrounds that says what fits.

use crate::lsp::hover::format_builtin_val;
use crate::lsp::nav::{
    behind, doc_above, doc_comment, find_source_file, find_variant_span, format_fn_val, is_cursor, resolve_at, Fields,
    LocalEntry, Place, Resolved, SymbolIndex, TypeFormatter, CURSOR,
};
use crate::lsp::position::{LineIndex, PositionEncoding};
use crate::lsp::references::is_in_hole;
use crate::lsp::signature::labels_left;
use crate::lsp::std_cache::StdCache;
use nozomi_compiler::ast::*;
use nozomi_compiler::build::{self, Analysis};
use nozomi_compiler::builtins::PRELUDE;
use nozomi_compiler::check::{builtin_members, Ty, DERIVABLE};
use nozomi_compiler::json::Json;
use nozomi_compiler::link::shared_names::{is_of_trait, without_traits};
use nozomi_compiler::link::{self, short_name, ModuleScope, UseTarget};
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

const BUILT_IN_TYPES: &[&str] = &[
    "Vector", "Map", "String", "Option", "Result", "Range", "Lazy", "Atomic", "Ptr", "Task", "Io", "bool", "char",
    "u8", "u16", "u32", "u64", "u128", "usize", "i8", "i16", "i32", "i64", "i128", "isize", "f32", "f64", "Error",
];

const KEYWORDS: &[&str] = &[
    "let", "rec", "mut", "and", "use", "mod", "struct", "enum", "trait", "impl", "const", "type", "match", "with",
    "when", "if", "then", "else", "for", "while", "in", "par", "fun", "function", "return", "continue", "break",
    "fail", "move", "unsafe", "async", "await", "try", "true", "false", "val", "select",
];

/// Methods that need not be written: a loop takes the values themselves.
const NEEDLESS: &[&str] = &["iter", "collect", "count"];

#[derive(Clone)]
struct Item {
    label: String,
    kind: i64,
    /// The type, or the `val` line.
    detail: Option<String>,
    doc: Option<String>,
    /// What is nearest comes first.
    rank: u8,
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

    let (mut items, is_all) = of_language(&words, text[line..].starts_with(' '));
    items.retain(|i| i.label.starts_with(&text[start..offset]));

    if let Some(path_before) = text[line..start].trim_start().strip_prefix("use ") {
        items.extend(after_use(path_before.trim()));
    } else if words == ["mod"] {
        items.extend(files_beside(path));
    }

    if items.is_empty() && !is_all || words.first().is_some_and(|w| *w == "val") {
        items.extend(at_cursor(path, text, line, start..end, open, std_cache));
    }

    if words.first() == Some(&"impl") && words.last() == Some(&"for") {
        items.retain(|i| [STRUCT, ENUM, MODULE].contains(&i.kind));
    } else if is_in_type(&words) {
        items.retain(|i| [STRUCT, ENUM, TRAIT, MODULE].contains(&i.kind) || i.label == "self" || i.label == "mut");
        let own = parameters(&words).into_iter().chain(is_in_impl(text, line).then_some("Self"));
        items.extend(own.map(|name| Item { label: name.into(), kind: STRUCT, detail: None, doc: None, rank: 1 }));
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
        let written = &text[before.range.start..start.min(before.range.end)];

        if start < before.range.end {
            return !is_in_hole(written);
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
        let items = labels.iter().map(|l| Item { label: l.to_string(), kind, detail: None, doc: None, rank: 0 });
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
        [.., "for"] => (words(&["mut"]), true),
        ["|", .., last] if !before.contains(&"->") && !before.contains(&"when") && is_whole(last) => {
            (words(&["when", "as"]), false)
        }

        // `&mut …`, and `*mut …` in a type.
        [.., "&" | "*", "mut"] => (Vec::new(), false),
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
        is_name.then(|| Item { label: parts.collect(), kind: MODULE, detail: None, doc: None, rank: 0 })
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

/// The `T` of `let largest<T: Ord> (a: &…`.
fn parameters<'a>(head: &[&'a str]) -> Vec<&'a str> {
    let Some(start) = head.iter().position(|w| *w == "<").filter(|i| *i <= 3) else { return Vec::new() };
    let part = head[start..].iter().take_while(|w| **w != "(").collect::<Vec<_>>();
    let names = part.windows(2).filter(|w| [&"<", &","].contains(&w[0]) && w[1].starts_with(char::is_uppercase));
    names.map(|w| *w[1]).collect()
}

/// Is this line in an `impl` or a `trait`?
fn is_in_impl(text: &str, line: usize) -> bool {
    let is_outside = |l: &&str| l.starts_with(|c: char| !c.is_whitespace() && c != '/');
    let head = text[..line].lines().rev().find(is_outside).unwrap_or("");
    text[line..].starts_with(' ') && (head.starts_with("impl") || head.starts_with("trait "))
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

/// `use Nozomi.…`
fn after_use(before: &str) -> Vec<Item> {
    let module = |name: &str| Item { label: name.into(), kind: MODULE, detail: None, doc: None, rank: 1 };

    match before {
        "" => ["Crate", "Nozomi", "Rust"].into_iter().chain(link::library_modules()).map(module).collect(),
        "Nozomi." => link::library_modules().map(module).collect(),
        _ => Vec::new(),
    }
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
    let has_base = is_member && before[..before.len() - 1].ends_with(|c: char| !c.is_whitespace() && c != '(');
    // A variant starts with a capital, and a field or a method doesn't.
    let variant = CURSOR[..1].to_uppercase() + &CURSOR[1..];
    let mut tries = Vec::new();

    let is_step = before.trim_end_matches('.').trim_end().ends_with("|>");

    if is_member && !has_base && !is_step {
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

    let is_arm = text[line..].trim_start().starts_with('|') && !rest_of_line.contains("->");
    // `let Some (.Left`, before its value.
    let pattern = before[line..].rfind("let ").filter(|at| !before[line + at..].contains('='));
    let is_let = is_member && !has_base && pattern.is_some() && !rest_of_line.contains('=');

    if is_arm || is_let {
        let word = if is_member && !has_base { &variant } else { CURSOR };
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
            items.extend(labels.into_iter().map(named));
            return None;
        }

        match resolve_at(&analysis, &idx, path, at, std_cache) {
            Some(Resolved::Cursor { place, locals }) => {
                of_crates = finder.crate_types(&place);
                let is_pattern = before.trim_end().ends_with('|');
                items.extend(finder.fitting(place, &locals, is_pattern));
            }
            _ if has_base => {
                if let Some(base) = chain_before(before).strip_suffix('.') {
                    items.extend(finder.of_item(base));
                }
            }
            _ if !is_member => {
                items.extend(finder.names(&[]));
                let before = before.trim_end();

                if before.ends_with([':', '<']) || before.ends_with("->") {
                    items.retain(|i| [STRUCT, ENUM, TRAIT, MODULE].contains(&i.kind));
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
        let scope = analysis.module_scopes.iter().find(|s| s.range.contains(&at));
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
            Place::Variant(of) => self.variants(of.as_deref(), ""),
            Place::Pattern(Some(Ty::Con(of, _))) if is_pattern => match of.as_str() {
                "Option" => vec![self.simple("Some", VARIANT, 0), self.simple("None", VARIANT, 0)],
                "Result" => vec![self.simple("Ok", VARIANT, 0), self.simple("Err", VARIANT, 0)],
                _ => self.variants(Some(&of), "."),
            },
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

    fn is_of_crate(&self, name: &str) -> bool {
        name.starts_with("Rust.") && (self.idx.structs.contains_key(name) || self.idx.enums.contains_key(name))
    }

    fn simple(&self, label: &str, kind: i64, rank: u8) -> Item {
        Item { label: label.to_string(), kind, detail: None, doc: None, rank }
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
        items.extend(self.items_in(own, self.scope.map(|s| &s.range)));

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

        for (name, sig) in PRELUDE {
            items.push(Item { detail: Some(format!("val {name} : {sig}")), ..self.simple(name, FUNCTION, 3) });
        }

        for name in ["Some", "None", "Ok", "Err"] {
            items.push(self.simple(name, VARIANT, 3));
        }

        for (name, module) in link::library_names() {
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
        Some(Item { detail, doc: doc_comment(self.analysis, &span), ..self.simple(name, kind, 2) })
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

    /// What comes after `Json.`, `Status.` or `Vector.`.
    fn of_item(&self, name: &str) -> Vec<Item> {
        let mut items = Vec::new();

        for full in self.meant_by(name) {
            items.extend(self.variants_of(&full, ""));
            items.extend(self.functions_of(&full));

            // `Heat.level kettle`
            if self.idx.traits.contains_key(full.as_str()) {
                let mut vals = self.idx.vals_of(&full);
                vals.retain(|v| v.receiver.is_some());
                items.extend(self.of_traits(vals));
            }

            if self.analysis.module_scopes.iter().any(|m| m.name == full) {
                items.extend(self.items_in(&full, None));
            }

            if !items.is_empty() {
                break;
            }
        }

        let built_in = builtin_members(name, true).filter(|m| !NEEDLESS.contains(&m.0));
        items.extend(built_in.map(|(n, sig)| Item {
            detail: Some(format!("val {n} : {sig}")),
            ..self.simple(n, if n.starts_with(char::is_uppercase) { CONSTANT } else { FUNCTION }, 1)
        }));

        // The only type of a module that is in the compiler.
        if name == "Io" {
            items.push(self.simple("Error", STRUCT, 2));
        }

        items
    }

    /// The functions of a type that take no `self`.
    fn functions_of(&self, full: &str) -> Vec<Item> {
        let all = self.idx.methods.get(full).into_iter().flatten();
        all.filter(|(f, _)| f.receiver.is_none()).filter_map(|(f, _)| self.method(full, f, FUNCTION)).collect()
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
        Some(Item { detail, doc: doc_comment(self.analysis, &f.span), ..self.simple(name, kind, 1) })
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
        let (of, args) = match t {
            Ty::Con(of, args) => (of, args),
            Ty::Param(p) => return self.of_traits(self.idx.bound_methods(self.analysis, *p)),
            _ => return Vec::new(),
        };

        let mut items = self.fields(of, Some(args));
        let methods = self.idx.methods_for(of, args).into_iter();
        // The one that a `for` or the end of a scope calls.
        let methods = methods.filter(|(f, from)| f.receiver.is_some() && (f.name != "drop" || from.is_none()));
        items.extend(methods.filter_map(|(f, _)| self.method(of, f, METHOD)));

        items.extend(self.of_traits(self.idx.methods_from_traits(of)));

        for (name, sig) in builtin_members(of, false).filter(|m| !NEEDLESS.contains(&m.0)) {
            let core = self.idx.find_method(of, name).map(|m| m.0);
            let detail = Some(format_builtin_val(name, &self.with_types(sig, t, args), false, core));
            let doc = core.and_then(|f| doc_comment(self.analysis, &f.span));
            items.push(Item { detail, doc, ..self.simple(name, METHOD, 1) });
        }

        items.extend(self.library_methods(of));
        // Every value of the program can be copied.
        if !["Rust.", "dyn ", "Atomic"].iter().any(|other| of.starts_with(other)) {
            let detail = Some(format!("val clone : &self -> {}", self.show(t, None)));
            items.push(Item { detail, ..self.simple("clone", METHOD, 1) });
        }

        // The first one with a name counts.
        items.extend(behind(self.idx, t).into_iter().flat_map(|t| self.members(&t)));
        items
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
            head.contains("self")
                .then(|| Item { detail: Some(format!("let {detail}")), ..self.simple(name, METHOD, 1) })
        });
        methods.collect()
    }

    fn of_traits(&self, vals: Vec<&ValDef>) -> Vec<Item> {
        let sources = &self.analysis.sources;

        let items = vals.into_iter().map(|v| Item {
            detail: Some(sources.text(&v.span).trim().to_string()),
            doc: doc_above(sources, &v.span),
            ..self.simple(&without_traits(&v.name), METHOD, 1)
        });
        items.collect()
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
        fields.collect()
    }

    /// The variants of this enum, or of all that the program has.
    fn variants(&self, of: Option<&str>, dot: &str) -> Vec<Item> {
        if let Some(of) = of {
            return self.variants_of(of, dot);
        }

        let is_own = |e: &&&EnumDef| !self.analysis.file.library.iter().any(|part| part.contains(&e.span.start));
        self.idx.enums.values().filter(is_own).flat_map(|e| self.variants_of(&e.name, dot)).collect()
    }

    fn variants_of(&self, of: &str, dot: &str) -> Vec<Item> {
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
        variants.collect()
    }
}

fn to_json(item: Item, range: &Json) -> Json {
    let sort = format!("{}{}", item.rank, item.label.trim_start_matches('.'));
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
