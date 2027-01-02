//! `nozomi add`, `remove` and `update`: changes of `package.toml` and `package.lock`.
//!
//! Everything is worked out before anything is written. So a package that can't be found
//! changes nothing.

use super::manifest::{entries, with, without, Table};
use super::{
    dependencies, last_part, libraries, lock_of_cargo, named, names, shown, source, with_cargo, Lock, Locked, Packages,
    Problem, Source,
};
use crate::export::way;
use crate::rust_crates::{line_for, new_lock, Newer};
use std::fs::{self, File};
use std::path::{Path, PathBuf};

/// Where a new package is.
pub enum Place<'a> {
    /// `regex`, or `regex@1.10`, and its features: `derive,env`, or nothing.
    Crate(&'a str, &'a str),
    /// A folder, as a path from here.
    Folder(&'a Path),
    /// An address, and `tag v1`, `branch main`, `rev 1f3a…` or nothing.
    Git(&'a str, &'a str),
}

/// A `package.toml` and its `package.lock`.
pub struct Project {
    folder: PathBuf,
    manifest: String,
    lock: String,
    /// Held while this changes something.
    _held: File,
}

/// A line of `package.lock`: a name, and its version or commit.
type Version = (String, String);

/// What is different in `package.lock`.
#[derive(Debug, Default, PartialEq)]
pub struct Changes {
    pub new: Vec<Version>,
    pub gone: Vec<Version>,
    /// The name, the old and the new version.
    pub other: Vec<(String, String, String)>,
}

impl Project {
    /// The project with its `package.toml` in this folder.
    pub fn open(folder: &Path) -> Result<Project, Problem> {
        let folder = folder.canonicalize().map_err(|e| (format!("cannot read `{}`: {e}", shown(folder)), None))?;
        let work = folder.join("target/nozomi/packages");
        let hold = || {
            fs::create_dir_all(&work)?;
            let held = File::create(folder.join("target/nozomi/lock"))?;
            held.lock()?;
            Ok(held)
        };
        let held = hold().map_err(|e: std::io::Error| (format!("cannot write to `{}`: {e}", shown(&work)), None))?;
        let file = folder.join("package.toml");
        let manifest = fs::read_to_string(&file).map_err(|e| (format!("cannot read `{}`: {e}", shown(&file)), None))?;
        let lock = fs::read_to_string(folder.join("package.lock")).unwrap_or_default();
        Ok(Project { folder, manifest, lock, _held: held })
    }

