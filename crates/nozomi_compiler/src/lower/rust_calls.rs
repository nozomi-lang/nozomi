//! Calls of Rust functions, and values of Rust types.
//!
//! An argument has the Nozomi type that fits the Rust parameter best: a
//! borrowed String for a `&str`, a Vector for a `Vec<T>`. `rust/convert.rs`
//! prints the conversions.

use super::calls::{is_made_here, is_method_step, written_fn};
use super::types::builtin_name;
use super::*;
use crate::check::missing_fields;
use crate::ownership::stopping::name_of;
use crate::rust_crates::{
    has_unnamed, is_version_of, near, trait_of_object, Ask, Called, Event, Generic, Handed, Like, Path, RustFn, Text,
    TextAs, ANY_FORM, ANY_LENGTH, EQ, FROM_PARAM, INDEX, INDEX_MUT, INTO_FUTURE, ITEM, LENT_ITEM, MOVED_ITEM, OUTPUT,
    SAID, TO_STRING,
};

pub(crate) fn is_rust(t: &Ty) -> bool {
    matches!(t, Ty::Named(n, _) if n.starts_with("Rust."))
}
/// Is there a Rust type with others in its brackets in this one?
pub(super) fn has_brackets(t: &Ty) -> bool {
    match t {
        Ty::Vector(t) | Ty::Option(t) | Ty::Ref(t) | Ty::RefMut(t) => has_brackets(t),
        Ty::Map(a, b) | Ty::Result(a, b) => has_brackets(a) || has_brackets(b),
        Ty::Tuple(ts) => ts.iter().any(has_brackets),
        Ty::Named(_, ts) => is_rust(t) && !ts.is_empty() || ts.iter().any(has_brackets),
        _ => false,
    }
}

