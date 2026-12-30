//! Finds the loops that only add to one number, which the program can do in blocks:
//!
//! ```text
//! for x in xs                 // sum = nz::add_all(sum, xs, |x| if x > 0 { x } else { 0 })
//!   if x > 0 then sum += x
//! ```
//!
//! With a check after each `+`, a processor can only add one number at a time. `add_all` in
//! `runtime.rs` checks a block of them at once. If the sum might get too large inside of a block,
//! it adds those one by one, and stops at the same item, with the same error, as the loop does.
//!
//! So it may work out an item twice, and items after the one where the sum gets too large. Nobody
//! can see that if an item does nothing but read, and never stops the program: `is_simple`.

use super::*;
use crate::ast::Span;

/// More bits than a small type has are needed to add up a block of them.
const FEWEST_BITS: i128 = 1 << 30;

pub(super) fn find(e: &mut Expr, names: &Names) {
    e.parts(&mut |x| find(x, names));

    match &mut e.kind {
        Kind::Block(stmts, _) => stmts.iter_mut().for_each(|s| in_loop(s, names)),
        Kind::Std("items.sum", _) => in_chain(e),
        Kind::Std("items.fold", _) => in_fold(e),
        _ => {}
    }
}

fn in_loop(s: &mut Stmt, names: &Names) {
    let Stmt::For { par: false, pat: Pat::Bind(name, ty, copies), iter, body } = s else { return };
    let Some((sum, span, item)) = added(body) else { return };
    let Kind::Local(of) = &sum.kind else { return };

    if names.shared.contains(of) || !can_add(&sum.ty) || !is_simple(&item, of) {
        return;
    }

    let (items, param) = match iter {
        Iter::Items(x) => match &x.ty {
            Ty::Ref(list) => match &**list {
                Ty::Vector(t) => (x.clone(), Ty::Ref(t.clone())),
                _ => return,
            },
            _ => return,
        },
        Iter::Range(a, b, inclusive) if range_of(&a.ty).is_some() => {
            let (ty, span) = (a.ty.clone(), a.span.clone());
            let range = Kind::Range(Box::new(a.clone()), Box::new(b.clone()), *inclusive);
            (Expr { kind: range, ty: Ty::Range(Box::new(ty.clone())), span }, ty)
        }
        _ => return,
    };

    let mut before = Names::default();
    before.read(&mut items.clone(), false);

    if before.assigned.contains(of) {
        return;
    }

    let item = with(name, ty, *copies, param, item);
    let start = Expr { kind: Kind::Copy(Box::new(sum.clone())), ty: sum.ty.clone(), span: span.clone() };
    let whole = add_all(start, items, item, span);
    *s = Stmt::Assign(sum, whole);
}

/// `xs.iter.map f |> .sum`
fn in_chain(e: &mut Expr) {
    let Kind::Std(_, xs) = &e.kind else { return };

    if !can_add(&e.ty) {
        return;
    }

    let Some(lists) = steps(&xs[0]) else { return };

    // The second list is only looked up when the first one is added.
    if lists[1..].iter().any(|(items, _)| !is_simple(items, "")) {
        return;
    }

    let start = Expr { kind: Kind::Int(0.into()), ty: e.ty.clone(), span: e.span.clone() };
    *e = lists.into_iter().fold(start, |sum, (items, item)| add_all(sum, items, item, e.span.clone()));
}

/// `xs.fold 0 (+)`, or with any function that adds something to what it gets first.
fn in_fold(e: &mut Expr) {
    let Kind::Std(_, xs) = &e.kind else { return };
    let [chain, start, f] = xs.as_slice() else { return };
    let Kind::Closure { params, body, .. } = &f.kind else { return };
    let [(sum, _), (name, ty)] = params.as_slice() else { return };

    if !can_add(&e.ty) || !is_simple(start, "") {
        return;
    }

    let Some((span, item)) = added_to(body, &mut vec![sum.clone()]) else { return };
    let Some(lists) = steps(chain) else { return };

    // The first list comes before the start, and might change what that reads.
    let from = usize::from(matches!(start.kind, Kind::Int(_)));

    if lists[from..].iter().any(|(items, _)| !is_simple(items, "")) {
        return;
    }

    let add = |sum: Expr, (items, before)| {
        let item = and_then(before, name, ty, &item)?;
        Some(add_all(sum, items, item, span.clone()))
    };

    if let Some(whole) = lists.into_iter().try_fold(start.clone(), add) {
        *e = whole;
    }
}

