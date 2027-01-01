//! The Nozomi packages that a program uses: `[dependencies]` in `package.toml`.
//! Each is in a folder, or in a Git repository that is fetched once.

use crate::disk::{use_now, Store};
use crate::rust_crates::{cache, find_manifest, name_in};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::Instant;

mod change;
mod manifest;

pub use change::{Changes, Place, Project};
use manifest::place_of;
pub use manifest::Table;

/// What is wrong, and what helps.
pub type Problem = (String, Option<String>);

/// A line of a `package.toml`, or its start.
pub struct Line {
    pub file: String,
    pub text: String,
    pub at: Range<usize>,
}
/// A problem, and the line that it is about, if that is known yet.
struct Wrong {
    problem: Problem,
    line: Option<Line>,
}
impl From<Problem> for Wrong {
    fn from(problem: Problem) -> Wrong {
        Wrong { problem, line: None }
    }
}
impl From<Wrong> for Problem {
    fn from(wrong: Wrong) -> Problem {
        wrong.problem
    }
}

const SOURCES: &str = "`shop = { path = \"../shop\" }` or `shop = { git = \"https://…\", tag = \"v1\" }`";
/// `--locked`: nothing changes `package.lock`.
pub static LOCKED: AtomicBool = AtomicBool::new(false);
/// `--offline`: nothing uses the network.
pub static OFFLINE: AtomicBool = AtomicBool::new(false);

/// What a `use` path can start with already.
const TAKEN: [&str; 3] = ["Crate", "Nozomi", "Rust"];

pub struct Package {
    /// Where its `package.toml` is.
    pub folder: PathBuf,
    pub manifest: String,
    /// `Shop` of `use Shop.Order`, and which package that is.
    pub uses: Vec<(String, usize)>,
}

impl Package {
    /// The `Shop` of `use Shop.Order`, if it is called `shop`.
    pub fn name_in_code(&self) -> Option<String> {
        name_in(&self.manifest).map(|name| in_code(&name))
    }
}

/// The program's own package, and then every other.
#[derive(Default)]
pub struct Packages {
    pub all: Vec<Package>,
    lock: Lock,
}

impl Packages {
    /// The packages of the program that starts at this file, or what is wrong, and where.
    pub fn of(program: &Path) -> Result<Packages, (Problem, Line)> {
        let Some(manifest) = find_manifest(program) else { return Ok(Packages::default()) };
        Packages::listed_in(&manifest).map_err(|Wrong { problem, line }| {
            let start = || {
                let text = std::fs::read_to_string(&manifest).unwrap_or_default();
                let at = text.find("[dependencies]").map_or(0..0, |at| at..at + "[dependencies]".len());
                Line { file: shown(&manifest), text, at }
            };
            (problem, line.unwrap_or_else(start))
        })
    }

    fn listed_in(manifest: &Path) -> Result<Packages, Wrong> {
        let root = manifest.parent().unwrap_or(Path::new("")).to_path_buf();
        let path = root.join("package.lock");
        let read = || std::fs::read_to_string(&path).unwrap_or_default();
        let found = Packages::with(&root, None, Lock::read(&read()))?;

        if found.lock.write(&read()) != read() {
            if LOCKED.load(Relaxed) {
                return Err(would_change(&read()).into());
            }

            let write = || {
                // Cargo's part changes only while this is held.
                let folder = root.join("target/nozomi");
                std::fs::create_dir_all(&folder)?;
                let held = std::fs::File::create(folder.join("lock"))?;
                held.lock()?;
                std::fs::write(&path, found.lock.write(&read()))
            };
            write().map_err(|e| (format!("cannot write `{}`: {e}", shown(&path)), None))?;
        }

        Ok(found)
    }

    /// The packages of the program in the folder `root`, and `manifest` if its `package.toml`
    /// is about to change.
    fn with(root: &Path, manifest: Option<&str>, lock: Lock) -> Result<Packages, Wrong> {
        let mut found = Packages { all: Vec::new(), lock };
        found.add(root.to_path_buf(), manifest, &mut Vec::new())?;
        Ok(found)
    }

