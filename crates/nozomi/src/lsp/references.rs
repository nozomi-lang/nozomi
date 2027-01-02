//! `textDocument/references`, `documentHighlight` and `rename`: every place
//! that means the same thing as the word at the cursor.

use crate::lsp::definition::location_json;
use crate::lsp::diagnostics::Places;
use crate::lsp::nav::{find_name_span, find_source_file, resolve_at, type_among, word_at, Resolved, SymbolIndex};
use crate::lsp::position::{path_to_uri, LineIndex, Position, PositionEncoding};
use crate::lsp::std_cache::StdCache;
use nozomi_compiler::ast::*;
use nozomi_compiler::build::{self, Analysis};
use nozomi_compiler::json::Json;
use nozomi_compiler::link::short_name;
use nozomi_compiler::packages;
use nozomi_compiler::program::{main_file_with, source_files};
use nozomi_compiler::rust_crates::find_manifest;
use nozomi_syntax::lexer::{hole_end, lex, TokenKind};
use nozomi_syntax::parser::parse_file;
use nozomi_syntax::table::HashMap;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// A place where a name is used, or defined.
#[derive(Clone)]
struct Use {
    span: Span,
    /// In `Order { total }`, the name is a field and a variable: `true` if the
    /// field is what was looked for. In `~total` it is a label and a variable.
    short: Option<bool>,
}

struct Found {
    name: String,
    home: Span,
    uses: Vec<Use>,
}

/// Every use of what is at `offset` in the file `path`, in the order of the
/// program's text.
fn find(analysis: &Analysis, path: &Path, offset: usize, std_cache: &StdCache) -> Option<Found> {
    let idx = SymbolIndex::build(&analysis.file);
    let (_, text) = find_source_file(analysis, path, std_cache)?;
    let (name, word) = word_at(text, offset)?;
    let resolved = resolve_at(analysis, &idx, path, word.start, std_cache)?;
    let home = home(analysis, &idx, &resolved)?;

    // Not for a `use` line that names a module, or for the `(+)` of a closure.
    if analysis.sources.whole().get(home.clone()) != Some(name) || name == "self" || name == "_" {
        return None;
    }

    let mut uses = Vec::new();

    for (file, text, range) in analysis.sources.files() {
        if StdCache::is_std_compiler_path(file) {
            continue;
        }

        let in_attributes = analysis.sources.in_attributes().filter(|at| range.contains(&at.start));
        let in_attributes = in_attributes.map(|at| at.start - range.start..at.end - range.start);
        let mut all = words(text, name);
        all.extend(
            in_attributes.flat_map(|at| words(&text[at.clone()], name).into_iter().map(move |w| moved(&w, at.start))),
        );
        all.sort_by_key(|word| word.start);
        all.dedup();

        for word in all {
            // The first one in `Money.Money` is the module.
            let next = text[word.end..].strip_prefix('.').and_then(|next| word_at(next, 0));

            if is_type(name) && next.is_some_and(|(next, _)| next == name) {
                continue;
            }

            let Some(at) = resolve_at(analysis, &idx, Path::new(file), word.start, std_cache) else { continue };
            let is_it = |r: &Resolved| self::home(analysis, &idx, r).as_ref() == Some(&home);

            let short = match &at {
                Resolved::Both { field: Some(field), local } if is_it(field) && is_it(local) => None,
                Resolved::Both { field: Some(field), .. } if is_it(field) => Some(true),
                Resolved::Both { local, .. } if is_it(local) => Some(false),
                other if is_it(other) => None,
                _ => continue,
            };

            uses.push(Use { span: range.start + word.start..range.start + word.end, short });
        }
    }

    Some(Found { name: name.to_string(), home, uses })
}

