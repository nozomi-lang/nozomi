//! Which types a program prints and copies. `rustc` checks the `nz::Show` and the `Clone` of each
//! type, and in most programs nothing prints or copies most of them.
//!
//! What asks for them is a hole in a text, a value behind a `dyn`, what `main` fails with, these few
//! of the runtime, and the functions that stay generic, which say it in their bounds. If a type is
//! asked for, so is all that it has in it.

use crate::core::*;
use crate::link::{CORE_MAP, CORE_STRING};
use crate::lower::is_rust;
use nozomi_syntax::table::{HashSet, New};

/// The functions of the runtime that print what they get.
const PRINTS: [&str; 5] = ["print", "eprint", "assert", "items.join", "result.unwrap"];
/// The same for those that copy it.
const COPIES: [&str; 4] = ["clone", "alloc_filled", "part.fill", "steps.windows"];

pub(super) struct Asked<'a> {
    program: &'a Program,
    printed: HashSet<&'a Ty>,
    copied: HashSet<&'a Ty>,
    has_all: bool,
}

impl<'a> Asked<'a> {
    /// `has_all`: each type of the program itself is printed and copied. Then this only says which
    /// ones of Rust are printed.
    pub fn new(program: &'a Program, has_all: bool) -> Asked<'a> {
        let mut asked = Asked { program, printed: HashSet::new(), copied: HashSet::new(), has_all };

        if has_all {
            program.types.iter().for_each(|t| asked.print(&t.ty));
            program.dyns.iter().flat_map(|d| &d.impls).for_each(|(of, _)| asked.print(of));
        }

        for f in program.fns.iter() {
            if f.name == program.main || program.tests.contains(&f.name) {
                asked.print(&f.ret);
            }

            asked.expr(&f.body);
        }

        asked
    }

    pub fn is_printed(&self, t: &Ty) -> bool {
        self.printed.contains(t)
    }

    pub fn is_copied(&self, t: &Ty) -> bool {
        self.has_all || self.copied.contains(t)
    }

    /// Does this type of Rust need an `impl nz::Show`? In a build in pieces only the runtime can have
    /// it. So the types that it names are there too, and `rustc` compiles all of that again after a
    /// change in one of them. If it names none of the program, it always has one: it stays the same,
    /// and the first `print` of it doesn't change the runtime.
    pub fn is_rust_shown(&self, t: &Ty) -> bool {
        self.printed.contains(t) || self.has_all && !names_own(t)
    }

    fn print(&mut self, t: &'a Ty) {
        add(self.program, t, &mut self.printed);
    }

    fn copy(&mut self, t: &'a Ty) {
        add(self.program, t, &mut self.copied);
    }

    fn expr(&mut self, e: &'a Expr) {
        match &e.kind {
            Kind::Format(parts) => {
                for part in parts {
                    if let Part::Hole(x, _) = part {
                        self.print(&x.ty);
                    }
                }
            }
            Kind::Dyn(x) => self.print(&x.ty),
            // It prints both sides.
            Kind::Std("assert", xs) => xs[0].parts_ref(&mut |side| self.print(&side.ty)),
            Kind::Std(name, xs) if PRINTS.contains(name) => xs.iter().for_each(|x| self.print(&x.ty)),
            Kind::Std(name, xs) if COPIES.contains(name) => xs.iter().for_each(|x| self.copy(&x.ty)),
            Kind::Call(name, xs) => {
                let copies = |f: &&Function| f.generics.iter().any(|(_, bounds)| bounds.iter().any(|b| b == "Clone"));

                if self.program.fns.get(name).filter(copies).is_some() {
                    xs.iter().map(|x| &x.ty).chain([&e.ty]).for_each(|t| self.copy(t));
                }
            }
            _ => {}
        }

        e.parts_ref(&mut |x| self.expr(x));
    }
}

/// Adds this type and all that it has in it.
fn add<'a>(program: &'a Program, t: &'a Ty, all: &mut HashSet<&'a Ty>) {
    if !all.insert(t) {
        return;
    }

    // Rust prints what is in a type of its own.
    if is_rust(t) {
        return;
    }

    t.inside().for_each(|t| add(program, t, all));

    // The library has the struct behind it.
    let itself = match t {
        Ty::Map(k, v) => program.types.get(&Ty::Named(CORE_MAP.into(), vec![(**k).clone(), (**v).clone()])),
        Ty::Str => program.types.get(&Ty::Named(CORE_STRING.into(), vec![])),
        t => program.types.get(t),
    };
    let Some(def) = itself else { return };
    all.insert(&def.ty);

    // A field with a type of Rust is printed without an `impl`: see `show_directly`.
    let is_asked = |f: &&Field| !is_rust(&f.ty);

    match &def.kind {
        TypeKind::Struct(fields) => fields.iter().filter(is_asked).for_each(|f| add(program, &f.ty, all)),
        TypeKind::Enum(variants) => {
            variants.iter().flat_map(|v| &v.fields).filter(is_asked).for_each(|f| add(program, &f.ty, all));
        }
    }
}

/// Does a type of Rust have one of the program in it, as `Json<Page>` has?
fn names_own(t: &Ty) -> bool {
    t.inside().any(|t| matches!(t, Ty::Named(..)) && !is_rust(t) || names_own(t))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A new function of the runtime that prints or copies what it gets has to be in the lists.
    #[test]
    fn the_lists_have_all_of_the_runtime() {
        // Only numbers, only from here, or for the parts of what is printed already.
        let others = ["int_clamp", "float_clamp", "payload", "fail", "not_true", "rust_debug"];
        let mut found = 0;

        for function in crate::rust::RUNTIME_SOURCES.iter().flat_map(|code| code.split("pub fn ").skip(1)) {
            let head = function.split(" {").next().unwrap();
            let (name, rest) = head.split_once(['<', '(']).unwrap();
            let is_known = |all: &[&str]| all.contains(&name) || all.contains(&name.replacen('_', ".", 1).as_str());

            if rest.contains("Show") && !name.starts_with("show_") && !others.contains(&name) {
                assert!(is_known(&PRINTS), "`{name}` prints what it gets");
                found += 1;
            }

            if ["T: Clone", "Item: Clone"].iter().any(|bound| rest.contains(bound)) && name != "own" {
                assert!(is_known(&COPIES), "`{name}` copies what it gets");
                found += 1;
            }
        }

        assert!(found > 4, "{found}");
    }
}
