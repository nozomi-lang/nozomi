//! The typed core: what every backend compiles.
//!
//! `lower/` turns the AST and the checker's types into this small language.
//! Nothing is implicit any more: every type is concrete (generic functions
//! are copied once per set of types), every copy, move and borrow is written
//! out, methods and pipes are plain calls, and local functions are top-level
//! functions that take what they captured as parameters. `rust.rs` prints it
//! as Rust; a native backend will read the same tree.
//!
//! The exception is `std/core/vector.nz`: its functions, and those of `Block`
//! that they call, appear once and stay generic (`Function::generics`).

use crate::ast::{BinOp, Span};
use crate::check::CheckError;
use crate::lower::function_name;
use crate::parallel::Answers;
use crate::rust_crates::{Crates, RustFn, RustTy};
use crate::Whole;
use nozomi_syntax::table::{HashMap, HashSet, New};
use std::borrow::Borrow;
use std::collections::{BTreeMap, BTreeSet};
use std::hash::{DefaultHasher, Hash, Hasher};

/// Names for the generated Rust. A name says what something is, and not how many came before it.
/// So a change of the program gives new names only to what changed, and a debug build compiles
/// only that again.
#[derive(Default)]
pub struct Names(HashSet<String>);

impl Names {
    /// `start` with a number: 1, or one for the types that it is `of`. It is higher if that is
    /// taken.
    pub fn add(&mut self, start: &str, of: &str) -> String {
        let mut hasher = DefaultHasher::new();
        of.hash(&mut hasher);
        let first = if of.is_empty() { 1 } else { hasher.finish() % 1_000_000 };
        let mut names = (first..).map(|number| format!("{start}{number}"));
        let name = names.find(|name| !self.0.contains(name)).expect("there is always a higher number");
        self.0.insert(name.clone());
        name
    }

    pub fn has(&self, name: &str) -> bool {
        self.0.contains(name)
    }

