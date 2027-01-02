//! A project is a folder with a `package.toml`: `nozomi new` and `nozomi init`
//! make one, and inside it commands need no file.

use nozomi_compiler::git::git_here;
use nozomi_compiler::program::source_files;
use nozomi_syntax::lexer::Keyword;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{ExitCode, Stdio};

const MAIN: &str = "\
// Another file is a module. For `src/prices.nz`, write `mod Prices` in this one, and
// `Prices.total` for the `total` in it. `nozomi guide` says more.

let greeting name = \"Hello, #{name}!\"

#[test]
let greets_by_name () = assert greeting \"Ada\" == \"Hello, Ada!\"

let main () = print (greeting \"world\")
";

const LIB: &str = "\
// What `src/lib.nzi` lists is what other packages can use. `nozomi guide` says more.

let greeting name = \"Hello, #{name}!\"

#[test]
let greets_by_name () = assert greeting \"Ada\" == \"Hello, Ada!\"
";

const LIB_INTERFACE: &str = "val greeting : String -> String\n";

/// Whether `--lib` is among the arguments, and the arguments without it.
fn split_lib(args: &[String]) -> (bool, Vec<String>) {
    let lib = args.iter().any(|arg| arg == "--lib");
    (lib, args.iter().filter(|arg| *arg != "--lib").cloned().collect())
}

pub fn new_command(args: &[String]) -> ExitCode {
    let (lib, args) = split_lib(args);
    let [name] = args.as_slice() else {
        eprintln!("usage: nozomi new [--lib] <name>");
        return ExitCode::FAILURE;
    };

    if let Err(code) = check_name(name, "choose another") {
        return code;
    }

    let folder = Path::new(name);

    if folder.symlink_metadata().is_ok() {
        eprintln!("error: `{name}` is there already\n   = help: `nozomi init`, inside a folder, makes a project of it");
        return ExitCode::FAILURE;
    }

    if let Err(e) = fs::create_dir(folder) {
        eprintln!("error: cannot make `{name}`: {e}");
        return ExitCode::FAILURE;
    }

    let code = fill(folder, name, lib);

    if code == ExitCode::SUCCESS {
        workspace_note(folder);
        if lib {
            println!("test it with `cd {name}` and `nozomi test`");
        } else {
            println!("run it with `cd {name}` and `nozomi run`");
        }
    }

    code
}

pub fn init_command(args: &[String]) -> ExitCode {
    let (lib, args) = split_lib(args);
    if !args.is_empty() {
        eprintln!("usage: nozomi init [--lib]");
        return ExitCode::FAILURE;
    }

    let here = std::env::current_dir().ok();
    let name = name_for(&here.as_deref().and_then(Path::file_name).unwrap_or_default().to_string_lossy());

    // A `package.toml` that is there has its own name.
    if !Path::new("package.toml").exists() {
        if let Err(code) = check_name(&name, "the folder's name is the project's: rename the folder") {
            return code;
        }
    }

    let around = here.as_deref().and_then(Path::parent).and_then(|up| up.ancestors().find(|f| is_project(f)));
    let code = fill(Path::new(""), &name, lib);

    if code == ExitCode::SUCCESS {
        if let Ok(folder) = std::env::current_dir() {
            workspace_note(&folder);
        }
    }

    if let (true, Some(around)) = (code == ExitCode::SUCCESS, around) {
        println!("it is inside the project in `{}`, which doesn't use it by itself", around.display());
    }

    code
}

/// Says what to add to a `Cargo.toml` whose `[workspace]` takes this folder in, since
/// Cargo fails in a folder with no `Cargo.toml` that a workspace has as a member.
fn workspace_note(folder: &Path) {
    let Some((manifest, rel, has_exclude)) = workspace_taking(folder) else { return };
    let line = if has_exclude {
        format!("add `\"{rel}\"` to `exclude` there")
    } else {
        format!("add `exclude = [\"{rel}\"]` under `[workspace]` there")
    };
    println!(
        "`{}` takes `{rel}` in as a member, and Cargo fails without its `Cargo.toml`: {line}. \
         Nozomi doesn't change that file",
        manifest.display()
    );
}

/// The `Cargo.toml` of the workspace above this folder, if its `members` take the folder in
/// and its `exclude` doesn't: the folder as a path from the workspace, and whether it has an `exclude`.
fn workspace_taking(folder: &Path) -> Option<(PathBuf, String, bool)> {
    let folder = std::path::absolute(folder).ok()?;
    let up = folder.ancestors().skip(1).find(|up| {
        fs::read_to_string(up.join("Cargo.toml")).is_ok_and(|text| text.lines().any(|l| l.trim() == "[workspace]"))
    })?;
    let text = fs::read_to_string(up.join("Cargo.toml")).ok()?;
    let rel = folder.strip_prefix(up).ok()?.to_string_lossy().replace('\\', "/");
    let takes = |list: &str| list_in(&text, list).iter().any(|pattern| matches_path(pattern, &rel));
    let is_taken = takes("members") && !takes("exclude");
    is_taken.then(|| (up.join("Cargo.toml"), rel, !list_in(&text, "exclude").is_empty()))
}

/// The strings of the array `key = [...]` in a `Cargo.toml`, over as many lines as it takes.
fn list_in(text: &str, key: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut lines = text.lines();

    while let Some(line) = lines.next() {
        let Some(rest) = line.trim_start().strip_prefix(key).and_then(|r| r.trim_start().strip_prefix('=')) else {
            continue;
        };
        let mut array = rest.to_string();
        while !array.contains(']') {
            let Some(next) = lines.next() else { break };
            array.push('\n');
            array.push_str(next);
        }
        let inside = array.split_once('[').map_or("", |(_, r)| r).split(']').next().unwrap_or_default();
        found.extend(inside.split('"').skip(1).step_by(2).map(String::from));
    }

    found
}

/// Whether a `members` pattern such as `crates/*` is this path, where `*` is one folder name.
fn matches_path(pattern: &str, path: &str) -> bool {
    let pattern = pattern.trim_start_matches("./").trim_end_matches('/');
    let (pattern, path): (Vec<&str>, Vec<&str>) = (pattern.split('/').collect(), path.split('/').collect());
    let part = |p: &str, name: &str| match p.split_once('*') {
        None => p == name,
        Some((before, after)) => {
            name.len() >= before.len() + after.len() && name.starts_with(before) && name.ends_with(after)
        }
    };
    pattern.len() == path.len() && pattern.iter().zip(&path).all(|(p, name)| part(p, name))
}

fn is_project(folder: &Path) -> bool {
    folder.join("package.toml").is_file()
}

/// A folder's name as one for a project: `My Shop` gives `my-shop`.
fn name_for(folder: &str) -> String {
    let small = folder.trim().to_lowercase();
    small.chars().map(|c| if c.is_whitespace() || c == '.' { '-' } else { c }).collect()
}

fn check_name(name: &str, instead: &str) -> Result<(), ExitCode> {
    let is_allowed = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_';

    let help = if !name.starts_with(|c: char| c.is_ascii_lowercase()) || !name.chars().all(is_allowed) {
        "use small letters `a` to `z`, digits, `-` and `_`, starting with a letter, as in `my-shop`".to_string()
    } else if Keyword::of(name).is_some() || ["crate", "mod", "nozomi", "rust", "self"].contains(&name) {
        format!("`{name}` is a word of Nozomi: {instead}")
    } else {
        return Ok(());
    };

    eprintln!("error: `{name}` can't be the name of a project\n   = help: {help}");
    Err(ExitCode::FAILURE)
}

/// Write the files of a project that aren't there yet.
fn fill(folder: &Path, name: &str, lib: bool) -> ExitCode {
    let manifest = format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2026\"\n");
    let mut files = vec![("package.toml", manifest.as_str())];
    files.extend(if lib {
        vec![("src/lib.nz", LIB), ("src/lib.nzi", LIB_INTERFACE)]
    } else {
        vec![("src/main.nz", MAIN)]
    });
    files.push((".gitignore", "/target\n"));
    let (mut made, mut there) = (false, Vec::new());

    for (file, text) in files {
        let path = folder.join(file);
        let written = fs::create_dir_all(path.parent().unwrap_or(folder))
            .and_then(|_| OpenOptions::new().write(true).create_new(true).open(&path))
            .and_then(|mut file| file.write_all(text.as_bytes()));
        match written {
            Ok(()) => made = true,
            Err(_) if path.symlink_metadata().is_ok() => there.push(file),
            Err(e) => {
                eprintln!("error: cannot write `{}`: {e}", path.display());
                return ExitCode::FAILURE;
            }
        }
    }

    make_repository(folder);

    if made {
        println!("made the project `{name}`");
    }

    for file in &there {
        println!("`{file}` was there already, and is as it was");
    }

    let ignores = |text: String| text.lines().any(|line| line.trim().trim_matches('/') == "target");

    if there.contains(&".gitignore") && !fs::read_to_string(folder.join(".gitignore")).is_ok_and(ignores) {
        println!("add `/target` to `.gitignore`: that is where the programs go");
    }

    ExitCode::SUCCESS
}