    /// Adds a package or a Rust crate. Gives its new line, the table that has it, and what
    /// is different in `package.lock`.
    pub fn add(&self, name: Option<&str>, place: Place) -> Result<(String, Table, Changes), Problem> {
        let mut lock = Lock::read(&self.lock);
        let (table, line) = match &place {
            Place::Crate(wanted, features) => {
                let name = wanted.split('@').next().unwrap_or(wanted);
                let is_allowed = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';

                if name.is_empty() || !name.chars().all(is_allowed) {
                    let help = "a folder needs `--path` before it, and a Git repository `--git`";
                    return Err((format!("`{name}` can't be the name of a Rust crate"), Some(help.into())));
                }

                self.is_free(Table::Crates, name)?;
                (Table::Crates, line_for(&self.folder.join("target/nozomi/packages"), wanted, features)?)
            }
            Place::Folder(folder) => {
                let to =
                    folder.canonicalize().map_err(|_| (format!("there is no folder `{}`", folder.display()), None))?;
                let way = way(&self.folder, &to);
                // A folder with a `Cargo.toml` and no `package.toml` is a Rust crate.
                let is_crate = !to.join("package.toml").is_file() && to.join("Cargo.toml").is_file();
                let name = match (name, is_crate) {
                    (Some(name), _) => name.to_string(),
                    (None, true) => crate_name_in(&to, &way)?,
                    (None, false) => name_in(&to, &way)?,
                };
                source(&name, &vec![("path".into(), way.clone())]).map_err(|e| (e, None))?;
                if is_crate {
                    (Table::Crates, format!("{name} = {{ path = {} }}", quoted(&way)?))
                } else {
                    // Without a library, it is a program: others can use nothing of it.
                    if !to.join("src/lib.nz").is_file() {
                        let message =
                            format!("`{way}` has no `src/lib.nz`, so `{name}` is a program, not a package for others");
                        return Err((message, None));
                    }
                    (Table::Packages, format!("{name} = {{ path = {} }}", quoted(&way)?))
                }
            }
            Place::Git(url, wanted) => {
                if let Some(name) = name {
                    source(name, &vec![("git".into(), url.to_string())]).map_err(|e| (e, None))?;
                }
                let repository = lock.fetch(name.unwrap_or_else(|| last_part(url)), url, wanted)?;
                let name = match name {
                    Some(name) => name.to_string(),
                    None => name_at_top(&repository, url)?,
                };
                // Without a library, it is a program: others can use nothing of it.
                if !named(&repository, &name, url)?.join("src/lib.nz").is_file() {
                    let message = format!(
                        "`{url}` has no `src/lib.nz` for `{name}`, so it is a program, not a package for others"
                    );
                    return Err((message, None));
                }
                let version = match wanted.split_once(' ') {
                    Some((key, value)) => format!(", {key} = {}", quoted(value)?),
                    None => String::new(),
                };
                (Table::Packages, format!("{name} = {{ git = {}{version} }}", quoted(url)?))
            }
        };

        self.is_free(table, line.split('=').next().unwrap_or_default().trim())?;
        let changes = self.change(&with(&self.manifest, table, &line), lock, Newer::None)?;
        Ok((line, table, changes))
    }

    /// Removes what has this name. Gives the table that had it.
    pub fn remove(&self, name: &str) -> Result<(Table, Changes), Problem> {
        let all = entries(&self.manifest);
        let has = |table: &Table| all.iter().any(|e| e.table == *table && e.name == name);
        let tables: Vec<Table> = [Table::Packages, Table::Crates].into_iter().filter(has).collect();

        let table = match tables.as_slice() {
            [table] => *table,
            [] => return Err(self.not_listed(name)),
            _ => {
                let help = "remove one of the two lines yourself".to_string();
                return Err((format!("`{name}` is a package and a Rust crate in `package.toml`"), Some(help)));
            }
        };

        let manifest = without(&self.manifest, table, name);
        Ok((table, self.change(&manifest, Lock::read(&self.lock), Newer::None)?))
    }

    /// Looks for newer commits and versions, of everything or of what has this name.
    pub fn update(&self, name: Option<&str>) -> Result<Changes, Problem> {
        let mut lock = Lock::read(&self.lock);
        let Some(name) = name else {
            lock.old.clear();
            return self.change(&self.manifest, lock, Newer::All);
        };

        let found = Packages::with(&self.folder, Some(&self.manifest), Lock::read(&self.lock))?;
        let listed = found.all.iter().flat_map(|p| dependencies(&p.manifest).unwrap_or_default());
        let sources: Vec<Source> = listed.filter(|(n, _)| n == name).filter_map(|(n, k)| source(&n, &k).ok()).collect();
        // `regex@1.10.0` is one of several versions.
        let is_crate = crates_in(&self.lock).iter().any(|(n, _)| Some(&**n) == name.split('@').next());

        for source in &sources {
            match source {
                Source::Git(url, wanted) => lock.old.retain(|l| (&l.git, &l.wanted) != (url, wanted)),
                Source::Folder(folder) if !is_crate => {
                    return Err((
                        format!("`{name}` is in the folder `{folder}`: a program always uses it as it is there"),
                        None,
                    ))
                }
                Source::Folder(_) => {}
            }
        }

        let is_listed = entries(&self.manifest).iter().any(|e| e.table == Table::Crates && e.name == name);

        if sources.is_empty() && !is_crate && !is_listed {
            return Err(self.not_listed(name));
        }

        let changes = self.change(&self.manifest, lock, if is_crate { Newer::Of(name) } else { Newer::None })?;

        if sources.is_empty() && !is_crate && changes == Changes::default() {
            let help = "a crate that is listed under another name is updated by its own".to_string();
            return Err((format!("`package.lock` has no crate `{name}`"), Some(help)));
        }

        Ok(changes)
    }

