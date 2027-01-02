//! What a crate for Rust code has in it: the functions and types that its
//! `.nzi` lists (`export.rs`), and why Rust can't have one of them.

use super::rust_calls::is_rust;
use super::*;
use crate::link::shared_names::without_traits;
use crate::link::{is_duration, short_name};
use crate::rust_crates::{has_unwritable, near, trait_of_box, ITERATOR};

/// The names that an interface lists, and where.
#[derive(Default)]
pub struct Listed {
    pub file: String,
    pub types: Vec<(String, Vec<String>, Span)>,
    pub parts: Vec<(String, ListedAs, Span)>,
    /// The parameters that are a `&mut (u32 -> ())`: the part number, and the parameter index.
    pub changing: Vec<(usize, usize)>,
    /// It is for C, and not for Rust.
    pub is_for_c: bool,
    /// The types whose fields C doesn't see.
    pub hidden: Vec<String>,
}

/// What a name in the interface is, other than a type.
#[derive(Clone, PartialEq)]
pub enum ListedAs {
    Fn,
    Const,
    /// `impl Display for Item`, which has the name of the type.
    Impl(&'static str),
    /// `impl Item { val total : &self -> u64 }`, with the full name of the type.
    Method(String),
}

/// Help for a value that Rust gets a copy of, or that is borrowed.
const OWNED: &str = "give Rust the value itself";

const ONE_TYPE: &str = "list one that says the types, as in `val load : &String -> async String`";

/// The parameters with their names, or an empty one for a pattern.
pub(super) fn named(def: &FnDef, types: Vec<Ty>, listed: &Listed, number: usize) -> Vec<(String, Ty)> {
    let own = def.receiver.map(|_| "self".to_string());
    let names = def.params.iter().map(|p| match (&p.pat.kind, &p.label) {
        (_, Some(label)) => label.clone(),
        (ast::PatKind::Bind { name, .. }, _) => name.clone(),
        _ => String::new(),
    });
    let mut params: Vec<(String, Ty)> = own.into_iter().chain(names).zip(types).collect();

    for (_, i) in listed.changing.iter().filter(|(n, _)| *n == number) {
        if let Some((_, t)) = params.get_mut(*i).filter(|p| matches!(p.1.strip(), Ty::Fn(..))) {
            *t = Ty::RefMut(bx(t.strip().clone()));
        }
    }

    params
}

impl<'a> Lowerer<'a> {
    /// The parts of a crate for Rust, and the functions for constants that aren't one there.
    pub(super) fn listed(&mut self, listed: &Listed) -> (Vec<ListedFn>, Vec<Function>) {
        for (name, generics, span) in &listed.types {
            let param_tys: Vec<Ty> = generics.iter().map(|g| Ty::Param(g.clone())).collect();
            let ty = self.named(name, param_tys);

            if generics.is_empty() && self.crates.is_hidden(&ty) {
                self.need_twin(&ty);
                continue;
            }

            let fields: Vec<Field> = self.variants(&ty).into_iter().flat_map(|v| v.fields).collect();

            if !generics.is_empty() {
                let mut used = Vec::new();
                fields.iter().for_each(|f| f.ty.params(&mut used));
                if let Some(unused) = generics.iter().find(|g| !used.contains(g)) {
                    let why = format!("its type parameter `{unused}` isn't used in any field");
                    self.refuse(name, span, &why, "remove it, or use it in a field");
                    continue;
                }
            }

            let wrong = fields.iter().find_map(|f| Some((f, self.not_for_rust(&f.ty, listed)?)));

            if let Some((f, (why, help))) = wrong {
                self.refuse(name, span, &format!("in its field `{}`, {why}", f.name), &help);
            } else if self.trait_fn(&ty, "Drop").is_some() {
                self.refuse(name, span, "it has an `impl Drop`, and Rust would take it apart", "list another type");
            } else if generics.is_empty() {
                self.need_twin(&ty);
            }
        }

        for (name, generics, _) in &listed.types {
            if generics.is_empty() {
                self.check_rust_impls(name, listed);
            } else {
                self.refuse_generic_impls(name, generics);
            }
        }

        let (mut out, mut made) = (Vec::new(), Vec::new());

        // What is wrong with a type is also wrong with each function that has it.
        if !self.notes.errors.is_empty() {
            return (out, made);
        }

        for (number, (name, part, span)) in listed.parts.iter().enumerate() {
            let part = match part {
                ListedAs::Fn => self.free_function(self.function_of_main(name), span, listed, number),
                ListedAs::Const => {
                    let (constant, f) = self.constant(name, span);
                    let function = name.to_lowercase();

                    if f.is_some() && listed.parts.iter().any(|p| p.1 == ListedAs::Fn && p.0 == function) {
                        let why = format!("Rust gets it as a function, and there is another `{function}`");
                        self.refuse(name, span, &why, "give one of them another name");
                    }

                    made.extend(f);
                    self.check_result(&constant, name, listed);
                    constant
                }
                ListedAs::Impl(tr) => {
                    let methods = self.t.methods.get(name).into_iter().flatten();
                    let def = methods.filter(|m| m.1.as_deref() == Some(tr)).map(|m| m.0).next();
                    let (def, shown) = (def.expect("the linker found it"), format!("impl {tr} for {name}"));
                    self.listed_function(def, Some(name), &shown, span, listed, number)
                }
                ListedAs::Method(of) => {
                    let methods = self.t.methods.get(of).into_iter().flatten();
                    let def = methods.filter(|m| m.1.is_none() && m.0.name == *name).map(|m| m.0).next();
                    let def = def.expect("the linker found it");
                    let shown = format!("{}.{name}", crate::link::short_name(of));
                    self.method_function(def, of, &shown, span, listed, number)
                }
            };
            out.push(part);
        }

        (out, made)
    }

