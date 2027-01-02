//! Edits that solve an error.

mod changeable;
pub(crate) mod constants;
mod missing;
mod ours;
mod results;
mod slashes;
pub(crate) mod slip;
pub(crate) mod tried;
pub(crate) mod unsure;
mod values;

pub use changeable::{Changed, GivenTo, Held};

pub use missing::{add_derive, add_fields, add_functions, add_rest};

use crate::ast::{Span, Stmt};
use crate::check::CheckError;
use crate::link::{Names, Sources};
use nozomi_syntax::lexer::{lex, Keyword, Punct, Token, TokenKind};
use nozomi_syntax::parser::{names_of_types, own_line, parse_file};
use std::collections::{BTreeMap, HashSet};

/// Who has to look at an edit before it is made.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Applies {
    /// Nobody: `nozomi fix` makes it.
    Machine,
    /// Someone has to decide: it adds a copy, or guesses a name.
    Maybe,
}

#[derive(Debug, Clone)]
pub struct Edit {
    pub span: Span,
    pub new: String,
    /// The new text is what stands here, for whoever has the text: both this
    /// and `span` are the value of an argument, without its label.
    pub from: Option<Span>,
    /// Where the expression starts that `new` comes after. An argument needs parentheses
    /// around both.
    pub after: Option<usize>,
}

/// The new text is the values of the tuple that stands there, one after another.
pub const APART: &str = "(,)";

/// Before the name of a method. The value at `from` comes before it, and the rest of what stands
/// there after it: `x.pow 2` for `pow x 2`.
pub const BEFORE_NAME: &str = "(.)";

/// Before a wrong name and the right one: only that name is replaced, where it stands first or
/// last in the place of the edit.
const FIRST_NAME: &str = "(<)";
const LAST_NAME: &str = "(>)";
/// `x.to_string` becomes `"#{x}"`.
const AS_TEXT: &str = "(#)";

/// Before the wrong name of a field and the right one. The edit is at the value of the field.
const FIELD: &str = "(:)";

/// Before the name of a field and the right name of its value, which the edit is at.
const VALUE: &str = "(=)";

/// Where an edit with one of these is, and what it writes there.
fn renamed(text: &str, edit: &Edit) -> Option<(Span, String)> {
    let (mark, names) = edit.new.split_at(FIELD.len());
    let (wrong, right) = names.split_once(' ')?;
    let start = edit.span.start;
    // Without one, it is `{ x }`: a field and its value have the same name.
    let field = text[..start].trim_end().strip_suffix(':').map(str::trim_end);

    match (mark, field) {
        (FIELD, None) => return Some((start..start, format!("{right}: "))),
        (FIELD, Some(name)) => {
            return name.ends_with(wrong).then(|| (name.len() - wrong.len()..name.len(), right.to_string()));
        }
        (VALUE, None) => return Some((edit.span.clone(), format!("{wrong}: {right}"))),
        (VALUE, Some(_)) => return Some((edit.span.clone(), right.to_string())),
        _ => {}
    }

    if mark == AS_TEXT {
        let value = text[edit.span.clone()].strip_suffix(wrong)?.trim_end().strip_suffix('.')?;
        let value = if has_parentheses(value) { &value[1..value.len() - 1] } else { value };

        if value.starts_with('"') && lex(value).tokens.len() == 1 {
            return Some((edit.span.clone(), value.to_string()));
        }

        let is_one = !value.is_empty() && !value.contains(['"', '\n']) && !text[edit.span.end..].starts_with('(');
        let is_in_text = text[..edit.span.start].ends_with("#{");
        let new = if is_in_text { value.to_string() } else { format!("\"#{{{value}}}\"") };
        return is_one.then(|| (edit.span.clone(), new));
    }

    let is_last = mark == LAST_NAME;
    let place = &text[edit.span.clone()];
    let tokens = lex(place).tokens;
    let mut found = tokens.iter().map(|t| t.range.clone()).filter(|at| &place[at.clone()] == wrong);
    let at = if is_last { found.next_back() } else { found.next() }?;
    Some((edit.span.start + at.start..edit.span.start + at.end, right.to_string()))
}

fn has_comment(text: &str) -> bool {
    lex(text).trivia.iter().any(|t| t.kind.is_comment())
}

/// `1` and `(a + b)` for `(1, a + b)`.
fn apart(tuple: &str) -> Option<Vec<String>> {
    let is_plain = has_parentheses(tuple) && !has_comment(tuple);
    let inside = tuple.strip_prefix('(')?.strip_suffix(')').filter(|_| is_plain)?;
    let (mut depth, mut start) = (0, 0);
    let mut values = Vec::new();

    for token in lex(inside).tokens {
        match token.kind {
            TokenKind::Punct(Punct::LParen | Punct::LBracket | Punct::LBrace) => depth += 1,
            TokenKind::Punct(Punct::RParen | Punct::RBracket | Punct::RBrace) => depth -= 1,
            TokenKind::Punct(Punct::Comma) if depth == 0 => {
                values.push(&inside[start..token.range.start]);
                start = token.range.end;
            }
            _ => {}
        }
    }

    values.push(&inside[start..]);
    let values = values.iter().map(|v| v.trim()).filter(|v| !v.is_empty());
    let stands_alone = |v: &str| lex(v).tokens.len() == 1 || is_argument(v.strip_prefix('&').unwrap_or(v));
    Some(values.map(|v| if stands_alone(v) { v.into() } else { format!("({v})") }).collect())
}

