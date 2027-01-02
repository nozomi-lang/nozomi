//! `nozomi lsp`: zero-dependency stdio JSON-RPC Language Server.

mod actions;
mod completion;
mod crates;
mod definition;
mod diagnostics;
mod folding;
mod hints;
mod hover;
mod implementation;
mod late;
mod nav;
mod position;
mod protocol;
mod references;
mod signature;
mod std_cache;
mod symbols;
mod usual;

use crate::crash;
use crate::lsp::position::{uri_to_path, LineIndex, LspRange, Position, PositionEncoding};
use crate::lsp::protocol::{notification, read_message, request, response_err, response_ok, write_message};
use crate::lsp::std_cache::StdCache;
use nozomi_compiler::build::{self, Analysis, Step};
use nozomi_compiler::json::{self, Json};
use nozomi_compiler::program::same_file;
use nozomi_syntax::table::{HashMap, HashSet, New};
use std::collections::VecDeque;
use std::io::{self, BufReader, BufWriter, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

// Standard JSON-RPC / LSP error codes.
const ERR_PARSE_ERROR: i64 = -32700;
const ERR_INVALID_REQUEST: i64 = -32600;
const ERR_METHOD_NOT_FOUND: i64 = -32601;
const ERR_INVALID_PARAMS: i64 = -32602;
const ERR_INTERNAL_ERROR: i64 = -32603;
const ERR_SERVER_NOT_INITIALIZED: i64 = -32002;
const ERR_REQUEST_CANCELLED: i64 = -32800;
/// The text has changed since the question: editors ask again without a word.
const ERR_CONTENT_MODIFIED: i64 = -32801;
const ERR_REQUEST_FAILED: i64 = -32803;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum RequestId {
    Int(i64),
    Str(String),
}

impl RequestId {
    fn from_json(v: &Json) -> Option<Self> {
        match v {
            Json::Int(n) => Some(RequestId::Int(*n)),
            Json::Number(n) if n.fract() == 0.0 => Some(RequestId::Int(*n as i64)),
            Json::Str(s) => Some(RequestId::Str(s.clone())),
            _ => None,
        }
    }
}

enum Incoming {
    Message(Json),
    ParseError(String),
    Eof,
}

#[derive(Default)]
struct InboxState {
    queue: VecDeque<Incoming>,
    cancelled: HashSet<RequestId>,
    doc_generation: u64,
}

struct Inbox {
    state: Mutex<InboxState>,
    ready: Condvar,
}

impl Inbox {
    fn new() -> Arc<Self> {
        Arc::new(Inbox { state: Mutex::new(InboxState::default()), ready: Condvar::new() })
    }

    /// Add what arrived together in one step, so that the server doesn't check the
    /// first of several edits.
    fn push_all(&self, items: &mut Vec<Incoming>) {
        let mut s = self.state.lock().unwrap();

        for item in items.drain(..) {
            if let Incoming::Message(ref msg) = item {
                let method = msg.get("method").and_then(Json::str).unwrap_or("");

                if method == "$/cancelRequest" {
                    if let Some(id) = msg.get("params").and_then(|p| p.get("id")).and_then(RequestId::from_json) {
                        s.cancelled.insert(id);
                    }

                    continue;
                }

                if is_doc_sync_method(method) {
                    s.doc_generation = s.doc_generation.wrapping_add(1);
                }
            }

            s.queue.push_back(item);
        }

        self.ready.notify_one();
    }

    /// The next message, or `None` if there is none until then.
    fn pop(&self, until: Option<Instant>) -> Option<Incoming> {
        let mut s = self.state.lock().unwrap();

        while s.queue.is_empty() {
            s = match until {
                Some(until) => {
                    let left = until.checked_duration_since(Instant::now())?;
                    self.ready.wait_timeout(s, left).unwrap().0
                }
                None => self.ready.wait(s).unwrap(),
            };
        }

        s.queue.pop_front()
    }

    /// The next message, if it goes before a check: one more edit, or a completion, which
    /// doesn't need the check. Waits for one until then.
    fn pop_before_check(&self, until: Instant) -> Option<Json> {
        let mut s = self.state.lock().unwrap();

        while s.queue.is_empty() {
            let left = until.checked_duration_since(Instant::now())?;
            s = self.ready.wait_timeout(s, left).unwrap().0;
        }

        let goes_before = |m: &Json| {
            let method = m.get("method").and_then(Json::str).unwrap_or("");
            is_doc_sync_method(method) && m.get("id").is_none() || method == COMPLETION
        };

        match s.queue.pop_front()? {
            Incoming::Message(m) if goes_before(&m) => Some(m),
            other => {
                s.queue.push_front(other);
                None
            }
        }
    }

    fn is_empty(&self) -> bool {
        self.state.lock().unwrap().queue.is_empty()
    }

    fn generation(&self) -> u64 {
        self.state.lock().unwrap().doc_generation
    }

    fn take_cancelled(&self, id: &RequestId) -> bool {
        self.state.lock().unwrap().cancelled.remove(id)
    }
}

fn is_doc_sync_method(method: &str) -> bool {
    matches!(
        method,
        "textDocument/didOpen"
            | "textDocument/didChange"
            | "textDocument/didSave"
            | "textDocument/didClose"
            | FILES_CHANGED
    )
}

const COMPLETION: &str = "textDocument/completion";
/// An editor asks for a completion this soon after a letter.
const COMPLETION_COMES: Duration = Duration::from_millis(30);

/// How long nobody types before new errors are shown, and before the server looks for the one sign
/// that they all come from. Each letter of a name would have an error of its own.
const PAUSE: Duration = Duration::from_millis(500);
/// How long until also those are shown that the next lines can take away.
const LONG_PAUSE: Duration = Duration::from_secs(5);

/// The editor tells about changes in files that it was asked to watch.
const FILES_CHANGED: &str = "workspace/didChangeWatchedFiles";
/// What a Rust crate in a folder of the user is made of, and what lists it.
const WATCHED: [&str; 3] = ["**/*.rs", "**/Cargo.toml", "**/package.toml"];

/// Builds write into a `target`, also those of the server itself.
fn is_built(path: &Path) -> bool {
    path.components().any(|part| part.as_os_str() == "target")
}

/// Where somebody types, if what they wrote is the difference between these texts and in one line.
/// With Enter it is the new line.
fn typed_at(before: &str, after: &str) -> Option<usize> {
    let same = |a: (char, char)| (a.0 == a.1).then_some(a.0.len_utf8());
    let start: usize = before.chars().zip(after.chars()).map_while(same).sum();
    let (old, new) = (&before[start..], &after[start..]);
    let end: usize = old.chars().rev().zip(new.chars().rev()).map_while(same).sum();
    let (old, new) = (&old[..old.len() - end], &new[..new.len() - end]);

    let is_enter = new.matches('\n').count() == 1 && new.trim_start().is_empty();
    let is_typed = !old.contains('\n') && (is_enter || !new.contains('\n')) && old != new;
    is_typed.then_some(start + new.len())
}

struct OpenDoc {
    uri: String,
    version: Option<i64>,
    text: String,
}

fn of_step<'a>(step: Step, diags: impl IntoIterator<Item = &'a Json>) -> Vec<(Step, Json)> {
    diags.into_iter().map(|d| (step, d.clone())).collect()
}

