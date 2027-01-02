//! `nozomi new`, `nozomi init`, and the commands that need no file in a project.

use nozomi_compiler::disk::for_test;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// An empty folder that is in no git repository.
fn folder(name: &str) -> PathBuf {
    let folder = for_test(&format!("project-{name}"));
    folder.canonicalize().unwrap()
}

/// Did it end well, and what did it print?
fn nozomi(folder: &Path, args: &[&str]) -> (bool, String) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_nozomi"));
    command.args(args).current_dir(folder);
    // Whatever git settings there are, they aren't the test's.
    command.env("GIT_CONFIG_GLOBAL", "/dev/null").env("GIT_CONFIG_NOSYSTEM", "1");
    command.env("GIT_CEILING_DIRECTORIES", std::env::temp_dir().canonicalize().unwrap());
    command.env_remove("GIT_DIR").env_remove("GIT_WORK_TREE").env_remove("GIT_TEMPLATE_DIR");
    let out = command.output().unwrap();
    (out.status.success(), String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr))
}

fn ok(text: &str) -> (bool, String) {
    (true, text.to_string())
}

fn read(path: PathBuf) -> String {
    fs::read_to_string(path).unwrap()
}

#[test]
fn a_new_project_runs_and_is_clean() {
    let here = folder("new");
    assert_eq!(
        nozomi(&here, &["new", "my-shop"]),
        ok("made the project `my-shop`\nrun it with `cd my-shop` and `nozomi run`\n")
    );
    let shop = here.join("my-shop");
    let manifest = "[package]\nname = \"my-shop\"\nversion = \"0.1.0\"\nedition = \"2026\"\n";
    assert_eq!(read(shop.join("package.toml")), manifest);
    assert_eq!(read(shop.join(".gitignore")), "/target\n");

    if Command::new("git").arg("--version").output().is_ok() {
        assert!(shop.join(".git").is_dir());
    }

    let main = read(shop.join("src/main.nz"));
    assert_eq!(nozomi(&shop, &["run"]), ok("Hello, world!\n"));
    assert_eq!(nozomi(&shop, &["check"]), ok(""));
    assert_eq!(nozomi(&shop, &["lint", "--pedantic"]), ok(""));
    assert_eq!(nozomi(&shop, &["fmt"]), ok(""));
    assert_eq!(read(shop.join("src/main.nz")), main);

    for start in [shop.clone(), shop.join("src")] {
        assert_eq!(nozomi(&start, &["test"]), ok("1 test passed\n"));
        assert_eq!(nozomi(&start, &["run"]), ok("Hello, world!\n"));
    }

    assert_eq!(nozomi(&shop, &["build"]), ok("built target/release/my-shop\n"));
    assert_eq!(nozomi(&shop.join("src"), &["build", "--debug"]), ok("built ../target/debug/my-shop\n"));

    for built in ["target/release/my-shop", "target/debug/my-shop"] {
        assert_eq!(Command::new(shop.join(built)).output().unwrap().stdout, b"Hello, world!\n");
    }
}

#[test]
fn a_new_library_checks_and_tests() {
    let here = folder("new-lib");
    assert_eq!(
        nozomi(&here, &["new", "--lib", "pricing"]),
        ok("made the project `pricing`\ntest it with `cd pricing` and `nozomi test`\n")
    );
    let pricing = here.join("pricing");
    let manifest = "[package]\nname = \"pricing\"\nversion = \"0.1.0\"\nedition = \"2026\"\n";
    assert_eq!(read(pricing.join("package.toml")), manifest);
    assert!(read(pricing.join("src/lib.nzi")).contains("val greeting : String -> String"));
    assert!(!pricing.join("src/main.nz").exists());
    assert_eq!(nozomi(&pricing, &["check"]), ok(""));
    assert_eq!(nozomi(&pricing, &["test"]), ok("1 test passed\n"));
    assert!(!nozomi(&pricing, &["run"]).0);
}

#[test]
fn init_lib_overwrites_nothing() {
    let here = folder("init-lib");
    let old = here.join("old");
    fs::create_dir_all(old.join("src")).unwrap();
    let mine = "let greeting name = \"Hi #{name}\"\n";
    fs::write(old.join("src/lib.nz"), mine).unwrap();
    let (done, said) = nozomi(&old, &["init", "--lib"]);
    assert!(done && said.contains("`src/lib.nz` was there already"), "{said}");
    assert_eq!(read(old.join("src/lib.nz")), mine);
    assert!(old.join("src/lib.nzi").is_file());
    assert!(!old.join("src/main.nz").exists());
    assert_eq!(nozomi(&old, &["check"]), ok(""));
}