/// Where a thing gets its name. The methods of an impl get theirs from the
/// trait, and what an interface lists gets it from the code.
fn home(analysis: &Analysis, idx: &SymbolIndex, resolved: &Resolved) -> Option<Span> {
    let sources = &analysis.sources;

    match resolved {
        Resolved::Module { .. } => None,
        Resolved::InterfaceJump { target_span, at_span } => {
            match idx.methods.values().flatten().find(|m| m.0.span == *target_span) {
                Some((def, _)) => Some(home_of_fn(analysis, idx, def)),
                None => Some(find_name_span(sources, target_span, sources.text(at_span))),
            }
        }
        Resolved::Fn { def, .. } => Some(home_of_fn(analysis, idx, def)),
        Resolved::TypeAlias { def, .. } => {
            let of_trait = trait_of_type(analysis, def).and_then(|tr| idx.traits.get(tr.as_str()));
            let declared = of_trait.and_then(|tr| type_among(&tr.items, &def.name)).unwrap_or(def);
            Some(find_name_span(sources, &declared.span, &def.name))
        }
        other => other.definition(analysis),
    }
}

/// The trait that asks for the `type Item = u32` of an `impl`.
fn trait_of_type(analysis: &Analysis, def: &TypeItem) -> Option<String> {
    analysis.file.items.iter().find_map(|item| match item {
        Stmt::Impl(imp) if imp.span.contains(&def.span.start) => type_last_name(imp.trait_name.as_ref()?),
        _ => None,
    })
}

fn home_of_fn(analysis: &Analysis, idx: &SymbolIndex, def: &FnDef) -> Span {
    let is_def = |i: &&Stmt| matches!(i, Stmt::Fns { fns, .. } if fns.iter().any(|f| f.span == def.span));
    let of_impl = idx.methods.values().flatten().find(|(f, _)| f.span == def.span).and_then(|m| m.1.as_ref());

    // A trait has the default of a method itself.
    let of_trait = match of_impl {
        Some(name) => idx.traits.get(name.as_str()).copied(),
        None => idx.traits.values().copied().find(|t| t.items.iter().any(|i| is_def(&i))),
    };

    let declared = of_trait.map_or(&[][..], |t| &t.items).iter().find_map(|item| match item {
        Stmt::Val(v) if v.name == def.name => Some(&v.span),
        _ => None,
    });
    find_name_span(&analysis.sources, declared.unwrap_or(&def.span), &def.name)
}

fn moved(span: &Span, by: usize) -> Span {
    span.start + by..span.end + by
}

/// Where a word is in the code of a file: not in comments, and in a text only
/// in `#{…}`.
fn words(text: &str, name: &str) -> Vec<Span> {
    let mut found = Vec::new();

    for t in &lex(text).tokens {
        match t.kind {
            TokenKind::Ident if &text[t.range.clone()] == name => found.push(t.range.clone()),
            TokenKind::Literal => {
                let written = &text[t.range.clone()];

                for (i, _) in written.match_indices(name) {
                    let is_whole = word_at(written, i).is_some_and(|(w, _)| w == name);

                    if is_whole && is_in_hole(written, i) {
                        found.push(t.range.start + i..t.range.start + i + name.len());
                    }
                }
            }
            _ => {}
        }
    }

    found
}

/// Is this place of a text as it is written in the code of a `#{…}`?
pub fn is_in_hole(text: &str, place: usize) -> bool {
    let bytes = text.as_bytes();
    let mut at = 1;

    // `r"C:\"`, a character or a number.
    if !text.starts_with('"') {
        return false;
    }

    while at < place {
        if !bytes[at..].starts_with(b"#{") {
            at += if bytes[at] == b'\\' { 2 } else { 1 };
            continue;
        }

        let start = at + 2;
        let end = hole_end(bytes, start).min(bytes.len());

        if (start..=end).contains(&place) {
            let code = &text[start..end];
            let place = place - start;
            let tokens = lex(code).tokens;
            let literal = tokens.iter().find(|t| t.kind == TokenKind::Literal && t.range.contains(&place));
            return literal
                .is_none_or(|t| t.range.start == place || is_in_hole(&code[t.range.clone()], place - t.range.start));
        }

        at = end + 1;
    }

    false
}

