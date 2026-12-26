//! Rust crates, for `use Rust.regex.Regex`.
//!
//! `package.toml` lists the crates. `cargo.rs` builds them and asks `rustdoc`
//! what is in them, `docs.rs` reads its answer, and `import.rs` turns what the
//! program uses into Nozomi declarations without bodies. The checker treats
//! those like any others. `lower/rust_calls.rs` and `rust/convert.rs` make
//! calls to them real calls of the crate.

mod cargo;
mod docs;
mod import;

pub use cargo::{cache, find_manifest, CratesFor};
pub use import::{written_type, Found, Importer, Problem, RustModule};

use crate::ast::{Expr, ExprKind, FnDef};
use crate::core::Ty;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

/// The crates a program uses, and what the backend needs to call them.
#[derive(Debug, Clone, Default)]
pub struct Crates {
    /// Functions and methods, by `Rust.regex.Regex.new`. A conversion like
    /// `From` has one for each type it takes.
    pub fns: HashMap<String, Vec<RustFn>>,
    /// Structs and enums, by `Rust.regex.Regex`.
    pub types: HashMap<String, RustType>,
    /// The types of the program with a Rust derive.
    pub derives: HashMap<String, Derives>,
    /// The library Set may be called Nozomi.Set if the program has a Set too.
    pub set: Option<String>,
    pub libraries: Libraries,
    /// The associated types of traits, by the name of a `RustTy::Assoc`, and what
    /// each impl says they are.
    pub families: HashMap<String, Vec<RustFamily>>,
}

/// See `Family` in the syntax tree.
#[derive(Debug, Clone)]
pub struct RustFamily {
    pub params: Vec<String>,
    pub args: Vec<RustTy>,
    pub is: RustTy,
}

/// `deriving Rust.serde.Serialize`
#[derive(Debug, Clone)]
pub struct Derives {
    /// `::serde::Serialize`
    pub paths: Vec<String>,
    pub attributes: HashMap<String, Vec<(String, crate::ast::Span)>>,
    /// The type that has them.
    pub span: crate::ast::Span,
}

impl Crates {
    /// Does the program use any Rust? Then only `rustc` can run it.
    pub fn is_used(&self) -> bool {
        !self.fns.is_empty() || !self.types.is_empty()
    }
    /// The type with what its associated types are, where that is known.
    pub fn settled(&self, t: &RustTy) -> RustTy {
        let t = t.map(&mut |t| self.settled(t));
        let RustTy::Assoc(name, args) = &t else { return t };

        for family in self.families.get(name).into_iter().flatten() {
            let pattern = RustTy::Tuple(family.args.clone());

            if let Some(known) = pattern.filled_as(&RustTy::Tuple(args.clone())) {
                return self.settled(&family.is.with(&known));
            }
        }

        t
    }
    /// How a type of the program is spelled inside a Rust type: the `String`
    /// of an `IndexMap<String, u32>` is Rust's.
    pub fn inside(&self, t: &Ty) -> RustTy {
        let one = |t: &Ty| self.inside(t).boxed();

        match t {
            Ty::Unit => RustTy::Unit,
            Ty::Bool => RustTy::Prim("bool".into()),
            Ty::Char => RustTy::Prim("char".into()),
            Ty::Int(n) | Ty::Float(n) => RustTy::Prim(n.to_string()),
            Ty::Str => RustTy::Text(Text::String),
            Ty::Vector(t) => RustTy::Vec(one(t)),
            Ty::Option(t) => RustTy::Option(one(t)),
            Ty::Result(a, b) => RustTy::Result(one(a), one(b)),
            Ty::Map(a, b) => RustTy::Map(one(a), one(b)),
            Ty::Named(n, args) if self.set.as_ref() == Some(n) && args.len() == 1 => {
                RustTy::Set(n.clone(), one(&args[0]))
            }
            Ty::Tuple(ts) => RustTy::Tuple(ts.iter().map(|t| self.inside(t)).collect()),
            Ty::Ref(t) => RustTy::Ref(false, one(t)),
            Ty::RefMut(t) => RustTy::Ref(true, one(t)),
            Ty::Named(n, _) if is_number(n) => RustTy::Number(n.clone()),
            Ty::Named(n, args) if n.starts_with("Rust.") => {
                RustTy::Named(n.clone(), args.iter().map(|t| self.inside(t)).collect())
            }
            Ty::Named(n, _) if self.derives.contains_key(n) => RustTy::Twin(t.clone()),
            t => RustTy::Core(t.clone()),
        }
    }
}

