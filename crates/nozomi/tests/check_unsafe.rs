//! `nozomi run --check-unsafe` finds what is wrong in `unsafe` code. These
//! tests need Miri, and pass without checking anything where it isn't
//! installed.

use nozomi_compiler::disk::{for_test, side_by_side};
use std::path::{Path, PathBuf};
use std::process::Command;

fn nozomi(args: &[&str]) -> (bool, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_nozomi")).args(args).output().unwrap();
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
    (out.status.success(), text(&out.stdout), text(&out.stderr))
}

fn tests() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests")
}

fn programs(folder: &str) -> Vec<PathBuf> {
    let files = std::fs::read_dir(tests().join(folder)).unwrap().map(|e| e.unwrap().path());
    let mut files: Vec<_> = files.filter(|p| p.extension().is_some_and(|e| e == "nz")).collect();
    files.sort();
    files
}

/// `check` for every file.
fn for_each(files: Vec<PathBuf>, check: impl Fn(&Path) -> Option<String> + Sync) {
    let wrong = side_by_side(&files, |file| check(file).map(|what| format!("{}:\n{what}", file.display())));
    let wrong: Vec<String> = wrong.into_iter().flatten().collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn has_miri() -> bool {
    let program = tests().join("programs/raw_memory.nz");
    let (_, _, err) = nozomi(&["run", "--check-unsafe", program.to_str().unwrap()]);

    if err.contains("needs Miri") {
        eprintln!("skipped: Miri isn't installed");
        return false;
    }

    true
}

#[test]
fn it_finds_wrong_unsafe_code() {
    if !has_miri() {
        return;
    }

    for_each(programs("unsafe-errors"), |file| {
        let (is_good, _, err) = nozomi(&["run", "--check-unsafe", file.to_str().unwrap()]);
        let expected = std::fs::read_to_string(file.with_extension("expect")).unwrap();
        let mut lines = err.lines().skip_while(|l| !l.starts_with("error["));
        let (error, place) = (lines.next().unwrap_or(""), lines.next().unwrap_or(""));
        let place = place.rsplit('/').next().unwrap_or("");
        (is_good || format!("{error}\n--> {place}\n") != expected).then_some(err)
    });
}

/// The second time, the program is built already.
#[test]
fn it_checks_the_same_program_again() {
    if !has_miri() {
        return;
    }

    let folder = for_test("check-again");
    let source = "#[test]\nlet has_letters () = assert \"tea\".len == 3\n\nlet main () = print \"tea\"\n";
    std::fs::write(folder.join("a.nz"), source).unwrap();
    let nozomi = |args: &[&str]| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_nozomi"));
        let out = command.args(args).current_dir(&folder).env("NOZOMI_CACHE", folder.join("cache")).output().unwrap();
        (out.status.success(), String::from_utf8(out.stderr).unwrap())
    };

    for command in ["run", "test"] {
        for time in ["first", "second"] {
            let (is_good, said) = nozomi(&[command, "--check-unsafe", "a.nz"]);
            assert!(is_good, "{command}, the {time} time: {said}");
        }
    }
}

/// The generated Rust of a big program is in several files.
#[test]
fn it_finds_wrong_unsafe_code_in_a_big_program() {
    if !has_miri() {
        return;
    }

    let mut source = String::from(
        "let step0 (n: u32) : u32 =
  let mut a = n
  let p = Ptr.from_mut &mut a
  a += 1
  unsafe p.write 3
  a

",
    );

    for n in 1..300 {
        source.push_str(&format!("let step{n} (n: u32) : u32 = step{} n + {n}\n\n", n - 1));
    }

    source.push_str("let main () = print (step299 1)\n");
    let file = Path::new(env!("CARGO_TARGET_TMPDIR")).join("big_and_wrong.nz");
    std::fs::write(&file, source).unwrap();
    let (is_good, _, err) = nozomi(&["run", "--check-unsafe", file.to_str().unwrap()]);
    assert!(!is_good);
    assert!(err.contains("error[undefined-behaviour]: this pointer isn't valid any more"), "{err}");
    assert!(err.contains("big_and_wrong.nz:5:10"), "{err}");
}

