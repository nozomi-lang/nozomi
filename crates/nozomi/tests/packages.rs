//! `[dependencies]` in `package.toml`: `tests/packages/`, and Git repositories
//! that are made here.

use nozomi_compiler::disk::for_test;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn packages() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/packages").canonicalize().unwrap()
}

/// An empty folder.
fn folder(name: &str) -> PathBuf {
    let folder = for_test(&format!("packages-{name}"));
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

/// The places that errors show, such as `package.toml:2:1`.
fn places(folder: &Path, args: &[&str]) -> Vec<String> {
    let (_, out) = nozomi(folder, args);
    out.lines().filter_map(|l| Some(l.trim().strip_prefix("--> ")?.to_string())).collect()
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

/// With and without another `use` line for the package.
#[test]
fn a_name_of_a_package_needs_a_use_line() {
    let app = folder("no-use-line");
    let shop = "[package]\nname = \"shop\"\n";
    write(&app, &[("package.toml", "[dependencies]\nshop = { path = \"shop\" }\n"), ("shop/package.toml", shop)]);
    write(&app, &[("shop/src/lib.nz", "let open () = 9u32\n\nlet close () = 18u32\n")]);
    write(&app, &[("shop/src/lib.nzi", "val open : () -> u32\nval close : () -> u32\n")]);

    for first in ["", "use Shop.close\n\n"] {
        write(&app, &[("src/main.nz", &format!("{first}let main () = print Shop.open\n"))]);
        let help = "= help: it is a package: add `use Shop`";
        let said = messages(&app, &["check"]);
        assert_eq!(said[..2], ["error[unknown-name]: `Shop` is not defined", help]);

        nozomi(&app, &["fix"]);
        let fixed = fs::read_to_string(app.join("src/main.nz")).unwrap();
        assert!(fixed.starts_with("use Shop\n"), "{fixed}");
        assert_eq!(nozomi(&app, &["run"]), ok("9\n"));
    }
}

/// `use Shop` is for the package what `use Nozomi.Heap` is for a module of the library.
#[test]
fn a_whole_package_can_be_used() {
    let app = folder("whole");
    let dependencies = "[dependencies]\nshop = { path = \"shop\" }\ndoor = { path = \"door\" }\n";
    write(&app, &[("package.toml", dependencies)]);

    let order = "struct Order\n  id: u32\n\nimpl Order\n  val new : u32 -> Self\n";
    let shop = "use Crate.Order.Order\nuse Crate.Prices\n\nval open : () -> u32\n";
    write(
        &app,
        &[
            ("shop/package.toml", "[package]\nname = \"shop\"\n"),
            ("shop/src/lib.nz", "mod Order\nmod Prices\n\nlet open () = 9u32\n\nlet secret () = 1u32\n"),
            ("shop/src/lib.nzi", shop),
            ("shop/src/order.nz", "impl Order\n  let new id = Order { id }\n"),
            ("shop/src/order.nzi", order),
            ("shop/src/prices.nz", "let lowest () = 3u32\n"),
            ("shop/src/prices.nzi", "val lowest : () -> u32\n"),
        ],
    );
    // Its type has the same name, and a module of its own.
    let door = "struct Door\n  is_open: bool\n\nimpl Door\n  val new : () -> Self\n";
    write(
        &app,
        &[
            ("door/package.toml", "[package]\nname = \"door\"\n"),
            ("door/src/lib.nz", "mod Door\n\nlet count () = 2u32\n"),
            ("door/src/lib.nzi", "use Crate.Door.Door\n\nval count : () -> u32\n"),
            ("door/src/door.nz", "impl Door\n  let new () = Door { is_open: true }\n"),
            ("door/src/door.nzi", door),
        ],
    );

    let main = "use Door\nuse Shop\n\n\
                let id_of (order: &Shop.Order) = order.id\n\n\
                let is_open (door: &Door) = door.is_open\n\n\
                let main () =\n  \
                  let order = Shop.Order.new 7\n  \
                  print \"#{Shop.open} #{id_of order} #{Shop.Prices.lowest}\"\n  \
                  print \"#{Door.count} #{is_open Door.new}\"\n";
    write(&app, &[("src/main.nz", main)]);
    assert_eq!(nozomi(&app, &["check"]), ok(""));
    assert_eq!(nozomi(&app, &["run"]), ok("9 7 3\n2 true\n"));
    let program = app.join("app");
    let (is_built, out) = nozomi(&app, &["build", "-o", program.to_str().unwrap(), "src/main.nz"]);
    assert!(is_built, "{out}");
    assert_eq!(run(program.to_str().unwrap(), &app, &[]), ok("9 7 3\n2 true\n"));

    let wrong = "use Door\nuse Shop\n\nlet main () =\n  print Shop.secret\n  print Shop.opne\n";
    write(&app, &[("src/main.nz", wrong)]);
    assert_eq!(
        messages(&app, &["check"]),
        [
            "error[private]: `secret` is private to the package `Shop`",
            "= help: list it in `lib.nzi` to make it public",
            "error[unknown-name]: the package `Shop` has no `opne`",
            "= help: did you mean `open`?"
        ]
    );
}

/// An example in the docs of a package can stand in the program of a user as it is.
#[test]
fn an_example_uses_its_package_as_others_do() {
    let here = folder("examples");
    let in_lib = "assert (MyShop.parse \"12\").is_ok";
    let in_order = "assert (MyShop.Order.new 3).total == MyShop.twice 3 - 3";
    let lib = "mod Order\n\nimpl MyShop\n  let new rate = MyShop { rate }\n\n\
               let parse (text: &String) : Result<u64, String> = text.parse\n\n\
               let twice (n: u64) = n * 2\n\nlet secret () = 1u64\n";
    let listed = |example: &str| {
        format!(
            "use Crate.Order.Order\n\nstruct MyShop\n  rate: u64\n\nimpl MyShop\n  val new : u64 -> Self\n\n\
             /// The number in a text.\n///\n///     {example}\nval parse : &String -> Result<u64, String>\n\n\
             /// Both ways.\n///\n///     assert twice 2 == MyShop.twice 2\n\
             ///     let shop: MyShop = MyShop.new 2\n///     assert shop.rate == 2\nval twice : u64 -> u64\n"
        )
    };
    let order = format!(
        "struct Order\n\nimpl Order\n  /// A new one.\n  ///\n  ///     {in_order}\n  \
         ///     assert (Order.new 3).total == 3\n  val new : u64 -> Self\n  val total : &self -> u64\n"
    );
    write(
        &here,
        &[
            ("my-shop/package.toml", "[package]\nname = \"my-shop\"\n"),
            ("my-shop/src/lib.nz", lib),
            ("my-shop/src/lib.nzi", &listed(in_lib)),
            (
                "my-shop/src/order.nz",
                "struct Order\n  n: u64\n\nimpl Order\n  let new n = Order { n }\n  let total &self = self.n\n",
            ),
            ("my-shop/src/order.nzi", &order),
            ("app/package.toml", "[dependencies]\nmy-shop = { path = \"../my-shop\" }\n"),
            ("app/src/main.nz", &format!("use MyShop\n\nlet main () =\n  {in_lib}\n  {in_order}\n")),
        ],
    );
    let shop = here.join("my-shop");
    assert_eq!(nozomi(&shop, &["test"]), ok("3 tests passed\n"));
    assert_eq!(nozomi(&here.join("app"), &["run"]), ok(""));

    for (wrong, message) in [
        ("print MyShop.secret", "error[private]: `secret` is private to the package `MyShop`"),
        ("print MyShop.twise", "error[unknown-name]: `MyShop.twise` isn't defined"),
    ] {
        write(&shop, &[("src/lib.nzi", &listed(wrong))]);
        assert_eq!(messages(&shop, &["test"])[0], message);
    }

    // Only an example is written for others.
    write(&shop, &[("src/lib.nzi", &listed(in_lib))]);
    write(&shop, &[("src/lib.nz", &format!("{lib}\n#[test]\nlet parses () = {in_lib}\n"))]);
    let (is_good, out) = nozomi(&shop, &["test"]);
    assert!(!is_good && out.contains("`MyShop.parse` isn't defined"), "{out}");
}

/// The package `time` has its own `Time.zone`, and its examples can still use the library's.
#[test]
fn a_package_can_have_a_name_of_the_library() {
    let here = folder("library-name");
    let listed =
        "/// A zone.\n///\n///     assert Time.zone == 1\n///     assert Time.now <= Time.now\nval zone : () -> u64\n";
    write(
        &here,
        &[
            ("package.toml", "[package]\nname = \"time\"\n"),
            ("src/lib.nz", "let zone () = 1u64\n"),
            ("src/lib.nzi", listed),
        ],
    );
    assert_eq!(nozomi(&here, &["test"]), ok("1 test passed\n"));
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

/// An error about a line of `[dependencies]` says what is wrong with that line.
#[test]
fn a_wrong_line_in_a_manifest_says_what_is_wrong() {
    let here = folder("lines");
    let program = "use Shop.price\n\nlet main () = print price\n";
    write(
        &here,
        &[
            ("app/src/main.nz", program),
            ("shop/package.toml", ""),
            ("shop/src/lib.nz", "let price () : u32 = 1\n"),
            ("shop/src/lib.nzi", "val price : () -> u32\n"),
        ],
    );
    let app = here.join("app");
    let run = |lines: &str| {
        fs::write(app.join("package.toml"), lines).unwrap();
        nozomi(&app, &["run"])
    };

    for good in [
        "[dependencies]\nshop.path = \"../shop\"\n",
        "[dependencies]\n\"shop\".\"path\" = '../shop'\n",
        "[dependencies.'shop']\npath = \"../shop\"\n",
        "[dependencies]\n'shop' = { \"path\" = \"../shop\" }\n",
    ] {
        assert_eq!(run(good), ok("1\n"), "{good}");
    }

    for (lines, message) in [
        ("shop { path = \"../shop\" }", "the line `shop { path = \"../shop\" }` can't be read"),
        ("shop \"../shop\"", "the line `shop \"../shop\"` can't be read"),
        ("shop.path = ../shop", "the line `shop.path = ../shop` can't be read"),
        ("shop = {\n  path = \"../shop\"\n}", "the line of `shop` has no `}` at its end"),
        (
            "shop = { path = \"../shop\", tag = \"v1\" }",
            "`shop` is in a folder, and `tag`, `branch` and `rev` are for a `git`",
        ),
        (
            "my-shop = { path = \"../shop\" }\nmy_shop = { path = \"../shop\" }",
            "`my-shop` and `my_shop` are both `MyShop` in a `use`",
        ),
    ] {
        let (is_run, out) = run(&format!("[dependencies]\n{lines}\n"));
        assert!(!is_run && out.starts_with(&format!("error[package]: `package.toml`: {message}\n")), "{out}");
        // The last of two lines that don't go together.
        let line = if lines.contains("\nmy_") { 3 } else { 2 };
        assert_eq!(places(&app, &["check"]), [format!("package.toml:{line}:1")], "{lines}");
    }

    let (is_run, out) = run("[dependencies]\nshop = { path = \"../shop\" }\nshop = { path = \"../other\" }\n");
    assert!(!is_run && out.starts_with("error[package]: `package.toml` lists `shop` twice\n"), "{out}");
    assert!(out.contains("\n --> package.toml:3:1\n"), "{out}");
}

/// Also if a Rust crate is the first that needs to know the packages, and if the line is nowhere.
#[test]
fn a_wrong_manifest_shows_its_own_line() {
    let here = folder("its-line");
    let manifest = "[package]\nname = \"sums\"\n\n[dependencies] # all\n  sha2 = \"0.11.3\"  # from crates.io\n";
    let program = "use Rust.sha2.Sha256\n\nlet main () = print 1\n";
    write(&here, &[("package.toml", manifest), ("src/main.nz", program), ("src/order.nz", "let price = 1\n")]);
    let (_, out) = nozomi(&here, &["check"]);
    let expected = "error[package]: `package.toml`: `sha2` needs a place: there is no registry of packages yet
 --> package.toml:5:3
  |
5 |   sha2 = \"0.11.3\"  # from crates.io
  |   ^^^^^^^^^^^^^^^
";
    assert!(out.contains(expected), "{out}");
    assert!(!out.contains("std/"), "{out}");

    // From another folder, and without a line that it could show.
    let (_, out) = nozomi(here.parent().unwrap(), &["check", &format!("{}/src/main.nz", here.display())]);
    assert!(out.contains("package.toml:5:3\n"), "{out}");
    fs::write(here.join("package.toml"), b"[package]\nname = \"\xff\"\n").unwrap();
    assert_eq!(places(&here, &["check"]).last().unwrap(), "package.toml:1:1");
}

/// Packages that aren't where they should be, or that need each other.
#[test]
fn a_problem_between_packages_names_them() {
    let here = folder("between");
    let needs = |name: &str, way: &str| format!("[dependencies]\n{name} = {{ path = \"{way}\" }}\n");
    write(
        &here,
        &[
            ("app/src/main.nz", "use Shop.price\n\nlet main () = print price\n"),
            ("app/package.toml", &needs("shop", "../shop")),
            ("shop/src/lib.nz", ""),
            ("shop/package.toml", &needs("shelf", "../shelf")),
            ("shelf/package.toml", &needs("wood", "../wood")),
            ("wood/package.toml", &needs("shop", "../shop")),
        ],
    );
    let app = here.join("app");
    let check = || messages(&app, &["check"]);
    assert_eq!(
        check(),
        [
            "error[package]: the package in `../shop` needs itself",
            "= help: it needs `../shelf`, which needs `../wood`, which needs `../shop`: \
             move what both need into a third package",
        ]
    );
    // The line that closes the circle.
    assert_eq!(places(&app, &["check"]), ["../wood/package.toml:2:1"]);
    write(&here, &[("shop/package.toml", &needs("shop", "."))]);
    assert_eq!(check()[1], "= help: remove its own line from its `[dependencies]`");

    // A folder with another name.
    write(&here, &[("shop/package.toml", &needs("shelf", "../shelves"))]);
    assert_eq!(
        check(),
        [
            "error[package]: there is no folder `../shelves`, where `shelf` should be",
            "= help: if it is in another folder now, change the `path` of `shelf` in `../shop/package.toml`",
        ]
    );
    assert_eq!(places(&app, &["check"]), ["../shop/package.toml:2:1"]);
}

/// What Git fetched is in our cache, which says nothing to anybody.
#[test]
fn a_problem_in_a_git_package_shows_its_address() {
    let here = folder("addresses");
    let words = words(&here);
    let url = words.display().to_string();
    let app = here.join("app");
    let wants = |git: &str| format!("[dependencies]\nwords = {{ git = \"{git}\" }}\n");
    write(
        &app,
        &[("src/main.nz", "use Words.shout\n\nlet main () = print (shout \"a\")\n"), ("package.toml", &wants(&url))],
    );
    let after = |manifest: &str| {
        write(&words, &[("package.toml", manifest)]);
        git(&words, &["commit", "--quiet", "-am", "more"]);
        let _ = fs::remove_file(app.join("package.lock"));
        messages(&app, &["check"])
    };
    assert_eq!(
        after("[dependencies]\nshelf = { path = \"../shelf\" }\n"),
        [
            &format!("error[package]: `{url}` needs `shelf` in `../shelf`, outside of its repository"),
            "= help: it has to list `shelf` with a `git` address",
        ]
    );
    // The line of the program that wants it.
    assert_eq!(places(&app, &["check"]), ["package.toml:2:1"]);
    assert_eq!(
        after("[dependencies]\nshelf = { path = \"shelf\" }\n"),
        [
            format!("error[package]: there is no folder `shelf` of `{url}`, where `shelf` should be"),
            format!(
                "= help: if it is in another folder now, change the `path` of `shelf` in `package.toml` of `{url}`"
            ),
        ]
    );
    assert_eq!(after(&wants(&url))[0], format!("error[package]: the package in `{url}` needs itself"));

    // Git runs in the cache, so it would look for this one there.
    assert_eq!(after(""), [""; 0]);
    let (is_added, out) = nozomi(&app, &["add", "more", "--git", "../words"]);
    assert!(!is_added && out.starts_with("error: `../words` isn't the address of a Git repository\n"), "{out}");
}

fn library(mark: &str) -> String {
    format!("let shout (text: String) = \"#{{text.upper}}{mark}\"\n")
}

/// A repository with the package `words`, whose first commit is `v1`.
fn words(here: &Path) -> PathBuf {
    let words = here.join("words");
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
    words
}

#[test]
fn git_packages_stay_at_their_commit() {
    let here = folder("git");
    let words = words(&here);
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

/// Two packages of one repository are at the same commit, and share the package that both need.
#[test]
fn a_repository_can_have_several_packages() {
    let here = folder("several");
    let many = here.join("many");
    let needs_tea = |name: &str| {
        format!("[package]\nname = \"{name}\"\n\n[dependencies]\ntea = {{ path = \"../../deep/er/tea\" }}\n")
    };
    write(
        &many,
        &[
            ("deep/er/tea/package.toml", "[package]\nname = \"tea\"\n"),
            ("deep/er/tea/src/lib.nzi", "struct Tea\n  grams: u32\n"),
            ("deep/er/tea/src/lib.nz", ""),
            ("packages/buy/package.toml", &needs_tea("buy")),
            ("packages/buy/src/lib.nzi", "use Tea.Tea\n\nval buy : u32 -> Tea\n"),
            ("packages/buy/src/lib.nz", "let buy grams = Tea { grams }\n"),
            ("packages/drink/package.toml", &needs_tea("drink")),
            ("packages/drink/src/lib.nzi", "use Tea.Tea\n\nval drink : &Tea -> String\n"),
            ("packages/drink/src/lib.nz", "let drink tea = \"#{tea.grams} g\"\n"),
            // A program isn't a package for others.
            ("examples/buy/package.toml", "[package]\nname = \"buy\"\n"),
            ("examples/buy/src/main.nz", "let main () = print 1.5\n"),
            ("one/twice/package.toml", "[package]\nname = \"twice\"\n"),
            ("one/twice/src/lib.nz", ""),
            ("two/twice/package.toml", "[package]\nname = \"twice\"\n"),
            ("two/twice/src/lib.nz", ""),
        ],
    );
    git(&many, &["init", "--quiet", "-b", "main"]);
    git(&many, &["add", "-A"]);
    git(&many, &["commit", "--quiet", "-m", "one"]);

    let app = here.join("app");
    let main = "use Buy.buy\nuse Drink.drink\n\nlet main () = print (drink (buy 5))\n";
    write(&app, &[("package.toml", "[package]\nname = \"app\"\n"), ("src/main.nz", main)]);
    let url = many.display().to_string();

    for name in ["buy", "drink"] {
        let (is_added, out) = nozomi(&app, &["add", name, "--git", &url]);
        assert!(is_added && out.contains(&format!("`{name} = {{ git = \"{url}\" }}`")), "{out}");
    }

    assert_eq!(nozomi(&app, &["run", "--locked", "--offline", "src/main.nz"]), ok("5 g\n"));
    assert_eq!(both(&app)[1].as_ref().unwrap().matches("[[nozomi]]").count(), 1);

    let before = both(&app);
    let fails = |args: &[&str], message: &str| {
        let (is_done, out) = nozomi(&app, &[&["add"], args, &["--git", &url]].concat());
        assert!(!is_done && out == message.replace("URL", &url), "{out}");
        assert_eq!(both(&app), before);
    };
    fails(
        &[],
        "error: `URL` has no `package.toml` at the top\n\
         \x20  = help: say which of its packages, as in `nozomi add buy --git …`: `buy`, `drink`, `tea`, `twice`\n",
    );
    fails(&["milk"], "error: `URL` has no package `milk`\n   = help: it has `buy`, `drink`, `tea`, `twice`\n");
    fails(
        &["twice"],
        "error: `URL` has several packages `twice`\n   = help: they are in `one/twice` and `two/twice`\n",
    );
}

/// The name of a package in a folder comes before the package at the top, which can have any.
#[test]
fn a_repository_can_have_a_package_at_the_top_and_in_a_folder() {
    let here = folder("top");
    let words = words(&here);
    write(
        &words,
        &[
            ("more/whisper/package.toml", "[package]\nname = \"whisper\"\n"),
            ("more/whisper/src/lib.nzi", "val whisper : String -> String\n"),
            ("more/whisper/src/lib.nz", "let whisper (text: String) = text.lower\n"),
        ],
    );
    git(&words, &["add", "-A"]);
    git(&words, &["commit", "--quiet", "-m", "two"]);
    let app = here.join("app");
    let lines = ["loud", "whisper"].map(|name| format!("{name} = {{ git = \"{}\" }}\n", words.display()));
    let main = "use Loud.shout\nuse Whisper.whisper\n\n\
                let main () = print \"#{shout \"a\"} #{whisper \"B\"}\"\n";
    write(&app, &[("package.toml", &format!("[dependencies]\n{}", lines.concat())), ("src/main.nz", main)]);
    assert_eq!(nozomi(&app, &["run"]), ok("A! b\n"));
}

/// A version of the Rust crate `greet`, in a folder that Cargo takes for crates.io.
fn greet(here: &Path, version: &str) {
    write(
        &here.join(format!("crates/greet-{version}")),
        &[
            (".cargo-checksum.json", "{\"files\":{}}"),
            ("Cargo.toml", &format!("[package]\nname = \"greet\"\nversion = \"{version}\"\nedition = \"2021\"\n")),
            ("src/lib.rs", "pub fn version() -> &'static str { env!(\"CARGO_PKG_VERSION\") }\n"),
        ],
    );
}

const MANIFEST: &str = "\
# Our program.
[package]
name = \"app\"   # not `application`

[build] # for this one computer
target-cpu = \"native\"
";

/// The package `words`, the crate `greet` 1.0.0, and a program without any.
fn app(name: &str) -> (PathBuf, PathBuf) {
    let here = folder(name);
    words(&here);
    greet(&here, "1.0.0");
    let source = format!(
        "[source.crates-io]\nreplace-with = \"here\"\n[source.here]\ndirectory = '{}'\n",
        here.join("crates").display()
    );
    let main = "let main () = print 1.5\n";
    write(&here, &[(".cargo/config.toml", &source), ("app/package.toml", MANIFEST), ("app/src/main.nz", main)]);
    (here.clone(), here.join("app"))
}

/// `package.toml` and `package.lock`.
fn both(app: &Path) -> [Option<String>; 2] {
    ["package.toml", "package.lock"].map(|name| fs::read_to_string(app.join(name)).ok())
}

const BOTH: &str = "use Words.shout\n\n#[test]\nlet shouts () = assert shout \"a\" != \"a\"\n\n\
                    let main () = print \"#{shout \"hi\"} #{Rust.greet.version}\"\n";

/// Adding, updating and building without a look at `package.lock`.
#[test]
fn commands_change_what_a_project_needs() {
    let (here, app) = app("commands");
    let url = here.join("words").display().to_string();
    let added = "added `greet = \"1.0.0\"` to `[rust]` in `package.toml` (`package.lock`: 1 new)\n";
    assert_eq!(nozomi(&app, &["add", "greet"]), ok(added));
    let line = format!("words = {{ git = \"{url}\" }}");
    let added = format!("added `{line}` to `[dependencies]` in `package.toml` (`package.lock`: 1 new)\n");
    assert_eq!(nozomi(&app.join("src"), &["add", "--git", &url]), ok(&added));
    let manifest = format!("{MANIFEST}\n[rust]\ngreet = \"1.0.0\"\n\n[dependencies]\n{line}\n");
    let [now, lock] = both(&app);
    assert_eq!(now, Some(manifest));

    write(&app, &[("src/main.nz", BOTH)]);
    let strict = ["--locked", "--offline"];
    let with = |args: &[&'static str]| [args, &strict].concat();
    assert_eq!(nozomi(&app, &with(&["run"])), ok("HI! 1.0.0\n"));
    assert_eq!(nozomi(&app, &with(&["check"])), ok(""));
    assert_eq!(nozomi(&app, &with(&["test"])), ok("1 test passed\n"));
    assert_eq!(nozomi(&app, &with(&["build"])), ok("built target/release/app\n"));
    assert_eq!(run("target/release/app", &app, &[]), ok("HI! 1.0.0\n"));

    // Newer ones are for `update` only.
    greet(&here, "1.1.0");
    write(&here, &[("words/src/lib.nz", &library("!!"))]);
    git(&here.join("words"), &["commit", "--quiet", "-am", "two"]);
    assert_eq!(nozomi(&app, &["run"]), ok("HI! 1.0.0\n"));
    assert_eq!(both(&app)[1], lock);
    assert_eq!(nozomi(&app, &["update", "greet"]), ok("`greet`: 1.0.0 is now 1.1.0\n"));
    assert_eq!(nozomi(&app, &with(&["run"])), ok("HI! 1.1.0\n"));
    let commit = |lock: &Option<String>| {
        lock.as_ref().unwrap().lines().find_map(|l| Some(l.strip_prefix("rev = \"")?[..7].to_string())).unwrap()
    };
    let (is_done, out) = nozomi(&app, &["update"]);
    assert!(is_done, "{out}");
    assert_eq!(out, format!("`words`: {} is now {}\n", commit(&lock), commit(&both(&app)[1])));
    assert_eq!(nozomi(&app, &with(&["run"])), ok("HI!! 1.1.0\n"));
    assert_eq!(nozomi(&app, &["update"]), ok("everything is up to date\n"));
    assert_eq!(nozomi(&app, &["update", "words"]), ok("`words` is up to date\n"));

    let removed = "removed `greet` from `[rust]` in `package.toml` (`package.lock`: 1 gone)\n";
    assert_eq!(nozomi(&app, &["remove", "greet"]), ok(removed));
    assert!(both(&app)[1].as_ref().unwrap().starts_with("[[nozomi]]"));
    let removed = "removed `words` from `[dependencies]` in `package.toml` (`package.lock`: 1 gone)\n";
    assert_eq!(nozomi(&app, &["remove", "words"]), ok(removed));
    assert_eq!(both(&app), [Some(MANIFEST.to_string()), None]);
}

#[test]
fn a_package_is_added_with_its_place() {
    let (here, app) = app("places");
    write(
        &here,
        &[
            ("shop/package.toml", "[package]\nname = \"my-shop\"\n\n[rust]\ngreet = \"1\"\n"),
            ("shop/src/lib.nz", ""),
            ("bare/package.toml", ""),
            ("bare/src/lib.nz", ""),
        ],
    );
    let url = here.join("words").display().to_string();
    // The path is from here, and what a package needs comes with it.
    let added =
        "added `my-shop = { path = \"../shop\" }` to `[dependencies]` in `package.toml` (`package.lock`: 1 new)\n";
    assert_eq!(nozomi(&app.join("src"), &["add", "--path", "../../shop"]), ok(added));
    let added = "added `plain = { path = \"../bare\" }` to `[dependencies]` in `package.toml`\n";
    assert_eq!(nozomi(&app, &["add", "plain", "--path=../bare"]), ok(added));
    let (is_added, out) = nozomi(&app, &["add", "loud", "--git", &url, "--tag", "v1"]);
    assert!(is_added && out.contains(&format!("`loud = {{ git = \"{url}\", tag = \"v1\" }}`")), "{out}");
    assert_eq!(nozomi(&app, &["add", "greet@=1.0.0"]).1, "added `greet = \"=1.0.0\"` to `[rust]` in `package.toml`\n");
    write(&app, &[("src/main.nz", "use Loud.shout\n\nlet main () = print (shout \"hi\")\n")]);
    assert_eq!(nozomi(&app, &["run", "--offline", "--locked", "src/main.nz"]), ok("HI!\n"));
    let folder = "error: `plain` is in the folder `../bare`: a program always uses it as it is there\n";
    assert_eq!(nozomi(&app, &["update", "plain"]), (false, folder.into()));
}

#[test]
fn a_rust_crate_is_added_by_its_folder() {
    let (here, app) = app("crate-folder");
    let manifest = "[package]\nname = \"core\"\nversion = \"0.1.0\"\nedition = \"2021\"\n";
    write(&here, &[("core/Cargo.toml", manifest), ("core/src/lib.rs", "")]);
    // Its name is in its `Cargo.toml`, and its line goes under `[rust]`.
    let added = "added `core = { path = \"../core\" }` to `[rust]` in `package.toml` (`package.lock`: 1 new)\n";
    assert_eq!(nozomi(&app, &["add", "--path", "../core"]), ok(added));
    let listed = "[rust]\ncore = { path = \"../core\" }\n";
    assert!(both(&app)[0].as_ref().is_some_and(|text| text.ends_with(listed)), "{:?}", both(&app));
}

#[test]
fn a_crate_is_added_with_its_features() {
    let (here, app) = app("features");
    let manifest = here.join("crates/greet-1.0.0/Cargo.toml");
    let features = fs::read_to_string(&manifest).unwrap() + "\n[features]\nloud = []\nwarm = []\n";
    fs::write(&manifest, features).unwrap();
    let line = "greet = { version = \"1.0.0\", features = [\"loud\", \"warm\"] }";
    let added = format!("added `{line}` to `[rust]` in `package.toml` (`package.lock`: 1 new)\n");
    assert_eq!(nozomi(&app, &["add", "greet", "--features", "loud,warm"]), ok(&added));
    assert!(both(&app)[0].as_ref().unwrap().ends_with(&format!("\n[rust]\n{line}\n")));
    let said = nozomi(&app, &["add", "--path", "../words", "--features", "loud"]);
    assert_eq!(said, (false, "error: `--features` is for a Rust crate\n".into()));
}

/// The Rust crate comes first, and a line says that Nozomi has one too.
#[test]
fn a_package_of_nozomi_is_named_beside_the_crate() {
    let (here, app) = app("own-http");
    let crate_of = |name: &str| here.join(format!("crates/{name}-1.0.0"));
    fs::rename(crate_of("greet"), crate_of("http")).unwrap();
    let manifest = crate_of("http").join("Cargo.toml");
    fs::write(&manifest, fs::read_to_string(&manifest).unwrap().replace("greet", "http")).unwrap();
    let way = "`nozomi add http --git https://github.com/nozomi-lang/nozomi`";
    let added = format!(
        "added `http = \"1.0.0\"` to `[rust]` in `package.toml` (`package.lock`: 1 new)\nNozomi has a package `http` of \
         its own: `nozomi remove http`, and then {way}\n"
    );
    assert_eq!(nozomi(&app, &["add", "http"]), ok(&added));

    let (is_added, said) = nozomi(&app, &["add", "requests"]);
    let help = format!("\n   = help: for requests on the web, Nozomi has the package `http`: {way}\n");
    assert!(!is_added && said.ends_with(&help), "{said}");
}

#[test]
fn a_missing_git_is_named() {
    let (here, app) = app("no-git");
    let mut command = Command::new(env!("CARGO_BIN_EXE_nozomi"));
    let out =
        command.current_dir(&app).env("PATH", &here).args(["add", "x", "--git", "https://example.org/x"]).output();
    let said = String::from_utf8(out.unwrap().stderr).unwrap();
    assert!(said.contains("`git` isn't installed"), "{said}");
}

/// Whatever goes wrong, `package.toml` and `package.lock` are as they were.
#[test]
fn a_change_that_fails_changes_nothing() {
    let (here, app) = app("fails");
    write(
        &here,
        &[("crate/Cargo.toml", "[package]\nname = \"krate\"\n"), ("empty/readme", ""), ("noname/package.toml", "")],
    );
    // Its own package is missing, so nothing can be locked.
    write(
        &here,
        &[
            ("half/package.toml", "[package]\nname = \"half\"\n\n[dependencies]\ngone = { path = \"../gone\" }\n"),
            ("half/src/lib.nz", ""),
        ],
    );
    write(
        &here,
        &[
            ("back/package.toml", "[package]\nname = \"back\"\n\n[dependencies]\napp = { path = \"../app\" }\n"),
            ("back/src/lib.nz", ""),
        ],
    );
    write(
        &here,
        &[("wants/package.toml", "[package]\nname = \"wants\"\n\n[rust]\nmissing = \"1\"\n"), ("wants/src/lib.nz", "")],
    );
    // A program has no library for others to use.
    let tool = [("package.toml", "[package]\nname = \"tool\"\n"), ("src/main.nz", "let main () = print 1.5\n")];
    write(&here.join("tool"), &tool);
    write(&here.join("toolgit"), &tool);
    git(&here.join("toolgit"), &["init", "--quiet", "-b", "main"]);
    git(&here.join("toolgit"), &["add", "-A"]);
    git(&here.join("toolgit"), &["commit", "--quiet", "-m", "one"]);
    let tool_url = here.join("toolgit").display().to_string();
    // A first package that isn't there makes no file.
    let (is_added, out) = nozomi(&app, &["add", "greet@7"]);
    assert!(!is_added && out.contains("error: Cargo can't"), "{out}");
    assert_eq!(both(&app), [Some(MANIFEST.to_string()), None]);
    let url = here.join("words").display().to_string();
    assert!(nozomi(&app, &["add", "greet"]).0 && nozomi(&app, &["add", "--git", &url]).0);
    let before = both(&app);
    let fails = |args: &[&str], message: &str| {
        let (is_done, out) = nozomi(&app, args);
        assert!(!is_done && out.contains(message), "{args:?}: {out}");
        assert_eq!(both(&app), before, "{args:?}");
        let files: Vec<_> = fs::read_dir(&app).unwrap().map(|f| f.unwrap().file_name()).collect();
        assert!(files.len() == 4, "{args:?}: {files:?}");
    };
    fails(
        &["add", "missing"],
        "error: Cargo can't add the crate `missing`:\nerror: the crate `missing` could not be found",
    );
    fails(&["add", "https://x.org/words"], "= help: a folder needs `--path` before it, and a Git repository `--git`");
    fails(&["add", "greet"], "error: `[rust]` in `package.toml` has `greet` already\n   = help: change its line there, or `nozomi remove greet` first");
    fails(&["add", "--git", &url, "--tag", "v1"], "error: `[dependencies]` in `package.toml` has `words` already");
    fails(&["add", "loud", "--git", &url, "--tag", "v9"], "cannot fetch the package `loud`");
    fails(&["add", "--git", &url, "--tag", "v1", "--branch", "main"], "a package can have only one of");
    fails(&["add", "--path", "../nowhere"], "error: there is no folder `../nowhere`");
    fails(&["add", "--path", "../empty"], "error: there is no `package.toml` in `../empty`");
    fails(&["add", "--path", "../noname"], "= help: say one before it, as in `nozomi add shop --path ../shop`");
    fails(
        &["add", "--path", "../tool"],
        "error: `../tool` has no `src/lib.nz`, so `tool` is a program, not a package for others",
    );
    fails(
        &["add", "--git", &tool_url],
        &format!("error: `{tool_url}` has no `src/lib.nz` for `tool`, so it is a program, not a package for others"),
    );
    fails(&["add", "No Name", "--path", "../noname"], "`No Name` can't be the name of a package");
    fails(&["add", "--path", "../half"], "where `gone` should be");
    fails(&["add", "--path", "../back"], "needs itself");
    fails(
        &["add", "--path", "../wants"],
        "error: Cargo can't lock the Rust crates:\nerror: no matching package named `missing` found",
    );
    fails(&["add", "a", "b"], "takes one name");
    fails(&["add"], "usage:");
    fails(&["remove", "word"], "error: `package.toml` lists no `word`\n   = help: it lists `greet`, `words`");
    fails(&["update", "word"], "error: `package.toml` lists no `word`");

    // Words that are gone can still be removed.
    fs::remove_dir_all(here.join("words")).unwrap();
    fails(&["update"], "cannot fetch the package `words`");
    let (is_removed, out) = nozomi(&app, &["remove", "words"]);
    assert!(is_removed, "{out}");
    let (is_added, out) = nozomi(&here, &["add", "greet"]);
    assert!(!is_added && out.contains("there is no `package.toml` here or above"), "{out}");
}

#[test]
fn locked_changes_nothing_and_offline_fetches_nothing() {
    let (here, app) = app("strict");
    let url = here.join("words").display().to_string();
    let test = "\n#[test]\nlet works () = assert true\n";
    let program = &format!("use Words.shout\n\nlet main () = print (shout \"hi\")\n{test}");
    let words = format!("[dependencies]\nwords = {{ git = \"{url}\" }}\n");
    write(&app, &[("src/main.nz", program), ("package.toml", &words)]);
    let missing = "there is no `package.lock`, and `--locked` doesn't make one";
    let other = "`package.lock` doesn't fit `package.toml`, and `--locked` doesn't change it";
    let help = "run the same without `--locked` once, and commit `package.lock`";
    let is_refused = |flag: &str, message: &str, help: &str| {
        for command in ["run", "check", "test", "build"] {
            let before = both(&app);
            let (is_done, out) = nozomi(&app, &[command, flag]);
            assert!(!is_done && out.contains(message) && out.contains(help), "{command} {flag}: {out}");
            assert_eq!(both(&app), before);
        }
    };
    is_refused("--locked", missing, help);
    let not_here = format!("the package `words` from `{url}` isn't on this computer, and `--offline` fetches nothing");
    is_refused("--offline", &not_here, "run the same without `--offline` once");
    assert_eq!(nozomi(&app, &["run"]), ok("HI!\n"));
    assert_eq!(nozomi(&app, &["run", "--offline", "--locked"]), ok("HI!\n"));

    // Another tag, and one package less.
    fs::write(app.join("package.toml"), words.replace(" }", ", tag = \"v1\" }")).unwrap();
    is_refused("--locked", other, help);

    // The same for Rust crates.
    fs::remove_file(app.join("package.lock")).unwrap();
    let program = &format!("let main () = print \"#{{Rust.greet.version}}\"\n{test}");
    write(&app, &[("src/main.nz", program), ("package.toml", "[rust]\ngreet = \"1\"\n")]);
    is_refused("--locked", missing, help);
    assert_eq!(nozomi(&app, &["run", "--offline"]), ok("1.0.0\n"));
    assert_eq!(nozomi(&app, &["run", "--locked"]), ok("1.0.0\n"));
    greet(&here, "2.0.0");
    fs::write(app.join("package.toml"), "[rust]\ngreet = \"2\"\n").unwrap();
    is_refused("--locked", other, help);
    // Cargo knows best what is missing, so its words are there too.
    fs::remove_file(app.join("package.lock")).unwrap();
    fs::write(app.join("package.toml"), format!("[rust]\ngreet = {{ git = \"file://{url}\" }}\n")).unwrap();
    let not_here = "a Rust crate isn't on this computer, and `--offline` fetches nothing:\nerror: ";
    is_refused("--offline", not_here, "run the same without `--offline` once");
    // What follows the file is for the program.
    write(&app, &[("src/main.nz", "let main (args: Vector<String>) = print args.len\n")]);
    let (is_run, out) = nozomi(&app, &["run", "src/main.nz", "--locked"]);
    assert!(!is_run && out.contains("there is no flag `--locked`"), "{out}");
}

/// Nobody can add a variant to an enum of another package.
#[test]
fn an_error_of_a_package_takes_no_other_error() {
    let app = folder("its-error");
    write(
        &app,
        &[
            ("package.toml", "[dependencies]\nshop = { path = \"shop\" }\n"),
            ("shop/package.toml", "[package]\nname = \"shop\"\n"),
            ("shop/src/lib.nz", "let open () = Ok 1\n"),
            ("shop/src/lib.nzi", "enum Error\n  | Closed\n\nval open : () -> Result<u32, Error>\n"),
            (
                "src/main.nz",
                "use Shop.{Error, open}\n\nlet count (text: &String) : Result<u32, Error> =\n  let n: u32 = try text.parse\n  \
                 Ok (n + try open)\n\nlet main () =\n  _ = count \"1\"\n",
            ),
        ],
    );
    let said = messages(&app, &["check"]);
    assert!(said[0].contains("`try` can't turn a") && said[1].contains("belongs to another package"), "{said:?}");
}

/// The names that it brings get no errors of their own.
#[test]
fn a_use_of_an_own_module_gets_its_crate() {
    let app = folder("use-without-crate");
    let main = "mod Order\n\nuse Order.Kind\n\nlet other () : Kind = Kind.Other\n\n\
                let main () = print \"#{other.name} #{(Kind.parse \"food\").is_some}\"\n";
    let order = "enum Kind\n  | Food\n  | Other\n\nimpl Kind\n  let parse (text: &String) = if text == \"food\" then Some \
                 Kind.Food else None\n\n  let name &self =\n    match self with\n      | Food -> \"food\"\n      | Other -> \
                 \"other\"\n";
    write(&app, &[("package.toml", ""), ("src/main.nz", main), ("src/order.nz", order)]);
    assert_eq!(
        messages(&app, &["check"]),
        ["error[unknown-name]: `Order` isn't a place `use` can start from", "= help: write `use Crate.Order.Kind`"]
    );
    let (is_right, out) = nozomi(&app, &["fix", "--allow-dirty"]);
    assert!(is_right, "{out}");
    let now = fs::read_to_string(app.join("src/main.nz")).unwrap();
    assert_eq!(now, main.replace("use Order", "use Crate.Order"));
    assert_eq!(nozomi(&app, &["run"]), ok("other true\n"));
}

/// What the interface of a package hides isn't offered to who uses the package.
#[test]
fn a_renamed_method_of_a_package_shows_what_there_is() {
    let app = folder("renamed");
    let money = "struct Money\n  cents: i64\n\nimpl Money\n  let new (cents: i64) = Money { cents }\n\n  \
                 let share_of &self (n: i64) = self.cents / n\n\n  let half &self = self.cents / 2\n";
    let listed = "struct Money\n\nimpl Money\n  val new : i64 -> Self\n  val percent_of : &self -> i64 -> i64\n";
    write(
        &app,
        &[
            ("package.toml", "[dependencies]\nmoney = { path = \"money\" }\n"),
            ("money/package.toml", "[package]\nname = \"money\"\n"),
            ("money/src/lib.nz", money),
            ("money/src/lib.nzi", listed),
            ("src/main.nz", "use Money\n\nlet main () = print ((Money.new 8).percent_of 2)\n"),
        ],
    );
    assert_eq!(
        messages(&app, &["check"]),
        [
            "error[interface-mismatch]: `lib.nzi` lists the method `percent_of` of `Money`, but `lib.nz` doesn't have it",
            "= help: take the line out, or write the name that it has there now",
        ]
    );
    let twice = listed.replace("struct Money\n", "struct Money\n  cents: i64\n");
    let derived = money.replace("struct Money\n", "struct Money deriving Clone, Eq\n");
    write(&app, &[("money/src/lib.nz", &derived), ("money/src/lib.nzi", &twice)]);
    assert!(messages(&app, &["check"]).contains(
        &"= help: a type the interface shows is written only there: remove it from `lib.nz`, and write its `deriving \
          Clone, Eq` in `lib.nzi`"
            .to_string()
    ));
    write(&app, &[("money/src/lib.nz", money), ("money/src/lib.nzi", &listed.replace("percent_of", "share_of"))]);
    assert_eq!(
        messages(&app, &["check"]),
        ["error[type-mismatch]: a `Money.Money` has no field or method `percent_of`", "= help: it has `share_of`"]
    );
}

#[test]
fn a_let_in_a_module_can_be_a_const() {
    let app = folder("let-in-module");
    let names = "let words = [\"a\", \"b\"]\n\nlet now = Fs.read \"x\"\n\nlet count () = words.len\n";
    let main = "mod Names\n\nlet main () = print Names.count\n";
    write(&app, &[("package.toml", ""), ("src/main.nz", main), ("src/names.nz", names)]);
    let message = "error[statement-in-module]: a module holds only declarations; statements run in the main file";
    let help = "= help: put it in a function, or make it a `const`";
    assert_eq!(messages(&app, &["check"]), [message, help, message, help]);

    let (_, out) = nozomi(&app, &["fix", "--allow-dirty"]);
    assert!(out.contains("\n1 error\n"), "{out}");
    let now = fs::read_to_string(app.join("src/names.nz")).unwrap();
    assert_eq!(now, names.replace("let words", "const words"));
}

#[test]
fn a_package_sees_no_method_of_the_program() {
    let app = folder("methods-of-the-program");
    write(
        &app,
        &[
            ("package.toml", "[dependencies]\ntool = { path = \"tool\" }\n"),
            ("tool/package.toml", "[package]\nname = \"tool\"\n\n[dependencies]\nbase = { path = \"../base\" }\n"),
            (
                "tool/src/lib.nzi",
                "trait Sums\n  val total : &self -> u32\n\nstruct Crate\n  n: u32\n\n\
                 val sum : &Vector<u32> -> u32\nval twice : &Crate -> u32\n",
            ),
            (
                "tool/src/lib.nz",
                "use Base.Halves\n\nimpl Sums for Vector<u32>\n  let total &self = self.sum\n\n\
                 impl Sums for Crate\n  let total &self = self.n\n\n\
                 let sum (xs: &Vector<u32>) : u32 = xs.total + xs.half\n\
                 let twice (c: &Crate) : u32 = c.total * 2\n",
            ),
            ("base/package.toml", "[package]\nname = \"base\"\n"),
            ("base/src/lib.nzi", "trait Halves\n  val half : &self -> u32\n"),
            ("base/src/lib.nz", "impl Halves for Vector<u32>\n  let half &self = self.sum / 2\n"),
        ],
    );
    let main = |calls: &str| {
        format!(
            "use Tool\n\ntrait Counts\n  val total : &self -> String\n  val half : &self -> String\n\n\
             impl Counts for Vector<u32>\n  let total &self = \"#{{self.len}} items\"\n  \
             let half &self = \"half\"\n\n\
             impl Counts for Tool.Crate\n  let total &self = \"#{{self.n}} in a crate\"\n  \
             let half &self = \"half\"\n\n\
             let main () =\n  let xs = [1, 2, 3u32]\n  let c = Tool.Crate {{ n: 4 }}\n{calls}"
        )
    };
    let calls = "  print \"#{Tool.sum xs} #{Tool.twice c}\"\n  print \"#{Counts.total xs}, #{Counts.total c}\"\n";
    write(&app, &[("src/main.nz", &main(calls))]);
    assert_eq!(nozomi(&app, &["run"]), ok("9 8\n3 items, 4 in a crate\n"));

    // In the program itself, nothing says which one it is.
    write(&app, &[("src/main.nz", &main("  print xs.total\n"))]);
    let said = messages(&app, &["check"]);
    assert_eq!(said[0], "error[type-mismatch]: two traits have a `total` for this: `Counts` and `Sums`");
}