    fn is_free(&self, table: Table, name: &str) -> Result<(), Problem> {
        if !entries(&self.manifest).iter().any(|e| e.table == table && e.name == name) {
            return Ok(());
        }

        let help = format!("change its line there, or `nozomi remove {name}` first");
        Err((format!("`[{}]` in `package.toml` has `{name}` already", table.name()), Some(help)))
    }
    fn not_listed(&self, name: &str) -> Problem {
        let mut names: Vec<String> = entries(&self.manifest).into_iter().map(|e| format!("`{}`", e.name)).collect();
        names.dedup();
        let help = (!names.is_empty()).then(|| format!("it lists {}", names.join(", ")));
        (format!("`package.toml` lists no `{name}`"), help)
    }

    /// Writes the new manifest, and the `package.lock` that goes with it.
    fn change(&self, manifest: &str, lock: Lock, newer: Newer) -> Result<Changes, Problem> {
        let found = Packages::with(&self.folder, Some(manifest), lock)?;
        let work = self.folder.join("target/nozomi/packages");
        let old = lock_of_cargo(&self.lock);
        let cargo = new_lock(&work, (manifest, &self.folder), &found.others(), old, newer)?;
        let lock = with_cargo(&found.lock.write(""), &cargo);

        self.replace("package.lock", &self.lock, &lock)?;
        self.replace("package.toml", &self.manifest, manifest).inspect_err(|_| {
            let _ = self.replace("package.lock", &lock, &self.lock);
        })?;
        Ok(changes(&self.lock, &lock))
    }
    /// The file has either the old text or the new one, also if the computer stops now.
    fn replace(&self, name: &str, old: &str, new: &str) -> Result<(), Problem> {
        let file = self.folder.join(name);
        let part = self.folder.join(format!(".{name}.new"));
        let done = match new {
            _ if new == old => Ok(()),
            "" if name == "package.lock" => fs::remove_file(&file),
            _ => fs::write(&part, new).and_then(|_| fs::rename(&part, &file)).inspect_err(|_| {
                let _ = fs::remove_file(&part);
            }),
        };
        done.map_err(|e| (format!("cannot write `{}`: {e}", shown(&file)), None))
    }
}

/// The name that a package gives itself.
fn name_in(folder: &Path, place: &str) -> Result<String, Problem> {
    let Ok(manifest) = fs::read_to_string(folder.join("package.toml")) else {
        let is_crate = folder.join("Cargo.toml").is_file();
        let help = format!("it is a Rust crate: write its name and `{{ path = \"{place}\" }}` under `[rust]`");
        return Err((format!("there is no `package.toml` in `{place}`"), is_crate.then_some(help)));
    };
    crate::rust_crates::name_in(&manifest).ok_or_else(|| {
        let help = "say one before it, as in `nozomi add shop --path ../shop`";
        (format!("the `package.toml` in `{place}` has no `name`"), Some(help.into()))
    })
}
/// The name that a Rust crate gives itself in its `Cargo.toml`.
fn crate_name_in(folder: &Path, place: &str) -> Result<String, Problem> {
    let manifest = fs::read_to_string(folder.join("Cargo.toml")).unwrap_or_default();
    crate::rust_crates::name_in(&manifest).ok_or_else(|| {
        let help = "say one before it, as in `nozomi add core --path ../core`";
        (format!("the `Cargo.toml` in `{place}` has no `name`"), Some(help.into()))
    })
}
/// The name of the package that a repository is, if it is one.
fn name_at_top(repository: &Path, url: &str) -> Result<String, Problem> {
    let all = if repository.join("package.toml").is_file() { Vec::new() } else { libraries(repository) };
    let Some((one, _)) = all.first() else { return name_in(repository, url) };
    let help = format!("say which of its packages, as in `nozomi add {one} --git …`: {}", names(&all));
    Err((format!("`{url}` has no `package.toml` at the top"), Some(help)))
}
fn quoted(text: &str) -> Result<String, Problem> {
    match text.contains(['"', '\\', '\n']) {
        true => Err((format!("`{text}` can't be written in `package.toml`"), None)),
        false => Ok(format!("\"{text}\"")),
    }
}

