//! `a | b` of other languages is `a || b` for two bools. Between two numbers it is right too, but who
//! writes that can mean something else, so `nozomi fix` only writes it where both are bools.

use super::tried::{edited, Edited, Found, Step};
use super::{Applies, Edit, Fix};
use crate::check::CheckError;
use crate::link::Sources;

/// Only right if both sides are bools.
const BOTH_BOOLS: &str = "&& true || true &&";

/// Keeps the edits of a `|` if the program is right with them, and takes them away otherwise. Were
/// there any?
pub(crate) fn settle_bars(
    errors: &mut [CheckError],
    sources: &Sources,
    check: &dyn Fn(Edited) -> Option<Found>,
) -> bool {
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
