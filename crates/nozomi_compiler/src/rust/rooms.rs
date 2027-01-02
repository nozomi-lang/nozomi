//! Loops that push once each round.
//!
//! ```text
//! for n in numbers
//!   out.push (n * 2)
//! ```
//!
//! The number of rounds is known before the first one, so `out` gets the memory for all of them
//! at once. Then a push has no test whether there is room, and LLVM can work on several items at
//! a time. See `nz::Room`.
//!
//! `out.extend (numbers.map (_ * 2))` and `numbers.map (_ * 2)` alone have a known number of
//! items too: see `nz::vector_extend_counted`.

use super::{may_leave, Printer};
use crate::core::{Expr, Iter, Kind, Pat, Stmt, Ty};
use std::fmt::Write;

/// What each round pushes to, as `vector_push` gets it: `&mut out` or `&mut self.items`.
/// Nothing else in the loop has to do with these variables, and they are there before it.
pub(super) fn find<'e>(pat: &'e Pat, iter: &Iter, body: &'e Expr) -> Vec<&'e Expr> {
    let (mut found, mut made) = (Vec::new(), vec![pat]);

    if !has_known_rounds(iter) {
        return found;
    }

    pushes(body, &mut found, &mut made);

    if found.is_empty() || may_leave(&mut body.clone()) {
        return Vec::new();
    }

    let mut iter = iter.clone();
    found.retain(|place| {
        let name = variable(place).expect("`pushes` looks for it");
        let mut uses = count(&mut body.clone(), name);

        if let Iter::Items(x) = &mut iter {
            uses += count(x, name);
        }

        uses == 1 && !made.iter().any(|pat| binds(pat, name))
    });
    found
}

impl Printer<'_> {
    /// Declares a `nz::Room` for each of these places, before a loop over `rounds`.
    pub(super) fn rooms_for(&mut self, places: &[&Expr], rounds: &str) {
        for place in places {
            let room = self.fresh("room_");
            put!(self, "let mut {room} = nz::Room::new(");
            self.expr(place);
            put!(self, ", &{rounds});\n");
            self.rooms.push((variable(place).expect("`find` looks for it").into(), room));
        }
    }

    pub(super) fn push_with_room(&mut self, name: &str, given: &[Expr]) -> bool {
        let ("vector_push", [place, item]) = (name, given) else { return false };
        let room = variable(place).and_then(|name| self.rooms.iter().find(|(of, _)| of == name));
        let Some((_, room)) = room.cloned() else { return false };
        let item = self.early(None, std::iter::once(item));
        put!(self, "{room}.push({item}) }}");
        true
    }
}

/// For all others, `nz::Rounds` has no `impl`.
fn has_known_rounds(iter: &Iter) -> bool {
    match iter {
        Iter::Range(a, ..) => matches!(a.ty, Ty::Int(_)),
        Iter::Items(x) => match (&x.ty, x.ty.strip()) {
            (Ty::Ref(_) | Ty::RefMut(_), Ty::Vector(_)) => true,
            (Ty::Vector(_), _) => matches!(x.kind, Kind::Vector(_) | Kind::Move(_)),
            _ => false,
        },
        _ => false,
    }
}

/// Is it known how many items these steps give, before the first one? `nz::Rounds` has an `impl`
/// for exactly these.
pub(super) fn is_counted(steps: &Expr) -> bool {
    match &steps.kind {
        Kind::Std("items.range" | "items.copied" | "items.borrowed", _) => true,
        Kind::Std("items.owned", xs) => matches!(xs[0].ty, Ty::Vector(_)),
        Kind::Std("steps.chunks_of" | "steps.windows_of", _) => true,
        Kind::Std(
            "steps.map"
            | "steps.enumerate"
            | "steps.reversed"
            | "steps.take"
            | "steps.scan"
            | "steps.inspect"
            | "steps.inspect_copied",
            xs,
        ) => is_counted(&xs[0]),
        Kind::Std("steps.skip", xs) => is_counted(&xs[0]) && !can_be_too_long(&xs[0]),
        Kind::Std("steps.zip" | "steps.zip_in_turn" | "steps.chain", xs) => xs.iter().all(is_counted),
        _ => false,
    }
}

/// Can these steps give more items than a `usize` counts? They say that they give as many as that,
/// so after a `skip` they would say too few, and the others had no room.
fn can_be_too_long(steps: &Expr) -> bool {
    match &steps.kind {
        Kind::Std("items.range", xs) => {
            matches!(xs[0].ty.strip(), Ty::Range(of) if matches!(**of, Ty::Int("i128" | "u128")))
        }
        Kind::Std("steps.chain", _) => true,
        Kind::Std(_, xs) => xs.iter().any(can_be_too_long),
        _ => false,
    }
}

/// The pushes that every round comes to, and what makes the variables next to them.
fn pushes<'e>(e: &'e Expr, found: &mut Vec<&'e Expr>, made: &mut Vec<&'e Pat>) {
    match &e.kind {
        Kind::Block(stmts, last) => {
            for stmt in stmts {
                match stmt {
                    Stmt::Let { pat, .. } => made.push(pat),
                    Stmt::Expr(x) => pushes(x, found, made),
                    _ => {}
                }
            }

            if let Some(x) = last {
                pushes(x, found, made);
            }
        }
        Kind::Call(name, given) if name == "vector_push" && variable(&given[0]).is_some() => found.push(&given[0]),
        _ => {}
    }
}

fn binds(pat: &Pat, name: &str) -> bool {
    let any = |pats: &[Pat]| pats.iter().any(|p| binds(p, name));

    match pat {
        Pat::Bind(n, ..) => n == name,
        Pat::Tuple(_, pats) | Pat::Variant(_, _, pats) | Pat::Or(pats) => any(pats),
        Pat::Struct(_, fields) => fields.iter().any(|(_, p)| binds(p, name)),
        Pat::Slice { before, rest, after, .. } => {
            any(before) || any(after) || rest.as_ref().is_some_and(|p| binds(p, name))
        }
        Pat::Deref(_, p) | Pat::Rust(_, p) => binds(p, name),
        Pat::As(a, b) => binds(a, name) || binds(b, name),
        Pat::Wild | Pat::Bool(_) | Pat::Int(_) | Pat::Char(_) | Pat::Range(..) | Pat::Str(_) => false,
    }
}

/// The variable that a place is a part of. An index could be another one in each round.
pub(super) fn variable(place: &Expr) -> Option<&str> {
    match &place.kind {
        Kind::Local(name) => Some(name),
        Kind::Field(x, _) | Kind::Deref(x) | Kind::RefMut(x) => variable(x),
        _ => None,
    }
}

fn count(e: &mut Expr, name: &str) -> usize {
    let mut uses = usize::from(matches!(&e.kind, Kind::Local(n) if n == name));
    e.parts(&mut |x| uses += count(x, name));
    uses
}
