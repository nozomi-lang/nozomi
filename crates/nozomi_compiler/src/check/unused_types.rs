//! A type is looked at where something uses it. Nothing has to use a `type` line, a trait or an
//! `impl`, so the types in them are looked at here.

use super::*;

impl<'a> Checker<'a> {
    pub(super) fn check_unused_types(&mut self, items: &'a [Stmt]) {
        // What comes from a crate is as Rust has it.
        let is_own = |name: &str| !name.starts_with("Rust.");

        let before = self.errors.len();

        for item in items {
            match item {
                Stmt::Type(TypeItem { name, generics, ty: Some(ty), span, .. })
                    if is_own(name) && !self.is_library(span) =>
                {
                    let params = generics.iter().map(|g| (g.clone(), Ty::Error)).collect();
                    self.conv_type(ty, &params, span);
                }
                Stmt::Trait(t) if is_own(&t.name) && !self.is_library(&t.span) => {
                    self.check_trait_types(t);
                }
                Stmt::Impl(imp) if is_own(&crate::print::ty(&imp.ty)) && !self.is_library(&imp.span) => {
                    self.check_impl_types(imp)
                }
                _ => {}
            }
        }

        // Something may use them, and have the same errors.
        for error in self.errors.split_off(before) {
            if !self.errors.iter().any(|e| e.span == error.span && e.message == error.message) {
                self.errors.push(error);
            }
        }
    }

    fn check_trait_types(&mut self, t: &'a TraitDef) {
        let own = self.trait_self[&t.name].clone();

        for item in &t.items {
            match item {
                Stmt::Val(v) => drop(self.val_type(v, Some(own.clone()))),
                Stmt::Type(item) => item.bounds.iter().for_each(|tr| {
                    self.is_known_trait(tr, &item.span, false);
                }),
                _ => {}
            }
        }
    }

    fn check_impl_types(&mut self, imp: &'a ImplDef) {
        let params = self.params_of_impl(imp);
        let Type::Path { segments, args } = &imp.ty else { return };
        let name = segments.join(".");

        if self.params_of(&name).is_none() && !params.contains_key(&name) {
            self.known_type(&name, &imp.span);
        }

        self.most_types(&name, args.len(), &imp.span);

        for arg in args {
            self.conv_arg(&name, arg, &params, &imp.span);
        }
    }
}
