//! Functions that change something around them.
//!
//! A parameter that is a function is a `&dyn Fn`, which several places can have at once.
//! If a call anywhere gives it a function that changes something, it is a
//! `&mut dyn FnMut`. This finds those calls, writes the types down, and reports what
//! can't work with such a function: threads that share it, or a branch that chooses it.

use super::copied_chains::{Chains, Made};
use super::*;
use std::collections::BTreeSet;

/// A parameter of a function: their name and number.
type Param = (String, usize);

/// What a function value is.
#[derive(Clone, Default)]
struct Found {
    value: FnValue,
    /// Where it uses something from around it.
    captures: Option<Span>,
    captures_function: bool,
}

/// A closure, or the body of a `par for`.
#[derive(Default)]
struct Frame {
    is_par: bool,
    /// Is it a `move fun`? What that changes is its own.
    takes: bool,
    found: Found,
    /// The variables around it that it uses, and the type of the part it uses.
    used: Vec<(String, Ty, Span)>,
}

/// A call that gives a function which changes something to a parameter.
struct Given {
    by: String,
    at: Span,
    value: FnValue,
}

#[derive(Default)]
struct Calls {
    given: HashMap<Param, Vec<Given>>,
    /// The parameters that several threads call, and what makes them do that.
    in_threads: Vec<(Param, Span, String)>,
    /// The functions with a parameter that was found just now.
    again: Vec<String>,
}

struct Walk<'w, 'a> {
    l: &'w mut Lowerer<'a>,
    calls: &'w mut Calls,
    /// The function that this goes through.
    by: String,
    values: HashMap<String, Found>,
    /// The type of each variable, and how many frames are around it.
    made: HashMap<String, (Ty, usize)>,
    frames: Vec<Frame>,
    /// The functions in the steps of chains that can't be copied.
    steps: HashMap<Span, FnValue>,
    /// What the lazy chain in a variable is made of.
    chain_in: HashMap<String, Made>,
    chains: Chains,
}

fn is_fn(t: &Ty) -> bool {
    matches!(t.strip(), Ty::Fn(..))
}
fn mut_fn(t: &Ty) -> Ty {
    Ty::RefMut(bx(t.strip().clone()))
}

/// The variable or the value that a function comes from.
fn source(e: &Expr) -> &Expr {
    match &e.kind {
        Kind::Ref(x) | Kind::RefMut(x) | Kind::Copy(x) | Kind::Move(x) | Kind::Deref(x) => source(x),
        _ => e,
    }
}
fn into_source(e: Expr) -> Expr {
    match e.kind {
        Kind::Ref(x) | Kind::RefMut(x) | Kind::Copy(x) | Kind::Move(x) | Kind::Deref(x) => into_source(*x),
        _ => e,
    }
}

/// The variable that a change of this place changes.
fn changed(place: &Expr) -> Option<&str> {
    match &place.kind {
        Kind::Local(n) => Some(n),
        Kind::Deref(x) if matches!(x.ty, Ty::Ptr(..) | Ty::Ref(_)) => None,
        Kind::Field(x, _) | Kind::Index(x, _) | Kind::Deref(x) | Kind::RefMut(x) => changed(x),
        Kind::Std(_, xs) if is_part(place) => changed(&xs[0]),
        _ => None,
    }
}

/// Does it leave what it is in, and so has no value?
fn leaves(e: &Expr) -> bool {
    match &e.kind {
        Kind::Block(stmts, last) => match (last, stmts.last()) {
            (Some(last), _) => leaves(last),
            (None, Some(Stmt::Expr(last))) => leaves(last),
            _ => false,
        },
        _ => diverges(e),
    }
}

impl FnValue {
    fn add(&mut self, other: &FnValue) {
        self.changes = self.changes.take().or_else(|| other.changes.clone());
        self.calls.extend(&other.calls);
    }
}

