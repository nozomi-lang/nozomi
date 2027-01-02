//! Calls of functions, methods and variants.

use super::borrows::lends_mut;
use super::functions::can_hold;
use super::library::{collect, is_chain, step};
use super::ownership::behind_shared;
use super::types::builtin_name;
use super::*;
use crate::link::shared_names::without_traits;
use crate::prelude::takes_steps;
use crate::rust_crates::{is_version_of, twice_name};

/// The `.name args` of `x |> .name args`, which the parser writes as a
/// function.
pub(crate) fn section<'a>(params: &'a [APat], body: E<'a>) -> Option<(E<'a>, &'a str, &'a [ast::Arg])> {
    let [APat { kind: PatKind::Bind { name: it, .. }, .. }] = params else { return None };

    let (f, args): (E<'a>, &'a [ast::Arg]) = match &body.kind {
        ExprKind::Call(f, args) => (f, args),
        _ => (body, &[]),
    };

    let ExprKind::Field(base, name) = &f.kind else { return None };
    let is_it = is_made_up(it) && matches!(&base.kind, ExprKind::Name(n) if n == it);
    is_it.then_some((f, name, args))
}

/// Is this argument a `&mut` that the program writes?
fn writes_mut(a: &Arg) -> bool {
    match a {
        Arg::Ast(e) => lends_mut(e),
        Arg::Core(x) => matches!(x.kind, Kind::RefMut(_)),
    }
}

/// `first` in `it.first.unwrap`.
pub(crate) fn first_method<'e>(body: &'e ast::Expr, it: &str) -> Option<&'e str> {
    match &body.kind {
        ExprKind::Field(base, name) if matches!(&base.kind, ExprKind::Name(n) if n == it) => Some(name),
        ExprKind::Field(base, _) | ExprKind::Call(base, _) | ExprKind::Index(base, _) => first_method(base, it),
        _ => None,
    }
}

/// Is this a step such as `.name args` or `.a.name args`, and not a function
/// that the program wrote? What it holds then belongs to the function around it.
pub(crate) fn is_method_step(params: &[APat]) -> bool {
    matches!(params, [APat { kind: PatKind::Bind { name, .. }, .. }] if is_made_up(name))
}

/// The call that a value comes from: `it.areas rect` in `layout |> .areas rect`.
pub(crate) fn last_call(value: &ast::Expr) -> &ast::Expr {
    let value = value.on_its_own_line();
    let ExprKind::Binary(BinOp::Pipe, _, step) = &value.kind else { return value };

    match &step.kind {
        ExprKind::Closure { params, body, .. } if is_method_step(params) => body,
        _ => value,
    }
}

/// Is there a `return` in `e` that leaves what `e` is in?
fn returns(e: &mut Expr) -> bool {
    match e.kind {
        Kind::Return(_) => true,
        Kind::Closure { .. } | Kind::Scope(..) | Kind::Inline(_) => false,
        _ => {
            let mut found = false;
            e.parts(&mut |x| found = found || returns(x));
            found
        }
    }
}

/// Is one of `names` in this type?
pub(crate) fn mentions(t: &Type, names: &[String]) -> bool {
    let any = |ts: &[Type]| ts.iter().any(|t| mentions(t, names));

    match t {
        Type::Path { segments, args } => matches!(segments.as_slice(), [n] if names.contains(n)) || any(args),
        Type::Ref { inner, .. } | Type::Ptr { inner, .. } | Type::Slice(inner) | Type::Option(inner) => {
            mentions(inner, names)
        }
        Type::Array { elem, .. } => mentions(elem, names),
        Type::Tuple(ts) => any(ts),
        Type::Fn { params, ret } => any(params) || mentions(ret, names),
        Type::Dyn(_) | Type::Infer => false,
    }
}
/// Does this give one of several values?
fn has_branches(e: E) -> bool {
    matches!(e.kind, ExprKind::If { .. } | ExprKind::IfLet { .. } | ExprKind::Match { .. } | ExprKind::Block(_))
}

/// The values that the branches of an `if` or a `match` give.
fn ends(x: &mut Expr) -> Vec<&mut Expr> {
    match x.kind {
        Kind::If(_, _, Some(_)) | Kind::Match(..) | Kind::Block(_, Some(_)) => {}
        _ => return vec![x],
    }

    match &mut x.kind {
        Kind::If(_, then, Some(other)) => [ends(then), ends(other)].into_iter().flatten().collect(),
        Kind::Match(_, arms) => arms.iter_mut().flat_map(|arm| ends(&mut arm.body)).collect(),
        Kind::Block(_, Some(last)) => ends(last),
        _ => vec![],
    }
}

/// Does it leave the function or the loop, and give nothing?
fn is_left(x: &Expr) -> bool {
    match &x.kind {
        Kind::Block(stmts, None) => matches!(stmts.last(), Some(Stmt::Expr(last)) if is_left(last)),
        _ => super::diverges(x),
    }
}

/// Are these arguments for the function that `def` gives? It has no parameters itself.
fn gives_function(def: &FnDef, args: &Args) -> bool {
    def.params.is_empty() && !args.is_empty()
}

/// A function that is written right here.
pub(super) fn written_fn<'a>(a: &Arg<'a>) -> Option<E<'a>> {
    match a {
        Arg::Ast(ast::Expr { kind: ExprKind::Move(f), .. }) => Some(f),
        Arg::Ast(f) => Some(f),
        Arg::Core(_) => None,
    }
}

/// Is this a value that can hold borrows because of what is written in it?
pub(super) fn is_made_here(e: E) -> bool {
    match &e.kind {
        ExprKind::Array(_) | ExprKind::Tuple(_) | ExprKind::Struct { .. } => true,
        ExprKind::Call(f, _) => matches!(&f.kind, ExprKind::Name(n) if matches!(n.as_str(), "Some" | "Ok" | "Err")),
        _ => has_branches(e),
    }
}

impl<'a> Lowerer<'a> {
    pub(super) fn arg(&mut self, a: &Arg<'a>, want: Option<&Ty>) -> Expr {
        let x = self.arg_to_lend(a, want);

        // `xs.map &rule.unwrap` keeps the function itself: nothing else has it.
        let x = match x.kind {
            Kind::Ref(made) if matches!(made.ty, Ty::Stored(_)) && !is_place(&made) => *made,
            kind => Expr { kind, ..x },
        };

        match want {
            Some(w @ Ty::Fn(ps, ret)) if matches!(x.ty.strip(), Ty::Stored(_)) => self.made_fn(x, w, ps, ret),
            Some(w) => self.fitted(x, w),
            _ => x,
        }
    }

    /// The function that a call gives can take something else than `want`: a value and not a
    /// borrow of it.
    fn fitted(&mut self, x: Expr, want: &Ty) -> Expr {
        match (&x.ty, want) {
            (Ty::Stored(of), Ty::Fn(ps, ret)) if **of != *want => self.made_fn(x, want, ps, ret),
            (Ty::Fn(..), Ty::Fn(ps, ret)) if x.ty != *want && !is_place(&x) => self.made_fn(x, want, ps, ret),
            _ => x,
        }
    }

    /// The same, where only a borrow of it is given on.
    pub(super) fn arg_to_lend(&mut self, a: &Arg<'a>, want: Option<&Ty>) -> Expr {
        let x = match a {
            Arg::Ast(e) => self.expr(e, want),
            Arg::Core(x) => x.clone(),
        };

        match want {
            Some(w @ Ty::Fn(ps, ret)) if is_place(&x) => self.adapt_fn(x, w, ps, ret),
            Some(Ty::Fn(..)) => self.check_lent(x),
            _ => x,
        }
    }

    /// `look &it` can call the function that `it` borrows, and so change what that keeps.
    fn check_lent(&mut self, f: Expr) -> Expr {
        if let Kind::Ref(place) = &f.kind {
            let is_shared = matches!(place.ty, Ty::Ref(_)) || behind_shared(place).is_some();

            if is_place(place) && is_shared && self.is_changing_stored(place.ty.strip()) {
                self.borrow_mut((**place).clone());
            }
        }

        f
    }

    /// The function that a call gives, as in `xs.filter (above 1)`: it is made once, and a
    /// closure keeps it.
    pub(super) fn made_fn(&mut self, made: Expr, want: &Ty, ps: &[Ty], ret: &Ty) -> Expr {
        let (name, span) = (self.fresh("made"), made.span.clone());
        let first = self.let_name(&name, made);
        let f = self.local(&name, &span);
        let mut closure = self.calling(f, want, ps, ret);

        if let Kind::Closure { moves, .. } = &mut closure.kind {
            *moves = true;
        }

        ex(Kind::Block(vec![first], Some(bx(closure))), want.clone(), &span)
    }

    /// A function held in a variable, passed where `want` is needed: the
    /// variable is only borrowed, and its parameters are converted.
    pub(super) fn adapt_fn(&mut self, f: Expr, want: &Ty, ps: &[Ty], ret: &Ty) -> Expr {
        self.note_lent(&f, ps);

        if f.ty.strip() == want {
            return self.borrow(f);
        }

        let is_stored = matches!(f.ty.strip(), Ty::Stored(signature) if **signature == *want);

        if is_stored && !self.is_changing_stored(f.ty.strip()) {
            return Expr { ty: want.clone().by_ref(), ..self.borrow(f) };
        }

        self.calling(f, want, ps, ret)
    }

    /// A closure of type `want` that calls `f`.
    fn calling(&mut self, f: Expr, want: &Ty, ps: &[Ty], ret: &Ty) -> Expr {
        let span = f.span.clone();
        let names: Vec<(String, Ty)> = ps.iter().map(|t| (self.fresh("arg"), t.clone())).collect();
        let mut args = Vec::new();

        for (n, t) in &names {
            self.cx.vars.insert(n.clone(), Var { ty: t.clone(), mutable: false, param: None });
            args.push((None, Arg::Core(self.local(n, &span))));
        }

        let b = self.call_value(f, args, &span);
        let mut b = self.own_as(b, ret);

        if let (Ty::Future(_), Some((first, _))) = (ret, names.first()) {
            b = self.kept(b, number(first).checked_sub(1));
        }

        ex(Kind::Closure { params: names, body: bx(b), moves: false }, want.clone(), &span)
    }
    pub(super) fn arg_as(&mut self, a: &Arg<'a>, want: &Ty) -> Expr {
        if let Some(text) = (*want == Ty::Str.by_ref()).then(|| self.char_as_text(a)).flatten() {
            return self.borrow(text);
        }

        match a {
            Arg::Ast(e) => self.tail(e, want),
            Arg::Core(x) => self.own_as(x.clone(), want),
        }
    }

    /// The list in the guard of a lock for `&mut guard`, if Rust has another one there.
    fn led_in_rust(&mut self, e: E<'a>, steps: usize) -> Option<Expr> {
        let ExprKind::Ref { mutable: true, expr } = &e.kind else { return None };
        let mut place = self.changing(expr);

        for _ in 0..steps {
            place = self.rust_target(&place, true, &e.span)?;
        }

        starts_in_rust(&mut place).then_some(place)
    }

    /// What `Deref` leads to from an argument, as if it had a `&*` before it.
    fn led_to(&mut self, e: E<'a>, steps: usize) -> Expr {
        let mut x = self.expr(e, None);
        let changes = matches!(x.ty, Ty::RefMut(_));
        let mut is_refused = false;

        for _ in 0..steps {
            let target = self.rust_target(&x, changes, &e.span).or_else(|| {
                if !is_refused && matches!(e.kind, ExprKind::Ref { mutable: true, .. }) {
                    self.only_lends(&x.ty, &e.span);
                    is_refused = true;
                }

                self.rust_target(&x, false, &e.span)
            });
            let Some(target) = target else { break };
            x = target;
        }

        if is_refused {
            let value = ex(Kind::Todo, x.ty.strip().clone(), &e.span);
            self.borrow_mut(value)
        } else if matches!(x.ty, Ty::RefMut(_)) {
            self.borrow_mut_of_place(deref_all(x))
        } else {
            self.borrow(deref_all(x))
        }
    }

