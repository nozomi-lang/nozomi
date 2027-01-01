//! What a library for C has in it: the functions and types that its `.nzi` lists
//! (`export/c.rs`), and why C can't have one of them.

use super::listed::{named, ListedAs};
use super::*;
use crate::link::is_duration;

impl<'a> Lowerer<'a> {
    pub(super) fn listed_for_c(&mut self, listed: &Listed) -> Vec<ListedFn> {
        for (name, _, span) in &listed.types {
            self.struct_for_c(name, span, listed);
        }

        // What is wrong with a type is also wrong with each function that has it.
        if !self.notes.errors.is_empty() {
            return Vec::new();
        }

        let mut all = Vec::new();

        for (number, (name, part, span)) in listed.parts.iter().enumerate() {
            let (def, of, shown) = match part {
                ListedAs::Const => {
                    all.push(self.constant_for_c(name, span));
                    continue;
                }
                ListedAs::Method(of) => {
                    let methods = self.t.methods.get(of).into_iter().flatten();
                    let def = methods.filter(|m| m.1.is_none() && m.0.name == *name).map(|m| m.0).next();
                    let shown = format!("{}.{name}", crate::link::short_name(of));
                    (def.expect("the linker found it"), Some(of.clone()), shown)
                }
                _ => (self.function_of_main(name), None, name.clone()),
            };
            all.push(self.function_for_c(def, of, &shown, span, listed, number));
        }

        all
    }

    fn struct_for_c(&mut self, name: &str, span: &Span, listed: &Listed) {
        let ty = self.named(name, vec![]);

        if listed.hidden.iter().any(|n| n == name) {
            return;
        }

        let fields: Vec<Field> = self.variants(&ty).into_iter().flat_map(|v| v.fields).collect();
        let short = crate::link::short_name(name);

        if let Some((f, help)) = fields.iter().find_map(|f| Some((f, self.not_for_c(&f.ty, listed)?))) {
            self.refuse_for_c(short, span, &format!("its field `{}` is a `{}`", f.name, written(&f.ty)), &help);
        } else if self.trait_fn(&ty, "Drop").is_some() {
            let help = format!("write `struct {short}` without its fields in `{}`", listed.file);
            self.refuse_for_c(short, span, "it has an `impl Drop`, and C copies it", &help);
        }
    }

    fn constant_for_c(&mut self, name: &str, span: &Span) -> ListedFn {
        let (constant, _) = self.constant(name, span);

        if constant.constant.as_ref().and_then(crate::export::c::constant).is_none() {
            let why = format!("it is a `{}` that C can't write as a constant", written(&constant.ret));
            self.refuse_for_c(name, span, &why, "list a function that gives it");
        }

        constant
    }

    fn function_for_c(
        &mut self,
        def: &'a FnDef,
        of: Option<String>,
        shown: &str,
        span: &Span,
        listed: &Listed,
        number: usize,
    ) -> ListedFn {
        let wrong = match () {
            _ if def.is_async => Some(("it is `async`", "list a function that waits for it")),
            _ if !functions::is_concrete(&self.t.fns[&(def as *const _)]) => {
                Some(("it is generic", "list a function for each type that C needs"))
            }
            _ => None,
        };

        if let Some((why, help)) = wrong {
            self.refuse_for_c(shown, span, why, help);
            return ListedFn::new(String::new(), vec![], Ty::Unit, span);
        }

        let (core, types, ret) = self.root(of, def);
        let f = ListedFn::new(core, named(def, types, listed, number), ret, span);

        for (_, t) in &f.params {
            if let Some(help) = self.param_not_for_c(t, listed) {
                self.refuse_for_c(shown, span, &format!("it takes a `{}`", written(t)), &help);
                return f;
            }
        }

        if let Some(help) = self.result_not_for_c(&f.ret, listed) {
            self.refuse_for_c(shown, span, &format!("it gives a `{}`", written(&f.ret)), &help);
        }

        f
    }

    fn refuse_for_c(&mut self, name: &str, span: &Span, why: &str, help: &str) {
        let message = format!("`{name}` can't be in a library for C: {why}");
        self.error("not-for-c", span, message).help = Some(help.into());
    }

