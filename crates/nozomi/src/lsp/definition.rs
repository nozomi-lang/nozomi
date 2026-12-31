//! `textDocument/definition`: jump to local, module, and `std/*.nz` definitions.

use crate::lsp::nav::{find_source_file, resolve_at, SymbolIndex};
use crate::lsp::position::{path_to_uri, LineIndex, Position, PositionEncoding};
use crate::lsp::std_cache::StdCache;
use nozomi_compiler::ast::Span;
use nozomi_compiler::build::Analysis;
use nozomi_compiler::json::Json;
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

    let target_span = resolved.definition(analysis)?;
    location_json(analysis, &target_span, std_cache, encoding)
}

pub fn location_json(
    analysis: &Analysis,
    span: &Span,
    std_cache: &StdCache,
    encoding: PositionEncoding,
) -> Option<Json> {
    if span.start == 0 && span.end == 0 && analysis.sources.whole().is_empty() {
        return None;
    }

    let (path, text, local) = analysis.sources.locate(span);

    // What the compiler wrote itself, such as the `default` of a type, is in no file.
    if StdCache::is_std_compiler_path(path) && !std_cache.has(path) {
        return None;
    }

    let real_path = std_cache.resolve_path(path);
    let uri = path_to_uri(&real_path);
    let range = LineIndex::new(text).span_to_range(&local, encoding);
    Some(Json::Object(vec![("uri".into(), Json::Str(uri)), ("range".into(), range.to_json())]))
}