    /// The same name as in another round.
    pub fn take(&mut self, name: &str) {
        self.0.insert(name.into());
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Ty {
    Unit,
    Bool,
    Char,
    Int(&'static str),
    Float(&'static str),
    /// `f32x8`: what one lane holds, and how many there are.
    Lanes(&'static str, usize),
    Str,
    /// `Error` and `Io.Error`: a message.
    Error,
    Vector(Box<Ty>),
    Map(Box<Ty>, Box<Ty>),
    Range(Box<Ty>),
    Atomic(Box<Ty>),
    /// `async T`: work that gives a `T` once it is awaited.
    Future(Box<Ty>),
    /// The steps of a chain with `.lazy`, which give items of this type.
    Lazy(Box<Ty>),
    /// The tasks of a `Task.scope`, which fail with this type. It is `Unit` if
    /// they can't.
    Tasks(Box<Ty>),
    Option(Box<Ty>),
    Result(Box<Ty>, Box<Ty>),
    Tuple(Vec<Ty>),
    /// A struct or an enum: its name and type arguments. `Program::types`
    /// has its definition. A type of a Rust crate is `Rust.regex.Regex`.
    Named(String, Vec<Ty>),
    Fn(Vec<Ty>, Box<Ty>),
    /// An owned, type-erased closure, including any loans in its environment.
    Stored(Box<Ty>),
    Ref(Box<Ty>),
    RefMut(Box<Ty>),
    /// `*mut T` when true, else `*const T`.
    Ptr(Box<Ty>, bool),
    /// A type parameter of a generic function.
    Param(String),
}

impl Ty {
    /// The type behind any references.
    pub fn strip(&self) -> &Ty {
        match self {
            Ty::Ref(t) | Ty::RefMut(t) => t.strip(),
            t => t,
        }
    }
    pub fn stored(self) -> Ty {
        if matches!(self, Ty::Fn(..)) {
            Ty::Stored(Box::new(self))
        } else {
            self
        }
    }
    pub fn by_ref(self) -> Ty {
        Ty::Ref(Box::new(self))
    }
    /// Is it `of`, or does it have `of` in it?
    pub fn has(&self, of: &Ty) -> bool {
        self == of
            || match self {
                Ty::Vector(t) | Ty::Range(t) | Ty::Atomic(t) | Ty::Option(t) => t.has(of),
                Ty::Future(t) | Ty::Tasks(t) | Ty::Lazy(t) => t.has(of),
                Ty::Ref(t) | Ty::RefMut(t) | Ty::Ptr(t, _) | Ty::Stored(t) => t.has(of),
                Ty::Map(a, b) | Ty::Result(a, b) => a.has(of) || b.has(of),
                Ty::Tuple(ts) | Ty::Named(_, ts) => ts.iter().any(|t| t.has(of)),
                Ty::Fn(ps, r) => ps.iter().any(|t| t.has(of)) || r.has(of),
                _ => false,
            }
    }
    /// The type parameters in it, each once.
    pub fn params(&self, out: &mut Vec<String>) {
        match self {
            Ty::Param(p) if !out.contains(p) => out.push(p.clone()),
            t => t.inside().for_each(|t| t.params(out)),
        }
    }
    /// How many types it is made of, with itself.
    pub fn size(&self) -> usize {
        1 + self.inside().map(Ty::size).sum::<usize>()
    }
    /// The types that it is made of: `K` and `V` of a `Map<K, V>`.
    pub fn inside(&self) -> impl Iterator<Item = &Ty> {
        let (all, last): (&[Ty], [Option<&Ty>; 2]) = match self {
            Ty::Vector(t) | Ty::Range(t) | Ty::Atomic(t) | Ty::Option(t) => (&[], [Some(t), None]),
            Ty::Future(t) | Ty::Tasks(t) | Ty::Lazy(t) => (&[], [Some(t), None]),
            Ty::Ref(t) | Ty::RefMut(t) | Ty::Ptr(t, _) | Ty::Stored(t) => (&[], [Some(t), None]),
            Ty::Map(a, b) | Ty::Result(a, b) => (&[], [Some(a), Some(b)]),
            Ty::Tuple(ts) | Ty::Named(_, ts) => (ts, [None, None]),
            Ty::Fn(ps, r) => (ps, [Some(r), None]),
            _ => (&[], [None, None]),
        };
        all.iter().chain(last.into_iter().flatten())
    }
}

/// As a program writes it.
impl std::fmt::Display for Ty {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let list = |ts: &[Ty]| ts.iter().map(|t| t.to_string()).collect::<Vec<_>>().join(", ");

        match self {
            Ty::Unit => write!(f, "()"),
            Ty::Bool => write!(f, "bool"),
            Ty::Char => write!(f, "char"),
            Ty::Int(n) | Ty::Float(n) => write!(f, "{n}"),
            Ty::Lanes(of, n) => write!(f, "{of}x{n}"),
            Ty::Str => write!(f, "String"),
            Ty::Error => write!(f, "Error"),
            Ty::Vector(t) => write!(f, "Vector<{t}>"),
            Ty::Map(k, v) => write!(f, "Map<{k}, {v}>"),
            Ty::Range(t) => write!(f, "Range<{t}>"),
            Ty::Atomic(t) => write!(f, "Atomic<{t}>"),
            Ty::Future(t) => write!(f, "async {t}"),
            Ty::Tasks(t) => write!(f, "Tasks<{t}>"),
            Ty::Lazy(t) => write!(f, "Lazy<{t}>"),
            // `&T?` is an option with a borrow inside.
            Ty::Option(t) if matches!(**t, Ty::RefMut(_) | Ty::Fn(..) | Ty::Stored(_)) => write!(f, "({t})?"),
            Ty::Option(t) => write!(f, "{t}?"),
            Ty::Result(t, e) => write!(f, "Result<{t}, {e}>"),
            Ty::Tuple(ts) => write!(f, "({})", list(ts)),
            t if crate::rust_crates::shown_exactly(t).is_some() => {
                write!(f, "{}", crate::rust_crates::shown_exactly(t).unwrap_or_default())
            }
            Ty::Named(n, ts) if ts.is_empty() => write!(f, "{}", crate::link::written_name(n)),
            Ty::Named(n, ts) => write!(f, "{}<{}>", crate::link::written_name(n), list(ts)),
            Ty::Stored(t) => write!(f, "{t}"),
            Ty::Fn(ps, r) => write!(f, "({}) -> {r}", list(ps)),
            Ty::Ref(t) if matches!(**t, Ty::Option(_)) => write!(f, "&({t})"),
            // As it has to be written: a `&&` is no type.
            Ty::Ref(t) if matches!(**t, Ty::Ref(_) | Ty::RefMut(_)) => write!(f, "& {t}"),
            Ty::Ref(t) => write!(f, "&{t}"),
            Ty::RefMut(t) if matches!(**t, Ty::Option(_)) => write!(f, "&mut ({t})"),
            Ty::RefMut(t) => write!(f, "&mut {t}"),
            Ty::Ptr(t, true) => write!(f, "MutPtr<{t}>"),
            Ty::Ptr(t, false) => write!(f, "ConstPtr<{t}>"),
            Ty::Param(p) => write!(f, "{p}"),
        }
    }
}

/// A list in which a big program finds something as fast as a small one does.
#[derive(Debug)]
pub struct Table<K, T> {
    items: Vec<T>,
    places: HashMap<K, usize>,
}

impl<K: Eq + Hash, T> Table<K, T> {
    pub fn push(&mut self, key: K, item: T) {
        self.places.insert(key, self.items.len());
        self.items.push(item);
    }
    pub fn into_items(self) -> Vec<T> {
        self.items
    }
    pub fn iter_mut(&mut self) -> std::slice::IterMut<'_, T> {
        self.items.iter_mut()
    }
    pub fn get<Q: Eq + Hash + ?Sized>(&self, key: &Q) -> Option<&T>
    where
        K: Borrow<Q>,
    {
        self.places.get(key).map(|&i| &self.items[i])
    }
    pub fn remove(&mut self, key: &K) {
        let Some(place) = self.places.remove(key) else { return };
        self.items.remove(place);
        self.places.values_mut().filter(|i| **i > place).for_each(|i| *i -= 1);
    }
}

impl<K, T> Default for Table<K, T> {
    fn default() -> Self {
        Table { items: Vec::new(), places: HashMap::new() }
    }
}

impl<K, T> std::ops::Deref for Table<K, T> {
    type Target = [T];

    fn deref(&self) -> &[T] {
        &self.items
    }
}

impl<K, T> std::ops::DerefMut for Table<K, T> {
    fn deref_mut(&mut self) -> &mut [T] {
        &mut self.items
    }
}

#[derive(Debug, Default)]
pub struct Program {
    pub types: Table<Ty, TypeDef>,
    pub dyns: Vec<DynType>,
    pub fns: Table<String, Function>,
    /// The function `main` became, and how to fill its parameters from the
    /// command line.
    pub main: String,
    /// `main` gives the code that the program ends with.
    pub gives_code: bool,
    /// The same for tests, which are there instead of a `main`.
    pub tests: Vec<String>,
    /// The functions that give the text of an error with its own `Display` that one of them ends with.
    pub error_texts: HashMap<Ty, String>,
    pub args: Vec<MainArg>,
    /// What the docs of `main` say.
    pub about: String,
    /// The functions and constants that a crate for Rust code has, as its `.nzi` lists them.
    pub listed: Vec<ListedFn>,
    /// The types of Rust crates it uses, and those crates.
    pub rust_types: Vec<Ty>,
    /// Those of them that are copied where others move.
    pub rust_copies: HashSet<Ty>,
    /// The names of Rust types that hold a borrow: `Rust.regex.Match`.
    pub lent_types: HashSet<String>,
    /// Those of Rust whose end still uses what they borrow.
    pub types_using_borrows: HashSet<String>,
    pub crates: Crates,
    /// Checked access to an item by key, supplied by the library.
    pub index_places: HashMap<Ty, String>,
    /// Why a function without a type for a parameter changes or takes it, by its name and the number
    /// of the parameter.
    pub needed: HashMap<(String, usize), Vec<(Span, String)>>,
    /// The place of an index that ends in a call, as `(x |> .max 1)`, by that call's own.
    pub piped_indexes: HashMap<Span, Span>,
    /// The Maps that a `HashMap` turns into, and the `insert` of each.
    pub filled_maps: HashMap<Ty, String>,
    /// The types with a Rust derive that Rust sees values of.
    pub twins: HashSet<Ty>,
    /// What each `const` needs of a crate, with the name of that constant.
    pub rust_constants: Vec<(String, Expr)>,
    /// The value of each `const` with a type, if the program says the length of a list anywhere.
    pub typed_constants: Vec<(crate::ast::Type, Expr)>,
    /// The borrows in the type of each name that has any, by where it is
    /// written.
    pub borrows: HashMap<usize, crate::ast::Type>,
    /// The values that go where a type with a borrow is written, such as `let word: &String`.
    /// A copy instead needs another type there.
    pub typed_borrows: HashSet<Span>,
    /// The values that a `let` without a type and without a `mut` only gives a name, and those
    /// that a `for` goes through: where they end, and where they start.
    pub named_values: HashMap<usize, usize>,
    /// The `mut` names in loops and patterns for a borrow, as `p` in `for mut p in &people`. What
    /// `p = other` changes is the name, and not the item.
    pub own_names: HashSet<Span>,
    /// Stored signatures that need an exclusive borrow when called.
    pub changing_stored: HashSet<Ty>,
    /// The lazy chains that something copies: a parameter of a function, or its result.
    pub copied_chains: HashSet<(String, Option<usize>)>,
    /// The functions that store one that gives a future.
    pub storing_futures: HashSet<String>,
    /// Each `windows` of items that are given away: one that is in two windows is copied.
    pub copied_windows: HashSet<Span>,
    /// Stored signatures whose futures can borrow what the function itself has.
    /// `ownership/lending.rs` finds out.
    pub lending_stored: HashSet<Ty>,
    /// The functions of the library that can refuse what they get. The error is then at
    /// the call, so each call says where it is.
    pub refusing: HashSet<String>,
    /// The `async` functions that a Rust crate awaits, on its own threads (`ownership/handlers.rs`).
    pub sent: HashSet<String>,
    /// Is there a `within` or a `race` in one of them, which can stop a future?
    pub sent_can_stop: bool,
    /// The methods that a call has to borrow only some fields for.
    pub own_fields: MethodFields,
    /// Code that could be simpler (`lint/`).
    pub warnings: Vec<CheckError>,
    /// The functions that nothing in this program calls. They are only here to be checked.
    pub unused: Option<Box<Program>>,
    /// If the program has wrong types, this is what it has beside them.
    pub beside: Option<crate::lower::Beside>,
    /// For `nozomi why`: `ranges.rs` fills it in for each function, if it is there.
    pub notes: Option<HashMap<String, crate::ranges::Notes>>,
    pub(crate) holds_cache: Answers<Ty>,
    pub(crate) behind_cache: Answers<Ty>,
}

/// Fields of `self`, by the names of the type and the method.
pub type MethodFields = HashMap<[String; 2], Vec<String>>;

impl ListedFn {
    pub fn new(core: String, params: Vec<(String, Ty)>, ret: Ty, span: &Span) -> ListedFn {
        ListedFn { core, params, ret, constant: None, instances: vec![], is_async: false, span: span.clone() }
    }
}

impl Program {
    /// What Rust can call, with each instance of a generic function.
    pub fn all_listed(&self) -> impl Iterator<Item = &ListedFn> {
        self.listed.iter().flat_map(|f| f.instances.iter().map(|i| &i.1).chain([f]))
    }
    /// Clear cached type properties after `dyns` changes.
    pub fn clear_type_caches(&self) {
        self.holds_cache.clear();
        self.behind_cache.clear();
    }
    /// Does a value of this type have a borrow in it?
    pub fn holds(&self, t: &Ty) -> bool {
        if let Some(cached) = self.holds_cache.get(t) {
            return cached;
        }

        let mut seen = HashSet::new();
        let found = self.holds_in(t, &mut seen);

        if !found {
            seen.into_iter().for_each(|ty| self.holds_cache.keep(ty, false));
        }

        found
    }
    fn holds_in(&self, t: &Ty, seen: &mut HashSet<Ty>) -> bool {
        if let Some(cached) = self.holds_cache.get(t) {
            return cached;
        }

        #[cfg(test)]
        CORE_TYPE_STEPS.set(CORE_TYPE_STEPS.get() + 1);

        match t {
            Ty::Ref(_) | Ty::RefMut(_) | Ty::Stored(_) | Ty::Future(_) | Ty::Tasks(_) | Ty::Lazy(_) => true,
            Ty::Vector(t) | Ty::Option(t) | Ty::Ptr(t, _) => self.holds_in(t, seen),
            Ty::Map(a, b) | Ty::Result(a, b) => self.holds_in(a, seen) || self.holds_in(b, seen),
            Ty::Tuple(ts) => ts.iter().any(|t| self.holds_in(t, seen)),
            Ty::Named(n, args) if n.starts_with("Rust.") => {
                self.lent_types.contains(n) || args.iter().any(|t| self.holds_in(t, seen))
            }
            Ty::Named(..) if seen.insert(t.clone()) => {
                let found = self.fields(t).iter().any(|f| self.holds_in(&f.ty, seen));

                if found {
                    self.holds_cache.keep(t.clone(), true);
                }

                found
            }
            _ => false,
        }
    }
    pub fn fields(&self, t: &Ty) -> Vec<&Field> {
        match self.types.get(t).map(|d| &d.kind) {
            Some(TypeKind::Struct(fields)) => fields.iter().collect(),
            Some(TypeKind::Enum(variants)) => variants.iter().flat_map(|v| &v.fields).collect(),
            None => self.kept_in(t),
        }
    }
    /// What a `dyn` keeps borrows in.
    pub fn kept_in(&self, t: &Ty) -> Vec<&Field> {
        self.dyns.iter().filter(|d| d.ty == *t).flat_map(|d| &d.keeps).collect()
    }
}

/// Does Rust want the borrows in a value of this type to last exactly as long as
/// it was told, and no longer?
pub fn is_exact(p: &Program, t: &Ty) -> bool {
    fn within(p: &Program, t: &Ty, seen: &mut HashSet<Ty>) -> bool {
        match t {
            Ty::RefMut(_) | Ty::Stored(_) | Ty::Fn(..) | Ty::Lazy(_) => true,
            Ty::Vector(t) | Ty::Option(t) | Ty::Ref(t) => within(p, t, seen),
            Ty::Map(a, b) | Ty::Result(a, b) => within(p, a, seen) || within(p, b, seen),
            Ty::Tuple(ts) => ts.iter().any(|t| within(p, t, seen)),
            Ty::Named(..) if !p.kept_in(t).is_empty() => true,
            Ty::Named(..) if seen.insert(t.clone()) => p.fields(t).iter().any(|f| within(p, &f.ty, seen)),
            _ => false,
        }
    }
    within(p, t, &mut HashSet::new())
}

/// Can the result of a stored function hold a borrow of this argument? A function that
/// it is given is only there for the call.
pub fn lends(p: &Program, t: &Ty) -> bool {
    p.holds(t) && !matches!(t.strip(), Ty::Fn(..))
}

/// Is it a function that gives a future?
pub fn gives_future(t: &Ty) -> bool {
    match t {
        Ty::Stored(f) => gives_future(f),
        Ty::Fn(_, ret) => matches!(**ret, Ty::Future(_)),
        _ => false,
    }
}

/// Is there a `&mut` in a value of this type that leads to more borrows? Those
/// can last longer than the `&mut` does.
pub fn has_behind(p: &Program, t: &Ty) -> bool {
    if let Some(cached) = p.behind_cache.get(t) {
        return cached;
    }

    let mut seen = HashSet::new();
    let found = has_behind_in(p, t, &mut seen);

    if !found {
        seen.into_iter().for_each(|ty| p.behind_cache.keep(ty, false));
    }

    found
}
/// The same for the value of a parameter.
pub fn param_has_behind(p: &Program, t: &Ty) -> bool {
    match t {
        Ty::Ref(t) | Ty::RefMut(t) => has_behind(p, t),
        t => has_behind(p, t),
    }
}
fn has_behind_in(p: &Program, t: &Ty, seen: &mut HashSet<Ty>) -> bool {
    if let Some(cached) = p.behind_cache.get(t) {
        return cached;
    }

    #[cfg(test)]
    CORE_TYPE_STEPS.set(CORE_TYPE_STEPS.get() + 1);

    match t {
        Ty::RefMut(t) => p.holds(t) || hides(p, t),
        Ty::Ref(t) if is_pinned(p, t) => true,
        Ty::Vector(t) | Ty::Option(t) | Ty::Ref(t) | Ty::Ptr(t, _) => has_behind_in(p, t, seen),
        Ty::Map(a, b) | Ty::Result(a, b) => has_behind_in(p, a, seen) || has_behind_in(p, b, seen),
        Ty::Tuple(ts) => ts.iter().any(|t| has_behind_in(p, t, seen)),
        Ty::Named(..) if seen.insert(t.clone()) => {
            let found = p.fields(t).iter().any(|f| has_behind_in(p, &f.ty, seen));

            if found {
                p.behind_cache.keep(t.clone(), true);
            }

            found
        }
        _ => false,
    }
}

/// Is it a `dyn` of values with borrows, where no method keeps or gives one?
pub fn hides(p: &Program, t: &Ty) -> bool {
    let mut of_it = p.dyns.iter().filter(|d| d.ty == *t && !p.holds(t));
    of_it.any(|d| d.impls.iter().any(|(t, _)| p.holds(t)))
}

/// Can a `&` of this change which borrows are in it, as the one of a `Channel<&String>`? Then
/// Rust wants to know exactly how long those last.
pub fn is_pinned(p: &Program, t: &Ty) -> bool {
    fn within(p: &Program, t: &Ty, seen: &mut HashSet<Ty>) -> bool {
        match t {
            Ty::Ptr(t, true) => p.holds(t),
            Ty::Tasks(_) => true,
            Ty::Vector(t) | Ty::Option(t) => within(p, t, seen),
            Ty::Map(a, b) | Ty::Result(a, b) => within(p, a, seen) || within(p, b, seen),
            Ty::Tuple(ts) => ts.iter().any(|t| within(p, t, seen)),
            Ty::Named(..) if !p.kept_in(t).is_empty() => true,
            Ty::Named(..) if seen.insert(t.clone()) => p.fields(t).iter().any(|f| within(p, &f.ty, seen)),
            _ => false,
        }
    }
    p.holds(t) && within(p, t, &mut HashSet::new())
}

/// Is there a borrow in it that isn't such a `&mut`, or behind one?
pub fn has_here(p: &Program, t: &Ty, seen: &mut Vec<Ty>) -> bool {
    match t {
        Ty::RefMut(t) => !p.holds(t) && !hides(p, t),
        Ty::Ref(t) if is_pinned(p, t) => false,
        Ty::Ref(_) | Ty::Fn(..) | Ty::Stored(_) | Ty::Future(_) | Ty::Tasks(_) | Ty::Lazy(_) => true,
        Ty::Vector(t) | Ty::Option(t) | Ty::Ptr(t, _) => has_here(p, t, seen),
        Ty::Map(a, b) | Ty::Result(a, b) => has_here(p, a, seen) || has_here(p, b, seen),
        Ty::Tuple(ts) => ts.iter().any(|t| has_here(p, t, seen)),
        Ty::Named(..) if !seen.contains(t) => {
            seen.push(t.clone());
            p.fields(t).iter().any(|f| has_here(p, &f.ty, seen))
        }
        _ => false,
    }
}
/// Is a `part` in a value of this type, other than behind a reference?
pub fn has_part(p: &Program, t: &Ty, part: &Ty, seen: &mut Vec<Ty>) -> bool {
    has_any_part(p, t, &|t| t == part, seen)
}
/// Does this part of the runtime call the function that it gets from several threads?
pub fn is_on_all_cores(name: &str) -> bool {
    name.starts_with("vector.par_")
}

/// Is there a `&` in it that leads to more borrows, as in `Keep<&Vector<&String>>`? What is behind a
/// `&mut` counts for `leads_on_behind`.
pub fn leads_on(p: &Program, t: &Ty) -> bool {
    fn within(p: &Program, t: &Ty, seen: &mut HashSet<Ty>) -> bool {
        match t {
            Ty::Ref(of) if matches!(**of, Ty::Fn(..)) || !p.holds(of) || is_pinned(p, of) => false,
            Ty::Ref(of) => !has_behind(p, of) || has_here(p, of, &mut Vec::new()) || within(p, of, seen),
            Ty::Vector(t) | Ty::Option(t) | Ty::Ptr(t, _) | Ty::Future(t) | Ty::Tasks(t) | Ty::Lazy(t) => {
                within(p, t, seen)
            }
            Ty::Map(a, b) | Ty::Result(a, b) => within(p, a, seen) || within(p, b, seen),
            Ty::Tuple(ts) => ts.iter().any(|t| within(p, t, seen)),
            Ty::Named(n, _) if n.starts_with("Rust.") || crate::dyn_traits::is_dyn(n) => false,
            Ty::Named(..) if seen.insert(t.clone()) => p.fields(t).iter().any(|f| within(p, &f.ty, seen)),
            _ => false,
        }
    }
    p.holds(t) && within(p, t, &mut HashSet::new())
}
/// The same for what a `&mut` in it leads to, or a `&Channel`.
pub fn leads_on_behind(p: &Program, t: &Ty) -> bool {
    fn within(p: &Program, t: &Ty, seen: &mut HashSet<Ty>) -> bool {
        match t {
            Ty::RefMut(of) => leads_on(p, of) || has_behind(p, of),
            Ty::Ref(of) if is_pinned(p, of) => leads_on(p, of) || has_behind(p, of),
            Ty::Ref(of) => within(p, of, seen),
            Ty::Vector(t) | Ty::Option(t) | Ty::Ptr(t, _) | Ty::Future(t) | Ty::Tasks(t) | Ty::Lazy(t) => {
                within(p, t, seen)
            }
            Ty::Map(a, b) | Ty::Result(a, b) => within(p, a, seen) || within(p, b, seen),
            Ty::Tuple(ts) => ts.iter().any(|t| within(p, t, seen)),
            Ty::Named(n, _) if n.starts_with("Rust.") || crate::dyn_traits::is_dyn(n) => false,
            Ty::Named(..) if seen.insert(t.clone()) => p.fields(t).iter().any(|f| within(p, &f.ty, seen)),
            _ => false,
        }
    }
    has_behind(p, t) && within(p, t, &mut HashSet::new())
}

/// Is there one that `is_part` is true for?
pub fn has_any_part(p: &Program, t: &Ty, is_part: &dyn Fn(&Ty) -> bool, seen: &mut Vec<Ty>) -> bool {
    is_part(t)
        || match t {
            Ty::Vector(t) | Ty::Option(t) | Ty::Ptr(t, _) => has_any_part(p, t, is_part, seen),
            Ty::Map(a, b) | Ty::Result(a, b) => has_any_part(p, a, is_part, seen) || has_any_part(p, b, is_part, seen),
            Ty::Tuple(ts) => ts.iter().any(|t| has_any_part(p, t, is_part, seen)),
            Ty::Named(..) if !seen.contains(t) => {
                seen.push(t.clone());
                p.fields(t).iter().any(|f| has_any_part(p, &f.ty, is_part, seen))
            }
            _ => false,
        }
}

/// `dyn Shape`: what every value behind it can do.
#[derive(Debug)]
pub struct DynType {
    pub ty: Ty,
    pub methods: Vec<DynMethod>,
    /// The types that become one, each with a function for every method and
    /// how that takes its parameters.
    pub impls: Vec<(Ty, Vec<(String, Vec<Ty>)>)>,
    /// Those types, if a method keeps borrows in one: a borrow that a `&mut dyn Sink`
    /// is given then stays in it. `ownership/lending.rs` finds out.
    pub keeps: Vec<Field>,
}

#[derive(Debug)]
pub struct DynMethod {
    pub name: String,
    /// The function with the `Kind::Dispatch`.
    pub call: String,
    /// `self` is the first.
    pub params: Vec<Ty>,
    pub ret: Ty,
}

#[derive(Debug, Clone)]
pub struct ListedFn {
    pub core: String,
    /// The name of each parameter, or none if it is a pattern.
    pub params: Vec<(String, Ty)>,
    pub ret: Ty,
    /// The value of a `pub const`, instead of the function `core`.
    pub constant: Option<Expr>,
    /// A generic function has no `core`, but one of these for each combination of types.
    pub instances: Vec<(Vec<Ty>, ListedFn)>,
    /// Rust awaits it, on any thread.
    pub is_async: bool,
    /// Its line in the `.nzi`.
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct MainArg {
    pub name: String,
    pub docs: String,
    pub ty: Ty,
    pub flag: bool,
    pub default: Option<Expr>,
}

#[derive(Debug)]
pub struct TypeDef {
    /// `Ty::Named(..)`
    pub ty: Ty,
    pub copy: bool,
    /// Can all its fields be copied? Some Rust types can't.
    pub cloneable: bool,
    /// It has a destructor in it without an `impl Clone`, so a copy stops the program. Only
    /// for a type that a crate for Rust shows without its fields.
    pub is_single: bool,
    pub deriving: Vec<String>,
    /// It has the layout of C.
    pub is_c: bool,
    pub collection: Option<crate::link::Collection>,
    pub of_library: bool,
    pub kind: TypeKind,
    /// The functions of its `impl Drop`, `impl Clone`, `impl Eq` and
    /// `impl Ord`.
    pub drop: Option<String>,
    pub clone: Option<String>,
    pub eq: Option<String>,
    pub cmp: Option<String>,
    /// The function of its `impl Display`, if Rust can ask for it.
    pub display: Option<String>,
    /// The same for its `impl Default`.
    pub default: Option<String>,
    /// `impl Rust.my_engine.System for Physics`
    pub rust_impls: Vec<RustImpl>,
}

/// An `impl` of a trait of a crate.
#[derive(Debug)]
pub struct RustImpl {
    /// `Rust.my_engine.System`
    pub tr: String,
    /// The type it is for, as Rust sees it.
    pub itself: RustTy,
    /// What each associated type is.
    pub types: Vec<(String, RustTy)>,
    pub methods: Vec<RustMethod>,
    pub span: Span,
}

#[derive(Debug)]
pub struct RustMethod {
    pub name: String,
    pub has_self: bool,
    /// The function that Rust calls, and how that takes its parameters.
    pub core: String,
    pub needs: Vec<Ty>,
    pub ret: Ty,
    /// The types that the trait says.
    pub params: Vec<RustTy>,
    pub gives: RustTy,
    /// The parameters that the result can borrow from.
    pub lends: Vec<usize>,
    /// See `RustTrait::errors`.
    pub error: Option<[String; 2]>,
    pub span: Span,
}

#[derive(Debug)]
pub enum TypeKind {
    Struct(Vec<Field>),
    Enum(Vec<Variant>),
}

#[derive(Debug, Clone)]
pub struct Field {
    pub name: String,
    pub ty: Ty,
    /// The type contains itself through this field, so all the fields of its
    /// struct or variant are stored together, in one box. So does an enum with a
    /// Map of itself, as `Json.Value` is: a Map takes much more room than a text or
    /// a number, and most of the values have none.
    pub boxed: bool,
}

impl Field {
    /// Whether Rust code that uses the type sees a box around it.
    pub fn has_box_in_rust(&self) -> bool {
        self.boxed && !matches!(self.ty, Ty::Map(..))
    }
}

#[derive(Debug, Clone)]
pub struct Variant {
    pub name: String,
    pub record: bool,
    pub fields: Vec<Field>,
}

#[derive(Debug, Clone)]
pub struct Function {
    pub name: String,
    /// Its name in the program, unless it is one of the library.
    pub written: Option<String>,
    /// Its name as an error shows it. One that isn't in any source has none.
    pub shown: String,
    /// Its type parameters, with the traits they must have.
    pub generics: Vec<(String, Vec<String>)>,
    pub params: Vec<(String, Ty)>,
    /// A call gives a future of `ret`.
    pub is_async: bool,
    pub ret: Ty,
    /// Is a `&` or a `&mut` written in its result? A type parameter can be one too.
    pub writes_borrow: bool,
    pub body: Expr,
    pub span: Span,
    pub lending: Lending,
    pub closures: Closures,
    pub own_fields: OwnFields,
    /// How many of its last parameters are fields that `ownership/fields.rs` made of `self`.
    pub split: usize,
    /// Its variables and parameters that are functions, if those can't be copied.
    pub functions: HashMap<String, FnValue>,
    /// The calls of itself that become a loop. `ownership/last_calls.rs` finds them.
    pub last_calls: HashSet<Span>,
}

/// A function value that is no plain borrow of what it uses. `lower/changing.rs` finds
/// them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FnValue {
    /// What it changes when it is called: a variable around it, and where.
    pub changes: Option<(String, Span)>,
    /// The parameters of the function around it that it calls, and that change something,
    /// and the calls that give those.
    pub calls: BTreeSet<usize>,
    pub givers: Vec<Giver>,
    /// What a call moves, so that there can be only one: a variable around it, and where.
    pub moves: Option<(String, Span)>,
    /// Does it have something that can't be copied, as a `move fun` can?
    pub owns: bool,
}

impl FnValue {
    /// Can only one place at a time have it?
    pub fn is_changing(&self) -> bool {
        self.changes.is_some() || !self.calls.is_empty()
    }
    /// Is it moved, and not copied?
    pub fn is_moved(&self) -> bool {
        self.is_changing() || self.moves.is_some() || self.owns
    }
}

/// An argument that is a function which changes something.
#[derive(Debug, Clone, PartialEq)]
pub struct Giver {
    /// The function that is called with it.
    pub to: String,
    pub at: Span,
    pub changes: (String, Span),
}

impl Giver {
    /// This function can't do what `to` does with it. The error is at the change, if that
    /// is written in the call.
    pub fn error(&self, code: &'static str, does: &str) -> CheckError {
        let to = function_name(&self.to).map_or("this".into(), |name| format!("`{name}`"));
        let (what, changed_at) = &self.changes;
        let is_inside = self.at.start <= changed_at.start && changed_at.end <= self.at.end;
        let message = format!("{to} {does}, so it can't change {what}");
        let mut e = CheckError::new(code, if is_inside { changed_at } else { &self.at }, message);

        if !is_inside {
            e.notes.push((changed_at.clone(), format!("it changes {what} here")));
        }

        e
    }
}

/// The fields of `self` that a call of a method borrows.
#[derive(Debug, Clone, PartialEq)]
pub enum OwnFields {
    /// The ones it uses.
    Used,
    /// All of them: a trait or a `val` line lists the method.
    All(Option<Span>),
    /// The ones in its `val` line.
    Listed(Vec<String>, Span),
}

/// What a function does with borrows it is given. A parameter's number comes
/// with `true` for the borrows inside its value, such as the items of a
/// `&mut Walk`, and with `false` for the parameter itself.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Lending {
    /// Where a returned borrow comes from.
    pub returned: BTreeSet<(usize, bool)>,
    /// What stays in the value of a borrowed parameter: `all.push name`.
    pub kept: BTreeSet<Kept>,
    /// What it calls a parameter with that is a function, which is the first
    /// number: `test item`. Nothing, if that isn't known.
    pub given: Option<BTreeSet<(usize, usize, bool)>>,
    /// The parameters that are functions and that it calls with a borrow of
    /// something of its own. Those can't keep what they are called with.
    pub brief: BTreeSet<usize>,
    /// The parameters that are functions and that it has several futures of at the same
    /// time. Those can't borrow what a function changes.
    pub together: BTreeSet<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Kept {
    /// The parameter that has it later.
    pub into: usize,
    /// Is it behind a `&mut` in that one? `sink.out.push name`, where `out` is a
    /// `&mut Vector<&String>`.
    pub behind: bool,
    pub from: usize,
    pub inside: bool,
    /// Does it need the `&mut` that is in `from`? `&pair.first.name` does, and the borrow in
    /// `pair.first.text` lasts longer.
    pub through: bool,
}

/// The closures in a function that do more with a borrowed parameter than look
/// at it, by the names of those parameters.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Closures {
    /// It stays in a variable: `fun x -> all.push x`. All calls have to give
    /// borrows that last as long as that.
    pub kept: BTreeSet<String>,
    /// The closure gives it back, and nothing else. Is it one that changes
    /// what is around it?
    pub returned: BTreeMap<String, bool>,
    /// The closures whose future borrows what they own or change, or lasts longer than
    /// Rust can be told. The ownership check has seen that it ends in time.
    pub lending: Vec<Span>,
}

/// Does this function of the library call the one that it gets only once?
pub fn is_called_once(std: &str) -> bool {
    matches!(std, "option.map" | "option.unwrap_or_else" | "result.map" | "result.map_err" | "result.unwrap_or_else")
}

/// `xs[2..5]`: a place inside `xs`, as `xs[2]` is.
pub fn is_part(e: &Expr) -> bool {
    matches!(e.kind, Kind::Std("string.part" | "vector.part" | "vector.part_from", _))
}

/// The same for a change, which has a range for the index. Rust has it as a `&mut [T]`.
pub fn is_changed_part(e: &Expr) -> bool {
    matches!(&e.kind, Kind::Index(_, places) if matches!(places.ty, Ty::Range(_)))
}

#[derive(Debug, Clone)]
pub struct Expr {
    pub kind: Kind,
    pub ty: Ty,
    pub span: Span,
}

/// Calls `$f` with each expression right inside `$kind`, which is a `&` or a `&mut`.
macro_rules! each_part {
    ($kind:expr, $f:ident) => {
        match $kind {
            Kind::Unit | Kind::Bool(_) | Kind::Int(_) | Kind::Float(_) | Kind::Char(_) | Kind::Str(_) => {}
            Kind::Local(_) | Kind::Limit(_) | Kind::Ordering(_) | Kind::Dispatch(..) => {}
            Kind::Break | Kind::Continue | Kind::Todo | Kind::C(_) => {}
            Kind::Field(x, ..) | Kind::Deref(x) | Kind::Copy(x) | Kind::Move(x) | Kind::Ref(x) | Kind::RefMut(x) => {
                $f(x)
            }
            Kind::Not(x)
            | Kind::Neg(x)
            | Kind::Dyn(x)
            | Kind::RustDyn(x, _)
            | Kind::FromRust(_, x)
            | Kind::Each(_, x) => $f(x),
            Kind::Return(x) | Kind::Exit(x) => $f(x),
            Kind::Closure { body, .. } | Kind::Scope(_, body) | Kind::Await(body) | Kind::Inline(body) => $f(body),
            Kind::Keeping(values, x) => {
                for (_, value) in values {
                    $f(value);
                }

                $f(x);
            }
            Kind::Index(a, b) | Kind::Arith(_, a, b, _) | Kind::Compare(_, a, b) | Kind::Range(a, b, _) => {
                $f(a);
                $f(b);
            }
            Kind::And(a, b) | Kind::Or(a, b) | Kind::InRust { place: a, body: b, .. } => {
                $f(a);
                $f(b);
            }
            Kind::Call(_, xs) | Kind::Std(_, xs) | Kind::Tuple(xs) | Kind::Vector(xs) => {
                for x in xs {
                    $f(x);
                }
            }
            Kind::Variant(_, xs) | Kind::Rust(_, xs) => {
                for x in xs {
                    $f(x);
                }
            }
            Kind::CallValue(x, xs) => {
                $f(x);

                for x in xs {
                    $f(x);
                }
            }
            Kind::Struct(fields) => {
                for (_, x) in fields {
                    $f(x);
                }
            }
            Kind::Update(x, fields) => {
                $f(x);

                for (_, x) in fields {
                    $f(x);
                }
            }
            Kind::Format(holes) => {
                for part in holes {
                    if let Part::Hole(x, _) = part {
                        $f(x);
                    }
                }
            }
            Kind::If(test, then, other) => {
                $f(test);
                $f(then);

                if let Some(x) = other {
                    $f(x);
                }
            }
            Kind::Match(x, arms) => {
                $f(x);

                for Arm { guard, body, .. } in arms {
                    if let Some((_, x)) = guard {
                        $f(x);
                    }

                    $f(body);
                }
            }
            Kind::Block(stmts, last) => {
                for s in stmts {
                    match s {
                        Stmt::Let { value, else_, .. } => {
                            $f(value);

                            if let Some(x) = else_ {
                                $f(x);
                            }
                        }
                        Stmt::Assign(place, value) | Stmt::Update(place, _, value, ..) => {
                            $f(value);
                            $f(place);
                        }
                        Stmt::For { iter, body, .. } => {
                            match iter {
                                Iter::Range(a, b, _) => {
                                    $f(a);
                                    $f(b);
                                }
                                Iter::Items(x) | Iter::User(x, _) | Iter::Rust(x, _) => $f(x),
                            }

                            $f(body);
                        }
                        Stmt::While(test, body) => {
                            $f(test);
                            $f(body);
                        }
                        Stmt::Expr(x) => $f(x),
                    }
                }

                if let Some(x) = last {
                    $f(x);
                }
            }
        }
    };
}

impl Pat {
    /// The names that it binds, with their types.
    pub fn names(&self) -> Vec<(&String, &Ty)> {
        let mut names = Vec::new();
        self.add_names(&mut names);
        names
    }
    fn add_names<'a>(&'a self, names: &mut Vec<(&'a String, &'a Ty)>) {
        match self {
            Pat::Bind(name, ty, _) => names.push((name, ty)),
            Pat::As(a, b) => [a, b].into_iter().for_each(|p| p.add_names(names)),
            Pat::Tuple(_, pats) | Pat::Variant(_, _, pats) => pats.iter().for_each(|p| p.add_names(names)),
            Pat::Or(pats) => pats[0].add_names(names),
            Pat::Struct(_, fields) => fields.iter().for_each(|f| f.1.add_names(names)),
            Pat::Slice { before, rest, after, .. } => {
                before.iter().chain(rest.as_deref()).chain(after).for_each(|p| p.add_names(names))
            }
            Pat::Deref(_, p) | Pat::Rust(_, p) => p.add_names(names),
            Pat::Wild | Pat::Bool(_) | Pat::Int(_) | Pat::Char(_) | Pat::Range(..) | Pat::Str(_) => {}
        }
    }
}

impl Expr {
    /// `[2, 3, 5]`, where nothing is left to work out.
    pub fn is_list_of_numbers(&self) -> bool {
        let is_number = |x: &Expr| matches!(x.kind, Kind::Int(_) | Kind::Float(_));
        matches!(&self.kind, Kind::Vector(xs) if !xs.is_empty() && xs.iter().all(is_number))
    }

