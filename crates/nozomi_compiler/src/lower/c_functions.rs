//! The functions and the structs of an `extern` block.

use super::*;

impl Lowerer<'_> {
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

    /// Is it the same in C and here?
    fn is_in_c(&self, t: &Ty) -> bool {
        match t {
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
            Ty::Named(name, _) if self.structs.get(name).is_some_and(|s| s.is_c) => {
                format!("write its fields in the block, or a pointer: `*mut {written}`")
            }
            Ty::Named(..) => "a struct for C is in an `extern` block, where it has the layout of C".into(),
            _ => "C and Nozomi share numbers, `bool`, pointers, and the structs in an `extern` block".into(),
        }
    }
}
