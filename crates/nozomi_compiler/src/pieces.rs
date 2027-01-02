//! Compiles the pieces of a debug build (see `rust/apart.rs`), and keeps what `rustc` made of
//! each, so that the next build only compiles those that changed.
//!
//! The name of a kept file has a hash of all that went into it. A list next to the files says
//! how long each has to be, so one that isn't in it, or was cut off, is made again.
//!
//! Most programs have the same runtime, and it takes `rustc` longer than all else in a small one.
//! So it is also kept in the cache of this computer, for the first build of the next program.

use crate::release::Options;
use crate::rust::{self, File, Output};
use crate::rust_crates::{rust_word, Libraries};
use crate::toolchain::Rust;
use nozomi_syntax::table::{HashMap, HashSet, New};
use std::ffi::OsString;
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Mutex};

/// So many builds keep their files. On a Mac the line numbers of a program are in them, and
/// someone may have a copy of an older program.
const MOST_BUILDS: usize = 10;
/// But they are at most so many times as large as the newest build.
const MOST_TIMES: u64 = 3;
/// In so many parts `rustc` compiles a piece that names a Rust crate. With more of them it takes
/// longer to write and link them all.
const UNITS: usize = 16;

/// A crate that other pieces use. Its interface is in a folder of its own.
struct Shared<'a> {
    of: &'a rust::Shared,
    files: &'a [File],
    folder: String,
}

impl Shared<'_> {
    fn object(&self) -> String {
        format!("{}.o", self.folder)
    }

    fn interface(&self) -> String {
        format!("{}/lib{}.rmeta", self.folder, self.of.name)
    }
}

/// Why a program wasn't built.
pub enum Failed {
    /// What `rustc` says about the pieces.
    Rustc(String),
    /// Something with the kept files or the linker. A build without them may work.
    Kept,
}

impl From<std::io::Error> for Failed {
    fn from(_: std::io::Error) -> Failed {
        Failed::Kept
    }
}

#[derive(Clone)]
pub struct Pieces<'a> {
    pub rust: &'a Output,
    pub toolchain: &'a Rust,
    pub libraries: &'a Libraries,
    pub options: &'a Options,
    /// Where the Rust code goes, and where what `rustc` makes of it.
    pub code: PathBuf,
    pub compiled: PathBuf,
    /// Has a folder for each compiled runtime.
    pub runtimes: PathBuf,
}

