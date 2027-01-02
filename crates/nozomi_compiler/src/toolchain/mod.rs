//! Which Rust to use. The one on `PATH`, if it is new enough for the program.
//! Otherwise Nozomi's own, which `install.rs` downloads after a "yes".

mod install;
mod sha256;
#[cfg(test)]
mod tests;

use crate::build::{rustc_number, OLDEST, OLDEST_WITH_CRATES};
use install::{Release, VERSION};
use std::ffi::OsString;
use std::io::{BufRead, IsTerminal, Write};
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;

/// What a program needs of Rust.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Needs {
    Rustc,
    /// `cargo` and `rustdoc` too.
    Crates,
}

impl Needs {
    fn oldest(self) -> u32 {
        if self == Needs::Rustc {
            OLDEST
        } else {
            OLDEST_WITH_CRATES
        }
    }
    fn who(self) -> &'static str {
        match self {
            Needs::Rustc => "building needs",
            Needs::Crates => "Rust crates need",
        }
    }
}

/// A Rust that can be used.
#[derive(Debug, Clone)]
pub struct Rust {
    /// What `rustc -V` says.
    pub version: String,
    /// All that `rustc -vV` says: that, its system and its LLVM.
    about: String,
    /// Its folder, if it is Nozomi's own.
    own: Option<PathBuf>,
    /// The folder that `rustc` says, once somebody asked for it.
    sysroot: Arc<OnceLock<String>>,
}

impl Rust {
    /// `asked` is its `rustc -vV`, which takes as long as `-V` and answers more.
    fn new(asked: std::io::Result<Output>, own: Option<PathBuf>) -> Option<Rust> {
        let out = asked.ok().filter(|out| out.status.success())?;
        let about = String::from_utf8_lossy(&out.stdout).trim().to_string();
        let version = about.lines().next().unwrap_or_default().to_string();
        Some(Rust { version, about, own, sysroot: Arc::default() })
    }

    /// A Rust with this host and version, for tests that never run it.
    #[cfg(test)]
    pub fn fake(host: &str) -> Rust {
        let about = format!("rustc 1.100.1 (a)\nhost: {host}\nLLVM version: 23.1.5");
        Rust { version: "rustc 1.100.1 (a)".into(), about, own: None, sysroot: Arc::default() }
    }

    pub fn rustc(&self) -> Command {
        self.command("rustc")
    }
    pub fn rustdoc(&self) -> Command {
        self.command("rustdoc")
    }
    pub fn cargo(&self) -> Command {
        self.command("cargo")
    }

    /// `cargo` for a folder where a `rust-toolchain.toml` may ask `rustup` for another
    /// Rust: this one is used there too.
    pub fn same_cargo(&self) -> Result<Command, String> {
        let mut cargo = self.cargo();

        if self.own.is_none() {
            cargo.env("RUSTUP_TOOLCHAIN", self.sysroot()?);
        }

        Ok(cargo)
    }

    /// Nozomi's own `cargo` gets the `rustc` next to it, and keeps the crates that
    /// it downloads there too, not in `~/.cargo`.
    fn command(&self, name: &str) -> Command {
        let Some(folder) = &self.own else { return Command::new(name) };
        let bin = folder.join("bin");
        let mut command = Command::new(bin.join(name));
        command.env("RUSTC", bin.join("rustc")).env("RUSTDOC", bin.join("rustdoc"));
        command.env("CARGO_HOME", folder.join("home"));
        // For the build scripts of crates.
        let path = std::env::var_os("PATH").unwrap_or_default();

        if let Ok(path) = std::env::join_paths([bin].into_iter().chain(std::env::split_paths(&path))) {
            command.env("PATH", path);
        }

        command
    }
}