    /// What Rust traits ask of a type that the crate shows. Rust has each `impl` of the program, also
    /// one that isn't listed.
    fn check_rust_impls(&mut self, name: &String, listed: &Listed) {
        let crates = self.crates;
        let ty = self.named(name, vec![]);
        let mut traits: Vec<_> =
            crates.traits.iter().filter(|t| t.0 != ITERATOR && t.1.of.contains_key(name)).collect();
        traits.sort_by_key(|t| t.0);

        for (full, tr) in traits {
            let shown = format!("impl {} for {}", short_name(full), short_name(name));
            let span = &tr.of[name];

            for item in &tr.types {
                let is = self.item_of(&ty, item);

                if let Some((why, help)) = self.not_for_rust(&is, listed) {
                    self.refuse(&shown, span, &format!("in its type `{item}`, {why}"), &help);
                }
            }

            let needed = tr.types.iter().map(|item| (self.item_of(&ty, item), item.as_str()));
            let needed: Vec<_> = needed.chain([(ty.clone(), "Self")]).collect();

            for (of, item) in needed {
                if let Some(lacks) = tr.needs[item].iter().find(|tr| self.is_unlisted(&of, tr, listed)) {
                    let why = format!("it needs `impl {lacks} for {of}`, which `{}` doesn't list", listed.file);
                    self.refuse(&shown, span, &why, "list that one too");
                }
            }

            if crates.is_hidden(&ty) {
                continue;
            }

            let not_copied = self.not_copied(&ty).map(|(why, _)| why);
            let methods = self.t.methods.get(name).into_iter().flatten();
            let methods = methods.filter(|m| m.1.as_ref() == Some(full)).map(|m| m.0);

            let wrong = methods.filter(|m| m.receiver.is_some_and(|by| by != Receiver::Value)).find_map(|m| {
                let lends = tr.fns.get(&without_traits(&m.name)).is_some_and(|f| f.ret.holds_borrow());
                let lends = lends.then(|| format!("`{}` returns a borrow, and Rust has a copy of the value", m.name));
                Some((lends.or(not_copied.clone())?, &m.span))
            });

            if let Some((why, span)) = wrong {
                let help =
                    format!("leave out the fields of `{ty}` in `{}`, and Rust has the value itself", listed.file);
                self.refuse(&shown, span, &why, &help);
            }
        }
    }

