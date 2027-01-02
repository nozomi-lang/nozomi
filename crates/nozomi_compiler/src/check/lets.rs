//! A `let` without the `try`, the `await` or the arguments that its value needs. Only its uses show
//! that, so the first one gets the error, which leads to the `let`. The others say nothing new.

use super::members::{builtin_key, builtin_method};
use super::*;
use crate::fix::{Applies, Fix, ELSE};

/// A name that gets a value, and the function around it.
pub(super) struct Let<'a> {
    name: String,
    pub(super) value: &'a Expr,
    ty: Ty,
    around: Option<RetCtx>,
    /// Where the `x` starts in `let x = … else …`, whose `else` never runs.
    with_else: Option<usize>,
    /// Is it a future of a crate?
    pub(super) waits: bool,
    asked: Option<Asked>,
}

/// `if user.is_none then return …` after the `let`. In other languages `user` is its value then.
#[derive(Clone)]
struct Asked {
    end: usize,
    /// What makes one `let … else` of both.
    fix: Option<Fix>,
}

/// The `user` of `user.is_none` and `user == None`.
fn asks_for_nothing(cond: &Expr) -> Option<&str> {
    let of = match &cond.kind {
        ExprKind::Field(of, method) if matches!(method.as_str(), "is_none" | "is_err") => of,
        ExprKind::Binary(BinOp::Eq, of, none) if matches!(&none.kind, ExprKind::Name(n) if n == "None") => of,
        ExprKind::Unary(UnOp::Not, of) => match &of.kind {
            ExprKind::Field(of, method) if matches!(method.as_str(), "is_some" | "is_ok") => of,
            _ => return None,
        },
        _ => return None,
    };

    match &of.kind {
        ExprKind::Name(name) => Some(name),
        _ => None,
    }
}

/// Where such a name is used, and the type it has there.
pub(super) struct Used {
    at: Span,
    of: usize,
    shown: String,
}

/// What to write for `let sorted = xs.sort`, whose value is only `()`.
pub(crate) fn instead_of_nothing(name: &str, value: &Expr, typed: &Typed) -> (String, Option<Fix>) {
    let called = if let ExprKind::Call(f, _) = &value.kind { f } else { value };
    let ExprKind::Field(of, method) = &called.kind else {
        return (format!("leave out the `let {name} =`"), None);
    };
    let list = if let ExprKind::Name(list) = &of.kind { list } else { "xs" };
    let is_list = matches!(typed.exprs.get(&(&**of as *const Expr)), Some(Ty::Con(n, _)) if n == "Vector");

    let copy = match method.as_str() {
        "sort" | "par_sort" if is_list => "sorted",
        "reverse" if is_list => "reversed",
        "sort_by" | "sort_with" | "par_sort_by" | "par_sort_with" if is_list => {
            let help = format!("sort a copy: `let mut {name} = {list}.clone`, and then `{name}.{method} …`");
            return (help, None);
        }
        _ => return (format!("leave out the `let {name} =`"), None),
    };
    let help = format!("`.{copy}` gives a new list, and `.{method}` changes the one that is there");
    let end = called.span.end;
    (help, Fix::replace(Applies::Maybe, end - method.len()..end, copy))
}

/// The pattern that takes the value out of an Option or a Result.
pub(crate) fn taken_by_pattern(t: &Ty) -> Option<&'static str> {
    match t {
        Ty::Con(n, _) if n == "Option" => Some("Some"),
        Ty::Con(n, _) if n == "Result" => Some("Ok"),
        _ => None,
    }
}

impl CheckError {
    /// The help of this one is for `others` too, which are left out.
    pub(crate) fn count_others(&mut self, others: usize) {
        let Some(help) = &mut self.help else { return };

        match others {
            0 => {}
            1 => help.push_str("; one other place needs this too"),
            _ => help.push_str(&format!("; {others} other places need this too")),
        }
    }
}

