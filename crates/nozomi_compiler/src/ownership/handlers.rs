//! The `async` functions that Rust calls and awaits itself: the ones that a crate gets, such as the
//! handlers of `axum`, and the ones that a crate for Rust gives. Rust does that on its own threads,
//! where Nozomi's tasks aren't. So these functions can only wait for a Rust crate and for what
//! `runtime/sent.rs` has, and what they hold while they wait goes along to another thread.

use super::threads::{stays, Need};
use crate::ast::Span;
use crate::check::CheckError;
use crate::core::{Expr, Function, Kind, Program, Ty};
use crate::lower::source_name;
use crate::rust_crates::{Path, RustFn, RustTy};
use nozomi_syntax::table::{HashMap, HashSet, New};

/// A function that Rust gets.
struct Given {
    work: Expr,
    /// Which one of Rust gets it, or none if an interface lists it.
    by: Option<String>,
}

/// Finds `Program::sent`.
pub fn find(p: &mut Program) {
    let mut found = HashSet::new();

    for given in &mut given(p) {
        calls(p, &mut given.work, &mut found);
    }

    p.sent = found.iter().flat_map(|name| reached(p, name)).collect();
}

/// A function that gives back the future of another one waits for it, where Rust awaits it.
pub fn wait_in_listed(p: &mut Program) {
    for i in 0..p.listed.len() {
        let name = p.listed[i].core.clone();
        let Some(f) = p.fns.get(&name).filter(|_| p.listed[i].is_async).and_then(waiting) else { continue };
        let is_called = p.fns.iter().any(|f| names(&mut f.body.clone(), &name));

        if !is_called {
            p.fns.remove(&name);
        }

        p.listed[i].core = add_waiting(p, &name, f);
    }

    if !given(p).is_empty() {
        wait_in_awaited(p);
    }
}

/// The same for `await twice n`, if `twice` only hands on a future.
fn wait_in_awaited(p: &mut Program) {
    let mut waiting_ones = HashMap::new();
    let mut left: Vec<String> = p.fns.iter().map(|f| f.name.clone()).collect();

    while let Some(name) = left.pop() {
        let mut awaited = HashSet::new();
        let mut body = p.fns.get(&name).expect("a function").body.clone();
        each_awaited(&mut body, &mut |of| _ = awaited.insert(of.clone()));

        for of in awaited {
            if waiting_ones.contains_key(&of) {
                continue;
            }

            if let Some(f) = p.fns.get(&of).and_then(waiting) {
                let new = add_waiting(p, &of, f);
                left.push(new.clone());
                waiting_ones.insert(of, new);
            }
        }
    }

    if !waiting_ones.is_empty() {
        for f in p.fns.iter_mut() {
            each_awaited(&mut f.body, &mut |of| {
                if let Some(new) = waiting_ones.get(of) {
                    of.clone_from(new);
                }
            });
        }
    }
}

fn each_awaited(e: &mut Expr, f: &mut dyn FnMut(&mut String)) {
    if let Kind::Await(work) = &mut e.kind {
        if let Kind::Call(name, _) = &mut work.kind {
            f(name);
        }
    }

    e.parts(&mut |x| each_awaited(x, f));
}

/// The same function as an `async` one, if it isn't one and gives back a future.
fn waiting(f: &Function) -> Option<Function> {
    let Ty::Future(ret) = f.ret.clone() else { return None };

    if f.is_async {
        return None;
    }

    let mut f = Function { is_async: true, ret: *ret, ..f.clone() };
    wait_in_returns(&mut f.body, &f.ret);
    wait_at_end(&mut f.body, &f.ret);
    Some(f)
}

/// The program can keep the future too, and then it has both functions.
fn add_waiting(p: &mut Program, name: &str, mut f: Function) -> String {
    if p.fns.get(name).is_some() {
        let of = source_name(name).unwrap_or(name);
        let free = (1..).map(|n| format!("{of}_{n:02}")).find(|name| p.fns.get(name).is_none());
        f.name = free.expect("a name");
    }

    let name = f.name.clone();
    p.fns.push(name.clone(), f);
    name
}

