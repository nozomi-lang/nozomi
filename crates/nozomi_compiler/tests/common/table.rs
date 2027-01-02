//! A table of generated cases: `check` refuses a case with the error that it should have, or
//! `nozomi run` and `nozomi build` print the same. All cases that are right are in a few programs.

use nozomi_compiler::build::{build, check, check_to_run, BuildError};
use nozomi_compiler::check::CheckError;
use nozomi_compiler::disk::{for_test, run_new, side_by_side};
use nozomi_compiler::eval::run_checked;
use nozomi_compiler::link::Sources;
use nozomi_compiler::world::Output;
use std::collections::BTreeMap;
use std::fmt::Write;
use std::path::Path;
use std::process::Command;

pub struct Case {
    pub name: String,
    /// The usual run takes one case of each group.
    pub group: String,
    pub outside: String,
    pub body: String,
    /// The error that it should have.
    pub refusal: Option<&'static str>,
    /// The same in Rust: what stands outside of its function, and in it.
    pub rust: Option<(String, String)>,
}

#[derive(Default)]
pub struct Table {
    /// The types and functions that the cases use.
    pub start: String,
    /// The same in Rust.
    pub rust: String,
    /// It has a type with an `impl Drop`, which `nozomi run` can't run by itself.
    pub has_drop: bool,
    /// The name of the folder to work in.
    pub folder: &'static str,
}

/// One case of each group, each time from another place in it.
pub fn some(all: Vec<Case>) -> Vec<Case> {
    let mut groups: BTreeMap<String, Vec<Case>> = BTreeMap::new();

    for case in all {
        groups.entry(case.group.clone()).or_default().push(case);
    }

    let one = |(i, mut group): (usize, Vec<Case>)| {
        let place = i * 7 % group.len();
        group.swap_remove(place)
    };
    groups.into_values().enumerate().map(one).collect()
}

/// The program, and the case that each line belongs to.
fn program(start: &str, cases: &[Case], left: &[usize]) -> (String, Vec<Option<usize>>) {
    let mut source = start.to_string();
    let mut main = "\nlet main () =\n".to_string();
    let mut lines = vec![None; source.lines().count()];

    for (n, case) in left.iter().map(|&n| (n, &cases[n])) {
        writeln!(source, "{}let case_{n} () =", case.outside).unwrap();

        for line in case.body.lines().filter(|l| !l.is_empty()) {
            writeln!(source, "  {line}").unwrap();
        }

        lines.resize(source.lines().count(), Some(n));
        writeln!(main, "  print \"= {n}\"\n  case_{n}").unwrap();
    }

    (source + &main, lines)
}

/// The same in Rust.
fn rust_program(start: &str, cases: &[Case], left: &[usize]) -> (String, Vec<Option<usize>>) {
    let mut source = start.to_string();
    let mut main = "fn main() {\n".to_string();
    let mut lines = vec![None; source.lines().count()];

    for &n in left {
        let (outside, body) = cases[n].rust.as_ref().unwrap();
        writeln!(source, "{outside}fn case_{n}() {{\n{body}}}").unwrap();
        lines.resize(source.lines().count(), Some(n));
        writeln!(main, "    println!(\"= {n}\");\n    case_{n}();").unwrap();
    }

    (source + &main + "}\n", lines)
}

/// As many cases as one program has.
const PART: usize = 500;

type Refused = BTreeMap<usize, String>;

/// What each case prints in Rust, or the error of `rustc`.
type InRust = BTreeMap<usize, Result<String, String>>;

fn by_case(source: &str, errors: &[CheckError], sources: &Sources, lines: &[Option<usize>]) -> Refused {
    let mut found = Refused::new();

    for e in errors {
        let (file, text, at) = sources.locate(&e.span);

        if file != "main.nz" {
            continue;
        }

        let line = nozomi_compiler::line_col(text, at.start).0;
        let what = source.lines().nth(line - 1).unwrap_or_default();
        let Some(Some(n)) = lines.get(line - 1) else { panic!("line {line}: {}: {}\n{what}", e.code, e.message) };
        found.entry(*n).or_insert(format!("{}: {} | {}", e.code, e.message, what.trim()));
    }

    found
}