    /// The same, for a method that only borrows it.
    pub(super) fn lent_arg(&mut self, a: &Arg<'a>, want: &Ty) -> Expr {
        self.check_borrow(a);
        let mut x = self.arg_as(a, want);
        let Ty::Ref(inner) = want else { return x };

        // `if a then 1 else 2` makes a value, which lasts as long as the call if the whole `if`
        // is lent, and not what each branch makes.
        if matches!(x.kind, Kind::If(..) | Kind::Match(..) | Kind::Block(..)) && self.makes_all(&mut x) {
            self.lend_whole(&mut x, inner);
            return self.borrow(x);
        }

        x
    }

    /// Does each branch lend a value that it makes, or one that is copied?
    fn makes_all(&self, x: &mut Expr) -> bool {
        let ends = ends(x);
        let is_made = |end: &&mut Expr| match &end.kind {
            Kind::Ref(value) => !is_place(value) || self.is_copy(&value.ty),
            _ => is_left(end),
        };
        ends.iter().all(is_made) && !ends.iter().all(|end| is_left(end))
    }

    /// Each branch gives its value, and not a borrow of it.
    fn lend_whole(&self, x: &mut Expr, ty: &Ty) {
        for end in ends(x) {
            if let Kind::Ref(value) = &mut end.kind {
                let value = std::mem::replace(&mut **value, unit(&end.span));
                *end = value;
            }
        }

        fn typed(x: &mut Expr, ty: &Ty) {
            let is_left = is_left(x);

            match &mut x.kind {
                Kind::If(_, then, Some(other)) => [then, other].into_iter().for_each(|x| typed(x, ty)),
                Kind::Match(_, arms) => arms.iter_mut().for_each(|arm| typed(&mut arm.body, ty)),
                Kind::Block(_, Some(last)) => typed(last, ty),
                _ if is_left => {}
                _ => return,
            }

            x.ty = ty.clone();
        }
        typed(x, ty)
    }

    /// The `c` in `text.contains c` as a text, for as long as the call takes. The checker
    /// lets a character through only for such a method.
    fn char_as_text(&mut self, a: &Arg<'a>) -> Option<Expr> {
        let of = match a {
            Arg::Ast(e) => self.type_of(e),
            Arg::Core(x) => x.ty.clone(),
        };

        if *of.strip() != Ty::Char {
            return None;
        }

        let c = self.arg_as(a, &Ty::Char);
        let span = c.span.clone();
        Some(ex(Kind::Std("char.as_text", vec![c]), Ty::Str, &span))
    }
    /// `count text.words`: only the call says that these are borrows of texts.
    fn items_first(&mut self, a: &mut Arg<'a>, can_hold: bool) {
        let Arg::Ast(e) = a else { return };

        if !matches!(e.kind, ExprKind::Call(..) | ExprKind::Field(..)) || is_made_here(e) || super::empty::is_empty(e) {
            return;
        }

        let ty = self.type_of(e);
        let has_items = matches!(ty, Ty::Vector(_) | Ty::Option(_) | Ty::Map(..) | Ty::Tuple(_) | Ty::Result(..));

        if (has_items || can_hold) && !matches!(ty, Ty::Fn(..)) && !self.is_copy(&ty) {
            *a = Arg::Core(self.expr(e, None));
        }
    }

    /// What a `fun` takes, with the borrows that the value of its method has: the `T` of an
    /// `and_then` is a `&mut Node` if this is a `(&mut Node)?`.
    fn with_held(&mut self, mut given: Vec<Ty>, scheme: &check::Ty, held: &Subst) -> Vec<Ty> {
        let check::Ty::Fn(takes, _) = scheme else { return given };

        for (t, takes) in given.iter_mut().zip(takes) {
            let found = self.ty_with(&takes.ty, held);

            if *t == borrows::without_borrows(&found) {
                *t = found;
            }
        }

        given
    }

