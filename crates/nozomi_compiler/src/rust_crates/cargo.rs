//! `package.toml`, and the runs of Cargo that build a program's Rust crates
//! and describe them.

use super::aliases::add_aliases;
use super::directly::Built;
use super::docs::Docs;
use super::ends::add_ends;
use super::import::STD;
use super::in_folders;
use super::one_processor;
use super::private_types::add_private_types;
use super::progress::{output_of, Line, WAITING};
use super::rustdoc::Rustdoc;
use super::shared::{remove_unused, take, Shared, MADE};
use super::{Libraries, Problem, TOKIO};
use crate::json::{parse, Json};
use crate::packages::{lock_of_cargo, not_here, shown, with_cargo, without_comment, would_change, LOCKED, OFFLINE};
use crate::release;
use crate::toolchain::{find, missing_linker, Needs, Rust};
use nozomi_syntax::table::{HashMap, HashSet, New};
use std::collections::{hash_map::Entry, BTreeMap, BTreeSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::Read;
use std::panic::resume_unwind;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStderr, Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::{SystemTime, UNIX_EPOCH};

/// The files of the crates of a program that are in folders: those that Cargo read, or all of them if
/// only Cargo knows that. Another build can depend on them.
pub fn files_in_folders(program: &Path, others: &[(PathBuf, String)]) -> BTreeSet<PathBuf> {
    let Some(manifest) = find_manifest(program) else { return BTreeSet::new() };
    let root = manifest.parent().unwrap_or(Path::new(""));
    let text = std::fs::read_to_string(&manifest).unwrap_or_default();
    let crates = all_crates(&text, root, others).unwrap_or_default();
    let folders: Vec<PathBuf> = crates.into_iter().filter_map(|c| Some(c.folder?.1)).collect();

    if folders.is_empty() {
        return BTreeSet::new();
    }

    let dir = root.join("target/nozomi");
    let seen = dir.join(&CratesFor::Run.files()[0]).with_extension("files");
    in_folders::files(&seen, &dir, folders)
}

/// What a program needs its crates for, which decides how Cargo compiles them.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum CratesFor {
    /// To check it, or to run it here.
    #[default]
    Run,
    /// A build that isn't for speed: a debug build, or a library for C. It may go to another computer.
    Elsewhere,
    /// A release build, for this processor or `target`. `joined`: `rustc` optimizes them
    /// together with the program.
    Release { cpu: Option<String>, joined: bool, target: Option<String> },
}

impl CratesFor {
    /// The system that the program is for, when it isn't this one.
    pub fn target(&self) -> Option<&str> {
        match self {
            CratesFor::Release { target: Some(target), .. } => Some(target),
            _ => None,
        }
    }

    /// They take turns in one folder, so each has its own files: what was built, and what Cargo said.
    fn files(&self) -> [String; 2] {
        let tag = self.target().map(|t| format!("-{t}")).unwrap_or_default();
        let kind = match self {
            CratesFor::Run | CratesFor::Elsewhere => "built",
            CratesFor::Release { joined: false, .. } => "release",
            CratesFor::Release { joined: true, .. } => "joined",
        };
        let json = match self {
            CratesFor::Run | CratesFor::Elsewhere => "build",
            CratesFor::Release { joined: false, .. } => "release",
            CratesFor::Release { joined: true, .. } => "joined",
        };
        [format!("{kind}{tag}.txt"), format!("{json}{tag}.json")]
    }
}

/// A crate with C code, which `--target` can't build: its build script compiles C or links a
/// native library, and this computer has no C compiler for the other system.
fn check_no_c(metadata: &str, built: &str, target: Option<&str>) -> Result<(), String> {
    let Some(target) = target else { return Ok(()) };
    let data = match parse(metadata) {
        Some(data) => data,
        None => return Ok(()),
    };
    let packages = data.get("packages").map(Json::items).unwrap_or_default();
    let name_of = |p: &Json| p.get("name").and_then(Json::str).unwrap_or_default().to_string();
    let by_id = |id: &str| packages.iter().find(|p| p.get("id").and_then(Json::str) == Some(id)).map(name_of);
    let has_c = |p: &Json| {
        if p.get("links").and_then(Json::str).is_some() {
            return true;
        }
        let deps = p.get("dependencies").map(Json::items).unwrap_or_default();
        let uses_cc = |d: &Json| {
            let build = d.get("kind").and_then(Json::str) == Some("build");
            build && d.get("name").and_then(Json::str) == Some("cc")
        };
        deps.iter().any(uses_cc)
    };
    let linked = built.lines().filter_map(parse).find_map(|message| {
        let reason = message.get("reason").and_then(Json::str);
        let libs = message.get("linked_libs").map(Json::items).unwrap_or_default();
        (reason == Some("build-script-executed") && !libs.is_empty())
            .then(|| message.get("package_id").and_then(Json::str).and_then(by_id).unwrap_or_default())
    });
    let name = packages.iter().find(|p| has_c(p)).map(name_of).or(linked);
    let Some(name) = name else { return Ok(()) };
    Err(format!(
        "`{name}` has C code, and `--target {target}` builds for another system: \
         a crate with C code needs a C compiler for that system"
    ))
}

/// Where Cargo builds the crates of a project.
enum Place {
    /// In the folder of the project.
    Own,
    /// With those of all other projects.
    Shared(Shared),
    /// Where the user wants everything that Cargo builds. `None`: Cargo knows it itself.
    Theirs(Option<PathBuf>),
}

impl Place {
    /// `has_own`: some crates are in folders. Then Cargo is asked after each change in them, and
    /// would wait for the builds of all other projects.
    fn of(has_own: bool) -> Place {
        let var = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty());
        let user = cargo_home().map(|home| ["config.toml", "config"].map(|name| home.join(name)));
        let mut texts = user.into_iter().flatten().filter_map(|file| std::fs::read_to_string(file).ok());

        if var("CARGO_BUILD_BUILD_DIR").is_some() || texts.any(|text| text.contains("build-dir")) {
            return Place::Theirs(None);
        }

        if let Some(folder) = var("CARGO_TARGET_DIR") {
            return Place::Theirs(std::path::absolute(folder).ok());
        }

        let shared = if has_own { None } else { Shared::new(&cache()) };
        shared.map_or(Place::Own, Place::Shared)
    }
}

pub(super) fn cargo_home() -> Option<PathBuf> {
    let home = std::env::var_os("CARGO_HOME").filter(|home| !home.is_empty()).map(PathBuf::from);
    home.or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".cargo")))
}

/// Cargo says it of a crate that was not up to date.
const BUILT_NOW: &str = "\"fresh\":false";

/// Cargo's name for the way that crates are compiled which are joined with a program.
const JOINED: &str = "joined";

/// A program's crates, built.
pub struct Package {
    /// Held while this is in use, so programs of one package can be built at
    /// the same time.
    lock: Option<std::fs::File>,
    /// `target/nozomi`, next to `package.toml`.
    dir: PathBuf,
    /// Some of its crates are in folders.
    local: bool,
    /// This computer, if Cargo's settings ask for another target.
    host: Option<String>,
    /// The system that the crates are built for, when it isn't this one.
    target: Option<String>,
    /// Only known once Cargo or the docs of others are needed.
    place: OnceLock<Place>,
    pub libraries: Libraries,
    /// What Cargo said when it built them.
    built: PathBuf,
    /// All that decides what is in the crates.
    stamp: String,
    /// The Cargo package of each crate, by the name it has in code.
    ids: Vec<(String, String)>,
    /// The name each package gives itself.
    own_names: HashMap<String, String>,
    versions: HashMap<String, String>,
    /// The packages of edition 2024 or a newer one.
    newer: HashSet<String>,
    /// The packages that each package uses.
    uses: HashMap<String, Vec<String>>,
    /// Where Cargo put the library of each package.
    files: HashMap<String, PathBuf>,
    /// The same for a package of macros, which `rustc` loads.
    macro_files: HashMap<String, PathBuf>,
    /// The crates of macros that each package uses.
    macros: HashMap<String, Vec<String>>,
    /// The `lib.rs` of each package that `cargo doc` can read.
    sources: HashMap<String, PathBuf>,
    /// The crates that `docs` didn't know.
    wanted: Mutex<Vec<String>>,
    /// What `read_wanted` found out about each crate.
    made: HashMap<String, Result<String, String>>,
    /// The crates that `rustdoc` read before anything asked for them.
    guessed: HashSet<String>,
    /// Started before anything asks for it.
    std: StdDocs,
}

/// Only one program at a time works in this folder.
fn locked(folder: &Path) -> std::io::Result<std::fs::File> {
    let file = std::fs::File::create(folder.join("lock"))?;

    if file.try_lock().is_err() {
        let _line = Line::new(WAITING);
        file.lock()?;
    }

    Ok(file)
}

/// What a manifest has in its `[package]`.
fn in_package(manifest: &str, key: &str) -> Option<Json> {
    let lines = manifest.lines().map(str::trim);
    let table = lines.skip_while(|l| *l != "[package]").skip(1).take_while(|l| !l.starts_with('['));
    let value = table.filter_map(|l| l.split_once('=')).find(|(k, _)| k.trim() == key)?.1.trim();
    // A text and a list of texts are the same in JSON, which has no comments.
    parse(value).or_else(|| value.match_indices('#').find_map(|(i, _)| parse(value[..i].trim())))
}

/// The variables that Cargo sets for the package.
fn about(manifest: &str) -> Vec<(String, String)> {
    let value = |key: &str| in_package(manifest, key);
    let text = |key: &str| value(key)?.str().map(String::from);
    let authors: Vec<_> =
        value("authors").iter().flat_map(Json::items).filter_map(Json::str).map(String::from).collect();
    [
        ("NAME", text("name").unwrap_or_default()),
        ("VERSION", text("version").unwrap_or("0.0.0".into())),
        ("DESCRIPTION", text("description").unwrap_or_default()),
        ("AUTHORS", authors.join(":")),
    ]
    .map(|(key, value)| (format!("CARGO_PKG_{key}"), value))
    .into()
}

/// The `package.toml` that lists a program's crates: the nearest one above it.
pub fn find_manifest(program: &Path) -> Option<PathBuf> {
    let program = std::path::absolute(program).ok()?;
    program.ancestors().skip(1).map(|dir| dir.join("package.toml")).find(|p| p.is_file())
}

impl Package {
    /// Is this program in a package whose crates were never built for this?
    pub fn is_new(program: &Path, crates_for: &CratesFor) -> bool {
        let is_built =
            |manifest: PathBuf| manifest.with_file_name("target/nozomi").join(&crates_for.files()[0]).exists();
        find_manifest(program).is_some_and(|manifest| !is_built(manifest))
    }

    /// Does a `[rust]` of the program or of the packages it uses list something?
    pub fn lists_crates(program: &Path, others: &[(PathBuf, String)]) -> bool {
        find_manifest(program).is_some_and(|manifest| {
            let text = std::fs::read_to_string(&manifest).unwrap_or_default();
            let root = manifest.parent().unwrap_or(Path::new(""));
            !all_crates(&text, root, others).is_ok_and(|crates| crates.is_empty())
        })
    }

    /// Build the crates that `manifest` lists, and those of the packages that the
    /// program uses: their folders, and what is in their `package.toml`.
    pub fn build(manifest: PathBuf, others: &[(PathBuf, String)], crates_for: &CratesFor) -> Result<Package, Problem> {
        let failed = |e: String| {
            (format!("Cargo can't build the Rust crates:\n{e}"), Some("see `[rust]` in `package.toml`".to_string()))
        };
        let text = std::fs::read_to_string(&manifest)
            .map_err(|e| failed(format!("cannot read `{}`: {e}", manifest.display())))?;
        let root = manifest.parent().unwrap_or(Path::new(""));
        let crates = all_crates(&text, root, others).map_err(failed)?;

        if let Some(problem) = crates.iter().find_map(Listed::problem) {
            return Err(problem);
        }

        let lock = std::fs::read_to_string(root.join("package.lock")).unwrap_or_default();

        if LOCKED.load(Relaxed) && lock_of_cargo(&lock).is_empty() {
            return Err(would_change(&lock));
        }

        Package::build_listed(&text, root, &crates, crates_for).map_err(|e| match e {
            e if LOCKED.load(Relaxed) && e.contains("--locked was passed") => would_change(&lock),
            e if OFFLINE.load(Relaxed) && e.contains("--offline") => {
                let (message, help) = not_here("a Rust crate");
                (format!("{message}:\n{e}"), help)
            }
            e => failed(e),
        })
    }

    /// Before anything is known of its crates.
    fn new(lock: std::fs::File, dir: PathBuf, about: Vec<(String, String)>) -> Package {
        Package {
            lock: Some(lock),
            dir,
            local: false,
            host: None,
            target: None,
            place: OnceLock::new(),
            libraries: Libraries { package: about, ..Libraries::default() },
            built: PathBuf::new(),
            stamp: String::new(),
            ids: vec![],
            own_names: HashMap::new(),
            versions: HashMap::new(),
            newer: HashSet::new(),
            uses: HashMap::new(),
            files: HashMap::new(),
            macro_files: HashMap::new(),
            macros: HashMap::new(),
            sources: HashMap::new(),
            wanted: Mutex::default(),
            made: HashMap::new(),
            guessed: HashSet::new(),
            std: StdDocs::default(),
        }
    }

