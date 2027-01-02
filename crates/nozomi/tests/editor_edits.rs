//! What the editor shows depends on the text alone. Random edits go to `nozomi lsp` as somebody
//! types them, and then it says the same as a server that opens the final text, and has the errors
//! of `nozomi check`. At no point it stops, or leaves a question without an answer.
//!
//! A second test tries mistakes in programs of many small functions, and takes them back. It takes
//! the seed, the rounds (default `10`) and the threads too.
//!
//! With one of these it searches, and writes the fewest edits that show each find:
//! - `NOZOMI_EDITS_SEED`: other edits, of programs that it picks
//! - `NOZOMI_EDITS_ROUNDS`: how many sessions (default `60`)
//! - `NOZOMI_EDITS_STEPS`: how many steps in each (default `25`)
//! - `NOZOMI_EDITS_THREADS`: how many at the same time (default `3`)
//! - `NOZOMI_EDITS_IN`: only programs with this in their path

#[path = "../../nozomi_compiler/tests/common/mod.rs"]
mod common;
mod editor;

use common::{install_panic_hook, layout, run_catching, setting, Rng};
use editor::{path_to_uri, utf16_to_byte, LspClient};
use nozomi_compiler::build::{check, BuildError};
use nozomi_compiler::disk::for_test;
use nozomi_compiler::json::Json;
use nozomi_compiler::program::main_file;
use nozomi_syntax::parser::parse_file;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const LIMIT: Duration = Duration::from_secs(60);
const SHRINK_BUDGET: Duration = Duration::from_secs(60);
/// The server shows the errors in other lines once nobody has typed for a second.
const PAUSE: Duration = Duration::from_millis(1100);

/// Errors, modules, borrows and generics, and what a program isn't yet.
const USUAL: [&str; 6] = [
    "programs/errors.nz",
    "programs/generics.nz",
    "programs/ownership.nz",
    "modules/shapes/main.nz",
    "modules/shop/main.nz",
    "type-errors/unknown.nz",
];

/// What changes how the rest of a file is read, or how an editor counts.
const PASTED: [&str; 22] = [
    "\"", "#{", "}", "(", ")", "[", "'", "\\", "//", "///", "|", "=", "->", "é", "日本", "𝒳", "\t", "\n", "  ", "\n\n",
    "&", ".",
];

const QUESTIONS: [&str; 7] =
    ["hover", "definition", "references", "documentHighlight", "signatureHelp", "completion", "prepareRename"];

#[derive(Debug, Clone)]
enum Step {
    Edit(usize, Range<usize>, String),
    /// Several changes in one message. Each has the places after the one before.
    Edits(usize, Vec<(Range<usize>, String)>),
    Whole(usize, String),
    Save(usize),
    Close(usize),
    Open(usize),
    /// A question that nobody waits for.
    Ask(usize, usize, usize),
    Wait,
}

struct Doc {
    path: PathBuf,
    uri: String,
    text: String,
    is_open: bool,
}

/// An editor: its files, and what it shows.
struct Session {
    client: LspClient,
    docs: Vec<Doc>,
    version: i64,
    shown: BTreeMap<String, Vec<Json>>,
    asked: BTreeSet<i64>,
}

fn object(fields: &[(&str, Json)]) -> Json {
    Json::Object(fields.iter().map(|(name, value)| (name.to_string(), value.clone())).collect())
}

fn text(of: &str) -> Json {
    Json::Str(of.into())
}

/// A place between two letters, and not in the middle of a line's end.
fn place(text: &str, at: usize) -> usize {
    let mut at = at.min(text.len());

    while !text.is_char_boundary(at) || at > 0 && text[at..].starts_with('\n') && text[..at].ends_with('\r') {
        at -= 1;
    }

    at
}

fn position(text: &str, at: usize) -> Json {
    let start = text[..at].rfind('\n').map_or(0, |end| end + 1);
    let line = text[..start].matches('\n').count() as i64;
    object(&[("line", Json::Int(line)), ("character", Json::Int(text[start..at].encode_utf16().count() as i64))])
}

fn change(text_: &mut String, at: &Range<usize>, new: &str) -> Json {
    let (start, end) = (place(text_, at.start), place(text_, at.end));
    let (start, end) = (start.min(end), start.max(end));
    let range = object(&[("start", position(text_, start)), ("end", position(text_, end))]);
    text_.replace_range(start..end, new);
    object(&[("range", range), ("text", text(new))])
}

