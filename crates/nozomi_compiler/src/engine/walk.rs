//! What gives items one after the other: the numbers of a range, the items of a Vector, the words
//! of a text. Each item is only made when somebody asks for it.

use super::place::length;
use super::run::{Machine, Out};
use super::value::{another_type, Value};

pub enum Walk {
    /// The numbers up to `end`, without it.
    Count {
        at: i64,
        end: i64,
        is_unsigned: bool,
    },
    /// Copies or borrows of the items of this borrowed Vector.
    Items {
        list: Value,
        at: u32,
        end: u32,
        is_copied: bool,
    },
    /// The items themselves.
    Own(std::vec::IntoIter<Value>),
    /// The characters of a borrowed text, from one byte up to another.
    Chars {
        text: Value,
        at: usize,
        end: usize,
    },
    Words {
        text: Value,
        at: usize,
    },
    Lines {
        text: Value,
        at: usize,
    },
    /// Only the lines with this text in them.
    LinesWith {
        text: Value,
        word: Value,
        at: usize,
    },
    /// The next part begins at `at`, and the search for its end goes on at `from`.
    Parts {
        text: Value,
        separator: Value,
        at: usize,
        from: Option<usize>,
    },
}

impl Walk {
    /// What a value gives: one of these, or a whole Vector.
    pub fn of(value: Value) -> Walk {
        match value {
            Value::Walk(walk) => *walk,
            other => Walk::Own(other.into_many().into_iter()),
        }
    }

    #[inline]
    pub fn next(&mut self, m: &mut Machine) -> Result<Option<Value>, Out> {
        Ok(match self {
            Walk::Count { at, end, is_unsigned } => {
                let goes = if *is_unsigned { (*at as u64) < *end as u64 } else { *at < *end };

                goes.then(|| {
                    *at = at.wrapping_add(1);
                    Value::Int(at.wrapping_sub(1))
                })
            }
            Walk::Items { list, at, end, is_copied } => {
                if at == end {
                    return Ok(None);
                }

                *at += 1;
                item(m, list, *at - 1, *is_copied)
            }
            Walk::Own(items) => items.next(),
            _ => self.next_part(m),
        })
    }

    /// The same from the end. The words and lines of a text can only be found from its start.
    pub fn next_back(&mut self, m: &mut Machine) -> Result<Option<Value>, Out> {
        Ok(match self {
            Walk::Count { at, end, is_unsigned } => {
                let goes = if *is_unsigned { (*at as u64) < *end as u64 } else { *at < *end };

                goes.then(|| {
                    *end = end.wrapping_sub(1);
                    Value::Int(*end)
                })
            }
            Walk::Items { list, at, end, is_copied } => {
                if at == end {
                    return Ok(None);
                }

                *end -= 1;
                item(m, list, *end, *is_copied)
            }
            Walk::Own(items) => items.next_back(),
            Walk::Chars { text, at, end } => {
                let last = m.with_text(text, |text| text[*at..*end].chars().next_back());

                last.map(|c| {
                    *end -= c.len_utf8();
                    Value::Char(c)
                })
            }
            _ => another_type(),
        })
    }

    /// The next part of a text.
    fn next_part(&mut self, m: &Machine) -> Option<Value> {
        let (text, start, end) = match self {
            Walk::Chars { text, at, end } => {
                let next = m.with_text(text, |text| text[*at..*end].chars().next());

                return next.map(|c| {
                    *at += c.len_utf8();
                    Value::Char(c)
                });
            }
            Walk::Words { text, at } => {
                let (start, end) = m.with_text(text, |text| next_word(text, *at))?;
                *at = end;
                (text, start, end)
            }
            Walk::Lines { text, at } => {
                let (end, after) = m.with_text(text, |text| next_line(text, *at))?;
                (text, std::mem::replace(at, after), end)
            }
            Walk::LinesWith { text, word, at } => {
                let found = m.with_text(text, |text| m.with_text(word, |word| next_line_with(text, word, *at)))?;
                *at = found.2;
                (text, found.0, found.1)
            }
            Walk::Parts { text, separator, at, from } => {
                let (end, start, next) = m.with_text(text, |text| {
                    m.with_text(separator, |separator| {
                        let found = text.get((*from)?..).and_then(|rest| rest.find(separator));
                        let end = found.map_or(text.len(), |i| from.unwrap_or(0) + i);
                        let start = end + separator.len();
                        // Empty text is around every character, so the next one is after it.
                        let skipped = match separator {
                            "" => text[end..].chars().next().map_or(1, char::len_utf8),
                            _ => 0,
                        };
                        Some((end, start, found.map(|_| start + skipped)))
                    })
                })?;
                *from = next;
                (text, std::mem::replace(at, start), end)
            }
            _ => another_type(),
        };
        Some(m.lent_part(text, start, end))
    }

    /// How many items are left, if that is known without walking.
    pub fn size(&self) -> Option<usize> {
        match self {
            Walk::Items { at, end, .. } => Some((end - at) as usize),
            Walk::Own(items) => Some(items.len()),
            _ => None,
        }
    }
}

fn item(m: &Machine, list: &Value, i: u32, is_copied: bool) -> Option<Value> {
    if is_copied {
        m.item(list, i)
    } else {
        m.lent_item(list, i)
    }
}

/// Where the next word starts and ends, from `at` on.
pub fn next_word(text: &str, at: usize) -> Option<(usize, usize)> {
    let start = at + text[at..].find(|c: char| !c.is_whitespace())?;
    let end = text[start..].find(char::is_whitespace).map_or(text.len(), |i| start + i);
    Some((start, end))
}

/// Where the line that starts at `at` ends, and where the next one starts. A line ends with `\n` or
/// `\r\n`.
pub fn next_line(text: &str, at: usize) -> Option<(usize, usize)> {
    if at == text.len() {
        return None;
    }

    let Some(end) = text[at..].find('\n').map(|i| at + i) else { return Some((text.len(), text.len())) };
    let has_return = at < end && text.as_bytes()[end - 1] == b'\r';
    Some((end - usize::from(has_return), end + 1))
}

/// The start and the end of the next line with this text in it, and where to go on.
fn next_line_with(text: &str, word: &str, mut at: usize) -> Option<(usize, usize, usize)> {
    while at < text.len() {
        let place = at + text[at..].find(word)?;
        let start = text[at..place].rfind('\n').map_or(at, |i| at + i + 1);
        let (end, after) = next_line(text, place)?;
        at = after;

        // Not if it goes on after the line, or is a part of its end.
        if place + word.len() <= end {
            return Some((start, end, after));
        }
    }

    None
}

impl Machine<'_> {
    /// The items of a borrowed Vector, one after the other.
    pub fn items_of(&self, list: Value, is_copied: bool) -> Value {
        let end = self.with_part(&list, |v, part| part.map_or_else(|| length(v), |(start, end)| end - start));
        Value::Walk(Box::new(Walk::Items { list, at: 0, end: end as u32, is_copied }))
    }
}