impl Pieces<'_> {
    /// Makes the program `out`. Gives the files with the machine code, which on a Mac also have
    /// its line numbers.
    pub fn build(&self, out: &Path) -> Result<Vec<PathBuf>, Failed> {
        [&self.code, &self.compiled].into_iter().try_for_each(fs::create_dir_all)?;
        let texts = self.texts();
        let mut kept = Kept::read(&self.compiled);
        let made = self.compile_and_keep(&mut kept, &texts)?;

        if self.link(&made, out).is_ok() {
            return Ok(self.objects(&made));
        }

        // `rustc` doesn't make generic code again that it made with the types. A piece from
        // before may still name some that isn't there any more.
        kept.builds.clear();
        _ = fs::remove_dir_all(self.units());
        let made = self.compile_and_keep(&mut kept, &texts)?;
        self.link(&made, out)?;
        Ok(self.objects(&made))
    }

    fn objects(&self, made: &[Made]) -> Vec<PathBuf> {
        made.iter().filter(|m| m.is_object()).map(|m| self.compiled.join(&m.file)).collect()
    }

    fn compile_and_keep(&self, kept: &mut Kept, texts: &[File]) -> Result<Vec<Made>, Failed> {
        let (mut made, errors) = self.compile(kept, texts);

        if !errors.is_empty() {
            return Err(Failed::Rustc(errors));
        }

        // The threads finish in another order each time.
        made.sort_by(|a, b| a.file.cmp(&b.file));
        kept.add(made.clone());
        kept.save()?;
        self.remove_old_code(texts);
        Ok(made)
    }

    /// The files of the shared crates, and then one for each other piece. The largest of these
    /// come first, so that nobody waits for one of them at the end.
    fn texts(&self) -> Vec<File> {
        let mut texts = self.rust.files();
        let shared = self.rust.shared.iter().flat_map(|of| &of.files);
        let places: HashMap<&String, usize> = shared.enumerate().map(|(i, file)| (file, i)).collect();
        texts.sort_by_key(|file| {
            let bytes: usize = file.texts().map(|(_, text)| text.len()).sum();
            (places.get(&file.name).copied().unwrap_or(usize::MAX), std::cmp::Reverse(bytes))
        });
        texts
    }

    /// Writes the code that `rustc` compiles now.
    fn write(&self, files: &[File]) -> Result<(), String> {
        let mut all = files.iter().flat_map(File::texts).map(|(name, text)| fs::write(self.code.join(name), text));
        all.try_for_each(|written| written.map_err(|e| e.to_string()))
    }

    /// What isn't in the program any more.
    fn remove_old_code(&self, files: &[File]) {
        let names: HashSet<&str> = files.iter().flat_map(File::texts).map(|(name, _)| name).collect();
        let is_old = |f: &PathBuf| !f.file_name().and_then(|n| n.to_str()).is_some_and(|n| names.contains(n));
        crate::disk::files_in(&self.code).into_iter().filter(is_old).for_each(|f| _ = fs::remove_file(f));
        let is_old = |f: &PathBuf| is_old(&f.with_added_extension("rs"));
        crate::disk::files_in(&self.units()).into_iter().filter(is_old).for_each(|f| _ = fs::remove_dir_all(f));
    }

    /// Everything that is needed, whether it was there or not, and what `rustc` says if a piece
    /// has a mistake.
    fn compile(&self, kept: &Kept, files: &[File]) -> (Vec<Made>, String) {
        let common = self.hash_of_all();
        // `rustc` gets only the crates that it needs, so programs with others can have the same runtime.
        let without_crates = Pieces { libraries: &Libraries::default(), ..self.clone() };
        let pieces_of = |shared: &Shared| if self.needs_crates(shared) { self } else { &without_crates };
        let mut parts = files;
        let mut shared: Vec<Shared> = Vec::new();

        for of in &self.rust.shared {
            let files = parts.split_off(..of.files.len()).expect("each file of a crate is there");
            let below: Vec<&str> = shared[..of.uses].iter().map(|s| s.folder.as_str()).collect();
            let mut one = Shared { of, files, folder: String::new() };
            let common = if self.needs_crates(&one) { common } else { without_crates.hash_of_all() };
            one.folder = named(&of.name, &(common, below, files, self.folder_of(files)));
            shared.push(one);
        }

        let (made, errors) = (Mutex::new(Vec::new()), Mutex::new(String::new()));
        let next = AtomicUsize::new(0);

        let one_part = || {
            while let Some(file) = parts.get(next.fetch_add(1, Ordering::Relaxed)) {
                let piece = file.name.trim_end_matches(".rs");
                let name = named(
                    piece,
                    &(common, self.rust.needs.get(&file.name), file, self.folder_of(std::slice::from_ref(file))),
                );
                let has_units = self.names_a_crate(file);
                let object = name.clone() + ".o";
                let old = if has_units { kept.find_in(&name) } else { kept.find(&object).map(|one| vec![one]) };

                if let Some(old) = old {
                    made.lock().unwrap().extend(old);
                    continue;
                }

                let new = match has_units {
                    true => self.compile_units(file, &name, &shared),
                    false => self.compile_piece(file, object, &shared),
                };

                match new {
                    Ok(files) => made.lock().unwrap().extend(files),
                    Err(text) => errors.lock().unwrap().push_str(&text),
                }
            }
        };

        let one_shared = |n: usize, ready: mpsc::Sender<()>| {
            let below = &shared[..shared[n].of.uses];

            match pieces_of(&shared[n]).compile_shared(kept, &shared[n], below, ready) {
                Ok(files) => made.lock().unwrap().extend(files),
                Err(text) => errors.lock().unwrap().push_str(&text),
            }
        };
        let one_shared = &one_shared;

        std::thread::scope(|threads| {
            let mut started: Vec<mpsc::Receiver<()>> = Vec::new();
            // Nothing comes if one of them has a mistake.
            let are_ready = |started: &[mpsc::Receiver<()>]| started.iter().all(|one| one.recv().is_ok());
            let mut waited_for = 0;

            for (n, one) in shared.iter().enumerate() {
                if !are_ready(&started[waited_for..one.of.uses]) {
                    return;
                }

                waited_for = one.of.uses;
                let (ready, is_ready) = mpsc::channel();
                threads.spawn(move || one_shared(n, ready));
                started.push(is_ready);
            }

            if !are_ready(&started[waited_for..]) {
                return;
            }

            let workers = std::thread::available_parallelism().map_or(4, |n| n.get());
            (0..workers.min(parts.len())).for_each(|_| _ = threads.spawn(one_part));
        });

        (made.into_inner().unwrap(), errors.into_inner().unwrap())
    }

    fn compile_piece(&self, file: &File, object: String, shared: &[Shared]) -> Result<Vec<Made>, String> {
        self.write(std::slice::from_ref(file))?;
        let piece = file.name.trim_end_matches(".rs");
        let mut rustc = self.rustc(piece, &self.code.join(&file.name));
        rustc.args(file.names_for_rustc(&self.code));
        rustc.arg(self.emit(&[("obj", &object)], piece));
        self.with_shared(&mut rustc, shared);
        finish(&mut rustc)?;
        Ok(vec![self.made(&object, piece)])
    }

    /// The same, but a file for each unit, in a folder with this name.
    fn compile_units(&self, file: &File, folder: &str, shared: &[Shared]) -> Result<Vec<Made>, String> {
        self.write(std::slice::from_ref(file))?;
        let piece = file.name.trim_end_matches(".rs");
        let units = self.units().join(piece);
        // `rustc` says in each unit where it writes. If that were another folder in each build, it
        // would compile all of them again.
        let new = units.join("new");

        // A build that was stopped may have left files there.
        _ = fs::remove_dir_all(&new);
        let mut rustc = self.rustc_anywhere(piece);
        rustc.arg(format!("-Ccodegen-units={UNITS}")).arg(format!("-Cincremental={}", units.display()));
        rustc.arg("--out-dir").arg(&new).arg(self.emit(&[], piece)).arg(self.code.join(&file.name));
        rustc.args(file.names_for_rustc(&self.code));
        self.with_shared(&mut rustc, shared);
        finish(&mut rustc)?;

        let place = self.compiled.join(folder);
        _ = fs::remove_dir_all(&place);
        fs::rename(&new, &place).map_err(|e| e.to_string())?;

        let files = crate::disk::files_in(&place).into_iter();
        let names = files.filter_map(|file| Some(file.file_name()?.to_str()?.to_string()));
        let mut names: Vec<String> = names.filter(|name| name.ends_with(".o")).collect();
        names.sort();

        // The only unit of a piece is there twice.
        if names.contains(&format!("{piece}.o")) {
            names = vec![format!("{piece}.o")];
        }

        Ok(names.iter().map(|name| self.made(&format!("{folder}/{name}"), piece)).collect())
    }

    /// Compiles a crate that others use, and says when they can start: they need only its
    /// interface, which is there long before the machine code.
    fn compile_shared(
        &self,
        kept: &Kept,
        one: &Shared,
        below: &[Shared],
        ready: mpsc::Sender<()>,
    ) -> Result<[Made; 2], String> {
        let name = &one.of.name;
        let (object, interface) = (one.object(), one.interface());

        if let (Some(object), Some(interface)) = (kept.find(&object), kept.find(&interface)) {
            _ = ready.send(());
            return Ok([object, interface]);
        }

        self.write(one.files)?;
        fs::create_dir_all(self.compiled.join(&one.folder)).map_err(|e| e.to_string())?;
        // What a Rust crate is made from can change, so what uses one is only for this program.
        // A function of the program in it has the name of its file there.
        let is_for_all = !self.needs_crates(one) && one.files.iter().all(|file| file.sheets.is_empty());
        let for_all = self.runtimes.join(&one.folder);

        if is_for_all {
            if let Some(files) = take(&for_all, [&object, &interface], &self.compiled) {
                _ = ready.send(());
                return Ok(files);
            }
        }

        let root = self.code.join(&one.files[one.files.len() - 1].name);
        let mut rustc = self.rustc(name, &root);
        one.files.iter().for_each(|file| _ = rustc.args(file.names_for_rustc(&self.code)));

        if is_for_all {
            // Other programs don't have to know where this one is.
            let here = std::env::current_dir().unwrap_or_default();
            rustc.arg(format!("--remap-path-prefix={}=nozomi", here.display()));
            rustc.arg(format!("--remap-path-prefix={}=nozomi", self.code.display()));

            // It has no values of the program.
            rustc.arg("-Cdebuginfo=line-tables-only");
        }

        rustc.arg(self.emit(&[("metadata", &interface), ("obj", &object)], name)).arg("--json=artifacts");
        self.with_shared(&mut rustc, below);

        let failed = listen(&mut rustc, |line| {
            if line.contains(".rmeta\"") && line.contains("\"artifact\"") {
                _ = ready.send(());
            }
        });

        if let Some(text) = failed {
            return Err(text);
        }

        let files = [object, interface].map(|file| self.made(&file, name));

        if is_for_all {
            // If that fails, the next program makes its own.
            _ = give(&self.compiled, &files, &for_all);
        }

        Ok(files)
    }

    /// Lets it use these crates. `rustc` looks for what one of them needs in folders, and there
    /// must be only one in each.
    fn with_shared(&self, rustc: &mut Command, all: &[Shared]) {
        for one in all {
            rustc.arg(format!("--extern={}={}", one.of.name, self.compiled.join(one.interface()).display()));
            rustc.arg(format!("-Ldependency={}", self.compiled.join(&one.folder).display()));
        }
    }

    /// What a piece depends on besides its text.
    fn hash_of_all(&self) -> u64 {
        let crates = self.libraries.crates.iter().map(|(name, file)| {
            // Cargo writes a crate again when anything in it changed.
            (name, file, file.metadata().and_then(|m| m.modified()).ok())
        });
        let crates: Vec<_> = crates.collect();
        let libraries = (crates, &self.libraries.folders, &self.libraries.native, &self.libraries.package);
        // The flags are in here too.
        let command = format!("{:?}", self.rustc_anywhere(""));
        hash(&(&self.toolchain.version, command, environment(), libraries))
    }

    /// The folder where the names of the program's files start, if these have its functions.
    fn folder_of(&self, files: &[File]) -> Option<PathBuf> {
        files.iter().any(|file| !file.sheets.is_empty()).then(|| self.rust.folder()).flatten()
    }

    fn rustc(&self, name: &str, root: &Path) -> Command {
        let mut rustc = self.rustc_anywhere(name);
        // Without it, `rustc` works in the current folder, where another build may run too.
        rustc.arg("--out-dir").arg(&self.compiled).arg(root);
        rustc
    }

    /// Can this one, or what it uses, name a Rust crate?
    fn needs_crates(&self, shared: &Shared) -> bool {
        shared.of.uses > 0 || shared.files.iter().any(|file| self.names_a_crate(file))
    }

    /// Can the piece have generic code of a Rust crate? That is often much more than its own, and
    /// a change of a line leaves most of it as it is.
    fn names_a_crate(&self, file: &File) -> bool {
        let mut names = self.libraries.crates.iter().map(|(name, _)| format!("::{}::", rust_word(name)));
        names.any(|name| file.texts().any(|(_, text)| text.contains(&name)))
    }

    /// What `rustc` keeps of such a piece, to compile only the units that changed.
    fn units(&self) -> PathBuf {
        self.compiled.with_file_name("units")
    }

    /// The same for the folders of all programs.
    fn rustc_anywhere(&self, name: &str) -> Command {
        let mut rustc = self.toolchain.rustc();
        rustc.args(["--edition=2024", "--error-format=json", "--crate-type=lib", "--crate-name", name]);
        rustc.args(["-Cpanic=abort", "-Ccodegen-units=1", "-Cembed-bitcode=no"]).args(&self.options.flags);
        // As in `compile`.
        rustc.arg("-Cforce-unwind-tables=yes");
        rustc.arg("-Cllvm-args=-generate-arange-section=false");
        self.libraries.add_to(&mut rustc);
        rustc
    }

    fn emit(&self, files: &[(&str, &str)], piece: &str) -> String {
        let mut all: Vec<String> =
            files.iter().map(|(kind, file)| format!("{kind}={}", self.compiled.join(file).display())).collect();

        if files.is_empty() {
            all.push("obj".into());
        }

        if !self.libraries.crates.is_empty() {
            all.push(format!("dep-info={}", self.reads(piece).display()));
        }

        format!("--emit={}", all.join(","))
    }

    /// The file that says what a piece was made from.
    fn reads(&self, piece: &str) -> PathBuf {
        self.compiled.join(format!("{piece}.d"))
    }

    fn made(&self, file: &str, piece: &str) -> Made {
        let bytes = fs::metadata(self.compiled.join(file)).map_or(0, |m| m.len());
        let can_stay = self.libraries.crates.is_empty() || self.reads_only_code(piece);
        Made { file: file.to_string(), bytes, can_stay }
    }

    /// A macro of a Rust crate can read other files, which may change.
    fn reads_only_code(&self, piece: &str) -> bool {
        let Ok(text) = fs::read_to_string(self.reads(piece)) else { return false };
        let is_known = |variable: &str| self.libraries.package.iter().any(|(name, _)| name == variable);

        text.lines().all(|line| match line.strip_prefix("# env-dep:") {
            Some(variable) => is_known(variable.split('=').next().unwrap_or_default()),
            None => {
                let file = line.strip_suffix(':').map(|file| file.replace("\\ ", " "));
                file.is_none_or(|file| Path::new(&file).starts_with(&self.code))
            }
        })
    }

    /// `rustc` knows how to call the linker, with Rust's library and what the crates need.
    fn link(&self, made: &[Made], out: &Path) -> Result<(), Failed> {
        let crates = self.libraries.crates.iter().map(|(name, _)| format!("extern crate r#{name} as _;\n"));
        let start = "unsafe extern \"Rust\" {\n    #[link_name = \"nozomi.main\"]\n    safe fn start();\n}\n";
        let root = self.code.join("program.rs");
        fs::write(&root, format!("{}{start}\nfn main() {{\n    start()\n}}\n", crates.collect::<String>()))?;

        let mut rustc = self.toolchain.rustc();
        rustc.args(["--edition=2024", "--crate-name", crate::build::CRATE, "-Cpanic=abort"]).args(&self.options.flags);
        rustc.arg("-Cforce-unwind-tables=yes");

        if cfg!(target_os = "macos") {
            rustc.arg("-Csplit-debuginfo=unpacked");
        }

        // As libraries they come before Rust's own, which some linkers need.
        rustc.arg(format!("-Lnative={}", self.compiled.display()));
        let objects = made.iter().filter(|m| m.is_object());
        rustc.args(objects.map(|m| format!("-lstatic:+verbatim={}", m.file)));
        self.libraries.add_to(&mut rustc);
        rustc.args(&self.libraries.native).arg("-o").arg(out).arg(root);

        match rustc.output()?.status.success() {
            true => Ok(()),
            false => Err(Failed::Kept),
        }
    }
}

