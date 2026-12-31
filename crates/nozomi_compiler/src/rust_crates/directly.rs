//! `rustdoc` for a crate that `cargo build` compiled, with the crates it uses as they are.
//! `cargo doc` would check all of those again first.

use crate::json::{parse, Json};
use nozomi_syntax::table::{HashMap, New};
use std::path::{Path, PathBuf};
use std::process::Command;

/// What Cargo said about the packages and about its build of them.
pub struct Built {
    packages: HashMap<String, Json>,
    /// What each package uses.
    nodes: HashMap<String, Json>,
    artifacts: HashMap<String, Vec<Json>>,
    /// What the build script of a package said.
    scripts: HashMap<String, Vec<Json>>,
}

/// The variables that Cargo sets for `env!`, and where `cargo metadata` has them.
const VARIABLES: [(&str, &str); 10] = [
    ("CARGO_MANIFEST_PATH", "manifest_path"),
    ("CARGO_PKG_NAME", "name"),
    ("CARGO_PKG_VERSION", "version"),
    ("CARGO_PKG_DESCRIPTION", "description"),
    ("CARGO_PKG_HOMEPAGE", "homepage"),
    ("CARGO_PKG_REPOSITORY", "repository"),
    ("CARGO_PKG_LICENSE", "license"),
    ("CARGO_PKG_LICENSE_FILE", "license_file"),
    ("CARGO_PKG_RUST_VERSION", "rust_version"),
    ("CARGO_PKG_README", "readme"),
];

impl Built {
    pub fn read(metadata: &str, build: &str) -> Option<Built> {
        let data = parse(metadata)?;
        let by = |key: &str, all: &[Json]| -> HashMap<String, Json> {
            all.iter().filter_map(|x| Some((text(x, key).to_string(), x.clone()))).collect()
        };
        let packages = by("id", data.get("packages")?.items());
        let nodes = by("id", data.get("resolve")?.get("nodes")?.items());
        let (mut artifacts, mut scripts) = (HashMap::new(), HashMap::new());

        for message in build.lines().filter_map(parse) {
            let all: &mut HashMap<String, Vec<Json>> = match text(&message, "reason") {
                "compiler-artifact" if !is_script(&message) => &mut artifacts,
                "build-script-executed" => &mut scripts,
                _ => continue,
            };
            all.entry(text(&message, "package_id").to_string()).or_default().push(message);
        }

        Some(Built { packages, nodes, artifacts, scripts })
    }

