//! Puts a small function that gives or takes a lazy chain where it is called:
//!
//! ```text
//! let totals (orders: &Vector<Order>) = orders.lazy.map .total
//! print (totals &orders).sum       // is as fast as `orders.map .total |> .sum`
//! ```
//!
//! Rust does that too, but only after `nozomi` has chosen how to add up or to collect the items,
//! and for that it has to see all steps. None of these functions calls itself.

use super::kept::{can_wait, count, is_name, is_place};
use super::*;

/// The functions with more parts than this stay calls.
const MOST_PARTS: usize = 150;

pub(super) fn join(p: &mut Program) {
    let is_chain = |t: &Ty| matches!(t, Ty::Lazy(_));
    let with_chain = p.fns.iter().filter(|f| is_chain(&f.ret) || f.params.iter().any(|p| is_chain(&p.1)));
    let all: HashMap<String, Function> = with_chain.map(|f| (f.name.clone(), f.clone())).collect();

    if all.is_empty() {
        return;
    }

    let mut joiner = Joiner { all, ready: HashMap::new(), refusing: p.refusing.clone(), last: 0 };

    for f in p.fns.iter_mut() {
        joiner.in_function(f);
    }
}

struct Joiner {
    all: HashMap<String, Function>,
    /// Those that can go where they are called, with the ones they call in place.
    ready: HashMap<String, Option<Function>>,
    refusing: HashSet<String>,
    /// The number in the last new name.
    last: usize,
}

impl Joiner {
    fn in_function(&mut self, f: &mut Function) {
        let mut body = std::mem::replace(&mut f.body, Expr { kind: Kind::Unit, ty: Ty::Unit, span: 0..0 });
        self.expr(&mut body, f);
        f.body = body;
    }

    fn ready(&mut self, name: &str) -> Option<Function> {
        if !self.ready.contains_key(name) {
            let mut f = self.all.get(name)?.clone();
            self.in_function(&mut f);
            let can_go = !f.is_async
                && f.split == 0
                && f.generics.is_empty()
                && f.last_calls.is_empty()
                && !self.refusing.contains(name)
                && f.functions.values().all(|f| f.calls.is_empty())
                && size(&mut f.body) <= MOST_PARTS;
            self.ready.insert(name.to_string(), can_go.then_some(f));
        }

        self.ready[name].clone()
    }

    fn expr(&mut self, e: &mut Expr, around: &mut Function) {
        e.parts(&mut |x| self.expr(x, around));

        if let Kind::Call(name, xs) = &e.kind {
            let mut xs = xs.clone();
            xs.iter_mut().for_each(shorten);
            let joined = self.ready(name).and_then(|f| self.joined(f, &xs, around));

            if let Some(kind) = joined {
                e.kind = kind;
            }
        }

        if let Kind::Std("steps.of_lazy", xs) = &mut e.kind {
            if let Kind::Std("lazy.kept", steps) = &mut xs[0].kind {
                *e = steps.remove(0);
            }
        }
    }

    /// The body of `f`, with these arguments.
    fn joined(&mut self, mut f: Function, xs: &[Expr], around: &mut Function) -> Option<Kind> {
        let is_open = |x: &Expr| matches!(&x.kind, Kind::Ref(of) | Kind::RefMut(of) if !is_place(of));

        // What such a borrow leads to ends with the call.
        if xs.iter().any(is_open) {
            return None;
        }

        self.rename(&mut f);

        let kind = match is_only_steps(&f.body).then(|| with_arguments(&f, xs)).flatten() {
            Some(steps) => steps.kind,
            None if f.params.iter().any(|p| is_function(&p.1)) => return None,
            None if xs.iter().any(|x| borrows_new(&mut x.clone())) => return None,
            None => {
                let given = f.params.iter().zip(xs).map(|((name, ty), x)| Stmt::Let {
                    pat: Pat::Bind(name.clone(), ty.clone(), false),
                    value: x.clone(),
                    else_: None,
                });
                let has_return = has_return(&mut f.body);
                let (ty, span) = (f.ret.clone(), f.body.span.clone());
                let block = Kind::Block(given.collect(), Some(Box::new(f.body)));

                if has_return {
                    Kind::Inline(Box::new(Expr { kind: block, ty, span }))
                } else {
                    block
                }
            }
        };

        around.closures.kept.extend(f.closures.kept);
        around.closures.returned.extend(f.closures.returned);
        around.closures.lending.extend(f.closures.lending);
        around.functions.extend(f.functions);
        Some(kind)
    }