/// Runs `rustc` and shows each line that it writes. Gives all of them if it fails.
fn listen(rustc: &mut Command, mut see: impl FnMut(&str)) -> Option<String> {
    let mut child = match rustc.stderr(Stdio::piped()).stdout(Stdio::null()).spawn() {
        Ok(child) => child,
        Err(e) => return Some(e.to_string()),
    };
    let mut text = String::new();

    for line in BufReader::new(child.stderr.take()?).lines().map_while(Result::ok) {
        see(&line);
        text += &(line + "\n");
    }

    child.wait().is_ok_and(|status| status.success()).then_some(()).map_or(Some(text), |_| None)
}

/// Copies a runtime from the folder that all programs share.
fn take(from: &Path, files: [&String; 2], to: &Path) -> Option<[Made; 2]> {
    let kept = Kept::read(from);
    let [a, b] = files.map(|file| {
        let found = kept.find(file)?;
        copy(&from.join(file), &to.join(file)).is_ok_and(|bytes| bytes == found.bytes).then_some(found)
    });
    let files = [a?, b?];
    crate::disk::use_now(from);
    Some(files)
}

fn give(from: &Path, files: &[Made], to: &Path) -> std::io::Result<()> {
    for Made { file, .. } in files {
        fs::create_dir_all(to.join(file).parent().unwrap_or(to))?;
        copy(&from.join(file), &to.join(file))?;
    }

    let mut kept = Kept::read(to);
    kept.builds = vec![files.to_vec()];
    kept.save()
}

