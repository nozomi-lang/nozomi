//! Random programs with the values of a Rust crate, which nothing can interpret. So each one is
//! compared with the same program whose types are written in Nozomi.
//!
//! It finds a program that `check` accepts and `rustc` refuses, and a copy that is changed instead
//! of the value. The environment variables are those of `random_programs`, but `NOZOMI_FUZZ_SHOW`
//! shows the programs that `check` only accepts without the crate, or only with it.

mod common;

use common::gen::shrink_source;
use common::programs::{format_build_error, refused, run_binary};
use common::{install_panic_hook, pages, run_catching, setting, Rng};
use nozomi_compiler::build::{build, check, BuildError};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const FUNCTIONS: usize = 20;
const LIMIT: Duration = Duration::from_secs(300);
const RUN_LIMIT: Duration = Duration::from_secs(20);

/// With the crate, and with the types in Nozomi.
const PRELUDES: [&str; 2] = [pages::WITH_CRATE, pages::IN_NOZOMI];

type Functions = Vec<[String; 2]>;

fn program(functions: &Functions, version: usize, which: &[usize]) -> String {
    let mut out = format!("{}{}", PRELUDES[version], pages::PRELUDE);
    which.iter().for_each(|&i| out.push_str(&functions[i][version]));
    out.push_str("let main (which: u32) =\n  match which with\n");
    which.iter().for_each(|i| writeln!(out, "    | {i} -> f{i}").unwrap());
    out + "    | _ -> ()\n"
}

/// A package whose crates stay there, so that they are built once.
fn package() -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap();
    let (folder, shapes) = (root.join("target/random-pages"), root.join("tests/rust-crates/shapes"));
    std::fs::create_dir_all(&folder).unwrap();
    let listed = format!("[package]\nname = \"pages\"\n\n[rust]\nshapes = {{ path = {shapes:?} }}\n");
    std::fs::write(folder.join("package.toml"), listed).unwrap();
    folder
}

struct Tried {
    folder: PathBuf,
    accepted: usize,
}

impl Tried {
    fn path(&self) -> String {
        self.folder.join("main.nz").to_string_lossy().into_owned()
    }
    fn check(&self, source: &str) -> Result<(), BuildError> {
        let (path, text) = (self.path(), source.to_string());
        std::fs::write(&path, source).unwrap();
        let checked = run_catching("check".into(), LIMIT, move || check(&path, &text).map(|_| ()));
        checked.unwrap_or_else(|_| panic!("`check` never ends for\n{source}")).unwrap_or_else(|(at, why)| {
            panic!("`check` panics at {at}: {why}\n{source}");
        })
    }
    /// The program, or what `rustc` says about it.
    fn build(&self, source: &str) -> Result<PathBuf, String> {
        let (path, text, folder) = (self.path(), source.to_string(), self.folder.clone());
        std::fs::write(&path, source).unwrap();
        let bin = folder.join("program");
        let to = bin.clone();
        let built = run_catching("build".into(), LIMIT, move || build(&path, &text, &folder, &to, false));

        match built {
            Ok(Ok(Ok(_))) => Ok(bin),
            Ok(Ok(Err(e))) => Err(format_build_error(e)),
            Ok(Err((at, why))) => Err(format!("a panic at {at}: {why}")),
            Err(()) => Err("it never ends".into()),
        }
    }

    /// Those functions that `check` accepts. The errors of one step hide those of the next, so it
    /// looks again.
    fn accepted(&self, functions: &Functions, version: usize) -> Vec<usize> {
        let mut left: Vec<usize> = (0..functions.len()).collect();

        loop {
            let source = program(functions, version, &left);
            let Err(e) = self.check(&source) else { return left };
            let BuildError::Program(errors, sources) = e else { panic!("{}", format_build_error(e)) };
            let bad = refused(&source, &errors, &sources);
            assert!(!bad.is_empty(), "an error outside of the functions: {}\n{source}", errors[0].message);

            if std::env::var("NOZOMI_FUZZ_SHOW").is_ok() {
                for e in &errors {
                    let place = sources.place(&e.span);
                    let line = place.split(':').nth(1).and_then(|n| source.lines().nth(n.parse::<usize>().ok()? - 1));
                    eprintln!("  {version} {}: {}\n    {}", e.code, e.message, line.unwrap_or_default());
                }
            }

            left.retain(|i| !bad.contains(i));
        }
    }

