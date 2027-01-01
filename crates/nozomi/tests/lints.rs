//! Warnings: the programs in `tests/lints` have the ones that their `.expect`
//! files say, and every other program has none.

use nozomi_compiler::disk::side_by_side;
use std::path::{Path, PathBuf};
use std::process::Command;

fn nozomi(args: &[&str]) -> (bool, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_nozomi")).args(args).output().unwrap();
    (out.status.success(), String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr))
}

fn tests() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests")
}

fn programs(folder: &Path) -> Vec<PathBuf> {
    let files = std::fs::read_dir(folder).unwrap().map(|e| e.unwrap().path());
    files.filter(|p| p.extension().is_some_and(|e| e == "nz")).collect()
}

/// `unused.nz:3:7: warning[unused-mut]: …` for each.
fn shown(text: &str) -> String {
    let mut out = String::new();
    let mut lines = text.lines();

    while let Some(line) = lines.next() {
        if line.starts_with("warning[") || line.starts_with("error[") {
            let place = lines.next().unwrap_or("").rsplit('/').next().unwrap();
            out.push_str(&format!("{}: {line}\n", place.trim_start_matches([' ', '-', '>'])));
        }
    }

    out
}

#[test]
fn bad_programs_get_the_right_warnings() {
    let folder = tests().join("lints");
    let mut files = programs(&folder);
    files.push(folder.join("modules/main.nz"));

    for file in files {
        let path = file.to_str().unwrap();
        let (is_good, out) = nozomi(&["lint", "--pedantic", path]);
        let expected = std::fs::read_to_string(file.with_extension("expect")).unwrap();
        assert_eq!(shown(&out), expected, "{path}");
        assert!(!is_good, "`nozomi lint` fails on a warning: {path}");
        assert!(nozomi(&["check", path]).0, "`nozomi check` doesn't: {path}");
    }
}

#[test]
fn good_programs_have_no_warnings() {
    let mut files = [programs(&tests().join("programs")), programs(&tests().join("native"))].concat();
    files.extend(programs(&tests().join("../examples")));
    files.extend(programs(&tests().join("../benches")));
    files.extend(programs(&tests().join("../benches/crates")));
    let modules = std::fs::read_dir(tests().join("modules")).unwrap().map(|m| m.unwrap().path().join("main.nz"));
    files.extend(modules.filter(|f| f.exists()));
    side_by_side(&files, |file| {
        let (is_good, out) = nozomi(&["lint", file.to_str().unwrap()]);
        assert!(is_good && out.is_empty(), "{}:\n{out}", file.display());
    });
}

#[test]
fn fix_makes_a_program_simpler() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("lints");
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("simpler.nz");
    std::fs::copy(tests().join("lints/simpler.nz"), &file).unwrap();
    let path = file.to_str().unwrap();
    let before = nozomi(&["run", path]);
    let (is_good, out) = nozomi(&["fix", "--allow-dirty", path]);
    assert!(is_good && out.contains("fixed") && !out.contains("\nwarning["), "{out}");
    let text = std::fs::read_to_string(&file).unwrap();

    for part in ["let q = p\n", "if is_same then", "if !is_same then", "all.push name\n", "(names.clone, names)"] {
        assert!(text.contains(part), "no `{part}` in\n{text}");
    }

    assert!(before.0 && nozomi(&["run", path]) == before);
}

/// Each of these loops went on for ever once its task had to stop, and the program with it.
#[test]
fn fix_ends_an_endless_loop() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("lints");
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("endless.nz");
    let first = "let async first () =\n  while true\n    _ = await Time.sleep (secs 600)\n    print \"tick\"\n";
    let last = "let async last () =\n  while true\n    print \"tock\"\n    _ = await Time.sleep (secs 600)\n";
    let main = "let async main () =\n  _ = await within (millis 30) first\n  _ = await within (millis 30) last\n";
    std::fs::write(&file, format!("{first}\n{last}\n{main}")).unwrap();
    let path = file.to_str().unwrap();
    let (is_good, out) = nozomi(&["fix", "--allow-dirty", path]);
    assert!(is_good && !out.contains("\nwarning["), "{out}");
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("  while (await Time.sleep (secs 600)).is_ok\n    print \"tick\"\n"), "{text}");
    assert!(text.contains("    print \"tock\"\n    break if (await Time.sleep (secs 600)).is_err\n"), "{text}");
    assert_eq!(nozomi(&["run", path]), (true, "tock\n".into()));
}