impl Walk<'_, '_> {
    fn declare(&mut self, name: &str, ty: &Ty) {
        self.made.insert(name.to_string(), (ty.clone(), self.frames.len()));
    }
    fn declare_all(&mut self, pat: &Pat) {
        match pat {
            Pat::Bind(name, ty, _) => self.declare(name, ty),
            Pat::Tuple(_, ps) | Pat::Variant(_, _, ps) | Pat::Or(ps) => ps.iter().for_each(|p| self.declare_all(p)),
            Pat::Struct(_, fields) => fields.iter().for_each(|f| self.declare_all(&f.1)),
            Pat::Slice { before, rest, after, .. } => {
                before.iter().chain(rest.as_deref()).chain(after).for_each(|p| self.declare_all(p));
            }
            Pat::Deref(_, p) | Pat::Rust(_, p) => self.declare_all(p),
            Pat::As(a, b) => {
                self.declare_all(a);
                self.declare_all(b);
            }
            Pat::Wild | Pat::Bool(_) | Pat::Int(_) | Pat::Char(_) | Pat::Range(..) | Pat::Str(_) => {}
        }
    }
    /// The closures and threads that this variable is outside of.
    fn around(&mut self, name: &str) -> &mut [Frame] {
        let first = self.made.get(name).map_or(self.frames.len(), |m| m.1);
        &mut self.frames[first..]
    }

    fn change(&mut self, place: &Expr, span: &Span) {
        if self.frames.is_empty() {
            return;
        }

        let Some(name) = changed(place) else { return };

        for frame in self.around(name).iter_mut().rev() {
            frame.found.value.changes.get_or_insert_with(|| (shown(name), span.clone()));

            if frame.takes {
                break;
            }
        }
    }
    fn take(&mut self, name: &str, span: &Span) {
        for frame in self.around(name) {
            frame.found.value.moves.get_or_insert_with(|| (shown(name), span.clone()));
        }
    }
    /// A function is called, or given to one that calls it.
    fn lend(&mut self, f: &Expr, value: &FnValue, span: &Span) {
        let Kind::Local(name) = &source(f).kind else { return };

        if !value.is_changing() {
            return;
        }

        let around = self.around(name);
        around.iter_mut().for_each(|frame| frame.found.value.add(value));

        if !around.iter().any(|frame| frame.is_par) {
            return;
        }

        let in_threads = value.calls.iter().map(|&i| ((self.by.clone(), i), span.clone(), "par for".into()));
        self.calls.in_threads.extend(in_threads);

        if let Some((what, at)) = &value.changes {
            let message = format!("{} changes {what}, so the threads of this `par for` can't share it", shown(name));
            let e = self.l.error("data-race", span, message);
            e.notes = vec![(at.clone(), format!("it changes {what} here"))];
            e.help = Some(check::RACE_HELP.into());
        }
    }
    /// The method `name` of a Vector calls it from several threads.
    fn share(&mut self, name: &str, arg: &Expr, value: &FnValue) {
        let name = name.trim_start_matches("vector.").trim_end_matches("_lent");
        let calls = value.calls.iter().map(|&i| ((self.by.clone(), i), arg.span.clone(), name.to_string()));
        self.calls.in_threads.extend(calls);
        let Some((what, at)) = &value.changes else { return };
        let message = format!("`{name}` calls this function from several threads, so it can't change {what}");
        let e = self.l.error("data-race", &arg.span, message);
        e.notes = vec![(at.clone(), format!("it changes {what} here"))];
        let other = name.trim_start_matches("par_");
        e.help = Some(format!("count in an `Atomic`, or use `{other}`, which calls it from one thread"));
    }
    /// What this is given to can call it more often than once.
    fn need_again(&mut self, arg: &Expr, value: &FnValue) {
        let Some((what, at)) = &value.moves else { return };
        let message = format!("this function can be called more than once, but the first call moves {what}");
        let e = self.l.error("use-after-move", &arg.span, message);
        e.notes = vec![(at.clone(), "it is moved here".into())];
        e.help = Some("copy it with `.clone` where it is moved, or borrow it instead".into());
    }
    fn give(&mut self, to: &str, i: usize, arg: &Expr, value: FnValue) {
        self.need_again(arg, &value);

        if !value.is_changing() {
            return;
        }

        self.lend(arg, &value, &arg.span);
        self.calls.add((to.to_string(), i), Given { by: self.by.clone(), at: arg.span.clone(), value });
    }

