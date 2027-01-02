//! Rust crates, for `use Rust.regex.Regex`.
//!
//! `package.toml` lists the crates. `cargo.rs` builds them and asks `rustdoc` what is in them.
//! `private_types.rs` finds what that leaves out, and `aliases.rs` and `ends.rs` ask `rustc` for the
//! rest. `in_folders.rs` knows when Cargo has to be asked again about a team's own crates.
//! `one_processor.rs` makes that short for Rust's own `core`. `rustdoc.rs` writes what matters
//! of it, `kept.rs` keeps that, `docs.rs` reads it, and `import.rs` turns what the program uses into
//! Nozomi declarations without bodies. The checker treats those like any others. `events.rs` lists
//! what a `select` can wait for.
//! `lower/rust_calls.rs` and `rust/convert.rs` make calls to them real calls of the crate.

mod aliases;
mod ask;
mod cargo;
mod directly;
mod docs;
mod ends;
mod events;
mod import;
mod in_folders;
pub(crate) mod kept;
mod one_processor;
mod paragraph;
mod places;
mod private_types;
mod progress;
mod rustdoc;
mod same_docs;
mod shared;

pub use cargo::{
    cache, dependencies, files_in_folders, find_manifest, line_for, name_in, new_lock, rust, text_in, version_in,
    CratesFor, Newer, Package, StdDocs,
};
pub use events::Event;
pub use import::AlreadyRead;
pub use import::{has_own_type, written_type, Found, Implemented, Importer, Own, Problem, RustModule};
pub use places::{place_of, Place};
pub use same_docs::{keep_docs, leave_docs, with_all_methods_of};

use crate::ast::{Expr, ExprKind, FnDef, TraitMethod};
use crate::c_libraries::CLibrary;
use crate::core::Ty;
use crate::link::is_duration;
use crate::lower::INTS;
use nozomi_syntax::table::{HashMap, HashSet, New};
use std::path::PathBuf;

/// The program's own `impl Iterator`, in `Crates::traits`.
pub const ITERATOR: &str = "Iterator";
pub const TO_STRING: &str = "::std::string::ToString";

/// Before the name of a trait that a function of a crate asks for. A program that asks
/// for one itself writes only the name.
pub const ASKED: &str = "asked ";
/// The key of `File::rust_traits` for a type of a crate: its name there, and all traits it has.
/// Beside its crate, only the crate of a trait can write an `impl` of one.
pub fn traits_of(name: &str) -> String {
    format!("traits of {name}")
}
/// The key for a trait whose crate has another name for it.
pub fn renamed(asked: &str) -> String {
    format!("renamed {asked}")
}

/// `Output = T` of a type parameter: a pair of types that are the same.
pub const SAME: &str = "asked same";
/// Before the name of a trait with types in its brackets, as in `P: Parser<I, O>`: those types, and
/// the function that has this trait, and those types for a text.
pub const LIKE: &str = "asked like ";
/// The same after it for `(A, B): Alt<I, O>`, where the `A` and the `B` are each a `Parser<I, O>`.
pub const PARTS: &str = "parts of ";
/// Before the name of a trait of the `async` functions that a crate awaits itself.
pub const HANDLER: &str = "asked handler ";
/// The type of the state that such a function gets from the crate, beside what it takes.
pub const STATE: &str = "asked state";
/// The key for a type with that state in its brackets, such as a `State<Room>`: the trait that makes
/// a part of it from another state, and the places of the state.
pub fn state_in(name: &str) -> String {
    format!("state in {name}")
}
/// Before the name of a trait of a type that a function only gives, where the program has to say
/// which type that is.
pub const SAID: &str = "asked by name ";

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
    /// The library SortedMap, which Rust gets as a `BTreeMap`.
    pub sorted_map: Option<String>,
    /// Standard library error types that can cross to Rust: Nozomi full name -> Rust name.
    pub lib_errors: HashMap<String, String>,
    /// The errors of the library that the program loads. They become `lib_errors` with `--crate`.
    pub std_errors: HashMap<String, String>,
    /// A crate for Rust has a type for `Error`.
    pub shows_error: bool,
    pub libraries: Libraries,
    /// The associated types of traits, by the name of a `RustTy::Assoc`, and what
    /// each impl says they are.
    pub families: HashMap<String, Vec<RustFamily>>,
    /// The types with `FromStr`. What `rustdoc` says about it has no methods if a crate wrote it
    /// for an alias, such as `toml::Table`.
    pub parsed: Vec<RustTy>,
    /// The trait of each method that a type has from one, without the files that name it. See
    /// `File::trait_methods`.
    pub trait_methods: HashMap<String, TraitMethod>,
    /// Where the program names each trait.
    pub trait_uses: HashMap<String, Vec<usize>>,
    /// The traits that types of the program have an `impl` for, by `Rust.my_engine.System`.
    pub traits: HashMap<String, RustTrait>,
    /// The name that a crate gives itself and its version, by the name it has in the program.
    pub versions: HashMap<String, (String, String)>,
}

/// A trait of a crate as an `impl` in the program needs it.
#[derive(Debug, Clone)]
pub struct RustTrait {
    /// `::my_engine::System`
    pub path: String,
    /// `Rust.<my_engine.System>`, which the names of its associated types start with elsewhere.
    pub family: String,
    /// Its associated types.
    pub types: Vec<String>,
    /// The traits of Nozomi that each of them needs, as `Display`, and under `Self` the type itself.
    pub needs: HashMap<String, Vec<String>>,
    /// Its methods. The type it is for is the parameter `Self`, and what the `impl` says
    /// about an associated type is one like `Self.Item`.
    pub fns: HashMap<String, RustFn>,
    /// The error of a result with `RustTy::Error`, by method: its type, and what makes one
    /// of a `{0}`.
    pub errors: HashMap<String, [String; 2]>,
    /// `fn step(&mut self, dt: f32)`, and `let step &mut self (dt: f32) = …`, by method.
    pub shown: HashMap<String, [String; 2]>,
    /// Does it need `Send`, and `Sync`?
    pub on_threads: [bool; 2],
    /// A type with a borrow in it can't have it.
    pub is_static: bool,
    /// The types that have it, by name, and where each `impl` is.
    pub of: HashMap<String, crate::ast::Span>,
}

/// See `Family` in the syntax tree.
#[derive(Debug, Clone)]
pub struct RustFamily {
    pub params: Vec<String>,
    pub args: Vec<RustTy>,
    pub is: RustTy,
}

/// `deriving Rust.serde.Serialize`
#[derive(Debug, Clone, Default)]
pub struct Derives {
    /// `::serde::Serialize`. A type that only a crate for Rust shows has none.
    pub paths: Vec<String>,
    pub attributes: HashMap<String, Vec<(String, crate::ast::Span)>>,
    /// The functions of the program that those name.
    pub functions: Vec<AttributeFn>,
    /// Those that write a text, as `::thiserror::Error` does, and what their attributes start with.
    pub for_text: (Vec<String>, HashSet<String>),
    /// The variants whose `from` is an error for Rust. `thiserror` calls that the source.
    pub causes: HashSet<String>,
    /// The type that has them.
    pub span: crate::ast::Span,
    /// A crate for Rust shows it without its fields.
    pub is_hidden: bool,
}

/// The `usual_port` of `#[serde(default = "usual_port")]`.
#[derive(Debug, Clone)]
pub struct AttributeFn {
    /// Empty for the type itself, otherwise a field, or Variant.field.
    pub member: String,
    pub asks: Asks,
    /// It is about what is inside so many Options and lists of the member's type.
    pub layers: usize,
    /// What Rust's name for it replaces.
    pub span: crate::ast::Span,
    /// The function that the linker wrote, which has the types that Rust asks for and calls the
    /// one of the program.
    pub name: String,
}

/// What Rust wants a function in an attribute for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Asks {
    /// `() -> T`
    Value,
    /// `&T -> bool`
    Test,
    /// `&String -> Result<T, String>`
    Parser,
    /// `&T -> Result<(), ValidationError>`
    Check,
}

impl Derives {
    /// Does none of them give the type this trait? Some say in an attribute what they give.
    pub fn lack(&self, tr: &str) -> bool {
        let in_path = self.paths.iter().any(|p| p.ends_with(&format!("::{tr}")));
        let has =
            |is_it: &dyn Fn(&str) -> bool| self.attributes.get("").into_iter().flatten().any(|(text, _)| is_it(text));
        let words = |text: &str| text.split(|c: char| !c.is_alphanumeric()).any(|word| word == tr);

        // `prost` says it nowhere.
        let by_prost = tr == "Debug"
            && self.paths.iter().any(|p| p == "::prost::Message" || p == "::prost::Oneof")
            && !has(&|text| text.contains("skip_debug"));

        !in_path && !by_prost && !has(&words)
    }
}