/// Loops that Miri needs minutes for, and how to make them shorter.
const SHORTER: &[(&str, &str, &str)] = &[
    ("find_everywhere", ", 23, 24, 25, 31, 32, 33, 63, 64, 65, 79, 80, 81, 130, 200]", ", 33]"),
    ("find_in_places", "1..41", "[2, 17, 33]"),
    ("json_lengths", "0..140", "14..18"),
    ("json_random_numbers", "0..3000", "0..60"),
    ("large_vector", "300_000", "200"),
    ("map_few", "0..30", "0..12"),
    ("map_few", "0..1000", "0..60"),
    ("map_gaps", "count * 250", "count * 3"),
    ("map_stress", "0..4000", "0..250"),
    ("parallel_iterator", "left: 10000", "left: 40"),
    ("parallel_iterator", "u32 = 2000", "u32 = 20"),
    ("parallel_iterator", "filled 100 0", "filled 10 0"),
    ("sorted_map", "0..3000", "0..150"),
    ("sorted_map", "0..4000", "0..200"),
    ("sorted_map_entries", "0..20000", "0..150"),
    ("sorted_map_entries", "i < 3000", "i < 50"),
    ("sorted_map_entries", "i < 6000", "i < 100"),
    ("sorted_map_entries", "0..5000", "0..60"),
    ("sorted_map_entries", "0..1000", "0..40"),
    ("string_search", "u32 = 300", "u32 = 8"),
    ("string_search", "repeat 3000", "repeat 100"),
    ("string_stress", "u32 = 2000", "u32 = 60"),
    ("vector_stress", "u32 = 3000", "u32 = 150"),
    ("verify_limit", "100", "10"),
    ("verify_limit", "99", "9"),
    ("verify_limit", "~rules:[] else return", "~rules:[] ~limit:8 else return"),
];

/// The lines of an output, without their order: some programs wait for the
/// clock, which goes on while Miri is slow.
fn lines(output: &str) -> Vec<&str> {
    let mut lines: Vec<&str> = output.lines().collect();
    lines.sort();
    lines
}

/// The standard library and the generated Rust. It takes five minutes, so it only
/// runs when asked: `cargo test -- --ignored miri`.
#[test]
#[ignore]
fn miri_finds_nothing_in_the_programs() {
    if !has_miri() {
        return;
    }

    let short = Path::new(env!("CARGO_TARGET_TMPDIR")).join("shorter");
    std::fs::create_dir_all(&short).unwrap();
    let mut files = [programs("programs"), programs("native")].concat();
    // It misuses memory on purpose.
    files.retain(|f| !f.ends_with("block_index.nz"));

    for file in &mut files {
        let name = file.file_stem().unwrap().to_str().unwrap().to_string();
        let Some(text) = shorter(file, &name) else { continue };
        *file = short.join(format!("{name}.nz"));
        std::fs::write(&*file, text).unwrap();
    }

    for module in std::fs::read_dir(tests().join("modules")).unwrap() {
        files.extend(Some(module.unwrap().path().join("main.nz")).filter(|f| f.exists()));
    }

    for_each(files, |file| {
        let (_, out, err) = nozomi(&["run", "--check-unsafe", file.to_str().unwrap()]);
        let expected = std::fs::read_to_string(file.with_extension("out"));
        // One that needs arguments prints something else, and one that stops
        // with an error, or is shorter now, has nothing to compare with.
        let is_same = file.with_extension("args").exists() || expected.map_or(true, |e| lines(&e) == lines(&out));
        // Miri has no sockets on macOS.
        let is_unsupported = err.contains("error[unsupported]");
        (!is_unsupported && (err.contains("error[") || !is_same)).then_some(format!("{out}{err}"))
    });
}

/// The program with its loops made shorter, if it is one of those.
fn shorter(file: &Path, name: &str) -> Option<String> {
    let mut changes = SHORTER.iter().filter(|c| c.0 == name).peekable();
    changes.peek()?;
    let mut text = std::fs::read_to_string(file).unwrap();

    for (_, old, new) in changes {
        assert!(text.contains(old), "{name} has no `{old}`");
        text = text.replace(old, new);
    }

    Some(text)
}

#[test]
fn the_short_model_still_reaches_the_limit() {
    let source = shorter(&tests().join("programs/verify_limit.nz"), "verify_limit").unwrap();
    let file = Path::new(env!("CARGO_TARGET_TMPDIR")).join("short_model.nz");
    std::fs::write(&file, source).unwrap();
    let (is_good, out, err) = nozomi(&["run", file.to_str().unwrap()]);
    assert!(is_good, "{err}");
    let stopped = out.lines().filter(|l| l.starts_with("not finished: it stopped at 8 states,")).count();
    assert_eq!(stopped, 2, "{out}");
}