/// What `rustc` needs to find the built crates.
#[derive(Debug, Clone, Default)]
pub struct Libraries {
    /// `regex` and its `.rlib`.
    pub crates: Vec<(String, PathBuf)>,
    /// Folders with the crates those use.
    pub folders: Vec<PathBuf>,
    /// Folders and names of libraries in other languages.
    pub native: Vec<String>,
    /// What Cargo tells a program about its own package, as `CARGO_PKG_VERSION`.
    /// `#[command(version)]` of `clap` reads it.
    pub package: Vec<(String, String)>,
}

#[derive(Debug, Clone)]
pub struct RustFn {
    /// How Rust calls it.
    pub path: Path,
    pub params: Vec<RustTy>,
    pub ret: RustTy,
    /// Its own type parameters.
    pub generics: Vec<Generic>,
    pub is_unsafe: bool,
    /// A constant: its name is all there is to call.
    pub is_value: bool,
    /// The arguments whose borrows the result holds. `true`: not the borrow
    /// itself, but those inside what it points to.
    pub lends: Vec<(usize, bool)>,
    /// The arguments that a `&mut` argument, the first number, can keep: `sink.put text`.
    pub keeps: Vec<(usize, usize, bool)>,
}

#[derive(Debug, Clone)]
pub enum Path {
    Free(String),
    /// A method: the type, the trait it comes from, and its name.
    Method(RustTy, Option<(String, Vec<RustTy>)>, String),
    /// A variant of this enum. It is only called when it holds something.
    Variant(RustTy, String),
    /// A struct made from these fields, or a variant of an enum.
    Record(RustTy, Option<String>, Vec<String>),
    /// A copy of the first argument with these fields changed.
    Update(Vec<String>),
    /// `*place = value`
    Set,
}

/// A type parameter of a function, and how text is passed for it.
#[derive(Debug, Clone)]
pub struct Generic {
    pub name: String,
    pub text: TextAs,
    /// It has no bounds, so a value of the program fits as it is.
    pub is_free: bool,
    /// The function it can be, if it can: `FnMut(&Captures) -> String`.
    pub function: Option<RustTy>,
    /// Its trait is there for a `[T; 2]` and not for a `Vec<T>`.
    pub is_array: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TextAs {
    /// `&str`
    Borrowed,
    /// `String`
    Owned,
    /// `str`, for a parameter that Rust itself takes as `&T`.
    Unsized,
}

#[derive(Debug, Clone)]
pub struct RustType {
    /// `::regex::Regex`
    pub path: String,
    /// `dyn ::shapes::Shape`, if it is a box with that. The types in its brackets
    /// are `{0}` and so on, here and in the path.
    pub object: Option<String>,
    /// Which of its type parameters are numbers.
    pub numbers: Vec<bool>,
    /// How many lifetimes it takes: it borrows from something if it has any.
    pub lifetimes: usize,
    pub is_struct: bool,
    pub clone: bool,
    pub display: bool,
    /// Its fields, or those of each variant, by `field` or `Variant.0`.
    pub fields: HashMap<String, RustTy>,
    /// The structs and variants with a field the program can't see: `""` for
    /// the struct itself.
    pub partial: HashSet<String>,
}

/// A type in the signature of a Rust function.
#[derive(Debug, Clone, PartialEq)]
pub enum RustTy {
    Unit,
    /// A number, a `bool` or a `char`.
    Prim(String),
    Text(Text),
    Vec(Box<RustTy>),
    Slice(Box<RustTy>),
    Array(Box<RustTy>, String),
    /// `HashMap`, which is a `Map` in Nozomi.
    Map(Box<RustTy>, Box<RustTy>),
    Set(String, Box<RustTy>),
    /// `impl IntoIterator<Item = T>` and `impl Iterator<Item = T>`
    Iter(Box<RustTy>),
    Option(Box<RustTy>),
    Result(Box<RustTy>, Box<RustTy>),
    Tuple(Vec<RustTy>),
    Box(Box<RustTy>),
    Ref(bool, Box<RustTy>),
    Range(Box<RustTy>),
    /// A parameter that takes a range with or without its end.
    AnyRange(Box<RustTy>),
    /// `true`: it may change what is around it, as an `FnMut` that isn't kept can.
    Fn(Vec<RustTy>, Box<RustTy>, bool),
    /// An error that is only a message in Nozomi: `Box<dyn Error>`.
    Error,
    /// A type of a crate, `Rust.regex.Match`, or one of the program.
    Named(String, Vec<RustTy>),
    /// `impl Trait` in a result, as the type of a box with it.
    Impl(Box<RustTy>),
    /// The `3` of a `Matrix<f64, 3>`.
    Number(String),
    Param(String),
    /// `<T as Shape>::Side`: the name of the associated type, and what it is for.
    Assoc(String, Vec<RustTy>),
    /// A type of the program that has no Rust spelling here.
    Core(Ty),
    /// A type of the program with a Rust derive. Rust gets a twin of it, with a
    /// `String` and a `Vec` where the type itself has Nozomi's own.
    Twin(Ty),
}

/// The kinds of text Rust has. Nozomi has one: `String`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Text {
    Str,
    String,
    Cow,
    Path,
    PathBuf,
    OsStr,
    OsString,
}

