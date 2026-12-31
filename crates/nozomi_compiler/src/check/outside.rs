//! A `const` is only a value. What it runs may not print, read files or ask for the time, also not
//! in a function that it calls.

use super::*;

/// What a name in the program stands for.
#[derive(Clone, Copy)]
pub(super) enum Use<'a> {
    Function(NodeId),
    Local(&'a FnDef),
    Constant(usize),
    /// `print`, and what else is outside the program.
    Outside(&'static str),
}

/// A `const` as it is written, whether its value can be worked out before the program runs or not.
pub(super) struct WrittenConstant<'a> {
    name: &'a str,
    value: &'a Expr,
    is_local: bool,
}

/// What `of.name` reaches, if it is built in and does more than give a value. The names of
/// `Intrinsics` are only in the library, whose functions have their own.
pub(super) fn outside(of: &str, name: &str) -> Option<&'static str> {
    let kinds = ["fs_", "net_", "env_", "process_", "running_"];
    let is_outside = || {
        kinds.iter().any(|kind| name.starts_with(kind)) || matches!(name, "now" | "unix_millis" | "entropy" | "sleep")
    };

    match (of, name) {
        ("Io", "read_line") => Some("Io.read_line"),
        ("Io", "read_all") => Some("Io.read_all"),
        ("Io", "write_bytes") => Some("Io.write_bytes"),
        ("Intrinsics", _) if is_outside() => Some("Intrinsics"),
        _ => None,
    }
}

impl<'a> Checker<'a> {
    pub(super) fn note_written(&mut self, name: &'a str, value: &'a Expr, is_local: bool) {
        self.written_constants.push(WrittenConstant { name, value, is_local });
    }

    /// A name for a function in a function, or for a `const` that is one.
    pub(super) fn note_named_fun(&mut self, name: &str, is: &Binding, span: &Span) {
        if !matches!(is.scheme.ty, Ty::Fn(..)) {
            return;
        }

        let local = self.local_defs.get(name).filter(|(_, t)| *t == is.scheme.ty).map(|(def, _)| Use::Local(def));

        if let Some(what) = is.constant.map(Use::Constant).or(local) {
            self.uses.push((span.clone(), what));
        }
    }

    /// `"#{town}"` and `a == b` call what the program's own `impl` has for them.
    pub(super) fn note_impl(&mut self, t: &Ty, tr: &str, span: &Span) {
        if self.own_impls.is_empty() {
            return;
        }

        let parts = match self.resolve(t) {
            Ty::Con(name, args) => {
                let own = self.own_impls.iter().filter(|(of, has, _)| *of == name && has == tr);
                self.uses.extend(own.map(|(.., id)| (span.clone(), Use::Function(*id))));
                args
            }
            Ty::Tuple(items) => items,
            _ => return,
        };

        parts.iter().for_each(|t| self.note_impl(t, tr, span));
    }

    pub(super) fn check_what_constants_do(&mut self, typed: &Typed) {
        let all = std::mem::take(&mut self.written_constants);
        self.uses.sort_by_key(|(at, _)| at.start);

        for c in all {
            if self.is_library(&c.value.span) {
                continue;
            }

            let Some((called, does)) = self.outside_in(c.value, false, typed, &mut HashSet::new()) else { continue };
            let message = if called == does {
                format!("a `const` can't use `{does}`, which reaches outside the program")
            } else {
                format!("a `const` can't use `{called}`, which reaches outside the program with `{does}`")
            };
            let help = if c.is_local {
                format!("write `let {} = …`: a `const` is only a value", c.name.to_lowercase())
            } else {
                "do it in `main` and pass the value along".into()
            };
            self.error("const-call", &c.value.span, message).help = Some(help);
        }
    }

