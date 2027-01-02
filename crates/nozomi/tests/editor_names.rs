//! What the editor knows about each name of a right program fits together:
//! - each place of `references` has the same references and leads to the same definition, and no
//!   other place does
//! - with a new name everywhere the program is still right, and with one that is taken it prints
//!   the same, or the server refuses it
//! - a completion offers the name that stands there, and no other that can't stand there
//!
//! With one of these it searches in all programs:
//! - `NOZOMI_NAMES_SEED`: other names, of programs that it picks
//! - `NOZOMI_NAMES_IN`: only programs with this in their path
//! - `NOZOMI_NAMES_PROGRAMS`: how many programs (default `60`)
//! - `NOZOMI_NAMES_EACH`: how many names of each are renamed and completed (default `40`)
//! - `NOZOMI_NAMES_THREADS`: how many programs at the same time (default `3`)

#[path = "../../nozomi_compiler/tests/common/mod.rs"]
mod common;
mod editor;

use common::{install_panic_hook, layout, run_catching, run_catching_deep, setting, Rng};
use editor::{apply_text_edits, path_to_uri, LspClient};
use nozomi_compiler::build::{check, check_to_run, BuildError};
use nozomi_compiler::check::builtin_members;
use nozomi_compiler::disk::for_test;
use nozomi_compiler::eval::run_checked;
use nozomi_compiler::json::Json;
use nozomi_compiler::must_build::{must_build, uses_tasks};
use nozomi_compiler::prelude::is_builtin_type;
use nozomi_compiler::program::source_files;
use nozomi_compiler::world::Output;
use nozomi_syntax::lexer::{hole_end, lex, TokenKind};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const LIMIT: Duration = Duration::from_secs(60);

/// Closures, fields, traits, patterns, borrows and modules.
const USUAL: [&str; 6] = [
    "programs/closures.nz",
    "programs/enums.nz",
    "programs/methods_of_two_traits.nz",
    "programs/patterns_inside.nz",
    "modules/shapes/main.nz",
    "modules/shop/main.nz",
];

/// The kinds of a class, an enum, an interface and a struct in the protocol.
const TYPES: [Option<i64>; 4] = [Some(7), Some(13), Some(8), Some(22)];

/// Words of the language, and the methods that a program need not write.
const OF_LANGUAGE: [&str; 15] = [
    "Arc",
    "Box",
    "Intrinsics",
    "Rc",
    "as",
    "async",
    "await",
    "collect",
    "count",
    "dyn",
    "extern",
    "iter",
    "main",
    "select",
    "str",
];

/// The file, and the line and the column as an editor counts them.
type Place = (String, i64, i64);

#[derive(Clone, Debug)]
struct Word {
    file: usize,
    start: usize,
    name: String,
    place: Place,
}

/// What the editor says of a word.
struct Known {
    references: BTreeSet<Place>,
    definition: Option<Place>,
}

struct Program {
    name: String,
    /// Relative paths and texts. The main file is the first.
    files: Vec<(PathBuf, String)>,
    folder: PathBuf,
}

/// The names in the code of a file, also in the `#{…}` of a text.
fn names(source: &str) -> Vec<(usize, String)> {
    let mut found = Vec::new();

    for token in lex(source).tokens {
        let text = &source[token.range.clone()];

        match token.kind {
            TokenKind::Ident => found.push((token.range.start, text.to_string())),
            TokenKind::Literal => {
                for hole in holes(text) {
                    let start = token.range.start + hole.start;
                    found.extend(names(&text[hole]).into_iter().map(|(at, name)| (start + at, name)));
                }
            }
            _ => {}
        }
    }

    found
}

/// The code in each `#{…}` of a text, without what comes after a `:`.
fn holes(text: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut at = 1;

    while text.starts_with('"') && at < text.len() {
        if text.as_bytes()[at] == b'\\' {
            at += 2;
        } else if text[at..].starts_with("#{") {
            let end = hole_end(text.as_bytes(), at + 2);
            found.push(at + 2..format_start(&text[at + 2..end]).map_or(end, |format| at + 2 + format));
            at = end + 1;
        } else {
            at += text[at..].chars().next().map_or(1, char::len_utf8);
        }
    }

    found
}

