//! The programs in `comparisons/`: those in Nozomi have no warning, are
//! formatted, and print what `main.out` says, interpreted and built.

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

/// `json` and `search` use crates, which are built next to them, so this works on copies.
fn works(name: &str) {
    let nozomi = env!("CARGO_BIN_EXE_nozomi");
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../comparisons").join(name);
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("comparisons").join(name);
    std::fs::create_dir_all(&folder).unwrap();

    for file in ["main.nz", "package.toml", "package.lock"] {
        if from.join(file).exists() {
            copy(&from.join(file), &folder.join(file));
        }
    }

    let (file, program) = (folder.join("main.nz"), folder.join("program"));
    let (file, program) = (file.to_str().unwrap(), program.to_str().unwrap());
    let args = std::fs::read_to_string(from.join("main.args")).unwrap_or_default();
    let args: Vec<&str> = args.split_whitespace().collect();
    let expected = std::fs::read_to_string(from.join("main.out")).unwrap();
    assert_eq!(run(nozomi, &["lint", file]), (true, String::new()), "{name}");
    assert_eq!(run(nozomi, &["check", "--canonical", file]), (true, String::new()), "{name}");
    assert_eq!(run(nozomi, &[&["run", file], &*args].concat()), (true, expected.clone()), "{name}");
    assert_eq!(run(nozomi, &["build", file, "-o", program]), (true, String::new()), "{name}");
    assert_eq!(run(program, &args), (true, expected), "{name}");
}

#[test]
fn they_work() {
    let names = ["word_count", "todos", "json", "primes", "expressions", "search"];
    std::thread::scope(|s| names.iter().for_each(|name| drop(s.spawn(|| works(name)))));
}
