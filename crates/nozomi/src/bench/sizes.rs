//! How big the finished programs are: those of `--flagship`, which are built anyway,
//! and one that only prints `hello`.

use super::groups;
use super::inputs;
use super::languages::{self, is_plain, Target};
use super::measure::{same_output, Program, Programs, Runs, Times};
use super::report::{Entry, Unit};
use std::path::Path;
use std::process::Command;

const HELLO: &str = "size/hello";
const CAVEATS: &str = "This is the file as it is built, with the command at the end of the page. `strip` then takes \
                       out the names of the functions. Go brings along what runs its tasks and cleans up its memory, \
                       and Nozomi what shows the lines of a crash. C++ uses the library of the system, which isn't \
                       counted here.";

/// Is this one of the programs whose size counts?
pub fn has_size(name: &str) -> bool {
    inputs::find(name).is_some()
}

/// The size of a program that was timed, next to the rivals that did the same.
pub fn of(name: &str, programs: &Programs, times: &Times, work: &Path) -> Entry {
    entry(name, race(programs, times.output_sha256.clone(), work))
}

/// None in a folder without this program.
pub fn hello(target: &Target, work: &Path, build: impl Fn(&Path, &Path) -> Result<(), String>) -> Option<Entry> {
    let source = Path::new("benches").join(HELLO).with_extension("nz");
    source.exists().then(|| {
        let race = || {
            let out = work.join(HELLO);
            std::fs::create_dir_all(work.join("size")).map_err(|e| e.to_string())?;
            build(&source, &out)?;
            let (rivals, missing_rivals) = languages::rivals(target, HELLO, &[], work)?;
            let new = Program::built(out, Vec::new());
            let programs =
                Programs { new, tuned: None, wrapping: None, before: None, rivals, missing_rivals, bytes: None };
            let all: Vec<_> = programs.rivals.iter().map(|r| (r.library.as_str(), &r.program)).collect();
            let (sha256, _) = same_output(&[&[("Nozomi", &programs.new)], &all[..]].concat())?;
            race(&programs, sha256, work)
        };
        entry("hello", race())
    })
}

fn entry(name: &str, times: Result<Times, String>) -> Entry {
    Entry {
        name: format!("{}{name}", groups::SIZE),
        group: "Size".into(),
        title: format!("How big the program `{name}` is"),
        caveats: Some(CAVEATS.into()),
        flagship: false,
        unit: Unit::Size,
        times,
        measured_again: Vec::new(),
        commands: None,
    }
}

fn race(programs: &Programs, output_sha256: String, work: &Path) -> Result<Times, String> {
    let new = sizes(&programs.new, work)?;
    let mut rivals = Vec::new();

    // A Python program is no file of its own.
    for rival in programs.rivals.iter().filter(|r| is_plain(&r.library) && r.program.size.is_some()) {
        rivals.push((rival.library.clone(), sizes(&rival.program, work)?));
    }

    let missing_rivals = programs.missing_rivals.iter().filter(|r| is_plain(r) && *r != "Python").cloned().collect();
    Ok(Times {
        new,
        itself: None,
        busy: None,
        tuned: None,
        wrapping: None,
        before: None,
        unchanged: false,
        rivals,
        missing_rivals,
        output_sha256,
        rounds: 1,
    })
}

fn sizes(program: &Program, work: &Path) -> Result<Runs, String> {
    let size = program.size.ok_or("a program without a size")?;
    let copy = work.join("stripped");
    std::fs::copy(&program.path, &copy).map_err(|e| format!("cannot copy a program: {e}"))?;
    let stripped = output("strip", &[], &copy).and_then(|_| Some(std::fs::metadata(&copy).ok()?.len()));
    // Without the name and the time, so that it is always the same.
    let packed = stripped.and_then(|_| Some(output("gzip", &["-9", "-n", "-c"], &copy)?.len() as u64));
    let _ = std::fs::remove_file(copy);
    Ok(Runs { seconds: vec![size as f64], stripped, packed, ..Runs::default() })
}

/// What a tool prints, if it is installed and does its job.
fn output(tool: &str, args: &[&str], file: &Path) -> Option<Vec<u8>> {
    let out = Command::new(tool).args(args).arg(file).output().ok()?;
    out.status.success().then_some(out.stdout)
}

/// One line for each program: the file as it is built, without symbols, and packed.
pub fn print(entries: &[Entry]) {
    if entries.is_empty() {
        return;
    }

    println!("\n{:<20} {:<14} {:>9}  {:>9}  {:>9}  {:>6}", "", "", "size", "stripped", "gzip", "ratio");

    for entry in entries {
        match &entry.times {
            Ok(times) => {
                let mut name = entry.name.as_str();
                let rivals = times.rivals.iter().map(|(rival, runs)| (rival.as_str(), runs));

                for (language, runs) in std::iter::once(("Nozomi", &times.new)).chain(rivals) {
                    let show = |size: Option<u64>| size.map_or("-".into(), |size| Unit::Size.show(size as f64));
                    println!(
                        "{name:<20} {language:<14} {:>9}  {:>9}  {:>9}  {:>5.2}x",
                        Unit::Size.show(runs.median()),
                        show(runs.stripped),
                        show(runs.packed),
                        times.new.median() / runs.median()
                    );
                    name = "";
                }
            }
            Err(message) => println!("{:<20} {message}", entry.name),
        }
    }
}
