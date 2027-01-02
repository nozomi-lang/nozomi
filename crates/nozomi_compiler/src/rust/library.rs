//! A crate for Rust code, in three files. `lib.rs` has what others see: the
//! functions and types that the `.nzi` lists, with Rust's own text and lists.
//! `nozomi.rs` has the translated program, and a function `from_rust::total` for
//! each `total` of `lib.rs` that converts what goes in and what comes out.
//! `runtime.rs` has what that needs of the library and the runtime. It is the same
//! module, so nothing has to be public for it.

use super::*;
use crate::ast::Receiver;
use crate::rust_crates::{Called, Derives};

/// What the `.nzi` lists, in its order. `docs` are whole lines: `/// Adds tax.`
pub enum Export {
    /// Its name in the program, its generic type parameters, and whether it was a `distinct`:
    /// then it is a tuple struct in Rust.
    Type { name: String, generics: Vec<String>, is_distinct: bool },
    /// The number of the function in `Program::listed`.
    Fn { name: String, docs: Vec<String>, number: usize },
    /// A `pub const`, or a function if the value can't be one.
    Const { name: String, docs: Vec<String>, number: usize },
    /// The same for the method of `impl Display for Item`.
    Impl { of: String, tr: &'static str, number: usize },
    /// An inherent method or associated function on `of`.
    Method {
        of: String,
        generics: Vec<String>,
        name: String,
        receiver: Option<Receiver>,
        docs: Vec<String>,
        number: usize,
    },
}

/// Clippy and `rustfmt` are for people, and a warning here would help nobody. `cargo fmt`
/// would also change what `--check` compares.
const LINTS: &str = "\
#![cfg_attr(rustfmt, rustfmt::skip)]
#![allow(warnings, clippy::all, clippy::pedantic, clippy::nursery, clippy::restriction, clippy::cargo)]
";
const BITS: &str = "this crate is from Nozomi, where a `usize` has 64 bits, so it can't run on a computer with 32 bits";
/// What Rust gets for the library's `Error`, and the way there and back.
const ERROR: &str = "
/// Why something went wrong, as text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(std::string::String);

impl Error {
    pub fn new(message: impl Into<std::string::String>) -> Error {
        Error(message.into())
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.pad(&self.0)
    }
}

impl std::error::Error for Error {}

impl std::convert::From<Error> for std::io::Error {
    fn from(e: Error) -> std::io::Error {
        std::io::Error::other(e)
    }
}
";
const HIDDEN: &str = "\
pub struct {name}(nozomi::{inside});

impl std::fmt::Debug for {name} {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct(\"{name}\").finish_non_exhaustive()
    }
}
";
const EQ: &str = "\
impl std::cmp::PartialEq for {name} {
    fn eq(&self, other: &Self) -> bool {
        nozomi::from_rust::{method}({self}, {other})
    }
}

impl std::cmp::Eq for {name} {}
";
const ORD: &str = "\
impl std::cmp::PartialOrd for {name} {
    fn partial_cmp(&self, other: &Self) -> std::option::Option<std::cmp::Ordering> {
        std::option::Option::Some(std::cmp::Ord::cmp(self, other))
    }
}

impl std::cmp::Ord for {name} {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        nozomi::from_rust::{method}({self}, {other}).cmp(&0)
    }
}
";
const DEFAULT: &str = "\
impl std::default::Default for {name} {
    fn default() -> Self {
        nozomi::from_rust::{method}()
    }
}
";
const DISPLAY: &str = "\
impl std::fmt::Display for {name} {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.pad(&nozomi::from_rust::{method}({self}))
    }
}
";
const ERROR_THERE_AND_BACK: &str = "\
fn to_rust_Error(x: nz::Error) -> crate::Error { crate::Error(nz::message(x)) }
fn from_rust_Error(x: crate::Error) -> nz::Error { nz::error_new(nz::text_from(x.0)) }

";
/// From this on, a function has a line for each parameter.
const WIDTH: usize = 100;

/// `head` is what both files start with.
pub fn print_crate<'a>(
    p: &'a Program,
    sources: &'a crate::link::Sources,
    copied: &'a HashSet<Span>,
    (head, docs): (&str, &[String]),
    exports: &[Export],
) -> Output {
    let types = exports.iter().filter_map(|e| match e {
        Export::Type { name, is_distinct, .. } => Some((name.clone(), *is_distinct)),
        _ => None,
    });
    let types: Vec<_> = types.collect();
    let impls = exports.iter().filter_map(|e| match e {
        Export::Impl { of, tr, .. } => Some((of.clone(), *tr)),
        _ => None,
    });
    let mut w = Printer::new(p, sources, copied);
    w.root = "crate::nozomi";
    w.library_at = Some(0);
    w.shown_types = types.iter().cloned().collect();
    w.shown_impls = impls.collect();
    w.names.insert(Ty::Error, "Error".into());
    put!(w, "{head}\n");
    docs.iter().for_each(|line| put!(w, "{}\n", line.replacen("///", "//!", 1)));
    put!(w, "{}{LINTS}#![allow(rustdoc::all)]\n\n", if docs.is_empty() { "" } else { "\n" });
    put!(w, "mod nozomi;\n");
    let start = w.out.len();

    for e in exports {
        w.out.push('\n');

        match e {
            Export::Type { name, generics, .. } => {
                let args = generics.iter().map(|g| Ty::Param(g.clone())).collect();
                w.shown_type(w.types[&Ty::Named(name.clone(), args)]);
            }
            Export::Fn { name, docs, number } if p.listed[*number].instances.is_empty() => {
                w.shown_fn(name, docs, &p.listed[*number]);
            }
            Export::Fn { name, docs, number } => w.shown_generic(name, docs, &p.listed[*number]),
            Export::Const { name, docs, number } => match &p.listed[*number] {
                ListedFn { constant: Some(value), .. } => w.shown_const(name, docs, value),
                f => w.shown_fn(&name.to_lowercase(), docs, f),
            },
            Export::Impl { of, tr, number } => w.shown_impl(of, tr, &p.listed[*number]),
            Export::Method { of, generics, name, receiver, docs, number } => {
                if p.listed[*number].instances.is_empty() {
                    w.shown_method(of, name, *receiver, docs, &p.listed[*number]);
                } else {
                    w.shown_generic_method(of, generics, name, *receiver, docs, &p.listed[*number]);
                }
            }
        }
    }

    let shows_error = w.shows_error(exports);
    // Only the code inside gives it to a function of a crate.
    let uses_error = shows_error || p.twins.contains(&Ty::Error);

    if shows_error {
        w.out.push_str(ERROR);
    } else if uses_error {
        w.out.push_str(&ERROR.replacen("\npub struct Error", "\npub(crate) struct Error", 1));
    }

    let lib_errors = w.used_lib_errors(exports);
    for (nozomi_name, rust_name, visible) in &lib_errors {
        w.shown_lib_error(nozomi_name, rust_name, visible);
    }

    w.use_tables(start);
    let second = w.out.len();
    put!(w, "{head}\n{LINTS}\n");
    put!(w, "#[cfg(not(target_pointer_width = \"64\"))]\n");
    put!(w, "compile_error!(\"{BITS}\");\n\n");
    put!(w, "// What this needs of Nozomi's library and runtime.\ninclude!(\"runtime.rs\");\n\n");
    put!(w, "pub mod from_rust {{\n    use super::*;\n");

    for e in exports {
        match e {
            Export::Type { .. } => {}
            Export::Fn { name, number, .. } if p.listed[*number].instances.is_empty() => {
                w.from_rust(name, &p.listed[*number]);
            }
            Export::Fn { name, number, .. } => {
                for (ts, f) in &p.listed[*number].instances {
                    w.from_rust(&instance_name(name, ts), f);
                }
            }
            Export::Const { name, number, .. } if p.listed[*number].constant.is_none() => {
                w.from_rust(&name.to_lowercase(), &p.listed[*number]);
            }
            Export::Const { .. } => {}
            Export::Impl { of, tr, number } => w.from_rust(&method_name(of, tr), &p.listed[*number]),
            Export::Method { of, name, number, .. } if p.listed[*number].instances.is_empty() => {
                w.from_rust(&inherent_name(of, name), &p.listed[*number]);
            }
            Export::Method { of, name, number, .. } => {
                let bridge = inherent_name(of, name);
                for (ts, f) in &p.listed[*number].instances {
                    w.from_rust(&instance_name(&bridge, ts), f);
                }
            }
        }
    }

    for (nozomi_name, rust_name, _) in &lib_errors {
        w.display_lib_error(nozomi_name, rust_name);
    }

    put!(w, "}}\n\n");

    if uses_error {
        w.out.push_str(ERROR_THERE_AND_BACK);
    }

    let has_lanes = w.code();
    let third = w.library_at.expect("`code` sets it");
    w.runtime(&[LIBRARY, PANICS], has_lanes);
    w.output(vec![("lib.rs".into(), 0), ("nozomi.rs".into(), second), ("runtime.rs".into(), third)])
}

