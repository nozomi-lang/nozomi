//! `nozomi build --debug` compiles only what changed since the last time. The program has to
//! be the one that a build from nothing makes.

use nozomi_compiler::build::build_changes_in;
use nozomi_compiler::disk::{for_test, side_by_side};
#[cfg(unix)]
use nozomi_compiler::rust_crates::cache;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::SystemTime;

/// A project in a folder of its own, so what is kept of it is in its `target`.
struct Project(PathBuf);

impl Project {
    fn new(name: &str) -> Project {
        let root = for_test(&format!("changes-{name}"));
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("package.toml"), "[package]\nname = \"big\"\n").unwrap();
        Project(root)
    }

    fn write(&self, source: &str) {
        std::fs::write(self.0.join("src/main.nz"), source).unwrap();
    }

    fn command(&self) -> Command {
        let mut build = self.nozomi();
        build.args(["build", "--debug"]);
        build
    }

    /// `nozomi` in the folder of the project. It keeps its programs there too, since `build` takes
    /// one that it has made before, also for another test.
    fn nozomi(&self) -> Command {
        let mut nozomi = Command::new(env!("CARGO_BIN_EXE_nozomi"));
        nozomi.env("NOZOMI_CACHE", self.0.join("cache")).current_dir(&self.0);
        nozomi
    }

    /// Takes what is known of Rust's own library from other programs, which is slow to read.
    /// It links files, which Windows needs more rights for, so only Unix has it.
    #[cfg(unix)]
    fn knows_rust(self) -> Project {
        let all = files_or_folders(&cache());
        let of_rust = all.iter().filter(|path| name_of(path).starts_with("rustc-"));
        std::fs::create_dir_all(self.0.join("cache")).unwrap();
        of_rust.for_each(|path| std::os::unix::fs::symlink(path, self.0.join("cache").join(name_of(path))).unwrap());
        self
    }

    /// After this, `build` has to make the program again.
    fn forget_programs(&self) {
        std::fs::remove_dir_all(self.0.join("cache/programs")).unwrap();
    }

    /// Builds the program, and says what it does.
    fn build_and_run(&self) -> (String, String) {
        let built = self.command().output().unwrap();
        assert!(built.status.success(), "{}", text(&built.stderr));
        run(&self.0.join("target/debug/big"))
    }

    fn kept(&self) -> PathBuf {
        self.0.join("target/nozomi/changes")
    }

    /// The machine code of the last build. A name says what it was made from.
    fn machine_code(&self) -> HashMap<String, SystemTime> {
        let list = files_in(&self.kept()).into_iter().find(|f| f.ends_with("compiled/list")).unwrap();
        let text = std::fs::read_to_string(&list).unwrap();
        let newest = text.split("\n\n").next().unwrap().lines().map(|line| line.rsplit(' ').next().unwrap());
        let made = |name: &str| list.with_file_name(name).metadata().unwrap().modified().unwrap();
        newest.filter(|name| name.ends_with(".o")).map(|name| (name.to_string(), made(name))).collect()
    }

    /// The names of all machine code that is kept, also from older builds.
    fn all_machine_code(&self) -> HashSet<String> {
        files_in(&self.kept()).iter().map(|file| name_of(file)).filter(|name| name.ends_with(".o")).collect()
    }
}

fn run(program: &Path) -> (String, String) {
    let Output { stdout, stderr, .. } = Command::new(program).output().unwrap();
    (text(&stdout), text(&stderr))
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn name_of(file: &Path) -> String {
    file.file_name().unwrap().to_string_lossy().into_owned()
}

#[cfg(unix)]
fn files_or_folders(folder: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(folder).into_iter().flatten().map(|entry| entry.unwrap().path()).collect()
}

fn files_in(folder: &Path) -> Vec<PathBuf> {
    let all = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|f| f.path());
    all.flat_map(|f| if f.is_dir() { files_in(&f) } else { vec![f] }).collect()
}

/// Every function calls the one before it. The middle one has `body`, and the first one stops
/// the program after a while.
fn program(functions: usize, body: &str) -> String {
    let middle = functions / 2;
    let function = |n: usize| match n {
        0 => "let f0 (x: u32) : u32 = 1000 / (x - 7)\n\n".to_string(),
        n if n == middle => format!("let f{n} (x: u32) : u32 =\n{body}\n\n"),
        n => format!("let f{n} (x: u32) : u32 =\n  let y = f{} x\n  y + {}\n\n", n - 1, n % 9),
    };
    let all: String = (0..functions).map(function).collect();
    let last = functions - 1;
    format!("{all}let main () =\n  print (f{last} 8)\n  print (f{last} 7)\n")
}

/// Changes one body in some ways, and compares each program with one made from nothing.
#[test]
fn a_change_of_a_big_program_is_in_it() {
    let functions = 1000;
    let project = Project::new("change");
    let before = functions / 2 - 1;
    let bodies = [
        format!("  f{before} x + 1"),
        format!("  f{before} x + 2"),
        format!("  // One more line moves the places of all that follows.\n  let y = f{before} x\n  y * 2"),
        format!("  let text = \"number #{{x}}\"\n  print text\n  f{before} x"),
    ];
    let mut seen = Vec::new();

    for body in &bodies {
        project.write(&program(functions, body));
        let changed = project.build_and_run();
        std::fs::remove_dir_all(project.kept()).unwrap();
        project.forget_programs();
        assert_eq!(changed, project.build_and_run(), "{body}");
        assert!(changed.1.contains("main.nz:1"), "the calls aren't there: {}", changed.1);
        seen.push(changed);
    }

    seen.dedup();
    assert_eq!(seen.len(), bodies.len());
}

