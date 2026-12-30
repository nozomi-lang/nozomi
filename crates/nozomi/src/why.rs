//! `nozomi why [function] [file.nz]`: the overflow and index checks that a function keeps, and
//! why. `nozomi why alloc` shows what it gets memory for, and `nozomi why reuse` which new values
//! can't have the box of an old one (`nozomi_compiler::why`).

use crate::{project, read, refused, report, write_out};
use nozomi_compiler::check::nearest;
use nozomi_compiler::program::{main_file, same_file};
use nozomi_compiler::why::{allocations, checks, missed_boxes, Function, Why};
use std::path::Path;
use std::process::ExitCode;

#[derive(Clone, Copy, PartialEq)]
enum About {
    Checks,
    Memory,
    Boxes,
}

pub fn command(args: &[String]) -> ExitCode {
    let (about, args) = match args {
        [first, rest @ ..] if first == "alloc" => (About::Memory, rest),
        [first, rest @ ..] if first == "reuse" => (About::Boxes, rest),
        _ => (About::Checks, args),
    };
    let command = match about {
        About::Checks => "nozomi why",
        About::Memory => "nozomi why alloc",
        About::Boxes => "nozomi why reuse",
    };

    if let Some(flag) = args.iter().find(|a| a.starts_with('-')) {
        return refused(&format!("`{command}` has no `{flag}`"));
    }

    let (name, path) = match args {
        [] => (None, None),
        [file] if file.ends_with(".nz") => (None, Some(file.clone())),
        [name] => (Some(name), None),
        [name, file] => (Some(name), Some(file.clone())),
        _ => {
            return refused(
                "this is too much: `nozomi why` needs a function and a file, as in `nozomi why main shop.nz`",
            )
        }
    };

    let path = match path.map_or_else(|| project::main_file("why"), Ok) {
        Ok(path) => path,
        Err(failure) => return failure,
    };

    let source = match read(&path) {
        Ok(source) => source,
        Err(failure) => return failure,
    };

    let found = match about {
        About::Checks => checks(&path, &source),
        About::Memory => allocations(&path, &source),
        About::Boxes => missed_boxes(&path, &source),
    };

    let mut found = match found {
        Ok(found) => found,
        Err(e) => return report::build_failed(e),
    };

    // The file of a module is only about that one.
    if main_file(Path::new(&path)).is_some() {
        let Why { functions, sources, .. } = &mut found;
        functions.retain(|f| same_file(sources.locate(&f.at).0, &path));
    }

    let Some(name) = name else {
        write_out(&overview(&found, &path, about, command));
        return ExitCode::SUCCESS;
    };

    let asked: Vec<&Function> = found.functions.iter().filter(|f| is_named(&f.name, name)).collect();

    if asked.is_empty() {
        let help = format!("`{command} {path}` shows the ones with something to show");
        return unknown(name, &path, found.functions.iter().map(|f| f.name.as_str()), &help);
    }

    let all: Vec<String> = asked.into_iter().map(|f| shown(f, &found, about)).collect();
    write_out(&all.join("\n"));
    ExitCode::SUCCESS
}

/// `Order.total` can also be asked for as `total`.
pub fn is_named(function: &str, asked: &str) -> bool {
    function == asked || function.rsplit('.').next() == Some(asked)
}

pub fn unknown<'a>(name: &str, path: &str, all: impl Iterator<Item = &'a str>, help: &str) -> ExitCode {
    let help = nearest(name, all).map_or(help.to_string(), |near| format!("did you mean `{near}`?"));
    refused(&format!("there is no function `{name}` in `{path}`\n  = help: {help}"))
}

/// What was found in one function, first what is in loops.
fn shown(f: &Function, found: &Why, about: About) -> String {
    let (often, once): (Vec<_>, Vec<_>) = f.found.iter().partition(|c| c.in_loop);
    let count = |n: usize| match about {
        About::Checks if n == 1 => "keeps 1 check".to_string(),
        About::Checks => format!("keeps {n} checks"),
        About::Memory if n == 1 => "can get memory in 1 place".to_string(),
        About::Memory => format!("can get memory in {n} places"),
        About::Boxes if n == 1 => "needs a new box in 1 place".to_string(),
        About::Boxes => format!("needs a new box in {n} places"),
    };
    let nothing = match about {
        About::Checks => "keeps no overflow or index checks".to_string(),
        About::Memory => "gets no memory".to_string(),
        About::Boxes if f.reused == 0 => "opens no box that a new value could use".to_string(),
        About::Boxes => format!("puts {}, and wastes none", refilled(f.reused)),
    };
    let mut text = match (often.len(), once.len()) {
        (0, 0) => format!("`{}` {nothing}\n", f.name),
        (0, all) => format!("`{}` {}, and none in a loop\n", f.name, count(all)),
        (all, 0) => format!("`{}` {} in loops\n", f.name, count(all)),
        (often, once) => format!("`{}` {} in loops, and {once} outside of them\n", f.name, count(often)),
    };

    for (list, title) in [(&often, ""), (&once, "Outside of loops:\n")] {
        if !list.is_empty() {
            text.push_str(&format!("\n{}", if often.is_empty() { "" } else { title }));
        }

        for c in list {
            text.push_str(&format!("{}: {}\n    {}\n", found.sources.place(&c.at), c.what, c.why));
        }
    }

    text
}

fn refilled(count: usize) -> String {
    match count {
        1 => "1 new value into the box of an old one".to_string(),
        n => format!("{n} new values into the boxes of old ones"),
    }
}

/// How much was found in each function, those with the most in loops first.
fn overview(found: &Why, path: &str, about: About, command: &str) -> String {
    let count = |f: &Function| {
        let often = f.found.iter().filter(|c| c.in_loop).count();
        (often, f.found.len() - often)
    };
    let mut rows: Vec<(usize, usize, &Function)> =
        found.functions.iter().map(|f| (count(f).0, count(f).1, f)).filter(|r| r.0 + r.1 > 0).collect();
    rows.sort_by_key(|r| (std::cmp::Reverse(r.0), std::cmp::Reverse(r.1)));

    let Some((_, _, most)) = rows.first() else {
        return match about {
            About::Checks => format!("no function in `{path}` keeps an overflow or index check\n"),
            About::Memory => format!("no function in `{path}` gets memory\n"),
            About::Boxes => match found.functions.iter().map(|f| f.reused).sum() {
                0 => format!("no function in `{path}` opens a box that a new value could use\n"),
                n => format!("the functions in `{path}` put {}, and waste none\n", refilled(n)),
            },
        };
    };

    let (title, end) = match about {
        About::Checks => ("Overflow and index checks that stay", "and why they stay"),
        About::Memory => ("Places that can get memory", "and what they need it for"),
        About::Boxes => ("New values that don't get the box of an old one", "and why they don't"),
    };
    let width = rows.iter().map(|r| r.2.name.chars().count()).max().unwrap_or(0);
    let mut text = format!("{title}:\n\n in loops  outside\n");

    for (often, once, f) in &rows {
        text.push_str(&format!("{often:>9}{once:>9}  {:<width$}  {}\n", f.name, found.sources.place(&f.at)));
    }

    text + &format!("\n`{command} {} {path}` shows the ones in `{}`, {end}\n", most.name, most.name)
}