impl<'a> Checker<'a> {
    pub(super) fn note_let(&mut self, pat: &Pat, ty: &Ty, value: &'a Expr, has_else: bool) {
        let PatKind::Bind { name, mutable } = &pat.kind else { return };
        let made = if let ExprKind::Call(f, _) = &value.kind { f } else { value };

        // Someone who writes `Some x` means that, and not what is in it.
        if matches!(&made.kind, ExprKind::Name(n) if matches!(n.as_str(), "Some" | "None" | "Ok" | "Err")) {
            return;
        }

        let (ty, around) = (ty.clone(), self.ret.last().cloned());
        let waits = self.is_future_of_crate(value);
        let with_else = (has_else && !mutable).then_some(pat.span.start);
        self.lets.push(Let { name: name.clone(), value, ty, around, with_else, waits, asked: None });
        let binding = self.scopes.last_mut().and_then(|scope| scope.get_mut(name));
        binding.expect("it has a value").of_let = Some(self.lets.len() - 1);
    }

    pub(super) fn note_asked(&mut self, stmts: &[Stmt]) {
        for (i, stmt) in stmts.iter().enumerate() {
            let (cond, then) = match stmt {
                Stmt::Expr(Expr { kind: ExprKind::If { cond, then, else_: None }, .. })
                    if crate::lint::leaves(then) =>
                {
                    (&**cond, Some(then))
                }
                Stmt::Return { guard: Some(cond), .. } | Stmt::Fail { guard: Some(cond), .. } => (cond, None),
                _ => continue,
            };
            let Some(asked) = asks_for_nothing(cond) else { continue };
            let found = stmts[..i].iter().enumerate().rev().find_map(|(j, s)| match s {
                Stmt::Let { pat, ty, value, .. } => match &pat.kind {
                    PatKind::Bind { name, mutable } if name == asked => Some((j, pat, value, ty.is_none() && !mutable)),
                    _ => None,
                },
                _ => None,
            });
            let Some((j, pat, value, is_plain)) = found else { continue };
            let Some(of) = self.lets.iter().rposition(|l| std::ptr::eq(l.value, value)) else { continue };
            let is_one = |then: &Expr| !matches!(&then.kind, ExprKind::Block(all) if all.len() != 1);
            let is_simple =
                !matches!(value.kind, ExprKind::If { .. } | ExprKind::IfLet { .. } | ExprKind::Match { .. });
            let then = then.filter(|then| is_plain && is_simple && j + 1 == i && is_one(then));
            let case = self.lets[of].ty.clone();
            let case = taken_by_pattern(&self.resolve(&case));
            let fix = then.zip(case).and_then(|(then, case)| {
                let mut fix = Fix::insert(Applies::Maybe, pat.span.start, format!("{case} "))?;
                fix.edits.extend(Fix::replace(Applies::Maybe, value.span.end..then.span.start, ELSE)?.edits);
                Some(fix)
            });
            self.lets[of].asked = Some(Asked { end: crate::link::stmt_span(stmt).end, fix });
        }
    }

    /// Everything after the `if` that wants the value of `name` has the same mistake.
    fn lead_to_asked(&mut self, used: &[&Used], name: &str, whole: &Ty, asked: Asked) -> bool {
        let (Some(case), Ty::Con(_, args)) = (taken_by_pattern(whole), whole) else { return false };
        let inside = self.resolve(&args[0]);
        let later: Vec<&&Used> = used.iter().filter(|u| u.at.start > asked.end).collect();
        let errors = 0..self.errors.len();
        let about: Vec<usize> = errors.filter(|i| later.iter().any(|used| self.is_about(*i, used, &inside))).collect();
        let Some(&first) = about.iter().min_by_key(|i| self.errors[**i].span.start) else { return false };
        let e = &mut self.errors[first];
        e.help = Some(format!(
            "`{name}` is the same after that `if`. Write `let {case} {name} = … else …` in place of the `let` and \
             the `if`, and then it is the value itself"
        ));
        e.fix = asked.fix;
        let mut i = 0;
        self.errors.retain(|_| {
            i += 1;
            i - 1 == first || !about.contains(&(i - 1))
        });
        true
    }

    pub(super) fn note_used(&mut self, of: usize, at: &Span) {
        self.names_of_lets.push((at.clone(), of));
        let ty = self.resolve(&self.lets[of].ty);

        if self.needs_a_word(&ty) {
            self.used.push(Used { at: at.clone(), of, shown: self.show(&ty) });
        }
    }

    /// Is this what a function, a Result, an Option or a future is, or nothing at all?
    fn needs_a_word(&self, t: &Ty) -> bool {
        match t {
            Ty::Fn(..) => true,
            Ty::Tuple(parts) => parts.is_empty(),
            Ty::Con(n, _) => matches!(n.as_str(), "Option" | "Result") || self.is_future(t),
            _ => false,
        }
    }

