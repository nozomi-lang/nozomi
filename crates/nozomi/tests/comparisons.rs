//! The programs in `comparisons/`: those in Nozomi have no warning, are
//! formatted, and print what `main.out` says, interpreted and built. Each line of
//! `main.args` is a run. The five in `tools` have a file each, such as `count.nz`.

use std::path::Path;
use std::process::Command;

fn run(program: &str, args: &[&str]) -> (bool, String) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let out = Command::new(program).args(args).current_dir(root).output().unwrap();
    (out.status.success(), String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr))
}

fn copy(from: &Path, to: &Path) {
    let text = std::fs::read(from).unwrap();

    if std::fs::read(to).ok() != Some(text.clone()) {
        std::fs::write(to, text).unwrap();
    }
}

/// `json`, `search` and `pick` use crates, which are built next to them, so this works on copies.
fn works(name: &str) {
    let nozomi = env!("CARGO_BIN_EXE_nozomi");
    let (place, stem) = name.split_once('/').unwrap_or((name, "main"));
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../comparisons").join(place);
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("comparisons").join(name);
    std::fs::create_dir_all(&folder).unwrap();
    let source = format!("{stem}.nz");

    for file in [&*source, "package.toml", "package.lock"] {
        if from.join(file).exists() {
            copy(&from.join(file), &folder.join(file));
        }
    }

    let (file, program) = (folder.join(&source), folder.join("program"));
    let (file, program) = (file.to_str().unwrap(), program.to_str().unwrap());
    let args = std::fs::read_to_string(from.join(format!("{stem}.args"))).unwrap_or("\n".into());
    let runs: Vec<Vec<&str>> = args.lines().map(|line| line.split_whitespace().collect()).collect();
    let expected = std::fs::read_to_string(from.join(format!("{stem}.out"))).unwrap();
    let all = |start: &dyn Fn(&[&str]) -> (bool, String)| {
        let results = runs.iter().map(|args| start(args));
        results.fold((true, String::new()), |all, one| (all.0 && one.0, all.1 + &one.1))
    };
    assert_eq!(run(nozomi, &["lint", file]), (true, String::new()), "{name}");
    assert_eq!(run(nozomi, &["check", "--canonical", file]), (true, String::new()), "{name}");
    assert_eq!(all(&|args| run(nozomi, &[&["run", file], args].concat())), (true, expected.clone()), "{name}");
    assert_eq!(run(nozomi, &["build", file, "-o", program]), (true, String::new()), "{name}");
    assert_eq!(all(&|args| run(program, args)), (true, expected), "{name}");
}

#[test]
fn they_work() {
    let names = ["word_count", "todos", "json", "primes", "expressions", "search", "find_files"];
    std::thread::scope(|s| names.iter().for_each(|name| drop(s.spawn(|| works(name)))));
}

#[test]
fn contests_give_the_right_answer() {
    let names = ["billion_rows/simple", "billion_rows/fast"];
    std::thread::scope(|s| names.iter().for_each(|name| drop(s.spawn(|| works(name)))));
}

#[test]
fn tools_print_what_the_system_ones_do() {
    let names = ["tools/count", "tools/sort_lines", "tools/sum", "tools/pick", "tools/columns"];
    std::thread::scope(|s| names.iter().for_each(|name| drop(s.spawn(|| works(name)))));
}
