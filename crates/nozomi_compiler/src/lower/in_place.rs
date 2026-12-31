//! Items of a list that Rust lends, as in `for s in held.sites`. Rust has them in its own form, so
//! Nozomi gets a copy of each. If a body only reads their fields, it reads them where they are.

use super::library::{collect, lazy};
use super::rust_calls::{copy_lists, has_twin, items_in_rust, list_in_rust, lists_gone_through};
use super::statements::{is_behind, is_changed_in, owners};
use super::*;

/// The steps whose function can read an item where it is.
const READERS: [&str; 10] =
    ["all", "any", "filter", "filter_map", "find", "inspect", "map", "position", "skip_while", "take_while"];

/// A step that reads the items where they are, as it was written.
#[derive(Clone)]
pub(super) struct Written<'a> {
    recv: Expr,
    item: Ty,
    name: String,
    args: Args<'a>,
    ty: Ty,
    span: Span,
    scopes: Vec<HashMap<String, Entry<'a>>>,
}

impl<'a> Lowerer<'a> {
    /// `held.sites.any fun s -> …` without a copy of any item, if the function lets it. What
    /// `filter` and `find` give are copies.
    pub(super) fn step_in_place(
        &mut self,
        recv: &Expr,
        t: &Ty,
        name: &str,
        args: &Args<'a>,
        ty: &Ty,
        span: &Span,
    ) -> Option<Expr> {
        if !self.crates.is_used() || !READERS.contains(&name) || !takes_a_name(args) {
            return None;
        }

        let of = recv.clone();
        let (items, item) = match lazy(of).kind {
            Kind::Each(item, items) => (*items, item),
            _ => items_in_rust(recv)?,
        };
        let RustTy::Ref(false, there) = &item else { return None };

        if !has_twin(there) {
            return None;
        }

        let lent = Ty::hidden().by_ref();
        let items = Expr { ty: vector(lent.clone()), ..items };
        let items = ex(Kind::Each(RustTy::Core(lent.clone()), bx(items)), vector(lent.clone()), span);
        let around = self.cx.in_place.replace((**there).clone());

        let found = self.attempt(|l| {
            let x = lazy(l.vector_step(items, lent, name, args.clone(), ty.clone(), span));
            let Kind::Std(_, xs) = &x.kind else { return None };
            let Expr { kind: Kind::Closure { params, body, .. }, ty: Ty::Fn(_, gives), .. } = xs.last()? else {
                return None;
            };
            let core = name_in(&params[0].0, body);
            let is_changed = lists_gone_through(&x).into_iter().any(|list| is_changed_in(&x, &owners(list)));
            let is_there = l.cx.in_rust.contains_key(core) && only_reads_fields(body, core);
            (is_there && !is_changed && !l.holds(gives)).then(|| (params[0].0.clone(), x.clone()))
        });
        self.cx.in_place = around;

        let (param, x) = found?;
        let given = match name {
            "find" => ex(Kind::FromRust(RustTy::Option(item.boxed()), bx(x)), option(t.clone()), span),
            "filter" | "inspect" | "skip_while" | "take_while" => {
                collect(ex(Kind::Each(item, bx(x)), vector(t.clone()), span))
            }
            "filter_map" | "map" => collect(x),
            _ => x,
        };
        let step = Written {
            recv: recv.clone(),
            item: t.clone(),
            name: name.to_string(),
            args: args.clone(),
            ty: ty.clone(),
            span: span.clone(),
            scopes: self.cx.scopes.clone(),
        };
        self.cx.written.insert(param, step);
        Some(given)
    }

    /// Makes the chains in `x` go through copies of the lists that Rust lends them.
    pub(super) fn copy_items(&mut self, x: &mut Expr) {
        self.without_places(x);
        copy_lists(x);
    }
    /// The steps that read the items where they are get copies of them.
    fn without_places(&mut self, x: &mut Expr) {
        let step = match &x.kind {
            Kind::Each(_, step) | Kind::FromRust(_, step) => step,
            _ => &*x,
        };
        let written = match &step.kind {
            Kind::Std(_, xs) => match xs.last().map(|f| &f.kind) {
                Some(Kind::Closure { params, .. }) => params.first().and_then(|p| self.cx.written.get(&p.0)).cloned(),
                _ => None,
            },
            _ => None,
        };

        if let Some(Written { recv, item, name, args, ty, span, scopes }) = written {
            let around = std::mem::replace(&mut self.cx.scopes, scopes);
            *x = lazy(self.vector_step(recv, item, &name, args, ty, &span));
            self.cx.scopes = around;
        }

        x.parts(&mut |part| self.without_places(part));
    }

    /// `for s in x` without a copy of any item, if `body` lets it.
    pub(super) fn loop_in_place(&mut self, x: &Expr, items: &Expr, pat: &'a APat, body: E<'a>) -> Option<Stmt> {
        let PatKind::Bind { name, .. } = &pat.kind else { return None };
        let (_, item) = list_in_rust(x).filter(|(_, item)| has_twin(item))?;

        self.attempt(|l| {
            let (core, body) = l.scoped(|l| (l.declare_in_place(name, &item), l.tail(body, &Ty::Unit)));
            let is_changed = is_behind(x) && is_changed_in(&body, &owners(x));

            (!is_changed && only_reads_fields(&body, &core)).then(|| {
                let lent = Ty::hidden().by_ref();
                let items = Expr { ty: vector(lent.clone()), ..items.clone() };
                let iter = Iter::Rust(items, RustTy::Core(lent.clone()));
                Stmt::For { par: false, pat: Pat::Bind(core, lent, false), iter, body }
            })
        })
    }

