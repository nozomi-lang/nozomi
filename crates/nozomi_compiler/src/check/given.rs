//! Nobody has to write what a function gives, so its body says that. If a caller needs another type,
//! the error is at the call, and leads from there to the value in the body.

use super::*;

/// So many functions are named that one after the other give the value.
const MOST: usize = 3;

impl<'a> Checker<'a> {
    pub(super) fn lead_to_bodies(&mut self, library: &[Span], typed: &Typed) {
        for i in 0..self.errors.len() {
            let e = &self.errors[i];

            if !matches!(e.code, "type-mismatch" | "missing-impl" | "unused-result") {
                continue;
            }

            let text = [Some(&e.message), e.label.as_ref()].into_iter().flatten().flat_map(|t| t.split('`').skip(1));
            let shown: Vec<String> = text.step_by(2).map(String::from).collect();
            let mut at = e.span.clone();
            let mut notes: Vec<(Span, String)> = Vec::new();

            while let Some((def, ty)) = self.given_by(&at, &shown, typed).filter(|_| notes.len() < MOST) {
                let is_library = library.iter().any(|part| part.contains(&def.span.start));
                let Some(value) = last_value(&def.body).filter(|_| !is_library) else { break };
                at = self.value_of_name(&value.span).unwrap_or(value).span.clone();
                let is_known = |n: &(Span, String)| n.0 == at;

                if notes.iter().chain(&self.errors[i].notes).any(is_known) || at == self.errors[i].span {
                    break;
                }

                let function = crate::link::short_name(&def.name);
                notes.push((at.clone(), format!("`{function}` gives a `{ty}`, because of this")));
            }

            self.errors[i].notes.extend(notes);
        }
    }

    /// The function that gives the value at this place, if only its body says that it is one of the
    /// types in `shown`, and which one.
    fn given_by(&self, at: &Span, shown: &[String], typed: &Typed) -> Option<(&'a FnDef, String)> {
        if let Some(value) = self.value_of_name(at) {
            return self.given_by(&value.span, shown, typed);
        }

        let inside = self.uses.iter().filter_map(|(span, of)| match of {
            outside::Use::Function(n) if at.start <= span.start && span.end <= at.end => Some((span, *n)),
            _ => None,
        });
        // `a.b.c x` starts with `a.b` too, and `a |> b` ends with what gives the value.
        let found = inside.max_by_key(|(span, _)| (span.start == at.start, span.end));
        let n = found.map(|(_, n)| n).or_else(|| self.printed(at));
        let of_function = n.and_then(|n| self.gives_one_of(n, shown, typed));
        // `a.b`, if `a` has no `b`.
        let before = || self.names_of_lets.iter().find(|(name, _)| name.start == at.start && name.end < at.end);
        of_function.or_else(|| self.given_by(&self.lets[before()?.1].value.span, shown, typed))
    }

    fn gives_one_of(&self, n: NodeId, shown: &[String], typed: &Typed) -> Option<(&'a FnDef, String)> {
        let def = self.node_def(n);

        if def.ret.is_some() || typed.promised.contains_key(&(def as *const _)) {
            return None;
        }

        let Ty::Fn(_, gives) = self.resolve(&self.node_ty.get(&n)?.ty) else { return None };
        let gives = if def.is_async { future(*gives) } else { *gives };
        let gives = self.resolve(&gives);
        let whole = self.show(&gives);
        shown.iter().find(|shown| **shown == whole || self.is_one_of(&gives, shown)).map(|shown| (def, shown.clone()))
    }

    /// `print (f x)`, where the `print` has the error.
    fn printed(&self, print: &Span) -> Option<NodeId> {
        let is_print = |(span, of): &(Span, outside::Use)| span == print && matches!(of, outside::Use::Outside(_));
        self.uses.iter().find(|used| is_print(used))?;
        let after = print.end..print.end + " (".len() + 1;
        let next = self.uses.iter().filter_map(|(span, of)| match of {
            outside::Use::Function(n) if after.contains(&span.start) => Some((span.end, *n)),
            _ => None,
        });
        next.max_by_key(|n| n.0).map(|n| n.1)
    }

    /// Is `shown` a `T?` or a `Vector<T>`, where the function has type parameters?
    fn is_one_of(&self, t: &Ty, shown: &str) -> bool {
        let is_open = |t: &Ty| matches!(self.resolve(t), Ty::Param(_) | Ty::Var(_));

        match t {
            Ty::Con(n, of) if of.iter().any(is_open) && n == "Option" => shown.ends_with('?'),
            Ty::Con(_, of) if of.iter().any(is_open) => {
                let whole = self.show(t);
                whole.split_once('<').is_some_and(|(name, _)| shown.starts_with(&format!("{name}<")))
            }
            _ => false,
        }
    }

    /// What the `let` of the name here gives it.
    fn value_of_name(&self, at: &Span) -> Option<&'a Expr> {
        let of = self.names_of_lets.iter().find(|(name, _)| name == at)?.1;
        Some(self.lets[of].value)
    }
}

fn last_value(body: &Expr) -> Option<&Expr> {
    match &body.kind {
        ExprKind::Block(all) => match all.last()? {
            Stmt::Expr(e) | Stmt::Return { value: Some(e), guard: None, .. } => last_value(e),
            _ => None,
        },
        ExprKind::If { then, else_: Some(other), .. } | ExprKind::IfLet { then, else_: Some(other), .. } => {
            first_of([&**then, other].into_iter())
        }
        ExprKind::Match { arms, .. } => first_of(arms.iter().map(|a| &a.body)),
        _ => Some(body),
    }
}

/// The side that says the most: a `None` has no type of its own.
fn first_of<'e>(sides: impl Iterator<Item = &'e Expr> + Clone) -> Option<&'e Expr> {
    let is_none = |e: &&Expr| matches!(&e.kind, ExprKind::Name(n) if n == "None");
    let values = sides.filter_map(last_value);
    values.clone().find(|e| !is_none(e)).or(values.clone().next())
}