/// How a parameter comes from Rust.
struct Param {
    name: String,
    /// Its type in Rust.
    is: Passed,
    /// What `let mut name = …` makes of it, if that is another value.
    made: Option<String>,
    /// How it goes on to Nozomi.
    given: String,
}

/// The type of a parameter.
enum Passed {
    Value(RustTy),
    /// `impl Fn(&str) -> bool + Sync`
    Function {
        name: &'static str,
        params: Vec<RustTy>,
        ret: RustTy,
        end: &'static str,
    },
}

impl Printer<'_> {
    pub(super) fn is_shown(&self, t: &Ty) -> bool {
        matches!(t, Ty::Named(n, _) if self.shown_types.contains_key(n))
    }
    /// What Rust calls a field: `0` for the only one of a `distinct` type.
    pub(super) fn field_in_rust(&self, of: &Ty, name: &str) -> String {
        match of {
            Ty::Named(n, _) if self.shown_types.get(n) == Some(&true) => "0".into(),
            _ => rust_word(name),
        }
    }

    // ------------------------------------------------------------- lib.rs

    fn shown_type(&mut self, t: &TypeDef) {
        let Ty::Named(n, _) = &t.ty else { return };
        let derives = &self.crates.derives[n];
        let start = self.out.len();
        let is_doc = |text: &str| text.starts_with("///");
        self.attributes_of(derives, "", "", is_doc);
        let own = OWN_TRAITS.iter().filter(|tr| !derives.is_hidden || **tr != "Debug");
        let own = own
            .filter(|tr| !self.has_impl(n, tr) && self.has_trait(&t.ty, tr, &mut Vec::new()))
            .map(|tr| tr.to_string());
        let all: Vec<String> = own.chain(derives.paths.iter().map(|p| p[2..].to_string())).collect();

        if !all.is_empty() {
            put!(self, "#[derive({})]\n", all.join(", "));
        }

        // They belong to a derive, which has to come first.
        self.attributes_of(derives, "", "", |text| !is_doc(text));
        let name = rust_word(crate::link::short_name(n));
        let Ty::Named(_, type_args) = &t.ty else { return };
        let generic_params: Vec<String> = type_args
            .iter()
            .filter_map(|a| match a {
                Ty::Param(p) => Some(p.clone()),
                _ => None,
            })
            .collect();
        let params_angled = angled(&generic_params);

        if derives.is_hidden {
            let text = HIDDEN.replace("{name}", &name).replace("{inside}", &self.ty_for_rust(&t.ty));
            self.out.push_str(&text);
            self.map.push((start..self.out.len(), derives.span.clone()));
            return;
        }

        match &t.kind {
            TypeKind::Struct(fields) if self.shown_types[n] => {
                put!(self, "pub struct {name}(pub {});\n", self.shown_field(&fields[0]));
            }
            TypeKind::Struct(fields) => {
                put!(self, "pub struct {name}{params_angled} {{\n");

                for f in fields {
                    self.attributes_of(derives, &f.name, "    ", |_| true);
                    put!(self, "    pub {}: {},\n", rust_word(&f.name), self.shown_field(f));
                }

                put!(self, "}}\n");
            }
            TypeKind::Enum(variants) => {
                put!(self, "pub enum {name}{params_angled} {{\n");

                for v in variants {
                    self.attributes_of(derives, &v.name, "    ", |_| true);
                    put!(self, "    {}", rust_word(&v.name));

                    if v.record {
                        put!(self, " {{\n");

                        for f in &v.fields {
                            self.attributes_of(derives, &format!("{}.{}", v.name, f.name), "        ", |_| true);
                            put!(self, "        {}: {},\n", rust_word(&f.name), self.shown_field(f));
                        }

                        put!(self, "    }}");
                    } else if !v.fields.is_empty() {
                        let types: Vec<String> = v.fields.iter().map(|f| self.shown_field(f)).collect();
                        put!(self, "({}{})", self.cause(derives, v), types.join(", "));
                    }

                    put!(self, ",\n");
                }

                put!(self, "}}\n");
            }
        }

        self.map.push((start..self.out.len(), derives.span.clone()));
    }
    /// Does a type or a function of the crate have the library's `Error` in it?
    fn shows_error(&self, exports: &[Export]) -> bool {
        let has_one = |t: &Ty| self.crates.inside(t).any(&|t| *t == RustTy::Twin(Ty::Error));

        self.is_in_impls(&Ty::Error)
            || exports.iter().any(|e| match e {
                Export::Type { name, generics, .. } => {
                    let args = generics.iter().map(|g| Ty::Param(g.clone())).collect();
                    fields(self.types[&Ty::Named(name.clone(), args)]).any(|f| has_one(&f.ty))
                }
                Export::Fn { number, .. }
                | Export::Const { number, .. }
                | Export::Impl { number, .. }
                | Export::Method { number, .. } => {
                    let f = &self.program.listed[*number];
                    has_one(&without_borrows(&f.ret)) || f.params.iter().any(|(_, t)| has_one(t))
                }
            })
    }
    /// Does an `impl` of a Rust trait have this type as one of its types?
    fn is_in_impls(&self, t: &Ty) -> bool {
        let shown = self.program.types.iter().filter(|of| self.is_shown(&of.ty));
        let mut types = shown.flat_map(|of| &of.rust_impls).flat_map(|i| &i.types);
        types.any(|(_, is)| is.any(&|is| matches!(is, RustTy::Twin(of) if of == t)))
    }
    /// The errors of the library that Rust needs, sorted by Rust name, each with its visibility:
    /// `pub(crate)` for one that only the code inside gives to a function of a crate.
    fn used_lib_errors(&self, exports: &[Export]) -> Vec<(String, String, &'static str)> {
        let mut found = Vec::new();
        for (nozomi_name, rust_name) in &self.crates.lib_errors {
            let target = Ty::Named(nozomi_name.clone(), vec![]);
            let has_one = |t: &Ty| self.crates.inside(t).any(&|t| *t == RustTy::Twin(target.clone()));
            let used = self.is_in_impls(&target)
                || exports.iter().any(|e| match e {
                    Export::Type { name, generics, .. } => {
                        let args = generics.iter().map(|g| Ty::Param(g.clone())).collect();
                        fields(self.types[&Ty::Named(name.clone(), args)]).any(|f| has_one(&f.ty))
                    }
                    Export::Fn { number, .. }
                    | Export::Const { number, .. }
                    | Export::Impl { number, .. }
                    | Export::Method { number, .. } => {
                        let f = &self.program.listed[*number];
                        has_one(&without_borrows(&f.ret)) || f.params.iter().any(|(_, t)| has_one(t))
                    }
                });
            if used || self.program.twins.contains(&target) {
                let visible = if used { "pub" } else { "pub(crate)" };
                found.push((nozomi_name.clone(), rust_name.clone(), visible));
            }
        }
        found.sort_by(|a, b| a.1.cmp(&b.1));
        found
    }
    fn shown_lib_error(&mut self, nozomi_name: &str, rust_name: &str, visible: &str) {
        let ty = Ty::Named(nozomi_name.into(), vec![]);
        let inside = self.ty_for_rust(&ty);
        let derives: Vec<&str> = ["Clone", "Copy", "PartialEq", "Eq"]
            .into_iter()
            .filter(|tr| self.has_trait(&ty, tr, &mut Vec::new()))
            .collect();
        put!(self, "\n");
        if !derives.is_empty() {
            put!(self, "#[derive({})]\n", derives.join(", "));
        }
        put!(self, "{visible} struct {rust_name}(nozomi::{inside});\n\n");
        put!(self, "impl std::fmt::Debug for {rust_name} {{\n");
        put!(self, "    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {{\n");
        put!(self, "        f.debug_tuple(\"{rust_name}\").field(&self.to_string()).finish()\n");
        put!(self, "    }}\n}}\n\n");
        put!(self, "impl std::fmt::Display for {rust_name} {{\n");
        put!(self, "    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {{\n");
        put!(self, "        f.pad(&nozomi::from_rust::display_{rust_name}(self))\n");
        put!(self, "    }}\n}}\n\n");
        put!(self, "impl std::error::Error for {rust_name} {{}}\n");
        if matches!(rust_name, "NetError" | "ProcessError") {
            put!(self, "\nimpl std::convert::From<{rust_name}> for std::io::Error {{\n");
            put!(self, "    fn from(e: {rust_name}) -> std::io::Error {{\n");
            put!(self, "        std::io::Error::other(e)\n");
            put!(self, "    }}\n}}\n");
        }
    }
    fn display_lib_error(&mut self, nozomi_name: &str, rust_name: &str) {
        let ty = Ty::Named(nozomi_name.into(), vec![]);
        put!(
            self,
            "\n    #[inline]\n    pub fn display_{rust_name}(x: &crate::{rust_name}) -> ::std::string::String {{\n"
        );
        if let Some(fmt_fn) = self.filled_maps.get(&ty) {
            let borrow = if self.types.get(&ty).is_some_and(|t| t.copy) { "" } else { "&" };
            put!(self, "        nz::rust_text(super::{fmt_fn}({borrow}x.0))\n");
        } else {
            put!(self, "        let mut out = nz::line();\n");
            put!(self, "        nz::Show::debug(&x.0, &mut out);\n");
            put!(self, "        nz::rust_text(out)\n");
        }
        put!(self, "    }}\n");
    }
    /// A `use` line at `start` for the maps and sets after it.
    fn use_tables(&mut self, start: usize) {
        let is_used = |name: &&str| self.out[start..].contains(&format!("{name}<")) && self.known(name, "") == *name;
        let names: Vec<&str> = ["BTreeMap", "HashMap", "HashSet"].into_iter().filter(is_used).collect();

        let line = match names[..] {
            [] => return,
            [name] => format!("\nuse std::collections::{name};\n"),
            _ => format!("\nuse std::collections::{{{}}};\n", names.join(", ")),
        };

        self.out.insert_str(start, &line);

        for (range, _) in self.map.iter_mut().filter(|(range, _)| range.start >= start) {
            *range = range.start + line.len()..range.end + line.len();
        }
    }
    /// The comments and attributes above a type, or above a `member` of it.
    fn attributes_of(&mut self, derives: &Derives, member: &str, indent: &str, wanted: impl Fn(&str) -> bool) {
        for (text, span) in derives.attributes.get(member).into_iter().flatten().filter(|a| wanted(&a.0)) {
            let start = self.out.len();
            put!(self, "{indent}{text}\n");
            self.map.push((start..self.out.len(), span.clone()));
            self.attributes.push(span.clone());
        }
    }
    fn shown_field(&self, f: &Field) -> String {
        let boxed = |t: &RustTy| format!("{}<{}>", self.known("Box", "::std::boxed::Box"), self.shown_ty(t));

        match self.crates.inside(&f.ty) {
            RustTy::Option(t) if f.has_box_in_rust() => {
                format!("{}<{}>", self.known("Option", "::std::option::Option"), boxed(&t))
            }
            t if f.has_box_in_rust() => boxed(&t),
            t => self.shown_ty(&t),
        }
    }
    /// A name that every Rust file knows, unless the crate has a type of that name.
    fn known(&self, name: &str, path: &str) -> String {
        let is_taken = self.shown_types.keys().any(|n| crate::link::short_name(n) == name);
        if is_taken {
            path.into()
        } else {
            name.into()
        }
    }
    /// A type as a person would write it: `Option<Vec<Item>>`.
    fn shown_ty(&self, t: &RustTy) -> String {
        let one = |t: &RustTy| self.shown_ty(t);

        match t {
            RustTy::Text(crate::rust_crates::Text::String) => self.known("String", "::std::string::String"),
            RustTy::Vec(t) => format!("{}<{}>", self.known("Vec", "::std::vec::Vec"), one(t)),
            RustTy::Option(t) => format!("{}<{}>", self.known("Option", "::std::option::Option"), one(t)),
            RustTy::Result(a, b) => {
                format!("{}<{}, {}>", self.known("Result", "::std::result::Result"), one(a), one(b))
            }
            RustTy::Map(k, v) => format!("{}<{}, {}>", self.known("HashMap", HASH_MAP), one(k), one(v)),
            RustTy::Set(_, t) => format!("{}<{}>", self.known("HashSet", HASH_SET), one(t)),
            RustTy::SortedMap(_, k, v) => format!("{}<{}, {}>", self.known("BTreeMap", BTREE_MAP), one(k), one(v)),
            RustTy::Tuple(ts) if ts.len() > 1 => format!("({})", ts.iter().map(one).collect::<Vec<_>>().join(", ")),
            RustTy::Slice(t) => format!("[{}]", one(t)),
            RustTy::Ref(true, t) => format!("&mut {}", one(t)),
            RustTy::Ref(false, t) => format!("&{}", one(t)),
            RustTy::Param(name) | RustTy::Core(Ty::Param(name)) => name.clone(),
            RustTy::Twin(Ty::Error) => "Error".into(),
            RustTy::Twin(Ty::Named(n, _)) if self.crates.lib_errors.contains_key(n) => {
                self.crates.lib_errors[n].clone()
            }
            RustTy::Twin(Ty::Named(n, args)) => {
                let name = rust_word(crate::link::short_name(n));
                if args.is_empty() {
                    name
                } else {
                    let args: Vec<String> = args.iter().map(|a| one(&self.crates.inside(a))).collect();
                    format!("{name}{}", angled(&args))
                }
            }
            RustTy::Named(n, args) if !args.is_empty() => {
                let path = self.crates.types[n].path.trim_start_matches("::");
                format!("{path}{}", angled(&args.iter().map(one).collect::<Vec<_>>()))
            }
            t => self.rust_ty(t).trim_start_matches("::").to_string(),
        }
    }
    /// Does the Rust type for this one have a trait that `derive` knows?
    pub(super) fn has_trait(&self, t: &Ty, tr: &str, seen: &mut Vec<Ty>) -> bool {
        let mut all = |ts: &[&Ty]| ts.iter().all(|t| self.has_trait(t, tr, seen));

        match t {
            Ty::Float(_) => !matches!(tr, "Eq" | "Ord" | "Hash"),
            Ty::Str => tr != "Copy",
            Ty::Map(a, b) => !NOT_OF_TABLES.contains(&tr) && (tr == "Default" || all(&[&**a, &**b])),
            Ty::Named(n, args) if self.crates.set.as_ref() == Some(n) => {
                !NOT_OF_TABLES.contains(&tr) && (tr == "Default" || all(&[&args[0]]))
            }
            Ty::Named(n, args) if self.crates.sorted_map.as_ref() == Some(n) => {
                tr != "Copy" && (tr == "Default" || all(&[&args[0], &args[1]]))
            }
            Ty::Vector(t) => tr != "Copy" && (tr == "Default" || all(&[&**t])),
            Ty::Option(t) => tr == "Default" || all(&[&**t]),
            Ty::Result(a, b) => tr != "Default" && all(&[&**a, &**b]),
            Ty::Tuple(ts) => all(&ts.iter().collect::<Vec<_>>()),
            Ty::Named(n, args) if n.starts_with("Rust.") => match (tr, self.crates.types.get(n)) {
                // Nozomi asked for the others when it checked the type around this one.
                ("Debug", Some(of)) => of.debug && all(&args.iter().collect::<Vec<_>>()),
                ("Clone", Some(of)) => of.clone,
                _ => true,
            },
            Ty::Named(n, _) if crate::link::is_duration(n) => true,
            Ty::Named(..) if seen.contains(t) => true,
            Ty::Named(n, _) => {
                seen.push(t.clone());
                let Some(def) = self.types.get(t) else { return false };
                let derives = |tr: &str| def.deriving.iter().any(|d| d == tr);

                if self.has_impl(n, tr) {
                    return true;
                }

                if self.crates.is_hidden(t) {
                    return match tr {
                        "Debug" => true,
                        "Clone" => def.cloneable && !def.is_single,
                        "Copy" => def.copy,
                        "PartialEq" => derives("Eq"),
                        "Eq" => derives("Eq") && self.is_whole(def),
                        "PartialOrd" => derives("Ord"),
                        "Ord" => derives("Ord") && self.is_whole(def),
                        "Hash" => derives("Hash"),
                        _ => false,
                    };
                }

                let has_it = match tr {
                    "Debug" => true,
                    "Clone" => def.cloneable,
                    "Copy" => def.copy,
                    "PartialEq" | "Eq" => derives("Eq") && def.eq.is_none(),
                    "PartialOrd" | "Ord" => derives("Ord") && def.cmp.is_none(),
                    tr => derives(tr),
                };
                has_it && fields(def).all(|f| self.has_trait(&f.ty, tr, seen))
            }
            _ => true,
        }
    }
    fn shown_fn(&mut self, name: &str, docs: &[String], f: &ListedFn) {
        docs.iter().for_each(|line| put!(self, "{line}\n"));
        let name = rust_word(name);
        let (names, typed, ret) = self.rust_signature(f, |t| self.shown_ty(t));
        let (start, end) = if f.is_async { ("pub async fn", ".await") } else { ("pub fn", "") };
        self.shown_head(&format!("{start} {name}"), &typed, &ret);
        put!(self, "    nozomi::from_rust::{name}({}){end}\n}}\n", names.join(", "));
    }
    fn shown_method(&mut self, of: &str, name: &str, receiver: Option<Receiver>, docs: &[String], f: &ListedFn) {
        let ty = rust_word(crate::link::short_name(of));
        let bridge = rust_word(&inherent_name(of, name));
        let method = rust_word(name);
        let (mut names, mut typed, ret) = self.rust_signature(f, |t| self.shown_ty(t));

        if let Some(recv) = receiver {
            let (self_param, self_arg) = match recv {
                Receiver::Ref => {
                    let is_small = f.params.first().is_some_and(|p| !matches!(p.1, Ty::Ref(_)));
                    ("&self", if is_small { "*self" } else { "self" })
                }
                Receiver::RefMut => ("&mut self", "self"),
                Receiver::Value => ("self", "self"),
            };
            typed[0] = self_param.into();
            names[0] = self_arg.into();
        }

        let (start, end) = if f.is_async { ("pub async fn", ".await") } else { ("pub fn", "") };
        put!(self, "impl {ty} {{\n");
        docs.iter().for_each(|line| put!(self, "    {line}\n"));
        let line = format!("    {start} {method}({}){ret} {{", typed.join(", "));
        if line.len() <= WIDTH {
            put!(self, "{line}\n");
        } else {
            put!(self, "    {start} {method}(\n");
            typed.iter().for_each(|p| put!(self, "        {p},\n"));
            put!(self, "    ){ret} {{\n");
        }
        put!(self, "        nozomi::from_rust::{bridge}({}){end}\n    }}\n}}\n", names.join(", "));
    }
    fn shown_generic_method(
        &mut self,
        of: &str,
        generics: &[String],
        name: &str,
        receiver: Option<Receiver>,
        docs: &[String],
        f: &ListedFn,
    ) {
        let short = crate::link::short_name(of);
        let ty = rust_word(short);
        let method = rust_word(name);
        let bridge = inherent_name(of, name);
        let bound = format!("{short}{}", crate::lower::trait_name(name));
        let trait_fn = rust_word(&format!("{}_{name}", short.to_lowercase()));

        let mut params = Vec::new();
        f.params.iter().map(|p| &p.1).chain([&f.ret]).for_each(|t| t.params(&mut params));
        let first = &params[0];
        let rest = &params[1..];
        let trait_args = if rest.is_empty() { String::new() } else { format!("<{}>", rest.join(", ")) };
        let fn_params: Vec<String> = params.iter().filter(|p| !generics.contains(p)).cloned().collect();
        let impl_angled = angled(generics);
        let fn_angled = angled(&fn_params);

        let (mut names, mut typed, ret) = self.rust_signature(f, |t| self.shown_ty(t));
        let call_names = names.clone();

        if let Some(recv) = receiver {
            let (self_param, self_arg) = match recv {
                Receiver::Ref => {
                    let is_small = f.params.first().is_some_and(|p| !matches!(p.1, Ty::Ref(_)));
                    ("&self", if is_small { "*self" } else { "self" })
                }
                Receiver::RefMut => ("&mut self", "self"),
                Receiver::Value => ("self", "self"),
            };
            typed[0] = self_param.into();
            names[0] = self_arg.into();
        }

        put!(self, "impl{impl_angled} {ty}{impl_angled} {{\n");
        docs.iter().for_each(|line| put!(self, "    {line}\n"));
        put!(self, "    pub fn {method}{fn_angled}({}){ret}\n", typed.join(", "));
        put!(self, "    where\n        {first}: {bound}{trait_args},\n    {{\n");
        put!(self, "        {first}::{trait_fn}({})\n    }}\n}}\n", names.join(", "));

        let (_, trait_typed, trait_ret) = self.rust_signature(f, |t| self.shown_ty(&with_params(t, first, &[])));
        let is_changing = |(_, t): &&(String, Ty)| matches!(t, Ty::RefMut(of) if matches!(**of, Ty::Fn(..)));
        put!(self, "\n/// What [`{short}::{name}`] works with.\npub trait {bound}{trait_args}: Sized {{\n");
        put!(self, "    #[doc(hidden)]\n    fn {trait_fn}({}){trait_ret};\n}}\n", trait_typed.join(", "));

        for (ts, instance) in &f.instances {
            let given = f.params.iter().zip(&instance.params).zip(&call_names);
            let given: Vec<String> = given.map(|((any, own), name)| given_to(name, &any.1, &own.1)).collect();
            let ty_first = self.shown_ty(&self.crates.inside(&ts[0]));
            let rest_map: Vec<(&str, RustTy)> =
                rest.iter().zip(&ts[1..]).map(|(p, t)| (p.as_str(), self.crates.inside(t))).collect();
            let (_, impl_typed, impl_ret) =
                self.rust_signature(f, |t| self.shown_ty(&with_params(t, first, &rest_map)));
            let impl_own: Vec<String> = impl_typed
                .iter()
                .zip(&f.params)
                .map(|(p, of)| if is_changing(&of) { format!("mut {p}") } else { p.clone() })
                .collect();
            let impl_args = if ts.len() == 1 {
                String::new()
            } else {
                let args: Vec<String> = rest_map.iter().map(|(_, t)| self.shown_ty(t)).collect();
                format!("<{}>", args.join(", "))
            };
            let from = rust_word(&instance_name(&bridge, ts));
            put!(
                self,
                "\nimpl {bound}{impl_args} for {ty_first} {{\n    fn {trait_fn}({}){impl_ret} {{\n",
                impl_own.join(", ")
            );
            put!(self, "        nozomi::from_rust::{from}({})\n    }}\n}}\n", given.join(", "));
        }
    }
    /// The names of the parameters, those with their types, and `-> u32`.
    fn rust_signature(&self, f: &ListedFn, ty: impl Fn(&RustTy) -> String) -> (Vec<String>, Vec<String>, String) {
        let params = self.params_from_rust(f);
        let typed = params.iter().map(|p| format!("{}: {}", p.name, self.passed(&p.is, &ty))).collect();
        let ret = self.crates.inside(&without_borrows(&f.ret));
        let ret = if ret == RustTy::Unit { String::new() } else { format!(" -> {}", ty(&ret)) };
        (params.into_iter().map(|p| p.name).collect(), typed, ret)
    }
    fn shown_head(&mut self, start: &str, typed: &[String], ret: &str) {
        let line = format!("{start}({}){ret} {{", typed.join(", "));

        if line.len() <= WIDTH {
            put!(self, "{line}\n");
        } else {
            put!(self, "{start}(\n");
            typed.iter().for_each(|p| put!(self, "    {p},\n"));
            put!(self, "){ret} {{\n");
        }
    }
    /// A function with type parameters, and a trait that knows the instance for each combination.
    fn shown_generic(&mut self, name: &str, docs: &[String], f: &ListedFn) {
        docs.iter().for_each(|line| put!(self, "{line}\n"));
        let mut params = Vec::new();
        f.params.iter().map(|p| &p.1).chain([&f.ret]).for_each(|t| t.params(&mut params));
        let (bound, plain, name) = (crate::lower::trait_name(name), name, rust_word(name));
        let (names, typed, ret) = self.rust_signature(f, |t| self.shown_ty(t));
        let first = &params[0];
        let rest = &params[1..];
        let trait_args = if rest.is_empty() { String::new() } else { format!("<{}>", rest.join(", ")) };
        let fn_generics = if rest.is_empty() {
            format!("<{first}: {bound}>")
        } else {
            format!("<{first}: {bound}{trait_args}, {}>", rest.join(", "))
        };
        self.shown_head(&format!("pub fn {name}{fn_generics}"), &typed, &ret);
        put!(self, "    {first}::{name}({})\n}}\n", names.join(", "));

        let (_, typed, ret) = self.rust_signature(f, |t| self.shown_ty(&with_params(t, first, &[])));
        let is_changing = |(_, t): &&(String, Ty)| matches!(t, Ty::RefMut(of) if matches!(**of, Ty::Fn(..)));
        let typed = typed.join(", ");
        put!(self, "\n/// What [`{plain}`] works with.\npub trait {bound}{trait_args}: Sized {{\n");
        put!(self, "    #[doc(hidden)]\n    fn {name}({typed}){ret};\n}}\n");

        for (ts, instance) in &f.instances {
            let given = f.params.iter().zip(&instance.params).zip(&names);
            let given: Vec<String> = given.map(|((any, own), name)| given_to(name, &any.1, &own.1)).collect();
            let ty_first = self.shown_ty(&self.crates.inside(&ts[0]));
            let rest_map: Vec<(&str, RustTy)> =
                rest.iter().zip(&ts[1..]).map(|(p, t)| (p.as_str(), self.crates.inside(t))).collect();
            let (_, impl_typed, impl_ret) =
                self.rust_signature(f, |t| self.shown_ty(&with_params(t, first, &rest_map)));
            let impl_own: Vec<String> = impl_typed
                .iter()
                .zip(&f.params)
                .map(|(p, of)| if is_changing(&of) { format!("mut {p}") } else { p.clone() })
                .collect();
            let impl_args = if ts.len() == 1 {
                String::new()
            } else {
                let args: Vec<String> = rest_map.iter().map(|(_, t)| self.shown_ty(t)).collect();
                format!("<{}>", args.join(", "))
            };
            let from = rust_word(&instance_name(plain, ts));
            put!(
                self,
                "\nimpl {bound}{impl_args} for {ty_first} {{\n    fn {name}({}){impl_ret} {{\n",
                impl_own.join(", ")
            );
            put!(self, "        nozomi::from_rust::{from}({})\n    }}\n}}\n", given.join(", "));
        }
    }
    fn shown_const(&mut self, name: &str, docs: &[String], value: &Expr) {
        docs.iter().for_each(|line| put!(self, "{line}\n"));
        let (ty, value) = (self.const_ty(&value.ty), self.const_value(value));
        put!(self, "pub const {}: {ty} = {value};\n", rust_word(name));
    }
    fn const_ty(&self, t: &Ty) -> String {
        match t {
            Ty::Str => "&str".into(),
            Ty::Vector(t) => format!("&[{}]", self.const_ty(t)),
            Ty::Option(t) => format!("{}<{}>", self.known("Option", "::std::option::Option"), self.const_ty(t)),
            Ty::Tuple(ts) => format!("({})", ts.iter().map(|t| self.const_ty(t)).collect::<Vec<_>>().join(", ")),
            t => self.shown_ty(&self.crates.inside(t)),
        }
    }
    /// What `lower/constants.rs` leaves of a value.
    fn const_value(&self, e: &Expr) -> String {
        let all = |xs: &[Expr]| xs.iter().map(|x| self.const_value(x)).collect::<Vec<_>>().join(", ");
        let name = || self.shown_ty(&self.crates.inside(&e.ty));
        let named = |fields: Vec<(&String, String)>| {
            let fields: Vec<String> = fields.iter().map(|(n, x)| format!("{}: {x}", rust_word(n))).collect();
            format!("{{ {} }}", fields.join(", "))
        };

        match &e.kind {
            Kind::Unit => "()".into(),
            Kind::Bool(x) => x.to_string(),
            Kind::Int(n) => n.to_string(),
            Kind::Float(n) if e.ty == Ty::Float("f32") => format!("{:?}", *n as f32),
            Kind::Float(n) => format!("{n:?}"),
            Kind::Char(c) => format!("{c:?}"),
            Kind::Str(text) => format!("{text:?}"),
            Kind::Limit(n) => match &e.ty {
                Ty::Float(t) if *n == "PI" => format!("std::{t}::consts::{n}"),
                t => format!("{t}::{n}"),
            },
            Kind::Vector(xs) => format!("&[{}]", all(xs)),
            Kind::Tuple(xs) => format!("({})", all(xs)),
            Kind::Struct(fields) => {
                let fields = fields.iter().map(|(n, x)| (n, self.const_value(x))).collect();
                format!("{} {}", name(), named(fields))
            }
            Kind::Variant(v, xs) => {
                let of = if let Ty::Option(_) = e.ty { String::new() } else { format!("{}::", name()) };
                let fields = self.fields_of(&e.ty, Some(v));

                match &self.types.get(&e.ty).map(|t| &t.kind) {
                    _ if xs.is_empty() => format!("{of}{}", rust_word(v)),
                    Some(TypeKind::Enum(variants)) if variants.iter().any(|x| x.name == *v && x.record) => {
                        let parts = fields.iter().zip(xs).map(|(f, x)| (&f.name, self.const_value(x))).collect();
                        format!("{of}{} {}", rust_word(v), named(parts))
                    }
                    _ => format!("{of}{}({})", rust_word(v), all(xs)),
                }
            }
            _ => unreachable!("not a constant"),
        }
    }
    fn shown_impl(&mut self, of: &str, tr: &str, f: &ListedFn) {
        let (name, method) = (rust_word(crate::link::short_name(of)), method_name(of, tr));
        let text = match tr {
            "Eq" => EQ,
            "Ord" => ORD,
            "Default" => DEFAULT,
            _ => DISPLAY,
        };
        // A small type is given by value.
        let is_small = f.params.first().is_some_and(|p| !matches!(p.1, Ty::Ref(_)));
        let [own, other] = if is_small { ["*self", "*other"] } else { ["self", "other"] };
        let text = text.replace("{name}", &name).replace("{method}", &method);
        self.out.push_str(&text.replace("{self}", own).replace("{other}", other));

        let ty = Ty::Named(of.into(), vec![]);
        // The program may have written it.
        let is_there = self.types.get(&ty).is_some_and(|t| t.rust_impls.iter().any(|i| i.tr == "Rust.std.error.Error"));

        if tr == "Display" && !is_there && self.is_error(&ty) {
            put!(self, "\nimpl std::error::Error for {name} {{}}\n");
        }
    }
    /// Does the `.nzi` list an `impl` of this trait, by its name in Rust?
    fn has_impl(&self, of: &str, tr: &str) -> bool {
        let is_it = |own: &str| own == tr || tr.strip_prefix("Partial") == Some(own);
        self.shown_impls.iter().any(|(name, own)| name == of && is_it(own))
    }
    /// Is it what a function can fail with?
    fn is_error(&self, t: &Ty) -> bool {
        let is_it = |e: &RustTy| *e == RustTy::Twin(t.clone());
        let fails = |t: &Ty| self.crates.inside(t).any(&|t| matches!(t, RustTy::Result(_, e) if is_it(e)));

        self.program.all_listed().any(|f| {
            let given =
                f.params.iter().filter_map(|(_, t)| if let Ty::Fn(_, ret) = t.strip() { Some(&**ret) } else { None });
            given.chain([&without_borrows(&f.ret)]).any(fails)
        })
    }
    fn passed(&self, is: &Passed, ty: impl Fn(&RustTy) -> String) -> String {
        match is {
            Passed::Value(t) => ty(t),
            Passed::Function { name, params, ret, end } => {
                let params: Vec<String> = params.iter().map(&ty).collect();
                let ret = if *ret == RustTy::Unit { String::new() } else { format!(" -> {}", ty(ret)) };
                format!("impl {name}({}){ret}{end}", params.join(", "))
            }
        }
    }

    // ------------------------------------------------------------- nozomi.rs

    fn from_rust(&mut self, name: &str, f: &ListedFn) {
        let params = self.params_from_rust(f);
        let typed: Vec<String> =
            params.iter().map(|p| format!("{}: {}", p.name, self.passed(&p.is, |t| self.rust_ty(t)))).collect();
        let own = without_borrows(&f.ret);
        let ret = self.crates.inside(&own);
        let result = match own == f.ret {
            true => self.give("result", &ret),
            false => self.lend("(&result)", &ret, &f.ret),
        };
        let gives = self.rust_ty(&ret);
        // `rustc` looks here whether all that it holds can go to another thread.
        let (gives, open, wait, close) = match f.is_async {
            true => (format!("impl ::std::future::Future<Output = {gives}> + Send"), " async move {", ".await", "} "),
            false => (gives, "", "", ""),
        };
        let typed = typed.join(", ");
        put!(self, "\n    #[inline]\n    pub fn {}({typed}) -> {gives} {{{open}\n", rust_word(name));

        for p in &params {
            if let Some(made) = &p.made {
                put!(self, "        let mut {} = {made};\n", p.name);
            }
        }

        let given: Vec<&str> = params.iter().map(|p| p.given.as_str()).collect();
        put!(self, "        let result = super::{}({}){wait};\n", f.core, given.join(", "));
        put!(self, "        let result = {result};\n        result\n    {close}}}\n");
    }
    fn params_from_rust(&self, f: &ListedFn) -> Vec<Param> {
        let mut names: Vec<String> = Vec::new();

        for (i, (name, _)) in f.params.iter().enumerate() {
            // `result` is a variable of `from_rust`, and Rust can't write the other three.
            let is_free = !["", "result", "self", "super", "crate"].contains(&name.as_str()) && !names.contains(name);
            names.push(if is_free { name.clone() } else { format!("{name}_{}", i + 1).trim_start_matches('_').into() });
        }

        // A pattern has no name.
        let names = names.iter().map(|n| {
            if n.starts_with(|c: char| c.is_ascii_digit()) {
                format!("value_{n}")
            } else {
                rust_word(n)
            }
        });
        names.zip(&f.params).map(|(name, (_, t))| self.param_from_rust(name, t, f.is_async)).collect()
    }
    fn param_from_rust(&self, name: String, t: &Ty, is_async: bool) -> Param {
        let (is, made, given) = match t {
            Ty::Ref(of) | Ty::RefMut(of) if matches!(**of, Ty::Fn(..)) => {
                let Ty::Fn(params, ret) = &**of else { unreachable!("matched just now") };
                let params: Vec<RustTy> = params.iter().map(|t| self.crates.inside(t)).collect();
                let ret = self.crates.inside(ret);
                let changes = matches!(t, Ty::RefMut(_));
                let called = Called { changes, ..Called::default() };
                let made = self.take(&name, &RustTy::Fn(params.clone(), ret.clone().boxed(), called));
                // A future goes to another thread with all that it was given.
                let (how, end) = match (changes, is_async) {
                    (true, false) => ("FnMut", ""),
                    (true, true) => ("FnMut", " + Send"),
                    (false, false) => ("Fn", " + Sync"),
                    (false, true) => ("Fn", " + Send + Sync"),
                };
                // Nozomi may have it as a function that changes something, also if Rust's doesn't.
                (Passed::Function { name: how, params, ret, end }, Some(made), format!("&mut {name}"))
            }
            Ty::Ref(of) if self.crates.is_hidden(of) => {
                (Passed::Value(self.crates.inside(t)), None, format!("&{name}.0"))
            }
            Ty::RefMut(of) if self.crates.is_hidden(of) => {
                (Passed::Value(self.crates.inside(t)), None, format!("&mut {name}.0"))
            }
            Ty::Ref(of) => {
                let is = Passed::Value(self.crates.inside(t));
                let (made, given) = match &**of {
                    Ty::Str => (None, format!("nz::Str({name})")),
                    Ty::Vector(item) => {
                        let item = self.crates.inside(item);

                        if self.is_same(&item) {
                            (None, format!("nz::List({name})"))
                        } else {
                            let items = RustTy::Iter(item.boxed());
                            (Some(self.take(&format!("{name}.iter().cloned()"), &items)), format!("nz::lend(&{name})"))
                        }
                    }
                    of => match self.crates.inside(of) {
                        of if self.is_same(&of) => (None, name.clone()),
                        of => {
                            let copied = match &of {
                                RustTy::Map(..) | RustTy::SortedMap(..) => {
                                    format!("{name}.iter().map(|(k, v)| (k.clone(), v.clone()))")
                                }
                                RustTy::Set(..) => format!("{name}.iter().cloned()"),
                                _ => format!("{name}.clone()"),
                            };
                            (Some(self.take(&copied, &of)), format!("&{name}"))
                        }
                    },
                };
                (is, made, given)
            }
            Ty::RefMut(of) => {
                let own = self.crates.inside(of);
                let is = Passed::Value(RustTy::Ref(true, own.clone().boxed()));

                if self.is_same(&own) {
                    (is, None, name.clone())
                } else {
                    // Also when the function stops halfway, what it changed goes back.
                    let value = match own {
                        RustTy::Text(_)
                        | RustTy::Vec(_)
                        | RustTy::Map(..)
                        | RustTy::Set(..)
                        | RustTy::SortedMap(..) => {
                            format!("::std::mem::take({name})")
                        }
                        _ => format!("{name}.clone()"),
                    };
                    let (value, back) = (self.take(&value, &own), self.give("x", &own));
                    let made = format!("{{ let own = {value}; nz::PutBack::new(own, {name}, |x| {back}) }}");
                    (is, Some(made), format!("{name}.value()"))
                }
            }
            t => {
                let is = self.crates.inside(t);
                let made = self.take(&name, &is);
                let made = (made != name).then_some(made);
                (Passed::Value(is), made, name.clone())
            }
        };
        Param { name, is, made, given }
    }
}

