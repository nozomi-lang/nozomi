//! `nozomi build` on the same programs the interpreter runs: a native
//! program must print exactly what the interpreter does. And the
//! programs in `tests/ownership-errors/` must fail to build with the errors
//! in `x.expect`, one `line: error[code]: message` per line.
//! `tests/rust-crates/` has the same for programs that use Rust crates.
//!
//! These need `rustc`. Builds aren't optimized here, to keep them fast.

use nozomi_compiler::build::{build, build_changes_in, check, to_rust, BuildError};
use nozomi_compiler::check::check_file_facts;
use nozomi_compiler::disk::{filter_only, for_test, only_filter, run_new, side_by_side};
use nozomi_compiler::eval::{run_checked, run_in};
use nozomi_compiler::link::{link, Linked};
use nozomi_compiler::world::{Output, World};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::OnceLock;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

/// Run `check` on every matching `.nz` file in a folder, returning how many ran.
fn each_matching(folder: &str, check: impl Fn(&Path, &Path) -> Result<(), String> + Sync) -> usize {
    let mut paths: Vec<PathBuf> = std::fs::read_dir(root().join(folder))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "nz"))
        .collect();
    // A program in several files is a folder with a `main.nz`.
    let modules = if folder == "tests/programs" { "tests/modules" } else { folder };
    let folders = std::fs::read_dir(root().join(modules)).unwrap().map(|e| e.unwrap().path().join("main.nz"));
    paths.extend(folders.filter(|p| p.exists()));
    let only = filter_only(&mut paths);
    paths.sort();
    if only.is_none() {
        assert!(!paths.is_empty(), "no programs in {folder}");
    } else if paths.is_empty() {
        return 0;
    }
    let results = side_by_side(&paths, |p| {
        let name = if p.ends_with("main.nz") { p.parent().unwrap() } else { p.as_path() };
        let name = name.file_stem().unwrap().to_string_lossy();
        let work = for_test(&format!("test-{}-{name}", folder.replace('/', "-")));
        let result = check(p, &work);
        let _ = std::fs::remove_dir_all(&work);
        result.map_err(|e| format!("== {name}\n{e}"))
    });
    let failures: Vec<String> = results.into_iter().filter_map(Result::err).collect();
    assert!(failures.is_empty(), "{} of {} programs failed:\n{}", failures.len(), paths.len(), failures.join("\n"));
    paths.len()
}

/// Run `check` on every `.nz` file in a folder (or those matching `NOZOMI_ONLY`).
fn each_program(folder: &str, check: impl Fn(&Path, &Path) -> Result<(), String> + Sync) {
    let ran = each_matching(folder, check);
    assert!(ran > 0, "NOZOMI_ONLY={:?} matched no program in {folder}", only_filter().unwrap_or_default());
}

fn show(e: BuildError) -> String {
    match e {
        BuildError::Tool(m) | BuildError::Elsewhere(m) => m,
        BuildError::Program(errors, sources) => {
            let lines: Vec<String> = errors
                .iter()
                .map(|e| {
                    let (_, text, at) = sources.locate(&e.span);
                    format!("{}: error[{}]: {}", nozomi_compiler::line_col(text, at.start).0, e.code, e.message)
                })
                .collect();
            lines.join("\n")
        }
    }
}

/// Build a program and compare what it prints with its `.out` or `.err`.
fn prints_what_it_should(path: &Path, work: &Path) -> Result<(), String> {
    prints(path, |path, source, program| build(path, source, work, program, false).map(|_| ()), work)
}

/// The same for a program in pieces, as a big one is with `--debug`.
fn prints_the_same_in_pieces(path: &Path, work: &Path) -> Result<(), String> {
    prints(path, |path, source, program| in_pieces(path, source, work, program), work)
}

fn in_pieces(path: &str, source: &str, work: &Path, program: &Path) -> Result<(), BuildError> {
    let kept = work.join("kept");
    build_changes_in(&kept, path, source, work, program)?;
    // If the pieces don't work, it is built as a whole, and nothing is kept.
    let mut kept = std::fs::read_dir(kept).unwrap().map(|build| build.unwrap().path().join("compiled/list"));
    assert!(kept.any(|list| list.exists()), "{path} can't be built in pieces");
    Ok(())
}

fn prints(path: &Path, build: impl Fn(&str, &str, &Path) -> Result<(), BuildError>, work: &Path) -> Result<(), String> {
    // It counts the files that git has here, and an unpacked archive has no git.
    if path.ends_with("git_lines.nz") && !root().join(".git").exists() {
        return Ok(());
    }

    let source = std::fs::read_to_string(path).unwrap();
    let program = work.join("program");
    build(&path.to_string_lossy(), &source, &program).map_err(show)?;
    let args = std::fs::read_to_string(path.with_extension("args")).unwrap_or_default();
    let out =
        run_new(Command::new(&program).args(args.split_whitespace()).current_dir(root())).map_err(|e| e.to_string())?;
    let (stdout, stderr) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));

    if let Ok(expected) = std::fs::read_to_string(path.with_extension("err")) {
        let got = stderr.lines().next().unwrap_or("").trim_start_matches("error: ");
        return if got == expected.trim() && out.status.code() == Some(1) {
            Ok(())
        } else {
            Err(format!("expected the error\n  {}\ngot\n  {stderr}", expected.trim()))
        };
    }

    let expected = std::fs::read_to_string(path.with_extension("out")).unwrap_or_default();

    if stdout == expected && out.status.success() {
        Ok(())
    } else {
        Err(format!("--- expected\n{expected}--- got ({})\n{stdout}{stderr}", out.status))
    }
}

#[test]
fn native_programs_print_what_the_interpreter_does() {
    each_program("tests/programs", prints_what_it_should);
}

#[test]
fn programs_in_pieces_print_the_same() {
    let ran = each_matching("tests/programs", prints_the_same_in_pieces)
        + each_matching("tests/native", prints_the_same_in_pieces);
    assert!(ran > 0, "NOZOMI_ONLY={:?} matched no program", only_filter().unwrap_or_default());
}

/// A debug build gives the variables of the Rust code the names that they have in the program. If
/// one still needs its number there, as `x_2`, the `x_2` of the program is another one.
#[test]
fn a_debug_build_keeps_names_with_numbers_apart() {
    let programs = [
        "changed_borrows",
        "closure_captures",
        "closures_that_change",
        "functions_chosen",
        "funs_in_move_funs",
        "options_of_mut",
        "same_names",
        "steps_of_texts",
        "variables_with_other_borrows",
        "written_by_hand",
    ];

    let results = side_by_side(&programs, |name| {
        let path = root().join("tests/programs").join(name).with_extension("nz");
        let source = std::fs::read_to_string(&path).unwrap();
        let printed = interpreted(&path, &source).unwrap();
        let source = with_names_of_rust(&path, &source, &printed);
        let work = for_test(&format!("names-with-numbers-{name}"));
        let program = work.join("program");
        in_pieces(&path.to_string_lossy(), &source, &work, &program).map_err(|e| format!("{name}: {}", show(e)))?;
        let out = run_new(&mut Command::new(&program)).map_err(|e| e.to_string())?;
        let out = String::from_utf8_lossy(&out.stdout);
        _ = std::fs::remove_dir_all(&work);

        if out == printed {
            Ok(())
        } else {
            Err(format!("{name} prints\n{out}and not\n{printed}"))
        }
    });
    let failures: Vec<String> = results.into_iter().filter_map(Result::err).collect();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The program with names for some variables that others have in its Rust code.
fn with_names_of_rust(path: &Path, source: &str, printed: &str) -> String {
    let rust = to_rust(&path.to_string_lossy(), source).map_err(show).unwrap().source;
    let mut source = source.to_string();
    let mut count = 0;

    for function in rust.split("mod nz {").next().unwrap().split("\nfn ") {
        let mut variables: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();

        for word in function.split("mut ").skip(1).filter_map(|rest| words(rest).next()) {
            if let Some((name, _)) = word.rsplit_once('_').filter(|(_, number)| number.parse::<usize>().is_ok()) {
                variables.entry(name).or_default().insert(word);
            }
        }

        let (alone, several): (Vec<_>, Vec<_>) = variables.iter().partition(|(_, all)| all.len() == 1);
        let mut alone = alone.into_iter().map(|(name, _)| *name);

        for wanted in several.into_iter().flat_map(|(_, all)| all) {
            let other = alone.find_map(|name| {
                let other = renamed(&source, name, wanted);
                (interpreted(path, &other).as_deref() == Some(printed)).then_some(other)
            });
            let Some(other) = other else { break };
            source = other;
            count += 1;
        }
    }

    assert!(count > 0, "{} has no variable for this", path.display());
    source
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric() && c != '_')
}

fn renamed(source: &str, name: &str, new: &str) -> String {
    let (mut out, mut at) = (String::new(), 0);

    for word in words(source).filter(|word| *word == name) {
        let start = word.as_ptr() as usize - source.as_ptr() as usize;
        out += &source[at..start];
        out += new;
        at = start + name.len();
    }

    out + &source[at..]
}

/// What the interpreter prints, if the program has no mistakes.
fn interpreted(path: &Path, source: &str) -> Option<String> {
    let Linked { file, errors, .. } = link(&path.to_string_lossy(), source);
    let (wrong, facts) = check_file_facts(&file);

    if !errors.is_empty() || !wrong.is_empty() {
        return None;
    }

    match run_checked(&file, vec![], Output::Capture(String::new()), facts) {
        (Ok(0), Output::Capture(out)) => Some(out),
        _ => None,
    }
}