    /// Is it a stored function that changes what it took with it, or a borrow of one?
    fn is_changing_stored(&self, e: &Expr) -> bool {
        let is_one = self.l.changing_stored.contains(e.ty.strip());
        is_one || matches!(&e.kind, Kind::Ref(x) | Kind::Copy(x) | Kind::Move(x) if self.is_changing_stored(x))
    }

    /// The branches of an `if` or a `match` whose value is a function.
    fn chosen(&mut self, branches: Vec<Found>, ty: &Ty, span: &Span) -> Found {
        let is_own = |f: &Found| f.captures.is_some() && matches!(ty, Ty::Fn(..)) || f.value.is_changing();

        if branches.len() > 1 && branches.iter().any(is_own) {
            self.l.unsupported(span, "a choice between functions that use the variables around them");
        }

        branches.into_iter().next().unwrap_or_default()
    }

    /// A place that is used: its variable, and the type of the part of it that a closure
    /// would take. That ends at the first reference.
    fn place(&mut self, e: &mut Expr) -> Option<(String, Ty, bool)> {
        match &mut e.kind {
            Kind::Local(n) => Some((n.clone(), e.ty.clone(), true)),
            Kind::Field(x, _) => {
                let (name, ty, is_open) = self.place(x)?;
                Some((name, if is_open { e.ty.clone() } else { ty }, is_open))
            }
            Kind::Index(x, i) => {
                let place = self.place(x);
                self.value(i);
                place.map(|(name, ty, _)| (name, ty, false))
            }
            Kind::Deref(x) => self.place(x).map(|(name, ty, _)| (name, ty, false)),
            _ => {
                self.value(e);
                None
            }
        }
    }