#[test]
fn a_change_of_a_small_program_compiles_one_piece() {
    let project = Project::new("small");
    project.write(&program(20, "  f9 x + 1"));
    project.build_and_run();
    let before = project.all_machine_code();
    project.write(&program(20, "  f9 x + 2"));
    project.build_and_run();
    let after = project.machine_code();
    let new = after.keys().filter(|name| !before.contains(*name)).count();
    assert!((1..=2).contains(&new), "{new} of {}", after.len());
}

/// The first program compiles the runtime, and the others copy it, unless it is broken.
#[test]
fn programs_share_their_runtime() {
    let cache = for_test("changes-cache");
    let build = |name: &str| {
        let project = Project::new(name);
        project.write(&program(20, "  f9 x + 1"));
        // The same program would come from there as a whole.
        _ = std::fs::remove_dir_all(cache.join("programs"));
        let built = project.command().env("NOZOMI_CACHE", &cache).output().unwrap();
        assert!(built.status.success(), "{}", text(&built.stderr));
        (run(&project.0.join("target/debug/big")), project)
    };
    // The files, and when they were made.
    let runtime = || -> Vec<(PathBuf, SystemTime)> {
        let files = files_in(&cache.join("runtimes")).into_iter();
        let mut files: Vec<_> =
            files.map(|file| (file.clone(), file.metadata().unwrap().modified().unwrap())).collect();
        files.sort();
        files
    };

    let (expected, first) = build("first");
    let shared = runtime();
    assert_eq!(shared.len(), 3, "the machine code, the interface and the list");
    let whole: Vec<Vec<u8>> = shared.iter().map(|(file, _)| std::fs::read(file).unwrap()).collect();
    let place = first.0.to_string_lossy().into_owned();
    assert!(whole.iter().all(|bytes| !String::from_utf8_lossy(bytes).contains(&place)));

    assert_eq!(build("second").0, expected);
    assert_eq!(runtime(), shared, "it was compiled again");

    for ((file, _), bytes) in shared.iter().zip(&whole) {
        std::fs::write(file, &bytes[..bytes.len() / 2]).unwrap();
    }

    assert_eq!(build("third").0, expected);
    assert!(shared.iter().zip(&whole).all(|((file, _), bytes)| std::fs::read(file).unwrap().len() == bytes.len()));
}

/// So do those with a Rust crate, if their runtime doesn't name it. A program that needs another
/// one never gets that.
#[test]
fn programs_with_a_crate_share_their_runtime_too() {
    let cache = for_test("changes-cache-of-crates");
    let shelf = |project: Project, about: &str| {
        let shelf = format!(
            "#[derive(Debug, Clone)]\npub struct Lost(pub u32);\npub fn about() -> String {{ \"{about}\".into() }}\n\
             pub fn find(n: u32) -> Result<u32, Lost> {{ if n == 0 {{ Err(Lost(7)) }} else {{ Ok(n) }} }}\n"
        );
        std::fs::write(project.0.join("shelf/src/lib.rs"), shelf).unwrap();
        project
    };
    let plain = "let main () =\n  let all: Vector<u32> = [1, 2]\n  print all.len\n";
    let uses = "let main () =\n  let all: Vector<u32> = [1, 2]\n  print all.len\n  print Rust.shelf.about\n";
    // Its error is the one of `main`, so the runtime has to print it.
    let names = "let main () : Result<(), Rust.shelf.Lost> =\n  print (try Rust.shelf.find 3)\n  Ok ()\n";
    let other =
        "let main () =\n  let mut all: Map<u32, String> = Map.new\n  all[1] = Rust.shelf.about\n  print all.len\n";
    let runtimes = || std::fs::read_dir(cache.join("runtimes")).map_or(0, |all| all.count());

    let mut number = 0;
    let mut build = |about: Option<&str>, source: &str| {
        number += 1;
        let name = format!("runtime-{number}");
        let project = about.map_or_else(|| Project::new(&name), |about| shelf(with_a_crate(&name), about));
        project.write(source);
        let built = project.command().env("NOZOMI_CACHE", &cache).output().unwrap();
        assert!(built.status.success(), "{source}{}", text(&built.stderr));
        (run(&project.0.join("target/debug/big")).0, runtimes())
    };
    let is = |printed: &str, runtimes: usize| (printed.to_string(), runtimes);

    assert_eq!(build(Some("one"), uses), is("2\none\n", 1));
    // Another crate with the same name.
    assert_eq!(build(Some("two"), uses), is("2\ntwo\n", 1));
    // Without a crate, nothing else can end the program, and its runtime is another one.
    assert_eq!(build(None, plain), is("2\n", 2));
    assert_eq!(build(Some("one"), names), is("3\n", 2));
    assert_eq!(build(Some("three"), other), is("1\n", 2));
}

