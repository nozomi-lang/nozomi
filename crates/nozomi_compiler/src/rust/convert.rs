//! Calls of Rust functions, and the conversions around them.
//!
//! `give` and `lend` make Rust values from Nozomi ones, and `take` does the
//! opposite. All three work on Rust source: an expression goes in, and the
//! converted one comes out. Owned text and lists change hands without a copy.

use super::*;
use crate::lower::{is_steps, INTS};
use crate::ownership::graph::{early_for_rust, lent_function, lent_in_some};
use crate::rust_crates::{
    has_future, has_unnamed, rust_word, Called, Derives, Handed, Path, RustFn, Text, ANY_LENGTH, PIN,
};

/// The Nozomi type of a Rust value that is taken whole.
fn owned(t: &RustTy) -> Ty {
    let one = |t: &RustTy| Box::new(owned(t));

    match t {
        RustTy::Unit | RustTy::Param(_) | RustTy::Assoc(..) => Ty::Unit,
        RustTy::Prim(p) => match p.as_str() {
            "bool" => Ty::Bool,
            "char" => Ty::Char,
            "f32" => Ty::Float("f32"),
            "f64" => Ty::Float("f64"),
            p => INTS.iter().find(|i| **i == p).map_or(Ty::Unit, |i| Ty::Int(i)),
        },
        RustTy::Text(_) => Ty::Str,
        RustTy::Vec(t) | RustTy::Slice(t) | RustTy::Array(t, _) | RustTy::Iter(t) => Ty::Vector(one(t)),
        RustTy::Option(t) => Ty::Option(one(t)),
        RustTy::Result(a, b) => Ty::Result(one(a), one(b)),
        RustTy::Set(n, t) => Ty::Named(n.clone(), vec![owned(t)]),
        RustTy::SortedMap(n, k, v) => Ty::Named(n.clone(), vec![owned(k), owned(v)]),
        RustTy::Map(a, b) => Ty::Map(one(a), one(b)),
        RustTy::Tuple(ts) => Ty::Tuple(ts.iter().map(owned).collect()),
        RustTy::Box(t) | RustTy::Cow(t) | RustTy::Impl(t) | RustTy::Ref(_, t) => owned(t),
        RustTy::Number(n) | RustTy::Duration(n) => Ty::Named(n.clone(), vec![]),
        RustTy::Range(t) | RustTy::AnyRange(t) => Ty::Range(one(t)),
        RustTy::Fn(ps, r, _) => Ty::Fn(ps.iter().map(owned).collect(), one(r)),
        RustTy::Error => Ty::Error,
        RustTy::Named(..) => t.exactly(),
        RustTy::Core(t) | RustTy::Twin(t) | RustTy::Kept(t) => t.clone(),
    }
}
/// The Nozomi type of what `take` makes. Only values that aren't copied out of
/// a borrow stay one.
pub(crate) fn taken(t: &RustTy) -> Ty {
    let one = |t: &RustTy| Box::new(taken(t));

    if let Some((_, t)) = one_borrow("", t) {
        return taken(&t);
    }

    match t {
        RustTy::Ref(m, t) => match (RustTy::behind(*m, t), &**t) {
            (RustTy::Ref(false, _), RustTy::Vec(t) | RustTy::Slice(t) | RustTy::Array(t, _)) if t.is_own() => {
                Ty::Vector(Box::new(owned(t))).by_ref()
            }
            (RustTy::Ref(..), RustTy::Vec(t) | RustTy::Slice(t) | RustTy::Array(t, _)) => {
                Ty::Vector(one(&RustTy::Ref(false, t.clone())))
            }
            (RustTy::Ref(..), RustTy::Map(k, v)) => Ty::Map(Box::new(owned(k)), one(&RustTy::Ref(false, v.clone()))),
            (RustTy::Ref(m, _), RustTy::Box(t) | RustTy::Cow(t)) => taken(&RustTy::Ref(m, t.clone())),
            (RustTy::Ref(false, _), t) if t.is_scalar() => owned(t),
            (RustTy::Ref(false, _), RustTy::Named(..) | RustTy::Core(_)) => owned(t).by_ref(),
            (RustTy::Ref(true, _), RustTy::Named(..) | RustTy::Core(_) | RustTy::Prim(_)) => {
                Ty::RefMut(Box::new(owned(t)))
            }
            (RustTy::Ref(..), _) => owned(t),
            (inside, _) => taken(&inside),
        },
        RustTy::Vec(t) | RustTy::Slice(t) | RustTy::Array(t, _) | RustTy::Iter(t) => Ty::Vector(one(t)),
        RustTy::Option(t) => Ty::Option(one(t)),
        RustTy::Result(a, b) => Ty::Result(one(a), one(b)),
        RustTy::Tuple(ts) => Ty::Tuple(ts.iter().map(taken).collect()),
        RustTy::Box(t) | RustTy::Cow(t) | RustTy::Impl(t) => taken(t),
        t => owned(t),
    }
}
/// Is it a part of a list for Rust to change: `&mut xs[1..]`?
fn is_lent_part(x: &Expr) -> bool {
    matches!(&x.kind, Kind::RefMut(place) if is_changed_part(place))
}
/// The type of what a function of the program gets for it when Rust calls it.
fn handed(t: &RustTy) -> Ty {
    match t.handed() {
        Handed::AsItIs => taken(t),
        Handed::Back(t) => Ty::RefMut(Box::new(owned(t))),
        Handed::MovedOn(t) => Ty::RefMut(Box::new(owned(t).by_ref())),
        Handed::MaybeBack(t) => Ty::Option(Box::new(Ty::RefMut(Box::new(owned(t))))),
        Handed::Parts(ts) => Ty::Tuple(ts.iter().map(handed).collect()),
        Handed::OnlyRead => taken(t).by_ref(),
    }
}
/// A borrow of a borrow as a single one.
fn one_borrow(x: &str, t: &RustTy) -> Option<(String, RustTy)> {
    let RustTy::Ref(outer, t) = t else { return None };
    let RustTy::Ref(inner, t) = &**t else { return None };
    let x = match (outer, inner) {
        (_, false) => format!("(*{x})"),
        (false, true) => format!("(&**{x})"),
        (true, true) => format!("(&mut **{x})"),
    };
    Some((x, RustTy::Ref(*outer && *inner, t.clone())))
}
/// An error's message. That of a thread that stopped has none.
fn error_from(x: &str) -> String {
    format!(
        "{{ use nz::{{RustDisplay, RustName}}; let mut text = nz::text(\"\"); \
         (&nz::Rusty(&{x})).displayed(\"a Rust error\", &mut text); nz::error_new(text) }}"
    )
}
/// `dyn Handler<{0}>` with the types in it.
fn filled(text: &str, args: &[String]) -> String {
    let each = args.iter().enumerate();
    each.fold(text.to_string(), |text, (i, t)| text.replace(&format!("{{{i}}}"), t))
}
const LIST: &str = "collect::<Vector<_>>()";
const RUST_LIST: &str = "collect::<::std::vec::Vec<_>>()";
/// Only `lend_rust_…` makes one, for a value that is asked for its text and dropped before what
/// it points to can change.
const LENT: &str = r#"
pub struct Lent<T>(pub *const T);
impl<T> std::ops::Deref for Lent<T> {
    type Target = T;
    // SAFETY: it points to a value that is borrowed for longer.
    fn deref(&self) -> &T { unsafe { &*self.0 } }
}
impl<T: std::fmt::Display> std::fmt::Display for Lent<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { T::fmt(self, f) }
}
impl<T: std::fmt::Debug> std::fmt::Debug for Lent<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { T::fmt(self, f) }
}
impl<T: std::error::Error> std::error::Error for Lent<T> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> { T::source(self) }
}

"#;
/// Is this the side of a comparison whose length Rust finds?
fn has_any_length(t: &RustTy) -> bool {
    matches!(t, RustTy::Ref(_, t) if matches!(&**t, RustTy::Array(_, len) if len == ANY_LENGTH))
}
/// What makes an array of a list.
fn array_of(len: &str) -> &'static str {
    if len == ANY_LENGTH {
        "nz::rust_array_if"
    } else {
        "nz::rust_array"
    }
}

