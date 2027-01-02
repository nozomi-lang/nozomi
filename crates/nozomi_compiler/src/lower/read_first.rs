//! What a change of a Rust value reads: `card.lines.push card.title.clone`. Nozomi takes the list
//! out of the value while it changes it, so the title has to be read before that.

use super::rust_calls::guard_of;
use super::statements::seen_when_run;
use super::*;

impl Lowerer<'_> {
    /// The arguments of the call in `body` get names, if they are values of their own. `inside` is
    /// what the place in Rust is called there.
    pub(super) fn read_first(&mut self, place: &mut Expr, body: &mut Expr, inside: &str) -> Vec<Stmt> {
        let (mut indices, mut args) = (Vec::new(), Vec::new());

        if !is_only_a_place(place) || self.holds(&body.ty) {
            return args;
        }

        for x in read_in(body) {
            if !self.name_value(x, inside, &mut args) {
                break;
            }
        }

        if !args.is_empty() {
            self.name_indices(place, &mut indices);
        }

        indices.extend(args);
        indices
    }

    /// The same for the arguments of a method of Rust that changes the `place` itself: they can look
    /// at what the place is in, as in `all.insert name all.len`.
    pub(super) fn args_first(&mut self, place: &mut Expr, args: &mut [Expr]) -> Vec<Stmt> {
        let (mut indices, mut named) = (Vec::new(), Vec::new());
        let guard = guard_of(place).map(String::from);

        if !is_only_a_place(place) && !guard.is_some_and(|guard| args.iter().any(|x| names(x, &guard))) {
            return named;
        }

        for x in args {
            if !self.name_value(x, "", &mut named) {
                break;
            }
        }

        if !named.is_empty() {
            self.name_indices(place, &mut indices);
        }

        indices.extend(named);
        indices
    }

    /// Can what comes after `x` run before it now?
    fn name_value(&mut self, x: &mut Expr, inside: &str, out: &mut Vec<Stmt>) -> bool {
        if let Kind::Ref(of) = &mut x.kind {
            let of = value_of(of);

            if !is_place(of) {
                let named = out.len();
                let is_read = self.name_value(of, inside, out);

                // The name itself is lent, and not a new value.
                if let (true, Kind::Copy(name) | Kind::Move(name)) = (out.len() > named, &of.kind) {
                    *of = (**name).clone();
                }

                return is_read;
            }
        }

        let is_variable = |x: &Expr| matches!(x.kind, Kind::Local(_));
        let is_simple = match &x.kind {
            Kind::Unit | Kind::Bool(_) | Kind::Int(_) | Kind::Float(_) | Kind::Char(_) | Kind::Str(_) => true,
            Kind::Closure { .. } | Kind::Local(_) => true,
            Kind::Copy(of) | Kind::Move(of) | Kind::Ref(of) => is_variable(of),
            _ => false,
        };

        if is_simple {
            return true;
        }

        // `longest &book.title &card.title`: what it lends is from copies, which get the names.
        if let (Kind::Call(_, xs), Ty::Ref(_)) = (&mut x.kind, &x.ty) {
            if !xs.iter_mut().all(|x| self.name_value(x, inside, out)) {
                return false;
            }
        }

        let is_borrow = matches!(x.ty, Ty::Ref(_) | Ty::RefMut(_) | Ty::Fn(..)) || self.holds(&x.ty);

        if is_borrow || is_place(x) || names(x, inside) {
            return seen_when_run(x).is_nothing();
        }

        let (name, ty, span) = (self.fresh("first"), x.ty.clone(), x.span.clone());
        self.cx.vars.insert(name.clone(), Var { ty: ty.clone(), mutable: false, param: None });
        let named = self.local(&name, &span);
        let value = std::mem::replace(x, self.take(named));
        out.push(Stmt::Let { pat: Pat::Bind(name, ty, false), value, else_: None });
        true
    }
}

/// The arguments of the only call in it, or the number in `counts[0] += n`.
fn read_in(body: &mut Expr) -> Vec<&mut Expr> {
    match &mut body.kind {
        // `card.title.push_str "#{n + 1}"` writes the number there without a text in between.
        Kind::Std("string.write", xs) => holes_in(&mut xs[1]),
        Kind::Call(_, xs) | Kind::Std(_, xs) | Kind::Rust(_, xs) => xs.iter_mut().collect(),
        Kind::Block(stmts, None) => match &mut stmts[..] {
            [Stmt::Expr(x)] => read_in(x),
            [Stmt::Update(_, _, value, ..)] => vec![value],
            _ => vec![],
        },
        _ => vec![],
    }
}

fn holes_in(text: &mut Expr) -> Vec<&mut Expr> {
    match &mut text.kind {
        Kind::Ref(x) => holes_in(x),
        Kind::Format(parts) => {
            parts.iter_mut().filter_map(|p| if let Part::Hole(x, _) = p { Some(x) } else { None }).collect()
        }
        _ => vec![],
    }
}

/// `x` in the `*&x` that lowering makes.
fn value_of(e: &mut Expr) -> &mut Expr {
    if !matches!(&e.kind, Kind::Deref(x) if matches!(x.kind, Kind::Ref(_))) {
        return e;
    }

    let Kind::Deref(x) = &mut e.kind else { unreachable!("just seen") };
    let Kind::Ref(x) = &mut x.kind else { unreachable!("just seen") };
    value_of(x)
}

/// Is there no call on the way to it?
fn is_only_a_place(e: &Expr) -> bool {
    match &e.kind {
        Kind::Local(_) => true,
        Kind::Field(of, _) | Kind::Index(of, _) | Kind::Deref(of) => is_only_a_place(of),
        Kind::Ref(of) | Kind::RefMut(of) | Kind::FromRust(_, of) => is_only_a_place(of),
        _ => false,
    }
}

/// Is this variable in it?
fn names(e: &Expr, name: &str) -> bool {
    let mut found = matches!(&e.kind, Kind::Local(n) if n == name);
    e.parts_ref(&mut |x| found |= names(x, name));
    found
}
