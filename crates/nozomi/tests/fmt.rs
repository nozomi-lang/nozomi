//! `nozomi fmt <file.nz>`: reads a file, formats it canonically and writes
//! it back in place. It has no options, and formats broken code too. The tests copy each fixture to a
//! unique path in the temp dir so parallel tests don't race on one file.

use nozomi_compiler::disk::for_test;
use std::path::{Path, PathBuf};
use std::process::Command;

fn fixture(name: &str) -> String {
    format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))
}

/// Copy a fixture to a folder of its own, run `nozomi fmt` on it,
/// and return the file's content after the run.
fn fmt_copy(name: &str, tag: &str) -> String {
    let path = for_test(&format!("fmt-{tag}")).join("main.nz");
    std::fs::copy(fixture(name), &path).expect("copy fixture");
    let out = Command::new(env!("CARGO_BIN_EXE_nozomi"))
        .args(["fmt", path.to_str().unwrap()])
        .output()
        .expect("failed to run nozomi");
    assert_eq!(out.status.code(), Some(0), "stdout: {}", String::from_utf8_lossy(&out.stdout));
    assert_eq!(String::from_utf8_lossy(&out.stdout), "");
    std::fs::read_to_string(&path).expect("read formatted file")
}

#[test]
fn fmt_rewrites_a_badly_formatted_file() {
    let after = fmt_copy("fmt-bad.nz", "rewrite");
    // Bad spacing (`x=1`, `x+2`, `n*2`, `z:u32`) gets canonical spacing,
    // and the touching free-function call `compute( 1,2 )` becomes the
    // juxtaposed spelling.
    assert_eq!(after, "let x = 1\nlet y = x + 2\nlet double n = n * 2\nlet s = compute 1 2\nlet z: u32 = 0\n");
}

#[test]
fn fmt_is_stable() {
    // format(format(x)) == format(x): running fmt on already-formatted
    // output changes nothing.
    let once = fmt_copy("fmt-bad.nz", "stable-1");
    let path = for_test("fmt-stable-2").join("main.nz");
    std::fs::write(&path, &once).expect("write first pass");
    let out = Command::new(env!("CARGO_BIN_EXE_nozomi"))
        .args(["fmt", path.to_str().unwrap()])
        .output()
        .expect("failed to run nozomi");
    assert_eq!(out.status.code(), Some(0));
    let twice = std::fs::read_to_string(&path).expect("read second pass");
    assert_eq!(once, twice, "format is not stable");
}

#[test]
fn fmt_formats_broken_code_too() {
    // "## `nozomi fmt`": the formatter works on broken code, so a file with
    // a parse error still formats and exits 0.
    let after = fmt_copy("check-broken.nz", "broken");
    assert!(!after.is_empty());
}

/// `nozomi fmt` sees one file at a time, and never changes what the whole program does. The
/// programs in `tests/modules` are in `programs.rs` of the compiler.
#[test]
fn projects_do_the_same_after_fmt() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let projects = [
        ("tests/packages", "app", &["run"][..]),
        ("examples/shop", "report", &["run", "../orders.txt"]),
        ("tests/testing", "", &["test", "main.nz"]),
    ];

    for (from, folder, args) in projects {
        let copy = for_test(&format!("fmt-{}", from.replace('/', "-")));
        let mut code = Vec::new();
        copy_project(&root.join(from), &copy, &mut code);
        assert!(code.len() > 2, "{from}");

        let output = || {
            let out = Command::new(env!("CARGO_BIN_EXE_nozomi")).args(args).current_dir(copy.join(folder)).output();
            let out = out.expect("failed to run nozomi");
            [out.stdout, out.stderr].map(|text| String::from_utf8_lossy(&text).into_owned())
        };
        let before = output();
        assert!(!before[0].is_empty(), "{from}: {}", before[1]);

        for path in &code {
            let done = Command::new(env!("CARGO_BIN_EXE_nozomi")).arg("fmt").arg(path).status();
            assert!(done.expect("failed to run nozomi").success(), "{}", path.display());
        }

        assert_eq!(output(), before, "{from}");
    }
}

/// Copies the files that git has, and lists the code among them.
fn copy_project(from: &Path, to: &Path, code: &mut Vec<PathBuf>) {
    std::fs::create_dir_all(to).unwrap();

    for entry in std::fs::read_dir(from).unwrap() {
        let path = entry.unwrap().path();
        let copy = to.join(path.file_name().unwrap());

        if path.is_file() {
            std::fs::copy(&path, &copy).unwrap();
            code.extend(copy.extension().is_some_and(|e| e == "nz" || e == "nzi").then_some(copy.clone()));
        } else if !path.ends_with("target") {
            copy_project(&path, &copy, code);
        }
    }
}