/// The new file is there all at once: another program may read the old one now.
fn copy(from: &Path, to: &Path) -> std::io::Result<u64> {
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    let number = COUNT.fetch_add(1, Ordering::Relaxed);
    let part = to.with_extension(format!("{}-{number}", std::process::id()));
    let bytes = fs::copy(from, &part)?;
    fs::rename(part, to)?;
    Ok(bytes)
}

/// The variables that change what `rustc` makes.
pub fn environment() -> Vec<(OsString, OsString)> {
    let env = std::env::vars_os().filter(|(name, _)| {
        let name = name.to_string_lossy();
        name.starts_with("RUST") || name.ends_with("_DEPLOYMENT_TARGET")
    });
    let mut env: Vec<_> = env.collect();
    env.sort();
    env
}

fn hash(x: &impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    x.hash(&mut hasher);
    hasher.finish()
}

pub fn named(piece: &str, from: &impl Hash) -> String {
    format!("{piece}-{:016x}", hash(from))
}

/// A file that `rustc` made.
#[derive(Clone, Debug, PartialEq)]
struct Made {
    file: String,
    bytes: u64,
    /// Can the next build use it?
    can_stay: bool,
}

impl Made {
    fn is_object(&self) -> bool {
        self.file.ends_with(".o")
    }
}

