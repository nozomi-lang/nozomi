//! Every example in `docs/language.md`, which `nozomi guide` prints, is right: it has
//! no error or warning, is formatted, and prints the text that follows it. Those in
//! `docs/ownership.md` print theirs too, also when it is an error.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

/// What the example that reads its input gets.
const INPUT: &str = "tea 3\nlamp 5\ntea 4\n";

fn nozomi(args: &[&str]) -> (bool, String) {
    nozomi_reads(INPUT, args)
}

fn nozomi_reads(input: &str, args: &[&str]) -> (bool, String) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_nozomi"));
    command.args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = command.spawn().unwrap();
    // Most commands end without reading it.
    let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
    let out = child.wait_with_output().unwrap();
    (out.status.success(), String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr))
}

/// What follows each "```", and the lines up to the next one.
fn blocks(guide: &str) -> Vec<(&str, &str)> {
    let mut parts = guide.split("\n```");
    parts.next();
    parts.step_by(2).map(|part| part.split_once('\n').unwrap()).collect()
}

#[test]
fn every_example_works() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("guide");
    std::fs::create_dir_all(&folder).unwrap();
    let (is_good, guide) = nozomi(&["guide"]);
    assert!(is_good && guide.starts_with("# "));
    let blocks = blocks(&guide);
    let mut programs = 0;

    for (i, (kind, code)) in blocks.iter().enumerate() {
        let args = match kind.split_once(' ') {
            None if *kind == "nozomi" => vec![],
            // What this program gets.
            Some(("nozomi", args)) if args.starts_with("--") => args.split(' ').collect(),
            // A module that the next program uses.
            Some(("nozomi", name)) => {
                std::fs::write(folder.join(name), format!("{code}\n")).unwrap();
                continue;
            }
            _ => continue,
        };

        let file = folder.join(format!("{i}.nz"));
        std::fs::write(&file, format!("{code}\n")).unwrap();
        let path = file.to_str().unwrap();
        assert_eq!(nozomi(&["lint", path]), (true, String::new()), "{code}");
        assert_eq!(nozomi(&["check", "--canonical", path]), (true, String::new()), "{code}");
        let (after, expected) = blocks[i + 1];
        assert_eq!(after, "text", "the output follows: {code}");
        assert_eq!(nozomi(&[&["run", path], &args[..]].concat()).1.trim_end(), expected, "{code}");
        programs += 1;
    }

    assert!(programs >= 9);
}

#[test]
fn the_page_about_ownership_is_right() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("ownership");
    std::fs::create_dir_all(&folder).unwrap();
    let page = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/ownership.md")).unwrap();
    let blocks = blocks(&page);
    let mut last = String::new();
    let mut programs = 0;

    for (i, (kind, code)) in blocks.iter().enumerate() {
        let Some(name) = kind.strip_prefix("fsharp ") else {
            // A part of what `nozomi types` says about the program before it.
            assert!(*kind != "fsharp" || nozomi(&["types", &last]).1.contains(code), "{code}");
            continue;
        };

        last = folder.join(name).to_str().unwrap().to_string();
        std::fs::write(&last, format!("{code}\n")).unwrap();
        let shown = nozomi(&["run", &last]).1.replace(&last, name);
        // The page leaves out how to learn more.
        let shown = shown.split("  = run `nozomi explain").next().unwrap();
        assert_eq!(blocks[i + 1], ("text", shown.trim_end()), "{name}");
        programs += 1;
    }

    assert_eq!(programs, 10);
}

/// The program of the tour that asks for a name and a number.
#[test]
fn the_tour_asks_and_reads() {
    let tour = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/tour.md")).unwrap();
    let all = blocks(&tour);
    let i = all.iter().position(|(_, code)| code.contains("Io.read_line")).unwrap();
    let file = Path::new(env!("CARGO_TARGET_TMPDIR")).join("asks.nz");
    std::fs::write(&file, format!("{}\n", all[i].1)).unwrap();
    let path = file.to_str().unwrap();
    assert_eq!(nozomi(&["check", "--canonical", path]), (true, String::new()));
    assert_eq!(nozomi(&["lint", path]), (true, String::new()));

    let asked = "What is your name?\nHow old are you?\n";
    let (is_good, out) = nozomi_reads("Ana\n30\n", &["run", path]);
    assert_eq!((is_good, out), (true, format!("{asked}Hi Ana, next year you are 31\n")));
    let (is_good, out) = nozomi_reads("Ana\nabc\n", &["run", path]);
    assert_eq!((is_good, out), (false, format!("{asked}{}\n", all[i + 1].1)));
}

#[test]
fn the_page_about_c_is_right() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("c-libraries");
    std::fs::create_dir_all(&folder).unwrap();
    let page = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/c-libraries.md")).unwrap();
    let blocks = blocks(&page);
    let programs = blocks.windows(2).filter_map(|b| Some((b[0].0.strip_prefix("fsharp ")?, b[0].1, b[1])));

    for (name, code, output) in programs {
        let file = folder.join(name);
        std::fs::write(&file, format!("{code}\n")).unwrap();
        let file = file.to_str().unwrap();
        assert_eq!(nozomi(&["lint", file]), (true, String::new()), "{name}");
        assert_eq!(output, ("text", nozomi(&["run", file]).1.trim_end()), "{name}");
    }
}

#[test]
fn a_module_of_the_library() {
    assert!(nozomi(&["guide", "Json"]).1.contains("val parse : &String"));
    assert!(nozomi(&["guide", "map"]).1.contains("val contains_key : "));
    let (is_good, out) = nozomi(&["guide", "Vektor"]);
    assert!(!is_good && out.contains("Set, Json") && out.contains("Vector, String"), "{out}");
}