fn has_broken_syntax(analysis: &Analysis) -> bool {
    analysis.errors.iter().any(|e| e.code == "syntax")
}

/// The program that a request is about, the file and the place in it.
type InProgram = (PathBuf, PathBuf, usize);

struct CachedProgram {
    analysis: Analysis,
    /// While the syntax is broken: the last check when it wasn't.
    before: Option<Analysis>,
    /// Also when its errors are about one sign by now.
    is_broken: bool,
    /// URIs that belong to this program and were previously published.
    uris: HashSet<String>,
}

struct Server<W: Write> {
    out: W,
    inbox: Arc<Inbox>,
    initialized: bool,
    shutting_down: bool,
    encoding: PositionEncoding,
    supports_document_changes: bool,
    supports_label_offsets: bool,
    can_watch_files: bool,
    std_cache: StdCache,
    /// Those that are open in the editor.
    folders: Vec<PathBuf>,
    open_docs: HashMap<PathBuf, OpenDoc>,
    /// Keyed by program main file path.
    programs: HashMap<PathBuf, CachedProgram>,
    /// Any file path -> program main file path key in `programs`.
    file_to_program: HashMap<PathBuf, PathBuf>,
    /// Files that changed again while their program was checked. The change is in the inbox.
    unchecked: Vec<PathBuf>,
    /// What the client shows for each URI that has something.
    published: HashMap<String, Vec<Json>>,
    /// The file and the place that something is typed in, if that is all that has changed.
    typed_in: Option<(String, Position)>,
    /// What is shown for the one sign that is missing or too many in a file. It stays there while
    /// somebody types in another line.
    slips: HashMap<String, Json>,
    /// What the last check of its program has found for each URI, and in which step.
    found: HashMap<String, Vec<(Step, Json)>>,
    /// Those that are shown and come from a later step than the types, where the text has them now.
    /// While somebody types something that an earlier step finds wrong, they stay.
    late: HashMap<String, Vec<(Step, Json)>>,
    after_pause: Option<AfterPause>,
}

/// While a line is half-written, it has errors only because of that, and other lines too.
struct AfterPause {
    until: Instant,
    /// Nobody has typed for the long pause then.
    is_long: bool,
    /// All that there is to show for these URIs.
    held_back: Vec<(String, Vec<Json>)>,
    /// These may have errors that all come from one sign.
    programs: Vec<PathBuf>,
}

/// Run the LSP server on stdin/stdout.
pub fn command(_args: &[String]) -> ExitCode {
    nozomi_compiler::rust_crates::keep_docs();
    let inbox = Inbox::new();
    let reader_inbox = Arc::clone(&inbox);
    std::thread::spawn(move || {
        let stdin = io::stdin();
        let mut reader = BufReader::new(stdin.lock());
        let mut arrived = Vec::new();
        let mut is_open = true;

        while is_open {
            arrived.push(match read_message(&mut reader) {
                Ok(Some(text)) => match json::parse(&text) {
                    Some(msg) => Incoming::Message(msg),
                    None => Incoming::ParseError("invalid JSON".into()),
                },
                Ok(None) => Incoming::Eof,
                Err(err) => {
                    eprintln!("nozomi lsp: read error: {err}");
                    Incoming::Eof
                }
            });
            is_open = !matches!(arrived.last(), Some(Incoming::Eof));

            // The next message, or its beginning, may be here already.
            if !is_open || reader.buffer().is_empty() {
                reader_inbox.push_all(&mut arrived);
            }
        }
    });

    let stdout = io::stdout();
    let writer = BufWriter::new(stdout.lock());
    let mut server = Server {
        out: writer,
        inbox,
        initialized: false,
        shutting_down: false,
        encoding: PositionEncoding::Utf16,
        supports_document_changes: false,
        supports_label_offsets: false,
        can_watch_files: false,
        std_cache: StdCache::init(),
        folders: Vec::new(),
        open_docs: HashMap::new(),
        programs: HashMap::new(),
        file_to_program: HashMap::new(),
        unchecked: Vec::new(),
        published: HashMap::new(),
        typed_in: None,
        slips: HashMap::new(),
        found: HashMap::new(),
        late: HashMap::new(),
        after_pause: None,
    };
    server.run()
}

impl<W: Write> Server<W> {
    fn send(&mut self, msg: &Json) {
        if let Err(err) = write_message(&mut self.out, msg) {
            eprintln!("nozomi lsp: write error: {err}");
        }
    }

    fn run(&mut self) -> ExitCode {
        loop {
            let until = self.after_pause.as_ref().map(|after| after.until);

            self.tell_of_a_crash();

            let Some(message) = self.inbox.pop(until) else {
                self.show_all_after_pause();
                continue;
            };

            match message {
                Incoming::Eof => {
                    return if self.shutting_down { ExitCode::SUCCESS } else { ExitCode::FAILURE };
                }
                Incoming::ParseError(msg) => {
                    self.send(&response_err(Json::Null, ERR_PARSE_ERROR, &msg));
                }
                Incoming::Message(msg) => {
                    if let Some(code) = self.handle_message(msg) {
                        return code;
                    }
                }
            }
        }
    }

    /// The server goes on after one, so somebody has to say it. Once is enough.
    fn tell_of_a_crash(&mut self) {
        const ERROR: i64 = 1;
        let Some(text) = crash::for_editor() else { return };
        let params = Json::Object(vec![("type".into(), Json::Int(ERROR)), ("message".into(), Json::Str(text))]);
        self.send(&notification("window/showMessage", params));
    }