impl Crates {
    /// The function of the runtime that runs an `async` function.
    pub fn run(&self) -> &'static str {
        if self.has_tokio() {
            "run_beside_tokio"
        } else {
            "run"
        }
    }
    /// Is one of them built on Tokio, or is it Tokio itself?
    pub fn has_tokio(&self) -> bool {
        self.libraries.crates.iter().any(|(name, _)| name == TOKIO)
    }

    /// Does a crate for Rust show this type without its fields?
    pub fn is_hidden(&self, t: &Ty) -> bool {
        matches!(t, Ty::Named(n, _) if self.derives.get(n).is_some_and(|d| d.is_hidden) || self.lib_errors.contains_key(n))
    }
    /// The names of the types whose values can hold a borrow: `Rust.regex.Match`.
    pub fn lent_types(&self) -> HashSet<String> {
        let lent = self.types.iter().filter(|t| t.1.lifetimes > 0).map(|t| t.0.clone());
        lent.chain([COW.into()]).collect()
    }
    /// Those whose end still uses what they borrow.
    pub fn types_using_borrows(&self) -> HashSet<String> {
        self.types.iter().filter(|t| t.1.uses_borrows).map(|t| t.0.clone()).collect()
    }
    /// Can something happen when a value of this type goes away? Never if it is `Copy`.
    pub fn can_have_end(&self, name: &str) -> bool {
        self.types.get(name).is_none_or(|t| t.object.is_some() || t.lacks.contains(&"Copy"))
    }
    /// Does the program use any Rust? Then only `rustc` can run it.
    pub fn is_used(&self) -> bool {
        !self.fns.is_empty() || !self.types.is_empty()
    }
    /// Does code run in the program that Nozomi didn't make? It may print and end the program.
    pub fn has_others(&self) -> bool {
        self.is_used() || !self.libraries.c.is_empty()
    }
    /// The type with what its associated types are, where that is known.
    pub fn settled(&self, t: &RustTy) -> RustTy {
        let t = t.map(&mut |t| self.settled(t));
        let RustTy::Assoc(name, args) = &t else { return t };

        if name == OUTPUT {
            return self.awaited(&args[0]).map_or(t.clone(), |t| self.settled(&t));
        }

        for family in self.families.get(name).into_iter().flatten() {
            let pattern = RustTy::Tuple(family.args.clone());

            if let Some(known) = pattern.filled_as(&RustTy::Tuple(args.clone())) {
                return self.settled(&family.is.with(&known));
            }
        }

        t
    }
    fn awaited(&self, future: &RustTy) -> Option<RustTy> {
        match future {
            RustTy::Core(Ty::Future(t)) => Some(self.inside(t)),
            RustTy::Named(n, _) => {
                let f = self.fns.get(&format!("{n}.{INTO_FUTURE}"))?.first()?;
                Some(f.ret.with(&f.params[0].filled_as(future)?))
            }
            _ => None,
        }
    }
    /// The type that has this associated type, if just one impl says so itself: `Ref<Place>`
    /// is the `Ref` of `&Place`. The other way around from `settled`.
    fn source_of(&self, name: &str, is: &RustTy) -> Option<RustTy> {
        let says_it = |f: &&RustFamily| !matches!(f.is, RustTy::Param(_) | RustTy::Assoc(..));

        let mut found = self.families.get(name)?.iter().filter(says_it).filter_map(|family| {
            let mut known = family.is.filled_as(is)?;
            self.learn_sources(&family.is, is, &mut known);
            // A `T` is a type that has a size.
            let known = known.into_iter().map(|(name, t)| (name, t.sized())).collect();
            let of = family.args.first()?.with(&known);
            Some(of).filter(|t| !t.any(&|t| matches!(t, RustTy::Param(_))))
        });

        found.next().filter(|_| found.next().is_none())
    }
    /// What the `T` in a `T::Ref` of this type is, if `is` has something known in its place.
    pub fn learn_sources(&self, t: &RustTy, is: &RustTy, types: &mut HashMap<String, RustTy>) {
        if let RustTy::Assoc(name, args) = t {
            if let Some(RustTy::Param(of)) = args.first().filter(|_| args.len() == 1) {
                if !types.contains_key(of) {
                    types.extend(self.source_of(name, is).map(|t| (of.clone(), t)));
                }
            }

            return;
        }

        let (parts, are) = (t.parts(), is.parts());

        if parts.len() == are.len() {
            parts.into_iter().zip(are).for_each(|(t, is)| self.learn_sources(t, is, types));
        }
    }
    /// Does a value of this type have a future or a stream in it, or a function that gives one?
    /// `None` if that isn't known.
    pub fn has_waiting(&self, t: &Ty) -> Option<bool> {
        let any = |ts: &[&Ty]| {
            let found: Vec<_> = ts.iter().map(|t| self.has_waiting(t)).collect();
            if found.contains(&Some(true)) {
                Some(true)
            } else {
                found.into_iter().find(|f| f.is_none()).unwrap_or(Some(false))
            }
        };

        match t {
            Ty::Future(_) => Some(true),
            Ty::Vector(t) | Ty::Option(t) | Ty::Ref(t) | Ty::RefMut(t) | Ty::Stored(t) | Ty::Lazy(t) | Ty::Fn(_, t) => {
                self.has_waiting(t)
            }
            Ty::Map(a, b) | Ty::Result(a, b) => any(&[a, b]),
            Ty::Tuple(ts) => any(&ts.iter().collect::<Vec<_>>()),
            Ty::Named(n, args) => match (self.types.get(n).map(|t| t.waits), any(&args.iter().collect::<Vec<_>>())) {
                (Some(Some(true)), _) | (_, Some(true)) => Some(true),
                (Some(None), _) | (_, None) => None,
                _ if exact_name(t).is_some_and(|(name, args)| name == UNNAMED && args.is_empty()) => None,
                _ => Some(false),
            },
            _ => Some(false),
        }
    }
    /// Is it a future or a stream, or some of them?
    pub fn is_waiting(&self, t: &Ty) -> bool {
        match t {
            Ty::Future(_) => true,
            Ty::Vector(t) | Ty::Option(t) => self.is_waiting(t),
            Ty::Tuple(ts) => ts.iter().any(|t| self.is_waiting(t)),
            Ty::Named(n, _) => self.types.get(n).is_some_and(|t| t.waits == Some(true)),
            _ => false,
        }
    }
    /// The type of a field in a type with a derive. It can keep the borrows that `serde` reads.
    pub fn in_field(&self, t: &Ty) -> RustTy {
        fn kept(t: &RustTy) -> RustTy {
            let RustTy::Ref(false, inside) = t else { return t.map(&mut kept) };

            match &**inside {
                RustTy::Text(Text::Str) => RustTy::Kept(Ty::Str.by_ref()),
                RustTy::Slice(item) if **item == RustTy::Prim("u8".into()) => {
                    RustTy::Kept(Ty::Vector(Box::new(Ty::Int("u8"))).by_ref())
                }
                _ => t.clone(),
            }
        }

        kept(&self.inside(t))
    }
    /// Does `{:#}` of this error write its causes too, as it does for those of `anyhow` and `eyre`?
    pub fn has_causes(&self, error: &Ty) -> bool {
        let Ty::Named(name, _) = error else { return false };
        self.types.get(name).is_some_and(|t| t.from_any && t.display)
    }
    /// How a type of the program is spelled inside a Rust type: the `String`
    /// of an `IndexMap<String, u32>` is Rust's.
    pub fn inside(&self, t: &Ty) -> RustTy {
        let one = |t: &Ty| self.inside(t).boxed();

        if let Some((name, args)) = exact_name(t) {
            return match (name, args) {
                (SLICE, [t]) => RustTy::Slice(one(t)),
                (ARRAY, [t, Ty::Named(len, _)]) => RustTy::Array(one(t), len.clone()),
                (VEC, [t]) => RustTy::Vec(one(t)),
                (BOX, [t]) => RustTy::Box(one(t)),
                (COW_OF, [t]) => RustTy::Cow(one(t)),
                (RANGE, [t]) => RustTy::Range(one(t)),
                (UNNAMED, [item]) => RustTy::Iter(one(item)),
                (UNNAMED, _) => RustTy::Assoc(UNNAMED.into(), vec![]),
                _ => RustTy::Text(TEXTS.iter().find(|t| t.1 == name).map_or(Text::String, |t| t.0)),
            };
        }

        match t {
            Ty::Unit => RustTy::Unit,
            Ty::Bool => RustTy::Prim("bool".into()),
            Ty::Char => RustTy::Prim("char".into()),
            Ty::Int(n) | Ty::Float(n) => RustTy::Prim(n.to_string()),
            Ty::Str => RustTy::Text(Text::String),
            Ty::Vector(t) => RustTy::Vec(one(t)),
            Ty::Fn(ps, r) => RustTy::Fn(ps.iter().map(|t| self.inside(t)).collect(), one(r), Called::default()),
            Ty::Option(t) => RustTy::Option(one(t)),
            Ty::Result(a, b) => RustTy::Result(one(a), one(b)),
            Ty::Map(a, b) => RustTy::Map(one(a), one(b)),
            Ty::Named(n, args) if self.set.as_ref() == Some(n) && args.len() == 1 => {
                RustTy::Set(n.clone(), one(&args[0]))
            }
            Ty::Named(n, args) if self.sorted_map.as_ref() == Some(n) && args.len() == 2 => {
                RustTy::SortedMap(n.clone(), one(&args[0]), one(&args[1]))
            }
            Ty::Tuple(ts) => RustTy::Tuple(ts.iter().map(|t| self.inside(t)).collect()),
            // Rust has its own words for these two.
            Ty::Ref(t) if **t == Ty::Str => RustTy::Ref(false, RustTy::Text(Text::Str).boxed()),
            Ty::Ref(t) if matches!(**t, Ty::Vector(_)) => {
                RustTy::Ref(false, RustTy::Slice(one(vector_item(t))).boxed())
            }
            Ty::Ref(t) => RustTy::Ref(false, one(t)),
            // Rust changes Nozomi's own Vector or String, which isn't one of its own.
            Ty::RefMut(t) if matches!(**t, Ty::Vector(_) | Ty::Str) => {
                RustTy::Ref(true, RustTy::Core((**t).clone()).boxed())
            }
            Ty::RefMut(t) => RustTy::Ref(true, one(t)),
            Ty::Named(n, _) if is_number(n) => RustTy::Number(n.clone()),
            Ty::Named(n, _) if is_duration(n) => RustTy::Duration(n.clone()),
            Ty::Named(n, args) if n.starts_with("Rust.") => {
                RustTy::Named(n.clone(), args.iter().map(|t| self.inside(t)).collect())
            }
            Ty::Named(n, _) if self.derives.contains_key(n) => RustTy::Twin(t.clone()),
            Ty::Named(n, args) if args.is_empty() && self.lib_errors.contains_key(n) => RustTy::Twin(t.clone()),
            Ty::Error if self.shows_error => RustTy::Twin(Ty::Error),
            t => RustTy::Core(t.clone()),
        }
    }
}