    pub(super) fn lead_to_lets(&mut self, typed: &Typed) {
        let used = std::mem::take(&mut self.used);

        for i in 0..self.lets.len() {
            let of: Vec<&Used> = used.iter().filter(|u| u.of == i).collect();

            if !of.is_empty() && !self.errors.is_empty() {
                self.lead_to(i, &of, typed);
            }
        }
    }

    fn lead_to(&mut self, of: usize, used: &[&Used], typed: &Typed) {
        let Let { name, value, ty, around, with_else, .. } = &self.lets[of];
        let (name, at, whole, around) = (name.clone(), value.span.clone(), self.resolve(ty), around.clone());
        let with_else = *with_else;

        if whole == unit() {
            let (help, fix) = instead_of_nothing(&name, value, typed);
            return self.lead_to_nothing(&name, used, (at, help, fix));
        }

        if let Some(asked) = self.lets[of].asked.clone() {
            if self.lead_to_asked(used, &name, &whole, asked) {
                return;
            }
        }

        self.ret.extend(around);
        let inside = self.step_inside(&whole, &at);
        self.ret.pop();

        let Some((inside, word, help)) = inside else { return };
        let inside = self.resolve(&inside);
        let mut about: Vec<(usize, &str)> = Vec::new();

        for i in 0..self.errors.len() {
            let of = used.iter().find(|used| self.is_about(i, used, &inside));
            about.extend(of.map(|used| (i, used.shown.as_str())));
        }

        // `let first = xs.first else return`
        let case = with_else.and_then(|start| Some((start, taken_by_pattern(&whole)?)));

        if word.is_none() && case.is_none() && !matches!(whole, Ty::Fn(..)) {
            // The function gives something else than it seemed to at first.
            for (i, _) in about {
                let e = &mut self.errors[i];

                if e.help.as_ref().is_some_and(|h| h.contains("`try` takes the value out")) {
                    (e.help, e.fix) = (Some(help.clone()), None);
                }
            }

            return;
        }

        let Some(&(first, shown)) = about.iter().min_by_key(|(i, _)| self.errors[*i].span.start) else { return };
        let e = &mut self.errors[first];
        e.notes.push((at.clone(), format!("`{name}` gets a `{shown}` here")));

        if let Some((start, case)) = case {
            e.help = Some(format!("the `else` is for what the pattern leaves out: write `let {case} {name} = …`"));
            e.fix = Fix::insert(Applies::Machine, start, format!("{case} "));
        } else if let Some(word) = word {
            let why = match &whole {
                _ if word == "await" => String::new(),
                Ty::Con(of, _) if of == "Option" => "it may be `None`: ".into(),
                _ => "it may be an `Err`: ".into(),
            };
            e.help = Some(format!("{why}write `{word}` where `{name}` gets its value"));
            e.fix = Fix::inside(&at, word);

            if taken_by_pattern(&whole).is_some() {
                e.count_others(about.len() - 1);
            }
        }

        let mut i = 0;
        self.errors.retain(|_| {
            i += 1;
            i - 1 == first || !about.iter().any(|a| a.0 == i - 1)
        });
    }

    /// Was the error at `i` for `order.total`, where the variable `order` is an Option?
    pub(super) fn note_used_whole(&mut self, i: usize, name: &str) {
        let Some(number) = self.lookup(name).map(|b| b.number).filter(|n| *n > 0) else { return };
        let Some(e) = self.errors.get_mut(i).filter(|e| e.message.contains("has no field or method `")) else { return };
        let Some(help) = e.help.as_mut().filter(|h| h.starts_with("it may be ")) else { return };

        for (x, in_place) in [("`x.", "`{}."), ("= x then", "= {} then"), ("match x with", "match {} with")] {
            *help = help.replace(x, &in_place.replace("{}", name));
        }

        self.used_whole.push((e.span.clone(), number));
    }