    /// `larger numbers.pop.unwrap 3`: beside a value, a `&mut` that isn't written is read.
    fn read_beside_values(&self, given: &[Option<Arg<'a>>], ps: &[check::FnParam], actual: &mut [Ty]) {
        let is_value = |t: &Ty| !matches!(t, Ty::Ref(_) | Ty::RefMut(_) | Ty::Error);
        let beside: Vec<&check::Ty> =
            ps.iter().zip(actual.iter()).filter(|(_, t)| is_value(t)).map(|(p, _)| &p.ty).collect();

        for ((a, p), t) in given.iter().zip(ps).zip(actual) {
            if matches!(t, Ty::RefMut(_)) && !a.as_ref().is_some_and(writes_mut) && beside.contains(&&p.ty) {
                *t = t.strip().clone();
            }
        }
    }

    /// The type of an argument for a `(x: T)`, which can hold a borrow.
    pub(super) fn lent_type(&mut self, a: &Arg<'a>) -> Ty {
        match a {
            Arg::Ast(e) if matches!(e.kind, ExprKind::Name(_) | ExprKind::Ref { mutable: false, .. }) => {
                self.held_type(e)
            }
            Arg::Core(Expr { kind: Kind::Local(n), ty, .. })
                if self.cx.vars[n].param.is_some() && !self.keeps_borrow(n) =>
            {
                ty.strip().clone()
            }
            // A name for a `&mut` to a number is a number.
            Arg::Core(Expr { kind: Kind::Local(_), ty: ty @ Ty::RefMut(_), .. }) => ty.strip().clone(),
            a => self.arg_type(a),
        }
    }

    /// An argument's type, with the borrows it holds.
    pub(super) fn arg_type(&mut self, a: &Arg<'a>) -> Ty {
        match a {
            Arg::Core(x) => x.ty.clone(),
            Arg::Ast(e) => {
                if is_made_here(e) {
                    return self.held_type(e);
                }

                // `&mut xs[0]`, where `xs` has borrows.
                if matches!(e.kind, ExprKind::Ref { mutable: true, .. }) {
                    if let Some(t) = self.tried(|l| Some(l.expr(e, None).ty)) {
                        return t;
                    }
                }

                let t = self.type_of(e);

                if matches!(t, Ty::Fn(..)) {
                    return self.kept_function(e, t);
                }

                // Only the value itself says what is in the brackets of a Rust type.
                if has_brackets(&t) {
                    return self.tried(|l| Some(l.expr(e, None).ty)).unwrap_or(t);
                }

                if matches!(t, Ty::Vector(_) | Ty::Option(_) | Ty::Map(..) | Ty::Tuple(_))
                    && matches!(e.kind, ExprKind::Name(_))
                {
                    return self.expr(e, None).ty;
                }

                t
            }
        }
    }

    /// `f args`, where `f` may be a function, a method, a variant or a
    /// function value. With no arguments this is also how a plain name or
    /// field is read. `site` is the expression whose type the
    /// checker recorded for the result; `hint` overrides it.
    pub(super) fn apply(
        &mut self,
        f: E<'a>,
        mut args: Args<'a>,
        hint: Option<Ty>,
        site: E<'a>,
        want: Option<&Ty>,
    ) -> Expr {
        let span = &site.span;

        let mut lent = None;

        for (i, (_, a)) in args.iter_mut().enumerate() {
            let Arg::Ast(e) = a else { continue };
            let Some(steps) = self.t.led.get(&e.span).copied() else { continue };
            let place = if lent.is_none() { self.led_in_rust(e, steps) } else { None };

            match place {
                Some(place) => lent = Some((i, place)),
                None => *a = Arg::Core(self.led_to(e, steps)),
            }
        }

        if let Some((i, place)) = lent.or_else(|| self.lent_from_rust(f, &args)) {
            let mut args = args;

            if is_part_of_vector(&place) {
                self.unsupported(&place.span, "a part of a list inside a Rust value as an argument");
                return unit(span);
            }

            let done = self.in_rust(place, None, |l, there| {
                args[i].1 = Arg::Core(l.borrow_mut(there));
                l.apply(f, args, hint, site, want)
            });
            let (Ok(x) | Err(x)) = done;

            if self.holds(&x.ty) {
                self.unsupported(span, "a call that returns a borrow of text or a list inside a Rust value");
            }

            return x;
        }

        let hint = hint.or_else(|| self.wanted(site, want));
        let result = |l: &mut Self| hint.clone().unwrap_or_else(|| l.type_of(site));
        // A variant by itself: `Some &a` holds a borrow.
        let is_whole = matches!(&site.kind, ExprKind::Call(called, _) if std::ptr::eq(&**called, f));
        let is_alone = want.is_none() && hint.is_none() && is_whole;
        let made = |l: &mut Self| if is_alone { l.held_type(site) } else { result(l) };

        match &f.kind {
            ExprKind::Name(n) => {
                match self.lookup(n) {
                    Some(Entry::Var(core)) => {
                        let x = self.new_there.get(&core).cloned().unwrap_or_else(|| self.local(&core, &f.span));
                        return if args.is_empty() { x } else { self.call_value(x, args, span) };
                    }
                    Some(Entry::Fn(lf)) => {
                        if args.is_empty() && !lf.def.params.is_empty() {
                            return self.function_value(f, want);
                        }

                        if gives_function(lf.def, &args) {
                            let made = self.apply(f, vec![], None, f, None);
                            return self.call_value(made, args, span);
                        }

                        let t = result(self);
                        return self.call_fn(lf.def, None, Some(&lf), None, args, Some(t), span);
                    }
                    Some(Entry::Const(c)) => {
                        let x = self.used_local_constant(n, &c, &f.span);
                        return if args.is_empty() { x } else { self.call_value(x, args, span) };
                    }
                    None => {}
                }

                if let Some(def) = self.t.free_fns.get(n).copied() {
                    if args.is_empty() && !def.params.is_empty() {
                        return self.function_value(f, want);
                    }

                    if gives_function(def, &args) {
                        let made = self.apply(f, vec![], None, f, None);
                        return self.call_value(made, args, span);
                    }

                    let t = result(self);
                    return self.call_fn(def, None, None, None, args, Some(t), span);
                }

                if let Some((ty, value)) = self.consts.get(n).copied() {
                    let x = self.used_constant(n, ty, value, &f.span);
                    return if args.is_empty() { x } else { self.call_value(x, args, span) };
                }

                match n.as_str() {
                    "Some" | "None" | "Ok" | "Err" => {
                        let t = made(self);
                        self.variant(n, f, args, t, want, span)
                    }
                    "print" | "eprint" if !args.is_empty() => {
                        let name = if n == "print" { "print" } else { "eprint" };

                        self.check_borrow(&args[0].1);
                        let x = self.arg(&args[0].1, None);
                        let x = self.displayed(x);
                        ex(Kind::Std(name, vec![x]), Ty::Unit, span)
                    }
                    "drop" if !args.is_empty() => {
                        let x = self.dropped(&args[0].1);
                        ex(Kind::Std("drop", vec![x]), Ty::Unit, span)
                    }
                    "replace" if !args.is_empty() => self.replace(&args, span),
                    "assert" if !args.is_empty() => {
                        let x = self.arg(&args[0].1, Some(&Ty::Bool));
                        let x = self.own_as(x, &Ty::Bool);
                        ex(Kind::Std("assert", vec![x]), Ty::Unit, span)
                    }
                    "within" | "join" | "join_all" | "try_join" | "race" if !args.is_empty() => {
                        let t = result(self);
                        self.together(n, args, t, span)
                    }
                    _ => self.function_value(f, want),
                }
            }
            ExprKind::Variant(n) => {
                let t = made(self);
                self.variant(n, f, args, t, want, span)
            }
            ExprKind::Field(base, name) => {
                let name = &self.t.versions.get(&f.span).unwrap_or(name).clone();

                if let ExprKind::Name(tn) = &base.kind {
                    let of = self.t.asked.get(&base.span).cloned().map(|of| self.ty(&of));

                    if let Some(of) = of.clone().filter(|_| tn != "Self") {
                        let t = result(self);
                        return self.function_of(of, name, f, args, t, want, span);
                    }

                    let known = self.structs.contains_key(tn)
                        || self.enums.contains_key(tn)
                        || crate::prelude::is_builtin_type(tn)
                        || tn == "Self";
                    let is_unit_method = tn.starts_with("Rust.")
                        && self.crates.fns.get(tn).is_some_and(|fs| fs.iter().any(|f| f.is_value))
                        && self.method_of(tn, name).is_some_and(|def| def.receiver.is_some());
                    if self.lookup(tn).is_none() && known && !is_unit_method {
                        let tn = if tn == "Self" { self.cx.self_name.clone().unwrap_or_default() } else { tn.clone() };
                        let t = if self.has_variant(&tn, name) { made(self) } else { result(self) };
                        return self.associated((&tn, of), name, f, args, t, want, span);
                    }
                }

                let recv = self.receiver(base, name);
                self.member(recv, name, f, args, hint, site, want)
            }
            ExprKind::Closure { params, body, .. } if !args.is_empty() => {
                // `x |> fun y -> …`: bind the arguments, then the body.
                let t = result(self);
                let mut args = args;

                if let [(_, a)] = args.as_mut_slice() {
                    // `x |> .iter` on a Rust value: a name for `x` would end
                    // what the result borrows from too soon.
                    let x = self.arg(a, None);
                    // And the steps of a chain have to follow each other, or give the items
                    // of `x` away.
                    let is_lazy = matches!(x.ty.strip(), Ty::Lazy(_));
                    let is_new = !is_place(&x) || is_lazy || self.last_steps.contains(&body.span);
                    let of_rust = is_rust(x.ty.strip());

                    if let (true, Some((f, name, rest))) = (is_new || of_rust, section(params, body)) {
                        let rest = rest.iter().map(|a| (a.label.clone(), Arg::Ast(&a.value))).collect();
                        let name = self.t.versions.get(&f.span).cloned().unwrap_or(name.into());
                        return self.member(x, &name, f, rest, Some(t), body, want);
                    }

                    // `x |> .a.b` is `x.a.b`: a name for `x` would end the borrows in it, too.
                    // The items of a list go one by one through what follows, name or not.
                    let has_steps =
                        matches!(x.ty.strip(), Ty::Vector(_) | Ty::Range(_)) || self.is_own_chain(&x, params, body);

                    if (is_new || has_steps) && is_method_step(params) {
                        return self.scoped(|l| {
                            let Pat::Bind(name, ..) = l.pat(&params[0], &x.ty) else { unreachable!("a name") };
                            l.new_there.insert(name.clone(), x);
                            let done = l.expr(body, want.or(Some(&t)));
                            // Another function can have the same name.
                            l.new_there.remove(&name);
                            done
                        });
                    }

                    *a = Arg::Core(x);
                }

                // `x |> .m a` means `x.m a` (no closure): a `try` in `a` is
                // the function's, as is one in the arguments of a closure.
                let is_closure = !is_method_step(params);
                self.scoped(|l| {
                    let mut stmts = Vec::new();

                    for (p, (_, a)) in params.iter().zip(&args) {
                        let x = l.arg(a, None);
                        let value = l.borrow_place(x);
                        let pat = l.pat(p, &value.ty.clone());

                        if let (Pat::Bind(name, ..), false) = (&pat, is_closure) {
                            l.piped.insert(name.clone(), value.span.clone());
                        }

                        stmts.push(Stmt::Let { pat, value, else_: None });
                    }

                    let b = l.called_at_once(&t, is_closure, span, |l| {
                        let b = l.expr(body, Some(&t));
                        l.take(b)
                    });
                    let t = b.ty.clone();
                    ex(Kind::Block(stmts, Some(bx(b))), t, span)
                })
            }
            ExprKind::Function(arms) if !args.is_empty() => {
                let t = result(self);
                let x = self.arg(&args[0].1, None);
                let x = self.borrow_place(x);
                self.called_at_once(&t, true, span, |l| l.arms(x, false, arms, &t, span))
            }
            _ => {
                if let Some((def, first)) = self.gives_rust_function(f, &args) {
                    let t = result(self);
                    let all = first.iter().map(|a| (a.label.clone(), Arg::Ast(&a.value))).chain(args).collect();
                    return self.call_rust(def, None, None, all, Some(t), None, span);
                }

                let x = self.expr(f, None);

                if args.is_empty() {
                    x
                } else {
                    self.call_value(x, args, span)
                }
            }
        }
    }

    /// The `tag " x "` of `(tag " x ") text`, as the function that gets both, and its own arguments.
    fn gives_rust_function(&self, f: E<'a>, args: &Args<'a>) -> Option<(&'a FnDef, &'a [ast::Arg])> {
        let ExprKind::Call(called, first) = &f.kind else { return None };
        let ExprKind::Name(name) = &called.kind else { return None };

        if self.lookup(name).is_some() {
            return None;
        }

        let def = *self.t.free_fns.get(&twice_name(&self.t.free_fns.get(name)?.name))?;
        (first.len() + args.len() == def.params.len()).then_some((def, first))
    }

    /// Is this `bag |> .map f`, for a type with an `iter` and no `map` of its own?
    fn is_own_chain(&self, x: &Expr, params: &[APat], body: &ast::Expr) -> bool {
        let (Ty::Named(of, _), [APat { kind: PatKind::Bind { name: it, .. }, .. }]) = (x.ty.strip(), params) else {
            return false;
        };

        !is_rust(x.ty.strip())
            && self.method_of(of, "iter").is_some()
            && first_method(body, it).is_some_and(|name| self.method_of(of, name).is_none())
    }

    /// The body of a closure that is called at once, which gives a `t`. It is
    /// no closure in Rust, so a `return` in it needs a block to leave.
    fn called_at_once(&mut self, t: &Ty, is_closure: bool, span: &Span, body: impl FnOnce(&mut Self) -> Expr) -> Expr {
        if !is_closure {
            return self.scoped(body);
        }

        self.cx.ret.push(t.clone());
        let mut b = self.scoped(body);
        self.cx.ret.pop();

        if !returns(&mut b) {
            return b;
        }

        let b = self.own_as(b, t);
        ex(Kind::Inline(bx(b)), t.clone(), span)
    }

    pub(super) fn call_value(&mut self, f: Expr, args: Args<'a>, span: &Span) -> Expr {
        let f = if self.is_changing_stored(f.ty.strip()) { self.borrow_mut(f) } else { f };

        let signature = match f.ty.strip() {
            Ty::Stored(t) => &**t,
            t => t,
        };

        let Ty::Fn(ps, ret) = signature.clone() else {
            self.unsupported(span, "this call");
            return unit(span);
        };
        self.check_given_mut(&f, &args, &ps);
        let xs = args.iter().zip(&ps).map(|((_, a), p)| self.arg_as(a, p)).collect();
        ex(Kind::CallValue(bx(deref_all(f)), xs), *ret, span)
    }

    pub(super) fn variant(
        &mut self,
        name: &str,
        f: E<'a>,
        args: Args<'a>,
        ty: Ty,
        want: Option<&Ty>,
        span: &Span,
    ) -> Expr {
        if let Ty::Fn(..) = ty {
            return self.function_value(f, want);
        }

        // `Some x` where the context wants borrowed contents.
        let ty = match want {
            Some(w @ (Ty::Option(_) | Ty::Result(..))) if std::mem::discriminant(w) == std::mem::discriminant(&ty) => {
                w.clone()
            }
            _ => ty,
        };

        let Some(v) = self.variants(&ty).into_iter().find(|v| v.name == name) else {
            self.unsupported(span, "this variant");
            return unit(span);
        };

        if is_rust(&ty) {
            return self.rust_variant(name, args, ty, span);
        }

        let xs = args.iter().zip(&v.fields).map(|((_, a), f)| match a {
            Arg::Ast(e) => self.put(e, &f.ty, Inside::Field(&ty, name, &f.name)),
            a => self.arg_as(a, &f.ty),
        });
        let xs = xs.collect();

        if matches!(ty, Ty::Named(..)) {
            self.can_be_kept(&ty, span);
        }

        ex(Kind::Variant(name.to_string(), xs), ty, span)
    }

    /// A function type has no place for labels, so a function with labels
    /// can only be called by its name.
    fn labelled_value(&mut self, def: &FnDef, is_free: bool, span: &Span) {
        let message = format!("`{}` has labelled parameters, so it can't be passed as a value", def.name);
        let names: Vec<String> = def.params.iter().map(|p| crate::print::pat(&p.pat)).collect();
        let passed = def.params.iter().zip(&names).map(|(p, name)| match &p.label {
            Some(l) => format!("~{l}"),
            None => name.clone(),
        });
        let passed: Vec<String> = passed.collect();

        let help = if is_free {
            let (names, passed) = (names.join(" "), passed.join(" "));
            format!("pass a closure that calls it, as in `fun {names} -> {} {passed}`", def.name)
        } else {
            "pass a closure that calls it and names the labels".to_string()
        };

        self.error("type-mismatch", span, message).help = Some(help);
    }

    /// The errors about an argument say which parameter it is for.
    fn note_given(&mut self, before: usize, end: usize, function: &str, param: usize) {
        if let [e] = &mut self.notes.errors[before..] {
            if matches!(e.code, "move-out-of-borrow" | "use-after-move") && e.span.end == end && e.given_to.is_none() {
                e.given_to = Some(GivenTo { function: function.into(), param, reads: None });
            }
        }
    }

    /// The same for an argument that the function changes.
    fn note_changed(&mut self, before: usize, function: &str, param: usize) {
        let lacks_mut = |e: &&mut CheckError| matches!(e.code, "missing-mut-borrow" | "not-mutable");

        for e in self.notes.errors[before..].iter_mut().filter(lacks_mut).filter(|e| e.given_to.is_none()) {
            e.given_to = Some(GivenTo { function: function.into(), param, reads: None });
        }
    }

    /// Call a function written in Nozomi.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn call_fn(
        &mut self,
        def: &'a FnDef,
        of: Option<Owner>,
        local: Option<&LocalFn<'a>>,
        recv: Option<Expr>,
        args: Args<'a>,
        hint: Option<Ty>,
        span: &Span,
    ) -> Expr {
        if crate::rust_crates::is_foreign(def) {
            return self.call_rust(def, of, recv, args, hint, None, span);
        }

        let is_value = self.value_of.is_some_and(|v| v.span == *span);

        if is_value && def.params.iter().any(|p| p.label.is_some()) {
            self.labelled_value(def, of.is_none() && recv.is_none(), span);
            return unit(span);
        }

        // Match arguments to parameters.
        let mut positional = args.iter().filter(|a| a.0.is_none()).map(|a| &a.1);
        let mut given: Vec<Option<Arg<'a>>> = def
            .params
            .iter()
            .map(|p| match &p.label {
                None => positional.next().cloned(),
                Some(l) => args.iter().find(|a| a.0.as_ref() == Some(l)).map(|a| a.1.clone()),
            })
            .collect();

        // `text.split_once c`
        if let ([Some(a)], [ast::Param { ty: Some(t), .. }]) = (given.as_mut_slice(), def.params.as_slice()) {
            if let Some(text) = t.is_lent_text().then(|| self.char_as_text(a)).flatten() {
                *a = Arg::Core(text);
            }
        }

        let sig = self.signature(def);
        let check::Ty::Fn(ps, _) = &sig else { unreachable!() };
        let can_hold = |i: usize| can_hold(def, ps, i);
        let is_promised = self.t.promised.contains_key(&(def as *const _));

        for (i, a) in given.iter_mut().enumerate() {
            a.iter_mut().for_each(|a| self.items_first(a, can_hold(i)));

            if let (Some(Arg::Ast(e)), true) = (&a, can_hold(i)) {
                if let Some(x) = self.mut_given(e) {
                    *a = Some(Arg::Core(x));
                }
            }
        }

        let mut actual = Vec::new();
        let mut held = Subst::default();

        if let Some(r) = &recv {
            actual.push(r.ty.strip().clone());
            self.learn(&ps[0].ty, &r.ty, &mut held);
        }

        let first = actual.len();
        let is_mut = |a: &Arg| matches!(a, Arg::Ast(e) if matches!(e.kind, ExprKind::Ref { mutable: true, .. }));

        for (i, g) in given.iter().enumerate() {
            let is_chain = matches!(&ps[first + i].ty, check::Ty::Con(n, _) if n == ast::LAZY);

            let ty = match g {
                Some(a) if is_chain => self.chain_type(a),
                Some(a) => match (self.arg_type(a), &def.params[i].ty) {
                    (Ty::Fn(takes, ret), Some(Type::Fn { params, ret: written }))
                        if mentions(written, &def.generics) =>
                    {
                        let takes = self.with_held(takes, &ps[first + i].ty, &held);
                        let takes: Vec<Ty> = params.iter().zip(takes).map(|(t, p)| self.with_borrows(t, p)).collect();
                        let ret = self.held_result(a, &takes, &ret);
                        Ty::Fn(takes, bx(ret))
                    }
                    // Used as a value, `let add mut x` would change only a copy.
                    (t @ Ty::RefMut(_), None) if matches!(a, Arg::Core(_)) && is_mut_name(&def.params[i].pat) => t,
                    // Without a type, only what is written says that this is no copy.
                    (t @ Ty::RefMut(_), None) if !writes_mut(a) || is_promised => t.strip().clone(),
                    // `&mut xs[0]` of borrows: the parameter is for the value.
                    (Ty::RefMut(t), None) if matches!(*t, Ty::Ref(_)) => t.strip().clone(),
                    (Ty::RefMut(t), None) => Ty::RefMut(bx(t.strip().clone())),
                    // This `&mut` was refused already.
                    (t, None) if is_mut(a) && !is_promised && !matches!(t, Ty::RefMut(_)) => Ty::RefMut(bx(t)),
                    (t, _) if !can_hold(i) => t,
                    _ => self.lent_type(a),
                },
                None => {
                    // A default: its type is the parameter's.
                    self.ty_with(&ps[first + i].ty, &Subst::default())
                }
            };

            // Another argument says it too: `then_in (&mut root) .first`.
            match &ty {
                Ty::Ref(_) | Ty::Fn(..) => {}
                Ty::RefMut(_) if !can_hold(i) => {}
                ty => self.learn_inside(&ps[first + i].ty, ty, &mut held),
            }

            actual.push(ty);
        }

        if let ([list, function], Some(Some(key))) = (actual.as_slice(), given.first()) {
            self.check_groups(def, list, key, function);
        }

        self.read_beside_values(&given, &ps[first..], &mut actual[first..]);

        // `size (if first then &a else &b)` has a borrow to give on, and needs no value.
        let is_chosen =
            |a: &Option<Arg>, t: &Ty| matches!(a, Some(Arg::Ast(e)) if has_branches(e)) && matches!(t, Ty::Ref(_));
        let chosen: Vec<Option<Ty>> =
            given.iter().zip(&actual[first..]).map(|(a, t)| is_chosen(a, t).then(|| t.clone())).collect();

        let captures: Vec<String> = local.map(|l| l.captures.iter().map(|c| c.1.clone()).collect()).unwrap_or_default();

        for c in &captures {
            actual.push(self.captured(c));
        }

        let (name, params, ret) = self.instance(def, of, local, actual, hint.as_ref());
        let instance = self.notes.asked.last().expect("it was asked for").0.clone();
        let around = self.giving.take();
        let are_lent: Vec<bool> = params.iter().map(|t| matches!(t, Ty::Ref(_))).collect();
        let mut tys = params.into_iter();
        let mut out = Vec::new();

        if let Some(r) = recv {
            let t = tys.next().unwrap();
            let errors = self.notes.errors.len();
            self.giving = Some(Giving { to: instance.clone(), param: 0, place: r.span.clone() });
            out.push(match t {
                Ty::RefMut(_) => {
                    let x = self.borrow_mut(r);
                    self.note_changed(errors, &name, 0);
                    x
                }
                t => {
                    let end = r.span.end;
                    let x = self.own_as(r, &t);
                    self.note_given(errors, end, &name, 0);
                    x
                }
            });
        }

        for (i, (g, p)) in given.iter().zip(&def.params).enumerate() {
            let t = tys.next().unwrap();
            let errors = self.notes.errors.len();
            let place = g.as_ref().map(|a| match a {
                Arg::Ast(ast::Expr { kind: ExprKind::Ref { expr, .. }, .. }) => expr.span.clone(),
                Arg::Ast(e) => e.span.clone(),
                Arg::Core(x) => x.span.clone(),
            });
            self.giving = place.map(|place| Giving { to: instance.clone(), param: first + i, place });
            let is_changed = matches!(t, Ty::RefMut(_));

            if let (Some(a), false) = (g, can_hold(i)) {
                if matches!(t, Ty::Ref(_)) || self.is_copy(&t) {
                    self.check_borrow(a);
                }
            }

            out.push(match g {
                Some(a) if matches!(t, Ty::RefMut(_)) => {
                    let x = self.arg(a, borrow_there(&t).map(|_| &t));

                    if matches!(x.ty, Ty::Ref(_)) && self.t.led.contains_key(&x.span) {
                        self.needs_mut(&x.span, &def.name, Fix::insert(Applies::Maybe, x.span.start, "&mut "));
                        out.push(ex(Kind::Todo, t, &x.span));
                        continue;
                    }

                    // An `(x: T)` takes a `&mut` that is there already.
                    let is_given = can_hold(i) && matches!(x.ty, Ty::RefMut(_));
                    let errors = self.notes.errors.len();
                    // The borrow that a `&mut &String` needs is there, and only the `&mut` isn't.
                    let has_borrow = borrow_there(&t).is_some_and(|lent| x.ty == *lent || x.ty == t);
                    let is_value = self.value_of.is_some_and(|f| f.span == x.span);
                    let lacks_mut = !is_given && has_borrow && !is_value && is_place(&x);

                    if lacks_mut {
                        self.needs_mut(&x.span, &def.name, Fix::insert(Applies::Machine, x.span.start, "&mut "));
                    }

                    let is_said = is_given || !lacks_mut && self.said_mut(&x, &def.name);
                    let x = if is_said { self.own_as(x, &t) } else { x };

                    let missing = self.notes.errors[errors..].iter_mut().find(|e| e.code == "missing-mut-borrow");

                    let has_same = |(j, a): (usize, &Option<Arg>)| {
                        j != i && ps[first + j].ty == ps[first + i].ty && a.as_ref().is_some_and(writes_mut)
                    };
                    let is_beside = can_hold(i) || p.ty.is_none() && given.iter().enumerate().any(has_same);

                    // `add numbers &mut all` for `add &mut all numbers`
                    let is_only_read =
                        |(j, a): (usize, &Option<Arg>)| are_lent[first + j] && a.as_ref().is_some_and(writes_mut);
                    let is_swapped = def.receiver.is_none() && given.iter().enumerate().any(is_only_read);

                    match missing {
                        Some(e) if is_swapped => {
                            e.help = Some("the `&mut` of this call is before an argument that is only read".into());
                            e.fix = None;
                        }
                        Some(e) if is_beside && def.receiver.is_none() => {
                            e.message = format!("another argument of `{}` is a `&mut`, and this one isn't", def.name);
                        }
                        _ => {}
                    }

                    self.same_borrows(x, &t)
                }
                Some(a) => match &t {
                    Ty::Ptr(of, _) if matches!(**of, Ty::Fn(..)) => self.callback(a, of, p.ty.as_ref(), span),
                    Ty::Ref(inner) => {
                        let want = chosen[i].as_ref().unwrap_or(inner);
                        let x = self.arg_to_lend(a, Some(want));
                        let x = self.fitted(x, want);

                        // The key of a `Map<&mut String, u32>` stays a `&mut`.
                        if matches!(**inner, Ty::RefMut(_)) && matches!(x.ty, Ty::Ref(_) | Ty::RefMut(_)) {
                            let is_lent = x.ty == t;
                            let span = x.span.clone();
                            out.push(if is_lent { self.take(x) } else { ex(Kind::Ref(bx(x)), t, &span) });
                            continue;
                        }

                        // A function by its name, where one in a value is lent.
                        let x = match &**inner {
                            Ty::Stored(of) if matches!(&x.ty, Ty::Ref(f) if f == of) => match &**of {
                                Ty::Fn(ps, ret) => self.calling(x, of, ps, ret),
                                _ => x,
                            },
                            _ => x,
                        };
                        let is_plain = matches!(&**inner, Ty::Stored(of) if x.ty == **of);
                        let x = if is_plain { self.own_as(x, inner) } else { x };

                        let mut x = self.borrow(x);

                        if matches!(x.ty.strip(), Ty::Stored(sig) if sig == inner) {
                            x.ty = t.clone();
                        }

                        self.same_borrows(x, &t)
                    }
                    t => self.arg_as(a, t),
                },
                None => {
                    let d = p.default.as_ref().expect("the checker requires it");
                    let scopes = std::mem::replace(&mut self.cx.scopes, vec![HashMap::new()]);
                    let x = self.expr(d, Some(t.strip()));
                    let x = self.own_as(x, &t);
                    self.cx.scopes = scopes;
                    x
                }
            });

            if is_changed {
                self.note_changed(errors, &name, first + i);
            }

            // Without a `&` that is written here, the value is right.
            let has_sign = |a: &Arg| matches!(a, Arg::Ast(e) if matches!(e.kind, ExprKind::Ref { .. }));

            if let Some(a) = g.as_ref().filter(|a| !has_sign(a)) {
                let end = if let Arg::Ast(e) = a { e.span.end } else { out[first + i].span.end };
                self.note_given(errors, end, &name, first + i);
            }
        }

        self.giving = around;

        for c in &captures {
            let x = self.local(c, span);
            let t = tys.next().unwrap();
            out.push(match t {
                Ty::RefMut(to) => self.borrow_mut_to(x, &to),
                t => self.own_as(x, &t),
            });
        }

        ex(Kind::Call(name, out), ret, span)
    }