    /// Gives each variable a name that is nowhere else: `total_4` becomes `total_100017`.
    fn rename(&mut self, f: &mut Function) {
        let mut new: HashMap<String, String> = HashMap::new();
        let mut add = |name: &mut String| {
            self.last += 1;
            let number = 100_000 + self.last;
            let (word, end) = name.strip_suffix('_').map_or((name.as_str(), ""), |word| (word, "_"));
            let word = word.rsplit_once('_').filter(|(_, n)| n.parse::<usize>().is_ok()).map_or(word, |(word, _)| word);
            new.insert(name.clone(), format!("{word}_{number}{end}"));
        };

        f.params.iter_mut().for_each(|p| add(&mut p.0));
        binders(&mut f.body, &mut add);

        let change = |name: &mut String| {
            if let Some(new) = new.get(name) {
                name.clone_from(new);
            }
        };
        let changed = |name: &String| new.get(name).unwrap_or(name).clone();

        f.params.iter_mut().for_each(|p| change(&mut p.0));
        binders(&mut f.body, &mut |name| change(name));
        uses(&mut f.body, &change);
        f.closures.kept = f.closures.kept.iter().map(changed).collect();
        f.closures.returned = f.closures.returned.iter().map(|(name, is)| (changed(name), *is)).collect();
        f.functions = f.functions.drain().map(|(name, value)| (changed(&name), value)).collect();
    }
}

/// Is there a borrow of a value in it that has no name, as in `counts &(words 2)`? That value
/// would end with the `let` for the argument.
fn borrows_new(e: &mut Expr) -> bool {
    match &mut e.kind {
        Kind::Ref(of) | Kind::RefMut(of) if !is_place(of) => true,
        // What is made in these also ends in them.
        Kind::Closure { .. } => false,
        Kind::Block(_, last) => last.as_mut().is_some_and(|last| borrows_new(last)),
        _ => {
            let mut found = false;
            e.parts(&mut |x| found = found || borrows_new(x));
            found
        }
    }
}

/// Makes `&orders` of `&*&orders`.
fn shorten(e: &mut Expr) {
    e.parts(&mut shorten);

    if let Kind::Deref(x) = &mut e.kind {
        if let Kind::Ref(place) = &mut x.kind {
            *e = (**place).clone();
        }
    }
}

fn is_function(t: &Ty) -> bool {
    matches!(t.strip(), Ty::Fn(..) | Ty::Stored(_))
}

fn is_only_steps(body: &Expr) -> bool {
    matches!(body.kind, Kind::Std("lazy.kept", _))
}

/// The steps that `f` gives, with the arguments in place of its parameters. Not if that could
/// change what they do.
fn with_arguments(f: &Function, xs: &[Expr]) -> Option<Expr> {
    let mut steps = f.body.clone();
    let mut names = Names::default();
    names.read(&mut steps, false);

    // Then the time when an argument is made doesn't matter.
    if xs.len() > 1 && !xs.iter().all(only_borrows) {
        return None;
    }

    for ((name, ty), x) in f.params.iter().zip(xs) {
        let uses = count(&mut steps, name, true);

        if names.assigned.contains(name) || names.shared.contains(name) {
            return None;
        }

        let done = match ty {
            Ty::Lazy(_) if uses != 1 || count(&mut steps, name, false) != 1 => return None,
            Ty::Lazy(_) => put_chain(&mut steps, name, x),
            _ if is_function(ty) && uses == 1 => put_function(&mut steps, name, x),
            _ if !is_simple(x) => return None,
            _ => put_value(&mut steps, name, x),
        };

        if done != uses {
            return None;
        }
    }

    Some(steps)
}

/// Is it a number, or the value or the borrow of a variable?
fn is_simple(x: &Expr) -> bool {
    match &x.kind {
        Kind::Int(_) | Kind::Float(_) | Kind::Bool(_) | Kind::Char(_) => true,
        Kind::Copy(place) | Kind::Ref(place) => is_place(place),
        _ => false,
    }
}

fn only_borrows(x: &Expr) -> bool {
    let is_chain = |x: &Expr| match &x.kind {
        Kind::Std("lazy.kept", steps) => can_wait(&steps[0], &Names::default()),
        Kind::Move(x) => is_place(x),
        _ => false,
    };

    is_simple(x) || is_chain(x) || matches!(x.kind, Kind::Closure { moves: false, .. })
}

