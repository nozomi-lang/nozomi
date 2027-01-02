// The command line of a program, until each argument gets its type.

use super::arguments::{read, read_without_flags, Flag, Given, Stop, Texts};
use super::output::{write_out, OUT};
use super::reasons::unfit;

pub struct CommandLine {
    usage: String,
    positional: std::vec::IntoIter<String>,
    flags: Vec<(String, Option<String>)>,
}
impl CommandLine {
    pub fn read(texts: &Texts, flags: &[Flag]) -> CommandLine {
        CommandLine::of(texts, |program, all| read(program, texts, flags, all))
    }
    /// The same for a program without flags, which is smaller with it.
    pub fn read_without_flags(texts: &Texts) -> CommandLine {
        CommandLine::of(texts, |program, all| read_without_flags(program, texts, all))
    }
    fn of(texts: &Texts, read: impl FnOnce(&str, Vec<String>) -> Result<Given, Stop>) -> CommandLine {
        let mut arguments = std::env::args();
        let program = arguments.next().unwrap_or_default();
        let program = std::path::Path::new(&program).file_name().unwrap_or_default().to_string_lossy();
        let program = program.strip_suffix(".exe").unwrap_or(&program);

        let given = match read(program, arguments.collect()) {
            Ok(given) => given,
            Err(stop) if stop.is_help => {
                write_out(&mut OUT.lock().unwrap(), stop.text.as_bytes(), b"\n");
                std::process::exit(0)
            }
            Err(stop) => {
                eprintln!("{}", stop.text);
                std::process::exit(2)
            }
        };

        CommandLine { usage: texts.usage(program), positional: given.positional.into_iter(), flags: given.flags }
    }
    pub fn stop(&self, message: &str) -> ! {
        if !message.is_empty() {
            eprintln!("{message}");
        }

        eprintln!("{}", self.usage);
        std::process::exit(2)
    }
    pub fn is_not(&self, text: &str, what: &str, of: &str) -> ! {
        self.stop(&unfit(text, 10, of).unwrap_or_else(|| format!("`{text}` is not {what}")))
    }
    /// The next one that is no flag.
    pub fn next(&mut self) -> Option<String> {
        self.positional.next()
    }
    pub fn flag(&self, name: &str) -> Option<&str> {
        let (_, value) = self.flags.iter().rev().find(|f| f.0 == name)?;
        Some(value.as_deref().unwrap_or("true"))
    }
}