    fn build_listed(text: &str, root: &Path, crates: &[Listed], crates_for: &CratesFor) -> Result<Package, String> {
        let target = crates_for.target();
        let rust = crate::toolchain::find_for(Needs::Crates, target)?;
        let (version, host) = (&rust.version, rust.host()?);
        let dir = root.join("target/nozomi");
        let local = crates.iter().any(|c| c.folder.is_some());
        std::fs::create_dir_all(&dir).map_err(|e| format!("cannot make `{}`: {e}", dir.display()))?;
        let lock = locked(&dir).map_err(|e| format!("cannot lock `{}`: {e}", dir.display()))?;
        let mut package = Package::new(lock, dir, about(text));
        package.local = local;
        // Cargo's lock file is kept as `package.lock`, next to `package.toml`.
        let lock = root.join("package.lock");
        let patches = patches(crates)?;
        let cargo = |locked: &str| {
            format!(
                "{HEAD}\
                 [profile.release]\npanic = \"abort\"\n\n\
                 [profile.{JOINED}]\ninherits = \"release\"\nlto = \"thin\"\n\n[workspace]\n\n{}{patches}",
                with_tokio(crates, locked)
            )
        };
        let whole = std::fs::read_to_string(&lock).unwrap_or_default();
        let locked = lock_of_cargo(&whole);
        // What Cargo says about the crates has whole paths in it.
        let stamp = |locked: &str| {
            let cargo = cargo(locked);
            // Another version of Nozomi can have made it otherwise.
            let tokio = if cargo.contains(TOKIO) { TOKIO_PACKAGE.map(|f| f.1).concat() } else { String::new() };
            format!("{version}\n{host}\n{target:?}\n{}\n{cargo}\n{tokio}{locked}", package.dir.display())
        };
        let mut how = match crates_for {
            CratesFor::Elsewhere => How::plain(),
            // As for a release build if it can, so that both have the same crates.
            CratesFor::Run => How::plain().on(&rust, release::cpu_here(&release::arch(&rust)?))?,
            CratesFor::Release { cpu, joined, target } => {
                let how = if *joined { How::with_profile(JOINED) } else { How::plain() };
                let arch = match target {
                    Some(t) => release::arch_of(t).to_string(),
                    None => release::arch(&rust)?,
                };
                how.for_target(&rust, release::cpu(&arch, cpu.as_deref()), target.as_deref())?
            }
        };
        package.host = target.map(String::from).or_else(|| has_target(&package.dir).then(|| host.clone()));

        if !how.args.iter().any(|arg| arg == "--target") {
            how.args.extend(package.for_host());
        }

        let files = crates_for.files();
        let (stamp_file, built_file) = (&files[0], &files[1]);
        let built = package.dir.join(built_file);
        let metadata = package.dir.join("metadata.json");
        let is = |name: &str, text: &str| std::fs::read_to_string(package.dir.join(name)).is_ok_and(|s| s == text);
        let in_folders = package.dir.join(stamp_file).with_extension("files");
        let fresh = (!local || in_folders::are_same(&in_folders))
            && is(stamp_file, &(stamp(locked) + &how.stamp()))
            && is("Cargo.toml", &cargo(locked))
            && is("Cargo.lock", locked);
        package.stamp = stamp(locked);

        if fresh {
            warn_of(&unpatched(locked));
        } else {
            let start = SystemTime::now();
            let line = Line::new("building the Rust crates");
            // Almost every crate needs it, and Cargo has parts where it uses only one processor.
            package.std.start(&rust, target);
            let write = |name: &str, text: &str| {
                std::fs::write(package.dir.join(name), text)
                    .map_err(|e| format!("cannot write to `{}`: {e}", package.dir.display()))
            };

            if !is("Cargo.toml", &cargo(locked)) {
                write("Cargo.toml", &cargo(locked))?;
            }

            write_tokio(&package.dir)?;

            if !package.dir.join("lib.rs").exists() {
                write("lib.rs", "")?;
            }

            if !locked.is_empty() {
                write("Cargo.lock", &locked)?;
            }

            // Cargo downloads what it lists. The lock file has the crates for all systems.
            let about = How::new(&["metadata", "--format-version", "1", "--filter-platform", &host]);
            let mut said = package.cargo(&about, &line)?;
            let lock_now = || std::fs::read_to_string(package.dir.join("Cargo.lock")).unwrap_or_default();

            // `package.lock` names those that don't fit, once that was tried.
            if unpatched(&lock_now()) != unpatched(locked) && package.use_patches()? {
                said = package.cargo(&about, &line)?;
            }

            if !is("Cargo.toml", &cargo(&lock_now())) {
                write("Cargo.toml", &cargo(&lock_now()))?;
                said = package.cargo(&about, &line)?;
            }

            // What it says is not true any more if this is stopped from here on. It stays there: for
            // others who look now, this project is not a new one.
            if package.dir.join(stamp_file).exists() {
                write(stamp_file, "")?;
            }

            write("metadata.json", &said)?;
            let built_text = package.build_crates(&how, &line)?;
            check_no_c(&said, &built_text, target)?;
            write(built_file, &built_text)?;
            let kept_builds: Vec<PathBuf> = crate::disk::files_in(&package.dir)
                .into_iter()
                .filter(|f| {
                    f.extension().is_some_and(|e| e == "json") && f.file_name().is_some_and(|n| n != "metadata.json")
                })
                .collect();
            remove_unused(&package.dir.join("crates"), &kept_builds);
            let locked = lock_now();
            let whole = std::fs::read_to_string(&lock).unwrap_or_default();

            if lock_of_cargo(&whole) != locked {
                let both = with_cargo(&whole, &locked);
                std::fs::write(&lock, both).map_err(|e| format!("cannot write `{}`: {e}", lock.display()))?;
            }

            if local {
                let seen = in_folders::seen(&said, &built_text, &package.dir, start);
                seen.map_or_else(|| std::fs::remove_file(&in_folders), |seen| std::fs::write(&in_folders, seen)).ok();
            }

            write(stamp_file, &(stamp(&locked) + &how.stamp()))?;
            package.stamp = stamp(&locked);
            drop(line);
            warn_of(&unpatched(&locked));
        }

        let read = |path: &Path| std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()));
        package.read_metadata(&read(&metadata)?).ok_or("cannot read what `cargo metadata` says")?;
        package.read_build(&read(&built)?);
        package.built = built;
        Ok(package)
    }

    /// Cargo keeps a crate that the lock file has from before its patch, and only warns. This takes
    /// the patch where it fits, and changes no other crate. Did it?
    fn use_patches(&self) -> Result<bool, String> {
        let lock = self.dir.join("Cargo.lock");
        let before = std::fs::read_to_string(&lock).unwrap_or_default();

        for other in unpatched(&before) {
            let mut cargo = cargo_in(&self.dir)?;
            cargo.arg("update").args(other.update());

            match output(cargo.output()) {
                // Other crates need another version of it.
                Err(why) if why.contains("failed to select a version") => {}
                done => _ = done?,
            }
        }

        Ok(std::fs::read_to_string(&lock).unwrap_or_default() != before)
    }

    fn place(&self) -> &Place {
        self.place.get_or_init(|| Place::of(self.local))
    }

    /// What Cargo says about its build. All that this project needs is in its own folder then.
    fn build_crates(&self, how: &How, line: &Line) -> Result<String, String> {
        let own = std::path::absolute(&self.dir).map_err(|e| e.to_string())?;
        let take = |said: &str| take(said, &own, &own.join("crates"));

        match self.place() {
            Place::Own => self.cargo(how, line),
            Place::Shared(shared) => {
                let alone = shared.alone().map_err(|e| format!("cannot lock `{}`: {e}", shared.build().display()))?;
                let said = self.cargo(how, line)?;
                let taken = take(&said)?;
                shared.use_now(&said);

                if said.contains(BUILT_NOW) {
                    shared.tidy(&alone);
                }

                Ok(taken)
            }
            Place::Theirs(_) => {
                let mut said = self.cargo(how, line)?;

                // A Cargo of the user can build a crate again before it is copied: then the next
                // answer isn't the same.
                for _ in 0..3 {
                    let taken = take(&said)?;
                    said = self.cargo(how, line)?;

                    if !said.contains(BUILT_NOW) {
                        return Ok(taken);
                    }
                }

                Err("another Cargo builds the same crates again and again".into())
            }
        }
    }

    fn cargo(&self, how: &How, line: &Line) -> Result<String, String> {
        let mut cargo = match self.place() {
            Place::Own => self.cargo_into("target")?,
            Place::Shared(shared) => self.cargo_with("target", Some(&shared.build()))?,
            Place::Theirs(theirs) => self.cargo_with("target", theirs.as_deref())?,
        };
        cargo.args(&how.args);

        if let Some(flags) = &how.flags {
            cargo.env("RUSTFLAGS", flags);
        }

        output(output_of(&mut cargo, line)).map_err(|e| missing_linker(self.target.as_deref()).unwrap_or(e))
    }

    /// The Cargo that writes to this folder of ours only. It also reads the settings in
    /// a `.cargo` above it, and those of a team's workspace are for the team's own builds.
    fn cargo_into(&self, target: &str) -> Result<Command, String> {
        self.cargo_with(target, Some(Path::new(target)))
    }
    /// `build`: where the crates go. `None` is where Cargo's settings say.
    fn cargo_with(&self, target: &str, build: Option<&Path>) -> Result<Command, String> {
        let mut cargo = cargo_in(&self.dir)?;
        // Not as variables: a build script that starts another Cargo would get them too.
        cargo.args(["--config", &format!("build.target-dir='{target}'")]);

        if let Some(build) = build {
            let build = Json::Str(build.display().to_string()).to_json_string();
            cargo.args(["--config", &format!("build.build-dir={build}")]);
        }

        // `read_build` knows the crates of the program by this.
        cargo.args(["--config", "profile.release.opt-level=3"]);
        Ok(cargo)
    }

    /// The names the program's crates have in code, and their packages.
    fn read_metadata(&mut self, text: &str) -> Option<()> {
        let data = parse(text)?;
        let resolve = data.get("resolve")?;
        let nodes = resolve.get("nodes")?.items();
        let root = resolve.get("root")?.str()?;
        let node = nodes.iter().find(|n| n.get("id").and_then(Json::str) == Some(root))?;

        for dep in node.get("deps")?.items() {
            self.ids.push((dep.get("name")?.str()?.to_string(), dep.get("pkg")?.str()?.to_string()));
        }

        // The crates those use, for the docs of a trait that comes from one.
        let mut with_macros = Vec::new();

        for p in data.get("packages")?.items() {
            let is = |t: &Json, kind: &str| {
                t.get("kind").is_some_and(|k| k.items().iter().any(|k| k.str().is_some_and(|k| k.contains(kind))))
            };
            let library = p.get("targets")?.items().iter().find(|t| is(t, "lib") || is(t, "proc-macro"));
            let Some(name) = library.and_then(|t| t.get("name")).and_then(Json::str) else { continue };
            let name = name.replace('-', "_");

            if library.is_some_and(|t| is(t, "proc-macro")) {
                with_macros.push(p.get("id")?.str()?.to_string());
            }

            let id = p.get("id")?.str()?.to_string();

            if let Some(t) = library.filter(|t| t.get("doc").is_none_or(Json::is_true)) {
                self.sources.insert(id.clone(), PathBuf::from(t.get("src_path")?.str()?));
            }

            self.own_names.insert(id.clone(), name.clone());
            self.versions.insert(id.clone(), p.get("version")?.str()?.to_string());

            if p.get("edition").and_then(Json::str).is_some_and(|edition| edition >= "2024") {
                self.newer.insert(id.clone());
            }

            if !self.ids.iter().any(|(n, _)| *n == name) {
                self.ids.push((name, id));
            } else if !self.ids.iter().any(|(_, i)| *i == id) {
                // The second version of a crate: `hashbrown_0_15_5`.
                let version = p.get("version")?.str()?.replace(|c: char| !c.is_ascii_alphanumeric(), "_");
                self.ids.push((format!("{name}_{version}"), id));
            }
        }

        for n in nodes {
            let id = n.get("id")?.str()?.to_string();
            let used = n.get("deps")?.items().iter().filter_map(|d| d.get("pkg")?.str());
            self.uses.insert(id.clone(), used.clone().map(String::from).collect());
            let used = used.filter(|id| with_macros.iter().any(|m| m == id));
            let used = used.filter_map(|id| self.own_names.get(id).cloned()).collect();
            self.macros.insert(id, used);
        }

        self.find_tokio(nodes, root);
        self.libraries.crates = node
            .get("deps")?
            .items()
            .iter()
            .filter_map(|d| Some((d.get("name")?.str()?.to_string(), PathBuf::new())))
            .collect();
        Some(())
    }

    /// `root` is the package of the program.
    fn find_tokio(&mut self, nodes: &[Json], root: &str) {
        let is = |id: &str, name: &str| self.own_names.get(id).is_some_and(|own| own == name);
        let features = nodes
            .iter()
            .filter(|n| n.get("id").and_then(Json::str).is_some_and(|id| is(id, "tokio")))
            .filter_map(|n| n.get("features"))
            .flat_map(|all| all.items());
        let has_net = features.filter_map(Json::str).any(|name| name == "net");
        let is_listed = self.ids.iter().any(|(name, id)| name == "tokio" && self.uses[root].contains(id));
        let mut others = self.uses.iter().filter(|(id, _)| *id != root && !is(id, TOKIO));

        self.libraries.tokio_has_net = has_net && is_listed;
        self.libraries.others_use_tokio = others.any(|(_, uses)| uses.iter().any(|id| is(id, "tokio")));
    }

    /// Where Cargo put each crate.
    fn read_build(&mut self, text: &str) {
        let mut macros = HashSet::new();
        // Cargo has them in the order in which the crates were finished, another one each time. The
        // names of what we keep depend on what is read here.
        let mut lines: Vec<&str> = text.lines().collect();
        lines.sort_unstable();

        for line in lines {
            let Some(message) = parse(line) else { continue };
            let list = |key: &str| -> Vec<String> {
                let items = message.get(key).map(|x| x.items()).unwrap_or_default();
                items.iter().filter_map(|x| x.str().map(String::from)).collect()
            };

            match message.get("reason").and_then(Json::str) {
                Some("compiler-artifact") => {
                    // Build scripts and macros run while compiling, and have
                    // builds of their own crates.
                    let level = message.get("profile").and_then(|p| p.get("opt_level")).and_then(Json::str);
                    let id = message.get("package_id").and_then(Json::str).unwrap_or_default();
                    let kinds = message.get("target").and_then(|t| t.get("kind")).map(Json::items).unwrap_or_default();

                    let is_macros = kinds.iter().any(|k| k.str() == Some("proc-macro"));

                    if is_macros {
                        macros.insert(id.to_string());
                    }

                    for file in list("filenames").into_iter().map(PathBuf::from) {
                        let folder = file.parent().unwrap_or(Path::new("")).to_path_buf();

                        if !self.libraries.folders.contains(&folder) {
                            self.libraries.folders.push(folder);
                        }

                        let is = |kind: &str| file.extension().is_some_and(|e| e == kind);
                        let is_library = level == Some("3") && is("rlib");

                        if is_library {
                            self.files.insert(id.to_string(), file.clone());
                        }

                        // `rustc` loads a crate of macros, such as `pest_derive`, itself.
                        let is_loaded = is_macros && is(std::env::consts::DLL_EXTENSION);

                        if is_loaded {
                            self.macro_files.insert(id.to_string(), file.clone());
                        }

                        if is_library || is_loaded {
                            for (name, path) in &mut self.libraries.crates {
                                if self.ids.iter().any(|(n, i)| n == name && i == id) {
                                    *path = file.clone();
                                }
                            }
                        }
                    }
                }
                Some("build-script-executed") => {
                    // Each crate knows by itself which libraries it needs, and holds its C code. With
                    // a `-l`, `rustc` could find the ones that Cargo built for a crate of macros,
                    // which aren't optimized.
                    self.libraries.native.extend(list("linked_paths").into_iter().map(|p| format!("-L{p}")));
                }
                _ => {}
            }
        }

        // A crate for another platform isn't built.
        self.libraries.crates.retain(|(_, path)| path.as_os_str() != "");
        // Cargo can't document a crate that only build scripts use, or only another platform.
        let files = &self.files;
        self.sources.retain(|id, _| files.contains_key(id) || macros.contains(id));
    }

    /// The crates `package.toml` lists, by their names in code.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.libraries.crates.iter().map(|c| c.0.as_str()).filter(|name| *name != TOKIO)
    }

    /// The names that the crates have in code, with the one that each gives itself and its version.
    pub fn versions(&self) -> HashMap<String, (String, String)> {
        let of = |id| Some((self.own_names.get(id)?.clone(), self.versions.get(id)?.clone()));
        self.ids.iter().filter_map(|(name, id)| Some((name.clone(), of(id)?))).collect()
    }
    /// The crates of macros that a crate uses: `clap_derive` for `clap`.
    pub fn macros_of(&self, name: &str) -> Vec<String> {
        let id = self.ids.iter().find(|(n, _)| n == name).map(|(_, id)| id);
        id.and_then(|id| self.macros.get(id)).cloned().unwrap_or_default()
    }

    /// The `windows` of `#![cfg(windows)]`, which leaves nothing of a crate on another system.
    pub fn only_for(&self, name: &str) -> Option<String> {
        let source = std::fs::read_to_string(self.sources.get(self.id(name)?)?).ok()?;
        let mut asked = source.lines().filter_map(|line| line.trim().strip_prefix("#![cfg(")?.strip_suffix(")]"));
        asked.next().map(String::from)
    }

    /// Is this one of the crates, or one that those use?
    pub fn knows(&self, name: &str) -> bool {
        self.ids.iter().any(|(n, _)| n == name)
    }

    /// Is it written in Rust's edition 2024 or a newer one?
    pub fn is_newer(&self, name: &str) -> bool {
        self.id(name).is_some_and(|id| self.newer.contains(id))
    }

    /// Where Cargo put this crate, or one that those use.
    pub fn file(&self, name: &str) -> Option<&PathBuf> {
        let (_, id) = self.ids.iter().find(|(n, _)| n == name)?;
        self.files.get(id)
    }

    /// The name here of the crate that calls itself `name`, where `from` uses it: two crates
    /// can use two versions of it.
    pub fn seen_from(&self, from: &str, name: &str) -> Option<&str> {
        let mut near = vec![&self.ids.iter().find(|(n, _)| n == from)?.1];
        let mut next = 0;

        while let Some(id) = near.get(next).copied() {
            next += 1;

            if self.own_names.get(id).is_some_and(|n| n == name) {
                let names = || self.ids.iter().filter(|(_, i)| i == id).map(|(n, _)| n.as_str());
                return names().find(|n| *n == name).or_else(|| names().next());
            }

            for used in self.uses.get(id).into_iter().flatten() {
                if !near.contains(&used) {
                    near.push(used);
                }
            }
        }

        None
    }

    /// What `rustdoc` says about a crate, as JSON. If that isn't known yet, the crate is noted for
    /// `read_wanted`.
    pub fn docs(&self, name: &str) -> Result<String, String> {
        if let Some(made) = self.made.get(name) {
            return made.clone();
        }

        let id = self.id(name).ok_or_else(|| format!("there is no crate `{name}`"))?;
        // Of one in a folder that is only macros, or that another crate shows as its own,
        // there is no such file: then `rustdoc` has to look.
        let can_be_kept = !id.starts_with("path+") || self.written(name).is_some();

        if let Some(text) = super::kept::read(&self.kept(name), &self.docs_stamp(name, id)).filter(|_| can_be_kept) {
            return Ok(text);
        }

        if let Some((file, made)) = self.shared_docs(name, id) {
            if let Some(text) = super::kept::read(&file, &made) {
                self.keep_docs(name, id, &text);
                return Ok(text);
            }
        }

        if self.guessed.contains(name) {
            return self.read_docs(name, &self.dir.join("target/doc"));
        }

        self.wanted.lock().unwrap().push(name.to_string());
        Err(format!("`{name}` isn't read yet"))
    }

    /// What is in `core`, `alloc` or `std`.
    pub fn std_docs(&self, name: &str) -> Result<String, String> {
        self.std.read_for(name, self.host.as_deref())
    }

    /// Others can work in its folder now.
    pub fn unlock(&mut self) {
        self.lock = None;
    }

    /// Was `docs` asked for a crate that it didn't know?
    pub fn wants(&self) -> bool {
        !self.wanted.lock().unwrap().is_empty()
    }

    /// Reads the crates that `docs` was asked for and didn't know, many with one Cargo. Were
    /// there any? Then what asked has to ask again, and may want to know more.
    pub fn read_wanted(mut self) -> Option<Package> {
        let mut left = std::mem::take(self.wanted.get_mut().unwrap());

        if left.is_empty() {
            return None;
        }

        if self.lock.is_none() {
            self.lock = locked(&self.dir).ok();
        }

        while !left.is_empty() {
            // Two versions of a crate would write the same file.
            let mut own_names = HashSet::new();
            let (group, later): (Vec<String>, Vec<String>) =
                left.into_iter().partition(|name| own_names.insert(self.own_name(name).to_string()));
            left = later;
            // Cargo can't do these together with others.
            let (mut together, mut alone): (Vec<String>, Vec<String>) =
                group.into_iter().partition(|name| self.id(name).is_some_and(|id| self.sources.contains_key(id)));
            let asked = together.len();
            let mut next = 0;

            // What they show as their own is asked for next.
            while let Some(name) = together.get(next) {
                let shown = self.shown_by(name);
                together.extend(shown.into_iter().filter(|name| own_names.insert(self.own_name(name).to_string())));
                next += 1;
            }

            let _line = Line::new(&format!("reading {}", [&together[..], &alone].concat().join(", ")));
            let folder = self.document(&together);
            let guessed = together.split_off(asked);

            match folder {
                Ok(folder) => {
                    let texts = side_by_side(&together, |name| self.read_docs(name, &folder));
                    self.made.extend(together.into_iter().zip(texts));

                    let mut before = std::mem::take(&mut self.guessed);
                    before.retain(|name| !own_names.contains(self.own_name(name)));
                    before.extend(guessed);
                    self.guessed = before;
                }
                // One of them has a mistake, which only counts for that one.
                Err(_) => alone.extend(together),
            }

            for name in alone {
                let text = self.document_alone(&name).and_then(|folder| self.read_docs(&name, &folder));
                self.made.insert(name, text);
            }
        }

        Some(self)
    }

    /// The crates that this one shows as its own: `pub use ratatui_core::{buffer, layout};`.
    fn shown_by(&self, name: &str) -> Vec<String> {
        let id = self.id(name).unwrap_or(name);
        let source = self.sources.get(id).and_then(|file| std::fs::read_to_string(file).ok()).unwrap_or_default();
        let used = self.uses.get(id).into_iter().flatten().filter(|id| self.sources.contains_key(*id));
        let named: HashSet<&str> = source
            .lines()
            .filter_map(|line| line.trim_start().strip_prefix("pub use "))
            .filter_map(|path| path.split(|c: char| !c.is_alphanumeric() && c != '_').next())
            .collect();
        let shown = used.filter(|id| self.own_names.get(*id).is_some_and(|own| named.contains(own.as_str())));
        shown.filter_map(|id| self.ids.iter().find(|(_, i)| i == id)).map(|(name, _)| name.clone()).collect()
    }

    /// `rustdoc` for these crates, as many at the same time as Cargo likes. It uses the macros and
    /// build scripts that are already built.
    fn document(&self, names: &[String]) -> Result<PathBuf, String> {
        let folder = self.dir.join("target/doc");
        let left = self.document_directly(names, &folder, &[]);
        self.document_with_cargo(&left)
    }

    /// A `[build] target` of a team or of the user is for their own programs. Only `--target` counts
    /// more, whether that is one or a list.
    fn for_host(&self) -> Vec<String> {
        self.host.iter().flat_map(|host| ["--target".into(), host.clone()]).collect()
    }
    /// Where `cargo doc` writes with this folder.
    fn doc_folder(&self, target: &str) -> PathBuf {
        self.dir.join(target).join(self.host.as_deref().unwrap_or_default()).join("doc")
    }

    fn document_with_cargo(&self, names: &[String]) -> Result<PathBuf, String> {
        let folder = self.dir.join("target/doc");

        if names.is_empty() {
            return Ok(folder);
        }

        let mut cargo = self.cargo_into("target")?;

        // Cargo reads the flags of only one place, and the user may have some there. A `--config`
        // after `doc` would replace those before it.
        match std::env::var("RUSTDOCFLAGS").ok().filter(|flags| !flags.trim().is_empty()) {
            Some(flags) => cargo.env("RUSTDOCFLAGS", format!("{flags} {}", AS_JSON.join(" "))),
            None => cargo.arg("--config").arg(format!("build.rustdocflags = {AS_JSON:?}")),
        };
        cargo.args(["doc", "--release", "--quiet", "--no-deps", "--lib"]).args(self.for_host());

        for id in names.iter().filter_map(|name| self.id(name)) {
            cargo.args(["-p", id]);
        }

        output(cargo.env("RUSTDOC", self.rustdoc()?).output())?;
        let made = self.doc_folder("target");

        // Beside those that were made without Cargo.
        if made != folder {
            let _ = std::fs::create_dir_all(&folder);
            let files = names.iter().map(|name| format!("{}.json", self.own_name(name)));
            files.for_each(|file| _ = std::fs::rename(made.join(&file), folder.join(&file)));
        }

        // Flags for one `target` in the user's settings count more than ours.
        let is_there = names.iter().all(|name| folder.join(format!("{}.json", self.own_name(name))).exists());
        is_there.then_some(folder).ok_or_else(|| "there is no JSON".to_string())
    }

    /// The same without Cargo, which would check all that these crates use once more. It gives
    /// back the names that Cargo has to do.
    fn document_directly(&self, names: &[String], out: &Path, flags: &[&str]) -> Vec<String> {
        let read = |file: &Path| std::fs::read_to_string(file).unwrap_or_default();
        let built = || Built::read(&read(&self.dir.join("metadata.json")), &read(&self.built));
        let (Some(built), false) = (built(), has_settings(&self.dir)) else { return names.to_vec() };
        let command = |name: &str| {
            let rust = rust().ok()?;
            let mut rustdoc = rust.rustdoc();
            rustdoc.env("RUSTC_BOOTSTRAP", "1").env("RUSTUP_TOOLCHAIN", rust.sysroot().ok()?);
            let mut rustdoc = built.rustdoc(rustdoc, self.id(name)?, out)?;
            rustdoc.args(self.for_host()).args(AS_JSON).args(flags);
            Some(rustdoc)
        };
        let is_done = |name: &String| command(name).is_some_and(|mut rustdoc| output(rustdoc.output()).is_ok());
        let done = side_by_side(names, is_done);
        names.iter().zip(done).filter(|(_, is_done)| !is_done).map(|(name, _)| name.clone()).collect()
    }

    /// A `rustdoc` that may use unstable options, which JSON needs. As a variable for all of
    /// Cargo, build scripts would see it, and choose other code.
    fn rustdoc(&self) -> Result<PathBuf, String> {
        const SCRIPT: &str = "#!/bin/sh\nRUSTC_BOOTSTRAP=1 exec rustdoc \"$@\"\n";
        let file = std::path::absolute(self.dir.join("rustdoc")).map_err(|e| e.to_string())?;

        if std::fs::read_to_string(&file).is_ok_and(|s| s == SCRIPT) {
            return Ok(file);
        }

        let failed = |e: std::io::Error| format!("cannot write `{}`: {e}", file.display());
        std::fs::write(&file, SCRIPT).map_err(failed)?;
        #[cfg(unix)]
        std::fs::set_permissions(&file, std::os::unix::fs::PermissionsExt::from_mode(0o755)).map_err(failed)?;
        Ok(file)
    }

    /// The same for one crate that has a mistake or that `cargo doc` leaves out, away from the
    /// crates of the program.
    fn document_alone(&self, name: &str) -> Result<PathBuf, String> {
        self.document_into("target/docs", name, &[])
    }
    fn document_into(&self, target: &str, name: &str, flags: &[&str]) -> Result<PathBuf, String> {
        let out = self
            .cargo_into(target)?
            .args(["rustdoc", "--quiet", "--lib", "-p", self.id(name).unwrap_or(name)])
            .args(self.for_host())
            .arg("--")
            .args(AS_JSON)
            .args(flags)
            .env("RUSTC_BOOTSTRAP", "1")
            .output();
        output(out)?;
        Ok(self.doc_folder(target))
    }

    /// The same with everything that is private. That is much, and we need little of it once.
    fn private_docs(&self, name: &str) -> Option<Docs> {
        let flags = ["--document-private-items"];
        // Another crate may be read at the same time.
        let target = format!("target/private/{name}");
        let folder = self.dir.join(&target).join("doc");
        let folder = match &self.document_directly(&[name.to_string()], &folder, &flags)[..] {
            [] => Ok(folder),
            _ => self.document_into(&target, name, &flags),
        };
        let text = std::fs::read_to_string(folder.ok()?.join(format!("{}.json", self.own_name(name))));
        let _ = std::fs::remove_dir_all(self.dir.join(target));
        // The last one takes this too.
        let _ = std::fs::remove_dir(self.dir.join("target/private"));
        Docs::read(name, Rustdoc::read(name, &text.ok()?)?.write(), &|_| None)
    }

    /// What `rustdoc` wrote about a crate, without what nobody reads.
    fn read_docs(&self, name: &str, folder: &Path) -> Result<String, String> {
        let file = folder.join(format!("{}.json", self.own_name(name)));
        let text = std::fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
        let mut docs = Rustdoc::read(name, &text).ok_or_else(super::docs::unknown_format)?;
        add_private_types(&mut docs, &|| self.private_docs(name));
        let folder = self.dir.join("docs");
        let _ = std::fs::create_dir_all(&folder);
        let id = self.id(name).unwrap_or(name);

        if let Some(file) = self.files.get(id) {
            let rustc = || self.rustc_with(name, file);
            let work = Work(folder.join(format!("ask-{name}")));
            let _ = std::fs::create_dir_all(&work.0);
            add_aliases(&mut docs, &rustc, &work.0);
            add_ends(&mut docs, &rustc, &work.0);
        }

        let text = docs.write();
        self.keep_docs(name, id, &text);

        if let Some((file, made)) = self.shared_docs(name, id) {
            let _ = file.parent().map(std::fs::create_dir_all);
            let _ = super::kept::write(&file, &text, &made);
        }

        Ok(text)
    }

    fn keep_docs(&self, name: &str, id: &str, text: &str) {
        let kept = self.kept(name);
        let _ = std::fs::create_dir_all(self.dir.join("docs"));
        let _ = super::kept::write(&kept, text, &self.docs_stamp(name, id));
        // Of an older version of Nozomi.
        ["json", "txt"].iter().for_each(|end| _ = std::fs::remove_file(kept.with_extension(end)));
    }

    /// Where other projects find what `rustdoc` says about this crate, and what that is made from:
    /// Cargo's own hash of everything that decides what is in the crate.
    fn shared_docs(&self, name: &str, id: &str) -> Option<(PathBuf, String)> {
        let Place::Shared(shared) = self.place() else { return None };
        // One in a folder can change, and Cargo sees that by the time of its files.
        let is_fixed = ["registry+", "git+", "sparse+"].iter().any(|source| id.starts_with(source));

        if !is_fixed || has_settings(&self.dir) {
            return None;
        }

        let library = self.files.get(id).or_else(|| self.macro_files.get(id))?;
        let made = std::fs::read_to_string(library.with_extension(MADE)).ok()?;
        Some((shared.docs(name, &made)?, format!("{id}\n{made}")))
    }

    fn id(&self, name: &str) -> Option<&str> {
        self.ids.iter().find(|(n, _)| n == name).map(|(_, id)| id.as_str())
    }
    /// The name that the crate gives itself.
    fn own_name<'n>(&'n self, name: &'n str) -> &'n str {
        self.id(name).and_then(|id| self.own_names.get(id)).map_or(name, |n| n.as_str())
    }
    /// The docs that stay.
    fn kept(&self, name: &str) -> PathBuf {
        self.dir.join("docs").join(format!("{name}.docs"))
    }
    /// What they are made from.
    fn docs_stamp(&self, name: &str, id: &str) -> String {
        let written = if id.starts_with("path+") { self.written(name).unwrap_or_default() } else { String::new() };
        let version = rust().map(|r| r.version).unwrap_or_default();
        format!("{version}\n{id}\n{}{written}", self.stamp)
    }

    /// The `rustc` of the crates, for a file that uses this one.
    fn rustc_with(&self, name: &str, file: &Path) -> Command {
        let mut rustc = rust().map(|r| r.rustc()).unwrap_or_else(|_| Command::new("rustc"));
        rustc.args(self.for_host());
        rustc.arg(format!("--extern={name}={}", file.display()));
        rustc.args(self.libraries.folders.iter().map(|f| format!("-Ldependency={}", f.display())));
        rustc
    }

    /// When Cargo wrote a crate of the program, which it does again when anything in it
    /// changed.
    fn written(&self, name: &str) -> Option<String> {
        let (_, file) = self.libraries.crates.iter().find(|(n, _)| n == name)?;
        let time = file.metadata().ok()?.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
        Some(format!("\n{} {}", file.display(), time.as_nanos()))
    }
}