/// A program's arguments are read alike, also when they are wrong.
#[test]
fn arguments_are_read_as_the_interpreter_reads_them() {
    let programs: [(&str, &[&[&str]]); 8] = [
        (
            "let main ~(n: u8 = 2) ~(on: bool = false) = print \"#{n} #{on}\"",
            &[&[], &["--n", "7", "--on"], &["--n", "256"], &["--n"], &["--help"]],
        ),
        ("let main n (c: char) = print \"#{n + u8.MAX} #{c}\"", &[&["0", "a"], &["300", "a"], &["0", "ab"], &["0"]]),
        ("let main (s: &str) (xs: Vector<i8>) = print \"#{s} #{xs:?}\"", &[&["a", "1", "-128"], &["a", "128"], &["a"]]),
        (
            "let main (word: String) ~(loud: bool = false) ~(max_n: i8 = 1) = print \"#{word} #{loud} #{max_n}\"",
            &[
                &["hi", "--lowd"],
                &["--lowd", "hi"],
                &["hi", "--max-n", "-3", "--loud"],
                &["hi", "--max_n", "3", "--max-n", "4"],
                &["hi", "--max-n"],
                &["hi", "--max-n=3"],
                &["hi", "--mx-n=3"],
                &["hi", "--loud", "--nothing-like-it"],
                &["-5"],
                &["--", "--lowd"],
                &["--loud", "--", "--", "--help"],
                &["hi", "--lowd", "--help"],
                &["--"],
            ],
        ),
        (
            "let main (words: Vector<String>) = print \"#{words:?}\"",
            &[&["x", "--", "y", "z"], &["--", "y"], &["--"], &["x", "-y"], &["x", "--y"], &["--", "x", "--", "--y"]],
        ),
        ("let main (n: i32) = print n", &[&["-5"], &["--", "-5"], &["--5"]]),
        (
            "let main (word: String) ~(file: String?) ~(max_n: u8?) ~(end: char? = Some '.') =\n  \
             print \"#{word} #{file:?} #{max_n:?} #{end:?}\"",
            &[
                &["hi"],
                &["hi", "--file", "a b", "--max-n", "3", "--end", "!"],
                &["hi", "--max-n", "300"],
                &["hi", "--file"],
                &["--help"],
                &[],
            ],
        ),
        (WITH_DOCS, &[&["--help"], &["x", "--help", "--loud"], &["x"], &["x", "--lowd"]]),
    ];
    let work = for_test("test-arguments");

    for (source, calls) in programs {
        let program = work.join("program");
        build("main.nz", source, &work, &program, false).map_err(show).unwrap();
        let Linked { file, .. } = link("main.nz", source);
        let (errors, facts) = check_file_facts(&file);
        assert!(errors.is_empty(), "{source}: {errors:?}");

        for args in calls {
            let args_owned = args.iter().map(|a| a.to_string()).collect();
            // It calls itself as the built one does.
            let world = World { program: "program".into(), ..World::new(args_owned, Output::Capture(String::new())) };
            let (code, said) = run_in(world, &file, "main", facts.clone());
            let Output::Capture(said) = said else { unreachable!() };
            let built = run_new(Command::new(&program).args(*args)).unwrap();
            // What was asked for is output, and a wrong argument is an error.
            assert!(built.stdout.is_empty() || built.status.success(), "{source} {args:?}");
            assert!(built.stderr.is_empty() || !built.status.success(), "{source} {args:?}");
            let printed = [built.stdout, built.stderr].concat();
            assert_eq!(
                (code.unwrap(), said),
                (built.status.code().unwrap(), String::from_utf8_lossy(&printed).into_owned()),
                "{source} {args:?}"
            );
        }
    }
}

/// `Process.exit`, and a `main` that gives a `u8`. What is printed before comes out first.
#[test]
fn a_program_ends_with_its_own_code() {
    let file = |name: &str| std::fs::read_to_string(root().join(format!("tests/{name}.nz"))).unwrap();
    let anywhere: &[(u8, i32, &str)] = &[
        (0, 0, "text\nend\nstill here\n"),
        (1, 11, ""),
        (2, 12, "text\nway two\n"),
        (3, 13, "text\n"),
        (4, 14, "text\n1\n"),
        (5, 15, "text\n"),
        (6, 16, "text\n"),
        (7, 17, "text\n"),
        (8, 218, "text\n"),
        (9, 19, "text\n"),
        (10, 20, "text\n"),
    ];
    let with_drops: &[(u8, i32, &str)] = &[
        (0, 0, "end of 0\ndrop 0\n"),
        (1, 1, "drop 1\nerror: way one\n"),
        (2, 20, "drop 2\n"),
        (3, 21, "later\n"),
        (4, 4, "end of 4\ndrop 4\n"),
    ];
    let of_main = "let main ~(way: u8 = 0) : Result<u8, String> =\n  fail \"one\" if way == 1\n  Ok (way + 1)\n";
    // Nothing says that this is a code.
    let unwritten = "let main ~(way: u8 = 0) = way + 1\n";
    let any_error: &[(u8, i32, &str)] = &[
        (0, 0, "12\n"),
        (1, 1, "error: too small\n"),
        (2, 1, "error: Empty\n  = help: an `impl Display for Bad` says it in your words\n"),
        (3, 1, "error: Long 7\n  = help: an `impl Display for Bad` says it in your words\n"),
    ];
    let programs = [
        (file("programs/exit_anywhere"), "start\n", anywhere),
        (file("programs/main_any_error"), "", any_error),
        (file("native/exit_code"), "", with_drops),
        (of_main.into(), "", &[(0, 1, ""), (1, 1, "error: one\n"), (6, 7, "")]),
        (unwritten.into(), "", &[(0, 0, ""), (6, 0, "")]),
    ];
    let work = for_test("test-exit-codes");

    for (source, start, ways) in programs {
        let program = work.join("program");
        build("main.nz", &source, &work, &program, false).map_err(show).unwrap();
        let Linked { file, .. } = link("main.nz", &source);
        let (errors, facts) = check_file_facts(&file);
        assert!(errors.is_empty(), "{source}: {errors:?}");

        for (way, code, said) in ways {
            let args = vec!["--way".to_string(), way.to_string()];
            let built = run_new(Command::new(&program).args(&args)).unwrap();
            let printed = String::from_utf8_lossy(&[built.stdout, built.stderr].concat()).into_owned();
            let expected = (*code, format!("{start}{said}"));
            assert_eq!((built.status.code().unwrap(), printed), expected, "{way}: {source}");

            // `nozomi run` builds those with a `Drop` too.
            if !nozomi_compiler::must_build::must_build(&file) {
                let (ended, said) = run_checked(&file, args, Output::Capture(String::new()), facts.clone());
                let Output::Capture(said) = said else { unreachable!() };
                assert_eq!((ended.unwrap(), said), expected, "{way}: {source}");
            }
        }
    }
}

const WITH_DOCS: &str = r##"/// Repeats a "word".
///
/// As often as it is told.
let main
  /// The \word\, or `#{word}`.
  word
  ~(loud = false)
  /// How often,
  /// from 0 on.
  ~(max_n: u8 = 1)
  // Not a doc.
  ~(end: String = ".") =
    print "#{word} #{loud} #{max_n}#{end}"
"##;

/// `--help` shows the docs of `main` and of its parameters, and a mistake only the usage.
#[test]
fn help_shows_the_docs() {
    let usage = "usage: main WORD [--loud] [--max-n VALUE] [--end VALUE]\n";
    let help = r##"Repeats a "word".

As often as it is told.

usage: main WORD [--loud] [--max-n VALUE] [--end VALUE]

  WORD           The \word\, or `#{word}`.
  --loud
  --max-n VALUE  How often,
                 from 0 on. [default: 1]
  --end VALUE    [default: "."]
"##;
    let only_about = "/// Says a word.\nlet main (word: String) = print word\n";

    for (source, args, code, said) in [
        (WITH_DOCS, vec!["--help"], 0, help),
        (WITH_DOCS, vec![], 2, usage),
        (WITH_DOCS, vec!["hi"], 0, "hi false 1.\n"),
        (only_about, vec!["--help"], 0, "Says a word.\n\nusage: main WORD\n"),
    ] {
        let Linked { file, .. } = link("main.nz", source);
        let (errors, facts) = check_file_facts(&file);
        assert!(errors.is_empty(), "{errors:?}");
        let args = args.into_iter().map(String::from).collect();
        let (result, Output::Capture(out)) = run_checked(&file, args, Output::Capture(String::new()), facts) else {
            unreachable!()
        };
        assert_eq!((result.unwrap(), out.as_str()), (code, said));
    }
}

/// What the program says about its arguments, for a wrong one.
#[test]
fn a_wrong_flag_is_named() {
    let source = "let main (word: String) ~(loud: bool = false) ~(max_n: u8 = 1) = print \"#{word} #{loud} #{max_n}\"";
    let Linked { file, .. } = link("main.nz", source);
    let (_, facts) = check_file_facts(&file);
    let usage = "usage: main WORD [--loud] [--max-n VALUE]\n";

    for (args, code, said) in [
        ("hi --loud", 0, "hi true 1\n".to_string()),
        ("--lowd hi", 2, format!("there is no flag `--lowd`: did you mean `--loud`?\n{usage}")),
        ("hi --colour", 2, format!("there is no flag `--colour`\n{usage}")),
        ("hi --max-n=4", 2, format!("there is no flag `--max-n=4`: did you mean `--max-n 4`?\n{usage}")),
        ("hi --max-n", 2, format!("`--max-n` needs a value\n{usage}")),
        ("-- --lowd", 0, "--lowd false 1\n".to_string()),
        ("hi --help", 0, format!("{usage}\n  WORD\n  --loud\n  --max-n VALUE  [default: 1]\n")),
    ] {
        let args = args.split(' ').map(String::from).collect();
        let (result, Output::Capture(out)) = run_checked(&file, args, Output::Capture(String::new()), facts.clone())
        else {
            unreachable!()
        };
        assert_eq!((result.unwrap(), out), (code, said));
    }
}