fn wait_at_end(e: &mut Expr, ret: &Ty) {
    match &mut e.kind {
        Kind::Block(_, Some(last)) => wait_at_end(last, ret),
        Kind::If(_, yes, Some(no)) => [yes, no].into_iter().for_each(|x| wait_at_end(x, ret)),
        Kind::Match(_, arms) => arms.iter_mut().for_each(|a| wait_at_end(&mut a.body, ret)),
        _ if matches!(e.ty, Ty::Future(_)) => {
            let work = Expr { kind: Kind::Unit, ty: Ty::Unit, span: e.span.clone() };
            e.kind = Kind::Await(Box::new(std::mem::replace(e, work)));
        }
        _ => return,
    }

    e.ty = ret.clone();
}

fn wait_in_returns(e: &mut Expr, ret: &Ty) {
    match &mut e.kind {
        Kind::Closure { .. } | Kind::Inline(_) | Kind::Scope(..) => {}
        Kind::Return(x) => wait_at_end(x, ret),
        _ => e.parts(&mut |x| wait_in_returns(x, ret)),
    }
}

fn names(e: &mut Expr, name: &str) -> bool {
    let mut found = matches!(&e.kind, Kind::Call(of, _) if of == name);
    e.parts(&mut |x| found |= names(x, name));
    found
}

/// This function, and the `async` ones that it calls.
fn reached(p: &Program, name: &str) -> HashSet<String> {
    let mut found = HashSet::new();
    let mut left = vec![name.to_string()];

    while let Some(name) = left.pop() {
        if found.insert(name.clone()) {
            let mut inside = HashSet::new();
            calls(p, &mut p.fns.get(&name).expect("an `async` function").body.clone(), &mut inside);
            left.extend(inside);
        }
    }

    found
}

/// Each function that Rust awaits becomes one of its own, since the others can wait on Nozomi's
/// tasks too.
pub fn split(p: &mut Program) {
    let sent = std::mem::take(&mut p.sent);
    let mut names: Vec<&String> = sent.iter().collect();
    names.sort();

    for name in names {
        let mut f = p.fns.get(name).expect("an `async` function").clone();
        f.name = sent_name(name);
        rename(&mut f.body, &sent);
        p.sent_can_stop |= can_stop(&mut f.body);
        p.sent.insert(f.name.clone());
        p.fns.push(f.name.clone(), f);
    }

    if !sent.is_empty() {
        for f in p.fns.iter_mut() {
            each_given(&mut f.body, &mut |x, _| {
                p.sent_can_stop |= can_stop(x);
                rename(x, &sent);
            });
        }
    }

    if p.listed.iter().any(|f| f.is_async) {
        p.listed.iter_mut().filter(|f| f.is_async).for_each(|f| f.core = sent_name(&f.core));
        leave_out(p, &sent);
    }
}

/// In a crate for Rust, often nothing but Rust awaits these functions.
fn leave_out(p: &mut Program, sent: &HashSet<String>) {
    loop {
        let mut used = HashSet::new();

        for f in p.fns.iter() {
            let mut inside = HashSet::new();
            calls(p, &mut f.body.clone(), &mut inside);
            used.extend(inside.into_iter().filter(|name| *name != f.name));
        }

        let is_unused = |name: &&String| p.fns.get(*name).is_some() && !used.contains(*name);
        let Some(name) = sent.iter().filter(is_unused).min() else { return };
        p.fns.remove(name);
    }
}

fn can_stop(e: &mut Expr) -> bool {
    let mut found = matches!(e.kind, Kind::Std("within" | "within_or" | "within_time" | "race" | "try_join", _));
    e.parts(&mut |x| found |= can_stop(x));
    found
}

fn sent_name(name: &str) -> String {
    format!("{name}_sent")
}

fn rename(e: &mut Expr, sent: &HashSet<String>) {
    if let Kind::Call(name, _) = &mut e.kind {
        if sent.contains(name) {
            *name = sent_name(name);
        }
    }

    e.parts(&mut |x| rename(x, sent));
}

