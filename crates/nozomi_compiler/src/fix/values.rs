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
/// `"#{x:?}"`
const AS_DEBUG_TEXT: &str = "(\":?)";
/// `2.0` for `2`
const WITH_POINT: &str = "(.0)";
/// `5` for `"5"`
const WITHOUT_QUOTES: &str = "(1)";
/// `(fun () -> x)` for `x`
const AS_FUN: &str = "(->)";
/// `Ok (try x)` for `x`
const AS_TRIED: &str = "(Ok)";

/// Where a text starts that holds what stands between the edits.
const JOINED: &str = "(\"+)";

/// A longer value isn't repeated in a help.
const MOST_IN_HELP: usize = 40;

/// Before the method that asks for the value at `from`.
const ASKS: &str = "(?)";
/// Before the name of an Option that has a value in the block at `from`.
const IF_THERE: &str = "(?=)";
/// For the word `not` and what follows it up to the value. A `(` there stays.
const NOT: &str = "(!)";
const NOT_ALL: &str = "(!()";

/// Before a call with `$a` and `$b`. The value at `from` is the first one, and the second one goes
/// from `after` to the end of the place.
const AS_CALL: &str = "($)";
/// The same for a line of its own, which never needs parentheses.
const AS_LINE: &str = "($;)";

impl Fix {
    /// `a.push_str b` for all of the line `a += b`, and what else `call` says with `$a` and `$b`.
    pub fn as_line(applies: Applies, whole: &Span, a: &Span, b: &Span, call: &str) -> Option<Fix> {
        let mut fix = Fix::as_call(applies, whole, a, b, call)?;
        fix.edits[0].new = format!("{AS_LINE}{call}");
        Some(fix)
    }