/// `x.pow 2` for `pow x 2`, `pow(x, 2)` and `Math.pow x 2`.
fn as_method(places: &mut Places, call: &Span, first: &Span, name: &str) -> String {
    let text = places.text;
    let given = &text[first.clone()];
    let is_tuple = first.end == call.end && given.starts_with('(');
    let values = apart(given).filter(|values| is_tuple && values.len() > 1);
    let touches = !text[..first.start].ends_with([' ', '\n']);

    let (value, rest) = match &values {
        Some(values) => (values[0].as_str(), format!(" {}", values[1..].join(" "))),
        None => (given, text[first.end..call.end].to_string()),
    };

    let value = value.strip_prefix('&').unwrap_or(value).trim_start();
    let inside = value.get(1..value.len() - 1).map(str::trim).filter(|v| has_parentheses(value) && is_argument(v));
    let value = inside.unwrap_or(value);
    let value =
        if is_argument(value) || lex(value).tokens.len() == 1 { value.to_string() } else { format!("({value})") };
    let new = format!("{value}.{name}{rest}");
    let is_one = touches && !rest.is_empty() && places.is_inside(call.start, call.end);
    if is_one {
        format!("({new})")
    } else {
        new
    }
}

/// Make the fixes that need the text of the program: those that move an
/// argument, and those that write an operator for a method.
pub fn write_fixes(errors: &mut Vec<CheckError>, sources: &crate::link::Sources) {
    find_types(errors, sources);
    let text = sources.whole();
    let mut places = Places::new(text);
    // With `~label:` before the value, if it has one.
    let argument = |value: &Span| {
        let before = text[..value.start].trim_end();
        let is_labelled = before.ends_with(['~', ':']);
        is_labelled.then(|| before.rfind('~')).flatten().unwrap_or(value.start)..value.end
    };

    for error in errors.iter_mut() {
        let Some(name_end) = error.wraps else { continue };
        let (_, file, at) = sources.locate(&(name_end..name_end));
        let offset = name_end - at.start;

        if let Some((range, new)) = nozomi_syntax::format::wrapping_operator(file, at.start) {
            error.fix = Fix::replace(Applies::Machine, offset + range.start..offset + range.end, new);
        }
    }

    for error in errors.iter_mut() {
        // A change that has several lines would need more than a new line before it.
        let is_long = |e: &Edit| e.new == "\n" && text[e.span.clone()].contains('\n');
        error.fix.take_if(|f| f.edits.iter().any(is_long));
    }

    missing::write(errors, text);
    ours::write(errors, text, &mut places);
    values::write(errors, text, &mut places);

    for error in errors.iter_mut().filter(|e| e.code == "const-call") {
        constants::write_let(error, sources);
        let_for_const(error, sources);
    }

    for error in errors.iter_mut() {
        let is_name =
            |e: &&mut Edit| [FIRST_NAME, LAST_NAME, AS_TEXT, FIELD, VALUE].iter().any(|mark| e.new.starts_with(mark));
        let mut names = error.fix.iter_mut().flat_map(|f| &mut f.edits).filter(is_name);
        let are_there =
            names.all(|edit| renamed(text, edit).map(|(at, new)| (edit.span, edit.new) = (at, new)).is_some());

        if !are_there {
            error.fix = None;
        }
    }

    for edit in errors.iter_mut().filter_map(|e| e.fix.as_mut()).flat_map(|f| &mut f.edits) {
        if edit.new == "await" {
            let before = &text[edit.span.clone()];
            let word = edit.span.start + before.rfind("await").unwrap_or(0);
            let end = word + "await".len();
            let is_blank = text[end..edit.span.end].trim().is_empty();
            (edit.span, edit.new) = (word..if is_blank { edit.span.end } else { end }, String::new());
        } else if edit.new == "\n" {
            (edit.span, edit.new) = own_line(text, edit.span.start);
        } else if edit.new.ends_with(".from ") {
            let of = &text[edit.span.clone()];
            edit.new += &if is_argument(of) { of.to_string() } else { format!("({of})") };
        } else if let Some(name) = edit.new.strip_prefix(BEFORE_NAME) {
            let first = edit.from.take().unwrap_or(edit.span.clone());
            edit.new = as_method(&mut places, &edit.span, &first, name);
        } else if let Some(from) = edit.from.take() {
            edit.new = text[argument(&from)].to_string();
            edit.span = argument(&edit.span);
        } else if !edit.new.is_empty()
            && !edit.new.starts_with("let ")
            && !has_parentheses(&edit.new)
            && has_parentheses(&text[edit.span.clone()])
        {
            // `text.split(' ')` stays a call with parentheses.
            edit.span = edit.span.start + 1..edit.span.end - 1;
        }
    }

    slashes::write(errors, sources);

    let has_apart = |f: &Fix| f.edits.iter().any(|e| e.new == APART);

    for error in errors.iter_mut().filter(|e| e.fix.as_ref().is_some_and(has_apart)) {
        let call = error.span.clone();
        error.fix = error.fix.take().and_then(|fix| {
            let span = fix.edits[0].span.clone();
            let values = apart(&text[span.clone()])?.join(" ");

            if text[..span.start].ends_with([' ', '\n']) {
                return Fix::replace(fix.applies, span, values);
            }

            // `two(1, 2)` is one argument of `print two(1, 2)`, and `two 1 2` needs brackets for that.
            let is_one = !has_parentheses(&text[call.clone()]) && places.is_inside(call.start, span.end);
            let [open, close] = if is_one { ["(", ")"] } else { ["", ""] };
            let mut fix = Fix::replace(fix.applies, span, format!(" {values}{close}"))?;
            fix.edits.splice(..0, Fix::insert(fix.applies, call.start, open)?.edits);
            Some(fix)
        });
    }

    leave_out_broken(errors, sources);

    // All that is wrong with a function in an attribute comes from one line of help.
    let is_named = |span: &Span| sources.in_attributes().any(|at| at == span);
    errors.dedup_by(|b, a| a.span == b.span && a.code == b.code && is_named(&a.span));
    crate::link::in_attributes::explain(errors, sources);
}