impl Session {
    fn start(docs: Vec<Doc>, std_cache: &Path) -> Result<Session, String> {
        let mut client = LspClient::start(std_cache);
        client.initialize()?;
        let mut session = Session { client, docs, version: 1, shown: BTreeMap::new(), asked: BTreeSet::new() };

        for i in 0..session.docs.len() {
            if session.docs[i].is_open {
                session.open(i)?;
            }
        }

        Ok(session)
    }

    fn document(&self, doc: usize) -> Json {
        object(&[("uri", text(&self.docs[doc].uri)), ("version", Json::Int(self.version))])
    }

    fn open(&mut self, doc: usize) -> Result<(), String> {
        self.docs[doc].is_open = true;
        let Json::Object(mut document) = self.document(doc) else { unreachable!() };
        document.push(("languageId".into(), text("nozomi")));
        document.push(("text".into(), text(&self.docs[doc].text)));
        self.client.notify("textDocument/didOpen", object(&[("textDocument", Json::Object(document))]))
    }

    fn changed(&mut self, doc: usize, changes: Vec<Json>) -> Result<(), String> {
        self.version += 1;
        let params = object(&[("textDocument", self.document(doc)), ("contentChanges", Json::Array(changes))]);
        self.client.notify("textDocument/didChange", params)
    }

    fn question(&self, doc: usize, at: usize) -> Json {
        let at = position(&self.docs[doc].text, place(&self.docs[doc].text, at));
        object(&[
            ("textDocument", self.document(doc)),
            ("position", at),
            ("context", object(&[("includeDeclaration", Json::Bool(true))])),
        ])
    }

    fn take(&mut self, step: &Step) -> Result<(), String> {
        match step {
            Step::Edit(doc, at, new) if self.docs[*doc].is_open => {
                let change = change(&mut self.docs[*doc].text, at, new);
                self.changed(*doc, vec![change])
            }
            Step::Edits(doc, all) if self.docs[*doc].is_open => {
                let text = &mut self.docs[*doc].text;
                let changes = all.iter().map(|(at, new)| change(text, at, new)).collect();
                self.changed(*doc, changes)
            }
            Step::Whole(doc, new) if self.docs[*doc].is_open => {
                self.docs[*doc].text = new.clone();
                self.changed(*doc, vec![object(&[("text", text(new))])])
            }
            Step::Save(doc) if self.docs[*doc].is_open => {
                std::fs::write(&self.docs[*doc].path, &self.docs[*doc].text).unwrap();
                self.client.notify("textDocument/didSave", object(&[("textDocument", self.document(*doc))]))
            }
            Step::Close(doc) if self.docs[*doc].is_open => {
                let file = &mut self.docs[*doc];
                file.is_open = false;
                file.text = std::fs::read_to_string(&file.path).unwrap();
                self.client.notify("textDocument/didClose", object(&[("textDocument", self.document(*doc))]))
            }
            Step::Open(doc) if !self.docs[*doc].is_open => self.open(*doc),
            Step::Ask(doc, what, at) if self.docs[*doc].is_open => {
                let params = self.question(*doc, *at);
                let id = self.client.ask(&format!("textDocument/{}", QUESTIONS[*what]), params)?;
                self.asked.insert(id);
                Ok(())
            }
            Step::Wait => self.update(),
            _ => Ok(()),
        }
    }

    fn ask(&mut self, what: &str, params: Json) -> Result<Json, String> {
        let answer = self.client.call(&format!("textDocument/{what}"), params, LIMIT)?;

        match answer.get("error") {
            // Two names that aren't there have one reason each.
            Some(error) if error.get("code").and_then(Json::i64) == Some(-32803) => Ok(error.clone()),
            Some(error) => Err(format!("{what}: {}", error.to_json_string())),
            None => Ok(answer.get("result").cloned().unwrap_or(Json::Null)),
        }
    }

    /// Takes what the server has said until now, and looks that all questions are answered.
    fn update(&mut self) -> Result<(), String> {
        let document = object(&[("textDocument", self.document(0))]);
        self.ask("documentSymbol", document)?;

        for message in std::mem::take(&mut self.client.pending_diags) {
            let params = message.get("params").unwrap();
            let uri = params.get("uri").and_then(Json::str).unwrap().to_string();
            self.shown.insert(uri, params.get("diagnostics").unwrap().items().to_vec());
        }

        for id in std::mem::take(&mut self.asked) {
            let Some(answer) = self.client.answers.remove(&id) else {
                return Err(format!("the question {id} has no answer"));
            };
            let error = answer.get("error").map(Json::to_json_string).unwrap_or_default();

            if error.contains("panic") {
                return Err(error);
            }
        }

        let log = self.client.log.lock().unwrap();
        if log.is_empty() {
            Ok(())
        } else {
            Err(format!("log: {log}"))
        }
    }