    /// Any message stops the search. It starts again when that is answered, unless it is an edit.
    fn show_all_after_pause(&mut self) {
        let Some(mut after) = self.after_pause.take() else { return };
        let generation = self.inbox.generation();

        while let Some(key) = after.programs.last() {
            let inbox = Arc::clone(&self.inbox);
            let program = self.programs.get_mut(key);
            let search = || program.is_some_and(|p| p.analysis.find_one_slip(&|| inbox.is_empty()));
            let is_found = catch_unwind(AssertUnwindSafe(search)).unwrap_or_else(|panic_val| {
                eprintln!("nozomi lsp: compiler panicked while looking for one sign: {}", panic_message(panic_val));
                false
            });
            let key = key.clone();

            if !is_found && !self.inbox.is_empty() {
                self.after_pause = Some(after);
                return;
            }

            if let Some(mut program) = self.programs.remove(&key) {
                let found = if is_found { None } else { self.look_beside(&mut program.analysis) };
                self.slips.retain(|uri, _| !program.uris.contains(uri));

                if is_found {
                    let all = diagnostics::collect(&program.analysis, &self.std_cache, self.encoding);
                    let slip = all.iter().find_map(|(uri, diags)| Some((uri.clone(), diags.first()?.clone())));
                    self.slips.extend(slip);
                    let of_slip = |(uri, diags): (&String, &Vec<Json>)| (uri.clone(), of_step(Step::Types, diags));
                    self.found.extend(all.iter().map(of_slip));
                    after.held_back.retain(|(uri, _)| !program.uris.contains(uri));
                    after.held_back.extend(all.into_iter().filter(|(uri, diags)| {
                        self.published.get(uri).map(Vec::as_slice).unwrap_or_default() != &diags[..]
                    }));
                } else if let Some(found) = found {
                    after.held_back.retain(|(uri, _)| !program.uris.contains(uri));
                    after.held_back.extend(found);
                }

                self.programs.insert(key, program);
            }

            after.programs.pop();
        }

        if self.inbox.generation() != generation {
            self.after_pause = Some(after);
            return;
        }

        let mut held_back = Vec::new();

        for (uri, diags) in after.held_back {
            let now = if after.is_long { diags.clone() } else { self.without_what_may_settle(&uri, &diags) };
            let now = if after.is_long { now } else { self.with_late(&uri, now) };

            if now != diags {
                held_back.push((uri.clone(), diags));
            }

            if self.published.get(&uri).map(Vec::as_slice).unwrap_or_default() != &now[..] {
                self.publish_diagnostics(uri, now);
            }
        }

        if !held_back.is_empty() {
            let until = Instant::now() + LONG_PAUSE - PAUSE;
            self.after_pause = Some(AfterPause { until, is_long: true, held_back, programs: Vec::new() });
        }
    }

    /// Looks at the rest of a program with a wrong type too. Gives all that there is to show for it, or
    /// nothing if there was no time for that.
    fn look_beside(&mut self, analysis: &mut Analysis) -> Option<HashMap<String, Vec<Json>>> {
        if analysis.step != Step::Types || !analysis.are_names_right || analysis.has_looked_beside {
            return None;
        }

        let (open, generation, inbox) = (self.open_texts(), self.inbox.generation(), Arc::clone(&self.inbox));
        let main = Path::new(&analysis.main_path);
        let text = open.get(main).cloned().or_else(|| std::fs::read_to_string(main).ok())?;
        let look = || analysis.look_beside(&text, &open, &|| inbox.generation() == generation);
        let step = catch_unwind(AssertUnwindSafe(look)).unwrap_or_else(|panic_val| {
            eprintln!("nozomi lsp: compiler panicked while looking beside wrong types: {}", panic_message(panic_val));
            None
        })?;
        let all = diagnostics::collect(analysis, &self.std_cache, self.encoding);

        for (uri, diags) in &all {
            let found = self.found.entry(uri.clone()).or_default();
            let more = diags.iter().filter(|d| !found.iter().any(|(_, known)| known == *d));
            let more = of_step(step, more);
            found.extend(more);
        }

        Some(all)
    }

    /// Returns `Some(ExitCode)` on `exit`.
    fn handle_message(&mut self, msg: Json) -> Option<ExitCode> {
        let Some(method) = msg.get("method").and_then(Json::str).map(String::from) else {
            // The answer to `watch_files`.
            if msg.get("result").is_some() || msg.get("error").is_some() {
                return None;
            }

            if let Some(id) = msg.get("id").cloned() {
                self.send(&response_err(id, ERR_INVALID_REQUEST, "missing method"));
            }

            return None;
        };
        let id = msg.get("id").cloned();
        let params = msg.get("params").cloned().unwrap_or(Json::Null);

        if method == "exit" {
            return Some(if self.shutting_down { ExitCode::SUCCESS } else { ExitCode::FAILURE });
        }

        // Request vs Notification
        if let Some(id_json) = id {
            let req_id = RequestId::from_json(&id_json);

            if let Some(ref rid) = req_id {
                if self.inbox.take_cancelled(rid) {
                    self.send(&response_err(id_json, ERR_REQUEST_CANCELLED, "request cancelled"));
                    return None;
                }
            }

            if !self.initialized && method != "initialize" {
                self.send(&response_err(id_json, ERR_SERVER_NOT_INITIALIZED, "server not initialized"));
                return None;
            }

            if self.shutting_down {
                self.send(&response_err(id_json, ERR_INVALID_REQUEST, "server is shutting down"));
                return None;
            }

            let reply = match catch_unwind(AssertUnwindSafe(|| self.handle_request(&method, &params))) {
                Ok(Ok(result)) => response_ok(id_json.clone(), result),
                Ok(Err((code, msg))) => response_err(id_json.clone(), code, &msg),
                Err(panic_val) => {
                    let detail = panic_message(panic_val);
                    eprintln!("nozomi lsp: panic handling `{method}`: {detail}");
                    response_err(id_json.clone(), ERR_INTERNAL_ERROR, &format!("internal compiler panic: {detail}"))
                }
            };

            if let Some(ref rid) = req_id {
                if self.inbox.take_cancelled(rid) {
                    self.send(&response_err(id_json, ERR_REQUEST_CANCELLED, "request cancelled"));
                    return None;
                }
            }

            self.send(&reply);
            return None;
        }

        // Notification
        if !self.initialized || self.shutting_down {
            return None;
        }

        if is_doc_sync_method(&method) {
            let mut dirty = std::mem::take(&mut self.unchecked);

            if let Some(after) = &mut self.after_pause {
                (after.until, after.is_long) = (Instant::now() + PAUSE, false);
            }

            self.apply_doc_sync(&method, &params, &mut dirty);
            let is_typing = method == "textDocument/didChange";
            let until = Instant::now() + if is_typing { COMPLETION_COMES } else { Duration::ZERO };

            while let Some(next_msg) = self.inbox.pop_before_check(until) {
                let next_method = next_msg.get("method").and_then(Json::str).unwrap_or("").to_string();

                if next_method == COMPLETION {
                    self.handle_message(next_msg);
                } else {
                    let next_params = next_msg.get("params").cloned().unwrap_or(Json::Null);
                    self.apply_doc_sync(&next_method, &next_params, &mut dirty);
                }
            }

            self.reanalyze_dirty(dirty);
            return None;
        }

        if method == "initialized" && self.can_watch_files {
            self.watch_files();
        }

        // Any unknown notifications are silently ignored per LSP.
        None
    }

