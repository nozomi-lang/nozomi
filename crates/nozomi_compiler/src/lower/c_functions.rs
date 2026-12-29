//! The functions of an `extern` block.

use super::*;

impl Lowerer<'_> {
    /// The body of one: a call of the function in C. Its types are checked here, where names for
    /// other types are gone.
    pub(super) fn c_function(&mut self, def: &FnDef, params: &[(String, Ty)], ret: &Ty) -> Expr {
        let name = crate::link::short_name(&def.name);
        let given = params.iter().zip(&def.params).map(|((_, t), p)| (t, &p.ty, "take"));
        let result = Some((ret, &def.ret, "give")).filter(|r| *r.0 != Ty::Unit);

        for (ty, written, verb) in given.chain(result).filter(|(t, ..)| !is_in_c(t)) {
            let written = written.as_ref().map_or_else(|| ty.to_string(), crate::print::ty);
            let e = self.error("c-library", &def.span, format!("the C function `{name}` can't {verb} `{written}`"));
            e.help = Some(instead_of(ty, &written));
        }

        ex(Kind::C(name.into()), ret.clone(), &def.span)
    }
}

/// Is it the same in C and here?
fn is_in_c(t: &Ty) -> bool {
    match t {
        Ty::Int(name) => !matches!(*name, "i128" | "u128"),
        Ty::Float(_) | Ty::Bool | Ty::Ptr(..) => true,
        _ => false,
    }
}

fn instead_of(t: &Ty, written: &str) -> String {
    match t {
        Ty::Str => "a text of C is `*const u8`, or `*mut u8` if the function changes it".into(),
        Ty::Ref(t) if **t == Ty::Str => instead_of(t, written),
        Ty::Ref(_) => format!("write a pointer: `*const {}`", written.trim_start_matches('&')),
        Ty::RefMut(_) => format!("write a pointer: `*mut {}`", written.trim_start_matches("&mut ")),
        Ty::Char => "the `char` of C is `u8`, or `i8` where it can be negative".into(),
        Ty::Option(t) if matches!(**t, Ty::Ptr(..)) => {
            format!("write `{}`, and ask it `.is_null`", written.trim_end_matches('?'))
        }
        Ty::Named(..) => format!("write a pointer: `*mut {written}`"),
        _ => "C and Nozomi share numbers, `bool` and pointers".into(),
    }
}