pub fn references(
    analysis: &Analysis,
    path: &Path,
    offset: usize,
    with_definition: bool,
    folders: &[PathBuf],
    open: &HashMap<PathBuf, String>,
    std_cache: &StdCache,
    encoding: PositionEncoding,
) -> Json {
    let Some(found) = find(analysis, path, offset, std_cache) else { return Json::Array(Vec::new()) };
    let uses = found.uses.iter().filter(|u| with_definition || u.span != found.home);
    let mut places = Places::new(&analysis.sources, encoding);
    let mut all: Vec<Json> = uses.filter_map(|u| location_json(&mut places, &u.span, std_cache)).collect();

    each_other_program(analysis, &found, folders, open, std_cache, |other, uses, _| {
        let mut places = Places::new(&other.sources, encoding);
        all.extend(uses.iter().filter_map(|u| location_json(&mut places, &u.span, std_cache)));
        true
    });
    Json::Array(all)
}

/// The uses in the file itself, which an editor marks.
pub fn highlights(
    analysis: &Analysis,
    path: &Path,
    offset: usize,
    std_cache: &StdCache,
    encoding: PositionEncoding,
) -> Json {
    let Some((file, text)) = find_source_file(analysis, path, std_cache) else { return Json::Array(Vec::new()) };
    let uses = find(analysis, path, offset, std_cache).map(|f| f.uses).unwrap_or_default();
    let lines = LineIndex::new(text);

    let here = uses.iter().filter(|u| file.contains(&u.span.start)).map(|u| {
        let span = u.span.start - file.start..u.span.end - file.start;
        Json::Object(vec![("range".into(), lines.span_to_range(&span, encoding).to_json())])
    });
    Json::Array(here.collect())
}

/// The word that `rename` would change, if it can.
pub fn renameable(
    analysis: &Analysis,
    path: &Path,
    offset: usize,
    std_cache: &StdCache,
    encoding: PositionEncoding,
) -> Result<Json, String> {
    let found = can_rename(analysis, path, offset, std_cache)?;
    let (_, text) = find_source_file(analysis, path, std_cache).ok_or("this file isn't part of the program")?;
    let (_, word) = word_at(text, offset).ok_or("there is no name here")?;
    Ok(Json::Object(vec![
        ("range".into(), LineIndex::new(text).span_to_range(&word, encoding).to_json()),
        ("placeholder".into(), Json::Str(found.name)),
    ]))
}

fn can_rename(analysis: &Analysis, path: &Path, offset: usize, std_cache: &StdCache) -> Result<Found, String> {
    if let Some(why) = keeps_its_name(analysis, path, offset, std_cache) {
        return Err(why);
    }

    let Some(found) = find(analysis, path, offset, std_cache) else {
        let idx = SymbolIndex::build(&analysis.file);
        let word = find_source_file(analysis, path, std_cache).and_then(|(_, text)| word_at(text, offset));

        return Err(match word.filter(|(_, at)| resolve_at(analysis, &idx, path, at.start, std_cache).is_none()) {
            // Such as the `T` of `struct Pair<T>`.
            Some((name, _)) => format!("the editor doesn't know where `{name}` is defined, so change it by hand"),
            None => "only a name that the program defines can be renamed".into(),
        });
    };
    let is_in = |parts: &[Span]| parts.iter().any(|part| part.contains(&found.home.start));

    if StdCache::is_std_compiler_path(analysis.sources.locate(&found.home).0) || is_in(&analysis.file.library) {
        return Err(format!("`{}` belongs to the standard library", found.name));
    }

    if is_in(&analysis.file.other_packages) {
        return Err(format!("`{}` belongs to another package", found.name));
    }

    let main = analysis.file.items.iter().filter_map(|i| if let Stmt::Fns { fns, .. } = i { Some(fns) } else { None });
    let mut main = main.flatten().filter(|def| def.name == "main");

    if main.any(|def| find_name_span(&analysis.sources, &def.span, "main") == found.home) {
        return Err("a program starts at `main`, so it keeps that name".into());
    }

    Ok(found)
}