/// The README's programs.
#[test]
fn the_examples_work() {
    each_program("examples", prints_what_it_should);
}

/// What `nozomi run` can't do yet.
#[test]
fn programs_only_the_backend_runs() {
    each_program("tests/native", prints_what_it_should);
}

/// The Rust for every program, without the runtime. Several tests look at it.
fn all_generated() -> &'static [(PathBuf, String)] {
    static ALL: OnceLock<Vec<(PathBuf, String)>> = OnceLock::new();
    let folders = ["tests/programs", "tests/native", "examples"].map(|f| std::fs::read_dir(root().join(f)).unwrap());
    let paths = folders.into_iter().flatten().map(|e| e.unwrap().path());
    let mut programs: Vec<PathBuf> = paths.filter(|p| p.extension().is_some_and(|e| e == "nz")).collect();
    let only = filter_only(&mut programs);
    assert!(!programs.is_empty(), "NOZOMI_ONLY={:?} matched no program", only.unwrap_or_default());
    let to_rust = |path: &PathBuf| {
        let source = std::fs::read_to_string(path).unwrap();
        let rust = nozomi_compiler::build::to_rust(&path.to_string_lossy(), &source)
            .unwrap_or_else(|e| panic!("{}: {}", path.display(), show(e)))
            .source;
        (path.clone(), rust.split("mod nz {").next().unwrap().to_string())
    };
    ALL.get_or_init(|| side_by_side(&programs, to_rust))
}

/// Two sides that need each other, with more items than room.
const TWO_SIDES: &str = "\
let main () =
  let jobs: CoreChannel<u32> = CoreChannel.new 2
  let sides: Range<u32> = 0..2
  par for side in sides
    if side == 0 then
      for n in 0..5
        _ = await jobs.send n
      jobs.close
    else
      while true
        let Ok n = await jobs.recv else break
        print n
";

/// A program as on a computer with this many cores: what it prints, and its error.
fn with_cores(name: &str, source: &str, cores: usize) -> (String, String) {
    with_changes(&format!("{cores}-cores-{name}"), source, &[(ASKS_FOR_CORES, &cores.to_string())])
}

const ASKS_FOR_CORES: &str = "std::thread::available_parallelism().map_or(1, |n| n.get())";

/// The same for a program whose Rust has something else in these places.
fn with_changes(name: &str, source: &str, changes: &[(&str, &str)]) -> (String, String) {
    let work = for_test(&format!("test-{name}"));
    let mut source = to_rust(&format!("{name}.nz"), source).map_err(show).unwrap().source;

    for (from, to) in changes {
        assert!(source.contains(from), "{from}");
        source = source.replace(from, to);
    }

    std::fs::write(work.join("main.rs"), source).unwrap();
    let out = Command::new("rustc")
        .args(["--edition=2024", "-Awarnings", "-Copt-level=1", "main.rs", "-o", "program"])
        .current_dir(&work)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let out = run_new(&mut Command::new(work.join("program"))).unwrap();
    let _ = std::fs::remove_dir_all(&work);
    (String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

/// The inner loop can't have the threads of the outer one.
const LOOPS: &str = "
let async add (done: &Atomic<usize>) =
  _ = await Time.sleep (millis 1)
  _ = done.fetch_add 1 .Relaxed

let main () =
  let done: Atomic<usize> = Atomic.new 0

  par for n in 0usize..2
    if n == 0 then
      par for _ in 0..50
        await add done

  print (done.load .Relaxed)
";

const WAITING_LOOPS: &str = "
let async wait (never: &CoreChannel<u8>) =
  _ = await never.recv

let main () =
  let never: CoreChannel<u8> = CoreChannel.new 1

  par for n in 0usize..2
    if n == 0 then
      par for _ in 0..4
        await wait never
";

/// The system may have no more threads. A stack of this size is too much for it as well.
#[test]
fn no_round_is_lost_without_threads() {
    let run = |name: &str, source: &str, most: usize| {
        let size = format!(
            "stack_size({{
                static STARTED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
                if STARTED.fetch_add(1, Order::Relaxed) < {most} {{ 1 << 28 }} else {{ 1 << 60 }}
            }});"
        );
        let changes = [(ASKS_FOR_CORES, "4"), ("stack_size(1 << 28);", &size)];
        with_changes(&format!("{most}-threads-{name}"), source, &changes)
    };
    let none = "error: the system has no more threads\n --> a `par for`\n";
    assert_eq!(run("loops", LOOPS, 0), (String::new(), none.to_string()));
    assert_eq!(run("loops", LOOPS, 1), ("50\n".to_string(), String::new()));
    assert_eq!(run("loops", LOOPS, 4), ("50\n".to_string(), String::new()));
    // Those that didn't start don't count as threads that could still send something.
    let (_, error) = run("waiting", WAITING_LOOPS, 2);
    assert!(error.starts_with("error: every thread waits for a `CoreChannel`"), "{error}");
}

/// Not even the one that `main` runs on.
#[test]
fn a_program_without_its_first_thread_says_so() {
    let changes = [("const STACK: usize = 1 << 30;", "const STACK: usize = 1 << 60;")];
    let expected = (String::new(), "error: cannot start the program's thread\n".to_string());

    for (name, source) in [("threads", LOOPS), ("no-threads", "let main () = print \"one\"")] {
        assert_eq!(with_changes(&format!("no-first-{name}"), source, &changes), expected, "{name}");
    }
}

#[test]
fn a_task_that_stops_no_other_says_why_it_failed() {
    let source = "let async failing () : Result<(), String> = Err \"no luck\"\n\nlet async main () =\n  \
                  await Task.scope fun tasks ->\n    tasks.spawn_isolated failing\n  print \"end\"\n";
    let work = for_test("isolated-task");
    build("isolated.nz", source, &work, &work.join("program"), false).map_err(show).unwrap();
    let out = run_new(&mut Command::new(work.join("program"))).unwrap();
    let _ = std::fs::remove_dir_all(&work);
    assert_eq!(String::from_utf8_lossy(&out.stderr), "error: a task failed: no luck\n");
    assert_eq!(String::from_utf8_lossy(&out.stdout), "end\n");
}

#[test]
fn core_channels_work_with_any_number_of_cores() {
    let folder = root().join("tests/native");
    let read = |file: &str| std::fs::read_to_string(folder.join(file)).unwrap();

    let names = ["core_channel", "core_channel_stress", "core_channel_rounds"];
    let all: Vec<_> = [1, 2].into_iter().flat_map(|cores| names.map(|name| (name, cores))).collect();

    side_by_side(&all, |&(name, cores)| {
        let (printed, error) = with_cores(name, &read(&format!("{name}.nz")), cores);
        assert_eq!(printed, read(&format!("{name}.out")), "{name} with {cores} cores\n{error}");
    });

    for cores in [1, 2] {
        let start = std::time::Instant::now();
        let (_, error) = with_cores("forgot", &read("core_channel_waits_forever.nz"), cores);
        assert!(start.elapsed().as_secs() < 500, "it waited for a deadline that nobody needs");
        assert!(error.contains(read("core_channel_waits_forever.err").trim()), "{cores} cores\n{error}");
        assert!(error.contains("help: call `close`"), "{error}");
    }
}

/// With one core, the second side never starts.
#[test]
fn a_program_says_that_it_has_too_few_threads() {
    assert_eq!(with_cores("sides", TWO_SIDES, 2), ("0\n1\n2\n3\n4\n".into(), String::new()));
    let (_, error) = with_cores("sides", TWO_SIDES, 1);
    let expected = "error: every thread waits for a `CoreChannel`, and 1 round of this `par for` hasn't started: \
                    there is only 1 thread for 2 rounds\n --> 1-cores-sides.nz:4:19\n  help: put the sides";
    assert!(error.starts_with(expected), "{error}");
}

/// Any `rustc` can compile a program, also one with SIMD types.
#[test]
fn no_program_needs_unstable_rust() {
    for (path, rust) in all_generated() {
        assert!(!rust.contains("#![feature("), "{}", path.display());
    }
}

/// `RUSTC_BOOTSTRAP=-1` makes a nightly `rustc` as strict as a stable one.
#[test]
fn stable_rust_is_enough() {
    let work = for_test("stable");

    for name in [
        "programs/vectors_of_borrows",
        "programs/string_search",
        "programs/lanes",
        "programs/lanes_everywhere",
        "native/async_tasks",
        "native/net",
    ] {
        let path = root().join("tests").join(name).with_extension("nz");
        let source = std::fs::read_to_string(&path).unwrap();
        let rust = nozomi_compiler::build::to_rust(&path.to_string_lossy(), &source).map_err(show).unwrap().source;
        std::fs::write(work.join("main.rs"), rust).unwrap();
        let out = Command::new("rustc")
            .args(["--edition=2024", "--emit=metadata", "main.rs"])
            .env("RUSTC_BOOTSTRAP", "-1")
            .current_dir(&work)
            .output()
            .unwrap();
        assert!(out.status.success(), "{name}: {}", String::from_utf8_lossy(&out.stderr));
    }
}

/// The names of the Vectors that get the memory for all rounds of a loop at once.
fn filled_at_once(program: &str) -> Vec<String> {
    let path = root().join("tests").join(program);
    let source = std::fs::read_to_string(&path).unwrap();
    let rust = nozomi_compiler::build::to_rust(&path.to_string_lossy(), &source).map_err(show).unwrap().source;
    let name = |place: &str| {
        let names = place.split(|c: char| !c.is_alphanumeric() && c != '_').filter(|name| !name.is_empty());
        let name = names.last().unwrap().trim_start_matches("f_");
        name.trim_end_matches(|c: char| c == '_' || c.is_ascii_digit()).to_string()
    };
    let places = rust.lines().filter_map(|line| line.split_once("= nz::Room::new(")?.1.split_once(", &"));
    let mut places: Vec<String> = places.map(|(place, _)| name(place)).collect();
    places.sort_unstable();
    places
}

