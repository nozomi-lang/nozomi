//! Changes a value where it is, if a function only takes it to give it back changed:
//!
//! ```text
//! counts = counts.updated word add_one
//! words.fold Map.new fun counts word -> counts.updated word add_one
//! ```
//!
//! A value moves in and out of such a function, and a map has 40 bytes, a `SortedMap` 80. So each
//! one that is called like this gets a second version, which takes a `&mut` and gives nothing.
//! This comes after the ownership check, so it never changes what a program may do.

use crate::core::*;
use nozomi_syntax::table::{HashMap, HashSet, New};

/// The version with a `&mut` of each function that has one, by the name of the first one.
type Versions = HashMap<String, Function>;

pub fn change(program: &mut Program) {
    let mut versions = Versions::new();

    // `let twice counts = counts.updated a f |> .updated b f` needs the version of `updated`.
    loop {
        let is_left = |f: &&Function| !versions.contains_key(&f.name) && can_have_version(f, program);
        let found: Vec<_> = program.fns.iter().filter(is_left).filter_map(|f| version(f, &versions)).collect();

        if found.is_empty() {
            break;
        }

        versions.extend(found);
    }

    if versions.is_empty() {
        return;
    }

    let (mut used, mut done) = (Vec::new(), HashSet::new());
    let mut fns = std::mem::take(&mut program.fns);
    fns.iter_mut().for_each(|f| in_function(f, &versions, program, &mut used));

    while let Some(name) = used.pop() {
        if !done.insert(name.clone()) {
            continue;
        }

        let mut f = versions[&name].clone();
        calls_in(&f.body, &versions, &mut used);
        in_function(&mut f, &versions, program, &mut used);

        for names in [&mut program.sent, &mut program.refusing] {
            if names.contains(&name) {
                names.insert(f.name.clone());
            }
        }

        fns.push(f.name.clone(), f);
    }

    program.fns = fns;
}

/// Is it a value that a move copies more of than a borrow, and that nobody can have twice?
fn is_moved(ty: &Ty, program: &Program) -> bool {
    match ty {
        Ty::Vector(_) | Ty::Map(..) | Ty::Str => true,
        Ty::Named(name, _) => !name.starts_with("Rust.") && program.types.get(ty).is_some_and(|t| !t.copy),
        _ => false,
    }
}

fn can_have_version(f: &Function, program: &Program) -> bool {
    let is_same = f.params.first().is_some_and(|(_, ty)| *ty == f.ret && is_moved(ty, program));
    is_same && !f.is_async && f.split == 0 && f.last_calls.is_empty() && f.name != program.main
}

fn version(f: &Function, versions: &Versions) -> Option<(String, Function)> {
    let (first, ty) = f.params[0].clone();
    let own = Expr { kind: Kind::Local(first.clone()), ty: Ty::RefMut(Box::new(ty.clone())), span: f.span.clone() };
    let place = Expr { kind: Kind::Deref(Box::new(own)), ty, span: f.span.clone() };
    let body = State::new(first, place, versions).given(f.body.clone())?;

    let mut new = Function { name: format!("{}_in_place", f.name), ret: Ty::Unit, body, ..f.clone() };
    new.params[0].1 = Ty::RefMut(Box::new(new.params[0].1.clone()));
    new.writes_borrow = false;

    // What it gave back is what the value has later.
    let given = std::mem::take(&mut new.lending.returned);
    let kept = given.into_iter().filter(|(from, _)| *from != 0);
    new.lending.kept.extend(kept.map(|(from, inside)| Kept { into: 0, behind: false, from, inside, through: true }));
    Some((f.name.clone(), new))
}

fn calls_in(e: &Expr, versions: &Versions, used: &mut Vec<String>) {
    if let Kind::Call(name, _) = &e.kind {
        used.extend(versions.iter().find(|(_, f)| f.name == *name).map(|(name, _)| name.clone()));
    }

    e.parts_ref(&mut |x| calls_in(x, versions, used));
}

struct Pass<'a> {
    versions: &'a Versions,
    program: &'a Program,
    /// The parameters of closures that Rust gets no type for.
    kept: HashSet<String>,
    used: &'a mut Vec<String>,
}

fn in_function(f: &mut Function, versions: &Versions, program: &Program, used: &mut Vec<String>) {
    let kept = f.closures.kept.iter().chain(f.closures.returned.keys()).cloned().collect();
    in_code(&mut f.body, &mut Pass { versions, program, kept, used });
}

/// Looks for the places where a value goes in and comes back.
fn in_code(e: &mut Expr, pass: &mut Pass) {
    e.parts(&mut |x| in_code(x, pass));

    match &mut e.kind {
        Kind::Block(stmts, _) => {
            for s in stmts {
                if let Stmt::Assign(place, value) = s {
                    if let Some(change) = changed(place, value, pass.versions) {
                        calls_in(&change, pass.versions, pass.used);
                        *s = Stmt::Expr(change);
                    }
                }
            }
        }
        Kind::Std(name @ "items.fold", xs) => {
            if let Some(f) = fold(&xs[2], pass) {
                calls_in(&f, pass.versions, pass.used);
                (*name, xs[2]) = ("items.fold_in_place", f);
            }
        }
        _ => {}
    }
}

