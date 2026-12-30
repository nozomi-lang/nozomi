//! The new values that get a new box, though a pattern around them has opened one that they fit
//! into: `nozomi why reuse`. `rust/reuse.rs` finds them.

use super::{text, Found};
use crate::core::{Expr, Function, Kind, Program, Ty};
use crate::link::Sources;
use crate::rust::reuse::{self, Missed, Refusal};

pub(super) fn find(f: &Function, sources: &Sources, program: &Program) -> Vec<Found> {
    let missed = reuse::find(&f.body, program).missed;

    missed
        .into_iter()
        .map(|Missed { value, in_loop, why }| Found {
            sign: "",
            at: value.span.clone(),
            in_loop,
            what: format!("`{}`", text(sources, &value.span)),
            why: reason(why, &value.ty, sources),
        })
        .collect()
}

/// How many new values get the box of an old one.
pub(super) fn count(f: &Function, program: &Program) -> usize {
    reuse::find(&f.body, program).refilled.len()
}

/// Can this place be moved?
fn is_own(place: &Expr) -> bool {
    match &place.kind {
        Kind::Local(_) => true,
        Kind::Field(of, _) => is_own(of),
        _ => false,
    }
}

fn reason(why: Refusal, ty: &Ty, sources: &Sources) -> String {
    match why {
        Refusal::Borrowed(Expr { kind: Kind::Ref(own), .. }) if is_own(own) => {
            let own = text(sources, &own.span);
            format!("`{own}` is only borrowed here: if nothing needs it later, `move {own}` lets its box be used again")
        }
        Refusal::Borrowed(value) => {
            let value = text(sources, &value.span);
            format!("`{value}` is only borrowed here: code that has the value itself could use its box again")
        }
        Refusal::Untouched => "the pattern takes nothing out of the old value, so that one stays as it is".into(),
        Refusal::LeavesFields => {
            "the pattern leaves out fields, and this program can see when they are dropped: with a name for each \
             of them, the box can be used again"
                .into()
        }
        Refusal::Borrows => format!("a `{ty}` has a borrow in it, and that of the new value can last longer"),
        Refusal::Taken(other) => format!("the old value has only one box, and `{}` gets it", text(sources, other)),
        Refusal::Outside => {
            "the box is opened outside of this loop, closure or future, which can run more than once, or later".into()
        }
    }
}
