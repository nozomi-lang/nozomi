//! Files that stay open. A program has only the number of one.

use super::super::super::run::Machine;
use super::super::super::steps::Do;
use super::super::super::value::{another_type, Value};
use super::ask::{bytes, done, given_bytes, result};
use super::{text, Gives};
use crate::system::{self, Open, Writer};

#[derive(Default)]
pub struct Files(Vec<Option<Opened>>);

enum Opened {
    ToRead(Open),
    ToWrite(Writer),
}

/// An error ends a built program at once, so what still waits is never written.
impl Drop for Files {
    fn drop(&mut self) {
        for file in self.0.drain(..).flatten() {
            if let Opened::ToWrite(file) = file {
                std::mem::forget(file);
            }
        }
    }
}

impl Files {
    fn add(&mut self, file: Opened) -> Value {
        let free = self.0.iter().position(Option::is_none).unwrap_or(self.0.len());

        if free == self.0.len() {
            self.0.push(None);
        }

        self.0[free] = Some(file);
        Value::size(free)
    }
}

pub fn open(m: &mut Machine, of: &Do) -> Gives {
    let path = text(m, of, 0)?;
    let range = of.given[1].int(m)? as u64..of.given[2].int(m)? as u64;
    Ok(result(system::open(&path, range), |file| m.files.add(Opened::ToRead(file))))
}
pub fn create(m: &mut Machine, of: &Do) -> Gives {
    let path = text(m, of, 0)?;
    Ok(result(system::create(&path), |file| m.files.add(Opened::ToWrite(file))))
}

/// The next part of a file, or of a new one.
pub fn part(m: &mut Machine, of: &Do, call: &str) -> Gives {
    let number = of.given[0].int(m)? as usize;
    let mut file = m.files.0[number].take();

    let gives = match &mut file {
        Some(Opened::ToRead(file)) => read(m, of, call, file),
        Some(Opened::ToWrite(file)) => write(m, of, call, file),
        None => another_type(),
    };
    m.files.0[number] = file;
    gives
}
fn read(m: &mut Machine, of: &Do, call: &str, file: &mut Open) -> Gives {
    let place = of.given[1].value(m)?;

    if call == "fs.read_part" {
        return Ok(m.change_behind(&place, |v| match v {
            Value::Text(text) => result(file.read(text), done),
            _ => another_type(),
        }));
    }

    let mut part = Vec::new();
    let answer = if call == "fs.read_byte_part" { file.read_bytes(&mut part) } else { file.read_byte_lines(&mut part) };
    m.change_items(&place, |items| {
        items.clear();
        items.extend(bytes(&part));
    });
    Ok(result(answer, done))
}
fn write(m: &mut Machine, of: &Do, call: &str, file: &mut Writer) -> Gives {
    let answer = match call {
        "fs.write_part" => {
            let text = of.given[1].value(m)?;
            m.with_text(&text, |text| file.write(text.as_bytes()))
        }
        "fs.write_byte_part" => file.write(&given_bytes(m, of, 1)?),
        _ => file.flush(),
    };
    Ok(result(answer, done))
}

/// What a new file still has to write is written now.
pub fn close(m: &mut Machine, of: &Do) -> Gives {
    let number = of.given[0].int(m)? as usize;
    m.files.0[number] = None;
    Ok(Value::Empty)
}