/// The same for each of these, some at the same time, and the results in the same order.
pub(super) fn side_by_side<T: Sync, R: Send>(all: &[T], work: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let some = || {
        let mut done = Vec::new();

        while let Some((number, one)) = Some(next.fetch_add(1, Relaxed)).and_then(|n| Some((n, all.get(n)?))) {
            done.push((number, work(one)));
        }

        done
    };
    let count = std::thread::available_parallelism().map_or(4, |n| n.get()).min(all.len());
    let mut done: Vec<_> = std::thread::scope(|threads| {
        let start = || std::thread::Builder::new().stack_size(STACK).spawn_scoped(threads, some);
        let started: Vec<_> = (1..count).filter_map(|_| start().ok()).collect();
        let own = some();
        own.into_iter().chain(started.into_iter().flat_map(|t| t.join().unwrap_or_else(|e| resume_unwind(e)))).collect()
    });
    done.sort_by_key(|(number, _)| *number);
    done.into_iter().map(|(_, result)| result).collect()
}

/// Cargo for one of our folders. It has the settings in a `.cargo` above that.
fn cargo_in(folder: &Path) -> Result<Command, String> {
    let mut cargo = rust()?.same_cargo()?;
    cargo.current_dir(folder).env_remove("CARGO_TARGET_DIR");
    cargo.args(LOCKED.load(Relaxed).then_some("--locked")).args(OFFLINE.load(Relaxed).then_some("--offline"));
    Ok(cargo)
}