/// The loops of this program that push exactly once each round, and no others: one that stops
/// early or skips a round could get memory that it never needs.
#[test]
fn a_loop_that_pushes_each_round_gets_its_memory_at_once() {
    let places = filled_at_once("programs/push_each_round.nz");
    assert_eq!(places, ["below", "below", "bytes", "chosen", "even", "lines", "odd", "out", "sizes"]);
}

/// Each loop of this program goes over something else, and all of them have to build.
#[test]
fn every_kind_of_loop_gets_its_memory_at_once() {
    let path = root().join("tests/native/push_in_every_loop.nz");
    let source = std::fs::read_to_string(path).unwrap();
    let pushes = source.lines().filter_map(|line| line.trim().split_once(".push "));
    let mut pushed: Vec<&str> = pushes.map(|(place, _)| place.rsplit('.').next().unwrap()).collect();
    // `places[0].push 9` isn't in a loop.
    pushed.retain(|name| !name.contains('['));
    pushed.sort_unstable();

    let mut places = filled_at_once("native/push_in_every_loop.nz");
    // There is a `copy` for each type that it gets.
    places.dedup();
    pushed.dedup();
    assert_eq!(places, pushed);
}

/// `Vector` is `std/core/vector.nz`, never Rust's `Vec`.
#[test]
fn programs_have_their_own_vector() {
    for (path, rust) in all_generated() {
        let found = rust.lines().find(|l| l.contains("Vec<") || l.contains("Vec::") || l.contains("vec!["));
        assert!(found.is_none(), "{} uses Rust's Vec: {}", path.display(), found.unwrap());
    }
}

/// `String` is `std/core/string.nz`, never Rust's, and a literal doesn't
/// allocate.
#[test]
fn programs_have_their_own_string() {
    for (path, rust) in all_generated() {
        assert!(rust.contains("\nstruct String {"), "{} has no String of its own", path.display());
        let found = rust.lines().find(|l| l.contains("std::string") || l.contains("String::from("));
        assert!(found.is_none(), "{} uses Rust's String: {}", path.display(), found.unwrap());
    }
}

#[test]
fn ownership_mistakes_get_the_right_errors() {
    each_program("tests/ownership-errors", fails_as_it_should);
}

/// `rustc` finds some of them, each in another piece.
#[test]
fn mistakes_in_pieces_get_the_same_errors() {
    each_program("tests/ownership-errors", |path, work| {
        let source = std::fs::read_to_string(path).unwrap();
        let built = in_pieces(&path.to_string_lossy(), &source, work, &work.join("program"));
        is_expected(path, &built.err().map(show).unwrap_or_default())
    });
}

#[test]
fn what_cant_be_built_yet_is_an_error() {
    each_program("tests/build-errors", fails_as_it_should);
}

/// Build a program and compare its errors with its `.expect`. `nozomi check`
/// finds the same ones.
fn fails_as_it_should(path: &Path, work: &Path) -> Result<(), String> {
    let source = std::fs::read_to_string(path).unwrap();
    let checked = check(&path.to_string_lossy(), &source).err().map(show).unwrap_or_default();
    let got = build_errors(path, &source, work);

    if checked != got {
        return Err(format!("--- check\n{checked}\n--- build\n{got}"));
    }

    is_expected(path, &got)
}

/// Only `rustc` finds these errors, since the signatures of the crate don't show them.
fn fails_only_in_build(path: &Path, work: &Path) -> Result<(), String> {
    let source = std::fs::read_to_string(path).unwrap();

    if let Err(e) = check(&path.to_string_lossy(), &source) {
        return Err(format!("--- check\n{}", show(e)));
    }

    is_expected(path, &build_errors(path, &source, work))
}

fn build_errors(path: &Path, source: &str, work: &Path) -> String {
    match build(&path.to_string_lossy(), source, work, &work.join("program"), false) {
        Ok(_) => "no error".to_string(),
        Err(e) => show(e),
    }
}

fn is_expected(path: &Path, got: &str) -> Result<(), String> {
    let expected = std::fs::read_to_string(path.with_extension("expect")).unwrap_or_default();

    if got == expected.trim() {
        Ok(())
    } else {
        Err(format!("--- expected\n{}\n--- got\n{got}", expected.trim()))
    }
}

/// A number is written straight into the text that it is pushed to.
#[test]
fn a_pushed_number_needs_no_temporary_string() {
    let source = "let main () =\n  let mut text = \"\"\n  for i in 0..text.len + 9\n    text.push_str \"#{i}:#{0.5}\\n\"\n  print text\n";
    let rust = nozomi_compiler::build::to_rust("push.nz", source).map_err(show).unwrap().source;
    let main = rust.split("fn main_").nth(1).unwrap().split("\nfn ").next().unwrap();
    assert!(!main.contains("string_with_capacity(") && !main.contains("string_push_str("), "{main}");
}

/// A long text isn't kept until the end, but stays between what is printed around it.
#[test]
fn a_long_text_is_printed_in_its_place() {
    let work = for_test("test-long-text");
    let source = "let main () =\n  let long = \"0123456789\".repeat 100_000\n  print \"before\"\n  print long\n  print \"after\"\n";
    let program = work.join("program");
    build("long.nz", source, &work, &program, false).map_err(show).unwrap();
    let out = run_new(&mut Command::new(&program)).unwrap();
    assert!(out.stdout == format!("before\n{}\nafter\n", "0123456789".repeat(100_000)).into_bytes());
}

/// At most how many bytes a program asked for that it had not given back yet.
fn most_memory(name: &str, source: &str) -> usize {
    const COUNTED: &str = "
struct Counted;
static NOW: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static MOST: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
unsafe impl std::alloc::GlobalAlloc for Counted {
    unsafe fn alloc(&self, layout: std::alloc::Layout) -> *mut u8 {
        let now = NOW.fetch_add(layout.size(), std::sync::atomic::Ordering::Relaxed) + layout.size();
        MOST.fetch_max(now, std::sync::atomic::Ordering::Relaxed);
        unsafe { std::alloc::System.alloc(layout) }
    }
    unsafe fn dealloc(&self, block: *mut u8, layout: std::alloc::Layout) {
        NOW.fetch_sub(layout.size(), std::sync::atomic::Ordering::Relaxed);
        unsafe { std::alloc::System.dealloc(block, layout) }
    }
}
";
    let work = for_test(name);
    let rust = nozomi_compiler::build::to_rust("main.nz", source).map_err(show).unwrap().source;
    let (own, main) = ("static MEMORY: nz::SmallBlocks = nz::SmallBlocks;", "        main_01();\n");
    assert!(rust.contains(own) && rust.contains(main), "{rust}");
    let said = "        main_01();\n        eprintln!(\"{}\", MOST.load(std::sync::atomic::Ordering::Relaxed));\n";
    let rust = rust.replace(own, "static MEMORY: Counted = Counted;").replace(main, said) + COUNTED;
    std::fs::write(work.join("main.rs"), rust).unwrap();
    let args = ["--edition=2024", "-Copt-level=1", "-Awarnings", "main.rs", "-o", "program"];
    let out = Command::new("rustc").args(args).current_dir(&work).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let out = run_new(&mut Command::new(work.join("program"))).unwrap();
    String::from_utf8(out.stderr).unwrap().trim().parse().unwrap()
}

/// A node has at most 32 keys. Its room for them was 60 if it came from a split. A small map has
/// room for 4.
#[test]
fn a_sorted_map_has_no_room_that_it_never_needs() {
    let map = |keys: usize| {
        let source = format!(
            "use Nozomi.SortedMap

let main () =
  let mut map: SortedMap<u64, u64> = SortedMap.new
  let mut key: u64 = 42

  for _ in 0..{keys}
    key = key *% 6364136223846793005 +% 1442695040888963407
    _ = map.insert (key >> 20) 1

  print map.len
"
        );
        most_memory(&format!("test-sorted-map-{keys}"), &source)
    };
    let (none, few, many) = (map(0), map(3), map(20_000));
    assert!(few - none <= 2 * 4 * 8, "{none} {few}");
    assert!((many - none) / 20_000 <= 32, "{none} {many}");
}

/// A pipe holds 64 KB. A program that writes a little more at once waits until someone reads, and
/// then a second time for the rest. Here nobody reads before the program has gone on.
#[cfg(unix)]
#[test]
fn the_lines_that_wait_fit_in_a_pipe() {
    let work = for_test("test-full-pipe");
    let source = "let main path =
  let line = \"x\".repeat 99
  for _ in 0..656
    print line
  try Fs.write path \"went on\"
";
    let (program, file) = (work.join("program"), work.join("went-on"));
    build("main.nz", source, &work, &program, false).map_err(show).unwrap();
    _ = std::fs::remove_file(&file);
    let mut child = Command::new(&program).arg(&file).stdout(std::process::Stdio::piped()).spawn().unwrap();
    let start = std::time::Instant::now();

    while !file.exists() && start.elapsed().as_secs() < 20 {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }

    let went_on = file.exists();
    let out = child.stdout.take().map(std::io::read_to_string).unwrap().unwrap();
    assert!(child.wait().unwrap().success() && out == ("x".repeat(99) + "\n").repeat(656));
    assert!(went_on, "the program waited for someone who reads");
}