/// What `from_rust` calls the instance of a function for these types: `pair_for_u32_String`.
fn instance_name(function: &str, ts: &[Ty]) -> String {
    let parts: Vec<String> = ts
        .iter()
        .map(|t| match t {
            Ty::Named(n, _) => crate::link::short_name(n).to_string(),
            t => t.to_string(),
        })
        .collect();
    format!("{function}_for_{}", parts.join("_"))
}

/// The type in a trait or impl: `first` becomes `Self`, and any param in `rest` is replaced.
fn with_params(t: &RustTy, first: &str, rest: &[(&str, RustTy)]) -> RustTy {
    match t {
        RustTy::Core(Ty::Param(name)) | RustTy::Param(name) if name == first => RustTy::Param("Self".into()),
        RustTy::Core(Ty::Param(name)) | RustTy::Param(name) => {
            rest.iter().find(|(p, _)| *p == name).map_or_else(|| t.clone(), |(_, r)| r.clone())
        }
        RustTy::Twin(ty) => RustTy::Twin(ty_with_params(ty, first, rest)),
        t => t.map(&mut |child| with_params(child, first, rest)),
    }
}

fn ty_with_params(t: &Ty, first: &str, rest: &[(&str, RustTy)]) -> Ty {
    let one = |t: &Ty| Box::new(ty_with_params(t, first, rest));
    match t {
        Ty::Param(name) if name == first => Ty::Param("Self".into()),
        Ty::Param(name) => rest.iter().find(|(p, _)| *p == name).map_or_else(|| t.clone(), |(_, r)| r.exactly()),
        Ty::Named(n, args) => Ty::Named(n.clone(), args.iter().map(|a| ty_with_params(a, first, rest)).collect()),
        Ty::Vector(a) => Ty::Vector(one(a)),
        Ty::Option(a) => Ty::Option(one(a)),
        Ty::Result(a, b) => Ty::Result(one(a), one(b)),
        Ty::Map(a, b) => Ty::Map(one(a), one(b)),
        Ty::Tuple(ts) => Ty::Tuple(ts.iter().map(|a| ty_with_params(a, first, rest)).collect()),
        Ty::Ref(a) => Ty::Ref(one(a)),
        Ty::RefMut(a) => Ty::RefMut(one(a)),
        t => t.clone(),
    }
}

