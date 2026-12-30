//! `nozomi why`: which checks stay in a function, and why. And `nozomi why alloc`: what it gets
//! memory for, and `nozomi why reuse`: which new values need a new box.

use nozomi_compiler::disk::for_test;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The output, or the error, of a run in this folder.
fn nozomi(folder: &Path, args: &[&str]) -> Result<String, String> {
    let out = Command::new(env!("CARGO_BIN_EXE_nozomi")).args(args).current_dir(folder).output().unwrap();
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();

    match out.status.success() {
        true => Ok(text(&out.stdout)),
        false => Err(text(&out.stderr)),
    }
}

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// A project with a module, whose main file is `src/main.nz`.
fn project() -> PathBuf {
    let folder = for_test("why");
    std::fs::create_dir_all(folder.join("src")).unwrap();
    std::fs::write(folder.join("package.toml"), "[package]\nname = \"shop\"\n").unwrap();
    let main =
        "mod Hash\n\nlet twice (n: u32) = n * 2\n\nlet main (n: u32) = print \"#{Hash.checksum [1, 2]} #{twice n}\"\n";
    std::fs::write(folder.join("src/main.nz"), main).unwrap();
    let hash = "let checksum (xs: &Vector<u32>) : u32 =\n  let mut sum: u32 = 7\n\n  for x in xs\n    sum = sum * 31 + x\n\n  sum\n";
    std::fs::write(folder.join("src/hash.nz"), hash).unwrap();
    folder
}

#[test]
fn it_shows_the_checks_of_a_benchmark() {
    let found = nozomi(&repository(), &["why", "main", "benches/fannkuch.nz"]).unwrap();
    assert!(found.starts_with("`main` keeps "), "{found}");
    let left = "benches/fannkuch.nz:19:7: overflow in `left -= 1`\n    nothing shows that `left` is at least 1: a test for `left >= 1` before it removes the check\n";
    assert!(found.contains(left), "{found}");
    // `low < high`, so there is always a number after `low`.
    assert!(!found.contains("`low += 1`"), "{found}");
}

#[test]
fn it_looks_at_a_project_and_its_modules() {
    let folder = project();
    let all = nozomi(&folder, &["why"]).unwrap();
    let names: Vec<&str> = all.lines().filter_map(|l| l.split_whitespace().nth(2)).collect();
    assert!(names.contains(&"checksum") && names.contains(&"twice") && !names.contains(&"main"), "{all}");

    for args in [&["why", "checksum"][..], &["why", "checksum", "src/hash.nz"]] {
        let found = nozomi(&folder, args).unwrap();
        assert!(found.starts_with("`checksum` keeps 2 checks in loops\n"), "{found}");
        assert!(found.contains("src/hash.nz:5:11: overflow in `sum * 31`\n"), "{found}");
    }

    let twice = nozomi(&folder, &["why", "twice"]).unwrap();
    assert!(twice.starts_with("`twice` keeps 1 check, and none in a loop\n"), "{twice}");
    let main = nozomi(&folder, &["why", "main"]).unwrap();
    assert_eq!(main, "`main` keeps no overflow or index checks\n");
}

#[test]
fn it_says_what_is_wrong_with_the_command() {
    let folder = project();
    let error = nozomi(&folder, &["why", "chekcsum"]).unwrap_err();
    assert_eq!(error, "error: there is no function `chekcsum` in `src/main.nz`\n  = help: did you mean `checksum`?\n");
    let error = nozomi(&folder, &["why", "twice", "src/hash.nz"]).unwrap_err();
    assert!(error.contains("there is no function `twice` in `src/hash.nz`"), "{error}");
    assert!(nozomi(&folder, &["why", "--all"]).unwrap_err().contains("no `--all`"));
}

#[test]
fn it_shows_what_gets_memory() {
    let folder = for_test("why-alloc-command");
    let text = "let name (n: u32) = \"number #{n}\"\n\nlet main (n: u32) =\n  let mut names: Vector<String> = []\n\n  for i in 0..n\n    names.push (name i)\n\n  print names.len\n";
    std::fs::write(folder.join("names.nz"), text).unwrap();
    let expected = "\
`main` can get memory in 2 places in loops, and 1 outside of them

names.nz:7:5: `names.push (name i)`
    it gets more memory when there is no room left
names.nz:7:16: `name i`
    it calls `name`: `nozomi why alloc name` shows what that gets memory for

Outside of loops:
names.nz:9:3: `print names.len`
    it puts the line together before it prints it
";
    assert_eq!(nozomi(&folder, &["why", "alloc", "main", "names.nz"]).unwrap(), expected);
    let all = nozomi(&folder, &["why", "alloc", "names.nz"]).unwrap();
    assert!(all.starts_with("Places that can get memory:\n"), "{all}");
    assert!(all.contains("        2        1  main  names.nz:3:"), "{all}");
    assert!(all.contains("`nozomi why alloc main names.nz` shows"), "{all}");
}