    fn handle_request(&mut self, method: &str, params: &Json) -> Result<Json, (i64, String)> {
        if !self.unchecked.is_empty() && needs_check(method) {
            return Err((ERR_CONTENT_MODIFIED, "the text has changed since".into()));
        }

        match method {
            "initialize" => Ok(self.on_initialize(params)),
            "shutdown" => {
                self.shutting_down = true;
                Ok(Json::Null)
            }
            "textDocument/hover" => self.on_hover(params),
            "textDocument/definition" => self.on_definition(params),
            "textDocument/references" => self.on_references(params),
            "textDocument/implementation" => self.on_implementation(params),
            "textDocument/documentHighlight" => self.on_highlight(params),
            "textDocument/prepareRename" => self.on_prepare_rename(params),
            "textDocument/rename" => self.on_rename(params),
            COMPLETION => self.on_completion(params),
            "textDocument/inlayHint" => self.on_inlay_hint(params),
            "textDocument/documentSymbol" => self.on_document_symbol(params),
            "textDocument/foldingRange" => self.on_folding_range(params),
            "textDocument/signatureHelp" => self.on_signature_help(params),
            "textDocument/formatting" => self.on_formatting(params),
            "textDocument/codeAction" => self.on_code_action(params),
            _ => Err((ERR_METHOD_NOT_FOUND, format!("method not found: {method}"))),
        }
    }

    fn on_initialize(&mut self, params: &Json) -> Json {
        self.initialized = true;

        if let Some(encs) =
            params.get("capabilities").and_then(|c| c.get("general")).and_then(|g| g.get("positionEncodings"))
        {
            if encs.items().iter().any(|e| e.str() == Some("utf-8")) {
                self.encoding = PositionEncoding::Utf8;
            }
        }

        self.supports_document_changes = params
            .get("capabilities")
            .and_then(|c| c.get("workspace"))
            .and_then(|w| w.get("workspaceEdit"))
            .and_then(|we| we.get("documentChanges"))
            .is_some_and(Json::is_true);

        self.supports_label_offsets = params
            .get("capabilities")
            .and_then(|c| c.get("textDocument"))
            .and_then(|t| t.get("signatureHelp"))
            .and_then(|s| s.get("signatureInformation"))
            .and_then(|s| s.get("parameterInformation"))
            .and_then(|p| p.get("labelOffsetSupport"))
            .is_some_and(Json::is_true);

        self.can_watch_files = params
            .get("capabilities")
            .and_then(|c| c.get("workspace"))
            .and_then(|w| w.get("didChangeWatchedFiles"))
            .and_then(|f| f.get("dynamicRegistration"))
            .is_some_and(Json::is_true);

        let folders = params.get("workspaceFolders").map(Json::items).unwrap_or_default();
        let folders = folders.iter().filter_map(|f| f.get("uri")).chain(params.get("rootUri"));
        self.folders = folders.filter_map(|uri| uri_to_path(uri.str()?)).collect();

        let capabilities = Json::Object(vec![
            ("positionEncoding".into(), Json::Str(self.encoding.as_str().into())),
            (
                "textDocumentSync".into(),
                Json::Object(vec![
                    ("openClose".into(), Json::Bool(true)),
                    ("change".into(), Json::Int(2)), // Incremental (also accepts full text)
                    ("save".into(), Json::Object(vec![("includeText".into(), Json::Bool(true))])),
                ]),
            ),
            ("hoverProvider".into(), Json::Bool(true)),
            ("definitionProvider".into(), Json::Bool(true)),
            ("referencesProvider".into(), Json::Bool(true)),
            ("implementationProvider".into(), Json::Bool(true)),
            ("documentHighlightProvider".into(), Json::Bool(true)),
            ("renameProvider".into(), Json::Object(vec![("prepareProvider".into(), Json::Bool(true))])),
            (
                "completionProvider".into(),
                Json::Object(vec![(
                    "triggerCharacters".into(),
                    Json::Array([".", "~"].map(|c| Json::Str(c.into())).into()),
                )]),
            ),
            ("inlayHintProvider".into(), Json::Bool(true)),
            ("documentSymbolProvider".into(), Json::Bool(true)),
            ("foldingRangeProvider".into(), Json::Bool(true)),
            (
                "signatureHelpProvider".into(),
                Json::Object(vec![(
                    "triggerCharacters".into(),
                    Json::Array([" ", "(", "~"].map(|c| Json::Str(c.into())).into()),
                )]),
            ),
            ("documentFormattingProvider".into(), Json::Bool(true)),
            (
                "codeActionProvider".into(),
                Json::Object(vec![("codeActionKinds".into(), Json::Array(vec![Json::Str("quickfix".into())]))]),
            ),
        ]);
        Json::Object(vec![
            ("capabilities".into(), capabilities),
            (
                "serverInfo".into(),
                Json::Object(vec![
                    ("name".into(), Json::Str("nozomi".into())),
                    ("version".into(), Json::Str(env!("CARGO_PKG_VERSION").into())),
                ]),
            ),
        ])
    }

    fn watch_files(&mut self) {
        let watcher = |glob: &str| Json::Object(vec![("globPattern".into(), Json::Str(glob.into()))]);
        let options = Json::Object(vec![("watchers".into(), Json::Array(WATCHED.map(watcher).into()))]);
        let registration = Json::Object(vec![
            ("id".into(), Json::Str("rust-crates".into())),
            ("method".into(), Json::Str(FILES_CHANGED.into())),
            ("registerOptions".into(), options),
        ]);
        let params = Json::Object(vec![("registrations".into(), Json::Array(vec![registration]))]);
        self.send(&request("watch-files", "client/registerCapability", params));
    }