/// Does the user have flags or variables for `rustdoc` in the settings of Cargo?
fn has_settings(folder: &Path) -> bool {
    if std::env::vars_os().any(|(name, _)| name.to_string_lossy().ends_with("RUSTDOCFLAGS")) {
        return true;
    }

    settings(folder).any(|text| ["rustdocflags", "env", "include"].iter().any(|word| text.contains(word)))
}

/// Do they ask Cargo to build for another computer?
fn has_target(folder: &Path) -> bool {
    let in_text = |text: String| {
        let mut table = String::new();
        text.lines().map(|line| without_comment(line).trim()).any(|line| {
            let Some((key, value)) = line.split_once('=') else {
                if let Some(header) = line.strip_prefix('[') {
                    table = header.trim_end_matches(']').trim().to_string();
                }

                return false;
            };

            match (table.as_str(), key.trim()) {
                ("build", "target") | ("", "build.target" | "include") => true,
                ("", "build") => value.contains("target"),
                _ => false,
            }
        })
    };
    std::env::var_os("CARGO_BUILD_TARGET").is_some_and(|target| !target.is_empty()) || settings(folder).any(in_text)
}

/// All that somebody tells Cargo and `rustc` in variables, as a hash: a password may be in one.
pub(super) fn variables() -> String {
    let is_for_them =
        |name: &str| ["CARGO", "RUSTC", "RUSTFLAGS", "RUSTUP"].iter().any(|start| name.starts_with(start));
    let mut all: Vec<_> = std::env::vars_os().filter(|(name, _)| is_for_them(&name.to_string_lossy())).collect();
    all.sort();
    let mut hasher = DefaultHasher::new();
    all.hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

/// All settings that Cargo reads in this folder: of the folders above it, and of the user.
fn settings(folder: &Path) -> impl Iterator<Item = String> {
    let folder = std::path::absolute(folder).unwrap_or(folder.to_path_buf());
    let folders: Vec<PathBuf> = folder.ancestors().map(|f| f.join(".cargo")).chain(cargo_home()).collect();
    let files = folders.into_iter().flat_map(|f| [f.join("config.toml"), f.join("config")]);
    files.filter_map(|file| std::fs::read_to_string(file).ok())
}

/// For `rustdoc`. A public type that a crate says nothing about is still used: `state::Prepare`.
const AS_JSON: [&str; 4] =
    ["-Zunstable-options", "--output-format=json", "--cap-lints=allow", "--document-hidden-items"];

/// The start of the `Cargo.toml` that we make.
const HEAD: &str =
    "[package]\nname = \"nozomi-crates\"\nversion = \"0.0.0\"\nedition = \"2024\"\n\n[lib]\npath = \"lib.rs\"\n\n";

/// Which newer versions Cargo looks for.
pub enum Newer<'a> {
    None,
    All,
    Of(&'a str),
}

/// What Cargo's part of `package.lock` is for a `package.toml` with this text. It downloads
/// the crates too, and works in `folder`, away from what a build has.
pub fn new_lock(
    folder: &Path,
    (text, root): (&str, &Path),
    others: &[(PathBuf, String)],
    old: &str,
    newer: Newer,
) -> Result<String, Problem> {
    let failed = |e: String| (format!("Cargo can't lock the Rust crates:\n{e}"), None);
    let crates = all_crates(text, root, others).map_err(failed)?;

    if crates.is_empty() {
        return Ok(String::new());
    }

    if let Some(problem) = crates.iter().find_map(Listed::problem) {
        return Err(problem);
    }

    let host = rust().and_then(|rust| rust.host()).map_err(failed)?;
    let line = Line::new("looking for the versions of the Rust crates");
    let run = |args: &[&str]| output(output_of(cargo_in(folder)?.args(args), &line));
    let work = || {
        write_tokio(folder)?;
        write_package(folder, &with_tokio(&crates, old))?;
        let lock = folder.join("Cargo.lock");
        // One from the last time would decide too.
        let _ = std::fs::remove_file(&lock);

        if !old.is_empty() {
            std::fs::write(&lock, old).map_err(|e| format!("cannot write `{}`: {e}", lock.display()))?;

            match newer {
                Newer::None => {}
                Newer::All => _ = run(&["update"])?,
                Newer::Of(name) => _ = run(&["update", name])?,
            }
        }

        run(&["fetch", "--target", &host])?;
        let read = || std::fs::read_to_string(&lock).map_err(|e| format!("cannot read `{}`: {e}", lock.display()));
        let now = read()?;

        if with_tokio(&crates, &now) == with_tokio(&crates, old) {
            return Ok(now);
        }

        write_package(folder, &with_tokio(&crates, &now))?;
        run(&["fetch", "--target", &host])?;
        read()
    };
    work().map_err(failed)
}

/// The line for a crate, as in `regex = "1.12"`: `cargo add` knows the newest version that
/// works with this Rust. `wanted` can say which: `regex@1.10`. `features` are `derive,env`, or
/// nothing.
pub fn line_for(folder: &Path, wanted: &str, features: &str) -> Result<String, Problem> {
    let work = || {
        write_package(folder, "")?;
        let line = Line::new(&format!("looking for the Rust crate {wanted}"));
        let features = Some(["--features", features]).filter(|f| !f[1].is_empty());
        output(output_of(cargo_in(folder)?.args(["add", wanted]).args(features.into_iter().flatten()), &line))?;
        let file = folder.join("Cargo.toml");
        let text = std::fs::read_to_string(&file).map_err(|e| format!("cannot read `{}`: {e}", file.display()))?;
        let line = text.lines().skip_while(|l| *l != "[dependencies]").nth(1);
        line.map(String::from).ok_or_else(|| "it added no line".to_string())
    };
    work().map_err(|e| {
        let help = if e.contains("could not be found in registry") {
            Some("https://crates.io lists the Rust crates".into())
        } else if e.contains(" is yanked") {
            Some("it needs a version of another crate that was taken back. https://crates.io lists other crates".into())
        } else {
            None
        };
        (format!("Cargo can't add the crate `{wanted}`:\n{}", in_short(&e)), help)
    })
}

/// What Cargo says, without each version that it didn't take and the way to each crate.
fn in_short(said: &str) -> String {
    let is_detail = |line: &&str| {
        let line = line.trim_start();
        line.starts_with("... which satisfies") || line.starts_with("location searched") || line.ends_with(" is yanked")
    };
    said.lines().filter(|l| !is_detail(l)).collect::<Vec<_>>().join("\n")
}

fn write_package(folder: &Path, table: &str) -> Result<(), String> {
    let write = |name: &str, text: &str| {
        let file = folder.join(name);
        std::fs::write(&file, text).map_err(|e| format!("cannot write `{}`: {e}", file.display()))
    };
    write("Cargo.toml", &format!("{HEAD}[workspace]\n\n{table}"))?;
    write("lib.rs", "")
}

/// How Cargo is called.
struct How {
    args: Vec<String>,
    /// `RUSTFLAGS`, when there are more than the user's.
    flags: Option<String>,
}

impl How {
    fn new(args: &[&str]) -> How {
        How { args: args.iter().map(|a| a.to_string()).collect(), flags: None }
    }

    fn with_profile(name: &str) -> How {
        How::new(&["build", "--profile", name, "--message-format=json-render-diagnostics"])
    }

    fn plain() -> How {
        How::with_profile("release")
    }

    fn on(self, rust: &Rust, cpu: Option<&str>) -> Result<How, String> {
        self.for_target(rust, cpu, None)
    }

    /// With a target, Cargo gives the flags to the crates only. Build scripts and
    /// macros run on this computer, which may be older than that processor.
    fn for_target(mut self, rust: &Rust, cpu: Option<&str>, target: Option<&str>) -> Result<How, String> {
        let host = rust.host()?;
        let system = target.unwrap_or(&host);

        if target.is_some() || cpu.is_some() {
            self.args.extend(["--target".into(), system.into()]);

            if target.is_some_and(|t| t.ends_with("-musl")) {
                // `rust-lld` comes with Rust, and a static program for Linux needs no C linker.
                self.linker();
            }
        }

        if let Some(cpu) = cpu {
            let flag = format!("-Ctarget-cpu={cpu}");
            // Cargo reads the flags of only one place, and the user may have some there.
            match std::env::var("RUSTFLAGS").ok().filter(|flags| !flags.trim().is_empty()) {
                Some(flags) => self.flags = Some(format!("{flags} {flag}")),
                // Before `build`: after it, Cargo would forget all that we say before it, such as our folders.
                None => _ = self.args.splice(0..0, ["--config".into(), format!("build.rustflags = ['{flag}']")]),
            }
        }

        Ok(self)
    }

    /// Tells Cargo and `rustc` to use `rust-lld` for a program for Linux that is static.
    fn linker(&mut self) {
        // A config for the target asks the linker, and doesn't touch the one of this computer.
        self.args.extend(["--config".into(), "target.'cfg(target_env = \"musl\")'.linker = 'rust-lld'".into()]);
    }

    fn stamp(&self) -> String {
        // Those of the user count too: `RUSTFLAGS`, `CARGO_BUILD_RUSTFLAGS` and more.
        let vars = std::env::vars_os().filter(|(name, _)| name.to_string_lossy().ends_with("RUSTFLAGS"));
        let mut flags: Vec<String> = vars.map(|var| format!(" {var:?}")).collect();
        flags.sort();
        let flags = flags.concat();
        format!("\n{:?} {:?}{flags}", self.args, self.flags)
    }
}

/// What is in `core`, `alloc` and `std`. The toolchain has their source, and reading it takes
/// `rustdoc` a few seconds, so all programs share the answer. The first one waits, and Cargo can
/// build its crates at the same time.
#[derive(Default)]
pub struct StdDocs(Mutex<HashMap<&'static str, Reading>>);

impl StdDocs {
    /// Do all programs have the answer already? Without Rust there is nothing to wait for.
    pub fn are_kept() -> bool {
        StdDocs::are_kept_for(None)
    }

    /// The same, for another system that the program is built for.
    pub fn are_kept_for(target: Option<&str>) -> bool {
        rust().map_or(true, |rust| STD.iter().all(|name| kept_std_docs(&rust, name, target).exists()))
    }

    /// Reads those that no program has yet, side by side.
    fn start(&self, rust: &Rust, target: Option<&str>) {
        for name in STD.iter().copied().filter(|name| !kept_std_docs(rust, name, target).exists()) {
            _ = self.start_one(rust, name, target);
        }
    }

    fn start_one(&self, rust: &Rust, name: &'static str, target: Option<&str>) -> Result<(), String> {
        if let Entry::Vacant(free) = self.0.lock().unwrap().entry(name) {
            free.insert(Reading::start(rust, name, target)?);
        }

        Ok(())
    }

    /// What is in one of them, as text for `Docs::read`.
    pub fn read(&self, name: &str) -> Result<String, String> {
        self.read_for(name, None)
    }

    /// The same, for another system that the program is built for.
    pub fn read_for(&self, name: &str, target: Option<&str>) -> Result<String, String> {
        let rust = rust()?;
        let name = STD.iter().copied().find(|std| *std == name).ok_or("that isn't a part of Rust's library")?;
        let kept = kept_std_docs(&rust, name, target);
        let read =
            || Source::all_for(name, target).iter().find_map(|of| super::kept::read(&kept, &of.stamp(&rust, target)));

        if let Some(text) = read() {
            crate::disk::use_now(kept.parent().unwrap());
            return Ok(text);
        }

        // Serialize in-process builds so parallel callers don't run `rustdoc` on
        // the same library at once.
        static BUILDING: Mutex<()> = Mutex::new(());
        let is_started = self.0.lock().unwrap().contains_key(name);
        let _guard = (!is_started).then(|| BUILDING.lock().unwrap_or_else(|e| e.into_inner()));

        if !is_started {
            if let Some(text) = read() {
                return Ok(text);
            }

            // The file may be there, and damaged.
            self.start_one(&rust, name, target)?;
            self.start(&rust, target);
        }

        let reading = self.0.lock().unwrap().remove(name).ok_or("nothing reads it")?;
        let source = reading.source;
        let text = reading.wait();

        // Our folder may not fit a newer Rust.
        if text.is_err() && source == Source::OneProcessor {
            return Reading::start_with(&rust, name, Source::Toolchain, target)?.wait();
        }

        text
    }
}

fn kept_std_docs(rust: &Rust, name: &str, target: Option<&str>) -> PathBuf {
    let version: String = rust.version.chars().map(|c| if c.is_alphanumeric() || c == '.' { c } else { '-' }).collect();
    let target = target.map(|t| format!("-{t}")).unwrap_or_default();
    cache().join(version).join(format!("{name}{target}-{}.docs", super::kept::VERSION))
}

/// What `rustdoc` reads.
#[derive(Clone, Copy, PartialEq)]
enum Source {
    /// A `core` with the functions of this processor only.
    OneProcessor,
    /// The library as it is in the toolchain.
    Toolchain,
}

impl Source {
    /// Those to try for this part of the library, the fastest one first.
    fn all_for(name: &str, target: Option<&str>) -> &'static [Source] {
        if name == "core" && target.is_none() {
            &[Source::OneProcessor, Source::Toolchain]
        } else {
            &[Source::Toolchain]
        }
    }
    /// What the docs that are kept say about what they are made from.
    fn stamp(self, rust: &Rust, target: Option<&str>) -> String {
        let tag = target.map(|t| format!("\n{t}")).unwrap_or_default();
        match self {
            Source::OneProcessor => format!("{}\none processor", rust.version),
            Source::Toolchain => format!("{}{tag}", rust.version),
        }
    }
}

/// A `rustdoc` at work on `core`, `alloc` or `std`, and a thread that reads what it says. Without
/// anyone who waits for it, it stops.
struct Reading {
    source: Source,
    rustdoc: Arc<Mutex<Child>>,
    thread: Option<JoinHandle<Result<String, String>>>,
}

impl Reading {
    fn start(rust: &Rust, name: &'static str, target: Option<&str>) -> Result<Reading, String> {
        Reading::start_with(rust, name, Source::all_for(name, target)[0], target)
    }

    fn start_with(
        rust: &Rust,
        name: &'static str,
        mut source: Source,
        target: Option<&str>,
    ) -> Result<Reading, String> {
        let sysroot = PathBuf::from(rust.sysroot()?);
        let library = sysroot.join("lib/rustlib/src/rust/library");
        let mut file = library.join(name).join("src/lib.rs");

        if !file.is_file() {
            return Err("Rust's own library isn't here: add its source with `rustup component add rust-src`".into());
        }

        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let number = NEXT.fetch_add(1, Relaxed);
        let kept = kept_std_docs(rust, name, target);
        let folder = kept.parent().unwrap();
        std::fs::create_dir_all(folder).map_err(|e| format!("cannot make `{}`: {e}", folder.display()))?;
        let work = Work(folder.join(format!("{name}-{}-{number}", std::process::id())));

        if source == Source::OneProcessor {
            match one_processor::core_in(&work.0.join("library"), &library) {
                Some(own) => file = own,
                None => source = Source::Toolchain,
            }
        }

        let mut rustdoc = rustdoc_for(rust, name, &work.0, target)?;
        rustdoc.arg(&file).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());

        let mut rustdoc = rustdoc.spawn().map_err(|e| format!("cannot run `rustdoc`: {e}"))?;
        let says = rustdoc.stderr.take();
        let rustdoc = Arc::new(Mutex::new(rustdoc));
        let (rust, child, target) = (rust.clone(), rustdoc.clone(), target.map(String::from));
        let read = move || Reading::finish(&rust, name, source, &child, says, &work.0, target.as_deref());
        // The types there are deep.
        let thread = std::thread::Builder::new().stack_size(STACK).spawn(read);
        let mut reading = Reading { source, rustdoc, thread: None };
        reading.thread = Some(thread.map_err(|e| format!("cannot start a thread: {e}"))?);
        Ok(reading)
    }

    /// Waits for `rustdoc`, and keeps what it says for the next program.
    fn finish(
        rust: &Rust,
        name: &str,
        source: Source,
        rustdoc: &Mutex<Child>,
        says: Option<ChildStderr>,
        work: &Path,
        target: Option<&str>,
    ) -> Result<String, String> {
        let mut stderr = Vec::new();
        // It ends when `rustdoc` does.
        _ = says.map(|mut e| e.read_to_end(&mut stderr));
        let status = rustdoc.lock().unwrap().wait();
        output(status.map(|status| Output { status, stdout: vec![], stderr }))?;

        let kept = kept_std_docs(rust, name, target);
        let file = work.join(format!("{name}.json"));
        let text = std::fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
        let mut docs = Rustdoc::read(name, &text).ok_or_else(super::docs::unknown_format)?;
        let target_args: Vec<String> = target.map(|t| vec!["--target".to_string(), t.to_string()]).unwrap_or_default();
        add_ends(
            &mut docs,
            &|| {
                let mut rustc = rust.rustc();
                rustc.args(&target_args);
                rustc
            },
            work,
        );
        let text = docs.write();
        // Another program may be doing the same: the last one wins.
        let done = super::kept::write(&kept, &text, &source.stamp(rust, target));
        done.map_err(|e| format!("cannot write `{}`: {e}", kept.display()))?;
        remove_older(kept.parent().unwrap(), name);
        crate::disk::Store::shared().tidy();
        Ok(text)
    }

    fn wait(mut self) -> Result<String, String> {
        let _line = Line::new("reading Rust's own library, the first time on this computer");
        let thread = self.thread.take().ok_or("nothing reads it")?;
        thread.join().unwrap_or_else(|why| resume_unwind(why))
    }
}

