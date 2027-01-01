//! The plain languages among the rivals, each with only what it comes with.
//! `benches/x.rs`, `x.cpp`, `x.go` and `x.py` do the job of `benches/x.nz`.

use super::inputs::program;
use super::measure::{Program, Rival};
use super::{run, which};
use nozomi_compiler::toolchain::{self, Needs};
use std::path::{Path, PathBuf};
use std::process::Command;

/// `benches/x.rs` is built twice, and the faster one counts: joining it all with
/// LTO makes some programs faster and others slower.
const RUST: [(&str, &str, &[&str]); 2] =
    [("Rust", "rust", &[]), ("Rust (LTO)", "rust-lto", &["-Clto=fat", "-Ccodegen-units=1"])];
const RUST_FLAGS: [&str; 3] = ["--edition=2021", "-Copt-level=3", "-Cpanic=abort"];
const CPP_FLAGS: [&str; 3] = ["-std=c++20", "-O3", "-pthread"];
/// Python can then only import what it comes with.
const PYTHON_FLAGS: [&str; 2] = ["-I", "-S"];
const KINDS: [&str; 4] = ["rs", "cpp", "go", "py"];

pub fn is_plain(rival: &str) -> bool {
    matches!(rival, "Rust" | "Rust (LTO)" | "C++" | "Go" | "Python")
}

fn source(name: &str, kind: &str) -> PathBuf {
    PathBuf::from(format!("benches/{}.{kind}", program(name)))
}

/// Is there a plain language that does the same as this benchmark?
pub fn has_rival(name: &str) -> bool {
    KINDS.iter().any(|kind| source(name, kind).exists())
}

/// The same instruction set for all the compiled languages.
#[derive(Default)]
pub(super) struct Target {
    pub nozomi: &'static [&'static str],
    rust: &'static [&'static str],
    cpp: &'static [&'static str],
    go: &'static [(&'static str, &'static str)],
    pub libraries: &'static [(&'static str, &'static str)],
}

impl Target {
    pub fn for_arch(arch: &str) -> Result<Self, String> {
        match nozomi_compiler::release::cpu(arch, None) {
            None => Ok(Self::default()),
            Some("x86-64-v3") => Ok(Self {
                nozomi: &["--target-cpu=x86-64-v3"],
                rust: &["-Ctarget-cpu=x86-64-v3"],
                cpp: &["-march=x86-64-v3"],
                go: &[("GOAMD64", "v3")],
                libraries: &[("CARGO_ENCODED_RUSTFLAGS", "-Ctarget-cpu=x86-64-v3"), ("CXXFLAGS", "-march=x86-64-v3")],
            }),
            Some(cpu) => Err(format!("cannot compare programs: the rivals have no flags for `{cpu}`")),
        }
    }