/// Rust's operator traits and the operators as `Rust.*.0` names them: the
/// first impl of `*` is the function `Rust.*.0`, the next one `Rust.*.1`.
const OPERATORS: &[(&str, &str)] = &[
    ("Add", "+"),
    ("Sub", "-"),
    ("Mul", "*"),
    ("Div", "/"),
    ("Rem", "%"),
    ("Shl", "<<"),
    ("Shr", ">>"),
    ("BitXor", "^"),
    ("BitAnd", "&&"),
    ("BitOr", "||"),
    ("AddAssign", "+="),
    ("SubAssign", "-="),
    ("MulAssign", "*="),
    ("DivAssign", "/="),
    ("RemAssign", "%="),
    ("Neg", NEG),
    ("Not", NOT),
    ("Index", INDEX),
    ("IndexMut", INDEX_MUT),
];
pub const NEG: &str = "-x";
pub const NOT: &str = "!x";
pub const INDEX: &str = "[]";
pub const INDEX_MUT: &str = "[]=";

/// The `*` of `Rust.*.0`.
pub fn operator_key(name: &str) -> Option<&'static str> {
    let key = name.strip_prefix("Rust.")?.rsplit_once('.')?.0;
    OPERATORS.iter().map(|o| o.1).find(|k| *k == key)
}

/// The method `shuffle` of a trait, for a type that Nozomi has itself, is the
/// function `Rust.(shuffle).0`.
pub fn trait_method(name: &str) -> Option<&str> {
    name.strip_prefix("Rust.(")?.rsplit_once(").").map(|n| n.0)
}
/// Is this the name of an associated type: `Rust.<shapes.Shape>.Side`?
pub fn is_family(name: &str) -> bool {
    name.starts_with("Rust.<")
}

/// A method can be there once for each kind of its type: the `new` of a
/// `Matrix<f64, 2>`, and that of a `Matrix<f64, 3>`, which is `new#1`.
pub fn numbered(name: &str, version: usize) -> String {
    if version == 0 {
        name.into()
    } else {
        format!("{name}#{version}")
    }
}
pub fn is_version_of(version: &str, name: &str) -> bool {
    version.strip_prefix(name).is_some_and(|rest| rest.is_empty() || rest.starts_with('#'))
}
/// What a `for` over a Rust collection gives, as if it were a method: from the
/// collection itself, and from a borrow of it.
pub const ITEM: &str = "(item)";
pub const LENT_ITEM: &str = "(lent item)";

/// `Rust.shapes.dyn Shape` is the type of a `Box<dyn Shape>`.
const OBJECT: &str = ".dyn ";
/// Without the box, as in `&dyn Shape`, there is this after it.
const UNBOXED: &str = " + ?Sized";