impl Printer<'_> {
    pub(super) fn rust_ty(&self, t: &RustTy) -> String {
        let one = |t: &RustTy| self.rust_ty(t);
        let all = |ts: &[RustTy]| ts.iter().map(one).collect::<Vec<_>>();

        match t {
            RustTy::Unit => "()".into(),
            RustTy::Prim(p) if p == "never" => "::core::convert::Infallible".into(),
            RustTy::Prim(p) => p.clone(),
            RustTy::Text(t) => match t {
                Text::Str => "str",
                Text::String => "::std::string::String",
                Text::Cow => "::std::borrow::Cow<'_, str>",
                Text::Path => "::std::path::Path",
                Text::PathBuf => "::std::path::PathBuf",
                Text::OsStr => "::std::ffi::OsStr",
                Text::OsString => "::std::ffi::OsString",
            }
            .into(),
            RustTy::Vec(t) => format!("::std::vec::Vec<{}>", one(t)),
            RustTy::Slice(t) => format!("[{}]", one(t)),
            RustTy::Array(t, n) => format!("[{}; {n}]", one(t)),
            RustTy::Number(n) => n.clone(),
            RustTy::Duration(_) => "::std::time::Duration".into(),
            RustTy::Option(t) => format!("Option<{}>", one(t)),
            RustTy::Result(a, b) => format!("Result<{}, {}>", one(a), one(b)),
            RustTy::Set(_, t) => format!("::std::collections::HashSet<{}>", one(t)),
            RustTy::SortedMap(_, k, v) => format!("::std::collections::BTreeMap<{}, {}>", one(k), one(v)),
            RustTy::Map(k, v) => format!("::std::collections::HashMap<{}, {}>", one(k), one(v)),
            RustTy::Tuple(ts) => format!("({},)", all(ts).join(", ")),
            RustTy::Box(t) => format!("Box<{}>", one(t)),
            RustTy::Cow(t) => format!("::std::borrow::Cow<'_, {}>", one(t)),
            RustTy::Ref(true, t) => format!("&mut {}", one(t)),
            RustTy::Ref(false, t) => format!("&{}", one(t)),
            RustTy::Range(t) | RustTy::AnyRange(t) => format!("::std::ops::Range<{}>", one(t)),
            RustTy::Named(n, args) => {
                let Some(t) = self.crates.types.get(n) else { return "_".into() };

                if t.object.is_some() || t.path == "_" {
                    return filled(&t.path, &all(args));
                }

                let mut args = all(args);

                for (i, t) in &t.changed {
                    args.insert(*i, one(t));
                }

                let mut inside = vec!["'_".to_string(); t.lifetimes];
                inside.extend(args);
                format!("{}{}", t.path, angled(&inside))
            }
            // A type with a Rust derive lives in its own module, where `nz` isn't in scope.
            RustTy::Core(Ty::Error) => format!("{}::nz::Error", self.root),
            RustTy::Core(Ty::Future(_)) if self.has_value.get() => "_".into(),
            RustTy::Core(Ty::Future(gives)) => format!("nz::Fut<'_, {}>", one(&self.crates.inside(gives))),
            RustTy::Core(t) => self.ty(t),
            RustTy::Kept(t) if *t.strip() == Ty::Str => "&str".into(),
            RustTy::Kept(_) => "&[u8]".into(),
            RustTy::Twin(t) if self.twin_holds(t) => format!("{}<'_>", self.twin_path(t)),
            RustTy::Twin(t) => self.twin_path(t),
            RustTy::Iter(_)
            | RustTy::Impl(_)
            | RustTy::Fn(..)
            | RustTy::Error
            | RustTy::Param(_)
            | RustTy::Assoc(..) => "_".into(),
        }
    }
    /// `dyn ::shapes::Shape` for a box with one.
    fn object(&self, t: &RustTy) -> Option<String> {
        let RustTy::Named(n, args) = t else { return None };
        let args: Vec<String> = args.iter().map(|t| self.rust_ty(t)).collect();
        Some(filled(self.crates.types.get(n)?.object.as_ref()?, &args))
    }
    /// A type as it starts a path or a pattern: `::regex::Regex`.
    pub(super) fn type_path(&self, t: &Ty) -> String {
        match t {
            Ty::Named(n, _) if n.starts_with("Rust.") => {
                self.crates.types.get(n).map(|t| t.path.clone()).unwrap_or_default()
            }
            t => self.names[t].clone(),
        }
    }
    pub(super) fn show_rust(&mut self, t: &Ty) {
        let Ty::Named(n, _) = t else { return };
        let Some(info) = self.crates.types.get(n).filter(|_| !has_unnamed(t) && !has_future(t)) else { return };

        // What is in a box is shown, and then so is the box.
        let name = match self.object(&self.crates.inside(t)) {
            Some(object) => format!("{} + '_", object.trim_end_matches(" + '_")),
            None => self.ty(t),
        };

        if !self.shown.insert(name.clone()) {
            return;
        }

        // `Repeat<&str, &str, Vec<&str>>` can need that these are the same lifetime. The two of a
        // `&mut &str` never are.
        let (lifetime, name) = match name.matches('&').count() > 1 && !name.contains("&mut ") {
            true => ("<'a>", name.replace('&', "&'a ")),
            false => ("", name),
        };

        let body = |how: &str| show_as(n, "self", how);
        put!(
            self,
            "impl{lifetime} nz::Show for {name} {{\n    fn debug(&self, out: &mut String) {{ {} }}\n",
            body("debugged")
        );

        if info.display {
            put!(self, "    fn display(&self, out: &mut String) {{ {} }}\n", body("displayed"));
        }

        put!(self, "}}\n\n");
    }

    // ------------------------------------------------------------- calls

    /// A call up to its arguments, the names of those if it has any, and how the call ends.
    fn call_in_rust<'f>(&self, f: &'f RustFn, is_empty: bool) -> (String, &'f [String], &'static str) {
        self.type_of_value(|s| s.path_in_rust(f, is_empty))
    }
    fn path_in_rust<'f>(&self, f: &'f RustFn, is_empty: bool) -> (String, &'f [String], &'static str) {
        let mut names_of: &[String] = &[];

        let path = match &f.path {
            Path::Free(p) | Path::Twice(p, _) => p.clone(),
            // The one of `ahash` has a hasher of its own.
            Path::Method(RustTy::Map(k, v), None, name) => {
                format!(
                    "<::std::collections::HashMap<{}, {}, _>>::{}",
                    self.rust_ty(k),
                    self.rust_ty(v),
                    rust_word(name)
                )
            }
            Path::Method(of, None, name) => format!("<{}>::{}", self.rust_ty(of), rust_word(name)),
            Path::Method(of, Some((tr, args)), name) => {
                let args: Vec<String> = args.iter().map(|t| self.rust_ty(t)).collect();
                let of = match of {
                    RustTy::Twin(t) if self.is_lent_for_text(t) => self.lent_path(t),
                    of => self.object(of).unwrap_or_else(|| self.rust_ty(of)),
                };
                format!("<{of} as {tr}{}>::{}", angled(&args), rust_word(name))
            }
            Path::Variant(of, name) => {
                let path = match of {
                    RustTy::Named(n, _) => self.crates.types[n].path.clone(),
                    _ => String::new(),
                };

                let name = rust_word(name);

                if is_empty {
                    let of = self.rust_ty(of);
                    return (format!("<{of}>::{name}"), names_of, "");
                }

                format!("{path}::{name}")
            }
            Path::Record(of, variant, names) => {
                names_of = names;
                let RustTy::Named(n, _) = of else { unreachable!("only a Rust type has a record") };
                let variant = variant.as_ref().map(|v| format!("::{}", rust_word(v))).unwrap_or_default();
                format!("{}{variant}", self.crates.types[n].path)
            }
            Path::Set | Path::Update(_) => unreachable!("written above"),
        };

        let brackets: Vec<String> = f.brackets.iter().map(|t| self.rust_ty(t)).collect();
        let brackets = if brackets.is_empty() { String::new() } else { format!("::<{}>", brackets.join(", ")) };

        let (open, close) = match &f.path {
            Path::Record(..) => (" { ", " }"),
            _ if f.is_value => ("", ""),
            _ => ("(", ")"),
        };

        (format!("{path}{brackets}{open}"), names_of, close)
    }

    /// Does the result say what a type parameter is?
    fn says_type(&self, f: &RustFn) -> bool {
        let has_name = !f.ret.any(&|t| matches!(t, RustTy::Iter(_) | RustTy::Impl(_) | RustTy::Fn(..) | RustTy::Error));
        !f.generics.is_empty() && has_name
    }

    /// A call that a `const` of the program needs, as Rust can have it in one of its own. `None` if
    /// it gets something that only a running program can make.
    pub(super) fn constant_call(&mut self, f: &RustFn, xs: &[Expr]) -> Option<String> {
        if f.is_unsafe || f.is_async || matches!(f.path, Path::Set | Path::Update(_)) {
            return None;
        }

        let args = xs.iter().zip(&f.params).map(|(x, t)| self.constant_argument(x, t));
        let args = args.collect::<Option<Vec<_>>>()?;
        let (open, names, close) = self.call_in_rust(f, xs.is_empty());
        let name = |i: usize| names.get(i).map(|name| format!("{}: ", rust_word(name))).unwrap_or_default();
        let args: Vec<String> = args.iter().enumerate().map(|(i, x)| name(i) + x).collect();
        let call = format!("{open}{}{close}", args.join(", "));

        if self.says_type(f) {
            return Some(format!("{{ let x: {} = {call}; x }}", self.rust_ty(&f.ret)));
        }

        Some(call)
    }

    fn constant_argument(&mut self, x: &Expr, t: &RustTy) -> Option<String> {
        let mut all = |xs: &[Expr], ts: &mut dyn Iterator<Item = &RustTy>| {
            let all: Option<Vec<_>> = xs.iter().zip(ts).map(|(x, t)| self.constant_argument(x, t)).collect();
            Some(all?.iter().map(|x| format!("{x}, ")).collect::<String>())
        };

        match (&x.kind, t) {
            (Kind::Copy(x) | Kind::Move(x), t) => self.constant_argument(x, t),
            (Kind::Vector(xs), RustTy::Array(t, _)) => Some(format!("[{}]", all(xs, &mut std::iter::repeat(&**t))?)),
            (Kind::Tuple(xs), RustTy::Tuple(ts)) => Some(format!("({})", all(xs, &mut ts.iter())?)),
            (Kind::Variant(name, xs), RustTy::Option(t)) if xs.is_empty() || name == "Some" => match &xs[..] {
                [] => Some("None".into()),
                xs => Some(format!("Some({})", all(xs, &mut std::iter::once(&**t))?)),
            },
            (Kind::Str(s), RustTy::Ref(false, t)) if **t == RustTy::Text(Text::Str) => Some(format!("{s:?}")),
            (Kind::Vector(_), RustTy::Ref(false, list)) => match &**list {
                RustTy::Slice(t) => {
                    Some(format!("&{}", self.constant_argument(x, &RustTy::Array(t.clone(), String::new()))?))
                }
                _ => None,
            },
            (Kind::Ref(x), RustTy::Ref(false, inside)) => match &x.kind {
                Kind::Str(_) | Kind::Vector(_) => self.constant_argument(x, t),
                _ => Some(format!("&{}", self.constant_argument(x, inside)?)),
            },
            (Kind::Rust(f, xs), t) if f.ret == *t => self.constant_call(f, xs),
            (Kind::Bool(_) | Kind::Int(_) | Kind::Float(_) | Kind::Char(_) | Kind::Limit(_), t) if self.is_same(t) => {
                let start = self.out.len();
                self.expr(x);
                Some(self.out.split_off(start))
            }
            _ => None,
        }
    }

    /// `lent`: the program only borrows the result, so it isn't copied.
    pub(super) fn rust_call(&mut self, f: &RustFn, xs: &[Expr], lent: bool, span: &Span) {
        let start = self.out.len();

        if let Path::Set = f.path {
            put!(self, "*(");
            self.expr(&xs[0]);
            put!(self, ") = ");
            self.argument(&xs[1], &f.params[1]);
            return self.map.push((start..self.out.len(), span.clone()));
        }

        if let Path::Update(names) = &f.path {
            put!(self, "{{ let mut base = ");
            self.expr(&xs[0]);

            for (n, (x, t)) in names.iter().zip(xs[1..].iter().zip(&f.params[1..])) {
                put!(self, "; let u_{n} = ");
                self.argument(x, t);
            }

            let all: String = names.iter().map(|n| format!("base.{} = u_{n}; ", rust_word(n))).collect();
            put!(self, "; {all}base }}");
            return self.map.push((start..self.out.len(), span.clone()));
        }

        if let Some(call) = f.is_constant.then(|| self.constant_call(f, xs)).flatten() {
            let value = format!("(const {{ {call} }})");
            let taken = self.lent(&value, &f.ret).filter(|_| lent).unwrap_or_else(|| self.take(&value, &f.ret));
            put!(self, "{taken}");
            return self.map.push((start..self.out.len(), span.clone()));
        }

        let (open, names_of, close) = self.call_in_rust(f, xs.is_empty());

        // Lists of two lengths aren't equal, and have no common type in Rust.
        if let Some(list) = f.params.iter().position(has_any_length) {
            put!(self, "match (");

            for (x, t) in xs.iter().zip(&f.params) {
                self.argument(x, t);
                put!(self, ", ");
            }

            let [a, b] = if list == 0 { ["Some(a)", "b"] } else { ["a", "Some(b)"] };
            put!(self, ") {{ ({a}, {b}) => {open}a, b{close}, _ => false }}");
            return self.map.push((start..self.out.len(), span.clone()));
        }

        // A `match` keeps what these borrow from until the call ends.
        let early = early_for_rust(f, xs);
        // Text and lists that the call changes: Rust gets its own kind, and
        // what it leaves is put back.
        let (held, swapped): (Vec<usize>, Vec<usize>) =
            (0..xs.len()).filter(|i| f.params[*i].is_swapped()).partition(|i| self.is_held_by_result(f, *i));
        let mut names = HashMap::new();
        // What the result still changes goes back at the end of the statement, and so after the
        // block for the others.
        let outside = if swapped.is_empty() { &[][..] } else { &held[..] };
        let kept: HashMap<usize, String> = outside.iter().map(|i| (*i, self.fresh("kept"))).collect();

        for i in outside {
            put!(self, "match ");
            self.lent_to_result(&xs[*i], &f.params[*i]);
            put!(self, " {{ {} => ", kept[i]);
        }

        for i in &swapped {
            let RustTy::Ref(_, inside) = &f.params[*i] else { continue };
            let v = self.fresh("own");
            put!(self, "{}let {v}_at = ", if names.is_empty() { "{ " } else { "" });
            self.expr(&xs[*i]);

            let is_part = is_lent_part(&xs[*i]);

            let given = match &**inside {
                RustTy::Slice(item) if is_part => {
                    let item = self.give(&self.taken_out("x", item), item);
                    format!("{v}_at.iter_mut().map(|x| {item}).{RUST_LIST}")
                }
                _ => self.give(&self.taken_out(&format!("{v}_at"), inside), inside),
            };

            // A future can be stopped at any time, and then this gives back what it has so far.
            let given = match &**inside {
                _ if !f.is_async => given,
                RustTy::Slice(item) if is_part => {
                    let back = self.take("x", item);
                    format!("nz::SliceBack::new(nz::vector_from({given}), {v}_at, |x| {back})")
                }
                _ => format!("nz::PutBack::new({given}, {v}_at, |x| {})", self.take("x", inside)),
            };
            put!(self, "; let mut {v} = {given}; ");
            names.insert(*i, v);
        }

        // Without a block around it, what the result borrows from can live as
        // long as in Nozomi: to the end of the statement.
        let hole = "\u{0}";
        let take = |s: &Self, x: &str| s.lent(x, &f.ret).filter(|_| lent).unwrap_or_else(|| s.take(x, &f.ret));
        let once = take(self, hole).matches(hole).count() == 1;
        let result = self.fresh("r");
        let taken = take(self, if once && swapped.is_empty() { hole } else { &result });

        let (before, after) = match taken.split_once(hole) {
            Some((before, after)) => (format!("({before}"), format!("{after})")),
            None if swapped.is_empty() => ("match ".to_string(), format!(" {{ {result} => {taken} }}")),
            None => (format!("let {result} = "), "; ".to_string()),
        };

        put!(self, "{before}");

        // One for each of them: `rustc` thinks that a tuple is still there after its parts were moved.
        for i in &early {
            put!(self, "match (");
            self.argument(&xs[*i], &f.params[*i]);
            let v = self.fresh("a");
            put!(self, ") {{ {v} => ");
            names.insert(*i, v);
        }

        // The result may be all that says what a type parameter is.
        let typed = self.says_type(f);

        if typed {
            let ty = self.type_of_value(|s| s.rust_ty(&f.ret));
            put!(self, "nz::typed::<{ty}>(");
        }

        let [before_wait, wait] = if f.is_async { self.wait_for_rust() } else { ["", ""] };
        put!(self, "{before_wait}");
        put!(self, "{}{open}", if f.is_unsafe { "unsafe { " } else { "" });

        for (i, (x, t)) in xs.iter().zip(&f.params).enumerate() {
            if let Some(name) = names_of.get(i) {
                put!(self, "{}: ", rust_word(name));
            }

            if f.keeps_thread {
                put!(self, "nz::held(");
            }

            match names.get(&i) {
                Some(v) if t.is_swapped() => put!(
                    self,
                    "{}",
                    match f.is_async {
                        true if is_lent_part(x) => format!("&mut {v}.value()[..]"),
                        true => format!("{v}.value()"),
                        false => format!("&mut {v}"),
                    }
                ),
                Some(v) => put!(self, "{v}"),
                None if kept.contains_key(&i) => put!(self, "{}", kept[&i]),
                None if held.contains(&i) => self.lent_to_result(x, t),
                None if f.boxed.contains(&i) => {
                    put!(self, "(Box::new(::std::iter::IntoIterator::into_iter(");
                    self.argument(x, t);
                    put!(self, ")) as Box<dyn ::std::iter::Iterator<Item = _> + '_>)");
                }
                None => self.argument(x, t),
            }

            if f.keeps_thread {
                let (Path::Free(path) | Path::Method(.., path)) = &f.path else { unreachable!("a function") };
                let name = path.rsplit("::").next().unwrap_or_default();
                let message = format!(
                    "`{name}` keeps the thread that this task needs to go on. Use `await` in place of \
                     `{name}`, or call it from a function that no `async` code uses"
                );
                put!(self, ", || {{ nz::trap({message:?}, {}) }})", self.at(span));
            }

            let is_last = matches!(f.path, Path::Twice(_, first) if first == i + 1);
            put!(self, "{}", if is_last { ")(" } else { ", " });
        }

        put!(self, "{close}{}", if f.is_unsafe { " }" } else { "" });
        put!(self, "{wait}{}", if typed { ")" } else { "" });
        put!(self, "{}{after}", " }".repeat(early.len()));

        // The result can lead to what is put back now, as in `fn trimmed(text: &mut String) -> &str`.
        if !swapped.is_empty() && taken != result {
            put!(self, "let {result} = {taken}; ");
        }

        for i in &swapped {
            let RustTy::Ref(_, inside) = &f.params[*i] else { continue };
            let v = &names[i];
            let back = self.take(v, inside);

            if f.is_async {
                put!(self, "drop({v}); ");
            } else if is_lent_part(&xs[*i]) {
                put!(self, "nz::part_back({v}_at, {back}); ");
            } else {
                put!(self, "*{v}_at = {back}; ");
            }
        }

        if !swapped.is_empty() {
            put!(self, "{result} }}{}", " }".repeat(kept.len()));
        }

        self.map.push((start..self.out.len(), span.clone()));
    }

    /// Does this type of a crate have a lifetime in its brackets, as `&Scope<'env>` has?
    pub(super) fn has_lifetime_in_rust(&self, t: &Ty) -> bool {
        let Ty::Named(n, _) = t.strip() else { return false };
        self.crates.types.get(n).is_some_and(|t| t.lifetimes > 0)
    }

    /// Does the result lead to what Rust gets for this `&mut`, as the iterator of
    /// `names.par_iter_mut` does?
    fn is_held_by_result(&self, f: &RustFn, i: usize) -> bool {
        let leads_there = |t: &RustTy| match t {
            RustTy::Named(n, _) => self.crates.types[n].lifetimes > 0,
            RustTy::Ref(_, t) => self.is_same(t),
            _ => false,
        };
        // `Unit` is what a call has that stays in Rust, such as `part_of &mut numbers |> .sort`.
        let stays = f.ret == RustTy::Core(Ty::Unit);
        !f.is_async && f.lends.contains(&(i, false)) && (stays || f.ret.any(&leads_there))
    }

    /// Text or a list in Rust's own kind, for a result that still changes it after the call. It
    /// goes back at the end of the statement.
    fn lent_to_result(&mut self, x: &Expr, t: &RustTy) {
        let RustTy::Ref(_, inside) = t else { unreachable!("only a `&mut` is changed") };

        let (guard, given, back, part) = match &**inside {
            RustTy::Slice(item) if is_lent_part(x) => {
                let given = self.give(&self.taken_out("x", item), item);
                ("SliceBack", given, self.take("x", item), "[..]")
            }
            _ => ("PutBack", self.give(&self.taken_out("x", inside), inside), self.take("x", inside), ""),
        };
        put!(self, "{}nz::{guard}::lent(", if part.is_empty() { "" } else { "&mut " });
        self.expr(x);
        put!(self, ", |x| {given}, |x| {back}).value(){part}");
    }

    /// What goes around a future of a Rust crate. Rust's own runtime awaits it in a function that
    /// is sent, and then only a `within` or a `race` needs more than Rust's `await`.
    fn wait_for_rust(&self) -> [&'static str; 2] {
        match self.is_sent {
            false => ["nz::from_rust(", ").await"],
            true if self.program.sent_can_stop => ["nz::sent::from_rust(", ").await"],
            true => ["(", ").await"],
        }
    }

    /// A call of an `async` function that isn't awaited there. Rust gets the arguments now.
    pub(super) fn rust_future(&mut self, f: &RustFn, xs: &[Expr], span: &Span) {
        let (work, result) = (self.fresh("work"), self.fresh("r"));
        let start = RustFn { is_async: false, ret: RustTy::Core(Ty::Unit), generics: vec![], ..f.clone() };
        put!(self, "{{ let {work} = ");
        self.rust_call(&start, xs, false, span);
        let taken = self.take(&result, &f.ret);
        let [before, after] = self.wait_for_rust();
        // A box couldn't go to another thread.
        let [open, close] = if self.is_sent { ["", ""] } else { ["nz::fut(", ")"] };
        put!(self, "; {open}async move {{ let {result} = {before}{work}{after}; {taken} }}{close} }}");
    }

    /// One argument, converted.
    pub(super) fn argument(&mut self, x: &Expr, t: &RustTy) {
        if let (Ty::Future(_), RustTy::Core(Ty::Future(gives)), true) = (&x.ty, t, self.is_sent) {
            let given = self.give("x", &self.crates.inside(gives));
            let is_same = self.is_same(t);
            put!(self, "{}", if is_same { "" } else { "{ let task = " });
            self.future(x, false);
            let end = format!("; async move {{ let x = task.await; {given} }} }}");
            return put!(self, "{}", if is_same { "" } else { &end });
        }

        // `&dyn Fn(u32)` and `Box<dyn Fn(u32)>`
        if let RustTy::Ref(_, f) | RustTy::Box(f) = t {
            if let RustTy::Fn(..) = **f {
                put!(
                    self,
                    "{}",
                    if let RustTy::Ref(true, _) = t {
                        "&mut ("
                    } else if let RustTy::Box(_) = t {
                        "Box::new("
                    } else {
                        "&("
                    }
                );
                self.argument(x, f);
                return put!(self, ")");
            }
        }

        // Nozomi's own borrow of a text or a list has Rust's inside.
        if t.moved_on().is_some() {
            put!(self, "&mut (*");
            self.expr(x);
            return put!(self, ").0");
        }

        // A literal needs no String around it.
        if let (Kind::Ref(s), RustTy::Ref(false, t)) = (&x.kind, t) {
            if let (Kind::Str(s), RustTy::Text(Text::Str)) = (&s.kind, &**t) {
                return put!(self, "{s:?}");
            }
        }

        if let (Some(inside), RustTy::Option(t)) = (lent_in_some(x, t), t) {
            put!(self, "Some(");

            match &inside.kind {
                Kind::Str(s) => put!(self, "{s:?}"),
                _ => self.argument(inside, t),
            }

            return put!(self, ")");
        }

        if let (Kind::Vector(items), RustTy::Array(t, len)) = (&x.kind, t) {
            if items.len().to_string() == *len {
                put!(self, "[");

                for item in items {
                    self.argument(item, t);
                    put!(self, ", ");
                }

                return put!(self, "]");
            }
        }

        if let (Kind::Range(a, b, is_through), RustTy::AnyRange(t)) = (&x.kind, t) {
            if *a.ty.strip() == Ty::Str {
                let dots = if *is_through { "..=" } else { ".." };
                // Rust's own ranges can't have the `str` of a `T: ?Sized`.
                let lent = RustTy::Ref(false, t.clone());
                let (open, between, close, t) = match **t == RustTy::Text(Text::Str) {
                    true => ("nz::rust_text_range(", ", ", format!(", {is_through})"), &lent),
                    false => ("(", dots, ")".to_string(), &**t),
                };

                put!(self, "{open}");
                self.argument(a, t);
                put!(self, "{between}");
                self.argument(b, t);
                return put!(self, "{close}");
            }
        }

        // `0..=255` has no end that fits a `u8`, so it stays as it is, and so do floats.
        let range = match (&x.kind, t) {
            (Kind::Range(a, b, true), RustTy::AnyRange(_)) => Some((a, b, "..=")),
            (Kind::Range(a, b, false), RustTy::Range(_) | RustTy::AnyRange(_)) if matches!(a.ty, Ty::Float(_)) => {
                Some((a, b, ".."))
            }
            _ => None,
        };

        if let Some((a, b, dots)) = range {
            put!(self, "(");
            self.expr(a);
            put!(self, "{dots}");
            self.expr(b);
            return put!(self, ")");
        }

        // The function that a call gives has a name before it: see `made_fn`.
        if let (RustTy::Fn(_, _, called), Kind::Block(first, Some(closure))) = (t, &x.kind) {
            // What a `match` is about lives as long as the statement. A task has its own values.
            if let Some((name, value, closure)) = lent_function(self.program, x).filter(|_| !called.is_task) {
                put!(self, "match &(");
                self.expr(value);
                put!(self, ") {{ {name} => ");
                self.argument(closure, t);
                return put!(self, " }}");
            }

            put!(self, "{{ ");
            first.iter().for_each(|s| self.stmt(s));
            self.argument(closure, t);
            return put!(self, " }}");
        }

        if let (RustTy::Fn(ps, ret, Called { is_awaited: true, is_task, .. }), Kind::Closure { .. }) = (t, &x.kind) {
            return self.awaited_by_rust(ps, ret, *is_task, x);
        }

        if let RustTy::Fn(ps, ret, Called { is_async_fn: true, .. }) = t {
            return self.async_fn(ps, ret, x);
        }

        if let RustTy::Fn(ps, ret, Called { once: true, .. }) = t {
            if matches!(x.kind, Kind::Closure { .. }) && self.closures.lending.contains(&x.span) {
                return self.called_once(ps, ret, x);
            }
        }

        if let RustTy::Fn(ps, ret, called) = t {
            let names: Vec<String> = ps.iter().map(|_| self.fresh("a")).collect();
            let (made, mut args) = self.all_handed(&names, ps);
            let moves = matches!(x.kind, Kind::Closure { moves: true, .. });
            // Rust can call it often, and it keeps what it has for all of those calls.
            let owns = moves && !called.is_plain && !called.once;
            let typed: Vec<String> = names.iter().zip(ps).map(|(n, t)| format!("{n}: {}", self.rust_ty(t))).collect();

            if owns {
                put!(self, "{{ let mut f = ");
                self.expr(x);
                put!(self, "; move |{}| {{ {made}let r = f", typed.join(", "));
            } else {
                let moves = if moves && called.once { "move " } else { "" };
                put!(self, "{moves}|{}| {{ {made}let r = (", typed.join(", "));
                self.is_called_here = matches!(x.kind, Kind::Closure { .. });
                self.expr(x);
                put!(self, ")");
            }

            if let Ty::Fn(own, _) = x.ty.strip() {
                for (arg, t) in args.iter_mut().zip(own) {
                    if super::is_wide(t) {
                        *arg = format!("nz::lend({arg})");
                    }
                }
            }

            let ret = self.give("r", ret);
            return put!(self, "({}); {ret} }}{}", args.join(", "), if owns { " }" } else { "" });
        }

        let lent = t.holds_borrow();
        // `(&name, &note)` lends each of them by itself.
        let tuple = if let Kind::Ref(x) = &x.kind { x } else { x };

        if let (Kind::Tuple(items), RustTy::Tuple(ts)) = (&tuple.kind, t) {
            if lent || ts.iter().any(|t| matches!(t, RustTy::Fn(..))) {
                return self.parts_given(items, ts);
            }
        }

        // The items of Rust's own list can go to another thread.
        if let (RustTy::Iter(_), Ty::Vector(_), false) = (t, &x.ty, lent || is_steps(x)) {
            return self.converted(x, |s, v| s.give(&format!("nz::rust_vec({v})"), t));
        }

        if let Some(copies) = t.copies_to_lend().filter(|_| t.lends_copies()) {
            return self.converted(x, |s, v| s.lend_copies(&s.lend(v, &copies, x.ty.strip()), t));
        }

        self.converted(x, |s, v| if lent { s.lend(v, t, x.ty.strip()) } else { s.give(v, t) });
    }

    /// A tuple that is written out, where each part is given by itself.
    fn parts_given(&mut self, items: &[Expr], ts: &[RustTy]) {
        put!(self, "(");

        for (item, t) in items.iter().zip(ts) {
            if t.holds_borrow() && !matches!(item.ty, Ty::Ref(_)) {
                let lent = Kind::Ref(Box::new(item.clone()));
                self.argument(&Expr { kind: lent, ty: item.ty.clone().by_ref(), span: item.span.clone() }, t);
            } else {
                self.argument(item, t);
            }

            put!(self, ", ");
        }

        put!(self, ")");
    }

    /// The borrows that a `lends_copies` type has, of these copies. What a `match` is about
    /// lives as long as the call.
    fn lend_copies(&self, copies: &str, t: &RustTy) -> String {
        let (open, t, close) = match t {
            RustTy::Ref(false, t) if matches!(**t, RustTy::Slice(_)) => ("&", &**t, "[..]"),
            RustTy::Ref(false, t) => ("&", &**t, ""),
            t => ("", t, ""),
        };
        format!("{open}match &{copies} {{ x => {} }}{close}", self.borrowed("x", t))
    }
    /// A value of this type that borrows from the copy that `x` points to.
    fn borrowed(&self, x: &str, t: &RustTy) -> String {
        let each = |t: &RustTy| self.borrowed("x", t);

        match t {
            t if !t.is_or_lends_copy() => format!("{x}.clone()"),
            RustTy::Ref(false, t) if matches!(**t, RustTy::Slice(_)) => format!("&{x}[..]"),
            RustTy::Ref(..) => x.to_string(),
            RustTy::Vec(t) | RustTy::Slice(t) => format!("{x}.iter().map(|x| {}).{RUST_LIST}", each(t)),
            RustTy::Iter(t) => format!("{x}.iter().map(|x| {})", each(t)),
            RustTy::Array(t, _) => format!("{x}.each_ref().map(|x| {})", each(t)),
            RustTy::Option(t) => format!("{x}.as_ref().map(|x| {})", each(t)),
            RustTy::Result(a, b) => format!("{x}.as_ref().map(|x| {}).map_err(|x| {})", each(a), each(b)),
            RustTy::Tuple(ts) => {
                let parts: Vec<String> =
                    ts.iter().enumerate().map(|(i, t)| self.borrowed(&format!("(&{x}.{i})"), t)).collect();
                format!("({},)", parts.join(", "))
            }
            _ => unreachable!("`with_copies` has no copies in this one"),
        }
    }

    /// An `async` function that Rust calls and awaits.
    fn awaited_by_rust(&mut self, ps: &[RustTy], ret: &RustTy, is_task: bool, x: &Expr) {
        let Kind::Closure { params, body, moves } = &x.kind else { unreachable!("just seen") };
        let typed: Vec<String> = params.iter().zip(ps).map(|(p, t)| format!("{}: {}", p.0, self.rust_ty(t))).collect();
        // The future has the parameters, and what a `move fun` has. The rest it can borrow.
        let moves = if *moves || !params.is_empty() { "move " } else { "" };

        if is_task {
            put!(self, "async move {{ ");
        } else {
            put!(self, "{moves}|{}| async {moves}{{ ", typed.join(", "));
        }

        for ((name, _), t) in params.iter().zip(ps) {
            put!(self, "let mut {name} = {}; ", self.take(name, t));
        }

        let is_sent = std::mem::replace(&mut self.is_sent, true);
        put!(self, "let r = ");
        self.expr(body);
        put!(self, "; {} }}", self.give("r", ret));
        self.is_sent = is_sent;
    }

    /// The same for an `AsyncFn`. Its future can borrow what the function has.
    fn async_fn(&mut self, ps: &[RustTy], ret: &RustTy, x: &Expr) {
        let (names, moves): (Vec<String>, bool) = match &x.kind {
            Kind::Closure { params, moves, .. } => (params.iter().map(|p| p.0.clone()).collect(), *moves),
            _ => (ps.iter().map(|_| self.fresh("a")).collect(), false),
        };
        let typed: Vec<String> = names.iter().zip(ps).map(|(n, t)| format!("{n}: {}", self.rust_ty(t))).collect();
        let (made, given) = self.all_handed(&names, ps);
        let inline = self.inline.take();
        put!(self, "async {}|{}| {{ {made}", if moves { "move " } else { "" }, typed.join(", "));

        if let Kind::Closure { body, .. } = &x.kind {
            names.iter().zip(given).for_each(|(name, given)| put!(self, "let mut {name} = {given}; "));
            put!(self, "let r = ");
            self.expr(body);
        } else {
            put!(self, "let r = (");
            self.expr(x);
            put!(self, ")({})", given.join(", "));
        }

        put!(self, ".await; {} }}", self.give("r", ret));
        self.inline = inline;
    }

    /// Rust calls this once, and the future borrows what the function has. So the function goes along
    /// with its future.
    fn called_once(&mut self, ps: &[RustTy], ret: &RustTy, x: &Expr) {
        let names: Vec<String> = ps.iter().map(|_| self.fresh("a")).collect();
        let typed: Vec<String> = names.iter().zip(ps).map(|(n, t)| format!("{n}: {}", self.rust_ty(t))).collect();
        put!(self, "{{ let mut f = ");
        self.expr(x);
        put!(self, "; move |{}| {{ ", typed.join(", "));

        let (made, args) = self.all_handed(&names, ps);

        let mut given = made.clone();
        names.iter().zip(args).for_each(|(name, arg)| given += &format!("let {name} = {arg}; "));
        // What goes back to its place in Rust has to live as long as the future.
        let (before, inside) = if made.is_empty() { (given, String::new()) } else { (String::new(), given) };

        put!(
            self,
            "{before}let r = nz::started(async move {{ {inside}let mut f = f; let work = f({}); ",
            names.join(", ")
        );
        put!(self, "nz::later().await; work.await }}); {} }} }}", self.give("r", ret));
    }

    /// The conversion goes around the value's own code. A `let` would end what the value
    /// borrows from too early.
    pub(super) fn converted(&mut self, x: &Expr, convert: impl Fn(&Self, &str) -> String) {
        let hole = "\u{0}";
        let code = convert(self, hole);

        match code.split_once(hole) {
            Some((before, after)) if !after.contains(hole) => {
                put!(self, "{before}(");
                self.expr(x);
                put!(self, "){after}");
            }
            _ => {
                let v = self.fresh("x");
                put!(self, "{{ let {v} = ");
                self.expr(x);
                let code = code.replace(hole, &v);
                put!(self, "; {code} }}");
            }
        }
    }

    /// What a function gets when Rust calls it.
    fn handed(&mut self, x: &str, t: &RustTy, made: &mut String) -> String {
        match t.handed() {
            Handed::AsItIs => match t {
                RustTy::Ref(false, of) if of.is_table() => self.copy_of_table(x, of),
                t => self.take(x, t),
            },
            Handed::Back(of) if self.is_same(of) => x.to_string(),
            Handed::Back(of) => {
                let own = self.fresh("own");
                *made += &format!("let mut {own} = {}; ", self.put_back(x, of));
                format!("{own}.value()")
            }
            Handed::Parts(ts) => {
                let names: Vec<String> = ts.iter().map(|_| self.fresh("a")).collect();
                *made += &format!("let ({},) = {x}; ", names.join(", "));
                let parts: Vec<String> = names.iter().zip(ts).map(|(x, t)| self.handed(x, t, made)).collect();
                self.tuple(&ts.iter().map(handed).collect::<Vec<_>>(), &parts)
            }
            Handed::MovedOn(of) => {
                let own = self.fresh("own");
                let made_of = if let RustTy::Ref(_, of) = of { &**of } else { of };
                let kind = if let RustTy::Text(_) = made_of { "Str" } else { "List" };
                *made += &format!("let mut {own} = nz::PutBack::lent({x}, |x| nz::{kind}(*x), |x| x.0); ");
                format!("{own}.value()")
            }
            Handed::MaybeBack(of) if self.is_same(of) => x.to_string(),
            Handed::MaybeBack(of) => {
                let own = self.fresh("own");
                *made += &format!("let mut {own} = {x}.map(|x| {}); ", self.put_back("x", of));
                format!("{own}.as_mut().map(|x| x.value())")
            }
            Handed::OnlyRead => format!("&{}", self.take(x, t)),
        }
    }

    /// Each value that Rust gives a function, and what has to be there before the call.
    fn all_handed(&mut self, names: &[String], ps: &[RustTy]) -> (String, Vec<String>) {
        let mut made = String::new();
        let args = names.iter().zip(ps).map(|(x, t)| self.handed(x, t, &mut made)).collect();
        (made, args)
    }

    /// Nozomi's own value of what `x` borrows. It goes back when it is dropped.
    fn put_back(&self, x: &str, t: &RustTy) -> String {
        let (guard, value, back) = match t {
            RustTy::Slice(item) => {
                let copy = self.take(&format!("{x}.iter().cloned()"), &RustTy::Iter(item.clone()));
                ("SliceBack", copy, self.give("x", item))
            }
            RustTy::Text(_) | RustTy::Vec(_) | RustTy::Option(_) => {
                ("PutBack", self.take(&format!("::std::mem::take({x})"), t), self.give("x", t))
            }
            _ => ("PutBack", self.take(&format!("(*{x}).clone()"), t), self.give("x", t)),
        };
        format!("{{ let own = {value}; nz::{guard}::new(own, {x}, |x| {back}) }}")
    }
    /// A Map or a Set with copies of what is in the Rust one that `x` borrows.
    pub(super) fn copy_of_table(&self, x: &str, t: &RustTy) -> String {
        match t {
            RustTy::Map(..) => self.take(&format!("{x}.iter().map(|(k, v)| (k.clone(), v.clone()))"), t),
            t => self.take(&format!("{x}.iter().cloned()"), t),
        }
    }

    /// The Nozomi value that `x` points to, for a call that puts another one there.
    fn taken_out(&self, x: &str, t: &RustTy) -> String {
        match t {
            RustTy::Tuple(ts) => {
                let own: Vec<Ty> = ts.iter().map(owned).collect();
                let p = if self.is_last_first(&own) { "p" } else { "" };
                let part = |(i, t): (usize, &RustTy)| self.taken_out(&format!("(&mut {x}.{p}{i})"), t);
                let parts: Vec<String> = ts.iter().enumerate().map(part).collect();
                self.tuple(&own, &parts)
            }
            RustTy::Text(_) | RustTy::Vec(_) | RustTy::Slice(_) | RustTy::Array(..) | RustTy::Option(_) => {
                format!("::std::mem::take({x})")
            }
            _ => format!("(*{x}).clone()"),
        }
    }

    // ------------------------------------------------------------- conversions

    /// An owned Nozomi value as an owned Rust one.
    pub(super) fn give(&self, x: &str, t: &RustTy) -> String {
        if self.is_same(t) {
            return x.to_string();
        }

        let each = |t: &RustTy| self.give("x", t);

        match t {
            RustTy::Text(Text::Cow) => format!("::std::borrow::Cow::Owned(nz::rust_text({x}))"),
            RustTy::Text(Text::PathBuf) => format!("::std::path::PathBuf::from(nz::rust_text({x}))"),
            RustTy::Text(Text::OsString) => format!("::std::ffi::OsString::from(nz::rust_text({x}))"),
            RustTy::Text(_) => format!("nz::rust_text({x})"),
            RustTy::Vec(t) if self.is_same(t) => format!("nz::rust_vec({x})"),
            RustTy::Vec(t) | RustTy::Slice(t) => format!("{x}.into_iter().map(|x| {}).{RUST_LIST}", each(t)),
            RustTy::Iter(t) => format!("{x}.into_iter().map(|x| {})", each(t)),
            RustTy::Array(t, n) => {
                format!("{}::<_, {n}>({x}.into_iter().map(|x| {}).{RUST_LIST})", array_of(n), each(t))
            }
            RustTy::Set(_, item) => format!(
                "{x}.{}.into_iter().map(|(x, ())| {}).collect::<::std::collections::HashSet<_>>()",
                self.field_path(&owned(t), "items"),
                each(item)
            ),
            RustTy::SortedMap(_, k, v) => format!(
                "{{ let mut out = ::std::collections::BTreeMap::new(); let mut stack = ::std::vec![{x}.{}]; \
                 while let Some(node) = stack.pop() {{ \
                 for (k, v) in node.f_keys.into_iter().zip(node.f_values.into_iter()) {{ out.insert({}, {}); }} \
                 for child in node.f_nodes.into_iter() {{ stack.push(child); }} }} out }}",
                self.field_path(&owned(t), "root"),
                self.give("k", k),
                self.give("v", v)
            ),
            RustTy::Map(k, v) => format!(
                "{x}.into_iter().map(|{}| ({}, {})).collect::<::std::collections::HashMap<_, _>>()",
                self.tuple(&[owned(k), owned(v)], &["k".into(), "v".into()]),
                self.give("k", k),
                self.give("v", v)
            ),
            RustTy::Option(t) => format!("{x}.map(|x| {})", each(t)),
            RustTy::Result(a, b) => format!("{x}.map(|x| {}).map_err(|x| {})", each(a), each(b)),
            RustTy::Tuple(ts) => {
                let (names, given) = parts(ts, |x, t| self.give(x, t));
                let own: Vec<Ty> = ts.iter().map(owned).collect();
                format!("{{ let {} = {x}; ({},) }}", self.tuple(&own, &names), given.join(", "))
            }
            RustTy::Box(t) if t.is_object() => x.to_string(),
            RustTy::Box(t) if matches!(**t, RustTy::Slice(_) | RustTy::Text(Text::Str)) => {
                format!("Box::from({})", self.give(x, &t.clone().sized()))
            }
            RustTy::Cow(t) => format!("::std::borrow::Cow::Owned({})", self.give(x, &t.clone().sized())),
            RustTy::Box(t) => format!("Box::new({})", self.give(x, t)),
            RustTy::Range(_) | RustTy::AnyRange(_) => format!("nz::rust_range({x})"),
            RustTy::Duration(_) => format!("nz::rust_duration({x})"),
            RustTy::Error => format!("nz::rust_error({x})"),
            RustTy::Twin(t) => format!("to_rust_{}({x})", self.names[t]),
            RustTy::Kept(_) => format!("{x}.0"),
            RustTy::Core(Ty::Future(gives)) => changed_task(x, &self.give("x", &self.crates.inside(gives))),
            _ => x.to_string(),
        }
    }

    /// A Rust value that borrows from the Nozomi value `x` points to, which is a `from`.
    pub(super) fn lend(&self, x: &str, t: &RustTy, from: &Ty) -> String {
        // An item of a `Vector<&String>`
        if let Ty::Ref(to) = from {
            return self.lend(&format!("(*{x})"), t, to);
        }

        let part = |x: &str, i: usize, t: &RustTy| match from {
            Ty::Vector(of) | Ty::Option(of) if i == 0 => self.lend(x, t, of),
            Ty::Result(a, b) | Ty::Map(a, b) => self.lend(x, t, if i == 0 { a } else { b }),
            Ty::Named(n, of) if i == 0 && self.crates.set.as_ref() == Some(n) => self.lend(x, t, &of[0]),
            Ty::Named(n, of) if self.crates.sorted_map.as_ref() == Some(n) => self.lend(x, t, &of[i]),
            Ty::Tuple(of) if i < of.len() => self.lend(x, t, &of[i]),
            _ => self.lend(x, t, &owned(t)),
        };
        let each = |t: &RustTy| part("x", 0, t);

        match t {
            RustTy::Ref(_, t) if t.is_unboxed() => x.to_string(),
            RustTy::Ref(m, t) if t.is_object() => format!("&{}**{x}", if *m { "mut " } else { "" }),
            RustTy::Ref(false, t) => match &**t {
                RustTy::Text(Text::Str) => format!("nz::lend({x}).0"),
                RustTy::Text(Text::Path) => format!("::std::path::Path::new(nz::lend({x}).0)"),
                RustTy::Text(Text::OsStr) => format!("::std::ffi::OsStr::new(nz::lend({x}).0)"),
                RustTy::Slice(t)
                    if self.is_same(t)
                        && (!t.holds_borrow() || t.is_item_of(Some(from)))
                        && !t.is_behind_items(Some(from)) =>
                {
                    format!("nz::lend({x}).0")
                }
                RustTy::Slice(t) => format!("&nz::lend({x}).0.iter().map(|x| {}).{RUST_LIST}[..]", each(t)),
                t if self.is_same(t) && !t.holds_borrow() => x.to_string(),
                t => format!("&{}", self.lend(x, t, from)),
            },
            RustTy::Ref(true, t) => match &**t {
                RustTy::Slice(_) => format!("&mut (*{x})[..]"),
                _ => x.to_string(),
            },
            RustTy::Text(_) => self.give(&format!("nz::lend({x}).own()"), t),
            RustTy::Set(_, item) => {
                let items = self.field_path(&owned(t), "items");
                format!("{x}.{items}.iter().map(|(x, _)| {}).collect::<::std::collections::HashSet<_>>()", each(item))
            }
            RustTy::SortedMap(_, k, v) => format!(
                "{{ let mut out = ::std::collections::BTreeMap::new(); let mut stack = ::std::vec![&{x}.{}]; \
                 while let Some(node) = stack.pop() {{ \
                 for (k, v) in node.f_keys.0.iter().zip(node.f_values.0.iter()) {{ out.insert({}, {}); }} \
                 for child in node.f_nodes.0.iter() {{ stack.push(child); }} }} out }}",
                self.field_path(&owned(t), "root"),
                part("k", 0, k),
                part("v", 1, v)
            ),
            RustTy::Map(k, v) => format!(
                "{x}.iter().map(|(k, v)| ({}, {})).collect::<::std::collections::HashMap<_, _>>()",
                part("k", 0, k),
                part("v", 1, v)
            ),
            RustTy::Vec(t) => format!("nz::lend({x}).0.iter().map(|x| {}).{RUST_LIST}", each(t)),
            RustTy::Iter(t) => format!("nz::lend({x}).0.iter().map(|x| {})", each(t)),
            RustTy::Array(t, n) => {
                format!("{}::<_, {n}>(nz::lend({x}).0.iter().map(|x| {}).{RUST_LIST})", array_of(n), each(t))
            }
            RustTy::Option(t) => match &**t {
                RustTy::Ref(false, own) if t.is_lent_as_copy(None) => {
                    format!("{x}.as_ref().map(|x| {}).as_ref()", each(own))
                }
                // Lowering doesn't borrow this one.
                RustTy::Ref(true, _) => format!("{x}.map(|x| {})", each(t)),
                t => format!("{x}.as_ref().map(|x| {})", each(t)),
            },
            RustTy::Result(a, b) => {
                format!("{x}.as_ref().map(|x| {}).map_err(|x| {})", part("x", 0, a), part("x", 1, b))
            }
            RustTy::Tuple(ts) => {
                let own = if let Ty::Tuple(own) = from { own.clone() } else { ts.iter().map(owned).collect() };
                let p = if self.is_last_first(&own) { "p" } else { "" };
                let parts: Vec<String> =
                    ts.iter().enumerate().map(|(i, t)| part(&format!("(&x.{p}{i})"), i, t)).collect();
                format!("{{ let x = {x}; ({},) }}", parts.join(", "))
            }
            // Only its text is asked for.
            RustTy::Twin(t) if self.is_lent_for_text(t) => format!("lend_rust_{}({x})", self.names[t]),
            t => self.give(&format!("(*{x}).clone()"), t),
        }
    }

    /// A borrow from Rust as a Nozomi one, for the types where that needs no
    /// copy.
    fn lent(&self, x: &str, t: &RustTy) -> Option<String> {
        let is_text = matches!(t, RustTy::Ref(_, t) if matches!(**t, RustTy::Text(_)));
        let made = if is_text { "nz::Str" } else { "nz::List" };
        t.is_lent_as_it_is().then(|| format!("{made}(&{x}[..])"))
    }
    /// A borrow of text or a list from Rust, if it can stay where it is.
    pub(super) fn lend_from_rust(&mut self, e: &Expr) -> bool {
        if self.copied.contains(&e.span) || !e.from_rust().is_some_and(RustTy::is_lent_as_it_is) {
            return false;
        }

        let start = self.out.len();
        put!(self, "(");

        match &e.kind {
            Kind::Rust(f, xs) => self.rust_call(f, xs, true, &e.span),
            Kind::FromRust(t, x) => self.converted(x, |s, v| s.lent(v, t).expect("checked just now")),
            _ => unreachable!(),
        }

        put!(self, ")");
        self.lent.push((start..self.out.len(), e.span.clone()));
        true
    }

    /// A Rust value as a Nozomi one. `lower/rust_calls.rs` has its type.
    pub(super) fn take(&self, x: &str, t: &RustTy) -> String {
        let each = |t: &RustTy| self.take("x", t);

        // `&&T` and `&&mut T`
        if let Some((x, t)) = one_borrow(x, t) {
            return self.take(&x, &t);
        }

        match t {
            RustTy::Prim(p) if p == "never" => format!("{{ let x: () = match {x} {{}}; x }}"),
            RustTy::Ref(m, t) => match (RustTy::behind(*m, t), &**t) {
                (RustTy::Ref(false, _), t) if t.is_scalar() => format!("(*{x})"),
                (RustTy::Ref(false, _), RustTy::Core(t)) if lends_wide(t) => format!("nz::lend({x})"),
                (RustTy::Ref(..), RustTy::Text(text)) => match text {
                    Text::Str | Text::String | Text::Cow => {
                        format!("nz::text_from(::std::string::String::from(&{x}[..]))")
                    }
                    Text::Path | Text::PathBuf | Text::OsStr | Text::OsString => {
                        format!("nz::text_from({x}.to_string_lossy().into_owned())")
                    }
                },
                (RustTy::Ref(false, _), RustTy::Vec(t) | RustTy::Slice(t) | RustTy::Array(t, _)) if t.is_own() => {
                    format!("nz::List(&{x}[..])")
                }
                (RustTy::Ref(..), RustTy::Vec(t) | RustTy::Slice(t) | RustTy::Array(t, _)) => {
                    let t = RustTy::Ref(false, t.clone());
                    self.new_vector(&taken(&t), format!("{x}.iter().map(|x| {}).{LIST}", each(&t)))
                }
                (RustTy::Ref(..), RustTy::Map(k, v)) => {
                    let value = RustTy::Ref(false, v.clone());
                    let key = match &**k {
                        RustTy::Named(..) => "k.clone()".into(),
                        k => self.take("k", &RustTy::Ref(false, k.clone().boxed())),
                    };
                    let (own, map) =
                        ([owned(k), taken(&value)], self.ty(&Ty::Map(Box::new(owned(k)), Box::new(taken(&value)))));
                    let entry = self.tuple(&own, &[key, self.take("v", &value)]);
                    format!("{x}.iter().map(|(k, v)| {entry}).collect::<{map}>()")
                }
                (RustTy::Ref(m, _), RustTy::Box(t) | RustTy::Cow(t)) => {
                    let inside = if m { format!("(&mut **{x})") } else { format!("(&**{x})") };
                    self.take(&inside, &RustTy::Ref(m, t.clone()))
                }
                (RustTy::Ref(..), RustTy::Error) => error_from(x),
                (RustTy::Ref(..), RustTy::Kept(_)) => self.take(&format!("(*{x})"), t),
                (RustTy::Ref(..), t @ RustTy::Twin(_)) => self.take(&format!("(*{x}).clone()"), t),
                (RustTy::Ref(..), RustTy::Range(_)) => format!("nz::range_from({x}.clone())"),
                (RustTy::Ref(..), RustTy::Duration(_)) => self.take(&format!("(*{x})"), t),
                (RustTy::Ref(..), _) => x.to_string(),
                // `&Option<T>` is taken as an `Option<&T>`.
                (_, t @ (RustTy::Option(_) | RustTy::Result(..))) => {
                    let how = if *m { "as_mut" } else { "as_ref" };
                    self.take(&format!("{x}.{how}()"), &t.map(&mut |t| RustTy::Ref(*m, t.clone().boxed())))
                }
                (_, RustTy::Tuple(ts)) => {
                    let by = if *m { "&mut " } else { "&" };
                    let ts: Vec<RustTy> = ts.iter().map(|t| RustTy::Ref(*m, t.clone().boxed())).collect();
                    let parts: Vec<String> =
                        ts.iter().enumerate().map(|(i, t)| self.take(&format!("({by}x.{i})"), t)).collect();
                    let own: Vec<Ty> = ts.iter().map(taken).collect();
                    format!("match {x} {{ x => {} }}", self.tuple(&own, &parts))
                }
                (RustTy::Unit, _) => "()".into(),
                (inside, _) => self.take(&format!("(*{x})"), &inside),
            },
            RustTy::Text(text) => match text {
                // `x` may own the text and be gone soon, so this is a copy.
                Text::Str => format!("nz::text_from(::std::string::String::from(::std::ops::Deref::deref(&{x})))"),
                Text::String => format!("nz::text_from({x})"),
                Text::Cow => format!("nz::text_from({x}.into_owned())"),
                Text::PathBuf | Text::OsString => format!("nz::text_from_path({x})"),
                _ => format!("nz::text_from({x}.to_string_lossy().into_owned())"),
            },
            RustTy::Vec(t) if self.stays(t) => self.new_vector(&taken(t), format!("nz::vector_from({x})")),
            RustTy::Vec(t) | RustTy::Array(t, _) | RustTy::Iter(t) | RustTy::Slice(t) => {
                self.new_vector(&taken(t), format!("{x}.into_iter().map(|x| {}).{LIST}", each(t)))
            }
            RustTy::Set(_, item) => {
                let set = self.ty(&owned(t));
                format!("{set} {{ f_items: {x}.into_iter().map(|x| ({}, ())).collect() }}", each(item))
            }
            RustTy::SortedMap(_, k, v) => {
                let of = owned(t);
                let (new, insert) = self.filled_maps[&of].split_once(' ').expect("new and insert for SortedMap");
                format!(
                    "{{ let mut map = {new}(); for (k, v) in {x} {{ {insert}(&mut map, {}, {}); }} map }}",
                    self.take("k", k),
                    self.take("v", v)
                )
            }
            RustTy::Map(k, v) => {
                let map = self.map_name(k, v);
                let entry = self.tuple(&[owned(k), owned(v)], &[self.take("k", k), self.take("v", v)]);
                format!("{x}.into_iter().map(|(k, v)| {entry}).collect::<{map}>()")
            }
            RustTy::Option(a) if self.stays(a) => x.to_string(),
            RustTy::Option(t) => format!("{x}.map(|x| {})", each(t)),
            RustTy::Result(a, b) if self.stays(a) && self.stays(b) => x.to_string(),
            RustTy::Result(a, b) => format!("{x}.map(|x| {}).map_err(|x| {})", each(a), each(b)),
            RustTy::Tuple(ts) => {
                let (names, all) = parts(ts, |x, t| self.take(x, t));
                let own: Vec<Ty> = ts.iter().map(taken).collect();

                if names == all && !self.is_last_first(&own) {
                    return x.to_string();
                }

                // In a `match`, what the parts borrow from is there until they are taken.
                format!("match {x} {{ ({},) => {} }}", names.join(", "), self.tuple(&own, &all))
            }
            RustTy::Box(t) if matches!(**t, RustTy::Fn(..)) => self.take(x, t),
            RustTy::Box(t) if matches!(**t, RustTy::Text(Text::Str)) => {
                format!("nz::text_from(::std::string::String::from({x}))")
            }
            RustTy::Box(t) | RustTy::Cow(t) if matches!(**t, RustTy::Slice(_)) => {
                self.take(&format!("::std::vec::Vec::from({x})"), &t.clone().sized())
            }
            RustTy::Fn(ps, r, called) => {
                let names: Vec<String> = (0..ps.len()).map(|i| format!("a{i}")).collect();
                let given = |(x, t): (&String, &RustTy)| {
                    if t.holds_borrow() {
                        self.lend(x, t, &owned(t))
                    } else {
                        self.give(x, t)
                    }
                };
                let args: Vec<String> = names.iter().zip(ps).map(given).collect();
                let result = self.take(&format!("f({})", args.join(", ")), r);
                let mut typed = String::new();
                let mut inside = String::new();

                for (x, t) in names.iter().zip(ps) {
                    let lent = |of: Ty| match t {
                        RustTy::Ref(true, _) => Ty::RefMut(Box::new(of)),
                        _ if t.holds_borrow() => of.by_ref(),
                        _ => of,
                    };
                    let ty = self.ty(&lent(owned(t)));

                    // With its type in the `| |`, Rust would want it to take every borrow.
                    if called.is_for_one {
                        typed += &format!("{x}, ");
                        inside += &format!("let {x} = nz::typed::<{ty}>({x}); ");
                    } else {
                        typed += &format!("{x}: {ty}, ");
                    }
                }

                format!("{{ let mut f = {x}; move |{typed}| {{ {inside}{result} }} }}")
            }
            RustTy::Box(t) | RustTy::Cow(t) => self.take(&format!("(*{x})"), t),
            RustTy::Impl(t) => match &**t {
                // `impl Into<String>`
                RustTy::Text(_) => self.take(&format!("::std::convert::Into::<{}>::into({x})", self.rust_ty(t)), t),
                // `impl AsRef<str>`
                RustTy::Ref(false, of) if matches!(**of, RustTy::Text(_)) => {
                    self.take(&format!("::std::convert::AsRef::<{}>::as_ref(&{x})", self.rust_ty(of)), t)
                }
                RustTy::Named(name, _) if name == PIN => format!("(Box::pin({x}) as {})", self.rust_ty(t)),
                _ => format!("(Box::new({x}) as {})", self.rust_ty(t)),
            },
            RustTy::Range(_) => format!("nz::range_from({x})"),
            RustTy::Duration(_) => format!("nz::duration_from::<{}>({x})", self.ty(&owned(t))),
            RustTy::Error => error_from(x),
            RustTy::Twin(t) => format!("from_rust_{}({x})", self.names[t]),
            RustTy::Kept(t) if *t.strip() == Ty::Str => format!("nz::Str({x})"),
            RustTy::Kept(_) => format!("nz::List({x})"),
            RustTy::Core(Ty::Future(gives)) if !self.is_same(t) => {
                changed_task(x, &self.take("x", &self.crates.inside(gives)))
            }
            _ => x.to_string(),
        }
    }

    // ------------------------------------------------------------- twins

    fn twin_path(&self, t: &Ty) -> String {
        if let Ty::Error = t {
            return "crate::Error".into();
        }

        let Ty::Named(n, _) = t else { unreachable!("only a type with a name has a derive") };
        let short = crate::link::short_name(n);

        if let Ty::Named(n, _) = t {
            if let Some(rust_name) = self.crates.lib_errors.get(n) {
                return format!("crate::{rust_name}");
            }
        }

        if self.is_shown(t) {
            let Ty::Named(n, args) = t else { unreachable!() };
            let base = format!("crate::{}", rust_word(crate::link::short_name(n)));
            if args.is_empty() {
                return base;
            }
            let args: Vec<String> = args.iter().map(|a| self.rust_ty(&self.crates.inside(a))).collect();
            return format!("{base}{}", angled(&args));
        }

        format!("{}::rust_{}::{short}", self.root, self.names[t])
    }
    /// The type in the translated program. Rust can keep a value for ever, so there is nothing
    /// borrowed in it.
    /// Does the Rust type for `t` have a lifetime? One that Rust code can't see into holds functions
    /// that own all they use.
    fn twin_holds(&self, t: &Ty) -> bool {
        let Ty::Named(n, _) = t else { return false };
        self.program.holds(t) && !self.crates.derives.get(n).is_some_and(|d| d.is_hidden)
    }
    pub(super) fn ty_for_rust(&self, t: &Ty) -> String {
        self.ty_with(t, Lifetimes::all("'static"))
    }
    /// Is it an error of Rust, as with `deriving Rust.thiserror.Error`, or a part of one? Rust
    /// wants `Debug` of those.
    fn is_in_error(&self, t: &Ty) -> bool {
        let is_error = |t: &&TypeDef| match &t.ty {
            Ty::Named(n, _) => {
                self.crates.derives.get(n).is_some_and(|d| d.paths.iter().any(|p| p.ends_with("::Error")))
            }
            _ => false,
        };
        let mut left: Vec<&TypeDef> = self.program.types.iter().filter(is_error).collect();
        let mut seen = HashSet::new();

        while let Some(def) = left.pop().filter(|_| !seen.contains(t)) {
            if !seen.insert(def.ty.clone()) {
                continue;
            }

            let fields: Vec<&Field> = match &def.kind {
                TypeKind::Struct(fields) => fields.iter().collect(),
                TypeKind::Enum(variants) => variants.iter().flat_map(|v| &v.fields).collect(),
            };

            for part in fields.iter().map(|f| self.crates.inside(&f.ty)) {
                let is_part = |of: &Ty| part.any(&|t| matches!(t, RustTy::Twin(t) if t == of));
                left.extend(self.program.types.iter().filter(|def| is_part(&def.ty)));
            }
        }

        seen.contains(t)
    }
    /// The Rust type that has the derives of `t`, and the way there and back.
    pub(super) fn twin(&mut self, t: &TypeDef) {
        let Ty::Named(n, _) = &t.ty else { return };
        if self.crates.lib_errors.contains_key(n) && self.program.twins.contains(&t.ty) {
            let (name, twin, own) = (self.names[&t.ty].clone(), self.twin_path(&t.ty), self.ty_for_rust(&t.ty));
            put!(self, "fn to_rust_{name}(x: {own}) -> {twin} {{ {twin}(x) }}\n");
            put!(self, "fn from_rust_{name}(x: {twin}) -> {own} {{ x.0 }}\n\n");
            return;
        }
        let Some(derives) = self.crates.derives.get(n).filter(|_| self.program.twins.contains(&t.ty)) else { return };
        let (start, parts, found) = (self.out.len(), self.map.len(), self.attributes.len());
        let name = self.names[&t.ty].clone();
        let (lifetime, twin, own) = match self.twin_holds(&t.ty) {
            true => ("<'a>", format!("{}<'a>", self.twin_path(&t.ty)), self.ty_with(&t.ty, Lifetimes::all("'a"))),
            false => ("", self.twin_path(&t.ty), self.ty_for_rust(&t.ty)),
        };
        let open = self.open;

        if derives.is_hidden {
            put!(self, "{open}fn to_rust_{name}(x: {own}) -> {twin} {{ {twin}(x) }}\n");
            put!(self, "{open}fn from_rust_{name}(x: {twin}) -> {own} {{ x.0 }}\n\n");
            return;
        }

        let (there, back) = self.twin_type(t, derives, false);

        // `lib.rs` has the type.
        if self.is_shown(&t.ty) {
            self.out.truncate(start);
            self.map.truncate(parts);
            self.attributes.truncate(found);
        }

        put!(self, "{open}fn to_rust_{name}{lifetime}(x: {own}) -> {twin} {{ {there} }}\n");
        put!(self, "{open}fn from_rust_{name}{lifetime}(x: {twin}) -> {own} {{ {back} }}\n\n");

        if self.is_lent_for_text(&t.ty) {
            let (there, _) = self.twin_type(t, derives, true);
            let lent = self.lent_path(&t.ty);
            put!(self, "{open}fn lend_rust_{name}(x: &{own}) -> {lent} {{ {there} }}\n\n");
        }

        // A crate for Rust writes it itself.
        let has_default = derives.paths.iter().any(|p| p.ends_with("Default")) || self.is_shown(&t.ty);

        if let Some(default) = t.default.as_ref().filter(|_| !has_default) {
            put!(self, "impl Default for {twin} {{ fn default() -> Self {{ to_rust_{name}({default}()) }} }}\n\n");
        }

        if !self.is_shown(&t.ty) && t.cloneable {
            self.twin_impls(t, derives, &twin, lifetime);
        } else if !self.is_shown(&t.ty) && self.shows_parts(t, derives) {
            self.show_parts(t, &twin, false);
        }

        if self.is_lent_for_text(&t.ty) && self.shows_parts(t, derives) {
            self.show_parts(t, &self.lent_path(&t.ty), true);
        }

        self.map.push((start..self.out.len(), derives.span.clone()));
    }
    /// What Rust can ask of the twin and only the type itself knows: how it is shown, and an `==`
    /// or an order that the program wrote for it. A copy of the twin becomes the type again.
    fn twin_impls(&mut self, t: &TypeDef, derives: &Derives, twin: &str, lifetime: &str) {
        let name = self.names[&t.ty].clone();
        let itself = |x: &str| format!("from_rust_{name}({x}.clone())");
        let both = format!("&{}, &{}", itself("self"), itself("o"));
        let start = |tr: &str| format!("impl{lifetime} {tr} for {twin}");
        let shows = "fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result";

        if derives.lack("Debug") {
            let start = start("::std::fmt::Debug");
            put!(self, "{start} {{ {shows} {{ nz::rust_debug(&{}, f) }} }}\n", itself("self"));
        }

        if let Some(shown) = &t.display {
            let start = start("::std::fmt::Display");
            let itself = format!("{}{}", if t.copy { "" } else { "&" }, itself("self"));
            put!(self, "{start} {{ {shows} {{ f.pad(&nz::rust_text({shown}({itself}))) }} }}\n");
        }

        if t.is_error && !derives.paths.iter().any(|p| p.ends_with("::Error")) {
            put!(self, "{} {{}}\n", start("::std::error::Error"));
        }

        if t.eq.is_some() && derives.lack("PartialEq") {
            put!(self, "{} {{ fn eq(&self, o: &Self) -> bool {{ PartialEq::eq({both}) }} }}\n", start("PartialEq"));
            put!(self, "{} {{}}\n", start("Eq"));
        }

        if t.cmp.is_some() && derives.lack("PartialOrd") {
            let (partial, whole) = (start("PartialOrd"), start("Ord"));
            let order = "::std::cmp::Ordering";
            put!(
                self,
                "{partial} {{ fn partial_cmp(&self, o: &Self) -> Option<{order}> {{ Some(Ord::cmp(self, o)) }} }}\n"
            );
            put!(self, "{whole} {{ fn cmp(&self, o: &Self) -> {order} {{ Ord::cmp({both}) }} }}\n");
        }
    }
    /// Does Rust get the `Eq` or `Ord` of each part of this type? It needs a copy for one that the
    /// program wrote.
    fn is_compared(&self, t: &Ty, tr: &str, seen: &mut Vec<Ty>) -> bool {
        let Some(def) = self.types.get(t).copied().filter(|def| !def.cloneable && !seen.contains(t)) else {
            return true;
        };
        seen.push(t.clone());

        let fields: Vec<&Field> = match &def.kind {
            TypeKind::Struct(fields) => fields.iter().collect(),
            TypeKind::Enum(variants) => variants.iter().flat_map(|v| &v.fields).collect(),
        };
        let mut left: Vec<RustTy> = fields.iter().map(|f| self.crates.inside(&f.ty)).collect();

        while let Some(part) = left.pop() {
            left.extend(part.parts().into_iter().cloned());

            if matches!(&part, RustTy::Twin(of) if !self.is_compared(of, tr, seen)) {
                return false;
            }
        }

        def.eq.is_none() && (tr != "Ord" || def.cmp.is_none())
    }
    /// Does Rust get a `Debug` for this type, which can't be copied?
    fn shows_parts(&self, t: &TypeDef, derives: &Derives) -> bool {
        let has_debug = || self.is_in_error(&t.ty) || self.has_trait(&t.ty, "Debug", &mut vec![]);
        !t.cloneable && derives.lack("Debug") && has_debug()
    }
    /// Shows a type that can't be copied as Nozomi does, one part after the other.
    fn show_parts(&mut self, t: &TypeDef, rust: &str, is_lent: bool) {
        let Ty::Named(n, _) = &t.ty else { return };
        let short = crate::link::short_name(n);
        let part = |s: &Self, f: &Field, x: String| match s.crates.in_field(&f.ty) {
            RustTy::Option(t) if f.has_box_in_rust() => {
                format!("({x}).as_ref().map(|x| {})", s.shown_part("(&**x)", &t, is_lent))
            }
            t if f.has_box_in_rust() => s.shown_part(&format!("(&**{x})"), &t, is_lent),
            t => s.shown_part(&x, &t, is_lent),
        };
        let record = |s: &Self, fields: &[Field], x: &dyn Fn(usize, &Field) -> String| {
            let each = fields.iter().enumerate();
            let each = each.map(|(i, f)| (if i == 0 { "" } else { ", " }, &f.name, part(s, f, x(i, f))));
            let shown = |(sep, name, x)| format!("out.push_str(\"{sep}{name}: \"); nz::Show::debug(&{x}, &mut out); ");
            each.map(shown).collect::<String>()
        };

        let body = match &t.kind {
            TypeKind::Struct(fields) => {
                let fields = record(self, fields, &|_, f| format!("(&self.{})", self.field_in_rust(&t.ty, &f.name)));
                format!("out.push_str(\"{short} {{ \"); {fields}out.push_str(\" }}\");")
            }
            TypeKind::Enum(variants) => {
                let mut arms = String::new();

                for v in variants {
                    let names: Vec<String> = (0..v.fields.len()).map(|i| format!("p{i}")).collect();
                    let (of, name) = (rust_word(&v.name), &v.name);

                    arms += &match (names.is_empty(), v.record) {
                        (true, _) => format!("Self::{of} => out.push_str(\"{name}\"), "),
                        (_, true) => {
                            let labels =
                                v.fields.iter().zip(&names).map(|(f, x)| format!("{}: {x}", rust_word(&f.name)));
                            let labels = labels.collect::<Vec<_>>().join(", ");
                            let fields = record(self, &v.fields, &|i, _| names[i].clone());
                            format!(
                                "Self::{of} {{ {labels} }} => {{ out.push_str(\"{name} {{ \"); {fields}out.push_str(\" }}\") }} "
                            )
                        }
                        _ => {
                            let parts = v.fields.iter().zip(&names);
                            let parts =
                                parts.map(|(f, x)| format!("nz::payload(&{}, &mut out); ", part(self, f, x.clone())));
                            let parts = parts.collect::<String>();
                            format!("Self::{of}({}) => {{ out.push_str(\"{name}\"); {parts}}} ", names.join(", "))
                        }
                    };
                }

                format!("match self {{ {arms}}}")
            }
        };

        let lifetime = if rust.ends_with("<'a>") { "<'a>" } else { "" };
        put!(self, "impl{lifetime} ::std::fmt::Debug for {rust} {{\n");
        put!(self, "    fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {{\n");
        put!(
            self,
            "        let mut out = String::new();\n        {body}\n        f.pad(&nz::rust_text(out))\n    }}\n}}\n"
        );
    }
    /// Something with an `nz::Show` that shows `x`, which borrows a value of this type.
    fn shown_part(&self, x: &str, t: &RustTy, is_lent: bool) -> String {
        let one = |t: &RustTy| self.shown_part("x", t, is_lent);

        match t {
            RustTy::Unit | RustTy::Prim(_) => x.into(),
            RustTy::Option(t) => format!("{x}.as_ref().map(|x| {})", one(t)),
            RustTy::Vec(t) => format!("{x}.iter().map(|x| {}).{LIST}", one(t)),
            RustTy::Result(a, b) => format!("{x}.as_ref().map(|x| {}).map_err(|x| {})", one(a), one(b)),
            RustTy::Tuple(ts) => {
                let all = ts.iter().enumerate().map(|(i, t)| self.shown_part(&format!("(&{x}.{i})"), t, is_lent));
                format!("({},)", all.collect::<Vec<_>>().join(", "))
            }
            RustTy::Duration(_) => self.take(&format!("(*{x})"), t),
            RustTy::Twin(of) | RustTy::Core(of) => format!("nz::Seen({x}, {})", self.is_compound(x, of, is_lent)),
            _ => format!("nz::Seen({x}, false)"),
        }
    }
    /// Does this value need brackets in a variant, as `Some (Missing 1)` does?
    fn is_compound(&self, x: &str, of: &Ty, is_lent: bool) -> String {
        let Some(TypeDef { kind: TypeKind::Enum(variants), .. }) = self.types.get(of).copied() else {
            return "false".into();
        };
        let path = match self.crates.inside(of) {
            RustTy::Twin(_) if self.crates.is_hidden(of) => return "false".into(),
            RustTy::Twin(_) if is_lent && self.is_lent_for_text(of) => self.lent_path(of),
            RustTy::Twin(_) => self.twin_path(of),
            _ => self.names[of].clone(),
        };
        let is_twin = matches!(self.crates.inside(of), RustTy::Twin(_));
        let start = if is_twin { "" } else { "V_" };
        let path = path.replacen('<', "::<", 1);
        let with_parts = variants.iter().filter(|v| !v.record && !v.fields.is_empty());
        let all = with_parts.map(|v| format!("{path}::{start}{} {{ .. }}", rust_word(&v.name))).collect::<Vec<_>>();

        match all.is_empty() {
            true => "false".into(),
            false => format!("matches!({x}, {})", all.join(" | ")),
        }
    }
    /// The traits of Rust that the twin derives because the type does.
    fn derived_by_twin(&self, t: &TypeDef, derives: &Derives) -> Vec<&'static str> {
        let mut all = vec![];

        for (tr, partial, whole) in [("Eq", "PartialEq", "Eq"), ("Ord", "PartialOrd", "Ord"), ("Hash", "Hash", "")] {
            if t.deriving.iter().any(|d| d == tr) && derives.lack(partial) && self.is_compared(&t.ty, tr, &mut vec![]) {
                all.push(partial);
                all.extend(Some(whole).filter(|whole| !whole.is_empty() && self.is_whole(t)));
            }
        }

        all
    }
    /// The type itself, and the code that makes one of `x` and the other way.
    fn twin_type(&mut self, t: &TypeDef, derives: &Derives, is_lent: bool) -> (String, String) {
        let Ty::Named(n, _) = &t.ty else { unreachable!() };
        let (name, short) = (self.names[&t.ty].clone(), crate::link::short_name(n));
        let (start, twin) = match is_lent {
            true => ("lent", self.lent_path(&t.ty)),
            false => ("rust", self.twin_path(&t.ty)),
        };
        let twin_expr = twin.replacen('<', "::<", 1);
        let open = self.open;
        let paths = if is_lent { &derives.for_text.0 } else { &derives.paths };
        let paths = paths.iter().map(|p| p.as_str());
        // What a crate for Rust shows looks as in Rust.
        let has_debug = || self.is_in_error(&t.ty) || self.shows_parts(t, derives);
        let debug = !is_lent && self.is_shown(&t.ty) && derives.lack("Debug") && has_debug();
        let debug = debug.then_some("Debug");
        let own = if is_lent || self.is_shown(&t.ty) { vec![] } else { self.derived_by_twin(t, derives) };
        let paths: Vec<&str> = paths.chain(t.cloneable.then_some("Clone")).chain(debug).chain(own).collect();
        let attributes = |s: &mut Self, member: &str| {
            for (text, span) in derives.attributes.get(member).into_iter().flatten() {
                let key = text.trim_start_matches("#[").split(['(', ']', '=', ' ']).next().unwrap_or_default();

                if is_lent && !derives.for_text.1.contains(key) {
                    continue;
                }

                // It is written where it is needed.
                let Some(text) = without_borrow(text) else { continue };
                let start = s.out.len();
                put!(s, "\n{text}\n");
                s.map.push((start..s.out.len(), span.clone()));
                s.attributes.push(span.clone());
            }
        };
        // An attribute can have Rust code in it, as `default_value_t` has.
        put!(self, "#[forbid(unsafe_code)]\n{open}mod {start}_{name} {{\n");
        self.named_in_attributes(t, derives);
        put!(self, "    #[derive({})]\n", paths.join(", "));
        attributes(self, "");
        // No more open than the other types: an impl for this one can name them, as `FromStr` does
        // with its error.
        put!(self, "    {}", if open.is_empty() { "pub(crate) " } else { open });
        // The parts of a value, their names in Rust, and what is in them. In
        // Rust, each field that needs a box has its own: `Option<Box<Node>>`.
        let given = |s: &Self, f: &Field, x: &str| match s.crates.in_field(&f.ty) {
            _ if is_lent => s.lent_part(f, x).1,
            RustTy::Option(t) if f.has_box_in_rust() => format!("{x}.map(|x| Box::new({}))", s.give("x", &t)),
            t if f.has_box_in_rust() => format!("Box::new({})", s.give(x, &t)),
            t => s.give(x, &t),
        };
        let taken = |s: &Self, f: &Field, x: &str| match s.crates.in_field(&f.ty) {
            RustTy::Option(t) if f.has_box_in_rust() => format!("{x}.map(|x| {})", s.take("(*x)", &t)),
            t if f.has_box_in_rust() => s.take(&format!("(*{x})"), &t),
            t => s.take(x, &t),
        };
        let ty = |s: &Self, f: &Field| {
            let mut ty = match s.crates.in_field(&f.ty) {
                _ if is_lent => s.lent_part(f, "").0,
                RustTy::Option(t) if f.has_box_in_rust() => format!("Option<Box<{}>>", s.rust_ty(&t)),
                t if f.has_box_in_rust() => format!("Box<{}>", s.rust_ty(&t)),
                t => s.rust_ty(&t),
            };

            if short != "Vec" {
                // `clap` knows a list by how its type is written.
                ty = ty.replace("::std::vec::Vec<", "Vec<");
            }

            // `serde` sees for itself that a `&str` is a borrow, but not what is in other types.
            let is_read = derives.paths.iter().any(|p| p.ends_with("::Deserialize"));
            let has_word = is_read && s.program.holds(&f.ty) && !matches!(s.crates.in_field(&f.ty), RustTy::Kept(_));
            let word = if has_word { "#[serde(borrow)] " } else { "" };
            (word, all_last(&ty, "'a"))
        };
        let lifetime = if self.twin_holds(&t.ty) { "<'a>" } else { "" };
        let (mut there, mut back) = (String::new(), String::new());
        let by = if is_lent { "&" } else { "" };

        match &t.kind {
            TypeKind::Struct(fields) => {
                put!(self, "struct {short}{lifetime} {{ ");

                for f in fields {
                    let (own, rust) = (&f.name, self.field_in_rust(&t.ty, &f.name));
                    attributes(self, own);
                    let (word, ty) = ty(self, f);
                    put!(self, "{word}pub {rust}: {ty}, ");
                    there +=
                        &format!("{rust}: {}, ", given(self, f, &format!("{by}x.{}", self.field_path(&t.ty, own))));
                    back += &format!("f_{own}: {}, ", taken(self, f, &format!("x.{rust}")));
                }

                there = format!("{twin_expr} {{ {there}}}");
                back = match is_boxed(fields) {
                    true => format!("{name} {{ parts: Box::new({name}_parts {{ {back}}}) }}"),
                    false => format!("{name} {{ {back}}}"),
                };
            }
            TypeKind::Enum(variants) => {
                put!(self, "enum {short}{lifetime} {{ ");

                for v in variants {
                    let names: Vec<String> = (0..v.fields.len()).map(|i| format!("p{i}")).collect();
                    let boxed = is_boxed(&v.fields);
                    let place = |x: &String| if self.is_reversed(&t.ty, &v.name) { x.clone() } else { x[1..].into() };
                    let own_part = |x: &String| if boxed { format!("{by}parts.{}", place(x)) } else { x.clone() };
                    let all = || v.fields.iter().zip(&names);
                    let given: Vec<String> = all().map(|(f, x)| given(self, f, &own_part(x))).collect();
                    let taken: Vec<String> = all().map(|(f, x)| taken(self, f, x)).collect();
                    let types: Vec<_> = v.fields.iter().map(|f| ty(self, f)).collect();
                    // `A`, `A(x, y)` or `A { x: x, y: y }`
                    let made = |of: &str, values: &[String]| {
                        let label = |(f, x): (&Field, &String)| format!("{}: {x}", rust_word(&f.name));

                        match (values.is_empty(), v.record) {
                            (true, _) => format!("{of}{}", rust_word(&v.name)),
                            (_, true) => {
                                let parts: Vec<String> = v.fields.iter().zip(values).map(label).collect();
                                format!("{of}{} {{ {} }}", rust_word(&v.name), parts.join(", "))
                            }
                            _ => format!("{of}{}({})", rust_word(&v.name), values.join(", ")),
                        }
                    };
                    let payload = |of: &str, values: &[String]| self.payload(&t.ty, of, values);
                    let own = |values: &[String]| {
                        format!("{name}::V_{}{}", v.name, payload(if boxed { "" } else { &v.name }, values))
                    };
                    let of = format!("{twin_expr}::");

                    let (from, to) = match boxed {
                        true => {
                            let inside = payload(&v.name, &taken);
                            (vec!["parts".into()], vec![format!("Box::new({name}_{}{inside})", v.name)])
                        }
                        false => (names.clone(), taken),
                    };

                    there += &format!("{} => {}, ", own(&from), made(&of, &given));
                    back += &format!("{} => {}, ", made(&of, &names), own(&to));
                    attributes(self, &v.name);

                    if v.record && !types.is_empty() {
                        put!(self, "{} {{ ", rust_word(&v.name));

                        for (f, (word, ty)) in v.fields.iter().zip(types) {
                            attributes(self, &format!("{}.{}", v.name, f.name));
                            put!(self, "{word}{}: {ty}, ", rust_word(&f.name));
                        }

                        put!(self, "}}, ");
                    } else {
                        let cause = self.cause(derives, v);
                        let types = types.into_iter().map(|(word, ty)| format!("{cause}{word}{ty}"));
                        let types: Vec<String> = types.collect();
                        put!(self, "{}, ", made("", &types));
                    }
                }

                (there, back) = (format!("match x {{ {there}}}"), format!("match x {{ {back}}}"));
            }
        }

        put!(self, "}}\n}}\n");
        (there, back)
    }
    /// What goes before the type of the part that this variant comes `from`. Rust can't keep a
    /// borrow as the source of an error.
    pub(super) fn cause(&self, derives: &Derives, v: &Variant) -> &'static str {
        match v.fields.first() {
            Some(f) if derives.causes.contains(&v.name) && !self.program.holds(&f.ty) => "#[source] ",
            _ => "",
        }
    }
    /// Does a Rust derive write its text, while a part of it has no `Clone`? Then there is one
    /// more type for that text, which borrows those parts.
    fn is_lent_for_text(&self, t: &Ty) -> bool {
        let Ty::Named(n, _) = t else { return false };
        let Some(derives) = self.crates.derives.get(n).filter(|d| !d.is_hidden) else { return false };
        let has_text = derives.for_text.0.iter().any(|p| !p.ends_with("::Debug"));
        has_text && self.types.get(t).is_some_and(|def| !def.cloneable)
    }
    fn lent_path(&self, t: &Ty) -> String {
        let Ty::Named(n, _) = t else { unreachable!("only a type with a name has a derive") };
        format!("{}::lent_{}::{}", self.root, self.names[t], crate::link::short_name(n))
    }
    /// The type of a field of that type, and its value from a borrow `x` of the program's field.
    fn lent_part(&self, f: &Field, x: &str) -> (String, String) {
        let boxed = |(ty, x): (String, String)| (format!("Box<{ty}>"), format!("Box::new({x})"));

        match &f.ty {
            Ty::Option(t) if f.has_box_in_rust() => {
                let (ty, value) = boxed(self.lent_value(t, "(&**x)"));
                (format!("Option<{ty}>"), format!("({x}).as_ref().map(|x| {value})"))
            }
            t if f.has_box_in_rust() => boxed(self.lent_value(t, &format!("(&***({x}))"))),
            t => self.lent_value(t, &format!("({x})")),
        }
    }
    fn lent_value(&self, t: &Ty, x: &str) -> (String, String) {
        let rust = self.crates.inside(t);

        match (t, &rust) {
            _ if self.has_clone(t) => (self.rust_ty(&rust), self.give(&format!("(*{x}).clone()"), &rust)),
            (_, RustTy::Twin(of)) => (self.lent_path(of), format!("lend_rust_{}({x})", self.names[of])),
            (Ty::Option(t), _) => {
                let (ty, value) = self.lent_value(t, "x");
                (format!("Option<{ty}>"), format!("{x}.as_ref().map(|x| {value})"))
            }
            (Ty::Vector(t), _) => {
                let (ty, value) = self.lent_value(t, "x");
                (format!("::std::vec::Vec<{ty}>"), format!("nz::lend({x}).0.iter().map(|x| {value}).{RUST_LIST}"))
            }
            _ => (format!("{}::Lent<{}>", self.root, self.rust_ty(&rust)), format!("Lent({x})")),
        }
    }
    fn has_clone(&self, t: &Ty) -> bool {
        match t {
            Ty::Named(n, args) if n.starts_with("Rust.") => self.crates.types.get(n).is_some_and(|of| {
                of.clone && of.clone_if.iter().zip(args).all(|(is_needed, t)| !is_needed || self.has_clone(t))
            }),
            Ty::Named(..) => self.types.get(t).is_none_or(|def| def.cloneable),
            Ty::Vector(t) | Ty::Option(t) => self.has_clone(t),
            Ty::Map(a, b) | Ty::Result(a, b) => self.has_clone(a) && self.has_clone(b),
            Ty::Tuple(ts) => ts.iter().all(|t| self.has_clone(t)),
            _ => true,
        }
    }
    /// What the types with a borrowed part have in place of it.
    pub(super) fn lent_parts(&mut self) {
        if self.program.types.iter().any(|t| self.program.twins.contains(&t.ty) && self.is_lent_for_text(&t.ty)) {
            self.item(|w| w.out += LENT);
        }
    }
    /// `default_value_t = Format::Text` has the name of a type that a field has.
    fn named_in_attributes(&mut self, t: &TypeDef, derives: &Derives) {
        let fields: Vec<&Field> = match &t.kind {
            TypeKind::Struct(fields) => fields.iter().collect(),
            TypeKind::Enum(variants) => variants.iter().flat_map(|v| &v.fields).collect(),
        };
        let mut left: Vec<RustTy> = fields.iter().map(|f| self.crates.inside(&f.ty)).collect();
        let mut seen = HashSet::new();

        while let Some(part) = left.pop() {
            left.extend(part.parts().into_iter().cloned());
            let RustTy::Twin(of @ Ty::Named(n, args)) = &part else { continue };
            let short = crate::link::short_name(n);
            let start = format!("{short}::");
            let is_named = derives.attributes.values().flatten().any(|(text, _)| text.contains(&start));

            if is_named && args.is_empty() && *of != t.ty && seen.insert(short.to_string()) {
                put!(self, "    #[allow(unused_imports)]\n    use {};\n", self.twin_path(of));
            }
        }
    }
    /// The name of the Map that a `HashMap` turns into.
    fn map_name(&self, k: &RustTy, v: &RustTy) -> String {
        self.ty(&Ty::Map(Box::new(owned(k)), Box::new(owned(v))))
    }
    /// Does `take` leave a value of this type as it is?
    fn stays(&self, t: &RustTy) -> bool {
        self.take("x", t) == "x"
    }
    /// Is a value of this type the same in Rust and in Nozomi?
    pub(super) fn is_same(&self, t: &RustTy) -> bool {
        t.is_same() && !self.has_last_first(t) && !self.has_other_task(t)
    }
    /// A task that gives something that Rust has in another form.
    fn has_other_task(&self, t: &RustTy) -> bool {
        match t {
            RustTy::Named(..) => false,
            RustTy::Core(Ty::Future(gives)) => !self.is_same(&self.crates.inside(gives)),
            t => t.parts().into_iter().any(|t| self.has_other_task(t)),
        }
    }
    /// A tuple in the brackets of a Rust type, as in `Arc<(A, B)>`, is Rust's own.
    fn has_last_first(&self, t: &RustTy) -> bool {
        match t {
            RustTy::Named(..) => false,
            RustTy::Tuple(ts) if self.is_last_first(&ts.iter().map(owned).collect::<Vec<_>>()) => true,
            t => t.parts().into_iter().any(|t| self.has_last_first(t)),
        }
    }
}