    /// The same for a value.
    pub fn as_call(applies: Applies, whole: &Span, a: &Span, b: &Span, call: &str) -> Option<Fix> {
        let mut fix = Fix::replace(applies, whole.start..b.end, format!("{AS_CALL}{call}"))?;
        (fix.edits[0].from, fix.edits[0].after) = (Some(a.clone()), Some(b.start));
        Some(fix)
    }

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
    /// `(fun () -> Vector.new)`, where a function makes the value.
    pub fn as_fun(value: &Span) -> Option<Fix> {
        Fix::replace(Applies::Maybe, value.clone(), AS_FUN)
    }
    /// `Ok (try rows.all_ok)`, which turns the error into the one that is wanted.
    pub fn as_tried(value: &Span) -> Option<Fix> {
        Fix::replace(Applies::Maybe, value.clone(), AS_TRIED)
    }
    pub fn as_text(value: &Span) -> Option<Fix> {
        Fix::replace(Applies::Maybe, value.clone(), AS_TEXT)
    }
    pub fn as_debug_text(value: &Span, is_sure: bool) -> Option<Fix> {
        let applies = if is_sure { Applies::Machine } else { Applies::Maybe };
        Fix::replace(applies, value.clone(), AS_DEBUG_TEXT)
    }
    /// One text with the values at `parts` in it, `sep` apart, for all of `whole`.
    pub fn joined(whole: &Span, parts: impl Iterator<Item = Span>, sep: &str) -> Fix {
        let edit = |span, new: &str| Edit { span, new: new.into(), from: None, after: None };
        let (mut edits, mut at, mut before) = (Vec::new(), whole.start, JOINED);

        for part in parts {
            edits.push(edit(at..part.start, before));
            (at, before) = (part.end, sep);
        }

        edits.push(edit(at..whole.end, ""));
        Fix { applies: Applies::Maybe, edits }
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

    for fix in errors.iter_mut().map(|e| &mut e.fix) {
        if fix.as_ref().is_some_and(|f| f.edits.first().is_some_and(|e| e.new.ends_with(JOINED))) {
            *fix = fix.take().and_then(|fix| one_text(fix, text));
        }
    }

    for error in errors {
        let Some([edit]) = error.fix.as_mut().map(|f| &mut f.edits[..]) else { continue };

        if let Some(new) = question(edit, text) {
            (edit.new, edit.from) = (new, None);
            continue;
        }

        let line = edit.new.strip_prefix(AS_LINE);

        if let Some(call) = line.or(edit.new.strip_prefix(AS_CALL)) {
            let (Some(a), Some(b)) = (edit.from.take(), edit.after.take()) else { continue };
            let (a, b) = (argument(&text[a]), argument(&text[b..edit.span.end]));
            let new = call.replace("$b", &b).replace("$a", &a);
            let is_argument_itself = line.is_none() && places.is_inside(edit.span.start, edit.span.end);
            edit.new = if is_argument_itself { format!("({new})") } else { new };
            continue;
        }

        let marks = [INSIDE, AS_TEXT, AS_DEBUG_TEXT, WITH_POINT, WITHOUT_QUOTES, AS_FUN, AS_TRIED];

        if !marks.iter().any(|mark| edit.new.starts_with(mark)) {
            continue;
        }

        let has_own = has_parentheses(&text[edit.span.clone()]);

        if has_own {
            edit.span = edit.span.start + 1..edit.span.end - 1;
        }

        let value = &text[edit.span.clone()];

        let new = if let Some(word) = edit.new.strip_prefix(INSIDE) {
            // Someone who writes `Some x` means that, and not what is in it.
            let is_made_here =
                word.ends_with("try") && ["Some ", "Ok ", "Err "].iter().any(|case| value.starts_with(case));
            let is_lent = word != "dyn" || value.starts_with('&');
            (is_lent && !is_made_here).then(|| inside(word, value, places.is_inside(edit.span.start, edit.span.end)))
        } else if edit.new == AS_TRIED {
            Some(format!("Ok ({})", inside("try", value, false)))
        } else if edit.new == AS_FUN {
            let new = format!("fun () -> {value}");

            if value.len() < MOST_IN_HELP {
                error.help = error.help.take().map(|help| help.replace("fun () -> …", &new));
            }

            Some(if has_own { new } else { format!("({new})") })
        } else if edit.new == AS_TEXT {
            // The sides of an `if` can be a number and a text.
            (!value.starts_with("if ")).then(|| as_text(value))
        } else if edit.new == AS_DEBUG_TEXT {
            Some(format!("\"#{{{value}:?}}\""))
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

/// `"#{a} is b"` for what stands between the edits.
fn one_text(mut fix: Fix, text: &str) -> Option<Fix> {
    let edits = &mut fix.edits;
    let before = edits[0].new.strip_suffix(JOINED)?.to_string();
    // `print("a" + "b")` keeps its parentheses, so that nothing after them goes into the text.
    let touches = before.is_empty()
        && text[..edits[0].span.start].ends_with(|c: char| c.is_alphanumeric() || matches!(c, '_' | ')' | ']'));
    let (open, close) = if touches { ("(\"", "\")") } else { ("\"", "\"") };
    edits[0].new = before + open;

    let mut written = Vec::new();

    for i in 1..edits.len() {
        let (part, is_written) = part_of_text(text, edits[i - 1].span.end..edits[i].span.start)?;
        (edits[i - 1].span.end, edits[i].span.start) = (part.start, part.end);
        written.push(is_written);
    }

    if edits.iter().any(|edit| lex(&text[edit.span.clone()]).trivia.iter().any(|t| t.kind.is_comment())) {
        fix.applies = Applies::Maybe;
    }

    for (i, is_written) in written.into_iter().enumerate() {
        if is_written {
            // Without its quotes.
            edits[i].span.end += 1;
            edits[i + 1].span.start -= 1;
        } else {
            edits[i].new.push_str("#{");
            edits[i + 1].new.insert(0, '}');
        }
    }

    edits.last_mut()?.new.push_str(close);
    Some(fix)
}

/// The value at `part` without what stands around it, and whether it is what a text holds. For
/// `("a")` that is the `a`.
fn part_of_text(text: &str, part: Span) -> Option<(Span, bool)> {
    let tokens_of = |part: &Span| {
        let lexed = lex(&text[part.clone()]);
        let (first, last) = (lexed.tokens.first()?.range.start, lexed.tokens.last()?.range.end);
        Some((part.start + first..part.start + last, lexed.tokens.len()))
    };
    let (part, _) = tokens_of(&part)?;
    let mut inside = part.clone();

    while has_parentheses(&text[inside.clone()]) {
        let Some((next, _)) = tokens_of(&(inside.start + 1..inside.end - 1)) else { break };
        inside = next;
    }

    if tokens_of(&inside)?.1 != 1 {
        return Some((part, false));
    }

    let word = &text[inside.clone()];

    match word.starts_with('"') {
        true if word.starts_with("\"\"\"") => None,
        is_written => Some((inside, is_written)),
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

/// In parentheses if it needs them.
fn argument(value: &str) -> String {
    let is_one = is_argument(value) || lex(value).tokens.len() == 1;
    if is_one {
        value.to_string()
    } else {
        format!("({value})")
    }
}

fn inside(word: &str, value: &str, is_argument_itself: bool) -> String {
    // `try` goes before a whole call, and `dyn` before `&mut x`.
    let is_call = (word == "dyn" || word.ends_with("try") || word.ends_with("await")) && !value.contains("|>");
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