    /// Goes through `e`, and says what it is if it is a function.
    fn value(&mut self, e: &mut Expr) -> Found {
        let span = e.span.clone();
        let is_function = is_fn(&e.ty);

        match &mut e.kind {
            Kind::Local(_) | Kind::Field(..) | Kind::Index(..) | Kind::Deref(_) => {
                if let Kind::Deref(x) = &mut e.kind {
                    if is_function {
                        return self.value(x);
                    }
                }

                let Some((name, ty, _)) = self.place(e) else { return Found::default() };

                for frame in self.around(&name) {
                    frame.used.push((name.clone(), ty.clone(), span.clone()));
                }

                self.values.get(&name).filter(|_| is_function).cloned().unwrap_or_default()
            }
            Kind::Ref(x) => self.value(x),
            Kind::RefMut(x) => {
                let found = self.value(x);

                if !is_function {
                    self.change(x, &span);
                }

                found
            }
            Kind::Copy(x) | Kind::Move(x) if is_function => {
                let found = self.value(x);

                if matches!(e.ty, Ty::Ref(_)) {
                    self.lend(e, &found.value, &span);
                } else if let (Kind::Local(name), true) = (&source(e).kind, found.value.is_moved()) {
                    self.take(name, &span);
                }

                found
            }
            Kind::Move(x) => {
                self.value(x);

                if matches!(x.ty, Ty::RefMut(_)) {
                    self.change(x, &span);
                } else if let Some(name) = changed(x).filter(|_| !self.l.is_copy(&x.ty)) {
                    self.take(name, &span);
                }

                Found::default()
            }
            Kind::Closure { params, body, moves } => {
                self.frames.push(Frame { takes: *moves, ..Frame::default() });
                params.iter().for_each(|(name, ty)| self.declare(name, ty));

                self.value(body);
                let Frame { mut found, used, .. } = self.frames.pop().expect("the one from above");
                found.captures = used.first().map(|u| u.2.clone());
                found.captures_function = used.iter().any(|(_, t, _)| is_fn(t));

                for (name, ty, at) in used.iter().filter(|_| *moves) {
                    let is_copied = match ty {
                        t if is_fn(t) => !self.values.get(name).is_some_and(|f| f.value.is_moved()),
                        t => self.l.is_copy(t),
                    };

                    if !is_copied {
                        found.value.owns = true;
                        self.take(name, at);
                    }
                }

                found
            }
            Kind::CallValue(f, xs) => {
                let found = self.value(f);

                for x in xs {
                    let given = self.value(x);

                    let is_lent = matches!(x.ty, Ty::Ref(_)) && self.is_changing_stored(x);

                    if given.value.is_changing() || is_lent {
                        let what = "a function that changes something, given to a function value";
                        let help = match is_lent {
                            true => "keep it in a struct, and give that: `Step { run: fun x -> … }`",
                            false => "give it to a function with a name, or count in an `Atomic`",
                        };
                        self.l.unsupported_so(&x.span, what, help);
                    }
                }

                self.lend(f, &found.value, &f.span);

                if let (Kind::Local(name), true) = (&source(f).kind, found.value.moves.is_some()) {
                    self.take(name, &span);
                }

                Found::default()
            }
            Kind::Call(name, xs) => {
                for (i, x) in xs.iter_mut().enumerate() {
                    let mut found = self.value(x);

                    if self.is_changing_stored(x) {
                        let what = || ("what it keeps".to_string(), x.span.clone());
                        found.value.changes.get_or_insert_with(what);
                    }

                    if is_fn(&x.ty) {
                        self.give(name, i, x, found.value);
                    } else if matches!(x.ty, Ty::Lazy(_)) {
                        let made = self.made_of(x);
                        self.chains.given.push((name.clone(), i, made, x.span.clone()));
                    }
                }

                Found::default()
            }
            Kind::Std("function.store", xs) => {
                let found = self.value(&mut xs[0]);
                self.need_again(&xs[0], &found.value);

                if found.value.is_changing() && self.l.changing_stored.insert(e.ty.clone()) {
                    self.l.changed = true;
                }

                if gives_future(&e.ty) {
                    self.l.storing_futures.insert(self.by.clone());
                }

                Found::default()
            }
            Kind::Std("clone", xs) if matches!(e.ty, Ty::Lazy(_)) => {
                self.value(&mut xs[0]);
                let made = self.made_of(&xs[0]);
                self.chains.copies.push((made, span));
                Found::default()
            }
            Kind::Std(name, xs) => {
                for x in xs {
                    let found = self.value(x);

                    if name.starts_with("steps.") && found.value.is_moved() {
                        self.steps.insert(x.span.clone(), found.value.clone());
                    }

                    self.lend(x, &found.value, &x.span);

                    if is_on_all_cores(name) {
                        self.share(name, x, &found.value);
                    }

                    if !is_called_once(name) {
                        self.need_again(x, &found.value);
                    }
                }

                Found::default()
            }
            Kind::Rust(f, xs) => {
                let can_change = |t: &RustTy| t.any(&|t| matches!(t, RustTy::Fn(_, _, called) if called.changes));

                for (x, t) in xs.iter_mut().zip(&f.params) {
                    let Found { value, captures, .. } = self.value(x);
                    self.lend(x, &value, &x.span);

                    if matches!(t, RustTy::Fn(_, _, called) if called.is_plain) {
                        self.need_plain(x, captures);
                    }

                    if !t.any(&|t| matches!(t, RustTy::Fn(_, _, called) if called.once)) {
                        self.need_again(x, &value);
                    }

                    if let Some((what, at)) = value.changes.filter(|_| !can_change(t)) {
                        let message =
                            format!("Rust needs a function that changes nothing here, and this one changes {what}");
                        let e = self.l.error("data-race", &x.span, message);
                        e.notes = vec![(at, format!("it changes {what} here"))];
                        e.help = Some("share it in an `Atomic` or a `Mutex`".into());
                    }
                }

                self.from_rust(e)
            }
            Kind::FromRust(_, x) => {
                self.value(x);
                self.from_rust(e)
            }
            Kind::If(test, then, other) if is_function => {
                self.value(test);
                let branches: Vec<_> = [&mut **then].into_iter().chain(other.as_deref_mut()).collect();
                let found = self.branches(branches);
                self.chosen(found, &e.ty, &span)
            }
            Kind::Match(x, arms) => {
                self.value(x);

                for arm in arms.iter_mut() {
                    self.declare_all(&arm.pat);

                    if let Some((pat, guard)) = &mut arm.guard {
                        self.declare_all(pat);
                        self.value(guard);
                    }
                }

                let found = self.branches(arms.iter_mut().map(|a| &mut a.body).collect());

                if is_function {
                    self.chosen(found, &e.ty, &span)
                } else {
                    Found::default()
                }
            }
            Kind::Block(stmts, last) => {
                stmts.iter_mut().for_each(|s| self.stmt(s));
                last.as_mut().map(|x| self.value(x)).unwrap_or_default()
            }
            Kind::Inline(x) => self.value(x),
            Kind::Keeping(values, x) => {
                for (name, value) in values {
                    let found = self.value(value);
                    self.bind(name, &value.ty, found);
                }

                self.value(x)
            }
            Kind::Scope(name, x) => {
                self.declare(name, &Ty::Tasks(bx(Ty::Unit)));
                self.value(x)
            }
            Kind::InRust { name, place, body, .. } => {
                self.value(place);
                self.declare(name, &Ty::Unit);
                self.value(body)
            }
            _ => {
                e.parts(&mut |x| drop(self.value(x)));
                Found::default()
            }
        }
    }
    fn branches(&mut self, all: Vec<&mut Expr>) -> Vec<Found> {
        let mut found = Vec::new();

        for x in all {
            let value = self.value(x);

            if !leaves(x) {
                found.push(value);
            }
        }

        found
    }
    /// Rust wants a `fn(I) -> R`, which is only the place of some code.
    fn need_plain(&mut self, x: &Expr, captures: Option<Span>) {
        if !matches!(x.kind, Kind::Closure { .. }) {
            let message = "Rust needs a function that is written here, and this is a value with one";
            self.l.error("type-mismatch", &x.span, message).help =
                Some("write the `fun` into the call, or the name of a function".into());
        } else if let Some(at) = captures {
            let message = "Rust needs a function that uses nothing from around it here";
            let e = self.l.error("type-mismatch", &x.span, message);
            e.notes = vec![(at, "it uses this".into())];
            e.help = Some("write the value into it, or make it a `const` outside of all functions".into());
        }
    }
    /// A function that Rust made has things of its own.
    fn from_rust(&self, e: &Expr) -> Found {
        let Some(t) = e.from_rust().filter(|_| is_fn(&e.ty)) else { return Found::default() };
        let can_change = t.any(&|t| matches!(t, RustTy::Fn(_, _, called) if called.changes));
        let changes = can_change.then(|| ("what it keeps".to_string(), e.span.clone()));
        let value = FnValue { changes, owns: true, ..FnValue::default() };
        Found { value, captures: Some(e.span.clone()), captures_function: false }
    }