/// `run` has to build a program with lanes, and `test` builds each one. Both use what the other
/// builds of the program made, and show the calls that led to a crash.
#[test]
fn run_and_test_compile_only_what_changed() {
    let project = Project::new("run-and-test");
    let write = |body: &str| {
        let lanes = "  let mut all: Vector<u32> = [1, 2, 3]\n  par for mut n in all\n    n += 1\n  print all.len\n";
        let tests =
            "\n#[test]\nlet it_works () =\n  assert f299 8 > 0\n\n#[test]\nlet it_crashes () =\n  assert f299 7 > 0\n";
        project.write(&(program(300, body).replace("let main () =\n", &format!("let main () =\n{lanes}")) + tests));
    };
    let nozomi = |command: &str| {
        let out = project.nozomi().arg(command).output().unwrap();
        // How long a test took is never the same.
        let shown = text(&out.stdout) + &text(&out.stderr);
        shown.lines().map(|line| line.split(" (").next().unwrap().to_string() + "\n").collect::<String>()
    };

    write("  f149 x + 1");
    project.build_and_run();
    // Without `main`, the program needs less of the runtime, so `test` starts from nothing.
    nozomi("test");

    for (command, body) in [("run", "  f149 x + 2"), ("test", "  f149 x + 3")] {
        let before = project.all_machine_code();
        write(body);
        let shown = nozomi(command);
        let after = project.machine_code();
        let new = after.keys().filter(|name| !before.contains(*name)).count();
        assert!((1..=2).contains(&new), "{command}: {new} of {}\n{shown}", after.len());
        assert!(shown.contains("main.nz:1:"), "{command} doesn't show the calls: {shown}");
        assert_eq!(nozomi(command), shown);

        // The program is still there, and its lines are not.
        let kept = project.0.join("kept");
        std::fs::rename(project.kept(), &kept).unwrap();
        assert_eq!(nozomi(command), shown);

        // Elsewhere the lines are in the program itself, and nothing is built again.
        if cfg!(target_os = "macos") {
            std::fs::remove_dir_all(project.kept()).unwrap();
        }

        std::fs::rename(kept, project.kept()).unwrap();
    }
}

/// An optimized program is made from nothing.
#[test]
fn a_build_without_debug_keeps_nothing() {
    let project = Project::new("optimized");
    project.write(&program(300, "  f149 x + 1"));
    let built = project.nozomi().arg("build").output().unwrap();
    assert!(built.status.success() && !project.kept().exists(), "{}", text(&built.stderr));
}

#[test]
fn what_did_not_change_is_not_compiled_again() {
    let project = Project::new("again");
    project.write(&program(1000, "  f499 x + 1"));
    project.build_and_run();
    let before = project.machine_code();
    project.write(&program(1000, "  f499 x + 2"));
    project.build_and_run();
    let after = project.machine_code();
    let same = after.iter().filter(|(name, made)| before.get(*name) == Some(made)).count();
    assert!(after.len() > 5, "{}", after.len());
    // The function moves the places of others, so the table of calls is new too.
    assert!((1..=2).contains(&(after.len() - same)), "{same} of {}", after.len());
}

/// The Rust code of a function doesn't depend on how many names the others have.
#[test]
fn a_new_name_changes_only_its_function() {
    let project = Project::new("name");
    let functions = |body: &str| -> Vec<String> {
        project.write(&program(20, body));
        let built = project.command().args(["--rust", "src/main.nz"]).output().unwrap();
        assert!(built.status.success(), "{}", text(&built.stderr));
        let code = text(&built.stdout);
        let all = code.split("\nfn ").skip(1).map(|f| f.split("\n}\n").next().unwrap().to_string());
        all.filter(|f| f.starts_with('f') && f[1..].starts_with(|c: char| c.is_ascii_digit())).collect()
    };
    let before = functions("  let y = f9 x\n  y + 1");
    let after = functions("  let (y, z) = (f9 x, 1)\n  y + z");
    assert_eq!((before.len(), after.len()), (20, 20));
    let changed: Vec<_> = before.iter().zip(&after).filter(|(old, new)| old != new).collect();
    assert_eq!(changed.len(), 1, "{changed:#?}");
}

/// The 10,000 lines of `nozomi bench --compile`, where each change is in one file of a hundred
/// lines.
struct Big {
    project: Project,
    /// The text of each of these files.
    part: String,
}

impl Big {
    fn new(name: &str) -> Big {
        let project = Project::new(name);
        let templates = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../benches/compile");
        let part = std::fs::read_to_string(templates.join("part.nz")).unwrap().replace("EDIT", "3");
        std::fs::copy(templates.join("shared.nz"), project.0.join("src/shared.nz")).unwrap();
        let modules: String = (0..100).map(|n| format!("mod Part{n:04}\n")).collect();
        let calls: String = (0..100).map(|n| format!("  sum = Part{n:04}.run{n:04} sum\n")).collect();
        let main = format!("let main () =\n  let mut sum: u64 = 1\n{calls}  print sum\n");
        project.write(&format!("mod Shared\n{modules}\n{main}"));
        let big = Big { project, part };
        (0..100).for_each(|n| big.write(n, &big.part));
        big
    }