fn given(p: &Program) -> Vec<Given> {
    let listed = p.listed.iter().filter(|f| f.is_async).map(|f| {
        let work = Expr { kind: Kind::Call(f.core.clone(), vec![]), ty: Ty::Unit, span: f.span.clone() };
        Given { work, by: None }
    });
    let mut all: Vec<Given> = listed.collect();
    let awaits = |f: &RustFn| {
        f.takes_a_task() || f.generics.iter().any(|g| g.is_awaited || g.is_free) || f.params.iter().any(is_awaited)
    };

    if !p.fns.iter().any(|f| f.is_async) || !p.crates.fns.values().flatten().any(awaits) {
        return all;
    }

    for f in p.fns.iter() {
        each_given(&mut f.body.clone(), &mut |x, by| all.push(Given { work: x.clone(), by: Some(by.into()) }));
    }

    all
}

fn each_given(e: &mut Expr, f: &mut dyn FnMut(&mut Expr, &str)) {
    if let Kind::Rust(of, xs) = &mut e.kind {
        for (x, _) in xs.iter_mut().zip(&of.params).filter(|(_, t)| is_awaited(t)) {
            f(without_its_start(x), name_of(&of.path));
        }
    }

    e.parts(&mut |x| each_given(x, f));
}

/// What is worked out before the function isn't a part of it.
fn without_its_start(x: &mut Expr) -> &mut Expr {
    let is_made = matches!(&x.kind, Kind::Block(_, Some(last)) if matches!(last.kind, Kind::Closure { .. }));

    if !is_made {
        return x;
    }

    let Kind::Block(_, Some(last)) = &mut x.kind else { unreachable!("just seen") };
    last
}

fn is_awaited(t: &RustTy) -> bool {
    matches!(t, RustTy::Fn(_, _, called) if called.is_awaited)
}

fn name_of(path: &Path) -> &str {
    match path {
        Path::Free(path) => path.rsplit("::").next().unwrap_or(path),
        Path::Method(_, _, name) => name,
        _ => "this",
    }
}

fn calls(p: &Program, e: &mut Expr, all: &mut HashSet<String>) {
    if let Kind::Call(name, _) = &e.kind {
        if p.fns.get(name).is_some_and(|f| f.is_async) {
            all.insert(name.clone());
        }
    }

    e.parts(&mut |x| calls(p, x, all));
}

/// What these functions wait for that isn't of a Rust crate.
pub fn check(p: &Program, library: &[Span]) -> Vec<CheckError> {
    let mut look =
        Look { p, library, current: String::new(), inside: HashMap::new(), found: Vec::new(), staying: Vec::new() };
    let mut errors = listed_staying(p);
    let mut seen = HashSet::new();

    for mut given in given(p) {
        let handler = match called(&given.work) {
            Some(name) => shown(name),
            None => "this function".into(),
        };
        let mut left = vec![given.work.clone()];
        look.current.clear();

        if let Kind::Closure { body, .. } = &mut given.work.kind {
            look.at(body);
        }

        while let Some(mut e) = left.pop() {
            let mut names = HashSet::new();
            calls(p, &mut e, &mut names);

            for name in names {
                if !look.is_library(&name) && seen.insert(name.clone()) {
                    let body = &p.fns.get(&name).expect("an `async` function").body;
                    look.current = name;
                    look.at(&mut body.clone());
                    left.push(body.clone());
                }
            }
        }

        for (what, at) in look.found.drain(..) {
            let message = format!("{what} can't be awaited in a function that a Rust crate runs");
            let mut e = CheckError::new("wait-in-handler", &at, message);
            let why = match &given.by {
                Some(by) => format!("`{by}` runs {handler} on the threads of its crate"),
                None => format!("this gives {handler} to Rust, which can run it on any thread"),
            };
            e.notes.push((given.work.span.clone(), why));
            e.help = Some(help(&what, p.crates.has_tokio()));
            errors.push(e);
        }

        errors.append(&mut look.staying);
    }

    errors
}