/// A fix must leave a program that can be read. One that doesn't, because of how the program is
/// written, isn't offered.
pub fn leave_out_broken(errors: &mut [CheckError], sources: &crate::link::Sources) {
    let mut in_files: BTreeMap<usize, Vec<Change>> = BTreeMap::new();

    for (of, error) in errors.iter().enumerate() {
        let Some(edits) = error.fix.as_ref().map(|f| &f.edits).filter(|edits| !edits.is_empty()) else { continue };
        let is_in = |file: &Span| edits.iter().all(|e| file.start <= e.span.start && e.span.end <= file.end);

        if let Some((_, text, file)) = sources.files().find(|f| is_in(&f.2)) {
            in_files.entry(file.start).or_default().push(Change::new(of, edits, text, file.start));
        }
    }

    for (start, changes) in in_files {
        let (_, text, _) = sources.locate(&(start..start));

        if is_read(text) {
            broken(text, changes).into_iter().for_each(|of| errors[of].fix = None);
        }
    }
}

fn is_read(text: &str) -> bool {
    #[cfg(test)]
    READS.set(READS.get() + 1);
    nozomi_syntax::parser::parse_file(text).1.is_empty()
}

/// What a fix does to a file.
struct Change {
    /// The errors with this fix.
    of: Vec<usize>,
    /// All of the lines that it changes, and what they are then.
    lines: Span,
    new: String,
}

impl Change {
    fn new(of: usize, edits: &[Edit], text: &str, file: usize) -> Change {
        let start = edits.iter().map(|e| e.span.start).min().unwrap_or(file) - file;
        let end = edits.iter().map(|e| e.span.end).max().unwrap_or(file) - file;
        let start = text[..start].rfind('\n').map_or(0, |at| at + 1);
        let end = text[end..].find('\n').map_or(text.len(), |at| end + at);
        let mut new = text[start..end].to_string();

        for edit in edits.iter().rev() {
            new.replace_range(edit.span.start - file - start..edit.span.end - file - start, &edit.new);
        }

        Change { of: vec![of], lines: start..end, new }
    }
}

/// The errors whose fix breaks this text. To read it again for each of them would take long, so it
/// is read with all fixes at once that are in lines of their own.
fn broken(text: &str, mut changes: Vec<Change>) -> Vec<usize> {
    changes.sort_by(|a, b| (a.lines.start, a.lines.end, &a.new).cmp(&(b.lines.start, b.lines.end, &b.new)));
    changes.dedup_by(|next, kept| {
        let is_same = next.lines == kept.lines && next.new == kept.new;

        if is_same {
            kept.of.append(&mut next.of);
        }

        is_same
    });

    let mut found = Vec::new();

    while !changes.is_empty() {
        let mut end = None;
        let (together, later): (Vec<_>, Vec<_>) = changes.into_iter().partition(|c: &Change| {
            let is_apart = end.is_none_or(|end| c.lines.start > end);
            end = if is_apart { Some(c.lines.end) } else { end };
            is_apart
        });
        broken_together(text, &together, &mut found);
        changes = later;
    }

    found
}

/// The same for fixes that don't share a line, in the order of the text.
fn broken_together(text: &str, changes: &[Change], found: &mut Vec<usize>) {
    let mut fixed = String::with_capacity(text.len());
    let mut done = 0;

    for change in changes {
        fixed += &text[done..change.lines.start];
        fixed += &change.new;
        done = change.lines.end;
    }

    if is_read(&(fixed + &text[done..])) {
        return;
    }

    match changes {
        [one] => found.extend(&one.of),
        _ => {
            let (first, second) = changes.split_at(changes.len() / 2);
            broken_together(text, first, found);
            broken_together(text, second, found);
        }
    }
}

/// An error about a type marks only its name, and not the whole line of a function.
pub fn find_types(errors: &mut Vec<CheckError>, sources: &crate::link::Sources) {
    let text = sources.whole();
    let mut seen = HashSet::new();

    for error in errors.iter_mut() {
        let Some(name) = error.of_type.take() else { continue };
        let Some(place) = place_of_type(text, &name, error.span.start) else {
            // What an edit would replace isn't the type then.
            error.fix = None;
            continue;
        };
        let whole = std::mem::replace(&mut error.span, place.clone());

        for edit in error.fix.iter_mut().flat_map(|f| &mut f.edits).filter(|e| e.span == whole) {
            edit.span = place.clone();
        }

        let fix = error.fix.as_mut().filter(|f| f.edits[0].span == place);

        // Another place of a trait can be one of its own, as in `<C: Count>`.
        if let Some(fix) = fix.filter(|f| !f.edits[0].new.starts_with("dyn ")) {
            rename_type(fix, &name, &place, sources);
        }
    }

    errors.retain(|e| seen.insert((e.span.clone(), e.message.clone())));
}

