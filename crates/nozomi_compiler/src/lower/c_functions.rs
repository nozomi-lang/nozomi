//! The functions and the structs of an `extern` block.

use super::*;

impl<'a> Lowerer<'a> {
    /// The body of one: a call of the function in C. Its types are checked here, where names for
    /// other types are gone.
    pub(super) fn c_function(&mut self, def: &FnDef, params: &[(String, Ty)], ret: &Ty) -> Expr {
        let name = crate::link::short_name(&def.name);
        let given = params.iter().zip(&def.params).map(|((_, t), p)| (t, &p.ty, "take"));
        let result = Some((ret, &def.ret, "give")).filter(|r| *r.0 != Ty::Unit);

        for (ty, written, verb) in given.chain(result) {
            if !self.is_in_c(ty) {
                let written = written.as_ref().map_or_else(|| ty.to_string(), crate::print::ty);
                let help = self.instead_of(ty, &written);
                let message = format!("the C function `{name}` can't {verb} `{written}`");
                self.error("c-library", &def.span, message).help = Some(help);
            }
        }

        ex(Kind::C(name.into()), ret.clone(), &def.span)
    }

    /// Looks whether C knows the types of the fields.
    pub(super) fn c_struct(&mut self, def: &StructDef) {
        if !def.is_c {
            return;
        }

        let name = crate::link::short_name(&def.name);
        let variants = self.variants(&Ty::Named(def.name.clone(), Vec::new()));

        for (field, (field_name, written)) in variants.iter().flat_map(|v| &v.fields).zip(&def.fields) {
            if !self.is_in_c(&field.ty) {
                let written = crate::print::ty(written);
                let help = self.instead_of(&field.ty, &written);
                let message = format!("the field `{field_name}` of the C struct `{name}` can't be `{written}`");
                self.error("c-library", &def.span, message).help = Some(help);
            }
        }
    }

    /// `fun a b -> …` or the name of a function, for C to call. Only its address goes there, so
    /// there is no place for a variable from outside.
    pub(super) fn callback(&mut self, a: &Arg<'a>, function: &Ty, written: Option<&Type>, span: &Span) -> Expr {
        let as_c = Ty::Ptr(bx(function.clone()), false);

        let a = match a {
            Arg::Ast(e) if matches!(written, Some(Type::Option(_))) => match &e.kind {
                ExprKind::Name(none) if none == "None" => return ex(Kind::Std("c.callback", vec![]), as_c, span),
                ExprKind::Call(some, given) if matches!(&some.kind, ExprKind::Name(n) if n == "Some") => {
                    Arg::Ast(&given[0].value)
                }
                _ => return self.no_callback(&e.span, as_c, span),
            },
            Arg::Core(x) if matches!(x.ty, Ty::Option(_)) => return self.no_callback(&x.span, as_c, span),
            a => a.clone(),
        };

        let around: HashSet<String> = self.cx.vars.keys().cloned().collect();
        let mut closure = self.arg_to_lend(&a, Some(function));

        if matches!(closure.ty, Ty::Stored(_)) {
            let e = self.error("c-library", &closure.span, "a function that C calls can't be made by a call");
            e.help = Some("C only gets the address of a function: write a `fun` here, or a function's name".into());
        }

        let mut outside = None;
        locals(&mut closure, &mut |name, span| {
            if around.contains(name) && outside.is_none() {
                outside = Some((name.to_string(), span.clone()));
            }
        });

        if let Some((name, span)) = outside {
            let message = format!("a function that C calls can't use {} from outside", shown(&name));
            self.error("c-library", &span, message).help = Some(
                "C only gets the address of the function. Give the value through the `void *` that such a library \
                 hands on: `C.pointer &mut value`, and `C.value` in the function"
                    .into(),
            );
        }

        ex(Kind::Std("c.callback", vec![closure]), as_c, span)
    }

    fn no_callback(&mut self, given: &Span, as_c: Ty, span: &Span) -> Expr {
        let e = self.error("c-library", given, "C has to know here which function it calls");
        e.help = Some("write `Some` with the function, or `None`".into());
        ex(Kind::Std("c.callback", vec![]), as_c, span)
    }

    /// Is it the same in C and here?
    fn is_in_c(&self, t: &Ty) -> bool {
        match t {
            Ty::Ptr(of, _) if matches!(**of, Ty::Fn(..)) => {
                let Ty::Fn(params, ret) = &**of else { unreachable!() };
                params.iter().all(|t| self.is_in_c(t)) && (**ret == Ty::Unit || self.is_in_c(ret))
            }
            Ty::Int(name) => !matches!(*name, "i128" | "u128"),
            Ty::Float(_) | Ty::Bool | Ty::Ptr(..) => true,
            Ty::Named(name, _) => self.structs.get(name).is_some_and(|s| s.is_c && !s.fields.is_empty()),
            _ => false,
        }
    }

    fn instead_of(&self, t: &Ty, written: &str) -> String {
        match t {
            Ty::Str => "a text of C is `*const u8`, or `*mut u8` if the function changes it".into(),
            Ty::Ref(t) if **t == Ty::Str => self.instead_of(t, written),
            Ty::Ref(_) => format!("write a pointer: `*const {}`", written.trim_start_matches('&')),
            Ty::RefMut(_) => format!("write a pointer: `*mut {}`", written.trim_start_matches("&mut ")),
            Ty::Char => "the `char` of C is `u8`, or `i8` where it can be negative".into(),
            Ty::Option(t) if matches!(**t, Ty::Ptr(..)) => {
                format!("write `{}`, and ask it `.is_null`", written.trim_end_matches('?'))
            }
            Ty::Ptr(of, _) | Ty::Stored(of) if matches!(**of, Ty::Fn(..)) => self.instead_of(of, written),
            Ty::Option(of) if called_by_c(of).is_some() => self.instead_of(of, written),
            Ty::Fn(params, ret) => match params.iter().chain([&**ret]).find(|t| **t != Ty::Unit && !self.is_in_c(t)) {
                Some(t) => self.instead_of(t, &t.to_string()),
                None => "only a parameter can be a function: write `*const ()`".into(),
            },
            Ty::Named(name, _) if self.structs.get(name).is_some_and(|s| s.is_c) => {
                format!("write its fields in the block, or a pointer: `*mut {written}`")
            }
            Ty::Named(..) => "a struct for C is in an `extern` block, where it has the layout of C".into(),
            _ => "C and Nozomi share numbers, `bool`, pointers, and the structs in an `extern` block".into(),
        }
    }
}

/// What C gets for a parameter: a function is an address there.
pub(super) fn c_param(t: Ty) -> Ty {
    match called_by_c(&t) {
        Some(function) => Ty::Ptr(bx(function.clone()), false),
        None => t,
    }
}

/// The function in `A -> B` or `(A -> B)?`.
fn called_by_c(t: &Ty) -> Option<&Ty> {
    match t {
        Ty::Fn(..) => Some(t),
        Ty::Stored(t) | Ty::Option(t) => called_by_c(t),
        _ => None,
    }
}

/// Every variable that `e` uses.
fn locals(e: &mut Expr, found: &mut dyn FnMut(&str, &Span)) {
    if let Kind::Local(name) = &e.kind {
        found(name, &e.span);
    }

    e.parts(&mut |x| locals(x, found));
}
