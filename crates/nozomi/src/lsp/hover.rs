//! `textDocument/hover`: inferred `val` signatures, types, and `///` doc comments.

use crate::lsp::crates::place_in_crate;
use crate::lsp::nav::{
    doc_above, doc_comment, expr_type, find_source_file, find_variant_span, format_fn_val, head_line, resolve_at,
    Resolved, SymbolIndex, TypeFormatter,
};
use crate::lsp::position::{LineIndex, Position, PositionEncoding};
use crate::lsp::std_cache::StdCache;
use nozomi_compiler::ast::*;
use nozomi_compiler::build::Analysis;
use nozomi_compiler::check::Ty;
use nozomi_compiler::json::Json;
use nozomi_compiler::link::{built_in_doc, short_name};
use std::path::Path;

pub fn hover(
    analysis: &Analysis,
    doc_path: &Path,
    pos: Position,
    std_cache: &StdCache,
    encoding: PositionEncoding,
) -> Option<Json> {
    let (file_range, file_text) = find_source_file(analysis, doc_path, std_cache)?;
    let line_idx = LineIndex::new(file_text);
    let byte_offset = line_idx.position_to_offset(pos, encoding);
    let sym_idx = SymbolIndex::build(&analysis.file);
    let resolved = resolve_at(analysis, &sym_idx, doc_path, byte_offset, std_cache)?;

    let resolved = match resolved {
        Resolved::Both { local, .. } => *local,
        other => other,
    };

    let (code, doc, at_span) = describe(analysis, resolved)?;

    let markdown = match doc {
        Some(doc) if !doc.is_empty() => format!("```nozomi\n{code}\n```\n\n{doc}"),
        _ => format!("```nozomi\n{code}\n```"),
    };

    let mut fields = vec![(
        "contents".into(),
        Json::Object(vec![("kind".into(), Json::Str("markdown".into())), ("value".into(), Json::Str(markdown))]),
    )];

    if at_span.start >= file_range.start && at_span.end <= file_range.end {
        let local = (at_span.start - file_range.start)..(at_span.end - file_range.start);
        fields.push(("range".into(), line_idx.span_to_range(&local, encoding).to_json()));
    }

    Some(Json::Object(fields))
}

const ABOUT_CHAINS: &str = "A lazy chain: its steps run once, when something asks for the items.";

/// The line of code that says what something is, its doc comment, and where it was found.
pub fn describe(analysis: &Analysis, resolved: Resolved) -> Option<(String, Option<String>, Span)> {
    let of_crate = place_in_crate(analysis, &resolved).map(|place| place.about).filter(|about| !about.is_empty());
    let (code, doc, at_span) = describe_own(analysis, resolved)?;
    let doc = match (doc, of_crate) {
        (Some(doc), Some(more)) => Some(format!("{doc}\n\n{more}")),
        (doc, of_crate) => doc.or(of_crate),
    };
    Some((code, doc, at_span))
}