impl Drop for Reading {
    fn drop(&mut self) {
        let Some(thread) = self.thread.take() else { return };
        _ = self.rustdoc.lock().unwrap().kill();
        _ = thread.join();
    }
}

/// A `rustdoc` for this part of the library, which writes to `out`. The file isn't there yet.
fn rustdoc_for(rust: &Rust, name: &str, out: &Path, target: Option<&str>) -> Result<Command, String> {
    let host = rust.host()?;
    let system = target.unwrap_or(&host);
    let libraries = Path::new(rust.sysroot()?).join("lib/rustlib").join(system).join("lib");
    let mut rustdoc = rust.rustdoc();
    rustdoc
        .args(["--crate-name", name, "--edition", "2024", "--cap-lints", "allow", "-Zunstable-options"])
        .args(["--output-format", "json", "-Zforce-unstable-if-unmarked", "--cfg", "backtrace_in_libstd"])
        .args(["--cfg", "feature=\"panic-unwind\"", "--cfg", "feature=\"backtrace\"", "-o"])
        .arg(out)
        .arg("-L")
        .arg(&libraries)
        .env("RUSTC_BOOTSTRAP", "1")
        .env("STD_ENV_ARCH", system.split('-').next().unwrap_or(""));
    if let Some(target) = target {
        rustdoc.args(["--target", target]);
    }

    if name == "std" {
        let manifest = Path::new(rust.sysroot()?).join("lib/rustlib/src/rust/library/std/Cargo.toml");
        let parts = parts_of_std(&std::fs::read_to_string(manifest).unwrap_or_default());

        for file in std::fs::read_dir(&libraries).into_iter().flatten().flatten().map(|f| f.path()) {
            let file_name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let Some(krate) = file_name.strip_prefix("lib").and_then(|n| n.split_once('-')).map(|n| n.0) else {
                continue;
            };

            if file_name.ends_with(".rmeta") && parts.contains(krate) {
                rustdoc.arg("--extern").arg(format!("{krate}={}", file.display()));
            }
        }
    }

    Ok(rustdoc)
}

