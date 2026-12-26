//! `[dependencies]` in `package.toml`: `tests/packages/`, and Git repositories
//! that are made here.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn packages() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/packages").canonicalize().unwrap()
}

/// An empty folder.
fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("nozomi-packages-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    folder.canonicalize().unwrap()
}

/// Did it end well, and what did it print?
fn run(program: &str, folder: &Path, args: &[&str]) -> (bool, String) {
    let mut command = Command::new(program);
    command.args(args).current_dir(folder);
    // Whatever git settings there are, they aren't the test's.
    command.env("GIT_CONFIG_GLOBAL", "/dev/null").env("GIT_CONFIG_NOSYSTEM", "1");
    let out = command.output().unwrap();
    (out.status.success(), String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr))
}
fn nozomi(folder: &Path, args: &[&str]) -> (bool, String) {
    run(env!("CARGO_BIN_EXE_nozomi"), folder, args)
}
fn git(folder: &Path, args: &[&str]) {
    let who = ["-c", "user.name=t", "-c", "user.email=t@example.invalid"];
    let (ok, out) = run("git", folder, &[&who, args].concat());
    assert!(ok, "{out}");
}

fn ok(text: &str) -> (bool, String) {
    (true, text.to_string())
}

/// Writes files, each with its path in the folder.
fn write(folder: &Path, files: &[(&str, &str)]) {
    for (path, text) in files {
        let path = folder.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
}

/// The messages and the helps of a check.
fn messages(folder: &Path, args: &[&str]) -> Vec<String> {
    let (_, out) = nozomi(folder, args);
    let is_said = |l: &&str| l.starts_with("error") || l.starts_with("warning") || l.starts_with("  = help");
    let is_said = |l: &&str| is_said(l) && !l.contains("nozomi explain");
    out.lines().filter(is_said).map(|l| l.trim().to_string()).collect()
}

#[test]
fn a_program_uses_a_package() {
    let app = packages().join("app");
    let expected = fs::read_to_string(app.join("src/main.out")).unwrap();
    assert_eq!(nozomi(&app, &["run"]), ok(&expected));
    let program = folder("built").join("app");
    let (is_built, out) = nozomi(&app, &["build", "-o", program.to_str().unwrap(), "src/main.nz"]);
    assert!(is_built, "{out}");
    assert_eq!(run(program.to_str().unwrap(), &app, &[]), ok(&expected));
    // Not the warnings and the tests of the packages.
    assert_eq!(nozomi(&app, &["check"]), ok(""));
    assert_eq!(nozomi(&app, &["test", "src"]), ok("1 test passed\n"));
    // Only Git packages need a lock.
    assert!(!app.join("package.lock").exists());
}

#[test]
fn a_package_is_checked_on_its_own() {
    let shop = packages().join("shop");
    assert_eq!(nozomi(&shop, &["check"]), ok(""));
    assert_eq!(nozomi(&shop, &["test"]), ok("1 test passed\n"));
    let (is_run, out) = nozomi(&shop, &["run"]);
    assert!(!is_run && out.contains("this is a library"), "{out}");
}

#[test]
fn a_package_keeps_the_rest_private() {
    let app = packages().join("app");
    assert_eq!(
        messages(&app, &["check", "errors/private.nz"]),
        [
            "error[private]: `Hidden` is private to the package `Shop`",
            "= help: list it in `lib.nzi` to make it public",
            "error[private]: `secret` is private to the package `Shop`",
            "= help: list it in `lib.nzi` to make it public",
            "error[private]: `count` is private to its package",
            "= help: `pricing.nzi` lists it with `package val`",
            "error[unknown-name]: `Shop` is a whole package",
            "= help: say what of it you use, as in `use Shop.Order`",
        ]
    );
    assert_eq!(
        messages(&app, &["check", "errors/private_methods.nz"]),
        [
            "error[private]: the method `audit` of `Shop.Order.Order` is private to its package",
            "= help: `order.nzi` lists it with `package val`",
            "error[private]: the field `size` of `Shop.Hidden.Ghost` is private to its package",
            "= help: other packages see what a module's `.nzi` lists, and this one has none",
            "error[private]: the method `name` of `Shop.Hidden.Ghost` is private to its package",
            "= help: other packages see what a module's `.nzi` lists, and this one has none",
        ]
    );
    assert_eq!(
        messages(&app, &["check", "errors/unknown.nz"]),
        [
            "error[unknown-name]: `Shopp` isn't a place `use` can start from",
            "= help: did you mean the package `Shop`?",
            "error[unknown-name]: `Crafts` isn't a place `use` can start from",
            "= help: a package needs a line under `[dependencies]` in `package.toml`",
        ]
    );
}

/// Each problem of a package is said once.
#[test]
fn a_wrong_package_is_an_error() {
    let here = folder("wrong");
    let program = "use Shop.Order\nuse Shop.Price\n\nlet main () = print 1.5\n";
    write(&here, &[("app/src/main.nz", program), ("empty/readme", "")]);
    let app = here.join("app");
    let check = |line: &str| {
        fs::write(app.join("package.toml"), format!("[dependencies]\n{line}\n")).unwrap();
        let all = messages(&app, &["check"]);
        assert!(all.iter().filter(|m| m.starts_with("error")).count() == 1, "{all:?}");
        all[0].clone()
    };
    assert_eq!(
        check("shop = \"1\""),
        "error[package]: `package.toml`: `shop` needs a place: there is no registry of packages yet"
    );
    assert_eq!(
        check("shop = { path = \"../empty\" }"),
        "error[package]: there is no `package.toml` in `../empty`, where `shop` should be"
    );
    assert!(check("shop = { git = \"/nowhere/at/all\" }").contains("cannot fetch the package `shop`"));
    // Packages that need each other.
    write(
        &here,
        &[
            ("shop/package.toml", "[dependencies]\nshelf = { path = \"../shelf\" }\n"),
            ("shelf/package.toml", "[dependencies]\nshop = { path = \"../shop\" }\n"),
        ],
    );
    assert_eq!(check("shop = { path = \"../shop\" }"), "error[package]: the package in `../shop` needs itself");
    // What a package shows needs an interface.
    write(
        &here,
        &[
            ("shop/package.toml", ""),
            ("shop/src/lib.nz", "mod Order\n"),
            ("shop/src/lib.nzi", "use Crate.Order\n"),
            ("shop/src/order.nz", "let price () : u32 = 1\n"),
            ("app/src/main.nz", "use Shop.Order\n\nlet main () = print 1.5\n"),
        ],
    );
    assert_eq!(
        check("shop = { path = \"../shop\" }"),
        "error[private]: other packages can't use `Order`: there is no `order.nzi` that lists it"
    );
}

#[test]
fn git_packages_stay_at_their_commit() {
    let here = folder("git");
    let words = here.join("words");
    let library = |mark: &str| format!("let shout (text: String) = \"#{{text.upper}}{mark}\"\n");
    write(
        &words,
        &[
            ("package.toml", "[package]\nname = \"words\"\n"),
            ("src/lib.nzi", "val shout : String -> String\n"),
            ("src/lib.nz", &library("!")),
        ],
    );
    git(&words, &["init", "--quiet", "-b", "main"]);
    git(&words, &["add", "-A"]);
    git(&words, &["commit", "--quiet", "-m", "one"]);
    git(&words, &["tag", "v1"]);
    let app = here.join("app");
    write(&app, &[("src/main.nz", "use Words.shout\n\nlet main () = print (shout \"hi\")\n")]);
    let wants = |rest: &str| {
        let line = format!("[dependencies]\nwords = {{ git = \"{}\"{rest} }}\n", words.display());
        fs::write(app.join("package.toml"), line).unwrap();
    };
    wants("");
    assert_eq!(nozomi(&app, &["run"]), ok("HI!\n"));
    let lock = fs::read_to_string(app.join("package.lock")).unwrap();
    assert!(lock.starts_with("[[nozomi]]\ngit = "), "{lock}");

    write(&words, &[("src/lib.nz", &library("!!"))]);
    git(&words, &["commit", "--quiet", "-am", "two"]);
    assert_eq!(nozomi(&app, &["run"]), ok("HI!\n"));
    assert_eq!(fs::read_to_string(app.join("package.lock")).unwrap(), lock);
    // Without the lock, it is the newest one again.
    fs::remove_file(app.join("package.lock")).unwrap();
    assert_eq!(nozomi(&app, &["run"]), ok("HI!!\n"));
    wants(", tag = \"v1\"");
    assert_eq!(nozomi(&app, &["run"]), ok("HI!\n"));
    let rev = lock.lines().find_map(|l| l.strip_prefix("rev = \"")).unwrap();
    wants(&format!(", rev = \"{}\"", &rev[..10]));
    assert_eq!(nozomi(&app, &["run"]), ok("HI!\n"));
    wants(", branch = \"nowhere\"");
    let (is_run, out) = nozomi(&app, &["run"]);
    assert!(!is_run && out.contains("cannot fetch the package `words`"), "{out}");
}
