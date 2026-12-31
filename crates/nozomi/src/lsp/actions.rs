//! `textDocument/formatting` and `textDocument/codeAction`.

use crate::lsp::diagnostics::{diagnostic_json, Places, SEVERITY_ERROR, SEVERITY_WARNING};
use crate::lsp::position::{path_to_uri, LineIndex, LspRange, PositionEncoding};
use crate::lsp::std_cache::StdCache;
use nozomi_compiler::build::Analysis;
use nozomi_compiler::check::CheckError;
use nozomi_compiler::fix::Applies;
use nozomi_compiler::json::Json;
use nozomi_compiler::program::same_file;
use nozomi_syntax::table::{HashMap, New};
use std::path::Path;

/// Format `source` via `nozomi_syntax::format::format` and return LSP `TextEdit[]`.
pub fn format_document(source: &str, encoding: PositionEncoding) -> Vec<Json> {
    let formatted = nozomi_syntax::format::format(source);

    if formatted == source {
        return Vec::new();
    }

    let parses = |text: &str| nozomi_syntax::parser::parse_file(text).1.is_empty();

    if parses(source) && !parses(&formatted) {
        eprintln!("nozomi lsp: formatter produced unparseable output; skipping edits");
        return Vec::new();
    }

    // Trim common prefix and suffix on char boundaries (never splitting `\r\n`).
    let mut prefix = common_prefix_bytes(source, &formatted);

    while prefix > 0 && (is_mid_crlf(source, prefix) || is_mid_crlf(&formatted, prefix)) {
        prefix -= 1;
    }

    let mut suffix = common_suffix_bytes(&source[prefix..], &formatted[prefix..]);

    while suffix > 0
        && (is_mid_crlf(source, source.len() - suffix) || is_mid_crlf(&formatted, formatted.len() - suffix))
    {
        suffix -= 1;
    }

    let old_end = source.len() - suffix;
    let new_end = formatted.len() - suffix;
    let idx = LineIndex::new(source);
    let range = idx.span_to_range(&(prefix..old_end), encoding);
    vec![Json::Object(vec![
        ("range".into(), range.to_json()),
        ("newText".into(), Json::Str(formatted[prefix..new_end].to_string())),
    ])]
}

fn is_mid_crlf(s: &str, idx: usize) -> bool {
    let b = s.as_bytes();
    idx > 0 && idx < b.len() && b[idx - 1] == b'\r' && b[idx] == b'\n'
}

fn common_prefix_bytes(a: &str, b: &str) -> usize {
    let mut n = 0;

    for (ca, cb) in a.chars().zip(b.chars()) {
        if ca != cb {
            break;
        }

        n += ca.len_utf8();
    }

    n
}

fn common_suffix_bytes(a: &str, b: &str) -> usize {
    let mut n = 0;

    for (ca, cb) in a.chars().rev().zip(b.chars().rev()) {
        if ca != cb {
            break;
        }

        n += ca.len_utf8();
    }

    n
}

