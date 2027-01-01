//! `nozomi guide`: the whole language, for an AI that hasn't seen it before.
//! `nozomi guide Json` shows a library module, and `nozomi guide Map` what a type has.

use nozomi_compiler::link;
use std::process::ExitCode;

const GUIDE: &str = include_str!("../../../docs/language.md");

pub fn command(args: &[String]) -> ExitCode {
    match args {
        [] => {
            // GitHub has no colours for Nozomi, so the page says that it is F#.
            println!("{}", GUIDE.trim().replace("```fsharp", "```nozomi"));
            ExitCode::SUCCESS
        }
        [name] => {
            let library = link::library();

            if let Some(found) = library.iter().find(|m| m.name.eq_ignore_ascii_case(name)) {
                println!("{}", found.interface.trim_end());
                return ExitCode::SUCCESS;
            }

            let (types, modules): (Vec<_>, Vec<_>) = library.iter().partition(|m| m.path.starts_with("std/types/"));
            let names = |all: Vec<&link::LibraryModule>| all.iter().map(|m| m.name).collect::<Vec<_>>().join(", ");
            eprintln!("the library has no module or type `{name}`");
            eprintln!("modules: {}", names(modules));
            eprintln!("types: {}", names(types));
            ExitCode::FAILURE
        }
        _ => {
            eprintln!("usage: nozomi guide [name]");
            ExitCode::FAILURE
        }
    }
}