    /// The expressions right inside it, in the order they run.
    pub fn parts(&mut self, f: &mut dyn FnMut(&mut Expr)) {
        each_part!(&mut self.kind, f)
    }

    /// The same, only to look at them.
    pub fn parts_ref<'a>(&'a self, f: &mut dyn FnMut(&'a Expr)) {
        each_part!(&self.kind, f)
    }

    /// Its type in Rust, if it comes from there.
    pub fn from_rust(&self) -> Option<&RustTy> {
        match &self.kind {
            // Of a future, only what it gives is known.
            Kind::Rust(f, _) => Some(&f.ret).filter(|_| !f.is_async),
            Kind::FromRust(t, _) => Some(t),
            _ => None,
        }
    }

    /// `(shelf.after "plum").unwrap`, if the iterator in the `Option` is still as Rust gives it.
    pub fn is_own_iterator(&self) -> bool {
        let Kind::Std(_, xs) = &self.kind else { return false };
        let Some(Kind::Rust(f, _)) = xs.first().map(|x| &x.kind) else { return false };
        matches!(&f.ret, RustTy::Option(t) | RustTy::Result(t, _) if **t == RustTy::Core(Ty::Unit))
    }
}

#[derive(Debug, Clone)]
pub enum Kind {
    Unit,
    Bool(bool),
    Int(Whole),
    Float(f64),
    Char(char),
    Str(String),

