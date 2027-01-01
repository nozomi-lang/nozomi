//! The C libraries that a program uses: `extern "sqlite3" as Sqlite` in its code, and `[c]` in
//! `package.toml`, which says where they are.

use crate::ast::Span;
use crate::packages::{shown, table, Given, Problem};
use std::path::{Path, PathBuf};
use std::process::Command;

/// The two that C itself comes with, so they need no line.
const ALWAYS: [&str; 2] = ["c", "m"];
const LINES: &str = "`sqlite3 = \"3.40\"` or `mine = { lib = \"mine\", path = \"lib\" }`";

#[derive(Debug, Clone, PartialEq)]
pub struct CLibrary {
    /// What stands after `extern`.
    pub name: String,
    /// The first line of its block.
    pub span: Span,
    place: Place,
    /// The version here, once `pkg-config` said it.
    pub version: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
enum Place {
    Always,
    /// `pkg-config` finds this version or a newer one.
    PkgConfig(String),
    /// `libmine.a` in a folder, or where the linker looks by itself.
    File {
        lib: String,
        folder: Option<PathBuf>,
    },
}

impl CLibrary {
    /// Does every program have it?
    pub fn is_always(name: &str) -> bool {
        ALWAYS.contains(&name)
    }

    /// The library with this name. `package` is the folder and the text of the `package.toml`
    /// that lists it.
    pub fn find(name: &str, span: &Span, package: Option<(&Path, &str)>) -> Result<CLibrary, Problem> {
        let library = |place| CLibrary { name: name.into(), span: span.clone(), place, version: None };

        if CLibrary::is_always(name) {
            return Ok(library(Place::Always));
        }

        let key = if is_bare(name) { name.into() } else { format!("{name:?}") };
        let line = format!("{key} = {{ lib = \"{name}\" }}");
        let Some((folder, manifest)) = package else {
            let message = format!("nothing says where the C library `{name}` is: this program has no `package.toml`");
            return Err((message, Some(format!("make one with `nozomi init`, and write `{line}` under `[c]`"))));
        };
        let wrong = |message: String| {
            (format!("`{}`: {message}", shown(&folder.join("package.toml"))), Some(format!("write {LINES}")))
        };
        let listed = table(manifest, "c").map_err(|(message, _)| wrong(message))?;

        let mut lines = listed.iter().filter(|(n, _)| n == name);

        match (lines.next(), lines.next()) {
            (Some(_), Some(_)) => {
                let message = format!("`package.toml` lists the C library `{name}` twice");
                Err((message, Some("remove one of the two".into())))
            }
            (Some((_, given)), None) => Ok(library(place(name, given, folder).map_err(wrong)?)),
            (None, _) => {
                let message = format!("`package.toml` doesn't say where the C library `{name}` is");
                let help = format!("write `{line}` under `[c]`, or `{key} = \"1.2\"` if `pkg-config` knows it");
                Err((message, Some(help)))
            }
        }
    }

    /// What `rustc` needs to link it.
    pub fn flags(&mut self) -> Result<Vec<String>, Problem> {
        match &self.place {
            Place::Always if self.name == "c" => Ok(Vec::new()),
            Place::Always => Ok(vec![format!("-l{}", self.name)]),
            Place::PkgConfig(version) => {
                let (here, flags) = pkg_config(&self.name, version)?;
                self.version = Some(here);
                Ok(flags)
            }
            Place::File { lib, folder: None } => Ok(vec![format!("-l{lib}")]),
            Place::File { lib, folder: Some(folder) } => {
                if self.files().is_empty() {
                    let message = format!("there is no C library `lib{lib}` in `{}`", shown(folder));
                    let help = format!("the `path` in `package.toml` is the folder with `lib{lib}.a` or a shared one");
                    return Err((message, Some(help)));
                }

                let folder = folder.display();
                // A shared library is looked for again when the program starts.
                Ok(vec![format!("-Lnative={folder}"), format!("-Clink-arg=-Wl,-rpath,{folder}"), format!("-l{lib}")])
            }
        }
    }