/// `git init`, unless there is a repository around the folder, or no `git`.
fn make_repository(folder: &Path) {
    let folder = if folder.as_os_str().is_empty() { Path::new(".") } else { folder };
    let git = |args: &[&str]| {
        let mut git = git_here();
        git.arg("-C").arg(folder).args(args).stdout(Stdio::null());
        git
    };
    let is_inside = git(&["rev-parse", "--git-dir"]).stderr(Stdio::null()).status().map(|s| s.success());

    if is_inside.is_ok_and(|is_inside| !is_inside) {
        // What `git` says if it fails is enough: the project is there.
        let _ = git(&["init", "--quiet"]).status();
    }
}

/// The folder of the project around this one, as a path from here: `""`, `..`.
pub fn root() -> Option<PathBuf> {
    let here = std::env::current_dir().ok()?;
    let up = here.ancestors().position(is_project)?;
    Some(std::iter::repeat_n("..", up).collect())
}

/// The file to take when a command got none: the project's `src/main.nz`, or the
/// `src/lib.nz` of a library, which has nothing to run.
pub fn main_file(verb: &str) -> Result<String, ExitCode> {
    let Some(root) = root() else { return Err(no_file(verb)) };
    let main = root.join("src/main.nz");
    let library = root.join("src/lib.nz");

    if !main.is_file() && library.is_file() {
        if matches!(verb, "check" | "fix" | "why") {
            return Ok(library.to_string_lossy().into_owned());
        }

        let help = "`nozomi check`, `nozomi fix` and `nozomi test` work here, and a program can use it as a package";
        eprintln!("error: this is a library, without a `{}` to {}\n   = help: {help}", main.display(), act(verb));
        return Err(ExitCode::FAILURE);
    }

    if !main.is_file() {
        eprintln!("error: there is no `{}`\n   = help: name a file, as in `nozomi {verb} file.nz`", main.display());
        return Err(ExitCode::FAILURE);
    }

    Ok(main.to_string_lossy().into_owned())
}