    fn apply_doc_sync(&mut self, method: &str, params: &Json, dirty: &mut Vec<PathBuf>) {
        self.typed_in = None;

        match method {
            FILES_CHANGED => {
                let changes = params.get("changes").map(Json::items).unwrap_or_default();
                let mut paths = changes.iter().filter_map(|c| uri_to_path(c.get("uri")?.str()?));

                if paths.any(|path| !is_built(&path)) {
                    self.open_docs.keys().for_each(|path| push_unique(dirty, path.clone()));
                }
            }
            "textDocument/didOpen" => {
                let Some(td) = params.get("textDocument") else { return };
                let Some(uri) = td.get("uri").and_then(Json::str) else { return };
                let Some(text) = td.get("text").and_then(Json::str) else { return };
                let version = td.get("version").and_then(Json::i64);
                let Some(path) = uri_to_path(uri) else { return };
                self.open_docs.insert(path.clone(), OpenDoc { uri: uri.to_string(), version, text: text.to_string() });
                push_unique(dirty, path);
            }
            "textDocument/didChange" => {
                let Some(td) = params.get("textDocument") else { return };
                let Some(uri) = td.get("uri").and_then(Json::str) else { return };
                let Some(path) = uri_to_path(uri) else { return };
                let version = td.get("version").and_then(Json::i64);
                let changes = params.get("contentChanges").map(Json::items).unwrap_or_default();
                let Some(doc) = self.open_docs.get_mut(&path) else { return };
                let before = doc.text.clone();

                for change in changes {
                    let Some(new_text) = change.get("text").and_then(Json::str) else { continue };

                    if let Some(range_json) = change.get("range") {
                        if let Some(range) = LspRange::from_json(range_json) {
                            let span = LineIndex::new(&doc.text).range_to_span(&range, self.encoding);

                            if span.start <= span.end && span.end <= doc.text.len() {
                                doc.text.replace_range(span, new_text);
                            }
                        }
                    } else {
                        doc.text = new_text.to_string();
                    }
                }

                doc.version = version;
                let place = |at| LineIndex::new(&doc.text).offset_to_position(at, self.encoding);
                self.typed_in = typed_at(&before, &doc.text).map(|at| (uri.to_string(), place(at)));
                let is_enter = doc.text.matches('\n').count() > before.matches('\n').count();

                if !self.late.is_empty() {
                    let edit = late::Edit::new(&before, &doc.text);
                    self.late.iter_mut().for_each(|(of, late)| late.retain_mut(|(_, d)| edit.keeps(d, of == uri, uri)));
                }

                self.move_slip(uri, is_enter);
                push_unique(dirty, path);
            }
            "textDocument/didSave" => {
                let Some(td) = params.get("textDocument") else { return };
                let Some(uri) = td.get("uri").and_then(Json::str) else { return };
                let Some(path) = uri_to_path(uri) else { return };

                if let Some(text) = params.get("text").and_then(Json::str) {
                    if let Some(doc) = self.open_docs.get_mut(&path) {
                        doc.text = text.to_string();
                    }
                }

                push_unique(dirty, path);
            }
            "textDocument/didClose" => {
                let Some(td) = params.get("textDocument") else { return };
                let Some(uri) = td.get("uri").and_then(Json::str) else { return };
                let Some(path) = uri_to_path(uri) else { return };
                self.open_docs.remove(&path);
                dirty.retain(|changed| *changed != path);
                // If another open file belongs to the same program, re-check it
                // (so disk state of the closed file takes effect); otherwise clear diagnostics.
                let prog_key = self.find_program_key(&path);
                let still_open = prog_key.as_ref().and_then(|pk| {
                    self.open_docs.keys().find(|op| self.find_program_key(op).as_ref() == Some(pk)).cloned()
                });

                if let Some(other) = still_open {
                    push_unique(dirty, other);
                } else {
                    prog_key.iter().for_each(|key| self.forget_program(key));

                    self.clear_diagnostics(uri);
                }
            }
            _ => {}
        }
    }

    /// What is shown for a sign goes down with its line, and is gone when somebody types there.
    fn move_slip(&mut self, uri: &str, is_enter: bool) {
        let Some(Json::Object(mut slip)) = self.slips.remove(uri) else { return };
        let Some((_, typed)) = self.typed_in else { return };
        let (range, typed) = (&mut slip[0].1, typed.line);
        let Some(mut at) = LspRange::from_json(range) else { return };

        if is_enter && at.start.line >= typed {
            at.start.line += 1;
            at.end.line += 1;
        } else if at.start.line == typed {
            return;
        }

        *range = at.to_json();
        self.slips.insert(uri.into(), Json::Object(slip));
    }

    fn reanalyze_dirty(&mut self, mut dirty: Vec<PathBuf>) {
        if dirty.is_empty() {
            return;
        }

        let open_map = self.open_texts();
        let mut checked_mains: Vec<PathBuf> = Vec::new();
        let mut next = 0;

        while let Some(path) = dirty.get(next) {
            next += 1;

            if self.std_cache.std_key(path).is_some() {
                // Read-only std file opened by user: no diagnostics to publish.
                continue;
            }

            let Some(source) =
                self.open_docs.get(path).map(|d| d.text.clone()).or_else(|| std::fs::read_to_string(path).ok())
            else {
                continue;
            };
            let main_hint = nozomi_compiler::program::main_file_with(path, &open_map).unwrap_or_else(|| path.clone());

            if checked_mains.iter().any(|m| same_file(&m.to_string_lossy(), &main_hint.to_string_lossy())) {
                continue;
            }

            checked_mains.push(main_hint.clone());

            let gen_before = self.inbox.generation();
            let path_str = path.to_string_lossy().into_owned();
            let is_newest = || self.inbox.generation() == gen_before;
            let check = || {
                crash::on_request("editor");
                build::analyze_while(&path_str, &source, &open_map, is_newest)
            };
            let result = catch_unwind(AssertUnwindSafe(check));

            // If a newer document edit arrived while checking, discard stale results. That one can
            // be of another program, so these files are checked again then too.
            if self.inbox.generation() != gen_before {
                self.unchecked = dirty.split_off(next - 1);
                return;
            }

            match result {
                Ok(analysis) => dirty.extend(self.store_and_publish(analysis)),
                Err(panic_val) => {
                    eprintln!(
                        "nozomi lsp: compiler panicked while checking `{}`: {}",
                        path.display(),
                        panic_message(panic_val)
                    );
                    // What is known about it is about an older text.
                    let uris = self.programs.remove(&main_hint).map(|p| p.uris).unwrap_or_default();
                    self.forget_held_back(&main_hint, &uris);
                }
            }
        }

        // The last open file of a program can have left it.
        let used: HashSet<PathBuf> = self.open_docs.keys().filter_map(|path| self.find_program_key(path)).collect();
        let unused: Vec<PathBuf> = self.programs.keys().filter(|key| !used.contains(*key)).cloned().collect();
        unused.iter().for_each(|key| self.forget_program(key));
    }

    fn forget_program(&mut self, key: &Path) {
        for uri in self.programs.remove(key).map(|p| p.uris).unwrap_or_default() {
            if !self.programs.values().any(|p| p.uris.contains(&uri)) {
                self.clear_diagnostics(&uri);
            }
        }

        self.file_to_program.retain(|_, program| program != key);
    }