    /// `around` has the packages that need this one.
    fn add(&mut self, folder: PathBuf, manifest: Option<&str>, around: &mut Vec<PathBuf>) -> Result<usize, Wrong> {
        let place = folder.canonicalize().unwrap_or(folder);
        let file = place.join("package.toml");
        let manifest = manifest
            .map_or_else(|| std::fs::read_to_string(&file), |text| Ok(text.to_string()))
            .map_err(|e| (format!("cannot read {} of a package: {e}", self.said(&file)), None))?;

        if let Some(first) = around.iter().position(|p| *p == place) {
            let way: Vec<String> = around[first + 1..].iter().chain([&place]).map(|p| self.said(p)).collect();
            let help = match way.len() {
                1 => "remove its own line from its `[dependencies]`".to_string(),
                _ => format!("it needs {}: move what both need into a third package", way.join(", which needs ")),
            };
            return Err((format!("the package in {} needs itself", self.said(&place)), Some(help)).into());
        }

        if let Some(at) = self.all.iter().position(|p| p.folder == place) {
            return Ok(at);
        }

        let shown_file = self.said(&file);
        let wrong = |message: String| (format!("{shown_file}: {message}"), Some(format!("write {SOURCES}")));
        // What is fetched is in our cache, and nobody can repair it there. Then it is about the line
        // that asked for it.
        let is_fetched = self.is_fetched(&place);
        let on = |text: &str, at: Range<usize>, problem: Problem| {
            let line = (!is_fetched).then(|| Line { file: shown(&file), text: text.into(), at });
            Wrong { problem, line }
        };
        let listed = dependencies(&manifest).map_err(|(message, at)| on(&manifest, at, wrong(message)))?;
        let at = self.all.len();
        self.all.push(Package { folder: place.clone(), manifest: manifest.clone(), uses: Vec::new() });
        around.push(place.clone());

        for (i, (name, keys)) in listed.iter().enumerate() {
            // What is wrong in a package that this one needs may have a line there.
            let here = |e: Wrong| match e.line {
                Some(_) => e,
                None => on(&manifest, place_of(&manifest, Table::Packages, name), e.problem),
            };
            let source = source(name, keys).map_err(|message| here(wrong(message).into()))?;

            if let Some((other, _)) = listed[..i].iter().find(|(other, _)| in_code(other) == in_code(name)) {
                let problem: Problem = match other == name {
                    true => (format!("{shown_file} lists `{name}` twice"), Some("remove one of the two".into())),
                    false => (
                        format!("{shown_file}: `{other}` and `{name}` are both `{}` in a `use`", in_code(name)),
                        Some("give one of them another name".into()),
                    ),
                };
                return Err(here(problem.into()));
            }

            let folder = match source {
                Source::Folder(path) => {
                    let folder = place.join(&path);

                    if !folder.join("package.toml").is_file() {
                        return Err(here(self.missing(name, &path, &place).into()));
                    }

                    folder
                }
                Source::Git(url, wanted) => {
                    let fetched = self.lock.fetch(name, &url, &wanted);
                    fetched.and_then(|all| named(&all, name, &url)).map_err(|problem| here(problem.into()))?
                }
            };

            let package = self.add(folder, None, around).map_err(here)?;
            self.all[at].uses.push((in_code(name), package));
        }

        around.pop();
        Ok(at)
    }

    /// What to say if there is no package at the `path` that the one in `from` has for `name`.
    fn missing(&self, name: &str, path: &str, from: &Path) -> Problem {
        let folder = &tidy(&from.join(path));

        if self.is_fetched(from) && !self.is_fetched(folder) {
            let message = format!("{} needs `{name}` in `{path}`, outside of its repository", self.said(from));
            return (message, Some(format!("it has to list `{name}` with a `git` address")));
        }

        if folder.is_dir() {
            return (format!("there is no `package.toml` in {}, where `{name}` should be", self.said(folder)), None);
        }

        let file = self.said(&from.join("package.toml"));
        let help = format!("if it is in another folder now, change the `path` of `{name}` in {file}");
        (format!("there is no folder {}, where `{name}` should be", self.said(folder)), Some(help))
    }

    /// Is this a place in the files of a repository?
    fn is_fetched(&self, at: &Path) -> bool {
        self.lock.fetched.iter().any(|(repository, _)| at.starts_with(repository))
    }