/// Where the `:` in `price:>8` is. That of `ship ~to:"Zadar"` isn't one.
fn format_start(code: &str) -> Option<usize> {
    let tokens = lex(code).tokens;
    let text = |i: usize| &code[tokens[i].range.clone()];
    let mut depth = 0;

    for i in 0..tokens.len() {
        match text(i) {
            "{" | "(" | "[" => depth += 1,
            "}" | ")" | "]" => depth -= 1,
            ":" if depth == 0 && (i < 2 || text(i - 2) != "~") => return Some(tokens[i].range.start),
            _ => {}
        }
    }

    None
}

/// Is this a field and a variable in one, as in `Order { total }`, or a label and a variable?
fn is_short(source: &str, word: &Word) -> bool {
    let (before, after) = (source[..word.start].trim_end(), source[word.start + word.name.len()..].trim_start());
    let before = before.strip_suffix("mut").unwrap_or(before).trim_end();
    (before.ends_with(['{', ',']) || before.ends_with(" with")) && after.starts_with([',', '}'])
        || before.ends_with('~') && !after.starts_with(':')
}

/// Does the program name something there: not in `#[expect(self-comparison)]`, and not a word of the language?
fn is_name(source: &str, word: &Word) -> bool {
    let line = source[..word.start].rsplit('\n').next().unwrap();
    // `type Id = distinct u64`
    let is_word = line.trim_start().starts_with("#[")
        || line.starts_with("type ") && word.name == "distinct"
        || line.trim().is_empty() && ["default", "ignorable"].contains(&word.name.as_str());
    word.name != "_" && !is_word && !OF_LANGUAGE.contains(&word.name.as_str())
}

/// Is this the second `a` in `| .Left a | .Right a`, which gives the same variable its name?
fn is_bound_again(source: &str, word: &Word, first: usize) -> bool {
    let between = source.get(first..word.start).unwrap_or_default();
    between.contains('|') && !["->", " in ", "=", "\n"].iter().any(|end| between.contains(end))
}

fn is_type(name: &str) -> bool {
    name.starts_with(char::is_uppercase)
}

fn object(fields: &[(&str, Json)]) -> Json {
    Json::Object(fields.iter().map(|(name, value)| (name.to_string(), value.clone())).collect())
}

fn position(source: &str, at: usize) -> (i64, i64) {
    let start = source[..at].rfind('\n').map_or(0, |end| end + 1);
    (source[..start].matches('\n').count() as i64, source[start..at].encode_utf16().count() as i64)
}

fn place_of(location: &Json) -> Option<Place> {
    let start = location.get("range")?.get("start")?;
    Some((location.get("uri")?.str()?.into(), start.get("line")?.i64()?, start.get("character")?.i64()?))
}

impl Program {
    fn new(main: &Path, work: &Path) -> Program {
        let from = main.parent().unwrap();
        let name = main.to_string_lossy().rsplit("tests/").next().unwrap().to_string();
        let mut paths = vec![main.to_path_buf()];

        if main.ends_with("main.nz") {
            paths.extend(source_files(from).into_iter().filter(|path| path != main));
        }

        let files =
            paths.iter().map(|p| (p.strip_prefix(from).unwrap().into(), std::fs::read_to_string(p).unwrap())).collect();
        Program { folder: work.join(name.replace(['/', '.'], "-")), name, files }
    }

    fn uri(&self, file: usize) -> String {
        path_to_uri(&self.folder.join("open").join(&self.files[file].0))
    }

    fn words(&self) -> Vec<Word> {
        let mut words = Vec::new();

        for (file, (_, text)) in self.files.iter().enumerate() {
            words.extend(names(text).into_iter().map(|(start, name)| {
                let (line, column) = position(text, start);
                Word { file, start, name, place: (self.uri(file), line, column) }
            }));
        }

        words
    }

    /// The path and the text of the main file, when these are the files.
    fn written(&self, folder: &str, texts: &[String]) -> (String, String) {
        for ((path, _), text) in self.files.iter().zip(texts) {
            let path = self.folder.join(folder).join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }

        (self.folder.join(folder).join(&self.files[0].0).to_string_lossy().into(), texts[0].clone())
    }

    fn texts(&self) -> Vec<String> {
        self.files.iter().map(|f| f.1.clone()).collect()
    }