/// `Vec`, which is at `place`, gets its right name wherever the file has it as a type.
fn rename_type(fix: &mut Fix, name: &str, place: &Span, sources: &crate::link::Sources) {
    let [Edit { new, .. }] = &fix.edits[..] else { return };
    let new = new.clone();
    let (_, file, at) = sources.locate(place);
    let offset = place.start - at.start;
    let names =
        names_of_types(file).into_iter().filter(|other| &file[other.clone()] == name && other.start != at.start);
    let edit = |other: Span| Edit {
        span: offset + other.start..offset + other.end,
        new: new.clone(),
        from: None,
        after: None,
    };
    fix.edits.extend(names.map(edit));
    fix.edits.sort_by_key(|e| e.span.start);
}

/// `const sum = total xs` is a `let` in a file that runs from top to bottom, if nothing but its
/// lines needs the value.
fn let_for_const(error: &mut CheckError, sources: &crate::link::Sources) {
    let (_, file, at) = sources.locate(&error.span);
    let items = parse_file(file).0.items;
    let mut consts = items.iter().filter_map(|item| match item {
        Stmt::Const { name, span, .. } if span.start <= at.start && at.end <= span.end => Some((name, span)),
        _ => None,
    });
    let Some((name, span)) = consts.next() else { return };
    let is_part = |item: &&Stmt| matches!(item, Stmt::Const { .. }) || crate::ast::is_item(item);
    let names = |item: &Stmt| {
        let text = &file[crate::link::stmt_span(item)];
        let tokens = lex(text).tokens;
        let words: Vec<&str> = tokens.iter().map(|t| t.text(text)).collect();
        // `let mut sum = 0`, `(sum: i64)` and `for sum in` are others with the same name.
        let is_own =
            |two: &[&str]| two == ["let", name] || two == ["mut", name] || two == ["for", name] || two == [name, ":"];
        words.contains(&name.as_str()) && !words.windows(2).any(is_own)
    };
    let is_script = items.iter().any(|item| !is_part(&item));
    let is_needed = items.iter().filter(is_part).any(|item| crate::link::stmt_span(item) != *span && names(item));

    if is_script && !is_needed && file[span.start..].starts_with("const") {
        let start = error.span.start - at.start + span.start;
        let small = name.to_lowercase();
        error.help = Some(format!("write `let {small} = …`: the lines of this file run from top to bottom"));
        // `let SUM = …` would look for a variant.
        error.fix = Fix::replace(Applies::Machine, start..start + "const".len(), "let").filter(|_| small == *name);
    }
}

/// The first `Fs.Error` in the text from here on. The name can be a longer one than the program
/// writes: `Order.Status` after a `use Crate.Order.Status`.
fn place_of_type(text: &str, name: &str, from: usize) -> Option<Span> {
    /// A type is written soon after the name that has it.
    const NEAR: usize = 10_000;

    let end = (from + NEAR..).take(4).chain([text.len()]).find(|&i| text.is_char_boundary(i))?;
    let near = &text[from..end];
    let tokens = lex(near).tokens;
    let texts: Vec<&str> = tokens.iter().map(|t| t.text(near)).collect();
    let names: Vec<&str> = name.split('.').collect();

    let places = (0..names.len()).filter_map(|first| {
        let wanted: Vec<&str> = names[first..].iter().flat_map(|n| [".", n]).skip(1).collect();
        // `(string: string)` has it as the name of a parameter first.
        let is_type = |at: usize| texts.get(at + wanted.len()) != Some(&":") && (at == 0 || texts[at - 1] != ".");
        let at = texts.windows(wanted.len()).enumerate().position(|(at, w)| w == wanted && is_type(at))?;
        Some(from + tokens[at].range.start..from + tokens[at + wanted.len() - 1].range.end)
    });
    // The whole name can be in the `use` line of the next file.
    places.min_by_key(|place| place.start)
}

/// The last step for the fixes of errors about ownership, which has the text of the program.
pub fn write_copies(errors: &mut [CheckError], sources: &Sources, names: &Names) {
    let text = sources.whole();
    missing::write(errors, text);
    changeable::write(errors, text);
    changeable::write_readers(errors, sources);
    constants::write(errors, sources);
    results::write(errors, text, names);
    let mut places = Places::new(text);

    for error in errors.iter_mut() {
        let Some(mut fix) = error.fix.take().map(|f| f.name_fields(text)) else { continue };

        // A side of a `|` that goes would take the comment before it along.
        if error.code == "unreachable-arm" && fix.edits.iter().any(|e| has_comment(&text[e.span.clone()])) {
            continue;
        }

        let in_type = without_borrows(text, &fix);

        if let [edit] = &mut fix.edits[..] {
            let end = edit.span.end;

            if let Some(start) = edit.after.take() {
                let of = &text[start..end];
                let is_whole = has_parentheses(of);
                let inside = if is_whole { start + 1..end - 1 } else { start..end };
                let mut opens = Vec::new();

                if is_whole {
                    edit.span = inside.end..inside.end;
                } else if places.is_inside(start, end) {
                    edit.new.push(')');
                    opens.push(start);
                }

                // Behind `xs.map fun x -> x` it would belong to the `fun`.
                if let Some(at) = open_end(&text[inside.clone()]) {
                    edit.new.insert(0, ')');
                    opens.push(inside.start + at);
                }

                let open = |at| Edit { span: at..at, new: "(".into(), from: None, after: None };
                fix.edits.splice(..0, opens.into_iter().map(open));
            }
        }

        // `(.split "=")` keeps its own parentheses.
        if let [open, close] = &mut fix.edits[..] {
            let at = open.span.start + text[open.span.start..].starts_with('(') as usize;

            if open.new.starts_with("(fun") && text[..at].ends_with('(') && text[close.span.end..].starts_with(')') {
                open.span = at..at;
                open.new.remove(0);
                close.new.pop();
            }
        }

        fix.edits.splice(..0, in_type);
        error.fix = Some(fix);
    }

    leave_out_broken(errors, sources);

    crate::link::in_attributes::explain(errors, sources);
}