    fn write(&self, n: usize, text: &str) {
        let file = self.project.0.join(format!("src/part{n:04}.nz"));
        std::fs::write(file, text.replace("NNNN", &format!("{n:04}"))).unwrap();
    }

    /// The file with other texts instead of these.
    fn changed(&self, edits: &[(&str, String)]) -> String {
        edits.iter().fold(self.part.clone(), |text, (old, new)| {
            assert!(text.contains(old), "{old}");
            text.replacen(old, new, 1)
        })
    }
}

const PUT: &str = "    book.put order\n";

fn a_longer_function() -> Vec<(&'static str, String)> {
    let longer: String = (0..30).map(|n| format!("    print (order.id + {n})\n")).collect();
    vec![(PUT, longer + PUT)]
}

/// Wherever the change is, all but a few parts of the generated Rust stay the same.
#[test]
fn a_change_of_any_file_stays_in_its_part() {
    let modules = |big: &Big| -> Vec<String> {
        let built = big.project.command().args(["--rust", "src/main.nz"]).output().unwrap();
        assert!(built.status.success(), "{}", text(&built.stderr));
        text(&built.stdout).split("\nmod part_").map(|part| part.split("\n}\n\n}\n").next().unwrap().into()).collect()
    };
    let same = modules(&Big::new("part"));
    let numbers: Vec<usize> = (5..100).step_by(10).collect();

    side_by_side(&numbers, |&n| {
        let big = Big::new("part");
        big.write(n, &big.changed(&a_longer_function()));
        let different = modules(&big).iter().skip(1).filter(|part| !same.contains(part)).count();
        assert!((1..=4).contains(&different), "{different} parts are different after a change in {n}");
    });
}

/// And so does their machine code.
#[test]
fn a_change_stays_in_its_part_of_a_big_program() {
    let big = Big::new("parts");
    let project = &big.project;

    let build = || {
        project.build_and_run();
        let files = files_in(&project.kept()).into_iter().filter(|f| f.extension().is_some_and(|e| e == "rs"));
        let rust: HashMap<_, _> = files.map(|f| (name_of(&f), std::fs::read_to_string(&f).unwrap())).collect();
        assert!(["calls.rs", "needed.rs", "nz.rs", "part_1001.rs"].iter().all(|file| rust.contains_key(*file)));
        (rust, project.machine_code())
    };
    let put = PUT;
    let add = "impl BookNNNN\n  let add &mut self (name: String) =\n    self.by_name[name] += 1\n\n";
    let new_type = "struct ExtraNNNN\n  n: u64\n\nlet fillNNNN";
    let costs = "impl Priced for u16\n  let cost &self = 1\n  let label &self = \"n\"\n\nstruct BookNNNN";
    let numbers = "    let numbers: Vector<u16> = [3, 4]\n    print (total numbers)\n";
    let map = "    let mut seen: Map<u16, u8> = Map.new\n    seen[3] = 4\n    print seen.len\n";
    let changes = [
        ("a longer function", a_longer_function()),
        ("a method", vec![("impl BookNNNN\n", add.into()), (put, format!("{put}    book.add \"tea\"\n"))]),
        ("a type", vec![("let fillNNNN", new_type.into()), ("% 7 + 3)", "% 7 + (ExtraNNNN { n: 3 }).n)".into())]),
        ("a call with other types", vec![("struct BookNNNN", costs.into()), (put, format!("{numbers}{put}"))]),
        ("a Map with other types", vec![(put, format!("{map}{put}"))]),
    ];
    let mut before = build();

    for (what, edits) in changes {
        big.write(50, &big.changed(&edits));
        let after = build();
        let different = after.0.iter().filter(|(name, text)| before.0.get(*name) != Some(text));
        // `main`, the types and the tables count as one. They are one file of a release build.
        let number = |name: &str| name.strip_prefix("part_")?.strip_suffix(".rs")?.parse::<usize>().ok();
        let is_other = |name: &&String| number(name).is_some_and(|n| n < 1000);
        let parts = different.map(|(name, _)| name).filter(is_other).count() + 1;
        let compiled = after.1.iter().filter(|(name, made)| before.1.get(*name) != Some(made)).count();
        let (all_parts, all) = (after.0.len(), after.1.len());
        assert!(all_parts > 30 && all > 30, "{all_parts} parts and {all} of machine code");
        assert!(parts <= 6, "{what}: {parts} of {all_parts} parts are different");
        assert!(compiled * 6 <= all, "{what}: {compiled} of {all} are compiled again");
        // A new type is in one of the crates of types, and the others stay.
        let types = |made: &HashMap<String, SystemTime>| -> HashSet<String> {
            made.keys().filter(|name| name.starts_with("nozomi_types_")).cloned().collect()
        };
        let (old, new) = (types(&before.1), types(&after.1));
        let most = [("a longer function", 0), ("a method", 1), ("a type", 1)].iter().find(|(of, _)| *of == what);
        assert!(new.len() > 2, "{new:?}");
        assert!(most.is_none_or(|(_, most)| new.difference(&old).count() <= *most), "{what}: {old:?} {new:?}");
        before = after;
    }
}