/// `counts = counts.updated word f` as a call that gives nothing.
fn changed(place: &Expr, value: &Expr, versions: &Versions) -> Option<Expr> {
    // Most values are nothing like it.
    if !has_call(value, versions) {
        return None;
    }

    let Kind::Local(name) = &place.kind else { return None };
    State::new(name.clone(), place.clone(), versions).given(value.clone())
}

/// `fun counts word -> counts.updated word f` with a `&mut` for the first one.
fn fold(f: &Expr, pass: &Pass) -> Option<Expr> {
    let (Kind::Closure { params, body, moves }, Ty::Fn(types, _)) = (&f.kind, &f.ty) else { return None };
    let (first, ty) = params.first()?.clone();

    if !is_moved(&ty, pass.program) || params.iter().any(|p| pass.kept.contains(&p.0)) {
        return None;
    }

    let lent = Ty::RefMut(Box::new(ty.clone()));
    let own = Expr { kind: Kind::Local(first.clone()), ty: lent.clone(), span: f.span.clone() };
    let place = Expr { kind: Kind::Deref(Box::new(own)), ty, span: f.span.clone() };
    let body = Box::new(State::new(first, place, pass.versions).given((**body).clone())?);
    let (mut params, mut types) = (params.clone(), types.clone());
    (params[0].1, types[0]) = (lent.clone(), lent);
    let ty = Ty::Fn(types, Box::new(Ty::Unit));
    Some(Expr { kind: Kind::Closure { params, body, moves: *moves }, ty, span: f.span.clone() })
}

fn has_call(e: &Expr, versions: &Versions) -> bool {
    let mut found = matches!(&e.kind, Kind::Call(name, _) if versions.contains_key(name));

    if !found {
        e.parts_ref(&mut |x| found = found || has_call(x, versions));
    }

    found
}

fn mentions(e: &Expr, name: &str) -> bool {
    let mut found = matches!(&e.kind, Kind::Local(n) if n == name);

    if !found {
        e.parts_ref(&mut |x| found = found || mentions(x, name));
    }

    found
}

/// A value that stays where it is, though the code moves it on.
#[derive(Clone)]
struct State<'a> {
    /// The variable that has it now, and those that had it before.
    name: String,
    before: Vec<String>,
    /// Where it stays.
    place: Expr,
    versions: &'a Versions,
}

/// What is around a part of the code.
#[derive(Clone, Copy, Default)]
struct Around {
    /// Is the place only read or changed there, and not moved?
    is_lent: bool,
    in_loop: bool,
    in_closure: bool,
}