/// Why something has to be called what it is, if others gave it the name.
fn keeps_its_name(analysis: &Analysis, path: &Path, offset: usize, std_cache: &StdCache) -> Option<String> {
    let idx = SymbolIndex::build(&analysis.file);
    let (_, text) = find_source_file(analysis, path, std_cache)?;
    let (name, word) = word_at(text, offset)?;
    let resolved = resolve_at(analysis, &idx, path, word.start, std_cache)?;

    if resolved.name_in_crate().is_some() {
        return Some(format!("`{name}` belongs to a Rust crate"));
    }

    if let Resolved::TypeAlias { def, .. } = &resolved {
        let of = trait_of_type(analysis, def).filter(|of| !idx.traits.contains_key(of.as_str()))?;
        return Some(format!("`{name}` is a type of the trait `{}`, so it keeps that name", short_name(&of)));
    }

    let Resolved::Fn { def, .. } = &resolved else { return None };

    if def.is_c {
        return Some(format!("`{name}` is what the C library calls it"));
    }

    // `drop` for `Drop`, which has no code.
    let of = idx.methods.values().flatten().find(|(f, _)| f.span == def.span)?.1.as_ref()?;
    let is_known = idx.traits.contains_key(of.as_str());
    (!is_known).then(|| format!("`{name}` is a method of the trait `{}`, so it keeps that name", short_name(of)))
}

pub fn rename(
    analysis: &Analysis,
    path: &Path,
    offset: usize,
    new: &str,
    open: &HashMap<PathBuf, String>,
    folders: &[PathBuf],
    std_cache: &StdCache,
    encoding: PositionEncoding,
) -> Result<Json, String> {
    let found = can_rename(analysis, path, offset, std_cache)?;
    let tokens = lex(new).tokens;

    if tokens.len() != 1 || tokens[0].kind != TokenKind::Ident || tokens[0].range != (0..new.len()) {
        return Err(format!("`{new}` can't be a name"));
    }

    if is_type(new) != is_type(&found.name) {
        let first = if is_type(&found.name) { "a capital" } else { "a small" };
        return Err(format!("`{}` starts with {first} letter, so its new name must too", found.name));
    }

    let own_name = format!("{0}.{0}", found.name);
    let has_name_of_module = analysis.file.items.iter().any(|item| match item {
        Stmt::Struct(StructDef { name, span, .. }) | Stmt::Enum(EnumDef { name, span, .. }) => {
            name.ends_with(&own_name) && span.contains(&found.home.start)
        }
        _ => false,
    });
    let mut files = open.clone();
    let mut changes = Vec::new();
    // Where the uses are when it is done.
    let mut expected = Vec::new();

    for (file, text, range) in analysis.sources.files() {
        let uses: Vec<&Use> = found.uses.iter().filter(|u| range.contains(&u.span.start)).collect();

        if uses.is_empty() {
            continue;
        }

        let lines = LineIndex::new(text);
        // `use Crate.Money` brings the type `Money.Money` too, but not a `Money.Coin`.
        let is_of_module = has_name_of_module && brings_module(text, &found.name);
        let mut edits = Vec::new();
        let mut changed = String::new();
        let mut done = 0;

        for u in uses {
            let span = u.span.start - range.start..u.span.end - range.start;

            // `{ mut total }` becomes `{ total: mut sum }`: the `mut` is the variable's.
            let start = if u.short.is_some() { start_with_mut(text, span.start) } else { span.start };
            let its_mut = &text[start..span.start];
            let span = start..span.end;

            // `{ total }` becomes `{ total: sum }`, or `{ sum: total }`, and `~total` becomes `~total:sum`.
            let space = if text[..span.start].ends_with('~') { "" } else { " " };
            let (before, after) = match u.short {
                Some(true) => (String::new(), format!(":{space}{its_mut}{}", found.name)),
                Some(false) => (format!("{}:{space}{its_mut}", found.name), String::new()),
                None if is_of_module && !text[..span.start].ends_with('.') => {
                    (format!("{}.", found.name), String::new())
                }
                None => (String::new(), String::new()),
            };

            changed.push_str(&text[done..span.start]);
            changed.push_str(&before);
            expected.push((file.to_string(), changed.len()));
            changed.push_str(new);
            changed.push_str(&after);
            done = span.end;
            edits.push(Json::Object(vec![
                ("range".into(), lines.span_to_range(&span, encoding).to_json()),
                ("newText".into(), Json::Str(format!("{before}{new}{after}"))),
            ]));
        }

        changed.push_str(&text[done..]);
        let real = files.keys().find(|p| nozomi_compiler::program::same_file(&p.to_string_lossy(), file)).cloned();
        files.insert(real.unwrap_or_else(|| PathBuf::from(file)), changed);
        changes.push((path_to_uri(Path::new(file)), Json::Array(edits)));
    }

    check(analysis, &found, new, path, &files, &expected, std_cache)?;

    let mut elsewhere = None;
    each_other_program(analysis, &found, folders, open, std_cache, |other, uses, is_of_package| {
        let what = if is_of_package { "program" } else { "package" };
        let place = other.sources.place(&uses[0].span);
        elsewhere = Some(format!("another {what} uses `{}` too, in {place}", found.name));
        false
    });

    if let Some(place) = elsewhere {
        let message = format!("{place}. A rename changes only this one, so change the name in both by hand");
        return Err(message);
    }

    Ok(Json::Object(vec![("changes".into(), Json::Object(changes))]))
}