/// Can a value be lent as the other type, whatever is already lent in it?
fn lends_as(from: &Ty, want: &Ty) -> bool {
    match (from, want) {
        (Ty::Ref(from), want) => lends_as(from, want),
        (Ty::Vector(a), Ty::Vector(b)) | (Ty::Option(a), Ty::Option(b)) => lends_as(a, b),
        (Ty::Result(a, x), Ty::Result(b, y)) => lends_as(a, b) && lends_as(x, y),
        (Ty::Tuple(a), Ty::Tuple(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| lends_as(a, b)),
        (from, want) => from == want,
    }
}

pub(super) fn made(path: Path, params: Vec<RustTy>, xs: Vec<Expr>, ret: RustTy, ty: Ty, span: &Span) -> Expr {
    let lends = (0..xs.len()).map(|i| (i, false)).collect();
    let f = RustFn {
        path,
        params,
        ret,
        generics: vec![],
        brackets: vec![],
        is_unsafe: false,
        is_async: false,
        is_value: false,
        is_constant: false,
        lends,
        keeps: vec![],
        to_threads: vec![],
        walks: vec![],
        boxed: vec![],
        lends_inside: vec![],
        lends_after_await: vec![],
        is_static: false,
        keeps_thread: false,
        asks: vec![],
        same: vec![],
        told: Default::default(),
    };
    ex(Kind::Rust(bx(f), xs), ty, span)
}
/// Does this only come back when a future is done, as `block_on` of `futures` does? Nothing else
/// can make an `F::Output`.
fn waits_here(f: &RustFn) -> bool {
    !f.is_async && matches!(&f.ret, RustTy::Assoc(name, _) if name == OUTPUT)
}
/// `[1, 2]` is an array, also in a tuple, and `e` says which lists of a `t` are written out.
fn with_arrays(t: RustTy, e: Option<E>) -> RustTy {
    match (t, e.map(|e| &e.kind)) {
        (RustTy::Vec(t), Some(ExprKind::Array(items))) => RustTy::Array(t, items.len().to_string()),
        (RustTy::Tuple(ts), Some(ExprKind::Tuple(items))) if ts.len() == items.len() => {
            RustTy::Tuple(ts.into_iter().zip(items).map(|(t, e)| with_arrays(t, Some(e))).collect())
        }
        (t, _) => t,
    }
}
/// A list that is written out has a length: `[1, 2]` for a `[u32; N]`,
/// also inside a borrow, slice, `Vec`, or tuple. The checker doesn't see
/// that, so a number in the result must be written.
fn learn_lengths(t: &RustTy, e: E, ret: &RustTy, types: &mut HashMap<String, RustTy>) {
    let e = match &e.kind {
        ExprKind::Ref { expr, .. } => expr,
        _ => e,
    };

    match (t, &e.kind) {
        (RustTy::Ref(_, inner), _) => learn_lengths(inner, e, ret, types),
        (RustTy::Array(inner, len), ExprKind::Array(items)) => {
            let is_open = len.parse::<usize>().is_err() && !ret.mentions(len);

            if is_open && !matches!(types.get(len), Some(RustTy::Number(_))) {
                types.insert(len.clone(), RustTy::Number(items.len().to_string()));
            }

            for item in items {
                learn_lengths(inner, item, ret, types);
            }
        }
        (RustTy::Slice(inner) | RustTy::Vec(inner), ExprKind::Array(items)) => {
            for item in items {
                learn_lengths(inner, item, ret, types);
            }
        }
        (RustTy::Tuple(ts), ExprKind::Tuple(items)) if ts.len() == items.len() => {
            ts.iter().zip(items).for_each(|(t, item)| learn_lengths(t, item, ret, types));
        }
        _ => {}
    }
}
/// In `hash == [1, 2]`, the list says its length. That of a variable is only known when the program
/// runs.
fn learn_length_of_side(t: &RustTy, x: &Expr, def: &FnDef, types: &mut HashMap<String, RustTy>) {
    let is_comparison = def.name.starts_with(&format!("Rust.{EQ}."));
    let (RustTy::Ref(_, inside), true) = (t, is_comparison) else { return };
    let RustTy::Array(_, len) = &**inside else { return };

    if len.parse::<usize>().is_ok() || matches!(types.get(len), Some(RustTy::Number(_))) {
        return;
    }

    let written = match &x.kind {
        Kind::Vector(items) => items.len().to_string(),
        _ => ANY_LENGTH.to_string(),
    };
    types.insert(len.clone(), RustTy::Number(written));
}
/// `let [a, b] = …` says how many a `[T; N]` has, also in a tuple.
fn learn_items(ret: &RustTy, pat: &ast::Pat, types: &mut HashMap<String, RustTy>) {
    match (ret, &pat.kind) {
        (RustTy::Array(_, len), PatKind::Slice { before, rest: None, .. })
            if len.parse::<usize>().is_err() && !matches!(types.get(len), Some(RustTy::Number(_))) =>
        {
            types.insert(len.clone(), RustTy::Number(before.len().to_string()));
        }
        (RustTy::Tuple(ts), PatKind::Tuple(pats)) => {
            ts.iter().zip(pats).for_each(|(t, pat)| learn_items(t, pat, types));
        }
        _ => {}
    }
}
/// A part of a type that keeps it from having a Rust derive.
fn first_without_twin(t: &RustTy, crates: &Crates) -> Option<RustTy> {
    let lacks = match t {
        RustTy::Core(Ty::Error) => false,
        RustTy::Core(_) | RustTy::Ref(..) => true,
        RustTy::Named(n, _) => crates.types.get(n).is_some_and(|t| t.lifetimes > 0),
        _ => false,
    };

    if lacks {
        return Some(t.clone());
    }

    t.parts().into_iter().find_map(|t| first_without_twin(t, crates))
}
/// The result of a call as Rust returns it.
fn raw(f: &RustFn) -> RustFn {
    RustFn { ret: RustTy::Core(Ty::Unit), generics: vec![], ..f.clone() }
}
/// The `Option<impl Iterator>` of a crate, for a step that takes the iterator out of it. That stays
/// as Rust gives it, and `opened` says what it is.
pub(super) fn with_own_iterator(mut x: Expr) -> (Expr, Option<(RustTy, Ty)>) {
    let Kind::Rust(f, _) = &mut x.kind else { return (x, None) };
    let (RustTy::Option(inside) | RustTy::Result(inside, _)) = &mut f.ret else { return (x, None) };
    let (Ty::Option(ty) | Ty::Result(ty, _)) = &mut x.ty else { return (x, None) };

    if !matches!(**inside, RustTy::Iter(_)) || f.is_async {
        return (x, None);
    }

    let own = (std::mem::replace(&mut **inside, RustTy::Core(Ty::Unit)), (**ty).clone());
    f.generics.clear();

    // It can go through a list, also if its items are only numbers.
    if !own.0.holds_borrow() {
        **ty = vector(Ty::Unit.by_ref());
    }

    (x, Some(own))
}
pub(super) fn opened(x: Expr, own: Option<(RustTy, Ty)>) -> Expr {
    let Some((t, ty)) = own else { return x };
    let span = x.span.clone();
    ex(Kind::FromRust(t, bx(x)), ty, &span)
}
/// The items that Rust lends or makes one at a time, and what to loop over.
pub(super) fn lent_items(e: &Expr) -> Option<(Expr, RustTy)> {
    let item = match e.from_rust()? {
        RustTy::Iter(t) => (**t).clone(),
        RustTy::Ref(false, t) => match &**t {
            RustTy::Vec(t) | RustTy::Slice(t) | RustTy::Array(t, _) => RustTy::Ref(false, t.clone()),
            _ => return None,
        },
        _ => return None,
    };

    let x = match &e.kind {
        Kind::Rust(f, xs) => ex(Kind::Rust(bx(raw(f)), xs.clone()), e.ty.clone(), &e.span),
        Kind::FromRust(_, x) => (**x).clone(),
        _ => return None,
    };

    Some((x, item))
}
/// Does the program write a `&` before this argument?
pub(super) fn is_written_lent(a: &Arg) -> bool {
    matches!(a, Arg::Ast(ast::Expr { kind: ExprKind::Ref { mutable: false, .. }, .. }))
}

/// A list that Rust lends, for a parameter that takes it as it is: `&post.lines` for a `&[Line]`.
fn list_of_rust(x: &Expr, param: &RustTy) -> Option<Expr> {
    let RustTy::Ref(false, wanted) = param else { return None };
    let mut e = x;

    while let Kind::Ref(of) | Kind::Deref(of) = &e.kind {
        e = of;
    }

    let RustTy::Ref(false, list) = e.from_rust()? else { return None };

    let is_same = match (&**wanted, &**list) {
        (RustTy::Slice(a), RustTy::Vec(b) | RustTy::Slice(b) | RustTy::Array(b, _)) => a == b,
        (RustTy::Vec(a), RustTy::Vec(b)) => a == b,
        _ => false,
    };
    // Its result would lose its type.
    let is_open = matches!(&e.kind, Kind::Rust(f, _) if !f.generics.is_empty());

    lent_items(e).filter(|_| is_same && !is_open).map(|(x, _)| x)
}
/// Can Rust leave an empty value in its place while this one changes?
fn has_default(t: &RustTy) -> bool {
    match t {
        RustTy::Text(Text::String | Text::PathBuf | Text::OsString) => true,
        RustTy::Vec(_) | RustTy::Map(..) | RustTy::Option(_) | RustTy::Prim(_) | RustTy::Duration(_) => true,
        RustTy::Tuple(ts) => ts.iter().all(has_default),
        _ => false,
    }
}
/// Can Rust call this as often as it likes, without a name for it? A function that this one was
/// given is passed on as `&mut f`.
fn is_ready_function(e: &Expr) -> bool {
    match &e.kind {
        Kind::Closure { .. } => true,
        Kind::Ref(x) | Kind::RefMut(x) => is_place(x),
        Kind::Std("function.store", xs) => is_ready_function(&xs[0]),
        Kind::If(when, a, Some(b)) => {
            let is_seen = matches!(&when.kind, Kind::Copy(x) if is_place(x)) || is_place(when);
            is_seen && is_ready_function(a) && is_ready_function(b)
        }
        _ => is_place(e),
    }
}
/// Does this have a type with a Rust derive in it?
pub(super) fn has_twin(t: &RustTy) -> bool {
    t.any(&|t| matches!(t, RustTy::Twin(_)))
}
/// Slice methods that keep its length, so a change to the copy can be written
/// back into the slice.
fn keeps_length(name: &str) -> bool {
    matches!(name, "swap" | "fill" | "reverse" | "sort" | "sort_by" | "sort_with" | "last_mut")
        || name.starts_with("par_sort")
}
/// A list seen through a borrow holds borrows. This place starts at a variable
/// that owns the list, so its parts are owned too.
fn own_parts(e: &mut Expr) {
    let is_part = is_changed_part(e);

    match &mut e.kind {
        Kind::Index(b, _) if is_part => {
            own_parts(b);
            e.ty = b.ty.strip().clone();
        }
        Kind::Index(b, _) => {
            own_parts(b);

            if let Ty::Vector(t) = b.ty.strip() {
                e.ty = (**t).clone();
            }
        }
        Kind::Field(b, ..) => own_parts(b),
        Kind::Deref(b) => {
            own_parts(b);

            if !matches!(b.ty, Ty::Ref(_) | Ty::RefMut(_)) {
                *e = (**b).clone();
            }
        }
        _ => {}
    }
}
/// What Rust lends here, as it is there, and its type.
fn there_in_rust(x: &Expr) -> Option<(Expr, RustTy)> {
    let RustTy::Ref(false, mut of) = x.from_rust()?.clone() else { return None };

    while let RustTy::Ref(_, behind) = *of {
        of = behind;
    }

    let there = match &x.kind {
        Kind::Rust(f, xs) => Kind::Rust(bx(raw(f)), xs.clone()),
        Kind::FromRust(_, x) => x.kind.clone(),
        _ => return None,
    };
    let there = ex(there, Ty::Ref(bx(Ty::hidden())), &x.span);

    Some((ex(Kind::Deref(bx(there)), Ty::hidden(), &x.span), *of))
}
/// `x` is looked at through a name for a `&mut` of Rust. What changes in it changes there.
fn in_its_place(x: &mut Expr) {
    let Kind::FromRust(RustTy::Ref(is_mut, _), there) = &mut x.kind else { return };
    let Kind::Ref(place) = &there.kind else { return };
    let Kind::Deref(name) = &place.kind else { return };

    if let (Kind::Local(_), Ty::RefMut(_)) = (&name.kind, &name.ty) {
        *is_mut = true;
        x.ty = Ty::RefMut(bx(x.ty.strip().clone()));
    }
}
/// The variable that leads to this place by itself, such as the guard of a lock.
pub(super) fn guard_of(place: &Expr) -> Option<&str> {
    let Kind::Rust(f, xs) = &place.kind else { return None };
    let Kind::RefMut(guard) = &xs.first()?.kind else { return None };
    let Kind::Local(name) = &guard.kind else { return None };
    matches!(&f.path, Path::Method(_, Some(_), by) if by == "deref_mut").then_some(name)
}
/// A list that Rust lends, as it is there, and the type of its items.
pub(super) fn list_in_rust(list: &Expr) -> Option<(Expr, RustTy)> {
    match there_in_rust(list)? {
        (there, RustTy::Vec(item) | RustTy::Slice(item) | RustTy::Array(item, _)) => Some((there, *item)),
        _ => None,
    }
}
/// The items of a list that Rust lends, one by one, and what each of them is for Nozomi.
pub(super) fn items_in_rust(list: &Expr) -> Option<(Expr, RustTy)> {
    let (there, item) = list_in_rust(list).filter(|(_, item)| !item.is_same())?;
    let items = of_slice(there, &item, "iter", RustTy::Core(Ty::Unit), list.ty.clone());
    Some((items, RustTy::Ref(false, item.boxed())))
}
/// The list in Rust that `items_in_rust` made these items of.
fn list_of_items(x: &Expr) -> Option<(&Expr, &RustTy)> {
    let Kind::Each(item, items) = &x.kind else { return None };
    let Kind::Rust(f, xs) = &items.kind else { return None };
    let is_list = matches!(&f.path, Path::Method(RustTy::Slice(_), None, name) if name == "iter");
    is_list.then(|| (&xs[0], item))
}
/// The lists in Rust that the chains in `x` go through where they are.
pub(super) fn lists_gone_through(x: &Expr) -> Vec<&Expr> {
    let mut lists = Vec::new();
    let mut left = vec![x];

    while let Some(x) = left.pop() {
        lists.extend(list_of_items(x).map(|(list, _)| list));
        x.parts_ref(&mut |part| left.push(part));
    }

    lists
}
/// Makes them go through copies of those lists.
pub(super) fn copy_lists(x: &mut Expr) {
    if let Some((list, RustTy::Ref(false, item))) = list_of_items(x) {
        let t = RustTy::Ref(false, RustTy::Slice(item.clone().boxed()).boxed());
        let copy = ex(Kind::FromRust(t, bx(list.clone())), x.ty.clone(), &x.span);
        x.kind = Kind::Std("items.owned", vec![copy]);
        return;
    }

    x.parts(&mut |part| copy_lists(part));
}
/// A method of Rust's own slices.
fn of_slice(list: Expr, item: &RustTy, name: &str, ret: RustTy, ty: Ty) -> Expr {
    let span = list.span.clone();
    let there = ex(Kind::Ref(bx(list)), Ty::hidden().by_ref(), &span);
    let path = Path::Method(RustTy::Slice(item.clone().boxed()), None, name.into());
    made(path, vec![RustTy::Core(Ty::hidden().by_ref())], vec![there], ret, ty, &span)
}
/// Is this a part of a Rust value that Nozomi has a copy of?
pub(super) fn starts_in_rust(e: &mut Expr) -> bool {
    match &start(e).kind {
        Kind::FromRust(..) => true,
        Kind::Rust(f, _) => matches!(&f.ret, RustTy::Ref(true, t) if !t.is_same()),
        _ => false,
    }
}
/// Is this a part of such a copy? A change of it wouldn't change the Rust value.
pub(super) fn is_from_copy(e: &Expr) -> bool {
    match &e.kind {
        Kind::Field(b, ..) | Kind::Index(b, _) | Kind::Deref(b) | Kind::Ref(b) | Kind::RefMut(b) => is_from_copy(b),
        Kind::Std("vector.remove" | "vector.cut" | "vector.cut_from", xs) => is_from_copy(&xs[0]),
        Kind::FromRust(RustTy::Ref(..), _) => true,
        Kind::Rust(f, _) => matches!(&f.ret, RustTy::Ref(_, t) if !t.is_same()),
        _ => false,
    }
}
/// Does Rust lend something of this type that Nozomi can only have a copy of? A list belongs to
/// Nozomi even if its items are such copies, so that counts only `in_lists`. So does a `&str` or a
/// `&[T]`: nothing in Rust could change that either, so nobody waits for the change.
pub(super) fn is_lent_copy(t: &RustTy, in_lists: bool) -> bool {
    match t {
        RustTy::Ref(false, there) if matches!(**there, RustTy::Text(Text::Str | Text::Path | Text::OsStr)) => false,
        RustTy::Ref(false, there) if matches!(**there, RustTy::Slice(_)) && !in_lists => false,
        RustTy::Ref(_, there) => !there.is_same(),
        RustTy::Option(_) | RustTy::Result(..) | RustTy::Tuple(_) | RustTy::Box(_) => {
            t.parts().into_iter().any(|t| is_lent_copy(t, in_lists))
        }
        RustTy::Vec(_) | RustTy::Slice(_) | RustTy::Array(..) | RustTy::Iter(_) | RustTy::Map(..) => {
            in_lists && t.parts().into_iter().any(|t| is_lent_copy(t, true))
        }
        _ => false,
    }
}
/// Is there such a copy in this value? One is in the `sites.first` of a list in a `Mutex`.
pub(super) fn has_lent_copy(e: &Expr, in_lists: bool) -> bool {
    match &e.kind {
        Kind::FromRust(t, _) => is_lent_copy(t, in_lists),
        Kind::Rust(f, _) => is_lent_copy(&f.ret, in_lists),
        Kind::Each(t, _) => in_lists && is_lent_copy(t, true),
        Kind::Field(x, ..) | Kind::Index(x, _) => has_lent_copy(x, true),
        Kind::Deref(x) | Kind::Ref(x) | Kind::RefMut(x) | Kind::Copy(x) => has_lent_copy(x, in_lists),
        Kind::Std(name, xs) => match name.split_once('.') {
            Some(("option" | "result", "unwrap" | "expect" | "unwrap_or" | "unwrap_or_else" | "lent")) => {
                has_lent_copy(&xs[0], in_lists)
            }
            // What these give is new.
            Some((_, "map" | "flat_map" | "filter_map" | "scan" | "fold" | "partition" | "unzip")) => false,
            Some(("items" | "steps", _)) => {
                let is_list = matches!(e.ty.strip(), Ty::Vector(_) | Ty::Map(..) | Ty::Lazy(_));
                (in_lists || !is_list) && xs.first().is_some_and(|x| has_lent_copy(x, true))
            }
            _ => false,
        },
        _ => false,
    }
}
/// What a place like `x.name[2]` starts at.
fn start(e: &mut Expr) -> &mut Expr {
    up(e, usize::MAX)
}
/// What is `steps` before the end of such a place: `x.name` is one before that of `x.name[2]`.
fn up(e: &mut Expr, steps: usize) -> &mut Expr {
    if steps == 0 || !has_place_before(e) {
        return e;
    }

    match &mut e.kind {
        Kind::Field(b, ..) | Kind::Index(b, _) | Kind::Deref(b) | Kind::Ref(b) | Kind::RefMut(b) => up(b, steps - 1),
        _ => unreachable!(),
    }
}
fn has_place_before(e: &Expr) -> bool {
    matches!(e.kind, Kind::Field(..) | Kind::Index(..) | Kind::Deref(_) | Kind::Ref(_) | Kind::RefMut(_))
}

impl<'a> Lowerer<'a> {
    /// Is this Rust type that Nozomi type, borrowed or not?
    fn is_type(&mut self, t: &RustTy, is: &Ty, span: &Span) -> bool {
        // `plain` makes a type part of the program, so only for one that fits.
        could_be(t, is) && self.plain(t, span) == *is
    }

    /// The same, with the borrows inside `is` taken out: `Option<&String>`
    /// fits `Option<T>`.
    fn is_type_ignoring_borrows(&mut self, t: &RustTy, is: &Ty, span: &Span) -> bool {
        self.is_type(t, &super::borrows::without_borrows(is), span)
    }

    /// The Nozomi type for a Rust one, without borrows.
    pub(super) fn plain(&mut self, t: &RustTy, span: &Span) -> Ty {
        match t {
            RustTy::Unit => Ty::Unit,
            RustTy::Prim(n) if n == "never" => Ty::Unit,
            RustTy::Prim(n) => self.named(n, vec![]),
            RustTy::Text(_) => Ty::Str,
            RustTy::Vec(t) | RustTy::Slice(t) | RustTy::Array(t, _) | RustTy::Iter(t) => vector(self.plain(t, span)),
            RustTy::Option(t) => option(self.plain(t, span)),
            RustTy::Result(a, b) => Ty::Result(bx(self.plain(a, span)), bx(self.plain(b, span))),
            RustTy::Map(k, v) => {
                let (k, v) = (self.plain(k, span), self.plain(v, span));
                self.filled_map(k, v)
            }
            RustTy::Tuple(ts) => Ty::Tuple(ts.iter().map(|t| self.plain(t, span)).collect()),
            RustTy::Box(t) | RustTy::Cow(t) | RustTy::Impl(t) | RustTy::Ref(_, t) => self.plain(t, span),
            RustTy::Number(n) => Ty::Named(n.clone(), vec![]),
            RustTy::Duration(n) => self.named(n, vec![]),
            RustTy::Range(t) | RustTy::AnyRange(t) => Ty::Range(bx(self.plain(t, span))),
            RustTy::Fn(ps, r, called) => {
                if called.is_awaited && ps.iter().any(RustTy::leads_to_a_copy) {
                    self.unsupported(span, "an `async` function that changes text or a list of Rust");
                }

                let ps = ps.iter().map(|p| self.handed(p, span)).collect();
                let r = self.plain(r, span);
                Ty::Fn(ps, bx(if called.gives_future() { Ty::Future(bx(r)) } else { r }))
            }
            RustTy::Error => Ty::Error,
            RustTy::Named(n, args) => {
                args.iter().for_each(|t| drop(self.plain(t, span)));
                self.named(n, args.iter().map(RustTy::exactly).collect())
            }
            RustTy::Set(n, t) => {
                let item = self.plain(t, span);
                self.filled_map(item.clone(), Ty::Unit);
                self.named(n, vec![item])
            }
            RustTy::SortedMap(n, k, v) => {
                let (k, v) = (self.plain(k, span), self.plain(v, span));
                self.filled_sorted_map(n, k, v)
            }
            RustTy::Core(t) | RustTy::Kept(t) => t.clone(),
            RustTy::Twin(t) => {
                self.need_twin(t);
                t.clone()
            }
            t if t.was_unnamed() => t.exactly(),
            RustTy::Assoc(name, _) => {
                let name = name.rsplit('.').next().unwrap_or_default();
                self.error("annotation-needed", span, format!("the `{name}` of this Rust call isn't known")).help =
                    Some("annotate the binding its result goes into".into());
                Ty::Unit
            }
            RustTy::Param(p) => {
                let e = self.error("annotation-needed", span, format!("the type `{p}` of this Rust call isn't known"));
                e.help = Some("annotate the binding its result goes into".into());
                Ty::Unit
            }
        }
    }

    /// What a function gets when Rust calls it. It has its own copy of a `HashMap`.
    fn handed(&mut self, t: &RustTy, span: &Span) -> Ty {
        match t.handed() {
            Handed::AsItIs => {}
            Handed::Back(of) => {
                let ty = self.plain(of, span);
                let is_taken = matches!(of, RustTy::Text(_) | RustTy::Vec(_) | RustTy::Option(_));

                if !is_taken && !self.cloneable(&ty, &mut HashSet::new()) {
                    let copied = if let (RustTy::Slice(_), Ty::Vector(item)) = (of, &ty) { item } else { &ty };
                    let message = format!("the function changes a copy of a `{copied}`, which can't be copied");
                    self.error("missing-impl", span, message).help =
                        Some("Rust lends it the value, and the type has no `Clone`".into());
                }

                return Ty::RefMut(bx(ty));
            }
            Handed::MovedOn(of) => return Ty::RefMut(bx(self.plain(of, span).by_ref())),
            Handed::Parts(ts) => return Ty::Tuple(ts.iter().map(|t| self.handed(t, span)).collect()),
            Handed::MaybeBack(of) => {
                return option(self.handed(&RustTy::Ref(true, of.clone().boxed()), span));
            }
            Handed::OnlyRead => return self.taken(t, span).by_ref(),
        }

        let (changes, table) = match t {
            RustTy::Ref(changes, table) if table.is_table() => (*changes, table),
            _ => return self.taken(t, span),
        };

        if changes {
            self.unsupported(span, "a function that changes a `HashMap` or `HashSet` of Rust");
        }

        for part in table.parts() {
            let part = self.plain(part, span);

            if !self.cloneable(&part, &mut HashSet::new()) {
                let message = format!("the function gets a copy of each `{part}`, which can't be copied");
                self.error("missing-impl", span, message).help =
                    Some("Rust lends it a table of them, and the type has no `Clone`".into());
            }
        }

        self.plain(table, span)
    }

    /// Rust will see values of this type, which has a Rust derive.
    pub(super) fn need_twin(&mut self, t: &Ty) {
        let Ty::Named(n, _) = t else {
            // That of the library's `Error`, which a crate for Rust has.
            self.notes.twins.extend(Some(t.clone()).filter(|t| *t == Ty::Error));
            return;
        };

        if !self.notes.twins.insert(t.clone()) {
            return;
        }

        if self.crates.is_hidden(t) {
            if self.crates.lib_errors.contains_key(n) && !self.notes.filled.contains_key(t) {
                if let Some((def, _)) =
                    self.t.methods.get(n).into_iter().flatten().find(|(_, tr)| tr.as_deref() == Some("Display"))
                {
                    // This comes in the middle of another function.
                    let cx = std::mem::take(&mut self.cx);
                    let (core, ..) = self.root(Some(n.clone()), def);
                    self.cx = cx;
                    self.notes.filled.insert(t.clone(), core);
                }
            }
            return;
        }

        let span = self.crates.derives[n].span.clone();
        let fields: Vec<Field> = self.variants(t).into_iter().flat_map(|v| v.fields).collect();

        for f in fields {
            let seen = self.crates.in_field(&f.ty);

            let lacks = match first_without_twin(&seen, self.crates) {
                Some(RustTy::Core(t)) => format!("`{t}` in its field `{}` has none", f.name),
                Some(_) => format!("its field `{}` holds a borrow", f.name),
                None => {
                    self.plain(&seen, &span);
                    continue;
                }
            };

            self.error("missing-impl", &span, format!("`{t}` has a Rust derive, but {lacks}"));
        }
    }
    /// The Rust types in this one have twins of the program's types.
    pub(super) fn need_twins_in(&mut self, args: &[Ty]) {
        if !self.crates.derives.is_empty() {
            for t in args {
                self.plain(&self.crates.inside(t), &(0..0));
            }
        }
    }

    /// A Map that a `HashMap` turns into: the backend fills it with `insert`.
    fn filled_map(&mut self, k: Ty, v: Ty) -> Ty {
        let core = crate::link::CORE_MAP;
        let ty = self.named("Map", vec![k.clone(), v.clone()]);
        let of = Ty::Named(core.into(), vec![k.clone(), v.clone()]);

        if !self.notes.filled.contains_key(&of) && !self.lacks(core) {
            let def =
                self.t.methods[core].iter().find(|(d, _)| d.name == "insert").expect("a method of the core Map").0;
            let (insert, ..) = self.instance(def, Some(core.into()), None, vec![of.clone(), k, v], None);
            self.notes.filled.insert(of, insert);
        }

        ty
    }

    fn filled_sorted_map(&mut self, name: &str, k: Ty, v: Ty) -> Ty {
        let of = self.named(name, vec![k.clone(), v.clone()]);

        if !self.notes.filled.contains_key(&of) {
            let new_def = self.t.methods[name].iter().find(|(d, _)| d.name == "new").expect("a method of SortedMap").0;
            let (new, ..) = self.instance(new_def, Some(name.into()), None, vec![], Some(&of));
            let insert_def =
                self.t.methods[name].iter().find(|(d, _)| d.name == "insert").expect("a method of SortedMap").0;
            let (insert, ..) = self.instance(insert_def, Some(name.into()), None, vec![of.clone(), k, v], None);
            self.notes.filled.insert(of.clone(), format!("{new} {insert}"));
        }

        of
    }

    /// The type of a value that comes from Rust. Text and lists are copied out
    /// of a borrow; other values stay borrowed.
    pub(super) fn taken(&mut self, t: &RustTy, span: &Span) -> Ty {
        let inside = if let RustTy::Ref(_, t) = t { t } else { t };

        if inside.was_unnamed() {
            self.error("unsupported", span, "the type of this value from Rust has no name, so it can't be used here");
            return Ty::Unit;
        }

        match t {
            RustTy::Ref(m, t) => match RustTy::behind(*m, t) {
                RustTy::Ref(m, t) => match &*t {
                    RustTy::Vec(t) | RustTy::Slice(t) | RustTy::Array(t, _) if !m && t.is_own() => {
                        vector(self.plain(t, span)).by_ref()
                    }
                    RustTy::Vec(t) | RustTy::Slice(t) | RustTy::Array(t, _) => {
                        vector(self.taken(&RustTy::Ref(false, t.clone()), span))
                    }
                    RustTy::Box(t) | RustTy::Cow(t) => self.taken(&RustTy::Ref(m, t.clone()), span),
                    t if !m && t.is_scalar() => self.plain(t, span),
                    t @ (RustTy::Named(..) | RustTy::Core(_)) => {
                        let t = self.plain(t, span);

                        if m {
                            Ty::RefMut(bx(t))
                        } else {
                            t.by_ref()
                        }
                    }
                    RustTy::Set(..) => {
                        self.unsupported(span, "a borrowed Rust Set as a result");
                        Ty::Unit
                    }
                    RustTy::Map(k, v) => {
                        let (k, v) = (self.plain(k, span), self.taken(&RustTy::Ref(false, v.clone()), span));

                        if !self.cloneable(&k, &mut HashSet::new()) {
                            self.unsupported(span, "a borrowed `HashMap` with keys that can't be copied");
                        }

                        self.filled_map(k, v)
                    }
                    t @ RustTy::Prim(_) if m => Ty::RefMut(bx(self.plain(t, span))),
                    t => self.plain(t, span),
                },
                t => self.taken(&t, span),
            },
            RustTy::Vec(t) | RustTy::Slice(t) | RustTy::Array(t, _) | RustTy::Iter(t) => vector(self.taken(t, span)),
            RustTy::Option(t) => option(self.taken(t, span)),
            RustTy::Result(a, b) => Ty::Result(bx(self.taken(a, span)), bx(self.taken(b, span))),
            RustTy::Tuple(ts) => Ty::Tuple(ts.iter().map(|t| self.taken(t, span)).collect()),
            RustTy::Box(t) | RustTy::Cow(t) | RustTy::Impl(t) => self.taken(t, span),
            RustTy::Fn(ps, r, _) => {
                let ps = ps.iter().map(|p| {
                    if p.any(&|t| matches!(t, RustTy::Ref(true, t) if !t.is_same())) {
                        self.unsupported(span, "a function from Rust that changes text or a list");
                    }

                    let t = self.plain(p, span);

                    match p {
                        RustTy::Ref(true, _) => Ty::RefMut(bx(t)),
                        p if p.holds_borrow() => t.by_ref(),
                        _ => t,
                    }
                });
                let ps = ps.collect();
                Ty::Fn(ps, bx(self.taken(r, span)))
            }
            t => self.plain(t, span),
        }
    }

    /// A copy that Rust makes of something it lends: `(*shared).clone`. Of an `Option<Point>`, Nozomi
    /// sees only an `Option<&Point>`, whose copy would still be a borrow, and of a `Vec<String>` it
    /// has a copy already.
    pub(super) fn copy_in_rust(&mut self, x: &Expr) -> Option<Expr> {
        let RustTy::Ref(false, of) = x.from_rust()?.clone() else { return None };
        let is_seen_there = matches!(x.ty, Ty::Ref(_) | Ty::RefMut(_));

        if is_seen_there || matches!(*of, RustTy::Ref(..) | RustTy::Slice(_) | RustTy::Text(_) | RustTy::Prim(_)) {
            return None;
        }

        let ty = self.taken(&of, &x.span);

        if !self.cloneable(&ty, &mut HashSet::new()) {
            return None;
        }

        let there = match &x.kind {
            Kind::Rust(f, xs) => Kind::Rust(bx(raw(f)), xs.clone()),
            Kind::FromRust(_, x) => x.kind.clone(),
            _ => return None,
        };
        let there = ex(there, ty.clone().by_ref(), &x.span);
        let path = Path::Method((*of).clone(), Some(("::core::clone::Clone".into(), vec![])), "clone".into());
        let params = vec![RustTy::Core(Ty::hidden().by_ref())];
        let mut copy = made(path, params, vec![there], *of, ty, &x.span);

        // It holds what the value holds, and no borrow of the value.
        if let Kind::Rust(f, _) = &mut copy.kind {
            f.lends = vec![(0, true)];
        }

        Some(copy)
    }

    /// A written list whose length doesn't fit `[T; N]` is refused by `check`.
    fn check_lengths(&mut self, t: &RustTy, e: E) {
        let e = match &e.kind {
            ExprKind::Ref { expr, .. } => expr,
            _ => e,
        };

        match (t, &e.kind) {
            (RustTy::Ref(_, inner), _) => self.check_lengths(inner, e),
            (RustTy::Array(inner, len), ExprKind::Array(items)) => {
                if let Ok(want) = len.parse::<usize>() {
                    if items.len() != want {
                        let n = items.len();
                        let plural = if n == 1 { "" } else { "s" };
                        self.error(
                            "type-mismatch",
                            &e.span,
                            format!("this list has {n} item{plural}, but Rust needs {want}"),
                        );
                    }
                }

                for item in items {
                    self.check_lengths(inner, item);
                }
            }
            (RustTy::Slice(inner) | RustTy::Vec(inner), ExprKind::Array(items)) => {
                for item in items {
                    self.check_lengths(inner, item);
                }
            }
            (RustTy::Tuple(ts), ExprKind::Tuple(items)) if ts.len() == items.len() => {
                ts.iter().zip(items).for_each(|(t, item)| self.check_lengths(t, item));
            }
            _ => {}
        }
    }

    /// An argument for a parameter of this type.
    fn given(&mut self, a: &Arg<'a>, t: &RustTy, span: &Span) -> Expr {
        if let Arg::Ast(e) = a {
            match (&e.kind, t) {
                (ExprKind::Range { .. }, RustTy::AnyRange(_))
                | (ExprKind::Range { inclusive: false, .. }, RustTy::Range(_)) => {
                    self.rust_ranges.insert(e.span.start);
                }
                _ => {}
            }
        }

        match t {
            RustTy::Ref(_, f) | RustTy::Box(f) if matches!(**f, RustTy::Fn(..)) => self.given(a, f, span),
            RustTy::AnyRange(of) if matches!(self.plain(of, span), Ty::Str) => match a {
                Arg::Ast(ast::Expr { kind: ExprKind::Range { start, end, inclusive }, span }) => {
                    let lent = RustTy::Ref(false, RustTy::Text(Text::Str).boxed());
                    let of = if **of == RustTy::Text(Text::Str) { &lent } else { of };
                    let [start, end] = [start, end].map(|e| self.given(&Arg::Ast(e), of, span));
                    ex(Kind::Range(bx(start), bx(end), *inclusive), Ty::Range(bx(Ty::Str)), span)
                }
                a => self.arg(a, None),
            },
            t if holds_functions(t) => {
                self.unsupported(span, "a Rust function that takes functions in an `Option` or a list");
                unit(span)
            }
            t if t.lends_copies() && t.copies_to_lend().is_none() => {
                self.unsupported(span, "a Rust function that takes borrows of texts or lists in a list");
                unit(span)
            }
            RustTy::Ref(true, of) if matches!(**of, RustTy::Text(_)) && !t.is_swapped() => {
                self.unsupported(span, "a Rust function that changes this kind of text");
                unit(span)
            }
            RustTy::Option(of) if of.leads_to_a_copy() => {
                self.unsupported(span, "a Rust function that takes an `Option` with a `&mut` of text or a list");
                unit(span)
            }
            RustTy::Ref(true, inside) => {
                let (t, is_moved_on) = (inside, t.moved_on().is_some());

                if let RustTy::Set(..) = &**t {
                    self.unsupported(span, "a Rust function that changes a Set");
                }

                if let RustTy::Map(..) = &**t {
                    self.unsupported(span, "a Rust function that changes a `HashMap`");
                }

                if t.any(&|t| matches!(t, RustTy::Twin(_))) {
                    self.plain(t, span);
                }

                if let (RustTy::Slice(_), Some(part)) = (&**t, self.given_part(a)) {
                    return part;
                }

                let moved_on = is_moved_on.then(|| Ty::RefMut(bx(self.plain(t, span).by_ref())));
                let x = self.arg(a, moved_on.as_ref());

                // The letters of a constant stay, and a changed copy of them would be lost.
                if **t == RustTy::Text(Text::Str) {
                    let of = if let Kind::RefMut(of) | Kind::Ref(of) = &x.kind { of } else { &x };

                    if let Kind::Str(_) = of.kind {
                        self.not_a_place(of);
                        return x;
                    }
                }

                if !matches!(x.kind, Kind::RefMut(_)) && !matches!(x.ty, Ty::RefMut(_)) {
                    let sign = self.written_and(&x);
                    let e = self.error("missing-mut-borrow", &x.span, "this Rust function changes this argument");
                    let place = if sign.is_some() { "instead of `&`" } else { "before it" };
                    e.help = Some(format!("say so at the call: write `&mut` {place}"));
                    e.fix = Fix::replace(Applies::Machine, sign.unwrap_or(x.span.start..x.span.start), "&mut ");
                }

                if let Some(moved_on) = moved_on {
                    return self.own_as(x, &moved_on);
                }

                // `link sink text` for a `sink: &mut Sink` changes what `sink` leads to.
                let leads_on = is_place(&x) && !matches!(x.kind, Kind::FromRust(..)) && matches!(x.ty, Ty::RefMut(_));

                if leads_on {
                    self.borrow_mut(x)
                } else {
                    self.mut_of_value(x)
                }
            }
            RustTy::Fn(_, _, Called { is_task: true, .. }) => {
                let want = self.plain(t, span);
                let work = self.arg(a, None);
                self.task_for_rust(work, want)
            }
            RustTy::Fn(ps, _, Called { is_awaited: true, .. }) if ps.is_empty() => {
                let want = self.plain(t, span);
                let work = self.arg(a, None);

                if matches!(work.kind, Kind::Closure { .. }) {
                    return with_await(work);
                }

                if !matches!(&work.kind, Kind::Call(_, xs) if xs.is_empty()) {
                    let e = self.error("type-mismatch", &work.span, "Rust calls this itself, for each request");
                    e.help = Some("give it the function, without its arguments".into());
                }

                let span = work.span.clone();
                with_await(ex(Kind::Closure { params: vec![], body: bx(work), moves: false }, want, &span))
            }
            RustTy::Fn(_, ret, called) => {
                if ret.holds_borrow() {
                    self.unsupported(span, "a function that returns a borrow to Rust");
                }

                let want = self.plain(t, span);
                // Rust can only make a value of its own from one that isn't borrowed.
                let written = written_fn(a).filter(|_| !ret.is_same());
                let around = std::mem::replace(&mut self.gives_this, written);
                self.is_for_rust = written_fn(a).is_some_and(|f| match &f.kind {
                    ExprKind::Closure { .. } | ExprKind::Function(_) => true,
                    kind => matches!(kind, ExprKind::Name(_) | ExprKind::Field(..)),
                });
                let work = self.arg_to_lend(a, Some(&want));
                self.is_for_rust = false;
                self.gives_this = around;
                let is_ready = is_ready_function(&work);

                // `apply numbers (times 5)`: Rust calls what `times` gives, and `times` runs once.
                let work = match &want {
                    Ty::Fn(ps, ret) if !is_ready => self.made_fn(work, &want, ps, ret),
                    _ => work,
                };

                if called.is_awaited {
                    with_await(work)
                } else {
                    work
                }
            }
            RustTy::Tuple(ts) if ts.iter().any(is_function) => match a {
                Arg::Ast(ast::Expr { kind: ExprKind::Tuple(items), .. }) if items.len() == ts.len() => {
                    let parts: Vec<Expr> =
                        items.iter().zip(ts).map(|(e, t)| self.given(&Arg::Ast(e), t, span)).collect();
                    let ty = Ty::Tuple(parts.iter().map(|x| x.ty.clone()).collect());
                    ex(Kind::Tuple(parts), ty, span)
                }
                _ => {
                    self.unsupported_so(span, "a tuple of functions that has a name here", "write it in the call");
                    unit(span)
                }
            },
            // `Some (&mut space)` isn't borrowed once more.
            RustTy::Option(inner) if matches!(**inner, RustTy::Ref(true, _)) => {
                let of = self.plain(inner, span).strip().clone();
                self.arg_as(a, &Ty::Option(bx(Ty::RefMut(bx(of)))))
            }
            t if t.holds_borrow() => {
                let want = self.plain(t, span);

                // `&[]` has no items that say that they are borrows.
                if let (Arg::Ast(e), Ty::Vector(item)) = (a, &want) {
                    if is_empty_list(e) && has_dyn(t) {
                        let empty = ex(Kind::Vector(vec![]), vector(item.clone().by_ref()), &e.span);
                        return self.borrow(empty);
                    }
                }

                // `Some &texts` stays a borrow of them.
                let held = match a {
                    Arg::Ast(e) if is_made_here(e) => Some(self.held_type(e)).filter(|t| self.holds(t)),
                    _ => None,
                };
                let x = self.arg(a, Some(held.as_ref().unwrap_or(&want)));
                // A list of borrowed values is lent as it is.
                let x = self.borrow(x);

                if !lends_as(x.ty.strip(), &want) {
                    return self.own_as(x, &want.by_ref());
                }

                x
            }
            t => {
                let want = self.plain(t, span);
                self.arg_as(a, &want)
            }
        }
    }

    /// What a `P: Parser<I, O>` says about the `I` and the `O`: they are those of an `impl Parser`
    /// that it gets, those of a text, or what a function takes and gives.
    fn learn_like(&self, f: &RustFn, known: &[(String, Ty)], types: &mut HashMap<String, RustTy>) {
        for g in &f.generics {
            let own = known.iter().find(|k| k.0 == g.name).map(|k| &k.1);
            let (Some(like), Some(is), Some(own)) = (&g.like, types.get(&g.name).cloned(), own) else { continue };

            let parts = match (is, own) {
                (RustTy::Tuple(is), Ty::Tuple(own)) if like.is_for_parts => is.into_iter().zip(own).collect(),
                one => vec![one],
            };

            for part in parts {
                match part {
                    (RustTy::Named(n, has), _) if trait_of_object(&n).as_ref() == Some(&like.trait_) => {
                        for (asked, has) in like.args.iter().zip(has) {
                            if let RustTy::Param(name) = asked {
                                types.insert(name.clone(), has);
                            }
                        }
                    }
                    (is, _) if is_lent_text(&is) => {
                        for (asked, has) in like.args.iter().zip(&like.text) {
                            if let (RustTy::Param(name), true) = (asked, asked != has) {
                                types.insert(name.clone(), self.crates.settled(&has.with(types)));
                            }
                        }
                    }
                    (RustTy::Fn(_, gives, _), own) => {
                        let own = if let Ty::Stored(own) = own { own } else { own };
                        let Ty::Fn(_, ret) = own else { continue };

                        for (name, t) in gives.filled_as(&self.crates.inside(ret)).unwrap_or_default() {
                            types.entry(name).or_insert(t);
                        }
                    }
                    _ => {}
                }
            }
        }

        let given = types.clone();
        let is_lent = |name: &String| given.get(name).is_some_and(|t| t.any(&is_lent_text));

        for g in &f.generics {
            let Some(t) = types.get_mut(&g.name) else { continue };

            if t.any(&is_function) {
                *t = t.with(&given);
            } else if g.like.is_none() && g.made_of.iter().any(is_lent) {
                // A list of the `&str`s that a parser gives.
                *t = with_texts_lent(t);
            }
        }
    }

    /// The functions and parsers of a crate among these arguments, for a `P: Parser<I>`. Rust gets them
    /// as they are, and they say whether their `I` is a borrowed text.
    fn parsers_of_rust(&mut self, f: &RustFn, args: &mut Args<'a>) -> HashMap<usize, RustTy> {
        let skipped = f.params.len() - args.len();
        let mut found = HashMap::new();

        for (i, (_, a)) in args.iter_mut().enumerate() {
            if like_of(f, i + skipped).is_none_or(|(_, like)| like.is_for_parts) {
                continue;
            }

            let x = match a {
                Arg::Ast(e) => self.made_by_rust(e),
                Arg::Core(x) => Some(x.clone()),
            };
            let Some((x, t)) = x.and_then(function_of_rust) else { continue };
            found.insert(i + skipped, t);
            *a = Arg::Core(x);
        }

        found
    }

    /// `digit1` or `tag " x "`, if a crate has it.
    fn made_by_rust(&mut self, e: E<'a>) -> Option<Expr> {
        let (name, is_called) = match &e.kind {
            ExprKind::Name(name) => (name, false),
            ExprKind::Call(f, _) => (if let ExprKind::Name(name) = &f.kind { name } else { return None }, true),
            _ => return None,
        };
        let def = self.t.free_fns.get(name).copied().filter(|def| crate::rust_crates::is_foreign(def))?;

        if self.lookup(name).is_some() {
            return None;
        }

        if is_called {
            return Some(self.expr(e, None));
        }

        // One that moves a `&mut I` on gets a place of Nozomi, and not Rust's.
        if self.crates.fns[&def.name].iter().any(|f| f.params.iter().any(|t| matches!(t, RustTy::Ref(true, _)))) {
            return None;
        }

        // What a call of it would be says what its types are.
        let Ty::Fn(ps, gives) = self.type_of(e) else { return None };
        let given = ps.iter().map(|t| (None, Arg::Core(ex(Kind::Todo, t.clone(), &e.span)))).collect();
        let call = self.call_rust(def, None, None, given, Some((*gives).clone()), None, &e.span);
        let Kind::Rust(f, _) = call.kind else { return None };
        let gives_this = RustTy::Fn(f.params, f.ret.boxed(), Called::default());
        let f = RustFn { params: vec![], ret: gives_this, is_value: true, ..*f };
        Some(ex(Kind::Rust(bx(f), vec![]), Ty::Fn(ps, gives), &e.span))
    }

    /// With `E: Executor<Database = DB>`, what `E` is says what `DB` is.
    fn learn_same(&self, f: &RustFn, types: &mut HashMap<String, RustTy>) {
        for (part, is) in &f.same {
            let part = self.crates.settled(&part.with(types));

            if part.any(&|t| matches!(t, RustTy::Param(_) | RustTy::Assoc(..))) {
                continue;
            }

            for (name, t) in is.filled_as(&part).unwrap_or_default() {
                // The `T` of an `Iter<T>` is what its list has in it.
                if f.params.iter().any(|t| t.mentions(&name)) {
                    types.entry(name).or_insert(t);
                } else {
                    learn_text(types, name, t);
                }
            }
        }
    }

    /// The `I` of a `&mut I` that gets a `&mut &String` is a `&str`, which Rust can move on.
    fn learn_moved_on(&mut self, f: &RustFn, args: &Args<'a>, types: &mut HashMap<String, RustTy>) {
        let first = f.params.len() - args.len();

        for ((_, a), t) in args.iter().zip(&f.params[first..]) {
            let RustTy::Ref(true, of) = t else { continue };
            let RustTy::Param(name) = &**of else { continue };

            let ty = match a {
                Arg::Ast(e) => self.tried(|l| Some(l.expr(e, None).ty)),
                Arg::Core(x) => Some(x.ty.clone()),
            };
            let Some(lent) = ty.as_ref().and_then(borrow_there).map(|t| self.crates.inside(t)) else { continue };

            if RustTy::Ref(true, lent.clone().boxed()).moved_on().is_some() {
                types.insert(name.clone(), lent);
            }
        }
    }

    /// `names.par_iter.collect` for a `Vector<&String>`: these steps get the texts as `&str`,
    /// which stay with `names`, and no list of `String`s, which would be gone after them.
    pub(super) fn lend_texts(&mut self, e: E<'a>, want: &Ty) {
        let (end, taken) = statements::call_inside(e);
        let mut steps = Vec::new();

        if let Some((body, gives)) = self.fun_that_gives(end, want).filter(|_| taken == 0) {
            return self.lend_results(body, &gives);
        }

        if is_rust(&self.type_of(end)) || !self.steps_in_rust(end, &mut steps) {
            return;
        }

        let needed = (0..taken).fold(self.crates.inside(want), |t, _| RustTy::Option(t.boxed()));
        self.lent_texts.extend(steps.into_iter().map(|span| (span, None)));
        self.lent_texts.insert(end_of(end).span.clone(), Some(needed));
    }

    /// The body of the `fun` whose result a step gives on, as in `item.and_then (fun n -> n.as_str)`,
    /// and the type that is needed from it.
    fn fun_that_gives(&mut self, step: E<'a>, want: &Ty) -> Option<(E<'a>, Ty)> {
        let ExprKind::Call(f, args) = &end_of(step).kind else { return None };
        let (ExprKind::Field(_, name), [arg]) = (&f.kind, args.as_slice()) else { return None };
        let ExprKind::Closure { body, .. } = &arg.value.kind else { return None };

        match (name.as_str(), want) {
            ("and_then", Ty::Option(_) | Ty::Result(..)) => Some((body, want.clone())),
            ("map", Ty::Option(one) | Ty::Result(one, _) | Ty::Vector(one)) => Some((body, (**one).clone())),
            _ => None,
        }
    }

    /// The same for each value that `e` can end with.
    fn lend_results(&mut self, e: E<'a>, want: &Ty) {
        match &e.kind {
            ExprKind::Block(stmts) => {
                if let Some(ast::Stmt::Expr(last)) = stmts.last() {
                    self.lend_results(last, want);
                }
            }
            ExprKind::If { then, else_: Some(other), .. } | ExprKind::IfLet { then, else_: Some(other), .. } => {
                self.lend_results(then, want);
                self.lend_results(other, want);
            }
            ExprKind::Match { arms, .. } => arms.iter().for_each(|arm| self.lend_results(&arm.body, want)),
            _ => self.lend_texts(e, want),
        }
    }

    /// Where the steps of this chain are, and those of other ones that they get. `false` if a value
    /// in between has `String`s in it already.
    fn steps_in_rust(&mut self, e: E<'a>, out: &mut Vec<Span>) -> bool {
        let mut step = e.on_its_own_line();
        let mut piped = Vec::new();

        loop {
            if let ExprKind::Binary(BinOp::Pipe, from, f) = &step.kind {
                let ExprKind::Closure { params, body, .. } = &f.kind else { return false };

                if !is_method_step(params) {
                    return false;
                }

                piped.push(&**from);
                step = body;
                continue;
            }

            let (f, args): (E<'a>, &[ast::Arg]) = match &step.kind {
                ExprKind::Call(f, args) => (f, args),
                _ => (step, &[]),
            };
            let ExprKind::Field(from, _) = &f.kind else {
                return !has_text_inside(&self.type_of(step));
            };
            let is_it = matches!(&from.kind, ExprKind::Name(n) if is_made_up(n));
            let from = if is_it { piped.pop().unwrap_or(from) } else { from };
            let is_of_trait = self.t.trait_calls.contains_key(&f.span);

            // A method of a value says itself what it gives.
            if !is_of_trait && !is_rust(&self.type_of(from)) {
                return !out.is_empty();
            }

            out.push(step.span.clone());

            for arg in args {
                if is_rust(&self.type_of(&arg.value)) && !self.steps_in_rust(&arg.value, out) {
                    return false;
                }
            }

            step = from.on_its_own_line();
        }
    }

    /// What a method of a trait is called on. The docs of Rust's library have `Write` for a
    /// `Cursor<&mut [u8]>` and leave out the hidden impl for a `Cursor<Vec<u8>>`.
    fn called_on(&mut self, of: RustTy, is: &RustTy, name: &str, span: &Span) -> RustTy {
        let (RustTy::Named(n, lent), RustTy::Named(_, kept)) = (&of, is) else { return of };
        let ([RustTy::Ref(true, _)], [kept]) = (&lent[..], &kept[..]) else { return of };

        if self.crates.types.get(n).is_none_or(|t| t.path != "::std::io::Cursor") {
            return of;
        }

        if let RustTy::Ref(false, _) = kept {
            let why = format!("`{name}` changes the list, and this `Cursor` only has a `&` of it");
            let e = self.error("not-mutable", span, why);
            e.help = Some("give the list to the `Cursor`, and get it back with `.into_inner`".into());
        }

        if let RustTy::Vec(_) = kept {
            is.clone()
        } else {
            of
        }
    }

    /// `hint` is the type that the checker found, and `want` one that is needed here.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn call_rust(
        &mut self,
        def: &'a FnDef,
        owner: Option<Owner>,
        recv: Option<Expr>,
        mut args: Args<'a>,
        hint: Option<Ty>,
        want: Option<&Ty>,
        span: &Span,
    ) -> Expr {
        let full = owner.as_ref().map_or(def.name.clone(), |of| format!("{}.{}", of.name, def.name));
        let all = &self.crates.fns[&full];
        let mut walks = Vec::new();

        for walk in if let [f] = all.as_slice() { f.walks.clone() } else { vec![] } {
            let (_, a) = &mut args[walk.arg - recv.is_some() as usize];

            if let Some(steps) = self.walk(a, walk) {
                *a = Arg::Core(steps);
                walks.push(walk.arg);
            }
        }

        // What the type parameters are.
        let check::Ty::Fn(ps, r) = self.signature(def) else { unreachable!() };
        let mut actual: Vec<Ty> = recv.iter().map(|r| r.ty.strip().clone()).collect();
        let receiver = recv.as_ref().map(|r| self.crates.inside(r.ty.strip()));

        let takes_parts = matches!(all.as_slice(), [f] if f.generics.iter().any(|g| parts_like(Some(g)).is_some()));

        for (_, a) in &args {
            let is = match a {
                // One of them can be a `fun` whose own type isn't enough to lower it.
                Arg::Ast(ast::Expr { kind: ExprKind::Tuple(parts), .. }) if takes_parts => {
                    Ty::Tuple(parts.iter().map(|e| self.arg_type(&Arg::Ast(e))).collect())
                }
                a => self.arg_type(a),
            };
            actual.push(is);
        }

        let mut subst = Subst::default();

        for (p, a) in ps.iter().zip(&actual) {
            self.learn(&p.ty, a, &mut subst);
        }

        // What says it apart from the arguments.
        let mut said = Subst::default();

        if let (Some(p), Some(r)) = (ps.first(), &recv) {
            self.learn(&p.ty, r.ty.strip(), &mut said);
        }

        if let (Some(t), Some(of)) = (self.t.self_types.get(&(def as *const _)), owner.and_then(|of| of.ty)) {
            self.learn(t, &of, &mut subst);
            self.learn(t, &of, &mut said);
        }

        if let [f] = all.as_slice() {
            self.learn_lent(f, &ps, &args, said, &mut subst);
        }

        if let Some(h) = &hint {
            self.learn(&r, h, &mut subst);
        }

        let mut known: Vec<(String, Ty)> =
            subst.params.iter().map(|(id, t)| (self.t.params[*id as usize].0.clone(), t.clone())).collect();
        let f = match all.as_slice() {
            // `impl<T: Into<String>> From<T> for Name` calls it a `T`.
            [RustFn { params, .. }] if matches!(known.as_slice(), [(from, _)] if from == FROM_PARAM) => {
                if let [RustTy::Param(name)] = params.as_slice() {
                    known[0].0 = name.clone();
                }

                &all[0]
            }
            [one] => one,
            many => {
                let first = known.iter().map(|(name, t)| (name.clone(), self.crates.inside(t))).collect();
                let first_made = &many[0].ret;
                let given = actual.first().cloned().unwrap_or(Ty::Unit);
                let is_lent = args.first().is_some_and(|(_, a)| matches!(self.lent_type(a), Ty::Ref(_)));
                let written = args.first().and_then(|(_, a)| if let Arg::Ast(e) = a { Some(*e) } else { None });
                let Some((f, own)) = self.version_for(many, &first, (given.strip(), is_lent), written, want, span)
                else {
                    let has_list = self.crates.inside(&given).any(&|t| matches!(t, RustTy::Vec(_)));
                    let held = match given.strip() {
                        Ty::Result(of, _) => Some((of, "an `Err`: `try` takes")),
                        Ty::Option(of) => Some((of, "`None`: `try` takes")),
                        _ => None,
                    };
                    let held = held
                        .filter(|(of, _)| self.version_for(many, &first, (of, is_lent), None, want, span).is_some());
                    let e = self.error("missing-impl", span, format!("`{full}` has no version for this argument"));
                    e.help = match held {
                        Some((_, what)) => {
                            Some(format!("it may be {what} the value out, in a function that can return that"))
                        }
                        None if has_list => Some("a list in it may have to be written out, as in `([a, b], c)`".into()),
                        None => None,
                    };
                    // The type is known, so that what uses it has no error of its own.
                    let made = first_made.with(&first);
                    let is_open = made.any(&|t| matches!(t, RustTy::Param(_) | RustTy::Assoc(..)));
                    return if is_open { unit(span) } else { ex(Kind::Todo, self.taken(&made, span), span) };
                };
                known = own;
                f
            }
        };

        let keeps_thread = waits_here(f);
        let is_seen = keeps_thread && self.cx.is_async && self.cx.ret.len() == 1;
        let has_ask = |name: &String, all: &[&str]| {
            f.asks.iter().any(|(of, ask)| of == name && matches!(ask, Ask::Io(tr) if all.contains(tr)))
        };
        let is_lent = |name: &String| {
            f.generics.iter().any(|g| g.name == *name && g.is_lent) || has_ask(name, &["Read", "BufRead"])
        };
        let given = actual.iter().zip(&f.params).skip(actual.len() - args.len());
        let mut lent = Vec::new();

        for ((_, a), (is, t)) in args.iter_mut().zip(given) {
            let is_borrow = matches!(a, Arg::Ast(e) if matches!(e.kind, ExprKind::Ref { .. }));

            if let (false, Ty::Vector(_), RustTy::Param(name)) = (is_borrow, is, t) {
                if !is_lent(name) {
                    continue;
                }

                let at = if let Arg::Ast(e) = a { &e.span } else { span };
                let can_own = has_ask(name, &["Read", "BufRead"]) && f.says_where(name);
                let e = self.error("missing-impl", at, "this Rust function takes a list only as a borrow");
                e.help = Some(match can_own {
                    true => "write `&` before it, or give it away in a `Cursor` of `Rust.std.io`".into(),
                    false => "write `&` before it".into(),
                });
                e.fix = Fix::insert(Applies::Machine, at.start, "&");
                // What follows is checked as if it was there.
                let list = self.arg(a, None);
                *a = Arg::Core(self.borrow(list));
                lent.push(name);
            }
        }

        let lent_by_fun = self.lent_by_functions(f, &ps, &args, &actual);
        let parsers = self.parsers_of_rust(f, &mut args);
        // What stays in a value of the crate, such as a `JoinHandle<T>`, is Rust's. To make it the
        // program's too, each such type needs one form for all of a program, since `inside` spells
        // it for fields, `impl`s and trait objects as well. That is only right if no function of the
        // type asks more of its `T`, and if the crate never gives one with a `String` in it, as a
        // `JoinHandle<String>` that it made by itself. Few programs would gain from it: a text that
        // Rust gets for good isn't copied anyway.
        let is_carried = |g: &Generic| {
            let is_inside = |t: &RustTy| t.any(&|t| matches!(t, RustTy::Named(..)) && t.mentions(&g.name));
            g.is_carried && !f.params.iter().chain([&f.ret]).any(is_inside)
        };

        for (name, t) in &mut known {
            let own = f.generics.iter().find(|g| g.name == *name);

            if let (Some(lent), true) = (lent_by_fun.get(name), own.is_some_and(is_carried)) {
                *t = lent.clone();
            }
        }

        let mut types: HashMap<String, RustTy> = known
            .iter()
            .map(|(name, t)| {
                let own = f.generics.iter().find(|g| g.name == *name);

                if let (Ty::Fn(..), Some(shape)) = (t, own.and_then(|g| g.function.as_ref())) {
                    return (name.clone(), shape.clone());
                }

                // Of the texts, only a `&str` is a parser.
                if own.and_then(|g| g.like.as_ref()).is_some_and(|like| !like.text.is_empty()) && *t == Ty::Str {
                    return (name.clone(), lent_text());
                }

                // `alt (digit1, "x")`: each part is what it is for a `P: Parser<I, O>`.
                if let (Ty::Tuple(ts), Some(like)) = (t, parts_like(own)) {
                    let part = |t: &Ty| match t {
                        Ty::Fn(..) | Ty::Stored(_) => like.function.clone(),
                        t if *t.strip() == Ty::Str => lent_text(),
                        t => self.crates.inside(t),
                    };
                    return (name.clone(), RustTy::Tuple(ts.iter().map(part).collect()));
                }

                // `from_fn` of `axum` takes anything, and only what gets its result says more. All
                // that Rust can do with an `async` function is to call it and await that.
                let is_async = matches!(t, Ty::Fn(_, gives) if matches!(**gives, Ty::Future(_)));

                // In a value of the crate, it is done already.
                let is_given = f.params.iter().any(|t| matches!(t, RustTy::Param(p) if p == name));

                if let (true, true, Ty::Future(ret)) = (is_given, f.takes_a_task(), t) {
                    let called =
                        Called { once: true, is_kept: true, is_awaited: true, is_task: true, ..Called::default() };
                    return (name.clone(), RustTy::Fn(vec![], self.crates.inside(ret).boxed(), called));
                }

                if is_given && own.is_some_and(|g| g.is_awaited || g.is_free && is_async) {
                    // The name of a function without parameters is a call of it.
                    let (ps, gives) = if let Ty::Fn(ps, gives) = t { (ps.as_slice(), &**gives) } else { (&[][..], t) };

                    if let (Ty::Fn(..), false) = (t, matches!(gives, Ty::Future(_))) {
                        let e = self.error("type-mismatch", span, "Rust awaits what this function gives");
                        e.help = Some("make it `async`: `let async name … =`".into());
                    }

                    if let Ty::Future(ret) = gives {
                        let ps = ps.iter().map(|t| self.crates.inside(t.strip())).collect();
                        let called = Called { is_kept: true, is_awaited: true, ..Called::default() };
                        return (name.clone(), RustTy::Fn(ps, self.crates.inside(ret).boxed(), called));
                    }
                }

                if let (Ty::Fn(ps, gives), Some(called)) = (t, own.and_then(|g| g.of_any_length)) {
                    let ps = ps.iter().map(|t| self.crates.inside(t.strip())).collect();
                    return (name.clone(), RustTy::Fn(ps, self.crates.inside(gives).boxed(), called));
                }

                // Rust does nothing with such a value itself, so it can have
                // Nozomi's own, without a copy.
                let is_inside = |t: &RustTy| t.any(&|t| matches!(t, RustTy::Named(..)) && t.mentions(name));
                let is_free = own.is_some_and(is_carried);

                if is_free && (lent_by_fun.contains_key(name) || !self.crates.inside(t).holds_borrow()) {
                    return (name.clone(), RustTy::Core(t.clone()));
                }

                // Nothing keeps it, so for the call it can be a `&mut Vec<u8>`.
                if let (Ty::RefMut(of), Some(_)) = (t, own.filter(|g| !f.keeps_type(&g.name))) {
                    return (name.clone(), RustTy::Ref(true, self.crates.inside(of).boxed()));
                }

                // For an `Into<Range<usize>>`, it is one of Rust's own.
                if let (Ty::Range(of), Some(_)) = (t, own.filter(|g| !f.says_where(&g.name))) {
                    return (name.clone(), RustTy::Range(self.crates.inside(of).boxed()));
                }

                // What is in the brackets of an argument stays what it is.
                let text = own.filter(|_| !f.params.iter().any(is_inside)).map(|g| g.text);
                // The `I: Input` of `nom` can be a `&str`, and no `String`.
                let is_changed = |t: &RustTy| matches!(t, RustTy::Ref(true, t) if t.mentions(name));
                let is_lent = f.asks.iter().any(|(of, ask)| of == name && ask.is_for_lent_text());
                let is_changed = f.params.iter().any(is_changed);
                let is_lent = is_lent && !is_changed;

                let t = match (text, self.crates.inside(t)) {
                    (Some(TextAs::Owned), RustTy::Text(_)) if is_lent => {
                        RustTy::Ref(false, RustTy::Text(Text::Str).boxed())
                    }
                    // A `&mut dyn Write` writes into Nozomi's own String.
                    (Some(TextAs::Borrowed), RustTy::Text(_)) if is_changed => RustTy::Core(Ty::Str),
                    (Some(TextAs::Borrowed), RustTy::Text(_)) => RustTy::Ref(false, RustTy::Text(Text::Str).boxed()),
                    (Some(TextAs::Unsized), RustTy::Text(_)) => RustTy::Text(Text::Str),
                    // Rust can write to the end of a `Vec<u8>`, and a `[u8]` has no end to write to.
                    (Some(TextAs::Unsized), RustTy::Vec(t)) if !has_ask(name, &["Write"]) => RustTy::Slice(t),
                    (_, t) => t,
                };

                (name.clone(), t)
            })
            .collect();
        self.learn_moved_on(f, &args, &mut types);
        learn_parsers(f, &parsers, &mut types);
        self.learn_like(f, &known, &mut types);
        let has_lent_items = self.learn_items(f, &actual, &mut types) || learn_tuples(def, f, &mut types);
        self.learn_same(f, &mut types);
        let known = types.len();

        for name in lent {
            if let Some(list) = types.remove(name) {
                types.insert(name.clone(), RustTy::Ref(false, list.boxed()));
            }
        }

        // The checker leaves out the borrows, and a written type has them.
        if let Some((taken, is)) = self.annotated.get(span) {
            let mut given = Some(&f.ret);

            for _ in 0..*taken {
                given = match given {
                    Some(RustTy::Option(t) | RustTy::Result(t, _)) => Some(t),
                    _ => None,
                };
            }

            if let Some(given) = given {
                let is = self.crates.inside(is);
                let is_said = |name: &String| !f.params.iter().any(|t| t.mentions(name));
                let known =
                    given.filled_as(&is).filter(|_| is.any(&|t| matches!(t, RustTy::Ref(..)))).unwrap_or_default();
                types.extend(known.into_iter().filter(|(name, _)| is_said(name)));
                self.crates.learn_sources(given, &is, &mut types);
            }
        }

        if let Some(h) = &hint {
            self.crates.learn_sources(&f.ret, &self.crates.inside(h), &mut types);
        }

        let lends = self.lent_texts.get(span).cloned();

        if lends.is_some() {
            for (name, t) in &mut types {
                match (t, lent_by_fun.get(name)) {
                    // A crate that only passes it on doesn't look into it.
                    (RustTy::Core(_), Some(_)) => {}
                    (t, Some(lent)) => *t = self.crates.in_field(lent),
                    (t, None) => *t = with_items_lent(t),
                }
            }
        }

        let (lends, needed) = (lends.is_some(), lends.flatten());

        // Rust can't find these by itself.
        let brackets = if types.len() > known || has_lent_items { f.brackets.clone() } else { vec![] };
        let brackets = brackets.iter().map(|t| t.with(&types)).collect();

        let skipped = f.params.len() - args.len();

        for ((_, a), t) in args.iter().zip(&f.params[skipped..]) {
            match a {
                Arg::Ast(e) => learn_lengths(t, e, &f.ret, &mut types),
                Arg::Core(x) => learn_length_of_side(t, x, def, &mut types),
            }
        }

        // `let [a, b] = …` says how many a `[T; N]` has.
        if let Some((_, pat)) = self.taken_apart.as_ref().filter(|t| t.0 == *span) {
            learn_items(&f.ret, pat, &mut types);
        }

        // The same for each part of a tuple that is written out.
        for ((_, a), t) in args.iter().zip(&f.params[skipped..]) {
            let RustTy::Tuple(ts) = t else { continue };

            for (t, len) in ts.iter().zip(written_lengths(a)) {
                let (RustTy::Param(name), Some(len)) = (t, len) else { continue };
                let is_array = f.generics.iter().any(|g| g.name == *name && g.is_array);

                if let (true, Some(RustTy::Vec(item))) = (is_array, types.get(name)) {
                    let array = RustTy::Array(item.clone(), len.to_string());
                    types.insert(name.clone(), array);
                }
            }
        }

        // `[a, b]` is an array for a trait that a `Vec` doesn't have, and an
        // empty one, whose items have no type, is `()`.
        for ((_, a), t) in args.iter_mut().zip(&f.params[skipped..]) {
            let RustTy::Param(name) = t else { continue };
            let Some(RustTy::Vec(item)) =
                types.get(name).filter(|_| f.generics.iter().any(|g| g.name == *name && g.is_array))
            else {
                continue;
            };
            let items = if let Arg::Ast(e) = a { Some(*e) } else { None };
            // `&[a, b]`: a borrow of a written-out list, lent as an array of borrows.
            let borrowed = match items.map(|e| &e.kind) {
                Some(ExprKind::Ref { mutable: false, expr }) => Some(&**expr),
                _ => None,
            };
            let written = borrowed.or(items).map(|e| &e.kind);

            match written {
                Some(ExprKind::Array(items)) if items.is_empty() => {
                    types.insert(name.clone(), RustTy::Unit);
                    *a = Arg::Core(unit(span));
                }
                Some(ExprKind::Array(items)) => {
                    let of = match borrowed {
                        Some(_) => lent_item(item),
                        None => (**item).clone(),
                    };
                    let array = RustTy::Array(of.boxed(), items.len().to_string());
                    let ty = match borrowed {
                        Some(_) => RustTy::Ref(false, array.boxed()),
                        None => array,
                    };
                    types.insert(name.clone(), ty);
                }
                _ => {
                    let e =
                        self.error("missing-impl", span, "this Rust function takes a list only if it is written out");
                    e.help = Some("write the items in the call, as in `[a, b]`".into());
                    types.insert(name.clone(), RustTy::Unit);
                    *a = Arg::Core(unit(span));
                }
            }
        }

        // A new text that the result can keep goes to Rust as a `String`, and so do those of a
        // new list.
        for (i, (_, a)) in args.iter_mut().enumerate() {
            let (name, is_list) = match &f.params[i + skipped] {
                RustTy::Param(name) => (name, false),
                RustTy::Iter(item) | RustTy::Vec(item) => match &**item {
                    RustTy::Param(name) => (name, true),
                    _ => continue,
                },
                _ => continue,
            };
            let takes_string = f.generics.iter().any(|g| g.name == *name && g.takes_string);
            let is_lent = matches!(types.get(name), Some(RustTy::Ref(false, t)) if matches!(**t, RustTy::Text(_)));

            if !takes_string || !is_lent || !f.lends.iter().any(|l| l.0 == i + skipped) {
                continue;
            }

            let x = self.arg(a, None);
            let is_text = match &x.ty {
                Ty::Vector(item) if is_list => **item == Ty::Str,
                t => *t == Ty::Str,
            };

            if is_text && !is_place(&x) && !matches!(x.kind, Kind::Str(_)) {
                types.insert(name.clone(), RustTy::Text(Text::String));
            }

            *a = Arg::Core(x);
        }

        // What goes into a text or a list of Rust's texts is one of Rust too.
        for (all, ask) in &f.asks {
            let Ask::Extend(RustTy::Param(item)) = ask else { continue };
            let holds_text = matches!(types.get(all), Some(RustTy::Text(_)))
                || matches!(types.get(all), Some(RustTy::Vec(of)) if matches!(**of, RustTy::Text(_)));

            if holds_text && types.get(item) == Some(&RustTy::Core(Ty::Str)) {
                types.insert(item.clone(), RustTy::Text(Text::String));
            }
        }

        self.check_asks(&f.asks, &types, span);

        for (name, ask) in f.asks.iter().filter(|_| needed.is_some()) {
            let Ask::Collect(item) = ask else { continue };
            let item = self.crates.settled(&item.with(&types));

            if let Some(RustTy::Vec(of)) = types.get_mut(name).filter(|t| t.any(&is_lent_text)) {
                **of = with_texts_kept(&item, of);
            }
        }

        let filled = |s: &mut Self, t: &RustTy| s.settled_type(&t.with(&types));

        let path = match &f.path {
            Path::Method(of, tr, name) => {
                let tr = tr.as_ref().map(|(p, ts)| (p.clone(), ts.iter().map(|t| filled(self, t)).collect()));
                let of = filled(self, of);
                let of = match receiver.as_ref().filter(|_| tr.is_some()) {
                    Some(is) => self.called_on(of, is, name, span),
                    None => of,
                };
                Path::Method(of, tr, name.clone())
            }
            p => p.clone(),
        };

        // Rust can ask a type of the program for something without a value of it.
        if let Path::Method(RustTy::Twin(of), ..) = &path {
            self.need_twin(of);
        }

        let params: Vec<RustTy> = f.params.iter().map(|t| filled(self, t)).collect();
        let ret = filled(self, &f.ret);
        let ret = if lends { with_texts_kept(&ret, needed.as_ref().unwrap_or(&ret)) } else { ret };
        // In `parser.parse text`, the parser knows that it gives a `&str`, and a written type wants it.
        let is_object = matches!(&receiver, Some(RustTy::Named(n, _)) if trait_of_object(n).is_some());
        let ret = match self.annotated.get(span).filter(|_| is_object || !parsers.is_empty()) {
            Some((0, is)) => with_texts_kept(&ret, &self.crates.inside(is)),
            _ => ret,
        };
        let of = if let Path::Method(of, ..) = &path { Some(of) } else { None };
        self.check_keys(params.iter().chain([&ret]).chain(of), span);

        // Rust's `Cursor<&mut Vec<u8>>` writes through a trait that is private, and
        // Nozomi's list is not Rust's `Vec`. The list has to belong to the `Cursor`.
        let is_borrowed_list = |t: &RustTy| matches!(t, RustTy::Ref(true, inside) if matches!(&**inside, RustTy::Core(Ty::Vector(_)) | RustTy::Vec(_)));
        let is_cursor = |t: &RustTy| match t {
            RustTy::Named(n, args) => {
                let path = self.crates.types.get(n).map(|t| t.path.as_str());
                path == Some("::std::io::Cursor") && args.iter().any(is_borrowed_list)
            }
            _ => false,
        };

        if is_cursor(&ret) {
            let skipped = f.params.len() - args.len();
            let at =
                params.iter().position(is_borrowed_list).and_then(|i| i.checked_sub(skipped)).and_then(|i| args.get(i));
            let span = at.map_or(span.clone(), |(_, a)| match a {
                Arg::Ast(e) => e.span.clone(),
                Arg::Core(x) => x.span.clone(),
            });
            let e = self.error(
                "missing-impl",
                &span,
                "a `Cursor` can't write to a `&mut Vector<u8>`: it has to own the list",
            );
            e.help = Some("write `Cursor.new out` without `&mut`, and get the list back with `.into_inner`".into());
        }

        if let Some(n) = params.iter().chain([&ret]).chain(of).find_map(|t| self.unknown_number(t)) {
            let e = self.error(
                "annotation-needed",
                span,
                format!("the number `{n}` in a type of this Rust call isn't known"),
            );
            e.help = Some(match &ret {
                t if t.any(&|t| matches!(t, RustTy::Array(_, len) if *len == n)) => {
                    "take the list apart here, as in `let [a, b] = …`".into()
                }
                _ => "write the type of an argument or the result, as in `let m: Matrix<f64, 3> = …`".into(),
            });
            // What takes a tuple apart needs one.
            return match &ret {
                RustTy::Tuple(_) => ex(Kind::Todo, self.taken(&ret, span), span),
                _ => unit(span),
            };
        }

        // The error for an own `impl` that needs a copy says it already.
        let is_said = self.notes.errors.last().is_some_and(|e| e.span == *span);

        if let Some(t) = params.iter().find_map(|t| self.not_lent(t, &path)).filter(|_| !is_said) {
            let e = self.error("missing-impl", span, format!("Rust gets a copy of a `{t}`, which can't be copied"));
            e.help = Some("it holds a Rust value without `Clone`".into());
        }

        let mut xs = Vec::new();
        let mut rest = params.iter();

        if let Some(recv) = recv {
            // A method of a derive needs the twin.
            let t = self.plain(rest.next().expect("a method has a receiver"), span);
            xs.push(match def.receiver {
                Some(Receiver::RefMut) => self.borrow_mut(recv),
                Some(Receiver::Ref) => self.borrow(recv),
                _ => self.own_as(recv, &t),
            });
        }

        let mut places = Vec::new();

        for ((_, a), t) in args.iter().zip(rest) {
            if let (Arg::Core(x), Some(RustTy::Fn(..))) = (a, parsers.get(&xs.len())) {
                places.push(xs.len());
                xs.push(x.clone());
                continue;
            }

            if let Some(place) = self.same_in_rust(a, t) {
                places.push(xs.len());
                xs.push(place);
                continue;
            }

            if let RustTy::Core(Ty::Fn(..)) = t {
                self.unsupported(span, "a function for this Rust parameter, whose type Rust leaves open");
                return unit(span);
            }

            if let Arg::Ast(e) = a {
                self.check_lengths(t, e);
            }

            xs.push(self.given(a, t, span));
        }

        self.walk_through(&f.walks, &walks, &mut xs);
        let mut params = params;

        for (i, (x, t)) in xs.iter_mut().zip(&mut params).enumerate() {
            if places.contains(&i) {
                *t = RustTy::Core(x.ty.clone());
            } else if let Some(list) = list_of_rust(x, t) {
                *t = RustTy::Core(list.ty.clone());
                *x = list;
            } else if let Some(item) = self.item_not_copied(x, t) {
                let e = self.error(
                    "missing-impl",
                    &x.span,
                    format!("Rust gets a copy of each `{item}`, which can't be copied"),
                );
                e.help = Some("give it the list where it is, as in `&post.lines`, without a name for it".into());
            }
        }

        if is_seen && xs.iter().any(|x| matches!(x.ty, Ty::Future(_))) {
            let name = def.name.rsplit('.').next().unwrap_or_default();
            let e =
                self.error("blocking-wait", span, format!("`{name}` keeps the thread that this task needs to go on"));
            e.help = Some(format!("write `await` in place of `{name}`"));
        }

        let ty = self.taken(&ret, span);
        let ty = if f.is_async { Ty::Future(bx(ty)) } else { ty };
        // Of a function with more arguments, such as a method, nobody knows what else it goes on with.
        let keeps_thread = keeps_thread && matches!((&path, &f.params[..]), (Path::Free(_), [RustTy::Param(_)]));
        let call = RustFn { path, params, ret, brackets, keeps_thread, ..f.clone() };
        ex(Kind::Rust(bx(call), xs), ty, span)
    }

    /// `tuple_windows` makes a `T: TupleCollect<Item = Self::Item>`: with items that are borrowed
    /// texts, so are those of the `T`. Is there one?
    fn learn_items(&self, f: &RustFn, actual: &[Ty], types: &mut HashMap<String, RustTy>) -> bool {
        for (t, is) in f.params.iter().zip(actual) {
            let (RustTy::Iter(item), Ty::Vector(is)) = (t, is) else { continue };
            let RustTy::Assoc(family, of) = &**item else { continue };
            let [RustTy::Param(name)] = &of[..] else { continue };
            let Some(made) = types.get(name).filter(|_| !self.is_copy(is.strip())) else { continue };

            for family in self.crates.families.get(family).into_iter().flatten() {
                let RustTy::Param(part) = &family.is else { continue };

                if family.args[0].filled_as(made).is_some() {
                    let known = [(part.clone(), self.crates.inside(is))].into_iter().collect();
                    types.insert(name.clone(), family.args[0].with(&known));
                    return matches!(**is, Ty::Ref(_));
                }
            }
        }

        false
    }

    /// The type parameters for which a function among the arguments gives something with a borrow
    /// in it, which the checker leaves out: the `T` of `make: impl FnOnce() -> T`.
    fn lent_by_functions(
        &mut self,
        f: &RustFn,
        ps: &[check::FnParam],
        args: &Args<'a>,
        actual: &[Ty],
    ) -> HashMap<String, Ty> {
        let skipped = f.params.len() - args.len();
        let mut found = Subst::default();

        for (i, (_, a)) in args.iter().enumerate() {
            let (check::Ty::Fn(_, ret), Ty::Fn(given, gives)) = (&ps[i + skipped].ty, actual[i + skipped].strip())
            else {
                continue;
            };
            let held = self.held_result(a, given, gives);
            self.learn_inside(ret, &held, &mut found);
        }

        let mut lent = found.params;
        lent.retain(|_, t| self.holds(t));
        lent.into_iter().map(|(id, t)| (self.t.params[id as usize].0.clone(), t)).collect()
    }

    /// The `from` whose parameter takes this argument, and its type parameters. `known` are
    /// those of the first one, which can have other names.
    fn version_for<'f>(
        &mut self,
        many: &'f [RustFn],
        known: &HashMap<String, RustTy>,
        (given, is_lent): (&Ty, bool),
        written: Option<E>,
        wanted: Option<&Ty>,
        span: &Span,
    ) -> Option<(&'f RustFn, Vec<(String, Ty)>)> {
        let of = |f: &RustFn| if let Path::Method(of, ..) = &f.path { Some(of.clone()) } else { None };
        let whole = of(&many[0])?.with(known);
        let is_written = matches!(written.map(|e| &e.kind), Some(ExprKind::Array(_)));
        let is_std = matches!(&whole, RustTy::Named(n, _) if n.starts_with("Rust.std."));
        let is_text = matches!(written.map(|e| &e.kind), Some(ExprKind::Str(parts)) if parts.iter().all(|p| matches!(p, StrPart::Text(_))));

        // A list that is written out can be an array, and no other can.
        let rank = |t: &RustTy| match t {
            RustTy::Array(..) => {
                if is_written {
                    0
                } else {
                    2
                }
            }
            _ => 1,
        };
        // `From<Door>` and `From<&Door>` can both be there.
        let is_other_way = |f: &RustFn| match &f.params[0] {
            RustTy::Named(..) => is_lent,
            RustTy::Ref(_, t) if matches!(**t, RustTy::Named(..)) => !is_lent,
            _ => false,
        };
        // Only a text that is written out lasts that long.
        let is_too_short = |f: &RustFn| f.is_static && !is_text;

        let fits = |l: &mut Self, f: &'f RustFn| {
            // An `Arc<[T]>` is an `Arc<Vector<T>>` here.
            let list = |t: &RustTy| if let RustTy::Slice(t) = t { RustTy::Vec(t.clone()) } else { t.clone() };
            let made = of(f)?;
            let mut own = made.map(&mut |t| list(t)).filled_as(&whole)?;
            let mut t = f.params[0].with(&own);
            let is_open = t.any(&|t| matches!(t, RustTy::Param(_)));

            // The argument says what the `I` of `impl<I: Into<IpAddr>> From<(I, u16)>` is.
            if is_open {
                let is_tuple = matches!(t, RustTy::Tuple(_));
                let given = with_arrays(l.crates.inside(given), written.filter(|_| is_tuple));
                let learned = t.filled_as(&given)?;

                // Nothing in Rust's library is made from a tuple with a `Vec`.
                if is_std && is_tuple && given.any(&|t| matches!(t, RustTy::Vec(_))) {
                    return None;
                }

                own.extend(learned);
                t = f.params[0].with(&own);
            }

            if l.plain(&t, span).strip() != given {
                return None;
            }

            let is_wanted = wanted.is_some_and(|wanted| l.plain(&made.with(&own), span) == *wanted.strip());
            let own = own.into_iter().map(|(name, t)| (name, t.exactly())).collect();
            // An `Arc<str>` comes before an `Arc<String>`, unless that is what it has to be.
            Some((
                (
                    !is_wanted,
                    is_too_short(f),
                    matches!(f.params[0], RustTy::Param(_)),
                    is_open,
                    is_other_way(f),
                    rank(&t),
                ),
                f,
                own,
            ))
        };

        let is_called = |f: &&RustFn| !matches!(&f.params[0], RustTy::Param(name) if name == ANY_FORM);
        let fitting = many.iter().filter(is_called).filter_map(|f| fits(self, f));
        fitting.min_by_key(|(rank, ..)| *rank).map(|(_, f, own)| (f, own))
    }

    /// The `W` of `BufWriter.new &mut out` is a `&mut Vector<u8>`, unless another argument
    /// says that it is the value. `values`: the types that are known without the arguments.
    fn learn_lent(&mut self, f: &RustFn, ps: &[check::FnParam], args: &Args<'a>, mut values: Subst, subst: &mut Subst) {
        let skipped = f.params.len() - args.len();
        let mut lent = Vec::new();

        for (i, (_, a)) in args.iter().enumerate() {
            let scheme = &ps[i + skipped].ty;
            let own = match (&f.params[i + skipped], scheme) {
                (RustTy::Param(name), check::Ty::Param(id)) => {
                    let is_other = |g: &Generic| g.name == *name && (g.function.is_some() || g.is_array);
                    Some(*id).filter(|_| !f.generics.iter().any(is_other))
                }
                // `stream.iter &names`: Rust gets a `&` of each item.
                (RustTy::Iter(item), check::Ty::Con(_, of)) if is_written_lent(a) => {
                    if let (RustTy::Param(_), [check::Ty::Param(id)], Ty::Vector(t)) =
                        (&**item, &of[..], self.lent_type(a).strip().clone())
                    {
                        if !self.is_copy(&t) {
                            lent.push((*id, t.by_ref()));
                            continue;
                        }
                    }

                    None
                }
                _ => None,
            };
            let ty = own.map(|_| self.lent_type(a));

            match (own, ty) {
                (Some(id), Some(ty @ Ty::RefMut(_))) => lent.push((id, ty)),
                (Some(id), Some(Ty::Ref(t))) if !self.is_copy(&t) && *t != Ty::Str => lent.push((id, t.by_ref())),
                (Some(id), Some(t)) if self.stays_lent(f, &f.params[i + skipped], t.strip(), a) => {
                    lent.push((id, t.strip().clone().by_ref()))
                }
                _ => {
                    let ty = self.arg_type(a);
                    self.learn(scheme, &ty, &mut values);
                }
            }
        }

        for (id, ty) in lent.into_iter().filter(|(id, _)| !values.params.contains_key(id)) {
            subst.params.insert(id, ty);
        }
    }

    /// Is this borrow of a value that can be copied one in Rust too? It is if only the borrow has what
    /// the function asks for, or if that can't be known and the program writes a `&`.
    fn stays_lent(&mut self, f: &RustFn, param: &RustTy, t: &Ty, a: &Arg<'a>) -> bool {
        let (RustTy::Param(param), Ty::Named(name, _)) = (param, t) else { return false };
        let Some(about) = self.crates.types.get(name) else { return false };
        let has = |ask: &Ask| match ask {
            Ask::Lent(_, names) => names.contains(&about.declared),
            Ask::Hidden => is_written_lent(a),
            _ => false,
        };
        f.asks.iter().any(|(of, ask)| of == param && has(ask)) && self.is_lent(a)
    }
    /// Is it a borrow, also of what can be copied?
    fn is_lent(&mut self, a: &Arg<'a>) -> bool {
        match a {
            Arg::Ast(ast::Expr { kind: ExprKind::Ref { mutable, .. }, .. }) => !mutable,
            Arg::Ast(e) => self.tried(|l| Some(l.expr(e, None).ty)).is_some_and(|t| matches!(t, Ty::Ref(_))),
            Arg::Core(x) => matches!(x.ty, Ty::Ref(_)),
        }
    }

    /// A number in this type that nothing says yet: the `N` of a `[T; N]`.
    fn unknown_number(&self, t: &RustTy) -> Option<String> {
        match t {
            RustTy::Array(_, len) if len.parse::<usize>().is_err() && len != ANY_LENGTH => return Some(len.clone()),
            RustTy::Named(n, args) => {
                let numbers = &self.crates.types.get(n)?.numbers;
                let unknown = args.iter().zip(numbers).find(|(t, is)| **is && !matches!(t, RustTy::Number(_)));

                if let Some((t, _)) = unknown {
                    return Some(if let RustTy::Param(p) = t { p.clone() } else { "N".into() });
                }
            }
            _ => {}
        }

        t.parts().into_iter().find_map(|t| self.unknown_number(t))
    }

    /// The version of a method that this Rust type has: `deref` of a
    /// `Matrix<f64, 2>`, and of a `Matrix<f64, 3>`.
    fn rust_version(&mut self, n: &str, name: &str, of: &Ty) -> Option<&'a FnDef> {
        let of = Some(self.crates.inside(of)).filter(|_| is_rust(of))?;
        let ms = self.t.methods.get(n)?.iter().map(|m| m.0).filter(|d| is_version_of(&d.name, name));
        let fits = ms.filter_map(|d| match &self.crates.fns[&format!("{n}.{}", d.name)][0].path {
            Path::Method(is_for, tr, _) if is_for.covers(&of) => {
                let is_of_crate = tr.as_ref().is_some_and(|(tr, _)| !tr.starts_with("::std::"));
                Some(((is_of_crate, is_for.params()), d))
            }
            _ => None,
        });
        // One of Rust's library, and of those the one that says most about the type.
        fits.min_by_key(|f| f.0).map(|f| f.1)
    }

    /// `text.parse` for a type with Rust's `FromStr`. An error is a text, as for a number.
    pub(super) fn rust_parse(&mut self, text: Expr, to: &Ty, span: &Span) -> Expr {
        let Ty::Named(n, _) = to else { return unit(span) };
        let is_from_str = |path: &Path| matches!(path, Path::Method(_, Some((tr, _)), _) if tr.ends_with("::FromStr"));

        let Some(def) = self
            .rust_version(n, "from_str", to)
            .filter(|d| is_from_str(&self.crates.fns[&format!("{n}.{}", d.name)][0].path))
        else {
            let inside = self.crates.inside(to);

            if self.crates.parsed.contains(&inside) && matches!(inside, RustTy::Twin(_)) {
                let path =
                    Path::Method(inside.clone(), Some(("::std::str::FromStr".into(), vec![])), "from_str".into());
                let of_text = RustTy::Ref(false, RustTy::Text(Text::Str).boxed());
                let ret = RustTy::Result(inside.boxed(), RustTy::Error.boxed());
                let ty = self.taken(&ret, span);
                let made = made(path, vec![of_text], vec![text], ret, ty, span);
                return ex(Kind::Std("rust.parsed", vec![made]), Ty::Result(bx(to.clone()), bx(Ty::Str)), span);
            }

            if self.crates.parsed.contains(&inside) {
                return ex(Kind::Std("rust.parse", vec![text]), Ty::Result(bx(to.clone()), bx(Ty::Str)), span);
            }

            let message = format!("a text can't be parsed into a `{to}`: Rust's `FromStr` isn't there for it");
            self.error("missing-impl", span, message);
            return ex(Kind::Todo, Ty::Result(bx(to.clone()), bx(Ty::Str)), span);
        };

        let owner = Owner { name: n.clone(), ty: Some(to.clone()) };
        let made = self.call_rust(def, Some(owner), None, vec![(None, Arg::Core(text))], None, None, span);

        let has_text = match &made.ty {
            Ty::Result(_, e) => match &**e {
                Ty::Named(n, _) => self.crates.types.get(n).is_some_and(|t| t.display),
                Ty::Str => return made,
                e => *e == Ty::Error,
            },
            _ => false,
        };

        if !has_text {
            let e = self.error("unsupported", span, "the error of this `parse` can't be shown as a text");
            e.help = Some(format!("call `{n}.from_str`, which gives the error itself"));
            return unit(span);
        }

        ex(Kind::Std("rust.parsed", vec![made]), Ty::Result(bx(to.clone()), bx(Ty::Str)), span)
    }

    /// The method that a Rust trait has for this type of the program. The checker has `chosen` one of
    /// that trait, and here the type is known better.
    pub(super) fn trait_impl(&mut self, name: &str, chosen: &str, x: &Expr, span: &Span) -> Option<&'a FnDef> {
        let mut best: Option<(usize, &'a FnDef)> = None;
        let of_trait = |crates: &Crates, full: &str| crates.trait_methods.get(full).map(|tr| tr.name.clone());
        let tr = of_trait(self.crates, chosen);

        for i in 0.. {
            let Some(def) = self.t.free_fns.get(&format!("Rust.({name}).{i}")).copied() else { break };

            if of_trait(self.crates, &def.name) != tr {
                continue;
            }

            let first = self.crates.fns[&def.name][0].params[0].clone();
            let check::Ty::Fn(ps, _) = self.signature(def) else { continue };
            let mut subst = Subst::default();
            self.learn(&ps[0].ty, x.ty.strip(), &mut subst);
            let types = subst.params.iter();
            let types = types.map(|(id, t)| (self.t.params[*id as usize].0.clone(), self.crates.inside(t))).collect();
            let of = self.settled_type(&with_given_items(&first, x.ty.strip(), self.crates).with(&types));
            // A Vector is a `[u8]`, and no `[u8; N]`.
            let known = !of.any(&|t| matches!(t, RustTy::Param(_))) && self.unknown_number(&of).is_none();
            // `impl<T> Trait for T` comes after one for exactly this type.
            let any = matches!(&first, RustTy::Param(_))
                || matches!(&first, RustTy::Ref(_, t) if matches!(**t, RustTy::Param(_)));
            // One for a `(u16, T)` says more than one for an `(A, B)`.
            let open = def.generics.iter().filter(|g| first.mentions(g)).count();
            let is_better = best.is_none_or(|b| !any && open <= b.0);

            // A function goes to Rust as it is.
            let is_function = any && matches!(x.ty.strip(), Ty::Fn(..));

            if known && is_better && (is_function || self.is_type_ignoring_borrows(&of, x.ty.strip(), span)) {
                best = Some((if any { usize::MAX } else { open }, def));
            }
        }

        best.map(|b| b.1)
    }

    // ------------------------------------------------------------- operators

    /// Is this type one of Rust, or does a derive give it this operator?
    pub(super) fn has_rust_operator(&self, key: &str, t: &Ty) -> bool {
        let t = t.strip();
        let all = (0..).map_while(|i| self.crates.fns.get(&format!("Rust.{key}.{i}")));
        let is_for_it = |f: &Vec<RustFn>| match &f[0].params[0] {
            RustTy::Twin(of) => of == t,
            RustTy::Ref(_, of) => matches!(&**of, RustTy::Twin(of) if of == t),
            _ => false,
        };

        is_rust(t) || matches!(t, Ty::Named(..)) && all.into_iter().any(is_for_it)
    }

    /// Is there an impl of this operator for these values?
    pub(super) fn has_operator(&mut self, key: &str, args: &[&Expr], span: &Span) -> bool {
        self.rust_impl(key, args, None, span).is_some()
    }

    /// The impl that takes these values. Rust often has four: `a * b`,
    /// `&a * b`, `a * &b` and `&a * &b`. A variable is lent if one allows it. With `made`, only
    /// one that gives this type.
    pub(super) fn rust_impl(&mut self, key: &str, args: &[&Expr], made: Option<&Ty>, span: &Span) -> Option<&'a FnDef> {
        let mut best: Option<(usize, &'a FnDef)> = None;

        for i in 0.. {
            let Some(def) = self.t.free_fns.get(&format!("Rust.{key}.{i}")).copied() else { break };
            let f = &self.crates.fns[&def.name][0];
            let check::Ty::Fn(ps, _) = self.signature(def) else { continue };
            let mut subst = Subst::default();

            for (p, a) in ps.iter().zip(args) {
                self.learn(&p.ty, &a.ty, &mut subst);
            }

            let types = subst.params.iter();
            let types = types.map(|(id, t)| (self.t.params[*id as usize].0.clone(), self.crates.inside(t))).collect();
            let params: Vec<RustTy> = f.params.iter().map(|p| self.settled_type(&p.with(&types))).collect();
            let known = |t: &RustTy| !t.any(&|t| matches!(t, RustTy::Param(_)));
            let ret = self.settled_type(&f.ret.with(&types));
            let fits = params.iter().zip(args).all(|(p, a)| known(p) && self.is_type(p, a.ty.strip(), span))
                && made.is_none_or(|t| self.is_type(&ret, t, span));

            if !fits || params.len() != args.len() {
                continue;
            }

            let wrong = params.iter().zip(args).filter(|(p, a)| {
                let lent = !self.is_copy(a.ty.strip()) && (matches!(a.ty, Ty::Ref(_) | Ty::RefMut(_)) || is_place(a));
                lent != matches!(p, RustTy::Ref(..))
            });
            let wrong = wrong.count();

            if best.is_none_or(|b| wrong < b.0) {
                best = Some((wrong, def));
            }
        }

        best.map(|b| b.1)
    }

    pub(super) fn rust_operator(&mut self, key: &str, args: Vec<Expr>, span: &Span) -> Expr {
        let Some(def) = self.rust_impl(key, &args.iter().collect::<Vec<_>>(), None, span) else {
            self.unsupported(span, "this operator on a Rust type");
            return unit(span);
        };
        let args = args.into_iter().map(|a| (None, Arg::Core(a))).collect();
        self.call_rust(def, None, None, args, None, None, span)
    }

    /// `x[i]` on a Rust value, or the place it names when it will change.
    pub(super) fn rust_index(&mut self, x: Expr, i: Expr, changes: bool, span: &Span) -> Expr {
        if changes {
            let has_index = self.has_operator(INDEX_MUT, &[&x, &i], span);

            if !has_index && self.rust_target(&x, false, span).is_some() && self.rust_target(&x, true, span).is_none() {
                self.only_lends(&x.ty, &x.span);
                return unit(span);
            }

            let x = self.borrow_mut(x);

            if !has_index {
                // The list a `DerefMut` leads to.
                if let Some(list) = self.rust_target(&x, true, span) {
                    if let Ty::Vector(t) = list.ty.strip().clone() {
                        if matches!(i.ty, Ty::Range(_)) {
                            return ex(Kind::Index(bx(list), bx(i)), vector(*t), span);
                        }

                        let i = self.own_as(i, &Ty::Int("usize"));
                        return ex(Kind::Index(bx(list), bx(i)), *t, span);
                    }

                    return self.rust_index(list, i, true, span);
                }

                self.unsupported(span, "a change through this index");
                return unit(span);
            }

            let place = self.rust_operator(INDEX_MUT, vec![x, i], span);

            if !matches!(place.ty, Ty::RefMut(_)) {
                return place;
            }

            return deref_all(place);
        }

        if !self.has_operator(INDEX, &[&x, &i], span) {
            // The list a `Deref` leads to.
            if let Some(list) = self.rust_target(&x, false, span) {
                return match list_in_rust(&list) {
                    Some((there, item)) => self.part_in_rust(there, &item, i, span),
                    None => self.rust_index(list, i, false, span),
                };
            }
        }

        if matches!(i.kind, Kind::Std("places.from", _)) {
            self.unsupported(&i.span, "a range without an end here");
            return unit(span);
        }

        self.rust_operator(INDEX, vec![x, i], span)
    }

    /// `list[i]` or `list[2..]` of such a list: only that part is copied.
    pub(super) fn part_in_rust(&mut self, list: Expr, item: &RustTy, i: Expr, span: &Span) -> Expr {
        let is_part = matches!(i.ty, Ty::Range(_));
        let i = if is_part { i } else { self.own_as(i, &Ty::Int("usize")) };
        let t = if is_part { RustTy::Slice(item.clone().boxed()) } else { item.clone() };
        let ty = self.plain(&t, span);
        let place = ex(Kind::Index(bx(list), bx(i)), ty, span);
        self.lent_part(place, t, span)
    }

    /// A place inside a value that Rust lends.
    fn lent_part(&mut self, place: Expr, t: RustTy, span: &Span) -> Expr {
        if t.is_same() && !t.holds_borrow() {
            return place;
        }

        let t = RustTy::Ref(false, t.boxed());
        let ty = self.taken(&t, span);
        ex(Kind::FromRust(t, bx(self.borrow(place))), ty, span)
    }

    /// An expression whose value will change: `v["a"]` is then a place in `v`.
    pub(super) fn changing(&mut self, e: E<'a>) -> Expr {
        match &e.kind {
            ExprKind::Index(base, i) if is_rust(self.type_of(base).strip()) => {
                let (x, i) = (self.changing(base), self.places(i));
                self.rust_index(x, i, true, &e.span)
            }
            ExprKind::Index(base, i)
                if self.crates.is_used() && matches!(self.type_of(base).strip(), Ty::Vector(_)) =>
            {
                let mut list = self.changing(base);
                let Ty::Vector(t) = list.ty.strip().clone() else { return self.expr(e, None) };

                // Rust can have the list as it is here, behind the guard of a lock.
                let is_behind = matches!(start(&mut list.clone()).kind, Kind::Rust(..));

                if !is_behind && !starts_in_rust(&mut list) {
                    return self.expr(e, None);
                }

                let i = self.places(i);

                if matches!(i.ty, Ty::Range(_)) {
                    return ex(Kind::Index(bx(list), bx(i)), vector(*t), &e.span);
                }

                let i = self.own_as(i, &Ty::Int("usize"));
                ex(Kind::Index(bx(list), bx(i)), *t, &e.span)
            }
            ExprKind::Unary(UnOp::Deref, x) if is_rust(self.type_of(x).strip()) => {
                let x = self.changing(x);
                self.rust_target(&x, true, &e.span).map_or(x, deref_all)
            }
            ExprKind::Field(base, name)
                if self.crates.is_used() && matches!(self.type_of(base).strip(), Ty::Tuple(_)) =>
            {
                let mut x = self.changing(base);
                in_its_place(&mut x);
                self.member(x, name, e, vec![], None, e, None)
            }
            ExprKind::Field(base, name) if matches!(self.type_of(base).strip(), Ty::Named(..)) => {
                let of = self.type_of(base);

                if self.only_reads(&of, name) {
                    return self.expr(e, None);
                }

                let mut x = self.changing(base);
                in_its_place(&mut x);

                while !self.has_own(x.ty.strip(), name) && !matches!(name.as_str(), "clone" | "share") {
                    let Some(target) = self.rust_target(&x, true, &e.span) else { break };
                    x = target;
                }

                self.member(x, name, e, vec![], None, e, None)
            }
            _ => self.expr(e, None),
        }
    }

    /// Is this a method that borrows a `t`, or what is behind it, and gives a value of its own?
    /// `state.names.lock` gives the lock's guard, and changing that doesn't change `state`.
    fn only_reads(&mut self, t: &Ty, name: &str) -> bool {
        let t = t.strip().clone();
        let Ty::Named(n, _) = &t else { return false };

        if self.has_own(&t, name) {
            let method = self.method_of(n, name);
            return method.is_some_and(|d| {
                d.receiver == Some(Receiver::Ref) && !matches!(d.ret, Some(crate::ast::Type::Ref { .. }))
            });
        }

        let target = self.rust_target(&ex(Kind::Todo, t.clone(), &(0..0)), false, &(0..0));
        target.is_some_and(|target| self.only_reads(&target.ty, name))
    }

    /// What `Deref` makes of a Rust value.
    pub(super) fn rust_target(&mut self, x: &Expr, changes: bool, span: &Span) -> Option<Expr> {
        let Ty::Named(n, _) = x.ty.strip().clone() else { return None };

        if let Kind::Local(guard) = &x.kind {
            if let Some(inside) = self.cx.taken_out.get(guard).cloned() {
                return Some(self.local(&inside, span));
            }
        }

        let name = if changes { "deref_mut" } else { "deref" };
        let def = self.rust_version(&n, name, x.ty.strip())?;
        Some(self.call_rust(def, Some(n.into()), Some(x.clone()), vec![], None, None, span))
    }

    /// The future that a value of a Rust type becomes, if it can.
    pub(super) fn rust_future(&mut self, x: &Expr, span: &Span) -> Option<Expr> {
        let of = x.ty.strip().clone();
        let Ty::Named(n, _) = &of else { return None };
        let def = self.rust_version(n, INTO_FUTURE, &of)?;
        let x = self.own_as(x.clone(), &of);
        Some(self.call_rust(def, Some(n.clone().into()), Some(x), vec![], None, None, span))
    }

    /// An event of a `select` as a future. The checker knows the ones of Nozomi's library, and one
    /// of a crate has to be a function that loses nothing when its future is dropped.
    pub(super) fn event(&mut self, x: Expr, written: &Arg<'a>) -> Expr {
        let Arg::Ast(e) = written else { return x };
        let f = if let ExprKind::Call(f, _) = &e.kind { f } else { *e };
        let is_method_of_rust = matches!(&f.kind, ExprKind::Field(of, _) if is_rust(self.type_of(of).strip()));

        let (name, event) = match &x.kind {
            Kind::Rust(f, _) => (name_of(&f.path), self.crates.event(f)),
            _ if is_method_of_rust => ("this".into(), Event::Unknown),
            _ => return x,
        };

        match event {
            Event::Known => {}
            Event::OtherVersion(krate, checked, used) => {
                let message = format!("a `select` can't wait for {name} of `{krate} {used}` yet");
                self.error("type-mismatch", &x.span, message).help = Some(format!(
                    "Nozomi knows that `{krate} {checked}` loses nothing here: use that version, or `race` and an enum \
                     of events if the documentation still says that this is cancel safe"
                ));
            }
            Event::Unknown => {
                let message = format!(
                    "a `select` can't wait for {name}: if another event is first, it is dropped, and what it did by \
                     then could be lost"
                );
                self.error("type-mismatch", &x.span, message).help = Some(
                    "do it in a task that sends its result to a channel. If its documentation says that nothing is \
                     lost, use `race` and an enum of events"
                        .into(),
                );
            }
        }

        let span = x.span.clone();
        self.rust_future(&x, &span).unwrap_or(x)
    }

    /// Does `Deref` lead from this Rust type to a Map?
    pub(super) fn is_map_behind(&mut self, t: &Ty) -> bool {
        let Ty::Named(n, _) = t else { return false };
        let deref = self.crates.fns.get(&format!("{n}.deref")).and_then(|fs| fs.first());
        deref.is_some_and(|f| matches!(&f.ret, RustTy::Ref(_, t) if matches!(**t, RustTy::Map(..) | RustTy::Param(_))))
            && {
                let x = ex(Kind::Todo, t.clone(), &(0..0));
                self.rust_target(&x, false, &(0..0)).is_some_and(|t| matches!(t.ty, Ty::Map(..)))
            }
    }

    pub(super) fn rust_method_changes(&self, t: &Ty, name: &str) -> bool {
        let Ty::Named(n, _) = t.strip() else { return false };
        let ms = self.t.methods.get(n).filter(|_| is_rust(t.strip()));
        ms.is_some_and(|ms| ms.iter().any(|(d, _)| d.name == name && matches!(d.receiver, Some(Receiver::RefMut))))
    }
    /// The same for a type of the program.
    fn own_method_changes(&self, t: &Ty, name: &str) -> bool {
        let Ty::Named(n, _) = t.strip() else { return false };
        !is_rust(t.strip()) && self.method_of(n, name).is_some_and(|d| d.receiver == Some(Receiver::RefMut))
    }
    /// Does this method change a value that can be another one in Rust?
    pub(super) fn changes_outside(&self, t: &Ty, name: &str) -> bool {
        match t.strip() {
            Ty::Named(n, _) => self.crates.derives.contains_key(n) && self.own_method_changes(t, name),
            // `state.best.take`
            Ty::Option(_) => self.added_method_changes(t, name),
            t => self.method_changes(t, name),
        }
    }

    /// `x.name` where `name` belongs to a type that `Deref` leads to.
    pub(super) fn rust_deref(&mut self, x: &Expr, name: &str, span: &Span) -> Option<Expr> {
        let target = self.rust_target(x, false, span)?;

        if !self.changes_in_rust(&target.ty, name) {
            return Some(target);
        }

        self.rust_target(x, true, span).or_else(|| {
            self.only_lends(&x.ty, &x.span);
            Some(target)
        })
    }

    /// The error for a change of the value that an `Arc` or another type without `DerefMut`
    /// leads to.
    pub(super) fn only_lends(&mut self, pointer: &Ty, span: &Span) {
        let Ty::Named(full, _) = pointer.strip() else { return };
        let n = crate::link::short_name(full);

        let help = match n {
            _ if !full.starts_with("Rust.std.") => None,
            "Arc" => Some(
                "put it in a `Mutex` or an `RwLock`, as in `Arc.new (Mutex.new x)`, and change it with `.lock.unwrap`",
            ),
            "Rc" => Some("put it in a `RefCell`, as in `Rc.new (RefCell.new x)`, and change it with `.borrow_mut`"),
            "Ref" => Some("call `borrow_mut` instead of `borrow`"),
            "RwLockReadGuard" => Some("call `write` instead of `read`"),
            _ => None,
        };
        let message = match n {
            "Arc" | "Rc" => format!("the value in this `{n}` is shared, so it can't be changed"),
            _ => format!("this `{n}` only lends its value to read it, so it can't be changed"),
        };
        self.error("not-mutable", span, message).help = help.map(String::from);
    }

    /// Does the method `name` change a `t`, or what `Deref` leads to from there?
    pub(super) fn changes_in_rust(&mut self, t: &Ty, name: &str) -> bool {
        let t = t.strip();

        if !matches!(t, Ty::Named(..)) {
            return self.method_changes(t, name) || self.added_method_changes(t, name);
        }

        if self.has_own(t, name) {
            return self.rust_method_changes(t, name) || self.own_method_changes(t, name);
        }

        let x = ex(Kind::Todo, t.clone(), &(0..0));
        self.rust_target(&x, false, &(0..0)).is_some_and(|target| self.changes_in_rust(&target.ty, name))
    }

    /// Has a value of this type such a field or method itself?
    fn has_own(&mut self, t: &Ty, name: &str) -> bool {
        // `Solid.x` without `self` is only on the type.
        let method = if let Ty::Named(n, _) = t { self.method_of(n, name) } else { None };
        let is_method = method.is_some_and(|d| d.receiver.is_some()) && !self.is_meant_behind(t, name);
        is_method || self.variants(t).iter().any(|v| v.fields.iter().any(|f| f.name == name))
    }

    /// The same in the checker says why.
    pub(super) fn is_meant_behind(&mut self, t: &Ty, name: &str) -> bool {
        if !self.rust_method_changes(t, name) {
            return false;
        }

        let x = ex(Kind::Todo, t.clone(), &(0..0));
        let Some(Ty::Named(n, _)) = self.rust_target(&x, false, &(0..0)).map(|x| x.ty.strip().clone()) else {
            return false;
        };
        self.method_of(&n, name).is_some_and(|d| matches!(d.receiver, Some(Receiver::Ref)))
    }

    // ------------------------------------------------------------- types

    /// The type of a field, or of a part of a variant (`Array.0`).
    fn rust_field_type(&self, of: &Ty, key: &str) -> Option<RustTy> {
        let Ty::Named(n, args) = of else { return None };

        let generics = match (self.structs.get(n), self.enums.get(n)) {
            (Some(s), _) => &s.generics,
            (_, Some(e)) => &e.generics,
            _ => return None,
        };

        let types = generics.iter().cloned().zip(args.iter().map(|t| self.crates.inside(t))).collect();
        Some(self.crates.settled(&self.crates.types.get(n)?.fields.get(key)?.with(&types)))
    }

    pub(super) fn rust_variants(&mut self, t: &Ty) -> Vec<Variant> {
        let Ty::Named(n, _) = t else { return vec![] };

        let shapes: Vec<(String, bool, Vec<String>)> = match (self.structs.get(n), self.enums.get(n)) {
            (Some(s), _) => vec![(n.clone(), true, s.fields.iter().map(|f| f.0.clone()).collect())],
            (_, Some(e)) => e
                .variants
                .iter()
                .map(|v| match &v.payload {
                    VariantPayload::None => (v.name.clone(), false, vec![]),
                    VariantPayload::Tuple(ts) => {
                        (v.name.clone(), false, (0..ts.len()).map(|i| i.to_string()).collect())
                    }
                    VariantPayload::Record(fs) => (v.name.clone(), true, fs.iter().map(|f| f.0.clone()).collect()),
                })
                .collect(),
            _ => vec![],
        };

        let mut out = Vec::new();
        let is_struct = self.structs.contains_key(n);

        for (name, record, fields) in shapes {
            let mut all = Vec::new();

            for f in fields {
                let key = if is_struct { f.clone() } else { format!("{name}.{f}") };

                let ty = match self.rust_field_type(t, &key) {
                    Some(ty) => self.plain(&ty, &(0..0)),
                    None => Ty::Unit,
                };

                all.push(Field { name: f, ty, boxed: false });
            }

            out.push(Variant { name, record, fields: all });
        }

        out
    }

    pub(super) fn rust_field(&mut self, recv: Expr, name: &str, ty: Ty, span: &Span) -> Expr {
        let of = recv.ty.strip().clone();
        let place = ex(Kind::Field(bx(deref_all(recv)), name.to_string()), ty, span);

        match self.rust_field_type(&of, name) {
            Some(t) if !t.is_same() || t.holds_borrow() => {
                let t = RustTy::Ref(false, t.boxed());
                let ty = self.taken(&t, span);
                let place = self.borrow(place);
                ex(Kind::FromRust(t, bx(place)), ty, span)
            }
            _ => place,
        }
    }

    /// A field of a type with a Rust derive that Rust lends: only that field is copied.
    pub(super) fn twin_field(&mut self, recv: &Expr, name: &str, span: &Span) -> Option<Expr> {
        let (there, of) = there_in_rust(recv)?;

        let t = match &of {
            RustTy::Twin(own) => self.twin_field_type(own, name)?,
            RustTy::Tuple(ts) if has_twin(&of) => ts.get(name.parse::<usize>().ok()?)?.clone(),
            _ => return None,
        };

        let ty = self.plain(&t, span);
        let place = ex(Kind::Field(bx(there), name.to_string()), ty, span);
        Some(self.lent_part(place, t, span))
    }

    /// How many items a list has that Rust lends, without a copy of it.
    pub(super) fn count_in_rust(&mut self, list: &Expr, name: &str, ty: &Ty, span: &Span) -> Option<Expr> {
        let (there, item) = list_in_rust(list).filter(|(_, item)| !item.is_same())?;
        let (name, ret) = match name {
            "len" | "count" => ("len", "usize"),
            "is_empty" => ("is_empty", "bool"),
            _ => return None,
        };
        Some(Expr { span: span.clone(), ..of_slice(there, &item, name, RustTy::Prim(ret.into()), ty.clone()) })
    }

    /// What is in a Map that Rust lends, without a copy of it: in the one behind the guard of a lock.
    pub(super) fn found_in_rust(
        &mut self,
        map: &Expr,
        name: &str,
        args: &Args<'a>,
        ty: &Ty,
        span: &Span,
    ) -> Option<Expr> {
        let (there, of) = there_in_rust(map)?;
        let RustTy::Map(k, v) = &of else { return None };
        let is_text = matches!(**k, RustTy::Text(Text::String));
        let value = self.plain(v, span);
        let is_copied = self.is_copy(&value);

        let ret = match name {
            "len" => RustTy::Prim("usize".into()),
            "is_empty" | "contains_key" => RustTy::Prim("bool".into()),
            "get" if is_copied => RustTy::Core(Ty::Unit),
            "get" => RustTy::Option(RustTy::Ref(false, v.clone()).boxed()),
            _ => return None,
        };

        if !args.is_empty() && !is_text && !k.is_same() || name == "get" && is_copied && !v.is_same() {
            return None;
        }

        let key = if is_text { lent_text() } else { RustTy::Ref(false, k.clone()) };
        let key_ty = self.plain(k, span).by_ref();
        let ty = match name {
            "get" if is_copied => Ty::hidden(),
            "get" => self.taken(&ret, span),
            _ => ty.clone(),
        };
        let mut params = vec![RustTy::Core(Ty::hidden().by_ref())];
        let mut xs = vec![ex(Kind::Ref(bx(there)), Ty::hidden().by_ref(), span)];

        for (_, arg) in args {
            params.push(key.clone());
            xs.push(self.lent_arg(arg, &key_ty));
        }

        let mut found = made(Path::Method(of.clone(), None, name.into()), params, xs, ret, ty, span);

        if let Kind::Rust(f, _) = &mut found.kind {
            f.lends.truncate(1);
        }

        if name != "get" || !is_copied {
            return Some(found);
        }

        let (path, params) =
            (Path::Free("::core::option::Option::<&_>::copied".into()), vec![RustTy::Core(Ty::hidden())]);
        Some(made(path, params, vec![found], RustTy::Option(v.clone()), option(value), span))
    }

    /// A change of a Map that Rust lends, right where it is. In any other, the whole Map goes out of
    /// Rust, and back into it.
    pub(super) fn changed_there(&mut self, map: &Expr, name: &str, args: &Args<'a>, span: &Span) -> Option<Expr> {
        let (mut there, of) = self.rust_place(map)?;
        let RustTy::Map(k, v) = &of else { return None };
        let is_text = matches!(**k, RustTy::Text(Text::String));
        let key = if is_text { lent_text() } else { RustTy::Ref(false, k.clone()) };

        let (params, ret) = match (name, args.len()) {
            ("insert", 2) => (vec![(**k).clone(), (**v).clone()], RustTy::Option(v.clone())),
            ("remove", 1) if is_text || k.is_same() => (vec![key], RustTy::Option(v.clone())),
            ("get_mut", 1) if (is_text || k.is_same()) && v.is_same() => {
                (vec![key], RustTy::Option(RustTy::Ref(true, v.clone()).boxed()))
            }
            ("clear", 0) => (vec![], RustTy::Unit),
            _ => return None,
        };

        let key_ty = self.plain(k, span).by_ref();
        let mut xs = Vec::new();

        for ((_, arg), t) in args.iter().zip(&params) {
            xs.push(if name == "insert" { self.given(arg, t, span) } else { self.lent_arg(arg, &key_ty) });
        }

        let first = self.args_first(&mut there, &mut xs);
        let of_map = RustTy::Core(Ty::RefMut(bx(Ty::hidden())));
        let params = [vec![of_map], params].concat();
        let ty = self.taken(&ret, span);
        let xs = [vec![there], xs].concat();
        let mut call = made(Path::Method(of.clone(), None, name.into()), params, xs, ret, ty.clone(), span);

        if let Kind::Rust(f, _) = &mut call.kind {
            f.lends.truncate(1);
        }

        Some(if first.is_empty() { call } else { ex(Kind::Block(first, Some(bx(call))), ty, span) })
    }

    pub(super) fn rust_variant(&mut self, name: &str, args: Args<'a>, ty: Ty, span: &Span) -> Expr {
        let Ty::Named(n, _) = &ty else { return unit(span) };
        let path = Path::Variant(self.crates.inside(&ty), name.to_string());

        if !self.crates.types.contains_key(n) {
            return unit(span);
        }

        let mut params = Vec::new();
        let mut xs = Vec::new();

        for (i, (_, a)) in args.iter().enumerate() {
            let t = self.rust_field_type(&ty, &format!("{name}.{i}")).unwrap_or(RustTy::Unit);
            xs.push(self.given(a, &t, span));
            params.push(t);
        }

        made(path, params, xs, self.crates.inside(&ty), ty, span)
    }

    /// `Point { x: 1, y: 2 }`, or `.Rect { width: 1, height: 2 }`
    pub(super) fn rust_record(
        &mut self,
        variant: Option<&str>,
        fields: &'a [(String, crate::ast::Expr)],
        ty: Ty,
        span: &Span,
    ) -> Expr {
        let Ty::Named(n, _) = &ty else { return unit(span) };
        let key = variant.unwrap_or("");

        if self.crates.types.get(n).is_some_and(|t| t.partial.contains(key)) {
            let e = self.error(
                "private",
                span,
                format!("a `{n}` can't be made from its fields: this program can't use all of them"),
            );
            e.help = Some("call a function of the crate that makes one".into());
            return unit(span);
        }

        let all = self.variants(&ty).into_iter().find(|v| variant.is_none_or(|n| v.name == n));

        let all = all.map(|v| v.fields).unwrap_or_default();
        let names = all.iter().map(|f| f.name.as_str());
        let missing: Vec<&str> = names.filter(|f| !fields.iter().any(|(n, _)| n == f)).collect();

        if !missing.is_empty() {
            self.error("type-mismatch", span, missing_fields(&missing, None));
            return unit(span);
        }

        let names = fields.iter().map(|f| f.0.clone()).collect();
        let (params, xs) = self.rust_fields(&ty, variant, fields);
        let of = self.crates.inside(&ty);
        made(Path::Record(of.clone(), variant.map(String::from), names), params, xs, of, ty, span)
    }

    /// `{ point with x: 1 }`
    pub(super) fn rust_update(
        &mut self,
        mut base: Expr,
        fields: &'a [(String, crate::ast::Expr)],
        span: &Span,
    ) -> Expr {
        let ty = base.ty.clone();
        let (params, xs) = self.rust_fields(&ty, None, fields);
        let of = self.crates.inside(&ty);
        let params: HashMap<&String, RustTy> = fields.iter().map(|f| &f.0).zip(params).collect();
        let mut left = fields.iter().map(|f| f.0.clone()).zip(xs).collect();
        let before = self.read_before(&mut base, &mut left);
        let params = [of.clone()].into_iter().chain(left.iter().map(|(name, _)| params[name].clone())).collect();
        let (names, xs): (Vec<_>, Vec<_>) = left.into_iter().unzip();
        let xs = [base].into_iter().chain(xs).collect();
        after(before, made(Path::Update(names), params, xs, of, ty, span))
    }

    fn rust_fields(
        &mut self,
        of: &Ty,
        variant: Option<&str>,
        fields: &'a [(String, crate::ast::Expr)],
    ) -> (Vec<RustTy>, Vec<Expr>) {
        let mut out = (vec![], vec![]);

        for (name, value) in fields {
            let key = variant.map_or(name.clone(), |v| format!("{v}.{name}"));
            let t = self.rust_field_type(of, &key).unwrap_or(RustTy::Unit);
            out.1.push(self.given(&Arg::Ast(value), &t, &value.span));
            out.0.push(t);
        }

        out
    }

    // ------------------------------------------------------------- changes

    /// The `&mut` of a Rust place whose value Nozomi sees as a copy: text, a
    /// list, a `u128`.
    pub(super) fn rust_place(&mut self, e: &Expr) -> Option<(Expr, RustTy)> {
        match &e.kind {
            Kind::FromRust(RustTy::Ref(_, t), x) => {
                let Kind::Ref(place) = &x.kind else { return None };

                if starts_in_rust(&mut place.clone()) {
                    return Some((self.rust_place(place)?.0, (**t).clone()));
                }

                self.need_mut(place);
                let ty = Ty::RefMut(place.ty.clone().into());
                Some((ex(Kind::RefMut(place.clone()), ty, &e.span), (**t).clone()))
            }
            Kind::Rust(f, xs) => {
                let RustTy::Ref(true, t) = f.ret.clone() else { return None };

                if t.is_same() {
                    return None;
                }

                // The borrow itself, as Rust returns it.
                Some((ex(Kind::Rust(bx(raw(f)), xs.clone()), Ty::RefMut(bx(e.ty.clone())), &e.span), *t))
            }
            // A part of such a place.
            Kind::Index(list, i) => {
                let (there, RustTy::Vec(t) | RustTy::Slice(t) | RustTy::Array(t, _)) = self.rust_place(list)? else {
                    return None;
                };
                let list = ex(Kind::Deref(bx(there)), Ty::hidden(), &list.span);
                let item = ex(Kind::Index(bx(list), i.clone()), e.ty.clone(), &e.span);
                let t = if is_changed_part(e) { RustTy::Slice(t) } else { *t };
                Some((ex(Kind::RefMut(bx(item)), Ty::RefMut(bx(e.ty.clone())), &e.span), t))
            }
            Kind::Field(of, name) => {
                let mut ty = of.ty.strip().clone();
                let (there, outer) = self.rust_place(of)?;
                let t = match outer {
                    RustTy::Tuple(ts) => ts.get(name.parse::<usize>().ok()?)?.clone(),
                    RustTy::Twin(own) => {
                        ty = Ty::hidden();
                        self.twin_field_type(&own, name)?
                    }
                    _ => self.rust_field_type(&ty, name)?,
                };
                let of = ex(Kind::Deref(bx(there)), ty, &of.span);
                let part = ex(Kind::Field(bx(of), name.clone()), e.ty.clone(), &e.span);
                Some((ex(Kind::RefMut(bx(part)), Ty::RefMut(bx(e.ty.clone())), &e.span), t))
            }
            Kind::Deref(x) => self.rust_place(x),
            _ => None,
        }
    }

    /// The type that this field has in Rust, unless there is a box around it.
    fn twin_field_type(&mut self, of: &Ty, name: &str) -> Option<RustTy> {
        if self.crates.is_hidden(of) {
            return None;
        }

        let fields = self.variants(of).into_iter().next()?.fields;
        let field = fields.into_iter().find(|f| f.name == name && !f.has_box_in_rust())?;
        Some(self.crates.in_field(&field.ty))
    }

    fn is_of_crate(&self, f: &ast::Expr) -> bool {
        let ExprKind::Name(name) = &f.kind else { return false };
        self.t.free_fns.get(name).is_some_and(|f| self.crates.fns.contains_key(&f.name))
    }

    /// `&mut page.votes` for a function of a crate that changes exactly such a `HashMap`: the
    /// place itself. What Nozomi has as its own there would only be a copy.
    fn same_in_rust(&mut self, a: &Arg<'a>, t: &RustTy) -> Option<Expr> {
        let (Arg::Ast(e), RustTy::Ref(true, t)) = (a, t) else { return None };
        let ExprKind::Ref { mutable: true, expr } = &e.kind else { return None };
        let is_seen_there = matches!(self.type_of(expr).strip(), Ty::Str | Ty::Vector(_));

        if t.is_same() || is_seen_there || !self.is_in_rust(expr) {
            return None;
        }

        let place = self.changing(expr);
        self.rust_place(&place).filter(|(_, there)| *there == **t).map(|(place, _)| place)
    }

    /// `let lines = &mut card.lines`: the name is one for the place inside the
    /// Rust value, and each use of it is a use of that place.
    pub(super) fn name_in_rust(&mut self, pat: &APat, place: &Expr, value: E<'a>) -> Option<Stmt> {
        let PatKind::Bind { name, .. } = &pat.kind else { return None };

        let is_place = match &place.kind {
            Kind::FromRust(..) | Kind::Index(..) | Kind::Field(..) => match &value.kind {
                ExprKind::Ref { mutable, .. } => *mutable,
                _ => self.is_name_in_rust(value),
            },
            Kind::Rust(..) => true,
            _ => false,
        };

        if !is_place {
            return None;
        }

        let (there, t) = self.rust_place(place)?;
        let is_same = t.is_same();
        let ty = Ty::RefMut(bx(if is_same { self.plain(&t, &place.span) } else { Ty::hidden() }));
        let core = self.declare(name, ty.clone(), false, None);

        if !is_same {
            self.cx.in_rust.insert(core.clone(), t);
        }

        Some(Stmt::Let { pat: Pat::Bind(core, ty, false), value: there, else_: None })
    }

    /// `Some row` takes a `&mut` out of what Rust gives, and Nozomi would only have a copy of what is
    /// there. Then `row` is a name for the place, and this is its type in Rust.
    pub(super) fn named_in_some(&self, value: &mut Expr, pats: &[&APat]) -> Option<RustTy> {
        let is_name = |p: &APat| match &p.kind {
            PatKind::Variant { name, args, .. } if name == "Some" => {
                matches!(&args[..], [APat { kind: PatKind::Bind { .. }, .. }])
            }
            PatKind::Variant { name, .. } => name == "None",
            kind => matches!(kind, PatKind::Wild),
        };
        let Kind::Rust(f, _) = &mut value.kind else { return None };
        let RustTy::Option(inside) = &f.ret else { return None };
        let RustTy::Ref(true, there) = &**inside else { return None };

        if there.is_same() || f.is_async || !pats.iter().all(|p| is_name(p)) {
            return None;
        }

        let there = (**there).clone();
        **f = raw(f);
        value.ty = option(Ty::RefMut(bx(Ty::hidden())));
        Some(there)
    }

    /// Is this a place inside a Rust value, which Nozomi sees as a copy?
    pub(super) fn is_in_rust(&mut self, e: E<'a>) -> bool {
        self.crates.is_used() && starts_in_rust(&mut self.changing(e))
    }
    fn is_name_in_rust(&self, e: E<'a>) -> bool {
        let ExprKind::Name(n) = &e.kind else { return false };
        matches!(self.lookup(n), Some(Entry::Var(core)) if self.cx.in_rust.contains_key(&core))
    }
    /// What is at a place inside a Rust value that has a name.
    pub(super) fn seen_in_rust(&mut self, core: &str, t: RustTy, span: &Span) -> Expr {
        let ty = self.plain(&t, span);
        let at = ex(Kind::Local(core.into()), self.cx.vars[core].ty.clone(), span);
        let place = self.borrow(ex(Kind::Deref(bx(at)), ty, span));
        let t = RustTy::Ref(false, t.boxed());
        let ty = self.taken(&t, span);
        ex(Kind::FromRust(t, bx(place)), ty, span)
    }

    /// `place = value`, if `place` is such a copy.
    pub(super) fn set_in_rust(&mut self, place: &Expr, value: E<'a>, span: &Span, out: &mut Vec<Stmt>) -> Option<Expr> {
        let (mut place, t) = self.rust_place(place)?;

        if matches!(t, RustTy::Slice(_) | RustTy::Text(Text::Str | Text::Path | Text::OsStr)) {
            let message = "Rust lends only what is in this, so it can't get a new value";
            self.error("not-mutable", &place.span, message).help = Some("give the new value a name of its own".into());
        }

        let mut x = self.given(&Arg::Ast(value), &t, span);
        self.indices_first(&mut place, &mut x, out);
        self.indices_in_call(&mut place, out);
        let params = vec![RustTy::Ref(true, t.clone().boxed()), t];
        Some(made(Path::Set, params, vec![place, x], RustTy::Unit, Ty::Unit, span))
    }

    /// Do something to a place that starts at such a copy: `body` gets the
    /// place with a variable in it, and Rust has the new value afterwards.
    pub(super) fn in_rust(
        &mut self,
        mut place: Expr,
        method: Option<&str>,
        body: impl FnOnce(&mut Self, Expr) -> Expr,
    ) -> Result<Expr, Expr> {
        // A method on an item of a slice, as in `names[0].push_str`, changes
        // the item, not the length of the slice.
        let on_slice = matches!(place.kind, Kind::Rust(..) | Kind::FromRust(..));
        let Some((mut there, t)) = self.rust_place(start(&mut place)) else { return Err(place) };
        let mut t = t;
        let mut steps = usize::MAX;

        // Of a type with a derive, Rust gives a copy, so that is only made of the part that changes.
        if has_twin(&t) {
            if let Some(found) = self.changed_part(&mut place) {
                (steps, there, t) = found;
            }
        }

        let span = place.span.clone();
        let ty = self.plain(&t, &span);
        let is_slice = matches!(t, RustTy::Slice(_));
        let keeps = |name| keeps_length(name) || self.trait_changes(name, |t| matches!(t, RustTy::Slice(_)));
        let keeps = !on_slice || method.is_none_or(keeps);
        let fits = if is_slice { self.cloneable(&ty, &mut HashSet::new()) && keeps } else { self.can_leave(&t) };

        if t.holds_borrow() || !fits {
            self.unsupported(&span, "a change of this part of a Rust value");
            return Ok(unit(&span));
        }

        if matches!(t, RustTy::Map(..)) {
            self.check_whole_map(&span);
        }

        let name = self.fresh("inside");
        self.cx.vars.insert(name.clone(), Var { ty, mutable: true, param: None });
        *up(&mut place, steps) = self.local(&name, &span);
        own_parts(&mut place);
        let mut body = body(self, place);
        let mut stmts = self.read_first(&mut there, &mut body, &name);

        if !self.holds(&body.ty) {
            self.indices_in_call(&mut there, &mut stmts);
        }

        let ty = body.ty.clone();
        let changed = ex(Kind::InRust { name, ty: t, place: bx(there), body: bx(body) }, ty.clone(), &span);

        if stmts.is_empty() {
            return Ok(changed);
        }

        // What it borrows from `stmts` has to end before them.
        let name = self.fresh("changed");
        self.cx.vars.insert(name.clone(), Var { ty: ty.clone(), mutable: false, param: None });
        let result = self.local(&name, &span);
        let result = self.take(result);
        stmts.push(Stmt::Let { pat: Pat::Bind(name, ty.clone(), false), value: changed, else_: None });
        Ok(ex(Kind::Block(stmts, Some(bx(result))), ty, &span))
    }

    /// `&mut state.best` that is looked at: what a type with a derive has there is a copy, which
    /// goes back to Rust when `while_in_rust` is done.
    pub(super) fn changed_in_rust(&mut self, e: E<'a>) -> Option<Expr> {
        let ExprKind::Ref { mutable: true, expr } = &e.kind else { return None };

        if !self.is_in_rust(expr) {
            return None;
        }

        let place = self.changing(expr);
        self.in_rust(place, None, |l, there| l.borrow_mut(there)).ok()
    }
    /// Does all of this while a value of Rust is out of its place, if `subject` is a borrow of it.
    pub(super) fn while_in_rust(&mut self, subject: Expr, rest: impl FnOnce(&mut Self, Expr) -> Expr) -> Expr {
        if !matches!(subject.kind, Kind::InRust { .. }) || !self.holds(&subject.ty) {
            return rest(self, subject);
        }

        let Kind::InRust { name, ty, place, body } = subject.kind else { unreachable!("just seen") };
        let guard = guard_of(&place).map(String::from);
        let outer = guard.clone().and_then(|guard| self.cx.taken_out.insert(guard, name.clone()));
        let body = self.while_in_rust(*body, rest);

        if let Some(guard) = guard {
            match outer {
                Some(outer) => _ = self.cx.taken_out.insert(guard, outer),
                None => _ = self.cx.taken_out.remove(&guard),
            }
        }

        let of = body.ty.clone();
        ex(Kind::InRust { name, ty, place, body: bx(body) }, of, &subject.span)
    }
    /// The indices of a place in the guard of a lock are worked out before the guard changes.
    fn indices_in_call(&mut self, place: &mut Expr, out: &mut Vec<Stmt>) {
        if matches!(start(&mut place.clone()).kind, Kind::Rust(..)) {
            self.name_indices(place, out);
        }
    }
    /// The smallest part of a place in Rust that Nozomi can take out to change it, and how many
    /// steps before the end it is.
    fn changed_part(&mut self, place: &mut Expr) -> Option<(usize, Expr, RustTy)> {
        for steps in 0.. {
            let part = up(place, steps);
            let is_part = matches!(part.kind, Kind::Field(..) | Kind::Index(..)) && !is_changed_part(part);

            if let Some((there, t)) = self.rust_place(part).filter(|(_, t)| is_part && self.can_leave(t)) {
                return Some((steps, there, t));
            }

            if !has_place_before(part) {
                break;
            }
        }

        None
    }
    /// Can this value change outside of Rust? Rust has an empty one then, or a copy of it.
    fn can_leave(&mut self, t: &RustTy) -> bool {
        match t {
            RustTy::Twin(own) => !self.crates.is_hidden(own) && self.cloneable(own, &mut HashSet::new()),
            t => has_default(t),
        }
    }

    /// The first `&mut` of text or a list inside a Rust value, and which
    /// argument it is.
    pub(super) fn lent_from_rust(&mut self, f: E<'a>, args: &Args<'a>) -> Option<(usize, Expr)> {
        if !self.crates.is_used() {
            return None;
        }

        args.iter().enumerate().find_map(|(i, (label, a))| {
            let Arg::Ast(e) = a else { return None };

            let expr: E<'a> = match &e.kind {
                ExprKind::Ref { mutable: true, expr } => expr,
                ExprKind::Name(_) if self.is_name_in_rust(e) && self.param_is_mut(f, i, label.as_deref()) => e,
                _ => return None,
            };

            let is_map = matches!(self.type_of(expr).strip(), Ty::Map(..));

            // `same_in_rust` gives a function of a crate the place.
            if is_map && self.is_of_crate(f) {
                return None;
            }

            let of = self.type_of(expr);
            let can_be =
                is_map || matches!(of.strip(), Ty::Str | Ty::Vector(_)) || has_twin(&self.crates.inside(of.strip()));
            let is_there = can_be && self.is_in_rust(expr);
            is_there.then(|| (i, self.changing(expr)))
        })
    }

    fn param_is_mut(&mut self, f: E<'a>, index: usize, label: Option<&str>) -> bool {
        let param_ty = |params: &'a [crate::ast::Param]| {
            let p = match label {
                Some(l) => params.iter().find(|p| p.label.as_deref() == Some(l)),
                None => params.get(index),
            };
            matches!(p.and_then(|p| p.ty.as_ref()), Some(Type::Ref { mutable: true, .. }))
        };

        match &f.kind {
            ExprKind::Name(n) => match self.lookup(n) {
                Some(Entry::Var(core)) => match self.cx.vars[&core].ty.strip() {
                    Ty::Fn(ps, _) => matches!(ps.get(index), Some(Ty::RefMut(_))),
                    Ty::Stored(inner) => match inner.strip() {
                        Ty::Fn(ps, _) => matches!(ps.get(index), Some(Ty::RefMut(_))),
                        _ => false,
                    },
                    _ => false,
                },
                Some(Entry::Fn(lf)) => param_ty(&lf.def.params),
                Some(Entry::Const(_)) => false,
                None => self.t.free_fns.get(n).is_some_and(|def| param_ty(&def.params)),
            },
            ExprKind::Field(base, name) => {
                let name = self.t.versions.get(&f.span).unwrap_or(name).clone();
                if let ExprKind::Name(tn) = &base.kind {
                    if self.lookup(tn).is_none() {
                        let tn = if tn == "Self" { self.cx.self_name.clone().unwrap_or_default() } else { tn.clone() };
                        if let Some(def) = self.method_of(&tn, &name) {
                            return param_ty(&def.params);
                        }
                    }
                }
                let of = self.type_of(base);
                let tn = match of.strip() {
                    Ty::Named(n, _) => Some(n.as_str()),
                    t => super::types::builtin_name(t),
                };
                tn.and_then(|tn| self.method_of(tn, &name)).is_some_and(|def| param_ty(&def.params))
            }
            ExprKind::Closure { types, .. } => {
                matches!(types.get(index).and_then(|t| t.as_ref()), Some(Type::Ref { mutable: true, .. }))
            }
            _ => false,
        }
    }

    /// Does this method change the text, list or Map it is called on?
    pub(super) fn method_changes(&self, t: &Ty, name: &str) -> bool {
        let (own, core) = match t.strip() {
            Ty::Vector(_) => ("Vector", "Vector"),
            Ty::Map(..) => ("Map", crate::link::CORE_MAP),
            Ty::Str => ("String", "String"),
            _ => return false,
        };

        let changes = |n| {
            let ms = self.t.methods.get(n)?;
            Some(matches!(ms.iter().find(|(d, _)| d.name == name)?.0.receiver, Some(Receiver::RefMut)))
        };
        let known = changes(own).or(changes(core));
        known.unwrap_or(false)
            || check::changes_builtin(own, name)
            || known.is_none() && self.trait_changes(name, |_| true)
    }

    /// The same for a method that a trait adds to a number, an option or a tuple.
    fn added_method_changes(&self, t: &Ty, name: &str) -> bool {
        let own = builtin_name(t).and_then(|n| self.t.methods.get(n));
        let own = own.and_then(|ms| ms.iter().find(|(d, _)| d.name == name));
        own.map_or_else(|| self.trait_changes(name, |_| true), |(d, _)| d.receiver == Some(Receiver::RefMut))
    }

    /// Is there such a method of a Rust trait that takes a `&mut` to its value, and `is` that value?
    fn trait_changes(&self, name: &str, is: impl Fn(&RustTy) -> bool) -> bool {
        (0..)
            .map_while(|i| self.t.free_fns.get(&format!("Rust.({name}).{i}")))
            .any(|def| matches!(&self.crates.fns[&def.name][0].params[0], RustTy::Ref(true, t) if is(t)))
    }

    /// A pattern for a part of a Rust value that is seen as `seen`.
    pub(super) fn rust_part(
        &mut self,
        p: &APat,
        of: &Ty,
        key: &str,
        f: &Field,
        seen: &Ty,
        through: fn(Ty) -> Ty,
    ) -> Pat {
        let Some(t) = self.rust_field_type(of, key) else { return Pat::Wild };

        if t.is_same() && !t.holds_borrow() {
            return self.part(p, f.ty.clone(), through);
        }

        // A pattern that looks inside works on a copy.
        let owned = matches!(p.kind, PatKind::Bind { .. }) && !matches!(seen, Ty::Ref(_) | Ty::RefMut(_));
        let t = if owned { t } else { RustTy::Ref(false, t.boxed()) };
        let ty = self.taken(&t, &p.span);
        let inner = self.pat(p, &ty);

        if matches!(seen, Ty::RefMut(_)) {
            self.cx.copies_of_rust.extend(inner.names().into_iter().map(|(n, _)| n.clone()));
        }

        Pat::Rust(t, bx(inner))
    }

    /// The items of a Rust iterator.
    pub(super) fn rust_item(&self, t: &Ty) -> Option<RustTy> {
        let Ty::Named(n, _) = t else { return None };
        let next = self.crates.fns.get(&format!("{n}.next"))?.first()?;
        let Path::Method(_, Some((tr, _)), _) = &next.path else { return None };
        let RustTy::Option(item) = self.rust_returns(t, "next")? else { return None };
        (tr == "::std::iter::Iterator").then_some(*item)
    }

    /// The items of a `for` over a Rust collection, and what Rust loops over:
    /// a borrow of it, if it allows that.
    pub(super) fn rust_loop(&mut self, x: Expr, t: &Ty) -> Option<(Expr, RustTy)> {
        if let Some(item) = self.rust_item(t) {
            return Some((self.own_as(x, t), item));
        }

        if let (Some(item), Kind::Move(_)) = (self.rust_returns(t, MOVED_ITEM), &x.kind) {
            return Some((self.own_as(x, t), item));
        }

        let (own, lent) = (self.rust_returns(t, ITEM), self.rust_returns(t, LENT_ITEM));

        match (own, lent) {
            (Some(item), None) => Some((self.own_as(x, t), item)),
            (Some(item), _) if !matches!(x.ty, Ty::Ref(_) | Ty::RefMut(_)) => Some((x, item)),
            (_, Some(item)) => Some((self.borrow(x), item)),
            _ => None,
        }
    }

    /// What a method of a Rust type returns.
    fn rust_returns(&self, t: &Ty, method: &str) -> Option<RustTy> {
        let Ty::Named(n, args) = t else { return None };
        let f = self.crates.fns.get(&format!("{n}.{method}"))?.first()?;
        let Path::Method(RustTy::Named(_, names), ..) = &f.path else { return None };

        if names.len() != args.len() {
            return None;
        }

        let types = names
            .iter()
            .zip(args)
            .filter_map(|(n, t)| if let RustTy::Param(p) = n { Some((p.clone(), self.crates.inside(t))) } else { None })
            .collect();
        Some(self.crates.settled(&f.ret.with(&types)))
    }

    /// The type of the program in this parameter that can't be lent to Rust: a twin is made
    /// from a copy. Only for its text it can borrow the parts without `Clone`.
    fn not_lent(&mut self, param: &RustTy, path: &Path) -> Option<Ty> {
        let RustTy::Ref(false, lent) = param else { return None };
        let is_text =
            matches!((&**lent, path), (RustTy::Twin(_), Path::Method(_, Some((tr, _)), _)) if tr == TO_STRING);
        let mut left = vec![&**lent];

        while let Some(t) = left.pop() {
            left.extend(t.parts());
            let RustTy::Twin(t) = t else { continue };

            if !(self.cloneable(t, &mut HashSet::new()) || is_text && self.is_lent_for_text(t, &mut HashSet::new())) {
                return Some(t.clone());
            }
        }

        None
    }
    /// The items of a `Vector<&Line>` that a `&[Line]` needs copies of, if there are none.
    fn item_not_copied(&mut self, x: &Expr, param: &RustTy) -> Option<Ty> {
        let RustTy::Ref(false, list) = param else { return None };
        let (RustTy::Slice(t) | RustTy::Vec(t), Ty::Vector(item)) = (&**list, x.ty.strip()) else { return None };
        let is_borrowed = matches!(**item, Ty::Ref(_)) && !matches!(**t, RustTy::Ref(..));

        (is_borrowed && !self.cloneable(item.strip(), &mut HashSet::new())).then(|| item.strip().clone())
    }
    fn is_lent_for_text(&mut self, t: &Ty, seen: &mut HashSet<Ty>) -> bool {
        if !seen.insert(t.clone()) || self.cloneable(t, &mut HashSet::new()) {
            return true;
        }

        match t {
            Ty::Vector(t) | Ty::Option(t) => self.is_lent_for_text(t, seen),
            Ty::Named(..) if is_rust(t) => true,
            Ty::Named(..) => {
                let fields: Vec<Ty> = self.variants(t).into_iter().flat_map(|v| v.fields).map(|f| f.ty).collect();
                self.own_display(t).is_some_and(is_foreign) && fields.iter().all(|t| self.is_lent_for_text(t, seen))
            }
            _ => false,
        }
    }

    /// Can a value of this type be copied with `.clone`? Only a Rust type can
    /// be without it.
    pub(super) fn cloneable(&mut self, t: &Ty, seen: &mut HashSet<Ty>) -> bool {
        let is_root = seen.is_empty();
        let ok = self.cloneable_in(t, seen);

        if is_root && ok {
            for ty in seen.drain() {
                self.cloneable_cache.insert(ty, true);
            }
        }

        ok
    }
    fn cloneable_in(&mut self, t: &Ty, seen: &mut HashSet<Ty>) -> bool {
        if let Some(&cached) = self.cloneable_cache.get(t) {
            return cached;
        }

        match t {
            Ty::Named(n, args) if is_rust(t) => match (near(t), self.crates.types.get(n)) {
                (Some(near), _) => !has_unnamed(t) && self.cloneable_in(&near, seen),
                (_, Some(of)) => {
                    of.clone && of.clone_if.iter().zip(args).all(|(c, t)| !c || self.cloneable_in(t, seen))
                }
                _ => false,
            },
            Ty::Named(n, _) if is_dyn(n) => false,
            // Only who asks first gets here, so this doesn't ask for that function.
            Ty::Named(..) if self.trait_def(t, "Clone").is_some() => true,
            Ty::Named(..) => {
                if !seen.insert(t.clone()) {
                    return true;
                }

                let fields: Vec<Ty> = self.variants(t).into_iter().flat_map(|v| v.fields).map(|f| f.ty).collect();
                let ok = fields.iter().all(|f| self.cloneable_in(f, seen));

                if !ok {
                    self.cloneable_cache.insert(t.clone(), false);
                }

                ok
            }
            Ty::Vector(t) | Ty::Option(t) => self.cloneable_in(t, seen),
            Ty::Map(a, b) | Ty::Result(a, b) => self.cloneable_in(a, seen) && self.cloneable_in(b, seen),
            Ty::Tuple(ts) => ts.iter().all(|t| self.cloneable_in(t, seen)),
            Ty::RefMut(_) | Ty::Stored(_) | Ty::Future(_) | Ty::Tasks(_) | Ty::Lazy(_) => false,
            _ => true,
        }
    }
    /// Is `.clone` a good answer for a value of this type?
    pub(super) fn can_copy(&mut self, t: &Ty) -> bool {
        !matches!(t, Ty::Atomic(_)) && self.cloneable(t, &mut HashSet::new()) && !self.is_single(t, &mut HashSet::new())
    }
    /// Has it, or something in it, an `impl Drop` and no `impl Clone`?
    pub(super) fn is_single(&mut self, t: &Ty, seen: &mut HashSet<Ty>) -> bool {
        self.single_in(t, seen).is_some()
    }
    /// The type in this one that has an `impl Drop` and no `impl Clone`.
    pub(super) fn single_in(&mut self, t: &Ty, seen: &mut HashSet<Ty>) -> Option<Ty> {
        match t {
            Ty::Named(..) if !seen.insert(t.clone()) || self.trait_fn(t, "Clone").is_some() => None,
            Ty::Named(..) if self.trait_fn(t, "Drop").is_some() => Some(t.clone()),
            Ty::Named(..) => {
                let fields: Vec<Ty> = self.variants(t).into_iter().flat_map(|v| v.fields).map(|f| f.ty).collect();
                fields.iter().find_map(|f| self.single_in(f, seen))
            }
            Ty::Vector(t) | Ty::Option(t) => self.single_in(t, seen),
            Ty::Map(a, b) | Ty::Result(a, b) => self.single_in(a, seen).or_else(|| self.single_in(b, seen)),
            Ty::Tuple(ts) => ts.iter().find_map(|t| self.single_in(t, seen)),
            _ => None,
        }
    }
}