    /// Returns the open files that the program doesn't have any more.
    fn store_and_publish(&mut self, mut analysis: Analysis) -> Vec<PathBuf> {
        let prog_key = PathBuf::from(&analysis.main_path);

        if let Some(known) = self.programs.get(&prog_key) {
            analysis.keep_borrows(&known.analysis);
        }

        let mut diags_by_uri = diagnostics::collect(&analysis, &self.std_cache, self.encoding);
        self.found.extend(diags_by_uri.iter().map(|(uri, diags)| (uri.clone(), of_step(analysis.step, diags))));

        if self.typed_in.is_none() {
            diags_by_uri = self.look_beside(&mut analysis).unwrap_or(diags_by_uri);
        }

        let new_uris: HashSet<String> = diags_by_uri.keys().cloned().collect();

        // Clear any URI that belonged to this program previously and disappeared.
        if let Some(prev) = self.programs.get(&prog_key) {
            let is_shown = |uri: &&String| self.programs.iter().any(|(k, p)| *k != prog_key && p.uris.contains(*uri));
            // A file without its `mod` line is a program of its own, which can be checked already.
            let stale = prev.uris.difference(&new_uris).filter(|uri| !is_shown(uri));
            let stale: Vec<String> = stale.cloned().collect();

            for uri in stale {
                self.clear_diagnostics(&uri);
            }
        }

        self.forget_held_back(&prog_key, &new_uris);

        // Publish diagnostics for every file in the program (empty list clears old ones).
        let mut to_publish: Vec<(String, Vec<Json>)> = diags_by_uri.into_iter().collect();
        to_publish.sort_by(|a, b| a.0.cmp(&b.0));
        let mut held = Vec::new();
        let may_have_slip = analysis.may_have_one_slip();

        for (uri, diags) in to_publish {
            if !may_have_slip || self.typed_in.is_none() {
                self.slips.remove(&uri);
            }

            let mut now = match &self.typed_in {
                Some(_) => self.known(&uri, &diags),
                None => diags.clone(),
            };
            let place = |d: &Json| d.get("range").and_then(|range| range.get("start")).cloned();

            if let Some(slip) = self.slips.get(&uri).filter(|_| may_have_slip) {
                now.retain(|d| place(d) != place(slip));
                now.push(slip.clone());
            }

            if self.typed_in.is_some() {
                let late = self.late.get(&uri).into_iter().flatten().filter(|(step, _)| *step > analysis.step);
                now.extend(late.map(|(_, d)| d.clone()));
            }

            if now != diags {
                held.push((uri.clone(), diags));
            }

            if !now.is_empty() || self.published.contains_key(&uri) || self.is_open_uri(&uri) {
                self.publish_diagnostics(uri, now);
            }
        }

        if !held.is_empty() || may_have_slip {
            let known = self.after_pause.take();
            let (mut held_back, mut programs) =
                known.map(|after| (after.held_back, after.programs)).unwrap_or_default();
            held_back.append(&mut held);
            programs.extend(may_have_slip.then(|| prog_key.clone()));
            let until = Instant::now() + PAUSE;
            self.after_pause = Some(AfterPause { until, is_long: false, held_back, programs });
        }

        let known = self.file_to_program.extract_if(|_, program| *program == prog_key);
        let mut left: Vec<PathBuf> = known.map(|(path, _)| path).collect();

        for (src_path, _, _) in analysis.sources.files() {
            left.retain(|path| path != Path::new(src_path));

            if !StdCache::is_std_compiler_path(src_path) {
                self.file_to_program.insert(PathBuf::from(src_path), prog_key.clone());
            }
        }

        let is_broken = has_broken_syntax(&analysis);
        let last = self.programs.remove(&prog_key).filter(|_| is_broken);
        let before = last.and_then(|p| if p.is_broken { p.before } else { Some(p.analysis) });
        self.programs.insert(prog_key, CachedProgram { analysis, before, is_broken, uris: new_uris });
        left.retain(|path| self.open_docs.contains_key(path) && self.find_program_key(path).is_none());
        left
    }

    /// Nobody can look for these while a name is wrong, or something can't be read.
    fn with_late(&self, uri: &str, mut diags: Vec<Json>) -> Vec<Json> {
        if self.programs.values().any(|p| !p.analysis.are_names_right && p.uris.contains(uri)) {
            diags.extend(self.late.get(uri).into_iter().flatten().map(|(_, d)| d.clone()));
        }

        diags
    }

    fn is_open_uri(&self, uri: &str) -> bool {
        self.open_docs.values().any(|d| d.uri == uri)
    }

    fn publish_diagnostics(&mut self, uri: String, diags: Vec<Json>) {
        let params = vec![("uri".into(), Json::Str(uri.clone())), ("diagnostics".into(), Json::Array(diags.clone()))];
        self.send(&notification("textDocument/publishDiagnostics", Json::Object(params)));
        let (found, late) = (self.found.get(&uri), self.late.remove(&uri).unwrap_or_default());
        let of = |known: &[(Step, Json)], d: &Json| known.iter().find(|(_, known)| known == d).map(|(step, _)| *step);
        let step = |d: &Json| found.and_then(|found| of(found, d)).or_else(|| of(&late, d));
        let late: Vec<_> =
            diags.iter().filter_map(|d| Some((step(d).filter(|s| *s > Step::Types)?, d.clone()))).collect();

        if !late.is_empty() {
            self.late.insert(uri.clone(), late);
        }

        match diags.is_empty() {
            true => self.published.remove(&uri),
            false => self.published.insert(uri, diags),
        };
    }

    fn clear_diagnostics(&mut self, uri: &str) {
        self.found.remove(uri);

        if let Some(after) = &mut self.after_pause {
            after.held_back.retain(|(held, _)| held != uri);
        }

        if self.published.contains_key(uri) {
            self.publish_diagnostics(uri.to_string(), Vec::new());
        }
    }

    /// What a program had to show after the pause is old once it is checked again.
    fn forget_held_back(&mut self, program: &Path, uris: &HashSet<String>) {
        let Some(after) = &mut self.after_pause else { return };
        after.held_back.retain(|(uri, _)| !uris.contains(uri));
        after.programs.retain(|key| key != program);
    }

    /// Those of the problems that are shown already.
    fn known(&self, uri: &str, diags: &[Json]) -> Vec<Json> {
        // Its line can have moved.
        let what = |d: &Json| (d.get("code").cloned(), d.get("message").cloned());
        let mut shown: Vec<_> = self.published.get(uri).into_iter().flatten().map(what).collect();

        let is_known = |d: &&Json| {
            let at = shown.iter().position(|s| *s == what(d));
            at.map(|at| shown.swap_remove(at)).is_some()
        };
        diags.iter().filter(is_known).cloned().collect()
    }

