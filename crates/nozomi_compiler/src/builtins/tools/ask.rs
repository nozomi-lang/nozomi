//! Asks the system: `runtime/system.rs`, with the values of the interpreter.

use super::{as_str, Span};
use crate::builtins::{as_int, as_place};
use crate::eval::{err, has_stopped, Interp, R};
use crate::system;
use crate::value::Value;
use std::cell::RefCell;
use std::rc::Rc;

pub fn system<'a>(it: &mut Interp<'a>, name: &str, args: &[Value<'a>], span: &Span) -> R<'a, Value<'a>> {
    let text = |i: usize| as_str(&args[i], span);
    Ok(match name {
        "fs_read" => result(system::read(&text(0)?), Value::str),
        "fs_write" => result(system::write(&text(0)?, &text(1)?), done),
        "fs_read_bytes" => result(system::read_bytes(&text(0)?), |bytes| {
            Value::list(bytes.into_iter().map(|b| Value::Int(b.into())).collect())
        }),
        "fs_write_bytes" => result(system::write_bytes(&text(0)?, &bytes(&args[1], span)?), done),
        "fs_append" => result(system::append(&text(0)?, &text(1)?), done),
        "fs_append_bytes" => result(system::append_bytes(&text(0)?, &bytes(&args[1], span)?), done),
        "fs_create" => {
            result(system::create(&text(0)?), |file| Value::Opened(Rc::new(RefCell::new(NewFile(Some(file))))))
        }
        "fs_write_part" | "fs_write_byte_part" | "fs_flush" => {
            let Value::Opened(file) = &args[0] else { return err(span, "expected an open file") };
            let mut file = file.borrow_mut();
            let Some(NewFile(Some(file))) = file.downcast_mut() else { return err(span, "expected a new file") };
            let done_now = match name {
                "fs_write_part" => file.write(text(1)?.as_bytes()),
                "fs_write_byte_part" => file.write(&bytes(&args[1], span)?),
                _ => file.flush(),
            };
            result(done_now, done)
        }
        "fs_open" => {
            let range = as_place(&args[1], span)? as u64..as_place(&args[2], span)? as u64;
            result(system::open(&text(0)?, range), |file| Value::Opened(Rc::new(RefCell::new(file))))
        }
        "fs_read_part" | "fs_read_byte_part" | "fs_read_byte_lines" => {
            let Value::Opened(file) = &args[0] else { return err(span, "expected an open file") };
            let mut file = file.borrow_mut();
            let Some(file) = file.downcast_mut::<system::Open>() else { return err(span, "expected an open file") };

            match &args[1] {
                Value::Str(text) => result(file.read(&mut text.borrow_mut()), done),
                Value::List(list) => {
                    let mut bytes = Vec::new();
                    let read = match name {
                        "fs_read_byte_lines" => file.read_byte_lines(&mut bytes),
                        _ => file.read_bytes(&mut bytes),
                    };
                    *list.borrow_mut() = bytes.into_iter().map(|b| Value::Int(b.into())).collect();
                    result(read, done)
                }
                other => return err(span, format!("can't read into {}", other.type_name())),
            }
        }
        "fs_kind" => Value::Int(system::kind(&text(0)?).into()),
        "fs_metadata" => result(system::metadata(&text(0)?), |(size, kind, is_link, modified)| {
            let numbers = [Value::whole(size), Value::Int(kind.into()), Value::Bool(is_link), Value::Int(modified)];
            Value::tuple(numbers.into())
        }),
        "fs_read_dir" => result(system::read_dir(&text(0)?), |entries| {
            let entry = |(name, kind): (String, u8)| Value::tuple(vec![Value::str(name), Value::Int(kind.into())]);
            Value::list(entries.into_iter().map(entry).collect())
        }),
        "fs_mkdir_all" => result(system::mkdir_all(&text(0)?), done),
        "fs_remove" => result(system::remove(&text(0)?), done),
        "fs_remove_all" => result(system::remove_all(&text(0)?), done),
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

/// Always there until it closes.
struct NewFile(Option<system::Writer>);

/// An error ends a built program at once, so what waits is never written.
impl Drop for NewFile {
    fn drop(&mut self) {
        if has_stopped() {
            std::mem::forget(self.0.take());
        }
    }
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

fn bytes<'a>(list: &Value<'a>, span: &Span) -> R<'a, Vec<u8>> {
    items(list, span)?.iter().map(|b| Ok(as_int(b, span)? as u8)).collect()
}

fn texts<'a>(list: &Value<'a>, span: &Span) -> R<'a, Vec<String>> {
    items(list, span)?.iter().map(|text| as_str(text, span)).collect()
}