/// Can this be that type, judging by the names of Rust's types in it?
fn could_be(t: &RustTy, is: &Ty) -> bool {
    match (t, is.strip()) {
        (RustTy::Ref(_, t) | RustTy::Box(t) | RustTy::Cow(t) | RustTy::Impl(t), is) => could_be(t, is),
        (RustTy::Named(n, xs), Ty::Named(m, ys)) => {
            n == m && xs.len() == ys.len() && xs.iter().zip(ys).all(|(x, y)| x.exactly() == *y)
        }
        (RustTy::Number(n), Ty::Named(m, _)) => n == m,
        (t, is) => matches!(t, RustTy::Named(..)) == is_rust(is),
    }
}

/// Is it `[]` or `&[]`?
fn is_empty_list(e: E) -> bool {
    match &e.kind {
        ExprKind::Ref { mutable: false, expr } => is_empty_list(expr),
        ExprKind::Array(items) => items.is_empty(),
        _ => false,
    }
}
/// Is it a list of `&dyn Shape`?
fn has_dyn(t: &RustTy) -> bool {
    let RustTy::Ref(false, list) = t else { return false };
    let (RustTy::Slice(item) | RustTy::Vec(item)) = &**list else { return false };
    matches!(&**item, RustTy::Ref(false, t) if t.is_unboxed())
}