fn parts(printed: &str) -> BTreeMap<usize, String> {
    let parts = printed.split("= ").filter_map(|part| part.split_once('\n'));
    parts.filter_map(|(n, said)| Some((n.parse().ok()?, said.to_string()))).collect()
}

impl Table {
    /// Panics with everything that isn't right. The file of `NOZOMI_GIVEN_SHOW` gets it too.
    pub fn check(&self, cases: &[Case]) {
        let all: Vec<usize> = (0..cases.len()).collect();
        let work = for_test(self.folder);
        let mut said = String::new();
        let mut left = Vec::new();
        let mut in_rust = InRust::new();

        if !self.rust.is_empty() {
            let parts: Vec<(usize, &[usize])> = all.chunks(PART).enumerate().collect();
            let found = side_by_side(&parts, |(i, part)| self.in_rust(cases, part, &work.join(format!("rust-{i}"))));
            in_rust = found.into_iter().flatten().collect();
        }

        for (n, found) in side_by_side(&all, |n| self.refused(cases, *n)).into_iter().enumerate() {
            let (name, wanted) = (&cases[n].name, cases[n].refusal);

            match (found, wanted, in_rust.get(&n)) {
                (None, Some(wanted), _) => writeln!(said, "allowed {name}: this should be a `{wanted}`").unwrap(),
                (None, None, Some(Err(why))) => writeln!(said, "allowed {name}: `rustc`:{why}").unwrap(),
                (None, None, _) => left.push(n),
                (Some((code, _)), Some(wanted), _) if code == wanted => {}
                (Some(_), None, Some(Err(_))) => {}
                (Some((code, why)), ..) => writeln!(said, "refused {name}: {code}: {why}").unwrap(),
            }
        }

        let parts: Vec<(usize, &[usize])> = left.chunks(PART).enumerate().collect();

        for found in
            side_by_side(&parts, |(i, part)| self.run_and_build(cases, part, &work.join(i.to_string()), &in_rust))
        {
            said += &found;
        }

        if let Ok(file) = std::env::var("NOZOMI_GIVEN_SHOW") {
            std::fs::write(format!("{file}-{}", self.folder), format!("{} {}\n{said}", cases.len(), left.len()))
                .unwrap();
        }

        assert!(said.is_empty(), "{said}");
    }

    /// The first error of the case, with the line that it is about.
    fn refused(&self, cases: &[Case], n: usize) -> Option<(&'static str, String)> {
        match check("main.nz", &program(&self.start, cases, &[n]).0) {
            Ok(_) => None,
            Err(BuildError::Program(errors, sources)) => {
                let (_, text, at) = sources.locate(&errors[0].span);
                let line = text.lines().nth(nozomi_compiler::line_col(text, at.start).0 - 1).unwrap_or_default();
                Some((errors[0].code, format!("{} | {}", errors[0].message, line.trim())))
            }
            Err(BuildError::Tool(m) | BuildError::Elsewhere(m)) => panic!("{m}"),
        }
    }

    /// What the case prints in Rust, or the errors of `rustc`.
    fn in_rust(&self, cases: &[Case], part: &[usize], work: &Path) -> InRust {
        std::fs::create_dir_all(work).unwrap();
        let mut left = part.to_vec();
        let mut found = BTreeMap::new();
        let (file, binary) = (work.join("same.rs"), work.join("same"));

        loop {
            let (source, lines) = rust_program(&self.rust, cases, &left);
            std::fs::write(&file, &source).unwrap();
            let mut rustc = Command::new("rustc");
            rustc.args(["--edition=2021", "--error-format=short", "-Awarnings", "-Cdebuginfo=0", "-o"]);
            let out = rustc.args([&binary, &file]).output().unwrap();

            if out.status.success() {
                break;
            }

            let errors = String::from_utf8_lossy(&out.stderr).into_owned();
            let before = found.len();

            // `/a/same.rs:12:5: error[E0382]: …`
            for error in errors.lines().filter(|l| l.contains(": error")) {
                let Some(line) = error.split("same.rs:").nth(1).and_then(|e| e.split(':').next()) else { continue };
                let line: usize = line.parse().unwrap();
                let case = lines[line - 1].unwrap_or_else(|| panic!("{error}"));
                let what = error.split_once(": error").unwrap().1;
                found.entry(case).or_insert(Err(format!("{what} | {}", source.lines().nth(line - 1).unwrap().trim())));
            }

            assert!(found.len() > before, "{errors}");
            left.retain(|n| !found.contains_key(n));
        }

        let out = run_new(&mut Command::new(&binary)).unwrap();
        found.extend(parts(&String::from_utf8_lossy(&out.stdout)).into_iter().map(|(n, said)| (n, Ok(said))));
        found
    }

