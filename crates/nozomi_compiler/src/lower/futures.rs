//! `await`, tasks, and what runs futures side by side.

use super::rust_calls::with_await;
use super::*;
use crate::link::STOPPED;

/// The number at the end of a variable's name: a later variable has a larger
/// one.
pub(super) fn number(core: &str) -> usize {
    core.trim_end_matches('_').rsplit_once('_').and_then(|p| p.1.parse().ok()).unwrap_or(0)
}

impl<'a> Lowerer<'a> {
    pub(super) fn awaited(&mut self, x: Expr, span: &Span) -> Expr {
        let x = self.rust_future(&x, span).unwrap_or(x);
        let of = x.ty.strip().clone();
        let Ty::Future(t) = &of else {
            self.unsupported(span, "this `await`");
            return unit(span);
        };
        let x = self.own_as(x, &of);
        ex(Kind::Await(bx(x)), (**t).clone(), span)
    }

    /// `Task.scope fun tasks -> …`
    pub(super) fn task_scope(&mut self, f: &Arg<'a>, ty: Ty, span: &Span) -> Expr {
        let Ty::Future(result) = &ty else { return unit(span) };
        let Arg::Ast(ast::Expr { kind: ExprKind::Closure { params, body, .. }, .. }) = f else {
            self.unsupported(span, "a `Task.scope` without a `fun`");
            return unit(span);
        };
        let error = if let Ty::Result(_, e) = &**result { (**e).clone() } else { Ty::Unit };
        let of = Ty::Tasks(bx(error));
        let name = self.fresh("scope");
        self.cx.vars.insert(name.clone(), Var { ty: of, mutable: true, param: None });
        self.cx.ret.push((**result).clone());
        let body = self.scoped(|l| {
            let there = l.local(&name, span);
            let value = l.borrow_mut(there);
            let pat = l.pat(&params[0], &value.ty.clone());
            let body = l.tail(body, result);
            let ty = body.ty.clone();
            ex(Kind::Block(vec![Stmt::Let { pat, value, else_: None }], Some(bx(body))), ty, span)
        });
        self.cx.ret.pop();
        ex(Kind::Scope(name, bx(body)), ty, span)
    }

    /// `tasks.spawn (serve socket)`. The task takes along what the scope made,
    /// and borrows what is from outside.
    pub(super) fn spawn(&mut self, tasks: Expr, name: &str, future: &Arg<'a>, span: &Span) -> Expr {
        let made_after = root(&tasks).map(number);
        let future = self.arg(future, None);
        let of = future.ty.strip().clone();
        let future = self.own_as(future, &of);
        let future = self.kept(future, made_after);
        let can_fail = matches!(&of, Ty::Future(t) if matches!(**t, Ty::Result(..)));

        let how = match name {
            _ if !can_fail => "tasks.spawn",
            "spawn" => "tasks.spawn_fallible",
            _ => "tasks.spawn_isolated",
        };

        let mut args = vec![self.borrow_mut(tasks), future];

        if let ("tasks.spawn_isolated", Ty::Future(result)) = (how, &of) {
            let Ty::Result(_, e) = &**result else { unreachable!("it can fail") };
            args.push(self.failed_line(e, span));
        }

        ex(Kind::Std(how, args), Ty::Unit, span)
    }

    /// `fun e -> "error: a task failed: #{e}"`
    fn failed_line(&mut self, e: &Ty, span: &Span) -> Expr {
        let name = self.fresh("e");
        self.cx.vars.insert(name.clone(), Var { ty: e.clone(), mutable: false, param: None });
        let causes = self.causes(e);
        let shown = self.local(&name, span);
        let shown = self.displayed(shown);
        let text = ex(
            Kind::Format(vec![Part::Text("error: a task failed: ".into()), Part::Hole(shown, causes)]),
            Ty::Str,
            span,
        );
        let ty = Ty::Fn(vec![e.clone()], bx(Ty::Str));
        ex(Kind::Closure { params: vec![(name, e.clone())], body: bx(text), moves: false }, ty, span)
    }