/// What a program doesn't need for its arguments isn't in it, because that isn't small.
#[test]
fn a_program_has_only_what_its_arguments_need() {
    let work = for_test("test-no-usage");
    let has = |name: &str, source: &str| {
        let program = work.join(name).join("program");
        build("main.nz", source, &work.join(name), &program, true).map_err(show).unwrap();
        let bytes = std::fs::read(&program).unwrap();
        // The linker of Linux can keep a text of a function that it leaves out, so this is the name of one.
        let of_flags = if cfg!(target_os = "linux") { "9arguments8distance" } else { "did you mean" };
        ["usage: ", of_flags].map(|text| bytes.windows(text.len()).any(|part| part == text.as_bytes()))
    };
    let none = has("none", "let main () = print \"hello\"\n");
    let word = has("word", "let main (name: String) = print name\n");
    let flag = has("flag", "let main ~(name: String) = print name\n");
    assert_eq!([none, word, flag], [[false, false], [true, false], [true, true]]);
}

/// The linker of a Mac would list each public function of Rust's library, and that isn't small.
#[cfg(target_os = "macos")]
#[test]
fn a_program_offers_no_functions_to_others() {
    let work = for_test("test-offers");
    let program = work.join("program");
    build("main.nz", "let main () = print \"hello\"\n", &work, &program, true).map_err(show).unwrap();
    let out = Command::new("nm").arg("-gU").arg(&program).output().unwrap();
    let names: Vec<String> =
        String::from_utf8_lossy(&out.stdout).lines().map(|line| line.rsplit(' ').next().unwrap().into()).collect();
    assert_eq!(names, ["_main"]);
}

/// Each `alloc` and `dealloc` finds the blocks of its thread without a call.
#[cfg(target_os = "macos")]
#[test]
fn small_blocks_are_found_without_a_call() {
    let work = for_test("test-small-blocks");
    let program = work.join("program");
    let source =
        "let main () =\n  let words: Vector<String> = [1u32, 2, 3].map (fun n -> \"word #{n}\")\n  print (words.join \" \")\n";
    build("main.nz", source, &work, &program, true).map_err(show).unwrap();
    let shown = |tool: &str, option: &str| {
        let out = Command::new(tool).arg(option).arg(&program).output().unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    assert!(shown("nm", "-a").contains("small_blocks4MINE"), "the blocks have another name now");
    let code = shown("otool", "-tV");
    // The one is in `keep_blocks`, at the start of the program.
    let calls = code.lines().filter(|line| line.contains("\tbl\t") && line.contains("small_blocks4MINE")).count();
    assert!(calls <= 1, "{calls} calls");
}

/// The threads of Rust's library add 28 KB, so only a program that starts some has them.
#[cfg(target_os = "macos")]
#[test]
fn a_program_without_threads_has_none_of_rusts() {
    let work = for_test("test-no-threads");
    let has_threads = |name: &str, source: &str| {
        let program = work.join(name).join("program");
        build("main.nz", source, &work.join(name), &program, true).map_err(show).unwrap();
        let out = Command::new("nm").arg(&program).output().unwrap();
        String::from_utf8_lossy(&out.stdout).contains("spawn_unchecked")
    };
    assert!(!has_threads("none", "let main () = print \"hello\"\n"));
    assert!(has_threads("some", "let main () =\n  par for n in 0..3u32\n    print n\n"));
}

/// Also on a thread of its own. `nozomi run` counts the calls. Where nobody has tried to show them,
/// it ends as a program of Rust does.
#[cfg(unix)]
#[test]
fn a_full_stack_says_so() {
    let work = for_test("test-full-stack");
    let down = "let down (n: u64) : u64 = if n == 0 then 0 else 1 + n % 3 + down (n + 1)\n\n";
    let even = "let even (n: u64) : u64 = if n == 0 then 0 else n % 3 + odd (n + 1)\n\n\
                let odd (n: u64) : u64 = if n == 0 then 1 else n % 7 + even (n + 1)\n\n";
    let short = "let deep (n: u64) : u64 = if n == 0 then 0 else 1 + deep (n + 1)\n\n";
    let library = "let sum (all: &[u64]) (n: u64) : u64 = all.map(fun x -> x + sum all (n + 1)).sum\n\n";
    let main = "let main () =\n  print \"start\"\n";
    let again = |name: &str, column: usize| {
        format!(" --> main.nz:1:{column}\n  in `{name}`, called at main.nz:1:{column}, again and again\n")
    };
    let both = "  in `even`, called at main.nz:3:56\n  in `odd`, called at main.nz:1:57\n".repeat(4);
    let programs = [
        ("one", format!("{down}{main}  print (down 1)\n"), again("down", 61)),
        (
            "many",
            format!("{down}{main}  par for n in 0..1u32\n    if n > 5 then print n\n  print (down 1)\n"),
            again("down", 61),
        ),
        ("inside", format!("{down}{main}  par for n in 1..9u64\n    print (down n)\n"), again("down", 61)),
        ("short", format!("{short}{main}  print (deep 1)\n"), again("deep", 53)),
        ("library", format!("{library}{main}  let all = [1u64, 2]\n  print (sum all 1)\n"), again("sum", 61)),
        ("two", format!("{even}{main}  print (even 1)\n"), format!(" --> main.nz:3:56\n{both}  and so on\n")),
    ];

    for (name, source, calls) in programs {
        let program = work.join(name).join("program");
        build("main.nz", &source, &work.join(name), &program, true).map_err(show).unwrap();
        let out = run_new(&mut Command::new(&program)).unwrap();
        let errors = String::from_utf8_lossy(&out.stderr);

        if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
            // Which of the two is the last one depends on their frames.
            let other = calls.replace("3:56", "?").replace("1:57", "3:56").replace('?', "1:57");
            let other = other.replace("even", "?").replace("odd", "even").replace('?', "odd");
            let expected = [calls, other].map(|calls| format!("error: the call stack is too deep\n{calls}"));
            assert!(expected.contains(&errors.to_string()), "{name}: {errors}");
            assert_eq!(String::from_utf8_lossy(&out.stdout), "start\n", "{name}");
            assert_eq!(out.status.code(), Some(1), "{name}");
        } else {
            // A thread of a `par for` has no name there.
            let thread = if name == "inside" { "<unknown>" } else { "main" };
            assert!(errors.contains(&format!("\nthread '{thread}' (")), "{name}: {errors}");
            let end = ") has overflowed its stack\nfatal runtime error: stack overflow, aborting\n";
            assert!(errors.ends_with(end), "{name}: {errors}");
            assert!(!out.status.success(), "{name}");
        }
    }
}

/// `rustc` optimizes modules at the same time, and a small program needs none.
#[test]
fn only_a_big_program_is_divided_into_modules() {
    let modules = |functions: usize| {
        let all = (1..functions).map(|n| format!("let f{n} (x: u32) : u32 = f{} x + 1\n\n", n - 1));
        let all: String = all.collect();
        let source = format!("let f0 (x: u32) : u32 = x\n\n{all}let main () = print (f{} 1)\n", functions - 1);
        let rust = nozomi_compiler::build::to_rust("big.nz", &source).map_err(show).unwrap().source;
        rust.matches("\nmod part_").count()
    };
    assert_eq!(modules(40), 0);
    assert!((1..5).contains(&modules(60)), "{}", modules(60));
    assert!((1..10).contains(&modules(300)), "{}", modules(300));
    assert!((16..=100).contains(&modules(5000)), "{}", modules(5000));
}

/// Each module gets a copy of a function that `rustc` can put into its callers, and optimizes it
/// again. A loop is fast through that if it uses the library, so more of its functions can, and
/// more of all if the program isn't so big.
#[test]
fn a_long_function_of_a_big_program_is_only_in_one_module() {
    for (functions, is_big) in [(60, false), (300, true)] {
        let small: String = (0..functions).map(|n| format!("let f{n} (x: u32) : u32 = x + {n}\n\n")).collect();
        let all: String = (0..functions).map(|n| format!("  total += f{n} x\n")).collect();
        let long = "  total = total * 3 + x\n".repeat(8);
        let source = format!(
            "{small}let long (x: u32) : u32 =\n  let mut total = 0\n{long}  total\n\n\
             let main () =\n  let x = 1\n  let mut total = long x\n{all}  let mut counts: Map<String, u32> = Map.new\n  \
             for word in \"a b a\".words\n    counts[word] += total\n  print \"#{{counts:?}}\"\n"
        );
        let rust = nozomi_compiler::build::to_rust("big.nz", &source).map_err(show).unwrap().source;
        let is_inline = |name: &str| {
            let at = rust.find(&format!("fn {name}")).unwrap_or_else(|| panic!("there is no {name}"));
            rust[..at].ends_with("#[inline]\npub(crate) ")
        };
        assert!(is_inline("f7_"));
        assert_eq!(is_inline("long_"), !is_big, "{functions}");
        assert!(is_inline("entry_0"));
    }
}

#[test]
fn a_divided_program_prints_the_same() {
    for name in ["borrows_in_structs", "get_mut", "library"] {
        let path = root().join(format!("tests/programs/{name}.nz"));
        let source = std::fs::read_to_string(&path).unwrap();
        let rust = nozomi_compiler::build::to_rust(&path.to_string_lossy(), &source).map_err(show).unwrap().source;
        assert!(rust.contains("\nmod part_"), "{name} is too small for this test now");
        let work = for_test(&format!("test-divided-{name}"));
        let program = work.join("program");
        build(&path.to_string_lossy(), &source, &work, &program, true).map_err(show).unwrap();
        let out = run_new(Command::new(&program).current_dir(root())).unwrap();
        let _ = std::fs::remove_dir_all(&work);
        let expected = std::fs::read_to_string(path.with_extension("out")).unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout), expected, "{name}");
    }
}

/// The empty places of a tree need no memory of their own, and a value has one
/// box, however many trees are in it.
#[test]
fn a_tree_has_one_box_for_each_node() {
    let source = "struct Node
  key: u32
  left: Node?
  right: Node?

enum Tree
  | Leaf
  | Both Tree Tree

let main () =
  let node = Node { key: 1, left: None, right: None }
  let tree: Tree = .Both .Leaf .Leaf
  match tree with
    | .Leaf -> print node.key
    | .Both _ _ -> print (node.key + 1)
";
    let rust = nozomi_compiler::build::to_rust("tree.nz", source).map_err(show).unwrap().source;
    let program = rust.split("mod nz {").next().unwrap();
    assert_eq!(program.matches(": Box<").count() + program.matches("(Box<").count(), 2, "{program}");
    assert_eq!(program.matches("Box::new(").count(), 2, "{program}");
}

