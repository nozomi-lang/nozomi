//! Which functions may run on another thread.
//!
//! A parameter that is a function is a `&dyn Fn`. If a `par for` calls it, it has to be a
//! `&(dyn Sync + Fn)`, and then it can't use a value that only one thread may have, such as an
//! `Rc`. `names.retain` calls its function right there, so that one can use any value. Tasks
//! and futures stay on their thread too.
//!
//! A finished program has a copy of the function for each function that it gets, as in Rust:
//! a call through a `dyn` for each pixel of an image takes longer than the work itself. An
//! `async` function has one for all.

use crate::core::{is_on_all_cores, Expr, Kind, Pat, Program, Stmt, Ty};
use nozomi_syntax::table::{HashMap, HashSet, New};

/// A parameter of a function: their name and number.
type Param = (String, usize);

/// Where a function goes.
#[derive(Clone)]
enum Goal {
    To(Param),
    /// Maybe to another thread.
    Anywhere,
}

struct Walk<'a> {
    program: &'a Program,
    /// The parameters that are functions, by their names in the body, and the names that a `let`
    /// gives to functions. Those are a parameter too, of a function that isn't there.
    params: HashMap<String, Param>,
    /// Those of them that are made here: `let g = fun () -> f ()`.
    own: HashSet<String>,
    /// Where the closures around this code go.
    around: Vec<Goal>,
    shared: HashSet<Param>,
    /// Which parameter goes on to which other one.
    given: Vec<(Param, Param)>,
    /// The function that this code is in.
    current: String,
    /// Which function gives a function of its own to which parameter.
    made: Vec<(String, Param)>,
    /// The parameters that a copy of the function can be made for.
    copied: HashSet<Param>,
    /// Which of them goes on as it is, and to which parameter or anywhere else.
    passed: Vec<(Param, Option<Param>)>,
}

/// What is known about the parameters that are functions.
#[derive(Default)]
pub(super) struct Functions {
    /// Those whose function may run on another thread.
    pub(super) shared: HashSet<Param>,
    /// Those that each function gets a copy for.
    pub(super) copied: HashSet<Param>,
}

pub(super) fn functions(p: &Program) -> Functions {
    let mut walk = Walk {
        program: p,
        params: HashMap::new(),
        own: HashSet::new(),
        around: Vec::new(),
        shared: HashSet::new(),
        given: Vec::new(),
        current: String::new(),
        made: Vec::new(),
        copied: HashSet::new(),
        passed: Vec::new(),
    };
    // Others wrote their types: the interface of a crate, or a trait.
    let mut fixed: HashSet<&String> = p.listed.iter().map(|f| &f.core).collect();

    for d in &p.dyns {
        fixed.extend(d.methods.iter().map(|m| &m.call));
        fixed.extend(d.impls.iter().flat_map(|(_, calls)| calls).map(|(name, _)| name));
    }

    for f in p.fns.iter() {
        let functions = f.params.iter().enumerate().filter(|(_, (_, t))| is_function(t));
        walk.params = functions.map(|(i, (n, _))| (n.clone(), (f.name.clone(), i))).collect();

        if walk.params.is_empty() {
            continue;
        }

        if fixed.contains(&f.name) || p.sent.contains(&f.name) {
            walk.shared.extend(walk.params.values().cloned());
        } else {
            walk.current = f.name.clone();

            if !f.is_async {
                walk.copied.extend(walk.params.values().cloned());
            }

            walk.expr(&mut f.body.clone());
        }
    }

    walk.without_endless_copies();
    walk.without_dyn();

    loop {
        let goes_on = |(from, to): &&(Param, Param)| walk.shared.contains(to) && !walk.shared.contains(from);
        let more: Vec<Param> = walk.given.iter().filter(goes_on).map(|(from, _)| from.clone()).collect();

        if more.is_empty() {
            return Functions { shared: walk.shared, copied: walk.copied };
        }

        walk.shared.extend(more);
    }
}

fn is_function(t: &Ty) -> bool {
    matches!(t.strip(), Ty::Fn(..))
}
fn is_closure(e: &Expr) -> bool {
    match &e.kind {
        Kind::Closure { .. } => true,
        Kind::Ref(x) | Kind::RefMut(x) | Kind::Copy(x) | Kind::Move(x) | Kind::Block(_, Some(x)) => is_closure(x),
        _ => false,
    }
}
fn source(e: &mut Expr) -> &mut Expr {
    match e.kind {
        Kind::Ref(_) | Kind::RefMut(_) | Kind::Copy(_) | Kind::Move(_) | Kind::Deref(_) => {}
        _ => return e,
    }

    match &mut e.kind {
        Kind::Ref(x) | Kind::RefMut(x) | Kind::Copy(x) | Kind::Move(x) | Kind::Deref(x) => source(x),
        _ => unreachable!(),
    }
}
/// Does this part of the runtime call a function that it gets right there?
fn calls_here(name: &str) -> bool {
    !is_on_all_cores(name)
        && ["steps.", "items.", "vector.", "option.", "result."].iter().any(|part| name.starts_with(part))
}