    /// `within`, `join`, `join_all`, `try_join` and `race`.
    pub(super) fn together(&mut self, name: &str, args: Args<'a>, ty: Ty, span: &Span) -> Expr {
        let mut xs = Vec::new();

        for (_, a) in &args {
            let x = self.arg(a, None);
            let x = self.rust_future(&x, span).unwrap_or(x);
            let of = x.ty.strip().clone();
            xs.push(self.own_as(x, &of));
        }

        // What the futures give can hold borrows, which `ty` doesn't have.
        let given: Vec<Ty> =
            xs.iter().filter_map(|x| if let Ty::Future(t) = &x.ty { Some((**t).clone()) } else { None }).collect();
        let (name, ty) = match (name, given.as_slice()) {
            ("within", [_]) => {
                let time = xs[0].clone();
                let nanos = ex(Kind::Field(bx(time), "nanos".into()), Ty::Int("u64"), span);
                xs[0] = ex(Kind::Copy(bx(nanos)), Ty::Int("u64"), span);
                let of = given[0].clone();
                let has_result_around = matches!(&ty, Ty::Future(t) if results(t) > results(&of));

                if has_result_around {
                    xs.push(self.when_stopped(None, span));
                    let stopped = self.named(STOPPED, vec![]);
                    ("within_time", Ty::Future(bx(Ty::Result(bx(of), bx(stopped)))))
                } else if self.crates.is_used() && self.has_place_for_stopped(&of) {
                    xs.push(self.when_stopped(Some(&of), span));
                    ("within_or", xs[1].ty.clone())
                } else {
                    ("within", xs[1].ty.clone())
                }
            }
            ("race", [..]) => ("race", xs[0].ty.clone()),
            ("join", [a, b]) => ("join", Ty::Future(bx(Ty::Tuple(vec![a.clone(), b.clone()])))),
            ("try_join", [Ty::Result(a, e), Ty::Result(b, _)]) => {
                let both = Ty::Tuple(vec![(**a).clone(), (**b).clone()]);
                ("try_join", Ty::Future(bx(Ty::Result(bx(both), e.clone()))))
            }
            _ => {
                let given = if let Ty::Vector(t) = &xs[0].ty { &**t } else { &ty };
                let given = if let Ty::Future(t) = given { Some(Ty::Future(bx(Ty::Vector(t.clone())))) } else { None };
                ("join_all", given.unwrap_or(ty))
            }
        };

        ex(Kind::Std(name, xs), ty, span)
    }

    /// Can `convert_error` make the error of this Result from a `Stopped`?
    fn has_place_for_stopped(&mut self, of: &Ty) -> bool {
        let Ty::Result(_, error) = of else { return false };
        let stopped = self.named(STOPPED, vec![]);

        **error == stopped || **error == Ty::Error || self.variant_from(&stopped, error).is_some()
    }

    /// What a `within` gives if it dropped what it was given: a function of the reason, which is
    /// a number as in `std/time.nz`. It makes a `Stopped`, or this Result with one.
    fn when_stopped(&mut self, of: Option<&Ty>, span: &Span) -> Expr {
        let (stopped, number) = (self.named(STOPPED, vec![]), Ty::Int("u8"));
        let name = self.fresh("why");
        self.cx.vars.insert(name.clone(), Var { ty: number.clone(), mutable: false, param: None });
        let why = self.local(&name, span);
        let is_cancelled = self.operate(BinOp::Eq, why, ex(Kind::Int(1.into()), number.clone(), span), span);
        let variant = |name: &str| bx(ex(Kind::Variant(name.into(), vec![]), stopped.clone(), span));
        let made = Kind::If(bx(is_cancelled), variant("Cancelled"), Some(variant("TimedOut")));
        let mut made = ex(made, stopped.clone(), span);

        if let Some(Ty::Result(value, error)) = of {
            let made_error = self.convert_error(made, error, span);
            let of = Ty::Result(value.clone(), error.clone());
            made = ex(Kind::Variant("Err".into(), vec![made_error]), of, span);
        }

        let ty = Ty::Fn(vec![number.clone()], bx(made.ty.clone()));
        ex(Kind::Closure { params: vec![(name, number)], body: bx(made), moves: false }, ty, span)
    }

    /// Every future that isn't awaited where it is made takes along the values that nothing
    /// else has. One that is awaited only borrows them.
    pub(super) fn settle_futures(&mut self, e: &mut Expr, is_awaited: bool) {
        let is_for_await = match &e.kind {
            Kind::Await(_) => true,
            Kind::Std(name, _) => is_awaited && is_together(name),
            Kind::Keeping(..) => true,
            Kind::Vector(_) => is_awaited,
            _ => false,
        };

        e.parts(&mut |x| self.settle_futures(x, is_for_await));

        if !is_awaited && matches!(e.ty, Ty::Future(_)) {
            let future = std::mem::replace(e, unit(&(0..0)));
            *e = self.kept(future, None);
        }
    }