    /// One error for all those of a variable, since it is one mistake.
    pub(super) fn join_used_whole(&mut self) {
        let mut used = std::mem::take(&mut self.used_whole);
        used.sort_by_key(|(at, number)| (*number, at.start));

        for all in used.chunk_by(|(_, a), (_, b)| a == b) {
            let is_of = |e: &CheckError, at: &Span| {
                e.span == *at && e.help.as_ref().is_some_and(|h| h.starts_with("it may be ")) && e.fix.is_none()
            };
            let mut left = all.iter().filter(|(at, _)| self.errors.iter().any(|e| is_of(e, at)));
            let Some((first, _)) = left.next() else { continue };
            let others: Vec<&Span> = left.map(|(at, _)| at).collect();
            self.errors.retain(|e| !others.iter().any(|at| is_of(e, at)));

            if let Some(e) = self.errors.iter_mut().find(|e| is_of(e, first)) {
                e.count_others(others.len());
            }
        }
    }

    /// `let sorted = xs.sort`, and then `sorted[0]`.
    fn lead_to_nothing(&mut self, name: &str, used: &[&Used], (at, help, fix): (Span, String, Option<Fix>)) {
        let errors = 0..self.errors.len();
        let about: Vec<usize> = errors.filter(|i| used.iter().any(|u| self.is_about(*i, u, &Ty::Error))).collect();
        let Some(&first) = about.iter().min_by_key(|i| self.errors[**i].span.start) else { return };
        let e = &mut self.errors[first];
        e.notes.push((at, format!("this changes something and gives nothing, so `{name}` is only a `()`")));
        (e.help, e.fix) = (Some(help), fix);

        let mut i = 0;
        self.errors.retain(|_| {
            i += 1;
            i - 1 == first || !about.contains(&(i - 1))
        });
    }

    /// `x |> .max |> .data xs`, where the `.max` has no argument and so the next step has the error.
    pub(super) fn lead_to_step(&mut self, errors: usize, before: &Expr) {
        let ExprKind::Binary(BinOp::Pipe, _, step) = &before.kind else { return };
        let says = |e: &&mut CheckError| e.help.as_ref().is_some_and(|h| h.starts_with("nothing calls this function"));

        if let Some(e) = self.errors.get_mut(errors).filter(says) {
            e.notes.push((step.span.clone(), "this is the function".into()));
        }
    }

    /// Does this error come from a use of the name, and would it be gone if the name had what is
    /// `inside` of its value?
    fn is_about(&mut self, i: usize, used: &Used, inside: &Ty) -> bool {
        let e = &self.errors[i];
        let (at, of, shown) = (&e.span, &used.at, &used.shown);
        let (message, span) = (e.message.clone(), e.span.clone());

        // `n == 0`, where the `0` has the error.
        if of.end < at.start && at.start - of.end <= 4 {
            return message.starts_with(&format!("expected `{shown}`"));
        }

        if of.start < at.start || of.end > at.end || !message.contains(shown) {
            return false;
        }

        if matches!(inside, Ty::Var(_) | Ty::Error) {
            return true;
        }

        if let Some((_, member)) = message.split_once("has no field or method `") {
            let member = member.trim_end_matches('`');
            let has_it = self.has_member(inside, member);
            return has_it || self.rust_target(inside, &span).is_some_and(|behind| self.has_member(&behind, member));
        }

        let Some((wanted, found)) = message.strip_prefix("expected `").and_then(|m| m.split_once("`, found `")) else {
            return true;
        };
        // `Ok x`, where `x` is a Result.
        let is_twice = found.starts_with(&format!("Result<{shown}"));
        let help = e.help.as_deref().unwrap_or_default();
        let is_wanted = ["it may be ", "`await` it first", "it needs an argument"].iter().any(|h| help.starts_with(h));
        is_twice || found.strip_suffix('`') == Some(shown) && (is_wanted || self.leads_to_shown(inside, wanted, &span))
    }

    /// Is there a type with this name behind this one of a crate?
    fn leads_to_shown(&mut self, t: &Ty, wanted: &str, span: &Span) -> bool {
        self.rust_target(t, span).is_some_and(|behind| self.show(&behind) == wanted)
    }

    pub(super) fn has_member(&self, t: &Ty, name: &str) -> bool {
        let Ty::Con(of, _) = t else { return false };
        let has_field = self.structs.get(of).is_some_and(|s| s.fields.iter().any(|f| f.0 == name));
        has_field || self.has_method(of, name) || builtin_method(builtin_key(of), name).is_some()
    }
}
