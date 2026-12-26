//! `textDocument/definition`: jump to local, module, and `std/*.nz` definitions.

use crate::lsp::nav::{
    find_field_span, find_name_span, find_source_file, find_variant_span, resolve_at, Resolved, SymbolIndex,
};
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

    let target_span: Span = match resolved {
        Resolved::Fn { def, .. } => find_name_span(&analysis.sources, &def.span, &def.name),
        Resolved::Local { def_span, .. } => def_span,
        Resolved::Const { def_span, .. } => def_span,
        Resolved::Struct { def, .. } => find_name_span(&analysis.sources, &def.span, &def.name),
        Resolved::Enum { def, .. } => find_name_span(&analysis.sources, &def.span, &def.name),
        Resolved::Trait { def, .. } => find_name_span(&analysis.sources, &def.span, &def.name),
        Resolved::TypeAlias { def, .. } => find_name_span(&analysis.sources, &def.span, &def.name),
        Resolved::Field { struct_def, field_name, .. } => {
            find_field_span(&analysis.sources, &struct_def.span, field_name)
                .unwrap_or_else(|| find_name_span(&analysis.sources, &struct_def.span, &struct_def.name))
        }
        Resolved::Variant { enum_def, variant, .. } => {
            find_variant_span(&analysis.sources, &enum_def.span, &variant.name)
                .unwrap_or_else(|| find_name_span(&analysis.sources, &enum_def.span, &enum_def.name))
        }
        Resolved::TraitVal { val, .. } => find_name_span(&analysis.sources, &val.span, &val.name),
        Resolved::BuiltinMethod { std_def: Some((def, _)), .. } => {
            find_name_span(&analysis.sources, &def.span, &def.name)
        }
        Resolved::BuiltinMethod { std_def: None, .. } => return None,
        Resolved::Module { target_span, .. } => target_span,
        Resolved::InterfaceJump { target_span, .. } => target_span,
    };

    location_json(analysis, &target_span, std_cache, encoding)
}

fn location_json(analysis: &Analysis, span: &Span, std_cache: &StdCache, encoding: PositionEncoding) -> Option<Json> {
    if span.start == 0 && span.end == 0 && analysis.sources.whole().is_empty() {
        return None;
    }

    let (path, text, local) = analysis.sources.locate(span);
    let real_path = std_cache.resolve_path(path);
    let uri = path_to_uri(&real_path);
    let range = LineIndex::new(text).span_to_range(&local, encoding);
    Some(Json::Object(vec![("uri".into(), Json::Str(uri)), ("range".into(), range.to_json())]))
}