/// A copy in `let words: Vector<&String> = text.words` needs a type without the `&`.
fn without_borrows(text: &str, fix: &Fix) -> Vec<Edit> {
    let ([edit], Applies::Maybe) = (&fix.edits[..], &fix.applies) else { return Vec::new() };
    // The value can go on in the next lines.
    let line = text[..edit.after.unwrap_or(edit.span.start)].rfind('\n').map_or(0, |i| i + 1);
    let before = &text[line..edit.span.end];
    let is_copy = edit.new.ends_with(".clone") || edit.new.starts_with(" |>");
    let Some((left, value)) = before.split_once(" = ").filter(|_| is_copy) else { return Vec::new() };
    let Some((name, ty)) = left.split_once(": ") else { return Vec::new() };
    let start = line + left.len() + " = ".len();
    let is_whole = edit.after.map_or(!value.contains(' '), |at| at == start);

    if !name.trim_start().starts_with("let ") || !is_whole || ty.contains("&mut") {
        return Vec::new();
    }

    let places = ty.match_indices('&').map(|(i, _)| line + name.len() + ": ".len() + i);
    places.map(|at| Edit { span: at..at + 1, new: String::new(), from: None, after: None }).collect()
}

/// Where the `fun`, `if` or `match` starts that takes all that is written after `text`.
fn open_end(text: &str) -> Option<usize> {
    let mut depth = 0;
    let mut moves = None;

    for token in nozomi_syntax::lexer::lex(text).tokens {
        match token.kind {
            TokenKind::Punct(Punct::LParen | Punct::LBracket | Punct::LBrace) => depth += 1,
            TokenKind::Punct(Punct::RParen | Punct::RBracket | Punct::RBrace) => depth -= 1,
            TokenKind::Keyword(Keyword::Fun | Keyword::Function | Keyword::If | Keyword::Match) if depth == 0 => {
                return moves.or(Some(token.range.start));
            }
            _ => {}
        }

        moves = (token.kind == TokenKind::Keyword(Keyword::Move)).then_some(token.range.start);
    }

    None
}

/// `(a b)`, and not `(a) (b)`.
pub fn has_parentheses(text: &str) -> bool {
    let mut depth = 0;

    let closes = |c: char| {
        depth += (c == '(') as i32 - (c == ')') as i32;
        depth == 0
    };
    text.starts_with('(') && text.find(closes) == Some(text.len() - 1)
}

/// `x`, `x.y`, `x[i + 1]` or `(a b)`
pub fn is_argument(text: &str) -> bool {
    let mut depth = 0;
    has_parentheses(text)
        || text.chars().all(|c| {
            depth += matches!(c, '(' | '[') as i32 - matches!(c, ')' | ']') as i32;
            depth > 0 || c.is_alphanumeric() || matches!(c, '_' | '.' | ']')
        })
}

/// What is written before a place. A function can have many errors, so its tokens are kept for the
/// next one.
struct Places<'a> {
    text: &'a str,
    /// The declaration, from its first line to the next one.
    of: Span,
    tokens: Vec<Token>,
    /// How many brackets are open after each token.
    open: Vec<i32>,
}