/// On a Mac, a program reads its line numbers from files that the build keeps.
#[test]
fn a_copy_of_an_older_program_shows_its_own_lines() {
    let project = Project::new("copy");
    project.write(&program(300, "  f149 x + 1"));
    let expected = project.build_and_run();
    let copy = project.0.join("copy");
    std::fs::copy(project.0.join("target/debug/big"), &copy).unwrap();
    project.write(&program(300, "  let y = f149 x\n  let z = y + 1\n  z + 1"));
    assert_ne!(project.build_and_run(), expected);
    let out = Command::new(&copy).output().unwrap();
    assert_eq!((text(&out.stdout), text(&out.stderr)), expected);
}

/// An editor and a person may build the same project.
#[test]
fn two_builds_at_the_same_time_work() {
    let project = Project::new("together");
    project.write(&program(300, "  f149 x + 1"));
    let builds: Vec<_> = (0..4)
        .map(|n| project.command().args(["src/main.nz", "-o", &format!("program{n}")]).spawn().unwrap())
        .collect();

    for (n, mut build) in builds.into_iter().enumerate() {
        assert!(build.wait().unwrap().success());
        let out = Command::new(project.0.join(format!("program{n}"))).output().unwrap();
        assert!(!text(&out.stdout).is_empty());
    }
}

/// A build may be stopped while it writes, or the disk be full.
#[test]
fn a_broken_file_is_no_problem() {
    let project = Project::new("broken");
    project.write(&program(300, "  f149 x + 1"));
    let expected = project.build_and_run();

    for file in files_in(&project.kept()) {
        let half = std::fs::read(&file).unwrap();
        std::fs::remove_file(&file).unwrap();
        std::fs::write(&file, &half[..half.len() / 2]).unwrap();
    }

    project.forget_programs();
    assert_eq!(project.build_and_run(), expected);
}

/// A project with a Rust crate of its own, whose generic code is compiled with the program.
fn with_a_crate(name: &str) -> Project {
    let project = Project::new(name);
    let shelf = "pub struct Shelf<T> { all: std::collections::BTreeMap<u64, Vec<T>> }\n\
        impl<T: Clone + Ord> Shelf<T> {\n    \
        pub fn new() -> Shelf<T> { Shelf { all: Default::default() } }\n    \
        pub fn put(&mut self, at: u64, one: T) { self.all.entry(at).or_default().push(one) }\n    \
        pub fn sorted(&self) -> Vec<T> {\n        \
        let mut all: Vec<T> = self.all.values().flatten().cloned().collect();\n        \
        all.sort();\n        all\n    }\n}\n";
    let files = [
        ("package.toml", "[package]\nname = \"big\"\n\n[rust]\nshelf = { path = \"shelf\" }\n"),
        ("shelf/Cargo.toml", "[package]\nname = \"shelf\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[workspace]\n"),
        ("shelf/src/lib.rs", shelf),
    ];
    std::fs::create_dir_all(project.0.join("shelf/src")).unwrap();
    files.iter().for_each(|(path, text)| std::fs::write(project.0.join(path), text).unwrap());
    project
}

fn uses_the_crate(word: &str) -> String {
    let fill = "  let mut shelf: Shelf<String> = Shelf.new\n  shelf.put 2 \"pear\"\n  shelf.put 1 \"plum\"\n";
    format!(
        "use Rust.shelf.Shelf\n\nlet main () =\n{fill}  shelf.put 3 \"{word}\"\n  print (shelf.sorted.join \" \")\n"
    )
}

/// That can be much more than the code of the program.
#[test]
fn a_change_leaves_the_generic_code_of_a_crate_as_it_is() {
    let project = with_a_crate("generic");
    project.write(&uses_the_crate("fig"));
    assert_eq!(project.build_and_run().0, "fig pear plum\n");
    let before = project.machine_code();

    project.write(&uses_the_crate("quince"));
    assert_eq!(project.build_and_run().0, "pear plum quince\n");
    let after = project.machine_code();
    let of_program = |name: &&String| name.starts_with("main-");
    let (all, old) = (after.keys().filter(of_program).count(), before.values().max().unwrap());
    let new = after.iter().filter(|(name, time)| of_program(name) && *time > old).count();
    assert!(all > 4 && (1..=all / 2).contains(&new), "{new} of {all}");

    // What was there before is used again.
    project.write(&uses_the_crate("fig"));
    project.forget_programs();
    assert_eq!(project.build_and_run().0, "fig pear plum\n");
    let names = |code: &HashMap<String, SystemTime>| code.keys().cloned().collect::<HashSet<_>>();
    assert_eq!(names(&project.machine_code()), names(&before));
}