    /// Has `rustdoc` write about this package to `out`. `None` if Cargo has to do it, as it isn't
    /// clear what this package was built with.
    pub fn rustdoc(&self, mut rustdoc: Command, id: &str, out: &Path) -> Option<Command> {
        let package = self.packages.get(id)?;
        let artifact = only(self.artifacts.get(id)?, false)?;
        let target = artifact.get("target")?;
        let name = text(target, "name").replace('-', "_");
        let folder = Path::new(text(package, "manifest_path")).parent()?;

        rustdoc.current_dir(folder).arg("--crate-name").arg(&name).arg(text(target, "src_path"));
        rustdoc.args(["--edition", text(target, "edition"), "--crate-version", text(package, "version")]);
        rustdoc.arg("-o").arg(out);

        for kind in strings(target, "crate_types") {
            rustdoc.args(["--crate-type", kind]);
        }

        for feature in strings(artifact, "features") {
            rustdoc.arg("--cfg").arg(format!("feature={feature:?}"));
        }

        if is_macros(artifact) {
            rustdoc.args(["--extern", "proc_macro"]);
        }

        for used in self.nodes.get(id)?.get("deps")?.items() {
            // Build scripts and tests have crates of their own, and one under `cfg(any())` is never
            // used: it only fixes a version.
            let is_used = |k: &Json| text(k, "kind").is_empty() && text(k, "target") != "cfg(any())";
            let is_used = used.get("dep_kinds")?.items().iter().any(is_used);

            // One for another platform isn't built.
            if let Some(built) = self.artifacts.get(text(used, "pkg")).filter(|_| is_used) {
                let file = library(only(built, is_macros(artifact))?)?;
                rustdoc.arg("--extern").arg(format!("{}={}", text(used, "name"), file.display()));
            }
        }

        let files = self.artifacts.values().flatten().flat_map(|a| strings(a, "filenames"));
        let mut folders: Vec<&Path> = files.filter_map(|file| Path::new(file).parent()).collect();
        folders.sort_unstable();
        folders.dedup();
        rustdoc.args(folders.iter().map(|folder| format!("-Ldependency={}", folder.display())));

        for (variable, key) in VARIABLES {
            rustdoc.env(variable, text(package, key));
        }

        let authors: Vec<&str> = strings(package, "authors").collect();
        let (numbers, pre) = text(package, "version").split_once('-').unwrap_or((text(package, "version"), ""));
        let mut numbers = numbers.split('+').next()?.split('.');
        rustdoc.env("CARGO_PKG_AUTHORS", authors.join(":")).env("CARGO_CRATE_NAME", &name);
        rustdoc.env("CARGO_MANIFEST_DIR", folder).env("CARGO_PKG_VERSION_PRE", pre.split('+').next()?);

        for part in ["MAJOR", "MINOR", "PATCH"] {
            rustdoc.env(format!("CARGO_PKG_VERSION_{part}"), numbers.next()?);
        }

        if let Some([script, others @ ..]) = self.scripts.get(id).map(|all| &all[..]) {
            // It ran for a crate of macros too, and Cargo doesn't say which one is which.
            let is_same = |key: &str, a: &Json, b: &Json| strings(a, key).eq(strings(b, key));
            let same_features = self.artifacts[id].iter().all(|other| is_same("features", artifact, other));
            let env = script.get("env")?;
            let same_cfgs = others.iter().all(|o| is_same("cfgs", script, o) && o.get("env") == Some(env));

            if !others.is_empty() && !(same_features && same_cfgs) {
                return None;
            }

            rustdoc.env("OUT_DIR", text(script, "out_dir"));
            strings(script, "cfgs").for_each(|cfg| _ = rustdoc.args(["--cfg", cfg]));
            strings(script, "linked_paths").for_each(|path| _ = rustdoc.args(["-L", path]));

            for pair in env.items() {
                let [name, value] = pair.items() else { return None };
                rustdoc.env(name.str()?, value.str()?);
            }
        }

        Some(rustdoc)
    }
}

/// The build of a package for a program, or for a crate of macros, which has its own that aren't
/// optimized.
fn only(built: &[Json], for_macros: bool) -> Option<&Json> {
    let fits = |a: &&Json| {
        let level = a.get("profile").map_or("", |p| text(p, "opt_level"));
        is_macros(a) || (level == "3") != for_macros
    };
    let mut fitting = built.iter().filter(fits);
    fitting.next().filter(|_| fitting.next().is_none())
}

/// Its file.
fn library(artifact: &Json) -> Option<PathBuf> {
    let wanted = if is_macros(artifact) { std::env::consts::DLL_EXTENSION } else { "rlib" };
    strings(artifact, "filenames").map(PathBuf::from).find(|file| file.extension().is_some_and(|e| e == wanted))
}

fn is_macros(artifact: &Json) -> bool {
    artifact.get("target").is_some_and(|t| strings(t, "kind").any(|kind| kind == "proc-macro"))
}
fn is_script(artifact: &Json) -> bool {
    artifact.get("target").is_some_and(|t| strings(t, "kind").any(|kind| kind == "custom-build"))
}

fn text<'j>(json: &'j Json, key: &str) -> &'j str {
    json.get(key).and_then(Json::str).unwrap_or_default()
}
fn strings<'j>(json: &'j Json, key: &str) -> impl Iterator<Item = &'j str> {
    json.get(key).map(Json::items).unwrap_or_default().iter().filter_map(Json::str)
}
