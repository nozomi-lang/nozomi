//! What a `within` can stop. A future of a Rust crate has no way to say so: it is dropped, and
//! what waits for it ends there. So a `within` that can end one has to give something else.

use crate::ast::Span;
use crate::check::CheckError;
use crate::core::{Expr, Function, Iter, Kind, Pat, Program, Stmt, Ty};
use crate::lower::source_name;
use crate::rust_crates::{Path, INTO_FUTURE};
use nozomi_syntax::table::{HashMap, HashSet, New};
use std::collections::BTreeSet;

const ANY: &str = "a future of a Rust crate";

/// What a future can wait for: a function of a crate, and futures of these parameters.
#[derive(Clone, Default, PartialEq)]
struct Waits {
    crates: Option<(String, Span)>,
    params: BTreeSet<usize>,
}

impl Waits {
    fn add(&mut self, other: &Waits) {
        self.crates = self.crates.take().or(other.crates.clone());
        self.params.extend(&other.params);
    }
    fn with(mut self, other: &Waits) -> Waits {
        self.add(other);
        self
    }
}

#[derive(Clone, Default, PartialEq)]
struct Seen {
    waits: Waits,
    /// The parameters that a `within` gets which has nothing to give if it stops one, and what
    /// that would have to be.
    limited: HashMap<usize, (Span, Ty)>,
    vars: HashMap<String, Waits>,
}

pub fn check(p: &Program) -> Vec<CheckError> {
    if !p.crates.fns.values().flatten().any(|f| f.is_async) {
        return vec![];
    }

    let mut bodies: Vec<Expr> = p.fns.iter().map(|f| f.body.clone()).collect();
    let mut seen: HashMap<&str, Seen> = p.fns.iter().map(|f| (f.name.as_str(), Seen::default())).collect();

    loop {
        let mut errors = Vec::new();
        let mut is_done = true;

        for (f, body) in p.fns.iter().zip(&mut bodies) {
            let now = seen[f.name.as_str()].clone();
            let mut look = Look { p, seen: &seen, f, now, waits: vec![Waits::default()], errors: &mut errors };
            let given = look.at(body);
            let mut now = look.now;
            now.waits.add(&look.waits[0].clone().with(&given));

            if seen[f.name.as_str()] != now {
                seen.insert(&f.name, now);
                is_done = false;
            }
        }

        if is_done {
            return errors;
        }
    }
}

struct Look<'a, 'e> {
    p: &'a Program,
    seen: &'e HashMap<&'a str, Seen>,
    f: &'a Function,
    now: Seen,
    /// What the function waits for itself, and each scope in it.
    waits: Vec<Waits>,
    errors: &'e mut Vec<CheckError>,
}

