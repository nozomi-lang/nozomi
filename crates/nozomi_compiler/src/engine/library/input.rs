//! What a program reads from its input and writes as bytes, the clock, and chance.

use super::super::run::{Machine, Out};
use super::super::steps::Do;
use super::super::value::Value;
use super::Gives;
use std::io::{stdin, BufRead, Result as Answer};

/// Whoever types an answer first wants to see the question.
fn read(
    m: &mut Machine,
    of: &Do,
    given: impl FnOnce(&mut dyn BufRead, &mut String) -> Answer<usize>,
) -> Result<(String, usize), Out> {
    m.flush();
    let mut text = String::new();

    let count = match &mut m.world.input {
        Some(input) => given(input, &mut text),
        None => given(&mut stdin().lock(), &mut text),
    };

    match count {
        Ok(count) => Ok((text, count)),
        Err(why) => Err(m.stop(of.at, why.to_string())),
    }
}

pub fn read_all(m: &mut Machine, of: &Do) -> Gives {
    Ok(Value::text(read(m, of, |input, text| input.read_to_string(text))?.0))
}
pub fn read_line(m: &mut Machine, of: &Do) -> Gives {
    let (line, count) = read(m, of, |input, text| input.read_line(text))?;
    let line = (count > 0).then(|| Value::text(line.lines().next().unwrap_or("")));
    Ok(Value::option(line, of.is_bare))
}
pub fn write_bytes(m: &mut Machine, of: &Do) -> Gives {
    let bytes = of.given[0].value(m)?;
    let mut printed = std::mem::take(&mut m.printed);
    m.with_items(&bytes, |bytes| printed.extend(bytes.iter().map(|b| b.int() as u8)));
    m.printed = printed;
    m.pass_on();
    Ok(Value::Empty)
}

pub fn now(m: &mut Machine, _: &Do) -> Gives {
    Ok(Value::Int((m.world.clock)()))
}
pub fn unix_millis(m: &mut Machine, _: &Do) -> Gives {
    Ok(Value::Int((m.world.unix_millis)()))
}
pub fn entropy(m: &mut Machine, _: &Do) -> Gives {
    Ok(Value::Int(crate::builtins::entropy((m.world.clock)()).into()))
}
