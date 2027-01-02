//! Edits that are only right in some programs, which nobody knows before the types are there. So the
//! program is checked with them, and they are only shown if it is right then.

use super::tried::{edited, Edited, Found, Step};
use super::{Applies, Edit, Fix};
use crate::ast::Span;
use crate::check::CheckError;
use crate::link::Sources;

/// Only right if both sides are bools.
const BOTH_BOOLS: &str = "&& true || true &&";

/// Does the program have such errors? Keeps the edits of those that it is right with.
pub(crate) fn settle(errors: &mut [CheckError], sources: &Sources, check: &dyn Fn(Edited) -> Option<Found>) -> bool {
    let has_bars = settle_bars(errors, sources, check);
    settle_constants(errors, sources, check) || has_bars
}

/// `a | b` of other languages is `a || b` for two bools. Between two numbers it is right too, but who
/// writes that can mean something else, so `nozomi fix` only writes it where both are bools.
fn settle_bars(errors: &mut [CheckError], sources: &Sources, check: &dyn Fn(Edited) -> Option<Found>) -> bool {
    let is_bar = |fix: &Fix| fix.applies == Applies::Maybe && fix.edits.iter().all(|e| e.new == "||");
    let mut bars: Vec<&mut CheckError> =
        errors.iter_mut().filter(|e| e.code == "syntax" && e.fix.as_ref().is_some_and(is_bar)).collect();

    if bars.is_empty() {
        return false;
    }

    let signs = bars.iter().flat_map(|e| &e.fix.as_ref().unwrap().edits);
    let edits: Vec<Edit> = signs.map(|e| Edit { new: BOTH_BOOLS.into(), ..e.clone() }).collect();
    let Some(found) = check(edited(&edits, sources)) else { return false };
    let are_bools = found.errors.is_empty() || found.step != Step::Types;

    for error in &mut bars {
        match &mut error.fix {
            Some(fix) if are_bools => fix.applies = Applies::Machine,
            fix => *fix = None,
        }
    }

    true
}

/// `let size = 3` beside `main` or in a module can be a `const` if its value is one that is there
/// before the program runs. The edit beside `main` has each of these lines, and only the first one is
/// shown.
fn settle_constants(errors: &mut [CheckError], sources: &Sources, check: &dyn Fn(Edited) -> Option<Found>) -> bool {
    let all = errors.len();
    let is_it =
        |e: &&mut CheckError| matches!(e.code, "statement-beside-main" | "statement-in-module") && e.fix.is_some();
    let mut lets: Vec<&mut CheckError> = errors.iter_mut().filter(is_it).collect();

    if lets.is_empty() {
        return false;
    }

    let mut edits: Vec<Edit> = lets.iter().flat_map(|e| &e.fix.as_ref().unwrap().edits).cloned().collect();
    edits.sort_by_key(|e| e.span.start);
    let Some(found) = check(edited(&edits, sources)) else { return false };
    let places = values(&edits, sources);
    // `const size = 3` only lacks the type of its number, and that has an edit of its own.
    let is_small = |e: &CheckError| {
        e.code == "annotation-needed" && e.fix.as_ref().is_some_and(|fix| fix.applies == Applies::Machine)
    };
    // Other errors of this step hide what the next one finds.
    let is_known = all == lets.len() || found.errors.iter().all(is_small);

    for error in &mut lets {
        let Some(fix) = error.fix.as_mut() else { continue };
        let own = edits.iter().zip(&places).filter(|(e, _)| fix.edits.iter().any(|own| own.span == e.span));
        let own: Vec<&Span> = own.map(|(_, place)| place).collect();
        let is_in = |at: &Span| own.iter().any(|place| place.contains(&at.start));
        let about: Vec<&CheckError> =
            found.errors.iter().filter(|e| is_in(&e.span) || e.notes.iter().any(|(at, _)| is_in(at))).collect();

        if !is_known || !about.iter().all(|e| is_small(e)) {
            error.fix = None;
            continue;
        }

        // The type of a number can be another one than its edit would write.
        if about.is_empty() {
            fix.applies = Applies::Machine;
        }

        fix.edits.truncate(1);
    }

    true
}

/// Where the edited lines are in the edited program, each with the indented ones below it.
fn values(edits: &[Edit], sources: &Sources) -> Vec<Span> {
    let whole = sources.whole();
    let mut grown = 0;
    let mut places = Vec::new();

    for edit in edits {
        let rest = &whole[edit.span.start..];
        let is_end = |at: &usize| !rest[at + 1..].starts_with([' ', '\n']);
        let len = rest.match_indices('\n').map(|(at, _)| at).find(is_end).unwrap_or(rest.len());
        let start = edit.span.start + grown;
        grown += edit.new.len() - edit.span.len();
        places.push(start..edit.span.start + len + grown);
    }

    places
}