/// Only the runtime can have what prints a type of Rust. A `Shelf<Item>` has a type of the program
/// in it, which must not be there too: `rustc` needs longer for the runtime than for the program.
#[test]
fn a_type_in_one_of_a_crate_changes_without_the_runtime() {
    let project = with_a_crate("type-in-type");
    let program = |field: &str, printed: &str| {
        format!(
            "use Rust.shelf.Shelf\n\nstruct Item deriving Eq, Ord\n  {field}: u64\n\nstruct Room\n  \
             shelf: Shelf<Item>\n\nenum Place\n  | Inside Shelf<Item>\n  | Outside\n\n\
             let main () =\n  let mut room = Room {{ shelf: Shelf.new }}\n  room.shelf.put 1 Item {{ {field}: 5 }}\n  \
             print \"#{{room:?}} #{{room.shelf.sorted:?}}\"\n  let place = Place.Inside Shelf.new\n  \
             print \"#{{place:?}} #{{Place.Outside:?}}\"\n{printed}"
        )
    };
    let runtime = |project: &Project| {
        let names = project.machine_code().into_keys().filter(|name| name.starts_with("nozomi_core-"));
        names.collect::<HashSet<_>>()
    };
    let shown = |field: &str| format!("Room {{ shelf: Shelf }} [Item {{ {field}: 5 }}]\nInside Shelf Outside\n");

    project.write(&program("size", ""));
    assert_eq!(project.build_and_run().0, shown("size"));
    let before = runtime(&project);
    assert_eq!(before.len(), 1);

    project.write(&program("weight", ""));
    assert_eq!(project.build_and_run().0, shown("weight"));
    assert_eq!(runtime(&project), before);

    // Inside another type only an `impl` can print it.
    let printed = "  let mut all: Vector<Option<Shelf<Item>>> = []\n  all.push None\n  all.push (Some Shelf.new)\n  \
                   print \"#{all:?}\"\n";
    project.write(&program("weight", printed));
    assert_eq!(project.build_and_run().0, shown("weight") + "[None, Some Shelf]\n");
}

/// `rustc` may stop with a mistake of its own when it reads what it kept.
#[test]
#[cfg(unix)]
fn broken_files_of_a_program_with_a_crate_are_no_problem() {
    let project = with_a_crate("generic-broken").knows_rust();
    project.write(&uses_the_crate("fig"));
    project.build_and_run();
    let breaks: [(&str, fn(&mut Vec<u8>)); 3] = [
        ("melon", |file| file.truncate(file.len() / 2)),
        ("lime", |file| {
            let (from, to) = (file.len() / 4, file.len() * 3 / 4);
            file[from..to].fill(0xff)
        }),
        ("kiwi", Vec::clear),
    ];

    for (word, damage) in breaks {
        for file in files_in(&project.kept()) {
            let mut bytes = std::fs::read(&file).unwrap();
            damage(&mut bytes);
            std::fs::remove_file(&file).unwrap();
            std::fs::write(&file, bytes).unwrap();
        }

        project.write(&uses_the_crate(word));
        let mut words = ["pear", "plum", word];
        words.sort();
        assert_eq!(project.build_and_run().0, words.join(" ") + "\n");
    }
}

/// The errors of `rustc`, for a program that it can't compile, still say where they are.
#[test]
fn a_program_with_a_mistake_builds_after_it_is_fixed() {
    let project = Project::new("mistake");
    project.write(&program(300, "  f149 y"));
    let built = project.command().output().unwrap();
    assert!(!built.status.success() && text(&built.stderr).contains("`y`"), "{}", text(&built.stderr));
    project.write(&program(300, "  f149 x"));
    assert!(!project.build_and_run().0.is_empty());
}

/// A function of the program that random edits change.
#[derive(Clone)]
struct Function {
    name: usize,
    kind: usize,
    number: usize,
    calls: Option<usize>,
}

/// So many ways there are to write one.
const KINDS: usize = 12;

impl Function {
    /// Each kind needs something else from the other pieces of the program.
    fn source(&self, fields: usize) -> String {
        let (n, name) = (self.number, self.name);
        let x = self.calls.map_or("x".to_string(), |f| format!("(f{f} (x % 1000))"));
        let body = match self.kind {
            0 => format!("  {x} + {n}"),
            1 => format!("  let all: Vector<u64> = [{x}, {n}]\n  largest all"),
            2 => format!("  let all: Vector<u32> = [{n}, 4]\n  {x} + u64.from (largest all)"),
            3 => format!("  let mut seen: Map<u64, String> = Map.new\n  seen[{n}] = \"a\"\n  seen[{x}] = \"b\"\n  u64.from seen.len"),
            4 => format!("  let mut seen: Map<String, u{}> = Map.new\n  seen[\"n\"] = {n}\n  {x} + u64.from seen.len", [8, 16, 32][n % 3]),
            5 => format!("  let shape = Square {{ side: {x} % 100 }}\n  let shape: &dyn Shape = dyn &shape\n  shape.area + {n}"),
            6 => format!("  let shape = Circle {{ size: {n} }}\n  let shape: &dyn Shape = dyn &shape\n  shape.area + {x}"),
            7 => format!("  let item = Item.new {x}\n  item.sum + {n}"),
            8 => format!("  let words = [\"a\", \"b\"].map (fun w -> \"#{{w}}{n}\")\n  {x} + u64.from (words.join \", \").len"),
            9 => format!("  let add = fun (y: u64) -> y + {n}\n  twice add {x}"),
            10 => format!("  area_of &(Square {{ side: {x} % 50 }}) + area_of &(Circle {{ size: {n} }})"),
            _ => format!("  let pair = ({x}, \"#{{x}}\")\n  pair.0 + u64.from pair.1.len + {n} + {fields}"),
        };
        format!("let f{name} (x: u64) : u64 =\n{body}\n\n")
    }
}

