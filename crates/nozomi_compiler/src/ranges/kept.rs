//! Puts a lazy chain that a name keeps where it is used:
//!
//! ```text
//! let big = xs.lazy.map double     // is as fast as `xs.map double |> .sum`, because
//! print big.sum                    // all that is known about a whole chain is known here too
//! ```
//!
//! The ownership check has made sure that nothing changes what the steps borrow until then. The
//! chain stays where it is if making it does more than to borrow, or if it is used in a closure.
//! It also does if a variable gets another borrow until then, as after `xs = &others`: the steps
//! stay with the earlier one.

use super::*;

/// Each use gets the steps once more.
const MOST_USES: usize = 4;

pub(super) fn join(body: &mut Expr) {
    if !has_kept(body) {
        return;
    }

    let mut names = Names::default();
    names.read(body, false);
    in_blocks(body, &names);
}

fn has_kept(e: &mut Expr) -> bool {
    let mut found = matches!(e.kind, Kind::Std("lazy.kept", _));
    e.parts(&mut |x| found = found || has_kept(x));
    found
}

fn in_blocks(e: &mut Expr, names: &Names) {
    let mut at = 0;

    while let Kind::Block(stmts, _) = &e.kind {
        let Some(s) = stmts.get(at) else { break };
        at += 1;

        let Some((name, chain)) = kept(s, names).map(|(name, chain)| (name.to_string(), chain.clone())) else {
            continue;
        };

        if (1..=MOST_USES).contains(&count(e, &name, true)) && count(e, &name, false) == count(e, &name, true) {
            if gets_another_borrow(e, at, &name, &chain) {
                continue;
            }

            at -= 1;
            let Kind::Block(stmts, _) = &mut e.kind else { unreachable!("it is still a block") };
            stmts.remove(at);
            put(e, &name, &chain);
        }
    }

    e.parts(&mut |x| in_blocks(x, names));
}

/// Does a variable that the steps read change before the last use of `name`? That is after the
/// first `at` statements of this block.
fn gets_another_borrow(block: &Expr, at: usize, name: &str, steps: &Expr) -> bool {
    let Kind::Block(stmts, last) = &block.kind else { return false };
    let part = |stmts: &[Stmt], last: Option<Box<Expr>>| Expr {
        kind: Kind::Block(stmts.to_vec(), last),
        ty: Ty::Unit,
        span: block.span.clone(),
    };
    let is_used = |stmts: &[Stmt], last| count(&mut part(stmts, last), name, true) > 0;

    let mut until_then = if is_used(&[], last.clone()) {
        part(&stmts[at..], last.clone())
    } else {
        let used = stmts[at..].iter().rposition(|s| is_used(std::slice::from_ref(s), None));
        part(&stmts[at..at + used.map_or(0, |i| i + 1)], None)
    };

    let mut read = HashSet::new();
    each_local(&mut steps.clone(), &mut |name, _| {
        read.insert(name.to_string());
    });
    changes_one(&mut until_then, &read)
}

/// Is one of these variables changed here, or something that it leads to?
fn changes_one(e: &mut Expr, names: &HashSet<String>) -> bool {
    let is_one = |place: &Expr| {
        let mut root = place;

        while let Kind::Index(of, _) | Kind::Field(of, _) | Kind::Deref(of) = &root.kind {
            root = of;
        }

        matches!(&root.kind, Kind::Local(name) if names.contains(name))
    };
    let mut found = match &e.kind {
        Kind::RefMut(place) => is_one(place),
        Kind::Block(stmts, _) => stmts.iter().any(|s| match s {
            Stmt::Assign(place, _) | Stmt::Update(place, ..) => is_one(place),
            _ => false,
        }),
        _ => false,
    };
    e.parts(&mut |x| found = found || changes_one(x, names));
    found
}