    /// An `impl` is made for one type at a time, and Rust could pick any `T`.
    fn refuse_generic_impls(&mut self, name: &str, generics: &[String]) {
        let traits = self.crates.traits.iter().filter(|t| t.0 != ITERATOR);
        let mut impls: Vec<_> = traits.filter_map(|(full, tr)| Some((short_name(full), tr.of.get(name)?))).collect();
        impls.sort_by_key(|i| i.0);

        if impls.is_empty() {
            return;
        }

        let ty = self.named(name, generics.iter().map(|g| Ty::Param(g.clone())).collect());
        let why = format!("`{}` has type parameters", short_name(name));
        let help = format!("write it for a struct without them, which can have a `{}` in a field", short_name(name));

        for (tr, span) in impls {
            self.refuse(&format!("impl {tr} for {ty}"), span, &why, &help);
        }

        // Nothing else is wrong with it.
        self.notes.twins.insert(ty);
    }

    /// Has the type an `impl` of its own of this trait, which Rust doesn't get?
    fn is_unlisted(&mut self, t: &Ty, tr: &str, listed: &Listed) -> bool {
        let Ty::Named(n, _) = t else { return false };
        let is_it = |as_: &ListedAs| matches!(as_, ListedAs::Impl(own) if *own == tr);
        ["Display", "Eq", "Ord", "Default"].contains(&tr)
            && listed.types.iter().any(|l| l.0 == *n)
            && !listed.parts.iter().any(|(of, part, _)| of == n && is_it(part))
            && self.trait_def(t, tr).is_some()
    }

    /// `within` is a function of the language too, so the one of the main file is `Main.within`.
    pub(super) fn function_of_main(&self, name: &str) -> &'a FnDef {
        let own = || self.t.free_fns.get(&format!("{}{name}", crate::link::OWN));
        self.t.free_fns.get(name).or_else(own).expect("the linker found it")
    }

    fn free_function(&mut self, def: &'a FnDef, span: &Span, listed: &Listed, number: usize) -> ListedFn {
        let name = crate::link::written_name(&def.name);

        let is_concrete = functions::is_concrete(&self.t.fns[&(def as *const _)]);

        let (why, help) = match () {
            _ if def.is_async && !is_concrete => ("it is `async`, and has type parameters", ONE_TYPE),
            _ if def.is_unsafe => ("it is `unsafe`", "list a safe function that calls it"),
            _ if is_concrete => {
                return self.listed_function(def, None, name, span, listed, number);
            }
            _ => return self.generic_function(def, None, name, span, listed, number),
        };

        self.refuse(name, span, why, help);
        ListedFn::new(String::new(), vec![], Ty::Unit, span)
    }

    fn method_function(
        &mut self,
        def: &'a FnDef,
        of: &String,
        shown: &str,
        span: &Span,
        listed: &Listed,
        number: usize,
    ) -> ListedFn {
        let is_concrete = functions::is_concrete(&self.t.fns[&(def as *const _)]);

        let (why, help) = match () {
            _ if def.is_async && !is_concrete => ("it is `async`, and has type parameters", ONE_TYPE),
            _ if def.is_unsafe => ("it is `unsafe`", "list a safe function that calls it"),
            _ if is_concrete => {
                return self.listed_function(def, Some(of), shown, span, listed, number);
            }
            _ => return self.generic_function(def, Some(of), shown, span, listed, number),
        };

        self.refuse(shown, span, why, help);
        ListedFn::new(String::new(), vec![], Ty::Unit, span)
    }

    /// A function, or a method of the type `of`. `shown` is its name in errors.
    fn listed_function(
        &mut self,
        def: &'a FnDef,
        of: Option<&String>,
        shown: &str,
        span: &Span,
        listed: &Listed,
        number: usize,
    ) -> ListedFn {
        let (core, types, ret) = self.root(of.cloned(), def);
        // One that gives back the future of another function is `async` for Rust too.
        let (ret, is_async) = if let Ty::Future(ret) = ret { (*ret, true) } else { (ret, def.is_async) };
        let f = ListedFn { is_async, ..ListedFn::new(core, named(def, types, listed, number), ret, span) };
        self.check_listed(&f, shown, listed);
        self.take_from_rust(&f);
        f
    }
    pub(super) fn check_listed(&mut self, f: &ListedFn, shown: &str, listed: &Listed) {
        if let Some((why, help)) = f.params.iter().find_map(|p| self.param_not_for_rust(&p.1, listed)) {
            self.refuse(shown, &f.span, &why, &help);
        }

        self.check_result(f, shown, listed);
    }
    /// What comes from Rust or goes to Rust: a Map there is made with `insert`, and generic twins are built.
    pub(super) fn take_from_rust(&mut self, f: &ListedFn) {
        for (_, t) in &f.params {
            let taken = if let Ty::Fn(_, ret) = t.strip() { ret } else { t };
            self.plain(&self.crates.inside(taken), &f.span);
        }
        let ret = strip_refs(&f.ret);
        self.plain(&self.crates.inside(&ret), &f.span);
    }
    fn check_result(&mut self, f: &ListedFn, shown: &str, listed: &Listed) {
        if let Some((why, help)) = self.result_not_for_rust(&f.ret, listed) {
            self.refuse(shown, &f.span, &why, &help);
        }
    }