    /// A path as its user knows it: Git's files are at an address, and not in our cache.
    fn said(&self, path: &Path) -> String {
        let inside = self.lock.fetched.iter().find_map(|(at, url)| Some((path.strip_prefix(at).ok()?, url)));

        match inside {
            Some((rest, url)) if rest.as_os_str().is_empty() => format!("`{url}`"),
            Some((rest, url)) => format!("`{}` of `{url}`", rest.display()),
            None => format!("`{}`", shown(path)),
        }
    }

    /// The `package.toml` of the other packages, for the Rust crates they need.
    pub fn others(&self) -> Vec<(PathBuf, String)> {
        self.all.iter().skip(1).map(|p| (p.folder.clone(), p.manifest.clone())).collect()
    }
}

/// What `--locked` says about a `package.lock` with this text.
pub fn would_change(lock: &str) -> Problem {
    let message = match lock {
        "" => "there is no `package.lock`, and `--locked` doesn't make one",
        _ => "`package.lock` doesn't fit `package.toml`, and `--locked` doesn't change it",
    };
    let help = "run the same without `--locked` once, and commit `package.lock`";
    (message.into(), Some(help.into()))
}
/// What `--offline` says about something that isn't on this computer.
pub fn not_here(what: &str) -> Problem {
    let help = "run the same without `--offline` once";
    (format!("{what} isn't on this computer, and `--offline` fetches nothing"), Some(help.into()))
}

/// The folder of the program's own package, and of each other one that is in a folder. What is
/// wrong with one is for `Packages::of` to say.
pub fn folders(program: &Path) -> Vec<PathBuf> {
    let root = find_manifest(program).and_then(|manifest| Some(manifest.parent()?.to_path_buf()));
    let mut found: Vec<PathBuf> = root.into_iter().collect();
    let mut at = 0;

    while let Some(folder) = found.get(at).cloned() {
        let manifest = std::fs::read_to_string(folder.join("package.toml")).unwrap_or_default();

        for (name, keys) in dependencies(&manifest).unwrap_or_default() {
            let Ok(Source::Folder(path)) = source(&name, &keys) else { continue };
            let folder = folder.join(path);

            if !found.iter().any(|f| f.canonicalize().ok() == folder.canonicalize().ok()) {
                found.push(folder);
            }
        }

        at += 1;
    }

    found
}

/// `my-shop` is `MyShop` in a `use` line.
fn in_code(name: &str) -> String {
    let word = |w: &str| {
        let mut rest = w.chars();
        rest.next().into_iter().flat_map(char::to_uppercase).chain(rest).collect::<String>()
    };
    name.split(['-', '_']).map(word).collect()
}

/// The path without `..` in the middle of it.
fn tidy(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();

    for part in path.components() {
        match part {
            Component::ParentDir if matches!(out.components().next_back(), Some(Component::Normal(_))) => _ = out.pop(),
            Component::CurDir => {}
            _ => out.push(part),
        }
    }

    out
}

/// A path as short as it can be from here.
pub fn shown(path: &Path) -> String {
    let here = std::env::current_dir().and_then(|here| here.canonicalize()).unwrap_or_default();

    for (up, folder) in here.ancestors().take(3).enumerate() {
        // The root of the disk is above everything.
        if let (Ok(rest), true) = (path.strip_prefix(folder), folder.parent().is_some()) {
            let up: PathBuf = std::iter::repeat_n("..", up).collect();
            let path = up.join(rest);
            return if path.as_os_str().is_empty() { ".".into() } else { path.display().to_string() };
        }
    }

    path.display().to_string()
}

// ------------------------------------------------------------- package.toml

type Keys = Vec<(String, String)>;

/// A name in `package.toml` can have quotes.
fn bare(name: &str) -> &str {
    name.trim().trim_matches(['"', '\''])
}

/// What a line of `package.toml` says about a name.
#[derive(Debug, PartialEq)]
pub(crate) enum Given {
    Text(String),
    /// `{ path = "../shop" }`, or the lines under `[dependencies.shop]`.
    Keys(Keys),
    Other,
}

/// What can't be read in a manifest, and where that is.
pub(crate) type Unread = (String, Range<usize>);