    /// `T.name args`, where `T` is `of` here.
    #[allow(clippy::too_many_arguments)]
    fn function_of(
        &mut self,
        of: Ty,
        name: &str,
        f: E<'a>,
        args: Args<'a>,
        ty: Ty,
        want: Option<&Ty>,
        span: &Span,
    ) -> Expr {
        if let Ty::Tuple(parts) = &of {
            let parts = parts.iter().map(|t| self.function_of(t.clone(), name, f, vec![], t.clone(), None, span));
            return ex(Kind::Tuple(parts.collect()), of.clone(), span);
        }

        let tn = if let Ty::Named(n, _) = &of { n.clone() } else { builtin_name(&of).unwrap_or("()").to_string() };
        self.associated((&tn, Some(of)), name, f, args, ty, want, span)
    }

    /// The type with this name, if it has no type parameters.
    fn simple(&mut self, name: &str) -> Option<Ty> {
        let of_struct = self.structs.get(name).map(|s| &s.generics);
        let is_plain = of_struct.or(self.enums.get(name).map(|e| &e.generics)).is_some_and(|g| g.is_empty());
        (is_plain || INTS.contains(&name) || matches!(name, "f32" | "f64" | "bool" | "char" | "String"))
            .then(|| self.named(name, vec![]))
    }