    /// Its errors, with the offset of each in its file.
    fn errors(&self, texts: &[String]) -> Vec<(usize, String)> {
        let (path, source) = self.written("changed", texts);
        let checked = run_catching("check".into(), LIMIT, move || match check(&path, &source) {
            Ok(_) => Vec::new(),
            Err(BuildError::Program(errors, sources)) => {
                errors.iter().map(|e| (sources.locate(&e.span).2.start, format!("{}: {}", e.code, e.message))).collect()
            }
            Err(_) => vec![(0, "the check has another error".into())],
        });
        match checked {
            Ok(Ok(errors)) => errors,
            Ok(Err((at, said))) => vec![(0, format!("panic at {at}: {said}"))],
            Err(()) => vec![(0, "never ends".into())],
        }
    }

    /// `None` if only a built program can say it.
    fn prints(&self, texts: &[String]) -> Option<String> {
        let (path, source) = self.written("changed", texts);
        let run = run_catching_deep(1 << 30, "run".into(), LIMIT, move || {
            let run = check_to_run(&path, &source, false).ok()?;

            if run.uses_rust || run.changes_copy || must_build(&run.file) || uses_tasks(&run.file) {
                return None;
            }

            let (result, out) = run_checked(&run.file, vec![], Output::Capture(String::new()), run.facts);
            let Output::Capture(said) = out else { unreachable!() };
            Some(said + &result.err().map(|e| e.msg).unwrap_or_default())
        });
        match run {
            Ok(said) => said.ok()?,
            Err(()) => Some("never ends".into()),
        }
    }
}

struct Editor<'a> {
    client: LspClient,
    program: &'a Program,
}

impl Editor<'_> {
    fn open(&mut self) {
        self.program.written("open", &self.program.texts());

        for (file, (_, text)) in self.program.files.iter().enumerate() {
            let text = [("uri", Json::Str(self.program.uri(file))), ("text", Json::Str(text.clone()))];
            let about = [("version", Json::Int(1)), ("languageId", Json::Str("nozomi".into()))];
            let params = object(&[("textDocument", object(&[&text[..], &about].concat()))]);
            self.client.notify("textDocument/didOpen", params).unwrap();
        }
    }

    fn close(&mut self) {
        for file in 0..self.program.files.len() {
            let document = object(&[("uri", Json::Str(self.program.uri(file)))]);
            self.client.notify("textDocument/didClose", object(&[("textDocument", document)])).unwrap();
        }
    }

    /// The answer, or the reason why there is none.
    fn ask(&mut self, what: &str, place: &Place, more: &[(&str, Json)]) -> Result<Json, String> {
        let at = object(&[("line", Json::Int(place.1)), ("character", Json::Int(place.2))]);
        let document = object(&[("uri", Json::Str(place.0.clone()))]);
        let params = object(&[&[("textDocument", document), ("position", at)], more].concat());
        let answer = self.client.call(&format!("textDocument/{what}"), params, LIMIT)?;

        match answer.get("error") {
            Some(error) => Err(error.get("message").and_then(Json::str).unwrap_or_default().into()),
            None => Ok(answer.get("result").cloned().unwrap_or(Json::Null)),
        }
    }

    fn known(&mut self, place: &Place) -> Result<Known, String> {
        let all = object(&[("includeDeclaration", Json::Bool(true))]);
        let references = self.ask("references", place, &[("context", all)])?;
        let definition = self.ask("definition", place, &[])?;
        Ok(Known {
            references: references.items().iter().filter_map(place_of).collect(),
            definition: place_of(&definition),
        })
    }

    /// The files with another name there.
    fn renamed(&mut self, place: &Place, new: &str) -> Result<Vec<String>, String> {
        let edit = self.ask("rename", place, &[("newName", Json::Str(new.into()))])?;
        let changes = edit.get("changes").ok_or("there is nothing to change")?;
        let texts =
            self.program.files.iter().enumerate().map(|(file, (_, text))| match changes.get(&self.program.uri(file)) {
                Some(edits) => apply_text_edits(text, edits.items()),
                None => Ok(text.clone()),
            });
        texts.collect()
    }
}

#[derive(Default)]
struct Finds(Mutex<BTreeMap<String, (usize, String)>>);

impl Finds {
    fn add(&self, what: &str, program: &Program, word: &Word, detail: String) {
        let mut finds = self.0.lock().unwrap();
        let find = finds.entry(what.into()).or_default();
        find.0 += 1;

        if find.0 <= 5 {
            let line = program.files[word.file].1.lines().nth(word.place.1 as usize).unwrap_or_default();
            let file = program.files[word.file].0.display();
            let place = format!("{} {file}:{}:{}", program.name, word.place.1 + 1, word.place.2 + 1);
            find.1 += &format!("  `{}` in {place}\n    {line}\n    {detail}\n", word.name);
        }
    }
}

