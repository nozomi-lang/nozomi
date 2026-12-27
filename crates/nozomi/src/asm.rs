//! `nozomi asm <function> [file.nz]`: the instructions of a function, in the program that
//! `nozomi build` makes (`nozomi_compiler::asm`).

use crate::why::{is_named, unknown};
use crate::{project, read, refused, report, write_out, Work};
use nozomi_compiler::asm::{assembly, Assembly, Code, Instruction};
use nozomi_compiler::ast::Span;
use nozomi_compiler::program::{main_file, same_file};
use nozomi_compiler::report::line_and_column;
use std::path::Path;
use std::process::ExitCode;

pub fn command(args: &[String]) -> ExitCode {
    if let Some(flag) = args.iter().find(|a| a.starts_with('-')) {
        return refused(&format!("`nozomi asm` has no `{flag}`"));
    }

    let (name, path) = match args {
        [name] if !name.ends_with(".nz") => (name, None),
        [name, file] => (name, Some(file.clone())),
        _ => return refused("`nozomi asm` needs a function and a file, as in `nozomi asm main shop.nz`"),
    };

    let path = match path.map_or_else(|| project::main_file("asm"), Ok) {
        Ok(path) => path,
        Err(failure) => return failure,
    };

    let source = match read(&path) {
        Ok(source) => source,
        Err(failure) => return failure,
    };

    let work = Work::new("asm");
    let made = match assembly(&path, &source, &work.folder) {
        Ok(made) => made,
        Err(e) => return report::build_failed(e),
    };

    // The file of a module is only about that one.
    let is_module = main_file(Path::new(&path)).is_some();
    let is_here = |at: &Span| !is_module || same_file(made.sources.locate(at).0, &path);
    let here: Vec<_> = made.functions.iter().filter(|f| is_here(&f.1)).collect();
    let asked: Vec<_> = here.iter().filter(|f| is_named(&f.0, name)).collect();

    if asked.is_empty() {
        let help = "a function that the program never calls isn't in it";
        return unknown(name, &path, here.iter().map(|f| f.0.as_str()), help);
    }

    let all: Vec<String> = asked.into_iter().map(|(name, at)| shown(name, at, &made)).collect();
    write_out(&all.join("\n"));
    ExitCode::SUCCESS
}

/// The instructions of one function, or what became of it when it has none of its own.
fn shown(name: &str, at: &Span, made: &Assembly) -> String {
    let is_from = |i: &Instruction| i.from.iter().any(|s| at.contains(&s.start));
    let (own, others): (Vec<&Code>, Vec<&Code>) = made.code.iter().partition(|c| c.of.as_ref() == Some(at));
    let inlined: Vec<&Code> = others.into_iter().filter(|c| c.instructions.iter().any(is_from)).collect();
    let mut hosts: Vec<String> = inlined.iter().map(|c| format!("`{}`", c.name)).collect();
    hosts.dedup();
    let hosts = hosts.join(", ");

    if own.is_empty() && inlined.is_empty() {
        return format!("nothing is left of `{name}`: `rustc` found a way without its instructions\n");
    }

    let mut parts = Vec::new();

    if own.is_empty() {
        parts.push(format!("`{name}` has no instructions of its own: `rustc` put them into {hosts}\n"));
        parts.extend(inlined.iter().map(|code| listed(code, made, is_from)));
    } else {
        if !inlined.is_empty() {
            parts.push(format!("there are also instructions for `{name}` in {hosts}\n"));
        }

        parts.extend(own.iter().map(|code| listed(code, made, |_| true)));
    }

    parts.join("\n")
}

/// The instructions, below the lines of the source that they are for.
fn listed(code: &Code, made: &Assembly, is_wanted: impl Fn(&Instruction) -> bool) -> String {
    let all = code.instructions.len();
    let wanted = code.instructions.iter().filter(|i| is_wanted(i)).count();
    let count = if wanted == all { all.to_string() } else { format!("{wanted} of {all}") };
    let mut text = format!("{}: {count} instruction{}\n", code.name, if all == 1 { "" } else { "s" });
    let mut last = None;
    let mut is_after_gap = false;
    // What only belongs to a function as a whole says less than the call around it.
    let is_whole = |at: &Span| made.functions.iter().any(|f| f.1 == *at);

    for i in &code.instructions {
        if !is_wanted(i) {
            is_after_gap = true;
            continue;
        }

        if std::mem::take(&mut is_after_gap) {
            text.push_str("        …\n");
        }

        if let Some(label) = &i.label {
            text.push_str(&format!("    {label}:\n"));
        }

        let from = i.from.iter().find(|at| !is_whole(at)).or(i.from.first()).map(|at| {
            let (path, source, at) = made.sources.locate(at);
            let line = line_and_column(source, at.start).0;
            (path, line, source.lines().nth(line - 1).unwrap_or_default().trim())
        });

        if last != Some(from) {
            text.push_str(&match from {
                Some((path, line, source)) => format!("{path}:{line}: {source}\n"),
                None => "without a line of its own:\n".to_string(),
            });
            last = Some(from);
        }

        text.push_str(&format!("        {}\n", i.text));
    }

    text
}