/// The task `task`, which converts its result `x` at the end.
fn changed_task(task: &str, x: &str) -> String {
    format!("{{ let task = {task}; nz::fut(async move {{ let x = task.await; {x} }}) }}")
}

/// A name for each part of a tuple, and the converted part.
fn parts(ts: &[RustTy], part: impl Fn(&str, &RustTy) -> String) -> (Vec<String>, Vec<String>) {
    let names: Vec<String> = (0..ts.len()).map(|i| format!("x{i}")).collect();
    let all = names.iter().zip(ts).map(|(n, t)| part(n, t)).collect();
    (names, all)
}

/// The attribute without the `borrow` of `#[serde(borrow)]`, or `None` if it has nothing else.
fn without_borrow(attribute: &str) -> Option<String> {
    let Some(inside) = attribute.strip_prefix("#[serde(").and_then(|rest| rest.strip_suffix(")]")) else {
        return Some(attribute.into());
    };
    let parts: Vec<&str> = inside.split(',').filter(|part| part.trim() != "borrow").collect();
    (!parts.is_empty()).then(|| format!("#[serde({})]", parts.join(",")))
}

/// Prints a value of this type of Rust.
fn show_as(name: &str, value: &str, how: &str) -> String {
    let short = crate::link::short_name(name).split(" + ").next().unwrap_or_default();
    format!("use nz::{{RustDisplay, RustDebug, RustName}}; (&nz::Rusty({value})).{how}(\"{short}\", out)")
}

/// What prints a field in the `nz::Show` of its type, if its own type is one of Rust. That doesn't
/// need an `impl`, so it can be in another crate than the runtime.
pub(super) fn show_directly(t: &Ty, place: &str) -> Option<String> {
    let Ty::Named(n, _) = t else { return None };
    is_rust(t).then(|| format!("{{ {} }}", show_as(n, &format!("&{place}"), "debugged")))
}