    /// What is wrong with these functions, and with which one.
    fn find(&mut self, seed: u64) -> Option<String> {
        let mut rng = Rng::from_seed(seed);
        let functions: Functions = (0..FUNCTIONS).map(|i| pages::function(&mut rng, &format!("f{i}"))).collect();
        let [with, without] = [0, 1].map(|version| self.accepted(&functions, version));
        self.accepted += with.len();

        if std::env::var("NOZOMI_FUZZ_SHOW").is_ok() {
            for i in (0..FUNCTIONS).filter(|i| with.contains(i) != without.contains(i)) {
                let how = if with.contains(&i) { "only with" } else { "only without" };
                eprintln!("=== accepted {how} the crate, seed {seed}\n{}", functions[i][0]);
            }
        }

        let bin = match self.build(&program(&functions, 0, &with)) {
            Ok(bin) => bin,
            Err(why) => return Some(self.shortest(&functions, 0, &with, &why)),
        };
        let both: Vec<usize> = with.into_iter().filter(|i| without.contains(i)).collect();
        let run = |bin: &Path, i: usize| run_binary(bin, &[i.to_string()], RUN_LIMIT).map(|(code, out, _)| (code, out));
        let said: Vec<_> = both.iter().map(|&i| run(&bin, i)).collect();

        let bin = match self.build(&program(&functions, 1, &both)) {
            Ok(bin) => bin,
            Err(why) => return Some(self.shortest(&functions, 1, &both, &why)),
        };
        let (i, with) = both.iter().zip(said).find(|(&i, said)| run(&bin, i) != *said)?;
        Some(format!("with the crate: {with:?}\nwithout: {:?}\n{}", run(&bin, *i), program(&functions, 0, &[*i])))
    }

    /// A short program that `check` accepts and that doesn't build.
    fn shortest(&self, functions: &Functions, version: usize, which: &[usize], why: &str) -> String {
        let alone = which.iter().map(|&i| program(functions, version, &[i])).find(|one| self.build(one).is_err());
        let Some(source) = alone else { return format!("{why}\n{}", program(functions, version, which)) };
        let source = shrink_source(source, Duration::from_secs(60), true, |one| {
            self.check(one).is_ok() && self.build(one).is_err()
        });
        format!("{}\n{source}", self.build(&source).err().unwrap_or_default())
    }
}

#[test]
fn values_of_a_crate_are_what_the_same_ones_of_nozomi_are() {
    install_panic_hook();
    let first = setting("NOZOMI_FUZZ_SEED").unwrap_or(1);
    let count = setting("NOZOMI_FUZZ_BATCHES").unwrap_or(1);
    let seconds = setting("NOZOMI_FUZZ_SECONDS");
    let mut tried = Tried { folder: package(), accepted: 0 };
    let (started, mut seed, mut found) = (Instant::now(), first, Vec::new());

    while seconds.map_or(seed < first + count, |n| started.elapsed().as_secs() < n) {
        if let Some(why) = tried.find(seed) {
            eprintln!("=== seed {seed}\n{why}");
            found.push(why);

            if std::env::var("NOZOMI_FUZZ_CONTINUE").is_err() {
                break;
            }
        }

        seed += 1;
    }

    let _ = std::panic::take_hook();
    let all = (seed - first).max(1) as usize * FUNCTIONS;
    eprintln!("{} of {all} functions were accepted, {} finds, {:?}", tried.accepted, found.len(), started.elapsed());
    assert!(found.is_empty(), "{}", found.join("\n\n"));
    assert!(tried.accepted * 4 >= all, "too few are right: {} of {all}", tried.accepted);
}
