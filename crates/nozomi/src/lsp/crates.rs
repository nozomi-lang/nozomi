//! What a name of a Rust crate leads to: the crate's own source, and what its author says there.

use crate::lsp::nav::{Fields, Resolved};
use crate::lsp::position::{LineIndex, LspRange, PositionEncoding};
use nozomi_compiler::build::Analysis;
use nozomi_compiler::link::{short_name, UseTarget};
use nozomi_compiler::rust_crates::{is_foreign, place_of, trait_method, Place};
use std::path::{Path, PathBuf};

/// Where the crate has this, if it is of one and the crate was read.
pub fn place_in_crate(analysis: &Analysis, resolved: &Resolved) -> Option<Place> {
    let find = |name: &str| {
        let path = name.strip_prefix("Rust.")?.split('#').next()?.replace('.', "::");
        place_of(Path::new(&analysis.main_path), &path)
    };
    // A method can have the same name.
    let field = |of: &str, name: &str| {
        let of = of.strip_prefix("Rust.")?.replace('.', "::");
        place_of(Path::new(&analysis.main_path), &format!("{of}.{name}"))
    };

    match resolved {
        Resolved::Fn { def, owner, .. } if is_foreign(def) => match (trait_method(&def.name), owner) {
            // A method of a trait for a type of Nozomi: the program names the trait in a `use`.
            (Some(method), _) => analysis.use_targets.iter().find_map(|(_, used)| match used {
                UseTarget::Item(name) => find(&format!("{name}.{method}")),
                _ => None,
            }),
            (None, Some(owner)) if !def.name.starts_with("Rust.") => find(&format!("{owner}.{}", def.name)),
            _ => find(&def.name),
        },
        Resolved::Struct { def, .. } => find(&def.name),
        Resolved::Enum { def, .. } => find(&def.name),
        Resolved::Trait { def, .. } => find(&def.name),
        Resolved::TypeAlias { def, .. } => find(&def.name),
        Resolved::Field { of: Fields::Struct(def), field_name, .. } => field(&def.name, field_name),
        Resolved::Field { of: Fields::Variant(def, variant), field_name, .. } => {
            field(&format!("{}.{}", def.name, variant.name), field_name)
        }
        Resolved::Variant { enum_def, variant, .. } => find(&format!("{}.{}", enum_def.name, variant.name)),
        // A crate, or a module of one.
        Resolved::Language { code, .. } => find(code),
        _ => None,
    }
}

/// The name of it in the source.
pub fn name_there<'r>(resolved: &'r Resolved) -> &'r str {
    let name = match resolved {
        Resolved::Language { code, .. } => code,
        _ => resolved.name_in_crate().unwrap_or_default(),
    };
    short_name(name).split('#').next().unwrap_or_default()
}

/// The file, and the name in it. There is none if the source isn't on this computer.
pub fn location_in_crate(place: &Place, name: &str, encoding: PositionEncoding) -> Option<(PathBuf, LspRange)> {
    let text = std::fs::read_to_string(&place.file).ok()?;
    let line = text.split_inclusive('\n').take(place.line - 1).map(str::len).sum::<usize>();
    let in_line = text[line..].char_indices().nth(place.column - 1).map_or(0, |(at, _)| at);
    let start = line + in_line;
    let named = name_from(&text[start..], name).map_or(start..start, |at| start + at..start + at + name.len());
    Some((place.file.clone(), LineIndex::new(&text).span_to_range(&named, encoding)))
}

/// Where a declaration has its name. Attributes can come first, and a macro has none. Neither has a
/// crate, or a module in a file of its own, which starts with its docs.
fn name_from(text: &str, name: &str) -> Option<usize> {
    const LINES: usize = 20;

    if name.is_empty() || ["/", "#!"].iter().any(|start| text.starts_with(start)) {
        return None;
    }

    let is_part = |c: char| c.is_alphanumeric() || c == '_';
    let end = text.match_indices('\n').nth(LINES).map_or(text.len(), |(at, _)| at);
    let all = text[..end].match_indices(name).map(|(at, _)| at);
    let is_whole = |at: &usize| !text[..*at].ends_with(is_part) && !text[at + name.len()..].starts_with(is_part);
    all.filter(is_whole).next()
}