    /// What `run`, `build` and Rust don't do in the same way, in one program with all of these cases.
    fn run_and_build(&self, cases: &[Case], part: &[usize], work: &Path, in_rust: &InRust) -> String {
        std::fs::create_dir_all(work).unwrap();
        let mut said = String::new();
        let (mut left, binary) = (part.to_vec(), work.join("program"));

        loop {
            let (source, lines) = program(&self.start, cases, &left);

            match build("main.nz", &source, work, &binary, false) {
                Ok(_) => break,
                Err(BuildError::Program(errors, sources)) => {
                    let mut found = by_case(&source, &errors, &sources, &lines);

                    // It is in the library, so the errors don't say which case it is.
                    if found.is_empty() {
                        let is_wrong = |n: &&usize| {
                            build("main.nz", &program(&self.start, cases, &[**n]).0, work, &binary, false).is_err()
                        };
                        let what = || format!("{}: {}", errors[0].code, errors[0].message);
                        found = left.iter().filter(is_wrong).map(|n| (*n, what())).collect();
                        assert!(!found.is_empty(), "only together: {}", what());
                    }

                    left.retain(|n| !found.contains_key(n));
                    found.iter().for_each(|(n, why)| writeln!(said, "broken {}: {why}", cases[*n].name).unwrap());
                }
                Err(BuildError::Tool(m) | BuildError::Elsewhere(m)) => panic!("{m}"),
            }
        }

        let built = run_new(&mut Command::new(&binary)).unwrap();
        let built = parts(&String::from_utf8_lossy(&built.stdout));

        if !self.has_drop {
            let run = parts(&self.run(cases, part));

            for n in left.iter().filter(|n| run.get(n) != built.get(n) && !self.is_built(cases, **n)) {
                writeln!(said, "differs {}: {:?} {:?}", cases[*n].name, run.get(n), built.get(n)).unwrap();
            }
        }

        // `left` is what `{:?}` prints, which Rust writes in another way.
        let same = |said: &String| said.lines().filter(|l| !l.starts_with("left ")).collect::<Vec<_>>().join(", ");

        for (n, built) in left.iter().filter_map(|n| Some((n, same(built.get(n)?)))) {
            if let Some(rust) = in_rust.get(n).and_then(|r| r.as_ref().ok()).map(same).filter(|rust| *rust != built) {
                writeln!(said, "unlike Rust {}: {built} <> {rust}", cases[*n].name).unwrap();
            }
        }

        said
    }

    /// Does `nozomi run` build this case, since the interpreter would change a copy?
    fn is_built(&self, cases: &[Case], n: usize) -> bool {
        let (source, _) = program(&self.start, cases, &[n]);
        check_to_run("main.nz", &source, false).is_ok_and(|run| run.changes_copy)
    }

    fn run(&self, cases: &[Case], part: &[usize]) -> String {
        let (source, _) = program(&self.start, cases, part);
        let run = check_to_run("main.nz", &source, false).unwrap_or_else(|_| panic!("`run` refuses it"));
        let (result, Output::Capture(said)) = run_checked(&run.file, vec![], Output::Capture(String::new()), run.facts)
        else {
            unreachable!()
        };
        result.unwrap_or_else(|e| panic!("{}", e.msg));
        said
    }
}