    /// What is shown in each file, without an order.
    fn problems(&self) -> BTreeMap<String, Vec<String>> {
        let listed = self.shown.iter().filter(|(_, all)| !all.is_empty()).map(|(uri, all)| {
            let mut all: Vec<String> = all.iter().map(Json::to_json_string).collect();
            all.sort();
            (uri.rsplit('/').next().unwrap().to_string(), all)
        });
        listed.collect()
    }

    /// The code, message and place of each error, as `check` has them too.
    fn errors(&self) -> BTreeSet<String> {
        let mut found = BTreeSet::new();

        for (uri, all) in &self.shown {
            let doc = self.docs.iter().find(|doc| doc.uri == *uri);

            for problem in all.iter().filter(|p| p.get("severity").and_then(Json::i64) == Some(1)) {
                let start = problem.get("range").and_then(|range| range.get("start")).unwrap();
                let number = |name: &str| start.get(name).and_then(Json::i64).unwrap() as usize;
                let at = doc.and_then(|doc| utf16_to_byte(&doc.text, number("line"), number("character")));
                let code = problem.get("code").and_then(Json::str).unwrap();
                found.insert(format!("{}:{at:?}: {code}", uri.rsplit('/').next().unwrap()));
            }
        }

        found
    }
}

/// The files of one program, in a folder of their own.
#[derive(Clone)]
struct Program {
    name: String,
    folder: PathBuf,
    files: Vec<(PathBuf, String)>,
}

impl Program {
    fn new(main: &Path, work: &Path, is_windows: bool) -> Program {
        let name = main.to_string_lossy().rsplit("tests/").next().unwrap().to_string();
        let folder = work.join(name.replace(['/', '.'], "-"));
        let mut found = vec![main.to_path_buf()];

        if main.ends_with("main.nz") {
            let inside = nozomi_compiler::program::source_files(main.parent().unwrap());
            found.extend(inside.into_iter().filter(|path| path != main));
        }

        let files = found.into_iter().map(|path| {
            let text = std::fs::read_to_string(&path).unwrap();
            let text = if is_windows { text.replace('\n', "\r\n") } else { text };
            (folder.join(path.strip_prefix(main.parent().unwrap()).unwrap()), text)
        });
        Program { name, files: files.collect(), folder: folder.clone() }
    }

    /// Writes the files as they were, and opens them.
    fn docs(&self) -> Vec<Doc> {
        let doc = |(path, text): &(PathBuf, String)| {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
            Doc { path: path.clone(), uri: path_to_uri(path), text: text.clone(), is_open: true }
        };
        self.files.iter().map(doc).collect()
    }
}