// ------------------------------------------------------------- What is different

/// The Rust crates in a `package.lock`, without the package that we make for Cargo.
fn crates_in(lock: &str) -> Vec<Version> {
    let one = |part: &str| {
        let get = |key: &str| {
            let line = part.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix(" = \""))?;
            line.strip_suffix('"').map(String::from)
        };
        let commit = get("source").filter(|s| s.starts_with("git+")).and_then(|s| Some(short(s.split_once('#')?.1)));
        let version = get("version")?;
        Some((get("name")?, commit.map_or(version.clone(), |c| format!("{version} ({c})"))))
    };
    let parts = lock_of_cargo(lock).split("[[package]]").skip(1);
    parts.filter_map(one).filter(|(name, _)| name != "nozomi-crates").collect()
}
fn packages_in(lock: &str) -> Vec<Version> {
    let one = |l: Locked| (last_part(&l.git).to_string(), short(&l.rev));
    Lock::read(lock).old.into_iter().map(one).collect()
}
fn short(commit: &str) -> String {
    commit.chars().take(7).collect()
}

fn changes(old: &str, new: &str) -> Changes {
    let mut all = Changes::default();

    for (old, new) in [(packages_in(old), packages_in(new)), (crates_in(old), crates_in(new))] {
        let mut gone: Vec<Version> = old.iter().filter(|x| !new.contains(x)).cloned().collect();

        for (name, version) in new.into_iter().filter(|x| !old.contains(x)) {
            match gone.iter().position(|(n, _)| *n == name) {
                Some(at) => all.other.push((name, gone.remove(at).1, version)),
                None => all.new.push((name, version)),
            }
        }

        all.gone.extend(gone);
    }

    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lock_says_what_is_different() {
        let krate = |name: &str, version: &str| format!("[[package]]\nname = \"{name}\"\nversion = \"{version}\"\n\n");
        let git = |url: &str, rev: &str| {
            format!("[[nozomi]]\ngit = \"{url}\"\nwanted = \"\"\nrev = \"{}\"\n", rev.repeat(40))
        };
        let words = "https://x.org/words.git";
        let old = krate("a", "1.0.0") + &krate("b", "1.0.0") + &krate("b", "2.0.0") + &krate("nozomi-crates", "0.0.0");
        let new = krate("a", "1.1.0") + &krate("b", "2.0.0") + &krate("c", "0.1.0");
        let found = changes(&(old + &git(words, "1")), &(new + &git(words, "2")));
        let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(found.new, [pair("c", "0.1.0")]);
        assert_eq!(found.gone, [pair("b", "1.0.0")]);
        let other = [("words", "1111111", "2222222"), ("a", "1.0.0", "1.1.0")];
        assert_eq!(found.other, other.map(|(a, b, c)| (a.to_string(), b.to_string(), c.to_string())));
    }

    #[test]
    fn a_way_is_as_short_as_it_can_be() {
        let way = |a: &str, b: &str| way(Path::new(a), Path::new(b));
        assert_eq!(way("/a/app", "/a/shop"), "../shop");
        assert_eq!(way("/a/app", "/a/app/parts/shop"), "parts/shop");
        assert_eq!(way("/a/b/app", "/c"), "../../../c");
    }

    #[test]
    fn an_address_ends_with_a_name() {
        for url in ["https://x.org/a/words.git", "git@x.org:a/words", "/a/words/", "ssh://x.org/words"] {
            assert_eq!(last_part(url), "words");
        }
    }
}