/// What the functions use, with so many fields in one of the types.
fn types(fields: usize) -> String {
    let all = || 0..=fields;
    let declared: String = all().map(|i| format!("  a{i}: u64\n")).collect();
    let filled: Vec<String> = all().map(|i| format!("a{i}: x + {i}")).collect();
    let sum: Vec<String> = all().map(|i| format!("self.a{i}")).collect();
    format!(
        "struct Item\n{declared}\nimpl Item\n  let new (x: u64) = Self {{ {} }}\n  let sum &self = {}\n\n\
         trait Shape\n  val area : &self -> u64\n\n\
         struct Square\n  side: u64\n\nimpl Shape for Square\n  let area &self = self.side * self.side\n\n\
         struct Circle\n  size: u64\n\nimpl Shape for Circle\n  let area &self = self.size * 3 + {fields}\n\n\
         let area_of<T: Shape> (shape: &T) : u64 = shape.area + 1\n\n\
         let largest<T: Ord + Clone> (all: &Vector<T>) : T =\n  let mut best = all[0].clone\n\
         \x20 for x in all\n    if x > &best then best = x.clone\n  best\n\n\
         let twice (f: &u64 -> u64) (x: u64) : u64 = f (f x)\n\n",
        filled.join(", "),
        sum.join(" + ")
    )
}

/// Changes a program in random ways, as a person does while working on it. Whatever was kept of
/// the last builds, even if files of it are broken, the program does what `nozomi run` does.
/// `NOZOMI_EDITS=300` makes more edits, and `NOZOMI_EDIT_SEED` others.
#[test]
fn random_edits_give_the_newest_program() {
    each_series(|series| random_edits("random", series, |project| project.build_and_run()));
}

/// The types of a large program are in several crates. Here a few are too.
#[test]
fn random_edits_of_types_in_several_crates_give_the_newest_program() {
    let build_and_run = |project: &Project| {
        let (file, out) = (project.0.join("src/main.nz"), project.0.join("big"));
        let source = std::fs::read_to_string(&file).unwrap();
        let work = project.0.join("work");
        std::fs::create_dir_all(&work).unwrap();
        let built = build_changes_in(&project.kept(), &file.to_string_lossy(), &source, &work, &out);
        assert!(built.is_ok_and(|built| !built.pieces.is_empty()), "it isn't built in pieces");
        let (stdout, stderr) = run(&out);
        (stdout, stderr.replace(&format!("{}/", project.0.display()), ""))
    };
    each_series(|series| random_edits("random-types", series, build_and_run));
}

/// `rustc` keeps parts of a program that uses a Rust crate. They must not be older than its types,
/// its packages, the crate, its version, and the options.
#[test]
fn random_edits_with_a_crate_give_the_newest_program() {
    each_series(random_edits_with_a_crate);
}

fn random_edits_with_a_crate(Series { seed, edits }: &Series) {
    let mut below = numbers(*seed);
    let project = Project::new("random-crate");
    let write = |path: &str, text: &str| {
        let file = project.0.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    };
    let lists = "[dependencies]\ntags = { path = \"tags\" }\n\n[rust]\nshelf = { path = \"shelf\" }\n";
    write("package.toml", &format!("[package]\nname = \"big\"\n\n{lists}"));
    write("tags/package.toml", "[package]\nname = \"tags\"\n");
    write("tags/src/lib.nzi", "val tag : u64 -> String\n");
    let what = ["the program", "a type", "the package", "the crate", "its version", "the options", "a broken file"];
    let mut numbers = [1; 6];

    for edit in 0..*edits {
        let kind = below(what.len());

        match numbers.get_mut(kind) {
            Some(number) => *number = below(4),
            None => {
                let kept = files_in(&project.kept());

                if !kept.is_empty() {
                    let file = &kept[below(kept.len())];
                    let bytes = std::fs::read(file).unwrap();
                    std::fs::remove_file(file).unwrap();
                    std::fs::write(file, &bytes[..bytes.len() / 2]).unwrap();
                }

                numbers[0] += 1;
            }
        }

        let [size, fields, tag, at, version, options] = numbers;
        let all = || (0..fields).map(|i| format!("a{i}"));
        let declared: String = all().map(|name| format!("  {name}: u64\n")).collect();
        let filled: String = all().map(|name| format!("{name}: 10, ")).collect();
        let sum: String = all().map(|name| format!(" + item.{name}")).collect();
        write(
            "src/main.nz",
            &format!(
                "use Rust.shelf.Shelf\nuse Tags\n\nstruct Item\n{declared}  size: u64\n\n\
                 let main () =\n  let mut shelf: Shelf<Item> = Shelf.new\n  \
                 shelf.put 1 Item {{ {filled}size: {size} }}\n  \
                 for item in &shelf.all\n    print (item.size{sum})\n  \
                 print \"#{{shelf.about}} #{{Tags.tag 4}}\"\n"
            ),
        );
        write("tags/src/lib.nz", &format!("let tag (n: u64) : String = \"<#{{n + {tag}}}>\"\n"));
        let about = format!("[package]\nname = \"shelf\"\nversion = \"0.{version}.0\"\nedition = \"2021\"\n");
        write("shelf/Cargo.toml", &format!("{about}\n[workspace]\n"));
        write(
            "shelf/src/lib.rs",
            &format!(
                "pub struct Shelf<T> {{ all: std::collections::BTreeMap<u64, Vec<T>> }}\n\
                 impl<T: Clone> Shelf<T> {{\n    \
                 pub fn new() -> Shelf<T> {{ Shelf {{ all: Default::default() }} }}\n    \
                 pub fn put(&mut self, at: u64, one: T) {{ self.all.entry(at + {at}).or_default().push(one) }}\n    \
                 pub fn all(&self) -> Vec<T> {{ self.all.values().flatten().cloned().collect() }}\n    \
                 pub fn about(&self) -> String {{\n        \
                 let loud = if cfg!(loud) {{ \"loud\" }} else {{ \"calm\" }};\n        \
                 format!(\"{{}} {{}} {{loud}}\", self.all.keys().sum::<u64>(), env!(\"CARGO_PKG_VERSION\"))\n    \
                 }}\n}}\n"
            ),
        );

        let is_loud = options % 2 == 0;
        let built = project.command().env("RUSTFLAGS", if is_loud { "--cfg loud" } else { "" }).output().unwrap();
        assert!(built.status.success(), "seed {seed}, edit {edit}: {}: {}", what[kind], text(&built.stderr));
        let how = if is_loud { "loud" } else { "calm" };
        let expected = format!("{}\n{} 0.{version}.0 {how} <{}>\n", size + 10 * fields, 1 + at, 4 + tag);
        assert_eq!(run(&project.0.join("target/debug/big")).0, expected, "seed {seed}, edit {edit}: {}", what[kind]);
        // It was really built in pieces. `rustc` can stop at a broken file of its own, and then the
        // program is built without them.
        assert!(what[kind] == "a broken file" || !project.machine_code().is_empty());
    }
}

