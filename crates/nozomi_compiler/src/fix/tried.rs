//! Tries the edits of the first errors about ownership. One that doesn't solve its error, or that
//! brings a new one, isn't shown.

use super::{Edit, Fix};
use crate::ast::Span;
use crate::check::CheckError;
use crate::link::Sources;

/// So many errors get their edit tried. It is a number and not a time, so that a program always
/// gets the same messages.
const TRIED: usize = 5;

/// The errors of a program, and which step of the compiler found them.
pub(crate) struct Found {
    pub errors: Vec<CheckError>,
    pub step: Step,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Step {
    /// Names and types, which had no errors before the edit.
    Types,
    Lowering,
    Ownership,
}

/// Files that aren't as the disk has them, with their texts.
pub(crate) type Edited = Vec<(String, String)>;

/// `check` finds the errors of the program with some files edited.
pub(crate) fn keep_what_helps(found: &mut Found, sources: &Sources, check: &dyn Fn(Edited) -> Found) {
    let has_edit = |e: &CheckError| best(e).is_some_and(|f| !f.edits.is_empty());
    let first: Vec<usize> = (0..found.errors.len()).filter(|&i| has_edit(&found.errors[i])).take(TRIED).collect();
    let solves = |of: &[usize], edits: &[Edit]| {
        let of: Vec<&CheckError> = of.iter().map(|&i| &found.errors[i]).collect();
        is_better(found, &of, edits, &check(edited(edits, sources)), sources)
    };

    // Most helps are right, and then it is enough to try all of them once.
    let together = first.len() > 1 && all_edits(&first, found).is_some_and(|edits| solves(&first, &edits));
    let is_right = |i: usize, fix: &Fix| together || solves(&[i], &fix.edits);
    let mut taken: Vec<(Vec<Edit>, bool)> = Vec::new();
    // A `move` is wrong if the value is needed later. Only the last step sees that, and it only
    // comes once all the other errors are solved.
    let mut is_taken = |fix: &Fix| {
        if let Some((_, known)) = taken.iter().find(|(edits, _)| is_same_edit(edits, &fix.edits)) {
            return *known;
        }

        // What solves the others best can need this one, and the other way round.
        let is_right = [best, usual].iter().any(|of_others| {
            with_the_others(fix, found, *of_others).is_some_and(|(of, edits)| {
                let after = check(edited(&edits, sources));
                // Who gets a borrow in place of a copy can be anywhere, so nothing may be wrong then.
                let is_last = after.errors.is_empty() || after.step == Step::Ownership && !fix.writes_result();
                is_last && is_better(found, &of, &edits, &after, sources)
            })
        });
        taken.push((fix.edits.clone(), is_right));
        is_right
    };

    let kept: Vec<(usize, bool, bool)> = first
        .iter()
        .map(|&i| {
            let error = &found.errors[i];
            let is_better_right = error.better.as_ref().is_some_and(|(_, fix)| match needs_last_step(fix) {
                true => is_taken(fix),
                false => is_right(i, fix),
            });
            (i, is_better_right, is_better_right || error.fix.as_ref().is_some_and(|fix| is_right(i, fix)))
        })
        .collect();

    for (i, is_better_right, is_any_right) in kept {
        let error = &mut found.errors[i];

        if let Some((help, fix)) = error.better.take().filter(|_| is_better_right) {
            (error.help, error.fix) = (Some(help), Some(fix));
        } else if !is_any_right {
            error.fix = None;
        }
    }
}

/// Is it wrong if something is needed elsewhere, which only the last step sees?
fn needs_last_step(fix: &Fix) -> bool {
    fix.edits.iter().any(|e| e.new == "move ") || fix.writes_result()
}
fn is_same_edit(a: &[Edit], b: &[Edit]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.span == b.span && a.new == b.new)
}
/// This better edit with one for each of the errors that it isn't for, if each has one. And the
/// errors that it is for.
fn with_the_others<'f>(
    fix: &Fix,
    found: &'f Found,
    of_others: fn(&CheckError) -> Option<&Fix>,
) -> Option<(Vec<&'f CheckError>, Vec<Edit>)> {
    let is_for = |e: &&CheckError| e.better.as_ref().is_some_and(|(_, better)| is_same_edit(&better.edits, &fix.edits));
    let (of, others): (Vec<_>, Vec<_>) = found.errors.iter().partition(is_for);
    let mut edits = fix.edits.clone();

    for other in others {
        let more =
            of_others(other)?.edits.iter().filter(|new| !edits.iter().any(|e| e.span == new.span && e.new == new.new));
        edits.extend(more.cloned().collect::<Vec<_>>());
    }

    Some((of, edits))
}