fn describe_own(analysis: &Analysis, resolved: Resolved) -> Option<(String, Option<String>, Span)> {
    Some(match resolved {
        Resolved::Fn { def, owner, at_span } => {
            let sig = format_fn_val(analysis, def, owner);
            let doc = doc_comment(analysis, &def.span);
            (sig, doc, at_span)
        }
        Resolved::Local { name, mutable, def_span, ty, borrow, at_span } => {
            let mut fmt = TypeFormatter::new(analysis, at_span.clone(), &[]);

            let ty_str = match &ty {
                Some(t) => fmt.format_ty_with_borrow(t, borrow.as_deref()),
                None => borrow.as_deref().map(nozomi_compiler::print::ty).unwrap_or_else(|| "_".into()),
            };

            let kw = if mutable { "let mut " } else { "let " };
            let is_chain = matches!(&ty, Some(Ty::Con(n, _)) if n == LAZY);
            let doc = doc_above(&analysis.sources, &def_span).or_else(|| is_chain.then(|| ABOUT_CHAINS.into()));
            (format!("{kw}{name}: {ty_str}"), doc, at_span)
        }
        Resolved::Const { name, written_ty, value, def_span, at_span } => {
            let mut fmt = TypeFormatter::new(analysis, at_span.clone(), &[]);

            let ty_str = match expr_type(analysis, value) {
                Some(t) => fmt.format_ty_with_borrow(t, written_ty),
                None => written_ty.map(nozomi_compiler::print::ty).unwrap_or_else(|| "_".into()),
            };

            let doc = doc_comment(analysis, &def_span);
            (format!("val {} : {ty_str}", short_name(name)), doc, at_span)
        }
        Resolved::Struct { def, at_span } => {
            let (header, doc) = header(analysis, "struct", &def.name, &def.generics, &def.span);
            (header, doc, at_span)
        }
        Resolved::Enum { def, at_span } => {
            let (header, doc) = header(analysis, "enum", &def.name, &def.generics, &def.span);
            (header, doc, at_span)
        }
        Resolved::Trait { def, at_span } => {
            let (header, doc) = header(analysis, "trait", &def.name, &[], &def.span);
            (header, doc, at_span)
        }
        Resolved::TypeAlias { def, at_span } => {
            let header = analysis.sources.text(&def.span).trim().to_string();
            let doc = doc_comment(analysis, &def.span);
            (header, doc, at_span)
        }
        Resolved::Field { of, field_name, field_ty, instantiated, at_span } => {
            let mut fmt = TypeFormatter::new(analysis, at_span.clone(), &[]);

            let ty_str = match instantiated {
                Some(t) => fmt.format_ty_with_borrow(&t, Some(field_ty)),
                None => nozomi_compiler::print::ty(field_ty),
            };

            let doc = of.place(&analysis.sources, field_name).and_then(|sp| doc_above(&analysis.sources, &sp));
            (format!("{field_name}: {ty_str}"), doc, at_span)
        }
        Resolved::Variant { enum_def, variant, at_span } => {
            let payload = match &variant.payload {
                VariantPayload::None => String::new(),
                VariantPayload::Tuple(ts) => {
                    format!(" {}", ts.iter().map(nozomi_compiler::print::ty).collect::<Vec<_>>().join(" "))
                }
                VariantPayload::Record(fs) => {
                    let parts: Vec<String> =
                        fs.iter().map(|(n, t)| format!("{n}: {}", nozomi_compiler::print::ty(t))).collect();
                    format!(" {{ {} }}", parts.join(", "))
                }
            };

            let doc = find_variant_span(&analysis.sources, &enum_def.span, &variant.name)
                .and_then(|sp| doc_above(&analysis.sources, &sp));
            (format!("{}.{}{payload}", short_name(&enum_def.name), variant.name), doc, at_span)
        }
        Resolved::TraitVal { val, at_span } => {
            let sig = analysis.sources.text(&val.span).trim().to_string();
            let doc = doc_above(&analysis.sources, &val.span);
            (sig, doc, at_span)
        }
        Resolved::BuiltinMethod { name, sig, is_static, std_def, of, at_span } => {
            let rendered = format_builtin_val(&name, sig, is_static, std_def.map(|(d, _)| d));
            let doc = built_in_doc(&of, &name).or_else(|| doc_comment(analysis, &std_def?.0.span));
            (rendered, doc, at_span)
        }
        Resolved::Module { name, target_span, at_span } => {
            let doc = doc_above(&analysis.sources, &target_span);
            let label = if name.starts_with("use ") { name } else { format!("mod {name}") };
            (label, doc, at_span)
        }
        Resolved::TypeParam { def_span, at_span } => {
            let rest = &analysis.sources.whole()[def_span.start..];
            let end = rest.find([',', '>', '\n']).unwrap_or(rest.len());
            (rest[..end].trim().to_string(), None, at_span)
        }
        Resolved::Language { code, doc, at_span } => (code, Some(doc), at_span),
        Resolved::InterfaceJump { target_span, at_span } => {
            let first = analysis.sources.text(&target_span).lines().next().unwrap_or("").trim().to_string();
            let doc = doc_comment(analysis, &target_span);
            (first, doc, at_span)
        }
        Resolved::Cursor { .. } | Resolved::Both { .. } => return None,
    })
}

/// The first line of a type, and its doc comment.
fn header(analysis: &Analysis, kind: &str, name: &str, generics: &[String], span: &Span) -> (String, Option<String>) {
    // The code of a crate isn't here.
    if name.starts_with("Rust.") {
        let generics = if generics.is_empty() { String::new() } else { format!("<{}>", generics.join(", ")) };
        return (format!("{kind} {name}{generics}"), None);
    }

    (analysis.sources.text(&head_line(&analysis.sources, span)).trim().to_string(), doc_comment(analysis, span))
}

pub fn format_builtin_val(name: &str, sig: &str, is_static: bool, std_def: Option<&FnDef>) -> String {
    if is_static {
        return format!("val {name} : {sig}");
    }

    if let Some((_, rest)) = sig.split_once(" -> ") {
        let recv = match std_def.and_then(|d| d.receiver) {
            Some(Receiver::RefMut) => "&mut self",
            Some(Receiver::Value) => "self",
            _ => "&self",
        };

        return format!("val {name} : {recv} -> {rest}");
    }

    format!("val {name} : {sig}")
}