fn is_type(name: &str) -> bool {
    name.starts_with(char::is_uppercase)
}

/// Does this file have a `mod Money` or a `use Crate.Money`, and no `use` of the type in it?
fn brings_module(text: &str, name: &str) -> bool {
    let items = parse_file(text).0.items;
    let uses = items.iter().filter_map(|item| if let Stmt::Use { names, .. } = item { Some(names) } else { None });
    let paths: Vec<&[String]> =
        uses.flatten().map(|u| &u.path[..]).filter(|p| p.last().is_some_and(|l| l == name)).collect();
    let is_type = |path: &&[String]| path.len() > 1 && path[path.len() - 2] == name;
    let has_mod = items.iter().any(|item| matches!(item, Stmt::Mod { name: module, .. } if module == name));
    !paths.iter().any(is_type) && (has_mod || !paths.is_empty())
}

/// Where the `mut` before this name starts, or the name itself.
fn start_with_mut(text: &str, name: usize) -> usize {
    let before = text[..name].trim_end();
    let start = before.strip_suffix("mut").filter(|rest| rest.ends_with(['{', ',', ' ', '\n']) && before.len() < name);
    start.map_or(name, str::len)
}

/// Check the renamed program: it has no new errors, and the new name means the
/// same thing in all the places where the old one did, and in no others.
fn check(
    before: &Analysis,
    found: &Found,
    new: &str,
    path: &Path,
    files: &HashMap<PathBuf, String>,
    expected: &[(String, usize)],
    std_cache: &StdCache,
) -> Result<(), String> {
    let source =
        files.iter().find(|(p, _)| nozomi_compiler::program::same_file(&p.to_string_lossy(), &path.to_string_lossy()));
    let source = source.map(|s| s.1.clone()).or_else(|| std::fs::read_to_string(path).ok()).unwrap_or_default();
    // Ownership doesn't depend on names.
    let after = build::analyze_while(&path.to_string_lossy(), &source, files, || false);
    let known = if before.are_types_right { &[][..] } else { &before.errors };

    if after.errors.len() > known.len() {
        let known: Vec<&str> = known.iter().map(|e| e.message.as_str()).collect();
        let error = after.errors.iter().find(|e| !known.contains(&e.message.as_str())).unwrap_or(&after.errors[0]);
        let place = after.sources.place(&error.span);
        return Err(format!("`{}` can't be called `{new}`: {} ({place})", found.name, error.message));
    }

    let (file, at) = &expected[0];
    let uses = find(&after, Path::new(file), *at, std_cache).map(|f| f.uses).unwrap_or_default();

    let places = uses.iter().map(|u| {
        let (file, _, at) = after.sources.locate(&u.span);
        (file.to_string(), at.start)
    });

    if places.eq(expected.iter().cloned()) {
        Ok(())
    } else {
        Err(format!("`{}` can't be called `{new}`: there is another `{new}`, and they would be mixed up", found.name))
    }
}