/// Are there borrowed texts in this list, tuple or `Option`?
pub(super) fn has_lent_text(t: &Ty) -> bool {
    let is_or_has = |t: &Ty| matches!(t, Ty::Ref(t) if **t == Ty::Str) || has_lent_text(t);

    match t {
        Ty::Vector(t) | Ty::Option(t) => is_or_has(t),
        Ty::Tuple(ts) | Ty::Named(_, ts) => ts.iter().any(is_or_has),
        Ty::Map(a, b) | Ty::Result(a, b) => is_or_has(a) || is_or_has(b),
        _ => false,
    }
}
fn lent_text() -> RustTy {
    RustTy::Ref(false, RustTy::Text(Text::Str).boxed())
}
fn is_function(t: &RustTy) -> bool {
    matches!(t, RustTy::Fn(..))
}
/// An `Option` or a list with functions in it.
fn holds_functions(t: &RustTy) -> bool {
    match t {
        RustTy::Ref(_, t) | RustTy::Box(t) => holds_functions(t),
        RustTy::Option(t) | RustTy::Vec(t) | RustTy::Slice(t) | RustTy::Array(t, _) => {
            t.called().is_some() || holds_functions(t)
        }
        _ => false,
    }
}

/// The type parameter of this argument and what it is like, if it can be a parser: `P: Parser<I>`.
fn like_of(f: &RustFn, param: usize) -> Option<(&str, &Like)> {
    let t = &f.params[param];
    let RustTy::Param(name) = (if let RustTy::Ref(_, t) = t { t } else { t }) else { return None };
    let own = f.generics.iter().find(|g| g.name == *name)?;
    Some((name, own.like.as_ref()?))
}