/// What somebody does next. Each letter is a step of its own, and some take all back.
fn steps(rng: &mut Rng, docs: &[String], count: usize) -> Vec<Step> {
    let mut docs = docs.to_vec();
    let mut steps = Vec::new();
    let mut undone: Vec<(usize, Range<usize>, String)> = Vec::new();
    let mut doc = 0;
    let mut cut = String::new();

    for _ in 0..count {
        if rng.chance(1, 4) {
            doc = rng.below(docs.len());
        }

        let text = &mut docs[doc];
        let at = place(text, rng.below(text.len() + 1));
        let line = text[..at].rfind('\n').map_or(0, |end| end + 1);
        let mut edit = |text: &mut String, at: Range<usize>, new: &str| {
            let (start, end) = (place(text, at.start), place(text, at.end));
            undone.push((doc, start..start + new.len(), text[start..end].to_string()));
            text.replace_range(start..end, new);
            Step::Edit(doc, start..end, new.into())
        };

        match rng.below(13) {
            // A line of the program, or something that isn't finished, letter by letter.
            0..=2 => {
                let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
                let typed = if lines.is_empty() { "let".to_string() } else { rng.pick(&lines).to_string() };
                let typed = if rng.chance(1, 2) { format!("{typed}\n") } else { typed };
                let mut to = if rng.chance(1, 2) { line } else { at };
                let many = 1 + rng.below(typed.chars().count().clamp(1, 24));

                for letter in typed.chars().take(many) {
                    steps.push(edit(text, to..to, letter.encode_utf8(&mut [0; 4])));
                    to += letter.len_utf8();

                    if rng.chance(1, 12) {
                        steps.push(Step::Ask(doc, rng.below(QUESTIONS.len()), to));
                    }
                }
            }
            3 | 4 => steps.push(edit(text, at..at, rng.pick(&PASTED))),
            // Backspace
            5 => {
                let mut to = at;

                for _ in 0..1 + rng.below(8) {
                    let from = place(text, to.saturating_sub(1));
                    steps.push(edit(text, from..to, ""));
                    to = from;
                }
            }
            6 => {
                let lines = 1 + rng.below(4);
                let end: usize = text[line..].split_inclusive('\n').take(lines).map(str::len).sum();
                cut = text[line..line + end].to_string();
                steps.push(edit(text, line..line + end, ""));
            }
            7 => steps.push(edit(text, line..line, &cut)),
            8 => {
                for _ in 0..1 + rng.below(12) {
                    let Some((doc, at, old)) = undone.pop() else { break };
                    docs[doc].replace_range(at.clone(), &old);
                    steps.push(Step::Edit(doc, at, old));
                }
            }
            9 => {
                let mut all = Vec::new();

                for _ in 0..1 + rng.below(3) {
                    let at = rng.below(text.len() + 1);
                    let Step::Edit(_, at, new) = edit(text, at..at + rng.below(5), rng.pick(&PASTED)) else { continue };
                    all.push((at, new));
                }

                steps.push(Step::Edits(doc, all));
            }
            10 => steps.push(Step::Whole(doc, text.clone())),
            11 => match rng.below(4) {
                0 | 1 => steps.push(Step::Save(doc)),
                // What isn't saved is lost then, so an editor asks first.
                2 => steps.extend([Step::Save(doc), Step::Close(doc), Step::Wait, Step::Open(doc)]),
                _ => steps.extend([Step::Save(doc), Step::Close(doc)]),
            },
            _ => steps.push(Step::Open(doc)),
        }

        match rng.below(6) {
            0 => steps.push(Step::Wait),
            1 => steps.push(Step::Ask(doc, rng.below(QUESTIONS.len()), rng.below(docs[doc].len() + 1))),
            _ => {}
        }
    }

    steps
}

#[derive(Debug, Clone, PartialEq)]
struct Fault {
    name: String,
    detail: String,
}

fn fault(name: impl Into<String>, detail: impl Into<String>) -> Fault {
    Fault { name: name.into(), detail: detail.into() }
}

/// From an older text that it could read, the edited file still knows more borrows.
fn is_same_but_for_borrows(edited: &str, fresh: &str) -> bool {
    let mut left = fresh.chars().peekable();
    edited.chars().all(|c| left.next_if_eq(&c).is_some() || c == '&') && left.next().is_none()
}

/// The lines that only one of the two has.
fn difference(ours: &str, fresh: &str) -> String {
    let (a, b): (Vec<&str>, Vec<&str>) = (ours.lines().collect(), fresh.lines().collect());
    let only = |sign: &str, a: &[&str], b: &[&str]| -> String {
        let only = a.iter().filter(|line| !b.contains(line)).take(6);
        only.map(|line| format!("{sign} {}\n", line.chars().take(400).collect::<String>())).collect()
    };
    only("edited", &a, &b) + &only("fresh ", &b, &a)
}

/// The answers of both, once both show the same problems: the one sign that is missing is found while
/// nobody types, and that can be between the two answers.
fn ask_both(ours: &mut Session, fresh: &mut Session, what: &str, params: &Json) -> Result<(Json, Json), String> {
    let mut tries = 0;

    loop {
        let known = (ours.problems(), fresh.problems());
        let answers = (ours.ask(what, params.clone())?, fresh.ask(what, params.clone())?);

        if answers.0 == answers.1 {
            return Ok(answers);
        }

        ours.update().and(fresh.update())?;
        let now = (ours.problems(), fresh.problems());
        tries += 1;

        if now == known && now.0 == now.1 || tries == 5 {
            return Ok(answers);
        }

        std::thread::sleep(PAUSE);
    }
}