    fn bind(&mut self, name: &str, ty: &Ty, found: Found) {
        self.declare(name, ty);

        if is_fn(ty) {
            self.values.insert(name.to_string(), found);
        }
    }
    /// What a lazy chain is made of. Its items can be copied if it only borrows them.
    fn made_of(&self, e: &Expr) -> Made {
        match &e.kind {
            Kind::Local(name) if matches!(e.ty, Ty::Lazy(_)) => self.chain_in.get(name).cloned().unwrap_or_default(),
            Kind::Move(x) | Kind::Ref(x) | Kind::Inline(x) if matches!(x.ty, Ty::Lazy(_)) => self.made_of(x),
            Kind::Block(_, Some(x)) => self.made_of(x),
            Kind::Call(name, _) if matches!(e.ty, Ty::Lazy(_)) => Made { calls: vec![name.clone()], ..Made::default() },
            Kind::Std("clone", xs) if matches!(e.ty, Ty::Lazy(_)) => self.made_of(&xs[0]),
            _ if matches!(e.ty, Ty::Ref(_)) => Made::default(),
            Kind::Std("items.range" | "items.copied" | "items.borrowed", _) => Made::default(),
            Kind::Std(name, _) if name.starts_with("string.each_") => Made::default(),
            Kind::Std("steps.next", _) => Made::fixed("these items come from a `next`, and only once", &e.span),
            Kind::Std(name, xs) if name.starts_with("steps.") || name.starts_with("lazy.") => {
                let is_step = |x: &&Expr| !matches!(x.ty.strip(), Ty::Int(_)) && !is_fn(&x.ty);
                let made = xs.iter().filter(is_step).fold(Made::default(), |all, x| all.with(self.made_of(x)));
                let Some((x, value)) = xs.iter().find_map(|x| Some((x, self.steps.get(&x.span)?))) else { return made };

                made.with(match &value.changes {
                    Some((what, at)) => Made::fixed(format!("this step changes {what}"), at),
                    None if !value.calls.is_empty() => Made::fixed("this function can change something", &x.span),
                    None => Made::fixed("this step has something of its own", &x.span),
                })
            }
            _ => Made::fixed("the chain takes these items, and doesn't borrow them", &e.span),
        }
    }