/// What a command does with a file.
fn act(verb: &str) -> &str {
    match verb {
        "fmt" => "format",
        "why" | "asm" => "look at",
        _ => verb,
    }
}

pub fn no_file(verb: &str) -> ExitCode {
    eprintln!(
        "error: there is no file to {}, and no `package.toml` here or above\n   \
         = help: name a file, as in `nozomi {verb} file.nz`, or start a project with `nozomi new <name>`",
        act(verb)
    );
    ExitCode::FAILURE
}

/// Is this file a program by its name, or by a first line like `#!/usr/bin/env nozomi`?
pub fn is_program(path: &str) -> bool {
    path.ends_with(".nz") || is_script(path)
}

fn is_script(path: &str) -> bool {
    let mut start = Vec::new();
    let is_read = fs::File::open(path).is_ok_and(|f| f.take(200).read_to_end(&mut start).is_ok());
    let first = start.split(|b| *b == b'\n').next().unwrap_or_default();
    let first = String::from_utf8_lossy(first);
    let mut words = first.strip_prefix("#!").unwrap_or_default().split_whitespace();
    is_read && words.any(|word| Path::new(word).file_name().is_some_and(|name| name == "nozomi"))
}

/// The program that `nozomi run` runs, and the arguments for its `main`. In a
/// project, a first argument names another program if it ends in `.nz` or is a script.
pub fn run_target(args: &[String]) -> Result<(String, &[String]), ExitCode> {
    match args.split_first() {
        Some((first, rest)) if is_program(first) || root().is_none() => Ok((first.clone(), rest)),
        first => {
            let main = main_file("run")?;
            let is_dashes = first.is_some_and(|(first, _)| first == "--");
            Ok((main, &args[is_dashes as usize..]))
        }
    }
}