/// How many boxes each function of this program fills again.
#[test]
fn a_new_value_gets_the_box_of_the_old_one() {
    let source = include_str!("../../../tests/programs/boxes_filled_again.nz");
    let rust = nozomi_compiler::build::to_rust("boxes.nz", source).map_err(show).unwrap().source;
    let program = rust.split("mod nz {").next().unwrap();
    let filled = |name: &str| {
        let function = program.split("\nfn ").find(|f| f.starts_with(&format!("{name}_"))).unwrap();
        function.matches("nz::emptied(").count()
    };
    let expected = [
        ("swap", 2),
        ("more", 2),
        ("turn", 2),
        ("checked", 2),
        ("early", 1),
        ("guarded", 3),
        ("lent", 1),
        ("in_a_loop", 1),
        ("insert", 1),
        ("rename", 1),
        ("reverse", 1),
        // It may be called more than once.
        ("in_a_function", 0),
        // The box would have to last as long as what the new value borrows.
        ("longer", 0),
    ];

    for (name, count) in expected {
        assert_eq!(filled(name), count, "`{name}`");
    }
}

#[test]
fn texts_write_and_lend_without_a_temporary_string() {
    let source = include_str!("../../../benches/texts.nz");
    let rust = nozomi_compiler::build::to_rust("texts.nz", source).map_err(show).unwrap().source;
    let main = rust.split("fn main_").nth(1).unwrap().split("\nfn ").next().unwrap();
    assert!(main.contains("nz::string_part("), "{main}");
    assert!(!main.contains("string_with_capacity(") && !main.contains("string_clone("), "{main}");
}

/// Rust can only look at many bytes at a time if no byte decides what runs next.
#[test]
fn a_constant_list_is_made_once() {
    let source = "const PRIMES: Vector<u32> = [2, 3, 5]
const STEPS: Vector<(char, i32)> = [('a', 1), ('b', -2)]
let pick (i: usize) = PRIMES[i]
let main () = print \"#{pick 1} #{PRIMES.contains 5} #{(u32x2.load PRIMES 1).sum} #{STEPS[usize.from (pick 0) - 1].1}\"";
    let rust = nozomi_compiler::build::to_rust("primes.nz", source).map_err(show).unwrap().source;
    assert!(!rust.contains("nz::vector([2_u32"), "it is made where it is used");
    assert!(!rust.contains("vector_remove((&mut nz::vector("), "it is made to take one item");
}

#[test]
fn counting_bytes_has_no_jumps() {
    let source = include_str!("../../../comparisons/tools/count.nz");
    let rust = nozomi_compiler::build::to_rust("count.nz", source).map_err(show).unwrap().source;
    let function = |name: &str| rust.split(name).nth(1).unwrap().split("\nfn ").next().unwrap();
    let (lines, words) = (function("\nfn count_lines"), function("\nfn count_words"));
    assert!(lines.contains("nz::items_count_bytes("), "{lines}");
    assert!(!words.contains("&&") && !words.contains("||"), "{words}");
}

/// If a struct or an enum is copied before `enumerate` or `filter`, `rustc` writes it in pieces
/// that overlap, and to read it then can mean to wait for them.
#[test]
fn a_chain_copies_an_item_at_its_end() {
    let source = include_str!("../../../tests/programs/copied_last.nz");
    let rust = nozomi_compiler::build::to_rust("copied_last.nz", source).map_err(show).unwrap().source;
    let main = rust.split("fn main_").nth(1).unwrap().split("\nfn ").next().unwrap();
    assert_eq!(main.matches(".iter().enumerate().map(|(i, x)| (i, *x))").count(), 3, "{main}");
    assert_eq!(main.matches("nz::steps_filter_late(").count(), 2, "{main}");
    // Numbers are still copied first.
    assert_eq!(main.matches("nz::steps_enumerate((nz::lend(&numbers_").count(), 1, "{main}");
}

/// `skip`, `take` and `filter` pass the parts of a text on as they are.
#[test]
fn a_loop_over_some_parts_of_a_text_copies_none() {
    let source = "
let main () =
  let text = \"a b\\nc d\\ne f\"
  for line in text.lines.skip 1
    for word in line.words.take 1
      print word
  for part in text.split \"b\" |> .filter (fun p -> p.len > 1) |> .skip 1
    print part
";
    let rust = nozomi_compiler::build::to_rust("parts.nz", source).map_err(show).unwrap().source;
    let main = rust.split("fn main_").nth(1).unwrap().split("\nfn ").next().unwrap();

    for copies in ["string_lines(", "string_words(", "string_split(", "string_clone("] {
        assert!(!main.contains(copies), "{copies} in {main}");
    }
}

/// The word is looked for in the whole text, and not in each line.
#[test]
fn a_loop_over_the_lines_with_a_word_searches_the_whole_text() {
    let source = "
let main () =
  let text = \"a b\\nc d\\ne f\"
  for line in text.lines
    if line.contains \"d\" then print line
  lines_with &text \"e\"

let lines_with (text: &String) (word: &String) =
  for line in text.lines
    if line.contains word && line.len > 1 then print line
";
    let rust = nozomi_compiler::build::to_rust("lines.nz", source).map_err(show).unwrap().source;

    for name in ["main_", "lines_with_"] {
        let body = rust.split(&format!("\nfn {name}")).nth(1).unwrap().split("\nfn ").next().unwrap();
        assert!(body.contains("nz::string_each_line_with("), "{body}");
        assert!(!body.contains("string_contains("), "{body}");
    }
}

/// A part that is only looked at is lent, and `push_str` writes right into the text.
#[test]
fn a_part_of_a_text_needs_no_copy() {
    let source = "
let main () =
  let text = \"one two\"
  let mut out = \"\"
  out.push_str \"#{out.is_empty}, #{text.get (4..7) |> .unwrap}\"
  print out
  print (text.get (0..3) |> .unwrap)
";
    let rust = nozomi_compiler::build::to_rust("lent.nz", source).map_err(show).unwrap().source;
    let main = rust.split("fn main_").nth(1).unwrap().split("\nfn ").next().unwrap();
    let get = rust.lines().find(|line| line.starts_with("fn string_get")).unwrap();
    assert!(get.contains("-> Option<nz::Str<") && main.contains("string_get("), "{get} {main}");

    for copies in ["string_clone(", "nz::line(", "with_capacity("] {
        assert!(!main.contains(copies), "{copies} in {main}");
    }
}

/// Compiles the Rust of a program with a check of the type whose line starts with
/// `start`. The check calls it `X`.
fn type_is(source: &str, start: &str, check: &str) {
    let mut rust = nozomi_compiler::build::to_rust("main.nz", source).map_err(show).unwrap().source;
    let name =
        rust.lines().find(|line| line.starts_with(start)).unwrap().split_whitespace().nth(1).unwrap().to_string();
    rust.push_str(&format!("const _: () = {{ type X = {name}; assert!({check}); }};"));
    let work = for_test(&format!("type-{}", name.trim_end_matches('{')));
    std::fs::write(work.join("main.rs"), rust).unwrap();
    let out = Command::new("rustc")
        .args(["--edition=2024", "--emit=metadata", "main.rs"])
        .current_dir(&work)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
}

#[test]
fn optional_pool_ids_use_four_bytes() {
    let source = include_str!("../../../tests/programs/pool.nz");
    type_is(source, "struct Pool_Id_", "size_of::<X>() == 4 && size_of::<Option<X>>() == 4");
}

/// JSON of 24 MB has a million of these, and most of them hold much less.
#[test]
fn json_values_are_small() {
    let source = include_str!("../../../tests/programs/json_changed.nz");
    type_is(source, "enum Json_Value_", "size_of::<X>() <= 56");
}

/// Copy the files of a folder that differ, so Cargo doesn't rebuild the rest.
/// What was built there stays there, and what was copied from another branch goes.
fn copy_folder(from: &Path, to: &Path) {
    copy_some(from, to, |_| true);
}

/// The same, but only those things in the folder that are wanted.
fn copy_some(from: &Path, to: &Path, is_wanted: fn(&Path) -> bool) {
    std::fs::create_dir_all(to).unwrap();

    for entry in std::fs::read_dir(to).unwrap() {
        let old = entry.unwrap().path();
        let name = old.file_name().unwrap();

        let new = from.join(name);

        if (new.exists() && is_wanted(&new)) || name == "target" || name == "package.lock" {
            continue;
        }

        if old.is_dir() {
            std::fs::remove_dir_all(&old).unwrap();
        } else {
            std::fs::remove_file(&old).unwrap();
        }
    }

    for entry in std::fs::read_dir(from).unwrap() {
        let path = entry.unwrap().path();
        let copy = to.join(path.file_name().unwrap());

        if path.is_dir() && path.ends_with("target") || !is_wanted(&path) {
            continue;
        }

        if path.is_dir() {
            copy_folder(&path, &copy);
        } else if std::fs::read(&path).ok() != std::fs::read(&copy).ok() {
            std::fs::copy(&path, &copy).unwrap();
        }
    }
}