    /// `Type.name args`
    #[allow(clippy::too_many_arguments)]
    pub(super) fn associated(
        &mut self,
        (tn, of): (&str, Option<Ty>),
        name: &str,
        f: E<'a>,
        mut args: Args<'a>,
        ty: Ty,
        want: Option<&Ty>,
        span: &Span,
    ) -> Expr {
        if let Some(def) = self.method_of(tn, name) {
            if args.is_empty() && (!def.params.is_empty() || def.receiver.is_some()) {
                return self.function_value(f, want);
            }

            if def.receiver.is_none() && gives_function(def, &args) {
                let given = self.type_of(f);
                let made = self.associated((tn, of), name, f, vec![], given, None, &f.span);
                return self.call_value(made, args, span);
            }

            let recv = if def.receiver.is_some() { Some(self.arg(&args.remove(0).1, None)) } else { None };
            let owner = Owner { name: tn.to_string(), ty: of.or_else(|| self.simple(tn)) };

            if crate::rust_crates::is_foreign(def) {
                return self.call_rust(def, Some(owner), recv, args, Some(ty), want, span);
            }

            return self.call_fn(def, Some(owner), None, recv, args, Some(ty), span);
        }

        if self.enums.get(tn).is_some_and(|e| e.variants.iter().any(|v| v.name == name)) {
            return self.variant(name, f, args, ty, want, span);
        }

        if name == "default" {
            return ex(Kind::Std("default", vec![]), ty, span);
        }

        let int = INTS.contains(&tn);
        let float = matches!(tn, "f32" | "f64");
        let std = |kind| ex(kind, ty.clone(), span);

        match (tn, name) {
            ("Vector", "new") => return std(Kind::Vector(vec![])),
            ("Map", "new") => return self.core_map("new", vec![], ty, span),
            ("String", "new") => return std(Kind::Str(String::new())),
            ("Ptr", "null_mut") => return std(Kind::Std("ptr.null_mut", vec![])),
            ("Ptr", "null") => return std(Kind::Std("ptr.null", vec![])),
            ("Intrinsics", "now") => return std(Kind::Std("time.now", vec![])),
            ("Intrinsics", "unix_millis") => return std(Kind::Std("time.unix_millis", vec![])),
            ("Intrinsics", "entropy") => return std(Kind::Std("entropy", vec![])),
            ("Intrinsics", "rare") => return std(Kind::Std("rare", vec![])),
            ("Intrinsics", "test_given") => return std(Kind::Std("test.given", vec![])),
            ("Intrinsics", "turn") => return std(Kind::Std("turn", vec![])),
            ("Task", "cores") => return std(Kind::Std("cores", vec![])),
            ("Intrinsics", "lock_new") => return std(Kind::Std("lock.new", vec![])),
            ("Intrinsics", "waiters_new") => return std(Kind::Std("waiters.new", vec![])),
            ("Intrinsics", "core_waiter") => return std(Kind::Std("core.waiter", vec![])),
            ("Intrinsics", "net_problem") => return std(Kind::Std("net.problem", vec![])),
            ("Intrinsics", "net_asked_to_stop") => return std(Kind::Std("net.asked_to_stop", vec![])),
            ("Intrinsics", "net_message") => return std(Kind::Std("net.message", vec![])),
            ("Intrinsics", "env_vars") => return std(Kind::Std("env.vars", vec![])),
            ("Intrinsics", "env_current_dir") => return std(Kind::Std("env.current_dir", vec![])),
            ("Intrinsics", "env_args") => return std(Kind::Std("env.args", vec![])),
            ("Io", "read_line") => return std(Kind::Std("io.read_line", vec![])),
            ("Io", "read_all") => return std(Kind::Std("io.read_all", vec![])),
            (_, "MAX") if int || float => return std(Kind::Limit("MAX")),
            (_, "MIN") if int || float => return std(Kind::Limit("MIN")),
            (_, "INFINITY") if float => return std(Kind::Limit("INFINITY")),
            (_, "PI") if float => return std(Kind::Limit("PI")),
            _ => {}
        }

        if args.is_empty() {
            return self.function_value(f, want);
        }

        let usize_ = Ty::Int("usize");

        match (tn, name) {
            ("Ptr", "from_mut" | "from_ref") => {
                let x = self.arg(&args[0].1, None);

                if let ("from_mut", Ty::Ptr(to, _)) = (name, &ty) {
                    let x = self.borrow_mut_to(x, to);
                    std(Kind::Std("ptr.from_mut", vec![x]))
                } else {
                    let x = self.borrow(x);
                    std(Kind::Std("ptr.from_ref", vec![x]))
                }
            }
            ("Task", "scope") => self.task_scope(&args[0].1, ty, span),
            ("Intrinsics", "sleep") => {
                let nanos = self.arg_as(&args[0].1, &Ty::Int("u64"));
                std(Kind::Std("time.sleep", vec![nanos]))
            }
            ("Intrinsics" | SELECT, _) if let Some(call) = runtime_call(name) => {
                let mut given: Vec<Expr> = args.iter().map(|a| self.arg(&a.1, None)).collect();

                if tn == SELECT {
                    given = given.into_iter().zip(&args).map(|(x, a)| self.event(x, &a.1)).collect();
                }

                let ty = if tn == SELECT { first_of(&given) } else { ty.clone() };
                let as_needed = |x: Expr| match x.ty.strip().clone() {
                    pointer @ Ty::Ptr(..) => self.own_as(x, &pointer),
                    Ty::Bool | Ty::Int(_) => self.take(x),
                    future @ Ty::Future(_) => self.own_as(x, &future),
                    _ if fills_buffer(call) => self.borrow_mut(x),
                    _ => self.borrow(x),
                };
                ex(Kind::Std(call, given.into_iter().map(as_needed).collect()), ty, span)
            }
            ("Io", "write_bytes") => {
                let bytes = self.lent_arg(&args[0].1, &Ty::Vector(bx(Ty::Int("u8"))).by_ref());
                std(Kind::Std("io.write_bytes", vec![bytes]))
            }
            ("String", "with_capacity") => {
                let n = self.arg_as(&args[0].1, &usize_);
                self.core_string("with_capacity", vec![n], ty, span)
            }
            ("String", "from_utf8") => {
                let bytes = self.arg(&args[0].1, None);
                std(Kind::Std("string.from_utf8", vec![self.borrow(bytes)]))
            }
            ("Intrinsics", "alloc") => {
                let n = self.arg_as(&args[0].1, &usize_);
                std(Kind::Std("alloc", vec![n]))
            }
            ("Intrinsics", "alloc_filled") => {
                let Ty::Ptr(t, _) = &ty else { return unit(span) };
                let (n, x) = (self.arg_as(&args[0].1, &usize_), self.arg_as(&args[1].1, t));
                std(Kind::Std("alloc_filled", vec![n, x]))
            }
            ("Intrinsics", "fills_page") => {
                let item = self.arg(&args[0].1, None);
                let (item, n) = (self.borrow(item), self.arg_as(&args[1].1, &usize_));
                std(Kind::Std("fills_page", vec![item, n]))
            }
            ("Intrinsics", "debug_check") => {
                let ok = self.scalar(match &args[0].1 {
                    Arg::Ast(e) => e,
                    _ => return unit(span),
                });
                std(Kind::Std("debug_check", vec![ok]))
            }
            ("Intrinsics", "refuse") => {
                let why = self.arg(&args[0].1, None);
                let name = self.cx.key.as_ref().and_then(|key| self.names.get(key));
                self.refusing.extend(name.cloned());
                std(Kind::Std("refuse", vec![self.borrow(why)]))
            }
            ("Intrinsics", "test_note") => {
                let text = self.arg(&args[0].1, None);
                std(Kind::Std("test.note", vec![self.borrow(text)]))
            }
            ("Intrinsics", "test_record") => {
                let value = self.arg(&args[0].1, None);
                let expected = self.arg(&args[1].1, None);
                let name = self.cx.key.as_ref().and_then(|key| self.names.get(key));
                self.refusing.extend(name.cloned());
                std(Kind::Std("test.record", vec![self.borrow(value), self.borrow(expected)]))
            }
            ("Intrinsics", "free") => {
                let p = self.arg(&args[0].1, None);
                let t = p.ty.strip().clone();
                let (p, n) = (self.own_as(p, &t), self.arg_as(&args[1].1, &usize_));
                std(Kind::Std("free", vec![p, n]))
            }
            ("Intrinsics", "resize") => {
                let p = self.arg(&args[0].1, None);
                let t = p.ty.strip().clone();
                let p = self.own_as(p, &t);
                let (old, new) = (self.arg_as(&args[1].1, &usize_), self.arg_as(&args[2].1, &usize_));
                std(Kind::Std("resize", vec![p, old, new]))
            }
            ("Intrinsics", "replace") => self.replace(&args, span),
            ("Intrinsics", "cast") => {
                let p = self.arg(&args[0].1, None);
                let t = p.ty.strip().clone();
                let p = self.own_as(p, &t);
                std(Kind::Std("ptr.cast", vec![p]))
            }
            // Leaves a Vector or a Map no more room than it needs.
            ("Intrinsics", "fit") => {
                let list = self.arg(&args[0].1, None);

                match list.ty.strip() {
                    Ty::Map(..) => self.core_map("fit", vec![list], ty, span),
                    _ => self.core_vector("fit", vec![list], ty, span),
                }
            }
            // For a Heap: they move an item to where it belongs.
            ("Intrinsics", "rise") => {
                let (items, start) = (self.arg(&args[0].1, None), self.arg_as(&args[1].1, &usize_));
                self.core_vector("rise", vec![items, start], ty, span)
            }
            ("Intrinsics", "sink") => {
                let items = self.arg(&args[0].1, None);
                self.core_vector("sink", vec![items], ty, span)
            }
            ("Intrinsics", "hash") => {
                let key = self.arg(&args[0].1, None);
                let (key, seed) = (self.borrow(key), self.arg_as(&args[1].1, &Ty::Int("u64")));
                std(Kind::Std("hash", vec![key, seed]))
            }
            ("Intrinsics", "c_start") => {
                let items = self.arg(&args[0].1, None);
                std(Kind::Std("c.start", vec![self.borrow(items)]))
            }
            ("Intrinsics", "c_start_mut") => {
                let items = self.arg(&args[0].1, None);
                std(Kind::Std("c.start_mut", vec![self.borrow_mut(items)]))
            }
            ("Intrinsics", "c_list") => {
                let start = self.arg(&args[0].1, None);
                let t = start.ty.strip().clone();
                let (start, count) = (self.own_as(start, &t), self.arg_as(&args[1].1, &usize_));
                ex(Kind::Std("c.list", vec![start, count]), ty.strip().clone().by_ref(), span)
            }
            ("Intrinsics", "eight_bytes") => {
                let bytes = self.arg(&args[0].1, None);
                let (bytes, at) = (self.borrow(bytes), self.arg_as(&args[1].1, &usize_));
                std(Kind::Std("eight_bytes", vec![bytes, at]))
            }
            // Room for this many entries, in a Map that has none.
            ("Intrinsics", "room_for") => {
                let (map, count) = (self.arg(&args[0].1, None), self.arg_as(&args[1].1, &usize_));
                self.core_map("room_for", vec![map, count], ty, span)
            }
            ("Intrinsics", "part_of") => {
                let text = self.arg(&args[0].1, None);
                let ends = [&args[1].1, &args[2].1].map(|end| self.arg_as(end, &usize_));
                let text = self.borrow(text);
                let ty = text.ty.clone();
                ex(Kind::Std("string.part_of", [vec![text], ends.to_vec()].concat()), ty, span)
            }
            // Any whole number as a `u128`, and 0 for one below zero.
            ("Intrinsics", "limit_of") => {
                let x = self.arg(&args[0].1, None);
                let t = x.ty.strip().clone();
                let x = self.own_as(x, &t);
                let x = ex(Kind::Std("int.max", vec![x, ex(Kind::Int(0.into()), t.clone(), span)]), t, span);
                std(Kind::Std("int.truncate_from", vec![x]))
            }
            // And back, for a number that is below such a limit.
            ("Intrinsics", "below_limit") => {
                let x = self.arg_as(&args[0].1, &Ty::Int("u128"));
                std(Kind::Std("int.truncate_from", vec![x]))
            }
            ("Intrinsics", "trailing_zeros") => {
                let x = self.arg_as(&args[0].1, &Ty::Int("u64"));
                std(Kind::Std("trailing_zeros", vec![x]))
            }
            ("Intrinsics", "nearest") => {
                let (digits, decimals) = (self.arg_as(&args[0].1, &Ty::Int("u64")), self.arg_as(&args[1].1, &usize_));
                std(Kind::Std("nearest", vec![digits, decimals]))
            }
            (_, "all") if let Ty::Lanes(of, _) = ty => {
                let of = self.named(of, vec![]);
                let x = self.arg_as(&args[0].1, &of);
                std(Kind::Std("lanes.all", vec![x]))
            }
            (_, "from") if matches!(ty, Ty::Lanes(..)) => {
                let x = self.arg(&args[0].1, None);
                let t = x.ty.strip().clone();
                let x = self.own_as(x, &t);
                std(Kind::Std("lanes.from", vec![x]))
            }
            (_, "load") if matches!(ty, Ty::Lanes(..)) => {
                let items = self.arg(&args[0].1, None);
                let (items, at) = (self.borrow(items), self.arg_as(&args[1].1, &usize_));
                std(Kind::Std("lanes.load", vec![items, at]))
            }
            ("Vector", "from") => {
                let x = self.arg(&args[0].1, Some(&ty));
                self.own_as(x, &ty)
            }
            ("Atomic", "new") => {
                let Ty::Atomic(t) = &ty else { return unit(span) };

                if !matches!(**t, Ty::Int(_) | Ty::Bool) {
                    self.unsupported(span, "an `Atomic` of anything but an integer or a `bool`");
                }

                self.atomics += 1;
                let x = self.arg_as(&args[0].1, t);
                std(Kind::Std("atomic.new", vec![x]))
            }
            ("Vector", "filled") => {
                let Ty::Vector(t) = &ty else { return unit(span) };
                let (n, x) = (self.arg_as(&args[0].1, &usize_), self.arg_as(&args[1].1, t));
                self.core_vector("filled", vec![n, x], ty, span)
            }
            ("Vector", "with_capacity") => {
                let n = self.arg_as(&args[0].1, &usize_);
                self.core_vector("with_capacity", vec![n], ty, span)
            }
            ("String", "from") => {
                let x = self.arg(&args[0].1, None);
                let x = self.displayed(x);
                std(Kind::Format(vec![Part::Hole(x, None)]))
            }
            (_, "from_le_bytes" | "from_be_bytes") if int => {
                let bytes = self.arg(&args[0].1, None);
                let from = if name == "from_le_bytes" { "int.from_le_bytes" } else { "int.from_be_bytes" };
                std(Kind::Std(from, vec![self.borrow(bytes)]))
            }
            (_, "from" | "try_from" | "truncate_from") if int || float || tn == "char" => {
                let x = self.arg(&args[0].1, None);
                let t = x.ty.strip().clone();
                let x = self.own_as(x, &t);

                if int && name != "truncate_from" && matches!(t, Ty::Float(_)) {
                    self.error("type-mismatch", span, format!("`{tn}.{name}` can't take a float"));
                }

                std(Kind::Std(
                    match (tn, name) {
                        ("char", "from") => "char.from",
                        ("char", _) => "char.try_from",
                        (_, "try_from") => "int.try_from",
                        (_, "truncate_from") => "int.truncate_from",
                        _ if float => "float.from",
                        _ => "int.from",
                    },
                    vec![x],
                ))
            }
            // `String.trim`: a method, with its receiver first.
            _ => {
                let recv = self.arg(&args.remove(0).1, None);
                self.std_method(recv, name, args, ty, span)
            }
        }
    }