/// What `body` adds to the first of `sums`, and where it does that. All of them are names for it.
fn added_to(body: &Expr, sums: &mut Vec<String>) -> Option<(Span, Expr)> {
    let is_sum = |e: &Expr, sums: &[String]| {
        let e = if let Kind::Copy(x) | Kind::Move(x) = &e.kind { x } else { e };
        matches!(&e.kind, Kind::Local(name) if sums.contains(name))
    };
    let reads = |e: &Expr, sums: &[String]| sums.iter().any(|sum| !is_simple(e, sum));

    match &body.kind {
        Kind::Block(stmts, Some(last)) => {
            let mut lets = Vec::new();

            for s in stmts {
                match s {
                    Stmt::Let { pat: Pat::Bind(name, ..), value, else_: None } if is_sum(value, sums) => {
                        sums.push(name.clone());
                    }
                    Stmt::Let { pat: Pat::Bind(..), value, else_: None } if !reads(value, sums) => lets.push(s.clone()),
                    _ => return None,
                }
            }

            let (span, item) = added_to(last, sums)?;

            if lets.is_empty() {
                return Some((span, item));
            }

            let (ty, at) = (item.ty.clone(), item.span.clone());
            Some((span, Expr { kind: Kind::Block(lets, Some(Box::new(item))), ty, span: at }))
        }
        Kind::Arith(BinOp::Add, a, b, _) => {
            let item = match (is_sum(a, sums), is_sum(b, sums)) {
                (true, false) => b,
                (false, true) => a,
                _ => return None,
            };
            (!reads(item, sums)).then(|| (body.span.clone(), (**item).clone()))
        }
        // One of them adds, and the other one gives the sum as it is.
        Kind::If(test, then, Some(other)) if !reads(test, sums) => {
            let adds_first = is_sum(other, sums);

            if !adds_first && !is_sum(then, sums) {
                return None;
            }

            let (span, item) = added_to(if adds_first { then } else { other }, sums)?;
            let (ty, at) = (item.ty.clone(), item.span.clone());
            let nothing = Box::new(Expr { kind: Kind::Int(0.into()), ty: ty.clone(), span: at.clone() });
            let item = Box::new(item);
            let (then, other) = if adds_first { (item, nothing) } else { (nothing, item) };
            Some((span, Expr { kind: Kind::If(test.clone(), then, Some(other)), ty, span: at }))
        }
        _ => None,
    }
}

/// The lists that a chain goes through, and what its steps make of an item of each.
fn steps(chain: &Expr) -> Option<Vec<(Expr, Expr)>> {
    match &chain.kind {
        Kind::Std("items.copied", xs) => {
            let Ty::Ref(list) = &xs[0].ty else { return None };
            let Ty::Vector(t) = &**list else { return None };
            let local = Expr { kind: Kind::Local("item".to_string()), ty: (**t).clone(), span: chain.span.clone() };
            let copy = Expr { kind: Kind::Copy(Box::new(local)), ty: (**t).clone(), span: chain.span.clone() };
            can_copy(t).then(|| vec![(xs[0].clone(), with("item", t, true, Ty::Ref(t.clone()), copy))])
        }
        Kind::Std("items.borrowed", xs) => {
            let Ty::Ref(list) = &xs[0].ty else { return None };
            let Ty::Vector(t) = &**list else { return None };
            let ty = Ty::Ref(t.clone());
            let local = Expr { kind: Kind::Local("item".to_string()), ty: ty.clone(), span: chain.span.clone() };
            let item = closure(vec![("item".to_string(), ty)], false, local);
            matches!(**t, Ty::Named(..)).then(|| vec![(xs[0].clone(), item)])
        }
        Kind::Std("steps.chain", xs) => Some([steps(&xs[0])?, steps(&xs[1])?].concat()),
        Kind::Std("steps.map", xs) => {
            let lists = steps(&xs[0])?;
            let Kind::Closure { params, body, .. } = &xs[1].kind else { return None };
            let [(name, ty)] = params.as_slice() else { return None };

            if !is_simple(body, "") {
                return None;
            }

            lists.into_iter().map(|(items, before)| Some((items, and_then(before, name, ty, body)?))).collect()
        }
        _ => None,
    }
}