/// A parser that Rust gives, as it is, and its type.
fn function_of_rust(mut x: Expr) -> Option<(Expr, RustTy)> {
    let inside = if let Kind::RefMut(inside) = &mut x.kind { inside } else { &mut x };
    let Kind::Rust(f, _) = &mut inside.kind else { return None };

    match &f.ret {
        RustTy::Fn(..) => {
            let t = std::mem::replace(&mut f.ret, RustTy::Core(Ty::Unit));
            f.generics.clear();
            Some((x, t))
        }
        t @ RustTy::Named(n, _) if trait_of_object(n).is_some() => {
            let t = t.clone();
            Some((x, t))
        }
        _ => None,
    }
}

/// What the functions and parsers of a crate say about the `I` and the `O` of a `P: Parser<I, Output = O>`.
fn learn_parsers(f: &RustFn, parsers: &HashMap<usize, RustTy>, types: &mut HashMap<String, RustTy>) {
    for (param, t) in parsers {
        let Some((name, like)) = like_of(f, *param) else { continue };
        types.insert(name.to_string(), t.clone());

        for (name, t) in like.function.filled_as(t).unwrap_or_default() {
            learn_text(types, name, t);
        }
    }
}

/// The checker knows all but what is borrowed.
fn learn_text(types: &mut HashMap<String, RustTy>, name: String, t: RustTy) {
    let is_text = |known: &RustTy| matches!(known, RustTy::Core(Ty::Str)) && is_lent_text(&t);

    if types.get(&name).is_none_or(|known| known.is_as(&t) || is_text(known)) {
        types.insert(name, t);
    }
}

