//! A word that is not a command says which command may have been meant.

use nozomi_compiler::disk::for_test;
use std::path::Path;
use std::process::Command;

fn run(args: &[&str]) -> (Option<i32>, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_nozomi")).args(args).output().expect("run nozomi");
    (
        out.status.code(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn run_in(folder: &Path, args: &[&str]) -> (Option<i32>, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_nozomi")).args(args).current_dir(folder).output().expect("run nozomi");
    (
        out.status.code(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn a_wrong_command_suggests_the_right_one() {
    for args in [&["biuld"][..], &["biuld", "app.nz"]] {
        let (code, stdout, stderr) = run(args);
        assert_eq!(code, Some(1), "{args:?}: {stderr}");
        assert_eq!(stdout, "", "{args:?}");
        assert_eq!(stderr, "error: there is no command `biuld`\n  = help: did you mean `build`?\n", "{args:?}");
    }
}

#[test]
fn commands_of_other_tools_are_known() {
    for (word, own) in [
        ("rnu", "run"),
        ("compile", "build"),
        ("install", "add"),
        ("format", "fmt"),
        ("start", "run"),
        ("-v", "--version"),
    ] {
        let (code, _, stderr) = run(&[word]);
        assert_eq!(code, Some(1), "{word}");
        assert_eq!(stderr, format!("error: there is no command `{word}`\n  = help: did you mean `{own}`?\n"));
    }
}

#[test]
fn nozomi_alone_names_the_first_commands() {
    let (code, _, stderr) = run(&[]);
    assert_eq!(code, Some(1));
    assert!(stderr.lines().count() < 20 && stderr.contains("nozomi run <file.nz>"), "{stderr}");
    let (_, all, _) = run(&["--help"]);

    // It names nothing that `--help` doesn't have.
    for line in stderr.lines().filter(|l| l.starts_with("nozomi ")) {
        let command: Vec<&str> = line.split_whitespace().take(2).collect();
        assert!(all.contains(&command.join(" ")), "{line}");
    }
}

#[test]
fn a_missing_file_names_one_like_it() {
    let folder = for_test("missing-file");
    std::fs::write(folder.join("hello.nz"), "print 1\n").unwrap();
    std::fs::create_dir(folder.join("shop")).unwrap();

    for (name, help) in [
        ("hello", "\n  = help: did you mean `hello.nz`?"),
        ("helo.nz", "\n  = help: did you mean `hello.nz`?"),
        ("x.nz", ""),
    ] {
        for command in ["run", "check", "types"] {
            let (code, _, stderr) = run_in(&folder, &[command, name]);
            assert_eq!(code, Some(1));
            assert_eq!(stderr, format!("error: there is no file `{name}`{help}\n"), "{command}");
        }
    }

    let (_, _, stderr) = run_in(&folder, &["run", "shop"]);
    assert_eq!(stderr, "error: `shop` is a folder, and not a file\n");
}

#[test]
fn a_word_far_from_every_command_guesses_none() {
    let (code, stdout, stderr) = run(&["xyz"]);
    assert_eq!(code, Some(1), "{stderr}");
    assert_eq!(stdout, "");
    assert_eq!(stderr, "error: there is no command `xyz`\n  = help: `nozomi --help` lists them\n");
}

#[test]
fn a_file_alone_is_run() {
    let folder = for_test("file-alone");
    std::fs::write(folder.join("hello.nz"), "let main (name: String) ~(loud = false) = print \"#{name} #{loud}\"\n")
        .unwrap();
    std::fs::write(folder.join("wrong.nz"), "print nme\n").unwrap();

    for args in [
        &["hello.nz", "you"][..],
        &["hello.nz", "you", "--loud"],
        &["hello.nz", "check"],
        &["hello.nz", "--help"],
        &["hello.nz"],
        &["hello.nz", "you", "--lod"],
        &["wrong.nz"],
        &["helo.nz"],
        &["x.nz", "you"],
    ] {
        assert_eq!(run_in(&folder, args), run_in(&folder, &[&["run"], args].concat()), "{args:?}");
    }

    assert_eq!(run_in(&folder, &["hello.nz", "you", "--loud"]), (Some(0), "you true\n".into(), "".into()));
    let (_, _, stderr) = run_in(&folder, &["helo.nz"]);
    assert_eq!(stderr, "error: there is no file `helo.nz`\n  = help: did you mean `hello.nz`?\n");
}

/// In the folder of a project too, where a word may be for the project's own `main`.
#[test]
fn a_word_that_is_a_file_but_no_program_is_no_command() {
    let folder = for_test("file-no-program");
    std::fs::write(folder.join("biuld"), "words\n").unwrap();
    let expected = "error: there is no command `biuld`\n  = help: did you mean `build`?\n";
    assert_eq!(run_in(&folder, &["biuld"]).2, expected);
    std::fs::create_dir(folder.join("src")).unwrap();
    std::fs::write(folder.join("package.toml"), "[package]\nname = \"words\"\n").unwrap();
    std::fs::write(folder.join("src/main.nz"), "let main (word: String) = print word\n").unwrap();
    assert_eq!(run_in(&folder, &["biuld"]).2, expected);
}

#[test]
fn a_wrong_option_is_refused_by_every_command() {
    let folder = for_test("commands-wrong-options");
    let file = folder.join("app.nz");
    std::fs::write(&file, "let main () = print \"ok\"\n").unwrap();
    let path = file.to_string_lossy().into_owned();
    let cases = [
        ("build", &["build", "--relase", &path][..], "`nozomi build` has no `--relase`"),
        ("build", &["build", "--check-unsafe", &path], "`nozomi build` has no `--check-unsafe`"),
        ("build", &["build", "--foo", &path], "`nozomi build` has no `--foo`"),
        ("build", &["build", "--debg", &path], "`nozomi build` has no `--debg`; did you mean `--debug`?"),
        (
            "build",
            &["build", "--target-cu=native", &path],
            "`nozomi build` has no `--target-cu=native`; did you mean `--target-cpu`?",
        ),
        (
            "build",
            &["build", "--crate", "--chekc", &path, "-o", "out"],
            "`nozomi build` has no `--chekc`; did you mean `--check`?",
        ),
        ("run", &["run", "--relase", &path], "`nozomi run` has no `--relase`"),
        (
            "run",
            &["run", "--check-unsfe", &path],
            "`nozomi run` has no `--check-unsfe`; did you mean `--check-unsafe`?",
        ),
        ("run", &["run", "--check-unsafe", "--foo", &path], "`nozomi run` has no `--foo`"),
        ("check", &["check", "--foo", &path], "`nozomi check` has no `--foo`"),
        ("check", &["check", "--pedantic", &path], "`nozomi check` has no `--pedantic`"),
        ("check", &["check", "--canoncal", &path], "`nozomi check` has no `--canoncal`; did you mean `--canonical`?"),
        ("fmt", &["fmt", "--foo", &path], "`nozomi fmt` has no `--foo`"),
        ("fmt", &["fmt", "--canonical", &path], "`nozomi fmt` has no `--canonical`"),
        ("lint", &["lint", "--foo", &path], "`nozomi lint` has no `--foo`"),
        ("lint", &["lint", "--pedntic", &path], "`nozomi lint` has no `--pedntic`; did you mean `--pedantic`?"),
        ("fix", &["fix", "--foo", &path], "`nozomi fix` has no `--foo`"),
        ("fix", &["fix", "--allow-drty", &path], "`nozomi fix` has no `--allow-drty`; did you mean `--allow-dirty`?"),
        ("types", &["types", "--foo", &path], "`nozomi types` has no `--foo`"),
        ("types", &["types", "--json", &path], "`nozomi types` has no `--json`"),
    ];

    for (cmd, args, expected) in cases {
        let (code, stdout, stderr) = run(args);
        assert_eq!(code, Some(1), "{cmd} {args:?}: stdout={stdout} stderr={stderr}");
        assert_eq!(stdout, "", "{cmd} {args:?}");
        assert_eq!(stderr, format!("error: {expected}\n"), "{cmd} {args:?}");
    }

    let (code, stdout, stderr) = run(&["test", "--promte"]);
    assert_eq!(code, Some(1), "test --promte: {stderr}");
    assert_eq!(stdout, "");
    assert_eq!(stderr, "`nozomi test` has no `--promte`; did you mean `--promote`?\n");
}

#[test]
fn run_passes_arguments_after_the_file_or_dashes_to_the_program() {
    let folder = for_test("commands-run-args");
    std::fs::create_dir_all(folder.join("src")).unwrap();
    std::fs::write(folder.join("package.toml"), "[package]\nname = \"args\"\nversion = \"0.1.0\"\n").unwrap();
    let program = "let main ~(anything = false) (args: Vector<String>) =\n  print \"#{anything}\"\n  for a in args\n    print a\n";
    let file = folder.join("src/main.nz");
    std::fs::write(&file, program).unwrap();
    let file_str = file.to_string_lossy().into_owned();

    let (code, stdout, stderr) = run(&["run", &file_str, "--anything", "--", "--relase"]);
    assert_eq!(code, Some(0), "stderr: {stderr}");
    assert_eq!(stdout, "true\n--relase\n");

    let (code, stdout, stderr) = run(&["run", &file_str, "--help"]);
    assert_eq!(code, Some(0), "stderr: {stderr}");
    assert!(stdout.starts_with("usage: main "), "{stdout}");

    let (code, stdout, stderr) = run_in(&folder, &["run", "--", "--anything", "--", "--relase"]);
    assert_eq!(code, Some(0), "stderr: {stderr}");
    assert_eq!(stdout, "true\n--relase\n");

    let (code, stdout, stderr) = run_in(&folder, &["run", "--", "--help"]);
    assert_eq!(code, Some(0), "stderr: {stderr}");
    assert!(stdout.starts_with("usage: args "), "{stdout}");

    let (code, stdout, stderr) = run_in(&folder, &["run", "--locked", "--offline", "--", "--anything"]);
    assert_eq!(code, Some(0), "stderr: {stderr}");
    assert_eq!(stdout, "true\n");

    // Before the file or `--`, a wrong option in a project is still refused.
    let (code, stdout, stderr) = run_in(&folder, &["run", "--relase"]);
    assert_eq!(code, Some(1), "stdout: {stdout} stderr: {stderr}");
    assert_eq!(stderr, "error: `nozomi run` has no `--relase`\n");
}

/// The usage has the name that somebody starts the program by, whichever way it runs.
#[test]
fn the_usage_has_the_name_of_the_program() {
    let folder = for_test("commands-usage-name");
    let main = "let main (name: String) = print name\n";
    // The interpreter doesn't run this one.
    let parallel = "let main (name: String) =\n  par for i in 0u32..2\n    assert (i < 2)\n  print name\n";
    std::fs::write(folder.join("greet.nz"), main).unwrap();
    std::fs::write(folder.join("fast_greet.nz"), parallel).unwrap();

    for (args, name) in [
        (&["run", "greet.nz", "--help"][..], "greet"),
        (&["greet.nz", "--help"], "greet"),
        (&["run", "fast_greet.nz", "--help"], "fast_greet"),
    ] {
        let (code, stdout, stderr) = run_in(&folder, args);
        assert_eq!((code, stdout), (Some(0), format!("usage: {name} NAME\n")), "{stderr}");
    }

    let (code, _, stderr) = run_in(&folder, &["run", "greet.nz"]);
    assert_eq!((code, stderr.as_str()), (Some(2), "usage: greet NAME\n"));

    let (code, _, stderr) = run_in(&folder, &["build", "greet.nz", "-o", "hello"]);
    assert_eq!(code, Some(0), "{stderr}");
    let out = Command::new(folder.join("hello")).arg("--hlep").output().unwrap();
    let said = String::from_utf8_lossy(&out.stderr);
    assert_eq!((out.status.code(), &*said), (Some(2), "there is no flag `--hlep`\nusage: hello NAME\n"));
}

#[test]
fn documented_options_of_each_command_still_work() {
    let folder = for_test("commands-valid-options");
    let file = folder.join("app.nz");
    std::fs::write(&file, "let main () = print \"ok\"\n").unwrap();
    let path = file.to_string_lossy().into_owned();

    for args in [
        &["build", "--rust", &path][..],
        &["build", "--locked", "--offline", "--rust", &path],
        &["run", "--locked", "--offline", &path],
        &["check", "--canonical", "--json", "--locked", "--offline", &path],
        &["lint", "--pedantic", "--canonical", "--json", &path],
        &["fmt", &path],
        &["fix", "--allow-dirty", &path],
        &["types", &path],
    ] {
        let (code, stdout, stderr) = run(args);
        assert_eq!(code, Some(0), "{args:?}: stdout={stdout}\nstderr={stderr}");
    }
}

#[test]
fn windows_line_ends_give_the_same_text_in_run_and_build() {
    let folder = for_test("commands-crlf-texts");
    let program = "\
let main () =
  let plain = \"one
two\"
  let indented = \"
    one

    two
    \"
  let word = \"mid\"
  let hole = \"one
#{word}
two\"
  let raw = r\"one
two\"
  let bytes = b\"one
two\"
  let escaped = \"a\\r
b\\r\"
  let escaped_bytes = b\"a\\r
b\\r\"
  print plain.len
  print indented.len
  print hole.len
  print raw.len
  print bytes.len
  print escaped.len
  print escaped_bytes.len
";
    let lf = folder.join("lf.nz");
    let crlf = folder.join("crlf.nz");
    std::fs::write(&lf, program).unwrap();
    std::fs::write(&crlf, program.replace('\n', "\r\n")).unwrap();

    let lf_str = lf.to_string_lossy().into_owned();
    let crlf_str = crlf.to_string_lossy().into_owned();
    let expected = "7\n8\n11\n7\n7\n5\n5\n";

    let (code, lf_run, stderr) = run(&["run", &lf_str]);
    assert_eq!(code, Some(0), "lf run stderr: {stderr}");
    assert_eq!(lf_run, expected);

    let (code, crlf_run, stderr) = run(&["run", &crlf_str]);
    assert_eq!(code, Some(0), "crlf run stderr: {stderr}");
    assert_eq!(crlf_run, lf_run);

    let lf_bin = folder.join("lf_bin");
    let crlf_bin = folder.join("crlf_bin");
    for (src, bin) in [(&lf_str, &lf_bin), (&crlf_str, &crlf_bin)] {
        let bin_str = bin.to_string_lossy().into_owned();
        let (code, _, stderr) = run(&["build", src, "-o", &bin_str]);
        assert_eq!(code, Some(0), "build {src} stderr: {stderr}");
        let out = Command::new(bin).output().expect("run built binary");
        assert!(out.status.success(), "built {src}: {}", String::from_utf8_lossy(&out.stderr));
        assert_eq!(String::from_utf8_lossy(&out.stdout), expected, "built {src}");
    }

    // Error places after and inside CRLF multiline texts match LF line/column numbers.
    let err_program = "let main () =\n  let s = \"one\n#{missing}\ntwo\"\n  print also_missing\n";
    let lf_err = folder.join("err_lf.nz");
    let crlf_err = folder.join("err_crlf.nz");
    std::fs::write(&lf_err, err_program).unwrap();
    std::fs::write(&crlf_err, err_program.replace('\n', "\r\n")).unwrap();

    let (code_lf, _, stderr_lf) = run(&["check", lf_err.to_str().unwrap()]);
    let (code_crlf, _, stderr_crlf) = run(&["check", crlf_err.to_str().unwrap()]);
    assert_eq!(code_lf, Some(1));
    assert_eq!(code_crlf, Some(1));
    assert!(stderr_lf.contains("err_lf.nz:3:3"), "{stderr_lf}");
    assert!(stderr_crlf.contains("err_crlf.nz:3:3"), "{stderr_crlf}");
    assert!(stderr_lf.contains("err_lf.nz:5:9"), "{stderr_lf}");
    assert!(stderr_crlf.contains("err_crlf.nz:5:9"), "{stderr_crlf}");

    // `nozomi fmt` keeps the `\r\n` line ends of a file.
    let fmt_file = folder.join("fmt_crlf.nz");
    let unformatted = "let main () =\r\n  let n=1+2\r\n  let s = \"one\r\ntwo\"\r\n  print s.len + n\r\n";
    std::fs::write(&fmt_file, unformatted).unwrap();
    let (code, _, stderr) = run(&["fmt", fmt_file.to_str().unwrap()]);
    assert_eq!(code, Some(0), "fmt stderr: {stderr}");
    assert_eq!(
        std::fs::read_to_string(&fmt_file).unwrap(),
        "let main () =\r\n  let n = 1 + 2\r\n  let s = \"one\r\ntwo\"\r\n  print s.len + n\r\n"
    );
}

/// The interpreter looks a name up when a closure runs, so `run` builds this program.
#[test]
fn a_closure_stays_with_the_borrow_that_it_was_made_with() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/native/closures_and_new_borrows.nz");
    let expected = std::fs::read_to_string(file.with_extension("out")).unwrap();
    assert_eq!(run(&["run", file.to_str().unwrap()]), (Some(0), expected, String::new()));
}

/// Each call of `down` takes much more of the interpreter's stack than a small function does.
const DEEP: &str = "\
let down (n: u64) : u64 =
  if n == 0 then
    0
  else
    let parts = [1i64, 2].map fun x ->
      match x with
        | 1 ->
          let some = [n].map fun k -> if true then (if k > 0 then 1 + down (k - 1) else 0) else 0
          some.sum
        | _ -> 0
    parts.sum

let main () =
  print (down 1000)
  print (down 90_000)
";

#[test]
fn a_deep_recursion_ends_with_an_error() {
    let folder = for_test("deep-recursion");
    std::fs::write(folder.join("deep.nz"), DEEP).unwrap();
    let deep_in = |engine: &str| {
        let mut run = Command::new(env!("CARGO_BIN_EXE_nozomi"));
        let ended = run.env("NOZOMI_ENGINE", engine).args(["run", "deep.nz"]).current_dir(&folder).output().unwrap();
        let text = |bytes| String::from_utf8(bytes).unwrap();
        (ended.status.code(), text(ended.stdout), text(ended.stderr))
    };
    let (code, stdout, stderr) = deep_in("old");
    assert_eq!((code, stdout.as_str()), (Some(1), "1000\n"), "{stderr}");
    assert!(stderr.starts_with("error: the call stack is too deep ("), "{stderr}");

    // The new engine takes less of the stack for a call. How much depends on the processor.
    std::fs::write(folder.join("deep.nz"), DEEP.replace("90_000", "60_000")).unwrap();
    assert_eq!(deep_in("new"), (Some(0), "1000\n60000\n".into(), String::new()));
    std::fs::write(folder.join("deep.nz"), DEEP.replace("90_000", "200_000")).unwrap();
    let (code, stdout, stderr) = deep_in("new");
    assert_eq!((code, stdout.as_str()), (Some(1), "1000\n"), "{stderr}");
    assert!(stderr.starts_with("error: the call stack is too deep ("), "{stderr}");
}

const LONG_SIDES: &str = r##"
let main (which: String) =
  let all = (0i64..20_000).collect
  let mut other = all.clone
  other[9_000] = -1
  let text = "é".repeat 500

  match which with
    | "short" -> assert all[..30] == all[1..31]
    | "middle" -> assert all == other
    | "start" -> assert other == all[1..]
    | "end" -> assert all == all[..19_999]
    | "empty" -> assert all == []
    | "text" -> assert "#{text}a" == "#{text}ü"
    | "same" -> assert all != all.clone
    | _ -> assert all.len < 2
"##;

/// Nobody finds the place in 100 KB of text.
#[test]
fn a_failed_assert_shows_where_long_values_differ() {
    let folder = for_test("long-sides");
    std::fs::write(folder.join("sides.nz"), LONG_SIDES).unwrap();
    assert_eq!(run_in(&folder, &["build", "sides.nz"]), (Some(0), String::new(), String::new()));
    let numbers = |from: i64, to: i64| (from..to).map(|n| n.to_string()).collect::<Vec<_>>().join(", ");
    let begin = |last: &str| format!("[{}, {last}…", numbers(0, 27));

    for (which, left, right) in [
        ("short", format!("[{}]", numbers(0, 30)), format!("[{}]", numbers(1, 31))),
        (
            "middle",
            format!("…93, {}…", numbers(8994, 9017)),
            format!("…93, {}, -1, {}, …", numbers(8994, 9000), numbers(9001, 9017)),
        ),
        ("start", begin("27"), format!("[{}, 2…", numbers(1, 28))),
        ("end", format!("…{}]", numbers(19_993, 20_000)), format!("…{}]", numbers(19_993, 19_999))),
        ("empty", begin("27"), "[]".into()),
        ("text", format!("…{}a\"", "é".repeat(40)), format!("…{}ü\"", "é".repeat(40))),
        ("same", begin("2"), begin("2")),
        ("order", "20000".into(), "2".into()),
    ] {
        let sides = |stderr: &str| -> Vec<String> {
            let lines = stderr.lines().filter(|l| l.starts_with("  left:") || l.starts_with("  right:"));
            lines.map(String::from).collect()
        };
        let (_, _, interpreted) = run_in(&folder, &["run", "sides.nz", which]);
        let built = Command::new(folder.join("sides")).arg(which).output().unwrap();
        let built = String::from_utf8(built.stderr).unwrap();
        assert_eq!(sides(&interpreted), sides(&built), "{which}: {interpreted}");
        assert_eq!(sides(&built), [format!("  left:  {left}"), format!("  right: {right}")], "{which}");
    }

    // Both engines of `nozomi run` can do this one.
    let pushes = "let main () =\n  let mut xs = []\n  let mut ys = []\n  for i in 0i64..900\n    xs.push i\n    \
                  ys.push (if i == 500 then 7 else i)\n  assert xs == ys\n";
    std::fs::write(folder.join("pushes.nz"), pushes).unwrap();

    for engine in ["old", "new"] {
        let mut nozomi = Command::new(env!("CARGO_BIN_EXE_nozomi"));
        let out = nozomi.args(["run", "pushes.nz"]).env("NOZOMI_ENGINE", engine).current_dir(&folder).output().unwrap();
        let said = String::from_utf8(out.stderr).unwrap();
        assert!(said.contains(", 498, 499, 500, 501,") && said.contains(", 498, 499, 7, 501,"), "{engine}: {said}");
        assert!(said.len() < 500, "{engine}: {said}");
    }
}