fn setting(name: &str, usual: u64) -> u64 {
    std::env::var(name).map_or(usual, |n| n.parse().unwrap())
}

/// So many random edits of one program. A build keeps ten older ones, which is less than that.
struct Series {
    seed: u64,
    edits: u64,
}

/// Two programs are edited side by side.
fn each_series(test: impl Fn(&Series) + Sync) {
    let (seed, edits) = (setting("NOZOMI_EDIT_SEED", 1), setting("NOZOMI_EDITS", 24).div_ceil(2));
    side_by_side(&[Series { seed, edits }, Series { seed: seed + 1, edits }], test);
}

/// Gives a random number below another one.
fn numbers(seed: u64) -> impl FnMut(usize) -> usize {
    let mut state = seed;
    move |n| {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (state >> 33) as usize % n
    }
}

fn random_edits(name: &str, Series { seed, edits }: &Series, build_and_run: impl Fn(&Project) -> (String, String)) {
    let mut below = numbers(*seed);
    let project = Project::new(name);
    let mut fields = 1;
    let new = |name: usize, below: &mut dyn FnMut(usize) -> usize| Function {
        name,
        kind: below(KINDS),
        number: below(100) + 1,
        // Only older ones, so that nothing calls itself.
        calls: (name > 0 && below(3) > 0).then(|| below(name)),
    };
    let mut functions: Vec<Function> = (0..260).map(|name| new(name, &mut below)).collect();

    for edit in 0..*edits {
        let i = below(functions.len());
        let what = match below(8) {
            0 => {
                functions.push(new(functions.len(), &mut below));
                "a new function"
            }
            1 => {
                functions[i] = new(functions[i].name, &mut below);
                "another body"
            }
            2 => {
                let j = below(functions.len());
                functions.swap(i, j);
                "another order"
            }
            3 => {
                fields = below(4);
                "another type"
            }
            4 => {
                let kept = files_in(&project.kept());

                if !kept.is_empty() {
                    let file = &kept[below(kept.len())];
                    let bytes = std::fs::read(file).unwrap();
                    std::fs::remove_file(file).unwrap();

                    if below(2) == 0 {
                        std::fs::write(file, &bytes[..bytes.len() / 2]).unwrap();
                    }
                }

                functions[i].number += 1;
                "a broken file"
            }
            _ => {
                functions[i].number = below(100) + 1;
                "another number"
            }
        };

        let all: String = functions.iter().map(|f| f.source(fields)).collect();
        let calls: String = (0..functions.len()).map(|f| format!("  print (f{f} {f})\n")).collect();
        // The end is a crash, which shows its lines.
        let main = format!("let main () =\n{calls}  print (10 / (f0 0 - f0 0))\n");
        project.write(&format!("{}{all}{main}", types(fields)));
        let mut run = Command::new(env!("CARGO_BIN_EXE_nozomi"));
        let run = run.args(["run", "src/main.nz"]).current_dir(&project.0).output().unwrap();
        let built = build_and_run(&project);
        // `run` also shows the line itself.
        let place = |stderr: &str| -> Vec<String> { stderr.lines().take(2).map(|l| l.trim().to_string()).collect() };
        assert_eq!(built.0, text(&run.stdout), "seed {seed}, edit {edit}: {what}");
        assert_eq!(place(&built.1), place(&text(&run.stderr)), "seed {seed}, edit {edit}: {what}");
        // It was really built in pieces.
        assert!(!project.machine_code().is_empty());
    }
}