#[test]
fn a_copy_has_no_programs_of_another_branch() {
    let folder = std::env::temp_dir().join(format!("nozomi-copy-{}", std::process::id()));
    let (from, to) = (folder.join("from"), folder.join("to"));
    let write = |path: PathBuf| {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "").unwrap();
    };
    ["main.nz", "crate/lib.rs"].iter().for_each(|file| write(from.join(file)));
    let built = ["target/built", "package.lock", "crate/target/built"];
    built.iter().chain(&["old.nz", "crate/old.rs", "old/lib.rs"]).for_each(|file| write(to.join(file)));
    copy_folder(&from, &to);
    let is_there = |file: &&str| to.join(file).exists();
    assert!(["main.nz", "crate/lib.rs"].iter().chain(&built).all(is_there));
    assert!(!["old.nz", "crate/old.rs", "old"].iter().any(|file| is_there(&file)));
    let _ = std::fs::remove_dir_all(&folder);
}

/// Programs of one package wait for each other, because its crates could change meanwhile. Most of
/// those with crates are in the same one, so it is there so many times.
const COPIES: usize = 6;

/// This program of `target/rust-crates` in the next copy of its package, if that is the large one.
fn in_a_copy(path: &Path) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let package = path.ancestors().find(|folder| folder.join("package.toml").exists()).unwrap();

    if !package.ends_with("target/rust-crates") {
        return path.to_path_buf();
    }

    let number = NEXT.fetch_add(1, Ordering::Relaxed) % COPIES;
    let copy = package.with_file_name(format!("rust-crates-{number}"));
    copy.join(path.strip_prefix(package).unwrap())
}

/// The first examples in the documentation of well-known crates, with only the crates that other
/// tests have too.
#[test]
fn first_examples_of_crates_have_no_errors() {
    let folder = "target/read-me";
    copy_folder(&root().join("tests/rust-crates/read_me"), &root().join(folder));

    each_program(folder, |path, _| {
        let source = std::fs::read_to_string(path).unwrap();
        check(&path.to_string_lossy(), &source).map(drop).map_err(show)
    });
}

/// The examples in `docs/rust-crates.md`, except those with a crate that no other test has.
#[test]
fn the_page_about_rust_crates_is_right() {
    let folder = root().join("target/rust-crates-page");
    let _ = std::fs::remove_dir_all(&folder);
    copy_folder(&root().join("tests/rust-crates/page"), &folder);
    let listed = std::fs::read_to_string(folder.join("package.toml")).unwrap();
    let has = |name: &str| name == "std" || listed.lines().any(|line| line.split(' ').next() == Some(name));

    let page = std::fs::read_to_string(root().join("docs/rust-crates.md")).unwrap();
    let blocks: Vec<&str> = page.split("\n```").skip(1).collect();
    let mut checked = 0;

    for (i, block) in blocks.iter().enumerate().step_by(2) {
        let Some((_, code)) = block.split_once('\n').filter(|(kind, _)| matches!(*kind, "fsharp" | "nozomi")) else {
            continue;
        };
        let names = code.split("Rust.").skip(1).map(|rest| rest.split(['.', ',', ' ']).next().unwrap());

        // A part of a program names no crate.
        if !code.contains("Rust.") || !names.into_iter().all(has) {
            continue;
        }

        let main = if code.contains(" main () ") { "" } else { "\nlet main () = ()\n" };
        let (path, source) = (folder.join(format!("{i}.nz")), format!("{code}\n{main}"));
        std::fs::write(&path, &source).unwrap();
        checked += 1;

        if let Some(text) = blocks.get(i + 2).and_then(|next| next.strip_prefix("text\n")) {
            std::fs::write(path.with_extension("out"), format!("{text}\n")).unwrap();
            assert_eq!(prints_what_it_should(&path, &for_test("rust-crates-page")), Ok(()), "{code}");
        } else if let Err(e) = check(&path.to_string_lossy(), &source) {
            panic!("{}\n{code}", show(e));
        }
    }

    assert!(checked >= 24, "only {checked}");
}

/// A package's crates are built in its own `target/`, so this works on a copy
/// in ours.
#[test]
fn programs_can_use_rust_crates() {
    let (programs, copy) = (root().join("tests/rust-crates"), root().join("target/rust-crates"));
    copy_folder(&programs, &copy);

    for number in 0..COPIES {
        let is_in_package = |path: &Path| !path.join("package.toml").exists();
        copy_some(&programs, &root().join(format!("target/rust-crates-{number}")), is_in_package);
    }

    let ran = each_matching("target/rust-crates", |path, work| prints_what_it_should(&in_a_copy(path), work))
        + each_matching("target/rust-crates", |path, work| prints_the_same_in_pieces(&in_a_copy(path), work))
        + each_matching("target/rust-crates/errors", |path, work| fails_as_it_should(&in_a_copy(path), work))
        + each_matching("target/rust-crates/errors/build", |path, work| fails_only_in_build(&in_a_copy(path), work))
        + each_matching("target/rust-crates/dice/errors", fails_as_it_should)
        + each_matching("target/rust-crates/select/errors", fails_as_it_should)
        + each_matching("target/rust-crates/same_names/errors", fails_as_it_should)
        + each_matching("target/rust-crates/stay_home/errors", fails_as_it_should);
    assert!(ran > 0, "NOZOMI_ONLY={:?} matched no program in tests/rust-crates", only_filter().unwrap_or_default());

    if only_filter().is_none() {
        let work = for_test("rust-crates-in-pieces");
        assert_eq!(prints_what_it_should(&copy.join("screen/widget.nz"), &work), Ok(()));

        for name in ["implements", "implements_more", "keeps_functions"] {
            let path = copy.join(name).with_extension("nz");
            assert_eq!(prints_the_same_in_pieces(&path, &work), Ok(()), "{name}");
        }
    }
}

#[test]
fn a_wrong_method_shows_the_one_of_the_rust_trait() {
    let folder = for_test("rust-trait");
    copy_folder(&root().join("tests/rust-crates/engine"), &folder.join("engine"));
    std::fs::write(
        folder.join("package.toml"),
        "[package]\nname = \"wrong\"\n\n[rust]\nengine = { path = \"engine\" }\n",
    )
    .unwrap();
    let source = "use Rust.engine.System

struct Clock
  time: f32

impl System for Clock
  let step &self (dt: f32) = ()
  let finish self = \"done\"

let main () =
  print (Clock { time: 1.0 }).time
";
    let path = folder.join("main.nz");
    std::fs::write(&path, source).unwrap();
    let Err(BuildError::Program(errors, _)) = check(&path.to_string_lossy(), source) else { panic!("it is wrong") };
    let help: Vec<&str> = errors.iter().filter_map(|e| e.help.as_deref()).collect();
    assert_eq!(
        help,
        [
            "in Rust it is `fn name(&self) -> &str`, so write `let name &self : &String = …`",
            "in Rust it is `fn step(&mut self, dt: f32)`, so write `let step &mut self (dt: f32) = …`",
        ]
    );
}

#[test]
fn an_error_of_rust_says_how_it_becomes_an_error() {
    let path = root().join("tests/rust-crates/errors/rust_errors.nz");
    let source = std::fs::read_to_string(&path).unwrap();
    let Err(BuildError::Program(errors, _)) = check(&path.to_string_lossy(), &source) else { panic!("it is wrong") };
    let help: Vec<&str> = errors.iter().filter_map(|e| e.help.as_deref()).collect();
    let try_it = "`try` makes an `Error` of it";
    let of_a_value =
        format!("{try_it}, in a function that returns a `Result<…, Error>`. Or keep its message, with `\"#{{…}}\"`");
    assert_eq!(help, [&format!("{try_it}: `Ok (try …)`"), &of_a_value, &of_a_value]);
}

#[test]
fn a_handler_that_waits_for_many_says_what_to_use() {
    let path = root().join("tests/rust-crates/errors/handlers.nz");
    let source = std::fs::read_to_string(&path).unwrap();
    let Err(BuildError::Program(errors, _)) = check(&path.to_string_lossy(), &source) else { panic!("it is wrong") };

    for what in ["`join_all`", "`Task.scope`"] {
        let help = errors.iter().find(|e| e.message.starts_with(what)).and_then(|e| e.help.as_deref());
        let instead = "wait for a few at once with `join` or `try_join`, or for one after the other in a loop";
        assert_eq!(help, Some(instead), "{what}");
    }
}

#[test]
fn a_macro_says_what_to_write_instead() {
    let path = root().join("tests/rust-crates/errors/macros.nz");
    let source = std::fs::read_to_string(&path).unwrap();
    let Err(BuildError::Program(errors, _)) = check(&path.to_string_lossy(), &source) else { panic!("it is wrong") };
    let help: Vec<&str> = errors.iter().filter_map(|e| e.help.as_deref()).collect();
    assert_eq!(
        help,
        [
            "write the values as a tuple, as in `(name, 2.5)`",
            "write the values into the text, as in `\"#{name}: #{count}\"`",
            "write the items in brackets, as in `[1, 2]`",
            "put it into a function of a crate of your own, and call that",
            "write `fail \"…\"`, or `fail (Error.msg \"…\")` in a function that returns the `Error` of the crate",
        ]
    );
}

#[test]
fn a_value_of_a_crate_says_how_it_becomes_another_one() {
    let path = root().join("tests/rust-crates/errors/conversions.nz");
    let source = std::fs::read_to_string(&path).unwrap();
    let Err(BuildError::Program(errors, _)) = check(&path.to_string_lossy(), &source) else { panic!("it is wrong") };
    let help: Vec<&str> = errors.iter().filter_map(|e| e.help.as_deref()).collect();
    assert_eq!(
        help,
        [
            "`(*x).clone` makes a `Vector<String>` of it",
            "it leads to a `Vector<String>`: put `&*` before it, or write `(*x).clone` for a copy",
            "make one with `Paper.from`",
            "make one with `Paper.from`",
            "leave out `.into`",
            "write `i64.from x`",
            "`u8.try_from x` gives a Result, as not every `u32` fits",
            "`T.from x` makes a `T` of `x`",
            "make one with `VecDeque.from_iter`",
        ]
    );
}