    fn rust_flags(&self, flags: &[&'static str]) -> Vec<&'static str> {
        [&RUST_FLAGS[..], self.rust, flags].concat()
    }

    fn cpp_flags(&self) -> Vec<&'static str> {
        [&CPP_FLAGS[..], self.cpp].concat()
    }

    /// How each of them is built, for the report.
    pub fn built_with(&self) -> Vec<(&'static str, String)> {
        let with_env = |env: &[(&str, &str)], command: &str| {
            let prefix: String = env.iter().map(|(key, value)| format!("{key}={value} ")).collect();
            prefix + command
        };
        let rust = RUST.iter().map(|(name, _, flags)| (*name, format!("rustc {}", self.rust_flags(flags).join(" "))));
        let others = [
            ("C++", format!("c++ {}", self.cpp_flags().join(" "))),
            ("Go", with_env(self.go, "go build")),
            ("Python", format!("python3 {}", PYTHON_FLAGS.join(" "))),
        ];
        // The same flags as those of `Rust (LTO)`, in the `Cargo.toml` of the package.
        let tuned = ("Tuned Rust", with_env(self.libraries, "cargo build --release"));
        rust.chain(others).chain([tuned]).collect()
    }
}

/// Builds the rivals of a benchmark. The second list has the languages that aren't
/// installed.
pub fn rivals(target: &Target, name: &str, args: &[String], work: &Path) -> Result<(Vec<Rival>, Vec<String>), String> {
    let (mut rivals, mut missing) = (Vec::new(), Vec::new());
    let mut add = |library: &str, program: Program| rivals.push(Rival { library: library.into(), program });
    let failed = |language: &str| {
        let language = language.to_string();
        move |e: String| format!("the {language} doesn't build:\n{e}")
    };
    let [rust, cpp, go, python] = KINDS.map(|kind| Some(source(name, kind)).filter(|file| file.exists()));

    if let Some(file) = rust {
        let rustc = toolchain::find(Needs::Rustc)?;

        for (library, folder, flags) in RUST {
            let out = work.join(format!("{name}-{folder}"));
            run(rustc.rustc().args(target.rust_flags(flags)).arg("-o").arg(&out).arg(&file)).map_err(failed("Rust"))?;
            add(library, Program::built(out, args.to_vec()));
        }
    }

    if let Some(file) = cpp {
        match which("c++") {
            None => missing.push("C++".into()),
            Some(compiler) => {
                let out = work.join(format!("{name}-cpp"));
                run(Command::new(compiler).args(target.cpp_flags()).arg("-o").arg(&out).arg(&file))
                    .map_err(failed("C++"))?;
                add("C++", Program::built(out, args.to_vec()));
            }
        }
    }

    if let Some(file) = go {
        match which("go") {
            None => missing.push("Go".into()),
            Some(compiler) => {
                let out = work.join(format!("{name}-go"));
                run(Command::new(compiler).envs(target.go.iter().copied()).args(["build", "-o"]).arg(&out).arg(&file))
                    .map_err(failed("Go"))?;
                add("Go", Program::built(out, args.to_vec()));
            }
        }
    }

    if let Some(file) = python {
        match which("python3") {
            None => missing.push("Python".into()),
            Some(python) => {
                let file = file.to_str().ok_or("a name that isn't UTF-8")?;
                let start = PYTHON_FLAGS.iter().chain([&file]).map(|a| a.to_string());
                add("Python", Program::shared(python, start.chain(args.iter().cloned()).collect()));
            }
        }
    }

    Ok((rivals, missing))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What C++ programs need of the system to use the network.
    const SYSTEM: [&str; 4] = ["netinet/in.h", "netinet/tcp.h", "sys/socket.h", "unistd.h"];
    /// The modules that Python comes with, as far as a benchmark needs them.
    const PYTHON: [&str; 7] = ["asyncio", "collections", "json", "multiprocessing", "os", "pathlib", "sys"];

    /// The first thing in this source that the language doesn't come with.
    fn foreign(kind: &str, source: &str) -> Option<String> {
        let mut in_import = false;
        let mut is_foreign = |line: &str| {
            let word = |start: &str| {
                line.strip_prefix(start).map(|rest| rest.split([' ', ':', '.', ',', ';']).next().unwrap())
            };

            match kind {
                "rs" => word("use ").is_some_and(|name| name != "std") || line.starts_with("extern crate"),
                "nz" => line.starts_with("use Rust.") && !line.starts_with("use Rust.std."),
                "py" => word("import ").or(word("from ")).is_some_and(|name| !PYTHON.contains(&name)),
                "cpp" => line.strip_prefix("#include").is_some_and(|rest| {
                    let name = rest.trim().strip_prefix('<').and_then(|rest| rest.strip_suffix('>'));
                    name.is_none_or(|name| name.contains(['.', '/']) && !SYSTEM.contains(&name))
                }),
                _ => {
                    let starts = line.starts_with("import");
                    in_import = (in_import || line.starts_with("import (")) && line != ")";
                    let name = if starts || in_import { line.split('"').nth(1) } else { None };
                    // Only the address of a module has a dot before the first slash.
                    name.is_some_and(|name| name.split('/').next().unwrap().contains('.'))
                }
            }
        };
        source.lines().find(|line| is_foreign(line.trim())).map(String::from)
    }

    #[test]
    fn a_plain_rival_needs_nothing_that_its_language_lacks() {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../benches");
        let mut seen = 0;

        let files = [folder, concat!(env!("CARGO_MANIFEST_DIR"), "/../../benches/size")];

        for file in files.iter().flat_map(|folder| std::fs::read_dir(folder).unwrap()).map(|e| e.unwrap().path()) {
            let Some(kind) = file.extension().and_then(|e| e.to_str()) else { continue };

            if KINDS.contains(&kind) || kind == "nz" {
                let found = foreign(kind, &std::fs::read_to_string(&file).unwrap());
                assert_eq!(found, None, "{} may only use what its language comes with", file.display());
                seen += 1;
            }
        }

        assert!(seen > 100);
    }

    #[test]
    fn a_crate_a_module_and_a_package_are_foreign() {
        let foreign_lines = [
            ("rs", "use hashbrown::HashMap;"),
            ("nz", "use Rust.regex.Regex"),
            ("cpp", "#include <simdjson.h>"),
            ("cpp", "#include \"mine.hpp\""),
            ("cpp", "#include <boost/asio.hpp>"),
            ("go", "import \"github.com/tidwall/gjson\""),
            ("go", "import (\n\t\"fmt\"\n\tj \"github.com/tidwall/gjson\"\n)"),
            ("py", "import numpy as np"),
            ("py", "from orjson import loads"),
        ];
        let own_lines = [
            ("rs", "use std::io::{self, Write};"),
            ("nz", "use Nozomi.Heap"),
            ("cpp", "#include <vector>"),
            ("go", "import (\n\t\"encoding/json\"\n)\n\nvar site = \"a.b/c\""),
            ("py", "import json"),
        ];
        assert!(foreign_lines.iter().all(|(kind, line)| foreign(kind, line).is_some()));
        assert!(own_lines.iter().all(|(kind, line)| foreign(kind, line).is_none()));
    }
}