    // Places: a value's home. Reading one is always a `Copy`, a `Move` or a
    // borrow.
    Local(String),
    /// A field of a struct place, or an element of a tuple place.
    Field(Box<Expr>, String),
    /// An element of a Vector place; out of bounds traps.
    Index(Box<Expr>, Box<Expr>),
    /// What a reference points to.
    Deref(Box<Expr>),

    Copy(Box<Expr>),
    Move(Box<Expr>),
    Ref(Box<Expr>),
    RefMut(Box<Expr>),

    /// Arithmetic on two numbers of one type; overflow traps. `true`
    /// when `ranges.rs` shows that it can't happen.
    Arith(BinOp, Box<Expr>, Box<Expr>, bool),
    /// Both operands are references.
    Compare(BinOp, Box<Expr>, Box<Expr>),
    And(Box<Expr>, Box<Expr>),
    Or(Box<Expr>, Box<Expr>),
    Not(Box<Expr>),
    Neg(Box<Expr>),

    Call(String, Vec<Expr>),
    CallValue(Box<Expr>, Vec<Expr>),
    /// A stand-in for the standard library, by name: `vector.push`.
    Std(&'static str, Vec<Expr>),
    /// The largest or smallest value of a type of numbers, `INFINITY` or `PI`.
    Limit(&'static str),
    /// The memory ordering of an atomic operation.
    Ordering(String),
    /// A `move fun` takes the variables it uses.
    Closure {
        params: Vec<(String, Ty)>,
        body: Box<Expr>,
        moves: bool,
    },

    Await(Box<Expr>),
    /// The body of a closure that is called at once, with a `return` in it,
    /// which leaves only this.
    Inline(Box<Expr>),
    /// `Task.scope`: a future that runs this, where the name is its `Tasks`,
    /// and then waits for those. A `return` in it leaves only this.
    Scope(String, Box<Expr>),
    /// A future, and the values that it borrows by these names. It takes them
    /// along.
    Keeping(Vec<(String, Expr)>, Box<Expr>),

    Tuple(Vec<Expr>),
    Vector(Vec<Expr>),
    Range(Box<Expr>, Box<Expr>, bool),
    Struct(Vec<(String, Expr)>),
    /// A variant of `Expr::ty`, with its payload in order.
    Variant(String, Vec<Expr>),
    /// The base by value, and the fields that change.
    Update(Box<Expr>, Vec<(String, Expr)>),
    /// A borrow of a value as a borrow of the `dyn` that `Expr::ty` says.
    Dyn(Box<Expr>),
    /// The same for a `dyn` of a Rust crate, which sees the value as this borrow: `& &str` for a text.
    RustDyn(Box<Expr>, RustTy),
    /// The body of a method of a `dyn`: the value's own method, called with
    /// the function's parameters.
    Dispatch(String, Vec<String>),
    /// The body of a function of a C library: a call of this one, with the function's parameters.
    C(String),

    /// The string a literal with holes builds.
    Format(Vec<Part>),
    If(Box<Expr>, Box<Expr>, Option<Box<Expr>>),
    Match(Box<Expr>, Vec<Arm>),
    Block(Vec<Stmt>, Option<Box<Expr>>),
    /// `return`, `fail` and the failing side of `?`.
    Return(Box<Expr>),
    Break,
    Continue,
    /// `...`
    Todo,
    /// Ends the program with this code.
    Exit(Box<Expr>),

    /// A call of a Rust function. Each argument is of the Nozomi type for the
    /// parameter, and is converted to Rust's; so is the result.
    Rust(Box<RustFn>, Vec<Expr>),
    /// A value of this Rust type as the Nozomi value `Expr::ty` says.
    FromRust(RustTy, Box<Expr>),
    /// Text or a list inside a Rust value, which `body` changes under this
    /// name: `place` is a `&mut` of it.
    InRust {
        name: String,
        ty: RustTy,
        place: Box<Expr>,
        body: Box<Expr>,
    },
    /// The items of a Rust iterator, which are of this type, one by one.
    Each(RustTy, Box<Expr>),
}

/// The values that a `match` with only names looks at. They run in this order, and last as long as
/// the statement around the `match`.
pub const IN_ORDER: &str = "match.in_order";

/// The format spec of an error of a crate whose `{:#}` has the causes too. Nobody can write it.
pub const WITH_CAUSES: &str = "#";

#[derive(Debug, Clone)]
pub enum Part {
    Text(String),
    /// A borrowed value and its format spec.
    Hole(Expr, Option<String>),
}

#[derive(Debug, Clone)]
pub struct Arm {
    pub pat: Pat,
    /// Runs before anything is moved, so it has its own pattern that only
    /// borrows from the matched value.
    pub guard: Option<(Pat, Expr)>,
    pub body: Expr,
}

/// A pattern. How it binds follows from the matched value: a value is taken
/// apart, a reference gives references (and copies of `Copy` values).
#[derive(Debug, Clone)]
pub enum Pat {
    Wild,
    /// Bind a name of this type; `true` copies the value out of a borrow.
    Bind(String, Ty, bool),
    Bool(bool),
    Int(Whole),
    Char(char),
    /// From one number or character to another; `true` with the last one.
    Range(Box<Pat>, Box<Pat>, bool),
    Str(String),
    Tuple(Vec<Ty>, Vec<Pat>),
    Struct(Ty, Vec<(Field, Pat)>),
    Variant(Ty, Variant, Vec<Pat>),
    Slice {
        before: Vec<Pat>,
        rest: Option<Box<Pat>>,
        open: bool,
        after: Vec<Pat>,
    },
    /// The value here is itself a reference (`true`: a mutable one).
    Deref(bool, Box<Pat>),
    As(Box<Pat>, Box<Pat>),
    /// The first one that fits. All of them bind the same names. An arm of a `match` has none:
    /// it is split into one for each.
    Or(Vec<Pat>),
    /// A part of a Rust value, converted from this type first.
    Rust(RustTy, Box<Pat>),
}

#[derive(Debug, Clone)]
pub enum Stmt {
    /// `else_` runs, and leaves the block, when the pattern doesn't match.
    Let {
        pat: Pat,
        value: Expr,
        else_: Option<Expr>,
    },
    Assign(Expr, Expr),
    /// `place op= value`, and whether it always fits.
    Update(Expr, BinOp, Expr, Span, bool),
    /// `par`: the items run on several threads, in any order. The body has
    /// no jumps out and changes nothing from outside.
    For {
        par: bool,
        pat: Pat,
        iter: Iter,
        body: Expr,
    },
    While(Expr, Expr),
    Expr(Expr),
}

#[derive(Debug, Clone)]
pub enum Iter {
    /// A range: start, end, inclusive.
    Range(Expr, Expr, bool),
    /// A Vector or Map: borrowed, borrowed mutably or consumed, as its
    /// type says.
    Items(Expr),
    /// A user iterator, by value, and its `next`.
    User(Expr, String),
    /// A Rust iterator, and the type of its items.
    Rust(Expr, RustTy),
}

// For each thread, because other tests run at the same time.
#[cfg(test)]
thread_local! {
    static CORE_TYPE_STEPS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
mod tests {
    use super::CORE_TYPE_STEPS;

    fn mutual_types_program(n: usize) -> String {
        let mut s = String::new();

        for i in 0..n {
            let next = (i + 1) % n;
            s.push_str(&format!("struct T{i}\n  next: T{next}?\n\n"));
        }

        s.push_str("let main () =\n  let a = T0 { next: None }\n  print a.next.is_none\n");
        s
    }

    fn steps_for(n: usize) -> usize {
        let source = mutual_types_program(n);
        CORE_TYPE_STEPS.set(0);
        crate::build::to_rust("main.nz", &source).unwrap_or_else(|_| panic!("mutual types should build"));
        CORE_TYPE_STEPS.get()
    }

    #[test]
    fn core_type_queries_scale_linearly() {
        let small = steps_for(30);
        let large = steps_for(60);
        assert!(small > 0, "the work isn't counted on this thread");
        assert!(
            large <= small * 3,
            "core type queries grew faster than linear: N=30 took {small} steps, N=60 took {large} steps"
        );
    }
}