    /// `replace &mut place value`: puts the value there, and gives the old one.
    fn replace(&mut self, args: &Args<'a>, span: &Span) -> Expr {
        let place = self.arg(&args[0].1, None);

        if !self.said_mut(&place, "replace") {
            return unit(span);
        }

        let (Kind::RefMut(of), Ty::RefMut(ty)) = (&place.kind, place.ty.clone()) else { return unit(span) };

        // A place that has a `&mut` gets another one.
        if let (Kind::Deref(held), Ty::RefMut(_)) = (&of.kind, self.arg_type(&args[1].1)) {
            if is_place(held) && matches!(held.ty, Ty::RefMut(_)) {
                let value = self.arg_as(&args[1].1, &held.ty);
                let place = ex(Kind::RefMut(held.clone()), Ty::RefMut(bx(held.ty.clone())), span);
                return ex(Kind::Std("replace", vec![place, value]), held.ty.clone(), span);
            }
        }

        if !is_place(of) {
            if !matches!(of.kind, Kind::Unit) {
                self.not_a_place(of);
            }

            return unit(span);
        }

        let value = self.arg_as(&args[1].1, &ty);
        ex(Kind::Std("replace", vec![place, value]), *ty, span)
    }

    /// An argument that the function changes needs a `&mut` at the call. Is
    /// there one?
    pub(super) fn said_mut(&mut self, x: &Expr, function: &str) -> bool {
        let borrow = if let Kind::Dyn(x) | Kind::RustDyn(x, _) = &x.kind { x } else { x };

        if matches!(borrow.kind, Kind::RefMut(_)) {
            return true;
        }

        let is_value = self.value_of.is_some_and(|f| f.span == x.span);

        if let Some(sign) = self.written_and(borrow) {
            let e = self.error("missing-mut-borrow", &x.span, format!("`{function}` changes this argument"));
            e.help = Some("say so at the call: write `&mut` instead of `&`".into());
            e.fix = Fix::replace(Applies::Machine, sign, "&mut ");
            return false;
        }

        // A `&mut` wouldn't help here.
        if !is_value && self.refuse_shared(x) {
            return false;
        }

        if is_value {
            let e = self.error("missing-mut-borrow", &x.span, format!("`{function}` changes this argument"));
            e.help = Some(format!(
                "a function that changes its argument can't be a value: call it in a `fun`, `fun x -> {function} &mut x`"
            ));
            return false;
        }

        let place = self.place_mutability(x);
        let fix = place.and_then(|_| Fix::insert(Applies::Machine, x.span.start, "&mut "));
        self.needs_mut(&x.span, function, fix);
        false
    }

    fn needs_mut(&mut self, argument: &Span, function: &str, fix: Option<Fix>) {
        let e = self.error("missing-mut-borrow", argument, format!("`{function}` changes this argument"));
        e.help = Some("say so at the call: write `&mut` before it".into());
        e.fix = fix;
    }

    /// Is `e` a place, and if so, can it be borrowed mutably without adding `mut`?
    fn place_mutability(&self, e: &Expr) -> Option<bool> {
        match &e.kind {
            Kind::Local(name) => {
                let v = self.cx.vars.get(name)?;
                Some(v.mutable || matches!(v.ty, Ty::RefMut(_)))
            }
            Kind::Field(of, _) | Kind::Index(of, _) => self.place_mutability(of),
            Kind::Deref(of) => Some(matches!(of.ty, Ty::RefMut(_))),
            Kind::Dyn(inner) | Kind::RustDyn(inner, _) => self.place_mutability(inner),
            _ => None,
        }
    }

    /// Isn't this module of `std/core` linked? Then all that is lowered is for nothing.
    pub(super) fn lacks(&mut self, core: &str) -> bool {
        let is_missing = !self.structs.contains_key(core);
        self.lacks_core |= is_missing;
        is_missing
    }

    /// A call of a method in `std/core/map.nz`.
    pub(super) fn core_map(&mut self, name: &str, args: Vec<Expr>, ty: Ty, span: &Span) -> Expr {
        let core = crate::link::CORE_MAP;

        if self.lacks(core) {
            return ex(Kind::Todo, ty, span);
        }

        let as_core = |t: &Ty| match t.strip() {
            Ty::Map(k, v) => Ty::Named(core.into(), vec![(**k).clone(), (**v).clone()]),
            t => t.clone(),
        };
        let mut actual: Vec<Ty> = args.iter().map(|a| a.ty.strip().clone()).collect();

        if let Some(map) = actual.first_mut() {
            *map = as_core(map);
        }

        let hint = as_core(&ty);
        self.library_method(core, name, args, actual, &hint, ty, span)
    }