    fn stmt(&mut self, s: &mut Stmt) {
        match s {
            Stmt::Let { pat, value, else_ } => {
                let found = self.value(value);
                else_.iter_mut().for_each(|x| drop(self.value(x)));

                if let Pat::Bind(name, Ty::Lazy(_), _) = &*pat {
                    let made = self.made_of(value);
                    self.chain_in.insert(name.clone(), made);
                }

                match pat {
                    Pat::Bind(name, ty, _) => self.bind(name, ty, found),
                    pat => self.declare_all(pat),
                }
            }
            Stmt::Assign(place, value) => {
                let new = self.value(value);
                let old = self.value(place);
                let is_changing = new.value.is_changing() || old.value.is_changing();

                if is_fn(&place.ty) && (matches!(place.ty, Ty::Fn(..)) || is_changing) {
                    let what = "a new function for a variable that has one";
                    self.l.unsupported_so(&place.span, what, "keep it in a struct: `step.run = fun x -> …`");
                }

                self.change(place, &place.span);
            }
            Stmt::Update(place, _, value, ..) => {
                self.value(value);
                self.value(place);
                self.change(place, &place.span);
            }
            Stmt::For { par, pat, iter, body } => {
                match iter {
                    Iter::Range(a, b, _) => {
                        self.value(a);
                        self.value(b);
                    }
                    Iter::Items(x) | Iter::User(x, _) | Iter::Rust(x, _) => {
                        self.value(x);
                    }
                }

                if *par {
                    self.frames.push(Frame { is_par: true, ..Frame::default() });
                }

                self.declare_all(pat);
                self.value(body);

                if *par {
                    self.frames.pop();
                }
            }
            Stmt::While(test, body) => {
                self.value(test);
                self.value(body);
            }
            Stmt::Expr(x) => {
                self.value(x);
            }
        }
    }
}

impl Calls {
    fn add(&mut self, param: Param, new: Given) {
        if !self.given.contains_key(&param) {
            self.again.push(param.0.clone());
        }

        let given = self.given.entry(param).or_default();

        match given.iter_mut().find(|g| g.by == new.by && g.at == new.at) {
            Some(known) => *known = new,
            None => given.push(new),
        }
    }
    /// The closures that get to this parameter, also through other functions.
    fn givers(&self, param: &Param) -> Vec<Giver> {
        let (mut work, mut seen, mut all) = (vec![param.clone()], HashSet::new(), Vec::new());

        while let Some(param) = work.pop() {
            for g in self.given.get(&param).into_iter().flatten() {
                work.extend(g.value.calls.iter().map(|&i| (g.by.clone(), i)).filter(|p| seen.insert(p.clone())));
                let changes = g.value.changes.iter().cloned();
                all.extend(changes.map(|changes| Giver { to: param.0.clone(), at: g.at.clone(), changes }));
            }
        }

        all
    }
}