fn session(program: &Program, steps: &[Step], seed: u64, waits: bool, std_cache: &Path) -> Option<Fault> {
    let _ = std::fs::remove_dir_all(&program.folder);
    let stops = |e: String| Some(fault(if e.contains("panic") { "panic" } else { "stops" }, e));
    let mut ours = match Session::start(program.docs(), std_cache) {
        Ok(session) => session,
        Err(e) => return stops(e),
    };

    for step in steps {
        if let Err(e) = ours.take(step) {
            return stops(format!("{e} at {step:?} {}", ours.client.log.lock().unwrap()));
        }
    }

    if waits {
        if let Err(e) = ours.update() {
            return stops(e);
        }

        std::thread::sleep(PAUSE);
    } else {
        // Saved: all is shown at once then. The file stays as it is.
        for doc in (0..ours.docs.len()).filter(|i| ours.docs[*i].is_open).collect::<Vec<_>>() {
            let document = object(&[("textDocument", ours.document(doc))]);
            ours.client.notify("textDocument/didSave", document).ok();
        }
    }

    let docs = ours.docs.iter().map(|d| Doc {
        path: d.path.clone(),
        uri: d.uri.clone(),
        text: d.text.clone(),
        is_open: d.is_open,
    });
    let mut fresh = match Session::start(docs.collect(), std_cache) {
        Ok(session) => session,
        Err(e) => return stops(e),
    };

    if waits {
        std::thread::sleep(PAUSE);
    }

    let mut tries = 0;

    loop {
        if let Err(e) = ours.update().and(fresh.update()) {
            return stops(e);
        }

        tries += 1;
        // Only one of them has found the sign that explains all the others.
        let has_one = |s: &Session| s.problems().values().map(Vec::len).sum::<usize>() == 1;
        let is_still_found = has_one(&ours) != has_one(&fresh);

        if ours.problems() == fresh.problems() {
            break;
        } else if !waits && !is_still_found || tries == 4 {
            let all = |s: &Session| {
                let all = s
                    .problems()
                    .into_iter()
                    .flat_map(|(file, all)| all.into_iter().map(move |p| format!("{file}: {p}")));
                all.collect::<Vec<_>>().join("\n")
            };
            return Some(fault("problems", difference(&all(&ours), &all(&fresh))));
        }

        // The one sign that is missing takes a while to find.
        std::thread::sleep(PAUSE);
    }

    let mut rng = Rng::from_seed(seed);
    let is_right = ours.docs.iter().all(|doc| parse_file(&doc.text).1.is_empty());

    for doc in 0..ours.docs.len() {
        let source = ours.docs[doc].text.clone();

        if !ours.docs[doc].is_open {
            continue;
        }

        let is_readable = parse_file(&source).1.is_empty();
        let everything = object(&[("start", position(&source, 0)), ("end", position(&source, source.len()))]);
        let context = object(&[("diagnostics", Json::Array(Vec::new()))]);
        let range = [("textDocument", ours.document(doc)), ("range", everything), ("context", context)];
        let mut asked: Vec<(&str, Json)> =
            ["inlayHint", "foldingRange", "documentSymbol", "codeAction"].map(|what| (what, object(&range))).into();

        for _ in 0..12 {
            let at = rng.below(source.len() + 1);
            let what = *rng.pick(&QUESTIONS);
            // In a line that isn't finished it knows the function from the last time.
            if what != "signatureHelp" || is_right {
                asked.push((what, ours.question(doc, at)));
            }
        }

        for (what, params) in asked {
            match ask_both(&mut ours, &mut fresh, what, &params) {
                Ok((a, b))
                    if what == "hover"
                        && !is_readable
                        && is_same_but_for_borrows(&a.to_json_string(), &b.to_json_string()) => {}
                Ok((a, b)) if a != b => {
                    let lines = |j: &Json| match j {
                        Json::Array(all) => all.iter().map(Json::to_json_string).collect::<Vec<_>>().join("\n"),
                        other => other.to_json_string(),
                    };
                    let detail = difference(&lines(&a), &lines(&b));
                    return Some(fault(what, format!("{}\n{detail}", params.to_json_string())));
                }
                Ok(_) => {}
                Err(e) => return stops(e),
            }
        }
    }

    if !waits {
        return None;
    }

    for doc in &ours.docs {
        std::fs::write(&doc.path, &doc.text).unwrap();
    }

    let mut expected = BTreeSet::new();

    for doc in ours.docs.iter().filter(|doc| doc.is_open) {
        let main = main_file(&doc.path).unwrap_or(doc.path.clone());
        let source = std::fs::read_to_string(&main).unwrap();

        if let Err(BuildError::Program(errors, sources)) = check(&main.to_string_lossy(), &source) {
            expected.extend(errors.iter().map(|e| {
                let (path, _, at) = sources.locate(&e.span);
                format!("{}:{:?}: {}", path.rsplit('/').next().unwrap(), Some(at.start), e.code)
            }));
        }
    }

    let found = ours.errors();
    let show = |all: &BTreeSet<String>| all.iter().cloned().collect::<Vec<_>>().join("\n");
    (found != expected).then(|| fault("check", difference(&show(&found), &show(&expected)).replace("fresh ", "check ")))
}

