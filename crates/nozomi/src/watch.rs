//! `--watch`: runs a command again when a file of the program changes. It looks at the times
//! of the files every so often, which works everywhere.

use crate::{paint, project};
use nozomi_compiler::program::{main_file, package_folders, source_files};
use std::collections::BTreeMap;
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime};

const PAUSE: Duration = Duration::from_millis(200);
/// A program can write a file in parts, or several files.
const SETTLED: Duration = Duration::from_millis(50);

/// The files that are there, with their times and sizes.
type Files = BTreeMap<PathBuf, (SystemTime, u64)>;

/// Runs `nozomi` with these arguments, now and after each change.
pub fn command(args: &[String], clears: bool) -> ExitCode {
    let nozomi = match std::env::current_exe() {
        Ok(nozomi) => nozomi,
        Err(e) => return crate::refused(&format!("can't run a command again: {e}")),
    };

    let named = named_files(args);
    let is_test = args[0] == "test";

    // Nothing to watch: the command says what is missing.
    if named.is_empty() && !is_test && project::root().is_none() {
        let status = Command::new(&nozomi).args(args).status();
        return crate::exit_code(status.is_ok_and(|s| s.success()));
    }

    loop {
        // Before the run, so that a change during it isn't missed.
        let places = places(&named, is_test);
        let before = look(&places);
        let start = Instant::now();
        let status = Command::new(&nozomi).args(args).status();
        say(status.is_ok_and(|s| s.success()), start.elapsed());
        wait(&places, before);

        if clears && std::io::stdout().is_terminal() {
            crate::write_out("\x1b[2J\x1b[H");
        }
    }
}

/// The files and folders among the arguments.
fn named_files(args: &[String]) -> Vec<PathBuf> {
    let own = args[1..].iter().take_while(|a| *a != "--");
    // What `build` makes isn't watched: it changes every time.
    let is_made = |i: usize| args[i] == "-o";
    let named = own.enumerate().filter(|(i, a)| !is_made(*i) && !a.starts_with('-')).map(|(_, a)| Path::new(a));
    named
        .filter(|p| p.exists() || p.extension().is_some_and(|e| e == "nz" || e == "nzi"))
        .map(Path::to_path_buf)
        .collect()
}

/// Where the files of a program are.
#[derive(Default)]
struct Places {
    files: Vec<PathBuf>,
    /// With all that is in them.
    folders: Vec<PathBuf>,
    /// The folder of a program without a `package.toml`. It may have a lot else in it.
    around: Vec<PathBuf>,
}

fn places(named: &[PathBuf], is_test: bool) -> Places {
    let mut places = Places::default();
    let here = PathBuf::from(".");

    if named.is_empty() {
        places.folders = package_folders(&here.join("main.nz"));

        if is_test {
            places.folders.push(here);
        }
    }

    for path in named {
        if path.is_dir() {
            places.folders.push(path.clone());
            places.folders.extend(package_folders(&path.join("main.nz")));
            continue;
        }

        let main = main_file(path).unwrap_or(path.clone());
        let project = package_folders(&main);

        if project.is_empty() {
            places.around.extend(main.parent().map(Path::to_path_buf));
        }

        places.folders.extend(project);
        places.files.extend([path.clone(), main]);
    }

    places
}

fn look(places: &Places) -> Files {
    let mut paths = places.files.clone();

    for folder in &places.folders {
        paths.push(folder.join("package.toml"));
        paths.extend(source_files(folder));
    }

    for folder in &places.around {
        let folder = if folder.as_os_str().is_empty() { Path::new(".") } else { folder };
        let inside = std::fs::read_dir(folder).into_iter().flatten().filter_map(|e| Some(e.ok()?.path()));
        let is_code = |p: &PathBuf| p.extension().is_some_and(|e| e == "nz" || e == "nzi");
        paths.push(folder.join("package.toml"));

        for file in inside.filter(is_code) {
            // The modules in `order.nz` are in the folder `order`.
            paths.extend(source_files(&file.with_extension("")));
            paths.push(file);
        }
    }

    let known = |path: PathBuf| {
        let file = path.metadata().ok()?;
        Some((path, (file.modified().ok()?, file.len())))
    };
    paths.into_iter().filter_map(known).collect()
}

/// Returns once the files are others than `before`, and stay as they are.
fn wait(places: &Places, before: Files) {
    let mut files = before.clone();

    while files == before {
        let start = Instant::now();
        files = look(places);
        // In a folder with very many files, looking takes long: then less often.
        let pause = PAUSE.max(start.elapsed() * 50);

        if files == before {
            sleep(pause);
        }
    }

    loop {
        sleep(SETTLED);
        let now = look(places);

        if now == files {
            return;
        }

        files = now;
    }
}

fn say(is_ok: bool, took: Duration) {
    let took = format!("{:.2} s", took.as_secs_f64());
    eprintln!("{} after {took}, waiting for a change", paint::result(is_ok));
}
