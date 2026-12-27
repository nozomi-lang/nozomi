//! The programs in `comparisons/`: those in Nozomi have no warning, are
//! formatted, and print what `main.out` says, interpreted and built. Each line of
//! `main.args` is a run. The five in `tools` have a file each, such as `count.nz`.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Instant;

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

/// These print how long they took, and write their answer into a file.
#[test]
fn related_posts_are_right() {
    let nozomi = env!("CARGO_BIN_EXE_nozomi");
    let posts = "comparisons/related_posts/some_posts.json";
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let expected = std::fs::read_to_string(root.join("comparisons/related_posts/some_posts.out")).unwrap();
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("comparisons/related_posts");
    std::fs::create_dir_all(&folder).unwrap();

    for name in ["simple", "fast"] {
        let source = format!("comparisons/related_posts/{name}.nz");
        let [program, answer] =
            [name, &format!("{name}.json")].map(|file| folder.join(file).to_str().unwrap().to_string());
        assert_eq!(run(nozomi, &["lint", &source]), (true, String::new()));
        assert_eq!(run(nozomi, &["check", "--canonical", &source]), (true, String::new()));
        assert_eq!(run(nozomi, &["build", &source, "-o", &program]), (true, String::new()));

        for (command, args) in [(nozomi, vec!["run", &source, posts, &answer]), (&program, vec![posts, &answer])] {
            let _ = std::fs::remove_file(&answer);
            let (is_good, shown) = run(command, &args);
            assert!(is_good && shown.starts_with("Processing time (w/o IO): "), "{shown}");
            assert_eq!(std::fs::read_to_string(&answer).unwrap(), expected, "{args:?}");
        }
    }
}

#[test]
fn tools_print_what_the_system_ones_do() {
    let names = ["tools/count", "tools/sort_lines", "tools/sum", "tools/pick", "tools/columns"];
    std::thread::scope(|s| names.iter().for_each(|name| drop(s.spawn(|| works(name)))));
}