    /// The first thing outside the program that running `e` reaches: what `e` itself calls for it,
    /// and what does it in the end. `is_called`: `e` is a `fun`, and this is a call of it.
    fn outside_in(
        &self,
        e: &Expr,
        is_called: bool,
        typed: &Typed,
        seen: &mut HashSet<*const Expr>,
    ) -> Option<(String, String)> {
        if !seen.insert(e) {
            return None;
        }

        let mut kept = Vec::new();
        only_kept(e, !is_called, typed, &mut kept);
        let is_kept = |at: &Span| kept.iter().any(|part| part.start <= at.start && at.end <= part.end);
        let first = self.uses.partition_point(|(at, _)| at.start < e.span.start);
        let here = self.uses[first..].iter().take_while(|(at, _)| at.start < e.span.end);

        here.filter(|(at, _)| !is_kept(at)).find_map(|(_, what)| {
            let (name, body, is_library) = match *what {
                Use::Outside(name) => return Some((name.into(), name.into())),
                // It has a seed for its table, which nothing sees.
                Use::Function(id) if self.core_file(id).is_some() => return None,
                Use::Function(id) => {
                    let def = self.node_def(id);
                    (def.name.as_str(), &def.body, self.is_library(&def.span))
                }
                Use::Local(def) => (def.name.as_str(), &def.body, false),
                Use::Constant(i) => (self.constants[i].name, self.constants[i].value, false),
            };
            let is_called = matches!(what, Use::Constant(_));
            let (_, does) = self.outside_in(body, is_called, typed, seen)?;
            Some((name.into(), if is_library { name.into() } else { does }))
        })
    }
}

/// The functions in `e` that nothing calls there, such as those in a list. `is_value`: is `e` what
/// the whole gives?
fn only_kept(e: &Expr, is_value: bool, typed: &Typed, out: &mut Vec<Span>) {
    let gives_fun = |e: &Expr| matches!(typed.exprs.get(&(e as *const _)), Some(Ty::Fn(..)));
    let mut see = |e: &Expr, is_value: bool| only_kept(e, is_value, typed, out);

    match &e.kind {
        ExprKind::Closure { .. } | ExprKind::Function(_) | ExprKind::Name(_) | ExprKind::Field(..)
            if is_value && gives_fun(e) =>
        {
            out.push(e.span.clone())
        }
        ExprKind::Closure { body, .. } => see(body, true),
        ExprKind::Field(of, _) => see(of, false),
        ExprKind::Call(f, args) => {
            let makes_value = matches!(&f.kind, ExprKind::Variant(_))
                || matches!(&f.kind, ExprKind::Name(n) if matches!(n.as_str(), "Some" | "Ok" | "Err"));
            let is_partial = match typed.exprs.get(&(&**f as *const _)) {
                Some(Ty::Fn(params, _)) => args.len() < params.len(),
                _ => false,
            };
            see(f, is_value && is_partial);
            args.iter().for_each(|a| see(&a.value, makes_value));
        }
        ExprKind::Array(items) | ExprKind::Tuple(items) => items.iter().for_each(|item| see(item, true)),
        ExprKind::Struct { fields, .. } => fields.iter().for_each(|(_, x)| see(x, true)),
        ExprKind::RecordUpdate { base, fields } => {
            see(base, true);
            fields.iter().for_each(|(_, x)| see(x, true));
        }
        ExprKind::Binary(_, a, b) | ExprKind::Index(a, b) => {
            see(a, false);
            see(b, false);
        }
        ExprKind::Ref { expr, .. } | ExprKind::Move(expr) | ExprKind::Dyn(expr) | ExprKind::Unsafe(expr) => {
            see(expr, is_value)
        }
        ExprKind::Try { expr, .. } | ExprKind::Await(expr) => see(expr, false),
        ExprKind::If { cond, then, else_ } => {
            see(cond, false);
            see(then, is_value);
            else_.iter().for_each(|e| see(e, is_value));
        }
        ExprKind::IfLet { value, then, else_, .. } => {
            see(value, false);
            see(then, is_value);
            else_.iter().for_each(|e| see(e, is_value));
        }
        ExprKind::Match { scrutinee, arms } => {
            see(scrutinee, false);
            arms.iter().for_each(|arm| see(&arm.body, is_value));
        }
        ExprKind::Block(stmts) => {
            for (i, s) in stmts.iter().enumerate() {
                match s {
                    Stmt::Expr(e) => only_kept(e, is_value && i + 1 == stmts.len(), typed, out),
                    Stmt::Let { value, .. } | Stmt::Assign { value, .. } => only_kept(value, false, typed, out),
                    Stmt::Return { value: Some(value), .. } => only_kept(value, true, typed, out),
                    Stmt::For { body, .. } | Stmt::While { body, .. } => only_kept(body, false, typed, out),
                    // Only a call runs it, and that is a `Use::Local`.
                    Stmt::Fns { fns, .. } => out.extend(fns.iter().map(|f| f.span.clone())),
                    _ => {}
                }
            }
        }
        _ => {}
    }
}