/// `before`, and then `body` with what it gives as `name`.
fn and_then(before: Expr, name: &str, ty: &Ty, body: &Expr) -> Option<Expr> {
    let Kind::Closure { params, body: made, moves } = before.kind else { return None };
    let pat = Pat::Bind(name.to_string(), ty.clone(), false);
    let first_step = Stmt::Let { pat, value: *made, else_: None };
    let kind = Kind::Block(vec![first_step], Some(Box::new(body.clone())));
    Some(closure(params, moves, Expr { kind, ty: body.ty.clone(), span: body.span.clone() }))
}

fn add_all(start: Expr, items: Expr, item: Expr, span: Span) -> Expr {
    let Kind::Closure { body, .. } = &item.kind else { unreachable!("made by `closure`") };
    let (least, most) = size(body).expect("the sum has a range");
    let largest = range_of(&start.ty).expect("the sum has a range").1;
    let size = Kind::Int(most.max(-least).min(largest).into());
    let size = Expr { kind: size, ty: start.ty.clone(), span: span.clone() };
    Expr { ty: start.ty.clone(), kind: Kind::Std("sum.add_all", vec![start, items, item, size]), span }
}

/// `fun name -> body`, for an item that is a `param`.
fn with(name: &str, ty: &Ty, copies: bool, param: Ty, body: Expr) -> Expr {
    if !copies {
        return closure(vec![(name.to_string(), param)], false, body);
    }

    let borrow = format!("{name}_lent");
    let value = Expr { kind: Kind::Local(borrow.clone()), ty: param.clone(), span: body.span.clone() };
    let pat = Pat::Bind(name.to_string(), ty.clone(), true);
    let (ty, span) = (body.ty.clone(), body.span.clone());
    let kind = Kind::Block(vec![Stmt::Let { pat, value, else_: None }], Some(Box::new(body)));
    closure(vec![(borrow, param)], false, Expr { kind, ty, span })
}

pub(super) fn closure(params: Vec<(String, Ty)>, moves: bool, body: Expr) -> Expr {
    let types = params.iter().map(|p| p.1.clone()).collect();
    let (ty, span) = (Ty::Fn(types, Box::new(body.ty.clone())), body.span.clone());
    Expr { kind: Kind::Closure { params, body: Box::new(body), moves }, ty, span }
}

/// The number that `body` adds to, where it does that, and what it adds: 0 when it adds nothing.
fn added(body: &Expr) -> Option<(Expr, Span, Expr)> {
    match &body.kind {
        Kind::Block(stmts, last) => {
            let (lets, (sum, span, item)) = match (stmts.as_slice(), last) {
                (lets, Some(last)) if !matches!(last.kind, Kind::Unit) => (lets, added(last)?),
                ([lets @ .., Stmt::Expr(x)], _) => (lets, added(x)?),
                ([lets @ .., Stmt::Update(sum, BinOp::Add, item, span, false)], _) => {
                    (lets, (sum.clone(), span.clone(), item.clone()))
                }
                _ => return None,
            };

            if lets.is_empty() {
                return Some((sum, span, item));
            }

            let (ty, at) = (item.ty.clone(), item.span.clone());
            let kind = Kind::Block(lets.to_vec(), Some(Box::new(item)));
            Some((sum, span, Expr { kind, ty, span: at }))
        }
        Kind::If(test, then, None) => {
            let (sum, span, item) = added(then)?;
            let (ty, at) = (item.ty.clone(), item.span.clone());
            let nothing = Expr { kind: Kind::Int(0.into()), ty: ty.clone(), span: at.clone() };
            let kind = Kind::If(test.clone(), Box::new(item), Some(Box::new(nothing)));
            Some((sum, span, Expr { kind, ty, span: at }))
        }
        _ => None,
    }
}

