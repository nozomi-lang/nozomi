//! The programs in `comparisons/`: those in Nozomi have no warning, are
//! formatted, and print what `main.out` says, interpreted and built. Each line of
//! `main.args` is a run. The five in `tools` have a file each, such as `count.nz`.

use nozomi_compiler::disk::side_by_side;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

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
    side_by_side(&names, |name| works(name));
}

#[test]
fn contests_give_the_right_answer() {
    let names = ["billion_rows/simple", "billion_rows/fast"];
    side_by_side(&names, |name| works(name));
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
    side_by_side(&names, |name| works(name));
}

/// Interpreted, built, with one thread, with lanes and in Rust: always the same bytes. As a PNG it
/// still has the same pixels.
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

    // Interpreted and built, `to_png` makes a PNG of it, and a program with the same package reads that.
    let to_png = "comparisons/deflate/to_png/to_png.nz";
    assert_eq!(run(nozomi, &["lint", to_png]), (true, String::new()));
    assert_eq!(run(nozomi, &["check", "--canonical", to_png]), (true, String::new()));
    let (ppm, png, program, reader) = (made("train.ppm"), made("train.png"), made("to_png"), work.join("reader"));
    std::fs::write(&ppm, &picture).unwrap();
    print(nozomi, &["build", to_png, "-o", &program]);

    let deflate = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../comparisons/deflate");
    std::fs::create_dir_all(reader.join("src")).unwrap();
    let package = format!("[package]\nname = \"reader\"\n\n[dependencies]\ndeflate = {{ path = {deflate:?} }}\n");
    std::fs::write(reader.join("package.toml"), package).unwrap();
    std::fs::write(reader.join("src/main.nz"), READER).unwrap();

    for (program, args) in [(&*program, &[][..]), (nozomi, &["run", to_png])] {
        print(program, &[args, &[&ppm, &png]].concat());
        let written = std::fs::read(&png).unwrap();
        assert!(written.starts_with(b"\x89PNG") && written.len() < picture.len());
        assert!(print(nozomi, &["run", reader.join("src/main.nz").to_str().unwrap(), &png]) == picture);
    }
}

/// Prints a PNG as a PPM.
const READER: &str = r#"use Deflate.Png

let main (path: String) =
  let { width, height, pixels, .. } = try Png.read (try Fs.read_bytes path)
  Io.write_bytes "P6\n#{width} #{height}\n255\n".bytes
  Io.write_bytes pixels
"#;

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

    side_by_side(&parts, |part| {
        let (example, _) = part.split_once(fence).unwrap();
        let (text, html) = example.split_once("\n.\n").unwrap();
        assert_eq!(printed(program, &format!("{text}\n")), html, "{text}");
    });
}

/// Eight times as much text takes about eight times as long, whatever is in it.
#[test]
fn markdown_takes_linear_time() {
    let program = markdown("rows");
    let file = format!("{program}.md");
    let time = |text: &str| {
        std::fs::write(&file, text).unwrap();
        (0..5).map(|_| seconds_of(&program, &file)).fold(f64::MAX, f64::min)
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
        let times = || (time(&row(200_000)), time(&row(1_600_000)));
        // On a busy computer one try can take far too long. What isn't linear fails each time.
        let is_linear = |(small, large): &(f64, f64)| *large < *small * 20.0;
        let (small, large) = (0..5).map(|_| times()).find(is_linear).unwrap_or_else(times);
        assert!(is_linear(&(small, large)), "`{name}`: {small} s, and {large} s for eight times as much");
    }
}

/// How long processors worked on this program, without the time that it waited for one. `times` of a
/// shell can't say it: on Linux it counts only hundredths of a second, and a run takes less.
#[cfg(unix)]
fn seconds_of(program: &str, input: &str) -> f64 {
    /// The C `struct rusage` of 64-bit systems: two times of two words each, and 14 more numbers.
    #[repr(C)]
    #[derive(Default)]
    struct Usage {
        times: [i64; 4],
        rest: [i64; 14],
    }
    extern "C" {
        fn wait4(pid: i32, status: *mut i32, options: i32, usage: *mut Usage) -> i32;
    }

    let input = std::fs::File::open(input).unwrap();
    let child = Command::new(program).stdin(input).stdout(Stdio::null()).spawn().unwrap();
    let (mut status, mut usage) = (0, Usage::default());
    // SAFETY: both pointers are to values that live here, and nothing else waits for this child.
    let ended = unsafe { wait4(child.id() as i32, &mut status, 0, &mut usage) };
    assert_eq!((ended, status), (child.id() as i32, 0));
    let [user, user_micros, system, system_micros] = usage.times;
    // macOS fills only half of the word for the millionths.
    (user + system) as f64 + f64::from(user_micros as i32) / 1e6 + f64::from(system_micros as i32) / 1e6
}