/// What `[dependencies]` lists: each name, and what is said about it.
fn dependencies(manifest: &str) -> Result<Vec<(String, Keys)>, Unread> {
    let with_keys = |(name, given): (String, Given)| match given {
        Given::Keys(keys) => Ok((name, keys)),
        _ => {
            let at = place_of(manifest, Table::Packages, &name);
            Err((format!("`{name}` needs a place: there is no registry of packages yet"), at))
        }
    };
    table(manifest, "dependencies")?.into_iter().map(with_keys).collect()
}

/// The lines of a table such as `[dependencies]`.
pub(crate) fn table(manifest: &str, table: &str) -> Result<Vec<(String, Given)>, Unread> {
    let mut all: Vec<(String, Given)> = Vec::new();
    // `[dependencies]` itself, or `[dependencies.shop]`.
    let (mut is_inside, mut is_one) = (false, false);

    for line in manifest.lines() {
        let line = without_comment(line).trim();

        if line.is_empty() {
            continue;
        }

        if let Some(header) = line.strip_prefix('[') {
            let header = header.trim_end_matches(']').trim();
            let one = header.strip_prefix(table).and_then(|rest| rest.strip_prefix('.')).map(bare);
            (is_inside, is_one) = (header == table, one.is_some());
            all.extend(one.map(|name| (name.to_string(), Given::Keys(Vec::new()))));
            continue;
        }

        if !is_inside && !is_one {
            continue;
        }

        // `line` is a part of `manifest`.
        let start = line.as_ptr() as usize - manifest.as_ptr() as usize;
        let here = |message: String| (message, start..start + line.len());
        let unread = || here(format!("the line `{line}` can't be read"));
        let (key, value) = line.split_once('=').ok_or_else(unread)?;
        let value = value.trim();

        if is_one {
            if let Some((_, Given::Keys(keys))) = all.last_mut() {
                keys.push((bare(key).into(), text(value).ok_or_else(unread)?));
            }

            continue;
        }

        // `shop.path = "../shop"`, and maybe `shop.tag = "v1"` in the next line. The dot in
        // `"glib-2.0"` is a part of the name.
        let dot = outside(key, '.').first().copied();
        let (name, part) = dot.map_or((bare(key), None), |at| (bare(&key[..at]), Some(bare(&key[at + 1..]))));

        if name.contains(['{', '"', '\'']) {
            return Err(unread());
        }

        if let Some(part) = part {
            let pair = (part.to_string(), text(value).ok_or_else(unread)?);

            match all.iter_mut().find(|(known, _)| known == name) {
                Some((_, Given::Keys(keys))) => keys.push(pair),
                Some(_) => return Err(unread()),
                None => all.push((name.into(), Given::Keys(vec![pair]))),
            }

            continue;
        }

        let Some(keys) = value.strip_prefix('{') else {
            all.push((name.into(), text(value).map_or(Given::Other, Given::Text)));
            continue;
        };
        let keys =
            keys.strip_suffix('}').ok_or_else(|| here(format!("the line of `{name}` has no `}}` at its end")))?;
        let pair = |part: &str| {
            let (key, value) = part.split_once('=')?;
            Some((bare(key).to_string(), text(value.trim())?))
        };
        let parts = split(keys).into_iter().filter(|part| !part.trim().is_empty());
        let keys: Option<Keys> = parts.map(pair).collect();
        let keys = keys.ok_or_else(|| here(format!("the line of `{name}` can't be read")))?;
        all.push((name.into(), Given::Keys(keys)));
    }

    Ok(all)
}

/// What `[build]` says about the programs of a package.
#[derive(Debug, Default, PartialEq)]
pub struct ForBuild {
    /// The processor that they are made for.
    pub cpu: Option<String>,
    /// `main` stays on the thread that the system starts.
    pub on_main_thread: bool,
}

impl ForBuild {
    /// For this program.
    pub fn of(program: &Path) -> Result<ForBuild, String> {
        let Some(manifest) = find_manifest(program) else { return Ok(ForBuild::default()) };
        let text =
            std::fs::read_to_string(&manifest).map_err(|e| format!("cannot read `{}`: {e}", manifest.display()))?;
        for_build(&text)
    }
}

