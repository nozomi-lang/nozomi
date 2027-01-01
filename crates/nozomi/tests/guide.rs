//! Every example in `docs/language.md`, which `nozomi guide` prints, is right: it has
//! no error or warning, is formatted, and prints the text that follows it. Those in
//! `docs/ownership.md` print theirs too, also when it is an error, and the commands in
//! `docs/commands.md` do.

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

        // The usage has the name of the file.
        let name = if args.contains(&"--help") { "greet.nz".to_string() } else { format!("{i}.nz") };
        let file = folder.join(name);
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

/// The other programs of the tour print what follows them. A block with the name of an example is a
/// part of it.
#[test]
fn the_programs_of_the_tour_work() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("tour");
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(folder.join("src/lib")).unwrap();
    let write = |name: &str, text: &str| {
        std::fs::write(folder.join(name), text).unwrap();
        folder.join(name).to_str().unwrap().to_string()
    };
    let example = |name: &str| std::fs::read_to_string(root.join("examples").join(name)).unwrap();
    let lines = |text: &str| text.lines().map(|l| l.trim_start().to_string()).collect::<Vec<_>>().join("\n");
    let tour = std::fs::read_to_string(root.join("docs/tour.md")).unwrap();
    let all = blocks(&tour);
    let mut programs = 0;

    write("ada.json", "{\"name\": \"Ada\"}");
    write("package.toml", "[package]\nname = \"tea\"\n");

    for (i, (kind, code)) in all.iter().enumerate() {
        let code = format!("{code}\n");

        match kind.split_once(' ') {
            _ if code.contains("Io.read_line") => {}
            None if *kind == "fsharp" => {
                let path = write("greet.nz", &code);
                assert_eq!(nozomi(&["check", "--canonical", &path]), (true, String::new()), "{code}");
                assert_eq!(nozomi(&["lint", &path]), (true, String::new()), "{code}");
                let json = folder.join("ada.json");
                let args = ["run", &path, json.to_str().unwrap(), "--times", "2"];
                let args = if code.contains("~(times") { &args[..] } else { &args[..2] };
                assert_eq!(all[i + 1], ("text", nozomi(args).1.trim_end()), "{code}");
                programs += 1;
            }
            // In a project, and with its modules in a folder.
            Some((_, name)) if name.starts_with("src/") => {
                write(name, &code);

                if code.starts_with("mod Lib") {
                    std::fs::rename(folder.join("src/copy.nz"), folder.join("src/lib/copy.nz")).unwrap();
                    write("src/lib.nz", "mod Copy\n");
                }

                if name == "src/main.nz" {
                    let path = folder.join(name);
                    assert_eq!(nozomi(&["run", path.to_str().unwrap()]), (true, "tea tea\n".into()), "{code}");
                    programs += 1;
                }
            }
            Some((_, name)) if name != "shop.nz" => {
                let of = lines(&example(if name == "ids.nz" { "ids/ids.nz" } else { name }));
                assert!(code.split("\n\n").all(|part| of.contains(lines(part).trim_end())), "{name}: {code}");
                programs += 1;
            }
            _ => {}
        }
    }

    assert_eq!(programs, 10);

    // What the compiler says about each mistake, without how to learn more.
    let moved = example("errors.nz").replace("port name.clone", "port name");
    let race = "let main () =\n  let mut found = 0u32\n  par for n in 0..9u32\n    found += n\n  print found\n";
    let status = "enum Status\n  | Pending\n  | Shipped\n  | Cancelled\n\nlet describe status =\n  \
                  match status with\n    | .Pending -> \"waiting\"\n    | .Shipped -> \"sent\"\n\n\
                  let main () = print (describe .Cancelled)\n";

    for (name, code) in [("errors.nz", &moved[..]), ("race.nz", race), ("status.nz", status)] {
        let path = write(name, code);
        let said = nozomi(&["check", &path]).1.replace(&path, name);
        let said = said.split("  = run `nozomi").next().unwrap().trim_end().trim_end_matches("|").trim_end();
        assert!(all.iter().any(|b| b.0 == "text" && b.1.trim_end() == said), "{said}");
    }

    let test = all.iter().position(|b| b.0.ends_with("shop.nz")).unwrap();
    let shop = "enum Status\n  | Pending\n  | Cancelled\n\nstruct Order\n  id: u32\n  status: Status\n\n\
                let order id status = Order { id, status }\n\n\
                let count_open (orders: &[Order]) = orders.filter (_.id < 2) |> .len\n\n";
    let path = write("shop.nz", &format!("{shop}{}\n\nlet main () = ()\n", all[test].1));
    let said = nozomi(&["test", &path]).1.replace(&path, "shop.nz");
    assert!(said.contains(all[test + 1].1), "{said}");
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

    // The library for C: its two files, what the header has of it, and a program that exits with 0.
    let part = |of: &str| blocks.iter().find_map(|b| b.1.strip_prefix(of)).unwrap().trim_start();
    let write = |name: &str, text: &str| std::fs::write(folder.join(name), format!("{text}\n")).unwrap();
    write("pricing.nzi", part("// pricing.nzi\n"));
    write("pricing.nz", part("// pricing.nz\n"));
    write("main.c", &format!("#include{}", part("#include")));
    let (file, library) = (folder.join("pricing.nz"), folder.join("pricing"));
    let (file, library) = (file.to_str().unwrap(), library.to_str().unwrap());
    assert_eq!(nozomi(&["check", "--canonical", file]), (true, String::new()));
    assert_eq!(nozomi(&["build", "--c", file, "-o", library]), (true, String::new()));
    let header = std::fs::read_to_string(folder.join("pricing/pricing.h")).unwrap();
    assert!(header.contains(blocks.iter().find(|b| b.0 == "c").unwrap().1), "{header}");

    #[cfg(unix)]
    for command in [&["cc", "main.c", "pricing/libpricing.a", "-lm", "-o", "main"][..], &["./main"]] {
        assert!(Command::new(command[0]).args(&command[1..]).current_dir(&folder).status().unwrap().success());
    }
}