/// The crates that `std` is made of, as its `Cargo.toml` lists them. The others beside it, such as
/// `test` and `proc_macro`, use a `std` themselves, and since Rust 1.102 `rustdoc` refuses to read
/// another one then.
fn parts_of_std(manifest: &str) -> HashSet<String> {
    let keys = manifest.lines().filter_map(|line| line.split(['.', '=']).next());
    // Under `[lib]` stands `test = false`.
    keys.map(|key| key.trim().replace('-', "_")).filter(|key| key != "test").collect()
}

/// A folder that goes away with this.
struct Work(PathBuf);

impl Drop for Work {
    fn drop(&mut self) {
        _ = std::fs::remove_dir_all(&self.0);
    }
}

/// For a thread that reads what `rustdoc` says, with types in types in types.
const STACK: usize = 1 << 28;

/// Removes what older versions of Nozomi kept: `core-7.json`.
fn remove_older(dir: &Path, name: &str) {
    for file in crate::disk::files_in(dir) {
        let named = file.file_name().and_then(|n| n.to_str()).and_then(|n| n.strip_prefix(name)?.strip_prefix('-'));
        let version = named.and_then(|n| n.strip_suffix(".json").or(n.strip_suffix(".docs"))?.parse::<u32>().ok());

        if version.is_some_and(|version| version < super::kept::VERSION) {
            let _ = std::fs::remove_file(file);
        }
    }
}

/// Where this computer keeps what programs can make again.
pub fn cache() -> PathBuf {
    let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);

    if let Some(folder) = var("NOZOMI_CACHE") {
        return std::path::absolute(&folder).unwrap_or(folder);
    }

    let found = if cfg!(target_os = "macos") {
        var("HOME").map(|h| h.join("Library/Caches"))
    } else if cfg!(windows) {
        var("LOCALAPPDATA")
    } else {
        var("XDG_CACHE_HOME").or_else(|| var("HOME").map(|h| h.join(".cache")))
    };

    found.unwrap_or_else(std::env::temp_dir).join("nozomi")
}

/// What a command printed, or why it failed.
fn output(out: std::io::Result<Output>) -> Result<String, String> {
    let out = out.map_err(|e| format!("cannot run `cargo`, which Rust crates need: {e}"))?;

    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).into_owned());
    }

    let text = String::from_utf8_lossy(&out.stderr).into_owned();
    let start = text.find("error").unwrap_or(0);
    Err(text[start..].trim().to_string())
}

/// The Rust that builds and describes crates.
pub fn rust() -> Result<Rust, String> {
    find(Needs::Crates)
}

/// The crates that a program and the packages it uses have under `[rust]`.
fn all_crates(text: &str, root: &Path, others: &[(PathBuf, String)]) -> Result<Vec<Listed>, String> {
    // Each crate, and the package that lists it.
    let mut all: Vec<(Listed, Option<&Path>)> = crates_of(text, root).into_iter().map(|c| (c, None)).collect();

    for (folder, text) in others {
        for c in crates_of(text, folder) {
            match all.iter().find(|(other, _)| other.name == c.name) {
                // The program decides for all of them.
                Some((_, None)) => {}
                Some((other, _)) if other.lines == c.lines => {}
                Some((_, Some(other))) => {
                    return Err(format!(
                        "error: the packages in `{}` and `{}` ask for the crate `{}` in different ways: \
                         add a line for it to the program's own `[rust]`",
                        shown(other),
                        shown(folder),
                        c.name
                    ));
                }
                None => all.push((c, Some(folder))),
            }
        }
    }

    // What is on one line belongs to the table above it.
    all.sort_by_key(|(c, _)| c.is_table);
    Ok(all.into_iter().map(|(c, _)| c).collect())
}

/// What goes under `[dependencies]` in a `Cargo.toml` goes under `[rust]`.
fn cargo_table(crates: &[Listed]) -> String {
    let lines = crates.iter().flat_map(|c| &c.lines).map(|line| format!("{line}\n"));
    format!("[dependencies]\n{}", lines.collect::<String>())
}

/// The `[patch]` tables of the workspaces that these crates are in. A crate of the team can need what
/// they change, and Cargo reads only those of the workspace that it builds, which is ours.
fn patches(crates: &[Listed]) -> Result<String, String> {
    let mut roots: Vec<PathBuf> = Vec::new();
    // By what is patched, such as `crates-io` or an address: each crate, and the workspace.
    let mut all: BTreeMap<String, Vec<(Listed, PathBuf)>> = BTreeMap::new();

    for folder in crates.iter().filter_map(|c| c.folder.as_ref()?.1.canonicalize().ok()) {
        let has_patch = |f: &Path| std::fs::read_to_string(f.join("Cargo.toml")).is_ok_and(|t| t.contains("patch"));

        if !folder.ancestors().any(has_patch) {
            continue;
        }

        let mut cargo = cargo_in(&folder)?;
        cargo.args(["locate-project", "--workspace", "--message-format", "plain"]);
        // If something is wrong there, the build of the crate says so.
        let Ok(manifest) = output(cargo.output()) else { continue };
        let manifest = PathBuf::from(manifest.trim());
        let Some(root) = manifest.parent().map(Path::to_path_buf).filter(|root| !roots.contains(root)) else {
            continue;
        };
        let text = std::fs::read_to_string(&manifest).map_err(|e| format!("{}: {e}", manifest.display()))?;

        for (source, patch) in patches_in(&text, &root) {
            let known = all.entry(source).or_default();

            match known.iter().find(|(other, _)| other.name == patch.name) {
                Some((other, _)) if other.lines == patch.lines => {}
                Some((_, other)) => {
                    return Err(format!(
                        "error: the workspaces in `{}` and `{}` have different `[patch]`es for the crate `{}`",
                        shown(other),
                        shown(&root),
                        patch.name
                    ));
                }
                None => known.push((patch, root.clone())),
            }
        }

        roots.push(root);
    }

    let mut out = String::new();

    for (source, mut patches) in all {
        out.push_str(&format!("\n[patch.{source}]\n"));
        patches.sort_by_key(|(patch, _)| patch.is_table);

        for line in patches.iter().flat_map(|(patch, _)| &patch.lines) {
            // `[dependencies.itoa]`
            let table = line.strip_prefix("[dependencies.").map(|name| format!("[patch.{source}.{name}"));
            out.push_str(&(table.unwrap_or(line.clone()) + "\n"));
        }
    }

    Ok(out)
}

/// A crate that the program gets from elsewhere, although there is a patch with its name.
#[derive(Debug, PartialEq)]
struct Unpatched {
    name: String,
    /// The versions of the patch, and of the crate.
    patch: String,
    used: String,
    is_git: bool,
}

impl Unpatched {
    /// What `cargo update` needs to use the patch.
    fn update(&self) -> Vec<String> {
        let mut args = vec!["-p".to_string(), format!("{}@{}", self.name, self.used)];

        // For a crate from Git that would be a commit.
        if !self.is_git {
            args.extend(["--precise".to_string(), self.patch.clone()]);
        }

        args
    }
}

/// Those in this lock file. A patch for a crate that the program doesn't have isn't one.
fn unpatched(lock: &str) -> Vec<Unpatched> {
    let mut crates = Vec::new();

    for part in lock.split("\n[[").skip(1) {
        let value = |key: &str| {
            let value = part.lines().find_map(|line| line.strip_prefix(key)?.strip_prefix(" = \""))?;
            Some(value.trim_end_matches('"'))
        };
        let Some((name, version)) = value("name").zip(value("version")) else { continue };
        crates.push((part.starts_with("patch.unused]]"), name, version, value("source").unwrap_or_default()));
    }

    let mut all = Vec::new();

    for (_, name, patch, _) in crates.iter().filter(|c| c.0) {
        for (_, _, used, source) in crates.iter().filter(|c| !c.0 && c.1 == *name && !c.3.is_empty()) {
            let [name, patch, used] = [name, patch, used].map(|text| text.to_string());
            all.push(Unpatched { name, patch, used, is_git: source.starts_with("git+") });
        }
    }

    all
}

/// Cargo's warning about them, in one line for each. It is the same for all that one command does.
fn warn_of(all: &[Unpatched]) {
    static SAID: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());

    for Unpatched { name, patch, used, .. } in all {
        let line = format!("warning: the patch `{name} {patch}` isn't used: other crates need `{name} {used}`");

        if !said.contains(&line) {
            eprintln!("{line}");
            said.push(line);
        }
    }
}

/// What each `[patch.…]` in a `Cargo.toml` says about each crate.
fn patches_in(text: &str, root: &Path) -> Vec<(String, Listed)> {
    // `crates-io` and `itoa` of `[patch.crates-io.itoa]`, or an address with dots in quotes.
    let parts = |line: &str| {
        let header = without_comment(line).trim().strip_prefix("[patch.")?.strip_suffix(']')?;
        let quote = header.chars().next().filter(|c| matches!(c, '"' | '\''));
        let end = match quote {
            Some(quote) => header[1..].find(quote)? + 2,
            None => header.find('.').unwrap_or(header.len()),
        };
        Some((header[..end].to_string(), header[end..].to_string()))
    };
    let mut sources: Vec<String> = text.lines().filter_map(parts).map(|(source, _)| source).collect();
    sources.sort();
    sources.dedup();
    let of = |source: String| {
        // They are written like the crates under `[rust]`.
        let lines = text.lines().map(|line| match parts(line) {
            Some((of, name)) if of == source => format!("[rust{name}]\n"),
            _ if line.trim_start().starts_with("[rust") => "[other]\n".to_string(),
            _ => format!("{line}\n"),
        });
        let crates = crates_of(&lines.collect::<String>(), root);
        crates.into_iter().map(move |c| (source.clone(), c)).collect::<Vec<_>>()
    };
    sources.into_iter().flat_map(of).collect()
}

/// With the package that starts Tokio, if a crate is built on that. Cargo's lock file knows.
fn with_tokio(crates: &[Listed], lock: &str) -> String {
    let table = cargo_table(crates);

    match crates.iter().any(|c| c.name == "tokio") || uses_tokio(lock) {
        true => format!("{table}[dependencies.{TOKIO}]\npath = \"{TOKIO}\"\n"),
        false => table,
    }
}
fn uses_tokio(lock: &str) -> bool {
    let is_ours = |c: &&str| ["nozomi-crates", TOKIO].iter().any(|n| c.contains(&format!("\nname = \"{n}\"\n")));
    let crates = lock.split("[[package]]").filter(|c| !is_ours(c));
    crates.flat_map(|c| c.lines()).any(|line| line == " \"tokio\"," || line.starts_with(" \"tokio 1."))
}

/// Features add up in Cargo, so this turns on the ones that a program needs, whatever the
/// crates and `[rust]` say.
const TOKIO_PACKAGE: [(&str, &str); 2] = [
    (
        "Cargo.toml",
        "[package]\nname = \"nozomi_tokio\"\nversion = \"0.0.0\"\nedition = \"2024\"\n\n[lib]\npath = \"lib.rs\"\n\n\
         [dependencies]\ntokio = { version = \"1\", features = [\"rt-multi-thread\", \"time\"] }\n",
    ),
    ("lib.rs", "pub use tokio::{runtime, time};\n"),
];

fn write_tokio(folder: &Path) -> Result<(), String> {
    let folder = folder.join(TOKIO);
    let failed = |e: std::io::Error| format!("cannot write to `{}`: {e}", folder.display());

    for (name, text) in TOKIO_PACKAGE {
        // Cargo builds it again if the file is newer.
        if std::fs::read_to_string(folder.join(name)).is_ok_and(|now| now == text) {
            continue;
        }

        std::fs::create_dir_all(&folder).and_then(|()| std::fs::write(folder.join(name), text)).map_err(failed)?;
    }

    Ok(())
}

/// The same for a crate that Nozomi makes: only the crates that `is_used` knows, and the
/// `way` to each folder from there.
pub fn dependencies(
    text: &str,
    root: &Path,
    others: &[(PathBuf, String)],
    is_used: impl Fn(&str) -> bool,
    way: impl Fn(&Path) -> String,
) -> Result<String, String> {
    let mut crates = all_crates(text, root, others)?;
    crates.retain(|c| is_used(&c.name));

    for c in &mut crates {
        let Some((_, folder)) = &c.folder else { continue };

        for line in &mut c.lines {
            if let Some(at) = text_value(line, "path") {
                line.replace_range(at, &way(folder));
            }
        }
    }

    Ok(if crates.is_empty() { String::new() } else { cargo_table(&crates) })
}

/// The version of a package.
pub fn version_in(manifest: &str) -> Option<String> {
    text_in(manifest, "version")
}

/// A text in its `[package]`.
pub fn text_in(manifest: &str, key: &str) -> Option<String> {
    in_package(manifest, key)?.str().map(String::from)
}

/// Its name.
pub fn name_in(manifest: &str) -> Option<String> {
    text_in(manifest, "name")
}

/// What a `package.toml` says about one Rust crate.
struct Listed {
    name: String,
    /// `[rust.regex]`, and not `regex = "1"`.
    is_table: bool,
    lines: Vec<String>,
    /// `../my-crate`, as it is written there, and where that is.
    folder: Option<(String, PathBuf)>,
}