/// Interpreted, built, with one thread, with lanes and in Rust: always the same bytes.
#[test]
fn the_ray_tracer_draws_the_same_picture() {
    let nozomi = env!("CARGO_BIN_EXE_nozomi");
    let work = Path::new(env!("CARGO_TARGET_TMPDIR")).join("comparisons/ray_tracer");
    std::fs::create_dir_all(&work).unwrap();
    let source = |name: &str| format!("comparisons/ray_tracer/{name}");
    let made = |name: &str| work.join(name).to_str().unwrap().to_string();
    let (scene, tracer, rust) = (made("train.txt"), made("tracer"), made("rust"));
    let print = |program: &str, args: &[&str]| {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let out = Command::new(program).args(args).current_dir(root).output().unwrap();
        assert!(out.status.success(), "{program} {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        out.stdout
    };

    for name in ["main.nz", "train.nz"] {
        assert_eq!(run(nozomi, &["lint", &source(name)]), (true, String::new()), "{name}");
        assert_eq!(run(nozomi, &["check", "--canonical", &source(name)]), (true, String::new()), "{name}");
    }

    std::fs::write(&scene, print(nozomi, &["run", &source("train.nz")])).unwrap();
    print(nozomi, &["build", &source("main.nz"), "-o", &tracer]);
    print("rustc", &["--edition=2024", "-Copt-level=1", &source("main.rs"), "-o", &rust]);

    let size = [&*scene, "--width", "60", "--samples", "3"];
    let picture = print(nozomi, &[&["run", &source("main.nz")], &size[..]].concat());
    assert!(picture.starts_with(b"P6\n60 30\n255\n") && picture.len() == 13 + 60 * 30 * 3);

    for (program, options) in [
        (&tracer, vec![]),
        (&tracer, vec!["--one-thread"]),
        (&tracer, vec!["--lanes"]),
        (&rust, vec![]),
        (&rust, vec!["--lanes"]),
    ] {
        assert!(print(program, &[&size[..], &options].concat()) == picture, "{program} {options:?}");
    }
}

/// Gives `program` a text, and returns what it prints.
fn printed(program: &str, text: &str) -> String {
    let mut child = Command::new(program).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    let mut input = child.stdin.take().unwrap();
    let text = text.to_string();
    let writer = std::thread::spawn(move || input.write_all(text.as_bytes()).unwrap());
    let out = child.wait_with_output().unwrap();
    writer.join().unwrap();
    assert!(out.status.success(), "{:?}", out.status);
    String::from_utf8(out.stdout).unwrap()
}

/// Builds the Markdown program, for a test with this name.
fn markdown(test: &str) -> String {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("comparisons/markdown");
    std::fs::create_dir_all(&folder).unwrap();
    let program = folder.join(test).to_str().unwrap().to_string();
    let source = "comparisons/markdown/src/main.nz";
    assert_eq!(run(env!("CARGO_BIN_EXE_nozomi"), &["build", source, "-o", &program]), (true, String::new()));
    program
}

/// Its own test runs the 652 examples interpreted, and here they are run built.
#[test]
fn markdown_passes_every_example() {
    let nozomi = env!("CARGO_BIN_EXE_nozomi");
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../comparisons/markdown");

    for args in [&["lint"][..], &["check", "--canonical"], &["test"]] {
        let out = Command::new(nozomi).args(args).current_dir(&folder).output().unwrap();
        let shown = String::from_utf8_lossy(&out.stdout) + String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{args:?}: {shown}");
    }

    let program = markdown("examples");
    let spec = std::fs::read_to_string(folder.join("spec/spec.txt")).unwrap().replace('→', "\t");
    let fence = "`".repeat(32);
    let (program, fence) = (&*program, &*fence);
    let parts: Vec<&str> = spec.split(&format!("{fence} example\n")).skip(1).collect();
    assert_eq!(parts.len(), 652);

    std::thread::scope(|s| {
        for some in parts.chunks(parts.len().div_ceil(4)) {
            s.spawn(move || {
                for part in some {
                    let (example, _) = part.split_once(fence).unwrap();
                    let (text, html) = example.split_once("\n.\n").unwrap();
                    assert_eq!(printed(program, &format!("{text}\n")), html, "{text}");
                }
            });
        }
    });
}

/// Eight times as much text takes about eight times as long, whatever is in it.
#[test]
fn markdown_takes_linear_time() {
    let program = markdown("rows");
    let time = |text: &str| {
        let one = || {
            let start = Instant::now();
            printed(&program, text);
            start.elapsed()
        };
        (0..3).map(|_| one()).min().unwrap()
    };
    let deep = |n: usize| (0..n.isqrt()).map(|i| "  ".repeat(i) + "- a\n").collect::<String>() + &"\n".repeat(n);

    let rows: [(&str, &dyn Fn(usize) -> String); 16] = [
        ("*", &|n| "*".repeat(n)),
        ("a**b c*", &|n| "a**b".to_string() + &"c* ".repeat(n)),
        ("*a _b", &|n| "*a _b ".repeat(n / 4)),
        ("[", &|n| "[".repeat(n)),
        ("[a](b", &|n| "[a](b".repeat(n / 4)),
        ("[[a](b)](b)", &|n| "[".repeat(n / 4) + "a" + &"](b)".repeat(n / 4)),
        ("[a][a]", &|n| "[a]: /b\n\n".to_string() + &"[a][a]".repeat(n / 8)),
        ("`", &|n| "`".repeat(n)),
        ("` `` ```", &|n| (0..2 * n.isqrt()).map(|i| "`".repeat(i) + " ").collect()),
        (">", &|n| ">".repeat(n)),
        ("> and empty lines", &|n| ">".repeat(n / 2) + "a\n" + &"\n".repeat(n / 2)),
        ("- - a", &|n| "- ".repeat(n / 2) + "a"),
        ("a list in a list", &deep),
        ("<!--", &|n| "a <!--".repeat(n / 4)),
        ("<a x=", &|n| "<a x=\"".repeat(n / 4)),
        ("&", &|n| "&".repeat(n)),
    ];

    for (name, row) in rows {
        let (small, large) = (time(&row(200_000)), time(&row(1_600_000)));
        assert!(large < small * 20, "`{name}`: {small:?}, and {large:?} for eight times as much");
    }
}