    pub(super) fn refuse(&mut self, name: &str, span: &Span, why: &str, help: &str) {
        let message = format!("`{name}` can't be in a crate for Rust: {why}");
        self.error("not-for-rust", span, message).help = Some(help.into());
    }

    fn param_not_for_rust(&mut self, t: &Ty, listed: &Listed) -> Option<(String, String)> {
        let function = match t {
            Ty::Stored(_) => {
                let help = "call it before the function ends, or take a value instead".to_string();
                return Some(("it keeps a function that it is given".into(), help));
            }
            Ty::Ref(t) | Ty::RefMut(t) if matches!(**t, Ty::Fn(..)) => t,
            // The value that Rust has is Nozomi's own.
            Ty::Ref(t) | Ty::RefMut(t) if is_rust(t) || self.crates.is_hidden(t) => {
                return self.not_for_rust(t, listed);
            }
            Ty::Ref(t) | Ty::RefMut(t) => return self.not_for_rust(t, listed).or_else(|| self.not_copied(t)),
            t => return self.not_for_rust(t, listed),
        };
        let Ty::Fn(params, ret) = &**function else { unreachable!("matched just now") };

        for t in params {
            let wrong = match t {
                Ty::RefMut(_) => Some((format!("it takes a function with a `{t}`"), OWNED.into())),
                Ty::Ref(t) => self.not_for_rust(t, listed).or_else(|| self.not_copied(t)),
                t => self.not_for_rust(t, listed),
            };

            if wrong.is_some() {
                return wrong;
            }
        }

        self.not_for_rust(ret, listed)
    }

    /// A borrow in a result is copied.
    fn result_not_for_rust(&mut self, t: &Ty, listed: &Listed) -> Option<(String, String)> {
        match t {
            Ty::Ref(t) => self.result_not_for_rust(t, listed).or_else(|| self.not_copied(t)),
            Ty::Vector(t) | Ty::Option(t) => self.result_not_for_rust(t, listed),
            Ty::Result(a, b) | Ty::Map(a, b) => {
                self.result_not_for_rust(a, listed).or_else(|| self.result_not_for_rust(b, listed))
            }
            Ty::Named(n, args) if self.crates.set.as_ref() == Some(n) => self.result_not_for_rust(&args[0], listed),
            Ty::Named(n, args) if self.crates.sorted_map.as_ref() == Some(n) => {
                self.result_not_for_rust(&args[0], listed).or_else(|| self.result_not_for_rust(&args[1], listed))
            }
            Ty::Tuple(ts) => ts.iter().find_map(|t| self.result_not_for_rust(t, listed)),
            t => self.not_for_rust(t, listed),
        }
    }

    pub(super) fn not_copied(&mut self, t: &Ty) -> Option<(String, String)> {
        let is_copied = self.cloneable(t, &mut HashSet::new()) && !self.is_single(t, &mut HashSet::new());
        (!is_copied)
            .then(|| (format!("Rust and Nozomi each need their own `{t}`, which can't be copied"), OWNED.into()))
    }

