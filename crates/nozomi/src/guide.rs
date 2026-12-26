//! `nozomi guide`: the whole language, for an AI that hasn't seen it before.
//! `nozomi guide Json` shows a library module.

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
        [module] => match link::library_types(module) {
            Some(text) => {
                println!("{}", text.trim_end());
                ExitCode::SUCCESS
            }
            None => {
                let all: Vec<&str> = link::library_modules().collect();
                eprintln!("there is no library module `{module}`: there are {}", all.join(", "));
                ExitCode::FAILURE
            }
        },
        _ => {
            eprintln!("usage: nozomi guide [module]");
            ExitCode::FAILURE
        }
    }
}
