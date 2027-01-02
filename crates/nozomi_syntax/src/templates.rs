//! Texts with places for values, as `"{} is {:.2}"` and `"%s is %.2f"`, and how they are
//! written with `#{…}`.

/// For a `print` of another language that doesn't end the line.
pub const STAYS_ON_LINE: &str =
    "every `print` ends its line. What stays on the line is written with `Io.write_bytes \"#{n} \".bytes`";

#[derive(Debug, PartialEq)]
pub enum Part {
    /// As it stands between the quotes.
    Text(String),
    Value {
        of: Of,
        spec: String,
    },
}

/// Which value stands in a place.
#[derive(Debug, PartialEq)]
pub enum Of {
    Next,
    Number(usize),
    Code(String),
}

/// What stands between the quotes of a text of Rust, or of an `f"…"` of Python. `None` if a place
/// has something that a `#{…}` can't say.
pub fn with_braces(text: &str) -> Option<Vec<Part>> {
    let (mut parts, mut before) = (Vec::new(), String::new());
    let mut at = 0;

    while let Some(c) = text[at..].chars().next() {
        let rest = &text[at..];

        if c == '\\' {
            let len = if rest.starts_with("\\u{") { rest.find('}')? } else { 1 };
            let end = rest[len..].chars().next().map_or(len, |c| len + c.len_utf8());
            before.push_str(&rest[..end]);
            at += end;
        } else if rest.starts_with("{{") || rest.starts_with("}}") {
            push(&mut before, c);
            at += 2;
        } else if c == '{' {
            let len = place_end(&rest[1..])?;
            let (code, spec) = split_place(&rest[1..1 + len])?;
            add_text(&mut parts, &mut before);
            parts.push(Part::Value { of: value_of(code), spec });
            at += len + 2;
        } else if c == '}' {
            return None;
        } else {
            push(&mut before, c);
            at += c.len_utf8();
        }
    }

    add_text(&mut parts, &mut before);
    Some(parts)
}

/// The same for a text of C or Go, where the escapes are characters already.
pub fn with_percents(text: &str) -> Option<Vec<Part>> {
    let (mut parts, mut before) = (Vec::new(), String::new());
    let mut chars = text.chars().peekable();

    while let Some(c) = chars.next() {
        if c != '%' {
            push_escaped(&mut before, c);
            continue;
        }

        if chars.next_if_eq(&'%').is_some() {
            before.push('%');
            continue;
        }

        let is_of_place = |c: &char| "-0123456789.hlzjt".contains(*c);
        let mut place = String::new();

        while let Some(c) = chars.next_if(is_of_place) {
            place.push(c);
        }

        add_text(&mut parts, &mut before);
        parts.push(Part::Value { of: Of::Next, spec: spec_of_percent(&place, chars.next()?)? });
    }

    add_text(&mut parts, &mut before);
    Some(parts)
}

/// What goes between the quotes in Nozomi. `None` if there are more places than `values`, or fewer.
pub fn in_text(parts: &[Part], values: &[&str]) -> Option<String> {
    let mut text = String::new();
    let mut next = 0;
    let mut is_used = vec![false; values.len()];

    for part in parts {
        let (of, spec) = match part {
            Part::Text(part) => {
                text.push_str(part);
                continue;
            }
            Part::Value { of, spec } => (of, spec),
        };

        let value = match of {
            Of::Code(code) => code,
            Of::Next | Of::Number(_) => {
                let n = if let Of::Number(n) = of { *n } else { next };
                next += usize::from(*of == Of::Next);
                *is_used.get_mut(n)? = true;
                values[n]
            }
        };

        text += &hole(value, spec);
    }

    is_used.iter().all(|used| *used).then_some(text)
}

pub fn hole(value: &str, spec: &str) -> String {
    let colon = if spec.is_empty() { "" } else { ":" };
    format!("#{{{value}{colon}{spec}}}")
}

fn add_text(parts: &mut Vec<Part>, text: &mut String) {
    if !text.is_empty() {
        parts.push(Part::Text(std::mem::take(text)));
    }
}

/// A `#{` that is only text needs a `\`.
fn push(text: &mut String, c: char) {
    if c == '{' && text.ends_with('#') && !text.ends_with("\\#") {
        text.insert(text.len() - 1, '\\');
    }

    text.push(c);
}

fn push_escaped(text: &mut String, c: char) {
    match c {
        '"' | '\\' => text.extend(['\\', c]),
        c if c.is_control() => text.extend(c.escape_default()),
        c => push(text, c),
    }
}

/// Where the `}` is that ends a place.
fn place_end(rest: &str) -> Option<usize> {
    let mut depth = 0;

    rest.char_indices().find_map(|(i, c)| {
        match c {
            '{' | '[' | '(' => depth += 1,
            '}' if depth == 0 => return Some(i),
            '}' | ']' | ')' => depth -= 1,
            _ => {}
        }

        None
    })
}

