//! `nozomi add`, `remove` and `update` change what a project needs, and `--locked` and
//! `--offline` keep a command from changing or fetching anything.

use crate::project;
use nozomi_compiler::packages::{Changes, Place, Problem, Project, LOCKED, OFFLINE};
use std::path::Path;
use std::process::ExitCode;
use std::sync::atomic::Ordering::Relaxed;

pub fn is_flag(arg: &String) -> bool {
    arg == "--locked" || arg == "--offline"
}
pub fn set(flags: &[String]) {
    let has = |flag: &str| flags.iter().any(|f| f == flag);
    LOCKED.store(has("--locked"), Relaxed);
    OFFLINE.store(has("--offline"), Relaxed);
}
pub fn is_offline() -> bool {
    OFFLINE.load(Relaxed)
}

const ADD: &str = "\
usage:
nozomi add <crate>                      a Rust crate, such as `regex` or `regex@1.10`:
                                        --features <a,b> turns on parts of it
nozomi add [name] --path <folder>       a package in a folder
nozomi add [name] --git <address>       a package in a Git repository: --tag <tag>,
                                        --branch <branch> or --rev <commit> says which";

pub fn add(args: &[String]) -> ExitCode {
    let (mut name, mut path, mut git, mut wanted, mut features) = (None, None, None, None, None);
    let mut it = args.iter().flat_map(|a| match a.split_once('=').filter(|_| a.starts_with("--")) {
        Some((flag, value)) => vec![flag, value],
        None => vec![a.as_str()],
    });

    while let Some(arg) = it.next() {
        let place = match arg {
            "--path" => &mut path,
            "--git" => &mut git,
            "--tag" | "--branch" | "--rev" => &mut wanted,
            "--features" => &mut features,
            _ if arg.starts_with('-') => return usage(ADD),
            _ => &mut name,
        };

        if place.is_some() {
            return crate::refused(match arg {
                "--path" | "--git" => "a package is in one place: add one after the other",
                "--features" => "write all features in one: `--features derive,env`",
                _ if arg.starts_with('-') => "a package can have only one of `--tag`, `--branch` and `--rev`",
                _ => "`nozomi add` takes one name: add one after the other",
            });
        }

        let value = if arg.starts_with('-') { it.next() } else { Some(arg) };
        let Some(value) = value.filter(|v| !v.is_empty()) else { return usage(ADD) };
        *place = Some(if matches!(arg, "--tag" | "--branch" | "--rev") {
            format!("{} {value}", &arg[2..])
        } else {
            value.to_string()
        });
    }

    if wanted.is_some() && git.is_none() {
        return crate::refused("`--tag`, `--branch` and `--rev` are for a package with `--git`");
    }

    if features.is_some() && (path.is_some() || git.is_some()) {
        return crate::refused("`--features` is for a Rust crate");
    }

    let (name, place) = match (&name, &path, &git) {
        (Some(name), None, None) => (None, Place::Crate(name, features.as_deref().unwrap_or(""))),
        (name, Some(path), None) => (name.as_deref(), Place::Folder(Path::new(path))),
        (name, None, Some(url)) => (name.as_deref(), Place::Git(url, wanted.as_deref().unwrap_or(""))),
        (_, Some(_), Some(_)) => return crate::refused("a package is in one place: `--path` or `--git`"),
        _ => return usage(ADD),
    };

    let is_crate =
        |names: &[&str]| matches!(place, Place::Crate(c, _) if names.contains(&c.split('@').next().unwrap_or(c)));
    let (has_own, is_for_web) = (is_crate(&["http"]), is_crate(OF_THE_WEB));

    change("add", |project| {
        let (line, table, changes) = project.add(name, place).map_err(|(message, help)| {
            let own = || format!("for requests on the web, Nozomi has the package `http`: `{HTTP}`");
            (message, if is_for_web { Some(own()) } else { help })
        })?;
        let own = match has_own {
            true => format!("\nNozomi has a package `http` of its own: `nozomi remove http`, and then `{HTTP}`"),
            false => String::new(),
        };
        Ok(format!("added `{line}` to `[{}]` in `package.toml`{}{own}", table.name(), in_short(&changes)))
    })
}

const HTTP: &str = "nozomi add http --git https://github.com/nozomi-lang/nozomi";

/// What other languages have for it.
const OF_THE_WEB: &[&str] = &["requests", "httpx", "urllib", "urllib3", "axios", "fetch", "node-fetch"];

pub fn remove(args: &[String]) -> ExitCode {
    let [name] = args else { return usage("usage: nozomi remove <name>") };

    change("remove", |project| {
        let (table, changes) = project.remove(name)?;
        Ok(format!("removed `{name}` from `[{}]` in `package.toml`{}", table.name(), in_short(&changes)))
    })
}

pub fn update(args: &[String]) -> ExitCode {
    let name = match args {
        [] => None,
        [name] if !name.starts_with('-') => Some(name.as_str()),
        _ => return usage("usage: nozomi update [name]"),
    };

    change("update", |project| {
        let changes = project.update(name)?;
        let other = changes.other.iter().map(|(name, old, new)| format!("`{name}`: {old} is now {new}"));
        let new = changes.new.iter().map(|(name, version)| format!("`{name}`: {version} is new"));
        let gone = changes.gone.iter().map(|(name, version)| format!("`{name}`: {version} is gone"));
        let lines: Vec<String> = other.chain(new).chain(gone).collect();

        Ok(match (lines.is_empty(), name) {
            (false, _) => lines.join("\n"),
            (true, Some(name)) => format!("`{name}` is up to date"),
            (true, None) => "everything is up to date".into(),
        })
    })
}

/// How much is different in `package.lock`.
fn in_short(changes: &Changes) -> String {
    let counts = [(changes.new.len(), "new"), (changes.other.len(), "changed"), (changes.gone.len(), "gone")];
    let parts: Vec<String> = counts.iter().filter(|(n, _)| *n > 0).map(|(n, what)| format!("{n} {what}")).collect();

    match parts.is_empty() {
        true => String::new(),
        false => format!(" (`package.lock`: {})", parts.join(", ")),
    }
}

fn usage(text: &str) -> ExitCode {
    eprintln!("{text}");
    ExitCode::FAILURE
}

/// Changes the project around this folder, and prints what it did.
fn change(verb: &str, act: impl FnOnce(&Project) -> Result<String, Problem>) -> ExitCode {
    let Some(root) = project::root() else {
        let help = "`nozomi new <name>` starts a project, and `nozomi init` makes one of this folder";
        return failed((format!("there is no `package.toml` here or above, so nothing to {verb}"), Some(help.into())));
    };

    let folder = if root.as_os_str().is_empty() { Path::new(".") } else { &root };

    match Project::open(folder).and_then(|project| act(&project)) {
        Ok(text) => {
            println!("{text}");
            ExitCode::SUCCESS
        }
        Err(problem) => failed(problem),
    }
}

fn failed((message, help): Problem) -> ExitCode {
    let help = help.map_or(String::new(), |help| format!("\n   = help: {help}"));
    crate::refused(&(message + &help))
}