impl Look<'_, '_> {
    /// Looks at everything in `e`. Gives what a future in its value can wait for.
    fn at(&mut self, e: &mut Expr) -> Waits {
        let found = match &mut e.kind {
            Kind::Local(name) => {
                let param = self.f.params.iter().position(|p| p.0 == *name);
                let params = param.into_iter().collect();
                self.now.vars.get(name).cloned().unwrap_or_default().with(&Waits { crates: None, params })
            }
            Kind::Await(work) => {
                let work = self.at(work);
                self.wait(&work);
                work
            }
            Kind::Return(value) => {
                let value = self.at(value);
                self.wait(&value);
                value
            }
            Kind::Rust(f, xs) => {
                let mut all = self.all(xs);

                if f.is_async {
                    all.add(&Waits { crates: Some((name_of(&f.path), e.span.clone())), ..Waits::default() });
                }

                all
            }
            Kind::Call(name, xs) => {
                let given: Vec<Waits> = xs.iter_mut().map(|x| self.at(x)).collect();
                self.keep(xs, &given);
                self.call(name, &given, &e.span)
            }
            Kind::Std("within", xs) => {
                let given: Vec<Waits> = xs.iter_mut().map(|x| self.at(x)).collect();
                let Ty::Future(of) = &e.ty else { unreachable!("a `within`") };
                self.limit(&given[1], &(e.span.clone(), (**of).clone()), None);
                Waits::default()
            }
            Kind::Std("within_or" | "within_time", xs) => {
                self.all(xs);
                Waits::default()
            }
            // A scope ends like a task in it.
            Kind::Std("tasks.spawn" | "tasks.spawn_fallible" | "tasks.spawn_isolated", xs) => {
                let work = self.all(xs);
                self.wait(&work);
                Waits::default()
            }
            Kind::Std(_, xs) => {
                let given: Vec<Waits> = xs.iter_mut().map(|x| self.at(x)).collect();
                self.keep(xs, &given);
                given.iter().fold(Waits::default(), Waits::with)
            }
            Kind::Scope(_, body) => {
                self.waits.push(Waits::default());
                let value = self.at(body);
                self.waits.pop().unwrap_or_default().with(&value)
            }
            Kind::Keeping(values, work) => {
                for (name, value) in values {
                    let value = self.at(value);
                    self.now.vars.entry(name.clone()).or_default().add(&value);
                }

                self.at(work)
            }
            // What it is called with isn't known here.
            Kind::Closure { params, body, .. } => {
                for (name, ty) in params {
                    if self.has_future(ty) {
                        let any = Waits { crates: Some((ANY.into(), e.span.clone())), ..Waits::default() };
                        self.now.vars.insert(name.clone(), any);
                    }
                }

                self.at(body)
            }
            Kind::Match(value, arms) => {
                let value = self.at(value);
                let mut all = Waits::default();

                for arm in arms {
                    self.bind(&arm.pat, &value);

                    if let Some((pat, test)) = &mut arm.guard {
                        self.bind(pat, &value);
                        self.at(test);
                    }

                    all.add(&self.at(&mut arm.body));
                }

                all
            }
            Kind::Block(stmts, last) => {
                stmts.iter_mut().for_each(|s| self.statement(s));
                last.as_mut().map(|x| self.at(x)).unwrap_or_default()
            }
            _ => {
                let mut all = Waits::default();
                e.parts(&mut |x| all.add(&self.at(x)));
                all
            }
        };

        if self.has_future(&e.ty) {
            found
        } else {
            Waits::default()
        }
    }

    fn all(&mut self, xs: &mut [Expr]) -> Waits {
        xs.iter_mut().fold(Waits::default(), |all, x| all.with(&self.at(x)))
    }

    fn statement(&mut self, s: &mut Stmt) {
        match s {
            Stmt::Let { pat, value, else_ } => {
                let value = self.at(value);
                self.bind(pat, &value);
                else_.iter_mut().for_each(|x| drop(self.at(x)));
            }
            Stmt::Assign(place, value) | Stmt::Update(place, _, value, ..) => {
                let value = self.at(value);
                self.at(place);
                self.put(place, &value);
            }
            Stmt::For { pat, iter, body, .. } => {
                let items = match iter {
                    Iter::Range(a, b, _) => self.at(a).with(&self.at(b)),
                    Iter::Items(x) | Iter::User(x, _) | Iter::Rust(x, _) => self.at(x),
                };
                self.bind(pat, &items);
                self.at(body);
            }
            Stmt::While(test, body) => {
                self.at(test);
                self.at(body);
            }
            Stmt::Expr(x) => drop(self.at(x)),
        }
    }

    fn call(&mut self, name: &str, given: &[Waits], span: &Span) -> Waits {
        let Some(f) = self.seen.get(name) else { return Waits::default() };
        let mut all = Waits { crates: f.waits.crates.clone(), params: BTreeSet::new() };
        f.waits.params.iter().for_each(|i| all.add(&given[*i]));

        for (i, limit) in &f.limited {
            self.limit(&given[*i], limit, Some((name, span)));
        }

        all
    }

    /// A `within` that has only an `of` to give gets this, or a function that has one does.
    fn limit(&mut self, work: &Waits, limit: &(Span, Ty), call: Option<(&str, &Span)>) {
        for i in &work.params {
            self.now.limited.entry(*i).or_insert_with(|| limit.clone());
        }

        let (Some((waits_for, at)), (within, of)) = (&work.crates, limit) else { return };
        self.errors.push(error(waits_for, at, within, of, call));
    }

    /// The function, or the scope that this is in, waits for `work`.
    fn wait(&mut self, work: &Waits) {
        self.waits.last_mut().expect("a function").add(work);
    }

    /// `list.push work`: the ones that a call changes can have what else it gets.
    fn keep(&mut self, xs: &[Expr], given: &[Waits]) {
        let all = given.iter().fold(Waits::default(), Waits::with);

        for x in xs {
            if all != Waits::default() && matches!(x.ty, Ty::RefMut(_)) && self.has_future(&x.ty) {
                self.put(x, &all);
            }
        }
    }
    fn put(&mut self, place: &Expr, value: &Waits) {
        if let Some(name) = root(place) {
            self.now.vars.entry(name.into()).or_default().add(value);
        }
    }