#[test]
fn a_project_with_modules_and_arguments() {
    let here = folder("modules");
    nozomi(&here, &["new", "tool"]);
    let tool = here.join("tool");
    let write = |file: &str, text: &str| fs::write(tool.join(file), text).unwrap();
    let main =
        "mod Order\n\nlet main (args: Vector<String>) =\n  print (Order.twice 2)\n  for a in args\n    print a\n";
    write("src/main.nz", main);
    write("src/order.nz", "let twice (n: u32) = n * 2\n");
    write("other.nz", "print \"other\"\n");
    assert_eq!(nozomi(&tool, &["run", "a", "b"]), ok("4\na\nb\n"));
    assert_eq!(nozomi(&tool, &["run", "--", "x.nz"]), ok("4\nx.nz\n"));
    assert_eq!(nozomi(&tool.join("src"), &["run", "a"]), ok("4\na\n"));
    assert_eq!(nozomi(&tool, &["run", "other.nz"]), ok("other\n"));
    assert_eq!(nozomi(&tool.join("src"), &["run", "../other.nz"]), ok("other\n"));
    write("src/order.nz", "let twice (n: u32) =\n    n * 2\n");
    assert_eq!(nozomi(&tool.join("src"), &["fmt"]), ok(""));
    assert_eq!(read(tool.join("src/order.nz")), "let twice (n: u32) =\n  n * 2\n");
    write("other.nz", "let main () =\n  let unused = 1\n  print \"other\"\n");
    assert!(nozomi(&tool, &["check"]).0);
    let (linted, said) = nozomi(&tool, &["lint"]);
    assert!(!linted && said.contains("other.nz:2:"), "{said}");
    fs::remove_file(tool.join("src/main.nz")).unwrap();
    let (ran, said) = nozomi(&tool, &["run"]);
    assert!(!ran && said.starts_with("error: there is no `src/main.nz`\n"), "{said}");
}

#[test]
fn a_module_in_a_folder() {
    let here = folder("nested");
    nozomi(&here, &["new", "texts"]);
    let texts = here.join("texts");
    let write = |file: &str, text: &str| fs::write(texts.join(file), text).unwrap();
    fs::create_dir(texts.join("src/lib")).unwrap();
    write("src/lib/copy.nz", "let twice text = \"#{text} #{text}\"\n");
    write("src/main.nz", "mod Lib\n\nuse Crate.Lib.Copy\n\nlet main () = print (Copy.twice \"tea\")\n");
    let (ran, said) = nozomi(&texts, &["run"]);
    let help = "= help: make `src/lib.nz`, with a `mod` line for each file in `src/lib` that you want to use\n";
    assert!(!ran && said.contains(help), "{said}");
    write("src/lib.nz", "mod Copy\n");
    assert_eq!(nozomi(&texts, &["run"]), ok("tea tea\n"));
}

#[test]
fn init_overwrites_nothing() {
    let here = folder("init");
    let old = here.join("old");
    fs::create_dir_all(old.join("src")).unwrap();
    fs::write(old.join("src/main.nz"), "print 1\n").unwrap();
    fs::write(old.join(".gitignore"), "logs\n").unwrap();
    let said = "made the project `old`\n\
                `src/main.nz` was there already, and is as it was\n\
                `.gitignore` was there already, and is as it was\n\
                add `/target` to `.gitignore`: that is where the programs go\n";
    assert_eq!(nozomi(&old, &["init"]), ok(said));
    assert_eq!(read(old.join("src/main.nz")), "print 1\n");
    assert_eq!(read(old.join(".gitignore")), "logs\n");
    assert!(old.join("package.toml").is_file());
    let (done, said) = nozomi(&old, &["init"]);
    assert!(done && said.starts_with("`package.toml` was there already"), "{said}");
}

#[test]
fn new_in_a_workspace_says_what_to_exclude() {
    let here = folder("workspace");
    let crates = here.join("crates");
    fs::create_dir_all(&crates).unwrap();
    let manifest = "[workspace]\nresolver = \"3\"\nmembers = [\"crates/*\"]\n";
    fs::write(here.join("Cargo.toml"), manifest).unwrap();

    let (made, said) = nozomi(&crates, &["new", "helper"]);
    assert!(made && said.contains("add `exclude = [\"crates/helper\"]` under `[workspace]`"), "{said}");
    assert_eq!(read(here.join("Cargo.toml")), manifest);

    // A workspace that already excludes the folder says nothing.
    let excluded = manifest.to_string() + "exclude = [\"crates/tool\"]\n";
    fs::write(here.join("Cargo.toml"), &excluded).unwrap();
    let (made, said) = nozomi(&crates, &["new", "tool"]);
    assert!(made && !said.contains("exclude"), "{said}");

    // Cargo takes only one `exclude`.
    let (made, said) = nozomi(&crates, &["new", "other"]);
    assert!(made && said.contains("add `\"crates/other\"` to `exclude` there"), "{said}");
}