impl Libraries {
    /// Tells `rustc` where they are.
    pub fn add_to(&self, rustc: &mut std::process::Command) {
        for (name, file) in &self.crates {
            rustc.arg(format!("--extern={name}={}", file.display()));
        }

        rustc.args(self.folders.iter().map(|f| format!("-Ldependency={}", f.display())));
        rustc.envs(self.package.iter().cloned());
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
    /// The C libraries in the program's `extern` blocks.
    pub c: Vec<CLibrary>,
    /// `tokio` is one of `crates`, with its sockets.
    pub tokio_has_net: bool,
    /// Another crate is built on Tokio.
    pub others_use_tokio: bool,
    /// `main` stays on the thread that the system starts, as `package.toml` wants it.
    pub on_main_thread: bool,
}

#[derive(Debug, Clone)]
pub struct RustFn {
    /// How Rust calls it.
    pub path: Path,
    pub params: Vec<RustTy>,
    pub ret: RustTy,
    /// Its own type parameters.
    pub generics: Vec<Generic>,
    /// What Rust gets in the brackets of the call, `get::<&Place>`, if nothing else says it.
    pub brackets: Vec<RustTy>,
    pub is_unsafe: bool,
    /// It gives a future, and `ret` is what comes out of that.
    pub is_async: bool,
    /// A constant: its name is all there is to call.
    pub is_value: bool,
    /// `rustc` works out this call for a `const` of the program.
    pub is_constant: bool,
    /// The arguments whose borrows the result holds. `true`: not the borrow
    /// itself, but those inside what it points to.
    pub lends: Vec<(usize, bool)>,
    /// Those of them that are in what the result leads to: the `'a` of a `&View<'a>`.
    pub lends_inside: Vec<(usize, bool)>,
    /// Those that are still lent when the `await` is over. The future itself holds all arguments.
    pub lends_after_await: Vec<(usize, bool)>,
    /// The arguments that a `&mut` argument, the first number, can keep: `sink.put text`.
    pub keeps: Vec<(usize, usize, bool)>,
    /// The arguments that another thread may get, which have to be `Send`. `true`: that
    /// threads may share, which have to be `Sync`.
    pub to_threads: Vec<(usize, bool)>,
    pub walks: Vec<Walk>,
    /// The arguments that have to be iterators of one type, as in `fn both<I: Iterator>(a: I, b: I)`.
    /// Rust gets each in a box, which gives them one.
    pub boxed: Vec<usize>,
    /// What it takes last is a text that lasts as long as the program.
    pub is_static: bool,
    /// It keeps the thread until the future that it gets is done, as `block_on` does.
    pub keeps_thread: bool,
    /// What it asks of its type parameters, where that depends on how Rust gets a value.
    pub asks: Vec<(String, Ask)>,
    /// Types that have to be the same: the `Item` of `F`, and `T`, for an `F: Future<Output = T>`.
    pub same: Vec<(RustTy, RustTy)>,
    pub told: Told,
}

/// The type parameters that Rust can find through a trait, where the program doesn't say them. Those
/// of the `impl` around the function count too.
#[derive(Debug, Clone, Default)]
pub struct Told {
    /// The `S` of an `L: Sheet<S>`.
    pub is: Vec<String>,
    /// Those with a part that Rust can find: the `T` in a `Layer<T>` that is given for an
    /// `L: Sheet<Ground>`.
    pub inside: Vec<String>,
}

/// A bound that a borrow and the value itself, or a `&str` and a `String`, don't both have.
#[derive(Debug, Clone)]
pub enum Ask {
    /// `Clone`, `Copy` or `Debug`
    Std(&'static str),
    /// `PartialEq`, `PartialOrd`, `Display` and the like, which a program can write itself.
    Written(&'static str),
    /// `Extend` with this type in its brackets.
    Extend(RustTy),
    /// `FromIterator` with this type in its brackets, or the one of `rayon`.
    Collect(RustTy),
    /// A trait of a crate. Do a `str`, a `&str` and a `String` have it?
    OfText(String, [bool; 3]),
    /// A trait that these types of crates have, by the place where they are declared, and no `&` of
    /// one has. Can a `&mut` have it?
    Value(String, HashSet<String>, bool),
    /// The same where only the `&` has it. Also the `T` of a `where Self: Holds<T>`.
    Lent(String, HashSet<String>),
    /// A trait that nobody outside can see, as the `Contains` of `ipnet`: a `&` stays as it is written.
    Hidden,
    /// A trait of `std::io`: a `Vec<u8>` has `Write`, and only a `&[u8]` has `Read` and `BufRead`.
    Io(&'static str),
    /// `DeserializeOwned`: a value that borrows nothing from what it is read from.
    Owned,
}

impl Ask {
    /// Is it a trait that a `&str` has, and no `String`?
    pub fn is_for_lent_text(&self) -> bool {
        matches!(self, Ask::OfText(_, [_, true, false]))
    }
    fn is_empty(&self) -> bool {
        matches!(self, Ask::Value(_, names, _) | Ask::Lent(_, names) if names.is_empty())
    }
}

/// An argument that can be any iterator: `numbers: impl Iterator<Item = u32>`.
#[derive(Debug, Clone, Copy)]
pub struct Walk {
    pub arg: usize,
    /// It can't have a borrow in it.
    pub is_static: bool,
    /// Something can still have it after the call, or another thread gets it.
    pub is_kept: bool,
}

impl RustFn {
    /// Can it get the future of an `async` function that is written in Nozomi? Other functions, such
    /// as `tokio::spawn`, could too. For tasks, the language has its own `Task.scope`.
    pub fn takes_a_task(&self) -> bool {
        matches!(&self.path, Path::Method(_, _, name) if name == "with_graceful_shutdown")
    }

    /// Can a value of this type parameter still be somewhere after the call?
    pub fn keeps_type(&self, param: &str) -> bool {
        self.ret.any(&|t| matches!(t, RustTy::Impl(_))) || self.says_where(param)
    }
    /// Does the signature say where such a value is after the call?
    pub fn says_where(&self, param: &str) -> bool {
        self.ret.mentions(param) || self.keeps.iter().any(|k| self.params[k.1].mentions(param))
    }
}

#[derive(Debug, Clone)]
pub enum Path {
    Free(String),
    /// A function that gives a function, called with so many arguments, and what it gives with the
    /// others: `tag(" x ")(text)`.
    Twice(String, usize),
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

impl Path {
    /// Is it in Rust's own library?
    pub fn is_of_std(&self) -> bool {
        match self {
            Path::Free(path) | Path::Twice(path, _) => path.starts_with("::std::"),
            Path::Method(RustTy::Named(of, _), ..) => of.starts_with("Rust.std."),
            _ => false,
        }
    }
}

/// What a call of this function and then of the function that it gives is called: see `Path::Twice`.
pub fn twice_name(full: &str) -> String {
    format!("{full}()")
}

/// What a trait with types in its brackets says about them: see `LIKE`.
#[derive(Debug, Clone, PartialEq)]
pub struct Like {
    pub trait_: String,
    pub args: Vec<RustTy>,
    /// `FnMut(&mut I) -> Result<O, E>`, which has the trait.
    pub function: RustTy,
    /// What is in the brackets for a text: `impl<I: Stream> Parser<I, I::Slice> for &str`.
    pub text: Vec<RustTy>,
    /// A tuple whose parts have it.
    pub is_for_parts: bool,
}

/// A type parameter of a function, and how text is passed for it.
#[derive(Debug, Clone)]
pub struct Generic {
    pub name: String,
    pub text: TextAs,
    /// It has no bounds, so a value of the program fits as it is.
    pub is_free: bool,
    /// Can the function only carry it from one place to another? `Send` and such say nothing about
    /// what is in a value, so here too one of the program fits as it is.
    pub is_carried: bool,
    /// The function it can be, if it can: `FnMut(&Captures) -> String`.
    pub function: Option<RustTy>,
    /// The same where the trait has types in its brackets, as in `P: Parser<I, O>`.
    pub like: Option<Like>,
    /// The type parameters in its bounds, as the `O` in `C: Accumulate<O>`.
    pub made_of: Vec<String>,
    /// Its trait is there for a `[T; 2]` and not for a `Vec<T>`.
    pub is_array: bool,
    /// It can be a `String` too, where text is lent as a `&str`.
    pub takes_string: bool,
    /// Does a trait of Rust's library that it needs take a `&[T]`, and not a list itself?
    pub is_lent: bool,
    /// Can it be any `async` function that Rust awaits itself, such as a handler of `axum`?
    pub is_awaited: bool,
    /// Can it be a function with one parameter and also one with two, such as a filter of `minijinja`?
    /// Then this is how Rust calls it.
    pub of_any_length: Option<Called>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TextAs {
    /// `&str`
    Borrowed,
    /// `String`
    Owned,
    /// `str`, for a parameter that Rust itself takes as `&T`, or as an `impl RangeBounds<T>`.
    Unsized,
}

/// What Rust says about `Send` or `Sync` of a type.
#[derive(Debug, Clone, Default)]
pub struct OnThreads {
    pub never: bool,
    /// Which of its type parameters have to be `Send`, and `Sync`, so that it is.
    pub send_if: Vec<bool>,
    pub sync_if: Vec<bool>,
}

#[derive(Debug, Clone)]
pub struct RustType {
    /// `::regex::Regex`
    pub path: String,
    /// Where its crate declares it, which can be another place than the public one.
    pub declared: String,
    /// `dyn ::shapes::Shape`, if it is a box with that. The types in its brackets
    /// are `{0}` and so on, here and in the path.
    pub object: Option<String>,
    /// Which of its type parameters are numbers.
    pub numbers: Vec<bool>,
    /// The types in its brackets that aren't as usual, by place, if its crate has no name for it.
    pub changed: Vec<(usize, RustTy)>,
    /// How many lifetimes it takes: it borrows from something if it has any.
    pub lifetimes: usize,
    /// Does its end still use what it borrows?
    pub uses_borrows: bool,
    /// Can what it gets through a `&` stay in it?
    pub fixes_borrows: bool,
    pub is_struct: bool,
    /// Has it something in its brackets that can be left out, as the `f32` of a `Metres<f32>`?
    pub has_default: bool,
    pub clone: bool,
    /// Which of its type parameters have to be `Copy`, `Clone` and `Debug`, so that it is.
    pub copy_if: Vec<bool>,
    pub clone_if: Vec<bool>,
    pub debug_if: Vec<bool>,
    /// The same for `Eq`, `Ord` and `Hash`, by name.
    pub needs: HashMap<&'static str, Vec<bool>>,
    /// Can it go to another thread (`Send`), and can threads share it (`Sync`)?
    pub send: OnThreads,
    pub sync: OnThreads,
    /// Can something in it change through a `&`, as in a `Cell`?
    pub has_cell: bool,
    /// Is it a future or a stream, or does it become one? `None` if nobody has looked.
    pub waits: Option<bool>,
    pub display: bool,
    /// Is there an `impl<E: Error> From<E>`?
    pub from_any: bool,
    pub debug: bool,
    /// Which of `Clone`, `Copy`, `Debug` and `Eq` it surely doesn't have.
    pub lacks: Vec<&'static str>,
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
    SortedMap(String, Box<RustTy>, Box<RustTy>),
    /// `impl IntoIterator<Item = T>` and `impl Iterator<Item = T>`
    Iter(Box<RustTy>),
    Option(Box<RustTy>),
    Result(Box<RustTy>, Box<RustTy>),
    Tuple(Vec<RustTy>),
    Box(Box<RustTy>),
    /// `Cow<[T]>`. The one of a text is `Text::Cow`.
    Cow(Box<RustTy>),
    Ref(bool, Box<RustTy>),
    Range(Box<RustTy>),
    /// A parameter that takes a range with or without its end.
    AnyRange(Box<RustTy>),
    Fn(Vec<RustTy>, Box<RustTy>, Called),
    /// An error that is only a message in Nozomi: `Box<dyn Error>`.
    Error,
    /// A type of a crate, `Rust.regex.Match`, or one of the program.
    Named(String, Vec<RustTy>),
    /// `impl Trait` in a result, as the type of a box with it, or the text of an
    /// `impl AsRef<str>` and an `impl Into<String>`.
    Impl(Box<RustTy>),
    /// The `3` of a `Matrix<f64, 3>`.
    Number(String),
    /// Nozomi's own `Duration`, by its full name.
    Duration(String),
    Param(String),
    /// `<T as Shape>::Side`: the name of the associated type, and what it is for.
    Assoc(String, Vec<RustTy>),
    /// A type of the program that has no Rust spelling here.
    Core(Ty),
    /// A type of the program with a Rust derive. Rust gets a twin of it, with a
    /// `String` and a `Vec` where the type itself has Nozomi's own.
    Twin(Ty),
    /// `&String` or `&Vector<u8>` in a type with a derive: a `&'a str` or a `&'a [u8]` there.
    Kept(Ty),
}

/// How a function of the program has what Rust gives it.
pub enum Handed<'a> {
    AsItIs,
    /// It changes a value of its own, which goes back to its place in Rust.
    Back(&'a RustTy),
    /// The same for an `Option<&mut T>`.
    MaybeBack(&'a RustTy),
    /// The borrow in a `&mut &str`, which it can move on.
    MovedOn(&'a RustTy),
    Parts(&'a [RustTy]),
    /// A copy that can't go back, so nothing can change it.
    OnlyRead,
}

/// What Rust does with a function that it gets.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Called {
    /// It may change something, as an `FnMut` and an `FnOnce` can.
    pub changes: bool,
    /// `FnOnce`
    pub once: bool,
    /// `'static`: Rust can call it whenever it wants.
    pub is_kept: bool,
    /// It is `async`, and Rust awaits what it gives, on any thread.
    pub is_awaited: bool,
    /// Rust gets the future of it, and never calls it: see `RustFn::takes_a_task`.
    pub is_task: bool,
    /// An `AsyncFn`, an `AsyncFnMut` or an `AsyncFnOnce`: its future can borrow what the function
    /// has. Rust sees that, and polls it on this thread.
    pub is_async_fn: bool,
    /// The `I` of an `impl Fn(I)` is a borrow, so it can be called only with that one, and not with
    /// every borrow as an `impl Fn(&str)`.
    pub is_for_one: bool,
    /// What the `&`s of an `impl Fn(&T) -> R` lead to can be gone after the call, and an `R` can't
    /// have a borrow of it.
    pub is_brief: bool,
    /// A `fn(I) -> R`: Rust takes no function that uses something from around it.
    pub is_plain: bool,
    /// It comes from Rust as a `dyn Fn()` without `Sync`, so only one thread at a time can call it.
    pub is_for_one_thread: bool,
}

impl Called {
    /// Is it an `async` function here?
    pub fn gives_future(&self) -> bool {
        self.is_awaited || self.is_async_fn
    }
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
    ("PartialEq", EQ),
    ("From", FROM),
];
/// Only between two types: `bytes == "tea"`.
pub const EQ: &str = "==";
/// The length of an array that Rust finds by itself.
pub const ANY_LENGTH: &str = "_";
/// What `try` makes of one error of a crate for another one. No operator, but found like one.
pub const FROM: &str = "->";
pub const NEG: &str = "-x";
pub const NOT: &str = "!x";
pub const INDEX: &str = "[]";
pub const INDEX_MUT: &str = "[]=";

/// What Nozomi has only a near type for, in the brackets of a Rust type. A `Found<Cow<str>>`
/// is no `Found<String>`, so there it is the type `Rust.(Rust.std.borrow.Cow<str>)`.
const SLICE: &str = "[_]";
const ARRAY: &str = "[_; _]";
const VEC: &str = "Vec";
/// The name that a program has for the Tokio of its crates.
pub const TOKIO: &str = "nozomi_tokio";
const BOX: &str = "Box";
const COW_OF: &str = "Cow";
const RANGE: &str = "std::ops::Range";
/// What nobody can write a type for: a closure, an iterator, an error of any kind.
const UNNAMED: &str = "_";
/// The texts of Rust, by the names that a program writes for them there.
const TEXTS: &[(Text, &str)] = &[
    (Text::Str, "str"),
    (Text::String, "Rust.std.string.String"),
    (Text::Cow, "Rust.std.borrow.Cow<str>"),
    (Text::Path, "Rust.std.path.Path"),
    (Text::PathBuf, "Rust.std.path.PathBuf"),
    (Text::OsStr, "Rust.std.ffi.OsStr"),
    (Text::OsString, "Rust.std.ffi.OsString"),
];

/// A `Cow<str>`, as the type of a program calls it.
pub const COW: &str = "Rust.(Rust.std.borrow.Cow<str>)";

/// `Rust.(Rust.std.path.Path)` for `Path`: a text that a program can write in brackets.
pub fn written_text(short: &str) -> Option<String> {
    let name = TEXTS.iter().map(|t| t.1).find(|name| name.rsplit_once('.').is_some_and(|n| n.1 == short))?;
    Some(format!("Rust.({name})"))
}
/// The `Rust.std.path.Path` of that.
pub fn text_name(name: &str) -> Option<&str> {
    let name = name.strip_prefix("Rust.(")?.strip_suffix(')')?;
    TEXTS.iter().any(|t| t.1 == name).then_some(name)
}

fn exact(name: &str, args: Vec<Ty>) -> Ty {
    Ty::Named(format!("Rust.({name})"), args)
}
/// A type that only Rust knows.
pub fn unnamed() -> Ty {
    exact(UNNAMED, vec![])
}
/// The `Box` of `Rust.(Box)`, and what is in its own brackets.
fn exact_name(t: &Ty) -> Option<(&str, &[Ty])> {
    let Ty::Named(name, args) = t else { return None };
    Some((name.strip_prefix("Rust.(")?.strip_suffix(')')?, args))
}
/// Nozomi's own type for such a one: `String` for a `Cow<str>`.
pub fn near(t: &Ty) -> Option<Ty> {
    let (name, args) = exact_name(t)?;
    let first = || Box::new(args[0].clone());
    Some(match name {
        SLICE | ARRAY | VEC => Ty::Vector(first()),
        BOX | COW_OF => *first(),
        RANGE => Ty::Range(first()),
        UNNAMED if !args.is_empty() => Ty::Vector(first()),
        UNNAMED => Ty::Unit,
        _ => Ty::Str,
    })
}
/// The `u8` of a `[u8; 4]`, which can be copied if that can.
pub fn copied_items(t: &Ty) -> Option<&Ty> {
    exact_name(t).filter(|t| t.0 == ARRAY).map(|t| &t.1[0])
}
/// How a message shows it: `[u8; 4]`.
pub fn shown_exactly(t: &Ty) -> Option<String> {
    let (name, args) = exact_name(t)?;
    let mut args = args.iter().map(|t| t.to_string());
    Some(match name {
        SLICE | ARRAY => args.fold(name.to_string(), |text, t| text.replacen('_', &t, 1)),
        VEC | BOX | COW_OF | RANGE => format!("{name}<{}>", args.next().unwrap_or_default()),
        _ => name.to_string(),
    })
}
fn has(t: &Ty, test: &impl Fn(&str) -> bool) -> bool {
    match t {
        Ty::Vector(t) | Ty::Option(t) | Ty::Ref(t) | Ty::RefMut(t) | Ty::Stored(t) => has(t, test),
        Ty::Map(a, b) | Ty::Result(a, b) => has(a, test) || has(b, test),
        Ty::Tuple(ts) => ts.iter().any(|t| has(t, test)),
        Ty::Named(n, ts) => {
            let is_rust = n.starts_with("Rust.");
            let has_inside =
                |t: &Ty| is_rust && matches!(t, Ty::Fn(..) | Ty::Stored(_)) && test(UNNAMED) || has(t, test);
            let is_nameless = (n.ends_with(NAMELESS) || n.ends_with(PRIVATE)) && test(UNNAMED);
            is_nameless || exact_name(t).is_some_and(|t| test(t.0)) || ts.iter().any(has_inside)
        }
        _ => false,
    }
}
/// Is there a type like `[u8; 4]` in this one, which a program can't write?
pub fn has_unwritable(t: &Ty) -> bool {
    has(t, &|name| !name.starts_with("Rust."))
}
/// Is there something without a name in the brackets of a Rust type here, such as a closure?
pub fn has_unnamed(t: &Ty) -> bool {
    has(t, &|name| name == UNNAMED)
}
/// Is there a future in the brackets of a Rust type here? It can be that of an `async` function,
/// which has no name.
pub fn has_future(t: &Ty) -> bool {
    match t {
        Ty::Named(n, ts) if n.starts_with("Rust.") => ts.iter().any(|t| matches!(t, Ty::Future(_)) || has_future(t)),
        Ty::Named(_, ts) | Ty::Tuple(ts) => ts.iter().any(has_future),
        Ty::Vector(t) | Ty::Option(t) | Ty::Ref(t) | Ty::RefMut(t) => has_future(t),
        Ty::Map(a, b) | Ty::Result(a, b) => has_future(a) || has_future(b),
        _ => false,
    }
}
/// Why this type, or one in its brackets, has no name: nobody should look for it.
pub fn why_private(t: &Ty) -> Option<String> {
    let text = t.to_string();
    let path = text.split_once(PRIVATE)?.0.rsplit(['<', ' ', '(', '&', '[']).next()?;
    let (krate, short) = (path.split('.').nth(1)?, crate::link::short_name(path));
    Some(format!("the crate `{krate}` keeps the type `{short}` private"))
}
/// Is a type in its brackets one that only Rust knows, as in `Layer<_>`?
pub fn is_open_inside(t: &Ty) -> bool {
    let text = t.to_string();
    ["<_>", "<_,", ", _,", ", _>"].iter().any(|open| text.contains(open))
}
fn vector_item(t: &Ty) -> &Ty {
    let Ty::Vector(t) = t else { unreachable!("it is a Vector") };
    t
}

/// A name that Rust has another use for is written `r#ref`.
pub fn rust_word(name: &str) -> String {
    const WORDS: &[&str] = &[
        "abstract", "as", "async", "await", "become", "box", "break", "const", "continue", "do", "dyn", "else", "enum",
        "extern", "false", "final", "fn", "for", "gen", "if", "impl", "in", "let", "loop", "macro", "match", "mod",
        "move", "mut", "override", "priv", "pub", "ref", "return", "static", "struct", "trait", "true", "try", "type",
        "typeof", "unsafe", "unsized", "use", "virtual", "where", "while", "yield",
    ];

    if WORDS.contains(&name) {
        format!("r#{name}")
    } else {
        name.to_string()
    }
}
/// `::r#gen::Counter` for `gen::Counter`.
fn rust_path(path: &str) -> String {
    path.split("::").map(|name| format!("::{}", rust_word(name))).collect()
}

/// The `*` of `Rust.*.0`.
pub fn operator_key(name: &str) -> Option<&'static str> {
    let key = name.strip_prefix("Rust.")?.rsplit_once('.')?.0;
    OPERATORS.iter().map(|o| o.1).find(|k| *k == key)
}

/// The trait of this operator: `Add` for a `+`.
pub fn operator_trait(key: &str) -> Option<&'static str> {
    OPERATORS.iter().find(|o| o.1 == key).map(|o| o.0)
}

/// The method `shuffle` of a trait, for a type that Nozomi has itself, is the
/// function `Rust.(shuffle).0`.
pub fn trait_method(name: &str) -> Option<&str> {
    name.strip_prefix("Rust.(")?.rsplit_once(").").map(|n| n.0)
}
/// What an `await` of a future gives, where a crate says it of a type that isn't known yet.
pub const OUTPUT: &str = "Rust.<std.future.Future>.Output";
/// What a borrow leads to.
pub const TARGET: &str = "Rust.<std.ops.Deref>.Target";

pub const PIN: &str = "Rust.std.pin.Pin";

/// Rust's `Duration` by its own name: the type is Nozomi's, and this one has the functions, as
/// in `Duration.from_secs 5`.
pub const RUST_DURATION: &str = "Rust.std.time.Duration";

/// What starts the name of a family with the impls of one trait: a type, and what is in the
/// brackets of the trait. All of them give `()`.
pub const IMPLS: &str = "Rust.<impls ";

/// What the first of several `from` takes, if each makes another form of the type. Nothing calls it:
/// it only says what the type is in general.
pub const ANY_FORM: &str = "any form";

/// What `T.from x` calls the type of its `x`, where a crate can have several of them.
pub const FROM_PARAM: &str = "From";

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
/// The name of a method that is only there in a file that names its trait: the
/// `read_to_string` of `std.io.Read`.
pub fn by_use(name: &str, version: usize) -> String {
    format!("{name}#use{version}")
}
/// The name of a method of a trait where the type has one of its own, so that only `FileExt.lock x`
/// calls it.
pub fn behind_own(name: &str, version: usize) -> String {
    format!("{name}#behind{version}")
}
pub fn is_behind_own(name: &str) -> bool {
    name.contains("#behind")
}
pub fn is_by_use(name: &str) -> bool {
    name.contains("#use")
}
/// The key of the `i`th method of this name that can't be used, in `trait_methods`.
pub fn refused_key(full: &str, i: usize) -> String {
    format!("{full}#no{i}")
}
pub fn is_version_of(version: &str, name: &str) -> bool {
    version.strip_prefix(name).is_some_and(|rest| rest.is_empty() || rest.starts_with('#'))
}
/// What a `for` over a Rust collection gives, as if it were a method: from the
/// collection itself, and from a borrow of it.
pub const ITEM: &str = "(item)";
pub const LENT_ITEM: &str = "(lent item)";
/// What only a loop over `move headers` gives, where a borrow of them gives something else: in a
/// `HeaderMap`, the next value of the same name comes as `(None, value)`.
pub const MOVED_ITEM: &str = "(moved item)";
/// The method of a Rust type that `await` calls.
pub const INTO_FUTURE: &str = "into_future";

/// `Rust.shapes.dyn Shape` is the type of a `Box<dyn Shape>`.
pub const OBJECT: &str = ".dyn ";
/// Without the box, as in `&dyn Shape`, there is this after it.
const UNBOXED: &str = " + ?Sized";
/// For an `impl Shape` that can't be in a box, so that its type has no name.
const NAMELESS: &str = " + ?Named";
/// For a type that only its crate can name.
const PRIVATE: &str = " + ?Private";

/// `Rust.shapes.dyn Shape` in a message is `dyn Rust.shapes.Shape`.
pub fn with_dyn_first(text: &str) -> String {
    let mut out = text.replace(PRIVATE, "");

    while let Some(at) = out.find(OBJECT) {
        let start = out[..at].rfind(|c: char| !c.is_alphanumeric() && c != '_' && c != '.').map_or(0, |i| i + 1);
        let end = out[at..].find(['<', '>', ',', '`']).map_or(out.len(), |i| at + i);
        let is_nameless = out[at..end].contains(NAMELESS);
        out.replace_range(at..at + OBJECT.len(), ".");
        out.insert_str(start, if is_nameless { "impl " } else { "dyn " });
        out = out.replace(" + '_", "").replace(UNBOXED, "").replace(NAMELESS, "");
    }

    out
}

/// `Rust.shapes.Shape` for the type behind a `&dyn Shape`, whatever else is in its name:
/// `Rust.shapes.dyn Shape + Send + ?Sized`.
pub fn trait_of_dyn(name: &str) -> Option<String> {
    trait_of_object(name.strip_suffix(UNBOXED)?)
}

/// The same for one in a box too.
pub fn trait_of_object(name: &str) -> Option<String> {
    let (home, rest) = name.split_once(OBJECT)?;
    let short = rest.split(" + ").next()?;
    Some(format!("{home}.{short}"))
}
/// `Rust.shapes.Shape` for the type of a `Box<dyn Shape>`.
pub fn trait_of_box(name: &str) -> Option<String> {
    trait_of_object(name).filter(|_| !name.ends_with(UNBOXED) && !name.ends_with(NAMELESS))
}
/// Does a type with this trait implement Rust's `Error`? The derive of `snafu` does that too.
pub fn is_error_trait(name: &String) -> bool {
    name.starts_with("Rust.") && matches!(crate::link::short_name(name), "Error" | "Snafu")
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
    /// This type in the brackets of another one: `&str` in `Found<&str>`. `inside` gives
    /// back the same type.
    pub fn exactly(&self) -> Ty {
        let one = |t: &RustTy| Box::new(t.exactly());

        match self {
            RustTy::Iter(t) => exact(UNNAMED, vec![t.exactly()]),
            _ if self.is_unnamed() => exact(UNNAMED, vec![]),
            RustTy::Unit | RustTy::Param(_) | RustTy::Assoc(..) => Ty::Unit,
            RustTy::Prim(p) => match p.as_str() {
                "bool" => Ty::Bool,
                "char" => Ty::Char,
                "f32" => Ty::Float("f32"),
                "f64" => Ty::Float("f64"),
                p => INTS.iter().find(|i| **i == p).map_or(Ty::Unit, |i| Ty::Int(i)),
            },
            RustTy::Ref(mutable, t) => {
                let to = match &**t {
                    RustTy::Text(Text::Str) if !mutable => Ty::Str,
                    RustTy::Text(Text::String) => exact(TEXTS[1].1, vec![]),
                    RustTy::Slice(t) if !mutable => Ty::Vector(one(t)),
                    RustTy::Vec(t) => exact(VEC, vec![t.exactly()]),
                    t => t.exactly(),
                };

                if *mutable {
                    Ty::RefMut(Box::new(to))
                } else {
                    to.by_ref()
                }
            }
            RustTy::Text(Text::String) => Ty::Str,
            RustTy::Text(text) => exact(TEXTS.iter().find(|t| t.0 == *text).map_or("", |t| t.1), vec![]),
            RustTy::Vec(t) => Ty::Vector(one(t)),
            RustTy::Slice(t) => exact(SLICE, vec![t.exactly()]),
            RustTy::Array(t, len) => exact(ARRAY, vec![t.exactly(), Ty::Named(len.clone(), vec![])]),
            RustTy::Box(t) => exact(BOX, vec![t.exactly()]),
            RustTy::Cow(t) => exact(COW_OF, vec![t.exactly()]),
            RustTy::Range(t) | RustTy::AnyRange(t) => exact(RANGE, vec![t.exactly()]),
            RustTy::Option(t) => Ty::Option(one(t)),
            RustTy::Result(a, b) => Ty::Result(one(a), one(b)),
            RustTy::Map(a, b) => Ty::Map(one(a), one(b)),
            RustTy::Set(n, t) => Ty::Named(n.clone(), vec![t.exactly()]),
            RustTy::SortedMap(n, k, v) => Ty::Named(n.clone(), vec![k.exactly(), v.exactly()]),
            RustTy::Tuple(ts) => Ty::Tuple(ts.iter().map(RustTy::exactly).collect()),
            RustTy::Number(n) | RustTy::Duration(n) => Ty::Named(n.clone(), vec![]),
            RustTy::Named(n, args) => Ty::Named(n.clone(), args.iter().map(RustTy::exactly).collect()),
            RustTy::Core(t) | RustTy::Twin(t) | RustTy::Kept(t) => t.clone(),
            RustTy::Fn(ps, r, called) => {
                let gives = if called.gives_future() { Box::new(Ty::Future(one(r))) } else { one(r) };
                Ty::Fn(ps.iter().map(RustTy::exactly).collect(), gives)
            }
            RustTy::Impl(_) | RustTy::Error => unreachable!("they have no name"),
        }
    }
    /// Is it a type that nobody can write, and of which nothing else is known in brackets?
    pub fn is_unnamed(&self) -> bool {
        matches!(self, RustTy::Iter(_) | RustTy::Impl(_) | RustTy::Error) || self.was_unnamed()
    }
    /// Was it one in the brackets of another type? Then this is all that is known of it.
    pub fn was_unnamed(&self) -> bool {
        matches!(self, RustTy::Assoc(n, _) if n == UNNAMED)
    }
    /// Do `f` to each type directly inside.
    pub fn map(&self, f: &mut impl FnMut(&RustTy) -> RustTy) -> RustTy {
        use RustTy::*;
        let mut one = |t: &RustTy| f(t).boxed();

        match self {
            Unit | Prim(_) | Text(_) | Error | Param(_) | Core(_) | Twin(_) | Kept(_) | Number(_) | Duration(_) => {
                self.clone()
            }
            Set(n, t) => Set(n.clone(), one(t)),
            SortedMap(n, k, v) => SortedMap(n.clone(), one(k), one(v)),
            Vec(t) => Vec(one(t)),
            Slice(t) => Slice(one(t)),
            Array(t, n) => Array(one(t), n.clone()),
            Iter(t) => Iter(one(t)),
            Option(t) => Option(one(t)),
            Box(t) => Box(one(t)),
            Cow(t) => Cow(one(t)),
            Impl(t) => Impl(one(t)),
            Range(t) => Range(one(t)),
            AnyRange(t) => AnyRange(one(t)),
            Ref(m, t) => Ref(*m, one(t)),
            Result(a, b) => Result(one(a), one(b)),
            Map(a, b) => Map(one(a), one(b)),
            Tuple(ts) => Tuple(ts.iter().map(f).collect()),
            Named(n, ts) => Named(n.clone(), ts.iter().map(f).collect()),
            Assoc(n, ts) => Assoc(n.clone(), ts.iter().map(f).collect()),
            Fn(ps, r, called) => {
                let r = one(r);
                Fn(ps.iter().map(f).collect(), r, *called)
            }
        }
    }
    /// The types directly inside.
    pub fn parts(&self) -> Vec<&RustTy> {
        use RustTy::*;

        match self {
            Unit | Prim(_) | Text(_) | Error | Param(_) | Core(_) | Twin(_) | Kept(_) | Number(_) | Duration(_) => {
                vec![]
            }
            Vec(t)
            | Set(_, t)
            | Impl(t)
            | Slice(t)
            | Array(t, _)
            | Iter(t)
            | Option(t)
            | Box(t)
            | Cow(t)
            | Range(t)
            | AnyRange(t)
            | Ref(_, t) => {
                vec![t]
            }
            Result(a, b) | Map(a, b) | SortedMap(_, a, b) => vec![a, b],
            Tuple(ts) | Named(_, ts) | Assoc(_, ts) => ts.iter().collect(),
            Fn(ps, r, _) => ps.iter().chain([&**r]).collect(),
        }
    }
    pub fn any(&self, test: &impl Fn(&RustTy) -> bool) -> bool {
        test(self) || self.parts().into_iter().any(|t| t.any(test))
    }
    /// The type parameters in it, each once.
    pub fn names(&self) -> Vec<String> {
        let mut found = match self {
            RustTy::Param(p) => vec![p.clone()],
            _ => vec![],
        };

        for name in self.parts().into_iter().flat_map(RustTy::names) {
            if !found.contains(&name) {
                found.push(name);
            }
        }

        found
    }
    /// The `N` of each `[T; N]` in it.
    pub fn open_lengths(&self) -> Vec<String> {
        let own = match self {
            RustTy::Array(_, len) if is_name(len) => Some(len.clone()),
            _ => None,
        };
        own.into_iter().chain(self.parts().into_iter().flat_map(RustTy::open_lengths)).collect()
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
            (RustTy::Text(_), RustTy::Text(_)) | (RustTy::Fn(..), RustTy::Fn(..)) => true,
            _ => shell(self) == shell(other),
        };

        same && xs.len() == ys.len() && xs.into_iter().zip(ys).all(|(x, y)| x.fits(y, known))
    }
    /// Is it the same in Nozomi, where a borrow is as good as the value in many places?
    pub fn is_as(&self, other: &RustTy) -> bool {
        fn bare(t: &RustTy) -> RustTy {
            match t {
                RustTy::Ref(_, t) => bare(t),
                RustTy::Slice(t) => RustTy::Vec(bare(t).boxed()),
                t => t.map(&mut bare),
            }
        }

        bare(self).covers(&bare(other))
    }
    /// What Rust does with it, if it is a function.
    pub fn called(&self) -> Option<Called> {
        match self {
            RustTy::Fn(_, _, called) => Some(*called),
            RustTy::Box(t) | RustTy::Option(t) | RustTy::Ref(_, t) => t.called(),
            _ => None,
        }
    }
    /// Is it a function that Rust can call after the call it is given to?
    pub fn is_kept_function(&self) -> bool {
        !matches!(self, RustTy::Ref(..)) && self.called().is_some_and(|c| c.is_kept)
    }
    /// Is it a `dyn Shape` that isn't in a box?
    pub fn is_unboxed(&self) -> bool {
        matches!(self, RustTy::Named(n, _) if n.ends_with(UNBOXED))
    }
    /// A `HashMap` or a `HashSet`, which are a Map and a Set of Nozomi's own.
    pub fn is_table(&self) -> bool {
        matches!(self, RustTy::Map(..) | RustTy::Set(..))
    }
    pub fn handed(&self) -> Handed<'_> {
        match self {
            t if t.moved_on().is_some() => Handed::MovedOn(t.moved_on().expect("checked just now")),
            t if !t.leads_to_a_copy() => Handed::AsItIs,
            RustTy::Ref(true, t) if t.can_go_back() => Handed::Back(t),
            RustTy::Tuple(ts) => Handed::Parts(ts),
            RustTy::Option(t) => match &**t {
                RustTy::Ref(true, t) if t.can_go_back() => Handed::MaybeBack(t),
                _ => Handed::OnlyRead,
            },
            _ => Handed::OnlyRead,
        }
    }
    /// Is there a `&mut` in it of something that Nozomi has in another form?
    pub fn leads_to_a_copy(&self) -> bool {
        use RustTy::*;

        match self {
            Named(..) | Core(_) | Fn(..) => false,
            t if t.moved_on().is_some() => true,
            Ref(true, t) => match &**t {
                Box(t) => !matches!(**t, Prim(_) | Named(..) | Core(_) | Fn(..)),
                t => !matches!(t, Prim(_) | Named(..) | Core(_) | Fn(..) | Ref(..)) && !t.is_table(),
            },
            t => t.parts().into_iter().any(|t| t.leads_to_a_copy()),
        }
    }
    fn can_go_back(&self) -> bool {
        use RustTy::*;

        match self {
            Text(text) => matches!(text, self::Text::String | self::Text::PathBuf | self::Text::OsString),
            Unit | Prim(_) | Named(..) | Core(_) | Twin(_) | Duration(_) => true,
            Vec(_) | Slice(_) | Array(..) | Option(_) | Result(..) | Tuple(_) | Map(..) | Set(..) | SortedMap(..) => {
                self.parts().into_iter().all(|t| t.can_go_back())
            }
            _ => false,
        }
    }
    /// Is it a function that two threads can't call at the same time?
    pub fn is_for_one_thread(&self) -> bool {
        match self {
            RustTy::Fn(_, _, called) => called.is_for_one_thread,
            RustTy::Box(t) => t.is_for_one_thread(),
            _ => false,
        }
    }
    /// Is it a box with a trait's value in it: `Box<dyn Shape>`?
    pub fn is_object(&self) -> bool {
        matches!(self, RustTy::Named(n, _) if n.contains(OBJECT) && !n.ends_with(NAMELESS))
    }
    /// Text, a list or anything else that has to be put back after a call that
    /// changes it.
    pub fn is_swapped(&self) -> bool {
        use RustTy::*;
        let RustTy::Ref(true, t) = self else { return false };

        match &**t {
            Text(self::Text::Str | self::Text::String | self::Text::PathBuf | self::Text::OsString) => true,
            Vec(_) | Array(..) | Twin(_) | Duration(_) => true,
            Slice(item) => !item.is_same(),
            Option(_) | Result(..) | Tuple(_) => !t.is_same(),
            _ => false,
        }
    }
    /// The `&str` of a `&mut &str`, which Rust moves on in a text, or the `&[u8]` of a `&mut &[u8]`.
    pub fn moved_on(&self) -> Option<&RustTy> {
        let RustTy::Ref(true, lent) = self else { return None };
        let RustTy::Ref(false, of) = &**lent else { return None };

        let is_there = match &**of {
            RustTy::Text(text) => *text == Text::Str,
            RustTy::Slice(item) => item.is_same() && !item.holds_borrow(),
            _ => false,
        };
        is_there.then_some(&**lent)
    }
    /// Is it a type of the program? A list of those that Rust lends is a `&Vector` as it is.
    pub fn is_own(&self) -> bool {
        matches!(self, RustTy::Core(t) if !matches!(t, Ty::Fn(..) | Ty::Future(_) | Ty::Ref(_) | Ty::RefMut(_)))
    }
    /// Is it a number, a `bool` or a `char`? For Nozomi, a `&u32` is a `u32`.
    pub fn is_scalar(&self) -> bool {
        matches!(self, RustTy::Prim(_) | RustTy::Core(Ty::Int(_) | Ty::Float(_) | Ty::Bool | Ty::Char))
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
    /// Is this a borrow that Nozomi can give Rust for a value of its own, or no borrow at all?
    pub fn can_be_lent(&self) -> bool {
        match self {
            RustTy::Ref(_, t) if t.is_unboxed() => true,
            RustTy::Ref(true, t) => t.is_same(),
            RustTy::Ref(false, t) => match &**t {
                RustTy::Text(Text::Str | Text::Path | Text::OsStr) => true,
                RustTy::Slice(t) => t.is_same(),
                t => t.is_same(),
            },
            RustTy::Option(t) => t.can_be_lent(),
            t => !t.holds_borrow(),
        }
    }
    /// Does it hold a borrow? Then Nozomi lends a value for it. One in the brackets of a
    /// Rust type is a part of the value, which is the same in both.
    /// The type of a value that Rust can lend as this: a `Vec<T>` for a `[T]`.
    pub fn sized(self) -> RustTy {
        match self {
            RustTy::Slice(t) => RustTy::Vec(t),
            RustTy::Text(Text::Str) => RustTy::Text(Text::String),
            t => t,
        }
    }
    pub fn holds_borrow(&self) -> bool {
        !matches!(self, RustTy::Fn(..) | RustTy::Named(..))
            && (matches!(self, RustTy::Ref(..)) || self.parts().into_iter().any(|t| t.holds_borrow()))
    }
    /// Does Rust get a borrow of a copy of a `from`, as for a `&[String]`? The strings of a
    /// Vector are Nozomi's own.
    pub fn is_lent_as_copy(&self, from: Option<&Ty>) -> bool {
        let is_plain = |t: &RustTy| t.is_same() && !t.holds_borrow();

        match self {
            RustTy::Ref(true, _) => self.is_swapped(),
            RustTy::Ref(false, t) => match &**t {
                RustTy::Text(Text::Str | Text::Path | Text::OsStr) | RustTy::Fn(..) => false,
                RustTy::Slice(t) => !is_plain(t) && !t.is_item_of(from) || t.is_behind_items(from),
                t => !t.is_unboxed() && !is_plain(t),
            },
            _ => false,
        }
    }
    /// A `&[&str]`, whose texts stay those of the Vector it is made of.
    pub fn is_list_of_lent_texts(&self) -> bool {
        let is_text = |t: &RustTy| matches!(t, RustTy::Ref(false, t) if matches!(**t, RustTy::Text(Text::Str)));
        matches!(self, RustTy::Ref(false, t) if matches!(&**t, RustTy::Slice(t) if is_text(t)))
    }
    /// Is it a borrow that Nozomi can have as it is, without a copy?
    pub fn is_lent_as_it_is(&self) -> bool {
        let RustTy::Ref(false, t) = self else { return false };

        match &**t {
            RustTy::Text(text) => matches!(text, Text::Str | Text::String),
            RustTy::Vec(t) | RustTy::Slice(t) | RustTy::Array(t, _) => matches!(**t, RustTy::Prim(_)),
            _ => false,
        }
    }
    /// Are the items of this Vector already such borrows: a `Vector<&Rule>` for a `&[&Rule]`?
    pub fn is_item_of(&self, list: Option<&Ty>) -> bool {
        matches!((self, list), (RustTy::Ref(false, _), Some(Ty::Vector(t))) if self.is_same() && self.exactly() == **t)
    }
    /// Does this Vector only have borrows of such items: a `Vector<&Rule>` for a `&[Rule]`?
    pub fn is_behind_items(&self, list: Option<&Ty>) -> bool {
        matches!(list, Some(Ty::Vector(t)) if matches!(**t, Ty::Ref(_))) && !matches!(self, RustTy::Ref(..))
    }
    /// Is there a borrow of such a copy in it, as in a `&[&[String]]`?
    pub fn lends_copies(&self) -> bool {
        match self {
            RustTy::Fn(..) | RustTy::Named(..) => false,
            RustTy::Ref(_, t) if !matches!(**t, RustTy::Slice(_)) => t.lends_copies(),
            RustTy::Option(t) => t.lends_copies(),
            t => t.holds_borrow() && t.parts().into_iter().any(|t| t.is_or_lends_copy()),
        }
    }
    /// The same, or is it one itself?
    pub fn is_or_lends_copy(&self) -> bool {
        let is_one = |t: &RustTy| t.is_lent_as_copy(None);
        is_one(self) || matches!(self, RustTy::Option(t) if is_one(t)) || self.lends_copies()
    }
    /// What to make for this argument first, if it `lends_copies`.
    pub fn copies_to_lend(&self) -> Option<RustTy> {
        match self {
            RustTy::Ref(false, t) => t.with_copies(),
            t => t.with_copies(),
        }
    }
    /// The same type with the copies themselves, for the call to borrow from:
    /// `Vec<Vec<String>>` for a `&[&[String]]`. Not if a copy would hold borrows of others.
    pub fn with_copies(&self) -> Option<RustTy> {
        use RustTy::*;
        let one = |t: &RustTy| Some(t.with_copies()?.boxed());

        Some(match self {
            t if !t.is_or_lends_copy() => t.clone(),
            Ref(false, t) if !t.parts().iter().any(|t| t.is_or_lends_copy()) => match &**t {
                Slice(t) => Vec(t.clone()),
                t => t.clone(),
            },
            Vec(t) | Slice(t) | Iter(t) => Vec(one(t)?),
            Array(t, len) => Array(one(t)?, len.clone()),
            Option(t) => Option(one(t)?),
            Result(a, b) => Result(one(a)?, one(b)?),
            Tuple(ts) => Tuple(ts.iter().map(|t| t.with_copies()).collect::<std::option::Option<_>>()?),
            _ => return None,
        })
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
            RustTy::Fn(ps, r, called) => {
                let is_lent =
                    |t: &RustTy| matches!(t, RustTy::Param(p) if types.get(p).is_some_and(|t| t.holds_borrow()));
                let called = Called { is_for_one: called.is_for_one || ps.iter().any(is_lent), ..*called };
                RustTy::Fn(ps.iter().map(|t| t.with(types)).collect(), r.with(types).boxed(), called)
            }
            t => t.map(&mut |t| t.with(types)),
        }
    }
}