#[cfg(not(unix))]
fn seconds_of(program: &str, input: &str) -> f64 {
    let input = std::fs::File::open(input).unwrap();
    let start = std::time::Instant::now();
    assert!(Command::new(program).stdin(input).stdout(Stdio::null()).status().unwrap().success());
    start.elapsed().as_secs_f64()
}

/// Its own tests run interpreted. Here a file with all kinds of blocks comes out the same, and then
/// thousands of files that were made from it, each with a few wrong bits or cut off. Last it
/// compresses, and `gzip` reads that.
#[test]
fn deflate_is_right_and_survives_damaged_files() {
    let nozomi = env!("CARGO_BIN_EXE_nozomi");
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../comparisons/deflate");
    let work = Path::new(env!("CARGO_TARGET_TMPDIR")).join("comparisons/deflate");
    std::fs::create_dir_all(&work).unwrap();
    let made = |name: &str| work.join(name).to_str().unwrap().to_string();
    let start = |program: &str, args: &[&str]| {
        let out = Command::new(program).args(args).current_dir(&folder).output().unwrap();
        assert!(out.status.success(), "{program} {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        out.stdout
    };

    let (main, fuzz, files) = (made("main"), made("fuzz"), made("damaged"));
    let commands: [&[&str]; 9] = [
        &["build", "src/main.nz", "-o", &main],
        &["build", "src/fuzz.nz", "-o", &fuzz],
        &["test"],
        &["lint"],
        &["check", "--canonical"],
        &["lint", "src/fuzz.nz"],
        &["check", "--canonical", "src/fuzz.nz"],
        &["lint", "src/timed.nz"],
        &["check", "--canonical", "src/timed.nz"],
    ];
    side_by_side(&commands, |args| drop(start(nozomi, args)));
    let sample = "samples/kinds.gz";
    let whole = start(&main, &[sample]);
    assert!(whole.starts_with(b"kept as it is\none two one two") && whole.ends_with(b"the second part\n"));
    assert!(whole == start(nozomi, &["run", "src/main.nz", sample]));

    let good = std::fs::read(folder.join(sample)).unwrap();
    let mut random = 131u64;
    let mut next = |end: usize| {
        random ^= random << 13;
        random ^= random >> 7;
        random ^= random << 17;
        (random >> 8) as usize % end
    };
    let mut write = |count: usize| {
        let mut all = vec![];

        for _ in 0..count {
            let mut damaged = good.clone();
            (0..1 + next(4)).for_each(|_| damaged[next(good.len())] ^= 1 << next(8));

            if next(4) == 0 {
                damaged.truncate(next(good.len()));
            }

            all.extend((damaged.len() as u32).to_le_bytes());
            all.push(1);
            all.extend(damaged);
        }

        std::fs::write(&files, all).unwrap();
    };

    write(20);
    assert!(start(&fuzz, &[&files, "100000"]) == start(nozomi, &["run", "src/fuzz.nz", &files, "100000"]));
    write(5000);
    let printed = String::from_utf8(start(&fuzz, &[&files, "100000"])).unwrap();
    std::fs::remove_file(&files).unwrap();
    let is_problem = |line: &&str| line.chars().all(char::is_alphabetic);
    let (wrong, right): (Vec<&str>, Vec<&str>) = printed.lines().partition(is_problem);
    assert_eq!(wrong.len() + right.len(), 5000);
    assert!(wrong.len() > 4000, "{}", wrong.len());
    // Those with a change that doesn't matter, such as one in the name of the file.
    right.iter().for_each(|line| assert_eq!(*line, "11682 499841066"));

    // Around the most bytes of a block that is kept as it is, and how far back a match can start.
    let mut noise = |len: usize| (0..len).map(|_| next(256) as u8).collect::<Vec<_>>();
    let start_and_end = noise(100);
    let mut cases = vec![];

    for len in (65520..65560).chain([32768, 66000, 131070, 131071]) {
        cases.push(noise(len));
        cases.push(vec![7; len]);
    }

    for between in 32660..32680 {
        cases.push([&start_and_end[..], &noise(between), &start_and_end].concat());
    }

    // Bytes that get rarer and rarer, so that the best code for the last ones would be too long.
    let mut rare: Vec<u8> = noise(38000).iter().map(|byte| byte % 128).collect();
    let counts = [144, 89, 55, 34, 21, 13, 8, 5, 3, 2, 1];
    let places = (128..).zip(counts).flat_map(|(byte, count)| std::iter::repeat_n(byte, count));
    places.enumerate().for_each(|(i, byte)| rare[i * 100] = byte);
    cases.push(rare);

    let mut all = vec![];

    for (case, way) in cases.iter().flat_map(|case| (2..6).map(move |way| (case, way))) {
        all.extend((case.len() as u32).to_le_bytes());
        all.push(way);
        all.extend(case);
    }

    // The program itself checks that the same comes out again.
    std::fs::write(&files, all).unwrap();
    let printed = String::from_utf8(start(&fuzz, &[&files, "200000"])).unwrap();
    std::fs::remove_file(&files).unwrap();
    assert_eq!(printed.lines().count(), 4 * cases.len());

    for (i, size) in printed.lines().enumerate() {
        let len = cases[i / 4].len();
        assert!(size.parse::<usize>().unwrap() <= len + 5 * (len / 65535 + 1) + 18, "case {i}: {size}");
    }

    let packed = made("packed.gz");

    // The program itself has all that a block can be made of.
    for (input, size) in [("src/inflate.nz", 3), ("samples/kinds.gz", 1), (&fuzz, 2)] {
        let good = std::fs::read(folder.join(input)).unwrap();

        for way in ["--gzip", "--fast", "--zlib"] {
            start(&main, &[input, way, "--out", &packed]);
            let len = std::fs::metadata(&packed).unwrap().len() as usize;
            assert!(len <= good.len() / size + 100, "{input} {way}: {len} bytes");
            assert!(start(&main, &[&packed]) == good, "{input} {way}");

            if input != fuzz {
                assert!(start(nozomi, &["run", "src/main.nz", input, way]) == std::fs::read(&packed).unwrap());
            }

            if way != "--zlib" && !cfg!(windows) {
                assert!(start("gzip", &["-dc", &packed]) == good, "{input} {way}");
            }
        }
    }
}

/// Interpreted, built and in Rust, it makes the same trades. Once a day has gone through the book,
/// more of them ask for no memory.
#[test]
fn the_order_book_makes_the_same_trades() {
    let nozomi = env!("CARGO_BIN_EXE_nozomi");
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../comparisons/order_book");
    let work = Path::new(env!("CARGO_TARGET_TMPDIR")).join("comparisons/order_book");
    std::fs::create_dir_all(&work).unwrap();
    let made = |name: &str| work.join(name).to_str().unwrap().to_string();
    let start = |program: &str, args: &[&str]| {
        let out = Command::new(program).args(args).current_dir(&folder).output().unwrap();
        let errors = String::from_utf8(out.stderr).unwrap();
        assert!(out.status.success(), "{program} {args:?}: {errors}");
        (String::from_utf8(out.stdout).unwrap(), errors)
    };

    for args in [&["lint"][..], &["check", "--canonical"], &["test"]] {
        start(nozomi, args);
    }

    start(nozomi, &["lint", "src/generate.nz"]);
    start(nozomi, &["check", "--canonical", "src/generate.nz"]);
    let (messages, book, rust) = (made("messages"), made("book"), made("rust"));
    start(nozomi, &["run", "src/generate.nz", &messages, "--count", "20000"]);
    start(nozomi, &["build", "src/main.nz", "-o", &book]);
    start("rustc", &["--edition=2024", "-Copt-level=1", "main.rs", "-o", &rust]);
    let trades = start(&book, &[&messages, "--trades"]).0;
    assert!(trades.lines().count() > 100);
    assert!(trades == start(nozomi, &["run", "src/main.nz", &messages, "--trades"]).0);
    assert!(trades == start(&rust, &[&messages, "--trades"]).0);

    let code = start(nozomi, &["build", "--rust", "src/main.nz"]).0;
    let counted = "static MEMORY: Counted<nz::SmallBlocks> = Counted(nz::SmallBlocks);";
    let code = code.replace("static MEMORY: nz::SmallBlocks = nz::SmallBlocks;", counted);
    let code = code + &std::fs::read_to_string(folder.join("counted/memory.rs")).unwrap();
    let (source, counter) = (made("counted.rs"), made("counted"));
    std::fs::write(&source, code).unwrap();
    start("rustc", &["--edition=2024", "-Copt-level=1", "-Awarnings", &source, "-o", &counter]);
    let asked = |days: &str| start(&counter, &[&messages, "--days", days]).1.trim().parse::<u32>().unwrap();
    assert!(asked("2") > 0);
    assert_eq!(asked("2"), asked("20"));
}