impl Listed {
    /// What is wrong with the folder it is in. Cargo would say it with the path of a
    /// `Cargo.toml` that nobody wrote.
    fn problem(&self) -> Option<Problem> {
        let (written, folder) = self.folder.as_ref()?;
        let name = &self.name;
        let given = format!("which `[rust]` gives for the crate `{name}`");
        let problem = |message: String, help: &str| Some((message, Some(help.to_string())));
        let start = "the path starts at the folder of `package.toml`";

        if !folder.is_dir() {
            return problem(format!("there is no folder `{written}`, {given}"), start);
        }

        let Ok(manifest) = std::fs::read_to_string(folder.join("Cargo.toml")) else {
            return problem(format!("there is no `Cargo.toml` in `{written}`, {given}"), start);
        };
        let has = |table: &str| manifest.lines().any(|line| without_comment(line).trim() == table);

        if has("[workspace]") && !has("[package]") {
            let message = format!("`{written}`, {given}, is a whole Cargo workspace");
            return problem(message, "give the folder of one of its crates");
        }

        let own = in_package(&manifest, "name")?.str()?.to_string();
        let package = self.lines.iter().find_map(|line| Some(line[text_value(line, "package")?].to_string()));
        let wanted = package.as_ref().unwrap_or(name);

        if own != *wanted {
            let message = format!("the crate in `{written}` is called `{own}`, and not `{wanted}`");
            let in_code = own.replace('-', "_");
            return problem(message, &format!("write `{own} = {{ path = \"{written}\" }}`, and `use Rust.{in_code}`"));
        }

        if !has("[lib]") && !folder.join("src/lib.rs").is_file() {
            let message =
                format!("the crate `{own}` in `{written}` is a program, and has no library that others can use");
            return problem(message, "move what others need to its `src/lib.rs`");
        }

        None
    }
}

fn crates_of(text: &str, root: &Path) -> Vec<Listed> {
    let mut all: Vec<Listed> = Vec::new();
    let (mut inside, mut open) = (false, 0);

    for line in text.lines() {
        let line = without_comment(line).trim_end();
        let bare = line.trim();

        if bare.starts_with('[') && open == 0 {
            let header = bare.trim_start_matches('[').split(']').next().unwrap_or("").trim();
            inside = header == "rust" || header.starts_with("rust.");

            if let Some(name) = header.strip_prefix("rust.") {
                let lines = vec![format!("[dependencies.{name}]")];
                all.push(Listed { name: name.trim_matches('"').into(), is_table: true, lines, folder: None });
            }

            continue;
        }

        if !inside || bare.is_empty() {
            continue;
        }

        // A folder is given from where `package.toml` is.
        let (line, folder) = match text_value(line, "path") {
            Some(at) => {
                let (written, folder) = (line[at.clone()].to_string(), root.join(&line[at.clone()]));
                let line = format!("{}{}{}", &line[..at.start], folder.display(), &line[at.end..]);
                (line, Some((written, folder)))
            }
            None => (line.to_string(), None),
        };

        let count = |c: char| line.matches(c).count() as isize;
        let is_more = open > 0 || all.last().is_some_and(|c| c.is_table);
        open += count('[') + count('{') - count(']') - count('}');

        let at = match all.len().checked_sub(1).filter(|_| is_more) {
            Some(last) => last,
            None => {
                let name = line.split(['=', '.']).next().unwrap_or("").trim().trim_matches('"').to_string();
                // `regex.version = "1"`, and then another of its keys.
                let known = all.iter().position(|c| c.name == name);
                known.unwrap_or_else(|| {
                    all.push(Listed { name, is_table: false, lines: vec![], folder: None });
                    all.len() - 1
                })
            }
        };
        all[at].lines.push(line);
        all[at].folder = all[at].folder.take().or(folder);
    }

    all
}

