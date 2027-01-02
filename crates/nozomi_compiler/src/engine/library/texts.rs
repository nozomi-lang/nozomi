//! Texts. A text is a `String` of Rust, and a part of one a borrow with two places in it.

use super::super::numbers::overflow;
use super::super::place::out_of_bounds;
use super::super::run::{Machine, Out};
use super::super::steps::{Do, Math, Width};
use super::super::value::{another_type, Value};
use super::super::walk::{next_line, next_word, Walk};
use super::{read_int, read_int_of, room_for, Gives};

impl Machine<'_> {
    /// Changes the text that this borrow leads to.
    pub fn change_text<R>(&mut self, borrow: &Value, f: impl FnOnce(&mut String) -> R) -> R {
        self.change_behind(borrow, |v| match v {
            Value::Text(text) => f(text),
            _ => another_type(),
        })
    }
}
/// The first two values, as texts.
fn two<R>(m: &mut Machine, of: &Do, f: impl FnOnce(&str, &str) -> R) -> Result<R, Out> {
    let (a, b) = (of.given[0].value(m)?, of.given[1].value(m)?);
    Ok(m.with_text(&a, |a| m.with_text(&b, |b| f(a, b))))
}
/// Works with the first value, a text.
fn one<R>(m: &mut Machine, of: &Do, f: impl FnOnce(&str) -> R) -> Result<R, Out> {
    let text = of.given[0].value(m)?;
    Ok(m.with_text(&text, f))
}

// ---- changing one

pub fn string_push(m: &mut Machine, of: &Do) -> Gives {
    let text = of.given[0].value(m)?;
    let c = of.given[1].value(m)?.char();
    m.change_text(&text, |text| text.push(c));
    Ok(Value::Empty)
}
pub fn string_push_str(m: &mut Machine, of: &Do) -> Gives {
    let (text, more) = (of.given[0].value(m)?, of.given[1].value(m)?);

    // Both are in the machine, so the one that grows is outside meanwhile.
    let mut grown = m.change_text(&text, std::mem::take);
    m.with_text(&more, |more| grown.push_str(more));
    m.change_text(&text, |text| *text = grown);
    Ok(Value::Empty)
}
/// `text.push_str "#{…}"`, where the values can come from that very text.
pub fn string_write(m: &mut Machine, of: &Do) -> Gives {
    let text = of.given[0].value(m)?;
    let Value::Text(more) = of.given[1].value(m)? else { another_type() };
    m.change_text(&text, |text| text.push_str(&more));
    Ok(Value::Empty)
}
/// The same into this field of something, which it gives back.
pub fn string_write_into(m: &mut Machine, of: &Do) -> Gives {
    let list = of.given[0].value(m)?;
    let Value::Text(more) = of.given[1].value(m)? else { another_type() };
    let field = of.given[2].int(m)? as usize;
    m.change_items(&list, |fields| match &mut fields[field] {
        Value::Text(text) => text.push_str(&more),
        _ => another_type(),
    });
    Ok(list)
}
pub fn string_clear(m: &mut Machine, of: &Do) -> Gives {
    let text = of.given[0].value(m)?;
    m.change_text(&text, String::clear);
    Ok(Value::Empty)
}
pub fn string_pop(m: &mut Machine, of: &Do) -> Gives {
    let text = of.given[0].value(m)?;
    let last = m.change_text(&text, String::pop);
    Ok(Value::option(last.map(Value::Char), of.is_bare))
}
pub fn string_insert(m: &mut Machine, of: &Do) -> Gives {
    let text = of.given[0].value(m)?;
    let (at, c) = (of.given[1].int(m)? as u64, of.given[2].value(m)?.char());

    let changed = m.change_text(&text, |text| {
        if at > text.len() as u64 {
            return Err(format!("insert index {at} is out of bounds for length {}", text.len()));
        }
        if !text.is_char_boundary(at as usize) {
            return Err(format!("index {at} is inside a character"));
        }

        text.insert(at as usize, c);
        Ok(Value::Empty)
    });
    changed.map_err(|why| m.stop(of.at, why))
}
pub fn string_remove(m: &mut Machine, of: &Do) -> Gives {
    let text = of.given[0].value(m)?;
    let at = of.given[1].int(m)? as u64;

    let changed = m.change_text(&text, |text| {
        if at >= text.len() as u64 {
            return Err(out_of_bounds(at, text.len()));
        }
        if !text.is_char_boundary(at as usize) {
            return Err(format!("index {at} is inside a character"));
        }

        Ok(Value::Char(text.remove(at as usize)))
    });
    changed.map_err(|why| m.stop(of.at, why))
}

// ---- making one

