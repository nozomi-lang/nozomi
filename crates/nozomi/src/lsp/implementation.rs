//! `textDocument/implementation`: the `impl` blocks of a trait, and the methods
//! in them that a trait method has.

use crate::lsp::definition::location_json;
use crate::lsp::diagnostics::Places;
use crate::lsp::nav::{find_name_span, find_source_file, head_line, resolve_at, Resolved, SymbolIndex};
use crate::lsp::position::{LineIndex, Position, PositionEncoding};
use crate::lsp::std_cache::StdCache;
use nozomi_compiler::ast::{Span, Stmt};
use nozomi_compiler::build::Analysis;
use nozomi_compiler::eval::type_last_name;
use nozomi_compiler::json::Json;
use std::path::Path;

pub fn implementation(
    analysis: &Analysis,
    doc_path: &Path,
    pos: Position,
    std_cache: &StdCache,
    encoding: PositionEncoding,
) -> Option<Json> {
    let (_, file_text) = find_source_file(analysis, doc_path, std_cache)?;
    let line_idx = LineIndex::new(file_text);
    let byte_offset = line_idx.position_to_offset(pos, encoding);
    let sym_idx = SymbolIndex::build(&analysis.file);
    let resolved = resolve_at(analysis, &sym_idx, doc_path, byte_offset, std_cache)?;

    let spans = match &resolved {
        Resolved::Trait { def, .. } => trait_impls(analysis, &def.name, None),
        Resolved::TraitVal { val, .. } => {
            let owner = sym_idx
                .traits
                .values()
                .find(|t| t.items.iter().any(|i| matches!(i, Stmt::Val(v) if v.span == val.span)))?;
            trait_impls(analysis, &owner.name, Some(&val.name))
        }
        Resolved::Fn { def, .. } => {
            let owner = sym_idx.methods.values().flatten().find(|(f, _)| f.span == def.span)?.1.clone()?;
            trait_impls(analysis, &owner, Some(&def.name))
        }
        _ => return None,
    };

    let mut places = Places::new(&analysis.sources, encoding);
    let locations = spans.iter().filter_map(|span| location_json(&mut places, span, std_cache)).collect();
    Some(Json::Array(locations))
}

/// The `impl` blocks of the trait `trait_name`: the head of each one, or, with
/// `method`, the name of that method in each of them.
fn trait_impls(analysis: &Analysis, trait_name: &str, method: Option<&str>) -> Vec<Span> {
    let sources = &analysis.sources;
    let mut spans = Vec::new();

    for item in &analysis.file.items {
        let Stmt::Impl(imp) = item else { continue };
        if imp.trait_name.as_ref().and_then(type_last_name).as_deref() != Some(trait_name) {
            continue;
        }

        match method {
            None => spans.push(head_line(sources, &imp.span)),
            Some(name) => {
                for member in &imp.items {
                    if let Stmt::Fns { fns, .. } = member {
                        for f in fns.iter().filter(|f| f.name == name) {
                            spans.push(find_name_span(sources, &f.span, &f.name));
                        }
                    }
                }
            }
        }
    }

    spans
}
