//! Reads a list of constants where it is, instead of making a new Vector for each use:
//!
//! ```text
//! const LETTERS: Vector<char> = ['A', 'C', 'T', 'G']
//!
//! LETTERS[i]        // one item of a list in the program itself
//! length LETTERS    // the same list, for a function that borrows it
//! ```
//!
//! Only a use that needs a Vector of its own still makes one. This comes before the ownership
//! check, which knows that a borrow of a constant never ends. So a program can keep the text in
//! `NAMES[1]`, `OP.name` or `for name in NAMES`.

use crate::core::{has_any_part, Expr, Iter, Kind, Pat, Program, Stmt, Ty, TypeKind};
use crate::lower::whole;
use crate::math::int_neg;
use nozomi_syntax::table::{HashSet, New};

/// A `&Vector` of a list that is in the program itself.
pub const LENT: &str = "constant.list";
/// A `&` of a struct, a tuple or a variant that is in the program itself.
pub const VALUE: &str = "constant.value";
/// An item of one, for someone who keeps it. Its texts still point into the program.
pub const COPIED: &str = "constant.item";

/// The value of a constant that only the running program can work out, and which one that is. The
/// engine of `nozomi run` makes it once. `nozomi build` has none of these yet.
pub const KEPT: &str = "constant.kept";

pub fn lend(program: &mut Program) {
    let mut fns = std::mem::take(&mut program.fns);
    fns.iter_mut().for_each(|f| in_code(&mut f.body, program));
    program.fns = fns;
}

/// Why a call of this can't be in a `const`.
pub fn cannot_use(function: &str) -> String {
    format!("a `const` can't use the function `{function}`")
}
/// What to write for a `const` in a function whose value isn't constant.
pub fn let_instead(name: &str) -> String {
    format!("write `let {name} = …`: a `const` is known before the program runs")
}
pub const DO_IN_MAIN: &str = "do it in `main` and pass the value along";
/// Nothing that the whole program shares is made at its first use.
pub const MAKE_IN_MAIN: &str = "make it in `main` and pass it along";
pub const NOT_CONST: &str = "Rust doesn't mark it as `const`, so only a running program can call it";

fn in_code(e: &mut Expr, program: &Program) {
    #[cfg(test)]
    CONSTANT_STEPS.set(CONSTANT_STEPS.get() + 1);

    // `1 << 15`: a division by it needs no check, as by a plain number.
    // Fold arithmetic bottom-up so a non-constant spine like `x + 1 + ... + 1` is O(N).
    if let Kind::Arith(op, a, b, _) = &mut e.kind {
        in_code(a, program);
        in_code(b, program);

        if let Some(number) = whole(*op, a, b) {
            e.kind = Kind::Int(number);
        }

        return;
    }

    if let Kind::Ref(x) = &mut e.kind {
        if let Some(item) = item(x, program) {
            **x = item;
        } else if let Some(lent) = list(x, program).or_else(|| value(x, program)) {
            *e = lent;
            return;
        }
    } else if let Some(item) = item(e, program) {
        *e = own(item, program);
    }

    // `rustc` works this out from the numbers and texts in it.
    if matches!(&e.kind, Kind::Rust(f, _) if f.is_constant) {
        return;
    }

    if let Kind::Block(stmts, _) = &mut e.kind {
        stmts.iter_mut().for_each(|s| in_loop(s, program));
    }

    e.parts(&mut |x| in_code(x, program));
}

/// `for row in ROWS` needs memory for each `row`, unless it only reads them. Then a `row` can
/// also be kept.
fn in_loop(s: &mut Stmt, program: &Program) {
    let Stmt::For { par: false, pat, iter: Iter::Items(items), body } = s else { return };
    let mut names = HashSet::new();
    let mut lent = pat.clone();

    if !lend_names(&mut lent, program, &mut names) || !only_reads(body, &names) {
        return;
    }

    if names.is_empty() && !has_list(&items.ty, program) {
        return;
    }

    if let Some(list) = list(items, program) {
        (*items, *pat) = (list, lent);
        read_behind(body, &names);
    }
}

/// Is a Vector in the items of this one?
fn has_list(ty: &Ty, program: &Program) -> bool {
    let is_list = |t: &Ty| matches!(t, Ty::Vector(_));
    matches!(ty, Ty::Vector(item) if has_any_part(program, item, &is_list, &mut vec![]))
}

/// Makes the names of a pattern borrows, or copies of what can be copied. False for a pattern
/// that isn't only names.
fn lend_names(pat: &mut Pat, program: &Program, names: &mut HashSet<String>) -> bool {
    match pat {
        Pat::Wild => true,
        Pat::Bind(_, ty, copies) if is_copy(ty, program) => {
            *copies = true;
            true
        }
        Pat::Bind(name, ty, _) => {
            *ty = ty.clone().by_ref();
            names.insert(name.clone())
        }
        Pat::Tuple(_, parts) => parts.iter_mut().all(|p| lend_names(p, program, names)),
        _ => false,
    }
}