/// `Rust.shapes.dyn Shape` in a message is `dyn Rust.shapes.Shape`.
pub fn with_dyn_first(text: &str) -> String {
    let mut out = text.to_string();

    while let Some(at) = out.find(OBJECT) {
        let start = out[..at].rfind(|c: char| !c.is_alphanumeric() && c != '_' && c != '.').map_or(0, |i| i + 1);
        out.replace_range(at..at + OBJECT.len(), ".");
        out.insert_str(start, "dyn ");
        out = out.replace(" + '_", "").replace(UNBOXED, "");
    }

    out
}

/// Is this name of a type a number, as the `3` in `Matrix<f64, 3>`?
pub fn is_number(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_digit())
}

/// Is it the name of a number, and not something to work out: `N + 1`?
fn is_name(text: &str) -> bool {
    text.starts_with(char::is_alphabetic)
        && text.chars().all(|c| c.is_alphanumeric() || c == '_')
        && text != "true"
        && text != "false"
}

impl Ty {
    /// A type that only `rustc` knows.
    pub fn hidden() -> Ty {
        Ty::Named("Rust._".into(), vec![])
    }
}

/// The body of every imported function starts here, past the end of any file.
const FOREIGN: usize = usize::MAX;

/// Is this the declaration of a Rust function?
pub fn is_foreign(def: &FnDef) -> bool {
    def.body.span.start == FOREIGN
}
fn no_body() -> Expr {
    Expr { kind: ExprKind::Todo, span: FOREIGN..FOREIGN }
}

impl RustTy {
    pub fn boxed(self) -> Box<RustTy> {
        Box::new(self)
    }
    /// Do `f` to each type directly inside.
    pub fn map(&self, f: &mut impl FnMut(&RustTy) -> RustTy) -> RustTy {
        use RustTy::*;
        let mut one = |t: &RustTy| f(t).boxed();

        match self {
            Unit | Prim(_) | Text(_) | Error | Param(_) | Core(_) | Twin(_) | Number(_) => self.clone(),
            Set(n, t) => Set(n.clone(), one(t)),
            Vec(t) => Vec(one(t)),
            Slice(t) => Slice(one(t)),
            Array(t, n) => Array(one(t), n.clone()),
            Iter(t) => Iter(one(t)),
            Option(t) => Option(one(t)),
            Box(t) => Box(one(t)),
            Impl(t) => Impl(one(t)),
            Range(t) => Range(one(t)),
            AnyRange(t) => AnyRange(one(t)),
            Ref(m, t) => Ref(*m, one(t)),
            Result(a, b) => Result(one(a), one(b)),
            Map(a, b) => Map(one(a), one(b)),
            Tuple(ts) => Tuple(ts.iter().map(f).collect()),
            Named(n, ts) => Named(n.clone(), ts.iter().map(f).collect()),
            Assoc(n, ts) => Assoc(n.clone(), ts.iter().map(f).collect()),
            Fn(ps, r, changes) => {
                let r = one(r);
                Fn(ps.iter().map(f).collect(), r, *changes)
            }
        }
    }
    /// The types directly inside.
    pub fn parts(&self) -> Vec<&RustTy> {
        use RustTy::*;

        match self {
            Unit | Prim(_) | Text(_) | Error | Param(_) | Core(_) | Twin(_) | Number(_) => vec![],
            Vec(t)
            | Set(_, t)
            | Impl(t)
            | Slice(t)
            | Array(t, _)
            | Iter(t)
            | Option(t)
            | Box(t)
            | Range(t)
            | AnyRange(t)
            | Ref(_, t) => {
                vec![t]
            }
            Result(a, b) | Map(a, b) => vec![a, b],
            Tuple(ts) | Named(_, ts) | Assoc(_, ts) => ts.iter().collect(),
            Fn(ps, r, _) => ps.iter().chain([&**r]).collect(),
        }
    }
    pub fn any(&self, test: &impl Fn(&RustTy) -> bool) -> bool {
        test(self) || self.parts().into_iter().any(|t| t.any(test))
    }
    pub fn mentions(&self, param: &str) -> bool {
        self.any(&|t| matches!(t, RustTy::Param(p) | RustTy::Array(_, p) if p == param))
    }
    /// Is each `other` one of these too: a `Matrix<f64, 2>` is a `Matrix<T, N>`.
    pub fn covers(&self, other: &RustTy) -> bool {
        self.fits(other, &mut HashMap::new())
    }
    /// The same, with what its parameters are then.
    pub fn filled_as(&self, other: &RustTy) -> Option<HashMap<String, RustTy>> {
        let mut known = HashMap::new();
        let fits = self.fits(other, &mut known);
        fits.then(|| known.into_iter().map(|(name, t)| (name.to_string(), t.clone())).collect())
    }
    /// How many type parameters it has.
    pub fn params(&self) -> usize {
        match self {
            RustTy::Param(_) => 1,
            RustTy::Array(t, n) => t.params() + usize::from(is_name(n)),
            // It follows from the others.
            RustTy::Assoc(..) => 0,
            t => t.parts().into_iter().map(|t| t.params()).sum(),
        }
    }
    /// Can `other` be made from this type by filling in its parameters, and with
    /// what?
    fn fits<'t>(&'t self, other: &'t RustTy, known: &mut HashMap<&'t str, &'t RustTy>) -> bool {
        match self {
            RustTy::Param(p) => return *known.entry(p).or_insert(other) == other,
            // It follows from the others.
            RustTy::Assoc(..) => return true,
            _ => {}
        }