fn for_build(manifest: &str) -> Result<ForBuild, String> {
    let (mut is_inside, mut found) = (false, ForBuild::default());

    for line in manifest.lines().map(|line| without_comment(line).trim()) {
        if line.starts_with('[') {
            is_inside = line.trim_matches(['[', ']']).trim() == "build";
            continue;
        }

        let Some((key, value)) = line.split_once('=').filter(|_| is_inside) else { continue };

        match (key.trim().trim_matches('"'), value.trim()) {
            ("target-cpu", value) => {
                let named = text(value).filter(|name| !name.is_empty());
                found.cpu = Some(named.ok_or(
                    "`target-cpu` in `[build]` needs the name of a processor, as in `target-cpu = \"native\"`",
                )?);
            }
            ("main-thread", "true") => found.on_main_thread = true,
            ("main-thread", "false") => found.on_main_thread = false,
            ("main-thread", _) => return Err("`main-thread` in `[build]` can only be `true` or `false`".into()),
            (key, _) => {
                return Err(format!(
                    "`[build]` in `package.toml` has no `{key}`: it can only say `main-thread` or `target-cpu`"
                ))
            }
        }
    }

    Ok(found)
}

/// The text between two quotes.
fn text(value: &str) -> Option<String> {
    let quote = value.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    let inside = value[1..].strip_suffix(quote)?;
    (!inside.contains([quote, '\\'])).then(|| inside.to_string())
}

/// Where a character is that isn't in a text.
fn outside(line: &str, wanted: char) -> Vec<usize> {
    let (mut quote, mut found) = (None, Vec::new());

    for (i, c) in line.char_indices() {
        match quote {
            Some(q) if q == c => quote = None,
            Some(_) => {}
            None if c == wanted => found.push(i),
            None if matches!(c, '"' | '\'') => quote = Some(c),
            None => {}
        }
    }

    found
}
pub fn without_comment(line: &str) -> &str {
    outside(line, '#').first().map_or(line, |at| &line[..*at])
}
fn split(list: &str) -> Vec<&str> {
    let mut start = 0;
    let mut parts = Vec::new();

    for at in outside(list, ',') {
        parts.push(&list[start..at]);
        start = at + 1;
    }

    parts.push(&list[start..]);
    parts
}

#[derive(Debug, PartialEq)]
enum Source {
    Folder(String),
    /// The address, and `tag v1`, `branch main`, `rev 1f3a…` or nothing.
    Git(String, String),
}

fn source(name: &str, keys: &Keys) -> Result<Source, String> {
    let is_allowed = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_';
    let is_word = name.starts_with(|c: char| c.is_ascii_lowercase()) && name.chars().all(is_allowed);

    if !is_word || TAKEN.contains(&in_code(name).as_str()) {
        return Err(format!("`{name}` can't be the name of a package"));
    }

    let known = ["path", "git", "tag", "branch", "rev"];

    if let Some((key, _)) = keys.iter().find(|(k, _)| !known.contains(&k.as_str())) {
        return Err(format!("`{key}` means nothing for `{name}`"));
    }

    let get = |key: &str| keys.iter().find(|(k, _)| k == key).map(|(_, value)| value.clone());
    let wanted: Vec<_> = ["tag", "branch", "rev"].iter().filter_map(|k| Some(format!("{k} {}", get(k)?))).collect();

    match (get("path"), get("git")) {
        (Some(path), None) if wanted.is_empty() => Ok(Source::Folder(path)),
        (None, Some(url)) if wanted.len() < 2 => {
            let rev = get("rev").filter(|r| r.len() < 7 || !r.chars().all(|c| c.is_ascii_hexdigit()));

            if let Some(rev) = rev {
                return Err(format!("`{rev}` isn't a commit: `rev` takes at least 7 digits of its hash"));
            }

            Ok(Source::Git(url, wanted.concat()))
        }
        (None, Some(_)) => Err(format!("`{name}` can have only one of `tag`, `branch` and `rev`")),
        (Some(_), None) => Err(format!("`{name}` is in a folder, and `tag`, `branch` and `rev` are for a `git`")),
        _ => Err(format!("`{name}` needs either a `path` or a `git`")),
    }
}

// ------------------------------------------------------------- In a Git repository

