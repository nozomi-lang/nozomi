//! `dyn &circle`, and the methods that each such value brings.

use super::*;
use crate::core::DynMethod;
use crate::rust_crates::{trait_of_dyn, Text};

impl<'a> Lowerer<'a> {
    /// A borrow as a `&dyn Shape` or a `&mut dyn Shape`.
    pub(super) fn as_dyn(&mut self, x: Expr, to: Ty) -> Expr {
        let x = self.mut_of_value(x);
        let of = x.ty.strip().clone();

        if of == to {
            return x;
        }

        if matches!(&to, Ty::Named(n, _) if trait_of_dyn(n).is_some()) {
            return self.as_rust_dyn(x, &of, to);
        }

        let pair = (of, to.clone());

        if !self.dyns.contains(&pair) {
            self.dyns.push(pair);
        }

        let ty = if matches!(x.ty, Ty::RefMut(_)) { Ty::RefMut(bx(to)) } else { to.by_ref() };
        let span = x.span.clone();
        ex(Kind::Dyn(bx(x)), ty, &span)
    }

    /// The same for a trait of a crate, for which Rust gets the value as in a call.
    fn as_rust_dyn(&mut self, x: Expr, of: &Ty, to: Ty) -> Expr {
        let span = x.span.clone();
        let is_new_text = matches!(&x.kind, Kind::Ref(of) if of.ty == Ty::Str && !is_place(of));

        let t = match self.crates.inside(of) {
            RustTy::Text(_) if !is_new_text => RustTy::Ref(false, RustTy::Text(Text::Str).boxed()),
            RustTy::Vec(item) if item.is_same() && !item.holds_borrow() => {
                RustTy::Ref(false, RustTy::Slice(item).boxed())
            }
            t => self.settled_type(&t),
        };

        let ty = match &x.ty {
            Ty::RefMut(_) if !t.is_same() || t.holds_borrow() => {
                self.unsupported(&span, &format!("a `&mut dyn` of a Rust crate for a `{of}`"));
                return ex(Kind::Todo, Ty::RefMut(bx(to)), &span);
            }
            Ty::RefMut(_) => Ty::RefMut(bx(to)),
            _ => to.by_ref(),
        };
        let lent = RustTy::Ref(matches!(ty, Ty::RefMut(_)), t.boxed());

        if lent.lends_copies() {
            self.unsupported(&span, &format!("a `dyn` of a Rust crate for a `{of}`"));
            return ex(Kind::Todo, ty, &span);
        }

        ex(Kind::RustDyn(bx(x), lent), ty, &span)
    }

    pub(super) fn dyn_methods(&mut self, ty: &Ty) -> Vec<DynMethod> {
        let Ty::Named(n, _) = ty else { return vec![] };
        let defs: Vec<&'a FnDef> = self.t.methods.get(n).into_iter().flatten().map(|m| m.0).collect();
        defs.into_iter().map(|def| self.dyn_method(def, n, ty).1).collect()
    }

    /// A method as its `val` line has it, and the types a call gives it.
    fn dyn_method(&mut self, def: &'a FnDef, n: &str, ty: &Ty) -> (Vec<Ty>, DynMethod) {
        let check::Ty::Fn(ps, _) = self.t.fns[&(def as *const _)].clone() else { unreachable!() };
        let none = Subst::default();
        let given: Vec<Ty> =
            [ty.clone()].into_iter().chain(ps[1..].iter().map(|p| self.ty_with(&p.ty, &none))).collect();
        let (call, params, ret) = self.instance(def, Some(n.into()), None, given.clone(), None);
        (given, DynMethod { name: def.name.clone(), call, params, ret })
    }

    /// The function of `of` for each method of the `dyn` type `to`, and how
    /// it takes its parameters.
    pub(super) fn dyn_impl(&mut self, of: &Ty, to: &Ty) -> Vec<(String, Vec<Ty>)> {
        let Ty::Named(n, _) = to else { return vec![] };

        let name = match of {
            Ty::Named(n, _) => n.clone(),
            of => types::builtin_name(of).unwrap_or_default().to_string(),
        };

        let defs: Vec<&'a FnDef> = self.t.methods.get(n).into_iter().flatten().map(|m| m.0).collect();
        let mut out = Vec::new();

        for def in defs {
            let (mut given, method) = self.dyn_method(def, n, to);
            given[0] = of.clone();
            let Some(own) = self.method_of(&name, &def.name) else {
                self.unsupported(&def.span, &format!("`{}` as a method of a `dyn`", def.name));
                continue;
            };
            let (call, params, ret) =
                self.instance(own, Some(name.clone().into()), None, given, Some(method.ret.strip()));
            if ret != method.ret {
                let (is, needed) = if self.holds(&ret) { ("borrow", "value") } else { ("value", "borrow") };
                let message = format!("`{}` returns a {is}, but its `val` line says a {needed}", own.name);
                let e = self.error("move-out-of-borrow", &own.span, message);
                e.notes.push((def.span.clone(), "the `val` line".into()));
                e.help = Some("write the same type in both".into());
            }

            out.push((call, params));
        }

        out
    }
}