/// Says how often it found the place for it.
fn put_chain(e: &mut Expr, name: &str, chain: &Expr) -> usize {
    match &mut e.kind {
        Kind::Std("steps.of_lazy", xs) if is_name(&xs[0], name) => {
            match &chain.kind {
                Kind::Std("lazy.kept", steps) => *e = steps[0].clone(),
                _ => xs[0] = chain.clone(),
            }

            1
        }
        _ => {
            let mut done = 0;
            e.parts(&mut |x| done += put_chain(x, name, chain));
            done
        }
    }
}
fn put_function(e: &mut Expr, name: &str, function: &Expr) -> usize {
    let mut done = 0;

    if let (Kind::Std(step, xs), Kind::Closure { moves: false, .. }) = (&mut e.kind, &function.kind) {
        for x in xs.iter_mut().skip(1).filter(|x| step.starts_with("steps.") && is_name(x, name)) {
            *x = function.clone();
            done += 1;
        }

        xs.iter_mut().for_each(|x| done += put_function(x, name, function));
    }

    done
}
fn put_value(e: &mut Expr, name: &str, value: &Expr) -> usize {
    let is_it = |x: &Expr| matches!(&x.kind, Kind::Local(n) if n == name);

    let new = match (&e.kind, &value.kind) {
        // It would take what is borrowed.
        (Kind::Closure { moves: true, .. }, Kind::Ref(_)) => return 0,
        (Kind::Copy(x), _) if is_it(x) => value.clone(),
        (Kind::Deref(x), Kind::Ref(place)) if is_it(x) => (**place).clone(),
        (Kind::Local(n), Kind::Copy(place)) if n == name => (**place).clone(),
        _ => {
            let mut done = 0;
            e.parts(&mut |x| done += put_value(x, name, value));
            return done;
        }
    };

    *e = Expr { span: e.span.clone(), ..new };
    1
}

fn size(e: &mut Expr) -> usize {
    let mut all = 1;
    e.parts(&mut |x| all += size(x));
    all
}

/// Is there a `return` that leaves the function?
fn has_return(e: &mut Expr) -> bool {
    match e.kind {
        Kind::Return(_) => true,
        Kind::Closure { .. } | Kind::Scope(..) | Kind::Inline(_) => false,
        _ => {
            let mut found = false;
            e.parts(&mut |x| found = found || has_return(x));
            found
        }
    }
}

/// Goes through the names that `e` gives to something.
pub(super) fn binders(e: &mut Expr, f: &mut dyn FnMut(&mut String)) {
    match &mut e.kind {
        Kind::Closure { params, .. } => params.iter_mut().for_each(|p| f(&mut p.0)),
        Kind::Scope(name, _) | Kind::InRust { name, .. } => f(name),
        Kind::Keeping(values, _) => values.iter_mut().for_each(|v| f(&mut v.0)),
        Kind::Match(_, arms) => {
            for arm in arms {
                in_pattern(&mut arm.pat, f);
                arm.guard.iter_mut().for_each(|(pat, _)| in_pattern(pat, f));
            }
        }
        Kind::Block(stmts, _) => {
            for s in stmts {
                if let Stmt::Let { pat, .. } | Stmt::For { pat, .. } = s {
                    in_pattern(pat, f);
                }
            }
        }
        _ => {}
    }

    e.parts(&mut |x| binders(x, f));
}
fn in_pattern(pat: &mut Pat, f: &mut dyn FnMut(&mut String)) {
    match pat {
        Pat::Bind(name, ..) => f(name),
        Pat::Tuple(_, pats) | Pat::Variant(_, _, pats) | Pat::Or(pats) => {
            pats.iter_mut().for_each(|p| in_pattern(p, f));
        }
        Pat::Struct(_, fields) => fields.iter_mut().for_each(|(_, p)| in_pattern(p, f)),
        Pat::Slice { before, rest, after, .. } => {
            before.iter_mut().chain(rest.as_deref_mut()).chain(after).for_each(|p| in_pattern(p, f));
        }
        Pat::Deref(_, p) | Pat::Rust(_, p) => in_pattern(p, f),
        Pat::As(a, b) => {
            in_pattern(a, f);
            in_pattern(b, f);
        }
        Pat::Wild | Pat::Bool(_) | Pat::Int(_) | Pat::Char(_) | Pat::Range(..) | Pat::Str(_) => {}
    }
}
fn uses(e: &mut Expr, change: &dyn Fn(&mut String)) {
    if let Kind::Local(name) = &mut e.kind {
        change(name);
    }

    e.parts(&mut |x| uses(x, change));
}