/// The fewest steps that still show it.
fn fewest(steps: Vec<Step>, mut shows: impl FnMut(&[Step]) -> bool) -> Vec<Step> {
    let start = Instant::now();
    let mut steps = steps;
    let mut size = steps.len().div_ceil(2);

    while size > 0 && start.elapsed() < SHRINK_BUDGET {
        let mut at = 0;
        let mut is_less = false;

        while at < steps.len() && start.elapsed() < SHRINK_BUDGET {
            let end = (at + size).min(steps.len());
            let less: Vec<Step> = steps[..at].iter().chain(&steps[end..]).cloned().collect();

            if shows(&less) {
                steps = less;
                is_less = true;
            } else {
                at += size;
            }
        }

        size = if size == 1 && is_less { 1 } else { size / 2 };
    }

    steps
}

fn programs() -> Vec<PathBuf> {
    let all = layout::programs(&[
        "tests/programs",
        "tests/modules",
        "tests/type-errors",
        "tests/module-errors",
        "tests/ownership-errors",
        "tests/lints",
    ]);
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests");
    let is_alone = |path: &PathBuf| {
        let folder = path.parent().unwrap().strip_prefix(&root).map_or(0, |f| f.components().count());
        path.extension().is_some_and(|e| e == "nz") && (folder == 1 || path.ends_with("main.nz"))
    };
    let all = all.into_iter().filter(is_alone);
    all.filter(|path| std::fs::read_to_string(path).is_ok_and(|text| text.len() < 6000 && !text.contains("Rust")))
        .collect()
}

/// Small functions, and how `main` calls each. They share the names of their variables, so what a
/// check keeps of one must not get into another.
const SMALL: [(&str, &str); 9] = [
    ("let F (n: u32) (more: &mut Vector<String>) (name: &String) =\n  let n = n + 1\n  more.push name.clone\n  n", "F 1 &mut more &name"),
    ("let F () =\n  let mut kept = []\n  let mut more = kept\n  more.push \"a\".upper\n  more", "F"),
    ("let F (names: &Vector<String>) =\n  let mut more = []\n  for name in names\n    more.push name\n  more.len", "F &names"),
    ("let F (names: Vector<String>) =\n  let mut kept = Map.new\n  for name in names\n    kept[name.clone] = name.len\n  kept.len", "F names.clone"),
    ("let F names =\n  let kept = [names]\n  kept.len", "F names.clone"),
    ("let F more name =\n  more.push name\n  more.len", "F &mut more name.clone"),
    ("let F (name: String?) =\n  match name with\n    | Some text when text.len > 1 -> text.len\n    | Some text -> text.clone.len\n    | None -> 0", "F (Some name.clone)"),
    ("let F (names: &Vector<String>) : Vector<&String> =\n  names.fold [] fun more name ->\n    let mut more = more\n    more.push name\n    more", "F &names"),
    ("let F (text: &String) =\n  let mut more = Vector.new\n  for name in text.words\n    more.push name\n  let kept = more\n  kept.len", "F &name"),
];

/// A program of these, with some of them in a second file.
fn small_functions(rng: &mut Rng, folder: &Path) -> Program {
    let mut texts = ["mod Helpers\n\n".to_string(), String::new()];
    let mut main =
        "let main () =\n  let names = [\"ann\", \"bob\"]\n  let mut more = [\"x\"]\n  let name = \"z\".upper\n"
            .to_string();

    for i in 0..18 {
        let (function, call) = rng.pick(&SMALL);
        let (file, prefix) = if i < 13 { (0, "") } else { (1, "Helpers.") };
        texts[file] += &format!("{}\n\n", function.replacen('F', &format!("f{i}"), 1));
        main += &format!("  _ = {prefix}{}\n", call.replacen('F', &format!("f{i}"), 1));
    }

    texts[0] += &(main + "  print \"#{names:?} #{more:?} #{name}\"\n");
    let files = ["main.nz", "helpers.nz"].map(|name| folder.join(name)).into_iter().zip(texts).collect();
    Program { name: "small functions".into(), folder: folder.to_path_buf(), files }
}

