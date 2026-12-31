//! For tests: builds that say when a proof is wrong.
//!
//! A check that was left out wrongly only shows if a number that is too large gets there. With
//! `Proofs::Claimed`, a program looks at each number that `ranges.rs` knows something about, and
//! stops where that isn't true: `nz::claimed(i, 0, 7, "main.nz:3:5")`.

use super::*;
use std::sync::atomic::{AtomicU8, Ordering};

/// What a build does with the proofs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Proofs {
    /// It leaves out the checks that nothing needs.
    Used,
    /// It makes none, so all checks stay.
    Left,
    /// It checks what they say about each number.
    Claimed,
}

static PROOFS: AtomicU8 = AtomicU8::new(0);

pub(super) fn proofs() -> Proofs {
    match PROOFS.load(Ordering::Relaxed) {
        0 => Proofs::Used,
        1 => Proofs::Left,
        _ => Proofs::Claimed,
    }
}

/// For all builds from here on.
pub fn set_proofs(to: Proofs) {
    PROOFS.store(to as u8, Ordering::Relaxed);
}

/// What the expression at this address is, which stays where it is until all is read.
#[derive(Default)]
pub(super) struct Claims(HashMap<*const Expr, Range>);

impl Claims {
    pub(super) fn add(&mut self, e: &Expr, found: Option<Range>) {
        match found.filter(|r| Some(*r) != range_of(&e.ty)) {
            Some(range) => drop(self.0.insert(e, range)),
            None => drop(self.0.remove(&(e as *const Expr))),
        }
    }
}

/// Puts a check around each number that something is known about.
pub(super) fn write(program: &mut Program, names: &[Names], empty: &HashSet<Ty>, others: &Others) {
    for (f, names) in program.fns.iter_mut().zip(names) {
        // The functions of the library are the same in each program.
        if f.written.is_none() {
            continue;
        }

        let mut p = Prover::new(names, empty, others);
        p.claims = Some(Claims::default());
        let mut st = State::default();
        p.params(&f.name, &f.params, &mut st);
        p.value(&mut f.body, &mut st);
        put(&mut f.body, &p.claims.take().unwrap_or_default());
    }
}

fn put(e: &mut Expr, claims: &Claims) {
    let claim = claims.0.get(&(e as *const Expr)).copied();
    e.parts(&mut |x| put(x, claims));

    let is_value = match &e.kind {
        Kind::Copy(_) | Kind::Arith(..) | Kind::Neg(_) | Kind::Call(..) => true,
        Kind::Std(name, _) => name.starts_with("int.") || name.starts_with("option.unwrap"),
        _ => false,
    };

    let Some((least, most)) = claim.filter(|_| is_value && matches!(e.ty, Ty::Int(_))) else { return };
    let (ty, span) = (e.ty.clone(), e.span.clone());
    let end = |n: i128| Expr { kind: Kind::Int(n.into()), ty: ty.clone(), span: span.clone() };
    let ends = [end(least), end(most)];
    let value = std::mem::replace(e, end(0));
    *e = Expr {
        kind: Kind::Std("int.claimed", [vec![value], ends.into()].concat()),
        ty: ty.clone(),
        span: span.clone(),
    };
}