    /// The future of an `async` function, as a function without parameters that Rust awaits once.
    pub(super) fn task_for_rust(&mut self, mut work: Expr, want: Ty) -> Expr {
        let span = work.span.clone();
        let mut first = Vec::new();

        if is_simple(&work) {
            let e =
                self.error("data-race", &span, "this future was made before, so it stays on the thread that made it");
            e.help = Some("write the call of the `async` function here".into());
        }

        self.work_out(&mut work, &mut first);

        let task = ex(Kind::Closure { params: vec![], body: bx(work), moves: true }, want, &span);
        after(first, with_await(task))
    }

    /// What the functions in this future get is worked out now, and not when Rust starts it.
    fn work_out(&mut self, work: &mut Expr, first: &mut Vec<Stmt>) {
        let args = match &mut work.kind {
            Kind::Std(name, xs) if is_together(name) => {
                let futures = xs.iter_mut().filter(|x| matches!(x.ty, Ty::Future(_)));
                return futures.for_each(|x| self.work_out(x, first));
            }
            Kind::Call(_, xs) | Kind::Rust(_, xs) => xs,
            _ => return,
        };

        args.iter_mut().for_each(written_borrow);

        for x in args.iter_mut().filter(|x| !is_simple(x)) {
            let value = match &mut x.kind {
                Kind::Ref(of) | Kind::RefMut(of) => &mut **of,
                _ => x,
            };
            let (name, span) = (self.fresh("given"), value.span.clone());
            let local = ex(Kind::Local(name.clone()), value.ty.clone(), &span);
            first.push(self.let_name(&name, std::mem::replace(value, local)));
        }
    }

    /// A future that is used after this statement: it takes along the values
    /// that nothing else has, and the variables that were `made_after` this one.
    pub(super) fn kept(&mut self, mut x: Expr, made_after: Option<usize>) -> Expr {
        let span = x.span.clone();

        if let Kind::Call(_, xs) = &mut x.kind {
            xs.iter_mut().for_each(written_borrow);
        }

        let taken: Vec<bool> = match (&x.kind, &x.ty) {
            (Kind::Call(_, xs), Ty::Future(result)) => {
                (0..xs.len()).map(|i| self.is_taken(xs, i, result, made_after)).collect()
            }
            _ => vec![],
        };

        match &mut x.kind {
            Kind::Block(_, Some(last)) => {
                let future = std::mem::replace(last, bx(unit(&span)));
                *last = bx(self.kept(*future, made_after));
                x
            }
            Kind::Std(name, xs) if is_together(name) => {
                for x in xs {
                    let part = std::mem::replace(x, unit(&span));
                    *x = if matches!(part.ty, Ty::Future(_)) { self.kept(part, made_after) } else { part };
                }

                x
            }
            Kind::Call(_, xs) if taken.contains(&true) => {
                let mut values = Vec::new();

                for (x, is_taken) in xs.iter_mut().zip(taken) {
                    let mut given = std::mem::replace(x, unit(&span));
                    let name = self.fresh("kept");
                    let (at, ty) = (given.span.clone(), given.ty.clone());

                    // Such a value has to last as long as the future, and not only its borrow.
                    let is_made_here = match &given.kind {
                        Kind::Ref(of) => matches!(of.kind, Kind::Closure { .. }),
                        Kind::RefMut(of) => !is_place(of),
                        _ => false,
                    };

                    if let (true, Kind::Ref(of) | Kind::RefMut(of)) = (is_made_here, &mut given.kind) {
                        let local = ex(Kind::Local(name.clone()), of.ty.clone(), &at);
                        values.push((name, std::mem::replace(&mut **of, local)));
                        *x = given;
                        continue;
                    }

                    if !is_taken {
                        *x = ex(Kind::Move(bx(ex(Kind::Local(name.clone()), ty.clone(), &at))), ty, &at);
                        values.push((name, given));
                        continue;
                    }

                    let Kind::Ref(value) = given.kind else { unreachable!("checked by `is_taken`") };
                    let of = value.ty.clone();
                    let local = ex(Kind::Local(name.clone()), of.clone(), &at);
                    *x = match *value {
                        value if is_part(&value) => self.keep_part(value, (name, local), &mut values),
                        value => {
                            let value = if is_place(&value) { ex(Kind::Move(bx(value)), of, &at) } else { value };
                            values.push((name, value));
                            ex(Kind::Ref(bx(local)), ty, &at)
                        }
                    };
                }

                let ty = x.ty.clone();
                ex(Kind::Keeping(values, bx(x)), ty, &span)
            }
            _ => x,
        }
    }