pub fn string_with_capacity(m: &mut Machine, of: &Do) -> Gives {
    let count = of.given[0].int(m)? as u64;
    room_for::<u8>(m, count, of.at)?;
    Ok(Value::text(""))
}
pub fn string_of_char(m: &mut Machine, of: &Do) -> Gives {
    Ok(Value::text(of.given[0].value(m)?.char()))
}
pub fn string_lower(m: &mut Machine, of: &Do) -> Gives {
    one(m, of, |text| Value::text(text.to_lowercase()))
}
pub fn string_upper(m: &mut Machine, of: &Do) -> Gives {
    one(m, of, |text| Value::text(text.to_uppercase()))
}
pub fn string_repeat(m: &mut Machine, of: &Do) -> Gives {
    let text = of.given[0].value(m)?;
    let count = of.given[1].int(m)? as u64;
    let length = m.length(&text) as u64;

    // The library works this out, so it is the fault of the call.
    let Some(size) = length.checked_mul(count) else {
        return Err(m.stop(of.at, overflow(Math::Mul, Width::Usize)));
    };

    room_for::<u8>(m, size, of.at)?;
    let count = if length == 0 { 0 } else { count };
    Ok(m.with_text(&text, |text| Value::text(text.repeat(count as usize))))
}
pub fn string_replace(m: &mut Machine, of: &Do) -> Gives {
    let [text, old, new] = [of.given[0].value(m)?, of.given[1].value(m)?, of.given[2].value(m)?];
    Ok(m.with_text(&text, |text| m.with_text(&old, |old| m.with_text(&new, |new| Value::text(text.replace(old, new))))))
}
pub fn string_from_utf8(m: &mut Machine, of: &Do) -> Gives {
    let bytes = of.given[0].value(m)?;
    let bytes: Vec<u8> = m.with_items(&bytes, |items| items.iter().map(|b| b.int() as u8).collect());
    Ok(Value::option(String::from_utf8(bytes).ok().map(Value::text), of.is_bare))
}
/// `error.new text`, which is a text, too.
pub fn error_new(m: &mut Machine, of: &Do) -> Gives {
    of.given[0].value(m)
}

// ---- parts of one

/// A part between two places in the text that these borrows lead to.
fn part(m: &mut Machine, of: &Do, f: impl FnOnce(&str) -> (usize, usize)) -> Gives {
    let text = of.given[0].value(m)?;
    let (start, end) = m.with_text(&text, f);
    Ok(m.lent_part(&text, start, end))
}
fn spaces_before(text: &str) -> usize {
    text.len() - text.trim_start().len()
}
pub fn string_trim(m: &mut Machine, of: &Do) -> Gives {
    part(m, of, |text| {
        let start = spaces_before(text);
        (start, start + text[start..].trim_end().len())
    })
}
pub fn string_trim_start(m: &mut Machine, of: &Do) -> Gives {
    part(m, of, |text| (spaces_before(text), text.len()))
}
pub fn string_trim_end(m: &mut Machine, of: &Do) -> Gives {
    part(m, of, |text| (0, text.trim_end().len()))
}
pub fn string_get(m: &mut Machine, of: &Do) -> Gives {
    let (text, range) = (of.given[0].value(m)?, of.given[1].value(m)?);
    let (start, end) = m.ends(&range);
    let (start, end) = (start as usize, end as usize);
    let is_there = m.with_text(&text, |text| text.get(start..end).is_some());
    Ok(Value::option(is_there.then(|| m.lent_part(&text, start, end)), of.is_bare))
}
/// What `index_text` of the library found: a text and two places in it, or a wrong index and the
/// length.
pub fn string_part(m: &mut Machine, of: &Do) -> Gives {
    match of.given[0].value(m)?.into_result() {
        Ok(found) => {
            let found = found.into_many();
            Ok(m.lent_part(&found[0], found[1].int() as usize, found[2].int() as usize))
        }
        Err(wrong) => {
            let wrong = wrong.into_many();
            Err(m.stop(of.at, out_of_bounds(wrong[0].int() as u64, wrong[1].int() as usize)))
        }
    }
}

/// The same where the library knows that both ends are right.
pub fn string_part_of(m: &mut Machine, of: &Do) -> Gives {
    let text = of.given[0].value(m)?;
    let (start, end) = (of.given[1].int(m)? as usize, of.given[2].int(m)? as usize);
    Ok(m.lent_part(&text, start, end))
}

// ---- looking at one