        let (xs, ys) = (self.parts(), other.parts());
        // Without what is inside, they have to be the same.
        let shell = |t: &RustTy| t.map(&mut |_| RustTy::Unit);

        let same = match (self, other) {
            (RustTy::Array(_, n), RustTy::Array(_, m)) => n == m || is_name(n),
            (RustTy::Text(_), RustTy::Text(_)) => true,
            _ => shell(self) == shell(other),
        };

        same && xs.len() == ys.len() && xs.into_iter().zip(ys).all(|(x, y)| x.fits(y, known))
    }
    /// Is it a `dyn Shape` that isn't in a box?
    pub fn is_unboxed(&self) -> bool {
        matches!(self, RustTy::Named(n, _) if n.ends_with(UNBOXED))
    }
    /// Is it a box with a trait's value in it: `Box<dyn Shape>`?
    pub fn is_object(&self) -> bool {
        matches!(self, RustTy::Named(n, _) if n.contains(OBJECT))
    }
    /// Text, a list or anything else that has to be put back after a call that
    /// changes it.
    pub fn is_swapped(&self) -> bool {
        matches!(self, RustTy::Ref(true, t) if matches!(**t, RustTy::Text(Text::String) | RustTy::Vec(_) | RustTy::Twin(_)))
    }
    /// Is a value of this type the same in Rust and in Nozomi?
    pub fn is_same(&self) -> bool {
        use RustTy::*;

        match self {
            Unit | Prim(_) | Named(..) | Core(_) => true,
            Option(_) | Result(..) | Tuple(_) | Ref(..) => self.parts().into_iter().all(|t| t.is_same()),
            _ => false,
        }
    }
    /// Does it hold a borrow? Then Nozomi lends a value for it.
    pub fn holds_borrow(&self) -> bool {
        !matches!(self, RustTy::Fn(..))
            && (matches!(self, RustTy::Ref(..)) || self.parts().into_iter().any(|t| t.holds_borrow()))
    }
    /// What `&T` gives access to: `Option<&T>` for `&Option<T>`.
    pub fn behind(mutable: bool, t: &RustTy) -> RustTy {
        use RustTy::*;
        let behind = |t: &RustTy| RustTy::behind(mutable, t).boxed();

        match t {
            Option(t) => Option(behind(t)),
            Result(a, b) => Result(behind(a), behind(b)),
            Tuple(ts) => Tuple(ts.iter().map(|t| RustTy::behind(mutable, t)).collect()),
            Ref(m, t) => RustTy::behind(mutable && *m, t),
            Unit => Unit,
            t => Ref(mutable, t.clone().boxed()),
        }
    }
    pub fn with(&self, types: &HashMap<String, RustTy>) -> RustTy {
        match self {
            RustTy::Param(p) => types.get(p).cloned().unwrap_or_else(|| self.clone()),
            // `[T; N]`
            RustTy::Array(t, len) => {
                let len = if let Some(RustTy::Number(n) | RustTy::Param(n)) = types.get(len) { n } else { len };
                RustTy::Array(t.with(types).boxed(), len.clone())
            }
            t => t.map(&mut |t| t.with(types)),
        }
    }
}