    /// A part of a Vector that a future takes along, which then has the part of its own.
    fn keep_part(&mut self, part: Expr, (name, local): (String, Expr), values: &mut Vec<(String, Expr)>) -> Expr {
        let (at, of) = (part.span.clone(), part.ty.clone());
        let Kind::Std(how, mut xs) = part.kind else { unreachable!("a part") };
        let (places, vector) = (xs.remove(1), xs.remove(0));
        let Kind::Ref(vector) = vector.kind else { unreachable!("checked by `is_part_of_taken`") };
        let places_name = self.fresh("places");
        let places_there = ex(Kind::Local(places_name.clone()), places.ty.clone(), &at);
        let places_there = ex(Kind::Copy(bx(places_there)), places.ty.clone(), &at);
        values.push((places_name, places));
        let part_of = |vector: Expr| {
            let vector = ex(Kind::Ref(bx(vector)), of.clone().by_ref(), &at);
            let part = ex(Kind::Std(how, vec![vector, places_there.clone()]), of.clone(), &at);
            ex(Kind::Ref(bx(part)), of.clone().by_ref(), &at)
        };
        // Places that it doesn't have are found here, and not when the future runs.
        let look = Stmt::Expr(part_of((*vector).clone()));
        let vector = ex(Kind::Move(vector), of.clone(), &at);
        values.push((name, ex(Kind::Block(vec![look], Some(bx(vector))), of.clone(), &at)));
        part_of(local)
    }

    /// Is `xs[i]` a borrow of a value that is gone before the future is done? A result that
    /// borrows the value would lose it.
    fn is_taken(&mut self, xs: &[Expr], i: usize, result: &Ty, made_after: Option<usize>) -> bool {
        let Kind::Ref(value) = &xs[i].kind else { return false };

        match &value.kind {
            Kind::Str(_) => false,
            _ if matches!(value.ty, Ty::Fn(..)) => false,
            _ if self.holds(result) => false,
            _ if is_part(value) => is_part_of_taken(value, made_after),
            Kind::Local(name) => made_after.is_some_and(|n| number(name) > n),
            _ => !is_place(value),
        }
    }
}

/// How many Results are in each other.
fn results(t: &Ty) -> usize {
    if let Ty::Result(t, _) = t {
        1 + results(t)
    } else {
        0
    }
}

/// Is it the same now and later, or something that the future takes along itself?
fn is_simple(x: &Expr) -> bool {
    match &x.kind {
        Kind::Bool(_) | Kind::Int(_) | Kind::Float(_) | Kind::Char(_) | Kind::Str(_) | Kind::Closure { .. } => true,
        Kind::Local(_) => true,
        Kind::Ref(x) | Kind::RefMut(x) | Kind::Move(x) | Kind::Copy(x) => is_simple(x),
        Kind::Field(x, ..) | Kind::Deref(x) => is_simple(x),
        _ => false,
    }
}

/// Does it run the futures that it gets?
fn is_together(std: &str) -> bool {
    matches!(std, "within" | "within_or" | "within_time" | "join" | "try_join" | "join_all" | "race")
}

/// `f &x` is `f x`: both lend `x` itself.
fn written_borrow(x: &mut Expr) {
    let Kind::Ref(value) = &mut x.kind else { return };

    if let Kind::Deref(again) = &mut value.kind {
        if let Kind::Ref(place) = &mut again.kind {
            *value = std::mem::replace(place, bx(unit(&x.span)));
        }
    }
}

/// Is it a part of a variable that the future takes along?
fn is_part_of_taken(part: &Expr, made_after: Option<usize>) -> bool {
    let Kind::Std(_, xs) = &part.kind else { return false };
    let Kind::Ref(vector) = &xs[0].kind else { return false };
    matches!((&vector.kind, made_after), (Kind::Local(name), Some(n)) if number(name) > n)
}