/// Where the text of `path = "…"` is in a line, for the key `path`.
fn text_value(line: &str, key: &str) -> Option<std::ops::Range<usize>> {
    for (i, _) in line.match_indices(key) {
        let starts_word = !line[..i].ends_with(|c: char| c.is_alphanumeric() || c == '_' || c == '-');
        let rest = line[i + key.len()..].trim_start();
        let Some(rest) = rest.strip_prefix('=').map(str::trim_start).filter(|_| starts_word) else { continue };
        let Some(value) = rest.strip_prefix(['"', '\'']) else { continue };
        let quote = rest.as_bytes()[0] as char;
        let start = line.len() - value.len();
        return Some(start..start + value.find(quote)?);
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What Cargo gets, and whether a crate is in a folder.
    fn rust_table(text: &str, root: &Path, others: &[(PathBuf, String)]) -> Result<(String, bool), String> {
        let crates = all_crates(text, root, others)?;
        Ok((cargo_table(&crates), crates.iter().any(|c| c.folder.is_some())))
    }

    #[test]
    fn crates_for_another_system_keep_their_own_files() {
        let plain = |target: Option<&str>| CratesFor::Release {
            cpu: None,
            joined: false,
            target: target.map(String::from),
        };
        assert_eq!(plain(None).files(), ["release.txt".to_string(), "release.json".to_string()]);
        let cross = plain(Some("x86_64-unknown-linux-musl"));
        assert_eq!(cross.files()[0], "release-x86_64-unknown-linux-musl.txt");
        assert_eq!(cross.files()[1], "release-x86_64-unknown-linux-musl.json");
        assert_eq!(cross.target(), Some("x86_64-unknown-linux-musl"));
        assert_eq!(CratesFor::Run.target(), None);
        let other = plain(Some("aarch64-unknown-linux-musl"));
        assert_ne!(cross.files(), other.files());
    }

    #[test]
    fn only_a_processor_of_this_system_is_for_the_crates() {
        let rust = Rust::fake("x86_64-unknown-linux-gnu");
        let how = How::new(&["build"]).for_target(&rust, None, None).unwrap();
        assert_eq!(how.args, ["build"]);
        assert!(how.flags.is_none(), "{:?}", how.flags);
        let how = How::new(&["build"]).for_target(&rust, None, Some("aarch64-unknown-linux-musl")).unwrap();
        let args = how.args.join(" ");
        assert!(args.contains("--target aarch64-unknown-linux-musl"), "{args}");
        assert!(args.contains("linker = 'rust-lld'"), "{args}");
        // On ARM nothing asks for a newer processor, so no target flag is needed.
        let how = How::new(&["build"]).for_target(&rust, release::cpu("aarch64", None), None).unwrap();
        assert_eq!(how.args, ["build"]);
        assert!(how.flags.is_none(), "{:?}", how.flags);
    }

    #[test]
    fn a_crate_with_c_code_is_refused_for_another_system() {
        let metadata = r#"{"packages":[{"name":"shapes","id":"path#shapes","links":null,
            "dependencies":[]},{"name":"level","id":"path#level",
            "dependencies":[{"name":"cc","kind":"build"}]}]}"#;
        let refused = check_no_c(metadata, "", Some("x86_64-unknown-linux-musl")).unwrap_err();
        assert!(refused.contains("`level` has C code") && refused.contains("x86_64-unknown-linux-musl"), "{refused}");
        assert_eq!(check_no_c(metadata, "", None), Ok(()));
        let pure = r#"{"packages":[{"name":"regex","id":"registry#regex","links":null,
            "dependencies":[{"name":"memchr","kind":null}]}]}"#;
        assert_eq!(check_no_c(pure, "", Some("x86_64-unknown-linux-musl")), Ok(()));
        let built = "{\"reason\":\"build-script-executed\",\"package_id\":\"registry#ring\",\"linked_libs\":[\"static=ring\"]}\n";
        let ring = r#"{"packages":[{"name":"ring","id":"registry#ring","links":null,"dependencies":[]}]}"#;
        let refused = check_no_c(ring, built, Some("x86_64-unknown-linux-musl")).unwrap_err();
        assert!(refused.contains("`ring` has C code"), "{refused}");
    }

    /// Of the crates that programs list, and all that those use.
    #[test]
    fn rustdoc_says_the_same_with_and_without_cargo() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");

        for project in
            ["comparisons/json", "examples/ids", "tests/rust-crates/database", "tests/rust-crates/one_thread"]
        {
            let manifest = root.join(project).join("package.toml");
            let package = Package::build(manifest, &[], &CratesFor::Run).unwrap_or_else(|(e, _)| panic!("{e}"));
            let mut own_names = HashSet::new();
            let has_docs = |id: &String| package.sources.contains_key(id) && !id.starts_with("path+");
            let names = package.ids.iter().filter(|(_, id)| has_docs(id)).map(|(name, _)| name.clone());
            let names: Vec<String> = names.filter(|n| own_names.insert(package.own_name(n).to_string())).collect();
            let direct = package.dir.join("target/direct");
            let _ = std::fs::remove_dir_all(&direct);
            let left = package.document_directly(&names, &direct, &[]);
            let cargo = package.document_with_cargo(&names).unwrap();
            assert!(left.is_empty(), "{project}: only Cargo can read {left:?}");

            for name in names {
                let read = |folder: &Path| {
                    let file = folder.join(format!("{}.json", package.own_name(&name)));
                    Rustdoc::read(&name, &std::fs::read_to_string(file).unwrap()).unwrap().write()
                };
                let (direct, cargo) = (read(&direct), read(&cargo));
                let other = direct.lines().zip(cargo.lines()).find(|(a, b)| a != b);
                assert!(direct == cargo, "{project}: {name}: {other:?}");
            }

            let _ = std::fs::remove_dir_all(&direct);
        }
    }

    /// `core` for one processor, and the one of the toolchain, on the systems that Nozomi is for.
    /// This takes about two minutes. Run it for a new version of Rust, and after a change to what is left out:
    ///
    /// ```sh
    /// cargo test -p nozomi_compiler --lib one_processor_leaves_out -- --ignored
    /// ```
    #[test]
    #[ignore = "reads Rust's `core` six times"]
    fn one_processor_leaves_out_nothing_that_is_kept() {
        let rust = rust().unwrap();
        let library = Path::new(rust.sysroot().unwrap()).join("lib/rustlib/src/rust/library");
        let folder = crate::disk::for_test("one-processor");
        let own = one_processor::core_in(&folder.join("library"), &library).expect("the file is another one now");

        for system in ["aarch64-apple-darwin", "x86_64-unknown-linux-gnu", "x86_64-pc-windows-msvc"] {
            let read = |(name, file): &(&str, PathBuf)| {
                let out = folder.join(format!("{name}-{system}"));
                let mut rustdoc = rustdoc_for(&rust, "core", &out, Some(system)).unwrap();
                output(rustdoc.arg(file).output()).unwrap();
                let text = std::fs::read_to_string(out.join("core.json")).unwrap();
                // The types there are deep.
                let read = move || without_numbers(&Rustdoc::read("core", &text).unwrap().write());
                let thread = std::thread::Builder::new().stack_size(STACK).spawn(read);
                thread.unwrap().join().unwrap()
            };
            let both = [("one", own.clone()), ("all", library.join("core/src/lib.rs"))];
            let both = side_by_side(&both, read);
            assert!(both[0].len() > 10_000, "{system}: only {} lines", both[0].len());
            let other = both[0].iter().zip(&both[1]).find(|(a, b)| a != b);
            assert!(both[0] == both[1], "{system}: {} and {} lines, {other:?}", both[0].len(), both[1].len());
        }
    }

    /// The lines of what is kept, in order, with what an item is for its number: `rustdoc` counts
    /// them, so one item less gives others another number.
    fn without_numbers(text: &str) -> Vec<String> {
        use crate::json::parse_nested;
        use crate::rust_crates::docs::MAX_DEPTH;
        use std::hash::{DefaultHasher, Hash, Hasher};

        /// `None` is for the number of an item that isn't there, which nobody finds.
        fn with(json: &mut Json, name: &impl Fn(i64) -> Option<String>) {
            match json {
                Json::Int(number) => *json = Json::Str(name(*number).unwrap_or_default()),
                Json::Array(all) => {
                    all.retain(|one| !matches!(one, Json::Int(number) if name(*number).is_none()));
                    all.iter_mut().for_each(|one| with(one, name));
                }
                // `align` and others are numbers of another kind.
                Json::Object(all) => {
                    let all = all.iter_mut().filter(|(key, one)| key == "id" || !matches!(one, Json::Int(_)));
                    all.for_each(|(_, one)| with(one, name));
                }
                _ => {}
            }
        }

        let mut lines = text.lines();
        let mut tables: Vec<(&str, Vec<(i64, &str)>)> = Vec::new();

        while let Some((table, count)) = lines.next().and_then(|line| line.split_once(' ')) {
            let count = if table == "format" { 0 } else { count.parse().unwrap() };
            let all = lines.by_ref().take(count).map(|line| {
                let (number, rest) = line.split_once(' ').unwrap_or((line, ""));
                (number.parse().unwrap(), rest)
            });
            tables.push((table, all.collect()));
        }

        let rows = |wanted: &str| tables.iter().find(|(table, _)| *table == wanted).unwrap().1.clone();
        let mut names: HashMap<i64, String> =
            rows("declared").into_iter().map(|(id, about)| (id, about.to_string())).collect();
        let items: Vec<(i64, Json)> =
            rows("items").into_iter().map(|(id, item)| (id, parse_nested(item, MAX_DEPTH).unwrap())).collect();
        items.iter().for_each(|(id, _)| _ = names.entry(*id).or_default());

        // Each round, an item also stands for what is one step further away.
        for _ in 0..5 {
            let named = |(id, item): &(i64, Json)| {
                let (mut item, mut text) = (item.clone(), String::new());
                with(&mut item, &|number| names.get(&number).cloned());
                item.write(&mut text);
                let mut hasher = DefaultHasher::new();
                text.hash(&mut hasher);
                (*id, format!("{:016x}", hasher.finish()))
            };
            let next: Vec<_> = items.iter().map(named).collect();
            names.extend(next);
        }

        let mut out = Vec::new();

        for (table, rows) in &tables {
            for (id, rest) in rows {
                let name = &names[id];
                let rest = match rest.parse() {
                    Ok(number) => names[&number].as_str(),
                    // The name stands for all that is in the item.
                    Err(_) if *table == "items" => "",
                    Err(_) => rest,
                };
                out.push(format!("{table} {name} {rest}"));
            }
        }

        out.sort();
        out
    }

    #[test]
    fn a_program_knows_its_package() {
        let of = |manifest: &str| about(manifest).into_iter().map(|(_, value)| value).collect::<Vec<_>>();
        let manifest = "[package]\nname = \"notes\"\nversion=\"1.2.3\" # \"new\" # \nauthors = [\"Ada\", \"Bob\"]\n\n[rust]\ndescription = \"no\"\n";
        assert_eq!(of(manifest), ["notes", "1.2.3", "", "Ada:Bob"]);
        assert_eq!(of("[rust]\n"), ["", "0.0.0", "", ""]);
    }

    #[test]
    fn a_patch_gets_whole_paths() {
        let text = "[workspace]\nmembers = [\"a\"]\n\n[patch.crates-io] # ours\nitoa = { path = \"../itoa\" }\n\
                    log = { git = \"https://x.org/log\", features = [\n  \"std\",\n] }\n\n\
                    [patch.crates-io.ryu]\npath = \"ryu\"\n\n[rust]\nno = \"1\"\n\n\
                    [patch.\"https://x.org/a.git\"]\ntea.path = \"tea\"\n\n[profile.release]\npath = \"no\"\n";
        let all = patches_in(text, Path::new("/team"));
        let all: Vec<_> = all.iter().map(|(of, c)| (of.as_str(), c.name.as_str(), c.lines.join("|"))).collect();
        let expected = [
            ("\"https://x.org/a.git\"", "tea", "tea.path = \"/team/tea\""),
            ("crates-io", "itoa", "itoa = { path = \"/team/../itoa\" }"),
            ("crates-io", "log", "log = { git = \"https://x.org/log\", features = [|  \"std\",|] }"),
            ("crates-io", "ryu", "[dependencies.ryu]|path = \"/team/ryu\""),
        ];
        assert_eq!(all, expected.map(|(of, name, lines)| (of, name, lines.to_string())));
        assert!(patches_in("[workspace]\n[dependencies]\npatch = \"1\"\n", Path::new("/team")).is_empty());
    }

    #[test]
    fn a_patch_takes_the_place_of_a_locked_crate() {
        let lock = "version = 4\n\n[[package]]\nname = \"itoa\"\nversion = \"1.0.19\"\nsource = \"registry+https://x.org\"\n\n\
                    [[package]]\nname = \"itoa\"\nversion = \"0.4.8\"\nsource = \"registry+https://x.org\"\n\n\
                    [[package]]\nname = \"ryu\"\nversion = \"1.0.0\"\nsource = \"registry+https://x.org\"\n\n\
                    [[package]]\nname = \"tea\"\nversion = \"1.0.0\"\nsource = \"git+https://x.org/tea#1a\"\n";
        assert!(unpatched(lock).is_empty());
        let patches = "\n[[patch.unused]]\nname = \"itoa\"\nversion = \"1.0.99\"\n\n\
                       [[patch.unused]]\nname = \"log\"\nversion = \"1.0.0\"\n\n\
                       [[patch.unused]]\nname = \"tea\"\nversion = \"1.1.0\"\n";
        assert_eq!(
            unpatched(&(lock.to_string() + patches)).iter().map(Unpatched::update).collect::<Vec<_>>(),
            [
                vec!["-p", "itoa@1.0.19", "--precise", "1.0.99"],
                vec!["-p", "itoa@0.4.8", "--precise", "1.0.99"],
                vec!["-p", "tea@1.0.0"],
            ]
        );
    }

    #[test]
    fn two_workspaces_can_have_the_same_patch() {
        let folder = crate::disk::for_test("two-patches");
        let listed = |name: &str, patch: &str| {
            let root = folder.join(name);
            std::fs::create_dir_all(root.join("shop/src")).unwrap();
            let patch = format!("[workspace]\nmembers = [\"shop\"]\n\n[patch.crates-io]\n{patch}\n");
            std::fs::write(root.join("Cargo.toml"), patch).unwrap();
            std::fs::write(root.join("shop/Cargo.toml"), "[package]\nname = \"shop\"\nversion = \"1.0.0\"\n").unwrap();
            std::fs::write(root.join("shop/src/lib.rs"), "").unwrap();
            crates_of(&format!("[rust]\n{name} = {{ path = \"shop\" }}\n"), &root).remove(0)
        };
        let one = listed("one", "itoa = { git = \"https://x.org/itoa\" }");
        let same = listed("same", "itoa = { git = \"https://x.org/itoa\" }");
        let more = listed("more", "ryu = { git = \"https://x.org/ryu\" }");
        let other = listed("other", "itoa = { git = \"https://x.org/other\" }");
        let both =
            "\n[patch.crates-io]\nitoa = { git = \"https://x.org/itoa\" }\nryu = { git = \"https://x.org/ryu\" }\n";
        let crates = [one, same, more, other];
        assert_eq!(patches(&crates[..3]).unwrap(), both);
        let problem = patches(&crates).unwrap_err();
        assert!(problem.contains("different `[patch]`es for the crate `itoa`"), "{problem}");
        assert_eq!(patches(&[]).unwrap(), "");
    }

    #[test]
    fn settings_of_cargo_are_seen() {
        let folder = crate::disk::for_test("cargo-settings");
        std::fs::create_dir_all(folder.join(".cargo")).unwrap();
        std::fs::write(folder.join(".cargo/config.toml"), "build.rustdocflags = ['--cfg=docs']\n").unwrap();
        assert!(has_settings(&folder.join("tool/target/nozomi")));

        for (text, has) in [
            ("[build]\n# target = \"a\"\ntarget-dir = \"b\"\n[target.x86_64-apple-darwin]\nlinker = \"c\"\n", false),
            ("[env]\ntarget = \"a\"\n", false),
            ("[build] # for all\njobs = 2\ntarget = [\n  \"a\",\n]\n", true),
            ("build.target = \"a\"\n", true),
            ("build = { target = \"a\" }\n", true),
        ] {
            std::fs::write(folder.join(".cargo/config.toml"), text).unwrap();
            assert_eq!(has_target(&folder.join("tool/target/nozomi")), has, "{text}");
        }
    }

    /// Cargo says of each crate when it is finished, and that is another order each time. If ours
    /// depended on it, all of the program would be compiled again.
    #[test]
    fn the_order_in_which_crates_are_finished_changes_nothing() {
        let folder = crate::disk::for_test("crates-in-order");
        let artifact = |name: &str, version: &str| {
            let file = format!("/target/{name}/{version}/lib{name}.rlib");
            format!(
                "{{\"reason\":\"compiler-artifact\",\"package_id\":\"{name}\",\"target\":{{\"kind\":[\"lib\"]}},\
                 \"profile\":{{\"opt_level\":\"3\"}},\"filenames\":[\"{file}\"],\"fresh\":false}}"
            )
        };
        let script = |name: &str| {
            let paths = format!("[\"native=/{name}/second\",\"native=/{name}/first\"]");
            format!("{{\"reason\":\"build-script-executed\",\"package_id\":\"{name}\",\"linked_paths\":{paths}}}")
        };
        let read = |lines: &[String]| {
            let lock = std::fs::File::create(folder.join("lock")).unwrap();
            let mut package = Package::new(lock, folder.clone(), vec![]);
            package.ids = ["zip", "ring"].map(|name| (name.to_string(), name.to_string())).into();
            package.libraries.crates = ["zip", "ring"].map(|name| (name.to_string(), PathBuf::new())).into();
            package.read_build(&lines.join("\n"));
            package.libraries
        };
        // One of them is there twice, for two sets of features.
        let mut lines =
            vec![script("zip"), artifact("zip", "a"), artifact("ring", "a"), artifact("zip", "b"), script("ring")];
        let expected = read(&lines);
        assert_eq!((expected.crates.len(), expected.folders.len(), expected.native.len()), (2, 3, 4));
        // The order that a crate gives its own folders stays.
        assert!(expected.native.join(" ").contains("-Lnative=/zip/second -Lnative=/zip/first"));

        for _ in 0..lines.len() {
            lines.rotate_left(1);
            assert_eq!(format!("{:?}", read(&lines)), format!("{expected:?}"));
        }
    }

    #[test]
    fn a_processor_is_for_the_crates_and_not_for_their_build_scripts() {
        let how = |flags: Option<&str>| {
            let how = {
                let old = std::env::var_os("RUSTFLAGS");
                if let Some(flags) = flags {
                    std::env::set_var("RUSTFLAGS", flags);
                } else {
                    std::env::remove_var("RUSTFLAGS");
                }
                let how = How::new(&["build"])
                    .for_target(&Rust::fake("x86_64-unknown-linux-gnu"), Some("x86-64-v3"), None)
                    .unwrap();
                match old {
                    Some(v) => std::env::set_var("RUSTFLAGS", v),
                    None => std::env::remove_var("RUSTFLAGS"),
                }
                how
            };
            (how.args.join(" "), how.flags)
        };
        let target = "build --target x86_64-unknown-linux-gnu";
        let added = format!("--config build.rustflags = ['-Ctarget-cpu=x86-64-v3'] {target}");
        assert_eq!(how(None), (added.clone(), None));
        assert_eq!(how(Some(" ")), (added, None));
        let both = "--cfg tokio_unstable -Ctarget-cpu=x86-64-v3".to_string();
        assert_eq!(how(Some("--cfg tokio_unstable")), (target.to_string(), Some(both)));
    }

    #[test]
    fn the_rust_table_becomes_cargos() {
        let text = "[package]\nname = \"x\"\n\n[rust]\nregex = \"1\" # text\nmine = { path = \"../mine\" }\n\n\
                    [rust.rand]\nversion = \"0.9\"\n\n[dependencies]\nother = \"2\"\n";
        let (table, local) = rust_table(text, Path::new("/home/x"), &[]).unwrap();
        assert!(local);
        assert_eq!(
            table,
            "[dependencies]\nregex = \"1\"\nmine = { path = \"/home/x/../mine\" }\n\
             [dependencies.rand]\nversion = \"0.9\"\n"
        );
    }

    #[test]
    fn a_program_starts_the_tokio_of_its_crates() {
        let table = |text: &str, lock: &str| {
            let crates = crates_of(&format!("[rust]\n{text}\n"), Path::new("/x"));
            with_tokio(&crates, lock).contains("[dependencies.nozomi_tokio]\npath = \"nozomi_tokio\"\n")
        };
        let lock = |user: &str| {
            format!("[[package]]\nname = \"{user}\"\nversion = \"1.0.0\"\ndependencies = [\n \"tokio\",\n]\n")
        };
        assert!(!table("reqwest = \"0.12\"", ""));
        assert!(table("reqwest = \"0.12\"", &lock("reqwest")));
        assert!(table("tokio = \"1\"", ""));
        // The crate that used it is gone, and only ours still does.
        assert!(!table("regex = \"1\"", &lock("nozomi_tokio")));
    }

    #[test]
    fn std_is_read_with_only_what_it_is_made_of() {
        let manifest = "[package]\nname = \"std\"\n\n[lib]\ntest = false\n\n[dependencies]\n\
                        core = { path = \"../core\", public = true }\ncfg-if = \"1.0\"\nlibc.workspace = true\n\n\
                        [target.'cfg(unix)'.dependencies]\nobject = { version = \"0.39\", features = [\n    'elf',\n] }";
        let parts = parts_of_std(manifest);
        assert!(["core", "cfg_if", "libc", "object"].iter().all(|name| parts.contains(*name)));
        assert!(["test", "proc_macro", "std", "sysroot"].iter().all(|name| !parts.contains(*name)));
    }

    #[test]
    fn packages_share_their_crates() {
        let other = |name: &str, text: &str| (PathBuf::from(name), format!("[rust]\n{text}\n"));
        let others = [
            other(
                "/a",
                "regex = \"1\" # any\nserde = { version = \"1\", features = [\n  \"derive\",\n] }\nlog = \"0.3\"",
            ),
            other("/b", "regex = \"1\"\nmine = { path = \"mine\" }\nlog = \"0.4\"\n\n[rust.rand]\nversion = \"0.9\""),
        ];
        let (table, local) = rust_table("[rust]\nlog = \"0.4.1\"\n", Path::new("/x"), &others).unwrap();
        assert!(local);
        assert_eq!(
            table,
            "[dependencies]\nlog = \"0.4.1\"\nregex = \"1\"\nserde = { version = \"1\", features = [\n  \"derive\",\n] }\n\
             mine = { path = \"/b/mine\" }\n[dependencies.rand]\nversion = \"0.9\"\n"
        );
        let problem = rust_table("", Path::new("/x"), &others).unwrap_err();
        assert!(problem.contains("`log`"), "{problem}");
    }
    #[test]
    fn a_crate_that_cannot_be_had_is_said_in_short() {
        let said = "error: failed to select a version for the requirement `tls = \"^0.1.9\"`\n  version 0.1.9 is yanked\n  \
                    version 0.1.10 is yanked\nlocation searched: crates.io index\nrequired by package `native v0.1.0`\n    \
                    ... which satisfies dependency `native = \"^0.1\"` of package `requests v0.0.30`";
        assert_eq!(
            in_short(said),
            "error: failed to select a version for the requirement `tls = \"^0.1.9\"`\nrequired by package `native v0.1.0`"
        );
    }
}