    /// A borrow is a pointer in C, and one of a text or a list also has a length.
    fn param_not_for_c(&self, t: &Ty, listed: &Listed) -> Option<String> {
        match t {
            Ty::Str | Ty::Vector(_) => Some(format!("write a `&{t}`")),
            Ty::RefMut(of) if matches!(**of, Ty::Str | Ty::Vector(_)) => Some(space_for(of)),
            Ty::Ref(of) => match &**of {
                Ty::Str => None,
                Ty::Vector(item) if matches!(item.strip(), Ty::Str | Ty::Vector(_)) => {
                    Some("write a function that takes them one at a time".into())
                }
                Ty::Vector(item) => self.not_for_c(item, listed),
                of if is_hidden(of, listed) => None,
                of => self.not_for_c(of, listed),
            },
            Ty::RefMut(t) if is_hidden(t, listed) => None,
            Ty::RefMut(t) => self.not_for_c(t, listed),
            Ty::Option(t) if is_hidden(t, listed) => Some(format!("write a function that takes the `{t}`")),
            t if is_hidden(t, listed) => None,
            t => self.not_for_c(t, listed),
        }
    }

    fn result_not_for_c(&self, t: &Ty, listed: &Listed) -> Option<String> {
        match t {
            Ty::Unit => None,
            Ty::Str | Ty::Vector(_) => Some(space_for(t)),
            Ty::Result(of, _) if is_hidden(of, listed) => {
                Some(format!("write a `{of}?`, a null pointer if something went wrong"))
            }
            Ty::Option(of) if is_hidden(of, listed) => None,
            t if is_hidden(t, listed) => None,
            t => self.not_for_c(t, listed),
        }
    }

    /// What helps, if a value of this type can't go to C or come from there.
    fn not_for_c(&self, t: &Ty, listed: &Listed) -> Option<String> {
        let file = &listed.file;

        Some(match t {
            Ty::Int("i128" | "u128") => "C has no number of 128 bits: write two `u64`".into(),
            Ty::Int(_) | Ty::Float(_) | Ty::Bool => return None,
            Ty::Ptr(to, _) => match &**to {
                Ty::Unit => return None,
                to if is_hidden(to, listed) => return None,
                Ty::Named(..) if self.not_for_c(to, listed).is_some() => "write `*mut ()`, a `void *` in C".into(),
                to => return self.not_for_c(to, listed),
            },
            t if is_hidden(t, listed) => {
                format!("C has only a pointer to it, `*mut {t}`: write its fields in `{file}`")
            }
            Ty::Named(n, _) if listed.types.iter().any(|t| t.0 == *n) => return None,
            Ty::Named(n, _) if is_duration(n) => {
                "write a `u64`, such as its milliseconds: `millis n` makes one, and `time.as_millis` gives them".into()
            }
            Ty::Named(n, args) if args.is_empty() && self.enums.contains_key(n) => {
                "write a number that stands for it, such as an `i32`".into()
            }
            Ty::Named(n, args) if args.is_empty() && self.structs.contains_key(n) => {
                format!("write the struct in `{file}`, with its fields, or without them for a pointer in C")
            }
            Ty::Char => "write a `u32`, the number of the character".into(),
            Ty::Str => "write a `*const u8`, and read it with `C.read_text`".into(),
            Ty::Vector(t) => format!("write a `*const {t}` and a `usize`, and read them with `C.list`"),
            Ty::Option(t) if matches!(**t, Ty::Ptr(..)) => format!("write `{}`, and ask it `.is_null`", written(t)),
            Ty::Option(t) => format!("write a `bool` that says whether there is one, and a `&mut {t}` for the value"),
            Ty::Result(t, _) => format!("write an `i32` that says what went wrong, and a `&mut {t}` for the value"),
            Ty::Tuple(_) => format!("write a struct with these fields in `{file}`"),
            Ty::Ref(t) | Ty::RefMut(t) => format!("write the `{t}` itself, or a pointer to it"),
            Ty::Lazy(_) => "make a Vector of its items, and see how C gets that".into(),
            Ty::Fn(..) | Ty::Stored(_) => "take what the function would give, as a number or a struct".into(),
            _ => format!("keep it in a struct that `{file}` shows without its fields, and give a pointer to that"),
        })
    }
}

fn is_hidden(t: &Ty, listed: &Listed) -> bool {
    matches!(t, Ty::Named(n, _) if listed.hidden.contains(n))
}

/// C can't free or grow what Nozomi has.
fn space_for(t: &Ty) -> String {
    let item = if let Ty::Vector(item) = t { written(item) } else { "u8".into() };
    format!("take a `*mut {item}` and a `usize`, the space that C has for it, and write it there")
}

/// A type as a `.nzi` has it.
fn written(t: &Ty) -> String {
    match t {
        Ty::Ptr(to, is_mut) => format!("*{} {}", if *is_mut { "mut" } else { "const" }, written(to)),
        Ty::Ref(t) if matches!(**t, Ty::Fn(..)) => t.to_string(),
        t => t.to_string(),
    }
}