/// Is each use of these names a borrow or a copy?
fn only_reads(e: &mut Expr, names: &HashSet<String>) -> bool {
    match &mut e.kind {
        Kind::Local(name) => return !names.contains(name),
        Kind::Ref(place) | Kind::Copy(place) => return only_reads_at(place, names),
        Kind::Closure { moves: true, .. } => return false,
        _ => {}
    }

    let mut reads = true;
    e.parts(&mut |x| reads &= only_reads(x, names));
    reads
}

/// The same for a place that is borrowed or copied.
fn only_reads_at(place: &mut Expr, names: &HashSet<String>) -> bool {
    match &mut place.kind {
        Kind::Local(_) => true,
        Kind::Field(x, _) => only_reads_at(x, names),
        Kind::Index(x, i) => only_reads_at(x, names) && only_reads(i, names),
        _ => only_reads(place, names),
    }
}

fn read_behind(e: &mut Expr, names: &HashSet<String>) {
    if matches!(&e.kind, Kind::Local(name) if names.contains(name)) {
        let borrow = Expr { ty: e.ty.clone().by_ref(), ..e.clone() };
        e.kind = Kind::Deref(Box::new(borrow));
    } else {
        e.parts(&mut |x| read_behind(x, names));
    }
}

/// `LETTERS[i]`, `ROWS[i][j]` or `POINTS[i].x`, as a place in the list. Until here, it takes the
/// item out of a new Vector.
fn item(e: &Expr, program: &Program) -> Option<Expr> {
    match &e.kind {
        Kind::Std("vector.remove", xs) if e.span == xs[1].span => {
            let Kind::RefMut(from) = &xs[0].kind else { return None };
            let from = item(from, program).or_else(|| {
                let list = list(from, program)?;
                Some(Expr { ty: from.ty.clone(), span: from.span.clone(), kind: Kind::Deref(Box::new(list)) })
            })?;
            let kind = Kind::Index(Box::new(from), Box::new(xs[1].clone()));
            Some(Expr { kind, ty: e.ty.clone(), span: xs[0].span.clone() })
        }
        Kind::Field(of, name) => Some(Expr {
            kind: Kind::Field(Box::new(item(of, program).or_else(|| there(value(of, program)?))?), name.clone()),
            ty: e.ty.clone(),
            span: e.span.clone(),
        }),
        _ => None,
    }
}

/// What a borrow leads to.
fn there(borrow: Expr) -> Option<Expr> {
    let Ty::Ref(ty) = &borrow.ty else { return None };
    Some(Expr { ty: (**ty).clone(), span: borrow.span.clone(), kind: Kind::Deref(Box::new(borrow)) })
}

/// The value at this place, for someone who keeps it.
fn own(place: Expr, program: &Program) -> Expr {
    let (ty, span) = (place.ty.clone(), place.span.clone());

    if is_copy(&ty, program) {
        return Expr { kind: Kind::Copy(Box::new(place)), ty, span };
    }

    let has_list = has_any_part(program, &ty, &|t| matches!(t, Ty::Vector(_)), &mut vec![]);
    let borrow = Expr { kind: Kind::Ref(Box::new(place)), ty: ty.clone().by_ref(), span: span.clone() };
    Expr { kind: Kind::Std(if has_list { "clone" } else { COPIED }, vec![borrow]), ty, span }
}

pub fn is_copy(ty: &Ty, program: &Program) -> bool {
    match ty {
        Ty::Unit | Ty::Bool | Ty::Char | Ty::Int(_) | Ty::Float(_) | Ty::Ref(_) => true,
        Ty::Option(t) => is_copy(t, program),
        Ty::Tuple(ts) => ts.iter().all(|t| is_copy(t, program)),
        Ty::Named(..) => program.types.get(ty).is_some_and(|t| t.copy),
        _ => false,
    }
}

fn list(e: &Expr, program: &Program) -> Option<Expr> {
    if !matches!(&e.kind, Kind::Vector(xs) if !xs.is_empty()) || has_any_part(program, &e.ty, &is_open, &mut vec![]) {
        return None;
    }

    let value = constant(e, program)?;
    Some(Expr { kind: Kind::Std(LENT, vec![value]), ty: e.ty.clone().by_ref(), span: e.span.clone() })
}