/// What the programs, crates and processor of a release build need to know.
impl Rust {
    /// The folder with its library. A command needs it for each call of Cargo, and asking takes as
    /// long as the start of a program.
    pub fn sysroot(&self) -> Result<&str, String> {
        if self.sysroot.get().is_none() {
            let _ = self.sysroot.set(self.says(&["--print", "sysroot"])?);
        }

        Ok(self.sysroot.get().unwrap())
    }

    /// The system that it makes programs for: `x86_64-unknown-linux-gnu`.
    pub fn host(&self) -> Result<String, String> {
        match self.about.lines().find_map(|line| line.strip_prefix("host: ")) {
            Some(host) => Ok(host.to_string()),
            None => self.says(&["--print", "host-tuple"]),
        }
    }

    /// `rustc` itself takes a wrong name, and then makes a slow program.
    pub fn check_cpu(&self, name: &str, target: Option<&str>) -> Result<(), String> {
        let mut args = vec!["--print", "target-cpus"];
        if let Some(target) = target {
            args.extend(["--target", target]);
        }
        let known = self.says(&args)?;

        if known.lines().any(|line| line.starts_with(' ') && line.split_whitespace().next() == Some(name)) {
            return Ok(());
        }

        Err(format!("`rustc` doesn't know the processor `{name}`: `rustc --print target-cpus` shows those it knows"))
    }

    /// Where this `rustc` keeps Rust's library for `target`.
    pub fn target_libdir(&self, target: &str) -> Result<PathBuf, String> {
        self.says(&["--print", "target-libdir", "--target", target]).map(PathBuf::from)
    }

    /// Does this `rustc` have Rust's library for `target`?
    pub fn has_target(&self, target: &str) -> bool {
        let std_here = |folder: &PathBuf| {
            std::fs::read_dir(folder).is_ok_and(|files| {
                files.flatten().any(|f| {
                    let name = f.file_name();
                    let name = name.to_string_lossy();
                    name.starts_with("libstd-") && name.ends_with(".rlib")
                })
            })
        };
        self.target_libdir(target).is_ok_and(|folder| std_here(&folder))
    }

    /// The `llvm-profdata` for what the programs of this `rustc` write: the one of
    /// `rustup`, or one on `PATH` that is as new as the LLVM in `rustc`.
    pub fn profdata(&self) -> Result<PathBuf, String> {
        const NAME: &str = "llvm-profdata";
        let sysroot = PathBuf::from(self.sysroot()?);
        let own = sysroot.join("lib/rustlib").join(self.host()?).join("bin").join(NAME);

        if own.is_file() {
            return Ok(own);
        }

        let wanted = llvm_number(&self.about);
        let fits = |path: &PathBuf| {
            let out = Command::new(path).arg("--version").output();
            wanted.is_some() && out.is_ok_and(|o| llvm_number(&String::from_utf8_lossy(&o.stdout)) == wanted)
        };
        System::here().which(NAME).filter(fits).ok_or(NO_PROFDATA.into())
    }

    fn says(&self, args: &[&str]) -> Result<String, String> {
        let out = self.rustc().args(args).output().map_err(|e| format!("cannot run `rustc`: {e}"))?;

        if !out.status.success() {
            let problem = String::from_utf8_lossy(&out.stderr).trim_end().to_string();
            return Err(format!("`rustc {}` failed:\n{problem}", args.join(" ")));
        }

        Ok(String::from_utf8_lossy(&out.stdout).trim_end().to_string())
    }
}

const NO_PROFDATA: &str = "`--pgo` needs `llvm-profdata`, a tool of LLVM, in the version that `rustc` has. \
With `rustup`, from https://rustup.rs, this installs it:

  rustup component add llvm-tools";

/// The 23 of `LLVM version: 23.1.5`. Apple counts its own in another way.
fn llvm_number(text: &str) -> Option<u32> {
    let line = text.lines().find(|line| line.contains("LLVM version") && !line.contains("Apple"))?;
    line.split("LLVM version").nth(1)?.trim_start_matches([':', ' ']).split('.').next()?.parse().ok()
}