/// An argument of a generic function, as the instance for one type wants it: a small value
/// itself where others are borrowed, and a `&str` for a `&String`.
fn given_to(name: &str, any: &Ty, own: &Ty) -> String {
    let is_small = |any: &Ty, own: &Ty| matches!(any, Ty::Ref(_)) && !matches!(own, Ty::Ref(_));

    let (Ty::Fn(any, _), Ty::Fn(own, _)) = (any.strip(), own.strip()) else {
        return if is_small(any, own) { format!("*{name}") } else { name.into() };
    };
    let names: Vec<String> = (0..own.len()).map(|i| format!("x{i}")).collect();
    let given = any.iter().zip(own).zip(&names).map(|((any, own), x)| match (any, own) {
        _ if is_small(any, own) => format!("&{x}"),
        (Ty::Ref(any), Ty::Ref(own)) if **own == Ty::Str && **any != Ty::Str => format!("&{x}.to_string()"),
        _ => x.clone(),
    });
    let given: Vec<String> = given.collect();
    if given == names {
        name.into()
    } else {
        format!("|{}| {name}({})", names.join(", "), given.join(", "))
    }
}

/// What `from_rust` calls the method of a trait: `Item_Display`.
fn method_name(of: &str, tr: &str) -> String {
    format!("{}_{tr}", crate::link::short_name(of))
}