impl<'a> Places<'a> {
    fn new(text: &'a str) -> Places<'a> {
        Places { text, of: 0..0, tokens: Vec::new(), open: Vec::new() }
    }

    /// Would `a |> .clone`, written from `start` to `end`, take more than `a`, or less?
    fn is_inside(&mut self, start: usize, end: usize) -> bool {
        let after = &self.text[end..];
        let Some((last, open)) = self.before(start) else { return after.starts_with('.') };
        let text = &self.text[..start];
        let starts = ["(", "[", "{", ",", ":", "=", "->", "|>", "then", "in", "else", "return", "match"];

        // On a line of its own it is an argument if that line is further to the right, or in brackets.
        let line_of = |at: usize| text[..at].rfind('\n').map_or(0, |i| i + 1);
        let width = |line: usize| text[line..].len() - text[line..].trim_start_matches(' ').len();
        let is_statement =
            open == 0 && line_of(start) != line_of(last.start) && width(line_of(start)) <= width(line_of(last.start));

        after.starts_with('.') || !is_statement && !starts.contains(&&text[last])
    }

    /// The last token before a place, in the same declaration, and how many brackets are open there.
    fn before(&mut self, place: usize) -> Option<(Span, i32)> {
        let is_known = |of: &Span| of.start < place && place < of.end;

        if !is_known(&self.of) || self.text[..place].ends_with('\n') {
            let start = declaration_before(&self.text[..place]);
            self.read(start..declaration_after(self.text, place));
        }

        let of = self.of.start;
        let count = self.tokens.partition_point(|t| of + t.range.end <= place);

        // Inside a text, only what is before it in the same `#{…}` counts.
        if let Some(text) = self.tokens.get(count).filter(|t| of + t.range.start < place) {
            let text = of + text.range.start;
            self.read(self.hole_before(text, place).unwrap_or(of)..place);
        }

        let of = self.of.start;
        let count = self.tokens.partition_point(|t| of + t.range.end <= place);
        let last = self.tokens[..count].last()?;
        Some((of + last.range.start..of + last.range.end, self.open[count - 1]))
    }

    /// Where the `#{` ends that this place in a text is in.
    fn hole_before(&self, text: usize, place: usize) -> Option<usize> {
        let holes = self.text[text..place].rmatch_indices("#{").map(|(i, sign)| text + i + sign.len());
        let is_open = |start: &usize| {
            let inside = &self.text[*start..place];
            let depths = lex(inside).tokens.into_iter().scan(0, |depth, t| {
                *depth += (t.text(inside) == "{") as i32 - (t.text(inside) == "}") as i32;
                Some(*depth)
            });
            depths.min().is_none_or(|d| d >= 0)
        };
        holes.into_iter().find(is_open)
    }

    fn read(&mut self, of: Span) {
        let text = &self.text[of.clone()];
        let mut open = 0;
        self.tokens = lex(text).tokens;
        self.open = Vec::with_capacity(self.tokens.len());

        for token in &self.tokens {
            open += match token.text(text) {
                "(" | "[" | "{" => 1,
                ")" | "]" | "}" => -1,
                _ => 0,
            };
            self.open.push(open);
        }

        self.of = of;
    }
}

fn starts_declaration(line: &str) -> bool {
    !line.starts_with([' ', '\n', '/'])
}

/// Where the declaration starts that this text ends in.
fn declaration_before(text: &str) -> usize {
    text.rmatch_indices('\n').map(|(i, _)| i + 1).find(|&i| starts_declaration(&text[i..])).unwrap_or(0)
}

/// Where the next one starts.
fn declaration_after(text: &str, place: usize) -> usize {
    let mut lines = text[place..].match_indices('\n').map(|(i, _)| place + i + 1);
    lines.find(|&i| starts_declaration(&text[i..])).unwrap_or(text.len())
}

#[derive(Debug, Clone)]
pub struct Fix {
    pub applies: Applies,
    pub edits: Vec<Edit>,
}

/// A name that lacks its `mut` is one mistake, however often it is changed, and so is a function
/// that lacks a `&`, however often it is called: of the errors in one function that one edit in
/// another line solves, only the first stays.
pub(crate) fn one_error_for_each_edit(errors: &mut Vec<CheckError>, sources: &Sources) {
    let mut known = HashSet::new();

    errors.retain(|e| {
        let Some(fix) = e.fix.as_ref().filter(|fix| !fix.edits.is_empty()) else { return true };
        let line = line_of(&e.span, sources);
        let is_elsewhere = fix.edits.iter().all(|edit| line_of(&edit.span, sources) != line);
        let is_safe = fix.applies == Applies::Machine;

        if !is_elsewhere && !is_safe {
            return true;
        }

        let edits: Vec<(Span, String)> = fix.edits.iter().map(|e| (e.span.clone(), e.new.clone())).collect();
        let message = (!is_elsewhere).then(|| (e.code, e.message.clone()));
        known.insert((function_around(&e.span, sources), message, is_safe, edits))
    });
}

fn line_of<'a>(at: &Span, sources: &'a Sources) -> (&'a str, usize) {
    let (path, text, at) = sources.locate(at);
    (path, text[..at.start].rfind('\n').map_or(0, |i| i + 1))
}

/// Where the function, or another part of the file, starts that has `at` in it.
fn function_around<'a>(at: &Span, sources: &'a Sources) -> (&'a str, usize) {
    let (path, line) = line_of(at, sources);
    let (_, text, _) = sources.locate(at);
    let above = |is_inside: fn(&str) -> bool| {
        let mut start = line;

        while start > 0 && is_inside(&text[start..]) {
            start = text[..start - 1].rfind('\n').map_or(0, |i| i + 1);
        }

        start
    };
    let item = above(|line| line.starts_with([' ', '\n']));

    // The functions of an `impl` are parts of it.
    let has_functions = text[item..].starts_with("impl") || text[item..].starts_with("trait");
    (path, if has_functions { above(|line| line.starts_with("   ") || line.starts_with('\n')) } else { item })
}