/// Build LSP `CodeAction[]` for `doc_path` overlapping `request_range`.
/// Returns an empty list if the document changed since `analysis` was produced.
#[allow(clippy::too_many_arguments)]
pub fn code_actions(
    analysis: &mut Analysis,
    doc_path: &Path,
    doc_text: &str,
    doc_version: Option<i64>,
    request_range: LspRange,
    only: Option<&[String]>,
    supports_document_changes: bool,
    std_cache: &StdCache,
    encoding: PositionEncoding,
) -> Vec<Json> {
    if let Some(only) = only {
        if !only.is_empty() && !only.iter().any(|k| k == "quickfix" || k.starts_with("quickfix.") || k.is_empty()) {
            return Vec::new();
        }
    }

    let doc_str = doc_path.to_string_lossy();
    // Verify the document in `analysis` still matches the live buffer verbatim.
    let analyzed_text = analysis.sources.files().find(|(p, _, _)| same_file(p, &doc_str)).map(|(_, text, _)| text);

    if analyzed_text != Some(doc_text) {
        return Vec::new();
    }

    let is_asked = |e: &CheckError, places: &mut Places| {
        let edits = e.fix.iter().flat_map(|f| &f.edits).map(|edit| &edit.span);
        let is_here = |(path, range): (&str, LspRange)| same_file(path, &doc_str) && range.overlaps(request_range);
        std::iter::once(&e.span).chain(edits).any(|span| is_here(places.range(span)))
    };
    let mut places = Places::new(&analysis.sources, encoding);

    if analysis.errors.iter().any(|e| is_asked(e, &mut places)) {
        analysis.try_edits();
    }

    let mut actions = Vec::new();
    let mut places = Places::new(&analysis.sources, encoding);
    let problems = analysis
        .errors
        .iter()
        .map(|e| (e, SEVERITY_ERROR))
        .chain(analysis.warnings.iter().map(|w| (w, SEVERITY_WARNING)));

    for (problem, severity) in problems {
        let Some(fix) = &problem.fix else { continue };

        if fix.edits.is_empty() {
            continue;
        }

        let (diag_path, diag_range) = places.range(&problem.span);
        let mut touches_doc = same_file(diag_path, &doc_str) && diag_range.overlaps(request_range);

        let mut edits_by_file: HashMap<String, Vec<Json>> = HashMap::new();
        let mut valid = true;

        for edit in &fix.edits {
            let (edit_path, edit_text, at) = analysis.sources.locate(&edit.span);

            if StdCache::is_std_compiler_path(edit_path)
                || at.start > at.end
                || at.end > edit_text.len()
                || !edit_text.is_char_boundary(at.start)
                || !edit_text.is_char_boundary(at.end)
            {
                valid = false;
                break;
            }

            let (_, range) = places.range(&edit.span);

            if same_file(edit_path, &doc_str) && range.overlaps(request_range) {
                touches_doc = true;
            }

            let edit_uri = path_to_uri(&std_cache.resolve_path(edit_path));
            edits_by_file.entry(edit_uri).or_default().push(Json::Object(vec![
                ("range".into(), range.to_json()),
                ("newText".into(), Json::Str(edit.new.clone())),
            ]));
        }

        if !valid || !touches_doc || edits_by_file.is_empty() {
            continue;
        }

        let is_preferred = fix.applies == Applies::Machine;
        let title = action_title(problem);
        let diag = diagnostic_json(&mut places, problem, severity, std_cache);
        let doc_uri = path_to_uri(doc_path);

        let workspace_edit = if supports_document_changes {
            let doc_edits: Vec<Json> = edits_by_file
                .into_iter()
                .map(|(uri, edits)| {
                    let version =
                        if uri == doc_uri { doc_version.map(Json::Int).unwrap_or(Json::Null) } else { Json::Null };
                    Json::Object(vec![
                        (
                            "textDocument".into(),
                            Json::Object(vec![("uri".into(), Json::Str(uri)), ("version".into(), version)]),
                        ),
                        ("edits".into(), Json::Array(edits)),
                    ])
                })
                .collect();
            Json::Object(vec![("documentChanges".into(), Json::Array(doc_edits))])
        } else {
            let changes = edits_by_file.into_iter().map(|(uri, edits)| (uri, Json::Array(edits))).collect();
            Json::Object(vec![("changes".into(), Json::Object(changes))])
        };

        actions.push(Json::Object(vec![
            ("title".into(), Json::Str(title)),
            ("kind".into(), Json::Str("quickfix".into())),
            ("diagnostics".into(), Json::Array(vec![diag])),
            ("isPreferred".into(), Json::Bool(is_preferred)),
            ("edit".into(), workspace_edit),
        ]));
    }

    actions
}

fn action_title(problem: &CheckError) -> String {
    if let Some(help) = &problem.help {
        let first = help.lines().next().unwrap_or(help).trim();

        if !first.is_empty() && first.len() <= 90 {
            return format!("Fix [{}]: {first}", problem.code);
        }
    }

    format!("Fix [{}]: {}", problem.code, problem.message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lsp::position::Position;
    use nozomi_compiler::build;
    use std::path::PathBuf;

    #[test]
    fn code_actions_return_empty_when_document_changed_since_analysis() {
        let path = PathBuf::from("/virtual/stale.nz");
        let old = "let main () =\n  let a = \"hi\"\n  let b = a\n  print \"#{a} #{b}\"\n";
        let new = "let main () =\n  let a = \"hi\"\n  let b = a.clone\n  print \"#{a} #{b}\"\n";
        let mut analysis = build::analyze(&path.to_string_lossy(), old, &HashMap::new());
        let cache = StdCache::init();
        let range = LspRange { start: Position { line: 0, character: 0 }, end: Position { line: 4, character: 0 } };
        let same =
            code_actions(&mut analysis, &path, old, Some(1), range, None, false, &cache, PositionEncoding::Utf16);
        assert!(!same.is_empty());
        let stale =
            code_actions(&mut analysis, &path, new, Some(2), range, None, false, &cache, PositionEncoding::Utf16);
        assert!(stale.is_empty(), "stale document must receive no edits");
    }
}