/// Somebody tries something, sees what the editor says, and takes it back or goes on.
fn tries(rng: &mut Rng, docs: &[String], count: usize) -> Vec<Step> {
    let mut docs = docs.to_vec();
    let mut steps = Vec::new();

    for i in 0..count {
        let doc = rng.below(4) / 3;
        let text = &mut docs[doc];
        let all = |sign: &str| text.match_indices(sign).map(|(at, sign)| at..at + sign.len()).collect::<Vec<_>>();
        let way = rng.below(8);
        let places = match way {
            0 => all("\n  "),
            1 => all("name"),
            2 => all("let f"),
            _ => ["&mut ", "&", ".clone", "mut "].iter().flat_map(|sign| all(sign)).collect(),
        };

        // The few functions of the second file can all be without a sign.
        if places.is_empty() {
            continue;
        }

        let at = rng.pick(&places).clone();
        let (at, new) = match way {
            // A line that isn't finished
            0 => {
                let line = at.start;
                let end = line + 1 + text[line + 1..].find('\n').unwrap();
                let typed = text[line..line + 4 + rng.below(end - line - 3)].to_string();
                (line..line, typed)
            }
            1 => (at, "nam".to_string()),
            // Another name for a function, only where it is
            2 => (at, "let g".to_string()),
            _ => (at, String::new()),
        };
        let (old, now) = (text[at.clone()].to_string(), at.start..at.start + new.len());
        steps.extend([Step::Edit(doc, at, new), Step::Wait]);

        if i % 3 == 0 {
            let at = rng.below(text.len());
            steps.extend([Step::Ask(doc, rng.below(QUESTIONS.len()), at), Step::Wait]);
        }

        steps.extend([Step::Edit(doc, now, old), Step::Wait]);

        if rng.chance(1, 4) {
            let (name, new) = (format!("f{} ", rng.below(13)), format!("h{i} "));
            *text = text.replace(&name, &new);
            steps.extend([Step::Whole(doc, text.clone()), Step::Wait]);
        }
    }

    steps
}

#[test]
fn a_mistake_in_one_of_many_functions_stays_there() {
    install_panic_hook();
    let work = for_test("editor-tries");
    // These find that mistake in the compiler without the first program too.
    let seed = setting("NOZOMI_EDITS_SEED").unwrap_or(3);
    let rounds = setting("NOZOMI_EDITS_ROUNDS").unwrap_or(10);
    let mut rng = Rng::from_seed(seed);

    // Once, a check had no end after this edit, since one function saw what another one left.
    let text = [SMALL[1].0.replace('F', "one"), SMALL[0].0.replacen('F', "two", 1)].join("\n\n")
        + "\n\nlet main () =\n  let name = \"b\".upper\n  let mut all = [\"a\".upper]\n  let n = two 1 &mut all &name\n  \
           print \"#{n} #{all.len} #{one.len}\"\n";
    let clone = text.find(".clone").unwrap();
    let steps = vec![Step::Edit(0, clone..clone + 6, String::new()), Step::Wait];
    let folder = work.join("first");
    let files = vec![(folder.join("main.nz"), text)];
    let mut all = vec![(Program { name: "two functions".into(), folder, files }, steps)];

    for round in 0..rounds {
        let program = small_functions(&mut rng, &work.join(round.to_string()));
        let texts: Vec<String> = program.files.iter().map(|file| file.1.clone()).collect();
        all.push((program, tries(&mut rng, &texts, 15)));
    }

    let next = Mutex::new(all.into_iter().enumerate());
    let std_cache = work.join("std");
    std::thread::scope(|scope| {
        for thread in 0..setting("NOZOMI_EDITS_THREADS").unwrap_or(3) {
            let (next, std_cache) = (&next, std_cache.join(thread.to_string()));
            scope.spawn(move || loop {
                let Some((i, (program, steps))) = next.lock().unwrap().next() else { break };
                let std_cache = std_cache.clone();
                let name = format!("{} {i}", program.name);
                let found = run_catching(name, LIMIT, move || session(&program, &steps, i as u64, false, &std_cache));
                assert_eq!(found, Ok(Ok(None)), "{i}");
            });
        }
    });
}