/// The folder of the package with this name in the files of a repository, or the one at the
/// top, which can have any.
fn named(repository: &Path, name: &str, url: &str) -> Result<PathBuf, Problem> {
    let name_of = |folder: &Path| name_in(&std::fs::read_to_string(folder.join("package.toml")).ok()?);
    let is_at_top = repository.join("package.toml").is_file();

    if is_at_top && name_of(repository).as_deref() == Some(name) {
        return Ok(repository.into());
    }

    let all = libraries(repository);
    let found: Vec<&PathBuf> = all.iter().filter(|(n, _)| n == name).map(|(_, folder)| folder).collect();

    match found.as_slice() {
        [folder] => Ok(repository.join(folder)),
        [] if is_at_top => Ok(repository.into()),
        [] => {
            let help = (!all.is_empty()).then(|| format!("it has {}", names(&all)));
            Err((format!("`{url}` has no package `{name}`"), help))
        }
        _ => {
            let folders: Vec<String> = found.iter().map(|folder| format!("`{}`", folder.display())).collect();
            let help = format!("they are in {}", folders.join(" and "));
            Err((format!("`{url}` has several packages `{name}`"), Some(help)))
        }
    }
}

/// The packages in the folders of a repository: each name, and the way to it.
fn libraries(repository: &Path) -> Vec<(String, PathBuf)> {
    let mut found = Vec::new();
    let mut folders = vec![PathBuf::new()];

    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(repository.join(&folder)).into_iter().flatten().flatten() {
            let name = entry.file_name();
            // A link could lead out of the repository, or in circles.
            let is_folder = entry.file_type().is_ok_and(|kind| kind.is_dir());

            if is_folder && name != "target" && !name.as_encoded_bytes().starts_with(b".") {
                folders.push(folder.join(name));
            }
        }

        let place = repository.join(&folder);

        // Without it, it is a program.
        if place.join("src/lib.nz").is_file() {
            let manifest = std::fs::read_to_string(place.join("package.toml")).unwrap_or_default();
            found.extend(name_in(&manifest).map(|name| (name, folder)));
        }
    }

    found.sort();
    found
}
fn names(all: &[(String, PathBuf)]) -> String {
    let mut names: Vec<String> = all.iter().map(|(name, _)| format!("`{name}`")).collect();
    names.dedup();
    names.join(", ")
}
/// `words` of `https://example.org/words.git`.
fn last_part(url: &str) -> &str {
    let last = url.trim_end_matches('/').rsplit(['/', ':', '\\']).next().unwrap_or(url);
    last.strip_suffix(".git").unwrap_or(last)
}

// ------------------------------------------------------------- package.lock

/// Which commit each Git package is at, so that every computer has the same.
/// The rest of `package.lock` is Cargo's.
#[derive(Default)]
struct Lock {
    /// The whole file.
    text: String,
    old: Vec<Locked>,
    used: Vec<Locked>,
    /// Where the files of each repository are, and its address.
    fetched: Vec<(PathBuf, String)>,
}

#[derive(Clone, PartialEq)]
struct Locked {
    git: String,
    wanted: String,
    rev: String,
}

const ENTRY: &str = "[[nozomi]]";

/// Cargo's part of a `package.lock`.
pub fn lock_of_cargo(text: &str) -> &str {
    match text.find(ENTRY) {
        // Without the blank line between the two.
        Some(at) => text[..at].strip_suffix('\n').unwrap_or(&text[..at]),
        None => text,
    }
}
/// The other part.
fn lock_of_nozomi(text: &str) -> &str {
    text.find(ENTRY).map_or("", |at| &text[at..])
}
/// The `package.lock` with another part for Cargo.
pub fn with_cargo(text: &str, cargo: &str) -> String {
    let own = lock_of_nozomi(text);
    let gap = if cargo.is_empty() || own.is_empty() { "" } else { "\n" };
    format!("{cargo}{gap}{own}")
}

impl Lock {
    fn read(file: &str) -> Lock {
        let one = |part: &str| {
            let get = |key: &str| {
                let mut pairs = part.lines().filter_map(|l| l.split_once('='));
                text(pairs.find(|(k, _)| k.trim() == key)?.1.trim())
            };
            let rev = get("rev").filter(|r| r.len() == 40 && r.chars().all(|c| c.is_ascii_hexdigit()))?;
            Some(Locked { git: get("git")?, wanted: get("wanted")?, rev })
        };
        let old = lock_of_nozomi(file).split(ENTRY).filter_map(one).collect();
        Lock { text: file.into(), old, ..Lock::default() }
    }