impl Lowerer<'_> {
    /// `used` is how many functions `main` needs. Those are the last ones.
    pub(super) fn find_changing(&mut self, p: &mut Program, used: usize) {
        let numbers: HashMap<String, usize> = p.fns.iter().enumerate().map(|(i, f)| (f.name.clone(), i)).collect();
        let mut calls = Calls::default();
        let mut chains_of = HashMap::new();
        let mut work: Vec<usize> = (0..p.fns.len()).collect();

        // Rust may give these a function that changes something.
        for f in p.all_listed() {
            for (i, _) in f.params.iter().enumerate().filter(|(_, (_, t))| matches!(t, Ty::RefMut(_)) && is_fn(t)) {
                let changes = Some(("things in Rust".to_string(), f.span.clone()));
                let value = FnValue { changes, ..FnValue::default() };
                calls.add((f.core.clone(), i), Given { by: String::new(), at: f.span.clone(), value });
            }
        }

        while let Some(i) = work.pop() {
            let f = &mut p.fns[i];
            self.is_used = i + used >= numbers.len();
            let by = f.name.clone();
            let (values, made) = (HashMap::new(), HashMap::new());
            let (frames, steps) = (Vec::new(), HashMap::new());
            let params = f.params.iter().enumerate().filter(|(_, (_, t))| matches!(t, Ty::Lazy(_)));
            let given = |i: usize| Made { params: vec![i], ..Made::default() };
            let chain_in = params.map(|(i, (name, _))| (name.clone(), given(i))).collect();
            let chains = Chains::default();
            let mut walk = Walk { l: self, calls: &mut calls, by, values, made, frames, steps, chain_in, chains };

            for (number, (name, ty)) in f.params.iter().enumerate() {
                let is_changing = is_fn(ty) && walk.calls.given.contains_key(&(f.name.clone(), number));
                let calls = is_changing.then_some(number).into_iter().collect();
                let value = FnValue { calls, ..FnValue::default() };
                walk.bind(name, ty, Found { value, captures: Some(f.body.span.clone()), captures_function: false });
            }

            walk.value(&mut f.body);

            if is_fn(&f.ret) {
                walk.l.unsupported(&f.body.span, "a function that returns a function");
            }

            if matches!(f.ret, Ty::Lazy(_)) {
                walk.chains.result = walk.made_of(&f.body);
            }

            chains_of.insert(f.name.clone(), walk.chains);
            let all = walk.values.into_iter().map(|(name, found)| (name, found.value));
            f.functions = all.filter(|(_, value)| *value != FnValue::default()).collect();

            if let Kind::Dispatch(method, _) = &f.body.kind {
                let (by, method) = (f.name.clone(), method.clone());
                let changing: BTreeSet<usize> = f.functions.values().flat_map(|v| v.calls.clone()).collect();
                let of = p.dyns.iter().filter(|d| d.methods.iter().any(|m| m.call == by));
                for (call, _) in of.flat_map(|d| {
                    let all = d.impls.iter().flat_map(|of| d.methods.iter().zip(&of.1));
                    all.filter(|(m, _)| m.name == method).map(|(_, call)| call)
                }) {
                    for &i in &changing {
                        let value = FnValue { calls: [i].into(), ..FnValue::default() };
                        calls.add((call.clone(), i), Given { by: by.clone(), at: 0..0, value });
                    }
                }
            }

            work.extend(calls.again.drain(..).filter_map(|name| numbers.get(&name)));
        }

        self.is_used = true;

        // The next round takes these functions again, so they stay as they are.
        if self.changed && self.takes_again {
            return;
        }

        self.copy_chains(p, &chains_of);
        self.check_endless_chains(p);

        for (param, at, by) in &calls.in_threads {
            for giver in calls.givers(param) {
                let mut e = giver.error("data-race", "calls this function from several threads");
                let here = match by.as_str() {
                    "par for" => "it is called here, in a `par for`".into(),
                    by => format!("it is given to `{by}` here"),
                };
                e.notes.push((at.clone(), here));
                let is_in_rust = p.listed.iter().any(|f| f.span == giver.at);
                let help = if is_in_rust { "leave out the `&mut` in the `.nzi`" } else { check::RACE_HELP };
                e.help = Some(help.into());
                self.notes.errors.push(e);
            }
        }

        let given: HashSet<Param> = calls.given.keys().cloned().collect();

        for f in p.fns.iter_mut() {
            if given.is_empty() && f.functions.is_empty() {
                continue;
            }

            for value in f.functions.values_mut() {
                value.givers = value.calls.iter().flat_map(|&i| calls.givers(&(f.name.clone(), i))).collect();
            }

            let changing_stored = &self.changing_stored;
            Rewrite { functions: &f.functions, given: &given, changing_stored }.expr(&mut f.body);
            retype(&given, &f.name, f.params.iter_mut().map(|p| &mut p.1));
        }

        for d in &mut p.dyns {
            d.methods.iter_mut().for_each(|m| retype(&given, &m.call, m.params.iter_mut()));
            d.impls.iter_mut().flat_map(|i| &mut i.1).for_each(|(call, ps)| retype(&given, call, ps.iter_mut()));
        }
    }
}