    /// A name for an item that stays in Rust: each use of it is a use of that place.
    fn declare_in_place(&mut self, name: &str, item: &RustTy) -> String {
        let around = self.cx.in_place.replace(item.clone());
        let core = self.declare(name, Ty::hidden().by_ref(), false, None);
        self.cx.in_place = around;
        core
    }
}

/// The name in the source for this parameter: the body can start with a `let` for it.
fn name_in<'e>(param: &'e str, body: &'e Expr) -> &'e str {
    let Kind::Block(stmts, _) = &body.kind else { return param };

    let Some(Stmt::Let { pat: Pat::Bind(name, ..), value, .. }) = stmts.first() else { return param };

    let from = match &value.kind {
        Kind::Copy(x) => &x.kind,
        x => x,
    };

    if matches!(from, Kind::Local(from) if from == param) {
        name
    } else {
        param
    }
}
/// Is it one function that is written here, with a name for the item?
fn takes_a_name(args: &Args) -> bool {
    let [(_, Arg::Ast(f))] = &args[..] else { return false };
    let ExprKind::Closure { params, .. } = &f.kind else { return false };
    matches!(&params[..], [p] if matches!(p.kind, PatKind::Bind { .. }))
}

/// Does `body` need no more copies of the item `core` than one of the whole item?
fn only_reads_fields(body: &Expr, core: &str) -> bool {
    let mut copied = Vec::new();
    reads(body, core, false, &mut copied)
        && !copied
            .iter()
            .enumerate()
            .any(|(i, a)| copied[i + 1..].iter().any(|b| a.starts_with(&**b) || b.starts_with(&**a)))
}

/// `copied` gets the fields that are copied. That is only fine if nothing repeats it.
fn reads(x: &Expr, core: &str, is_repeated: bool, copied: &mut Vec<Vec<String>>) -> bool {
    let is_fine = match &x.kind {
        Kind::FromRust(t, place) if !t.is_lent_as_it_is() => copies(place, core, is_repeated, copied),
        Kind::Each(t, items) if !t.is_same() => copies(items, core, is_repeated, copied),
        _ => true,
    };
    let mut all = is_fine;
    let mut see = |x: &Expr, again: bool| all = all && reads(x, core, is_repeated || again, copied);

    match &x.kind {
        Kind::Closure { body, .. } => see(body, true),
        Kind::Block(stmts, last) => {
            for s in stmts {
                match s {
                    Stmt::Let { value, else_, .. } => {
                        see(value, false);
                        else_.iter().for_each(|x| see(x, false));
                    }
                    Stmt::Assign(a, b) | Stmt::Update(a, _, b, ..) => [a, b].into_iter().for_each(|x| see(x, false)),
                    Stmt::For { iter, body, .. } => {
                        match iter {
                            Iter::Range(a, b, _) => [a, b].into_iter().for_each(|x| see(x, false)),
                            Iter::Rust(x, _) | Iter::Items(x) | Iter::User(x, _) => see(x, false),
                        }

                        see(body, true);
                    }
                    Stmt::While(test, body) => [test, body].into_iter().for_each(|x| see(x, true)),
                    Stmt::Expr(x) => see(x, false),
                }
            }

            last.iter().for_each(|x| see(x, false));
        }
        _ => x.parts_ref(&mut |part| see(part, false)),
    }

    // Each item of such a list is copied when the loop gets to it.
    let lists = match &x.kind {
        Kind::Block(stmts, _) => stmts.as_slice(),
        _ => &[],
    };
    let copied_items = lists.iter().filter_map(|s| match s {
        Stmt::For { iter: Iter::Rust(items, t), .. } if !t.is_same() => Some(items),
        _ => None,
    });

    all && copied_items.fold(true, |all, items| all && copies(items, core, is_repeated, copied))
}
/// Notes that this place is copied, if it is in the item. `false` if it can't be.
fn copies(place: &Expr, core: &str, is_repeated: bool, copied: &mut Vec<Vec<String>>) -> bool {
    if !owners(place).contains(core) {
        return true;
    }

    match fields(place, core).filter(|path| !path.is_empty() && !is_repeated) {
        Some(path) => {
            copied.push(path);
            true
        }
        None => false,
    }
}
/// The names of the fields from the item to this place in it.
fn fields(place: &Expr, core: &str) -> Option<Vec<String>> {
    match &place.kind {
        Kind::Local(name) => (name == core).then(Vec::new),
        Kind::Field(of, name) => {
            let mut path = fields(of, core)?;
            path.push(name.clone());
            Some(path)
        }
        Kind::Ref(x) | Kind::Deref(x) | Kind::Copy(x) | Kind::Index(x, _) | Kind::FromRust(_, x) => fields(x, core),
        // The items of a list.
        Kind::Rust(_, xs) => fields(xs.first()?, core),
        _ => None,
    }
}