impl<'a> State<'a> {
    fn new(name: String, place: Expr, versions: &'a Versions) -> State<'a> {
        State { name, before: vec![], place, versions }
    }

    fn is_in(&self, e: &Expr) -> bool {
        mentions(e, &self.name)
    }

    /// An expression that gives the value back, as one that only changes it.
    fn given(mut self, e: Expr) -> Option<Expr> {
        let Expr { kind, ty, span } = e;
        let there = |kind: Kind| Some(Expr { kind, ty: Ty::Unit, span: span.clone() });

        match kind {
            Kind::Local(name) if name == self.name => there(Kind::Block(vec![], None)),
            Kind::Move(x) if matches!(&x.kind, Kind::Local(name) if *name == self.name) => {
                there(Kind::Block(vec![], None))
            }
            Kind::Call(name, xs) => {
                let version = self.versions.get(&name)?;
                let mut xs = xs.into_iter();
                let first = xs.next()?;
                let rest = xs.map(|x| if self.is_in(&x) { None } else { self.read(x) }).collect::<Option<Vec<_>>>()?;
                let lent = Kind::RefMut(Box::new(self.place.clone()));
                let lent = Expr { kind: lent, ty: Ty::RefMut(Box::new(ty)), span: span.clone() };
                let args = [lent].into_iter().chain(rest).collect();
                let call = Expr { kind: Kind::Call(version.name.clone(), args), ty: Ty::Unit, span: span.clone() };
                let before = self.given(first)?;

                if matches!(&before.kind, Kind::Block(stmts, None) if stmts.is_empty()) {
                    return Some(call);
                }

                there(Kind::Block(vec![Stmt::Expr(before)], Some(Box::new(call))))
            }
            Kind::If(test, then, Some(other)) => {
                let test = Box::new(self.read(*test)?);
                let then = Box::new(self.clone().given(*then)?);
                there(Kind::If(test, then, Some(Box::new(self.given(*other)?))))
            }
            Kind::Match(x, arms) => {
                let x = Box::new(self.read(*x)?);
                let arm = |arm: Arm| {
                    let guard = match arm.guard {
                        Some((pat, test)) => Some((pat, self.read(test)?)),
                        None => None,
                    };
                    Some(Arm { pat: arm.pat, guard, body: self.clone().given(arm.body)? })
                };
                there(Kind::Match(x, arms.into_iter().map(arm).collect::<Option<_>>()?))
            }
            Kind::Block(stmts, Some(last)) => {
                let mut out = Vec::new();

                for s in stmts {
                    match s {
                        // `let mut all = self`: from here on, this is its name.
                        Stmt::Let { pat: Pat::Bind(name, _, false), value, else_: None } if self.moves(&value) => {
                            out.push(Stmt::Expr(self.clone().given(value)?));
                            self.before.push(std::mem::replace(&mut self.name, name));
                        }
                        s => {
                            // As a block, a statement has its parts as any other expression.
                            let one = Expr { kind: Kind::Block(vec![s], None), ty: Ty::Unit, span: span.clone() };
                            let Kind::Block(stmts, _) = self.read(one)?.kind else { unreachable!() };
                            out.extend(stmts);
                        }
                    }
                }

                there(Kind::Block(out, Some(Box::new(self.given(*last)?))))
            }
            _ => None,
        }
    }

    /// Does the value go in there, and not only a borrow or a part of it?
    fn moves(&self, e: &Expr) -> bool {
        match &e.kind {
            Kind::Local(name) => *name == self.name,
            Kind::Move(x) => self.moves(x),
            Kind::Call(_, xs) => xs.first().is_some_and(|x| self.moves(x)),
            Kind::If(_, then, Some(other)) => self.moves(then) || self.moves(other),
            Kind::Match(_, arms) => arms.iter().any(|arm| self.moves(&arm.body)),
            Kind::Block(_, Some(last)) => self.moves(last),
            _ => false,
        }
    }

    /// Code that only borrows the value or changes it.
    fn read(&self, mut e: Expr) -> Option<Expr> {
        self.reads(&mut e, Around::default()).then_some(e)
    }

    fn reads(&self, e: &mut Expr, around: Around) -> bool {
        let inside = Around { is_lent: false, ..around };
        let lent = Around { is_lent: true, ..around };

        match &mut e.kind {
            Kind::Local(name) if *name == self.name => {
                *e = Expr { span: e.span.clone(), ..self.place.clone() };
                around.is_lent
            }
            Kind::Local(name) => !self.before.contains(name),
            Kind::Field(x, _) | Kind::Deref(x) => self.reads(x, around),
            Kind::Index(x, i) => self.reads(x, around) && self.reads(i, inside),
            Kind::Ref(x) | Kind::RefMut(x) | Kind::Copy(x) => self.reads(x, lent),
            // It would leave without the value, or in the middle of a change.
            Kind::Return(x) => around.in_closure && self.reads(x, inside),
            Kind::Break | Kind::Continue => around.in_loop,
            Kind::Closure { body, moves, .. } => {
                let is_taken = *moves && self.is_in(body);
                !is_taken && self.reads(body, Around { in_closure: true, ..Around::default() })
            }
            Kind::Await(_) | Kind::Scope(..) | Kind::Keeping(..) | Kind::Inline(_) => {
                let mut is_free = !self.is_in(e);
                e.parts(&mut |x| is_free = is_free && self.reads(x, inside));
                is_free
            }
            Kind::Block(stmts, last) => {
                stmts.iter_mut().all(|s| self.reads_statement(s, around))
                    && last.as_mut().is_none_or(|x| self.reads(x, inside))
            }
            _ => {
                let mut is_read = true;
                e.parts(&mut |x| is_read = is_read && self.reads(x, inside));
                is_read
            }
        }
    }

    fn reads_statement(&self, s: &mut Stmt, around: Around) -> bool {
        let inside = Around { is_lent: false, ..around };
        let lent = Around { is_lent: true, ..around };
        let looped = Around { in_loop: true, ..inside };

        match s {
            // `all = all.updated key f`
            Stmt::Assign(place, value)
                if matches!(&place.kind, Kind::Local(n) if *n == self.name) && self.moves(value) =>
            {
                let Some(change) = self.clone().given(value.clone()) else { return false };
                *s = Stmt::Expr(change);
                true
            }
            Stmt::Assign(place, value) | Stmt::Update(place, _, value, ..) => {
                self.reads(value, inside) && self.reads(place, lent)
            }
            Stmt::Let { value, else_, .. } => {
                self.reads(value, inside) && else_.as_mut().is_none_or(|x| self.reads(x, inside))
            }
            Stmt::Expr(x) => self.reads(x, inside),
            Stmt::While(test, body) => self.reads(test, inside) && self.reads(body, looped),
            Stmt::For { iter, body, .. } => {
                let is_read = match iter {
                    Iter::Range(a, b, _) => self.reads(a, inside) && self.reads(b, inside),
                    Iter::Items(x) | Iter::User(x, _) | Iter::Rust(x, _) => self.reads(x, inside),
                };
                is_read && self.reads(body, looped)
            }
        }
    }
}