/// Its future has them from the start.
fn listed_staying(p: &Program) -> Vec<CheckError> {
    let refused = p.listed.iter().filter(|f| f.is_async).filter_map(|f| {
        let ty = f.params.iter().find_map(|(_, t)| stays(p, t, Need::Send))?;
        let name = shown(&f.core);
        let message = format!(
            "{name} can't be in a crate for Rust: it is `async`, and a `{ty}` stays on the thread that made it"
        );
        let help = "take a value that can go to another thread, such as an `Arc` and not an `Rc`";
        Some(CheckError { help: Some(help.into()), ..CheckError::new("not-for-rust", &f.span, message) })
    });
    refused.collect()
}

fn help(what: &str, has_tokio: bool) -> String {
    match what {
        "`Time.sleep`" | "`within`" if !has_tokio => {
            "it needs the clock of Tokio there, and no crate of this program has it. Add `tokio = \"1\"` to `[rust]`"
                .into()
        }
        A_VALUE => "write `await` right before the call that makes it".into(),
        "`join_all`" | "`Task.scope`" => {
            "wait for a few at once with `join` or `try_join`, or for one after the other in a loop".into()
        }
        _ if what.ends_with(',') => "write it with a loop".into(),
        _ => "use a function of a Rust crate for it, such as one of `tokio`".into(),
    }
}

const A_VALUE: &str = "a future that is kept in a value";

struct Look<'a> {
    p: &'a Program,
    library: &'a [Span],
    /// The function that is looked at.
    current: String,
    /// Does this function of the library wait for one of Nozomi's own operations?
    inside: HashMap<String, bool>,
    found: Vec<(String, Span)>,
    /// What a future gets that can't go to another thread with it.
    staying: Vec<CheckError>,
}

