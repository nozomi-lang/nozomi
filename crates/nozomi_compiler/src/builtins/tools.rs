//! What `Fs`, `Path`, `Env` and `Process` call.

use super::{as_str, Span};
use crate::eval::{Interp, R};
use crate::value::Value;

#[cfg(unix)]
mod ask;

pub const NO_ARGUMENTS: &[&str] = &["env_vars", "env_current_dir", "env_args"];
pub const NAMES: &[&str] = &[
    "fs_read",
    "fs_write",
    "fs_read_bytes",
    "fs_write_bytes",
    "fs_open",
    "fs_read_part",
    "fs_read_byte_part",
    "fs_read_byte_lines",
    "fs_append",
    "fs_append_bytes",
    "fs_create",
    "fs_write_part",
    "fs_write_byte_part",
    "fs_flush",
    "fs_metadata",
    "fs_remove_all",
    "fs_kind",
    "fs_read_dir",
    "fs_mkdir_all",
    "fs_remove",
    "fs_rename",
    "fs_copy",
    "fs_canonicalize",
    "env_get",
    "env_set_current_dir",
    "process_run",
    "io_error",
];

pub fn call<'a>(it: &mut Interp<'a>, name: &str, args: &[Value<'a>], span: &Span) -> R<'a, Value<'a>> {
    match name {
        "env_args" => Ok(Value::list(it.world.args.iter().map(Value::str).collect())),
        "io_error" => Ok(args[0].clone()),
        #[cfg(unix)]
        _ if it.world.has_system => ask::system(it, name, args, span),
        _ => without_system(name, args, span),
    }
}

/// The same in a browser, where nothing is there to ask.
fn without_system<'a>(name: &str, args: &[Value<'a>], span: &Span) -> R<'a, Value<'a>> {
    const NOTHING: i64 = 4;
    let not_here = |about: &str, what: &str| Value::err(Value::str(format!("{about}: {what} in a browser")));
    Ok(match name {
        "fs_kind" => Value::Int(NOTHING),
        "env_get" => Value::none(),
        "env_vars" => Value::list(vec![]),
        "env_current_dir" => not_here("the current folder", "there are no folders"),
        "process_run" => not_here(&format!("cannot run `{}`", as_str(&args[0], span)?), "there are no other programs"),
        _ => not_here(&as_str(&args[0], span)?, "there are no files"),
    })
}
