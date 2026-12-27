//! `nozomi why [function] [file.nz]`: the overflow and index checks that a function keeps, and
//! why (`nozomi_compiler::why`).

use crate::{project, read, refused, report, write_out};
use nozomi_compiler::check::nearest;
use nozomi_compiler::program::{main_file, same_file};
use nozomi_compiler::why::{checks, Function, Why};
use std::path::Path;
use std::process::ExitCode;

pub fn command(args: &[String]) -> ExitCode {
    if let Some(flag) = args.iter().find(|a| a.starts_with('-')) {
        return refused(&format!("`nozomi why` has no `{flag}`"));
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

    let mut found = match checks(&path, &source) {
        Ok(found) => found,
        Err(e) => return report::build_failed(e),
    };

    // The file of a module is only about that one.
    if main_file(Path::new(&path)).is_some() {
        let Why { functions, sources, .. } = &mut found;
        functions.retain(|f| same_file(sources.locate(&f.at).0, &path));
    }

    let Some(name) = name else {
        write_out(&overview(&found, &path));
        return ExitCode::SUCCESS;
    };

    let is_asked = |f: &&Function| f.name == *name || f.name.rsplit('.').next() == Some(name);
    let asked: Vec<&Function> = found.functions.iter().filter(is_asked).collect();

    if asked.is_empty() {
        let near = nearest(name, found.functions.iter().map(|f| f.name.as_str()));
        let help = match near {
            Some(near) => format!("did you mean `{near}`?"),
            None => format!("`nozomi why {path}` shows which functions there are"),
        };
        return refused(&format!("there is no function `{name}` in `{path}`\n  = help: {help}"));
    }

    let all: Vec<String> = asked.into_iter().map(|f| shown(f, &found)).collect();
    write_out(&all.join("\n"));
    ExitCode::SUCCESS
}

/// The checks of one function, those in loops first.
fn shown(f: &Function, found: &Why) -> String {
    let (often, once): (Vec<_>, Vec<_>) = f.found.iter().partition(|c| c.in_loop);
    let count = |n: usize| if n == 1 { "1 check".to_string() } else { format!("{n} checks") };
    let mut text = match (often.len(), once.len()) {
        (0, 0) => format!("`{}` keeps no overflow or index checks\n", f.name),
        (0, all) => format!("`{}` keeps {}, and none in a loop\n", f.name, count(all)),
        (all, 0) => format!("`{}` keeps {} in loops\n", f.name, count(all)),
        (often, once) => format!("`{}` keeps {} in loops, and {once} outside of them\n", f.name, count(often)),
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

/// How many checks each function keeps, those with the most in loops first.
fn overview(found: &Why, path: &str) -> String {
    let count = |f: &Function| {
        let often = f.found.iter().filter(|c| c.in_loop).count();
        (often, f.found.len() - often)
    };
    let mut rows: Vec<(usize, usize, &Function)> =
        found.functions.iter().map(|f| (count(f).0, count(f).1, f)).filter(|r| r.0 + r.1 > 0).collect();
    rows.sort_by_key(|r| (std::cmp::Reverse(r.0), std::cmp::Reverse(r.1)));

    let Some((_, _, most)) = rows.first() else {
        return format!("no function in `{path}` keeps an overflow or index check\n");
    };

    let width = rows.iter().map(|r| r.2.name.chars().count()).max().unwrap_or(0);
    let mut text = "Overflow and index checks that stay:\n\n in loops  outside\n".to_string();

    for (often, once, f) in &rows {
        text.push_str(&format!("{often:>9}{once:>9}  {:<width$}  {}\n", f.name, found.sources.place(&f.at)));
    }

    text + &format!("\n`nozomi why {} {path}` shows the ones in `{}`, and why they stay\n", most.name, most.name)
}