    /// Its files in the folder that `package.toml` names. When one changes, a program that uses
    /// it has to be linked again.
    pub fn files(&self) -> Vec<PathBuf> {
        let Place::File { lib, folder: Some(folder) } = &self.place else { return Vec::new() };
        let ends = ["a", "dylib", "so", "tbd"];
        ends.iter().map(|end| folder.join(format!("lib{lib}.{end}"))).filter(|file| file.is_file()).collect()
    }
}

/// Can it be the name of a line without quotes?
fn is_bare(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn place(name: &str, given: &Given, folder: &Path) -> Result<Place, String> {
    let keys = match given {
        Given::Text(version) if !version.is_empty() => return Ok(Place::PkgConfig(version.clone())),
        Given::Keys(keys) => keys,
        _ => return Err(format!("the line of `{name}` under `[c]` can't be read")),
    };

    if let Some((key, _)) = keys.iter().find(|(k, _)| !["lib", "path"].contains(&k.as_str())) {
        return Err(format!("`{key}` means nothing for the C library `{name}`"));
    }

    let get = |key: &str| keys.iter().find(|(k, _)| k == key).map(|(_, value)| value);
    let lib = get("lib").filter(|lib| !lib.is_empty()).ok_or(format!("the C library `{name}` needs a `lib`"))?;
    Ok(Place::File { lib: lib.clone(), folder: get("path").map(|path| folder.join(path)) })
}

/// Asks `pkg-config`, which knows where the C libraries of a system are, for the version of this
/// one and what `rustc` needs.
fn pkg_config(name: &str, version: &str) -> Result<(String, Vec<String>), Problem> {
    let ask = |args: &[&str]| -> Result<Option<String>, Problem> {
        let out = Command::new("pkg-config").args(args).arg("--").arg(name).output().map_err(|_| {
            let message = format!("`pkg-config` isn't installed, which finds the C library `{name}`");
            let help = format!("install it, or write `{name} = {{ lib = \"{name}\" }}` in `package.toml`");
            (message, Some(help))
        })?;
        Ok(out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string()))
    };
    let Some(here) = ask(&["--modversion"])? else {
        let message = format!("`pkg-config` doesn't know the C library `{name}`");
        let help =
            "install the library, with what is there to build programs: on Linux its package often ends in `-dev`";
        return Err((message, Some(help.into())));
    };

    if ask(&[&format!("--atleast-version={version}")])?.is_none() {
        let message = format!("the C library `{name}` is {here} here, and `package.toml` asks for {version} or newer");
        return Err((message, Some("install a newer one".into())));
    }

    let flags = ask(&["--libs"])?.map(|flags| for_rustc(&flags)).unwrap_or_default();
    Ok((here, flags))
}

/// `-L/opt/lib -lsqlite3 -framework Security`, as `rustc` takes them.
fn for_rustc(flags: &str) -> Vec<String> {
    let mut words = words(flags).into_iter();
    let mut all = Vec::new();

    while let Some(word) = words.next() {
        all.push(match (word.strip_prefix("-L"), word.strip_prefix("-l")) {
            (Some(folder), _) => format!("-Lnative={folder}"),
            // `-l:libz.a` is for the linker.
            (_, Some(lib)) if !lib.starts_with(':') => format!("-l{lib}"),
            _ if word == "-framework" => format!("-lframework={}", words.next().unwrap_or_default()),
            _ => format!("-Clink-arg={word}"),
        });
    }

    all
}

/// `pkg-config` writes a `\` before a space in a path.
fn words(line: &str) -> Vec<String> {
    let mut all = vec![String::new()];
    let mut chars = line.chars();

    while let Some(c) = chars.next() {
        match c {
            '\\' => all.last_mut().expect("it has one").extend(chars.next()),
            c if c.is_whitespace() => all.push(String::new()),
            c => all.last_mut().expect("it has one").push(c),
        }
    }

    all.retain(|word| !word.is_empty());
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    const MANIFEST: &str = "\
[package]
name = \"db\"

[c]
sqlite3 = \"3.40\" # the one of the system
z = { lib = \"z\" }
\"my.lib\" = { lib = \"mine\", 'path' = 'lib' }
\"glib-2.0\" = '2.70'
curses.lib = \"ncurses\"
curses.\"path\" = \"lib\"

[c.png]
lib = \"png16\"
";

    fn find(name: &str) -> Result<CLibrary, Problem> {
        CLibrary::find(name, &(0..0), Some((Path::new("/db"), MANIFEST)))
    }

    #[test]
    fn a_manifest_says_where_c_libraries_are() {
        let file = |lib: &str, folder: Option<&str>| Place::File { lib: lib.into(), folder: folder.map(PathBuf::from) };
        assert_eq!(find("sqlite3").unwrap().place, Place::PkgConfig("3.40".into()));
        assert_eq!(find("z").unwrap().place, file("z", None));
        assert_eq!(find("my.lib").unwrap().place, file("mine", Some("/db/lib")));
        assert_eq!(find("glib-2.0").unwrap().place, Place::PkgConfig("2.70".into()));
        assert_eq!(find("curses").unwrap().place, file("ncurses", Some("/db/lib")));
        assert_eq!(find("png").unwrap().place, file("png16", None));
        assert_eq!(find("c").unwrap().place, Place::Always);
        assert_eq!(find("z").unwrap().flags().unwrap(), ["-lz"]);
        assert_eq!(find("m").unwrap().flags().unwrap(), ["-lm"]);
    }

    #[test]
    fn a_library_without_a_line_is_an_error() {
        let (message, help) = find("curl").unwrap_err();
        assert!(message.contains("`curl`"), "{message}");
        assert!(help.unwrap().contains("`curl = { lib = \"curl\" }` under `[c]`"));
        assert!(CLibrary::find("curl", &(0..0), None).unwrap_err().1.unwrap().contains("nozomi init"));

        for (wrong, expected) in [
            ("z = 3", "the line of `z` under `[c]` can't be read"),
            ("z = \"\"", "the line of `z` under `[c]` can't be read"),
            ("z = { path = \"lib\" }", "the C library `z` needs a `lib`"),
            ("z = { lib = \"\" }", "the C library `z` needs a `lib`"),
            ("z = { lib = \"z\", version = \"1\" }", "`version` means nothing for the C library `z`"),
            ("z = { lib }", "the line of `z` can't be read"),
            ("z = { lib = \"z\"", "the line of `z` has no `}` at its end"),
            ("z \"1\"", "the line `z \"1\"` can't be read"),
            ("z = \"1\"\nz.lib = \"z\"", "the line `z.lib = \"z\"` can't be read"),
            ("z = \"1\"\n\"z\" = \"2\"", "lists the C library `z` twice"),
        ] {
            let manifest = format!("[c]\n{wrong}\n");
            let (message, _) = CLibrary::find("z", &(0..0), Some((Path::new(""), &manifest))).unwrap_err();
            assert!(message.contains(expected), "{wrong}: {message}");
        }
    }

    #[test]
    fn the_flags_of_pkg_config_are_for_rustc() {
        let flags = "-L/opt/my\\ lib -lsqlite3 -framework Security -pthread -l:libz.a";
        let expected = [
            "-Lnative=/opt/my lib",
            "-lsqlite3",
            "-lframework=Security",
            "-Clink-arg=-pthread",
            "-Clink-arg=-l:libz.a",
        ];
        assert_eq!(for_rustc(flags), expected);
    }
}