/// Calls `see` with each other program that uses the name, its uses in files that weren't seen yet,
/// and whether it is of the package that has the name. They are looked for in the `folders` of the
/// editor, and in the repository, until `see` says no.
fn each_other_program(
    analysis: &Analysis,
    found: &Found,
    folders: &[PathBuf],
    open: &HashMap<PathBuf, String>,
    std_cache: &StdCache,
    mut see: impl FnMut(&Analysis, &[&Use], bool) -> bool,
) {
    let real = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    let package = |file: &Path| Some(real(find_manifest(file)?.parent()?));

    let (home, _, at) = analysis.sources.locate(&found.home);

    if StdCache::is_std_compiler_path(home) {
        return;
    }

    let here = real(Path::new(home));
    let Some(own) = package(&here) else { return };
    let mut known: Vec<PathBuf> = analysis.sources.files().map(|(file, _, _)| real(Path::new(file))).collect();
    let open: HashMap<PathBuf, String> = open.iter().map(|(p, text)| (real(p), text.clone())).collect();
    let text_of = |file: &Path| {
        let written = open.get(file).cloned();
        written.or_else(|| std::fs::read_to_string(file).ok()).unwrap_or_default()
    };

    // The package can be beside the folder that the editor was started in.
    let window = folders.iter().map(|f| real(f));
    let repository = here.ancestors().find(|f| f.join(".git").exists()).map(Path::to_path_buf);
    let mut files: BTreeSet<PathBuf> = window.chain(repository).flat_map(|folder| source_files(&folder)).collect();
    files.extend(open.keys().cloned());
    let mut seen = Vec::new();

    for file in &files {
        if known.contains(file) {
            continue;
        }

        let text = text_of(file);

        if !text.contains(&found.name) || words(&text, &found.name).is_empty() {
            continue;
        }

        let main = main_file_with(file, &open).unwrap_or_else(|| file.clone());

        if seen.contains(&main) || !packages::folders(&main).iter().any(|f| real(f) == own) {
            continue;
        }

        let other = build::analyze_while(&main.to_string_lossy(), &text_of(&main), &open, || false);
        let uses = find(&other, &here, at.start, std_cache).map(|f| f.uses).unwrap_or_default();
        let is_new = |u: &&Use| !known.contains(&real(Path::new(other.sources.locate(&u.span).0)));
        let theirs: Vec<&Use> = uses.iter().filter(is_new).collect();

        if !theirs.is_empty() && !see(&other, &theirs, package(&main).as_ref() == Some(&own)) {
            return;
        }

        known.extend(other.sources.files().map(|(file, _, _)| real(Path::new(file))));
        seen.push(main);
    }
}

/// The offset of a position in the text that was checked.
pub fn offset_of(
    analysis: &Analysis,
    path: &Path,
    pos: Position,
    std_cache: &StdCache,
    encoding: PositionEncoding,
) -> Option<usize> {
    let (_, text) = find_source_file(analysis, path, std_cache)?;
    Some(LineIndex::new(text).position_to_offset(pos, encoding))
}