/// What `from_rust` calls an inherent method: `Item__method_total`.
fn inherent_name(of: &str, name: &str) -> String {
    format!("{}__method_{name}", crate::link::short_name(of))
}

pub(super) fn fields(t: &TypeDef) -> impl Iterator<Item = &Field> {
    let (own, variants) = match &t.kind {
        TypeKind::Struct(fields) => (&fields[..], &[][..]),
        TypeKind::Enum(variants) => (&[][..], &variants[..]),
    };
    own.iter().chain(variants.iter().flat_map(|v| &v.fields))
}

/// In the order that people write them.
const OWN_TRAITS: [&str; 9] = ["Debug", "Clone", "Copy", "PartialEq", "Eq", "PartialOrd", "Ord", "Hash", "Default"];

const BTREE_MAP: &str = "::std::collections::BTreeMap";
const HASH_MAP: &str = "::std::collections::HashMap";
const HASH_SET: &str = "::std::collections::HashSet";
const NOT_OF_TABLES: [&str; 4] = ["Copy", "PartialOrd", "Ord", "Hash"];

/// What Rust gets for a result that borrows.
fn without_borrows(t: &Ty) -> Ty {
    let one = |t: &Ty| Box::new(without_borrows(t));

    match t {
        Ty::Ref(t) => without_borrows(t),
        Ty::Vector(t) => Ty::Vector(one(t)),
        Ty::Option(t) => Ty::Option(one(t)),
        Ty::Result(a, b) => Ty::Result(one(a), one(b)),
        Ty::Map(a, b) => Ty::Map(one(a), one(b)),
        Ty::Named(n, args) => Ty::Named(n.clone(), args.iter().map(without_borrows).collect()),
        Ty::Tuple(ts) => Ty::Tuple(ts.iter().map(without_borrows).collect()),
        t => t.clone(),
    }
}