    /// What is shown after a short pause. One error is enough for a line that isn't finished, since
    /// the others mostly follow from it.
    fn without_what_may_settle(&self, uri: &str, diags: &[Json]) -> Vec<Json> {
        let typed = self.typed_in.as_ref().filter(|(typed, _)| typed == uri);
        let doc = self.open_docs.values().find(|d| d.uri == uri);
        let (Some(&(_, cursor)), Some(doc)) = (typed, doc) else { return diags.to_vec() };

        let known = self.known(uri, diags);
        let may_settle = |d: &Json| diagnostics::may_settle(&doc.text, cursor.line, d);
        let of_line =
            |d: &&Json| diagnostics::is_error(d) && diagnostics::start(d).is_some_and(|s| s.line == cursor.line);
        // What is written now, and nothing that the cursor has gone past.
        let nearness = |d: &Json| {
            let start = diagnostics::start(d).filter(|start| *start <= cursor);
            (d.get("code").and_then(Json::str) == Some("syntax"), start)
        };
        let new = diags.iter().filter(of_line).filter(|d| !may_settle(d));
        let first = known.iter().find(of_line).or_else(|| new.rev().max_by_key(|d| nearness(d)));

        let stays = |d: &&Json| {
            let is_one = !of_line(d) || first == Some(*d);
            known.contains(d) || is_one && !may_settle(d)
        };
        diags.iter().filter(stays).cloned().collect()
    }

    fn find_program_key(&self, path: &Path) -> Option<PathBuf> {
        if let Some(pk) = self.file_to_program.get(path) {
            return Some(pk.clone());
        }

        let s = path.to_string_lossy();
        self.file_to_program.iter().find(|(k, _)| same_file(&k.to_string_lossy(), &s)).map(|(_, v)| v.clone())
    }

    /// Ensure a cached `Analysis` exists for `path` and return its program key.
    fn ensure_program_for(&mut self, path: &Path) -> Option<PathBuf> {
        // If user opened a read-only `std/` file, reuse any cached analysis (every
        // analysis embeds `CORE` and loaded std modules).
        if let Some(std_key) = self.std_cache.std_key(path) {
            let found_key = self
                .programs
                .iter()
                .find(|(_, cp)| cp.analysis.sources.files().any(|(p, _, _)| p == std_key))
                .map(|(k, _)| k.clone());

            if let Some(key) = found_key {
                if std_key.starts_with("std/core/") {
                    self.look_into_core(&key);
                }

                return Some(key);
            }
        }

        if let Some(pk) = self.find_program_key(path) {
            if self.programs.contains_key(&pk) {
                return Some(pk);
            }
        }

        // Not cached yet (e.g., request arrived before `didOpen`, or first check panicked):
        let source = self.open_docs.get(path).map(|d| d.text.clone()).or_else(|| std::fs::read_to_string(path).ok())?;
        let open_map = self.open_texts();
        let analysis = build::analyze(&path.to_string_lossy(), &source, &open_map);
        let prog_key = PathBuf::from(&analysis.main_path);

        for (src_path, _, _) in analysis.sources.files() {
            if !StdCache::is_std_compiler_path(src_path) {
                self.file_to_program.insert(PathBuf::from(src_path), prog_key.clone());
            }
        }

        let is_broken = has_broken_syntax(&analysis);
        let program = CachedProgram { analysis, before: None, is_broken, uris: HashSet::new() };
        self.programs.insert(prog_key.clone(), program);
        Some(prog_key)
    }

    fn look_into_core(&mut self, main: &Path) {
        let open = self.open_texts();
        let text = open.get(main).cloned().or_else(|| std::fs::read_to_string(main).ok());

        if let (Some(text), Some(program)) = (text, self.programs.get_mut(main)) {
            program.analysis.look_into_core(&text, &open);
        }
    }

    fn on_hover(&mut self, params: &Json) -> Result<Json, (i64, String)> {
        let (path, pos) = parse_text_doc_position(params)?;
        let Some(prog_key) = self.ensure_program_for(&path) else {
            return Ok(Json::Null);
        };
        let analysis = &self.programs[&prog_key].analysis;
        Ok(hover::hover(analysis, &path, pos, &self.std_cache, self.encoding).unwrap_or(Json::Null))
    }

    fn on_definition(&mut self, params: &Json) -> Result<Json, (i64, String)> {
        let (path, pos) = parse_text_doc_position(params)?;
        let Some(prog_key) = self.ensure_program_for(&path) else {
            return Ok(Json::Null);
        };
        let analysis = &self.programs[&prog_key].analysis;
        Ok(definition::definition(analysis, &path, pos, &self.std_cache, self.encoding).unwrap_or(Json::Null))
    }

    fn on_implementation(&mut self, params: &Json) -> Result<Json, (i64, String)> {
        let (path, pos) = parse_text_doc_position(params)?;
        let Some(prog_key) = self.ensure_program_for(&path) else {
            return Ok(Json::Null);
        };
        let analysis = &self.programs[&prog_key].analysis;
        Ok(implementation::implementation(analysis, &path, pos, &self.std_cache, self.encoding).unwrap_or(Json::Null))
    }

    /// The files as the editor has them now, saved or not.
    fn open_texts(&self) -> HashMap<PathBuf, String> {
        self.open_docs.iter().map(|(p, d)| (p.clone(), d.text.clone())).collect()
    }

    fn place_of(&mut self, params: &Json) -> Result<Option<InProgram>, (i64, String)> {
        let (path, pos) = parse_text_doc_position(params)?;
        let Some(key) = self.ensure_program_for(&path) else { return Ok(None) };
        let analysis = &self.programs[&key].analysis;
        let offset = references::offset_of(analysis, &path, pos, &self.std_cache, self.encoding);
        Ok(offset.map(|offset| (key, path, offset)))
    }

    fn on_references(&mut self, params: &Json) -> Result<Json, (i64, String)> {
        let Some((key, path, offset)) = self.place_of(params)? else { return Ok(Json::Null) };
        let analysis = &self.programs[&key].analysis;
        let with_definition =
            params.get("context").and_then(|c| c.get("includeDeclaration")).is_some_and(Json::is_true);
        let open = self.open_texts();
        Ok(references::references(
            analysis,
            &path,
            offset,
            with_definition,
            &self.folders,
            &open,
            &self.std_cache,
            self.encoding,
        ))
    }

    fn on_highlight(&mut self, params: &Json) -> Result<Json, (i64, String)> {
        let Some((key, path, offset)) = self.place_of(params)? else { return Ok(Json::Null) };
        let analysis = &self.programs[&key].analysis;
        Ok(references::highlights(analysis, &path, offset, &self.std_cache, self.encoding))
    }

    fn on_prepare_rename(&mut self, params: &Json) -> Result<Json, (i64, String)> {
        let Some((key, path, offset)) = self.place_of(params)? else { return Ok(Json::Null) };
        let analysis = &self.programs[&key].analysis;
        let place = references::renameable(analysis, &path, offset, &self.std_cache, self.encoding);
        place.map_err(|message| (ERR_REQUEST_FAILED, message))
    }

