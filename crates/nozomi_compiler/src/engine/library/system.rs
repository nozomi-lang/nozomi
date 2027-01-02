//! What `Fs`, `Path`, `Env` and `Process` ask the system.

use super::super::run::Machine;
use super::super::steps::Do;
use super::super::value::Value;
use super::Gives;

/// The text that an argument leads to.
fn text(m: &mut Machine, of: &Do, i: usize) -> Result<String, super::super::run::Out> {
    let text = of.given[i].value(m)?;
    Ok(m.with_text(&text, str::to_string))
}
pub fn io_error(m: &mut Machine, of: &Do) -> Gives {
    Ok(Value::text(text(m, of, 0)?))
}

/// What the program was started with.
pub fn env_args(m: &mut Machine, _: &Do) -> Gives {
    Ok(Value::many(m.world.args.iter().map(Value::text).collect()))
}

/// The same in a browser, where nothing is there to ask.
fn without_system(m: &mut Machine, of: &Do, call: &str) -> Gives {
    const NOTHING: i64 = 4;
    let not_here = |about: &str, what: &str| Value::result(Err(format!("{about}: {what} in a browser")));
    let about = if of.given.is_empty() { String::new() } else { text(m, of, 0)? };

    Ok(match call {
        "fs.kind" => Value::Int(NOTHING),
        "env.get" => Value::option(None, of.is_bare),
        "env.vars" => Value::many(vec![]),
        "env.current_dir" => not_here("the current folder", "there are no folders"),
        "process.run" | "process.run_bytes" => {
            not_here(&format!("cannot run `{about}`"), "there are no other programs")
        }
        _ => not_here(&about, "there are no files"),
    })
}

/// Each of these is a function that the steps of a program can point at.
macro_rules! asks {
    ($($name:ident $call:literal)*) => {
        $(pub fn $name(m: &mut Machine, of: &Do) -> Gives {
            #[cfg(unix)]
            if m.world.has_system {
                return ask::system(m, of, $call);
            }

            without_system(m, of, $call)
        })*

        /// The one for a name that lowering gave.
        pub fn asks_system(name: &str) -> Option<super::super::steps::Native> {
            match name {
                $($call => Some($name),)*
                _ => None,
            }
        }
    };
}
asks! {
    fs_read "fs.read"
    fs_read_bytes "fs.read_bytes"
    fs_open "fs.open"
    fs_read_part "fs.read_part"
    fs_read_byte_part "fs.read_byte_part"
    fs_read_byte_lines "fs.read_byte_lines"
    fs_close "fs.close"
    fs_create "fs.create"
    fs_write_part "fs.write_part"
    fs_write_byte_part "fs.write_byte_part"
    fs_flush "fs.flush"
    fs_finish "fs.finish"
    fs_write "fs.write"
    fs_write_bytes "fs.write_bytes"
    fs_append "fs.append"
    fs_append_bytes "fs.append_bytes"
    fs_kind "fs.kind"
    fs_metadata "fs.metadata"
    fs_read_dir "fs.read_dir"
    fs_mkdir_all "fs.mkdir_all"
    fs_remove "fs.remove"
    fs_remove_all "fs.remove_all"
    fs_rename "fs.rename"
    fs_copy "fs.copy"
    fs_canonicalize "fs.canonicalize"
    env_get "env.get"
    env_vars "env.vars"
    env_current_dir "env.current_dir"
    env_set_current_dir "env.set_current_dir"
    process_run "process.run"
    process_run_bytes "process.run_bytes"
}

#[cfg(unix)]
mod ask;
#[cfg(unix)]
mod open;
#[cfg(unix)]
pub use open::Files;