/// The `.nz` files of the project, without those of a project inside it.
pub fn files(root: &Path) -> Vec<PathBuf> {
    let here = Path::new(".");
    let folder = if root.as_os_str().is_empty() { here } else { root };
    let files = source_files(folder).into_iter().filter(|f| f.extension().is_some_and(|e| e == "nz"));
    let files = files.map(|f| f.strip_prefix(here).map(Path::to_path_buf).unwrap_or(f));
    let is_own = |f: &PathBuf| {
        let inside = f.ancestors().skip(1).take_while(|folder| *folder != root);
        inside.into_iter().all(|folder| !folder.join("package.toml").is_file())
    };
    files.filter(is_own).collect()
}

/// Where `nozomi build` puts the program of a project: in `target`, under the
/// name in `package.toml`.
pub fn program_path(root: &Path, debug: bool) -> PathBuf {
    let manifest = fs::read_to_string(root.join("package.toml")).unwrap_or_default();
    let folder = std::env::current_dir().unwrap_or_default().join(root);
    let folder = folder.canonicalize().unwrap_or(folder);
    let name = package_name(&manifest).and_then(|name| Path::new(name).file_name());
    let name = name.or_else(|| folder.file_name()).unwrap_or("program".as_ref());
    root.join("target").join(if debug { "debug" } else { "release" }).join(name)
}

/// What `nozomi build` would call the program of this file.
pub fn program_name(file: &str) -> PathBuf {
    let project = root().filter(|root| root.join("src/main.nz") == Path::new(file));
    let program = project.map_or(Path::new(file).with_extension(""), |root| program_path(&root, false));
    program.file_name().map(PathBuf::from).unwrap_or(program)
}

/// What `nozomi build --c` calls the library of this file: `src/lib.nz` has the name of its package.
pub fn library_name(file: &str) -> String {
    let file = Path::new(file);
    let stem = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();

    if stem != "lib" {
        return stem;
    }

    let file = std::path::absolute(file).unwrap_or(file.into());
    let manifest = file.parent().filter(|src| src.ends_with("src")).map(|src| src.with_file_name("package.toml"));
    let manifest = manifest.and_then(|m| fs::read_to_string(m).ok()).unwrap_or_default();
    package_name(&manifest).map_or(stem, |name| name.replace('-', "_"))
}

fn package_name(manifest: &str) -> Option<&str> {
    let mut lines = manifest.lines().map(str::trim).skip_while(|line| !line.starts_with("[package]")).skip(1);
    lines.by_ref().take_while(|line| !line.starts_with('[')).find_map(|line| {
        let (key, value) = line.split_once('=')?;
        let value = value.trim().strip_prefix(['"', '\''])?;
        (key.trim() == "name").then(|| value.split(['"', '\'']).next())?
    })
}