impl Walk<'_> {
    fn expr(&mut self, e: &mut Expr) {
        match &mut e.kind {
            Kind::Local(name) => {
                if let Some(param) = self.params.get(name).cloned() {
                    self.goes(param, Some(Goal::Anywhere));
                }
            }
            Kind::CallValue(f, xs) => {
                self.argument(f, None);
                xs.iter_mut().for_each(|x| self.expr(x));
            }
            Kind::Call(name, xs) => {
                let is_known = self.program.fns.get(name).is_some();

                for (i, x) in xs.iter_mut().enumerate() {
                    let goal = if is_known { Goal::To((name.clone(), i)) } else { Goal::Anywhere };

                    let is_param = |name: &String| self.params.contains_key(name) && !self.own.contains(name);

                    if is_known && !matches!(&source(x).kind, Kind::Local(name) if is_param(name)) {
                        self.made.push((self.current.clone(), (name.clone(), i)));
                    }

                    self.argument(x, Some(goal));
                }
            }
            Kind::Std(name, xs) if calls_here(name) => xs.iter_mut().for_each(|x| self.argument(x, None)),
            Kind::Closure { .. } => self.parts(e, Some(Goal::Anywhere)),
            Kind::Match(x, arms) if is_function(&x.ty) => {
                let outer = self.params.clone();

                for arm in arms {
                    self.named(&arm.pat, &mut x.clone());
                    self.expr(&mut arm.body);
                    self.params = outer.clone();
                }
            }
            Kind::Block(stmts, last) => {
                let outer = self.params.clone();
                self.stmts(std::mem::take(stmts));
                last.iter_mut().for_each(|x| self.expr(x));
                self.params = outer;
            }
            _ => self.parts(e, None),
        }
    }
    fn stmts(&mut self, stmts: Vec<Stmt>) {
        for mut stmt in stmts {
            match &mut stmt {
                Stmt::Let { pat, value, else_: None } => self.named(pat, value),
                _ => {
                    let goal = matches!(stmt, Stmt::For { par: true, .. }).then_some(Goal::Anywhere);
                    let (ty, span) = (Ty::Unit, 0..0);
                    self.parts(&mut Expr { kind: Kind::Block(vec![stmt], None), ty, span }, goal);
                }
            }
        }
    }
    /// A function with a name goes where that name does.
    fn named(&mut self, pat: &Pat, value: &mut Expr) {
        let name = match pat {
            Pat::Bind(name, ..) if is_function(&value.ty) => name,
            Pat::Wild if is_function(&value.ty) => "_",
            _ => return self.expr(value),
        };
        let to = (format!("{} {name}", self.current), 0);
        self.copied.insert(to.clone());

        match is_closure(value) {
            true => self.own.insert(name.into()),
            false => self.own.remove(name),
        };
        self.goes_to(value, &to);
        self.params.insert(name.into(), to);
    }
    fn goes_to(&mut self, value: &mut Expr, to: &Param) {
        match &mut value.kind {
            Kind::Block(stmts, Some(last)) => {
                let outer = self.params.clone();
                self.stmts(std::mem::take(stmts));
                self.goes_to(last, to);
                self.params = outer;
            }
            _ => self.argument(value, Some(Goal::To(to.clone()))),
        }
    }
    fn parts(&mut self, e: &mut Expr, goal: Option<Goal>) {
        let before = self.around.len();
        self.around.extend(goal);
        e.parts(&mut |x| self.expr(x));
        self.around.truncate(before);
    }

    /// `let walk node f = walk node.next (fun x -> f (x + 1))` would need a copy for each
    /// round.
    fn without_endless_copies(&mut self) {
        let mut calls: HashMap<&str, Vec<&str>> = HashMap::new();
        let given =
            self.given.iter().map(|(from, to)| (&from.0, to)).chain(self.made.iter().map(|(from, to)| (from, to)));

        for (from, to) in given.filter(|(_, to)| self.copied.contains(to)) {
            calls.entry(from).or_default().push(&to.0);
        }

        let reaches = |from: &str, wanted: &str| {
            let (mut seen, mut left) = (HashSet::new(), vec![from]);

            while let Some(name) = left.pop() {
                if name == wanted {
                    return true;
                }
                if seen.insert(name) {
                    left.extend(calls.get(name).into_iter().flatten());
                }
            }

            false
        };
        let endless = self.made.iter().filter(|(from, to)| self.copied.contains(to) && reaches(&to.0, from));
        let endless: Vec<Param> = endless.map(|(_, to)| to.clone()).collect();
        endless.iter().for_each(|param| _ = self.copied.remove(param));
    }

    /// Who wants a `&dyn` can't have a function whose type is only known in each copy.
    fn without_dyn(&mut self) {
        loop {
            let is_dyn = |to: &Option<Param>| to.as_ref().is_none_or(|to| !self.copied.contains(to));
            let goes = self.passed.iter().filter(|(from, to)| self.copied.contains(from) && is_dyn(to));
            let more: Vec<Param> = goes.map(|(from, _)| from.clone()).collect();

            if more.is_empty() {
                return;
            }

            more.iter().for_each(|param| _ = self.copied.remove(param));
        }
    }

    /// `goal` is `None` if the function is called right there.
    fn argument(&mut self, x: &mut Expr, goal: Option<Goal>) {
        let from = source(x);

        match &from.kind {
            Kind::Local(name) if self.params.contains_key(name) => self.goes(self.params[name].clone(), goal),
            Kind::Closure { .. } => self.parts(from, goal),
            _ => self.expr(x),
        }
    }
    /// A function is needed here, and wherever the closures around this code go.
    fn goes(&mut self, param: Param, goal: Option<Goal>) {
        match &goal {
            Some(Goal::To(other)) => self.passed.push((param.clone(), Some(other.clone()))),
            Some(Goal::Anywhere) => self.passed.push((param.clone(), None)),
            None => {}
        }

        for goal in self.around.iter().cloned().chain(goal) {
            match goal {
                Goal::Anywhere => _ = self.shared.insert(param.clone()),
                Goal::To(other) => self.given.push((param.clone(), other)),
            }
        }
    }
}