    fn on_rename(&mut self, params: &Json) -> Result<Json, (i64, String)> {
        let Some((key, path, offset)) = self.place_of(params)? else { return Ok(Json::Null) };
        let new = params.get("newName").and_then(Json::str);
        let new = new.ok_or_else(|| (ERR_INVALID_PARAMS, "missing newName".to_string()))?;
        let analysis = &self.programs[&key].analysis;
        let open = self.open_texts();
        let edit =
            references::rename(analysis, &path, offset, new, &open, &self.folders, &self.std_cache, self.encoding);
        edit.map_err(|message| (ERR_REQUEST_FAILED, message))
    }

    fn on_completion(&mut self, params: &Json) -> Result<Json, (i64, String)> {
        let (path, pos) = parse_text_doc_position(params)?;
        let open = self.open_texts();
        let Some(text) = open.get(&path).filter(|_| self.std_cache.std_key(&path).is_none()) else {
            return Ok(Json::Array(Vec::new()));
        };
        let offset = LineIndex::new(text).position_to_offset(pos, self.encoding);
        Ok(Json::Array(completion::complete(&path, text, offset, &open, &self.std_cache, self.encoding)))
    }

    fn on_inlay_hint(&mut self, params: &Json) -> Result<Json, (i64, String)> {
        let (path, range) = parse_text_doc_range(params)?;

        // The library writes its types in its interfaces, and only what the program uses of it
        // is checked for borrows.
        if self.std_cache.std_key(&path).is_some() {
            return Ok(Json::Null);
        }

        let Some(prog_key) = self.ensure_program_for(&path) else {
            return Ok(Json::Null);
        };
        let analysis = &self.programs[&prog_key].analysis;
        let open = self.open_docs.get(&path).map(|d| d.text.as_str());
        Ok(hints::hints(analysis, &path, open, range, &self.std_cache, self.encoding).unwrap_or(Json::Null))
    }

    fn on_document_symbol(&mut self, params: &Json) -> Result<Json, (i64, String)> {
        let text = self.text_of(&parse_text_doc(params)?)?;
        Ok(symbols::symbols(&text, self.encoding))
    }

    fn on_folding_range(&mut self, params: &Json) -> Result<Json, (i64, String)> {
        let text = self.text_of(&parse_text_doc(params)?)?;
        Ok(folding::folds(&text))
    }

    fn on_signature_help(&mut self, params: &Json) -> Result<Json, (i64, String)> {
        let (path, pos) = parse_text_doc_position(params)?;
        let text = self.text_of(&path)?;
        let offset = LineIndex::new(&text).position_to_offset(pos, self.encoding);

        // Most spaces are in no call.
        let calls = signature::calls_at(&text, offset);

        if calls.is_empty() {
            return Ok(Json::Null);
        }

        let Some(prog_key) = self.ensure_program_for(&path) else {
            return Ok(Json::Null);
        };
        let CachedProgram { analysis, before, .. } = &self.programs[&prog_key];
        let checks = signature::Checks { newest: analysis, before: before.as_ref() };
        let help = signature::help(checks, &path, &text, &calls, &self.std_cache, self.supports_label_offsets);
        Ok(help.unwrap_or(Json::Null))
    }

    /// A file as the editor has it now, or as it is on the disk.
    fn text_of(&self, path: &Path) -> Result<String, (i64, String)> {
        let open = self.open_docs.get(path).map(|d| d.text.clone());
        let text = open.or_else(|| std::fs::read_to_string(path).ok());
        text.ok_or_else(|| (ERR_INVALID_PARAMS, format!("cannot read `{}`", path.display())))
    }

    fn on_formatting(&mut self, params: &Json) -> Result<Json, (i64, String)> {
        let text = self.text_of(&parse_text_doc(params)?)?;
        Ok(Json::Array(actions::format_document(&text, self.encoding)))
    }

    fn on_code_action(&mut self, params: &Json) -> Result<Json, (i64, String)> {
        let (path, range) = parse_text_doc_range(params)?;
        let only: Option<Vec<String>> = params
            .get("context")
            .and_then(|c| c.get("only"))
            .map(|arr| arr.items().iter().filter_map(Json::str).map(String::from).collect());

        let (doc_text, doc_version) = match self.open_docs.get(&path) {
            Some(d) => (d.text.clone(), d.version),
            None => match std::fs::read_to_string(&path) {
                Ok(t) => (t, None),
                Err(_) => return Ok(Json::Array(Vec::new())),
            },
        };

        let Some(prog_key) = self.ensure_program_for(&path) else {
            return Ok(Json::Array(Vec::new()));
        };
        let Some(program) = self.programs.get_mut(&prog_key) else { return Ok(Json::Array(Vec::new())) };
        let items = actions::code_actions(
            &mut program.analysis,
            &path,
            &doc_text,
            doc_version,
            range,
            only.as_deref(),
            self.supports_document_changes,
            &self.std_cache,
            self.encoding,
        );
        Ok(Json::Array(items))
    }
}

/// Is the answer from the last check of the program? The others read the text alone, or check it
/// themselves.
fn needs_check(method: &str) -> bool {
    let without = ["completion", "documentSymbol", "foldingRange", "formatting"];
    method.strip_prefix("textDocument/").is_some_and(|m| !without.contains(&m))
}

fn parse_text_doc(params: &Json) -> Result<PathBuf, (i64, String)> {
    let uri = params
        .get("textDocument")
        .and_then(|t| t.get("uri"))
        .and_then(Json::str)
        .ok_or_else(|| (ERR_INVALID_PARAMS, "missing textDocument.uri".into()))?;
    uri_to_path(uri).ok_or_else(|| (ERR_INVALID_PARAMS, "invalid file URI".into()))
}

fn parse_text_doc_range(params: &Json) -> Result<(PathBuf, LspRange), (i64, String)> {
    let path = parse_text_doc(params)?;
    let range = params
        .get("range")
        .and_then(LspRange::from_json)
        .ok_or_else(|| (ERR_INVALID_PARAMS, "missing range".into()))?;
    Ok((path, range))
}

fn parse_text_doc_position(params: &Json) -> Result<(PathBuf, Position), (i64, String)> {
    let path = parse_text_doc(params)?;
    let pos = params
        .get("position")
        .and_then(Position::from_json)
        .ok_or_else(|| (ERR_INVALID_PARAMS, "missing position".into()))?;
    Ok((path, pos))
}

fn push_unique(list: &mut Vec<PathBuf>, path: PathBuf) {
    let s = path.to_string_lossy();

    if !list.iter().any(|p| same_file(&p.to_string_lossy(), &s)) {
        list.push(path);
    }
}

fn panic_message(val: Box<dyn std::any::Any + Send>) -> String {
    if let Some(s) = val.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = val.downcast_ref::<String>() {
        s.clone()
    } else {
        "unknown panic".to_string()
    }
}
