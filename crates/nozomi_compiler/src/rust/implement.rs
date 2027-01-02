//! `impl ::my_engine::System for Physics`: Rust calls the methods of the program. The type
//! itself has the `impl`, so nothing goes around a value. Text and lists are converted.

use super::*;
use crate::ast::Span;
use crate::core::{RustImpl, RustMethod};
use crate::rust_crates::{rust_word, Asks, Derives, Text};

/// A parameter: what makes the value that Nozomi has, how a call names it, and whether that
/// is a borrow.
struct Given {
    made: Option<String>,
    name: String,
    is_borrow: bool,
}

impl Printer<'_> {
    pub(super) fn rust_impls(&mut self, t: &TypeDef) {
        let Ty::Named(n, _) = &t.ty else { return };
        let is_runtime = crate::link::is_single(n) || [crate::link::CORE_MAP, crate::link::CORE_STRING].contains(&&**n);
        let is_core = matches!(self.crates.inside(&t.ty), RustTy::Core(_));

        if self.crates.is_used() && is_core && !is_runtime && generics(&t.ty).is_empty() {
            self.shows(t);
        }

        for i in &t.rust_impls {
            self.rust_impl(&t.ty, i);
        }
    }

    /// `Debug`, `Display` and `Default` of Rust, which give what Nozomi would.
    fn shows(&mut self, t: &TypeDef) {
        let (lifetimes, name) = self.name_in_impl(&t.ty);
        let start = |tr: &str| {
            let head = format!("impl{lifetimes} ::std::fmt::{tr} for {name}");
            format!("{head} {{ fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result")
        };
        put!(self, "{} {{ nz::rust_debug(self, f) }} }}\n", start("Debug"));

        if let Some(shown) = &t.display {
            let itself = if t.copy { "*self" } else { "self" };
            put!(self, "{} {{ f.pad(&nz::rust_text({shown}({itself}))) }} }}\n", start("Display"));
        }

        if let Some(default) = &t.default {
            put!(self, "impl{lifetimes} Default for {name} {{ fn default() -> Self {{ {default}() }} }}\n");
        }
    }

    /// The lifetimes of a type and its whole name.
    fn name_in_impl(&self, ty: &Ty) -> (String, String) {
        let (lifetimes, _) = self.lifetimes_of(ty);

        if self.program.holds(ty) && !self.crates.is_hidden(ty) {
            (lifetimes.clone(), format!("{}{lifetimes}", self.names[ty]))
        } else {
            (String::new(), self.rust_ty(&self.crates.inside(ty)))
        }
    }

    fn rust_impl(&mut self, ty: &Ty, i: &RustImpl) {
        // Nothing gives Rust a value of it.
        if matches!(i.itself, RustTy::Twin(_)) && !self.program.twins.contains(ty) {
            return;
        }

        let about = &self.crates.traits[&i.tr];
        let (lifetimes, name) = self.name_in_impl(ty);

        put!(self, "impl{lifetimes} {} for {name} {{\n", about.path);

        for (name, t) in &i.types {
            put!(self, "    type {} = {};\n", rust_word(name), self.rust_ty(t));
        }

        for m in &i.methods {
            self.rust_method(m, &format!("fn {}", rust_word(&m.name)));
        }

        put!(self, "}}\n\n");
    }

    /// The functions that the attributes of a type name. `attribute_for_rust` writes their names.
    pub(super) fn attribute_fns(&mut self, t: &TypeDef) {
        // In a crate for Rust, the type is in another module.
        let open = if self.open.is_empty() { "pub(crate) " } else { self.open };

        for (i, m) in t.attribute_fns.iter().enumerate() {
            let head = format!("{open}fn attribute_{i}_of_{}", self.names[&t.ty]);
            let start = self.out.len();
            self.rust_method(m, &head);
            self.map.push((start..self.out.len(), m.span.clone()));
        }
    }

    /// An attribute, with what Rust calls the functions of the program in it.
    pub(super) fn attribute_for_rust(&self, of: &Ty, derives: &Derives, (text, span): &(String, Span)) -> String {
        let mut text = text.clone();

        for (i, f) in derives.functions.iter().enumerate().rev().filter(|(_, f)| span.contains(&f.span.start)) {
            // In a text it is only the name.
            let is_called = f.asks == Asks::Value && !text[..f.span.start - span.start].ends_with('"');
            let call = if is_called { "()" } else { "" };
            let name = format!("{}::attribute_{i}_of_{}{call}", self.root, self.names[of]);
            text.replace_range(f.span.start - span.start..f.span.end - span.start, &name);
        }

        text
    }

    /// `head` is what comes before the parameters.
    fn rust_method(&mut self, m: &RustMethod, head: &str) {
        let is_lent = |i: usize| m.gives.holds_borrow() && m.lends.contains(&i);
        let mut typed = Vec::new();
        let mut made = String::new();
        let mut args = Vec::new();

        for (i, (t, needs)) in m.params.iter().zip(&m.needs).enumerate() {
            let is_self = i == 0 && m.has_self;
            let name = if is_self { "self".to_string() } else { format!("a{i}") };
            let given = self.given_by_rust(&name, t);

            typed.push(match t {
                RustTy::Ref(changes, _) if is_self => {
                    format!("&{}{}self", if is_lent(i) { "'r " } else { "" }, if *changes { "mut " } else { "" })
                }
                _ if is_self => "self".to_string(),
                t => format!("{name}: {}", if is_lent(i) { with_lifetime(&self.rust_ty(t)) } else { self.rust_ty(t) }),
            });

            if let Some(value) = &given.made {
                made += &format!("        let mut a{i} = {value};\n");
            }

            args.push(match needs {
                Ty::Ref(_) | Ty::RefMut(_) if given.is_borrow => given.name,
                needs if is_wide(needs) => format!("nz::lend(&{})", given.name),
                Ty::Ref(_) => format!("&{}", given.name),
                Ty::RefMut(_) => format!("&mut {}", given.name),
                _ if given.is_borrow => format!("*{}", given.name),
                _ => given.name,
            });
        }

        let ret = match (&m.gives, &m.error) {
            (RustTy::Result(t, _), Some([error, _])) => format!("Result<{}, {error}>", self.rust_ty(t)),
            (t, _) if t.holds_borrow() => with_lifetime(&self.rust_ty(t)),
            (t, _) => self.rust_ty(t),
        };
        let lifetime = if m.gives.holds_borrow() { "<'r>" } else { "" };
        put!(self, "    #[inline]\n    {head}{lifetime}({}) -> {ret} {{\n{made}", typed.join(", "));
        put!(self, "        let r = ");
        self.note_picked(&m.core);
        put!(self, "{}({});\n", m.core, args.join(", "));

        let result = match (&m.gives, &m.error) {
            (RustTy::Result(t, _), Some([_, made])) => {
                let error = made.replace("{0}", "nz::rust_error(x)");
                format!("r.map(|x| {}).map_err(|x| {error})", self.give("x", t))
            }
            (t, _) if t.holds_borrow() => self.lend("r", t, m.ret.strip()),
            (t, _) => self.give("r", t),
        };
        put!(self, "        {result}\n    }}\n");
    }

    /// A value of Rust as Nozomi has it. Text and lists that are borrowed stay where they are if
    /// they can.
    fn given_by_rust(&self, name: &str, t: &RustTy) -> Given {
        let borrow = |name: String| Given { made: None, name, is_borrow: true };
        // In the body, `self` has a name that can be used for something else.
        let own = if name == "self" { "a0" } else { name };
        let made = |made: String, is_borrow: bool| {
            let name = if is_borrow { format!("{own}.value()") } else { own.to_string() };
            Given { made: Some(made), name, is_borrow }
        };

        match t {
            // A crate for Rust has Nozomi's own value in it.
            RustTy::Ref(changes, of) if matches!(&**of, RustTy::Twin(t) if self.crates.is_hidden(t)) => {
                borrow(format!("(&{}{name}.0)", if *changes { "mut " } else { "" }))
            }
            RustTy::Ref(true, of) if of.is_unboxed() || self.is_same(of) => borrow(name.into()),
            RustTy::Ref(true, of) => {
                let value = match &**of {
                    RustTy::Text(_) | RustTy::Vec(_) | RustTy::Map(..) | RustTy::Set(..) => {
                        format!("::std::mem::take({name})")
                    }
                    _ => format!("{name}.clone()"),
                };
                let (value, back) = (self.take(&value, of), self.give("x", of));
                // Also when the function stops halfway, what it changed goes back.
                made(format!("{{ let own = {value}; nz::PutBack::new(own, {name}, |x| {back}) }}"), true)
            }
            RustTy::Ref(false, of) => match &**of {
                RustTy::Prim(_) => Given { made: None, name: format!("(*{name})"), is_borrow: false },
                RustTy::Text(Text::Str | Text::String | Text::Cow) => borrow(format!("nz::Str(&{name}[..])")),
                RustTy::Text(_) => made(self.take(name, t), false),
                RustTy::Vec(item) | RustTy::Slice(item) | RustTy::Array(item, _) if self.is_same(item) => {
                    borrow(format!("nz::List(&{name}[..])"))
                }
                RustTy::Vec(item) | RustTy::Slice(item) | RustTy::Array(item, _) => {
                    made(self.take(&format!("{name}.iter().cloned()"), &RustTy::Iter(item.clone())), false)
                }
                RustTy::Map(..) | RustTy::Set(..) => made(self.copy_of_table(name, of), false),
                of if of.is_unboxed() || self.is_same(of) => borrow(name.into()),
                of => made(self.take(&format!("{name}.clone()"), of), false),
            },
            t => {
                let value = self.take(name, t);
                if value == name {
                    Given { made: None, name: name.into(), is_borrow: false }
                } else {
                    made(value, false)
                }
            }
        }
    }
}

/// `&'r str` for `&str`, and `Option<&'r str>` for `Option<&str>`.
fn with_lifetime(ty: &str) -> String {
    ty.replacen('&', "&'r ", 1)
}
