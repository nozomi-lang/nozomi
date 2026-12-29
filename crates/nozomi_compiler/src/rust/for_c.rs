//! A library for C code: the translated program, and a function with the name that C calls for
//! each one that the `.nzi` lists.

use super::*;

/// A function in C.
pub struct ForC {
    /// `pricing_total`
    pub name: String,
    pub docs: Vec<String>,
    /// Which parameters the `.nzi` borrows. A small value goes to Nozomi's function as it is,
    /// also if it says `&Item`.
    pub borrowed: Vec<bool>,
    /// The number of the function in `Program::listed`.
    pub number: usize,
}

pub fn print_for_c<'a>(
    p: &'a Program,
    sources: &'a crate::link::Sources,
    copied: &'a HashSet<Span>,
    exports: &[ForC],
) -> Output {
    let mut w = Printer::new(p, sources, copied);
    put!(w, "#![allow(warnings)]\n\nmod for_c {{\n    use super::*;\n");
    exports.iter().for_each(|e| w.for_c(e, &p.listed[e.number]));
    put!(w, "}}\n\n");
    let has_lanes = w.code();
    w.runtime(&[LIBRARY, FOR_C], has_lanes);
    w.output(vec![("lib.rs".into(), 0)])
}

impl Printer<'_> {
    fn for_c(&mut self, e: &ForC, f: &ListedFn) {
        let (mut typed, mut given) = (Vec::new(), Vec::new());

        for (i, ((name, t), is_borrowed)) in f.params.iter().zip(&e.borrowed).enumerate() {
            let x = format!("p{i}");
            // For what it says about a null pointer.
            let name = format!("[{:?}, {name:?}]", e.name);

            match t {
                Ty::RefMut(t) => {
                    typed.push(format!("{x}: *mut {}", self.ty(t)));
                    given.push(format!("nz::c_borrow_mut({x}, {name})"));
                }
                t if *is_borrowed => match t.strip() {
                    Ty::Str => {
                        typed.push(format!("{x}: *const u8, {x}_len: usize"));
                        given.push(format!("nz::c_text({x}, {x}_len, {name})"));
                    }
                    Ty::Vector(item) => {
                        typed.push(format!("{x}: *const {}, {x}_len: usize", self.ty(item)));
                        given.push(format!("nz::c_items({x}, {x}_len, {name})"));
                    }
                    of => {
                        let is_lent = matches!(t, Ty::Ref(_));
                        typed.push(format!("{x}: *const {}", self.ty(of)));
                        given.push(format!("{}nz::c_borrow({x}, {name})", if is_lent { "" } else { "*" }));
                    }
                },
                t => {
                    typed.push(format!("{x}: {}", self.ty(t)));
                    given.push(x);
                }
            }
        }

        let (typed, given, ret) = (typed.join(", "), given.join(", "), self.ty(&f.ret));
        put!(self, "\n    #[unsafe(no_mangle)]\n    pub unsafe extern \"C\" fn {}({typed}) -> {ret} {{\n", e.name);
        put!(self, "        unsafe {{ super::{}({given}) }}\n    }}\n", f.core);
    }
}
