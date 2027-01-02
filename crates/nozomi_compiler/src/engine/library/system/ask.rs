//! Asks the system: `runtime/system.rs`, with the values of the engine.

use super::super::super::run::{Machine, Out};
use super::super::super::steps::Do;
use super::super::super::value::Value;
use super::{open, text, Gives};
use crate::system;

pub fn system(m: &mut Machine, of: &Do, call: &str) -> Gives {
    Ok(match call {
        "env.vars" => pairs(system::vars()),
        "env.current_dir" => result(system::current_dir(), Value::text),
        "process.run" | "process.run_bytes" => return run(m, of, call == "process.run"),
        "fs.open" => return open::open(m, of),
        "fs.create" => return open::create(m, of),
        "fs.close" | "fs.finish" => return open::close(m, of),
        "fs.read_part" | "fs.read_byte_part" | "fs.read_byte_lines" => return open::part(m, of, call),
        "fs.write_part" | "fs.write_byte_part" | "fs.flush" => return open::part(m, of, call),
        _ => {
            let path = text(m, of, 0)?;

            match call {
                "fs.read" => result(system::read(&path), Value::text),
                "fs.read_bytes" => result(system::read_bytes(&path), byte_list),
                "fs.write" => result(system::write(&path, &text(m, of, 1)?), done),
                "fs.write_bytes" => result(system::write_bytes(&path, &given_bytes(m, of, 1)?), done),
                "fs.append" => result(system::append(&path, &text(m, of, 1)?), done),
                "fs.append_bytes" => result(system::append_bytes(&path, &given_bytes(m, of, 1)?), done),
                "fs.kind" => Value::Int(system::kind(&path).into()),
                "fs.metadata" => result(system::metadata(&path), |(size, kind, is_link, modified)| {
                    let parts = [Value::Int(size as i64), Value::Int(kind.into()), Value::Bool(is_link)];
                    Value::many(parts.into_iter().chain([Value::Int(modified)]).collect())
                }),
                "fs.read_dir" => result(system::read_dir(&path), |entries| {
                    let entry =
                        |(name, kind): (String, u8)| Value::many(vec![Value::text(name), Value::Int(kind.into())]);
                    Value::many(entries.into_iter().map(entry).collect())
                }),
                "fs.mkdir_all" => result(system::mkdir_all(&path), done),
                "fs.remove" => result(system::remove(&path), done),
                "fs.remove_all" => result(system::remove_all(&path), done),
                "fs.rename" => result(system::rename(&path, &text(m, of, 1)?), done),
                "fs.copy" => result(system::copy(&path, &text(m, of, 1)?), done),
                "fs.canonicalize" => result(system::canonicalize(&path), Value::text),
                "env.get" => Value::option(system::var(&path).map(Value::text), of.is_bare),
                _ => result(system::set_current_dir(&path), done),
            }
        }
    })
}

/// Runs another program. What this one has printed comes before what that one prints.
fn run(m: &mut Machine, of: &Do, is_text: bool) -> Gives {
    let program = text(m, of, 0)?;
    let args = of.given[1].value(m)?;
    let args = m.with_items(&args, |args| args.iter().map(|x| m.with_text(x, str::to_string)).collect::<Vec<_>>());
    let folder = text(m, of, 2)?;
    let vars = of.given[3].value(m)?;
    let vars = m.with_items(&vars, |vars| {
        let part = |pair: &Value, i: usize| m.with_items(pair, |pair| m.with_text(&pair[i], str::to_string));
        vars.iter().map(|pair| (part(pair, 0), part(pair, 1))).collect::<Vec<_>>()
    });
    let args = args.iter().map(String::as_str);
    let vars = vars.iter().map(|(name, value)| (name.as_str(), value.as_str()));

    if is_text {
        let input = text(m, of, 4)?;
        m.flush();
        return Ok(result(system::run(&program, args, &folder, vars, &input), |ended| {
            how_it_ended(ended, Value::text)
        }));
    }

    let input = given_bytes(m, of, 4)?;
    m.flush();
    Ok(result(system::run_bytes(&program, args, &folder, vars, &input), |ended| how_it_ended(ended, byte_list)))
}
fn how_it_ended<T>((code, signal, out, err): (Option<i32>, Option<i32>, T, T), value: impl Fn(T) -> Value) -> Value {
    let number = |n: Option<i32>| Value::option(n.map(|n| Value::Int(n.into())), true);
    Value::many(vec![number(code), number(signal), value(out), value(err)])
}

pub fn done((): ()) -> Value {
    Value::Empty
}
pub fn result<T>(answer: Result<T, String>, value: impl FnOnce(T) -> Value) -> Value {
    Value::result(answer.map(value))
}
pub fn bytes(bytes: &[u8]) -> impl Iterator<Item = Value> + '_ {
    bytes.iter().map(|b| Value::Int((*b).into()))
}
fn byte_list(all: Vec<u8>) -> Value {
    Value::many(bytes(&all).collect())
}
fn pairs(all: Vec<(String, String)>) -> Value {
    Value::many(all.into_iter().map(|(a, b)| Value::many(vec![Value::text(a), Value::text(b)])).collect())
}
pub fn given_bytes(m: &mut Machine, of: &Do, i: usize) -> Result<Vec<u8>, Out> {
    let bytes = of.given[i].value(m)?;
    Ok(m.with_items(&bytes, |items| items.iter().map(|b| b.int() as u8).collect()))
}