/// What `rustc` says, if it can't compile this.
pub fn finish(rustc: &mut Command) -> Result<(), String> {
    let done = rustc.output().map_err(|e| e.to_string())?;
    done.status.success().then_some(()).ok_or_else(|| String::from_utf8_lossy(&done.stderr).into_owned())
}

/// The files of the last builds, the newest first.
struct Kept {
    folder: PathBuf,
    builds: Vec<Vec<Made>>,
}

const LIST: &str = "list";

impl Kept {
    /// A list that can't be read is an empty one.
    fn read(folder: &Path) -> Kept {
        let text = fs::read_to_string(folder.join(LIST)).unwrap_or_default();
        let line = |line: &str| {
            let mut words = line.splitn(3, ' ');
            let (bytes, can_stay) = (words.next()?.parse().ok()?, words.next()? == "stays");
            Some(Made { file: words.next()?.to_string(), bytes, can_stay })
        };
        let builds = text.split("\n\n").map(|build| build.lines().filter_map(line).collect());
        Kept { folder: folder.to_path_buf(), builds: builds.collect() }
    }

    fn find(&self, file: &str) -> Option<Made> {
        let found = self.builds.iter().flatten().find(|m| m.file == file && m.can_stay)?;
        let bytes = fs::metadata(self.folder.join(file)).ok()?.len();
        (bytes == found.bytes).then(|| found.clone())
    }