#[test]
fn a_list_that_owns_its_items_says_how_to_copy_them() {
    let path = root().join("tests/rust-crates/errors/collected_borrows.nz");
    let source = std::fs::read_to_string(&path).unwrap();
    let Err(BuildError::Program(errors, _)) = check(&path.to_string_lossy(), &source) else { panic!("it is wrong") };
    let help: Vec<&str> = errors.iter().filter_map(|e| e.help.as_deref()).collect();
    assert_eq!(help, ["write `.map .clone` before it, which copies each item"; 3]);
}

/// A program shows "can't compile this yet" only once, so each way has its own here.
#[test]
fn no_change_inside_a_lent_copy_is_lost() {
    let path = root().join("tests/rust-crates/errors/changes_inside_lent_copies.nz");
    let source = std::fs::read_to_string(&path).unwrap();
    let written = "  let [first] = &mut state.sites else return ()\n  first.hit\n";
    assert!(source.ends_with(written));

    // `changes_inside_derived.nz` has the ways that work.
    for (way, code) in [
        ("let Some best = &mut state.best else return ()\n  best.hit", "unsupported"),
        ("let (_, one) = &mut state.pair\n  one.hit", "unsupported"),
        ("let Some last = state.sites.last_mut else return ()\n  last.hit", "borrow-outlives-value"),
        ("let last = state.sites.last_mut.unwrap\n  last.hit", "borrow-outlives-value"),
        ("let Some mut first = state.sites.first else return ()\n  first.hit", "not-mutable"),
        ("let mut one = &state.one\n  one.hit", "not-mutable"),
    ] {
        let source = source.replace(written, &format!("  {way}\n"));
        let Err(BuildError::Program(errors, _)) = check(&path.to_string_lossy(), &source) else {
            panic!("this change would be lost: {way}")
        };
        assert_eq!(errors.iter().map(|e| e.code).collect::<Vec<_>>(), [code], "{way}: {errors:?}");
    }
}

/// Text that Rust lends is copied if what it is from changes, so keeping a borrow of it in a list
/// needs a `String` then.
#[test]
fn text_from_rust_says_to_keep_a_string() {
    let folder = for_test("rust-lent-text");
    copy_folder(&root().join("tests/rust-crates/engine"), &folder.join("engine"));
    std::fs::write(
        folder.join("package.toml"),
        "[package]\nname = \"lent\"\n\n[rust]\nengine = { path = \"engine\" }\n",
    )
    .unwrap();
    let source = "\
use Rust.engine.first_word

let main () =
  let mut text = \"ab 12 cd\"
  let mut all: Vector<&String> = []
  all.push (first_word text)
  text.push 'e'
  print \"#{all:?}\"
";
    let path = folder.join("main.nz");
    std::fs::write(&path, source).unwrap();
    let Err(BuildError::Program(errors, _)) = check(&path.to_string_lossy(), source) else { panic!("it is wrong") };
    let help: Vec<&str> = errors.iter().filter_map(|e| e.help.as_deref()).collect();
    assert_eq!(
        help,
        ["keep a `String` instead of a `&String`: Rust lent this text from a value that lasts longer, and Nozomi copies it"]
    );
}

/// Cargo gives the whole path of each crate, which changes with the folder.
#[test]
fn a_moved_project_finds_its_crates() {
    let folder = for_test("moved");
    let (old, new) = (folder.join("old"), folder.join("new"));
    std::fs::create_dir_all(&old).unwrap();
    std::fs::write(old.join("package.toml"), "[package]\nname = \"moved\"\n\n[rust]\nitoa = \"1\"\n").unwrap();
    std::fs::write(
        old.join("main.nz"),
        "use Rust.itoa.Buffer\n\nlet main () =\n  let mut buffer = Buffer.new\n  let n: u32 = 12\n  print (buffer.format n)\n",
    )
    .unwrap();
    std::fs::write(old.join("main.out"), "12\n").unwrap();
    let found = [&old, &new].map(|project| {
        if !project.exists() {
            std::fs::rename(&old, &new).unwrap();
        }

        prints_what_it_should(&project.join("main.nz"), &folder.join("work"))
    });
    assert_eq!(found, [Ok(()), Ok(())]);
}

#[test]
fn rust_derive_attributes() {
    let dir = "target/derive-attributes";
    copy_folder(&root().join("tests/rust-crates/attributes"), &root().join(dir));
    copy_folder(&root().join("tests/rust-crates/desk"), &root().join("target/desk"));
    let ran = each_matching(dir, prints_what_it_should)
        + each_matching(dir, prints_the_same_in_pieces)
        + each_matching("target/derive-attributes/errors", fails_as_it_should)
        + each_matching("target/derive-attributes/errors/build", fails_only_in_build);
    assert!(ran > 0, "NOZOMI_ONLY={:?} matched no program in {dir}", only_filter().unwrap_or_default());
}

#[test]
fn bounded_chain_checks_every_prefix() {
    let source = "
let main () =
  let (end, extra): (i16, i16) = (100, 1)
  let xs = (0..end).map (_ + extra)
  print (xs.map (_ + 1) |> .zip xs |> .map (fun (a, b) -> a * 2 - b) |> .filter (_ > 5) |> .sum)
  print (xs.map (_ * 10) |> .sum)
  let mut ys = (0..end).map (_ + 1)
  ys[0] = 32767
  print (ys.map (_ + 1) |> .sum)
";
    let rust = nozomi_compiler::build::to_rust("chain.nz", source).map_err(show).unwrap().source;
    let program = rust.split("mod nz {").next().unwrap();
    assert_eq!(program.matches("nz::items_sum_fits(").count(), 1);
    assert_eq!(program.matches("nz::items_sum(").count(), 2);
    assert!(program.contains("nz::Fits::mul("));
    assert!(program.contains("nz::Num::add("));
}

#[test]
fn zip_may_skip_only_harmless_steps() {
    let source = "
let main () =
  let xs: Vector<u8> = (0..10).map (_ + 1)
  print (xs.map (_ + 1) |> .zip xs |> .count)
  print (xs.map (_ + 255) |> .zip xs |> .count)
";
    let rust = nozomi_compiler::build::to_rust("zip.nz", source).map_err(show).unwrap().source;
    assert!(rust.contains("nz::steps_zip("));
    assert!(rust.contains("nz::steps_zip_in_turn("));
}

#[test]
fn short_loop_bounds_need_the_same_center() {
    let source = "
let count (x: usize) (y: usize) (size: usize) =
  let left = if x > 0 then x - 1 else 0
  let right = size.min (x + 2)
  let mut a: u8 = 0
  let mut b: u8 = 0
  for _ in left..right
    a += 1
  for _ in left..y
    b += 1
  (a, b)

let main ~(x = 4usize) ~(y = 9usize) = print \"#{count x y 10:?}\"
";
    let rust = nozomi_compiler::build::to_rust("loop.nz", source).map_err(show).unwrap().source;
    let rust = rust.split("fn count_").nth(1).unwrap().split("\nfn ").next().unwrap();
    assert!(rust.contains("nz::Fits::add(*place"));
    assert!(rust.contains("nz::Num::add(*place"));
}

/// The code of one function, from its attributes to its end.
fn function<'a>(rust: &'a str, name: &str) -> &'a str {
    let functions = rust.split("mod nz {").next().unwrap().split("\n\n");
    let mut named = functions.filter(|f| f.contains(&format!("fn {name}")));
    named.next().unwrap_or_else(|| panic!("no `{name}` in\n{rust}"))
}

/// A program without this has no function for it either.
const PUSH: &str = "let main () =\n  let mut text = \"\"\n  text.push 'é'\n  print text\n";

/// A loop that adds to a text keeps the length in a register if no call gets a
/// borrow of the text. `nz::vector_grow` gives none away.
#[test]
fn a_text_grows_inside_of_the_loop() {
    let rust = nozomi_compiler::build::to_rust("push.nz", PUSH).map_err(show).unwrap().source;

    for name in ["string_push(", "string_push_wide("] {
        let part = function(&rust, name);
        assert!(part.trim_start().starts_with("#[inline(always)]\n"), "{part}");
        assert!(part.contains("nz::vector_grow("), "{part}");
    }
}

/// Where there is room for an item, its number can't overflow.
#[test]
fn filling_a_slot_needs_no_overflow_check() {
    let rust = nozomi_compiler::build::to_rust("push.nz", PUSH).map_err(show).unwrap().source;
    let fill = function(&rust, "vector_fill_next<");
    assert!(fill.contains("nz::Fits::add(") && !fill.contains("nz::Num::add("), "{fill}");
}

/// Half of the calls of a tree end at once. Those are tests in the caller.
#[test]
fn a_call_that_may_end_at_once_is_tested_first() {
    let source = include_str!("../../../benches/tree_in_vector.nz");
    let rust = nozomi_compiler::build::to_rust("tree.nz", source).map_err(show).unwrap().source;

    for (name, end) in [("grow_", "u32::MAX"), ("sum_", "0_u64")] {
        let first = function(&rust, name);
        assert!(first.trim_start().starts_with("#[inline(always)]\n"), "{first}");
        assert!(first.contains(end) && first.contains("_rest("), "{first}");
    }

    let source = "
let down (n: u32) : u32 = if n == 0 then 0 else 1 + down (n - 1)
let once (n: u32) : u32 = if n == 0 then 0 else n * 2
let slow (xs: &Vector<u32>) (n: usize) : u32 = if xs[n] == 0 then 0 else slow xs (n - 1)
let main () = print \"#{down 3} #{once 3} #{slow [0, 1] 1}\"
";
    let rust = nozomi_compiler::build::to_rust("down.nz", source).map_err(show).unwrap().source;
    assert!(rust.contains("fn down_") && function(&rust, "down_").contains("_rest("));
    assert!(!function(&rust, "once_").contains("_rest("));
    assert!(!function(&rust, "slow_").contains("_rest("));
}