/// What the parts of a tuple have to be for this type parameter.
fn parts_like(g: Option<&Generic>) -> Option<&Like> {
    g?.like.as_ref().filter(|like| like.is_for_parts)
}
fn is_lent_text(t: &RustTy) -> bool {
    *t == lent_text()
}
/// `tuple_combinations` makes a `T: HasCombination<Self>`: from the items `&str`, that is a
/// `(&str, &str)`. Is there one?
fn learn_tuples(def: &FnDef, f: &RustFn, types: &mut HashMap<String, RustTy>) -> bool {
    let item_of = |t: &RustTy| match t {
        RustTy::Iter(item) => match &**item {
            RustTy::Param(name) => types.get(name).cloned(),
            _ => None,
        },
        _ => None,
    };
    let Some(item @ RustTy::Ref(false, of)) = &f.params.iter().find_map(item_of) else { return false };
    let is_it = |t: &RustTy| *t == **of || is_lent_text(item) && matches!(t, RustTy::Text(_));

    for bound in def.bounds.iter().filter(|b| b.traits.iter().any(|tr| tr.starts_with(SAID))) {
        match types.get_mut(&bound.param) {
            Some(RustTy::Tuple(parts)) if parts.iter().all(is_it) => {
                parts.fill(item.clone());
                return true;
            }
            _ => {}
        }
    }

    false
}
/// The `I: Iterator<Item = T::Item>` of `tuple_windows` takes any items: its result says what `T` is.
fn with_given_items(t: &RustTy, given: &Ty, crates: &Crates) -> RustTy {
    match (t, given) {
        (RustTy::Iter(item), Ty::Vector(is)) if matches!(**item, RustTy::Assoc(..)) => {
            RustTy::Iter(crates.inside(is).boxed())
        }
        _ => t.clone(),
    }
}
/// A `[&str]` for a `[String]`.
fn with_items_lent(t: &RustTy) -> RustTy {
    match t {
        RustTy::Slice(item) if matches!(**item, RustTy::Text(_)) => RustTy::Slice(lent_text().boxed()),
        RustTy::Ref(false, t) => RustTy::Ref(false, with_items_lent(t).boxed()),
        t => t.clone(),
    }
}
/// The same type with a `&str` for each `String` in it.
fn with_texts_lent(t: &RustTy) -> RustTy {
    match t {
        RustTy::Text(Text::String) => lent_text(),
        t => t.map(&mut with_texts_lent),
    }
}
/// The step in `x |> .step`, or the call itself.
pub(super) fn end_of(e: E) -> E {
    match &e.kind {
        ExprKind::Binary(BinOp::Pipe, _, f) => match &f.kind {
            ExprKind::Closure { body, .. } => body,
            _ => e,
        },
        _ => e,
    }
}
fn has_text_inside(t: &Ty) -> bool {
    match t {
        Ty::Named(_, ts) if is_rust(t) => ts.iter().any(|t| *t == Ty::Str || has_text_inside(t)),
        _ => false,
    }
}
/// This type, where a `&str` stays a borrow for each `&String` that is needed at its place.
fn with_texts_kept(t: &RustTy, needed: &RustTy) -> RustTy {
    match t {
        t if is_lent_text(t) && is_lent_text(needed) => RustTy::Kept(Ty::Str.by_ref()),
        RustTy::Ref(false, inside) if is_lent_text(needed) => {
            RustTy::Ref(false, with_texts_kept(inside, needed).boxed())
        }
        t => {
            let mut needed = needed.parts().into_iter();
            t.map(&mut |t| needed.next().map_or(t.clone(), |needed| with_texts_kept(t, needed)))
        }
    }
}
/// An item of a list that Rust only borrows, as a borrow too and not a copy: `&i64`. In a tuple
/// each field is one: `(&str, &i64)`.
fn lent_item(t: &RustTy) -> RustTy {
    let lent = |t: &RustTy| match t {
        RustTy::Ref(..) => t.clone(),
        RustTy::Text(_) => RustTy::Ref(false, RustTy::Text(Text::Str).boxed()),
        t => RustTy::Ref(false, t.clone().boxed()),
    };

    match t {
        RustTy::Tuple(ts) => RustTy::Tuple(ts.iter().map(lent).collect()),
        t => lent(t),
    }
}