    fn write(&self, file: &str) -> String {
        let mut out = lock_of_cargo(file).to_string();

        for l in &self.used {
            let gap = if out.is_empty() { "" } else { "\n" };
            let Locked { git, wanted, rev } = l;
            out.push_str(&format!("{gap}{ENTRY}\ngit = \"{git}\"\nwanted = \"{wanted}\"\nrev = \"{rev}\"\n"));
        }

        out
    }

    /// The folder with the files of a commit. Every package of the repository uses the same one,
    /// so that they share what they need of each other.
    fn fetch(&mut self, name: &str, url: &str, wanted: &str) -> Result<PathBuf, Problem> {
        // Git would look for it from our cache.
        if !url.contains(':') && !Path::new(url).is_absolute() {
            let help = "write one like `https://example.org/words`, or the whole path of a folder: `/home/ann/words`";
            return Err((format!("`{url}` isn't the address of a Git repository"), Some(help.into())));
        }

        let is_it = |l: &&Locked| l.git == url && l.wanted == wanted;
        let known = self.used.iter().chain(&self.old).find(is_it).map(|l| l.rev.clone());
        let folder = cache().join("packages");
        let place = |rev: &str| {
            let mut hasher = DefaultHasher::new();
            (url, rev).hash(&mut hasher);
            folder.join(format!("{}-{:016x}", last_part(url), hasher.finish()))
        };

        if known.is_none() && LOCKED.load(Relaxed) {
            return Err(would_change(&self.text));
        }

        if OFFLINE.load(Relaxed) && !known.as_ref().is_some_and(|rev| place(rev).is_dir()) {
            return Err(not_here(&format!("the package `{name}` from `{url}`")));
        }

        let (rev, place) = match known {
            Some(rev) if place(&rev).is_dir() => (rev.clone(), place(&rev)),
            known => {
                let mut tried = TRIED.lock().unwrap_or_else(|e| e.into_inner());
                let is_it = |t: &&Tried| t.url == url && t.wanted == wanted && t.at.elapsed().as_secs() < 30;

                if let Some(last) = tried.iter().find(is_it) {
                    return Err((last.problem.clone(), None));
                }

                let mut failed = |e: String| {
                    let problem = format!("cannot fetch the package `{name}` from `{url}`:\n{e}");
                    let at = Instant::now();
                    tried.push(Tried { url: url.into(), wanted: wanted.into(), at, problem: problem.clone() });
                    problem
                };
                let part = folder.join(format!("{name}-{}", std::process::id()));
                std::fs::create_dir_all(&part).map_err(|e| (failed(e.to_string()), None))?;
                let found = clone(&part, url, &known.map_or(wanted.to_string(), |rev| format!("rev {rev}")));
                let done = found.and_then(|rev| {
                    let place = place(&rev);

                    match std::fs::rename(&part, &place) {
                        Err(e) if !place.is_dir() => Err(e.to_string()),
                        _ => Ok((rev, place)),
                    }
                });
                let _ = std::fs::remove_dir_all(&part);
                let done = done.map_err(|e| (failed(e), None))?;
                Store::shared().tidy();
                done
            }
        };

        let locked = Locked { git: url.into(), wanted: wanted.into(), rev };

        if !self.used.contains(&locked) {
            self.used.push(locked);
        }

        use_now(&place);
        self.fetched.push((place.canonicalize().unwrap_or_else(|_| place.clone()), url.into()));
        Ok(place)
    }
}

/// A package that couldn't be fetched. An editor asks again at every key.
struct Tried {
    url: String,
    wanted: String,
    at: Instant,
    problem: String,
}
/// Held while one is fetched, so that no other thread does the same.
static TRIED: Mutex<Vec<Tried>> = Mutex::new(Vec::new());