impl Look<'_> {
    fn at(&mut self, e: &mut Expr) {
        match &mut e.kind {
            Kind::Await(work) => self.future(work),
            // What is wrong is said where it is made.
            Kind::Local(_) => {}
            Kind::Move(x) | Kind::Copy(x) => self.at(x),
            // A function that Rust awaits is looked at on its own.
            Kind::Rust(of, xs) => {
                let own = xs.iter_mut().zip(&of.params).filter(|(_, t)| !is_awaited(t));

                for (x, _) in own {
                    if matches!(x.ty, Ty::Future(_)) {
                        self.stays(x);
                    }

                    self.for_rust(x);
                }
            }
            _ if matches!(e.ty, Ty::Future(_)) => self.found.push((A_VALUE.into(), e.span.clone())),
            _ => e.parts(&mut |x| self.at(x)),
        }
    }

    /// A future that is awaited right here.
    fn future(&mut self, e: &mut Expr) {
        // What the crate gives to its handler is the crate's own matter.
        let is_handler = self.current.is_empty();

        if let Kind::Call(_, xs) | Kind::Rust(_, xs) = &e.kind {
            xs.iter().filter(|x| !is_handler || !is_variable(x)).for_each(|x| self.stays(x));
        }

        let what = match &mut e.kind {
            Kind::Call(name, _) if self.p.fns.get(name).is_some_and(|f| f.is_async) => {
                let is_inside_itself = !self.is_library(name) && reached(self.p, name).contains(&self.current);

                match is_inside_itself {
                    true => Some(format!("{}, which calls itself,", shown(name))),
                    false => self.waits_inside(name).then(|| shown(name)),
                }
            }
            Kind::Rust(f, _) if f.is_async => None,
            Kind::Local(_) | Kind::Move(_) | Kind::Copy(_) => None,
            Kind::Keeping(values, work) => {
                values.iter_mut().for_each(|v| self.at(&mut v.1));
                return self.future(work);
            }
            Kind::Std("join" | "try_join" | "race", xs) => {
                xs.iter().for_each(|x| self.stays(x));
                return xs.iter_mut().for_each(|x| self.future(x));
            }
            Kind::Std("within" | "within_or" | "within_time", xs) if self.p.crates.has_tokio() => {
                self.at(&mut xs[0]);
                return self.future(&mut xs[1]);
            }
            Kind::Std("time.sleep", _) if self.p.crates.has_tokio() => None,
            Kind::Std("net.asked_to_stop", _) => None,
            Kind::Std("within_or" | "within_time", _) => Some(shown("within")),
            Kind::Std(name, _) if crate::rust::gives_kept(name) => Some(A_VALUE.into()),
            Kind::Std(name, _) => Some(shown(name)),
            Kind::Scope(..) => Some("`Task.scope`".into()),
            _ => Some(A_VALUE.into()),
        };

        match (what, &mut e.kind) {
            (Some(what), _) => self.found.push((what, e.span.clone())),
            (None, Kind::Rust(_, xs)) => xs.iter_mut().for_each(|x| self.for_rust(x)),
            _ => e.parts(&mut |x| self.at(x)),
        }
    }

    /// The `slow` in `timeout (secs 1) slow`, which a crate awaits.
    fn for_rust(&mut self, x: &mut Expr) {
        match x.ty {
            Ty::Future(_) => self.future(x),
            _ => self.at(x),
        }
    }

    fn stays(&mut self, x: &Expr) {
        // What a future gives waits for the other one.
        let (of, what) = match &x.ty {
            Ty::Future(t) => (&**t, "wait for another one here"),
            t => (t, "be given to an `async` function here"),
        };
        // The future in `timeout (secs 1) slow` is looked at on its own.
        let made = match (&x.kind, of) {
            (Kind::Rust(..), Ty::Named(name, args)) => Ty::Named(name.clone(), args.iter().map(given_back).collect()),
            _ => of.clone(),
        };

        if let Some(ty) = stays(self.p, &made, Need::Send) {
            let message = format!("this can't {what}: a `{ty}` stays on the thread that made it");
            let help = "a Rust crate runs this function, and goes on on another thread after an `await`";
            let e = CheckError::new("data-race", &x.span, message);
            self.staying.push(CheckError { help: Some(help.into()), ..e });
        }
    }

    fn waits_inside(&mut self, name: &str) -> bool {
        if !self.is_library(name) {
            return false;
        }

        if let Some(known) = self.inside.get(name) {
            return *known;
        }

        self.inside.insert(name.into(), false);
        let (found, staying) = (std::mem::take(&mut self.found), std::mem::take(&mut self.staying));
        self.at(&mut self.p.fns.get(name).expect("an `async` function").body.clone());
        self.staying = staying;
        let is_waiting = !std::mem::replace(&mut self.found, found).is_empty();
        self.inside.insert(name.into(), is_waiting);
        is_waiting
    }

    fn is_library(&self, name: &str) -> bool {
        self.p.fns.get(name).is_some_and(|f| !super::is_own(f, self.library))
    }
}

fn given_back(t: &Ty) -> Ty {
    match t {
        Ty::Future(t) => (**t).clone(),
        t => t.clone(),
    }
}

fn is_variable(e: &Expr) -> bool {
    match &e.kind {
        Kind::Move(x) | Kind::Copy(x) | Kind::Ref(x) | Kind::RefMut(x) => is_variable(x),
        kind => matches!(kind, Kind::Local(_)),
    }
}

fn called(e: &Expr) -> Option<&str> {
    match &e.kind {
        Kind::Closure { body, .. } | Kind::Keeping(_, body) | Kind::Await(body) => called(body),
        Kind::Block(all, Some(last)) if all.is_empty() => called(last),
        Kind::Call(name, _) => Some(name),
        _ => None,
    }
}

/// `Time_sleep` is the `Time.sleep` of the library.
fn shown(name: &str) -> String {
    let name = source_name(name).unwrap_or(name);
    let is_library = name.starts_with(char::is_uppercase);
    format!("`{}`", if is_library { name.replacen('_', ".", 1) } else { name.into() })
}
