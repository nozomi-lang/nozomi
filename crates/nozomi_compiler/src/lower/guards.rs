//! What `value` of a locked `Mutex` gives: a `&`, or a `&mut` where something changes it.
//!
//! Each `held.value` starts as a `&`, so `held` needs no `mut`. Once a change of what it gives
//! is found, the program is lowered again with a `&mut` there. The same goes for a place that
//! keeps it and has no written type, since a change could come later.

use super::*;

pub(super) const GUARD: &str = "Mutex.Guard";

#[derive(Default)]
pub(super) struct Guards<'a> {
    /// Each `held.value` of this function.
    all: HashSet<Span>,
    /// The ones that give a `&mut`. They stay in all rounds.
    changed: HashSet<Span>,
    /// The value that each name in a pattern comes from, by the place of the name.
    from: HashMap<usize, E<'a>>,
}

impl Guards<'_> {
    pub(super) fn start_function(&mut self) {
        self.all.clear();
        self.from.clear();
    }
}

/// The values that `e` can give, without the blocks and branches around them.
fn given<'e>(e: E<'e>, found: &mut Vec<E<'e>>) {
    match &e.kind {
        ExprKind::Block(stmts) => {
            if let Some(ast::Stmt::Expr(last)) = stmts.last() {
                given(last, found);
            }
        }
        ExprKind::If { then, else_, .. } | ExprKind::IfLet { then, else_, .. } => {
            given(then, found);
            else_.iter().for_each(|e| given(e, found));
        }
        ExprKind::Match { arms, .. } => arms.iter().for_each(|a| given(&a.body, found)),
        ExprKind::Tuple(items) => items.iter().for_each(|e| given(e, found)),
        ExprKind::Unsafe(e) | ExprKind::Move(e) => given(e, found),
        _ => found.push(e),
    }
}

impl<'a> Lowerer<'a> {
    /// `held.value`, if nothing changes what it gives.
    pub(super) fn read_guard(&mut self, held: &Expr, name: &str, span: &Span) -> Option<Expr> {
        let Ty::Named(of, args) = held.ty.strip() else { return None };

        if of != GUARD || name != "value" {
            return None;
        }

        self.guards.all.insert(span.clone());

        if self.guards.changed.contains(span) {
            return None;
        }

        let ty = self.lent(args[0].clone());
        let actual = vec![held.ty.strip().clone()];
        let held = self.borrow(held.clone());
        Some(self.library_method(GUARD, "look", vec![held], actual, &ty.clone(), ty, span))
    }

    /// The names in this pattern are for parts of `value`.
    pub(super) fn names_from(&mut self, pat: &APat, value: E<'a>) {
        if let Some(help) = self.changes_found(value) {
            let mut names = Vec::new();
            binds(pat, &mut names);
            self.found_in.extend(names.iter().map(|n| (n.0, help.clone())));
        }

        if self.guards.all.is_empty() {
            return;
        }

        let mut names = Vec::new();
        binds(pat, &mut names);

        // `let mut n = held.value` changes what is in the lock.
        if names.iter().any(|n| n.1) {
            self.keep_guard(value);
        }

        self.guards.from.extend(names.iter().map(|n| (n.0, value)));
    }

    /// How to change the item that `sites.find` or `sites.first` lends.
    fn changes_found(&mut self, value: E<'a>) -> Option<String> {
        let mut value = value;

        while let ExprKind::Field(of, name) = &value.kind {
            if name != "unwrap" {
                break;
            }

            value = of;
        }

        let called = if let ExprKind::Call(f, _) = &value.kind { f } else { value };
        let ExprKind::Field(list, name) = &called.kind else { return None };
        let of = self.type_of(list).strip().clone();
        let of = if is_rust(&of) { self.rust_target(&ex(Kind::Todo, of, &(0..0)), false, &(0..0))?.ty } else { of };
        let list = path_of(list);

        let how = match (of.strip(), name.as_str()) {
            (Ty::Vector(_), "find") => format!("take its place with `position`, and change `{}[at]`", list?),
            (Ty::Vector(_), "first") => format!("change `{}[0]`", list?),
            (Ty::Vector(_), "last") => "`last_mut` lends it to change it".into(),
            (Ty::Map(..), "get") => "`get_mut` lends it to change it".into(),
            _ => return None,
        };
        Some(format!("`{name}` lends the item only to read it: {how}"))
    }

    /// Something without a written type keeps `e`, so it has to be a `&mut` if it is a
    /// `held.value`.
    pub(super) fn keep_guard(&mut self, e: E<'a>) -> bool {
        let mut values = Vec::new();
        given(e, &mut values);
        let spans = values.iter().map(|e| e.span.clone());
        let new: Vec<Span> =
            spans.filter(|s| self.guards.all.contains(s) && !self.guards.changed.contains(s)).collect();
        self.changed |= !new.is_empty();
        let is_new = !new.is_empty();
        self.guards.changed.extend(new);
        is_new
    }

    /// Something changes this place. Is it a part of a `held.value` that was only read so far?
    pub(super) fn changes_guard(&mut self, place: &Expr) -> bool {
        match &place.kind {
            Kind::Local(n) => {
                let Some(&value) = self.bound.get(n).and_then(|at| self.guards.from.get(at)) else { return false };
                self.keep_guard(value)
            }
            Kind::Call(..) if self.guards.all.contains(&place.span) => {
                let is_new = self.guards.changed.insert(place.span.clone());
                self.changed |= is_new;
                is_new
            }
            Kind::Field(x, _) | Kind::Index(x, _) | Kind::Deref(x) | Kind::Ref(x) | Kind::Copy(x) => {
                self.changes_guard(x)
            }
            Kind::Std(_, xs) if is_part(place) => self.changes_guard(&xs[0]),
            _ => false,
        }
    }
}

/// `state.sites`, if it is no more than names.
fn path_of(e: &ast::Expr) -> Option<String> {
    match &e.kind {
        ExprKind::Name(name) => Some(name.clone()),
        ExprKind::Field(of, name) => Some(format!("{}.{name}", path_of(of)?)),
        _ => None,
    }
}

/// Where the names of a pattern are, and which of them have a `mut`.
fn binds(p: &APat, found: &mut Vec<(usize, bool)>) {
    match &p.kind {
        PatKind::Bind { mutable, .. } => found.push((p.span.start, *mutable)),
        PatKind::Tuple(ps) | PatKind::Or(ps) => ps.iter().for_each(|p| binds(p, found)),
        PatKind::Variant { args, record, .. } => {
            args.iter().for_each(|p| binds(p, found));
            record.iter().flat_map(|r| &r.0).for_each(|(_, p)| binds(p, found));
        }
        PatKind::Struct { fields, .. } => fields.iter().for_each(|(_, p)| binds(p, found)),
        PatKind::Slice { before, after, .. } => before.iter().chain(after).for_each(|p| binds(p, found)),
        PatKind::As(p, _) => binds(p, found),
        PatKind::Wild | PatKind::Unit | PatKind::Lit(_) | PatKind::Range { .. } => {}
    }
}
