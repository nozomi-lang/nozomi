//! Options and Results.

use super::super::run::Machine;
use super::super::steps::Do;
use super::super::value::{Value, OK};
use super::Gives;

fn has_value(m: &mut Machine, of: &Do) -> Result<bool, super::super::run::Out> {
    let option = of.given[0].value(m)?;
    Ok(m.behind(&option, |v| match v {
        v if of.is_bare => !v.is_none(),
        v => matches!(v, Value::Variant(_)),
    }))
}
pub fn option_is_some(m: &mut Machine, of: &Do) -> Gives {
    Ok(Value::Bool(has_value(m, of)?))
}
pub fn option_is_none(m: &mut Machine, of: &Do) -> Gives {
    Ok(Value::Bool(!has_value(m, of)?))
}

pub fn option_unwrap(m: &mut Machine, of: &Do) -> Gives {
    let option = of.given[0].value(m)?.into_option(of.is_bare);
    option.ok_or_else(|| m.stop(of.at, "called `unwrap` on None"))
}
pub fn option_expect(m: &mut Machine, of: &Do) -> Gives {
    let option = of.given[0].value(m)?.into_option(of.is_bare);
    let why = of.given[1].value(m)?;
    option.ok_or_else(|| stop_with(m, of, &why))
}
fn stop_with(m: &mut Machine, of: &Do, why: &Value) -> super::super::run::Out {
    let why = m.with_text(why, str::to_string);
    m.stop(of.at, why)
}
pub fn option_unwrap_or(m: &mut Machine, of: &Do) -> Gives {
    let option = of.given[0].value(m)?.into_option(of.is_bare);
    let other = of.given[1].value(m)?;
    Ok(option.unwrap_or(other))
}
/// An Option of a borrow from a borrow of an Option.
pub fn option_lent(m: &mut Machine, of: &Do) -> Gives {
    let option = of.given[0].value(m)?;

    // A value that is the same as its `Some` has the same borrow, too.
    if of.is_bare {
        let is_none = m.behind(&option, Value::is_none);
        return Ok(if is_none { Value::Empty } else { option });
    }

    let has_value = m.behind(&option, |v| matches!(v, Value::Variant(_)));
    Ok(Value::option(if has_value { m.lent_item(&option, 0) } else { None }, false))
}

fn is_ok(m: &mut Machine, of: &Do) -> Result<bool, super::super::run::Out> {
    let result = of.given[0].value(m)?;
    Ok(m.behind(&result, Value::tag) == OK)
}
pub fn result_is_ok(m: &mut Machine, of: &Do) -> Gives {
    Ok(Value::Bool(is_ok(m, of)?))
}
pub fn result_is_err(m: &mut Machine, of: &Do) -> Gives {
    Ok(Value::Bool(!is_ok(m, of)?))
}
/// The form is that of the error.
pub fn result_unwrap(m: &mut Machine, of: &Do) -> Gives {
    of.given[0].value(m)?.into_result().map_err(|error| {
        let mut why = "called `unwrap` on Err".to_string();
        m.payload(&error, of.form, &mut why);
        m.was_room(of.at).err().unwrap_or_else(|| m.stop(of.at, why))
    })
}
pub fn result_expect(m: &mut Machine, of: &Do) -> Gives {
    let result = of.given[0].value(m)?.into_result();
    let why = of.given[1].value(m)?;
    result.map_err(|_| stop_with(m, of, &why))
}
pub fn result_unwrap_or(m: &mut Machine, of: &Do) -> Gives {
    let result = of.given[0].value(m)?.into_result();
    let other = of.given[1].value(m)?;
    Ok(result.unwrap_or(other))
}