/// How many items each part of a tuple has, where that is a list that is written out.
fn written_lengths(tuple: &Arg) -> Vec<Option<usize>> {
    match tuple {
        Arg::Ast(e) => match &e.kind {
            ExprKind::Tuple(parts) => {
                parts.iter().map(|x| if let ExprKind::Array(xs) = &x.kind { Some(xs.len()) } else { None }).collect()
            }
            _ => vec![],
        },
        Arg::Core(e) => match &e.kind {
            Kind::Tuple(parts) => {
                parts.iter().map(|x| if let Kind::Vector(xs) = &x.kind { Some(xs.len()) } else { None }).collect()
            }
            _ => vec![],
        },
    }
}

/// A function that Rust awaits, with the `await` around the future that its body gives.
pub(super) fn with_await(mut work: Expr) -> Expr {
    fn end(e: &mut Expr) {
        let Ty::Future(gives) = e.ty.clone() else { return };

        match &mut e.kind {
            Kind::Block(_, Some(last)) => end(last),
            Kind::If(_, a, Some(b)) => [a, b].into_iter().for_each(|x| end(x)),
            Kind::Match(_, arms) => arms.iter_mut().for_each(|arm| end(&mut arm.body)),
            _ => {
                let span = e.span.clone();
                let future = std::mem::replace(e, unit(&span));
                *e = ex(Kind::Await(bx(future)), (*gives).clone(), &span);
            }
        }

        e.ty = *gives;
    }

    if let Kind::Closure { body, .. } = &mut work.kind {
        end(body);
    }

    work
}