/// Nozomi can't see into Rust code, but the copies of its texts are Nozomi's own.
#[test]
fn it_shows_the_texts_of_rust_that_are_copied() {
    let folder = for_test("why-alloc-rust-texts");
    let write = |file: &str, text: &str| {
        let file = folder.join(file);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    };
    write("texts/Cargo.toml", "[package]\nname = \"texts\"\nversion = \"0.1.0\"\nedition = \"2024\"\n");
    write(
        "texts/src/lib.rs",
        "use std::{borrow::Cow, path::{Path, PathBuf}};

pub struct Texts(PathBuf);
impl Texts {
    pub fn new() -> Texts { Texts(\"a/b\".into()) }
    pub fn path(&self) -> &Path { &self.0 }
    pub fn tidy(&self) -> Option<Cow<'_, str>> { self.0.to_str().map(Cow::Borrowed) }
    pub fn parts(&self) -> impl Iterator<Item = &Path> { self.0.ancestors() }
    pub fn into_path(self) -> PathBuf { self.0 }
}
",
    );
    write("package.toml", "[package]\nname = \"why\"\n\n[rust]\ntexts = { path = \"texts\" }\n");
    write(
        "main.nz",
        "use Rust.texts.Texts

let main () =
  let texts = Texts.new
  let path = texts.path
  let tidy = texts.tidy
  for part in texts.parts
    print part
  print \"#{path} #{tidy:?} #{texts.into_path}\"
",
    );
    let found = nozomi(&folder, &["why", "alloc", "main", "main.nz"]).unwrap();
    let unseen = "this is Rust code, and Nozomi doesn't see whether it gets memory";
    let copied =
        |text: &str| format!("the text of a {text}, and Nozomi doesn't see whether the Rust code gets memory too");

    for (at, why) in [
        ("4:15: `Texts.new`", unseen.into()),
        ("5:14: `texts.path`", copied("`&Path` is copied into a `String`")),
        ("6:14: `texts.tidy`", copied("`Cow<str>` is copied into a `String` if it is only borrowed")),
        ("9:30: `texts.into_path`", unseen.into()),
    ] {
        assert!(found.contains(&format!("main.nz:{at}\n    {why}\n")), "{at} in {found}");
    }

    let round = "main.nz:7:15: `texts.parts`\n    in each round, the text of a `&Path` is copied into a `String`\n";
    assert!(found.contains(round), "{found}");
}

#[test]
fn it_shows_the_boxes_that_are_not_used_again() {
    let folder = for_test("why-reuse-command");
    let text = include_str!("fixtures/boxes.nz");
    std::fs::write(folder.join("boxes.nz"), text).unwrap();
    let why = |name: &str| {
        let found = nozomi(&folder, &["why", "reuse", name, "boxes.nz"]).unwrap();
        // Without the title and the empty line.
        found.lines().skip(2).map(str::trim).collect::<Vec<_>>().join("\n")
    };
    let lent = "`e` is only borrowed here: code that has the value itself could use its box again";
    assert_eq!(
        why("borrows"),
        format!("boxes.nz:24:19: `.Add (borrows a) (borrows b)`\n{lent}\nboxes.nz:25:17: `.Neg (borrows a)`\n{lent}")
    );
    assert_eq!(
        why("owns"),
        "boxes.nz:29:17: `.Neg (borrows a)`\n`e` is only borrowed here: if nothing needs it later, `move e` lets its box be used again"
    );
    assert_eq!(
        why("twice"),
        "boxes.nz:34:24: `.Add a (.Num 1)`\nthe old value has only one box, and `.Add (.Add a (.Num 1)) b` gets it
boxes.nz:35:17: `.Neg (.Num 1)`\nthe pattern takes nothing out of the old value, so that one stays as it is"
    );
    assert!(why("leaves").contains("the pattern leaves out fields, and this program can see when they are dropped"));
    assert!(why("longer").contains("a `Words` has a borrow in it"));
    assert!(why("loops").contains("the box is opened outside of this loop"));

    let wastes_none = |name: &str, reused: &str| {
        let found = nozomi(&folder, &["why", "reuse", name, "boxes.nz"]).unwrap();
        assert_eq!(found, format!("`{name}` puts {reused}, and wastes none\n"));
    };
    wastes_none("good", "3 new values into the boxes of old ones");
    let main = nozomi(&folder, &["why", "reuse", "main", "boxes.nz"]).unwrap();
    assert_eq!(main, "`main` opens no box that a new value could use\n");
    let all = nozomi(&folder, &["why", "reuse", "boxes.nz"]).unwrap();
    assert!(all.starts_with("New values that don't get the box of an old one:\n"), "{all}");
    assert!(all.contains("`nozomi why reuse loops boxes.nz` shows"), "{all}");

    // What it says to do helps.
    let text = text.replace("  match e with\n    | .Neg a", "  match move e with\n    | .Neg a");
    std::fs::write(
        folder.join("boxes.nz"),
        text.replace("let Node { key, loud, .. }", "let Node { key, loud, next: _ }"),
    )
    .unwrap();
    wastes_none("owns", "1 new value into the box of an old one");
    wastes_none("leaves", "1 new value into the box of an old one");

    let good = "enum Expr
  | Num i64
  | Neg Expr

let twice (e: Expr) : Expr =
  match move e with
    | .Neg a -> .Neg (twice a)
    | e -> e

let main () = ()
";
    for (text, expected) in [
        (good.to_string(), "the functions in `boxes.nz` put 1 new value into the box of an old one, and waste none"),
        ("let main () = ()\n".into(), "no function in `boxes.nz` opens a box that a new value could use"),
    ] {
        std::fs::write(folder.join("boxes.nz"), text).unwrap();
        assert_eq!(nozomi(&folder, &["why", "reuse", "boxes.nz"]).unwrap(), format!("{expected}\n"));
    }
}