/// A borrow of a constant that isn't a list.
fn value(e: &Expr, program: &Program) -> Option<Expr> {
    let has_parts = matches!(&e.kind, Kind::Struct(_) | Kind::Tuple(_) | Kind::Variant(..));

    if !(has_parts || is_of_rust(e)) || has_any_part(program, &e.ty, &is_open, &mut vec![]) {
        return None;
    }

    let value = constant(e, program)?;
    Some(Expr { kind: Kind::Std(VALUE, vec![value]), ty: e.ty.clone().by_ref(), span: e.span.clone() })
}

/// Does `rustc` work this out, and is it for Nozomi what it is for Rust?
fn is_of_rust(e: &Expr) -> bool {
    matches!(&e.kind, Kind::Rust(f, _) if f.is_constant && f.ret.is_same())
}

/// Can a value of this type have something that the program itself can't keep, or that changes
/// behind a `&`?
fn is_open(ty: &Ty) -> bool {
    match ty {
        Ty::Unit | Ty::Bool | Ty::Char | Ty::Int(_) | Ty::Float(_) | Ty::Str => false,
        Ty::Vector(_) | Ty::Option(_) | Ty::Tuple(_) | Ty::Named(..) => false,
        Ty::Ref(t) => **t != Ty::Str,
        _ => true,
    }
}

/// The value with nothing left to work out.
fn constant(e: &Expr, program: &Program) -> Option<Expr> {
    #[cfg(test)]
    CONSTANT_STEPS.set(CONSTANT_STEPS.get() + 1);
    let all = |xs: &[Expr]| xs.iter().map(|x| constant(x, program)).collect::<Option<Vec<_>>>();
    let kind = match &e.kind {
        Kind::Unit | Kind::Bool(_) | Kind::Int(_) | Kind::Float(_) | Kind::Char(_) | Kind::Str(_) | Kind::Limit(_) => {
            e.kind.clone()
        }
        Kind::Ref(x) if matches!(x.kind, Kind::Str(_)) => e.kind.clone(),
        Kind::Rust(..) if is_of_rust(e) => e.kind.clone(),
        Kind::Neg(x) => match (constant(x, program)?.kind, &e.ty) {
            (Kind::Int(n), Ty::Int(ty)) => Kind::Int(int_neg(n, ty)?),
            (Kind::Float(n), _) => Kind::Float(-n),
            _ => return None,
        },
        Kind::Arith(op, a, b, _) => Kind::Int(whole(*op, &constant(a, program)?, &constant(b, program)?)?),
        Kind::Vector(xs) => Kind::Vector(all(xs)?),
        Kind::Tuple(xs) => Kind::Tuple(all(xs)?),
        Kind::Variant(name, xs) if is_plain(&e.ty, program) => Kind::Variant(name.clone(), all(xs)?),
        Kind::Struct(fields) if is_plain(&e.ty, program) => {
            let all = fields.iter().map(|(name, x)| Some((name.clone(), constant(x, program)?)));
            Kind::Struct(all.collect::<Option<_>>()?)
        }
        _ => return None,
    };
    Some(Expr { kind, ty: e.ty.clone(), span: e.span.clone() })
}

/// A type without a `drop` or a `clone` that someone could see, and without a box.
fn is_plain(ty: &Ty, program: &Program) -> bool {
    if let Ty::Option(_) = ty {
        return true;
    }

    program.types.get(ty).is_some_and(|t| {
        let has_box = match &t.kind {
            TypeKind::Struct(fields) => fields.iter().any(|f| f.boxed),
            TypeKind::Enum(all) => all.iter().flat_map(|v| &v.fields).any(|f| f.boxed),
        };
        t.drop.is_none() && t.clone.is_none() && !has_box
    })
}

// For each thread, because other tests run at the same time.
#[cfg(test)]
thread_local! {
    static CONSTANT_STEPS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
mod tests {
    use super::CONSTANT_STEPS;

    fn add_chain_program(n: usize) -> String {
        let mut expr = String::from("x");

        for _ in 0..n {
            expr.push_str(" + 1");
        }

        format!("let f (x: i64) : i64 = {expr}\nlet main () = print (f 0)\n")
    }

    fn steps_for(n: usize) -> usize {
        let source = add_chain_program(n);
        CONSTANT_STEPS.set(0);
        crate::build::to_rust("main.nz", &source).unwrap_or_else(|_| panic!("add chain should compile"));
        CONSTANT_STEPS.get()
    }

    #[test]
    fn long_arith_chains_fold_linearly() {
        let base = steps_for(1);
        let small = steps_for(100).saturating_sub(base);
        let large = steps_for(200).saturating_sub(base);
        assert!(small > 0, "the work isn't counted on this thread");
        assert!(
            large <= small * 3 + 10,
            "constant folding grew faster than linear: N=100 took {small} steps, N=200 took {large} steps"
        );
    }
}