#[test]
fn init_makes_a_name_from_the_folder() {
    let here = folder("init-name");
    let shop = here.join("My Shop.v2");
    fs::create_dir(&shop).unwrap();
    assert_eq!(nozomi(&shop, &["init"]), ok("made the project `my-shop-v2`\n"));
    assert!(read(shop.join("package.toml")).contains("name = \"my-shop-v2\""));

    let source = shop.join("src");
    let (made, said) = nozomi(&source, &["init"]);
    assert!(made && said.starts_with("made the project `src`\nit is inside the project in `"), "{said}");
}

#[test]
fn names_and_folders_that_are_refused() {
    let here = folder("names");

    for name in ["My App", "é", "..", "a/b", "1x", "-x", "Shop", "match", "rust", ""] {
        let (made, said) = nozomi(&here, &["new", name]);
        let start = format!("error: `{name}` can't be the name of a project\n   = help: ");
        assert!(!made && said.starts_with(&start), "{said}");
    }

    assert_eq!(fs::read_dir(&here).unwrap().count(), 0);
    fs::create_dir(here.join("taken")).unwrap();
    let (made, said) = nozomi(&here, &["new", "taken"]);
    assert!(!made && said.starts_with("error: `taken` is there already\n"), "{said}");
    assert_eq!(fs::read_dir(here.join("taken")).unwrap().count(), 0);
    fs::create_dir(here.join("1é")).unwrap();
    assert!(!nozomi(&here.join("1é"), &["init"]).0);
    assert_eq!(fs::read_dir(here.join("1é")).unwrap().count(), 0);
}

#[test]
fn no_git_repository_inside_another() {
    let here = folder("git");

    if Command::new("git").arg("--version").output().is_ok() {
        nozomi(&here, &["new", "outer"]);
        nozomi(&here.join("outer"), &["new", "inner"]);
        assert!(!here.join("outer/inner/.git").exists());
    }
}

#[test]
fn fix_goes_through_the_project() {
    let shop = folder("fix");
    fs::create_dir(shop.join("src")).unwrap();
    fs::write(shop.join("package.toml"), "[package]\nname = \"shop\"\nversion = \"0.1.0\"\n").unwrap();
    fs::write(shop.join("src/main.nz"), "mod Way\n\nlet main () = print (Way.pick 2)\n").unwrap();
    fs::write(shop.join("src/way.nz"), "let pick (n: i32) : i32 =\n  return if n > 1 then 1 else 2\n").unwrap();

    // The whole project has to be clean.
    assert!(Command::new("git").args(["init", "-q"]).current_dir(&shop).status().unwrap().success());
    let (done, said) = nozomi(&shop, &["fix"]);
    // There is no commit at all: it says what to type.
    assert!(!done && said.contains("isn't committed yet") && said.contains("--allow-dirty"), "{said}");
    assert!(said.contains("`git add -A && git commit -m start`"), "{said}");

    let (done, said) = nozomi(&shop.join("src"), &["fix", "--allow-dirty"]);
    assert!(done && said.starts_with("fixed "), "{said}");
    assert!(read(shop.join("src/way.nz")).ends_with("=\n  (if n > 1 then 1 else 2)\n"));
    assert_eq!(nozomi(&shop, &["run"]), ok("1\n"));

    fs::rename(shop.join("src/main.nz"), shop.join("src/lib.nz")).unwrap();
    fs::write(shop.join("src/lib.nz"), "enum Way =\n  | Up\n  | Down\n").unwrap();
    assert!(nozomi(&shop, &["fix", "--allow-dirty"]).0);
    assert_eq!(read(shop.join("src/lib.nz")), "enum Way\n  | Up\n  | Down\n");
}

#[test]
fn outside_a_project_a_file_is_needed() {
    let here = folder("outside");

    for command in ["run", "build", "check", "lint", "fmt", "fix"] {
        let (done, said) = nozomi(&here, &[command]);
        assert!(!done && said.contains("`nozomi new <name>`"), "{said}");
    }
}