/// What a program prints, with `_` for these two names and without spaces. Its help has the
/// parameters of `main` in capitals, or as `--top-n`.
fn without_names(printed: &str, one: &str, other: &str) -> String {
    let printed =
        [one, other].iter().fold(printed.to_string(), |text, name| text.replace(&name.replace('_', "-"), name));
    let words = printed.split_inclusive(|c: char| !c.is_alphanumeric() && c != '_').map(|word| {
        let name = word.trim_end_matches(|c: char| !c.is_alphanumeric() && c != '_');
        if name.eq_ignore_ascii_case(one) || name.eq_ignore_ascii_case(other) {
            format!("_{}", &word[name.len()..])
        } else {
            word.into()
        }
    });
    words.collect::<String>().replace(' ', "")
}

/// The text with another name at this place.
fn with_name(text: &str, word: &Word, new: &str) -> String {
    format!("{}{new}{}", &text[..word.start], &text[word.start + word.name.len()..])
}

fn look_at(editor: &mut Editor, library: &BTreeSet<String>, each: usize, rng: &mut Rng, finds: &Finds) {
    let program = editor.program;
    let words = program.words();
    let text_at: BTreeMap<&Place, &Word> = words.iter().map(|word| (&word.place, word)).collect();
    let mut known = Vec::new();

    for word in &words {
        match editor.known(&word.place) {
            Ok(one) => known.push(one),
            Err(why) => {
                finds.add("no answer", program, word, why);
                return;
            }
        }
    }

    let of_place: BTreeMap<&Place, &Known> = words.iter().map(|word| &word.place).zip(&known).collect();
    let mut groups: BTreeMap<&BTreeSet<Place>, usize> = BTreeMap::new();

    for (i, (word, one)) in words.iter().zip(&known).enumerate() {
        let is_own = |place: &Place| text_at.get(place).is_some_and(|other| other.name == word.name);

        if one.references.is_empty() {
            if one.definition.as_ref().is_some_and(is_own) && word.name != "self" && word.name != "main" {
                finds.add("no references, but a definition", program, word, format!("{:?}", one.definition));
            } else if one.definition.is_none()
                && is_name(&program.files[word.file].1, word)
                && !library.contains(&word.name)
                && !is_builtin_type(&word.name)
            {
                finds.add("not known", program, word, String::new());
            }

            continue;
        }

        if !one.references.contains(&word.place) {
            finds.add("isn't in its own references", program, word, format!("{:?}", one.references));
        }

        for place in &one.references {
            let Some(other) = text_at.get(place).copied() else {
                finds.add("a reference isn't a name", program, word, format!("{place:?}"));
                continue;
            };
            let its = of_place[place];

            if its.references != one.references && ![word, other].iter().any(|w| is_short(&program.files[w.file].1, w))
            {
                let only: Vec<_> = its.references.symmetric_difference(&one.references).collect();
                finds.add("references differ", program, word, format!("{place:?}: {only:?}"));
            }
        }

        // The method of an impl leads to itself, and not to its trait.
        if let Some(place) = one.definition.as_ref().filter(|place| !one.references.contains(place)) {
            if text_at.contains_key(place) && !is_short(&program.files[word.file].1, word) {
                finds.add("the definition isn't a reference", program, word, format!("{place:?}"));
            }
        }

        groups.entry(&one.references).or_insert(i);
    }

    let mut groups: Vec<(&BTreeSet<Place>, usize)> = groups.into_iter().collect();
    let start = Instant::now();
    // One that takes long by itself isn't run again for each name.
    let prints = program.prints(&program.texts()).filter(|_| start.elapsed() < Duration::from_millis(200));

    for _ in 0..each.min(groups.len()) {
        let (group, first) = groups.swap_remove(rng.below(groups.len()));
        let places: Vec<&Place> = group.iter().collect();
        let Some(word) = text_at.get(*rng.pick(&places)).copied() else { continue };

        if is_short(&program.files[word.file].1, word) {
            continue;
        }

        let fresh = match &words[first].name {
            // `impl Pair<T>` declares its `T` only with one letter.
            name if is_type(name) && name.len() == 1 => "Q",
            name if is_type(name) => "Zqz",
            _ => "zqz",
        };

        match editor.renamed(&word.place, fresh) {
            Ok(texts) => {
                let errors = program.errors(&texts);
                let count = texts.iter().map(|text| names(text).iter().filter(|n| n.1 == fresh).count()).sum::<usize>();

                if let Some((_, first)) = errors.first() {
                    finds.add("wrong with a new name", program, word, first.clone());
                } else if count != group.len() {
                    finds.add("not all are renamed", program, word, format!("{count} of {}", group.len()));
                }
            }
            Err(why)
                if why.contains("starts at `main`")
                    || why.contains("is a method of the trait")
                    || why.contains("is a type of the trait")
                    || why.contains("is what the C library calls it")
                    || why.contains("doesn't match its interface")
                    || why.contains("belongs to") => {}
            // A type with one of these can be looped over.
            Err(_) if ["next", "iter"].contains(&word.name.as_str()) => {}
            Err(why) => finds.add("a new name is refused", program, word, why),
        }

        let is_near = |w: &&Word| w.file == word.file && (w.place.1 - word.place.1).abs() < 8;
        let taken =
            words.iter().filter(is_near).filter(|w| w.name != word.name && is_type(&w.name) == is_type(&word.name));
        let taken: BTreeSet<&str> = taken.map(|w| w.name.as_str()).collect();
        let mut taken: Vec<&str> = taken.into_iter().collect();

        for _ in 0..3.min(taken.len()) {
            let new = taken.swap_remove(rng.below(taken.len()));
            let Ok(texts) = editor.renamed(&word.place, new) else { continue };

            if let Some((_, first)) = program.errors(&texts).first() {
                finds.add("wrong with a taken name", program, word, format!("{new}: {first}"));
                continue;
            }

            let Some(before) = &prints else { continue };
            let after = program.prints(&texts).unwrap_or_else(|| "needs a build".into());

            // `Debug` prints names.
            if without_names(before, &word.name, new) != without_names(&after, &word.name, new) {
                finds.add("prints something else with a taken name", program, word, format!("{new}\n{after}"));
            }
        }
    }

    for _ in 0..each {
        let i = rng.below(words.len());
        let (word, one) = (&words[i], &known[i]);
        let letters = 1 + rng.below(word.name.chars().count());
        let written: String = word.name.chars().take(letters).collect();
        let (uri, line, column) = word.place.clone();
        let place = (uri, line, column + written.encode_utf16().count() as i64);
        let items = match editor.ask("completion", &place, &[]) {
            Ok(items) => items,
            Err(why) => {
                finds.add("no completion", program, word, why);
                continue;
            }
        };
        let labels: Vec<&str> = items.items().iter().filter_map(|item| item.get("label")?.str()).collect();

        let source = &program.files[word.file].1;
        let defined = one.definition.as_ref().and_then(|place| text_at.get(place)).filter(|w| w.file == word.file);
        let is_declared =
            ["val ", "struct ", "enum ", "trait ", "type ", "\" as "].iter().any(|w| source[..word.start].ends_with(w));
        let is_new =
            is_declared || defined.is_some_and(|w| w.start == word.start || is_bound_again(source, word, w.start));

        // For a `.Left` of no known type, the editor only offers what the program itself declares.
        let before_dot = source[..word.start].strip_suffix('.');
        let is_variant = is_type(&word.name) && before_dot.is_some_and(|text| text.ends_with([' ', '(', '[']));
        let is_own = program.files.iter().any(|(_, text)| text.contains(&format!("| {}", word.name)));
        let is_lost = is_variant && !is_own;

        if is_name(source, word) && !is_new && !is_lost && !labels.contains(&word.name.as_str()) {
            finds.add("the name isn't offered", program, word, format!("after `{written}`, {} others", labels.len()));
        }

        if !is_name(source, word) {
            continue;
        }

        // A module, a word of the language, a type for a value and a trait after `impl` need
        // something after them.
        let kind = |item: &Json| item.get("kind").and_then(Json::i64);
        let of_word = items.items().iter().find(|i| i.get("label").and_then(Json::str) == Some(&word.name));
        let is_for_type = of_word.is_some_and(|item| TYPES.contains(&kind(item)));
        let is_alone = |item: &&Json| match kind(item) {
            Some(9 | 14) => false,
            Some(8) if source[..word.start].ends_with("impl ") => false,
            kind => is_for_type || !TYPES.contains(&kind),
        };
        let fits = items.items().iter().filter(is_alone).filter_map(|item| item.get("label")?.str());
        let fits: Vec<&str> = fits.filter(|l| l.starts_with(&written) && *l != word.name).collect();

        // What comes after the name is for this one only.
        if source[word.start + word.name.len()..].trim_start_matches(' ').starts_with(['.', '<', '{', '(', '=', ':']) {
            continue;
        }

        for _ in 0..2.min(fits.len()) {
            let label = *rng.pick(&fits);
            let mut texts = program.texts();
            texts[word.file] = with_name(&texts[word.file], word, label);
            let is_wrong = |(at, what): &(usize, String)| {
                let is_it = ["has no ", "unknown-", "is a module", "is a trait, not"];
                let is_it = is_it.iter().any(|part| what.contains(part))
                    && what.contains(&format!("`{label}`"))
                    && !what.contains(&format!("`{label}` has no"));
                let is_here = (word.start.saturating_sub(40)..word.start + 40).contains(at);
                is_here && (is_it || what.starts_with("syntax"))
            };

            if let Some((_, error)) = program.errors(&texts).into_iter().find(is_wrong) {
                finds.add("an offered name can't stand there", program, word, format!("{label}: {error}"));
            }
        }
    }
}