    /// The key and value types of a Map or a SortedMap, whose entries are
    /// places.
    pub(super) fn entries_of(&self, t: &Ty) -> Option<(Ty, Ty)> {
        match t.strip() {
            Ty::Map(k, v) => Some(((**k).clone(), (**v).clone())),
            Ty::Named(n, args) if self.t.sorted_map.as_ref() == Some(n) => Some((args[0].clone(), args[1].clone())),
            _ => None,
        }
    }
    /// A call of a method of a type in the library: `owner.name args`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn library_method(
        &mut self,
        owner: &str,
        name: &str,
        args: Vec<Expr>,
        actual: Vec<Ty>,
        hint: &Ty,
        ty: Ty,
        span: &Span,
    ) -> Expr {
        let def = self.t.methods[owner].iter().find(|(d, _)| d.name == name).expect("a method of the library").0;
        let (name, params, _) = self.instance(def, Some(owner.into()), None, actual, Some(hint));
        let args = args
            .into_iter()
            .zip(params)
            .enumerate()
            .map(|(i, (a, p))| if i == 0 { a } else { self.own_as(a, &p) })
            .collect();
        ex(Kind::Call(name, args), ty, span)
    }

    /// A call of a method of a Map, or of the same one of a SortedMap.
    pub(super) fn map_method(&mut self, name: &str, args: Vec<Expr>, ty: Ty, span: &Span) -> Expr {
        match args[0].ty.strip().clone() {
            Ty::Named(owner, _) if self.t.sorted_map.as_ref() == Some(&owner) => {
                let actual = args.iter().map(|a| a.ty.strip().clone()).collect();
                self.library_method(&owner, name, args, actual, &ty.clone(), ty, span)
            }
            _ => self.core_map(name, args, ty, span),
        }
    }
    /// A call of a method in `std/core/vector.nz`, with its arguments passed as
    /// it takes them.
    pub(super) fn core_vector(&mut self, name: &str, args: Vec<Expr>, ty: Ty, span: &Span) -> Expr {
        let core = crate::link::CORE_VECTOR;

        if self.lacks(core) {
            return ex(Kind::Todo, ty, span);
        }

        let def = self.t.methods[core].iter().find(|(d, _)| d.name == name).expect("a method of the core Vector").0;
        ex(Kind::Call(self.generic(core.into(), def), args), ty, span)
    }
    /// The same for `std/core/string.nz`.
    pub(super) fn core_string(&mut self, name: &str, args: Vec<Expr>, ty: Ty, span: &Span) -> Expr {
        let core = crate::link::CORE_STRING;

        if self.lacks(core) {
            return ex(Kind::Todo, ty, span);
        }

        let def = self.t.methods[core].iter().find(|(d, _)| d.name == name).expect("a method of the core String").0;
        ex(Kind::Call(self.generic(core.into(), def), args), ty, span)
    }
    /// The place of `m[k]`, which starts out empty or 0.
    pub(super) fn map_entry(&mut self, m: Expr, key: Expr, v: &Ty, span: &Span) -> Expr {
        if matches!(v, Ty::RefMut(_)) {
            let e = self.error("missing-impl", span, format!("a new entry can't start with a `{v}`"));
            e.help = Some("write `if let Some x = m.get_mut k then …`, and change `x`: the key may be missing".into());
            return ex(Kind::Unit, v.strip().clone(), span);
        }

        let start = match v {
            Ty::Named(of, _) if self.t.starts_empty.contains(of) => {
                self.library_method(of, "new", vec![], vec![], v, v.clone(), span)
            }
            v if is_duration(v) => {
                let zero = ex(Kind::Int(0u64.into()), Ty::Int("u64"), span);
                ex(Kind::Struct(vec![("nanos".into(), zero)]), v.clone(), span)
            }
            _ => ex(Kind::Std("default", vec![]), v.clone(), span),
        };

        // Only a Map wants to know whether its keys are numbers, and not a SortedMap.
        let is_number = match m.ty.strip() {
            Ty::Map(k, _) => Some(matches!(**k, Ty::Int(_) | Ty::Char)),
            _ => None,
        };
        let is_number = is_number.map(|yes| ex(Kind::Bool(yes), Ty::Bool, span));
        let args = [m, key, start].into_iter().chain(is_number).collect();
        deref(self.map_method("entry", args, place_of(v.clone()), span))
    }

    /// `m[k]`, which gets an empty value when `k` is new, if `m` is a map.
    fn entry_at(&mut self, base: E<'a>, idx: E<'a>, span: &Span) -> Option<Expr> {
        let of = self.type_of(base);
        self.entries_of(&of)?;
        let m = self.holder(base);
        let (_, v) = self.entries_of(&m.ty)?;
        let key = self.expr(idx, None);
        let (m, key) = (self.borrow_mut(m), self.borrow(key));
        Some(self.map_entry(m, key, &v, span))
    }

    /// The map `e` in `e[k] = x` and `e[k].push x`, which can be an entry of another one.
    pub(super) fn holder(&mut self, e: E<'a>) -> Expr {
        if let ExprKind::Index(base, idx) = &e.kind {
            if let Some(entry) = self.entry_at(base, idx, &e.span) {
                return entry;
            }
        }

        if self.crates.is_used() {
            self.changing(e)
        } else {
            self.expr(e, None)
        }
    }

    /// `m[k].push x` changes the entry of `k`, and makes one first when there
    /// is none.
    pub(super) fn receiver(&mut self, e: E<'a>, name: &str) -> Expr {
        if let ExprKind::Index(base, idx) = &e.kind {
            if check::adds(name) {
                if let Some(entry) = self.entry_at(base, idx, &e.span) {
                    return entry;
                }
            }
        }

        let of = self.type_of(e);

        if self.crates.is_used() && self.changes_in_rust(&of, name) {
            return self.changing(e);
        }

        self.starts_chain(e, name).unwrap_or_else(|| self.expr(e, None))
    }

    /// `f.unwrap 3`: the method takes nothing and gives a function, which gets the arguments.
    fn call_given(&mut self, recv: Expr, name: &str, f: E<'a>, args: Args<'a>, span: &Span) -> Expr {
        let made = self.member(recv, name, f, vec![], None, f, None);
        self.call_value(made, args, span)
    }

    /// A field of a type of the program, or a part of a tuple.
    fn field_of(&mut self, recv: Expr, name: &str, ty: Ty, span: &Span) -> Expr {
        self.twin_field(&recv, name, span)
            .unwrap_or_else(|| ex(Kind::Field(bx(deref_all(recv)), name.to_string()), ty, span))
    }

    /// `recv.name args`
    #[allow(clippy::too_many_arguments)]
    pub(super) fn member(
        &mut self,
        recv: Expr,
        name: &str,
        f: E<'a>,
        args: Args<'a>,
        hint: Option<Ty>,
        site: E<'a>,
        want: Option<&Ty>,
    ) -> Expr {
        let span = &site.span;

        if let ("clone", Ty::Lazy(_)) = (name, recv.ty.strip()) {
            let ty = recv.ty.strip().clone();
            return ex(Kind::Std("clone", vec![self.borrow(recv)]), ty, span);
        }

        let recv = self.used_lazy(recv);

        let hint = match hint.or_else(|| Some(self.type_of(site))) {
            Some(Ty::Lazy(_)) if name == "lazy" => return self.lazy_start(recv, span),
            Some(Ty::Lazy(_)) if name == "clone" => return recv,
            Some(Ty::Lazy(item)) => {
                // The steps before it don't run until something asks for the items.
                if name == "reversed" && is_chain(&recv) {
                    // The checker's item can be a value where the chain has borrows.
                    let item = if let Ty::Vector(of) = recv.ty.strip() { (**of).clone() } else { *item };
                    let (items, item) = self.items(recv, &item);
                    return step("steps.reversed_later", vec![items], item, span);
                }

                Some(Ty::Vector(item))
            }
            hint => hint,
        };
        self.fill(&recv, name, &args);
        let base = recv.ty.strip().clone();
        let is_rust_iterator = matches!(recv.from_rust(), Some(RustTy::Iter(_)));
        let mut recv = if is_rust_iterator { self.as_items(recv) } else { recv };

        if self.crates.is_used() && self.changes_outside(&base, name) {
            if let Some(done) = self.changed_there(&recv, name, &args, span) {
                return done;
            }

            let (args, hint) = (args.clone(), hint.clone());

            match self.in_rust(recv, Some(name), |l, there| l.member(there, name, f, args, hint, site, want)) {
                Ok(x) => return x,
                Err(same) => recv = same,
            }
        }

        // A `T` that is a borrow, such as the key of a `Map<&Task, u32>`: its copy borrows the same
        // value, also if `Task` has a `clone` of its own.
        if matches!(name, "clone" | "share") && args.is_empty() {
            let ty = hint.clone().unwrap_or_else(|| self.type_of(site));

            if matches!(&ty, Ty::Ref(to) if *to.strip() == base) {
                return self.own_as(recv, &ty);
            }
        }

        if let Ty::Tuple(ts) = &base {
            if let Some(t) = name.parse::<usize>().ok().and_then(|i| ts.get(i)) {
                let x = self.field_of(recv, name, t.clone(), &f.span);
                return if args.is_empty() { x } else { self.call_value(x, args, span) };
            }
        }

        if self.lends_entries(&base, name, &args) {
            return self.entries_method(recv, name, args, span);
        }

        if let Ty::Named(n, _) = &base {
            // `x.size 3` with a crate's `x` is its method, also when it has a field `size`.
            let is_method =
                !args.is_empty() && is_rust(&base) && self.method_of(n, name).is_some_and(|d| d.receiver.is_some());

            if self.structs.contains_key(n) {
                let field =
                    self.variants(&base).into_iter().next().and_then(|v| v.fields.into_iter().find(|f| f.name == name));

                if let Some(fd) = field.filter(|f| !is_method || matches!(f.ty, Ty::Fn(..))) {
                    let x = if is_rust(&base) {
                        self.rust_field(recv, name, fd.ty, &f.span)
                    } else {
                        self.field_of(recv, name, fd.ty, &f.span)
                    };
                    return if args.is_empty() { x } else { self.call_value(x, args, span) };
                }
            }

            // One without `self` is only on the type: `a.x` isn't `Matrix.x`.
            let own = self.method_of(n, name).filter(|d| d.receiver.is_some());

            if let Some(def) = own.filter(|_| !self.is_meant_behind(&base, name)) {
                if args.is_empty() && def.params.iter().any(|p| p.default.is_none()) {
                    return self.function_value(f, want);
                }

                if gives_function(def, &args) {
                    return self.call_given(recv, name, f, args, span);
                }

                if let Some(x) = self.read_guard(&recv, name, span) {
                    return x;
                }

                let t = hint.unwrap_or_else(|| self.type_of(site));
                let call = self.call_fn(def, Some(n.clone().into()), None, Some(recv), args, Some(t), span);

                if name == "push" && self.indexes_text(n) {
                    return self.write_text(n, base.clone(), call);
                }

                return call;
            }

            // `.clone` of an `Arc` is another `Arc`, not a copy of what it holds. The guard of a lock
            // has no `Clone`.
            let is_copy_of_it = matches!(name, "clone" | "share")
                && (self.cloneable(&base, &mut HashSet::new()) || self.type_of(site) == base);
            let target = if is_copy_of_it { None } else { self.rust_deref(&recv, name, span) };

            if let Some(target) = target {
                return self.member(target, name, f, args, hint, site, want);
            }

            if self.rust_item(&base).is_some() {
                let all = self.as_items(recv);
                return self.member(all, name, f, args, hint, site, want);
            }
        }

        if self.is_given_away(&recv, name, span) {
            let given = self.take(recv);

            if !takes_count(name) || args.is_empty() {
                return self.member(given, name, f, args, hint, site, want);
            }

            return self.count_first(args, span, |l, args| l.member(given, name, f, args, hint, site, want));
        }

        // The library's own `fill` takes a whole Vector.
        if let (Ty::Vector(t), "fill", 1, true) = (&base, name, args.len(), is_part_of_vector(&recv)) {
            return self.vector_method(recv, (**t).clone(), name, args, Ty::Unit, span);
        }

        let def = self.method_of("Vector", name).filter(|d| !args.is_empty() || d.params.is_empty());

        if let (Ty::Vector(t), Some(def), true) = (&base, def, self.gets_items(name)) {
            if takes_steps(name) {
                let t = (**t).clone();
                let ty = hint.unwrap_or_else(|| self.type_of(site));
                return self.vector_method(recv, t, name, args, ty, span);
            }

            let items = collect(self.items(recv, t).0);
            let t = hint.unwrap_or_else(|| self.type_of(site));
            return self.call_fn(def, Some("Vector".into()), None, Some(items), args, Some(t), span);
        }

        if let (Ty::Range(t), Some(_)) = (&base, self.method_of("Vector", name)) {
            let (items, _) = self.items(recv, t);
            return self.member(collect(items), name, f, args, hint, site, want);
        }

        let trait_call = self.t.trait_calls.get(&f.span).cloned();
        let makes_items = trait_call.is_none() && !matches!(name, "clone" | "share" | "cmp");

        if let Some(items) = Some(&recv).filter(|_| makes_items).and_then(|x| self.own_items(x.clone())) {
            return self.member(items, name, f, args, hint, site, want);
        }

        let t = hint.unwrap_or_else(|| self.type_of(site));

        if let Some(chosen) = trait_call {
            if let Some(def) = self.trait_impl(&without_traits(name), &chosen, &recv, span) {
                let recv = match &self.crates.fns[&def.name][0].params[0] {
                    RustTy::Ref(true, t) if matches!(**t, RustTy::Slice(_)) && is_part_of_vector(&recv) => {
                        self.borrow_part_mut(recv)
                    }
                    // `"," |> .parse_next input`: Rust moves on a borrow that nothing else has.
                    t if t.moved_on().is_some() && !is_place(&recv) => {
                        let lent = self.borrow(recv);
                        let (ty, at) = (Ty::RefMut(bx(lent.ty.clone())), lent.span.clone());
                        ex(Kind::RefMut(bx(lent)), ty, &at)
                    }
                    t if t.moved_on().is_some() => {
                        let lent = recv.ty.strip().clone().by_ref();
                        self.borrow_mut_to(recv, &lent)
                    }
                    RustTy::Ref(true, _) => self.borrow_mut(recv),
                    _ => recv,
                };
                let args = [(None, Arg::Core(recv))].into_iter().chain(args).collect();
                return self.call_rust(def, None, None, args, Some(t), None, span);
            }

            // A Rust trait for every iterator.
            if let Ty::Range(item) = &base {
                let (items, _) = self.items(recv, item);
                return self.member(collect(items), name, f, args, Some(t), site, want);
            }
        }

        // Methods that the program or the library adds to a built-in type.
        let builtin = builtin_name(&base);

        // A step before it makes its items one by one, so the library's own loop is no help.
        let is_end = takes_steps(name) && (is_chain(&recv) || items_in_rust(&recv).is_some());

        if let Some(def) = builtin.filter(|_| !is_end).and_then(|n| self.method_of(n, name)) {
            if args.is_empty() && def.params.iter().any(|p| p.default.is_none()) {
                return self.function_value(f, want);
            }

            if gives_function(def, &args) {
                return self.call_given(recv, name, f, args, span);
            }

            return self.call_fn(def, builtin.map(Owner::from), None, Some(recv), args, Some(t), span);
        }

        if matches!(name, "unwrap" | "clone" | "share") && !args.is_empty() {
            return self.call_given(recv, name, f, args, span);
        }

        if args.is_empty() && matches!(t, Ty::Fn(..)) && !matches!(name, "unwrap" | "clone" | "share") {
            return self.function_value(f, want);
        }

        self.std_method(recv, name, args, t, span)
    }

    /// `new_orders.group_by .name`: each item moves into its group, so its key can't borrow from it.
    fn check_groups(&mut self, def: &FnDef, list: &Ty, key: &Arg<'a>, function: &Ty) {
        let function = if let Ty::Stored(function) = function { function } else { function };
        let (Ty::Vector(item), Arg::Ast(key), Ty::Fn(_, ret)) = (list, key, function) else { return };
        let is_library = self.library.iter().any(|l| l.contains(&def.span.start));

        if is_library && def.name == "group_by" && self.holds(ret) && !self.holds(item) {
            let message = "`group_by` moves each item into its group, so the key can't borrow from it";
            let help = "copy the key, as in `fun x -> x.name.clone`, or give the list a name before: the groups borrow its items then";
            self.error("borrow-outlives-value", &key.span, message).help = Some(help.into());
        }
    }

    /// The count of `tasks.top (tasks.len / 2)` can ask for the length of what is given
    /// away, so it comes before that.
    pub(super) fn count_first(
        &mut self,
        mut args: Args<'a>,
        span: &Span,
        call: impl FnOnce(&mut Self, Args<'a>) -> Expr,
    ) -> Expr {
        let (count, usize_) = (self.fresh("count"), Ty::Int("usize"));
        let value = self.arg_as(&args[0].1, &usize_);
        args[0].1 = Arg::Core(ex(Kind::Local(count.clone()), usize_.clone(), span));
        let part = call(self, args);
        let first = Stmt::Let { pat: Pat::Bind(count, usize_, false), value, else_: None };
        let of = part.ty.clone();
        ex(Kind::Block(vec![first], Some(bx(part))), of, span)
    }

    /// A function that ends in `tasks.sorted`, with `tasks` its own, gives the items away.
    fn is_given_away(&mut self, recv: &Expr, name: &str, span: &Span) -> bool {
        let (Kind::Local(_), Ty::Vector(t)) = (&recv.kind, &recv.ty) else { return false };
        let is_step = matches!(
            name,
            "take"
                | "skip"
                | "step_by"
                | "filter"
                | "reversed"
                | "take_while"
                | "skip_while"
                | "chunks"
                | "windows"
                | "chunk_by"
                | "inspect"
        );
        self.last_steps.contains(span) && !self.is_copy(t) && (is_step || self.gets_items(name))
    }

    /// Is it a method of the library that gets the items of a Vector, and not the Vector?
    fn gets_items(&self, name: &str) -> bool {
        self.method_of("Vector", name).is_some_and(|def| {
            let is_library = self.library.iter().any(|l| l.contains(&def.span.start));
            // Only `impl<T> Vector<T>` lends the items of a Vector that stays. A method of a
            // narrower impl, as `impl<T, E> Vector<Result<T, E>>`, takes the items themselves.
            let generic = self.t.fns.get(&(def as *const _)).is_some_and(|sig| {
                matches!(sig, check::Ty::Fn(ps, _) if matches!(ps.first().map(|p| &p.ty), Some(check::Ty::Con(n, args))
                    if n == "Vector" && args.len() == 1 && matches!(args[0], check::Ty::Param(_))))
            });
            let is_lent = !crate::link::takes_itself("Vector", name);
            is_library && is_lent && def.receiver == Some(ast::Receiver::Value) && generic
        })
    }

    /// A method of a type, or one that a trait of the type gives it.
    pub(super) fn method_of(&self, tn: &str, name: &str) -> Option<&'a FnDef> {
        let is_called = |(d, tr): &&(&FnDef, Option<String>)| d.name == name && tr.as_deref() != Some("Drop");
        let own = self.t.methods.get(tn).and_then(|ms| ms.iter().find(is_called)).map(|m| m.0);
        let traits = self.t.impls.get(tn).into_iter().flatten();
        let mut defaults = traits.filter_map(|tr| self.t.defaults.get(tr)).flatten();
        own.or_else(|| defaults.find(|d| d.name == name).copied()).or_else(|| self.method_of_crate(tn, name))
    }

    /// The `level#Rust.pots.Heat` of a crate's type, which has a name of the crate.
    fn method_of_crate(&self, tn: &str, name: &str) -> Option<&'a FnDef> {
        let (_, tr) = name.split_once('#').filter(|(_, tr)| tr.starts_with("Rust.") && tn.starts_with("Rust."))?;
        let plain = without_traits(name);

        let is_it = |def: &&'a FnDef| {
            let about = self.crates.trait_methods.get(&format!("{tn}.{}", def.name));
            let is_of_trait = about.is_some_and(|about| about.name.replace("::", ".") == tr["Rust.".len()..]);
            is_of_trait && is_version_of(&def.name, &plain)
        };
        self.t.methods.get(tn)?.iter().map(|m| m.0).find(is_it)
    }
}

