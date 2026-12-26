//! What `Fs`, `Path`, `Env` and `Process` call: `runtime/system.rs`, with the
//! values of the interpreter.

use super::{as_int, as_str, Span};
use crate::eval::{err, Interp, R};
use crate::system;
use crate::value::Value;

pub const NO_ARGUMENTS: &[&str] = &["env_vars", "env_current_dir", "env_args"];
pub const NAMES: &[&str] = &[
    "fs_read",
    "fs_write",
    "fs_read_bytes",
    "fs_write_bytes",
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
    let text = |i: usize| as_str(&args[i], span);
    Ok(match name {
        "fs_read" => result(system::read(&text(0)?), Value::str),
        "fs_write" => result(system::write(&text(0)?, &text(1)?), done),
        "fs_read_bytes" => result(system::read_bytes(&text(0)?), |bytes| {
            Value::list(bytes.into_iter().map(|b| Value::Int(b.into())).collect())
        }),
        "fs_write_bytes" => {
            let bytes = items(&args[1], span)?.iter().map(|b| Ok(as_int(b, span)? as u8)).collect::<R<Vec<u8>>>()?;
            result(system::write_bytes(&text(0)?, &bytes), done)
        }
        "fs_kind" => Value::Int(system::kind(&text(0)?).into()),
        "fs_read_dir" => result(system::read_dir(&text(0)?), |entries| {
            let entry = |(name, kind): (String, u8)| Value::tuple(vec![Value::str(name), Value::Int(kind.into())]);
            Value::list(entries.into_iter().map(entry).collect())
        }),
        "fs_mkdir_all" => result(system::mkdir_all(&text(0)?), done),
        "fs_remove" => result(system::remove(&text(0)?), done),
        "fs_rename" => result(system::rename(&text(0)?, &text(1)?), done),
        "fs_copy" => result(system::copy(&text(0)?, &text(1)?), done),
        "fs_canonicalize" => result(system::canonicalize(&text(0)?), Value::str),
        "env_get" => option(system::var(&text(0)?), Value::str),
        "env_vars" => {
            let var = |(name, value): (String, String)| Value::tuple(vec![Value::str(name), Value::str(value)]);
            Value::list(system::vars().into_iter().map(var).collect())
        }
        "env_current_dir" => result(system::current_dir(), Value::str),
        "env_set_current_dir" => result(system::set_current_dir(&text(0)?), done),
        "env_args" => Value::list(it.args.iter().map(Value::str).collect()),
        "io_error" => args[0].clone(),
        "process_run" => {
            it.flush();
            let given = texts(&args[1], span)?;
            let mut vars = Vec::new();

            for var in items(&args[3], span)? {
                let Value::Tuple(pair) = &var else { return err(span, "expected a name and a value") };
                vars.push((as_str(&pair.borrow()[0], span)?, as_str(&pair.borrow()[1], span)?));
            }

            let vars = vars.iter().map(|(name, value)| (name.as_str(), value.as_str()));
            let ended = system::run(&text(0)?, given.iter().map(String::as_str), &text(2)?, vars, &text(4)?);
            result(ended, |(code, signal, stdout, stderr)| {
                let number = |n: Option<i32>| option(n, |n| Value::Int(n.into()));
                Value::tuple(vec![number(code), number(signal), Value::str(stdout), Value::str(stderr)])
            })
        }
        _ => return err(span, format!("`{name}` isn't available in the interpreter")),
    })
}

fn done<'a>((): ()) -> Value<'a> {
    Value::Unit
}
fn result<'a, T>(result: Result<T, String>, value: impl Fn(T) -> Value<'a>) -> Value<'a> {
    match result {
        Ok(x) => Value::ok(value(x)),
        Err(why) => Value::err(Value::str(why)),
    }
}
fn option<'a, T>(option: Option<T>, value: impl Fn(T) -> Value<'a>) -> Value<'a> {
    option.map_or_else(Value::none, |x| Value::some(value(x)))
}
fn items<'a>(list: &Value<'a>, span: &Span) -> R<'a, Vec<Value<'a>>> {
    match list {
        Value::List(items) => Ok(items.borrow().clone()),
        other => err(span, format!("expected a Vector, found {}", other.type_name())),
    }
}
fn texts<'a>(list: &Value<'a>, span: &Span) -> R<'a, Vec<String>> {
    items(list, span)?.iter().map(|text| as_str(text, span)).collect()
}