    /// Why an owned value of this type can't go to Rust or come from there, and what
    /// helps.
    fn not_for_rust(&mut self, t: &Ty, listed: &Listed) -> Option<(String, String)> {
        let file = &listed.file;

        let (why, help) = match t {
            Ty::Unit | Ty::Bool | Ty::Char | Ty::Int(_) | Ty::Float(_) | Ty::Str | Ty::Param(_) => return None,
            Ty::Vector(t) | Ty::Option(t) => return self.not_for_rust(t, listed),
            Ty::Result(a, b) | Ty::Map(a, b) => {
                return self.not_for_rust(a, listed).or_else(|| self.not_for_rust(b, listed));
            }
            Ty::Named(n, args) if self.crates.set.as_ref() == Some(n) => return self.not_for_rust(&args[0], listed),
            Ty::Named(n, args) if self.crates.sorted_map.as_ref() == Some(n) => {
                return self.not_for_rust(&args[0], listed).or_else(|| self.not_for_rust(&args[1], listed));
            }
            Ty::Tuple(ts) => return ts.iter().find_map(|t| self.not_for_rust(t, listed)),
            Ty::Named(n, _) if is_duration(n) => return None,
            Ty::Named(..) if has_unwritable(t) => (format!("`{t}` has no name in Nozomi"), OWNED.into()),
            Ty::Named(..) if near(t).is_some() => (format!("a type with `{t}` in it can't go there yet"), OWNED.into()),
            Ty::Named(n, args) if is_rust(t) => match self.crates.types.get(n) {
                Some(of) if of.object.is_some() && trait_of_box(n).is_none() => {
                    (format!("`{t}` is a value of any type"), OWNED.into())
                }
                Some(of) if of.lifetimes == 0 => {
                    return args.iter().find_map(|t| self.not_for_rust(t, listed));
                }
                _ => (format!("`{t}` borrows from something"), OWNED.into()),
            },
            Ty::Named(n, args) if args.is_empty() && self.crates.lib_errors.contains_key(n) => return None,
            Ty::Named(n, args) if listed.types.iter().any(|(name, gs, _)| name == n && gs.len() == args.len()) => {
                return args.iter().find_map(|t| self.not_for_rust(t, listed));
            }
            Ty::Named(_, args) if !args.is_empty() => {
                (format!("`{t}` is generic"), format!("write a type without type parameters in `{file}`"))
            }
            Ty::Named(n, _) if is_dyn(n) => (format!("`{t}` is a value of any type"), OWNED.into()),
            Ty::Named(n, _) => (format!("`{file}` doesn't show the type `{t}`"), to_show(n, file)),
            Ty::Lanes(..) => {
                let help = "take and give a Vector".to_string();
                (format!("`{t}` is a SIMD type, which Rust has only in its nightly version"), help)
            }
            Ty::Ref(_) | Ty::RefMut(_) => (format!("there is a borrow inside another type, `{t}`"), OWNED.into()),
            Ty::Error if self.crates.shows_error => return None,
            Ty::Error => {
                let why = "it has the library's `Error`, and the crate has another type of that name";
                (why.into(), "give your own type another name".into())
            }
            Ty::Fn(..) | Ty::Stored(_) => {
                (format!("`{t}` is a function, which can only be an argument"), "give Rust what it returns".into())
            }
            Ty::Lazy(_) => (format!("a `{t}` can't cross yet"), "give or take a Vector of its items".into()),
            t => (format!("a `{t}` can't cross yet"), OWNED.into()),
        };
        Some((why, help))
    }
}

/// How Rust gets to see the type `full`.
pub(crate) fn to_show(full: &str, file: &str) -> String {
    match full.rsplit_once('.') {
        Some((module, name)) => format!(
            "a crate for Rust has only the types that are written in `{file}`: move `{name}` from the module `{module}` to it"
        ),
        None => format!("write its fields in `{file}`"),
    }
}

fn strip_refs(t: &Ty) -> Ty {
    let one = |t: &Ty| Box::new(strip_refs(t));
    match t {
        Ty::Ref(t) | Ty::RefMut(t) => strip_refs(t),
        Ty::Vector(t) => Ty::Vector(one(t)),
        Ty::Option(t) => Ty::Option(one(t)),
        Ty::Result(a, b) => Ty::Result(one(a), one(b)),
        Ty::Map(a, b) => Ty::Map(one(a), one(b)),
        Ty::Named(n, args) => Ty::Named(n.clone(), args.iter().map(strip_refs).collect()),
        Ty::Tuple(ts) => Ty::Tuple(ts.iter().map(strip_refs).collect()),
        t => t.clone(),
    }
}