impl Fix {
    pub fn replace(applies: Applies, span: Span, new: impl Into<String>) -> Option<Fix> {
        Some(Fix { applies, edits: vec![Edit { span, new: new.into(), from: None, after: None }] })
    }
    /// The last `wrong` in this place becomes `right`: that of `x.wrong`.
    pub fn rename_last(span: &Span, wrong: &str, right: &str) -> Option<Fix> {
        Fix::replace(Applies::Maybe, span.clone(), format!("{LAST_NAME}{wrong} {right}"))
    }
    /// The `wrong` in the `text` of this place becomes `right`, if it is there once.
    pub fn rename_only(text: &str, span: &Span, wrong: &str, right: &str) -> Option<Fix> {
        let tokens = lex(text).tokens;
        let mut found = tokens.iter().map(|t| t.range.clone()).filter(|at| &text[at.clone()] == wrong);
        let at = found.next().filter(|_| found.next().is_none())?;
        Fix::replace(Applies::Maybe, span.start + at.start..span.start + at.end, right)
    }
    /// `x.method`, which is here, becomes the text of `x`.
    pub fn text_of(span: &Span, method: &str) -> Option<Fix> {
        Fix::replace(Applies::Machine, span.clone(), format!("{AS_TEXT}{method} "))
    }
    /// The first `wrong` in this place becomes `right`: that of `.Wrong x`.
    pub fn rename_first(span: &Span, wrong: &str, right: &str) -> Option<Fix> {
        Fix::replace(Applies::Maybe, span.clone(), format!("{FIRST_NAME}{wrong} {right}"))
    }
    /// The field `wrong`, whose value is here, becomes `right`.
    pub fn rename_field(value: &Span, wrong: &str, right: &str) -> Option<Fix> {
        Fix::replace(Applies::Maybe, value.clone(), format!("{FIELD}{wrong} {right}"))
    }
    /// The value here, which has the name of its `field`, becomes `right`.
    pub fn rename_value(value: &Span, field: &str, right: &str) -> Option<Fix> {
        Fix::replace(Applies::Maybe, value.clone(), format!("{VALUE}{field} {right}"))
    }
    /// Parentheses around this.
    pub fn around(applies: Applies, span: Span) -> Option<Fix> {
        let edit = |at, new: &str| Edit { span: at..at, new: new.into(), from: None, after: None };
        Some(Fix { applies, edits: vec![edit(span.start, "("), edit(span.end, ")")] })
    }
    /// `(move f)` without its `move` keeps both parentheses, and so does `(n.clone)` without its
    /// `.clone`.
    pub fn keep_parens(mut self, text: impl Fn(&Span) -> String) -> Fix {
        let mut kept = 0;

        for edit in self.edits.iter_mut().filter(|e| e.new.is_empty()) {
            let old = text(&edit.span);

            if old.starts_with('(') && !old.contains(')') {
                edit.span.start += 1;
                kept += 1;
            } else if kept > 0 && old.ends_with(')') && !old.contains('(') {
                edit.span.end -= 1;
                kept -= 1;
            } else if old.starts_with('.') {
                let count = |c| old.matches(c).count();
                let more = count(')').saturating_sub(count('('));
                let at_end = old.bytes().rev().take_while(|b| *b == b')').count();
                edit.span.end -= more.min(at_end);
            }
        }

        self
    }

    /// Does a fix that adds `.clone` to a variable still have that variable's
    /// name before it?
    pub fn fits(&self, text: impl Fn(&Span) -> String) -> bool {
        self.edits
            .iter()
            .filter(|e| !e.new.starts_with(" |>"))
            .all(|e| e.new.strip_suffix(".clone").is_none_or(|name| text(&e.span) == name))
    }

    /// `Both { a }` can't become `Both { a.clone }`, but `Both { a: a.clone }`.
    pub fn name_fields(mut self, text: &str) -> Fix {
        for edit in self.edits.iter_mut().filter(|e| e.new == "&mut ") {
            let (before, name) = text.split_at(edit.span.start);
            let name = &name[..name.find(|c: char| !c.is_alphanumeric() && c != '_').unwrap_or(name.len())];

            if !name.is_empty() && is_short_field(before, &text[edit.span.start + name.len()..]) {
                edit.new = format!("{name}: &mut ");
            }
        }

        for edit in self.edits.iter_mut().filter(|e| e.new.ends_with(".clone") || e.new.starts_with(" |>")) {
            let (before, after) = (&text[..edit.span.end], &text[edit.span.end..]);
            let start = before.rfind(|c: char| !c.is_alphanumeric() && c != '_').map_or(0, |i| i + 1);

            if is_short_field(&before[..start], after) && edit.new.starts_with(" |>") {
                edit.new = format!(": {}{}", &before[start..], edit.new);
                edit.after = None;
            } else if is_short_field(&before[..start], after) {
                let kept = if edit.span.is_empty() { "" } else { &before[start..] };
                edit.new = format!("{kept}: {}.clone", &before[start..]);
            }
        }

        self
    }

    /// Writes `new` after an expression: `text.trim.clone`, or `text.words |> .map .clone`.
    pub fn after(of: &Span, new: &str) -> Option<Fix> {
        let mut fix = Fix::insert(Applies::Machine, of.end, new)?;
        fix.edits[0].after = Some(of.start).filter(|_| new.starts_with(' '));
        Some(fix)
    }

    /// The same after `.words`, which gets a name for the text: `(fun text -> text.words …)`.
    pub fn with_fun(mut self, start: usize) -> Option<Fix> {
        let last = self.edits.last_mut()?;
        last.after = None;
        last.new.push(')');
        self.edits.splice(..0, Fix::insert(Applies::Machine, start, "(fun text -> text")?.edits);
        Some(self)
    }

    /// Moves a change to a line of its own: `write_fixes` knows the text around it.
    pub fn own_line(change: Span) -> Option<Fix> {
        Fix::replace(Applies::Machine, change, "\n")
    }

    pub fn insert(applies: Applies, at: usize, new: impl Into<String>) -> Option<Fix> {
        Fix::replace(applies, at..at, new)
    }

    /// The same text at each of these places, if there are any.
    pub fn insert_at(applies: Applies, places: Vec<usize>, new: &str) -> Option<Fix> {
        Fix::replace_each(applies, places.into_iter().map(|at| at..at).collect(), new)
    }

    /// The same text in place of each of these, if there are any.
    pub fn replace_each(applies: Applies, spans: Vec<Span>, new: &str) -> Option<Fix> {
        let edit = |span| Edit { span, new: new.into(), from: None, after: None };
        let edits: Vec<Edit> = spans.into_iter().map(edit).collect();
        (!edits.is_empty()).then_some(Fix { applies, edits })
    }
}

