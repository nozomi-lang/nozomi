//! What makes the value that was wanted of the one that is there. The checker knows the types, and
//! only the text says how it is written.

use super::{has_parentheses, is_argument, Applies, Edit, Fix, Places};
use crate::check::{CheckError, FLOATS, INTS};
use nozomi_syntax::ast::Span;
use nozomi_syntax::lexer::lex;

/// Before the word that goes in front: `Some x`.
const INSIDE: &str = "(+)";
/// `"#{x}"`
const AS_TEXT: &str = "(\")";
/// `2.0` for `2`
const WITH_POINT: &str = "(.0)";
/// `5` for `"5"`
const WITHOUT_QUOTES: &str = "(1)";

/// Before the method that asks for the value at `from`.
const ASKS: &str = "(?)";
/// Before the name of an Option that has a value in the block at `from`.
const IF_THERE: &str = "(?=)";
/// For the word `not` and what follows it up to the value. A `(` there stays.
const NOT: &str = "(!)";
const NOT_ALL: &str = "(!()";

impl Fix {
    /// `x.is_none` for all of `x === null`.
    pub fn asks(question: &Span, of: &Span, method: &str) -> Option<Fix> {
        let mut fix = Fix::replace(Applies::Machine, question.clone(), format!("{ASKS}{method}"))?;
        fix.edits[0].from = Some(of.clone());
        Some(fix)
    }
    /// `let Some x = x` for all of `x !== null`.
    pub fn if_there(question: &Span, name: &str, block: &Span) -> Option<Fix> {
        let mut fix = Fix::replace(Applies::Machine, question.clone(), format!("{IF_THERE}{name}"))?;
        fix.edits[0].from = Some(block.clone());
        Some(fix)
    }
    pub fn inside(value: &Span, word: &str) -> Option<Fix> {
        Fix::replace(Applies::Maybe, value.clone(), format!("{INSIDE}{word}"))
    }
    pub fn as_text(value: &Span) -> Option<Fix> {
        Fix::replace(Applies::Maybe, value.clone(), AS_TEXT)
    }
    /// Only if it is a number as it is written.
    pub fn with_point(value: &Span) -> Option<Fix> {
        Fix::replace(Applies::Maybe, value.clone(), WITH_POINT)
    }
    /// Only if a number is all that the text holds.
    pub fn without_quotes(value: &Span) -> Option<Fix> {
        Fix::replace(Applies::Maybe, value.clone(), WITHOUT_QUOTES)
    }
}

pub(super) fn write(errors: &mut [CheckError], text: &str, places: &mut Places) {
    for edit in errors.iter_mut().filter_map(|e| e.fix.as_mut()).flat_map(|f| &mut f.edits) {
        if edit.new == NOT || edit.new == NOT_ALL {
            let kept = text[edit.span.clone()].trim_start_matches("not").trim();
            edit.new = if edit.new == NOT { format!("!{kept}") } else { format!("!({kept}") };
        }
    }

    for error in errors {
        let Some([edit]) = error.fix.as_mut().map(|f| &mut f.edits[..]) else { continue };

        if let Some(new) = question(edit, text) {
            (edit.new, edit.from) = (new, None);
            continue;
        }

        if ![INSIDE, AS_TEXT, WITH_POINT, WITHOUT_QUOTES].iter().any(|mark| edit.new.starts_with(mark)) {
            continue;
        }

        if has_parentheses(&text[edit.span.clone()]) {
            edit.span = edit.span.start + 1..edit.span.end - 1;
        }

        let value = &text[edit.span.clone()];

        let new = if let Some(word) = edit.new.strip_prefix(INSIDE) {
            // Someone who writes `Some x` means that, and not what is in it.
            let is_made_here = word == "try" && ["Some ", "Ok ", "Err "].iter().any(|case| value.starts_with(case));
            (!is_made_here).then(|| inside(word, value, places.is_inside(edit.span.start, edit.span.end)))
        } else if edit.new == AS_TEXT {
            // The sides of an `if` can be a number and a text.
            (!value.starts_with("if ")).then(|| as_text(value))
        } else if edit.new == WITH_POINT {
            is_number(value.strip_prefix('-').unwrap_or(value)).then(|| format!("{value}.0"))
        } else {
            let number = number_in(value);
            let is_written = value.starts_with('"');
            error.help = match number {
                Some(_) => Some("leave out the quotes".into()),
                None => error.help.take().filter(|_| !is_written),
            };
            number.map(String::from)
        };

        // The place of a `match` is only its first line.
        match new.filter(|_| !value.contains('\n') && !value.starts_with("match ")) {
            Some(new) => edit.new = new,
            None => error.fix = None,
        }
    }
}

fn question(edit: &Edit, text: &str) -> Option<String> {
    let of = &text[edit.from.clone()?];

    if let Some(name) = edit.new.strip_prefix(IF_THERE) {
        let tokens = lex(of).tokens;
        let mut pairs = tokens.iter().zip(tokens.iter().skip(1));
        // One that gets another value in there stays the Option.
        let is_changed =
            pairs.any(|(a, b)| a.text(of) == name && matches!(b.text(of), "=" | "+=" | "-=" | "*=" | "/="));
        return Some(if is_changed { format!("{name}.is_some") } else { format!("let Some {name} = {name}") });
    }

    let method = edit.new.strip_prefix(ASKS)?;
    Some(if is_argument(of) { format!("{of}.{method}") } else { format!("({of}).{method}") })
}

fn inside(word: &str, value: &str, is_argument_itself: bool) -> String {
    // `try` goes before a whole call.
    let is_call = word == "try" && !value.contains("|>");
    let is_one = is_call || is_argument(value) || lex(value).tokens.len() == 1;
    let written = if is_one { format!("{word} {value}") } else { format!("{word} ({value})") };
    if is_argument_itself {
        format!("({written})")
    } else {
        written
    }
}

fn as_text(value: &str) -> String {
    match without_type(value) {
        Some(literal) => format!("\"{literal}\""),
        None => format!("\"#{{{value}}}\""),
    }
}

/// `5` of `5u8`, and `true`.
fn without_type(value: &str) -> Option<&str> {
    if matches!(value, "true" | "false") {
        return Some(value);
    }

    let digits = value.strip_prefix('-').unwrap_or(value);
    let has_type = |t: &&&str| digits.strip_suffix(**t).is_some_and(is_number);
    let types = INTS.iter().chain(FLOATS);
    let without = types.filter(has_type).map(|t| &value[..value.len() - t.len()]).next().unwrap_or(value);
    is_number(without.strip_prefix('-').unwrap_or(without)).then_some(without)
}

/// The number in `"5"`.
fn number_in(value: &str) -> Option<&str> {
    let inside = value.strip_prefix('"')?.strip_suffix('"')?;
    is_number(inside).then_some(inside)
}

fn is_number(text: &str) -> bool {
    let is_digit = |c: char| c.is_ascii_digit();
    let mut parts = text.split('.');
    parts.clone().count() <= 2 && parts.all(|part| part.starts_with(is_digit) && part.chars().all(is_digit))
}
