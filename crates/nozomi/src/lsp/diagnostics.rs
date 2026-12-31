//! Converting compiler errors and `nozomi lint` warnings to LSP diagnostics.

use crate::lsp::position::{path_to_uri, LineIndex, LspRange, PositionEncoding};
use crate::lsp::std_cache::StdCache;
use nozomi_compiler::build::Analysis;
use nozomi_compiler::check::CheckError;
use nozomi_compiler::json::Json;
use nozomi_compiler::link::Sources;
use nozomi_syntax::table::{HashMap, New};

pub const SEVERITY_ERROR: i64 = 1;
pub const SEVERITY_WARNING: i64 = 2;

const UNNECESSARY_CODES: &[&str] =
    &["unused-variable", "unused-mut", "unused-use", "unused-function", "unreachable-code", "unreachable-arm"];

/// Group all diagnostics of an `Analysis` by file URI.
/// Files in `analysis.sources` that are not part of `std/` are included with
/// an empty list when they have no diagnostics, so stale diagnostics get cleared.
pub fn collect(analysis: &Analysis, std_cache: &StdCache, encoding: PositionEncoding) -> HashMap<String, Vec<Json>> {
    let mut by_uri: HashMap<String, Vec<Json>> = HashMap::new();

    for (path, _, _) in analysis.sources.files() {
        if !StdCache::is_std_compiler_path(path) {
            let uri = path_to_uri(&std_cache.resolve_path(path));
            by_uri.entry(uri).or_default();
        }
    }

    let mut places = Places::new(&analysis.sources, encoding);
    let mut push = |e: &CheckError, severity: i64| {
        let (path, _, _) = analysis.sources.locate(&e.span);

        if StdCache::is_std_compiler_path(path) {
            return;
        }

        let uri = path_to_uri(&std_cache.resolve_path(path));
        let diag = diagnostic_json(&mut places, e, severity, std_cache);
        by_uri.entry(uri).or_default().push(diag);
    };

    for e in &analysis.errors {
        push(e, SEVERITY_ERROR);
    }

    for w in &analysis.warnings {
        push(w, SEVERITY_WARNING);
    }

    by_uri
}

/// Where problems are, as an editor counts. A file can have thousands of them, so its lines are only
/// looked for once.
pub struct Places<'a> {
    pub sources: &'a Sources,
    encoding: PositionEncoding,
    /// By file.
    lines: HashMap<&'a str, LineIndex<'a>>,
}

impl<'a> Places<'a> {
    pub fn new(sources: &'a Sources, encoding: PositionEncoding) -> Self {
        Places { sources, encoding, lines: HashMap::new() }
    }

    /// The file that a span is in, and its lines there.
    pub fn range(&mut self, span: &std::ops::Range<usize>) -> (&'a str, LspRange) {
        let (path, text, at) = self.sources.locate(span);
        let lines = self.lines.entry(path).or_insert_with(|| LineIndex::new(text));
        (path, lines.span_to_range(&at, self.encoding))
    }
}

pub fn diagnostic_json(places: &mut Places, e: &CheckError, severity: i64, std_cache: &StdCache) -> Json {
    let (path, range) = places.range(&e.span);
    let uri = path_to_uri(&std_cache.resolve_path(path));

    let message = match &e.label {
        Some(label) if !label.is_empty() && !e.message.contains(label.as_str()) => {
            format!("{}: {label}", e.message)
        }
        _ => e.message.clone(),
    };

    let mut related = Vec::new();

    for (note_span, note_msg) in &e.notes {
        let (note_path, note_range) = places.range(note_span);
        let note_uri = path_to_uri(&std_cache.resolve_path(note_path));
        related.push(Json::Object(vec![
            (
                "location".into(),
                Json::Object(vec![("uri".into(), Json::Str(note_uri)), ("range".into(), note_range.to_json())]),
            ),
            ("message".into(), Json::Str(note_msg.clone())),
        ]));
    }

    if let Some(help) = &e.help {
        related.push(Json::Object(vec![
            ("location".into(), Json::Object(vec![("uri".into(), Json::Str(uri)), ("range".into(), range.to_json())])),
            ("message".into(), Json::Str(format!("help: {help}"))),
        ]));
    }

    let mut fields = vec![
        ("range".into(), range.to_json()),
        ("severity".into(), Json::Int(severity)),
        ("code".into(), Json::Str(e.code.into())),
        ("source".into(), Json::Str("nozomi".into())),
        ("message".into(), Json::Str(message)),
    ];

    if !related.is_empty() {
        fields.push(("relatedInformation".into(), Json::Array(related)));
    }

    if severity == SEVERITY_WARNING && UNNECESSARY_CODES.contains(&e.code) {
        fields.push(("tags".into(), Json::Array(vec![Json::Int(1)])));
    }

    Json::Object(fields)
}