static MAY_ASK: AtomicBool = AtomicBool::new(false);

/// From now on, `find` asks whether to download Rust, if a person is there to
/// answer. Without this, as in the language server, it never does.
pub fn ask() {
    let is_person = std::io::stdin().is_terminal() && std::io::stderr().is_terminal();
    MAY_ASK.store(is_person && std::env::var_os("CI").is_none(), Ordering::Relaxed);
}

/// The `rustc` on `PATH`, if something asked for it already.
static AHEAD: Mutex<Option<JoinHandle<OnPath>>> = Mutex::new(None);

/// Asks `rustc` for its version while the program is checked. That takes 20 ms.
pub fn look_ahead() {
    let mut ahead = AHEAD.lock().unwrap_or_else(|e| e.into_inner());
    ahead.get_or_insert_with(|| std::thread::spawn(|| System::here().on_path()));
}

/// The Rust for a program, or why there is none and what to do.
pub fn find(needs: Needs) -> Result<Rust, String> {
    find_for(needs, None)
}

/// The same, with Rust's library for `target` too if that is another system.
pub fn find_for(needs: Needs, target: Option<&str>) -> Result<Rust, String> {
    let rust = find_rust(needs)?;
    let Some(target) = target.filter(|t| !rust.has_target(t)) else { return Ok(rust) };

    let system = System::here();

    if let Some(folder) = &rust.own {
        system.install_target(folder, target, &mut std::io::stderr())?;
        return Ok(rust);
    }

    if let Some(own) = system.own().filter(|own| own.has_target(target)) {
        return Ok(own);
    }

    Err(format!(
        "building for `{target}` needs Rust's library for it, which isn't installed\n  \
         help: `rustup target add {target}` installs it, or `nozomi toolchain install` downloads one for Nozomi only"
    ))
}

fn find_rust(needs: Needs) -> Result<Rust, String> {
    static FOUND: Mutex<Vec<(Needs, Rust)>> = Mutex::new(Vec::new());
    let mut found = FOUND.lock().unwrap_or_else(|e| e.into_inner());

    if let Some((_, rust)) = found.iter().find(|f| f.0 == needs) {
        return Ok(rust.clone());
    }

    // Once is enough: after a "no", the next one gets the error.
    let may_ask = MAY_ASK.load(Ordering::Relaxed);
    // The language server reads its input on another thread, so it stays free here.
    let mut input = may_ask.then(|| std::io::stdin().lock());
    let answers = input.as_mut().map(|input| input as &mut dyn BufRead);
    let system = System::here();
    let ahead = AHEAD.lock().unwrap_or_else(|e| e.into_inner()).take();
    let on_path = ahead.and_then(|ahead| ahead.join().ok()).unwrap_or_else(|| system.on_path());
    let rust = system.find(on_path, needs, answers, &mut std::io::stderr());
    let rust = rust.inspect_err(|_| MAY_ASK.store(false, Ordering::Relaxed))?;
    found.push((needs, rust.clone()));
    Ok(rust)
}

/// `nozomi toolchain`: what Nozomi uses.
pub fn status() -> String {
    System::here().status()
}

/// What the `rustc` in use says it is. It takes no lock, as a crash asks for it.
pub fn version() -> Option<String> {
    let system = System::here();

    match system.on_path() {
        OnPath::Works(rust) => Some(rust.version),
        _ => system.own().map(|rust| rust.version),
    }
}

/// `nozomi toolchain install`
pub fn install() -> Result<String, String> {
    System::here().install_now(&mut std::io::stderr())
}

/// `nozomi toolchain remove`: what it removed.
pub fn remove() -> Result<Vec<PathBuf>, String> {
    System::here().remove(&mut std::io::stderr())
}

/// What a build says when there is no linker, and how to get one.
pub fn missing_linker(target: Option<&str>) -> Option<String> {
    if target.is_some_and(|t| t.ends_with("-musl")) {
        // `rust-lld` comes with Rust, and a static program for Linux needs no system linker.
        return None;
    }

    System::here().missing_linker()
}