fn can_add(ty: &Ty) -> bool {
    matches!(ty, Ty::Int(_)) && range_of(ty).is_some_and(|r| r.1 > FEWEST_BITS)
}

fn can_copy(ty: &Ty) -> bool {
    matches!(ty, Ty::Int(_) | Ty::Float(_) | Ty::Bool | Ty::Char)
}

/// Does it only read, and never stop the program? `sum` is what it may not read.
pub fn is_simple(e: &Expr, sum: &str) -> bool {
    let all = |xs: &[&Expr]| xs.iter().all(|x| is_simple(x, sum));

    match &e.kind {
        Kind::Bool(_) | Kind::Int(_) | Kind::Float(_) | Kind::Char(_) | Kind::Limit(_) => true,
        Kind::Local(name) => name != sum,
        Kind::Copy(x) | Kind::Ref(x) | Kind::Field(x, _) | Kind::Not(x) => is_simple(x, sum),
        Kind::Deref(x) => matches!(x.ty, Ty::Ref(_) | Ty::RefMut(_)) && is_simple(x, sum),
        Kind::Index(list, index) => match &index.kind {
            Kind::Std("index.inside", xs) => all(&[list, &xs[0]]),
            _ => false,
        },
        Kind::Arith(op, a, b, fits) => {
            use BinOp::*;
            let never_stops = match (op, &e.ty) {
                (Add | Sub | Mul | Div, Ty::Float(_)) => true,
                (Add | Sub | Mul | Shl | WrapShl | Shr, Ty::Int(_)) => *fits,
                (WrapAdd | WrapSub | WrapMul | And | Or | Xor, Ty::Int(_)) => true,
                // Not by 0, and not by -1, which has no answer for the least number.
                (Div | Rem, Ty::Int(_)) => matches!(&b.kind, Kind::Int(_)) && size(b).is_some_and(|r| r.0 > 0),
                _ => false,
            };
            never_stops && all(&[a, b])
        }
        Kind::Compare(_, a, b) => can_copy(a.ty.strip()) && all(&[a, b]),
        Kind::And(a, b) | Kind::Or(a, b) => all(&[a, b]),
        Kind::Tuple(xs) => xs.iter().all(|x| is_simple(x, sum)),
        Kind::If(test, then, Some(other)) => all(&[test, then, other]),
        Kind::Std("int.from" | "int.min" | "int.max", xs) => {
            xs.iter().all(|x| can_copy(x.ty.strip()) && is_simple(x, sum))
        }
        Kind::Block(stmts, Some(last)) => {
            let is_let = |s: &Stmt| match s {
                Stmt::Let { pat: Pat::Bind(..), value, else_: None } => is_simple(value, sum),
                _ => false,
            };
            stmts.iter().all(is_let) && is_simple(last, sum)
        }
        _ => false,
    }
}

/// The least and the greatest value of a whole number, from how it is made.
fn size(e: &Expr) -> Option<Range> {
    let any = range_of(&e.ty)?;

    let found = match &e.kind {
        Kind::Int(n) => n.to_string().parse().ok().map(|n| (n, n)),
        Kind::Copy(x) | Kind::Ref(x) | Kind::Deref(x) => size(x),
        Kind::Std("int.from", xs) => size(&xs[0]),
        Kind::Arith(op, a, b, _) => size(a).zip(size(b)).and_then(|(a, b)| arith(*op, a, b)),
        Kind::If(_, a, Some(b)) => size(a).zip(size(b)).map(|(a, b)| (a.0.min(b.0), a.1.max(b.1))),
        Kind::Block(_, Some(last)) => size(last),
        _ => None,
    };

    // A number that wraps around can be any.
    Some(found.filter(|r| within(*r, any)).unwrap_or(any))
}