fn best(error: &CheckError) -> Option<&Fix> {
    error.better.as_ref().map(|(_, fix)| fix).or(error.fix.as_ref())
}

fn usual(error: &CheckError) -> Option<&Fix> {
    error.fix.as_ref()
}

/// The edits of these errors, if none is in the way of another.
fn all_edits(of: &[usize], found: &Found) -> Option<Vec<Edit>> {
    let mut all: Vec<Edit> = Vec::new();

    for fix in of.iter().filter_map(|&i| best(&found.errors[i])) {
        let is_known = |e: &Edit| all.iter().any(|known| known.span == e.span && known.new == e.new);

        if fix.edits.iter().all(is_known) {
            continue;
        }

        let touches = |e: &Edit| all.iter().any(|a| a.span.start <= e.span.end && e.span.start <= a.span.end);

        if fix.edits.iter().any(touches) {
            return None;
        }

        all.extend(fix.edits.iter().cloned());
    }

    Some(all)
}

/// The files that these edits change, with their new texts.
pub(super) fn edited(edits: &[Edit], sources: &Sources) -> Edited {
    let mut files = Edited::new();
    let mut edits: Vec<&Edit> = edits.iter().collect();
    edits.sort_by_key(|e| e.span.start);

    for edit in edits.into_iter().rev() {
        let (path, text, at) = sources.locate(&edit.span);
        let known = files.iter().position(|(p, _)| p == path).unwrap_or_else(|| {
            files.push((path.to_string(), text.to_string()));
            files.len() - 1
        });
        files[known].1.replace_range(at, &edit.new);
    }

    files
}

/// Do the edits solve these errors, without a new one?
fn is_better(before: &Found, solved: &[&CheckError], edits: &[Edit], after: &Found, sources: &Sources) -> bool {
    let is_same = |a: &CheckError, b: &CheckError| a.code == b.code && a.message == b.message;
    let count = |found: &Found, e: &CheckError| found.errors.iter().filter(|other| is_same(other, e)).count();
    let grown = |edits: &mut dyn Iterator<Item = &Edit>| -> isize {
        edits.map(|e| e.new.len() as isize - e.span.len() as isize).sum()
    };
    let is_moved_there = |from: usize, to: usize| {
        let least = grown(&mut edits.iter().filter(|e| e.span.end < from));
        let most = grown(&mut edits.iter().filter(|e| e.span.end <= from));
        (from.saturating_add_signed(least)..=from.saturating_add_signed(most)).contains(&to)
    };
    // The next mistake can have the same message, in another place or because of another one.
    let stays = |e: &&CheckError| {
        after.errors.iter().filter(|a| is_same(a, e) && is_moved_there(e.span.start, a.span.start)).any(|a| {
            match (e.notes.first(), a.notes.first()) {
                (Some(old), Some(new)) => is_moved_there(old.0.start, new.0.start),
                _ => true,
            }
        })
    };

    if after.errors.is_empty() {
        return true;
    }

    if after.step < before.step || after.step == before.step && solved.iter().any(stays) {
        return false;
    }

    // Without its last error, the program gets as far as the next step. What that one finds was
    // there before, unless it has to do with a line that is edited.
    let whole = sources.whole();
    let lines = edits.iter().map(|edit| {
        let start = whole[..edit.span.start].rfind('\n').map_or(0, |at| at + 1);
        let end = whole[edit.span.end..].find('\n').map_or(whole.len(), |at| edit.span.end + at);
        let by = |to: usize| grown(&mut edits.iter().filter(|e| e.span.end <= to));
        start.saturating_add_signed(by(start))..end.saturating_add_signed(by(end))
    });
    let lines: Vec<Span> = lines.collect();
    let is_edited = |at: &Span| lines.iter().any(|line| line.contains(&at.start));
    let is_near = |e: &CheckError| is_edited(&e.span) || e.notes.iter().any(|(at, _)| is_edited(at));
    let lets_change = edits.iter().any(|e| e.new.contains("mut") || e.new.contains("move"));
    // `mut` in a function asks for `&mut` in its calls. That is the next step, and no mistake.
    let is_next_step = |e: &CheckError| lets_change && matches!(e.code, "not-mutable" | "missing-mut-borrow");
    let is_new = |e: &CheckError| count(after, e) > count(before, e) && !is_next_step(e);
    !after.errors.iter().any(|e| is_new(e) && (after.step == before.step || is_near(e)))
}