pub fn string_starts_with(m: &mut Machine, of: &Do) -> Gives {
    Ok(Value::Bool(two(m, of, |text, start| text.starts_with(start))?))
}
pub fn string_ends_with(m: &mut Machine, of: &Do) -> Gives {
    Ok(Value::Bool(two(m, of, |text, end| text.ends_with(end))?))
}
pub fn string_contains(m: &mut Machine, of: &Do) -> Gives {
    Ok(Value::Bool(two(m, of, |text, part| text.contains(part))?))
}
pub fn string_find(m: &mut Machine, of: &Do) -> Gives {
    let found = two(m, of, |text, part| text.find(part))?;
    Ok(Value::option(found.map(Value::size), of.is_bare))
}
/// From a place on, which can be inside a character.
pub fn string_search_from(m: &mut Machine, of: &Do) -> Gives {
    let text = of.given[0].value(m)?;
    let from = of.given[1].int(m)? as u64 as usize;
    let part = of.given[2].value(m)?;
    let found = m.with_text(&text, |text| {
        m.with_text(&part, |part| {
            if part.is_empty() {
                return (from <= text.len()).then_some(from);
            }

            let start = (from..text.len()).find(|i| text.is_char_boundary(*i))?;
            text[start..].find(part).map(|i| start + i)
        })
    });
    Ok(Value::option(found.map(Value::size), of.is_bare))
}

pub fn string_parse_int(m: &mut Machine, of: &Do) -> Gives {
    parsed(m, of, |text| read_int(text, of.width))
}
pub fn string_parse_float(m: &mut Machine, of: &Do) -> Gives {
    parsed(m, of, |text| text.parse().ok().map(Value::Float))
}
pub fn string_parse_single(m: &mut Machine, of: &Do) -> Gives {
    parsed(m, of, |text| text.parse().ok().map(Value::Single))
}
fn parsed(m: &mut Machine, of: &Do, read: impl FnOnce(&str) -> Option<Value>) -> Gives {
    one(m, of, |text| {
        Value::result(read(text.trim()).ok_or_else(|| match of.is_quiet {
            true => String::new(),
            false => crate::unfit(text, 10, of.width.name()).unwrap_or_else(|| format!("`{text}` is not a number")),
        }))
    })
}
pub fn string_parse_base(m: &mut Machine, of: &Do) -> Gives {
    let text = of.given[0].value(m)?;
    let base = of.given[1].int(m)? as u32;

    if !(2..=36).contains(&base) {
        return Err(m.stop(of.at, "a base is a number from 2 to 36"));
    }

    Ok(m.with_text(&text, |text| {
        let n = read_int_of(text.trim(), base, of.width);
        Value::result(n.ok_or_else(|| {
            match of.is_quiet {
                true => String::new(),
                false => crate::unfit(text, base, of.width.name())
                    .unwrap_or_else(|| format!("`{text}` is not a number with base {base}")),
            }
        }))
    }))
}

// ---- its characters, words, lines and parts

fn walk(walk: Walk) -> Value {
    Value::Walk(Box::new(walk))
}
pub fn string_each_char(m: &mut Machine, of: &Do) -> Gives {
    let text = of.given[0].value(m)?;
    let end = m.length(&text);
    Ok(walk(Walk::Chars { text, at: 0, end }))
}
pub fn string_each_word(m: &mut Machine, of: &Do) -> Gives {
    Ok(walk(Walk::Words { text: of.given[0].value(m)?, at: 0 }))
}
pub fn string_each_line(m: &mut Machine, of: &Do) -> Gives {
    Ok(walk(Walk::Lines { text: of.given[0].value(m)?, at: 0 }))
}
pub fn string_each_line_with(m: &mut Machine, of: &Do) -> Gives {
    Ok(walk(Walk::LinesWith { text: of.given[0].value(m)?, word: of.given[1].value(m)?, at: 0 }))
}
pub fn string_each_part(m: &mut Machine, of: &Do) -> Gives {
    let (text, separator) = (of.given[0].value(m)?, of.given[1].value(m)?);
    Ok(walk(Walk::Parts { text, separator, at: 0, from: Some(0) }))
}

pub fn string_chars(m: &mut Machine, of: &Do) -> Gives {
    one(m, of, |text| Value::many(text.chars().map(Value::Char).collect()))
}
pub fn string_words(m: &mut Machine, of: &Do) -> Gives {
    all_parts(m, of, |text| {
        let mut at = 0;
        std::iter::from_fn(move || {
            let word = next_word(text, at)?;
            at = word.1;
            Some(word)
        })
        .collect()
    })
}
pub fn string_lines(m: &mut Machine, of: &Do) -> Gives {
    all_parts(m, of, |text| {
        let mut at = 0;
        std::iter::from_fn(move || {
            let (end, after) = next_line(text, at)?;
            Some((std::mem::replace(&mut at, after), end))
        })
        .collect()
    })
}
fn all_parts(m: &mut Machine, of: &Do, find: impl FnOnce(&str) -> Vec<(usize, usize)>) -> Gives {
    let text = of.given[0].value(m)?;
    let parts = m.with_text(&text, find);
    Ok(Value::many(parts.into_iter().map(|(start, end)| m.lent_part(&text, start, end)).collect()))
}
pub fn string_split(m: &mut Machine, of: &Do) -> Gives {
    let Value::Walk(mut parts) = string_each_part(m, of)? else { another_type() };
    let mut all = Vec::new();

    while let Some(part) = parts.next(m)? {
        all.push(part);
    }

    Ok(Value::many(all))
}
