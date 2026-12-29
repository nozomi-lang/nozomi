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

/// A struct whose fields the `.nzi` doesn't show: C has a pointer to it.
pub struct Hidden {
    /// `pricing_Basket_free`
    pub free: String,
    pub ty: Ty,
}

pub fn print_for_c<'a>(
    p: &'a Program,
    sources: &'a crate::link::Sources,
    copied: &'a HashSet<Span>,
    exports: &[ForC],
    hidden: &[Hidden],
) -> Output {
    let mut w = Printer::new(p, sources, copied);
    put!(w, "#![allow(warnings)]\n\nmod for_c {{\n    use super::*;\n");

    for (e, f) in exports.iter().map(|e| (e, &p.listed[e.number])) {
        // The header has the value of a constant.
        if f.constant.is_none() {
            w.for_c(e, f, hidden);
        }
    }

    for Hidden { free, ty } in hidden {
        let ty = w.ty(ty);
        put!(w, "\n    #[unsafe(no_mangle)]\n    pub unsafe extern \"C\" fn {free}(p: *mut {ty}) {{\n");
        put!(w, "        nz::c_free(p)\n    }}\n");
    }

    put!(w, "}}\n\n");
    let has_lanes = w.code();
    w.runtime(&[LIBRARY, FOR_C], has_lanes);
    w.output(vec![("lib.rs".into(), 0)])
}

impl Printer<'_> {
    fn for_c(&mut self, e: &ForC, f: &ListedFn, hidden: &[Hidden]) {
        let is_hidden = |t: &Ty| hidden.iter().any(|h| h.ty == *t);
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
                t if is_hidden(t) => {
                    typed.push(format!("{x}: *mut {}", self.ty(t)));
                    given.push(format!("nz::c_take({x}, {name})"));
                }
                t => {
                    typed.push(format!("{x}: {}", self.ty(t)));
                    given.push(x);
                }
            }
        }

        let (typed, given) = (typed.join(", "), given.join(", "));
        let call = format!("super::{}({given})", f.core);

        let (ret, call) = match &f.ret {
            t if is_hidden(t) => (format!("*mut {}", self.ty(t)), format!("nz::c_give({call})")),
            Ty::Option(t) if is_hidden(t) => {
                (format!("*mut {}", self.ty(t)), format!("{call}.map_or(std::ptr::null_mut(), nz::c_give)"))
            }
            t => (self.ty(t), call),
        };

        put!(self, "\n    #[unsafe(no_mangle)]\n    pub unsafe extern \"C\" fn {}({typed}) -> {ret} {{\n", e.name);
        put!(self, "        unsafe {{ {call} }}\n    }}\n");
    }
}