/// `total` and `.2` of `total:.2f`
fn split_place(place: &str) -> Option<(&str, String)> {
    let mut depth = 0;

    let colon = place.char_indices().find_map(|(i, c)| {
        match c {
            '[' | '(' | '{' => depth += 1,
            ']' | ')' | '}' => depth -= 1,
            _ => {}
        }

        (c == ':' && depth == 0).then_some(i)
    });

    let (code, spec) = colon.map_or((place, ""), |at| (&place[..at], &place[at + 1..]));
    let code = code.trim();

    if let Some(code) = code.strip_suffix("!r") {
        return spec.is_empty().then(|| (code, "?".to_string()));
    }

    // `{x=}` writes the name too.
    (!code.ends_with('=')).then_some(())?;
    Some((code, spec_of_braces(spec)?))
}

fn value_of(code: &str) -> Of {
    match code.parse() {
        _ if code.is_empty() => Of::Next,
        Ok(n) => Of::Number(n),
        Err(_) => Of::Code(code.to_string()),
    }
}

/// `>8.2` for the `>8.2f` of Python. In Rust it is the same as here.
pub fn spec_of_braces(spec: &str) -> Option<String> {
    let (size, kind) = match spec.chars().last() {
        Some(c) if c.is_ascii_alphabetic() || c == '?' => spec.split_at(spec.len() - 1),
        _ => (spec, ""),
    };

    let (width, places) = size.split_once('.').unwrap_or((size, ""));
    let is_digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    let is_known = is_digits(width.trim_start_matches(['<', '>', '^'])) && is_digits(places);

    match kind {
        _ if !is_known || size.ends_with('.') => None,
        "" | "?" | "x" | "X" => Some(spec.to_string()),
        "f" if places.is_empty() => Some(format!("{width}.6")),
        "f" | "d" | "s" => Some(size.to_string()),
        _ => None,
    }
}

/// `<8.2` for `%-8.2f`
fn spec_of_percent(place: &str, kind: char) -> Option<String> {
    let size = place.trim_end_matches(['h', 'l', 'z', 'j', 't']);
    let (width, places) = size.split_once('.').map_or((size, None), |(width, places)| (width, Some(places)));
    let (side, width) = match width.strip_prefix('-') {
        Some(width) => ("<", width),
        None if width.is_empty() || width.starts_with('0') => ("", width),
        None => (">", width),
    };

    if !width.bytes().chain(places.unwrap_or("").bytes()).all(|b| b.is_ascii_digit()) {
        return None;
    }

    let places = match (kind, places) {
        ('f', None) => ".6".to_string(),
        ('f', Some("")) => ".0".to_string(),
        ('f', Some(places)) => format!(".{places}"),
        (_, None) => String::new(),
        _ => return None,
    };

    let look = match kind {
        'd' | 'i' | 'u' | 's' | 'c' | 'v' | 't' | 'f' => "",
        'x' => "x",
        'X' => "X",
        'q' => "?",
        _ => return None,
    };

    Some(format!("{side}{width}{places}{look}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn braces(text: &str, values: &[&str]) -> Option<String> {
        in_text(&with_braces(text)?, values)
    }

    fn percents(text: &str, values: &[&str]) -> Option<String> {
        in_text(&with_percents(text)?, values)
    }

    #[test]
    fn places_in_braces_become_holes() {
        let is = |text: &str, values: &[&str], new: &str| assert_eq!(braces(text, values).as_deref(), Some(new));
        is("{} of {}", &["a", "b.len"], "#{a} of #{b.len}");
        is("{1} {0} {1:?}", &["a", "b"], "#{b} #{a} #{b:?}");
        is("{x:>8.2} {:05}", &["n"], "#{x:>8.2} #{n:05}");
        is("{total:.2f} {n:d} {xs[1:3]} {name!r}", &[], "#{total:.2} #{n} #{xs[1:3]} #{name:?}");
        is("{{x}} #{{ #{} \\u{41}\\n", &["a"], "{x} \\#{ ##{a} \\u{41}\\n");
        assert_eq!(braces("{} {}", &["a"]), None);
        assert_eq!(braces("{}", &["a", "b"]), None);

        for unknown in ["{x:#?}", "{x:>w$}", "{x:,}", "{x=}", "{x:+}", "{x", "x}"] {
            assert_eq!(braces(unknown, &[]), None, "{unknown}");
        }
    }

    #[test]
    fn places_with_percents_become_holes() {
        let is = |text: &str, values: &[&str], new: &str| assert_eq!(percents(text, values).as_deref(), Some(new));
        is("%s is %d\n", &["a", "b"], "#{a} is #{b}\\n");
        is("%5d|%-5s|%05d|%8.2f|%f", &["a", "b", "c", "d", "e"], "#{a:>5}|#{b:<5}|#{c:05}|#{d:>8.2}|#{e:.6}");
        is("%lu%% \"%zu\" #{", &["a", "b"], "#{a}% \\\"#{b}\\\" \\#{");
        assert_eq!(percents("%d", &[]), None);

        for unknown in ["%", "%*d", "%+v", "%T", "%.3s"] {
            assert_eq!(percents(unknown, &["a"]), None, "{unknown}");
        }
    }
}
