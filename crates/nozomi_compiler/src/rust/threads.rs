//! Which functions may run on another thread.
//!
//! A parameter that is a function is a `&dyn Fn`. If a `par for` calls it, it has to be a
//! `&(dyn Sync + Fn)`, and then it can't use a value that only one thread may have, such as an
//! `Rc`. `names.retain` calls its function right there, so that one can use any value.

use crate::core::{Expr, Kind, Program, Stmt, Ty};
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
    /// The parameters that are functions, by their names in the body.
    params: HashMap<String, Param>,
    /// Where the closures around this code go.
    around: Vec<Goal>,
    shared: HashSet<Param>,
    /// Which parameter goes on to which other one.
    given: Vec<(Param, Param)>,
}

/// The parameters whose function may run on another thread.
pub(super) fn shared(p: &Program) -> HashSet<Param> {
    let mut walk =
        Walk { program: p, params: HashMap::new(), around: Vec::new(), shared: HashSet::new(), given: Vec::new() };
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

        if f.is_async || fixed.contains(&f.name) {
            walk.shared.extend(walk.params.values().cloned());
        } else {
            walk.expr(&mut f.body.clone());
        }
    }

    loop {
        let goes_on = |(from, to): &&(Param, Param)| walk.shared.contains(to) && !walk.shared.contains(from);
        let more: Vec<Param> = walk.given.iter().filter(goes_on).map(|(from, _)| from.clone()).collect();

        if more.is_empty() {
            return walk.shared;
        }

        walk.shared.extend(more);
    }
}

fn is_function(t: &Ty) -> bool {
    matches!(t.strip(), Ty::Fn(..))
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
    ["steps.", "items.", "vector.", "option.", "result."].iter().any(|part| name.starts_with(part))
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
                    self.argument(x, Some(goal));
                }
            }
            Kind::Std(name, xs) if calls_here(name) => xs.iter_mut().for_each(|x| self.argument(x, None)),
            Kind::Closure { .. } | Kind::Scope(..) | Kind::Keeping(..) => self.parts(e, Some(Goal::Anywhere)),
            Kind::Block(stmts, last) => {
                for stmt in std::mem::take(stmts) {
                    let goal = matches!(stmt, Stmt::For { par: true, .. }).then_some(Goal::Anywhere);
                    let (ty, span) = (Ty::Unit, 0..0);
                    self.parts(&mut Expr { kind: Kind::Block(vec![stmt], None), ty, span }, goal);
                }

                last.iter_mut().for_each(|x| self.expr(x));
            }
            _ => self.parts(e, None),
        }
    }
    fn parts(&mut self, e: &mut Expr, goal: Option<Goal>) {
        let before = self.around.len();
        self.around.extend(goal);
        e.parts(&mut |x| self.expr(x));
        self.around.truncate(before);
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
        for goal in self.around.iter().cloned().chain(goal) {
            match goal {
                Goal::Anywhere => _ = self.shared.insert(param.clone()),
                Goal::To(other) => self.given.push((param.clone(), other)),
            }
        }
    }
}