/// What a `select` gives: the result of one of the futures, with the borrows it holds.
fn first_of(futures: &[Expr]) -> Ty {
    let result = |f: &Expr| match f.ty.strip() {
        Ty::Future(t) => Ty::Option(t.clone()),
        t => Ty::Option(bx(t.clone())),
    };
    Ty::Future(bx(Ty::Tuple(futures.iter().map(result).collect())))
}

/// Is a parameter of this one a `&mut Vector<u8>`?
fn fills_buffer(call: &str) -> bool {
    matches!(
        call,
        "net.read"
            | "net.receive"
            | "net.receive_from"
            | "fs.read_part"
            | "fs.read_byte_part"
            | "fs.read_byte_lines"
            | "running.read_line"
            | "running.wait"
    )
}

/// What the runtime has for `std/channel.nz`, `std/net.nz` and those of the system.
fn runtime_call(name: &str) -> Option<&'static str> {
    Some(match name {
        "select_2" => "select_2",
        "select_3" => "select_3",
        "select_4" => "select_4",
        "select_5" => "select_5",
        "select_6" => "select_6",
        "select_7" => "select_7",
        "select_8" => "select_8",
        "waiters_wait" => "waiters.wait",
        "waiters_wake" => "waiters.wake",
        "waiters_free" => "waiters.free",
        "core_wait" => "core.wait",
        "core_wake" => "core.wake",
        "core_forget" => "core.forget",
        "lock_take" => "lock.take",
        "lock_give_back" => "lock.give_back",
        "lock_free" => "lock.free",
        "net_listen" => "net.listen",
        "net_listener_address" => "net.listener_address",
        "net_stop_listening" => "net.stop_listening",
        "net_connect" => "net.connect",
        "net_accept" => "net.accept",
        "net_read" => "net.read",
        "net_write" => "net.write",
        "net_write_text" => "net.write_text",
        "net_finish" => "net.finish",
        "net_address" => "net.address",
        "net_peer" => "net.peer",
        "net_close" => "net.close",
        "net_bind" => "net.bind",
        "net_connect_to" => "net.connect_to",
        "net_send" => "net.send",
        "net_send_to" => "net.send_to",
        "net_receive" => "net.receive",
        "net_receive_from" => "net.receive_from",
        "fs_read" => "fs.read",
        "fs_write" => "fs.write",
        "fs_read_bytes" => "fs.read_bytes",
        "fs_write_bytes" => "fs.write_bytes",
        "fs_open" => "fs.open",
        "fs_read_part" => "fs.read_part",
        "fs_read_byte_part" => "fs.read_byte_part",
        "fs_read_byte_lines" => "fs.read_byte_lines",
        "fs_close" => "fs.close",
        "fs_append" => "fs.append",
        "fs_append_bytes" => "fs.append_bytes",
        "fs_create" => "fs.create",
        "fs_write_part" => "fs.write_part",
        "fs_write_byte_part" => "fs.write_byte_part",
        "fs_flush" => "fs.flush",
        "fs_finish" => "fs.finish",
        "fs_metadata" => "fs.metadata",
        "fs_remove_all" => "fs.remove_all",
        "fs_kind" => "fs.kind",
        "fs_read_dir" => "fs.read_dir",
        "fs_mkdir_all" => "fs.mkdir_all",
        "fs_remove" => "fs.remove",
        "fs_rename" => "fs.rename",
        "fs_copy" => "fs.copy",
        "fs_canonicalize" => "fs.canonicalize",
        "env_get" => "env.get",
        "env_set_current_dir" => "env.set_current_dir",
        "process_run" => "process.run",
        "process_run_bytes" => "process.run_bytes",
        "running_start" => "running.start",
        "running_read_line" => "running.read_line",
        "running_wait" => "running.wait",
        "running_kill" => "running.kill",
        "running_close" => "running.close",
        "io_error" => "io.error",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use crate::fix::Applies;

    #[test]
    fn missing_mut_borrow_fix_is_only_safe_on_mutable_places() {
        let source = "\
let two<T> (a: T) (b: T) = [a, b]

let main () =
  let (n, mut m) = (1u32, 2u32)
  let mut all = two n &mut m
  all[1] += 5
  let mut others = two &mut m 3
  others[0] += 5
";
        let (errors, _) = match crate::build::check("main.nz", source) {
            Ok((errors, sources)) => (errors, sources),
            Err(crate::build::BuildError::Program(errors, sources)) => (errors, sources),
            Err(_) => panic!("unexpected tool error"),
        };
        let missing: Vec<_> = errors.iter().filter(|e| e.code == "missing-mut-borrow").collect();
        assert_eq!(missing.len(), 2, "expected two missing-mut-borrow errors, got {errors:?}");
        // Place `n`: fix is machine-applicable (a second `nozomi fix` round adds `mut`).
        assert_eq!(missing[0].fix.as_ref().map(|f| f.applies), Some(Applies::Machine));
        // Literal `3`: not a place, so no `&mut ` fix should be attached.
        assert!(missing[1].fix.is_none(), "literal should not get a `&mut ` fix: {:?}", missing[1].fix);
    }
}