/// Is this what the page shows? A line with only a `…` stands for more lines.
fn is_shown(said: &str, page: &str) -> bool {
    let mut rest = said;
    let found = page.split("…").all(|part| match rest.find(part.trim_matches('\n')) {
        Some(at) => {
            rest = &rest[at + part.trim_matches('\n').len()..];
            true
        }
        None => false,
    });
    found && (page.contains('…') || said.trim_end() == page)
}

#[cfg(unix)]
#[test]
fn the_commands_print_what_their_page_shows() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("commands");
    std::fs::create_dir_all(&folder).unwrap();
    let page = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/commands.md")).unwrap();
    let blocks = blocks(&page);
    let bin = Path::new(env!("CARGO_BIN_EXE_nozomi")).parent().unwrap().to_str().unwrap();
    let path = format!("{bin}:{}", std::env::var("PATH").unwrap());
    let mut commands = 0;

    for pair in blocks.windows(2) {
        let ((kind, code), (after, shown)) = (pair[0], pair[1]);

        if let Some(name) = kind.strip_prefix("fsharp ") {
            let file = folder.join(name);
            std::fs::write(&file, format!("{code}\n")).unwrap();
            assert_eq!(nozomi(&["lint", file.to_str().unwrap()]), (true, String::new()), "{name}");
        } else if let Some(typed) = code.strip_prefix("$ nozomi repl\n") {
            let lines = |is_typed: bool| typed.lines().filter(move |l| l.starts_with("> ") == is_typed);
            let input: String = lines(true).map(|l| format!("{}\n", &l[2..])).collect();
            let said = nozomi_reads(&input, &["repl"]).1;
            assert!(is_shown(&said, &lines(false).collect::<Vec<_>>().join("\n")), "{said}");
            commands += 1;
        // The instructions are others on each processor.
        } else if (kind, after) == ("sh", "text") && !code.starts_with("nozomi asm") {
            let out = Command::new("sh").args(["-c", code]).current_dir(&folder).env("PATH", &path).output().unwrap();
            let said = String::from_utf8(out.stdout).unwrap();
            assert!(out.status.success() && is_shown(&said, shown), "{code}\n{said}");
            commands += 1;
        }
    }

    assert_eq!(commands, 5);
}

#[test]
fn a_module_of_the_library() {
    assert!(nozomi(&["guide", "Json"]).1.contains("val parse : &String"));
    assert!(nozomi(&["guide", "map"]).1.contains("val contains_key : "));
    let (is_good, out) = nozomi(&["guide", "Vektor"]);
    assert!(!is_good && out.contains("Set, Json") && out.contains("Vector, String"), "{out}");
}