/// Where to look for Rust, and what to download.
struct System {
    path: OsString,
    /// Where Nozomi keeps its own: `~/.local/share/nozomi`.
    folder: Option<PathBuf>,
    release: Option<Release>,
    /// Is the error output one, for the progress?
    has_terminal: bool,
}

/// The `rustc` on `PATH`.
enum OnPath {
    Missing,
    Broken,
    Works(Rust),
}

impl System {
    fn here() -> System {
        let var = |name: &str| std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute());
        let data = var("XDG_DATA_HOME").or_else(|| Some(var("HOME")?.join(".local/share")));
        System {
            path: std::env::var_os("PATH").unwrap_or_default(),
            folder: data.map(|d| d.join("nozomi")),
            release: Release::here(),
            has_terminal: std::io::stderr().is_terminal(),
        }
    }

    fn which(&self, program: &str) -> Option<PathBuf> {
        std::env::split_paths(&self.path).map(|folder| folder.join(program)).find(|p| p.is_file())
    }

    /// A program that `which` has found.
    fn command(&self, program: &str) -> Command {
        Command::new(self.which(program).unwrap_or(program.into()))
    }

    fn on_path(&self) -> OnPath {
        if self.which("rustc").is_none() {
            return OnPath::Missing;
        }

        // The one of `rustup` is there without a Rust too.
        Rust::new(self.command("rustc").arg("-vV").output(), None).map_or(OnPath::Broken, OnPath::Works)
    }

    fn own_folder(&self) -> Option<PathBuf> {
        let folder = self.folder.as_ref()?.join(install::folder_name());
        folder.join("bin/rustc").is_file().then_some(folder)
    }

    /// Nozomi's own is new enough for everything.
    fn own(&self) -> Option<Rust> {
        let folder = self.own_folder()?;
        Rust::new(Command::new(folder.join("bin/rustc")).arg("-vV").output(), Some(folder))
    }

    /// Why the Rust on `PATH` can't be used for this.
    fn problem(&self, on_path: &OnPath, needs: Needs) -> Option<String> {
        let who = needs.who();

        let version = match on_path {
            OnPath::Missing => return Some(format!("{who} the Rust compiler, which isn't installed")),
            OnPath::Broken => return Some(format!("{who} the Rust compiler, and the `rustc` on `PATH` doesn't work")),
            OnPath::Works(rust) => &rust.version,
        };

        match rustc_number(version) {
            Some((_, minor)) if minor >= needs.oldest() => {}
            Some((number, _)) => {
                return Some(format!("{who} `rustc` 1.{} or newer, and this one is {number}", needs.oldest()))
            }
            None => return Some(format!("{who} `rustc` 1.{} or newer, and this one is `{version}`", needs.oldest())),
        }

        let missing = ["cargo", "rustdoc"].into_iter().find(|name| self.which(name).is_none());
        let missing = missing.filter(|_| needs == Needs::Crates);
        missing.map(|name| format!("{who} `{name}`, which isn't installed"))
    }

    /// The one on `PATH`, or another one if that can't be used. With `answers`, a person can say
    /// yes to a download.
    fn find(
        &self,
        on_path: OnPath,
        needs: Needs,
        answers: Option<&mut dyn BufRead>,
        say: &mut dyn Write,
    ) -> Result<Rust, String> {
        let problem = match (self.problem(&on_path, needs), on_path) {
            (None, OnPath::Works(rust)) => return Ok(rust),
            (problem, _) => problem.unwrap_or_default(),
        };

        if let Some(rust) = self.own() {
            return Ok(rust);
        }

        let Some(release) = &self.release else { return Err(format!("{problem}: see https://rustup.rs")) };
        let size = release.size();
        let mut error = format!("{problem}: `nozomi toolchain install` downloads Rust for Nozomi only ({size})");

        if let Some(linker) = self.missing_linker() {
            error = format!("{error}\n{linker}");
        } else if let Some(answers) = answers {
            let question = format!(
                "{}{}.\nDownload Rust {VERSION} for Nozomi only? ({size}, and {} MB on the disk) [Y/n] ",
                problem[..1].to_uppercase(),
                &problem[1..],
                release.disk
            );

            if is_yes(&question, answers, say) {
                self.install(say)?;
                return self.own().ok_or("the downloaded `rustc` doesn't run here".into());
            }
        }

        Err(error)
    }

    fn missing_linker(&self) -> Option<String> {
        let cc = self.which("cc");

        if !cfg!(target_os = "macos") {
            let how = "install `gcc` with the package manager, as in `sudo apt install gcc`";
            return cc.is_none().then(|| format!("building needs a linker too: {how}"));
        }

        // macOS has this one always, and without the tools it only says so.
        let is_there = cc.is_some_and(|cc| {
            let found = || Command::new("/usr/bin/xcode-select").arg("-p").output();
            cc.as_os_str() != "/usr/bin/cc" || found().is_ok_and(|o| o.status.success())
        });
        (!is_there).then(|| "building needs a linker too: `xcode-select --install` installs one".into())
    }

    fn install_now(&self, say: &mut dyn Write) -> Result<String, String> {
        let there = self.own_folder();
        let folder = self.install(say)?;

        let mut done = match there {
            Some(_) => format!("Nozomi has its own Rust {VERSION} already, in {}", folder.display()),
            None => format!("installed Rust {VERSION} in {}", folder.display()),
        };

        if self.problem(&self.on_path(), Needs::Crates).is_none() {
            done += "\nNozomi still uses the `rustc` on `PATH`, which is new enough for everything";
        }

        if let Some(linker) = self.missing_linker() {
            done = format!("{done}\n{linker}");
        }

        Ok(done)
    }

    fn status(&self) -> String {
        let on_path = self.on_path();
        let own = self.own_folder().map(|f| format!("Nozomi's own Rust {VERSION}, in {}", f.display()));
        let place = self.which("rustc").unwrap_or_default();

        let lines = match (self.problem(&on_path, Needs::Rustc), self.problem(&on_path, Needs::Crates), on_path, own) {
            (None, None, OnPath::Works(rust), own) => {
                let unused = own.map(|own| format!("not used: {own}"));
                [Some(format!("{}, in {}", rust.version, place.display())), unused]
            }
            (None, Some(problem), OnPath::Works(rust), own) => {
                let rest = own.map_or(problem, |own| format!("for Rust crates: {own}"));
                [Some(format!("{}, in {}", rust.version, place.display())), Some(rest)]
            }
            (_, _, _, Some(own)) => [Some(own), None],
            (problem, ..) => [problem, None],
        };

        let mut lines: Vec<String> = lines.into_iter().flatten().collect();

        if let (None, Some(release)) = (self.own_folder(), &self.release) {
            let size = release.size();
            lines.push(format!("`nozomi toolchain install` downloads Rust {VERSION} for Nozomi only ({size})"));
        }

        lines.extend(self.missing_linker());
        lines.join("\n")
    }
}

/// Asks until the answer is clear. Enter means yes, and the end of the input no.
fn is_yes(question: &str, answers: &mut dyn BufRead, say: &mut dyn Write) -> bool {
    loop {
        let _ = write!(say, "{question}").and_then(|_| say.flush());
        let mut answer = Vec::new();

        if !matches!(answers.read_until(b'\n', &mut answer), Ok(1..)) {
            let _ = writeln!(say);
            return false;
        }

        match String::from_utf8_lossy(&answer).trim().to_lowercase().as_str() {
            "" | "y" | "yes" => return true,
            "n" | "no" => return false,
            _ => {}
        }
    }
}