    fn bind(&mut self, pat: &Pat, value: &Waits) {
        let mut names = Vec::new();
        names_in(pat, &mut names);

        for (name, ty) in names {
            if self.has_future(ty) {
                self.now.vars.entry(name.clone()).or_default().add(value);
            }
        }
    }

    /// Can a value of this type have a future in it, or a function that gives one?
    fn has_future(&self, t: &Ty) -> bool {
        has_future(self.p, t, &mut HashSet::new())
    }
}

fn has_future(p: &Program, t: &Ty, seen: &mut HashSet<Ty>) -> bool {
    match t {
        Ty::Future(_) | Ty::Fn(..) | Ty::Lazy(_) | Ty::Param(_) => true,
        Ty::Ref(t) | Ty::RefMut(t) | Ty::Ptr(t, _) | Ty::Stored(t) => has_future(p, t, seen),
        Ty::Vector(t) | Ty::Range(t) | Ty::Atomic(t) | Ty::Option(t) => has_future(p, t, seen),
        Ty::Map(a, b) | Ty::Result(a, b) => has_future(p, a, seen) || has_future(p, b, seen),
        Ty::Tuple(ts) => ts.iter().any(|t| has_future(p, t, seen)),
        Ty::Named(_, args) if seen.insert(t.clone()) => {
            args.iter().chain(p.fields(t).into_iter().map(|f| &f.ty)).any(|t| has_future(p, t, seen))
        }
        _ => false,
    }
}

fn root(place: &Expr) -> Option<&str> {
    match &place.kind {
        Kind::Local(name) => Some(name),
        Kind::Field(x, _) | Kind::Index(x, _) | Kind::Deref(x) | Kind::Ref(x) | Kind::RefMut(x) | Kind::Move(x) => {
            root(x)
        }
        _ => None,
    }
}

fn names_in<'a>(pat: &'a Pat, names: &mut Vec<(&'a String, &'a Ty)>) {
    match pat {
        Pat::Bind(name, ty, _) => names.push((name, ty)),
        Pat::Range(a, b, _) | Pat::As(a, b) => [a, b].into_iter().for_each(|p| names_in(p, names)),
        Pat::Tuple(_, pats) | Pat::Variant(_, _, pats) => pats.iter().for_each(|p| names_in(p, names)),
        Pat::Struct(_, fields) => fields.iter().for_each(|f| names_in(&f.1, names)),
        Pat::Slice { before, rest, after, .. } => {
            before.iter().chain(rest.as_deref()).chain(after).for_each(|p| names_in(p, names))
        }
        Pat::Deref(_, p) | Pat::Rust(_, p) => names_in(p, names),
        Pat::Wild | Pat::Bool(_) | Pat::Int(_) | Pat::Char(_) | Pat::Str(_) => {}
    }
}

/// `recv`, as a message has it.
pub fn name_of(path: &Path) -> String {
    match path {
        Path::Free(path) => format!("`{}`", path.rsplit("::").next().unwrap_or(path)),
        Path::Method(_, _, name) if name != INTO_FUTURE => format!("`{name}`"),
        _ => ANY.into(),
    }
}

/// `within` can only give an `of`, and ends what waits for a crate.
fn error(waits_for: &str, at: &Span, within: &Span, of: &Ty, call: Option<(&str, &Span)>) -> CheckError {
    let name = call.and_then(|(name, _)| source_name(name)).map_or("this".into(), |name| format!("`{name}`"));
    let who = call.map_or("`within`".into(), |_| name);
    let span = call.map_or(within, |call| call.1);
    let message = format!("{who} can stop this while it waits for {waits_for}, and `{of}` has no place for `Stopped`");
    let mut e = CheckError::new("stopped-without-error", span, message);
    e.notes.push((at.clone(), format!("{waits_for} is dropped then, and nothing after it runs")));

    if call.is_some() {
        e.notes.push((within.clone(), "this `within` has nothing to give then".into()));
    }

    e.help = Some(match of {
        Ty::Result(_, error) => format!(
            "instead of `{error}`, the error can be an `Error`, or an `enum` with a variant such as `| Late Stopped from`"
        ),
        of => format!("give the `within` a function whose result is a `Result<{of}, Stopped>`"),
    });
    e
}