#[test]
fn only_a_missing_borrow_is_let_through() {
    let same = [("&String", "String"), ("&A -> &B", "A -> B"), ("&A", "&A"), ("&&A", "&A")];
    let other = [("String", "&String"), ("&Text", "String"), ("&A -> B", "A -> &B"), ("&A", ""), ("null", "&A")];
    assert!(same.iter().all(|(edited, fresh)| is_same_but_for_borrows(edited, fresh)));
    assert!(!other.iter().any(|(edited, fresh)| is_same_but_for_borrows(edited, fresh)));
}

#[test]
fn edited_text_is_like_opened_text() {
    install_panic_hook();
    let work = for_test("editor-edits");
    let only = std::env::var("NOZOMI_EDITS_IN").ok();
    let seed = setting("NOZOMI_EDITS_SEED");
    let searches = seed.is_some() || only.is_some();
    let mut all = programs();

    match &only {
        Some(only) => all.retain(|path| path.to_string_lossy().contains(only.as_str())),
        None if !searches => all.retain(|path| USUAL.iter().any(|usual| path.ends_with(usual))),
        None => {}
    }

    assert!(!all.is_empty());
    let seed = seed.unwrap_or(1);
    let rounds = setting("NOZOMI_EDITS_ROUNDS").map_or(if searches { 60 } else { all.len() }, |n| n as usize);
    let count = setting("NOZOMI_EDITS_STEPS").map_or(if searches { 25 } else { 12 }, |n| n as usize);
    let threads = setting("NOZOMI_EDITS_THREADS").map_or(3, |n| n as usize);
    let (next, sent) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let finds: Mutex<BTreeMap<String, (usize, String)>> = Mutex::default();

    std::thread::scope(|scope| {
        for thread in 0..threads {
            let (work, all, next, sent, finds) = (work.join(thread.to_string()), &all, &next, &sent, &finds);
            scope.spawn(move || loop {
                let round = next.fetch_add(1, Ordering::Relaxed);

                if round >= rounds {
                    break;
                }

                let mut rng = Rng::from_seed((seed << 32) + round as u64);
                let main = if searches { rng.pick(all) } else { &all[round] };
                let mut program = Program::new(main, &work.join("files"), rng.chance(1, 4));

                if rng.chance(1, 3) {
                    let other = Program::new(rng.pick(all), &work.join("files/other"), false);
                    program.name += &format!(" and {}", other.name);
                    program.files.extend(other.files);
                }

                let texts: Vec<String> = program.files.iter().map(|f| f.1.clone()).collect();
                let steps = steps(&mut rng, &texts, count);
                let waits = if searches { rng.chance(1, 3) } else { round == 0 };
                let std_cache = work.join("std");
                sent.fetch_add(steps.len(), Ordering::Relaxed);
                let run = |steps: &[Step]| {
                    let (program, steps, std_cache) = (program.clone(), steps.to_vec(), std_cache.clone());
                    let name = format!("{} {round}", program.name);
                    let found = run_catching(name, LIMIT * 2, move || {
                        session(&program, &steps, round as u64, waits, &std_cache)
                    });
                    match found {
                        Ok(Ok(found)) => found,
                        Ok(Err((at, said))) => Some(fault("panic in the test", format!("{said} at {at}"))),
                        Err(()) => Some(fault("never ends", "")),
                    }
                };
                let Some(found) = run(&steps) else { continue };
                let mut last = found.clone();
                let steps = match finds.lock().unwrap().get(&found.name) {
                    Some((known, _)) if *known > 3 => steps,
                    _ => fewest(steps, |less| {
                        let now = run(less).filter(|now| now.name == found.name);
                        last = now.clone().unwrap_or(last.clone());
                        now.is_some()
                    }),
                };
                let steps = steps.iter().map(|s| format!("  {s:?}\n")).collect::<String>();
                let shown = format!("{} (round {round}, waits: {waits})\n{}\n{steps}", program.name, last.detail);
                let mut finds = finds.lock().unwrap();
                let find = finds.entry(found.name).or_default();
                find.0 += 1;

                if find.0 <= 4 {
                    find.1 += &format!("-- {}\n", shown.chars().take(3000).collect::<String>());
                }
            });
        }
    });

    let finds = finds.into_inner().unwrap();
    println!("{rounds} sessions, {} steps", sent.into_inner());
    let shown: String = finds.iter().map(|(name, (count, shown))| format!("== {name}: {count}\n{shown}")).collect();
    assert!(finds.is_empty(), "\n{shown}");
}
