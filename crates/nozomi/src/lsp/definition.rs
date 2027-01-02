//! `textDocument/definition`: jump to local, module, and `std/*.nz` definitions.

use crate::lsp::crates::{location_in_crate, name_there, place_in_crate};
use crate::lsp::diagnostics::Places;
use crate::lsp::nav::{find_source_file, resolve_at, Resolved, SymbolIndex};
use crate::lsp::position::{path_to_uri, LineIndex, LspRange, Position, PositionEncoding};
use crate::lsp::std_cache::StdCache;
use nozomi_compiler::ast::Span;
use nozomi_compiler::build::Analysis;
use nozomi_compiler::json::Json;
use nozomi_compiler::link::built_in_line;
use std::path::Path;

pub fn definition(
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

    // The compiler has it itself, and no program reads that file.
    if let Resolved::BuiltinMethod { std_def: None, name, of, .. } = &resolved {
        let (path, text, span) = built_in_line(of, name)?;
        return Some(location(&std_cache.resolve_path(&path), LineIndex::new(text).span_to_range(&span, encoding)));
    }

    if let Some(place) = place_in_crate(analysis, &resolved) {
        if let Some((file, range)) = location_in_crate(&place, name_there(&resolved), encoding) {
            return Some(location(&file, range));
        }
    }

    let target_span = resolved.definition(analysis)?;
    location_json(&mut Places::new(&analysis.sources, encoding), &target_span, std_cache)
}

pub fn location_json(places: &mut Places, span: &Span, std_cache: &StdCache) -> Option<Json> {
    if span.start == 0 && span.end == 0 && places.sources.whole().is_empty() {
        return None;
    }

    let (path, range) = places.range(span);

    // What the compiler wrote itself, such as the `default` of a type, is in no file.
    if StdCache::is_std_compiler_path(path) && !std_cache.has(path) {
        return None;
    }

    Some(location(&std_cache.resolve_path(path), range))
}

fn location(file: &Path, range: LspRange) -> Json {
    Json::Object(vec![("uri".into(), Json::Str(path_to_uri(file))), ("range".into(), range.to_json())])
}