fn retype<'t>(given: &HashSet<Param>, name: &str, params: impl Iterator<Item = &'t mut Ty>) {
    for (i, ty) in params.enumerate().filter(|(_, ty)| is_fn(ty)) {
        if given.contains(&(name.to_string(), i)) {
            *ty = mut_fn(ty);
        }
    }
}

/// Writes down where a function that changes something is lent.
struct Rewrite<'r> {
    functions: &'r HashMap<String, FnValue>,
    given: &'r HashSet<Param>,
    changing_stored: &'r HashSet<Ty>,
}

impl Rewrite<'_> {
    fn is_changing(&self, name: &str) -> bool {
        self.functions.get(name).is_some_and(|f| f.is_changing())
    }
    /// Is it a variable with such a function?
    fn has_changing(&self, e: &Expr) -> bool {
        matches!(&source(e).kind, Kind::Local(name) if self.is_changing(name))
    }

    /// Can this function be called only once?
    fn moves(&self, f: &Expr) -> bool {
        matches!(&f.kind, Kind::Local(name) if self.functions.get(name).is_some_and(|f| f.moves.is_some()))
    }

    /// `&mut f`. One that changes nothing can be shared, so that is `&mut &f`.
    fn lend(&self, e: &mut Expr) {
        let given = std::mem::replace(e, unit(&(0..0)));
        let (span, ty) = (given.span.clone(), mut_fn(&given.ty));
        let from = deref_all(into_source(given));
        let is_shared = matches!(source(&from).kind, Kind::Local(_)) && !self.has_changing(&from);

        let from = match &from.ty {
            ty if self.changing_stored.contains(ty) => from,
            Ty::Stored(function) => {
                let ty = function.clone().by_ref();
                ex(Kind::Ref(bx(from)), ty, &span)
            }
            _ if is_shared => {
                let ty = from.ty.clone().by_ref();
                ex(Kind::Ref(bx(from)), ty, &span)
            }
            _ => from,
        };

        *e = ex(Kind::RefMut(bx(from)), ty, &span);
    }
    /// The value of a new variable.
    fn bind(&self, name: &str, value: &mut Expr) {
        if matches!(value.ty, Ty::Ref(_)) && self.is_changing(name) {
            self.lend(value);
        }
    }

    fn expr(&self, e: &mut Expr) {
        e.parts(&mut |x| self.expr(x));

        match &mut e.kind {
            Kind::Call(name, xs) => {
                for (i, x) in xs.iter_mut().enumerate() {
                    if is_fn(&x.ty) && self.given.contains(&(name.clone(), i)) {
                        self.lend(x);
                    }
                }
            }
            Kind::CallValue(f, _) if self.moves(f) => {
                let place = std::mem::replace(&mut **f, unit(&(0..0)));
                let (ty, span) = (place.ty.clone(), place.span.clone());
                **f = ex(Kind::Move(bx(place)), ty, &span);
            }
            Kind::CallValue(f, _) if self.has_changing(f) => self.lend(f),
            Kind::Keeping(values, _) => values.iter_mut().for_each(|(name, value)| self.bind(name, value)),
            Kind::Block(stmts, _) => {
                for s in stmts {
                    if let Stmt::Let { pat: Pat::Bind(name, ty, _), value, .. } = s {
                        self.bind(name, value);

                        if is_fn(ty) {
                            *ty = value.ty.clone();
                        }
                    }
                }
            }
            _ => {}
        }

        if !is_fn(&e.ty) {
            return;
        }

        match &e.kind {
            Kind::Local(name) if matches!(e.ty, Ty::Ref(_)) && self.is_changing(name) => e.ty = mut_fn(&e.ty),
            Kind::Ref(_) | Kind::Copy(_) | Kind::Move(_) if matches!(e.ty, Ty::Ref(_)) && self.has_changing(e) => {
                self.lend(e);
            }
            Kind::Block(_, Some(last)) | Kind::Inline(last) => e.ty = last.ty.clone(),
            _ => {}
        }
    }
}