/// `let big = …`, if the steps can be made later too.
fn kept<'e>(s: &'e Stmt, names: &Names) -> Option<(&'e str, &'e Expr)> {
    let Stmt::Let { pat: Pat::Bind(name, ..), value, else_: None } = s else { return None };
    let Kind::Std("lazy.kept", xs) = &value.kind else { return None };
    can_wait(&xs[0], names).then_some((name, &xs[0]))
}

/// Is it the same, whenever it is made?
pub(super) fn can_wait(e: &Expr, names: &Names) -> bool {
    match &e.kind {
        Kind::Int(_) | Kind::Closure { moves: false, .. } => true,
        Kind::Closure { params, body, moves: true } => takes_copies(params, &mut body.clone(), names),
        Kind::Local(name) => !names.assigned.contains(name) && !names.shared.contains(name),
        Kind::Copy(x) => can_wait(x, names),
        Kind::Ref(place) => is_place(place),
        Kind::Range(a, b, _) => can_wait(a, names) && can_wait(b, names),
        // These stop the program at once if the number is 0.
        Kind::Std("steps.step_by" | "steps.chunks" | "steps.windows" | "steps.chunks_of" | "steps.windows_of", xs) => {
            let is_number = |x: &Expr| matches!(&x.kind, Kind::Int(n) if n.to_string() != "0");
            xs.iter().skip(1).all(is_number) && can_wait(&xs[0], names)
        }
        Kind::Std("items.range" | "items.copied" | "items.borrowed", xs) => can_wait(&xs[0], names),
        // It takes a value of the program, which has a time to end.
        Kind::Std("steps.next", _) => false,
        Kind::Std(name, xs) => name.starts_with("steps.") && xs.iter().all(|x| can_wait(x, names)),
        _ => false,
    }
}

/// Does this `move fun` only take copies of what stays the same?
fn takes_copies(params: &[(String, Ty)], body: &mut Expr, names: &Names) -> bool {
    let mut own: HashSet<String> = params.iter().map(|p| p.0.clone()).collect();
    joined::binders(body, &mut |name| {
        own.insert(name.clone());
    });
    let mut is_good = true;
    each_local(body, &mut |name, ty| {
        let is_copy = matches!(ty, Ty::Int(_) | Ty::Float(_) | Ty::Bool | Ty::Char | Ty::Ref(_));
        is_good &= own.contains(name) || is_copy && !names.assigned.contains(name) && !names.shared.contains(name);
    });
    is_good
}
pub(super) fn each_local(e: &mut Expr, f: &mut dyn FnMut(&str, &Ty)) {
    if let Kind::Local(name) = &e.kind {
        f(name, &e.ty);
    }

    e.parts(&mut |x| each_local(x, f));
}

pub(super) fn is_place(e: &Expr) -> bool {
    match &e.kind {
        Kind::Local(_) => true,
        Kind::Field(x, _) | Kind::Deref(x) => is_place(x),
        _ => false,
    }
}

/// Puts the steps where `name` or a copy of it is.
fn put(e: &mut Expr, name: &str, steps: &Expr) {
    match &e.kind {
        Kind::Std("steps.of_lazy", xs) if is_name(&xs[0], name) => *e = steps.clone(),
        _ if is_name(e, name) => e.kind = Kind::Std("lazy.kept", vec![steps.clone()]),
        _ => e.parts(&mut |x| put(x, name, steps)),
    }
}

/// The variable itself, or a copy of it.
pub(super) fn is_name(e: &Expr, name: &str) -> bool {
    match &e.kind {
        Kind::Local(n) => n == name,
        Kind::Move(x) | Kind::Ref(x) => is_name(x, name),
        Kind::Std("clone", xs) => is_name(&xs[0], name),
        _ => false,
    }
}

pub(super) fn count(e: &mut Expr, name: &str, in_closures: bool) -> usize {
    if !in_closures && matches!(e.kind, Kind::Closure { .. } | Kind::Scope(..)) {
        return 0;
    }

    let mut uses = usize::from(matches!(&e.kind, Kind::Local(n) if n == name));
    e.parts(&mut |x| uses += count(x, name, in_closures));
    uses
}