/// Is there only a name between these, where a struct takes its fields?
fn is_short_field(before: &str, after: &str) -> bool {
    let before = before.trim_end();
    // `{ old with a }`
    let is_first = before.ends_with(['{', ',']) || before.ends_with(" with");

    if !is_first || !after.trim_start().starts_with(['}', ',']) {
        return false;
    }

    let mut closed = 0;
    let around = before.char_indices().rev().find(|(_, c)| {
        match c {
            '}' | ')' | ']' => closed += 1,
            '{' | '(' | '[' if closed == 0 => return true,
            '{' | '(' | '[' => closed -= 1,
            _ => {}
        }

        false
    });
    around.is_some_and(|(i, c)| c == '{' && !before[..i].ends_with('#'))
}

impl Applies {
    pub fn name(self) -> &'static str {
        match self {
            Applies::Machine => "machine",
            Applies::Maybe => "maybe",
        }
    }
}

// For each thread, because other tests run at the same time.
#[cfg(test)]
thread_local! {
    static READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::link::Sources;

    #[test]
    fn a_type_is_found_where_it_is_written_first() {
        let text = "struct Page\n  url: Url\n\nuse Rust.url.Url\nlet f (u: Rust.url.Url) = ()\n";
        let place = |from: usize| place_of_type(text, "Rust.url.Url", from).unwrap();
        assert_eq!(place(0), 19..22);
        assert_eq!(&text[place(24)], "Rust.url.Url");
    }

    /// What `Places` keeps gives the same as reading each place anew.
    #[test]
    fn the_places_of_a_declaration_are_read_once() {
        let text = "\
use Nozomi.Pool
/// Two (of them.
let both (a: Vector<Vector<i64>>) =
  let c = [a.len, (a.iter.map fun x -> x.len) |> .sum]
  // not ( here

  print \"a #{c.first} (\\n\"
    c
  if c.len < 2 && 3 > 1 then (c, \"\"\"b
let no
\"\"\") else \\
let last = both [[1], [2]] |> .len
";
        let mut kept = Places::new(text);
        // Everywhere in a line and in a token, but never in a comment.
        let tokens = lex(text).tokens;
        let places: Vec<usize> = tokens.iter().flat_map(|t| t.range.start..=t.range.end).collect();
        // What is in a text has only that before it.
        let hole = text.find("#{").unwrap() + 2..=text.find("} (").unwrap();

        for &place in places.iter().chain(places.iter().rev()) {
            let mut new = Places::new(text);
            let start = if hole.contains(&place) { *hole.start() } else { declaration_before(&text[..place]) };
            new.read(start..place);
            let last = new.tokens.last().map(|t| new.of.start + t.range.start..new.of.start + t.range.end);
            let expected = last.map(|last| (last, *new.open.last().unwrap()));
            assert_eq!(kept.before(place), expected, "at {place}: {:?}", &text[..place]);
        }
    }

    /// Warnings about each line, with the fixes that `fix` gives for them, and how often the text was
    /// read to find those that break it.
    fn left(text: &str, fix: impl Fn(usize, &str) -> Vec<(Span, &'static str)>) -> (Vec<bool>, usize) {
        let sources = Sources::of("main.nz", text);
        let mut errors = Vec::new();
        let mut start = 0;

        for (i, line) in text.split_inclusive('\n').enumerate() {
            for (at, new) in fix(i, line) {
                let span = start + at.start..start + at.end;
                let mut e = CheckError::new("needless-borrow", &span, "");
                e.fix = Fix::replace(Applies::Machine, span, new);
                errors.push(e);
            }

            start += line.len();
        }

        READS.set(0);
        leave_out_broken(&mut errors, &sources);
        (errors.iter().map(|e| e.fix.is_some()).collect(), READS.get())
    }

    #[test]
    fn many_fixes_are_read_together() {
        let text = format!("let main () =\n{}", "  show &name &name\n".repeat(1000));
        // Without its `&`, or with a bracket that nothing closes.
        let fixes = |broken: &'static [usize]| {
            move |i: usize, line: &str| -> Vec<(Span, &'static str)> {
                let first = line.find('&').map(|at| (at..at + 1, if broken.contains(&i) { "(" } else { "" }));
                let second = line.rfind('&').map(|at| (at..at + 1, ""));
                first.into_iter().chain(second).collect()
            }
        };

        let (left_alone, reads) = left(&text, fixes(&[]));
        assert!(left_alone.iter().all(|is_there| *is_there));
        // As it is, and one time for each of the two in a line.
        assert_eq!((left_alone.len(), reads), (2000, 3));

        let (some_left, reads) = left(&text, fixes(&[7, 500, 1000]));
        let gone: Vec<usize> = (0..some_left.len()).filter(|&i| !some_left[i]).collect();
        assert_eq!(gone, [12, 998, 1998]);
        assert!(reads < 100, "{reads}");
    }

    /// Two errors can have the same fix, and one fix can be in the lines of another.
    #[test]
    fn a_fix_is_looked_at_without_the_others_in_its_lines() {
        let text = "let main () =\n  show (name)\n";
        // Each of these brackets needs the other one.
        let brackets = |i: usize, line: &str| match (i, line.find('('), line.find(')')) {
            (1, Some(open), Some(close)) => vec![(open..open + 1, ""), (close..close + 1, ""), (open..open + 1, "")],
            _ => vec![],
        };
        assert_eq!(left(text, brackets).0, [false, false, false]);
    }
}