    /// All files that a build made in this folder.
    fn find_in(&self, folder: &str) -> Option<Vec<Made>> {
        let is_in = |m: &&Made| m.file.split_once('/').is_some_and(|(of, _)| of == folder);
        let build = self.builds.iter().find(|build| build.iter().any(|m| is_in(&m)))?;
        build.iter().filter(is_in).map(|m| self.find(&m.file)).collect()
    }

    fn add(&mut self, build: Vec<Made>) {
        let most = build.iter().map(|m| m.bytes).sum::<u64>() * MOST_TIMES;
        self.builds.insert(0, build);
        self.builds.truncate(MOST_BUILDS);
        let mut all = HashMap::new();

        let count = self.builds.iter().take_while(|build| {
            all.extend(build.iter().map(|m| (&m.file, m.bytes)));
            all.values().sum::<u64>() <= most
        });
        let count = count.count().max(1);
        self.builds.truncate(count);
    }

    /// Writes the list, and removes what isn't in it.
    fn save(&self) -> std::io::Result<()> {
        let line = |m: &Made| format!("{} {} {}\n", m.bytes, if m.can_stay { "stays" } else { "once" }, m.file);
        let builds: Vec<String> = self.builds.iter().map(|b| b.iter().map(line).collect()).collect();
        let new = self.folder.join("new-list");
        fs::write(&new, builds.join("\n"))?;
        fs::rename(new, self.folder.join(LIST))?;
        let files = self.builds.iter().flatten().map(|m| m.file.split('/').next().unwrap_or_default());
        let listed: HashSet<&str> = files.chain([LIST]).collect();

        for file in crate::disk::files_in(&self.folder) {
            if !file.file_name().and_then(|n| n.to_str()).is_some_and(|n| listed.contains(n)) {
                _ = if file.is_dir() { fs::remove_dir_all(file) } else { fs::remove_file(file) };
            }
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let folder = crate::disk::for_test(name);
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    /// A build that made these files, with so many bytes each.
    fn built(folder: &Path, files: &[(&str, usize)]) -> Vec<Made> {
        let made = files.iter().map(|(file, bytes)| {
            fs::write(folder.join(file), vec![1; *bytes]).unwrap();
            Made { file: file.to_string(), bytes: *bytes as u64, can_stay: !file.starts_with("macro") }
        });
        made.collect()
    }

    #[test]
    fn only_whole_files_are_used_again() {
        let folder = &folder("kept-whole");
        let mut kept = Kept::read(folder);
        kept.add(built(folder, &[("a.o", 10), ("cut.o", 10), ("gone.o", 10), ("macro.o", 10)]));
        kept.save().unwrap();
        fs::write(folder.join("cut.o"), [1; 9]).unwrap();
        fs::write(folder.join("unknown.o"), [1; 10]).unwrap();
        fs::remove_file(folder.join("gone.o")).unwrap();
        let is_found = |file: &&str| Kept::read(folder).find(file).is_some();
        let files = ["a.o", "cut.o", "gone.o", "macro.o", "unknown.o"];
        assert_eq!(files.iter().filter(|f| is_found(f)).collect::<Vec<_>>(), [&"a.o"]);

        for list in ["", "10 stays", "x stays a.o\n", "\n\n\u{0}\u{0}"] {
            fs::write(folder.join(LIST), list).unwrap();
            assert!(!is_found(&"a.o"), "{list:?}");
        }
    }

    #[test]
    fn old_builds_go() {
        let folder = &folder("kept-old");
        let is_there = |file: &str| folder.join(file).exists();

        // Each has one new file, and one that stays the same.
        for build in 0..MOST_BUILDS + 2 {
            let mut kept = Kept::read(folder);
            kept.add(built(folder, &[("same.o", 1000), (&format!("{build}.o"), 10)]));
            kept.save().unwrap();
        }

        assert!(is_there("same.o") && !is_there("1.o") && is_there("2.o"));
        assert_eq!(crate::disk::files_in(folder).len(), MOST_BUILDS + 2);

        // Of large ones there are fewer.
        for build in 0..MOST_TIMES + 2 {
            let mut kept = Kept::read(folder);
            kept.add(built(folder, &[(&format!("large{build}.o"), 9000)]));
            kept.save().unwrap();
        }

        assert!(!is_there("same.o") && !is_there("large1.o") && is_there("large2.o"));
    }
}