/// Puts the files of a repository in an empty folder, and says at which commit.
fn clone(folder: &Path, url: &str, wanted: &str) -> Result<String, String> {
    let git = |args: &[&str]| {
        let mut git = crate::git::git();
        // An editor can't answer a question about a password.
        git.env("GIT_TERMINAL_PROMPT", "0");

        for name in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE"] {
            git.env_remove(name);
        }

        git.args(["-c", "core.autocrlf=false", "-c", "protocol.ext.allow=never", "-C"]).arg(folder).args(args);
        let out = git.output().map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => "`git` isn't installed, and it is what fetches a package".to_string(),
            _ => format!("cannot run `git`: {e}"),
        })?;

        match out.status.success() {
            true => Ok(String::from_utf8_lossy(&out.stdout).trim().to_string()),
            false => Err(String::from_utf8_lossy(&out.stderr).trim().to_string()),
        }
    };
    git(&["init", "--quiet"])?;
    let (kind, name) = wanted.split_once(' ').unwrap_or(("", ""));

    let one = match kind {
        "tag" => format!("refs/tags/{name}"),
        "branch" => format!("refs/heads/{name}"),
        "rev" => name.to_string(),
        _ => "HEAD".to_string(),
    };

    let mut commit = "FETCH_HEAD";

    if let Err(e) = git(&["fetch", "--quiet", "--depth", "1", "--", url, &one]) {
        if kind != "rev" {
            return Err(e);
        }

        // Not every server gives a single commit, or one by a part of its hash.
        git(&["fetch", "--quiet", "--", url, "+refs/heads/*:refs/heads/*", "+refs/tags/*:refs/tags/*"])?;
        commit = name;
    }

    let rev = git(&["rev-parse", "--verify", "--quiet", &format!("{commit}^{{commit}}")])
        .map_err(|_| format!("it has no commit `{name}`"))?;
    git(&["checkout", "--quiet", "--detach", &rev])?;
    std::fs::remove_dir_all(folder.join(".git")).map_err(|e| e.to_string())?;
    Ok(rev)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_manifest_names_a_processor() {
        let of = |build: &str| {
            for_build(&format!("[package]\nname = \"x\"\n\n{build}\n\n[rust]\nregex = \"1\"\n")).map(|found| found.cpu)
        };
        assert_eq!(of(""), Ok(None));
        assert_eq!(of("[build]"), Ok(None));
        assert_eq!(of("[build] # fast\ntarget-cpu = \"x86-64\" # for all"), Ok(Some("x86-64".into())));
        assert_eq!(of("[other]\ntarget-cpu = \"native\""), Ok(None));

        for wrong in ["target-cpu = 3", "target-cpu = \"\"", "target_cpu = \"native\""] {
            assert!(of(&format!("[build]\n{wrong}")).is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_manifest_lists_packages() {
        let manifest = "[package]\nname = \"app\"\n\n[dependencies]\nshop = { path = \"../a # b, c\" } # near\n\
                        my-json = { git = \"https://x.org/j\", tag = 'v1' }\n\n[dependencies.last]\n\
                        git = \"https://x.org/l\"\n\n[rust]\nregex = \"1\"\n";
        let found = dependencies(manifest).unwrap();
        let sources: Vec<_> = found.iter().map(|(name, keys)| (in_code(name), source(name, keys).unwrap())).collect();
        assert_eq!(
            sources,
            [
                ("Shop".into(), Source::Folder("../a # b, c".into())),
                ("MyJson".into(), Source::Git("https://x.org/j".into(), "tag v1".into())),
                ("Last".into(), Source::Git("https://x.org/l".into(), "".into())),
            ]
        );
        assert!(dependencies("[dependencies]\nshop = \"1\"\n").unwrap_err().0.contains("registry"));

        for wrong in ["{ }", "{ path = \"a\", git = \"b\" }", "{ git = \"b\", rev = \"main\" }", "{ url = \"b\" }"] {
            let found = dependencies(&format!("[dependencies]\nshop = {wrong}\n")).unwrap();
            assert!(source("shop", &found[0].1).is_err(), "{wrong}");
        }

        assert!(source("rust", &vec![("path".into(), "a".into())]).is_err());
    }

    #[test]
    fn a_lock_keeps_both_parts() {
        let rev = "0123456789012345678901234567890123456789";
        let cargo = "version = 4\n\n[[package]]\nname = \"regex\"\n";
        let mut lock = Lock::default();
        lock.used.push(Locked { git: "https://x.org/j".into(), wanted: "tag v1".into(), rev: rev.into() });
        let file = lock.write(cargo);
        assert_eq!(lock_of_cargo(&file), cargo);
        assert_eq!(with_cargo(&file, "version = 5\n"), file.replace(cargo, "version = 5\n"));
        assert!(Lock::read(&file).old == lock.used);
        assert_eq!(lock.write(&file), file);
        assert_eq!(Lock::default().write(&file), cargo);
    }
}