/// All names that the library has, and the words of the language.
fn library() -> BTreeSet<String> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../std");
    let files = source_files(&folder).into_iter();
    let names = files.flat_map(|file| names(&std::fs::read_to_string(file).unwrap())).map(|(_, name)| name);
    names.chain(builtin_members("String", false).map(|(name, _)| name.to_string())).collect()
}

#[test]
fn the_editor_knows_each_name() {
    install_panic_hook();
    let number = |name, or: usize| setting(name).map_or(or, |n| n as usize);
    let only = std::env::var("NOZOMI_NAMES_IN").ok();
    let searches = only.is_some() || setting("NOZOMI_NAMES_SEED").is_some();
    let seed = setting("NOZOMI_NAMES_SEED").unwrap_or(1);
    let work = for_test("editor-names");
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests");
    let is_program = |path: &PathBuf| {
        let folder = path.parent().unwrap().strip_prefix(&root).map_or(0, |f| f.components().count());
        path.extension().is_some_and(|e| e == "nz") && (folder == 1 || path.ends_with("main.nz"))
    };
    let all = layout::programs(&["tests/programs", "tests/native", "tests/modules"]).into_iter().filter(is_program);
    let mut all: Vec<PathBuf> = all.collect();
    let mut rng = Rng::from_seed(seed);

    match &only {
        Some(only) => all.retain(|path| path.to_string_lossy().contains(only.as_str())),
        None if searches => {
            (1..all.len()).rev().for_each(|i| all.swap(i, rng.below(i + 1)));
            all.truncate(number("NOZOMI_NAMES_PROGRAMS", 60));
        }
        None => all.retain(|path| USUAL.iter().any(|usual| path.ends_with(usual))),
    }

    assert!(!all.is_empty());
    let each = number("NOZOMI_NAMES_EACH", if searches { 40 } else { 4 });
    let (next, finds, library) = (AtomicUsize::new(0), Finds::default(), library());

    std::thread::scope(|scope| {
        for thread in 0..number("NOZOMI_NAMES_THREADS", 3) {
            let (all, next, finds, library, work) = (&all, &next, &finds, &library, work.join(thread.to_string()));
            scope.spawn(move || {
                let mut client = LspClient::start(&work.join("std"));
                client.initialize().unwrap();

                while let Some(main) = all.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let program = Program::new(main, &work);

                    // The editor has no list of what `f32x8` can do.
                    let has_lanes = program.words().iter().any(|w| is_builtin_type(&w.name) && w.name.contains('x'));

                    if has_lanes || program.files.iter().any(|f| f.1.contains("Rust.") || f.1.contains("Crate.")) {
                        continue;
                    }

                    let mut editor = Editor { client, program: &program };
                    editor.open();
                    look_at(&mut editor, library, each, &mut Rng::for_program(seed, &program.name, 0), finds);
                    editor.close();
                    client = editor.client;
                }
            });
        }
    });

    let finds = finds.0.into_inner().unwrap();
    let shown: String = finds.iter().map(|(what, (count, shown))| format!("== {what}: {count}\n{shown}")).collect();
    println!("{} programs", all.len());
    assert!(finds.is_empty(), "\n{shown}");
}
