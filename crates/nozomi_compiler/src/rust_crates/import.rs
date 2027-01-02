//! The items of a crate as Nozomi declarations.
//!
//! Only what a program can reach is read: the items it names, the types in
//! their signatures, and the methods whose names appear in the program.

use super::cargo::{find_manifest, rust, CratesFor, Package, StdDocs};
use super::docs::{id, ids, inner, name, Declared, Docs, Id, SEEN};
use super::ends::{FIXES_BORROWS, USES_BORROWS};
use super::private_types::IS_VALUE;
use super::rustdoc::is_hidden;
use super::same_docs::{docs_of, has_all_methods, next_check, std_docs_of};
use super::*;
use crate::ast::*;
use crate::check::CheckError;
use crate::json::Json;
use nozomi_syntax::table::{HashSet, New};
use std::borrow::Cow;
use std::path::Path as File;
use std::rc::Rc;

mod handlers;
mod implement;
mod near;
mod walks;
mod with_types;

pub use implement::Implemented;

/// The traits whose methods the editor offers for a type, also if the program doesn't name them.
const SHOWN_TRAITS: [&str; 8] =
    ["Default", "DoubleEndedIterator", "Extend", "From", "FromIterator", "FromStr", "Iterator", "TryFrom"];

/// Why something can't be used, for the message of an error.
type Refused = String;

/// An error for a `use` line: a message and a help line.
pub type Problem = (String, Option<String>);

/// `Rust.std.vec.Vec` is `Vector`.
pub fn has_own_type(full: &str, own: &str) -> Problem {
    (format!("`{full}` is `{own}` in Nozomi"), Some(format!("use `{own}`: calls of Rust convert it")))
}

/// `use Rust.strum.EnumIter`, which has no meaning outside of `deriving`.
fn has_derive(full: &str) -> Problem {
    (format!("`{full}` is a derive"), Some(format!("leave out this `use`, and write `deriving {full}` at a type")))
}

/// `use Rust.rusqlite.params`. `name` is the last part of `full`.
fn is_macro(full: &str, name: &str) -> Problem {
    let instead = match name {
        "anyhow" | "bail" | "eyre" => {
            "write `fail \"…\"`, or `fail (Error.msg \"…\")` in a function that returns the `Error` of the crate"
        },
        "context" | "json" => "use a Map, or a struct with `deriving Rust.serde.Serialize`",
        "ensure" => {
            "write `fail \"…\" if …`, or `fail (Error.msg \"…\") if …` in a function that returns the `Error` of the crate"
        },
        "eprintln" | "eprint" => "write `eprint`",
        "format" => "write the values into the text, as in `\"#{name}: #{count}\"`",
        "named_params" => "write pairs in a list that is lent, as in `&[(\":id\", &id), (\":size\", &size)]`",
        "params" => "write the values as a tuple, as in `(name, 2.5)`",
        "print" | "println" => "write `print`",
        "smallvec" | "vec" => "write the items in brackets, as in `[1, 2]`",
        _ => "put it into a function of a crate of your own, and call that",
    };

    (format!("`{full}` is a macro, which can't be used"), Some(instead.into()))
}

pub enum Found {
    Function(String),
    Struct(String),
    /// An enum or a trait.
    Type(String),
    /// A `PathBuf`, which is a type only in the brackets of another one.
    Text(String),
    /// Another name for a type: its parameters, and what it stands for. Then the same with those
    /// that have a default, if there are any.
    Alias(String, Vec<String>, Type, Option<(Vec<String>, Type)>),
    Module,
}

/// What Cargo and `rustdoc` said about the crates of a program. An edit in the program changes
/// nothing about it.
#[derive(Default)]
pub struct AlreadyRead {
    pub package: Option<Package>,
    docs: HashMap<String, Rc<Docs>>,
    /// Are the crates built before anything of Rust's library is asked for?
    crates_first: bool,
    /// What the program used of them, for the help of an error. See `Importer`.
    homes: HashMap<String, (Rc<Docs>, Id)>,
    traits: Vec<Pending>,
    seen_in: HashMap<String, String>,
}

impl AlreadyRead {
    /// For the first time. While Cargo builds the crates of a program that uses some, Rust's library
    /// can be read.
    pub fn nothing(uses_crates: bool) -> AlreadyRead {
        AlreadyRead { crates_first: uses_crates, ..AlreadyRead::default() }
    }

    /// Once more of its crates are known, what the docs say has to be read again.
    pub fn of(package: Option<Package>) -> AlreadyRead {
        AlreadyRead { package, ..AlreadyRead::default() }
    }
}

pub struct Importer {
    /// See `only_values`, by crate and trait.
    only_values: HashMap<(String, Id), Vec<Ask>>,
    /// The file the program starts at.
    program: String,
    /// The folders and the `package.toml` of the packages it uses.
    others: Vec<(PathBuf, String)>,
    crates_for: CratesFor,
    /// Nozomi's own type for the `Duration` of Rust.
    duration: String,
    package: Option<Package>,
    /// Why the crates can't be built, if nothing said it yet.
    not_built: Option<Problem>,
    /// For a program without a package.
    std: StdDocs,
    /// From when the program was linked before.
    read: AlreadyRead,
    /// There is no Rust, or Cargo couldn't build the crates, and an error says so.
    pub failed: bool,
    /// What `rustdoc` says about each crate, or why there is nothing.
    docs: HashMap<String, Result<Rc<Docs>, String>>,
    /// The crates of the package without docs, and the first `use` that needed them.
    unread: Vec<(String, Span)>,
    /// A name that a crate doesn't have, and the one that is near.
    pub misspelt: Option<(String, String)>,
    /// A help line, once `rustdoc` wrote something newer than Nozomi knows.
    pub newer_docs: Option<String>,
    crates: Crates,
    /// The Nozomi name of each type, by where it was declared.
    names: HashMap<Vec<String>, String>,
    /// May a type be private here? It is in the brackets of another one, and the crate can have a
    /// public name for the whole: `CounterVec` of `prometheus` is a `MetricVec<CounterVecBuilder>`.
    may_hide: bool,
    /// The public path of each trait of Rust's library, by where it was declared.
    std_traits: HashMap<Vec<String>, String>,
    /// The types whose `from` always takes the same list.
    from_lists: HashSet<String>,
    /// Where each type is described, by its Nozomi name.
    homes: HashMap<String, (Rc<Docs>, Id)>,
    /// The traits with an associated type that the program needs, by where they were
    /// declared, and the names of those types.
    family_traits: HashMap<Vec<String>, Vec<(Rc<Docs>, Id, String)>>,
    /// The families of `IMPLS`, each with its trait and a type.
    impls_asked: Vec<(String, Rc<Docs>, Id, Id)>,
    /// The impls that were already read for them: the crate, the impl and the name.
    read_impls: HashSet<(String, Id, String)>,
    /// What the brackets of an `impl Trait<Name = u32>` say, for the family of each name.
    families_of_nameless: Vec<(String, RustFamily)>,
    queue: Vec<Pending>,
    /// The names in the brackets of each `dyn Trait`.
    objects: HashMap<String, Vec<String>>,
    /// The traits the program names: their methods work on Nozomi's types too.
    traits: Vec<Pending>,
    /// The ones that it has an `impl` for.
    implemented: Vec<Implemented>,
    /// The traits that a function of the program asks for.
    bound_traits: Vec<String>,
    /// An `impl` is being read, so its trait is meant if something else has that name too.
    pub is_impl: bool,
    /// The function being read is one that Rust calls: a `&dyn Trait` comes from there.
    is_called_by_rust: bool,
    /// Errors that show up once the whole program is known.
    problems: Vec<(Span, Problem)>,
    /// The impls of operators that are done, by crate, and the kind of the type.
    operators: HashSet<(String, Id, Option<String>)>,
    /// The traits that types of the program derive.
    derived: Vec<(String, Pending)>,
    /// The types with a derive that has no trait of its name beside it, and the derive.
    traitless: Vec<(String, String, Span)>,
    /// The types with a derive that reads them from a text.
    from_text: Vec<String>,
    /// The types with a derive for an operator, and its trait.
    operators_derived: Vec<(String, &'static str, Span)>,
    /// The program has a `T: Rust.serde.Serialize` of its own.
    has_bounds: bool,
    /// The types with a derive that writes a `Display`.
    shown: HashMap<String, Span>,
    /// How many each operator has.
    versions: HashMap<String, usize>,
    items: Vec<Stmt>,
    /// The types that the program names.
    named: HashSet<String>,
    shapes: HashMap<String, Type>,
    /// See `File::rust_traits`.
    asked: HashMap<String, Vec<Having>>,
    /// The types with type parameters.
    generic_types: Vec<(String, Rc<Docs>, Id)>,
    /// What the parameters stand for that a type here leaves out: the `S` of an
    /// `IndexSet<T, S>`.
    usual: HashMap<String, RustTy>,
    /// The functions that stand where a type has a `fn(&str) -> bool` as its default: the `G` of
    /// `fn with_test<G: Fn(&str) -> bool>(self, test: G) -> Screen<G>`.
    usual_functions: Vec<RustTy>,
    /// Can the result of the function that is read now borrow what it gets, in an `impl Trait`?
    keeps_in_impl: bool,
    /// The kinds of each type, by where it was declared.
    kinds: HashMap<Vec<String>, Vec<Kind>>,
    /// The one that an impl is read for.
    kind: Option<Kind>,
    /// Methods that can't be used, by full name, and why.
    refused: HashMap<String, Refused>,
    /// The `use` line being read.
    span: Span,
    /// The crates that a listed one shows as its own: `clap_builder`, and the
    /// `clap` it is seen in.
    seen_in: HashMap<String, String>,
}

#[derive(Default)]
pub struct Imported {
    pub items: Vec<Stmt>,
    pub refused: HashMap<String, Refused>,
    /// The types that the program never names.
    pub unnamed: HashSet<String>,
    pub shapes: HashMap<String, Type>,
    pub asked: HashMap<String, Vec<Having>>,
    pub warnings: Vec<CheckError>,
    pub crates: Crates,
    pub problems: Vec<(Span, Problem)>,
    pub read: AlreadyRead,
}

/// What the program has itself.
pub struct Own<'p> {
    /// `User.parse`
    pub methods: HashSet<String>,
    pub derives: &'p HashMap<String, Derives>,
    /// The `Copy` structs, and which number all fields of one are, if they are the same.
    pub copied: HashMap<String, Option<String>>,
    /// The types with an `impl Iterator`, and where that is.
    pub iterators: HashMap<String, Span>,
}

/// The methods of a type that are done: the trait of each version, and the kind
/// of the type it is for.
type Taken = HashMap<String, Vec<OneTaken>>;

struct OneTaken {
    of_trait: Option<Vec<String>>,
    of: RustTy,
    /// `level#1`
    key: String,
}

/// A module of a crate, and where its names are.
#[derive(Clone)]
pub struct RustModule {
    pub path: Vec<String>,
    docs: Rc<Docs>,
    at: String,
}

#[derive(Clone)]
struct Pending {
    name: String,
    docs: Rc<Docs>,
    id: Id,
    span: Span,
}

/// A type with another default than the usual one. Its crate can have a name for it: `UnGraph` is
/// a `Graph` with an `Undirected`.
#[derive(Clone)]
struct Kind {
    /// Where the type itself was declared.
    of: Vec<String>,
    name: String,
    path: String,
    /// The parameters that aren't as usual, by place.
    changed: Vec<(usize, RustTy)>,
    /// Does its crate have a name for it?
    is_named: bool,
}

/// Where a value is of which only its traits are known.
#[derive(Clone, Copy)]
enum Held {
    /// `lent`: it borrows from something.
    Boxed { lent: bool },
    /// Behind the `&` of a `&dyn Shape`, or in an `Arc<dyn Shape>`.
    Behind,
    /// An `impl Shape` that can't be in a box: a value of a type without a name.
    Nameless { lent: bool },
}

/// What the names in a signature mean.
#[derive(Clone)]
struct Scope {
    docs: Rc<Docs>,
    self_ty: Option<RustTy>,
    types: HashMap<String, RustTy>,
    /// `Self::Item`
    associated: HashMap<String, RustTy>,
    /// `impl Trait` is allowed here, and is one type that the caller can't name.
    is_result: bool,
    /// The `'t` of an `impl Words<'t>`: what a `Self` borrows from.
    lifetimes: Vec<String>,
    /// What is in the brackets of a trait that a type has, `S` for `L: Layer<S>`: an `L::Service`
    /// doesn't say it again.
    asked: Vec<(RustTy, String, Vec<RustTy>)>,
}

/// A trait bound: the trait's name, its number and what is in its brackets.
struct Bounded<'j> {
    trait_: String,
    id: Option<Id>,
    args: Option<&'j Json>,
}

/// Traits whose methods Nozomi has its own way to call. `Borrow` would hide
/// the `borrow` of a `RefCell` in an `Rc`.
const OWN_WAY: &[&str] = &[
    "Clone",
    "PartialEq",
    "Eq",
    "PartialOrd",
    "Ord",
    "Hash",
    "Debug",
    "Display",
    "Drop",
    "Error",
    "Borrow",
    "BorrowMut",
    "IntoFuture",
];
/// Types of Rust's library that Nozomi has its own for.
const OWN_TYPES: &[(&str, &str)] = &[
    ("String", "String"),
    ("Vec", "Vector"),
    ("Option", "Option"),
    ("Result", "Result"),
    ("HashMap", "Map"),
    ("Range", "Range"),
    ("Path", "String"),
    ("PathBuf", "String"),
    ("OsStr", "String"),
    ("OsString", "String"),
];
pub(super) const STD: &[&str] = &["core", "alloc", "std"];
/// The traits of Rust's library that every Rust file knows, and those that Nozomi calls by itself.
const KNOWN_TRAITS: &[&str] = &[
    "AsMut",
    "AsRef",
    "Clone",
    "Default",
    "Deref",
    "DerefMut",
    "DoubleEndedIterator",
    "Drop",
    "Eq",
    "ExactSizeIterator",
    "Extend",
    "From",
    "FromIterator",
    "Future",
    "Into",
    "IntoFuture",
    "IntoIterator",
    "Iterator",
    "Ord",
    "PartialEq",
    "PartialOrd",
    "ToOwned",
    "ToString",
    "TryFrom",
    "TryInto",
];
/// Traits of Rust's library that the checker knows for Nozomi's own types.
const ASKED_OF_STD: &[&str] = &[
    "Copy",
    "Default",
    "Display",
    "Eq",
    "Error",
    "Fn",
    "FnMut",
    "FnOnce",
    "Hash",
    "IntoIterator",
    "Iterator",
    "Ord",
    "PartialEq",
    "PartialOrd",
    "Read",
    "ToString",
    "Write",
];
/// Those that a type of a crate surely lacks if it has no impl. A borrow has them only
/// if the value does.
const ASKED_OF_RUST: &[&str] = &["Default", "Display", "Eq", "Hash", "Ord", "PartialEq", "PartialOrd"];
/// Traits that a borrow can have when the value doesn't, or the other way around. Only lowering
/// knows which one Rust gets.
const ASKED_AS_GIVEN: &[&str] = &["Clone", "Copy", "Debug"];
/// Those that a program can write itself for a type with a Rust derive.
const WRITTEN: &[&str] = &["PartialEq", "Eq", "PartialOrd", "Ord", "Display"];
/// Traits that a `&[T]` has, and neither a `Vec` nor an array.
const ONLY_LENT: &[&str] = &["BufRead", "Read", "ToSocketAddrs"];
/// Traits that say something about a value, and give it no methods.
const AUTO: &[&str] = &["Send", "Sync", "Unpin", "UnwindSafe", "RefUnwindSafe", "Sized"];

impl Importer {
    pub fn new(
        program: &str,
        others: Vec<(PathBuf, String)>,
        crates_for: CratesFor,
        read: AlreadyRead,
        duration: String,
    ) -> Importer {
        next_check();
        Importer {
            only_values: HashMap::new(),
            duration,
            program: program.into(),
            others,
            crates_for,
            package: None,
            not_built: None,
            std: StdDocs::default(),
            read,
            failed: false,
            docs: HashMap::new(),
            unread: Vec::new(),
            misspelt: None,
            newer_docs: None,
            crates: Crates::default(),
            names: HashMap::new(),
            may_hide: false,
            std_traits: HashMap::new(),
            from_lists: HashSet::new(),
            homes: HashMap::new(),
            family_traits: HashMap::new(),
            impls_asked: Vec::new(),
            read_impls: HashSet::new(),
            families_of_nameless: Vec::new(),
            queue: Vec::new(),
            objects: HashMap::new(),
            traits: Vec::new(),
            implemented: Vec::new(),
            bound_traits: Vec::new(),
            is_impl: false,
            is_called_by_rust: false,
            problems: Vec::new(),
            operators: HashSet::new(),
            derived: Vec::new(),
            traitless: Vec::new(),
            from_text: Vec::new(),
            operators_derived: Vec::new(),
            has_bounds: false,
            shown: HashMap::new(),
            versions: HashMap::new(),
            items: Vec::new(),
            named: HashSet::new(),
            shapes: HashMap::new(),
            asked: HashMap::new(),
            generic_types: Vec::new(),
            usual: HashMap::new(),
            usual_functions: vec![],
            keeps_in_impl: false,
            kinds: HashMap::new(),
            kind: None,
            refused: HashMap::new(),
            span: 0..0,
            seen_in: HashMap::new(),
        }
    }

    /// Build the crates of the package that the program is in.
    fn build(&mut self) -> Result<(), Problem> {
        if let Some(package) = self.read.package.take() {
            self.crates.libraries = package.libraries.clone();
            self.package = Some(package);
            return Ok(());
        }

        let Some(manifest) = find_manifest(File::new(&self.program)) else {
            return Err((
                "there is no `package.toml` that says which Rust crates to use".into(),
                Some("add one next to the program, with a line for each crate: `[rust]` and `regex = \"1\"`".into()),
            ));
        };
        let package = Package::build(manifest, &self.others, &self.crates_for)?;
        self.crates.libraries = package.libraries.clone();
        self.package = Some(package);
        Ok(())
    }

    /// Build them also if no code names one.
    pub fn load(&mut self) -> Result<(), Problem> {
        if self.package.is_some() {
            return Ok(());
        }

        let built = rust().map_err(|e| (e, None)).and_then(|_| self.build());
        self.failed = built.is_err();
        built
    }

    /// Where the crates of `package.toml` have the only item with this name, if it has just one.
    pub fn place_of(&mut self, name: &str) -> Option<String> {
        self.load().ok()?;
        let crates: Vec<String> = self.package.as_ref()?.names().map(String::from).collect();
        // No code names these crates, so nobody has to hear that one can't be read.
        let unread = self.unread.len();
        let docs: Vec<Rc<Docs>> = crates.iter().filter_map(|krate| self.docs(krate).ok()).collect();
        self.unread.truncate(unread);

        let mut places = docs.iter().filter(|docs| docs.has(name)).map(|docs| docs.place_of(name));
        let place = places.next()??;
        places.next().is_none().then(|| format!("Rust.{}", place.replace("::", ".")))
    }

    /// Does `[rust]` list this crate?
    fn lists(&self, krate: &str) -> bool {
        self.package.as_ref().is_some_and(|p| p.names().any(|n| n == krate))
    }

    /// What `rustdoc` says about a crate that the program names.
    fn listed(&mut self, krate: &str) -> Result<Rc<Docs>, Problem> {
        if matches!(krate, "core" | "alloc") {
            return Err((format!("`Rust.{krate}` is a part of `Rust.std`"), Some("write `Rust.std`".into())));
        }

        if let Err(problem) = rust() {
            self.failed = true;
            return Err((problem, None));
        }

        if self.package.is_none() && (krate != "std" || std::mem::take(&mut self.read.crates_first)) {
            self.not_built = self.not_built.take().or_else(|| self.build().err());
        }

        if krate != "std" {
            if let Some(problem) = self.not_built.take() {
                self.failed = true;
                return Err(problem);
            }
        }

        if krate != "std" && !self.lists(krate) {
            return Err((
                format!("{UNLISTED} `{krate}`"),
                Some(format!("add it with `nozomi add {krate}{}`", features(krate))),
            ));
        }

        let docs = self.docs(krate).map_err(|e| {
            // This error says more than the warning.
            self.unread.retain(|(name, _)| name != krate);
            (format!("`rustdoc` can't read the crate `{krate}`:\n{e}"), rust().ok().and_then(|rust| rust.untested()))
        })?;

        if let Some(cfg) = self.package.as_ref().filter(|_| docs.is_empty()).and_then(|p| p.only_for(krate)) {
            return Err((format!("the Rust crate `{krate}` {}", only_for(&cfg)), None));
        }

        for (path, whole) in &docs.whole {
            let of = whole.split("::").next().unwrap_or_default();

            if !self.lists(of) && !STD.contains(&of) {
                self.seen_in.entry(whole.clone()).or_insert(path.clone());
            }
        }

        Ok(docs)
    }
    /// Where `clap::Arg` is, if `clap` only shows it: `clap_builder::Arg`.
    fn behind_star(&mut self, docs: &Docs, path: &str) -> Option<(Rc<Docs>, String)> {
        for (seen, whole) in &docs.whole {
            let Some(rest) = path.strip_prefix(seen.as_str()).filter(|r| r.starts_with("::")) else { continue };
            let there = format!("{whole}{rest}");
            let Ok(other) = self.docs(whole.split("::").next().unwrap_or_default()) else { continue };

            if !other.at(&there).is_empty() {
                return Some((other, there));
            }
        }

        None
    }
    /// The path of an item that the program can write.
    fn as_seen(&self, path: String) -> String {
        let seen = self.seen_in.iter().find_map(|(whole, seen)| {
            let rest = path.strip_prefix(whole.as_str()).filter(|r| r.starts_with("::"))?;
            Some(format!("{seen}{rest}"))
        });
        seen.unwrap_or(path)
    }

    /// The derive that `serde.Serialize` names, as Rust writes it. `of` is the type
    /// that has it, which gets the functions of the trait unless it is generic.
    pub fn derive(
        &mut self,
        path: &[&str],
        of: Option<&str>,
        span: &Span,
        helpers: &mut HashSet<String>,
    ) -> Result<String, Problem> {
        self.span = span.clone();
        let (krate, short) = (path[0], path[path.len() - 1]);
        let full = format!("Rust.{}", path.join("."));

        if krate == "std" {
            return Err((
                format!("`{full}` can't be derived"),
                Some(format!("Nozomi has its own: `deriving {short}`")),
            ));
        }

        let docs = self.listed(krate)?;
        let rust = path.join("::");

        let (there, at) = match docs.at(&rust) {
            [] => self.behind_star(&docs, &rust).unwrap_or((docs, rust.clone())),
            _ => (docs, rust.clone()),
        };

        let found = there.at(&at);
        let is = |kind: &str, id: Id| there.declared(id).is_some_and(|d| d.kind == kind);
        let mut read = |item: &Json| {
            let (kind, about) = inner(item);

            if kind != "proc_macro" || about.get("kind").and_then(Json::str) != Some("derive") {
                return false;
            }

            if let Some(attrs) = about.get("helpers") {
                helpers.extend(attrs.items().iter().filter_map(Json::str).map(String::from));
            }

            true
        };
        let declared = found.iter().find(|id| is("proc_derive", **id));
        let known = declared
            .and_then(|id| self.origin(&there, *id).ok())
            .is_some_and(|(docs, id)| docs.item(id).is_some_and(&mut read));
        // The docs of a crate of macros have them only as items.
        let known = known || found.iter().filter_map(|id| there.item(*id)).any(&mut read);
        // A re-export may be hidden from rustdoc.
        let is_hidden = |s: &mut Self, read: &mut dyn FnMut(&Json) -> bool| {
            let found = s.hidden_macros(krate, short);
            found.iter().filter_map(|(docs, id)| docs.item(*id)).any(read)
        };

        if known || is_hidden(self, &mut read) || declared.is_some() {
            // `thiserror::Error` writes a `Display`, which Rust wants of each error.
            if let (Some(of), "Display" | "Error") = (of, short) {
                self.shown.insert(of.to_string(), span.clone());
            }

            // `strum` has another name for Rust's own trait.
            if let (Some(of), "FromStr" | "EnumString") = (of, short) {
                self.from_text.push(of.to_string());
            }

            if let (Some(of), Some(tr)) = (of, operator_of_derive(short)) {
                self.operators_derived.push((of.to_string(), tr, span.clone()));
            }

            let of_trait = found.iter().find(|id| is("trait", **id)).and_then(|id| self.origin(&there, *id).ok());

            // One without a trait can give a type anything.
            let is_known = matches!(short, "Display" | "Error");

            if of_trait.as_ref().map_or(is_known, |(docs, id)| !asks_for_default(docs, *id)) {
                self.asked.insert(format!("{full} Default"), vec![]);
            }

            match (of_trait, of) {
                (Some((docs, id)), Some(of)) => {
                    // `check_rust_part` asks which types of other crates have it.
                    if let Some(asked) = (krate == "serde").then(|| self.name_trait(&rust, &docs, id)).flatten() {
                        self.answered(asked, |s| s.impls_of(&docs, id));
                    }

                    self.derived.push((of.to_string(), Pending { name: rust.clone(), docs, id, span: span.clone() }));
                }
                (None, Some(of)) if !is_known => {
                    self.traitless.push((of.to_string(), rust.clone(), span.clone()));
                }
                _ => {}
            }

            return Ok(rust_path(&rust));
        }

        let has_any = !found.is_empty();
        let help =
            format!("some crates need a feature for it: `{krate} = {{ version = \"1\", features = [\"derive\"] }}`");
        let what = if has_any { "no derive called" } else { "no" };
        Err((format!("the Rust crate has {what} `{}`", path.join(".")), has_any.then_some(help)))
    }

    /// The macros of this name in the crates of macros that a crate uses, which it may show
    /// as its own.
    fn hidden_macros(&mut self, krate: &str, name: &str) -> Vec<(Rc<Docs>, Id)> {
        let crates = self.package.as_ref().map(|p| p.macros_of(krate)).unwrap_or_default();
        let docs = crates.into_iter().filter_map(|m| Some((self.docs(&m).ok()?, m)));
        docs.flat_map(|(docs, m)| {
            docs.at(&format!("{m}::{name}")).iter().map(|id| (docs.clone(), *id)).collect::<Vec<_>>()
        })
        .collect()
    }

    fn has_hidden_derive(&mut self, krate: &str, name: &str) -> bool {
        let is_derive = |item: &Json| inner(item).1.get("kind").and_then(Json::str) == Some("derive");
        let mut found = self.hidden_macros(krate, name);
        // It can be a crate of macros itself.
        found.extend(self.docs(krate).ok().into_iter().flat_map(|docs| {
            let own = docs.at(&format!("{krate}::{name}")).to_vec();
            own.into_iter().map(move |id| (docs.clone(), id))
        }));
        found.iter().any(|(docs, id)| docs.item(*id).is_some_and(is_derive))
    }

    /// The item that `regex.Regex.new` starts with, and how many of the names
    /// it took. `std.fs` is a module.
    pub fn resolve(&mut self, path: &[&str], span: &Span) -> Result<(Found, usize), Problem> {
        self.span = span.clone();
        let krate = path[0];
        let mut docs = self.listed(krate)?;
        // Where the item is in `docs`, and how the program names it.
        let mut at = krate.to_string();
        let mut seen = at.clone();

        for (i, part) in path.iter().enumerate().skip(1) {
            let inside = at.clone();
            at = format!("{at}::{part}");
            seen = format!("{seen}.{part}");

            if docs.at(&at).is_empty() {
                (docs, at) = self.behind_star(&docs, &at).unwrap_or((docs, at));
            }

            let kind = |id: Id| docs.kind(id);
            // `dijkstra.dijkstra` starts with the module, and not with the function.
            let next = path.get(i + 1).map(|next| format!("{at}::{next}"));
            let module = next.filter(|next| !docs.at(next).is_empty()).and_then(|_| docs.module_at(&at));
            let Some(id) = module.or_else(|| docs.first_at(&at)) else {
                if self.has_hidden_derive(krate, part) {
                    return Err(has_derive(&format!("Rust.{seen}")));
                }

                // `pub use crate::view::BitView as _` in a prelude gives no name.
                if let Some(place) = docs.place_of(part) {
                    let help = format!("it is `Rust.{}`", place.replace("::", "."));
                    return Err((format!("the Rust crate has no `{seen}`"), Some(help)));
                }

                let same = docs.names_in(&inside).find(|n| n.eq_ignore_ascii_case(part));
                let near = same.or_else(|| crate::check::nearest(part, docs.names_in(&inside)));
                self.misspelt = near.map(|near| (part.to_string(), near.to_string()));
                return Err((format!("the Rust crate has no `{seen}`"), near.map(|n| format!("did you mean `{n}`?"))));
            };
            let full = format!("Rust.{seen}");

            let as_trait = docs.at(&at).iter().copied().find(|id| self.is_impl && kind(*id) == "trait");
            let id = as_trait.unwrap_or(id);
            let is_own = |t: &str| krate == "std" && t == *part && kind(id) != "module" && as_trait.is_none();

            if let Some((_, own)) = OWN_TYPES.iter().find(|t| is_own(t.0)) {
                return match written_text(part) {
                    Some(text) => Ok((Found::Text(text), i + 1)),
                    None => Err(has_own_type(&full, own)),
                };
            }

            let refused = |what: &str| Err((format!("`{full}` is {what}, which can't be used yet"), None));

            let found = match kind(id) {
                "module" => {
                    (docs, at) = self.home(docs, id, at)?;
                    continue;
                }
                "function" => {
                    if !self.crates.fns.contains_key(&full) {
                        self.function(&docs, id, &full, &seen.replace('.', "::"))
                            .map_err(|why| (format!("`{full}` can't be used yet: {why}"), None))?;
                    }

                    Found::Function(full)
                }
                "struct" => {
                    let name = self.type_name(&docs, id).map_err(|why| (why, None))?;
                    self.constructor(&docs, id, &name);
                    Found::Struct(name)
                }
                "enum" => Found::Type(self.type_name(&docs, id).map_err(|why| (why, None))?),
                "trait" => {
                    let name = self.add_trait(&docs, id, seen.replace('.', "::")).map_err(|why| (why, None))?;
                    Found::Type(format!("Rust.{}", name.replace("::", ".")))
                }
                "macro" | "proc_macro" | "proc_attribute" => return Err(is_macro(&full, part)),
                "proc_derive" => return Err(has_derive(&full)),
                "" if self.has_hidden_derive(krate, part) => return Err(has_derive(&full)),
                "" => return Err(is_macro(&full, part)),
                "constant" | "static" => {
                    if !self.crates.fns.contains_key(&full) {
                        self.constant(&docs, id, &full, &seen.replace('.', "::"))
                            .map_err(|why| (format!("`{full}` can't be used yet: {why}"), None))?;
                    }

                    Found::Function(full)
                }
                "type_alias" => {
                    match self.alias(&docs, id).map_err(|why| (format!("`{full}` can't be used yet: {why}"), None))? {
                        RustTy::Named(name, args) if args.iter().all(|a| matches!(a, RustTy::Param(_))) => {
                            if self.crates.types[&name].is_struct {
                                Found::Struct(name)
                            } else {
                                Found::Type(name)
                            }
                        }
                        t => {
                            let open = self.open_alias(&docs, id);
                            Found::Alias(full, self.alias_params(&docs, id), written_type(&t), open)
                        }
                    }
                }
                other => return refused(&format!("a {other}")),
            };

            if let Found::Struct(name) | Found::Type(name) = &found {
                self.named.insert(name.clone());
            }

            return Ok((found, i + 1));
        }

        Ok((Found::Module, path.len()))
    }

    /// Where the names in a module are: `std::rc` is one of `alloc`, which may
    /// keep it in a private one.
    fn home(&mut self, docs: Rc<Docs>, module: Id, at: String) -> Result<(Rc<Docs>, String), Problem> {
        let Some(path) = docs.declared(module).filter(|d| !d.own).map(|d| d.path.clone()) else {
            return Ok((docs, at));
        };
        let docs = self.docs(&path[0]).map_err(|e| (e, None))?;
        let public = docs.find(&path).and_then(|id| docs.public(id));
        let at = public.map_or(path.join("::"), String::from);
        Ok((docs, at))
    }

    /// The methods of this trait work from now on. Gives the first name that the program has
    /// for it.
    fn add_trait(&mut self, docs: &Rc<Docs>, id: Id, name: String) -> Result<String, String> {
        let (docs, id) = self.origin(docs, id)?;

        let known = self.traits.iter().find(|t| t.id == id && t.docs.name == docs.name).map(|t| t.name.clone());
        let is_known = known.is_some();
        let name = known.unwrap_or(name);
        self.crates.trait_uses.entry(name.clone()).or_default().push(self.span.start);

        if is_known {
            return Ok(name);
        }

        self.traits.push(Pending { name: name.clone(), docs, id, span: self.span.clone() });
        Ok(name)
    }

    /// The trait `Rust.serde.Serialize` is asked for by a function of the program.
    pub fn trait_bound(&mut self, full: &str) {
        let Some(t) = self.traits.iter().find(|t| format!("Rust.{}", t.name.replace("::", ".")) == full) else {
            return;
        };
        let (name, docs, id) = (t.name.clone(), t.docs.clone(), t.id);

        if STD.contains(&docs.name.as_str()) {
            return;
        }

        self.has_bounds = true;
        self.bound_traits.push(full.to_string());

        if let Some(asked) = self.name_trait(&name, &docs, id) {
            self.answered(asked, |s| s.impls_of(&docs, id));
        }
    }

    /// A trait can have several names: `serde::Serialize` is `serde::ser::Serialize`. This one
    /// has what the one of its crate has.
    fn name_trait(&mut self, name: &str, docs: &Rc<Docs>, id: Id) -> Option<String> {
        let asked = asked_name(&self.trait_path(docs, id)?);
        self.asked.insert(format!("Rust.{}", name.replace("::", ".")), vec![Having::With(vec![asked.clone()])]);
        Some(asked)
    }

    /// The module of `use Rust.rayon.prelude.*`, whose traits are all used then.
    pub fn module(&mut self, path: &[String], span: &Span) -> Result<RustModule, Problem> {
        self.span = span.clone();
        let mut docs = self.listed(&path[0])?;
        let mut at = path[0].clone();

        for (i, part) in path.iter().enumerate().skip(1) {
            at = format!("{at}::{part}");

            if docs.at(&at).is_empty() {
                (docs, at) = self.behind_star(&docs, &at).unwrap_or((docs, at));
            }

            let seen = path[..=i].join(".");
            let id = docs.module_at(&at).or_else(|| docs.first_at(&at));
            let id = id.ok_or_else(|| (format!("the Rust crate has no `{seen}`"), None))?;

            if docs.kind(id) != "module" {
                let message = format!("`Rust.{seen}` isn't a module, so `*` has nothing to take");
                return Err((message, Some(format!("use it by its name: `use Rust.{seen}`"))));
            }

            (docs, at) = self.home(docs, id, at)?;
        }

        self.add_traits(&docs, &at, &path.join("::"), &mut HashSet::new());
        Ok(RustModule { path: path.to_vec(), docs, at })
    }

    /// The traits at `at` in `docs`, which the program sees in `seen`.
    fn add_traits(&mut self, docs: &Rc<Docs>, at: &str, seen: &str, done: &mut HashSet<String>) {
        if !done.insert(at.to_string()) {
            return;
        }

        let mut names: Vec<String> = docs.names_in(at).map(String::from).collect();
        names.sort();

        for name in names {
            for &id in docs.at(&format!("{at}::{name}")) {
                if docs.kind(id) == "trait" {
                    // One that can't be used is as good as none.
                    let _ = self.add_trait(docs, id, format!("{seen}::{name}"));
                }
            }
        }

        for (_, other) in docs.whole.iter().filter(|(path, _)| path == at) {
            if let Ok(docs) = self.docs(other.split("::").next().unwrap_or_default()) {
                self.add_traits(&docs, other, seen, done);
            }
        }
    }

    /// Does the module have something of this name that a program can use?
    pub fn has(&mut self, module: &RustModule, name: &str) -> bool {
        let at = format!("{}::{name}", module.at);
        let is_item = |docs: &Docs, at: &str| {
            docs.first_at(at).is_some_and(|id| {
                !matches!(docs.kind(id), "module" | "macro" | "proc_macro" | "proc_attribute" | "proc_derive")
            })
        };

        is_item(&module.docs, &at) || self.behind_star(&module.docs, &at).is_some_and(|(docs, at)| is_item(&docs, &at))
    }

    fn docs(&mut self, name: &str) -> Result<Rc<Docs>, String> {
        if let Some(known) = self.docs.get(name) {
            return known.clone();
        }

        let docs = self.read_docs(name);

        // Rust's library names crates of its own, which nobody can use.
        if docs.is_err() && self.package.as_ref().is_some_and(|p| p.knows(name)) {
            self.unread.push((name.to_string(), self.span.clone()));
        }

        self.docs.insert(name.to_string(), docs.clone());
        docs
    }

    /// Is this crate written in Rust's edition 2024 or a newer one? Rust's own library is.
    fn is_newer(&self, name: &str) -> bool {
        STD.contains(&name) || self.package.as_ref().is_some_and(|p| p.is_newer(name))
    }

    fn read_docs(&mut self, name: &str) -> Result<Rc<Docs>, String> {
        let docs = match self.read.docs.get(name).cloned().or_else(|| std_docs_of(name)) {
            Some(docs) => docs,
            None => self.docs_in_file(name)?,
        };

        if let Some(format) = docs.newer_format {
            let known = "Nozomi doesn't know this version of `rustdoc` yet";
            let try_older = || format!("{known} (its JSON has format {format}), which may be why: try an older Rust");
            self.newer_docs = rust().ok().and_then(|rust| rust.untested()).or_else(|| Some(try_older()));
        }

        Ok(docs)
    }

    fn docs_in_file(&self, name: &str) -> Result<Rc<Docs>, String> {
        let text = match &self.package {
            Some(package) if STD.contains(&name) => package.std_docs(name)?,
            None if STD.contains(&name) => self.std.read(name)?,
            Some(package) => package.docs(name)?,
            None => return Err(format!("there is no crate `{name}`")),
        };

        let called = |krate: &str| {
            let package = self.package.as_ref().filter(|_| !STD.contains(&name))?;
            package.seen_from(name, krate).map(String::from)
        };
        docs_of(name, text, &called).ok_or_else(super::docs::unknown_format)
    }

    /// Without these, only the methods that need such a crate would be missing.
    fn warnings(&self) -> Vec<CheckError> {
        let warning = |(name, span): &(String, Span)| {
            let why = self.docs.get(name)?.as_ref().err()?.lines().next()?;
            let types = format!("the types of the Rust crate `{name}` can't be used");
            Some(CheckError::new("rust-crate", span, format!("{types}, because `rustdoc` can't read it: {why}")))
        };
        self.unread.iter().filter_map(warning).collect()
    }

    /// The declarations, once the whole program is known. `members` holds
    /// every `.name` in it.
    pub fn finish(mut self, members: &HashSet<String>, own: &Own) -> Imported {
        let mut shown: Vec<_> = std::mem::take(&mut self.shown).into_iter().collect();
        shown.sort_by_key(|(_, span)| span.start);

        for (of, span) in shown.into_iter().filter(|(of, _)| !own.methods.contains(&format!("{of}.fmt"))) {
            self.span = span;
            self.derived_display(&of);
        }
        self.traits_of_others();

        for of in std::mem::take(&mut self.from_text) {
            self.asked.insert(format!("{of} FromStr"), vec![]);
            self.crates.parsed.push(RustTy::Twin(Ty::Named(of, vec![])));
        }

        for (of, tr, span) in std::mem::take(&mut self.operators_derived) {
            self.span = span;
            self.derived_operator(&of, tr, members, own);
        }

        self.implemented_traits(members, own);
        self.crates.traits.insert(ITERATOR.into(), implement::iterator(&own.iterators));

        if self.has_bounds {
            for i in 0..self.derived.len() {
                let p = self.derived[i].1.clone();
                self.name_trait(&p.name, &p.docs, p.id);
            }
        }

        for (of, p) in std::mem::take(&mut self.derived) {
            self.span = p.span.clone();
            self.derived_methods(&of, &p, members, &own.methods);
        }

        let traits = std::mem::take(&mut self.traits);

        for t in &traits {
            self.span = t.span.clone();
            self.trait_methods(t, members);
        }

        self.traits = traits;

        while !self.queue.is_empty() {
            while let Some(p) = self.queue.pop() {
                self.span = p.span.clone();
                self.define(&p, members);
            }

            // What an operator returns may be one more type.
            self.operators(members);
            self.families_of_types();
            self.families_of_impls();
        }

        self.needs_of_handlers();
        self.crates.versions = self.package.as_ref().map(|p| p.versions()).unwrap_or_default();
        let warnings = self.warnings();
        let read = self.leave();
        let unnamed = self.crates.types.keys().filter(|n| !self.named.contains(*n)).cloned().collect();
        Imported {
            warnings,
            items: self.items,
            refused: self.refused,
            unnamed,
            shapes: self.shapes,
            asked: self.asked,
            crates: self.crates,
            problems: self.problems,
            read,
        }
    }

    // ------------------------------------------------------------- types

    /// The Nozomi name of a type of a crate: `Rust.regex.Match`.
    fn type_name(&mut self, docs: &Rc<Docs>, id: Id) -> Result<String, Refused> {
        let declared = docs.declared(id).ok_or("rustdoc doesn't describe one of its types")?;

        if let Some(n) = self.names.get(&declared.path) {
            return Ok(n.clone());
        }

        let short = declared.path.last().cloned().unwrap_or_default();

        if !matches!(declared.kind.as_str(), "struct" | "enum") {
            return Err(format!("`{short}` is a {}", declared.kind));
        }

        // Another crate's type, seen through this one.
        let origin = if declared.own { docs.clone() } else { self.docs(&declared.path[0])? };
        let own_id = if declared.own { Some(id) } else { origin.find(&declared.path) };
        let name = format!("Rust.{}.({short})", declared.path[..declared.path.len() - 1].join("."));
        let own_id = own_id.ok_or_else(|| is_private(&name))?;
        let is_std = STD.contains(&origin.name.as_str());

        let public = if is_std {
            // Newer versions of Rust have `io::Error` in `core`, and its public name in `std`.
            let _ = self.docs("std");
            self.path_in_std(&origin, own_id, &declared.path)
        } else {
            self.public_path(docs, id, &declared.path)
        };

        let Some(public) = public else {
            // A program can keep such a value in a name.
            if origin.item(own_id).is_some_and(|item| inner(item).1.get(IS_VALUE).is_some()) {
                let name = format!("Rust.{}{PRIVATE}", declared.path.join("."));
                self.names.insert(declared.path.clone(), name.clone());
                self.add_type(&name, "", declared.kind == "struct", origin, own_id);
                self.crates.types.get_mut(&name).expect("it was just added").path = "_".into();
                return Ok(name);
            }
            if !self.may_hide || is_std {
                return Err(is_private(&name));
            }

            if !self.crates.types.contains_key(&name) {
                self.add_type(&name, "", declared.kind == "struct", origin, own_id);
            }

            return Ok(name);
        };

        if is_std && is_of_another_system(&public) {
            return Err(format!("`{short}` isn't there on this system"));
        }

        let name = format!("Rust.{}", public.replace("::", "."));
        self.names.insert(declared.path.clone(), name.clone());
        self.add_type(&name, &public, declared.kind == "struct", origin, own_id);
        Ok(name)
    }

    fn add_type(&mut self, name: &str, path: &str, is_struct: bool, docs: Rc<Docs>, id: Id) {
        let ty = RustType {
            path: rust_path(path),
            declared: docs.declared(id).map(|d| d.path.join("::")).unwrap_or_default(),
            object: None,
            numbers: vec![],
            changed: vec![],
            lifetimes: 0,
            uses_borrows: docs.item(id).is_some_and(|item| inner(item).1.get(USES_BORROWS).is_some()),
            fixes_borrows: docs.item(id).is_some_and(|item| inner(item).1.get(FIXES_BORROWS).is_some()),
            is_struct,
            has_default: false,
            clone: false,
            copy_if: vec![],
            clone_if: vec![],
            debug_if: vec![],
            needs: HashMap::new(),
            send: OnThreads::default(),
            sync: OnThreads::default(),
            has_cell: false,
            waits: None,
            display: false,
            from_any: false,
            debug: false,
            lacks: vec![],
            fields: HashMap::new(),
            partial: HashSet::new(),
        };
        self.crates.types.insert(name.into(), ty);
        self.homes.insert(name.into(), (docs.clone(), id));

        let params = docs.item(id).and_then(|item| inner(item).1.get("generics")?.get("params"));

        for p in params.map(|p| p.items()).unwrap_or_default() {
            if p.get("kind").and_then(Json::only).is_some_and(|(_, about)| starts_as_unit(about)) {
                self.shapes.insert(format!("{name}.{}", super::docs::name(p)), written_type(&RustTy::Unit));
            }
        }

        self.queue.push(Pending { name: name.into(), docs, id, span: self.span.clone() });
    }

    /// The names that its crate has for this type with other defaults.
    fn kinds(&mut self, docs: &Rc<Docs>, id: Id) -> Vec<Kind> {
        let Some(declared) = docs.declared(id) else { return vec![] };

        if let Some(known) = self.kinds.get(&declared.path) {
            return known.clone();
        }

        self.kinds.insert(declared.path.clone(), vec![]);
        let about = docs.item(id).map(|i| inner(i).1);
        let has_usual = about.is_some_and(|about| type_params(about).iter().any(|p| p.1));
        let mut found: Vec<Kind> = Vec::new();

        if let Some(about) = about {
            // What the caller reads isn't about these aliases.
            let (usual, kind) = (std::mem::take(&mut self.usual), self.kind.take());
            let aliases = if has_usual { docs.aliases_of(id) } else { docs.aliases_that_hide(id) }.into_iter();
            found.extend(aliases.filter_map(|alias| self.kind_from(docs, about, &declared.path, alias)));
            (self.usual, self.kind) = (usual, kind);
        }

        found.sort_by(|a, b| a.name.cmp(&b.name));
        self.kinds.insert(declared.path.clone(), found.clone());
        found
    }
    fn kind_from(&mut self, docs: &Rc<Docs>, about: &Json, of: &[String], alias: Id) -> Option<Kind> {
        let public = self.public_path(docs, alias, &docs.declared(alias)?.path)?;
        let data = inner(docs.item(alias)?).1;
        let own: Vec<RustTy> = type_params(data).into_iter().filter(|p| !p.1).map(|p| RustTy::Param(p.0)).collect();
        let mut scope = self.with_defaults(docs, data, own.clone(), None).ok()?.1;
        let mut path = data.get("type")?.get("resolved_path")?;
        let mut args = self.args_that_hide(path, &scope).ok()?;

        // `CounterVec` is a `GenericCounterVec<AtomicF64>`, which is one more alias.
        while let Some(next) = docs.alias(path) {
            scope = self.with_defaults(docs, next, args, None).ok()?.1;
            path = next.get("type")?.get("resolved_path")?;
            args = self.args_that_hide(path, &scope).ok()?;
        }

        let changed = self.changed(docs, about, &args);
        args = without(args, about, &changed);
        let is_known = changed.iter().all(|(_, t)| !t.any(&|t| matches!(t, RustTy::Param(_))));

        // `type Pairs<T> = Net<(T, T), TwoWay>` is only one of them.
        if changed.is_empty() || !is_known || args != own || lifetimes(data) != lifetimes(about) {
            return None;
        }

        Some(Kind {
            of: of.to_vec(),
            name: format!("Rust.{}", public.replace("::", ".")),
            path: public,
            changed,
            is_named: true,
        })
    }
    /// The type `usual` with these other defaults. One without a name in its crate gets the name
    /// `Rust.indexmap.IndexMap(fxhash::FxBuildHasher)`.
    fn kind_with(&mut self, docs: &Rc<Docs>, id: Id, usual: &str, changed: Vec<(usize, RustTy)>) -> Option<Kind> {
        let known = self.kinds(docs, id).into_iter().find(|k| k.changed == changed);

        if known.is_some() {
            return known;
        }

        let of = docs.declared(id)?.path.clone();
        let is_std = STD.contains(&docs.name.as_str());
        let path = if is_std { self.path_in_std(docs, id, &of) } else { self.public_path(docs, id, &of) }?;
        let shown = changed.iter().map(|(_, t)| in_a_name(t)).collect::<Option<Vec<_>>>()?;
        let kind = Kind { name: format!("{usual}({})", shown.join(", ")), of, path, changed, is_named: false };
        self.kinds.entry(kind.of.clone()).or_default().push(kind.clone());
        Some(kind)
    }
    fn add_kind(&mut self, kind: &Kind, is_struct: bool, docs: Rc<Docs>, id: Id) {
        if self.crates.types.contains_key(&kind.name) {
            return;
        }

        self.add_type(&kind.name, &kind.path, is_struct, docs.clone(), id);

        if !kind.is_named {
            let written = self.up_to_the_last(&kind.changed, &docs, id);
            self.crates.types.get_mut(&kind.name).expect("it was just added").changed = written;
        }
    }
    /// The changed types of a kind, and the usual ones between them: Rust has no way to leave out
    /// just the first of two.
    fn up_to_the_last(&mut self, changed: &[(usize, RustTy)], docs: &Rc<Docs>, id: Id) -> Vec<(usize, RustTy)> {
        let Some(about) = docs.item(id).map(|i| inner(i).1) else { return changed.to_vec() };
        let last = changed.iter().map(|(i, _)| *i).max().unwrap_or(0);
        let mut all: Vec<RustTy> = Vec::new();
        let mut written = Vec::new();

        for (i, (param, keeps_default)) in type_params(about).into_iter().enumerate().take(last + 1) {
            let new = changed.iter().find(|(at, _)| *at == i).map(|(_, t)| t.clone());
            let usual = |all: &[RustTy], me: &mut Self| {
                me.with_defaults(docs, about, all.to_vec(), None).ok().and_then(|d| d.0.get(i).cloned())
            };
            let is = match new {
                Some(t) => Some(t),
                None if keeps_default => usual(&all, self),
                None => None,
            };
            written.extend(is.clone().map(|t| (i, t)));
            all.push(is.unwrap_or(RustTy::Param(param)));
        }

        written
    }

    /// `IndexMap<String, u32, FxBuildHasher>`: the type with these in its brackets, if the
    /// program writes more of them than it has to.
    pub fn with_all_types(&mut self, name: &str, args: &[Type]) -> Option<Result<(String, Vec<Type>), Problem>> {
        let (docs, id) = self.homes.get(name)?.clone();
        let about = inner(docs.item(id)?).1;
        let params = type_params(about);

        if args.len() != params.len() || params.iter().all(|p| !p.1) {
            return None;
        }

        let mut types = Vec::new();

        for (t, (param, keeps_default)) in args.iter().zip(&params) {
            types.push(match from_written(t) {
                Some(t) => t,
                None if !keeps_default => RustTy::Param(param.clone()),
                None => {
                    let short = crate::link::short_name(name);
                    let message = format!("the `{param}` of a `{short}` has to be a type of a crate, or a number");
                    return Some(Err((message, None)));
                }
            });
        }

        let changed = self.changed(&docs, about, &types);
        let own = args.iter().zip(&params).filter(|(_, p)| !p.1).map(|(t, _)| t.clone()).collect();

        if changed.is_empty() {
            return Some(Ok((name.to_string(), own)));
        }

        let is_struct = self.crates.types.get(name)?.is_struct;
        let kind = self.kind_with(&docs, id, name, changed)?;
        self.add_kind(&kind, is_struct, docs, id);
        self.named.insert(kind.name.clone());
        Some(Ok((kind.name, own)))
    }

    /// Is the first one the second with other defaults, as in `let bits: BitVec<u8, Msb0> = BitVec.new`?
    pub fn is_another_kind(&self, name: &str, usual: &str) -> bool {
        // `TwoWayNet` already says which one it is.
        if self.kind_called(usual).is_some() {
            return false;
        }

        let [Some(a), Some(b)] = [name, usual].map(|name| self.homes.get(name)) else { return false };
        name != usual && a.0.name == b.0.name && a.1 == b.1
    }
    fn kind_called(&self, name: &str) -> Option<&Kind> {
        self.kinds.values().flatten().find(|k| k.name == name)
    }
    /// The parameters that a type usually leaves out, and that aren't as usual here.
    fn changed(&mut self, docs: &Rc<Docs>, about: &Json, args: &[RustTy]) -> Vec<(usize, RustTy)> {
        let mut changed = Vec::new();

        for (i, (_, keeps_default)) in type_params(about).into_iter().enumerate().take(args.len()) {
            if !keeps_default {
                changed.extend(Some((i, args[i].clone())).filter(|(_, t)| hidden_in(t).is_some()));
                continue;
            }

            let default = self.with_defaults(docs, about, args[..i].to_vec(), None).map(|d| d.0[i].clone());

            match (&args[i], default) {
                (RustTy::Param(p), Ok(default)) => drop(self.usual.insert(p.clone(), default)),
                (RustTy::Param(_), _) => {}
                (t, Ok(default)) if *t == default => {}
                (t, Ok(default)) if is_as_plain(t, &default) => self.usual_functions.push(default),
                // `impl<const L: usize> Crc<u16, Table<L>>` is also for the usual `Table<1>`.
                (t, Ok(default)) if !default.any(&|t| matches!(t, RustTy::Fn(..))) && t.covers(&default) => {
                    self.usual.extend(t.filled_as(&default).into_iter().flatten());
                }
                (t, _) => changed.push((i, t.clone())),
            }
        }

        changed
    }

    /// The type that an impl is for, once for the usual one and once for each of its kinds.
    /// The `Ty` of an `impl<N, Ty> … for Graph<N, Ty>` is then known in `scope`.
    fn type_for(&mut self, t: &Json, scope: &mut Scope, kind: Option<Kind>) -> Result<RustTy, Refused> {
        let wanted = kind.as_ref().map(|k| k.name.clone());
        self.usual.clear();
        self.kind = kind;
        let found = self.ty(t, scope);
        self.kind = None;
        scope.types.extend(self.usual.drain());
        let found = found?;
        let name = match &found {
            RustTy::Named(n, _) => Some(n),
            RustTy::Ref(_, t) => {
                if let RustTy::Named(n, _) = &**t {
                    Some(n)
                } else {
                    None
                }
            }
            _ => None,
        };

        if name.and_then(|n| self.kind_called(n)).map(|k| &k.name) != wanted.as_ref() {
            return Err("it is for another kind of the type".into());
        }

        Ok(found)
    }
    /// The kinds of the type that this impl is for, `None` for the usual one.
    fn kinds_for(&mut self, docs: &Rc<Docs>, imp: &Json) -> Vec<Option<Kind>> {
        let of = imp.get("for").map(|t| t.get("borrowed_ref").and_then(|t| t.get("type")).unwrap_or(t));
        let of = of.and_then(|t| t.get("resolved_path")?.get("id")).and_then(super::docs::id);
        let of = of.filter(|id| docs.declared(*id).is_some_and(|d| !STD.contains(&d.path[0].as_str())));
        let kinds = of.and_then(|id| self.origin(docs, id).ok()).map(|(docs, id)| self.kinds(&docs, id));
        [None].into_iter().chain(kinds.unwrap_or_default().into_iter().map(Some)).collect()
    }

    fn ty(&mut self, t: &Json, scope: &Scope) -> Result<RustTy, Refused> {
        let (kind, data) = t.only().ok_or("a type is unknown")?;
        let part = |key: &str| data.get(key).ok_or("a type is unknown");
        Ok(match kind {
            "primitive" => match data.str().unwrap_or("") {
                "str" => RustTy::Text(Text::Str),
                // `!`, which `rustdoc` writes for `Infallible` in newer versions.
                "never" => RustTy::Prim("never".into()),
                p @ ("f16" | "f128") => return Err(format!("Nozomi has no `{p}`")),
                p => RustTy::Prim(p.into()),
            },
            "generic" => match data.str().unwrap_or("") {
                "Self" => scope.self_ty.clone().ok_or("its `Self` is unknown")?,
                p => scope.types.get(p).cloned().unwrap_or_else(|| RustTy::Param(p.into())),
            },
            "tuple" if data.items().is_empty() => RustTy::Unit,
            "tuple" => RustTy::Tuple(data.items().iter().map(|t| self.ty(t, scope)).collect::<Result<_, _>>()?),
            "slice" => RustTy::Slice(self.ty(data, scope)?.boxed()),
            "array" => {
                let len = match part("len")?.str().unwrap_or("") {
                    len if len.parse::<usize>().is_ok() => len,
                    len => match scope.types.get(len) {
                        Some(RustTy::Param(len) | RustTy::Number(len)) => len,
                        None if is_name(len) => len,
                        _ => return Err("it has an array whose length is worked out".into()),
                    },
                };

                RustTy::Array(self.ty(part("type")?, scope)?.boxed(), len.to_string())
            }
            "borrowed_ref" => {
                let mutable = part("is_mutable")?.is_true();

                match self.ty_behind(part("type")?, scope)? {
                    // An `&impl AsRef<str>` has the text too.
                    RustTy::Impl(t) if matches!(*t, RustTy::Ref(..)) => RustTy::Impl(t),
                    t => RustTy::Ref(mutable, t.boxed()),
                }
            }
            "impl_trait" => {
                let bounds: Vec<&Json> = data.items().iter().collect();

                match self.from_bounds(&bounds, scope)? {
                    Some(t) => t,
                    None if scope.is_result => {
                        let is_lent = |b: &&Json| b.get("outlives").is_some_and(|l| l.str() != Some("'static"));
                        let lent = self.keeps_in_impl || bounds.iter().any(is_lent);

                        match self.fits_in_box(&bounds, scope) {
                            true => {
                                let object = self.object(&bounds, Held::Boxed { lent }, scope)?;
                                RustTy::Impl(self.pinned(&bounds, &object, scope).unwrap_or(object).boxed())
                            }
                            false => self.object(&bounds, Held::Nameless { lent }, scope)?,
                        }
                    }
                    None => return Err("it uses an `impl Trait` that Nozomi has no type for".into()),
                }
            }
            "dyn_trait" => {
                let traits = part("traits")?.items();
                let named = |n: &str| {
                    traits.iter().any(|t| t.get("trait").and_then(|t| t.get("path")).and_then(Json::str) == Some(n))
                };
                // `Any` is what a thread that stopped leaves behind.
                let errors = ["Error", "std::error::Error", "core::error::Error", "error::Error", "Any"];

                if errors.iter().any(|n| named(n)) {
                    return Ok(RustTy::Error);
                }

                match self.from_bounds(&traits.iter().collect::<Vec<_>>(), scope)? {
                    Some(t @ RustTy::Fn(..)) => t,
                    _ => return Err("it uses a `dyn Trait`".into()),
                }
            }
            "qualified_path" => {
                let of_self = part("self_type")?.get("generic").and_then(Json::str) == Some("Self");
                let name = part("name")?.str().unwrap_or("");

                match scope.associated.get(name).filter(|_| of_self) {
                    Some(t) => t.clone(),
                    None => match self.ty(part("self_type")?, scope) {
                        Ok(RustTy::Iter(t)) if name == "Item" => *t,
                        Ok(RustTy::Fn(_, made, _)) if name == "Output" => *made,
                        Ok(of) => {
                            let found = self.associated(data, of, name, scope)?;
                            found.ok_or_else(|| uses_part(name))?
                        }
                        Err(why) => return Err(why),
                    },
                }
            }
            "resolved_path" => self.named(data, scope)?,
            "raw_pointer" => return Err("it uses a raw pointer".into()),
            "function_pointer" => {
                let sig = part("sig")?;
                let inputs = sig.get("inputs").map(|i| i.items()).unwrap_or_default();
                let inputs = inputs.iter().filter_map(|i| i.items().get(1));
                let ps = inputs.map(|t| self.ty(t, scope)).collect::<Result<_, _>>()?;
                let ret = sig.has("output").map_or(Ok(RustTy::Unit), |t| self.ty(t, scope))?;
                RustTy::Fn(ps, ret.boxed(), Called { is_plain: true, ..Called::default() })
            }
            other => return Err(format!("it uses a type Nozomi doesn't have ({other})")),
        })
    }

    /// The type behind a `&` or in an `Arc`, or the `Target` of a `Deref`, which can be a `dyn Shape`.
    fn ty_behind(&mut self, t: &Json, scope: &Scope) -> Result<RustTy, Refused> {
        match (self.ty(t, scope), t.get("dyn_trait")) {
            (Err(_), Some(object)) => {
                let traits = object.get("traits").map(|t| t.items()).unwrap_or_default();
                self.object(&traits.iter().collect::<Vec<_>>(), Held::Behind, scope)
            }
            (t, _) => t,
        }
    }

    /// `<of as Trait>::Name`, for a trait of a crate.
    fn associated(&mut self, path: &Json, of: RustTy, name: &str, scope: &Scope) -> Result<Option<RustTy>, Refused> {
        let Some(tr) = path.has("trait") else { return Ok(None) };
        let own = self.args(path, scope)?;
        self.associated_in(tr, own, of, name, scope)
    }
    fn associated_in(
        &mut self,
        tr: &Json,
        own: Vec<RustTy>,
        of: RustTy,
        name: &str,
        scope: &Scope,
    ) -> Result<Option<RustTy>, Refused> {
        let (docs, id) = self.origin(&scope.docs, tr.get("id").and_then(id).ok_or("a trait is unknown")?)?;
        let declared = docs.declared(id).ok_or("a trait is unknown")?;

        if STD.contains(&docs.name.as_str()) {
            if name == "IntoIter"
                && declared.path.last().is_some_and(|s| s == "IntoIterator")
                && matches!(of, RustTy::Iter(_))
            {
                return Ok(Some(of));
            }

            let tr = declared.path.last().map_or("", |s| s.as_str());

            return Ok(match (tr, name) {
                ("Future" | "IntoFuture", "Output") => {
                    // The checker looks for such types only in a program that has one.
                    self.crates.families.entry(super::OUTPUT.into()).or_default();
                    Some(RustTy::Assoc(super::OUTPUT.into(), vec![of]))
                }
                ("ToOwned", "Owned") => match of {
                    RustTy::Text(Text::Str) => Some(RustTy::Text(Text::String)),
                    RustTy::Slice(item) => Some(RustTy::Vec(item)),
                    _ => None,
                },
                // What `await` gives is the same for both.
                ("IntoFuture", "IntoFuture") => Some(of),
                // `SubImage<&RgbImage>` has the pixels of what its borrow leads to.
                ("Deref", "Target") if matches!(of, RustTy::Param(_) | RustTy::Ref(..)) => {
                    let inside = || RustTy::Param("T".into());
                    let lent = |changes: bool| RustFamily {
                        params: vec!["T".into()],
                        args: vec![RustTy::Ref(changes, inside().boxed())],
                        is: inside(),
                    };
                    let all = self.crates.families.entry(super::TARGET.into());
                    all.or_insert_with(|| [false, true].map(lent).into());
                    Some(RustTy::Assoc(super::TARGET.into(), vec![of]))
                }
                _ => None,
            });
        }

        let path = declared.path.join(".");
        let family = format!("Rust.<{path}>.{name}");
        let about = docs.item(id).map(|i| inner(i).1).ok_or("a trait is unknown")?;
        let mut given = self.args(tr, scope)?;

        if let Some(asked) = scope.asked.iter().find(|a| given.is_empty() && a.0 == of && a.1 == path) {
            given = asked.2.clone();
        }

        let (given, inside) = self.with_defaults(&docs, about, given, Some(of.clone()))?;

        // The `Elem` of a `Data` is in `RawData`, which each `Data` is too.
        if !ids(about.get("items")).into_iter().filter_map(|id| docs.item(id)).any(|i| super::docs::name(i) == name) {
            for tr in about.get("bounds").map(|b| b.items()).unwrap_or_default().iter().filter_map(trait_of) {
                if let Ok(Some(t)) = self.associated_in(tr, own.clone(), of.clone(), name, &inside) {
                    return Ok(Some(t));
                }
            }

            return Ok(None);
        }

        let mut args = vec![of];
        args.extend(given);
        args.extend(own);

        if !self.crates.families.contains_key(&family) {
            // The types in it can have it themselves.
            self.crates.families.insert(family.clone(), vec![]);
            let impls = ids(about.get("implementations")).into_iter().filter_map(|id| docs.item(id));
            let impls = impls.map(|i| inner(i).1).filter(|i| !i.get("is_negative").is_some_and(Json::is_true));
            let mut all: Vec<RustFamily> = impls.flat_map(|i| self.families((&docs, about), &docs, i, name)).collect();

            if all.is_empty() {
                all.extend(family_of_functions(&docs, about, name));
                all.extend(families_of_private_traits(&declared.path));
            }

            // `impl<T> Shape for T` and `for &T` come after those for one type.
            all.sort_by_key(|f| match &f.args[0] {
                RustTy::Param(_) => 2,
                RustTy::Ref(_, t) if matches!(**t, RustTy::Param(_)) => 1,
                _ => 0,
            });
            self.crates.families.insert(family.clone(), all);
            self.family_traits.entry(declared.path.clone()).or_default().push((docs.clone(), id, name.into()));
        }

        Ok(Some(RustTy::Assoc(family, args)))
    }
    /// `sha2` says what the `OutputSize` of its `Sha256` is, for a trait of another crate.
    fn families_of_types(&mut self) {
        // The brackets of an `impl Collector<Fruit = u32>` say it too.
        for (family, of) in std::mem::take(&mut self.families_of_nameless) {
            match self.crates.families.get_mut(&family) {
                Some(all) => all.insert(0, of),
                None => self.families_of_nameless.push((family, of)),
            }
        }

        let mut homes: Vec<_> = self.homes.iter().map(|(name, home)| (name.clone(), home.clone())).collect();
        homes.sort_by(|a, b| a.0.cmp(&b.0));

        for (_, (docs, of)) in homes {
            for id in ids(docs.item(of).and_then(|i| inner(i).1.get("impls"))) {
                let Some(imp) = docs.item(id).map(|i| inner(i).1) else { continue };

                // The crate of the trait has said it for all types.
                if imp.has("blanket_impl").is_some() {
                    continue;
                }

                let tr = imp.has("trait").and_then(|t| t.get("id")).and_then(super::docs::id);
                let Some(tr) = tr.and_then(|id| docs.declared(id)).filter(|d| !d.own) else { continue };

                for (trait_docs, tr_id, wanted) in self.family_traits.get(&tr.path).cloned().unwrap_or_default() {
                    if !self.read_impls.insert((docs.name.clone(), id, wanted.clone())) {
                        continue;
                    }

                    let Some(about) = trait_docs.item(tr_id).map(|i| inner(i).1) else { continue };

                    for family in self.families((&trait_docs, about), &docs, imp, &wanted) {
                        let name = format!("Rust.<{}>.{wanted}", tr.path.join("."));
                        self.crates.families.entry(name).or_default().insert(0, family);
                    }
                }
            }
        }
    }

    /// The impls of a trait for one type. One with a type that the program doesn't have can't be
    /// meant, and reading it would bring that type in.
    fn families_of_impls(&mut self) {
        for (family, docs, tr, of) in self.impls_asked.clone() {
            for id in ids(docs.item(of).and_then(|i| inner(i).1.get("impls"))) {
                let Some(imp) = docs.item(id).map(|i| inner(i).1).filter(|imp| is_for_the_type(imp, of)) else {
                    continue;
                };
                let asked = imp.has("trait").filter(|t| t.get("id").and_then(super::docs::id) == Some(tr));
                let Some(given) = asked.and_then(|t| only_type_arg(t.has("args"))) else { continue };
                let key = (docs.name.clone(), id, family.clone());

                if self.read_impls.contains(&key) || !self.has_all_types(given, &docs) {
                    continue;
                }

                self.read_impls.insert(key);

                let mut scope = Scope {
                    docs: docs.clone(),
                    self_ty: None,
                    types: HashMap::new(),
                    associated: HashMap::new(),
                    is_result: false,
                    lifetimes: vec![],
                    asked: vec![],
                };
                let of = imp.get("for").map(|t| self.type_for(t, &mut scope, None));

                // In `impl<T, U: Made<T>> Again<T> for U`, a `T` of the type itself is another one.
                if imp.has("blanket_impl").is_some() {
                    let own = bounds_of(imp).into_iter().map(|b| b.0);
                    scope.types.extend(own.map(|own| (own.clone(), RustTy::Param(format!("{own}_")))));
                }

                // Here, `impl<T> From<T> for T` is one for `Feet<T>`, but its `T` is all of that.
                let is_same = imp.has("blanket_impl") == Some(given);
                let given = of.clone().filter(|_| is_same).unwrap_or_else(|| self.ty(given, &scope));
                let (params, args) = match (of, given) {
                    (Some(Ok(of)), Ok(given)) => {
                        let args = vec![of, given];
                        (RustTy::Tuple(args.clone()).names(), args)
                    }
                    // It could be for anything: then nothing follows from the others.
                    _ => {
                        let any = ["A", "B"].map(String::from);
                        (any.to_vec(), any.map(RustTy::Param).to_vec())
                    }
                };
                let one = RustFamily { params, args, is: RustTy::Unit };
                self.crates.families.entry(family.clone()).or_default().push(one);
            }
        }
    }

    /// Are all types of crates in this one there already?
    fn has_all_types(&self, t: &Json, docs: &Docs) -> bool {
        !t.any(&|t| {
            let of = t.get("resolved_path").and_then(|p| p.get("id")).and_then(id).and_then(|id| docs.declared(id));
            of.is_some_and(|d| {
                d.kind != "type_alias" && !STD.contains(&d.path[0].as_str()) && !self.names.contains_key(&d.path)
            })
        })
    }

    /// In `impl<A, S: Data<Elem = A>> ArrayBase<S>`, `A` is the `Elem` of `S`. For
    /// `impl<I, R, F: Fn(I) -> R> Map<I, F>` it gives the type with the function in it.
    fn follow_bounds(&mut self, imp: &Json, of: RustTy, scope: &mut Scope) -> RustTy {
        let mut functions = HashMap::new();

        for (own, bounds) in bounds_of(imp).into_iter().filter(|b| of.mentions(&b.0)) {
            if let Ok(Some(t @ RustTy::Fn(..))) = self.from_bounds(&bounds, scope) {
                functions.insert(own, t);
                continue;
            }

            self.follow_bounds_of(&bounds, &RustTy::Param(own), &of, scope);
        }

        let whole = of.with(&functions);

        // In `impl<T: Fn(A) -> F, F: Future<Output = R>, A, R> Service<A> for ServiceFn<T>`, the
        // function says what `F` is, and with it `R`.
        for (own, bounds) in bounds_of(imp).into_iter().filter(|b| whole.mentions(&b.0) && !of.mentions(&b.0)) {
            self.follow_bounds_of(&bounds, &RustTy::Param(own), &whole, scope);
        }

        scope.types.extend(functions);
        whole
    }

    /// In `impl<T, U: Styled<Item = T>> Stylize<T> for U`, `T` is the `Item` of this type.
    fn follow_blanket(&mut self, imp: &Json, param: &str, of: &RustTy, scope: &mut Scope) {
        for (_, bounds) in bounds_of(imp).into_iter().filter(|b| b.0 == param) {
            // A `T` in the type itself is another one.
            self.follow_bounds_of(&bounds, of, &RustTy::Unit, scope);
        }
    }

    fn follow_bounds_of(&mut self, bounds: &[&Json], own: &RustTy, of: &RustTy, scope: &mut Scope) {
        for tr in bounds.iter().filter_map(|b| trait_of(b)) {
            let all = tr.has("args").and_then(|a| a.get("angle_bracketed")?.get("constraints"));

            for c in all.map(|c| c.items()).unwrap_or_default() {
                let Some(is) = c.get("binding").and_then(|b| b.get("equality")?.get("type")) else { continue };
                let Some(param) = is.get("generic").and_then(Json::str) else {
                    self.follow_parts(is, tr, name(c), own, of, scope);
                    continue;
                };
                let named = match scope.types.get(param) {
                    Some(RustTy::Param(named)) => named.clone(),
                    _ => param.into(),
                };

                if of.mentions(&named) {
                    continue;
                }

                if let Ok(Some(t)) = self.associated_in(tr, vec![], own.clone(), name(c), scope) {
                    scope.types.insert(param.into(), t);
                }
            }
        }
    }

    /// In `impl<S: Stream<Item = Result<T, E>>, T, E> TryStream for S`, `T` is a part of the `Item`.
    fn follow_parts(&mut self, is: &Json, tr: &Json, item: &str, own: &RustTy, of: &RustTy, scope: &mut Scope) {
        let Ok(whole) = self.ty(is, scope) else { return };
        let params = whole.names();
        let new: Vec<String> = params.iter().filter(|p| !of.mentions(p)).cloned().collect();

        if new.is_empty() {
            return;
        }

        let Ok(Some(given)) = self.associated_in(tr, vec![], own.clone(), item, scope) else { return };
        let shape: String = format!("{whole:?}").chars().filter(|c| c.is_alphanumeric()).collect();

        for param in new {
            let family = format!("Rust.<{shape}>.{param}");
            let part = RustTy::Param(param.clone());
            self.crates.families.entry(family.clone()).or_insert_with(|| {
                vec![RustFamily { params: params.clone(), args: vec![whole.clone()], is: part.clone() }]
            });
            let key = scope.types.iter().find(|(_, t)| **t == part).map_or(param, |(name, _)| name.clone());
            scope.types.insert(key, RustTy::Assoc(family, vec![given.clone()]));
        }
    }

    /// What an impl says that its type `wanted` is, for each kind of the type that it is for.
    fn families(&mut self, of: (&Rc<Docs>, &Json), docs: &Rc<Docs>, imp: &Json, wanted: &str) -> Vec<RustFamily> {
        let kinds = self.kinds_for(docs, imp).into_iter();
        kinds.filter_map(|kind| self.family(of, docs, imp, wanted, kind).ok()).collect()
    }
    fn family(
        &mut self,
        (trait_docs, tr): (&Rc<Docs>, &Json),
        docs: &Rc<Docs>,
        imp: &Json,
        wanted: &str,
        kind: Option<Kind>,
    ) -> Result<RustFamily, Refused> {
        let mut params: Vec<String> = bounds_of(imp).into_iter().map(|b| b.0).collect();
        let mut scope = Scope {
            docs: docs.clone(),
            self_ty: None,
            types: HashMap::new(),
            associated: HashMap::new(),
            is_result: false,
            lifetimes: vec![],
            asked: vec![],
        };

        // The `I::Item` that `impl<I: Iterator> Stream for Iter<I>` gives.
        let its = ids(imp.get("items")).into_iter().filter_map(|id| docs.item(id)).find(|i| name(i) == wanted);
        let its = its.map(|i| inner(i).1).ok_or("it doesn't say")?;

        for (own, bounds) in bounds_of(imp) {
            if let Some(item) = items_of(&own, &bounds, its) {
                scope.types.insert(own, RustTy::Iter(RustTy::Param(item.clone()).boxed()));
                params.push(item);
            }
        }

        // `impl MetricVecBuilder for CounterVecBuilder` says what a `CounterVec` gives.
        let may_hide = std::mem::replace(&mut self.may_hide, true);
        let of = self.type_for(imp.get("for").ok_or("a type is unknown")?, &mut scope, kind);
        self.may_hide = may_hide;
        let of = self.follow_bounds(imp, of?, &mut scope);
        self.read_asked(imp, &mut scope);
        scope.self_ty = Some(of.clone());
        let given = self.args(imp.get("trait").ok_or("a trait is unknown")?, &scope)?;
        let mut args = vec![of.clone()];
        args.extend(self.with_defaults(trait_docs, tr, given, Some(of))?.0);

        for item in ids(imp.get("items")).into_iter().filter_map(|id| docs.item(id)) {
            let ("assoc_type", about) = inner(item) else { continue };
            let about_type = about.get("type").ok_or("a type is unknown")?;
            // What a function gives needs a public name, whoever asks for it.
            let may_hide = std::mem::take(&mut self.may_hide);
            let is = self.ty(about_type, &scope);
            self.may_hide = may_hide;

            if name(item) != wanted {
                scope.associated.extend(is.ok().map(|t| (name(item).to_string(), t)));
                continue;
            }

            // `type Buffer<T> = …` has parameters of its own.
            for (own, _) in type_params(about) {
                args.push(RustTy::Param(own.clone()));
                params.push(own);
            }

            if let (Err(why), RustTy::Named(of, _)) = (&is, &args[0]) {
                self.refused.insert(format!("{of}.{wanted}"), why.clone());
            }

            return Ok(RustFamily { params, args, is: is? });
        }

        Err("it doesn't say".into())
    }

    fn read_asked(&mut self, data: &Json, scope: &mut Scope) {
        for (own, bounds) in bounds_of(data).into_iter().chain(bounds_of_others(data)) {
            let of = scope.types.get(&own).cloned().unwrap_or(RustTy::Param(own));

            for tr in bounds.into_iter().filter_map(trait_of) {
                let has_args = tr.has("args").and_then(|a| a.get("angle_bracketed")?.get("args"));
                let Some(id) = tr.get("id").and_then(id).filter(|_| has_args.is_some_and(|a| !a.items().is_empty()))
                else {
                    continue;
                };
                let Some(path) = scope.docs.declared(id).map(|d| d.path.join(".")) else { continue };

                if let Ok(args) = self.args(tr, scope) {
                    scope.asked.push((of.clone(), path, args));
                }
            }
        }
    }

    /// The types between a path's `<` and `>`.
    fn args(&mut self, path: &Json, scope: &Scope) -> Result<Vec<RustTy>, Refused> {
        self.args_in(path.has("args"), scope)
    }
    /// The same, where one can be private.
    fn args_that_hide(&mut self, path: &Json, scope: &Scope) -> Result<Vec<RustTy>, Refused> {
        let may_hide = std::mem::replace(&mut self.may_hide, true);
        let args = self.args(path, scope);
        self.may_hide = may_hide;
        args
    }
    fn args_in(&mut self, args: Option<&Json>, scope: &Scope) -> Result<Vec<RustTy>, Refused> {
        let args = args.and_then(|a| a.get("angle_bracketed")).and_then(|a| a.get("args"));
        let mut out = Vec::new();

        for a in args.map(|a| a.items()).unwrap_or_default() {
            match a.only() {
                Some(("type", t)) => out.push(self.ty_behind(t, scope)?),
                Some(("const", n)) => {
                    let text = n.get("expr").and_then(Json::str).unwrap_or("");
                    let is_known = text.parse::<u128>().is_ok();
                    out.push(match scope.types.get(text) {
                        _ if is_known => RustTy::Number(text.into()),
                        Some(t) => t.clone(),
                        None if is_name(text) => RustTy::Param(text.into()),
                        None => return Err(format!("it has `{text}` as a type parameter")),
                    });
                }
                _ => {}
            }
        }

        Ok(out)
    }

    fn named(&mut self, path: &Json, scope: &Scope) -> Result<RustTy, Refused> {
        let id = path.get("id").and_then(id).ok_or("a type is unknown")?;
        let declared = scope.docs.declared(id).ok_or("rustdoc doesn't describe one of its types")?;
        let short = declared.path.last().map(|s| s.as_str()).unwrap_or("");

        if let Some(inside) = dyn_inside(path).filter(|_| short == "Box") {
            let traits = inside.get("traits").map(|t| t.items()).unwrap_or_default();
            let traits: Vec<&Json> = traits.iter().collect();

            match self.from_bounds(&traits, scope)? {
                // A box with an iterator is an iterator.
                Some(t @ RustTy::Iter(_)) if scope.is_result => return Ok(t),
                Some(t @ RustTy::Iter(_)) => return Ok(RustTy::Box(t.boxed())),
                Some(_) => {}
                None if traits
                    .iter()
                    .filter_map(|t| bound(t))
                    .any(|t| ["Error", "Any"].contains(&t.trait_.as_str())) => {}
                None => {
                    let lent = inside.has("lifetime").is_some_and(|l| l.str() != Some("'static"));
                    return self.object(&traits, Held::Boxed { lent }, scope);
                }
            }
        }

        if STD.contains(&declared.path[0].as_str()) {
            let mut args = self.args(path, scope)?.into_iter();
            let mut next = || args.next().ok_or("a type is unknown").map(RustTy::boxed);

            let known = match short {
                "String" => RustTy::Text(Text::String),
                "Path" => RustTy::Text(Text::Path),
                "PathBuf" => RustTy::Text(Text::PathBuf),
                "OsStr" => RustTy::Text(Text::OsStr),
                "OsString" => RustTy::Text(Text::OsString),
                "Vec" => RustTy::Vec(next()?),
                "Option" => RustTy::Option(next()?),
                "Range" if declared.path[1] == "ops" => RustTy::Range(next()?),
                "Result" if declared.path[1] == "result" => RustTy::Result(next()?, next()?),
                "Box" => match *next()? {
                    RustTy::Error => RustTy::Error,
                    t @ RustTy::Text(_) if t != RustTy::Text(Text::Str) => return Err("it uses a boxed path".into()),
                    // `Box<dyn FnMut()>` is `Box<dyn FnMut() + 'static>`.
                    RustTy::Fn(ps, r, called) => {
                        let is_lent = dyn_inside(path)
                            .and_then(|d| d.has("lifetime"))
                            .is_some_and(|l| l.str() != Some("'static"));
                        let is_kept = !scope.is_result && !is_lent;
                        let is_for_one_thread = scope.is_result && !dyn_inside(path).is_some_and(is_sync);
                        RustTy::Box(RustTy::Fn(ps, r, Called { is_kept, is_for_one_thread, ..called }).boxed())
                    }
                    t => RustTy::Box(t.boxed()),
                },
                "Cow" => match *next()? {
                    RustTy::Text(Text::Str) => RustTy::Text(Text::Cow),
                    t @ RustTy::Slice(_) => RustTy::Cow(t.boxed()),
                    _ => return Err("it uses a `Cow` of something other than a text or a list".into()),
                },
                "HashMap" => RustTy::Map(next()?, next()?),
                "Duration" if declared.path[1] == "time" => RustTy::Duration(self.duration.clone()),
                // The number of an `io::Error`, whose own name is unstable.
                "RawOsError" => RustTy::Prim("i32".into()),
                // A method of a Rust trait can `fail "text"`, and a `fmt::Error` says nothing.
                n if n.ends_with("Error") && (self.is_called_by_rust || declared.path[1] == "fmt") => RustTy::Error,
                _ => RustTy::Unit,
            };

            if known != RustTy::Unit {
                return Ok(known);
            }
        }

        if declared.kind == "type_alias" {
            let args = self.args(path, scope)?;
            let origin = if declared.own { scope.docs.clone() } else { self.docs(&declared.path[0])? };
            let own_id = if declared.own { Some(id) } else { origin.find(&declared.path) };
            let own_id = own_id.ok_or_else(|| format!("`{short}` is private"))?;
            let item = origin.item(own_id).ok_or_else(|| format!("`{short}` is private"))?;

            // An `AtomicUsize` of Rust's library, see `Docs::name_unstable`.
            if inner(item).0 == "struct" {
                return Ok(RustTy::Named(self.type_name(&origin, own_id)?, vec![]));
            }

            return self.meaning(&origin, inner(item).1, args);
        }

        let mut name = self.type_name(&scope.docs, id)?;
        let mut args = self.args_that_hide(path, scope)?;

        // Another crate's type, or one of this crate.
        let origin = if declared.own { scope.docs.clone() } else { self.docs(&declared.path[0])? };
        let own_id = if declared.own { Some(id) } else { origin.find(&declared.path) };

        if let Some(item) = own_id.and_then(|id| origin.item(id)) {
            let about = inner(item).1;
            let params = type_params(about);
            let needed = params.iter().rposition(|p| !p.1).map_or(0, |i| i + 1);

            if args.len() < needed {
                args = self.with_defaults(&origin, about, args, None)?.0;
            }

            // Nozomi leaves out a parameter that keeps its default.
            let mut changed = self.changed(&origin, about, &args);

            if let Some(kind) = self.kind.clone().filter(|k| k.of == declared.path) {
                for (i, t) in &kind.changed {
                    match args.get(*i) {
                        Some(RustTy::Param(p)) => {
                            self.usual.insert(p.clone(), t.clone());
                            changed.push((*i, t.clone()));
                        }
                        // `impl<P> GenericCounterVec<P>` is also for a `CounterVec`, which says what
                        // its `P` is.
                        Some(is) => {
                            if let Some(known) = is.filled_as(t) {
                                self.usual.extend(known);
                                changed.retain(|c| c.0 != *i);
                                changed.push((*i, t.clone()));
                            }
                        }
                        None => {}
                    }
                }

                changed.sort_by_key(|(i, _)| *i);
            }

            args = without(args, about, &changed);

            if let Some((first, _)) = changed.first() {
                let hidden = changed.iter().find_map(|(_, t)| hidden_in(t));
                let own_id = own_id.expect("it was just found");
                let param = params[*first].0.clone();
                let Some(kind) = self.kind_with(&origin, own_id, &name, changed) else {
                    let unusual = || format!("it needs a `{short}` with another `{param}` than the usual one");
                    return Err(hidden.map_or_else(unusual, |name| is_private(&name)));
                };
                self.add_kind(&kind, declared.kind == "struct", origin.clone(), own_id);
                name = kind.name;
            }
        }

        Ok(RustTy::Named(name, args))
    }

    /// The type of a value of which only these traits are known.
    fn object(&mut self, bounds: &[&Json], held: Held, scope: &Scope) -> Result<RustTy, Refused> {
        let mut traits: Vec<Bounded> = bounds.iter().filter_map(|b| bound(b)).collect();
        let is_auto = |b: &Bounded| AUTO.contains(&b.trait_.as_str());
        traits.sort_by_key(|b| is_auto(b));
        let Some(main) = traits.first().filter(|b| !is_auto(b)) else {
            return Err("it returns a value that Rust says nothing about".into());
        };
        let short = &main.trait_;
        // `dyn Handler<u32, Out = String>`: both are in the brackets.
        let mut args = self.args_in(main.args, scope)?;
        let mut names = Vec::new();
        let constraints = main.args.and_then(|a| a.get("angle_bracketed")).and_then(|a| a.get("constraints"));

        for c in constraints.map(|c| c.items()).unwrap_or_default() {
            let is = c.get("binding").and_then(|b| b.get("equality")).and_then(|t| t.get("type"));
            args.push(self.ty(is.ok_or("a type is unknown")?, scope)?);
            names.push(name(c).to_string());
        }

        let id = main.id.ok_or("a trait is unknown")?;
        let public = self.trait_path(&scope.docs, id).ok_or_else(|| format!("its trait `{short}` can't be named"))?;
        let (origin, own_id) = self.origin(&scope.docs, id)?;
        let about = origin.item(own_id).map(|i| inner(i).1).ok_or("rustdoc doesn't describe one of its traits")?;

        let is_nameless = matches!(held, Held::Nameless { .. });

        if !is_nameless && about.get("is_dyn_compatible").is_some_and(|b| !b.is_true()) {
            return Err(format!("a value with the trait `{short}` can't be in a box"));
        }

        let generics: Vec<String> = type_params(about).into_iter().map(|p| p.0).collect();

        if generics.len() + names.len() != args.len() {
            return Err(format!("a type in the brackets of its `dyn {short}` is left out"));
        }

        let mut autos: Vec<&str> = traits[1..].iter().filter(|b| is_auto(b)).map(|b| b.trait_.as_str()).collect();
        autos.sort_unstable();
        let name = self.object_of(&public, (origin, own_id), generics, names, &autos, held)?;
        Ok(RustTy::Named(name, args))
    }

    /// A `Pin<Box<dyn Stream>>` for the `Box<dyn Stream>` of an `impl Stream`. What has a method with a
    /// `self: Pin<&mut Self>` may not move, so only this has the trait too.
    fn pinned(&mut self, bounds: &[&Json], object: &RustTy, scope: &Scope) -> Option<RustTy> {
        const INSIDE: &str = "Inside";

        let bounds: Vec<Bounded> = bounds.iter().filter_map(|b| bound(b)).collect();
        let main = bounds.iter().find(|b| !AUTO.contains(&b.trait_.as_str()))?.id?;
        let (docs, tr) = self.origin(&scope.docs, main).ok()?;
        let functions = ids(inner(docs.item(tr)?).1.get("items")).into_iter().filter_map(|id| docs.item(id));
        let pin = functions.filter_map(pinned_self).next().filter(|_| !bounds.iter().any(|b| b.trait_ == "Unpin"))?;

        let mut pin = pin.clone();
        let inside = Json::Object(vec![("generic".into(), Json::Str(INSIDE.into()))]);
        let args = pin.at_mut(&["resolved_path", "args", "angle_bracketed", "args"])?;
        *args = Json::Array(vec![Json::Object(vec![("type".into(), inside)])]);

        let types = [(INSIDE.to_string(), object.clone())].into_iter().collect();
        self.ty(&pin, &Scope { docs: docs.clone(), types, ..scope.clone() }).ok()
    }

    /// Can an `impl Trait` be a `Box<dyn Trait>`? Rust asks for each associated type of the trait
    /// there: with only the `Fruit` of `impl Collector<Fruit = u32>` it can't.
    fn fits_in_box(&mut self, bounds: &[&Json], scope: &Scope) -> bool {
        let Some(main) = bounds.iter().filter_map(|b| bound(b)).find(|b| !AUTO.contains(&b.trait_.as_str())) else {
            return true;
        };
        let constraints = main.args.and_then(|a| a.get("angle_bracketed")).and_then(|a| a.get("constraints"));
        let named: Vec<&str> = constraints.map(|c| c.items()).unwrap_or_default().iter().map(name).collect();
        let mut left: Vec<_> = main.id.and_then(|id| self.origin(&scope.docs, id).ok()).into_iter().collect();
        let mut seen = HashSet::new();

        while let Some((docs, id)) = left.pop() {
            let Some(item) = docs.item(id).filter(|_| seen.insert((docs.name.clone(), id))) else { continue };
            let about = inner(item).1;

            if about.get("is_dyn_compatible").is_some_and(|b| !b.is_true()) {
                return false;
            }

            let items = ids(about.get("items")).into_iter().filter_map(|id| docs.item(id));
            let is_left_out = |i: &Json| inner(i).0 == "assoc_type" && !named.contains(&name(i));

            if items.into_iter().any(is_left_out) {
                return false;
            }

            // What is in the brackets of a `trait Walk: Iterator<Item = u32>` is known.
            for b in about.get("bounds").map(|b| b.items()).unwrap_or_default().iter().filter_map(bound) {
                let given = b.args.and_then(|a| a.get("angle_bracketed")?.get("constraints"));
                let is_plain = given.is_none_or(|c| c.items().is_empty());
                left.extend(b.id.filter(|_| is_plain).and_then(|id| self.origin(&docs, id).ok()));
            }
        }

        true
    }

    /// The name of such a type: `names` are the associated types in its brackets.
    fn object_of(
        &mut self,
        public: &str,
        (origin, own_id): (Rc<Docs>, Id),
        mut generics: Vec<String>,
        names: Vec<String>,
        autos: &[&str],
        held: Held,
    ) -> Result<String, Refused> {
        let holes: Vec<String> = (0..generics.len() + names.len()).map(|i| format!("{{{i}}}")).collect();
        let bound = names.iter().zip(&holes[generics.len()..]).map(|(n, hole)| format!("{n} = {hole}"));
        let inside: Vec<String> = holes[..generics.len()].iter().cloned().chain(bound).collect();
        let inside = if inside.is_empty() { String::new() } else { format!("<{}>", inside.join(", ")) };
        generics.extend(names.clone());
        let lent = matches!(held, Held::Boxed { lent: true } | Held::Nameless { lent: true });
        let more = autos.iter().map(|a| format!(" + {a}")).chain(lent.then(|| " + '_".to_string())).collect::<String>();
        let (home, short) = public.rsplit_once("::").ok_or("a trait is unknown")?;
        let kind = match held {
            Held::Boxed { .. } => "",
            Held::Behind => UNBOXED,
            Held::Nameless { .. } => NAMELESS,
        };
        let name = format!("Rust.{}{OBJECT}{short}{more}{kind}", home.replace("::", "."));

        if !self.crates.types.contains_key(&name) {
            let autos = autos.iter().map(|a| format!(" + ::std::marker::{a}")).collect::<String>();
            let object = match held {
                Held::Nameless { .. } => "_".into(),
                _ => format!("dyn {}{inside}{autos}{}", rust_path(public), if lent { " + '_" } else { "" }),
            };
            let ty = RustType {
                path: match held {
                    Held::Boxed { .. } => format!("Box<{object}>"),
                    Held::Behind => format!("({object})"),
                    Held::Nameless { .. } => object.clone(),
                },
                declared: String::new(),
                object: Some(object),
                numbers: vec![],
                changed: vec![],
                lifetimes: lent as usize,
                // It could be anything.
                uses_borrows: lent,
                fixes_borrows: false,
                is_struct: true,
                has_default: false,
                clone: false,
                copy_if: vec![],
                clone_if: vec![],
                debug_if: vec![],
                needs: HashMap::new(),
                send: OnThreads::default(),
                sync: OnThreads::default(),
                has_cell: false,
                waits: Some(is_waiting(short)),
                display: false,
                from_any: false,
                debug: false,
                lacks: vec![],
                fields: HashMap::new(),
                partial: [String::new()].into_iter().collect(),
            };
            self.crates.types.insert(name.clone(), ty);

            // For `dyn &x`: which types have the trait?
            if generics.is_empty() && !STD.contains(&origin.name.as_str()) {
                self.answered(asked_name(public), |s| s.impls_of(&origin, own_id));
            }

            if let Some(declared) = origin.declared(own_id) {
                let params: Vec<RustTy> = generics.iter().map(|g| RustTy::Param(g.clone())).collect();

                // What a `Pin<Box<dyn Stream>>` leads to.
                if let Held::Boxed { .. } = held {
                    let of = RustTy::Named(name.clone(), params.clone());
                    let family = RustFamily { params: generics.clone(), args: vec![of.clone()], is: of };
                    self.families_of_nameless.push((super::TARGET.into(), family));
                }

                let own = params[..params.len() - names.len()].iter().cloned();
                let args: Vec<RustTy> = [RustTy::Named(name.clone(), params.clone())].into_iter().chain(own).collect();

                for n in &names {
                    let family = format!("Rust.<{}>.{n}", declared.path.join("."));
                    let of = RustFamily { params: generics.clone(), args: args.clone(), is: RustTy::Param(n.clone()) };
                    self.families_of_nameless.push((family, of));
                }
            }

            self.objects.insert(name.clone(), generics);
            self.queue.push(Pending { name: name.clone(), docs: origin, id: own_id, span: self.span.clone() });
        }

        Ok(name)
    }

    /// What a box with a trait's value can do: the methods of the trait, and of
    /// the ones it needs.
    fn define_object(&mut self, p: &Pending, members: &HashSet<String>) {
        let generics = self.objects[&p.name].clone();
        let params: Vec<RustTy> = generics.iter().map(|g| RustTy::Param(g.clone())).collect();
        let self_ty = RustTy::Named(p.name.clone(), params.clone());
        let known: HashMap<String, RustTy> = generics.iter().cloned().zip(params.iter().cloned()).collect();
        let is_nameless = p.name.ends_with(NAMELESS);
        let (mut left, mut seen) = (vec![(p.docs.clone(), p.id, params)], HashSet::new());
        let (mut fns, mut display) = (Vec::new(), false);

        while let Some((docs, id, args)) = left.pop() {
            let Some(item) = docs.item(id).filter(|_| seen.insert((docs.name.clone(), id))) else { continue };
            let is_std = STD.contains(&docs.name.as_str());
            display |= is_std && name(item) == "Display";
            let about = inner(item).1;
            let names: Vec<String> = type_params(about).into_iter().map(|p| p.0).collect();
            let args = args[..names.len().min(args.len())].to_vec();
            let scope = Scope {
                docs: docs.clone(),
                self_ty: Some(self_ty.clone()),
                types: names.into_iter().zip(args.iter().cloned()).collect(),
                associated: known.clone(),
                is_result: false,
                lifetimes: vec![],
                asked: vec![],
            };

            for b in about.get("bounds").map(|b| b.items()).unwrap_or_default().iter().filter_map(bound) {
                let of = b.id.and_then(|id| self.origin(&docs, id).ok()).zip(self.args_in(b.args, &scope).ok());
                left.extend(of.map(|((docs, id), args)| (docs, id, args)));
            }

            let Some(path) = self.trait_path(&docs, id).filter(|_| !is_std || !OWN_WAY.contains(&name(item))) else {
                continue;
            };

            for item in ids(about.get("items")).into_iter().filter_map(|id| docs.item(id)) {
                let n = name(item).to_string();
                let full = format!("{}.{n}", p.name);

                if inner(item).0 != "function" || !members.contains(&n) || self.crates.fns.contains_key(&full) {
                    continue;
                }

                let path = Path::Method(self_ty.clone(), Some((rust_path(&path), args.clone())), n.clone());

                match self.signature(item, &n, path, &scope) {
                    Ok((def, f))
                        if def.generics.is_empty()
                            && (is_nameless || matches!(f.params.first(), Some(RustTy::Ref(..)))) =>
                    {
                        self.crates.fns.insert(full, vec![f]);
                        fns.push(def);
                    }
                    Ok(_) => drop(self.refused.insert(full, "a value in a box doesn't have it".into())),
                    Err(why) => drop(self.refused.insert(full, why)),
                }
            }
        }

        if let Some(t) = self.crates.types.get_mut(&p.name) {
            t.display = display;
        }

        let span = self.span.clone();
        self.items.push(Stmt::Struct(StructDef {
            name: p.name.clone(),
            generics: generics.clone(),
            fields: vec![],
            deriving: if display { vec!["Display".into()] } else { vec![] },
            attributes: vec![],
            is_distinct: false,
            is_c: false,
            span: span.clone(),
        }));
        let ty = written_type(&self_ty);
        let items = vec![Stmt::Fns { rec: false, fns }];
        let bounds =
            generics.into_iter().map(|param| Bound { param, traits: vec![], places: vec![], items: vec![] }).collect();
        self.items.push(Stmt::Impl(ImplDef { trait_name: None, ty, bounds, items, span }));
    }

    /// The `Display` that a derive writes.
    fn derived_display(&mut self, of: &str) {
        let twin = RustTy::Twin(Ty::Named(of.to_string(), vec![]));
        let path = Path::Method(twin.clone(), Some((TO_STRING.into(), vec![])), "to_string".into());
        let (def, f) = self.value("fmt", path, RustTy::Text(Text::String));
        let def = FnDef { receiver: Some(Receiver::Ref), unit_param: false, ..def };
        let f = RustFn { params: vec![RustTy::Ref(false, twin.clone().boxed())], is_value: false, ..f };
        self.crates.fns.insert(format!("{of}.fmt"), vec![f]);
        self.items.push(Stmt::Impl(ImplDef {
            trait_name: Some(written_type(&RustTy::Named("Display".into(), vec![]))),
            ty: written_type(&twin),
            bounds: vec![],
            items: vec![Stmt::Fns { rec: false, fns: vec![def] }],
            span: self.span.clone(),
        }));
    }

    /// `Add` of `derive_more` adds two values of a `Copy` struct up, and its `Mul` takes a number.
    fn derived_operator(&mut self, of: &str, tr: &str, members: &HashSet<String>, own: &Own) {
        let twin = RustTy::Twin(Ty::Named(of.to_string(), vec![]));

        let Some((_, key)) = OPERATORS.iter().find(|o| o.0 == tr).filter(|o| members.contains(o.1)) else { return };
        let Some(number) = own.copied.get(of) else { return };
        let changes = tr.ends_with("Assign");
        let left = if changes { RustTy::Ref(true, twin.clone().boxed()) } else { twin.clone() };

        let right = match tr.trim_end_matches("Assign") {
            "Neg" | "Not" => None,
            "Mul" | "Div" | "Rem" | "Shl" | "Shr" => match number {
                Some(n) => Some(RustTy::Prim(n.clone())),
                None => return,
            },
            _ => Some(twin.clone()),
        };

        let version = self.versions.entry((*key).into()).or_default();
        let full = format!("Rust.{key}.{version}");
        *version += 1;
        let path = Path::Method(
            twin.clone(),
            Some((format!("::std::ops::{tr}"), right.iter().cloned().collect())),
            snake_case(tr),
        );
        let ret = if changes { RustTy::Unit } else { twin };
        let params: Vec<RustTy> = [left].into_iter().chain(right).collect();
        let def = self.declaration(&full, &params, &ret);
        let (_, f) = self.value(&full, path, ret);
        self.crates.fns.insert(full, vec![RustFn { params, is_value: false, ..f }]);
        self.items.push(Stmt::Fns { rec: false, fns: vec![def] });
    }

    /// `deriving Rust.strum.EnumIter` gives a type the trait `IntoEnumIterator`. Only the
    /// macro knows that, so it can be each trait of the crate that the program names and
    /// that no other derive is called like. The derive can also be from `strum_macros`.
    fn traits_of_others(&mut self) {
        for (of, derive, span) in std::mem::take(&mut self.traitless) {
            let (from, own) = ends(&derive);

            for t in self.traits.clone() {
                let (krate, short) = ends(&t.name);
                let is_near = krate == from
                    || self.package.as_ref().is_some_and(|p| p.macros_of(krate).iter().any(|m| m == from));
                let is_there = self.derived.iter().any(|(o, p)| *o == of && p.id == t.id && p.docs.name == t.docs.name);

                if is_near && !is_there && (short == own || self.hidden_macros(krate, short).is_empty()) {
                    self.derived.push((of.clone(), Pending { span: span.clone(), ..t }));
                }
            }
        }
    }

    /// What a derive gives a type: the functions of its trait, and of the ones that
    /// needs.
    fn derived_methods(&mut self, of: &str, p: &Pending, members: &HashSet<String>, own: &HashSet<String>) {
        let self_ty = RustTy::Twin(Ty::Named(of.to_string(), vec![]));
        let mut scope = Scope {
            docs: p.docs.clone(),
            self_ty: Some(self_ty.clone()),
            types: HashMap::new(),
            associated: HashMap::new(),
            is_result: false,
            lifetimes: vec![],
            asked: vec![],
        };
        let mut fns = Vec::new();
        let (mut left, mut seen) = (vec![(p.docs.clone(), p.id)], HashSet::new());

        while let Some((docs, id)) = left.pop() {
            let is_std = STD.contains(&docs.name.as_str());
            let is_new = !is_std && seen.insert((docs.name.clone(), id));
            let Some(about) = docs.item(id).map(|i| inner(i).1).filter(|_| is_new) else { continue };

            for b in about.get("bounds").map(|b| b.items()).unwrap_or_default().iter().filter_map(bound) {
                left.extend(b.id.and_then(|id| self.origin(&docs, id).ok()));
            }

            let path = if id == p.id { Some(p.name.clone()) } else { self.trait_path(&docs, id) };
            let Some(path) = path.filter(|_| type_params(about).is_empty()) else { continue };
            scope.docs = docs.clone();
            let items = || ids(about.get("items")).into_iter().filter_map(|id| docs.item(id));

            // `type Iterator: Iterator<Item = Self>`
            for item in items() {
                if let ("assoc_type", about) = inner(item) {
                    let bounds: Vec<&Json> =
                        about.get("bounds").map(|b| b.items()).unwrap_or_default().iter().collect();

                    if let Ok(Some(t @ RustTy::Iter(_))) = self.from_bounds(&bounds, &scope) {
                        scope.associated.insert(name(item).into(), t);
                    }
                }
            }

            for item in items() {
                let n = name(item).to_string();
                let full = format!("{of}.{n}");
                let is_known = own.contains(&full) || self.crates.fns.contains_key(&full);

                if inner(item).0 != "function" || !members.contains(&n) || is_known {
                    continue;
                }

                let path = Path::Method(self_ty.clone(), Some((rust_path(&path), vec![])), n.clone());

                match self.signature(item, &n, path, &scope) {
                    Ok((def, f)) => {
                        self.crates.fns.insert(full, vec![f]);
                        fns.push(def);
                    }
                    Err(why) => drop(self.refused.insert(full, why)),
                }
            }
        }

        if !fns.is_empty() {
            self.items.push(Stmt::Impl(ImplDef {
                trait_name: None,
                ty: written_type(&self_ty),
                bounds: vec![],
                items: vec![Stmt::Fns { rec: false, fns }],
                span: self.span.clone(),
            }));
        }
    }

    /// The path a program names a trait by, if it can.
    fn trait_path(&mut self, docs: &Rc<Docs>, id: Id) -> Option<String> {
        let declared = docs.declared(id)?;

        if !STD.contains(&declared.path[0].as_str()) {
            return self.public_path(docs, id, &declared.path);
        }

        if let Some(known) = self.std_traits.get(&declared.path) {
            return Some(known.clone());
        }

        let origin = if declared.own { docs.clone() } else { self.docs(&declared.path[0]).ok()? };
        let own_id = if declared.own { Some(id) } else { origin.find(&declared.path) };
        let public = own_id.and_then(|id| self.path_in_std(&origin, id, &declared.path));
        // An unstable one isn't in the docs that Nozomi keeps, but a message can name it.
        let public = public.unwrap_or(format!("std::{}::{}", declared.path[1], declared.path.last()?));
        self.std_traits.insert(declared.path.clone(), public.clone());
        Some(public)
    }

    /// Where a program finds an item of Rust's library: `alloc::rc::Rc` is `std::rc::Rc`, and
    /// `core::str::traits::FromStr` is `std::str::FromStr`.
    fn path_in_std(&self, origin: &Docs, id: Id, declared: &[String]) -> Option<String> {
        let public = origin.public(id).and_then(|p| p.split_once("::")).map(|p| format!("std::{}", p.1));
        public.or_else(|| self.docs.get("std")?.as_ref().ok()?.reexport(declared).map(String::from))
    }

    /// The type that a list of bounds comes down to: a function, a list, text
    /// or a range. `None` when any type with those traits will do.
    fn from_bounds(&mut self, bounds: &[&Json], scope: &Scope) -> Result<Option<RustTy>, Refused> {
        for (asked, b) in bounds.iter().filter_map(|b| Some((b, bound(b)?))) {
            let brackets = b.args.and_then(|a| a.get("angle_bracketed"));
            let first = |s: &mut Self| -> Option<RustTy> {
                let t = brackets?.get("args")?.items().iter().find_map(|a| a.get("type"))?;
                s.ty(t, scope).ok()
            };

            match b.trait_.as_str() {
                "Fn" | "FnMut" | "FnOnce" | "AsyncFn" | "AsyncFnMut" | "AsyncFnOnce" => {
                    let Some(shape) = b.args.and_then(|a| a.get("parenthesized")) else { continue };
                    let inputs = shape.get("inputs").map(|i| i.items()).unwrap_or_default();
                    let ps = inputs.iter().map(|t| self.ty(t, scope)).collect::<Result<_, _>>()?;

                    let ret = match shape.has("output") {
                        Some(t) => self.ty(t, scope)?,
                        None => RustTy::Unit,
                    };

                    let called = Called {
                        changes: !b.trait_.ends_with("Fn"),
                        once: b.trait_.ends_with("FnOnce"),
                        is_kept: !scope.is_result && is_static(bounds),
                        is_awaited: false,
                        is_task: false,
                        is_async_fn: b.trait_.starts_with("Async"),
                        is_for_one: scope.is_result && takes_one_lifetime(asked, inputs),
                        // The future of an `AsyncFn` has the borrow.
                        is_brief: !b.trait_.starts_with("Async") && is_brief(inputs, shape.has("output")),
                        is_plain: false,
                        is_for_one_thread: false,
                    };
                    return Ok(Some(RustTy::Fn(ps, ret.boxed(), called)));
                }
                "IntoIterator" | "Iterator" | "DoubleEndedIterator" | "ExactSizeIterator" => {
                    let constraints =
                        brackets.and_then(|a| a.get("constraints")).map(|c| c.items()).unwrap_or_default();
                    let item = constraints
                        .iter()
                        .find(|c| c.get("name").and_then(Json::str) == Some("Item"))
                        .and_then(|c| c.get("binding")?.get("equality")?.get("type"));
                    if let Some(item) = item {
                        return Ok(Some(RustTy::Iter(self.ty(item, scope)?.boxed())));
                    }
                }
                "AsRef" => {
                    if let Some(t @ RustTy::Text(_)) = first(self) {
                        return Ok(Some(match scope.is_result {
                            true => RustTy::Impl(RustTy::Ref(false, t.boxed()).boxed()),
                            false => RustTy::Ref(false, RustTy::Text(Text::Str).boxed()),
                        }));
                    }
                }
                "Into" => {
                    if let Some(t @ RustTy::Text(_)) = first(self) {
                        return Ok(Some(match scope.is_result {
                            true => RustTy::Impl(t.boxed()),
                            false => RustTy::Text(Text::String),
                        }));
                    }
                }
                name => {
                    // Rust's own `RangeBounds` is there for a pair of ends too.
                    if name == "RangeBounds" || b.id.is_some_and(|id| only_ranges(&scope.docs, id)) {
                        // `T: IndexRange` can leave out the `usize` of an `IndexRange<T = usize>`.
                        if let Some(t) = first(self).or_else(|| self.default_arg(&scope.docs, b.id?)) {
                            return Ok(Some(RustTy::AnyRange(t.boxed())));
                        }
                    }
                }
            }
        }

        Ok(None)
    }

    // ------------------------------------------------------------- functions

    fn function(&mut self, docs: &Rc<Docs>, id: Id, full: &str, path: &str) -> Result<(), Refused> {
        let (origin, id) = self.origin(docs, id)?;
        let item = origin.item(id).ok_or("rustdoc doesn't describe it")?;
        let scope = Scope {
            docs: origin.clone(),
            self_ty: None,
            types: HashMap::new(),
            associated: HashMap::new(),
            is_result: false,
            lifetimes: vec![],
            asked: vec![],
        };
        let (def, f) = self.signature(item, full, Path::Free(rust_path(&path)), &scope)?;
        let first = f.params.len();
        let mut all = vec![(def, f)];

        // For `(tag " x ") text`, where the result says what the `I` of `tag` is.
        if let Some(item) = called_twice(item) {
            let path = Path::Twice(rust_path(&path), first);
            all.extend(self.signature(&item, &twice_name(full), path, &scope).ok());
        }

        for (def, f) in all {
            self.crates.fns.insert(def.name.clone(), vec![f]);
            self.items.push(Stmt::Fns { rec: false, fns: vec![def] });
        }

        Ok(())
    }

    /// The crate an item is from: others can show it too.
    fn origin(&mut self, docs: &Rc<Docs>, id: Id) -> Result<(Rc<Docs>, Id), Refused> {
        let declared = docs.declared(id).ok_or("rustdoc doesn't describe it")?;

        if declared.own {
            return Ok((docs.clone(), id));
        }

        let origin = self.docs(&declared.path[0])?;
        let own_id = origin.find(&declared.path).ok_or("rustdoc doesn't describe it")?;
        Ok((origin, own_id))
    }

    fn constant(&mut self, docs: &Rc<Docs>, id: Id, full: &str, path: &str) -> Result<(), Refused> {
        let (docs, id) = self.origin(docs, id)?;
        let (kind, data) = inner(docs.item(id).ok_or("rustdoc doesn't describe it")?);

        if data.get("is_mutable").is_some_and(Json::is_true) {
            return Err("any thread may change it".into());
        }

        let scope = Scope {
            docs: docs.clone(),
            self_ty: None,
            types: HashMap::new(),
            associated: HashMap::new(),
            is_result: false,
            lifetimes: vec![],
            asked: vec![],
        };
        let mut t = self.ty(data.get("type").ok_or("a type is unknown")?, &scope)?;
        let mut path = rust_path(&path);

        if kind == "static" && !t.holds_borrow() {
            // Everyone shares it.
            t = RustTy::Ref(false, t.boxed());
            path = format!("&{path}");
        }

        let (mut def, f) = self.value(full, Path::Free(path), t);
        def.is_const = kind == "constant";
        self.crates.fns.insert(full.into(), vec![f]);
        self.items.push(Stmt::Fns { rec: false, fns: vec![def] });
        Ok(())
    }

    /// A constant is a function without parameters to the checker.
    fn value(&self, name: &str, path: Path, ret: RustTy) -> (FnDef, RustFn) {
        let def = self.declaration(name, &[], &ret);
        (
            def,
            RustFn {
                path,
                params: vec![],
                ret,
                generics: vec![],
                brackets: vec![],
                is_unsafe: false,
                is_async: false,
                is_value: true,
                is_constant: false,
                lends: vec![],
                keeps: vec![],
                to_threads: vec![],
                walks: vec![],
                boxed: vec![],
                lends_inside: vec![],
                lends_after_await: vec![],
                is_static: false,
                keeps_thread: false,
                asks: vec![],
                same: vec![],
                told: Told::default(),
            },
        )
    }

    fn declaration(&self, name: &str, params: &[RustTy], ret: &RustTy) -> FnDef {
        FnDef {
            is_unsafe: false,
            is_async: false,
            name: name.into(),
            generics: vec![],
            receiver: None,
            unit_param: params.is_empty(),
            params: params.iter().enumerate().map(|(i, t)| self.param(format!("x{i}"), t)).collect(),
            ret: Some(written_type(ret)),
            body: no_body(),
            span: self.span.clone(),
            bounds: vec![],
            listed_self: None,
            is_ignorable: false,
            walks: vec![],
            docs: vec![],
            is_c: false,
            is_const: false,
        }
    }

    /// `struct Meters(pub f64)` has a function `Meters`.
    fn constructor(&mut self, docs: &Rc<Docs>, id: Id, name: &str) {
        if self.crates.fns.contains_key(name) {
            return;
        }

        let Ok((docs, id)) = self.origin(docs, id) else { return };
        let Some(item) = docs.item(id).filter(|i| !is_non_exhaustive(i)) else { return };
        let data = inner(item).1;
        let generics: Vec<String> = type_params(data).into_iter().filter(|g| !g.1).map(|g| g.0).collect();
        let types: HashMap<_, _> = generics.iter().map(|g| (g.clone(), RustTy::Param(g.clone()))).collect();
        let ret = RustTy::Named(name.into(), generics.iter().map(|g| types[g].clone()).collect());
        let path = Path::Free(self.crates.types[name].path.clone());

        let (def, f) = match data.get("kind") {
            Some(k) if k.str() == Some("unit") => {
                let (mut def, mut f) = self.value(name, path, ret);
                f.generics = generics.iter().cloned().map(owned_generic).collect();
                def.generics = generics;
                def.is_const = true;
                (def, f)
            }
            Some(k) => {
                let Some(parts) = k.get("tuple") else { return };
                let scope = Scope {
                    docs: docs.clone(),
                    self_ty: None,
                    types,
                    associated: HashMap::new(),
                    is_result: false,
                    lifetimes: vec![],
                    asked: vec![],
                };
                let part = |s: &mut Self, p: &Json| s.ty(inner(docs.item(super::docs::id(p)?)?).1, &scope).ok();
                let params: Option<Vec<RustTy>> = parts.items().iter().map(|p| part(self, p)).collect();
                let Some(params) = params else { return };
                let mut def = self.declaration(name, &params, &ret);
                def.is_const = true;
                def.generics = generics.clone();
                let generics = generics.into_iter().map(owned_generic).collect();
                let lends = (0..params.len()).map(|i| (i, false)).collect();
                let f = RustFn {
                    path,
                    params,
                    ret,
                    generics,
                    brackets: vec![],
                    is_unsafe: false,
                    is_async: false,
                    is_value: false,
                    is_constant: false,
                    lends,
                    keeps: vec![],
                    to_threads: vec![],
                    walks: vec![],
                    boxed: vec![],
                    lends_inside: vec![],
                    lends_after_await: vec![],
                    is_static: false,
                    keeps_thread: false,
                    asks: vec![],
                    same: vec![],
                    told: Told::default(),
                };
                (def, f)
            }
            None => return,
        };

        self.crates.fns.insert(name.into(), vec![f]);
        self.items.push(Stmt::Fns { rec: false, fns: vec![def] });
    }

    /// The type that a `type` line gives another name.
    /// The parameters that a use of this alias writes: `T` in
    /// `type Result<T, E = Error> = …`.
    fn alias_params(&mut self, docs: &Rc<Docs>, id: Id) -> Vec<String> {
        let Ok((docs, id)) = self.origin(docs, id) else { return vec![] };
        let Some(item) = docs.item(id) else { return vec![] };
        type_params(inner(item).1).into_iter().filter(|p| !p.1).map(|p| p.0).collect()
    }

    fn alias(&mut self, docs: &Rc<Docs>, id: Id) -> Result<RustTy, Refused> {
        let (docs, id) = self.origin(docs, id)?;
        let data = inner(docs.item(id).ok_or("rustdoc doesn't describe it")?).1;
        let params = type_params(data).into_iter().filter(|p| !p.1).map(|p| RustTy::Param(p.0)).collect();
        self.meaning(&docs, data, params)
    }

    /// An alias in front of a function, as in `Request.get`: what `type Request<T = Body>` says
    /// about its `T` doesn't count there.
    fn open_alias(&mut self, docs: &Rc<Docs>, id: Id) -> Option<(Vec<String>, Type)> {
        let (docs, id) = self.origin(docs, id).ok()?;
        let data = inner(docs.item(id)?).1;
        let params = type_params(data);

        if !params.iter().any(|p| p.1) || has_number(data) {
            return None;
        }

        let params: Vec<String> = params.into_iter().map(|p| p.0).collect();
        let t = self.meaning(&docs, data, params.iter().cloned().map(RustTy::Param).collect()).ok()?;
        Some((params, written_type(&t)))
    }

    /// What an alias stands for with these arguments.
    fn meaning(&mut self, docs: &Rc<Docs>, alias: &Json, args: Vec<RustTy>) -> Result<RustTy, Refused> {
        let scope = self.with_defaults(docs, alias, args, None)?.1;
        self.ty(alias.get("type").ok_or("a type is unknown")?, &scope)
    }

    /// What the first parameter of a trait is if nobody says it.
    fn default_arg(&mut self, docs: &Rc<Docs>, tr: Id) -> Option<RustTy> {
        let (docs, id) = self.origin(docs, tr).ok()?;
        let (all, _) = self.with_defaults(&docs, inner(docs.item(id)?).1, vec![], None).ok()?;
        all.into_iter().next()
    }

    /// All arguments of an alias or a trait, with the defaults of those that
    /// aren't given, and a scope that knows them by name.
    fn with_defaults(
        &mut self,
        docs: &Rc<Docs>,
        about: &Json,
        args: Vec<RustTy>,
        self_ty: Option<RustTy>,
    ) -> Result<(Vec<RustTy>, Scope), Refused> {
        let mut scope = Scope {
            docs: docs.clone(),
            self_ty,
            types: HashMap::new(),
            associated: HashMap::new(),
            is_result: false,
            lifetimes: vec![],
            asked: vec![],
        };
        let mut args = args.into_iter();
        let mut all = Vec::new();

        for p in about.get("generics").and_then(|g| g.get("params")).map(|p| p.items()).unwrap_or_default() {
            let kind = p.get("kind").ok_or("a type is unknown")?;

            if kind.has("lifetime").is_some() {
                continue;
            }

            let default_ty = kind.get("type").and_then(|t| t.has("default"));
            let default_const = kind.get("const").and_then(|c| c.has("default")).and_then(Json::str);

            let arg = match (args.next(), default_ty, default_const) {
                (Some(t), _, _) => t,
                (None, Some(default), _) => self.ty(default, &scope)?,
                (None, None, Some(n)) if n.parse::<u128>().is_ok() => RustTy::Number(n.into()),
                (None, None, _) => return Err("a type is unknown".into()),
            };

            all.push(arg.clone());
            scope.types.insert(name(p).to_string(), arg);
        }

        Ok((all, scope))
    }

    // A fixed-capacity string may have a size rustdoc hides. Copy its text
    // while the result is alive, without naming the type or guessing the size.
    fn derefs_to_str(&mut self, t: &Json, docs: &Rc<Docs>) -> bool {
        let Some(ty) = t.get("resolved_path").and_then(|p| p.get("id")).and_then(id) else { return false };
        let Ok((docs, ty)) = self.origin(docs, ty) else { return false };
        let Some(item) = docs.item(ty) else { return false };
        let data = inner(item).1;

        if lifetimes(data) != 0 || !numbers_in(data).contains(&true) {
            return false;
        }

        for imp in ids(data.get("impls")).into_iter().filter_map(|i| docs.item(i)) {
            let imp = inner(imp).1;
            let tr = imp.has("trait").and_then(|t| t.get("id")).and_then(id).and_then(|i| docs.declared(i));

            if !is_for_the_type(imp, ty) || !tr.is_some_and(|t| t.path == ["core", "ops", "deref", "Deref"]) {
                continue;
            }

            for item in ids(imp.get("items")).into_iter().filter_map(|i| docs.item(i)) {
                if name(item) == "Target"
                    && inner(item).1.get("type").and_then(|t| t.get("primitive")).and_then(Json::str) == Some("str")
                {
                    return true;
                }
            }
        }

        false
    }

    /// The type parameters that are only the futures of functions for other threads, and what these
    /// give: the `Fut` of
    /// `fn on_upgrade<F: FnOnce(Socket) -> Fut + Send, Fut: Future<Output = ()>>(self, f: F)`.
    fn futures_of_functions(
        &mut self,
        open: &[(String, Vec<&Json>)],
        sig: &Json,
        scope: &Scope,
    ) -> Result<Vec<(String, RustTy)>, Refused> {
        let mut found = Vec::new();

        for (own, bounds) in open {
            let gives_it = |b: &&Json| {
                let gives = bound(b).and_then(|b| b.args?.get("parenthesized")?.has("output")?.get("generic")?.str());
                gives == Some(own)
            };
            let Some((_, of_function)) = open.iter().find(|o| o.1.iter().any(gives_it)) else { continue };
            // The `Then<Self, Fut, F>` that a function gives back needs its name.
            let is_named = sig.any(&|t| t.get("generic").and_then(Json::str) == Some(own));
            let goes_away = [bounds, of_function].iter().any(|b| goes_away(b));

            if let Some(t) = self.awaited_of(bounds, scope)?.filter(|_| goes_away && !is_named) {
                found.push((own.clone(), t));
            }
        }

        Ok(found)
    }

    /// What a future gives: `impl Future<Output = T>`, or one in a box, with or without a
    /// name of its own, such as `BoxFuture<T>`.
    fn awaited(&mut self, t: &Json, scope: &Scope) -> Result<Option<RustTy>, Refused> {
        let bounds = match t.only() {
            Some(("impl_trait", bounds)) => bounds.items(),
            Some(("dyn_trait", object)) => object.get("traits").map(|t| t.items()).unwrap_or_default(),
            Some(("resolved_path", path)) => return self.awaited_in(path, scope),
            _ => &[],
        };
        self.awaited_of(&bounds.iter().collect::<Vec<_>>(), scope)
    }
    fn awaited_of(&mut self, bounds: &[&Json], scope: &Scope) -> Result<Option<RustTy>, Refused> {
        let mut bounds = bounds.iter().filter_map(|b| bound(b));
        let Some(future) = bounds.find(|b| b.trait_ == "Future") else { return Ok(None) };
        let all = future.args.and_then(|a| a.get("angle_bracketed")?.get("constraints"));
        let output = all.and_then(|all| all.items().iter().find(|c| name(c) == "Output"));
        let output = output.and_then(|c| c.get("binding")?.get("equality")?.get("type"));
        output.map(|t| self.ty(t, scope)).transpose()
    }
    fn awaited_in(&mut self, path: &Json, scope: &Scope) -> Result<Option<RustTy>, Refused> {
        let of = path.get("id").and_then(id).ok_or("a type is unknown")?;
        let declared = scope.docs.declared(of).ok_or("rustdoc doesn't describe one of its types")?;

        if declared.kind == "type_alias" {
            // What is wrong with it is said where the type itself is looked at.
            let Ok(args) = self.args(path, scope) else { return Ok(None) };
            let Ok((docs, of)) = self.origin(&scope.docs, of) else { return Ok(None) };
            let Some(alias) = docs.item(of).map(|item| inner(item).1) else { return Ok(None) };
            let Ok((_, scope)) = self.with_defaults(&docs, alias, args, None) else { return Ok(None) };
            return alias.get("type").map_or(Ok(None), |t| self.awaited(t, &scope));
        }

        if !["Pin", "Box"].iter().any(|n| declared.path.last().is_some_and(|last| last == n)) {
            return Ok(self.awaited_unnamed(path, of, scope));
        }

        only_type_arg(path.has("args")).map_or(Ok(None), |t| self.awaited(t, scope))
    }
    /// What `await` gives for a future that only its crate can name, as in the
    /// `fn read(&mut self, …) -> Read<'_, Self>` of `tokio`.
    fn awaited_unnamed(&mut self, path: &Json, of: Id, scope: &Scope) -> Option<RustTy> {
        let declared = scope.docs.declared(of)?;

        if declared.kind != "struct" || STD.contains(&declared.path[0].as_str()) {
            return None;
        }

        let (docs, own_id) = self.origin(&scope.docs, of).ok()?;
        let imp = future_impl(&docs, own_id, inner(docs.item(own_id)?).1)?;

        if self.public_path(&scope.docs, of, &declared.path).is_some() {
            return None;
        }

        // The impl has its own names for the parameters, if there are any.
        let own = imp.get("for")?.get("resolved_path")?.get("args").and_then(|a| a.get("angle_bracketed")?.get("args"));
        let own = own.map(|a| a.items()).unwrap_or_default().iter().filter(|a| a.get("lifetime").is_none());
        let given = self.args(path, scope).ok()?;
        let named = |(a, given): (&Json, RustTy)| Some((a.get("type")?.get("generic")?.str()?.to_string(), given));
        let types = own.zip(given).filter_map(named).collect();
        let gives = Scope { docs: docs.clone(), types, ..scope.clone() };
        let output = ids(imp.get("items")).into_iter().filter_map(|id| docs.item(id)).find(|i| name(i) == "Output")?;
        self.ty(inner(output).1.get("type")?, &gives).ok()
    }

    fn signature(&mut self, item: &Json, name: &str, path: Path, scope: &Scope) -> Result<(FnDef, RustFn), Refused> {
        let (_, data) = inner(item);
        let header = |key: &str| data.get("header").and_then(|h| h.get(key)).is_some_and(Json::is_true);

        let sig = data.get("sig").ok_or("its signature is unknown")?;
        let inputs = sig.get("inputs").map(|i| i.items()).unwrap_or_default();
        if let Some(unsaid) = unsaid_type(data, sig) {
            return Err(format!("nothing in a call says which type its `{unsaid}` is"));
        }

        let mut scope = scope.clone();
        let mut generics = Vec::new();
        let all = data.get("generics");
        let listed = all.and_then(|g| g.get("params")).map(|p| p.items()).unwrap_or_default();
        let is_number = |n: &str| {
            listed.iter().any(|p| super::docs::name(p) == n && p.get("kind").is_some_and(|k| k.get("const").is_some()))
        };
        // Later parameters may name earlier ones, and the other way around:
        // the plain ones are known first.
        let mut open = bounds_of(data);

        for (own, bounds) in &open {
            let t = match items_of(own, bounds, data) {
                // `J: IntoIterator`: what is in it is the parameter.
                Some(items) => RustTy::Iter(RustTy::Param(items).boxed()),
                None => RustTy::Param(own.clone()),
            };
            scope.types.insert(own.clone(), t);
        }

        for (own, bounds) in &open {
            if let Some(t) = self.from_bounds(bounds, &scope)? {
                scope.types.insert(own.clone(), t);
            }
        }

        let futures = self.futures_of_functions(&open, sig, &scope)?;

        // Once more, for the ones that named each other.
        for (own, bounds) in &open {
            match self.from_bounds(bounds, &scope)? {
                Some(RustTy::Fn(ps, ret, called)) => {
                    let gives = futures.iter().find(|f| *ret == RustTy::Param(f.0.clone()));
                    let t = match gives {
                        Some((_, t)) => RustTy::Fn(ps, t.clone().boxed(), Called { is_awaited: true, ..called }),
                        None => RustTy::Fn(ps, ret, called),
                    };
                    scope.types.insert(own.clone(), t);
                }
                Some(t) => drop(scope.types.insert(own.clone(), t)),
                None if futures.iter().any(|f| f.0 == *own) => {}
                None => generics.push(items_of(own, bounds, data).unwrap_or_else(|| own.clone())),
            }
        }

        self.read_asked(data, &mut scope);

        let items =
            open.iter().filter_map(|(own, bounds)| Some((items_of(own, bounds, data)?, bounds_of_items(own, data))));
        let items: Vec<_> = items.collect();
        open.extend(items);

        let mut receiver = None;
        let mut params = Vec::new();
        let mut texts = HashMap::new();
        // The trait of each `&dyn Trait`.
        let mut objects = Vec::new();
        self.usual.clear();
        self.usual_functions.clear();

        for (i, input) in inputs.iter().enumerate() {
            let [pname, t] = input.items() else { return Err("its signature is unknown".into()) };
            let pname = pname.str().unwrap_or("");

            let written = t;

            // `impl Trait` that isn't one of the known shapes is one more
            // type parameter, and so is the one in a `&mut impl Trait`.
            let lent = t.get("borrowed_ref").map(|r| (r, r.get("is_mutable").is_some_and(Json::is_true)));
            let bounds = lent.map_or(Some(t), |r| r.0.get("type")).and_then(|t| t.get("impl_trait"));
            let bounds: Option<Vec<&Json>> = bounds.map(|b| b.items().iter().collect());

            let t = match bounds {
                Some(bounds) if self.from_bounds(&bounds, &scope)?.is_none() => {
                    let own = format!("Any{i}");
                    generics.push(own.clone());
                    open.push((own.clone(), bounds));
                    let own = RustTy::Param(own);

                    match lent {
                        Some((_, mutable)) => RustTy::Ref(mutable, own.boxed()),
                        None => own,
                    }
                }
                // Any value will do for a `&dyn Trait` too.
                _ => match (self.ty(t, &scope), dyn_param(t)) {
                    (t, Some((around, text)))
                        if !self.is_called_by_rust
                            && t.as_ref()
                                .map_or(true, |t| t.is_object() || t.parts().iter().any(|t| t.is_unboxed())) =>
                    {
                        let own = format!("Any{i}");
                        generics.push(own.clone());
                        texts.insert(own.clone(), text);
                        objects.extend(dyn_traits(written).map(|t| (own.clone(), t)));
                        around(RustTy::Param(own).boxed())
                    }
                    (t, _) => t?,
                },
            };

            if i == 0 && pname == "self" {
                receiver = Some(match &t {
                    RustTy::Ref(true, _) => Receiver::RefMut,
                    RustTy::Ref(false, _) => Receiver::Ref,
                    t if Some(t) == scope.self_ty.as_ref() => Receiver::Value,
                    _ => return Err("its `self` is in a box".into()),
                });
            }

            params.push((pname.to_string(), t));
        }

        scope.is_result = true;

        let mut is_async = header("is_async");
        let awaited = match sig.has("output").filter(|_| !is_async) {
            Some(t) => self.awaited(t, &scope)?,
            None => None,
        };
        is_async |= awaited.is_some();

        if is_async && self.is_called_by_rust {
            return Err("it is `async`".into());
        }

        let around = bounds_of(data);
        let of_impl = match sig.has("output") {
            // The methods of traits aren't `pub`.
            Some(to) => {
                let is_in_trait = item.get("visibility").and_then(Json::str) == Some("default");
                let takes_lifetimes = is_in_trait || self.is_newer(&scope.docs.name);
                kept_in_impl(&inputs, to, &scope.lifetimes, takes_lifetimes)
            }
            None => vec![],
        };
        self.keeps_in_impl = !of_impl.is_empty();
        let ret = match (awaited, sig.has("output")) {
            (Some(t), _) => Ok(t),
            (None, Some(t)) => match self.ty(t, &scope) {
                Err(_) if self.derefs_to_str(t, &scope.docs) => Ok(RustTy::Text(Text::Str)),
                result => result,
            },
            (None, None) => Ok(RustTy::Unit),
        };
        self.keeps_in_impl = false;
        let ret = ret?;

        // `Either<L, R>` leads to what its `L` does. Most have a part that leads to nothing.
        let is_target = |t: &RustTy| matches!(t, RustTy::Assoc(family, _) if family == super::TARGET);

        if matches!(name, "deref" | "deref_mut") && ret.any(&is_target) {
            return Err("it leads to something only if its parts do".into());
        }

        // `fn union<S2>(&self, other: &Set<T, S2>) -> Union<T, S2>`, where the `S2` of the
        // other set is left out.
        let usual = std::mem::take(&mut self.usual);
        let ret = ret.with(&usual);
        params.iter_mut().for_each(|(_, t)| *t = t.with(&usual));

        for usual in std::mem::take(&mut self.usual_functions) {
            params.iter_mut().filter(|p| is_as_plain(&p.1, &usual)).for_each(|p| p.1 = usual.clone());
        }

        for (own, bounds) in &open {
            if bounds.iter().filter_map(|b| bound(b)).any(|b| self.takes_no_str(&scope.docs, &b, false)) {
                texts.entry(own.clone()).or_insert(TextAs::Owned);
            }
        }

        // The type of an iterator around a callback or another iterator can't be named, but its items can.
        let ret = self.without_callbacks(&ret);
        let text = |own: &String| {
            let bounds = open.iter().find(|o| o.0 == *own).map(|o| o.1.as_slice()).unwrap_or_default();
            texts.get(own).copied().unwrap_or_else(|| text_as(own, bounds, params.iter().map(|p| &p.1), &ret))
        };
        // In `where Uri: TryFrom<T>`, T needs a Rust representation too.
        let predicates = all.and_then(|g| g.get("where_predicates")).map(|p| borrows(p, &[])).unwrap_or_default();
        let mut shaped = Vec::new();

        for n in &generics {
            let bounds = open.iter().find(|o| o.0 == *n).map(|o| o.1.as_slice()).unwrap_or_default();
            let shape = bounds.iter().filter_map(|b| bound(b)).find_map(|b| {
                let function = self.function_for(&scope.docs, n, &b, &scope)?;
                let like = self.like(&b, &scope, function.clone());
                Some((function, like))
            });
            let (mut function, mut like) = shape.map_or((None, None), |(function, like)| (Some(function), like));
            let mut of_any_length =
                bounds.iter().filter_map(|b| bound(b)).find_map(|b| self.of_any_length(&scope.docs, &b));

            if let Some(called) = &mut of_any_length {
                called.is_kept |= is_static(bounds);
                (function, like) = (None, None);
            }

            if function.is_none() {
                like = bounds.iter().filter_map(|b| bound(b)).find_map(|b| self.like_parts(&b, &scope));
            }

            let made_of = bounds.iter().filter_map(|b| self.args_in(bound(b)?.args, &scope).ok()).flatten();
            let made_of = made_of.filter_map(|t| if let RustTy::Param(name) = t { Some(name) } else { None }).collect();

            // `F: Filter + 'static` is a function that stays, as in `F: Fn() + 'static`.
            if let Some(RustTy::Fn(_, _, called)) = &mut function {
                called.is_kept |= is_static(bounds);
            }

            let is_awaited =
                bounds.iter().any(|b| bound(b).and_then(|b| b.id).is_some_and(|tr| self.is_awaited(&scope.docs, tr)));
            let bounds: Vec<_> = bounds.iter().filter(|b| bound(b).is_none_or(|b| b.trait_ != "Sized")).collect();
            let is_free = bounds.is_empty()
                && !texts.contains_key(n)
                && !is_number(n)
                && !predicates.iter().any(|(p, _)| p.as_ref() == Some(n));
            let is_carried =
                is_free || !texts.contains_key(n) && !is_number(n) && is_only_carried(n, &open, data, &scope.docs);
            let is_array =
                bounds.iter().any(|b| bound(b).and_then(|b| b.id).is_some_and(|b| self.is_for_arrays(&scope.docs, b)));
            let takes_string =
                bounds.iter().filter_map(|b| bound(b)).any(|b| self.is_made_from_string(&scope.docs, &b));
            let is_lent = bounds.iter().filter_map(|b| bound(b)?.id).any(|tr| {
                let path = scope.docs.declared(tr).map(|d| d.path.as_slice()).unwrap_or_default();
                matches!(path, [krate, .., tr] if STD.contains(&krate.as_str()) && ONLY_LENT.contains(&tr.as_str()))
            });
            let is_lent =
                is_lent || bounds.iter().filter_map(|b| bound(b)).any(|b| self.is_made_from_lent_list(&scope.docs, &b));
            shaped.push(Generic {
                name: n.clone(),
                text: text(n),
                is_free,
                is_carried,
                function,
                like,
                made_of,
                is_array,
                takes_string,
                is_lent,
                is_awaited,
                of_any_length,
            });
        }

        let generics = shaped;
        let mut bounds = Vec::new();
        let mut same = Vec::new();

        for g in &generics {
            let asked = open.iter().filter(|o| o.0 == g.name).flat_map(|o| o.1.iter().copied());
            let asked: Vec<&Json> = asked.chain(objects.iter().filter(|o| o.0 == g.name).map(|o| o.1)).collect();
            let mut traits = Vec::new();

            for tr in asked.iter().filter_map(|b| bound(b)?.id) {
                let [alone, inside] = self.integers_for(&scope.docs, tr);

                for (integer, place) in [(alone, "integer"), (inside, "integers")] {
                    let Some(integer) = integer else { continue };
                    let key = format!("{place} {integer}");
                    self.shapes.insert(key.clone(), written_type(&RustTy::Prim(integer)));
                    traits.push(key);
                }
            }

            // `2..5` is a `Range<usize>` for an `Into<Range<usize>>`, and `2` or `None` is one of
            // an `Into<Option<usize>>`.
            for b in asked.iter().filter_map(|b| bound(b)).filter(|b| b.trait_ == "Into") {
                let Some(Ok(made)) = only_type_arg(b.args).map(|t| self.ty(t, &scope)) else { continue };
                let (of, place) = match &made {
                    RustTy::Range(of) => (&**of, "integers"),
                    RustTy::Option(of) => (&**of, "integer"),
                    of => (of, "integer"),
                };

                if let Some(number) = integer_name(of) {
                    let key = format!("{place} {number}");
                    self.shapes.insert(key.clone(), written_type(of));
                    traits.push(key);
                }

                let is_open = |t: &RustTy| matches!(t, RustTy::Param(_) | RustTy::Assoc(..) | RustTy::Fn(..));

                if matches!(made, RustTy::Option(_)) && !of.any(&is_open) {
                    let key = format!("option {}", self.shapes.len());
                    self.shapes.insert(key.clone(), written_type(of));
                    traits.push(key);
                }
            }

            // One with other type parameters in it is in what `related` finds.
            if let Some(t) = g.function.as_ref().filter(|t| !t.any(&|t| matches!(t, RustTy::Param(_)))) {
                let key = format!("function {}", self.shapes.len());
                self.shapes.insert(key.clone(), written_type(t));
                traits.push(key);
            }

            if g.is_awaited {
                let asked = asked.iter().filter_map(|b| bound(b)?.id).find(|tr| self.is_awaited(&scope.docs, *tr));
                traits.extend(asked.and_then(|tr| self.handler(&scope.docs, tr)));
            }

            // A list for one of `is_array` is passed as an array, which can be `Copy`.
            let known = asked.iter().filter_map(|b| bound(b)).filter(|b| !(g.is_array && b.trait_ == "Copy"));
            traits.extend(known.filter_map(|b| self.asked_trait(&scope.docs, &g.name, &b, true)));
            traits.extend(self.asked_of_others(&g.name, data, &scope.docs));

            // `fn tuple_combinations<T: HasCombination<Self>>(self) -> TupleCombinations<Self, T>`
            if ret.mentions(&g.name) && !params.iter().any(|(_, t)| t.mentions(&g.name)) {
                let is_of_crate = |b: &Bounded| {
                    let declared = b.id.and_then(|id| scope.docs.declared(id));
                    declared.is_some_and(|d| !STD.contains(&d.path[0].as_str())) && has_type_args(b, "")
                };
                let said = asked.iter().filter_map(|b| bound(b)).filter(is_of_crate);
                traits.extend(said.map(|b| format!("{SAID}{}", b.trait_)));
            }

            let own_same = self.same_types(&g.name, &asked, data, &scope);
            let mut items = self.related(&g.name, &asked, data, &scope);
            items.extend(own_same.iter().map(same_as));
            same.extend(own_same);

            if g.is_awaited {
                items.extend(asked.iter().filter_map(|b| self.state_of_handler(&bound(b)?, &scope)));
            }

            if let Some(like) = &g.like {
                items.push(asked_like(like));
            }

            if !traits.is_empty() || !items.is_empty() {
                bounds.push(Bound { param: g.name.clone(), traits, places: vec![], items });
            }
        }

        let written = params[receiver.is_some() as usize..]
            .iter()
            .enumerate()
            .map(|(i, (name, t))| {
                self.param(if name.is_empty() || name == "_" { format!("x{i}") } else { name.clone() }, t)
            })
            .collect::<Vec<_>>();
        let only_of_one: Vec<String> = generics.iter().filter_map(|g| g.function.as_ref()).flat_map(of_one).collect();
        let mut def = FnDef {
            is_unsafe: header("is_unsafe"),
            is_const: header("is_const"),
            is_async,
            name: name.into(),
            generics: generics.iter().map(|g| g.name.clone()).chain(only_of_one).collect(),
            receiver,
            unit_param: written.is_empty() && receiver.is_none(),
            params: written,
            ret: Some(written_type(&ret)),
            body: no_body(),
            span: self.span.clone(),
            bounds,
            listed_self: None,
            is_ignorable: false,
            walks: vec![],
            docs: vec![],
            is_c: false,
        };
        let params: Vec<RustTy> = params.into_iter().map(|p| p.1).collect();

        if let Some(name) = params.iter().chain([&ret]).find_map(hidden_in) {
            return Err(is_private(&name).into());
        }

        let is_unsafe = def.is_unsafe;
        // What is in a list for a `T: IntoIterator` where `T::Item: Into<Cell<'a>>` can be kept too.
        let mut with_items = around.clone();
        with_items.iter_mut().for_each(|(own, bounds)| bounds.extend(bounds_of_items(own, data)));
        let to = sig.has("output");
        let of_self = asked_where(data, "Self");
        with_items.extend(longer_lifetimes(data));
        with_items.extend(bounds_of_others(data));
        let all = to.map(|to| lends(&inputs, to, &scope.lifetimes, &with_items, &of_self)).unwrap_or_default();
        let lends_inside = all.iter().filter(|l| l.1).map(|l| l.0).collect();
        let mut lends: Vec<_> = all.into_iter().map(|l| l.0).collect();
        let mut lends_after_await = vec![];

        if is_async {
            lends_after_await.extend(&lends);

            // An `impl Shape` that comes out of the future can hold as much as the future. But the
            // `impl Future` of a function that isn't an `async fn` says what comes out of it.
            if header("is_async") || to.is_some_and(has_impl_inside) {
                lends_after_await.extend(&of_impl);
            }
        }

        lends.extend(of_impl);
        lends.sort_unstable();
        lends.dedup();

        if is_async {
            // The future holds all that the function gets.
            lends.extend((0..params.len()).map(|i| (i, false)));
            lends.sort_unstable();
            lends.dedup();
        }

        let fixes = |i: usize| match &params[i] {
            RustTy::Ref(false, t) => {
                matches!(&**t, RustTy::Named(n, _) if self.crates.types.get(n).is_some_and(|t| t.fixes_borrows))
            }
            _ => false,
        };
        let keeps = keeps(&inputs, &scope.lifetimes, &with_items, fixes);
        let of_objects: Vec<_> = objects.iter().map(|(own, b)| (own.clone(), vec![*b])).collect();
        let asks = [open.as_slice(), &of_objects, &bounds_of_others(data)].concat();
        let mut asks = self.asks(&asks, &scope);
        asks.extend(self.lent_in_traits(data, &scope.docs));
        let to_threads = to_threads(&inputs, &around, &scope.docs);
        let is_value = false;
        let mut f = RustFn {
            path,
            params,
            ret,
            generics,
            brackets: bounds_of(data).into_iter().map(|b| RustTy::Param(b.0)).collect(),
            is_unsafe,
            is_async,
            is_value,
            is_constant: false,
            lends,
            lends_inside,
            lends_after_await,
            keeps,
            to_threads,
            walks: vec![],
            boxed: vec![],
            is_static: inputs.last().is_some_and(is_static_text),
            keeps_thread: false,
            asks,
            same,
            told: told(data),
        };

        if !self.is_called_by_rust {
            f.walks = walks::walks(&f, inputs, sig, data);
            f.boxed = walks::boxed(&f, inputs, sig, data);
            def.walks = f.walks.iter().map(|w| w.arg - def.receiver.is_some() as usize).collect();

            // `fn odd(numbers: impl Iterator<Item = u32>) -> impl Iterator<Item = u32>`
            if f.ret.any(&|t| matches!(t, RustTy::Iter(_) | RustTy::Impl(_))) {
                f.lends.extend(f.walks.iter().map(|w| (w.arg, false)));
            }
        }

        Ok((def, f))
    }

    /// See `Ask`.
    fn asks(&mut self, bounds: &[(String, Vec<&Json>)], scope: &Scope) -> Vec<(String, Ask)> {
        let mut out = Vec::new();

        for (own, b) in bounds.iter().flat_map(|(own, all)| all.iter().filter_map(move |b| Some((own, bound(b)?)))) {
            let Some(path) = b.id.and_then(|id| scope.docs.declared(id)).map(|d| d.path.clone()) else { continue };
            let is_std = STD.contains(&path[0].as_str());
            let short = path[path.len() - 1].as_str();

            let item = |s: &mut Self| only_type_arg(b.args).and_then(|t| s.ty(t, scope).ok());

            let ask = match (short, b.id) {
                _ if is_std && ASKED_AS_GIVEN.contains(&short) => {
                    ASKED_AS_GIVEN.iter().find(|tr| **tr == short).map(|tr| Ask::Std(tr))
                }
                _ if is_std && WRITTEN.contains(&short) && !has_type_args(&b, own) => {
                    WRITTEN.iter().find(|tr| **tr == short).map(|tr| Ask::Written(tr))
                }
                _ if is_std && path[1] == "io" => {
                    ["BufRead", "Read", "Write"].into_iter().find(|tr| *tr == short).map(Ask::Io)
                }
                ("Extend", _) if is_std => item(self).map(Ask::Extend),
                ("FromIterator", _) if is_std => item(self).map(Ask::Collect),
                ("FromParallelIterator", _) if path[0] == "rayon" => item(self).map(Ask::Collect),
                ("DeserializeOwned", _) if path[0].starts_with("serde") => Some(Ask::Owned),
                (_, Some(id)) if !is_std && !has_type_args(&b, "") => {
                    self.texts_with(&scope.docs, id).map(|texts| Ask::OfText(short.to_string(), texts))
                }
                _ => None,
            };
            out.extend(ask.map(|ask| (own.clone(), ask)));
            out.extend(self.only_values(&scope.docs, &b, own).into_iter().map(|ask| (own.clone(), ask)));
        }

        out
    }

    /// The types of crates that have what `asked` says, while a borrow of one hasn't, and the other
    /// way around. An `impl` for the value and one for its borrow are in the same crate.
    fn only_values(&mut self, docs: &Rc<Docs>, asked: &Bounded, own: &str) -> Vec<Ask> {
        let of = || {
            let is_std = STD.contains(&docs.declared(asked.id?)?.path[0].as_str());

            if is_std && asked.trait_ == "Into" {
                let of = only_type_arg(asked.args)?;
                let of = of.get("resolved_path").filter(|p| !has_types(p.has("args")))?.get("id").and_then(id)?;
                return Some((of, true));
            }

            let is_known = !is_std && (!has_type_args(asked, own) || self.are_types_known(docs, asked));
            Some((asked.id?, false)).filter(|_| is_known)
        };
        let Some((of, is_into)) = of() else { return vec![] };

        let key = (docs.name.clone(), of);

        if !self.only_values.contains_key(&key) {
            let found = self.find_only_values(docs, of, asked, is_into).unwrap_or_default();
            self.only_values.insert(key.clone(), found);
        }

        self.only_values[&key].clone()
    }

    /// `of` is the trait, or the type that is made with an `Into`.
    fn find_only_values(&mut self, docs: &Rc<Docs>, of: Id, asked: &Bounded, is_into: bool) -> Option<Vec<Ask>> {
        let asker = docs;
        let (docs, of) = self.origin(docs, of).ok()?;
        let mut names = HashSet::new();
        let mut is_for_changes = false;
        let mut short = asked.trait_.clone();

        let all: Box<dyn Iterator<Item = &Json>> = if is_into {
            let is_it = move |t: &Json| t.get("resolved_path").and_then(|p| p.get("id")).and_then(id) == Some(of);

            if STD.contains(&docs.name.as_str()) || inner(docs.item(of)?).0 == "type_alias" {
                return None;
            }

            let made = docs.declared(of)?;
            short = format!("Into<{}>", made.path.last()?);
            names.insert(made.path.join("::"));
            Box::new(docs.conversions().filter(move |c| is_it(c.1)).map(|c| c.0))
        } else {
            let all = ids(inner(docs.item(of)?).1.get("implementations")).into_iter();
            Box::new(all.filter_map(|imp| inner(docs.item(imp)?).1.get("for")))
        };

        let mut lent = HashSet::new();

        for of in all {
            match of.only()? {
                // An `impl` for each `T` can be for any of them.
                ("generic", _) => return None,
                ("borrowed_ref", t) if t.get("is_mutable").is_some_and(Json::is_true) => is_for_changes = true,
                ("borrowed_ref", t) => match t.get("type")? {
                    t if t.get("generic").is_some() => return None,
                    t => lent.extend(declared_path(&docs, t)),
                },
                _ => names.extend(declared_path(&docs, of)),
            }
        }

        // The crate of the function can give a trait of another one to its own types.
        if !is_into && asker.name != docs.name {
            let (has, has_lent) = self.types_with_far_trait(asker, docs.declared(of)?, asked.args)?;
            names.extend(has);
            lent.extend(has_lent);
        }

        let only_lent = lent.difference(&names).cloned().collect();
        names.retain(|n| !lent.contains(n) && !STD.iter().any(|of| n.split("::").next() == Some(of)));
        let asks = [Ask::Value(short.clone(), names, is_for_changes), Ask::Lent(short, only_lent)];
        Some(asks.into_iter().filter(|ask| !ask.is_empty()).collect())
    }

    /// The type parameters of a function that are only in the brackets of another type's trait, as in
    /// `where Self: Holds<T>`, with the types that are only lent there.
    fn lent_in_traits(&mut self, data: &Json, docs: &Rc<Docs>) -> Vec<(String, Ask)> {
        let own = type_params(data);
        let bounds: Vec<_> = predicates(data).flat_map(|(_, bounds)| bounds).filter_map(bound).collect();
        let lent = bounds.into_iter().filter_map(|b| {
            let name = only_type_arg(b.args)?.get("generic")?.str()?;
            let (home, tr) = self.origin(docs, b.id?).ok().filter(|_| own.iter().any(|p| p.0 == name))?;

            // Another crate can have more of them.
            if home.name != docs.name {
                return None;
            }

            let impls = ids(inner(home.item(tr)?).1.get("implementations"));

            // `rustdoc` leaves them out where the crate has the trait only for itself.
            if impls.is_empty() {
                return Some((name.to_string(), Ask::Hidden));
            }

            let (mut values, mut lent) = (HashSet::new(), HashSet::new());

            for imp in impls {
                let of = only_type_arg(inner(home.item(imp)?).1.get("trait")?.has("args"))?;

                match of.only()? {
                    ("generic", _) => return None,
                    ("borrowed_ref", t) if t.get("type")?.get("generic").is_some() => return None,
                    ("borrowed_ref", t) => lent.extend(declared_path(&home, t.get("type")?)),
                    _ => values.extend(declared_path(&home, of)),
                }
            }

            lent.retain(|n| !values.contains(n));
            Some((name.to_string(), Ask::Lent(b.trait_, lent))).filter(|(_, ask)| !ask.is_empty())
        });
        lent.collect()
    }

    /// Which of `str`, `&str` and `String` have this trait of a crate, if some have it and
    /// others don't.
    fn texts_with(&mut self, docs: &Rc<Docs>, tr: Id) -> Option<[bool; 3]> {
        let (docs, tr) = self.origin(docs, tr).ok()?;
        let mut found = [false; 3];

        for imp in ids(inner(docs.item(tr)?).1.get("implementations")) {
            let of = inner(docs.item(imp)?).1.get("for")?;
            let is_str = |t: &Json| t.get("primitive").and_then(Json::str) == Some("str");

            match of.only()? {
                // An `impl` for each `T` can be for any of them.
                ("generic", _) => return None,
                ("primitive", _) if is_str(of) => found[0] = true,
                ("borrowed_ref", t) => match t.get("type")? {
                    t if t.get("generic").is_some() => return None,
                    t => found[1] |= is_str(t),
                },
                ("resolved_path", path) => {
                    let path = docs.declared(id(path.get("id")?)?)?;
                    found[2] |= path.path.last().is_some_and(|n| n == "String");
                }
                _ => {}
            }
        }

        (found.contains(&true) && found.contains(&false)).then_some(found)
    }

    /// The name of a trait that a function asks for, if it can be known here which
    /// types don't have it. `own` is the type parameter. `far`: also one of another crate.
    fn asked_trait(&mut self, docs: &Rc<Docs>, own: &str, asked: &Bounded, far: bool) -> Option<String> {
        let id = asked.id?;
        let declared = docs.declared(id)?;

        if STD.contains(&declared.path[0].as_str()) {
            // See `asks`.
            if far && asked.trait_ == "Copy" {
                return None;
            }

            // `T: PartialEq<Q>` compares with another type.
            let is_other = asked.trait_.starts_with("Partial") && has_type_args(asked, own);
            // A crate can write `StdError` for it.
            let is_known = declared.path.last().is_some_and(|n| ASKED_OF_STD.contains(&n.as_str())) && !is_other;

            if !is_known {
                return self.asked_with_type(docs, asked);
            }

            return self.trait_path(docs, id).map(|p| asked_name(&p));
        }

        // The impls of a `From<T>` can be in the crate of the `T`.
        if has_type_args(asked, "") {
            return self.asked_with_known_types(docs, asked).filter(|_| far);
        }

        if !(declared.own || far) {
            return None;
        }

        if is_hidden_error(docs, id) {
            return Some(format!("{ASKED}{}", super::AN_ERROR));
        }

        let (home, id) = self.origin(docs, id).ok()?;
        let name = asked_name(&self.trait_path(&home, id)?);

        if home.declared(id)?.path.last().is_none_or(|own| *own != crate::link::short_name(&name)) {
            self.asked.insert(renamed(&name), vec![]);
        }

        Some(self.answered(name, |s| s.impls_of(&home, id)))
    }

    /// The same for a trait of Rust's library with a type in its brackets, as in
    /// `Into<Text>` and `AsRef<[u8]>`.
    fn asked_with_type(&mut self, docs: &Rc<Docs>, asked: &Bounded) -> Option<String> {
        let of = only_type_arg(asked.args)?;

        if asked.trait_ == "AsRef" && of.get("slice").is_none() {
            let declared = of.get("resolved_path").and_then(|p| docs.declared(p.get("id").and_then(id)?));
            let declared = declared.filter(|d| STD.contains(&d.path[0].as_str())).and_then(|d| d.path.last());
            let text = of.get("primitive").and_then(Json::str).or(declared.map(String::as_str))?;

            if !["str", "Path", "OsStr"].contains(&text) {
                return None;
            }

            let name = asked_name(&format!("std::convert::AsRef<{text}>"));
            return Some(self.answered(name, |_| vec![Having::Type("String".into(), vec![])]));
        }

        if asked.trait_ == "AsRef" {
            let item = of.get("slice")?.get("primitive")?.str()?;
            let list = Having::Type("Vector".into(), vec![Having::Type(item.into(), vec![])]);
            let text = (item == "u8").then(|| Having::Type("String".into(), vec![]));
            let name = asked_name(&format!("std::convert::AsRef<[{item}]>"));
            return Some(self.answered(name, |_| text.into_iter().chain([list]).collect()));
        }

        let path = of.get("resolved_path").filter(|p| !has_types(p.has("args")))?;
        let (home, id) = self.origin(docs, path.get("id").and_then(id)?).ok()?;
        let is_type = matches!(inner(home.item(id)?).0, "struct" | "enum");

        if asked.trait_ != "Into" || !is_type || STD.contains(&home.name.as_str()) {
            return None;
        }

        let shown = self.trait_path(&home, id)?;
        let name = format!("{}<{shown}>", asked_name("std::convert::Into"));
        Some(self.answered(name, |s| s.made_into(&home, id)))
    }

    /// `StandardUniform: Distribution<T>`: what a function asks of a type of its crate for
    /// `own`, the `T`.
    fn asked_of_others(&mut self, own: &str, data: &Json, docs: &Rc<Docs>) -> Vec<String> {
        let mut out = Vec::new();

        for (t, bounds) in predicates(data) {
            let of = t.get("resolved_path").filter(|p| !has_types(p.has("args")));
            let Some(of) = of.and_then(|p| p.get("id")).and_then(id) else { continue };

            for b in bounds.iter().filter_map(bound) {
                let is_own = |t: &Json| t.get("generic").and_then(Json::str) == Some(own);

                if only_type_arg(b.args).is_some_and(is_own) {
                    out.extend(b.id.and_then(|tr| self.asked_of_other(docs, of, tr)));
                }
            }
        }

        out
    }
    fn asked_of_other(&mut self, docs: &Rc<Docs>, of: Id, tr: Id) -> Option<String> {
        let (home, tr) = self.origin(docs, tr).ok()?;
        let (around, of) = self.origin(docs, of).ok()?;

        if around.name != home.name || STD.contains(&home.name.as_str()) {
            return None;
        }

        let (who, what) = (self.trait_path(&home, of)?, home.declared(tr)?.path.last()?);
        let name = format!("{ASKED}Rust.{who}: {what}");

        Some(self.answered(name, |s| {
            let implementations = ids(home.item(tr).and_then(|i| inner(i).1.get("implementations")));
            let all = implementations.iter().filter_map(|id| Some(inner(home.item(*id)?).1));
            let all = all.filter(|imp| is_for_the_type(imp, of));
            let arg = |imp: &Json| only_type_arg(imp.has("trait")?.has("args")).cloned();
            all.filter_map(|imp| Some(having(&arg(imp)?, &s.params_of(&home, imp), &home))).collect()
        }))
    }

    /// Keeps the types that have the trait `name`.
    fn answered(&mut self, name: String, all: impl FnOnce(&mut Self) -> Vec<Having>) -> String {
        if !self.asked.contains_key(&name) {
            // An impl can ask for the same trait again.
            self.asked.insert(name.clone(), vec![]);
            let all = all(self);
            self.asked.insert(name.clone(), all);
        }

        name
    }

    /// The types that a value of this type of a crate can be made from. Only that crate
    /// can say so for the types of Rust's library.
    fn made_into(&mut self, docs: &Rc<Docs>, ty: Id) -> Vec<Having> {
        let is_it = |t: &Json| t.get("resolved_path").and_then(|p| p.get("id")).and_then(id) == Some(ty);
        let mut all = Vec::new();

        for (from, into, imp) in docs.conversions() {
            if is_it(into) {
                let params = self.params_of(docs, imp);
                all.push(having(from, &params, docs));
            }
        }

        all
    }

    /// `Into<Router<S>>`: can a `Router` only be made from one with the same `S`?
    fn is_made_from_itself(&mut self, docs: &Rc<Docs>, args: Option<&Json>) -> bool {
        let of = only_type_arg(args).and_then(|t| t.get("resolved_path"));
        let Some(of) = of.filter(|p| has_types(p.has("args"))).and_then(|p| p.get("id")).and_then(id) else {
            return false;
        };
        let Ok((home, of)) = self.origin(docs, of) else { return false };
        let is_it = |t: &Json| t.get("resolved_path").and_then(|p| p.get("id")).and_then(id) == Some(of);
        let found = home.conversions().any(|(from, into, _)| is_it(from) && is_it(into));
        !found && !STD.contains(&home.name.as_str())
    }

    /// What `own`, a type parameter of a function, has to do with another type: the `Q`
    /// of `K: Borrow<Q>` with the `K`, the `S` of `S: Sum<T>` with the `T`, and the `R` of
    /// `R: Into<Router<S>>` with the `Router<S>`.
    fn related(&mut self, own: &str, bounds: &[&Json], data: &Json, scope: &Scope) -> Vec<(String, Type)> {
        let mut found = Vec::new();

        for b in bounds.iter().filter_map(|b| bound(b)) {
            let krate = b.id.and_then(|id| scope.docs.declared(id)).map_or("", |d| d.path[0].as_str());

            let name = match b.trait_.as_str() {
                "Sum" | "Product" if STD.contains(&krate) => &b.trait_,
                "Equivalent" if krate == "equivalent" => "Borrow",
                "Into" if STD.contains(&krate) && self.is_made_from_itself(&scope.docs, b.args) => "Into",
                _ => continue,
            };

            // `S: Sum<T> + Sum<S>`
            let other = only_type_arg(b.args).filter(|t| t.get("generic").and_then(Json::str) != Some(own));
            found.extend(other.map(|t| (name.to_string(), t)));
        }

        for (t, bounds) in predicates(data) {
            let is_own = |b: &Bounded| {
                b.trait_ == "Borrow" && only_type_arg(b.args).and_then(|t| t.get("generic")?.str()) == Some(own)
            };

            if bounds.iter().filter_map(bound).any(|b| is_own(&b)) {
                found.push(("Borrow".into(), t));
            }
        }

        let mut related = Vec::new();

        for (name, t) in found {
            if let Ok(t) = self.ty(t, scope) {
                related.push((format!("{ASKED}{name}"), written_type(&t)));
            }
        }

        related
    }

    /// What is the same type where a function asks for `own`, as the `Item` of an `I` and `T` are for an
    /// `I: Iterator<Item = T>`.
    fn same_types(&mut self, own: &str, bounds: &[&Json], data: &Json, scope: &Scope) -> Vec<(RustTy, RustTy)> {
        let mut same = Vec::new();

        // `Old: IntoDiffInput<Output = T>`
        let mut said: Vec<_> = bounds.iter().map(|b| (RustTy::Param(own.into()), *b)).collect();

        // `Self::Item: Future<Output = T>`, for the `T`
        for (t, bounds) in predicates(data).filter(|(t, _)| t.get("qualified_path").is_some()) {
            let names_it = |b: &&Json| b.any(&|t| t.get("generic").and_then(Json::str) == Some(own));
            let bounds: Vec<_> = bounds.iter().filter(names_it).collect();

            if let (false, Ok(t)) = (bounds.is_empty(), self.ty(t, scope)) {
                said.extend(bounds.into_iter().map(|b| (t.clone(), b)));
            }
        }

        for (of, b) in said {
            let Some(tr) = trait_of(b) else { continue };
            let all = tr.has("args").and_then(|a| a.get("angle_bracketed")?.get("constraints"));

            for c in all.map(|c| c.items()).unwrap_or_default() {
                let Some(is) = c.get("binding").and_then(|b| b.get("equality")?.get("type")) else { continue };
                let what = self.associated_in(tr, vec![], of.clone(), name(c), scope);

                if let (Ok(Some(what)), Ok(is)) = (what, self.ty(is, scope)) {
                    same.push((what, is));
                }
            }
        }

        same
    }

    /// What the `where` of a method asks of the type parameters around it, as in
    /// `where K: Ord` and `where Self::Item: Ord`. One of the method itself can have
    /// the same name.
    fn asked_around(&mut self, data: &Json, scope: &Scope) -> Vec<(String, String)> {
        let own = type_params(data);
        let mut out = Vec::new();

        for (t, bounds) in predicates(data) {
            let generic = t.get("generic").and_then(Json::str);

            let is_around = match generic {
                Some(g) => !own.iter().any(|p| p.0 == g),
                None => t.get("qualified_path").is_some(),
            };

            if !is_around {
                continue;
            }

            let Ok(RustTy::Param(param)) = self.ty(t, scope) else { continue };

            for b in bounds.iter().filter_map(bound) {
                let tr = self.asked_trait(&scope.docs, generic.unwrap_or_default(), &b, true);
                out.extend(tr.map(|tr| (param.clone(), tr)));
            }
        }

        out
    }

    /// The types that have this trait. Only its own crate can give it to those of
    /// Rust's library.
    fn impls_of(&mut self, docs: &Rc<Docs>, tr: Id) -> Vec<Having> {
        let mut all = Vec::new();

        for id in ids(docs.item(tr).and_then(|i| inner(i).1.get("implementations"))) {
            let Some(imp) = docs.item(id).map(|i| inner(i).1) else { continue };
            let Some(of) = imp.get("for") else { continue };
            let params = self.params_of(docs, imp);
            all.push(having(of, &params, docs));
        }

        all
    }

    /// The type parameters of an impl, and the traits that they need.
    fn params_of(&mut self, docs: &Rc<Docs>, imp: &Json) -> HashMap<String, Vec<String>> {
        let mut params = HashMap::new();

        for (own, bounds) in bounds_of(imp) {
            let traits = bounds.iter().filter_map(|b| self.asked_trait(docs, &own, &bound(b)?, false)).collect();
            params.insert(own, traits);
        }

        params
    }

    /// The only type of number that has this trait of a crate, if there is one and
    /// it is an integer. A `0` for such a parameter can be nothing else: rusqlite's
    /// `row.get 0` takes a `usize` or a name.
    ///
    /// Then the same for the numbers in a list or a tuple: `(2, 2)` for tch's
    /// `Shape`, which arrays and tuples of `i64` have.
    fn integers_for(&mut self, docs: &Rc<Docs>, tr: Id) -> [Option<String>; 2] {
        let Some((docs, tr)) = self.origin(docs, tr).ok().filter(|o| !STD.contains(&o.0.name.as_str())) else {
            return [None, None];
        };
        let implementations = ids(docs.item(tr).and_then(|i| inner(i).1.get("implementations")));
        let all: Vec<&Json> = implementations.iter().filter_map(|i| inner(docs.item(*i)?).1.get("for")).collect();

        if all.iter().any(|of| of.has("generic").is_some()) {
            return [None, None];
        }

        let (alone, inside): (Vec<&Json>, Vec<&Json>) = all.into_iter().partition(|of| of.get("primitive").is_some());
        [only_integer(&alone), only_integer(&inside)]
    }

    /// Does an array have this trait of a crate, but not a `Vec`? rusqlite's
    /// `Params` is such a trait.
    fn is_for_arrays(&mut self, docs: &Rc<Docs>, tr: Id) -> bool {
        let Some((docs, tr)) = self.origin(docs, tr).ok().filter(|o| !STD.contains(&o.0.name.as_str())) else {
            return false;
        };
        let implementations = ids(docs.item(tr).and_then(|i| inner(i).1.get("implementations")));
        let all = implementations.iter().filter_map(|i| inner(docs.item(*i)?).1.get("for"));
        let mut has_array = false;

        for of in all {
            let is_vec = of.get("resolved_path").and_then(|p| p.get("path")?.str()).is_some_and(|p| p.ends_with("Vec"));

            if is_vec || of.has("generic").is_some() {
                return false;
            }

            has_array |= of.has("array").is_some();
        }

        has_array
    }

    /// Is this an `Into<Line>` of a type with `impl From<String> for Line`?
    fn is_made_from_string(&mut self, docs: &Rc<Docs>, asked: &Bounded) -> bool {
        let into = |asked: &Bounded| Some(only_type_arg(asked.args)?.get("resolved_path")?.clone());
        let Some(path) = into(asked).filter(|_| asked.trait_ == "Into") else { return false };
        let Some(Ok((home, ty))) = path.get("id").and_then(id).map(|id| self.origin(docs, id)) else { return false };

        let is_named = |path: &Json, names: &[&str]| {
            path.get("path").and_then(Json::str).is_some_and(|p| names.contains(&p.rsplit("::").next().unwrap_or(p)))
        };

        let makes = |to: &Json| to.get("resolved_path").and_then(|p| id(p.get("id")?)) == Some(ty);
        let all: Vec<_> = home.conversions().filter(|(_, to, _)| makes(to)).map(|(from, _, imp)| (from, imp)).collect();

        all.into_iter().any(|(from, imp)| match from.get("generic").and_then(Json::str) {
            // `impl<'a, T: Into<Cow<'a, str>>> From<T> for Span<'a>`, or with an `Into<Text>`
            // that is made from a `String` itself
            Some(own) => bounds_of(imp).iter().filter(|b| b.0 == own).flat_map(|b| &b.1).any(|b| {
                let Some(b) = bound(b).filter(|b| b.trait_ == "Into") else { return false };
                into(&b).is_some_and(|of| is_named(&of, &["Cow", "String"])) || self.is_made_from_string(&home, &b)
            }),
            None => from.get("resolved_path").is_some_and(|p| is_named(p, &["String"])),
        })
    }

    /// Is this an `Into<Payload>` of a type with an `impl From<&[u8]> for Payload`, and with none
    /// for a list that isn't borrowed?
    fn is_made_from_lent_list(&mut self, docs: &Rc<Docs>, asked: &Bounded) -> bool {
        let of = only_type_arg(asked.args).and_then(|t| id(t.get("resolved_path")?.get("id")?));
        let Some(Ok((home, ty))) = of.filter(|_| asked.trait_ == "Into").map(|of| self.origin(docs, of)) else {
            return false;
        };

        let makes = |to: &Json| to.get("resolved_path").and_then(|p| id(p.get("id")?)) == Some(ty);
        let is_list = |t: &Json| t.get("slice").is_some();
        let takes_list = |from: &Json| match from.get("resolved_path") {
            Some(path) => path.get("path").and_then(Json::str).is_none_or(|p| p.rsplit("::").next() != Some("String")),
            None => from.get("generic").is_some() || from.get("array").is_some(),
        };
        let from: Vec<&Json> = home.conversions().filter(|(_, to, _)| makes(to)).map(|(from, ..)| from).collect();

        from.iter().any(|t| t.get("borrowed_ref").and_then(|r| r.get("type")).is_some_and(is_list))
            && !from.into_iter().any(takes_list)
    }

    /// Does a `String` have this trait, or become the `Line` of an `Into<Line>`, and a `&str`
    /// not? An `impl<T: Into<Line>> IntoLine for T` is as good as an `Into<Line>`.
    /// `made`: a text that is made while the program runs is no `&'static str` either.
    fn takes_no_str(&mut self, docs: &Rc<Docs>, asked: &Bounded, made: bool) -> bool {
        let is_into = asked.trait_ == "Into";
        let of = if is_into {
            only_type_arg(asked.args).and_then(|t| id(t.get("resolved_path")?.get("id")?))
        } else {
            asked.id
        };
        let Some(Ok((home, of))) = of.map(|of| self.origin(docs, of)) else { return false };

        if STD.contains(&home.name.as_str()) {
            return false;
        }

        let from: Vec<(&Json, &Json)> = if is_into {
            let makes = |to: &Json| to.get("resolved_path").and_then(|p| id(p.get("id")?)) == Some(of);
            home.conversions().filter(|(_, to, _)| makes(to)).map(|(from, _, imp)| (from, imp)).collect()
        } else {
            let all = ids(home.item(of).and_then(|i| inner(i).1.get("implementations")));
            all.iter().filter_map(|i| inner(home.item(*i)?).1.get("for").zip(Some(inner(home.item(*i)?).1))).collect()
        };
        let mut has_string = false;

        for (from, imp) in from {
            match from.get("generic").and_then(Json::str) {
                Some(own) => {
                    let bounds = bounds_of(imp);
                    let mut all = bounds.iter().filter(|b| b.0 == own).flat_map(|b| &b.1).filter_map(|b| bound(b));

                    if !all.any(|b| b.trait_ == "Into" && self.takes_no_str(&home, &b, made)) {
                        return false;
                    }

                    has_string = true;
                }
                None if from.get("borrowed_ref").is_some() => {
                    let to = from.get("borrowed_ref").filter(|r| !made || !is_lent_for_ever(r));
                    let to = to.and_then(|r| r.get("type"));

                    if to.is_some_and(|t| {
                        t.get("generic").is_some() || t.get("primitive").and_then(Json::str) == Some("str")
                    }) {
                        return false;
                    }
                }
                None => {
                    let path = from.get("resolved_path").and_then(|p| p.get("path")?.str());
                    has_string |= path.is_some_and(|p| p.rsplit("::").next() == Some("String"));
                }
            }
        }

        has_string
    }

    /// The function that has this trait, if one does: regex's `Replacer` is
    /// there for text, and for `FnMut(&Captures) -> T`. The `Parser<I, O>` of `winnow` is there for
    /// `FnMut(&mut I) -> Result<O, E>`.
    fn function_for(&mut self, docs: &Rc<Docs>, own: &str, asked: &Bounded, asked_in: &Scope) -> Option<RustTy> {
        let (docs, tr) = self.origin(docs, asked.id?).ok().filter(|o| !STD.contains(&o.0.name.as_str()))?;
        let args = self.args_in(asked.args, asked_in).ok()?;

        for id in ids(inner(docs.item(tr)?).1.get("implementations")) {
            let Some(imp) = docs.item(id).map(|i| inner(i).1) else { continue };
            let Some(of) = imp.get("for").and_then(|f| f.get("generic")).and_then(Json::str) else { continue };
            let bounds = bounds_of(imp);
            let mut scope = scope_of_impl(&docs, imp, &args);
            let given = if args.is_empty() { vec![] } else { self.given_by_impl(&docs, own, imp, asked, asked_in) };
            let said: Vec<RustTy> = args.iter().chain(given.iter().map(|g| &g.1)).cloned().collect();
            scope.types.extend(given);

            for (p, bounds) in bounds.iter().filter(|b| b.0 != of) {
                if scope.types.contains_key(p) {
                    continue;
                }

                // It makes a value of its own, so text is a `String`.
                let t = match self.from_bounds(bounds, &scope) {
                    Ok(Some(RustTy::Ref(false, t))) if matches!(*t, RustTy::Text(_)) => RustTy::Text(Text::String),
                    Ok(Some(t)) => t,
                    _ => continue,
                };

                scope.types.insert(p.clone(), t);
            }

            let bounds = &bounds.iter().find(|b| b.0 == of)?.1;

            if let Ok(Some(t @ RustTy::Fn(..))) = self.from_bounds(bounds, &scope) {
                if !t.any(&|t| matches!(t, RustTy::Param(p) if !said.iter().any(|a| a.mentions(p)))) {
                    return Some(t);
                }
            }
        }

        None
    }

    /// The `O` of `impl<I, O, F: FnMut(I) -> Option<(I, O)>> Parser<I> for F { type Output = O; }`,
    /// where `Parser<I, Output = T>` is asked: a `T`. If that says nothing about the `Output`, it is
    /// one that only `own` has.
    fn given_by_impl(
        &mut self,
        docs: &Rc<Docs>,
        own: &str,
        imp: &Json,
        asked: &Bounded,
        asked_in: &Scope,
    ) -> Vec<(String, RustTy)> {
        let all = asked.args.and_then(|a| a.get("angle_bracketed")?.get("constraints"));
        let all = all.map(|c| c.items()).unwrap_or_default();
        let mut given = Vec::new();

        for item in ids(imp.get("items")).into_iter().filter_map(|id| docs.item(id)) {
            let ("assoc_type", about) = inner(item) else { continue };
            let Some(param) = about.get("type").and_then(|t| t.get("generic")).and_then(Json::str) else { continue };
            let said = all.iter().find(|c| name(c) == name(item));
            let said = said.and_then(|c| c.get("binding")?.get("equality")?.get("type"));
            let is = said.and_then(|t| self.ty(t, asked_in).ok());
            let is = is.unwrap_or_else(|| RustTy::Param(format!("{}{OF_ONE}{own}", name(item))));
            given.push((param.to_string(), is));
        }

        given
    }

    /// Does a macro give this trait to functions with one parameter, with two and so on?
    fn of_any_length(&mut self, docs: &Rc<Docs>, asked: &Bounded) -> Option<Called> {
        let (docs, tr) = self.origin(docs, asked.id?).ok().filter(|o| !STD.contains(&o.0.name.as_str()))?;
        let mut found: Option<(usize, Called)> = None;
        let mut is_one = true;

        for id in ids(inner(docs.item(tr)?).1.get("implementations")) {
            let Some(imp) = docs.item(id).map(|i| inner(i).1) else { continue };
            let bounds = bounds_of(imp);
            let of = |name: &str| bounds.iter().find(|b| b.0 == name).map(|b| b.1.as_slice()).unwrap_or_default();
            let Some(own) = imp.get("for").and_then(|f| f.get("generic")).and_then(Json::str).map(of) else { continue };
            let Some((tr, shape)) = own.iter().find_map(|b| function_in(b)) else { continue };
            let gives = shape.has("output").and_then(|t| t.get("generic")).and_then(Json::str);

            // `is_awaited` is for these.
            if gives.is_some_and(|gives| of(gives).iter().filter_map(|b| bound(b)).any(|b| b.trait_ == "Future")) {
                return None;
            }

            let count = shape.get("inputs").map_or(0, |i| i.items().len());
            let called = Called {
                changes: !tr.ends_with("Fn"),
                once: tr.ends_with("FnOnce"),
                is_kept: is_static(own),
                ..Called::default()
            };
            is_one &= found.is_none_or(|f| f.0 == count);
            found = Some((count, called));
        }

        found.filter(|_| !is_one).map(|f| f.1)
    }

    /// `P: Parser<I, O>`, which this function has.
    fn like(&mut self, asked: &Bounded, scope: &Scope, function: RustTy) -> Option<Like> {
        let args = self.args_in(asked.args, scope).ok().filter(|args| !args.is_empty())?;
        let trait_ = format!("Rust.{}", self.trait_path(&scope.docs, asked.id?)?.replace("::", "."));
        let (docs, tr) = self.origin(&scope.docs, asked.id?).ok()?;

        let text = ids(inner(docs.item(tr)?).1.get("implementations")).into_iter().find_map(|id| {
            let imp = inner(docs.item(id)?).1;
            let is_text = imp.get("for")?.get("borrowed_ref")?.get("type")?.get("primitive")?.str()? == "str";
            let own = imp.get("trait")?.has("args").filter(|_| is_text)?;
            self.args_in(Some(own), &scope_of_impl(&docs, imp, &args)).ok()
        });

        Some(Like { trait_, args, function, text: text.unwrap_or_default(), is_for_parts: false })
    }
    /// The same for the parts of a tuple, as in
    /// `impl<I, O, A: Parser<I, O>, B: Parser<I, O>> Alt<I, O> for (A, B)`.
    fn like_parts(&mut self, asked: &Bounded, asked_in: &Scope) -> Option<Like> {
        let (docs, tr) = self.origin(&asked_in.docs, asked.id?).ok()?;
        let args = self.args_in(asked.args, asked_in).ok().filter(|args| !args.is_empty())?;

        ids(inner(docs.item(tr)?).1.get("implementations")).into_iter().find_map(|id| {
            let imp = inner(docs.item(id)?).1;
            let parts = imp.get("for")?.get("tuple")?.items();
            let [first, rest @ ..] = parts else { return None };
            let all = bounds_of(imp);
            let of = |t: &Json| {
                let name = t.get("generic")?.str()?;
                all.iter().find(|b| b.0 == name)?.1.iter().find_map(|b| bound(b))
            };

            let (first, scope) = (of(first)?, scope_of_impl(&docs, imp, &args));

            if rest.is_empty() || rest.iter().any(|t| of(t).is_none_or(|b| b.id != first.id)) {
                return None;
            }

            // Each part would have one of its own.
            let function = self.function_for(&docs, "a part", &first, &scope).filter(|t| of_one(t).is_empty())?;
            Some(Like { is_for_parts: true, ..self.like(&first, &scope, function)? })
        })
    }

    /// Is this trait there for each `async` function whose parameters it can make? In
    /// `impl<F, Fut, A> Handler<A> for F where F: FnOnce(A) -> Fut, Fut: Future`.
    fn is_awaited(&mut self, docs: &Rc<Docs>, tr: Id) -> bool {
        let Ok((docs, tr)) = self.origin(docs, tr) else { return false };
        let Some(about) = docs.item(tr).filter(|_| !STD.contains(&docs.name.as_str())) else { return false };

        ids(inner(about).1.get("implementations")).into_iter().filter_map(|id| docs.item(id)).any(|imp| {
            let imp = inner(imp).1;
            let all = bounds_of(imp);
            let of = |name: &str| all.iter().find(|b| b.0 == name).map(|b| b.1.as_slice()).unwrap_or_default();
            let own = imp.get("for").and_then(|f| f.get("generic")).and_then(Json::str).unwrap_or_default();
            let gives =
                of(own).iter().find_map(|b| bound(b)?.args?.get("parenthesized")?.has("output")?.get("generic")?.str());
            gives.is_some_and(|gives| of(gives).iter().filter_map(|b| bound(b)).any(|b| b.trait_ == "Future"))
        })
    }

    // ------------------------------------------------------------- traits

    /// The methods of a trait for the types that Nozomi has itself: a list can
    /// `shuffle` because of `impl<T> SliceRandom for [T]`.
    fn trait_methods(&mut self, p: &Pending, members: &HashSet<String>) {
        let Some(about) = p.docs.item(p.id).map(|i| inner(i).1) else { return };

        for id in ids(about.get("implementations")) {
            let Some(imp) = p.docs.item(id).map(|i| inner(i).1) else { continue };

            if !imp.get("is_negative").is_some_and(Json::is_true) {
                // One that can't be used is as good as none.
                let _ = self.trait_methods_for(p, about, imp, members);
            }
        }
    }

    fn trait_methods_for(
        &mut self,
        p: &Pending,
        about: &Json,
        imp: &Json,
        members: &HashSet<String>,
    ) -> Result<(), Refused> {
        let mut scope = Scope {
            docs: p.docs.clone(),
            self_ty: None,
            types: HashMap::new(),
            associated: HashMap::new(),
            is_result: false,
            lifetimes: vec![],
            asked: vec![],
        };
        let mut bounds = bounds_of(imp);

        for (p, bounds) in &mut bounds {
            let iterates = bounds.iter().filter_map(|b| bound(b)).any(|b| b.trait_ == "Iterator");
            // A method of the trait can have a `T` of its own.
            let own = if iterates { "Item".to_string() } else { format!("{p}_") };
            let t = RustTy::Param(own.clone());
            scope.types.insert(std::mem::replace(p, own), if iterates { RustTy::Iter(t.boxed()) } else { t });
        }

        let of = self.ty(imp.get("for").ok_or("a type is unknown")?, &scope)?;

        for (own, bounds) in &bounds {
            self.follow_bounds_of(bounds, &RustTy::Param(own.clone()), &of, &mut scope);
        }

        match &of {
            // Every text can be a `&str`.
            RustTy::Ref(false, t) if matches!(**t, RustTy::Text(Text::Str)) => {}
            RustTy::Named(..) | RustTy::Error | RustTy::Fn(..) | RustTy::Ref(..) | RustTy::Box(_) => return Ok(()),
            RustTy::Slice(t) | RustTy::Iter(t) => {
                scope.associated.extend(["Output", "Item"].map(|n| (n.to_string(), (**t).clone())));
            }
            _ => {}
        }

        // `impl<T: Stream> StreamExt for T` is only for a type that is a `Stream`.
        let any = bounds.iter().filter(|(own, _)| of == RustTy::Param(own.clone()));
        let any: Vec<_> =
            any.flat_map(|(own, bounds)| bounds.iter().filter_map(move |b| Some((own, bound(b)?)))).collect();
        let asks: Vec<String> = any.iter().filter_map(|(own, b)| self.asked_of_self(&p.docs, own, b)).collect();

        scope.self_ty = Some(of.clone());
        let trait_ = imp.get("trait").ok_or("a trait is unknown")?;
        let args = self.args(trait_, &scope)?;
        // The `Self::Iter` of an `IntoParallelRefIterator<'data>` borrows for `'data`.
        scope.lifetimes = lifetimes_in(trait_);
        scope.lifetimes.push(OF_SELF.into());
        let own = ids(imp.get("items"));
        let own: Vec<&Json> = own.iter().filter_map(|id| p.docs.item(*id)).collect();

        for item in &own {
            if let ("assoc_type", t) = inner(item) {
                if let Some(t) = t.has("type").and_then(|t| self.ty(t, &scope).ok()) {
                    scope.associated.insert(name(item).into(), t);
                }
            }
        }

        let provided = ids(about.get("items"));
        let provided = provided.iter().filter_map(|id| p.docs.item(*id));
        let provided = provided.filter(|i| !own.iter().any(|o| name(o) == name(i)));
        let mut trait_scope = scope.clone();
        trait_scope.types.extend(type_params(about).into_iter().map(|p| p.0).zip(args.iter().cloned()));
        trait_scope.lifetimes = lifetime_params(about);
        trait_scope.lifetimes.push(OF_SELF.into());
        // In `impl<I, O, F: FnMut(I) -> Option<(I, O)>> Parser<I> for F`, the function says what `O` is.
        let function = bounds.iter().find(|(own, _)| of == RustTy::Param(own.clone()));
        let function = function.and_then(|(_, bounds)| self.from_bounds(bounds, &scope).ok()?);
        let function = function.filter(|t| matches!(t, RustTy::Fn(..)) && !args.is_empty());

        let all: Vec<(&Json, &Scope)> =
            own.iter().map(|i| (*i, &scope)).chain(provided.map(|i| (i, &trait_scope))).collect();
        for (item, scope) in all {
            let method = name(item);

            if inner(item).0 != "function" || !members.contains(method) {
                continue;
            }

            let version = *self.versions.entry(method.to_string()).or_default();
            let full = format!("Rust.({method}).{version}");
            let (of, scope) = &self.with_items(inner(item).1, &of, scope);
            let path = Path::Method(of.clone(), Some((rust_path(&p.name), args.clone())), method.into());

            let (mut def, mut f) = match self.signature(item, &full, path, scope) {
                Ok(both) => both,
                Err(why) => {
                    self.refused.insert(format!("({method})"), why);
                    continue;
                }
            };

            if def.receiver.take().is_none() {
                continue;
            }

            // `Unique<Self>` has no name for a list, but it gives items.
            let unnamed = |t: &RustTy| match t {
                RustTy::Named(_, ts) => ts.iter().any(|t| t.any(&|t| matches!(t, RustTy::Iter(_)))),
                RustTy::Ref(_, t) => matches!(**t, RustTy::Iter(_)),
                _ => false,
            };

            if unnamed(&f.ret) {
                let Some(item) = self.items_of(&f.ret) else {
                    self.refused.insert(format!("({method})"), "the type it returns has no name in Nozomi".into());
                    continue;
                };
                f.ret = RustTy::Iter(item.boxed());
                def.ret = Some(written_type(&f.ret));
            }

            if f.params.iter().chain([&f.ret]).any(|t| t.any(&unnamed)) {
                continue;
            }

            add_generics(&mut def, &mut f, of, &bounds);
            f.asks.extend(self.asks(&bounds, scope));

            // The `T` of `impl<T: IntoParts> IntoReply for (u16, T)`.
            for g in &mut f.generics {
                let asked = bounds.iter().filter(|b| b.0 == g.name).flat_map(|b| &b.1);
                let asked: Vec<_> = asked.filter_map(|b| bound(b)).collect();
                g.is_array |= asked.iter().filter_map(|b| b.id).any(|tr| self.is_for_arrays(&p.docs, tr));

                if matches!(of, RustTy::Tuple(_)) && asked.iter().any(|b| self.takes_no_str(&p.docs, b, true)) {
                    g.text = TextAs::Owned;
                }
            }

            // `impl<T, E: StdError> Context<T, E> for Result<T, E>`
            let errors = bounds.iter().filter(|(_, all)| {
                let mut all = all.iter().filter_map(|b| bound(b)?.id);
                all.any(|tr| is_hidden_error(&p.docs, tr))
            });
            let errors: Vec<_> = errors.map(|(own, _)| (own.clone(), format!("{ASKED}{}", super::AN_ERROR))).collect();

            for (param, tr) in self.asked_around(inner(item).1, scope).into_iter().chain(errors) {
                if !def.generics.contains(&param) {
                    continue;
                }

                match def.bounds.iter_mut().find(|b| b.param == param) {
                    Some(b) => b.traits.push(tr),
                    None => def.bounds.push(Bound { param, traits: vec![tr], places: vec![], items: vec![] }),
                }
            }

            if let (Some(function), RustTy::Param(own)) = (&function, of) {
                // A method such as `by_ref` says neither what `I` is nor what `O` is.
                let all = RustTy::Tuple(args.iter().chain([function]).cloned().collect());
                let open = all.names().into_iter().filter(|p| p != own && !def.generics.contains(p));
                let open = open.map(|p| (p.clone(), RustTy::Param(format!("{p}{OF_ONE}{own}")))).collect();
                let args = args.iter().map(|t| t.with(&open)).collect();
                let like = Like {
                    trait_: p.name.clone(),
                    args,
                    function: function.with(&open),
                    text: vec![],
                    is_for_parts: false,
                };
                let items = vec![asked_like(&like)];
                def.generics.extend(of_one(&all.with(&open)));

                match def.bounds.iter_mut().find(|b| b.param == *own) {
                    Some(b) => b.items.extend(items),
                    None => def.bounds.push(Bound { param: own.clone(), traits: vec![], places: vec![], items }),
                }

                for g in f.generics.iter_mut().filter(|g| g.name == *own) {
                    g.function = Some(like.function.clone());
                    g.like = Some(like.clone());
                }
            }

            // `impl<T: Send> IntoParallelIterator for Vec<T>`
            for (tr, shared) in [("Send", false), ("Sync", true)] {
                if !bounds.is_empty() && bounds.iter().all(|(_, bounds)| asks_std(bounds, tr, &p.docs)) {
                    f.to_threads.push((0, shared));
                }
            }

            let full = self.method_of_own_type(method, def, f);
            let about = TraitMethod { name: p.name.clone(), asks: asks.clone(), ..TraitMethod::default() };
            self.crates.trait_methods.insert(full, about);
        }

        Ok(())
    }

    fn asked_of_self(&mut self, docs: &Rc<Docs>, own: &str, asked: &Bounded) -> Option<String> {
        let is_future = asked.trait_ == "Future" && docs.declared(asked.id?)?.path[0] == "core";

        if is_future {
            Some(asked_name("std::future::Future"))
        } else {
            self.asked_trait(docs, own, asked, true)
        }
    }

    /// A method that Rust has for a type of Nozomi's own. Gives its full name.
    fn method_of_own_type(&mut self, method: &str, mut def: FnDef, f: RustFn) -> String {
        let version = self.versions.entry(method.to_string()).or_default();
        def.name = format!("Rust.({method}).{version}");
        *version += 1;

        def.unit_param = false;
        def.params.insert(0, self.param("self".into(), &f.params[0]));
        def.walks.iter_mut().for_each(|i| *i += 1);

        let full = def.name.clone();
        self.crates.fns.insert(full.clone(), vec![f]);
        self.items.push(Stmt::Fns { rec: false, fns: vec![def] });
        full
    }

    /// The type of `self`, and the types in the signature, where a method says what its items
    /// are: `fn into_group_map<K, V>(self) where Self: Iterator<Item = (K, V)>`.
    fn with_items(&mut self, method: &Json, of: &RustTy, scope: &Scope) -> (RustTy, Scope) {
        let mut own = scope.clone();
        own.types.extend(type_params(method).into_iter().map(|p| (p.0.clone(), RustTy::Param(p.0))));
        let bounds = asked_where(method, "Self");

        let (RustTy::Iter(any), Ok(Some(RustTy::Iter(items)))) = (of, self.from_bounds(&bounds, &own)) else {
            return (of.clone(), scope.clone());
        };
        let RustTy::Param(any) = &**any else { return (of.clone(), scope.clone()) };

        let known = HashMap::from_iter([(any.clone(), *items)]);
        let mut scope = scope.clone();
        let types = scope.types.values_mut().chain(scope.associated.values_mut()).chain(&mut scope.self_ty);
        types.for_each(|t| *t = t.with(&known));
        (of.with(&known), scope)
    }

    /// A result with the items of each iterator that keeps a callback, as rusqlite's
    /// `MappedRows` does, or another iterator, as itertools' `Interleave` does.
    fn without_callbacks(&mut self, t: &RustTy) -> RustTy {
        match t {
            RustTy::Named(_, args) if args.iter().any(|a| matches!(a, RustTy::Fn(..) | RustTy::Iter(_))) => {
                self.items_of(t).map_or(t.clone(), |item| RustTy::Iter(item.boxed()))
            }
            RustTy::Option(t) => RustTy::Option(self.without_callbacks(t).boxed()),
            RustTy::Result(a, b) => RustTy::Result(self.without_callbacks(a).boxed(), b.clone()),
            t => t.clone(),
        }
    }

    /// The items of an iterator that a crate declares.
    fn items_of(&mut self, t: &RustTy) -> Option<RustTy> {
        let RustTy::Named(name, args) = t else { return None };
        let (docs, id) = self.homes.get(name)?.clone();
        let data = inner(docs.item(id)?).1;

        for imp in ids(data.get("impls")).into_iter().filter_map(|id| docs.item(id)).map(|i| inner(i).1) {
            let tr = imp.has("trait").and_then(|t| t.get("path")).and_then(Json::str).unwrap_or("");

            if tr.rsplit("::").next() != Some("Iterator") || !is_for_the_type(imp, id) {
                continue;
            }

            let names = type_params(imp).into_iter().map(|p| (p.0.clone(), RustTy::Param(p.0)));
            let mut scope = Scope {
                docs: docs.clone(),
                self_ty: None,
                types: names.collect(),
                associated: HashMap::new(),
                is_result: false,
                lifetimes: vec![],
                asked: vec![],
            };
            let RustTy::Named(_, params) = self.ty(imp.get("for")?, &scope).ok()? else { return None };

            for (p, t) in params.iter().zip(args) {
                if let RustTy::Param(p) = p {
                    scope.types.insert(p.clone(), t.clone());
                }
            }

            // `impl<T, F: FnMut(&Row) -> Result<T>> Iterator for Rows<F>`: the callback
            // says what `T` is.
            for (p, bounds) in bounds_of(imp) {
                let Some(RustTy::Fn(_, given, _)) = scope.types.get(&p).cloned() else { continue };

                if let Ok(Some(RustTy::Fn(_, made, _))) = self.from_bounds(&bounds, &scope) {
                    learn(&made, &given, &mut scope.types);
                }
            }

            let item =
                ids(imp.get("items")).into_iter().filter_map(|id| docs.item(id)).find(|i| self::name(i) == "Item")?;
            return self.ty(inner(item).1.get("type")?, &scope).ok();
        }

        None
    }

    /// What a `for` over this type gives, if it only has `IntoIterator`.
    fn loops(&mut self, p: &Pending, data: &Json, scope: &Scope) -> Vec<FnDef> {
        let mut out = Vec::new();

        for id in ids(data.get("impls")) {
            let Some(imp) = p.docs.item(id).map(|i| inner(i).1) else { continue };
            let tr = imp.has("trait").and_then(|t| t.get("path")).and_then(Json::str).unwrap_or("");

            if tr.rsplit("::").next() != Some("IntoIterator") || imp.has("blanket_impl").is_some() {
                continue;
            }

            let Some(of) = imp.get("for") else { continue };
            let lent = of.get("borrowed_ref").filter(|r| !r.get("is_mutable").is_some_and(Json::is_true));
            let is_owned = is_for_the_type(imp, p.id);

            if lent.is_none() && !is_owned {
                continue;
            }

            let of = lent.and_then(|r| r.get("type")).unwrap_or(of);
            let item = self.said_in(p, imp, of, "Item", scope).ok();
            // `type Item = <Iter<T> as Iterator>::Item` says it through the iterator.
            let item = item.or_else(|| {
                let walk = self.said_in(p, imp, of, "IntoIter", scope).ok()?;
                self.items_of(&walk)
            });
            let Some(item) = item else { continue };

            let key = if is_owned { ITEM } else { LENT_ITEM };

            // One type can be walked in several ways, as `Grid<2>` and `Grid<3>`.
            if self.crates.fns.contains_key(&format!("{}.{key}", p.name)) {
                continue;
            }

            let of = scope.self_ty.clone().expect("checked just now");
            let (mut def, f) = self.value(key, Path::Method(of, None, key.into()), item);
            (def.receiver, def.unit_param) = (Some(Receiver::Value), false);
            self.crates.fns.insert(format!("{}.{key}", p.name), vec![f]);
            out.push(def);
        }

        let item = |key: &str| self.crates.fns.get(&format!("{}.{key}", p.name)).map(|f| &f[0].ret);

        if let (Some(own), Some(lent)) = (item(ITEM), item(LENT_ITEM)) {
            if !lent.is_as(own) {
                let own = self.crates.fns.remove(&format!("{}.{ITEM}", p.name)).expect("it was just there");
                self.crates.fns.insert(format!("{}.{MOVED_ITEM}", p.name), own);
                out.iter_mut().filter(|def| def.name == ITEM).for_each(|def| def.name = MOVED_ITEM.into());
            }
        }

        out
    }

    /// What an impl for this type, or for a borrow `of` it, says that its type `wanted` is.
    fn said_in(&mut self, p: &Pending, imp: &Json, of: &Json, wanted: &str, scope: &Scope) -> Result<RustTy, Refused> {
        let mut own = Scope { types: HashMap::new(), ..scope.clone() };
        let kind = self.kind_called(&p.name).cloned();
        let is = self.type_for(of, &mut own, kind)?;
        let is = self.follow_bounds(imp, is, &mut own);
        let item = ids(imp.get("items")).into_iter().filter_map(|id| p.docs.item(id)).find(|i| name(i) == wanted);
        let item = self.ty(item.and_then(|i| inner(i).1.get("type")).ok_or("a type is unknown")?, &own)?;

        // The impl has its own names for the type's parameters.
        let (RustTy::Named(_, names), Some(RustTy::Named(_, params))) = (is, &scope.self_ty) else {
            return Err("a type is unknown".into());
        };
        let names = names.iter().zip(params).filter_map(|(n, t)| match n {
            RustTy::Param(n) => Some((n.clone(), t.clone())),
            _ => None,
        });
        let item = item.with(&names.collect());

        // `ArrayBase<OwnedRepr<A>, D>` has an `A` that other kinds of the type don't have.
        match item.any(&|t| matches!(t, RustTy::Param(_)) && !params.contains(t)) {
            true => Err("one of its types is unknown".into()),
            false => Ok(item),
        }
    }

    /// The method that `await` calls, if this type is a future or becomes one.
    fn future(&mut self, p: &Pending, data: &Json, scope: &Scope) -> Option<FnDef> {
        let imp = future_impl(&p.docs, p.id, data)?;
        let full = format!("{}.{INTO_FUTURE}", p.name);
        let scope = Scope { is_result: true, ..scope.clone() };

        let gives = match self.said_in(p, imp, imp.get("for")?, "Output", &scope) {
            Ok(t) => t,
            Err(why) => {
                self.refused.insert(full, why);
                return None;
            }
        };

        let of = scope.self_ty?;
        let path = Path::Method(of.clone(), Some(("::std::future::IntoFuture".into(), vec![])), INTO_FUTURE.into());
        let (def, f) = self.value(INTO_FUTURE, path, gives);
        // The future holds the value.
        let all = vec![(0, false)];
        let f = RustFn {
            params: vec![of],
            is_async: true,
            is_value: false,
            lends: all.clone(),
            lends_after_await: all,
            ..f
        };
        self.crates.fns.insert(full, vec![f]);
        Some(FnDef { receiver: Some(Receiver::Value), unit_param: false, is_async: true, ..def })
    }

    fn param(&self, name: String, t: &RustTy) -> Param {
        let pat = Pat { kind: PatKind::Bind { name, mutable: false }, span: self.span.clone() };
        Param { pat, label: None, default: None, ty: Some(written_type(t)) }
    }

    // ------------------------------------------------------------- operators

    /// The operators of the types so far, those of a number with one of them
    /// included: `2.0 * v`.
    fn operators(&mut self, members: &HashSet<String>) {
        let mut crates: Vec<Rc<Docs>> = self.docs.values().filter_map(|d| d.clone().ok()).collect();
        crates.sort_by(|a, b| a.name.cmp(&b.name));

        for docs in crates {
            for &(id, key, of) in docs.operators.iter().filter(|(_, key, _)| members.contains(*key)) {
                let is_known = |of: Id| docs.declared(of).is_some_and(|d| self.names.contains_key(&d.path));
                let Some(imp) = docs.item(id).filter(|_| is_known(of)).map(|i| inner(i).1) else { continue };

                if key == FROM {
                    let Some(right) = right_of(imp) else { continue };
                    let is_for_all = || bounds_of(imp).iter().all(|(_, bounds)| bounds.is_empty());
                    let is_one = || right.has("resolved_path").is_some() && type_behind(right).is_some_and(is_known);

                    if !takes_any_with_trait(&docs, imp, right) && !(is_for_all() && is_one()) {
                        continue;
                    }
                }

                for kind in self.kinds_for(&docs, imp) {
                    let name = kind.as_ref().map(|k| k.name.clone());
                    let is_used = name.as_ref().is_none_or(|n| self.crates.types.contains_key(n));

                    if is_used && self.operators.insert((docs.name.clone(), id, name)) {
                        // One that can't be used is as good as none.
                        let _ = self.operator(&docs, imp, key, kind);
                    }
                }
            }
        }
    }

    fn operator(&mut self, docs: &Rc<Docs>, imp: &Json, key: &'static str, kind: Option<Kind>) -> Result<(), Refused> {
        let mut scope = Scope {
            docs: docs.clone(),
            self_ty: None,
            types: HashMap::new(),
            associated: HashMap::new(),
            is_result: false,
            lifetimes: vec![],
            asked: vec![],
        };
        let mut bounds = bounds_of(imp);

        for (p, _) in &bounds {
            scope.types.insert(p.clone(), RustTy::Param(p.clone()));
        }

        let takes_any = key == FROM && made_from(imp).is_some_and(|from| takes_any_with_trait(docs, imp, from));

        for (p, bounds) in &bounds {
            if let Some(t) = self.from_bounds(bounds, &scope)? {
                scope.types.insert(p.clone(), t);
            }
        }

        let left = self.type_for(imp.get("for").ok_or("a type is unknown")?, &mut scope, kind)?;
        let left = self.follow_bounds(imp, left, &mut scope);
        scope.self_ty = Some(left.clone());
        let tr = imp.get("trait").ok_or("a trait is unknown")?;
        let args = self.args(tr, &scope)?;
        let of = OPERATORS.iter().find(|o| o.1 == key).map_or("", |o| o.0);
        let items = ids(imp.get("items"));
        let items: Vec<&Json> = items.iter().filter_map(|id| docs.item(*id)).collect();

        for item in &items {
            if let ("assoc_type", t) = inner(item) {
                scope.associated.insert(name(item).into(), self.ty(t.get("type").ok_or("a type is unknown")?, &scope)?);
            }
        }

        // `IndexMut` returns the `Output` of `Index`.
        if key == INDEX_MUT {
            let index = docs.operators.iter().filter(|o| o.1 == INDEX).filter_map(|o| docs.item(o.0));

            for other in index.map(|i| inner(i).1).filter(|i| i.get("for") == imp.get("for")) {
                let same = |i: &Json| i.get("trait").and_then(|t| t.get("args")).cloned();
                let own = ids(other.get("items")).into_iter().filter_map(|id| docs.item(id));

                for item in own.filter(|_| same(other) == same(imp)) {
                    if let ("assoc_type", t) = inner(item) {
                        let t = self.ty(t.get("type").ok_or("a type is unknown")?, &scope)?;
                        scope.associated.insert(name(item).into(), t);
                    }
                }
            }
        }

        let item = items.iter().find(|i| inner(i).0 == "function" && name(i) != "ne").ok_or("it has no function")?;
        let version = *self.versions.entry(key.into()).or_default();
        let full = format!("Rust.{key}.{version}");
        let module = match key {
            EQ => "cmp",
            FROM => "convert",
            _ => "ops",
        };
        let path = Path::Method(left.clone(), Some((format!("::std::{module}::{of}"), args)), name(item).into());
        // What it asks of any error is asked at each call.
        let item = if takes_any { with_generics_of(item, imp) } else { Cow::Borrowed(*item) };
        let (mut def, mut f) = self.signature(&item, &full, path, &scope)?;

        if takes_any {
            bounds.clear();
        }

        if bounds.iter().any(|(p, _)| f.ret.mentions(p) && !f.params.iter().any(|t| t.mentions(p))) {
            return Err("nothing says what its result is".into());
        }

        // An ordinary function: the value on the left is its first parameter.
        if key != FROM {
            def.receiver = None;
            def.params.insert(0, self.param("left".into(), &f.params[0]));
            def.walks.iter_mut().for_each(|i| *i += 1);
        }

        add_generics(&mut def, &mut f, &left, &bounds);
        *self.versions.entry(key.into()).or_default() += 1;
        self.crates.fns.insert(full, vec![f]);
        self.items.push(Stmt::Fns { rec: false, fns: vec![def] });
        Ok(())
    }

    // ------------------------------------------------------------- structs and enums

    fn define(&mut self, p: &Pending, members: &HashSet<String>) {
        if p.name.contains(OBJECT) {
            return self.define_object(p, members);
        }

        let Some(item) = p.docs.item(p.id) else { return };
        let (kind, data) = inner(item);
        let changed = self.kind_called(&p.name).map(|kind| kind.changed.clone()).unwrap_or_default();
        let generics = type_params(data).into_iter().map(|g| g.0).collect();
        let generics: Vec<String> = without(generics, data, &changed);
        let self_ty = match p.name == RUST_DURATION {
            true => RustTy::Duration(self.duration.clone()),
            false => RustTy::Named(p.name.clone(), generics.iter().map(|g| RustTy::Param(g.clone())).collect()),
        };
        let mut scope = Scope {
            docs: p.docs.clone(),
            self_ty: Some(self_ty.clone()),
            types: generics.iter().map(|g| (g.clone(), RustTy::Param(g.clone()))).collect(),
            associated: HashMap::new(),
            is_result: false,
            lifetimes: vec![],
            asked: vec![],
        };

        if let Some(kind) = self.kind_called(&p.name) {
            let params = type_params(data);
            scope.types.extend(kind.changed.iter().map(|(i, t)| (params[*i].0.clone(), t.clone())));
        }

        self.defaults(p, data);

        let mut fields = HashMap::new();
        let mut field = |s: &mut Self, scope: &Scope, id: Id, key: String| -> Option<(String, Type)> {
            let item = p.docs.item(id)?;
            let t = s.ty(inner(item).1, scope).ok()?;
            let written = written_type(&t);
            fields.insert(key, t);
            Some((name(item).to_string(), written))
        };
        let mut partial = HashSet::new();
        let deriving = self.traits(p, data);

        if kind == "struct" {
            let mut shown: Vec<(String, Type)> = Vec::new();
            let mut show = |s: &mut Self, scope: &Scope, data: &Json| {
                let kind = data.get("kind");
                let plain = kind.and_then(|k| k.get("plain"));
                let all = plain.and_then(|k| k.get("fields")).or(kind.and_then(|k| k.get("tuple")));
                let mut whole = !plain.is_some_and(has_hidden);

                for id in all.map(|a| a.items()).unwrap_or_default().iter().map(super::docs::id) {
                    let item = id.and_then(|id| p.docs.item(id));
                    let Some((id, n)) = id.zip(item.map(|i| name(i).to_string())) else {
                        whole = false;
                        continue;
                    };

                    if !shown.iter().any(|f| f.0 == n) {
                        let found = field(s, scope, id, n);
                        whole &= found.is_some();
                        shown.extend(found);
                    }
                }

                whole
            };

            if !show(self, &scope, data) || is_non_exhaustive(item) {
                partial.insert(String::new());
            }

            // The `x` of a `Vec4` is a field of a private type behind it.
            if let Some(target) = self.private_target(p, data, &scope) {
                show(self, &target.0, target.1);
            }

            self.items.push(Stmt::Struct(StructDef {
                name: p.name.clone(),
                generics: generics.clone(),
                fields: shown,
                deriving,
                attributes: vec![],
                is_distinct: false,
                is_c: false,
                span: self.span.clone(),
            }));
        } else {
            let mut variants = Vec::new();
            let listed = ids(data.get("variants"));
            let mut hidden = is_non_exhaustive(item) || data.get("has_stripped_variants").is_some_and(Json::is_true);

            for id in listed {
                let Some(v) = p.docs.item(id) else {
                    hidden = true;
                    continue;
                };
                let shape = inner(v).1.get("kind");
                let n = name(v).to_string();

                let payload = match shape.and_then(Json::only) {
                    None => Some(VariantPayload::None),
                    Some(("tuple", parts)) => {
                        let parts = parts.items().iter().enumerate();
                        let types: Option<Vec<Type>> = parts
                            .map(|(i, part)| Some(field(self, &scope, super::docs::id(part)?, format!("{n}.{i}"))?.1))
                            .collect();
                        types.map(VariantPayload::Tuple)
                    }
                    Some((_, data)) => {
                        let mut whole = !has_hidden(data) && !is_non_exhaustive(v);
                        let mut fields = Vec::new();

                        for id in ids(data.get("fields")) {
                            let named = p.docs.item(id).map(|f| format!("{n}.{}", name(f)));
                            let found = named.and_then(|key| field(self, &scope, id, key));
                            whole &= found.is_some();
                            fields.extend(found);
                        }

                        if !whole {
                            partial.insert(n.clone());
                        }

                        Some(VariantPayload::Record(fields))
                    }
                };

                match payload {
                    Some(payload) => variants.push(VariantDef { name: n, payload, from: false }),
                    None => hidden = true,
                }
            }

            if hidden {
                // Never matched by name, so a `match` needs a `_` arm.
                variants.push(VariantDef { name: "_".into(), payload: VariantPayload::None, from: false });
            }

            self.items.push(Stmt::Enum(EnumDef {
                name: p.name.clone(),
                generics: generics.clone(),
                variants,
                attributes: vec![],
                deriving,
                span: self.span.clone(),
            }));
        }

        if let Some(t) = self.crates.types.get_mut(&p.name) {
            t.lifetimes = lifetimes(data);
            t.fields = fields;
            t.partial = partial;
            t.numbers = numbers_in(data);
        }

        self.methods(p, data, &scope, members);
        let mut by_syntax = self.loops(p, data, &scope);
        by_syntax.extend(self.future(p, data, &scope));

        if !by_syntax.is_empty() {
            self.items.push(Stmt::Impl(ImplDef {
                trait_name: None,
                ty: written_type(&self_ty),
                bounds: generics
                    .into_iter()
                    .map(|param| Bound { param, traits: vec![], places: vec![], items: vec![] })
                    .collect(),
                items: vec![Stmt::Fns { rec: false, fns: by_syntax }],
                span: self.span.clone(),
            }));
        }
    }

    /// The type a `Deref` leads to, if the program can't name it.
    fn private_target<'d>(&mut self, p: &'d Pending, data: &Json, scope: &Scope) -> Option<(Scope, &'d Json)> {
        for id in ids(data.get("impls")) {
            let Some(imp) = p.docs.item(id).map(|i| inner(i).1) else { continue };
            let Some(tr) = imp.has("trait").and_then(|t| t.get("path")).and_then(Json::str) else { continue };

            if tr.rsplit("::").next() != Some("Deref") || !is_for_the_type(imp, p.id) {
                continue;
            }

            let target = ids(imp.get("items")).into_iter().find_map(|id| match inner(p.docs.item(id)?) {
                ("assoc_type", t) => t.get("type"),
                _ => None,
            })?;
            let path = target.get("resolved_path")?;

            if self.ty(target, scope).is_ok() {
                return None;
            }

            let (_, about) = inner(p.docs.item(path.get("id").and_then(super::docs::id)?)?);
            let args = self.args(path, scope).ok()?;
            let types = type_params(about).into_iter().map(|p| p.0).zip(args).collect();
            return Some((Scope { types, ..scope.clone() }, about));
        }

        None
    }

    /// What the `T` of a `struct Metres<T = f32>` is in the type `Metres`. The ones that Nozomi
    /// always leaves out aren't here.
    fn defaults(&mut self, p: &Pending, data: &Json) {
        let params = data.get("generics").and_then(|g| g.get("params")).map(|p| p.items()).unwrap_or_default();
        let has_own = |param: &Json| {
            let about = param.get("kind").and_then(|k| k.get("type"));
            about.is_some_and(|about| about.get(SEEN).is_some() && about.has("default").is_some())
        };
        let own: Vec<RustTy> = type_params(data).into_iter().map(|p| RustTy::Param(p.0)).collect();

        for param in params.iter().filter(|p| has_own(p)) {
            let i = own.iter().position(|t| *t == RustTy::Param(name(param).into())).unwrap_or(0);

            if let Some(t) = self.default_after(&p.docs, data, &own[..i]) {
                self.shapes.insert(format!("{}.{}", p.name, name(param)), written_type(&t));
                self.crates.types.entry(p.name.clone()).and_modify(|t| t.has_default = true);
            }
        }
    }
    /// What the parameter after these is if nobody says it.
    fn default_after(&mut self, docs: &Rc<Docs>, about: &Json, before: &[RustTy]) -> Option<RustTy> {
        // What the caller reads isn't about this type.
        let (usual, kind) = (std::mem::take(&mut self.usual), self.kind.take());
        let all = self.with_defaults(docs, about, before.to_vec(), None);
        (self.usual, self.kind) = (usual, kind);
        all.ok()?.0.into_iter().nth(before.len())
    }

    /// The type `Metres` is a `Metres<f32>` where Rust has a `struct Metres<T = f32>`.
    pub fn add_defaults(&mut self, name: &str, args: &mut Vec<Type>) {
        let Some((docs, id)) = self.homes.get(name).cloned() else { return };
        let Some(about) = docs.item(id).map(|item| inner(item).1) else { return };
        let params = type_params(about);
        let own: Vec<&String> = params.iter().filter(|p| !p.1).map(|p| &p.0).collect();

        if args.len() >= own.len() || self.kind_called(name).is_some() {
            return;
        }

        let names: Vec<String> = own[..args.len()].iter().map(|n| n.to_string()).collect();
        let mut all = Vec::new();
        let mut written = args.clone();

        for (param, is_left_out) in &params {
            if names.contains(param) {
                all.push(RustTy::Param(param.clone()));
                continue;
            }

            let Some(default) = self.default_after(&docs, about, &all) else { return };

            if !is_left_out {
                let mut t = written_type(&default);
                crate::link::type_names::fill_in(&mut t, &names, args);
                written.push(t);
            }

            all.push(default);
        }

        *args = written;
    }

    /// The `Target` of the `Deref` that this kind of the type has.
    fn deref_target(&mut self, p: &Pending, of: &RustTy, scope: &Scope) -> Option<RustTy> {
        let data = inner(p.docs.item(p.id)?).1;

        for id in ids(data.get("impls")) {
            let Some(imp) = p.docs.item(id).map(|i| inner(i).1) else { continue };
            let tr = imp.has("trait").and_then(|t| t.get("path")).and_then(Json::str).unwrap_or("");

            if tr.rsplit("::").next() != Some("Deref") || !is_for_the_type(imp, p.id) {
                continue;
            }

            let Some(is_for) = imp.get("for").and_then(|t| self.ty(t, scope).ok()) else { continue };
            let Some(known) = is_for.filled_as(of) else { continue };
            let target = ids(imp.get("items")).into_iter().find_map(|id| match inner(p.docs.item(id)?) {
                ("assoc_type", t) => t.get("type"),
                _ => None,
            })?;
            return Some(self.ty_behind(target, scope).ok()?.with(&known));
        }

        None
    }

    /// The Nozomi traits a type has.
    fn traits(&mut self, p: &Pending, data: &Json) -> Vec<String> {
        let mut out = Vec::new();
        let answer = |tr: &str| format!("{} {tr}", p.name);

        let params = data.get("generics").and_then(|g| g.get("params")).map(|p| p.items()).unwrap_or_default();
        let has_numbers = params.iter().any(|p| p.get("kind").is_some_and(|k| k.get("const").is_some()));

        if params.iter().any(|p| p.get("kind").is_some_and(|k| k.get("type").is_some())) {
            self.generic_types.push((p.name.clone(), p.docs.clone(), p.id));
        }

        if !has_numbers {
            self.asked.extend(ASKED_OF_RUST.iter().map(|tr| (answer(tr), vec![])));
        }

        let ty = self.crates.types.get_mut(&p.name).expect("defined types are listed");
        ty.lacks = [ASKED_AS_GIVEN, &["Eq"]].concat();
        ty.waits = Some(false);
        let mut all = Vec::new();

        for id in ids(data.get("impls")) {
            let Some(imp) = p.docs.item(id).map(|i| inner(i).1) else { continue };

            if imp.has("blanket_impl").is_some() {
                continue;
            }

            let Some(tr) = imp.has("trait") else { continue };

            // The crate can `use` it by another name.
            let declared = tr.get("id").and_then(super::docs::id).and_then(|id| p.docs.declared(id));
            let named = declared.and_then(|d| d.path.last());
            let key = named.map(|n| answer(n));
            let as_written = || tr.get("path").and_then(Json::str)?.rsplit("::").next().map(String::from);
            all.extend(named.cloned().or_else(as_written));
            let ty = self.crates.types.get_mut(&p.name).expect("defined types are listed");
            ty.lacks.retain(|tr| named.is_none_or(|n| n != tr));

            // `Name: PartialEq<str>` doesn't compare two names.
            if named.is_some_and(|n| n.starts_with("Partial")) && is_with_another(imp, tr) {
                continue;
            }

            if named.is_some_and(|n| is_waiting(n)) {
                ty.waits = Some(true);
            }

            if let Some(key) = key.filter(|key| self.asked.contains_key(key)) {
                let of = having(imp.get("for").unwrap_or(&Json::Null), &self.params_of(&p.docs, imp), &p.docs);
                self.asked.get_mut(&key).expect("it is there").push(of);
            }

            let Some(tr) = tr.get("path").and_then(Json::str) else { continue };
            let short = declared
                .and_then(|d| d.path.last())
                .map(String::as_str)
                .unwrap_or_else(|| tr.rsplit("::").next().unwrap_or(tr));
            let is_known = matches!(
                short,
                "Copy"
                    | "Clone"
                    | "Send"
                    | "Sync"
                    | "Freeze"
                    | "Display"
                    | "Debug"
                    | "PartialEq"
                    | "Ord"
                    | "Hash"
                    | "FromStr"
            ) || short == "From"
                && made_from(imp).is_some_and(|from| is_from_any_error(&p.docs, imp, from));
            if !is_known {
                continue;
            }

            let kind = self.kind_called(&p.name).cloned();
            let mut imp_scope = Scope {
                docs: p.docs.clone(),
                self_ty: None,
                types: type_params(imp).into_iter().map(|(g, _)| (g.clone(), RustTy::Param(g))).collect(),
                associated: HashMap::new(),
                is_result: false,
                lifetimes: vec![],
                asked: vec![],
            };
            let for_args =
                imp.get("for").and_then(|f| self.type_for(f, &mut imp_scope, kind).ok()).and_then(|t| match t {
                    RustTy::Named(n, args) if n == p.name => Some(args),
                    _ => None,
                });
            let Some(for_args) = for_args else { continue };

            let is_general = for_args.iter().all(|a| matches!(a, RustTy::Param(_)));
            let ty = self.crates.types.get_mut(&p.name).expect("defined types are listed");

            match short {
                "Copy" if is_general => ty.copy_if = parameters_with(imp, "Copy"),
                "Clone" if is_general => (ty.clone, ty.clone_if) = (true, parameters_with(imp, "Clone")),
                "Send" if is_general => ty.send = on_threads(imp),
                "Sync" if is_general => ty.sync = on_threads(imp),
                "Freeze" => ty.has_cell = true,
                "Display" => ty.display = true,
                "From" => ty.from_any = for_args.is_empty(),
                "Debug" => {
                    ty.debug = true;
                    ty.debug_if = if is_general { parameters_with(imp, "Debug") } else { vec![] };
                }
                "FromStr" => self.crates.parsed.push(RustTy::Named(p.name.clone(), for_args.clone())),
                _ => {}
            }

            let nozomi = match short {
                "PartialEq" => "Eq",
                "Copy" | "Clone" | "Ord" | "Hash" | "Display" => short,
                _ => continue,
            };

            if is_general {
                if let Some(tr) = ["Eq", "Ord", "Hash"].into_iter().find(|tr| *tr == nozomi) {
                    ty.needs.entry(tr).or_insert_with(|| parameters_with(imp, short));
                }

                if !out.iter().any(|o| o == nozomi) {
                    out.push(nozomi.to_string());
                }
            } else {
                let needs = for_args.iter().map(having_of).collect();
                self.asked
                    .entry(format!("{}::{nozomi}", p.name))
                    .or_default()
                    .push(Having::Type(p.name.clone(), needs));
            }
        }

        let named = p.docs.declared(p.id).and_then(|d| d.path.last()).map_or("", |n| n.as_str());
        let of = Having::Type(name_here(named).into(), vec![]);
        self.asked.insert(traits_of(&p.name), vec![of, Having::With(all)]);

        out
    }

    fn methods(&mut self, p: &Pending, data: &Json, scope: &Scope, members: &HashSet<String>) {
        let is_shown = has_all_methods(&p.name);
        let is_called = |n: &str| members.contains(n) || matches!(n, "next" | "deref" | "deref_mut");
        let wanted = |n: &str, is_own: bool| is_called(n) || is_shown && is_own;
        // The methods of the type itself come before those of traits.
        let mut taken = Taken::new();
        let here = ids(data.get("impls"));
        // `Cursor` is in `core`, and `Read for Cursor` in `alloc`, where `Read` is.
        let elsewhere = self.impls_elsewhere(p);
        let all = [(p, &here)].into_iter().chain(elsewhere.iter().map(|(p, impls)| (p, impls)));

        if wanted("from", true) && self.takes_one_list(all, scope) {
            self.from_lists.insert(p.name.clone());
        }

        self.methods_in(p, &here, scope, &wanted, &mut taken);

        for (elsewhere, impls) in &elsewhere {
            let scope = Scope { docs: elsewhere.docs.clone(), ..scope.clone() };
            self.methods_in(elsewhere, impls, &scope, &wanted, &mut taken);
        }
    }

    /// Does each `from` of this type take the same list, as the `Vec<T>` and the `[T; N]` of a
    /// `BinaryHeap<T>`? Then the argument says what the `T` is.
    fn takes_one_list<'i>(&mut self, all: impl Iterator<Item = (&'i Pending, &'i Vec<Id>)>, scope: &Scope) -> bool {
        let mut found: Vec<String> = Vec::new();

        for (p, impls) in all {
            let scope = Scope { docs: p.docs.clone(), types: HashMap::new(), ..scope.clone() };

            for imp in impls.iter().filter_map(|id| p.docs.item(*id)).map(|item| inner(item).1) {
                // Each type has the `impl<T> From<T> for T` of Rust's library.
                let is_own = imp.has("blanket_impl").is_none() && is_for_the_type(imp, p.id);
                let Some(tr) = imp.has("trait").filter(|tr| is_own && is_from(tr)) else { continue };
                let Some(Ok(t)) = only_type_arg(tr.has("args")).map(|t| self.ty(t, &scope)) else { continue };
                let is_open = t.any(&|t| matches!(t, RustTy::Param(_)));

                if !is_open || !matches!(t, RustTy::Vec(_) | RustTy::Array(..)) {
                    return false;
                }

                found.push(format!("{:?}", written_type(&t)));
            }
        }

        found.dedup();
        found.len() == 1
    }

    /// The impls for this type in the crates of the traits that the program names, and in all
    /// of Rust's library. What is in `core`, `alloc` or `std` changes with the version of Rust,
    /// so those count as one crate.
    fn impls_elsewhere(&mut self, p: &Pending) -> Vec<(Pending, Vec<Id>)> {
        let Some(declared) = p.docs.declared(p.id) else { return vec![] };
        let here = |docs: &Rc<Docs>, impls: Vec<Id>| {
            let id = docs.seen_as(&declared.path)?;
            Some((Pending { name: p.name.clone(), docs: docs.clone(), id, span: p.span.clone() }, impls))
        };

        let named = self.traits.iter().filter(|t| t.docs.name != p.docs.name);
        let mut all: Vec<(Pending, Vec<Id>)> =
            named.filter_map(|t| here(&t.docs, ids(inner(t.docs.item(t.id)?).1.get("implementations")))).collect();

        // `socket2` says how its `Socket` becomes a `TcpListener`.
        let mut others: Vec<Rc<Docs>> = self.docs.values().filter_map(|docs| docs.clone().ok()).collect();
        others.retain(|docs| docs.name != p.docs.name && !STD.contains(&docs.name.as_str()));
        others.sort_by(|a, b| a.name.cmp(&b.name));

        for docs in others {
            let Some((of, _)) = here(&docs, vec![]) else { continue };
            let is_new = |id: &Id| !all.iter().any(|(p, impls)| p.docs.name == docs.name && impls.contains(id));
            let makes = |id: &Id| docs.item(*id).and_then(|i| inner(i).1.has("trait")).is_some_and(is_from);
            let impls: Vec<Id> = docs.impls_for(of.id).iter().copied().filter(|id| makes(id) && is_new(id)).collect();

            if !impls.is_empty() {
                all.push((of, impls));
            }
        }

        if !STD.contains(&p.docs.name.as_str()) {
            return all;
        }

        let is_pointer = has_deref(p);

        for krate in STD.iter().filter(|krate| **krate != p.docs.name) {
            let Some((of, _)) = self.docs(krate).ok().and_then(|docs| here(&docs, vec![])) else { continue };
            let is_new = |id: &Id| !all.iter().any(|(p, impls)| p.docs.name == *krate && impls.contains(id));
            // What only looks at the value behind an `Arc` is found there.
            let is_wanted = |id: &Id| is_new(id) && (!is_pointer || changes_itself(&of.docs, *id));
            let impls = of.docs.impls_for(of.id).iter().copied().filter(is_wanted).collect();
            all.push((of, impls));
        }

        all
    }

    fn methods_in(
        &mut self,
        p: &Pending,
        impls: &[Id],
        scope: &Scope,
        wanted: &impl Fn(&str, bool) -> bool,
        taken: &mut Taken,
    ) {
        // The first `from` says for all what they return, and any value fits this one.
        let mut impls = impls.to_vec();
        impls.sort_by_key(|id| !p.docs.item(*id).is_some_and(|i| is_from_any(inner(i).1)));

        for inherent in [true, false] {
            for id in &impls {
                let Some(imp) = p.docs.item(*id).map(|i| inner(i).1) else { continue };
                let tr = imp.has("trait");
                let flag = |key: &str| imp.get(key).is_some_and(Json::is_true);

                if tr.is_none() != inherent || flag("is_synthetic") || flag("is_negative") {
                    continue;
                }

                let own = ids(imp.get("items"));
                let own: Vec<&Json> = own.iter().filter_map(|id| p.docs.item(*id)).collect();
                let provided = imp.get("provided_trait_methods").map(|m| m.items()).unwrap_or_default();
                let mut names = own.iter().map(|i| name(i)).chain(provided.iter().filter_map(Json::str));
                let trait_id = tr.and_then(|t| t.get("id")).and_then(super::docs::id);

                // What everybody would look for: a `Read` for one kind of `VecDeque` needs a `use`.
                let is_own = trait_id.is_none_or(|id| {
                    p.docs.declared(id).is_some_and(|d| {
                        let short = d.path.last().map_or("", |s| s.as_str());
                        SHOWN_TRAITS.contains(&short) || self.used_trait(&d.path).is_some()
                    })
                });
                let wanted = |n: &str| wanted(n, is_own);

                if !names.any(wanted) {
                    continue;
                }

                let blanket = imp.has("blanket_impl").is_some();

                if !blanket && !is_for_the_type(imp, p.id) {
                    continue;
                }

                let _ = self.impl_methods(p, imp, trait_id, blanket, &own, scope, &wanted, taken);
            }
        }
    }

    /// The name that the program has for the trait that is declared here, if it names it.
    fn used_trait(&self, path: &[String]) -> Option<&str> {
        let is_it = |t: &&Pending| t.docs.declared(t.id).is_some_and(|d| d.path == path);
        self.traits.iter().find(is_it).map(|t| t.name.as_str())
    }

    #[allow(clippy::too_many_arguments)]
    fn impl_methods(
        &mut self,
        p: &Pending,
        imp: &Json,
        trait_id: Option<Id>,
        blanket: bool,
        own: &[&Json],
        scope: &Scope,
        wanted: &impl Fn(&str) -> bool,
        taken: &mut Taken,
    ) -> Result<(), Refused> {
        let self_ty = scope.self_ty.clone().unwrap_or(RustTy::Unit);
        let mut scope = Scope { types: HashMap::new(), ..scope.clone() };
        let mut params: Vec<String> = type_params(imp).into_iter().map(|p| p.0).collect();

        if blanket {
            // `impl<R: RngCore> Rng for R`: `R` is this type.
            let Some(of) = imp.has("blanket_impl").and_then(|b| b.get("generic")).and_then(Json::str) else {
                return Ok(());
            };
            scope.types.insert(of.into(), self_ty.clone());

            // The `T` of `impl<T, U> From<T> for U` isn't the one of a `Table<T>`.
            for p in params.iter().filter(|p| *p != of && self_ty.mentions(p)) {
                scope.types.insert(p.clone(), RustTy::Param(another_name(p, &|n| self_ty.mentions(n))));
            }

            self.follow_blanket(imp, of, &self_ty, &mut scope);
            scope.lifetimes = vec![OF_SELF.into()];
            params = match &self_ty {
                RustTy::Named(_, args) => {
                    args.iter().filter_map(|a| if let RustTy::Param(p) = a { Some(p.clone()) } else { None }).collect()
                }
                _ => vec![],
            };
        } else {
            // `impl Table<u8>` is about one kind of table.
            let of = imp.get("for").ok_or("a type is unknown")?;
            let kind = self.kind_called(&p.name).cloned();
            let is = self.type_for(of, &mut scope, kind)?;
            scope.self_ty = Some(self.follow_bounds(imp, is, &mut scope));
            scope.lifetimes = borrows(of, &[]).into_iter().filter_map(|b| b.0).collect();
        }

        let of = scope.self_ty.clone().unwrap_or(RustTy::Unit);

        // A `fmt::Error` is one of Nozomi's errors, which has its own methods.
        if of == RustTy::Error {
            return Ok(());
        }

        let trait_path = trait_id.and_then(|id| p.docs.declared(id)).map(|d| d.path.clone());
        let mut from_trait = None;
        let mut trait_docs = None;
        let mut is_order = false;
        let mut about_trait = TraitMethod::default();
        let mut is_of_std = false;
        let mut is_named = false;

        if let Some(id) = trait_id {
            let declared = p.docs.declared(id).ok_or("a trait is unknown")?;
            let short = declared.path.last().map(|s| s.as_str()).unwrap_or("");
            let std = STD.contains(&declared.path[0].as_str());
            // Operators are written as such.
            let is_operator = OPERATORS.iter().any(|o| o.0 == short && o.1 != FROM);

            is_of_std = std;
            is_order = std && short == "Ord";

            if std && (blanket || is_operator || OWN_WAY.contains(&short) && !is_order) {
                return Ok(());
            }

            // `crossbeam` gives every type a `deref`, which only who knows its trait can call.
            if blanket && !std && self.known_path(&p.docs, id, &declared.path).is_none() {
                return Ok(());
            }

            let public = self.trait_path(&p.docs, id).ok_or("its trait can't be named")?;

            if std && is_of_another_system(&public) {
                return Ok(());
            }

            let tr = imp.get("trait").ok_or("a trait is unknown")?;
            let args = self.args(tr, &scope)?;
            let used = self.used_trait(&declared.path).map(String::from);

            is_named = used.is_some();
            about_trait.name = used.clone().unwrap_or_else(|| public.clone());
            about_trait.is_known = std && KNOWN_TRAITS.contains(&short);

            if !std || used.is_some() || is_order {
                let origin = if declared.own { p.docs.clone() } else { self.docs(&declared.path[0])? };
                let own_id = if declared.own { Some(id) } else { origin.find(&declared.path) };

                if let Some(own_id) = own_id {
                    trait_docs = Some((origin, own_id));
                }
            }

            // What the type says itself is in the impl of the trait before this one.
            let before = match short {
                "DerefMut" => self.deref_target(p, &of, &scope).map(|t| ("Target", t)),
                "DoubleEndedIterator" => self.items_of(&of).map(|t| ("Item", t)),
                _ => None,
            };
            scope.associated.extend(before.map(|(name, t)| (name.to_string(), t)));

            from_trait = Some((rust_path(&public), args));
        }

        let mut unknown_parts = HashMap::new();

        for item in own {
            let ("assoc_type", t) = inner(item) else { continue };

            match t.has("type").map(|t| self.ty_behind(t, &scope)) {
                Some(Ok(t)) => drop(scope.associated.insert(name(item).into(), t)),
                Some(Err(why)) => drop(unknown_parts.insert(uses_part(name(item)), why)),
                None => {}
            }
        }

        // Nobody should be offered what the crate doesn't show.
        let is_offered = |item: &Json| !has_all_methods(&p.name) || !is_hidden(item);
        let own_items = own.iter().filter(|i| is_offered(i));
        let mut found: Vec<(&Json, Scope)> = own_items.map(|i| (*i, scope.clone())).collect();
        // `cmp` gives a number, as for every type of Nozomi. With `use Rust.std.cmp.Ord`, an `Ord.cmp a b`
        // is Rust's.
        found.retain(|(item, _)| !is_order || is_named || name(item) != "cmp");

        if let Some((docs, id)) = &trait_docs {
            let Some(item) = docs.item(*id) else { return Ok(()) };
            let (_, about) = inner(item);
            let mut scope = Scope { docs: docs.clone(), types: HashMap::new(), ..scope.clone() };

            if let Some((_, args)) = &from_trait {
                scope.types = type_params(about).into_iter().map(|p| p.0).zip(args.iter().cloned()).collect();
            }

            for id in ids(about.get("items")) {
                let Some(item) = docs.item(id) else { continue };

                if !own.iter().any(|o| name(o) == name(item)) {
                    found.push((item, scope.clone()));
                }
            }
        }

        // Rust allows no other one beside `impl<T, U: Raw<T>> MadeFrom<T> for U`, and what is `Raw`
        // for this type can say what is in its brackets.
        let only = from_trait.as_ref().filter(|_| blanket).and_then(|(_, args)| match &args[..] {
            [RustTy::Param(p)] => Some(p.clone()),
            _ => None,
        });
        let asked = only.as_ref().and_then(|p| self.impls_for(imp, p, &about_trait.name, &scope));
        let param = only.as_deref().unwrap_or_default();
        let of_impls = asked.map(|(family, tr)| self.from_impls(family, tr, p, &of, param));
        let is_open = of.any(&|t| matches!(t, RustTy::Param(_))) && !STD.contains(&p.docs.name.as_str());
        let whole = Some(&self_ty).filter(|_| !blanket && !is_open && is_one_of_several_forms(p, imp));

        let constant = if blanket { None } else { constant_in(p, imp) };

        // `impl<K: Ord, V> BTreeMap<K, V>`: a call of its methods asks this of the `K`.
        let asked_of_all = if blanket { vec![] } else { bounds_of(imp) };
        let of_all: Vec<Vec<String>> = params
            .iter()
            .map(|param| {
                let bounds = asked_of_all.iter().filter(|(p, _)| p == param).flat_map(|(_, bounds)| bounds);
                bounds.filter_map(|b| self.asked_trait(&p.docs, param, &bound(b)?, true)).collect()
            })
            .collect();
        // `impl<T: From<u8>> Take<T> for Coin`: this `T` is for each call to say.
        let mut by_call = bounds_of(imp);

        for (p, _) in by_call.iter_mut().filter(|_| blanket) {
            if let Some(RustTy::Param(own)) = scope.types.get(p) {
                *p = own.clone();
            }
        }

        by_call.retain(|(p, _)| !of.mentions(p));
        // The methods that ask the same are in one `impl`.
        let mut fns: Vec<(Vec<Vec<String>>, Vec<FnDef>)> = Vec::new();
        let mut wide = Vec::new();

        for (item, scope) in found {
            let item = &*with_own_names(item, &scope);
            let n = name(item).to_string();
            let (kind, data) = inner(item);

            if !matches!(kind, "function" | "assoc_const") || !wanted(&n) {
                continue;
            }

            let earlier = taken.get(&n).map(|t| t.as_slice()).unwrap_or_default();
            // `From` can be there once for each type it converts from.
            let again = earlier.iter().find(|e| trait_id.is_some() && e.of_trait == trait_path);
            let first_of_trait = again.map(|e| format!("{}.{}", p.name, e.key));
            let again = again.is_some();
            // What the type has itself comes before what a trait gives it, and the file of a call
            // says which trait it means. A bound that isn't seen here keeps a general impl of the
            // same trait away from this type, or Rust wouldn't allow both.
            let is_covered = earlier.iter().any(|e| {
                let same = e.of_trait == trait_path;
                (same || e.of_trait.is_none()) && e.of.covers(&of) && (!same || of.covers(&e.of))
            });

            // `FileExt.lock file` calls the one of the trait, also if a `File` has a `lock` itself.
            let is_behind = is_covered && !again && trait_id.is_some() && is_named || is_order && n == "cmp";

            if is_covered && !again && !is_behind {
                continue;
            }

            // Rust has it without a `use` only if the type's own `impl` writes it.
            let is_provided = is_of_std && !is_order && !own.iter().any(|o| name(o) == n);
            let version = earlier.iter().filter(|e| is_by_use(&e.key) == is_provided).count();
            let key = match is_provided {
                _ if is_behind => behind_own(&n, earlier.len()),
                true => by_use(&n, version),
                false => numbered(&n, version),
            };
            let first = format!("{}.{n}", p.name);
            let path = Path::Method(of.clone(), from_trait.clone(), n.clone());

            let made = match data.get("type").filter(|_| kind == "assoc_const") {
                // `Iso8601.DATE`, whose type has another number than an `Iso8601`. Only Rust knows it.
                Some(t) if constant.is_some() && self.ty(t, &scope).as_ref() == Ok(&of) => {
                    let path = Path::Free(format!("{}::{n}", self.crates.types[&p.name].path));
                    let made = self.with_another(p, constant.unwrap_or_default());
                    let (def, f) = self.value(&key, path, made);
                    Ok((FnDef { is_const: true, ..def }, f))
                }
                Some(t) => self
                    .ty(t, &scope)
                    .map(|t| self.value(&key, path, t))
                    .map(|(def, f)| (FnDef { is_const: true, ..def }, f)),
                None => match constant {
                    Some(param) => {
                        let of = crate::link::short_name(&p.name);
                        Err(format!("it is for a `{of}` with another `{param}`"))
                    }
                    None => self.signature(item, &key, path, &scope),
                },
            };

            let (mut def, mut f) = match made {
                Ok(x) => x,
                Err(_) if is_behind => continue,
                Err(why) => {
                    // `Self::Err` can be a type that nobody can name.
                    let why = unknown_parts.get(&why).cloned().unwrap_or(why);

                    if trait_id.is_some() {
                        let known = &mut self.crates.trait_methods;
                        let i = (0..).find(|i| !known.contains_key(&refused_key(&first, *i))).unwrap_or(0);
                        let about = TraitMethod { refused: Some(why.clone()), ..about_trait.clone() };
                        known.insert(refused_key(&first, i), about);
                    }

                    if earlier.is_empty() || again {
                        self.refused.entry(first).or_insert(why);
                    }

                    continue;
                }
            };
            add_generics(&mut def, &mut f, &of, &by_call);

            // `impl<'a, T: Into<Cow<'a, str>>> From<T> for Span<'a>`: a `Span` can keep the text.
            for g in &mut f.generics {
                let mut asked = by_call.iter().filter(|b| b.0 == g.name).flat_map(|b| &b.1).filter_map(|b| bound(b));
                g.takes_string |= asked.any(|b| self.is_made_from_string(&p.docs, &b));
            }

            if let Some(sig) = data.get("sig").filter(|_| !by_call.is_empty()) {
                let inputs = sig.get("inputs").map(Json::items).unwrap_or_default();
                let kept = lends(inputs, sig.get("output").unwrap_or(&Json::Null), &scope.lifetimes, &by_call, &[]);
                f.lends.extend(kept.into_iter().map(|l| l.0));
                f.lends.sort_unstable();
                f.lends.dedup();
            }

            f.asks.extend(self.asks(&asked_of_all, &scope));

            if !blanket {
                let around = told(imp);
                f.told.is.extend(around.is);
                f.told.inside.extend(around.inside);
            }

            if let Some((param, item)) = only.as_ref().zip(of_impls.clone()).filter(|(p, _)| def.generics.contains(p)) {
                let items = vec![item];
                def.bounds.push(Bound { param: param.clone(), traits: vec![], places: vec![], items });
            }

            // `impl<S: Send + Sync> Router<S>`
            if let Some(inputs) = data.get("sig").and_then(|sig| sig.get("inputs")) {
                f.to_threads.extend(to_threads(inputs.items(), &asked_of_all, &p.docs));
            }

            let one_of_many = trait_id.is_some() && def.receiver.is_none() && def.params.len() == 1;

            if again && one_of_many {
                first_of_trait.and_then(|first| self.crates.fns.get_mut(&first)).map(|fs| fs.push(f));
                continue;
            }

            if is_covered && !is_behind {
                continue;
            }

            // The `I` of `fn from_iter<I: IntoIterator<Item = T>>(iter: I)` isn't the `T` of the trait.
            let takes_it = type_params(data).is_empty();
            let is_clear = only.is_some()
                || is_from_any(imp)
                || self.from_lists.contains(&p.name)
                || !takes_it && has_trait_once(p, trait_id);

            let mut versions = vec![f];

            if one_of_many && !is_clear && from_trait.as_ref().is_some_and(|t| !t.1.is_empty()) {
                // The argument says which one is meant.
                def.generics.push(FROM_PARAM.into());
                def.params = vec![self.param("from".into(), &RustTy::Param(FROM_PARAM.into()))];
                def.walks.clear();

                // It also says what the `T` of an `impl<T> From<Metres<T>> for Feet<T>` is, and what the
                // numbers in `Position.from (3, 4)` are.
                let is_known = is_open || !of.any(&|t| matches!(t, RustTy::Param(_)));

                if let (true, Some(path), Some(tr)) = (is_known && takes_it, &trait_path, trait_id) {
                    let family = format!("{IMPLS}{}>.{}", path.join("."), path.last().expect("it has a name"));
                    let items = vec![self.from_impls(family, tr, p, whole.unwrap_or(&of), FROM_PARAM)];
                    def.bounds.push(Bound { param: FROM_PARAM.into(), traits: vec![], places: vec![], items });
                }

                // `DateTime.from time` can be a `DateTime<Utc>` and a `DateTime<Local>`.
                if let Some(whole) = whole {
                    def.ret = Some(written_type(whole));
                    let path = Path::Method(whole.clone(), None, n.clone());
                    let params = vec![RustTy::Param(ANY_FORM.into())];
                    versions.insert(0, RustFn { path, params, ..versions[0].clone() });
                }
            }

            let one = OneTaken { of_trait: trait_path.clone(), of: of.clone(), key: key.clone() };
            taken.entry(n.clone()).or_default().push(one);
            self.refused.remove(&first);

            if matches!(of, RustTy::Duration(_)) && def.receiver.take().is_some() {
                self.method_of_own_type(&n, def, versions.remove(0));
                continue;
            }

            let full = format!("{}.{key}", p.name);

            if trait_id.is_some() {
                self.crates.trait_methods.insert(full.clone(), about_trait.clone());
            }

            let is_wide = versions.len() > 1;
            self.crates.fns.insert(full, versions);

            if is_wide {
                wide.push(def);
                continue;
            }

            let mut asked = of_all.clone();

            let by_method = self.asked_around(data, &scope);

            for (param, traits) in params.iter().zip(&mut asked) {
                traits.extend(by_method.iter().filter(|(p, _)| p == param).map(|(_, tr)| tr.clone()));
                traits.sort();
                traits.dedup();
            }

            match fns.iter_mut().find(|(a, _)| *a == asked) {
                Some((_, same)) => same.push(def),
                None => fns.push((asked, vec![def])),
            }
        }

        if !wide.is_empty() {
            let bound = |param| Bound { param, traits: vec![], places: vec![], items: vec![] };
            self.items.push(Stmt::Impl(ImplDef {
                trait_name: None,
                ty: written_type(&self_ty),
                bounds: self_ty.names().into_iter().map(bound).collect(),
                items: vec![Stmt::Fns { rec: false, fns: wide }],
                span: self.span.clone(),
            }));
        }

        for (asked, fns) in fns {
            let bounds = params.iter().zip(asked);
            self.items.push(Stmt::Impl(ImplDef {
                trait_name: None,
                ty: match &of {
                    RustTy::Duration(_) => Type::Path { segments: vec![p.name.clone()], args: vec![] },
                    of => written_type(of),
                },
                bounds: bounds
                    .map(|(p, traits)| Bound { param: p.clone(), traits, places: vec![], items: vec![] })
                    .collect(),
                items: vec![Stmt::Fns { rec: false, fns }],
                span: self.span.clone(),
            }));
        }

        Ok(())
    }

    /// The type of `p` with a number in place of `param` that only Rust knows. A program can keep its
    /// value and give it to a crate, and that is all.
    fn with_another(&mut self, p: &Pending, param: &str) -> RustTy {
        let name = format!("{}(another {param}){PRIVATE}", p.name);

        if !self.crates.types.contains_key(&name) {
            self.add_type(&name, "", true, p.docs.clone(), p.id);
            self.queue.pop();
            self.crates.types.get_mut(&name).expect("it was just added").path = "_".into();
        }

        RustTy::Named(name, vec![])
    }

    /// What `param` and `of` have to do with each other: one of the impls of this trait for `p` has
    /// both.
    fn from_impls(&mut self, family: String, tr: Id, p: &Pending, of: &RustTy, param: &str) -> (String, Type) {
        self.impls_asked.push((family.clone(), p.docs.clone(), tr, p.id));
        self.crates.families.entry(family.clone()).or_default();
        let args = vec![of.clone(), RustTy::Param(param.into())];
        (SAME.to_string(), written_type(&RustTy::Tuple(vec![RustTy::Assoc(family, args), RustTy::Unit])))
    }

    /// The trait that `impl<T, U: Raw<T>> MadeFrom<T> for U` asks of its `U` with this `T`, and the
    /// name of the family with its impls.
    fn impls_for(&self, imp: &Json, param: &str, of: &str, scope: &Scope) -> Option<(String, Id)> {
        let own = imp.has("blanket_impl")?.get("generic")?.str()?;
        let is_it = |t: &Json| {
            let name = t.get("generic").and_then(Json::str);
            name.is_some_and(|n| matches!(scope.types.get(n), Some(RustTy::Param(p)) if p == param) || n == param)
        };

        for b in bounds_of(imp).iter().filter(|b| b.0 == own).flat_map(|b| &b.1).filter_map(|b| bound(b)) {
            let Some(tr) = b.id.filter(|_| only_type_arg(b.args).is_some_and(is_it)) else { continue };

            // Another crate can have more impls.
            if let Some(d) = scope.docs.declared(tr).filter(|d| d.own) {
                let short = crate::link::short_name(of).rsplit("::").next().unwrap_or(of);
                return Some((format!("{IMPLS}{}>.{short}", d.path.join(".")), tr));
            }
        }

        None
    }

    /// Where the program can name an item of a crate.
    fn public_path(&mut self, docs: &Docs, id: Id, declared: &[String]) -> Option<String> {
        self.known_path(docs, id, declared).or_else(|| self.public_unlisted(declared))
    }
    fn known_path(&mut self, docs: &Docs, id: Id, declared: &[String]) -> Option<String> {
        let here = docs.public(id).filter(|_| self.is_known(&docs.name)).map(String::from);
        here.or_else(|| self.public_elsewhere(declared)).map(|p| self.as_seen(p))
    }

    /// The path of an item in a crate that only other crates use: `hybrid_array::Array`.
    fn public_unlisted(&mut self, declared: &[String]) -> Option<String> {
        let krate = &declared[0];
        let file = self.package.as_ref()?.file(krate)?.clone();
        let docs = self.docs(krate).ok()?;
        let path = docs.find(declared).and_then(|id| docs.public(id)).map(String::from)?;
        let crates = &mut self.crates.libraries.crates;

        if !crates.iter().any(|(name, _)| name == krate) {
            crates.push((krate.clone(), file));
        }

        Some(path)
    }

    /// Can the program name what is in this crate?
    fn is_known(&self, krate: &str) -> bool {
        self.lists(krate) || self.seen_in.contains_key(krate)
    }

    fn public_elsewhere(&mut self, declared: &[String]) -> Option<String> {
        if self.is_known(&declared[0]) {
            let docs = self.docs(&declared[0]).ok()?;
            return docs.find(declared).and_then(|id| docs.public(id)).map(String::from);
        }

        // `toml` shows some types of `toml_datetime`, which the program doesn't list.
        let known = self.docs.values().flatten().filter(|docs| self.is_known(&docs.name));
        known.filter_map(|docs| docs.reexport(declared)).min().map(String::from)
    }
}

/// Does this trait or one of its methods need a `Default`? Its derive can write that too, as the
/// one of `prost::Message` does.
fn asks_for_default(docs: &Docs, tr: Id) -> bool {
    let Some((_, about)) = docs.item(tr).map(inner) else { return true };
    let is_default = |json: &Json| json.get("path").and_then(Json::str).is_some_and(|p| p.ends_with("Default"));
    let methods = ids(about.get("items"));
    about.any(&is_default) || methods.iter().filter_map(|id| docs.item(*id)).any(|item| item.any(&is_default))
}

fn integer_name(t: &RustTy) -> Option<&str> {
    match t {
        RustTy::Prim(name) if crate::lower::INTS.contains(&name.as_str()) => Some(name),
        _ => None,
    }
}

/// Is this the `T` of an impl, or a borrow of it?
pub(super) fn is_any_type(t: &Json) -> bool {
    match t.get("borrowed_ref").and_then(|t| t.get("type")) {
        Some(t) => is_any_type(t),
        None => t.has("generic").is_some(),
    }
}

/// The parameter of the type that is a constant in an `impl Iso8601<DATE>`. The usual one, such as
/// the `DEFAULT` of `{ Config::DEFAULT.encode() }`, doesn't count.
fn constant_in<'j>(p: &'j Pending, imp: &Json) -> Option<&'j str> {
    let params = inner(p.docs.item(p.id)?).1.get("generics")?.get("params")?;
    let params = params.items().iter().filter(|p| p.get("kind").is_some_and(|k| k.get("lifetime").is_none()));
    let args = imp.get("for")?.get("resolved_path")?.has("args")?.get("angle_bracketed")?.get("args")?;
    let args = args.items().iter().filter(|a| a.get("lifetime").is_none());
    let own = bounds_of(imp);

    params.zip(args).find_map(|(param, arg)| {
        let usual = param.get("kind")?.get("const")?.has("default").and_then(Json::str)?;
        let given = arg.get("const")?.get("expr").and_then(Json::str)?;
        let is_usual = usual.split(|c: char| !c.is_alphanumeric() && c != '_').any(|word| word == given);
        (is_name(given) && !is_usual && !own.iter().any(|p| p.0 == given)).then_some(name(param))
    })
}

/// Does this type have `From` for another form of it too, as `DateTime<Utc>` and `DateTime<Local>` do?
fn is_one_of_several_forms(p: &Pending, imp: &Json) -> bool {
    let is_from = |imp: &Json| imp.has("trait").is_some_and(is_from);
    let all = ids(p.docs.item(p.id).and_then(|i| inner(i).1.get("impls")));
    let mut others = all.iter().filter_map(|id| p.docs.item(*id)).map(|i| inner(i).1);

    is_from(imp)
        && others.any(|other| {
            let is_one = other.has("blanket_impl").is_none() && is_from(other) && is_for_the_type(other, p.id);
            is_one && other.get("for") != imp.get("for")
        })
}

/// Is there just one impl of this trait for the type?
fn has_trait_once(p: &Pending, tr: Option<Id>) -> bool {
    let all = ids(p.docs.item(p.id).and_then(|i| inner(i).1.get("impls")));
    let all = all.iter().filter_map(|id| p.docs.item(*id)).map(|i| inner(i).1);
    all.filter(|imp| imp.has("trait").and_then(|t| t.get("id")).and_then(id) == tr).count() == 1
}

/// The `T` of `impl From<T>`.
fn made_from(imp: &Json) -> Option<&Json> {
    let args = imp.get("trait")?.has("args")?.get("angle_bracketed")?.get("args")?;
    args.items().first()?.get("type")
}

/// Is it `impl<E: Error> From<E>`, where `from` is that `E`?
fn is_from_any_error(docs: &Docs, imp: &Json, from: &Json) -> bool {
    let Some(from) = from.get("generic").and_then(Json::str) else { return false };
    // `anyhow` calls that trait `StdError`.
    let is_error = |b: Bounded| {
        let declared = b.id.and_then(|id| docs.declared(id));
        declared.is_some_and(|d| d.path == ["core", "error", "Error"])
    };
    let asks = |bounds: &[&Json]| bounds.iter().filter_map(|b| bound(b)).any(is_error);
    bounds_of(imp).iter().any(|(param, bounds)| param == from && asks(bounds))
}
/// The same with a trait of a crate, as the `impl<E: Diagnostic> From<E> for Report` of `miette` has one.
fn takes_any_with_trait(docs: &Docs, imp: &Json, from: &Json) -> bool {
    let Some(own) = from.get("generic").and_then(Json::str) else { return false };
    let is_of_crate = |b: Bounded| {
        let declared = b.id.and_then(|id| docs.declared(id));
        declared.is_some_and(|d| d.kind == "trait" && !STD.contains(&d.path[0].as_str()))
    };
    let asks = |bounds: &[&Json]| bounds.iter().filter_map(|b| bound(b)).any(is_of_crate);
    is_from_any_error(docs, imp, from) || bounds_of(imp).iter().any(|(param, bounds)| param == own && asks(bounds))
}
/// This function as if the parameters of its `impl` were its own.
fn with_generics_of<'j>(item: &'j Json, imp: &Json) -> Cow<'j, Json> {
    let mut item = item.clone();
    let own = item.at_mut(&["inner", "function", "generics"]);

    if let Some((own, all)) = own.zip(imp.get("generics")) {
        *own = all.clone();
    }

    Cow::Owned(item)
}

/// The name of a private type in this one, which only its crate can write.
fn hidden_in(t: &RustTy) -> Option<String> {
    match t {
        RustTy::Named(name, _) if name.contains(".(") && !name.starts_with("Rust.(") => Some(name.clone()),
        // What a private type gives is another type.
        RustTy::Assoc(..) => None,
        t => t.parts().into_iter().find_map(hidden_in),
    }
}
/// Why there is nothing in a crate that starts with `#![cfg(windows)]`.
fn only_for(cfg: &str) -> String {
    let system = match cfg {
        "windows" | "target_os = \"windows\"" => "Windows",
        "target_os = \"linux\"" => "Linux",
        "target_os = \"macos\"" => "macOS",
        _ => return format!("has nothing for this computer: it is only for `{cfg}`"),
    };
    format!("is only for {system}")
}
/// Why `Rust.hyper.util.service.(ServiceFn)` can't be there.
fn is_private(name: &str) -> String {
    let short = name.rsplit(".(").next().unwrap_or(name).trim_end_matches(')');
    let krate = name.split('.').nth(1).unwrap_or_default();
    format!("the type `{short}` can't be named: it is private in the crate `{krate}`")
}
/// Leaves out what a type has in its brackets and nobody has to write: what is as usual, and
/// what the name of its kind says.
fn without<T>(all: Vec<T>, about: &Json, changed: &[(usize, RustTy)]) -> Vec<T> {
    let params = type_params(about);
    let is_known = |i: usize| params.get(i).is_some_and(|p| p.1) || changed.iter().any(|c| c.0 == i);
    all.into_iter().enumerate().filter(|(i, _)| !is_known(*i)).map(|(_, t)| t).collect()
}

/// The type parameters of an impl belong to each function made from it.
fn add_generics(def: &mut FnDef, f: &mut RustFn, of: &RustTy, bounds: &[(String, Vec<&Json>)]) {
    for (p, bounds) in bounds {
        // One that only the result has, as in `Vault.empty`, is for the program to say.
        if !f.params.iter().chain([&f.ret]).any(|t| t.mentions(p)) {
            continue;
        }

        def.generics.push(p.clone());

        // One in the type itself is what the value has: `String`.
        if !of.any(&|t| matches!(t, RustTy::Named(..)) && t.mentions(p)) {
            let text = text_as(p, bounds, f.params.iter(), &f.ret);
            f.generics.push(Generic {
                name: p.clone(),
                text,
                is_free: bounds.is_empty(),
                is_carried: bounds.is_empty(),
                function: None,
                like: None,
                made_of: vec![],
                is_array: false,
                takes_string: false,
                is_lent: false,
                is_awaited: false,
                of_any_length: None,
            });
        }
    }
}

/// Which types in the brackets of the type that an impl is for must have this trait too.
fn parameters_with(imp: &Json, tr: &str) -> Vec<bool> {
    let bounds = bounds_of(imp);
    let has = |t: &Json| {
        let own = t.get("type").and_then(|t| t.get("generic")).and_then(Json::str);
        let bounds = bounds.iter().find(|b| Some(b.0.as_str()) == own).map(|b| b.1.as_slice());
        bounds.unwrap_or_default().iter().filter_map(|b| bound(b)).any(|b| b.trait_ == tr)
    };
    let args = imp.get("for").and_then(|t| t.get("resolved_path")?.has("args")?.get("angle_bracketed")?.get("args"));
    let args = args.map(|a| a.items()).unwrap_or_default();
    args.iter().filter(|a| a.get("lifetime").is_none()).map(has).collect()
}

fn on_threads(imp: &Json) -> OnThreads {
    OnThreads {
        never: imp.get("is_negative").is_some_and(Json::is_true),
        send_if: parameters_with(imp, "Send"),
        sync_if: parameters_with(imp, "Sync"),
    }
}

/// Is this a function for which the default `fn(I) -> R` of a type can stand?
fn is_as_plain(t: &RustTy, default: &RustTy) -> bool {
    match (t, default) {
        (RustTy::Fn(ps, ret, _), RustTy::Fn(own, gives, called)) => called.is_plain && ps == own && ret == gives,
        _ => false,
    }
}
fn uses_part(name: &str) -> Refused {
    format!("it uses the associated type `{name}`")
}

/// The type parameters of an item that a call works out, with their bounds.
pub(super) fn bounds_of(data: &Json) -> Vec<(String, Vec<&Json>)> {
    let all = data.get("generics");
    let list = |key: &str| all.and_then(|g| g.get(key)).map(|p| p.items()).unwrap_or_default();
    let mut out = Vec::new();

    for p in list("params") {
        let about = match p.get("kind").and_then(Json::only) {
            Some(("type", about)) => about,
            Some(("const", _)) => {
                out.push((name(p).to_string(), vec![]));
                continue;
            }
            _ => continue,
        };

        if about.get("is_synthetic").is_some_and(Json::is_true) {
            continue;
        }

        let own = name(p);
        let mut bounds: Vec<&Json> = about.get("bounds").map(|b| b.items()).unwrap_or_default().iter().collect();

        bounds.extend(asked_where(data, own));
        out.push((own.to_string(), bounds));
    }

    out
}

/// The trait of an operator that a derive of this name gives a type.
fn operator_of_derive(derive: &str) -> Option<&'static str> {
    let is_other = matches!(derive, "PartialEq" | "From" | "Index" | "IndexMut");
    OPERATORS.iter().map(|o| o.0).find(|tr| *tr == derive && !is_other)
}

/// The method of an operator: `add_assign` for `AddAssign`.
fn snake_case(tr: &str) -> String {
    let words = tr.char_indices().flat_map(|(i, c)| (i > 0 && c.is_uppercase()).then_some('_').into_iter().chain([c]));
    words.map(|c| c.to_ascii_lowercase()).collect()
}

/// The crate and the name in `strum::EnumIter`.
fn ends(path: &str) -> (&str, &str) {
    (path.split("::").next().unwrap_or(path), path.rsplit("::").next().unwrap_or(path))
}

/// What a `where` of this item asks of the type parameter `own`.
fn asked_where<'j>(data: &'j Json, own: &str) -> Vec<&'j Json> {
    let is_own = |t: &Json| t.get("generic").and_then(Json::str) == Some(own);
    predicates(data).filter(|(t, _)| is_own(t)).flat_map(|(_, bounds)| bounds).collect()
}

/// Each type in the `where` of this item, with its bounds.
fn predicates(data: &Json) -> impl Iterator<Item = (&Json, &[Json])> {
    let all = data.get("generics").and_then(|g| g.get("where_predicates")).map(|p| p.items()).unwrap_or_default();
    let all = all.iter().filter_map(|w| w.get("bound_predicate"));
    all.filter_map(|w| Some((w.get("type")?, w.get("bounds")?.items())))
}

/// What a method asks of the type parameters around it.
fn bounds_of_others(data: &Json) -> Vec<(String, Vec<&Json>)> {
    let own = type_params(data);
    let others = predicates(data).filter_map(|(t, bounds)| {
        let name = t.get("generic")?.str()?;
        let is_own = own.iter().any(|p| p.0 == name);
        (!is_own).then(|| (name.to_string(), bounds.iter().collect()))
    });
    others.collect()
}

/// What the traits in this signature or `impl` can say about its type parameters.
fn told(t: &Json) -> Told {
    let is_mark = |b: &&Json| bound(b).is_none_or(|b| ["Send", "Sync", "Unpin", "Sized"].contains(&b.trait_.as_str()));
    let mut all = bounds_of(t);
    all.extend(bounds_of_others(t));
    all.retain(|(_, bounds)| !bounds.iter().all(is_mark));
    let mut is = Vec::new();
    in_traits(t, &mut is);
    // `where Vec<T>: Shape`
    let others = predicates(t).filter(|(of, _)| of.get("generic").is_none());
    others.for_each(|(of, _)| generics_in(of, &mut is));
    Told { is, inside: all.into_iter().map(|b| b.0).collect() }
}

fn in_traits(t: &Json, names: &mut Vec<String>) {
    match t {
        Json::Array(all) => all.iter().for_each(|t| in_traits(t, names)),
        Json::Object(fields) => {
            if let Some(args) = t.get("trait").and_then(|t| t.get("args")) {
                generics_in(args, names);
            }
            fields.iter().for_each(|f| in_traits(&f.1, names));
        }
        _ => {}
    }
}

fn generics_in(t: &Json, names: &mut Vec<String>) {
    match t {
        Json::Array(all) => all.iter().for_each(|t| generics_in(t, names)),
        Json::Object(fields) => {
            names.extend(t.get("generic").and_then(Json::str).map(String::from));
            fields.iter().for_each(|f| generics_in(&f.1, names));
        }
        _ => {}
    }
}

/// The name of a type parameter for what is in `own`, if all that a function
/// says about `own` is that a `for` can go over it, and if it uses the types that
/// come from that: `J::Item` or `J::IntoIter`.
fn items_of(own: &str, bounds: &[&Json], data: &Json) -> Option<String> {
    const ITERATORS: [&str; 4] = ["IntoIterator", "Iterator", "DoubleEndedIterator", "ExactSizeIterator"];

    let bounds: Vec<_> = bounds.iter().filter_map(|b| bound(b)).filter(|b| b.trait_ != "Sized").collect();
    let is_iterator = |b: &Bounded| ITERATORS.contains(&b.trait_.as_str()) && b.args.is_none();
    let is_used = || data.any(&|t| t.get("qualified_path").is_some_and(|p| is_part_of(p, own)));
    (!bounds.is_empty() && bounds.iter().all(is_iterator) && is_used()).then(|| format!("{own}Item"))
}

/// The type of all numbers in these types, if there is one and it is an integer.
fn only_integer(types: &[&Json]) -> Option<String> {
    fn numbers<'a>(t: &'a Json, out: &mut Vec<&'a str>) {
        match t {
            Json::Object(fields) => {
                for (key, value) in fields {
                    match value.str().filter(|_| key == "primitive") {
                        Some(n) if crate::lower::INTS.contains(&n) || matches!(n, "f32" | "f64") => out.push(n),
                        _ => numbers(value, out),
                    }
                }
            }
            Json::Array(all) => all.iter().for_each(|t| numbers(t, out)),
            _ => {}
        }
    }

    let mut found = Vec::new();
    types.iter().for_each(|t| numbers(t, &mut found));
    let one = *found.first()?;
    (!one.starts_with('f') && found.iter().all(|n| *n == one)).then(|| one.to_string())
}

/// Is this an `impl Trait for &mut Type`?
/// The type on the right of an operator, as in `impl Div<&Path> for Path`.
pub(super) fn right_of(imp: &Json) -> Option<&Json> {
    let args = imp.has("trait")?.has("args")?.get("angle_bracketed")?.get("args")?;
    args.items().first()?.get("type")
}
/// The number of this type, or of the one in this borrow.
pub(super) fn type_behind(t: &Json) -> Option<Id> {
    let t = t.get("borrowed_ref").and_then(|t| t.get("type")).unwrap_or(t);
    t.get("resolved_path")?.get("id").and_then(id)
}

/// A trait for functions that `rustdoc` hides the impls of, as `futures` has one:
/// `trait FnOnce1<A> { type Output; fn call_once(self, arg: A) -> Self::Output; }`.
fn family_of_functions(docs: &Docs, tr: &Json, wanted: &str) -> Option<RustFamily> {
    const MADE: &str = "Made";

    let params: Vec<String> = type_params(tr).into_iter().map(|p| p.0).collect();
    let mut functions = ids(tr.get("items")).into_iter().filter_map(|id| docs.item(id)).map(inner);

    functions.find(|(kind, about)| {
        let Some(sig) = about.get("sig").filter(|_| *kind == "function") else { return false };
        let takes = sig.get("inputs").map(|i| i.items()).unwrap_or_default().iter().skip(1);
        let takes = takes.map(|i| i.items().get(1).and_then(|t| t.get("generic")).and_then(Json::str));
        let gives = sig.has("output").and_then(|t| t.get("qualified_path"));

        !params.is_empty()
            && takes.eq(params.iter().map(|p| Some(p.as_str())))
            && gives.is_some_and(|p| is_part_of(p, "Self") && p.get("name").and_then(Json::str) == Some(wanted))
    })?;

    let takes: Vec<RustTy> = params.iter().cloned().map(RustTy::Param).collect();
    let made = RustTy::Param(MADE.into());
    let mut args = vec![RustTy::Fn(takes.clone(), made.clone().boxed(), Called::default())];
    args.extend(takes);
    Some(RustFamily { params: [params, vec![MADE.into()]].concat(), args, is: made })
}

/// What traits in a private module say, as `rustdoc` hides their impls: the `T::Item` of a tuple
/// such as `(T, T)`, which `tuple_windows` and `collect_tuple` of `itertools` make, and the `T::Output`
/// of a Result or an Option in `try_reduce` and the like of `rayon`.
fn families_of_private_traits(of: &[String]) -> Vec<RustFamily> {
    const ITEM: &str = "Item";

    if of == ["rayon", "iter", "private", "Try"] {
        let [item, error] = [ITEM, "Error"].map(|name| RustTy::Param(name.into()));
        let result = RustTy::Result(item.clone().boxed(), error.boxed());
        let option = RustTy::Option(item.clone().boxed());

        return vec![
            RustFamily { params: vec![ITEM.into(), "Error".into()], args: vec![result], is: item.clone() },
            RustFamily { params: vec![ITEM.into()], args: vec![option], is: item },
        ];
    }

    if of != ["itertools", "tuple_impl", "TupleCollect"] {
        return vec![];
    }

    let of_size = |size| {
        let args = vec![RustTy::Tuple(vec![RustTy::Param(ITEM.into()); size])];
        RustFamily { params: vec![ITEM.into()], args, is: RustTy::Param(ITEM.into()) }
    };
    (2..=12).map(of_size).collect()
}

/// Is this `<own as Trait>::Name`?
fn is_part_of(path: &Json, own: &str) -> bool {
    path.get("self_type").and_then(|t| t.get("generic")).and_then(Json::str) == Some(own)
}

/// `J::Item: Debug`: what a function wants of the items of its `own`.
fn bounds_of_items<'a>(own: &str, data: &'a Json) -> Vec<&'a Json> {
    let all = data.get("generics").and_then(|g| g.get("where_predicates")).map(|p| p.items()).unwrap_or_default();
    let all = all.iter().filter_map(|w| w.get("bound_predicate"));
    let about = all.filter(|w| w.get("type").and_then(|t| t.get("qualified_path")).is_some_and(|p| is_part_of(p, own)));
    about.flat_map(|w| w.get("bounds").map(|b| b.items()).unwrap_or_default()).collect()
}

/// In the name of a type that only one argument says, as in `Output of F`.
const OF_ONE: &str = " of ";

fn of_one(t: &RustTy) -> Vec<String> {
    t.names().into_iter().filter(|name| name.contains(OF_ONE)).collect()
}

/// What a `Self` borrows that can be any type, as in `impl<T: Iterator> Itertools for T`.
const OF_SELF: &str = "'Self";

/// The lifetimes and type parameters in a type, `None` for a lifetime that is
/// left out. `true`: behind another borrow.
fn borrows(t: &Json, of_self: &[String]) -> Vec<(Option<String>, bool)> {
    fn walk(t: &Json, inside: bool, of_self: &[String], out: &mut Vec<(Option<String>, bool)>) {
        let mut found = |name: &str| out.push((Some(name).filter(|n| *n != "'_").map(String::from), inside));

        match t {
            Json::Array(items) => items.iter().for_each(|t| walk(t, inside, of_self, out)),
            Json::Object(fields) => {
                for (key, value) in fields {
                    match (key.as_str(), value) {
                        ("generic", Json::Str(name)) if name == "Self" => of_self.iter().for_each(|n| found(n)),
                        ("generic" | "lifetime" | "outlives", Json::Str(name)) => found(name),
                        _ => {}
                    }
                }

                for (key, value) in fields {
                    if key == "borrowed_ref" {
                        if matches!(value.get("lifetime"), None | Some(Json::Null)) {
                            out.push((None, inside));
                        } else if let Some(name) = value.get("lifetime").and_then(Json::str) {
                            out.push((Some(name).filter(|n| *n != "'_").map(String::from), inside));
                        }

                        value.get("type").into_iter().for_each(|t| walk(t, true, of_self, out));
                    } else {
                        walk(value, inside, of_self, out);
                    }
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    walk(t, false, of_self, &mut out);
    out
}

/// Can what a function gives have no borrow of what it gets, as in `Fn(&T) -> R`? With a lifetime
/// that has a name it could, and so could an `R` of a `Fn(T) -> R`, whose `T` can be a borrow.
fn is_brief(inputs: &[Json], gives: Option<&Json>) -> bool {
    let is_lifetime = |n: &Option<String>| n.as_ref().is_none_or(|n| n.starts_with('\''));
    let has_lifetime = |t: &Json| borrows(t, &[]).iter().any(|(n, _)| is_lifetime(n));
    let is_lent = |t: &Json| match t.get("borrowed_ref") {
        Some(b) => b.has("lifetime").is_none(),
        None => !t.any(&|t| t.get("generic").is_some()),
    };
    inputs.iter().all(is_lent) && !gives.is_some_and(has_lifetime)
}

/// Does this function take only the borrows of one lifetime: `impl Fn(&'a str)`, but not
/// `impl for<'a> Fn(&'a str)`?
fn takes_one_lifetime(asked: &Json, inputs: &[Json]) -> bool {
    let own = asked.get("trait_bound").unwrap_or(asked).get("generic_params").map(|p| p.items()).unwrap_or_default();
    let is_outer = |n: &str| n.starts_with('\'') && n != "'static" && !own.iter().any(|p| name(p) == n);
    inputs.iter().flat_map(|t| borrows(t, &[])).any(|b| b.0.is_some_and(|n| is_outer(&n)))
}

/// The arguments that a result borrows from, as the signature says it. A
/// lifetime that is left out is the one of `self`, or the only one there is. With `true`, the
/// result only leads to that borrow, as a `&View<'a>` does.
fn lends(
    inputs: &[Json],
    to: &Json,
    of_self: &[String],
    generics: &[(String, Vec<&Json>)],
    asked_of_self: &[&Json],
) -> Vec<((usize, bool), bool)> {
    let args: Vec<_> = inputs.iter().enumerate().filter_map(|(i, x)| Some((i, x.items().get(1)?))).collect();
    let with_place =
        |i: usize, all: Vec<(Option<String>, bool)>| all.into_iter().map(move |(n, inside)| (i, n, inside));
    let all: Vec<_> = args.iter().flat_map(|(i, t)| with_place(*i, given(t, of_self, generics))).collect();
    let written: Vec<_> = args.iter().flat_map(|(i, t)| with_place(*i, borrows(t, of_self))).collect();
    let is_lifetime = |n: &Option<String>| n.as_ref().is_none_or(|n| n.starts_with('\''));
    let mut out = Vec::new();

    // `T: Deserialize<'de>` can be made of borrows for `'de`.
    // `C: FromIterator<Self::Item>` is made of what `self` has.
    let of_bounds = |name: &String| lifetimes_of_bounds(name, of_self, generics);
    let named = borrows(to, of_self);
    let of_bounds = named.iter().filter_map(|b| b.0.as_ref()).flat_map(of_bounds).map(|b| (b.0, false));
    let of_bounds: Vec<_> = of_bounds.collect();
    // `collect_tuple<T>(self) -> Option<T> where Self: Iterator<Item = T::Item>`
    let is_in_self = asked_of_self.iter().flat_map(|b| borrows(b, &[])).any(|b| b.0.is_some() && named.contains(&b));
    let of_items = of_self.iter().filter(|_| is_in_self).map(|n| (Some(n.clone()), false));

    // The lifetime that is meant if none is written: the one of `&self`, or the only one there is.
    let has_self = inputs.first().is_some_and(|x| x.items().first().and_then(Json::str) == Some("self"));
    let is_of_self = has_self && args.first().is_some_and(|(_, t)| t.any(&|t| t.get("borrowed_ref").is_some()));
    let left_out = {
        let is_first = |g: &&(usize, _, bool)| if is_of_self { g.0 == 0 && !g.2 } else { !has_self || g.0 > 0 };
        let mut lifetimes = written.iter().filter(|g| is_lifetime(&g.1)).filter(is_first);
        let first = lifetimes.next();
        // `&'a View<'a>` has only one.
        let is_same = |g: &(usize, Option<String>, bool)| g.1.is_some() && first.is_some_and(|f| f.1 == g.1);
        first.filter(|_| is_of_self || lifetimes.all(is_same))
    };

    // What is in a `&'a Sink<'b>` lasts at least as long as the `'a`. So a `'a` in the result needs
    // all that is for `'b`, also in other arguments.
    let outer = |i: usize| written.iter().find(|g| g.0 == i && !g.2 && is_lifetime(&g.1));
    let is_lent = |i: usize| args.iter().any(|(n, t)| *n == i && t.get("borrowed_ref").is_some());
    let inside = |i: usize| written.iter().filter(move |g| g.0 == i && g.2).filter_map(|g| g.1.clone());

    for (name, is_inside) in named.iter().cloned().chain(of_bounds).chain(of_parts(to, generics)).chain(of_items) {
        let name = name.or_else(|| left_out?.1.clone());
        let mut names: Vec<String> = match &name {
            Some(name) => vec![name.clone()],
            None => left_out.iter().filter(|g| is_lent(g.0)).flat_map(|g| inside(g.0)).collect(),
        };
        let mut next = 0;

        while let Some(own) = names.get(next).cloned() {
            next += 1;
            let lent =
                (0..inputs.len()).filter(|&i| is_lent(i) && outer(i).is_some_and(|g| g.1.as_ref() == Some(&own)));
            let new: Vec<String> = lent.flat_map(inside).filter(|n| !names.contains(n)).collect();
            names.extend(new);
        }

        let has_name = |g: &&(usize, Option<String>, bool)| g.1.as_ref().is_some_and(|n| names.contains(n));
        out.extend(all.iter().filter(has_name).map(|g| ((g.0, g.2), is_inside)));
        out.extend(left_out.filter(|_| name.is_none()).map(|g| ((g.0, g.2), is_inside)));
    }

    out.sort_unstable();
    out.dedup();
    out
}

/// The arguments that an `impl Trait` in the result can have in it: those with a type parameter,
/// and those with a lifetime. In an older edition, that has to be named there, and `lends` finds it.
fn kept_in_impl(inputs: &[Json], to: &Json, of_self: &[String], takes_lifetimes: bool) -> Vec<(usize, bool)> {
    if !to.any(&|t| t.get("impl_trait").is_some()) {
        return vec![];
    }

    // `impl Shape + use<'a, T>` says which lifetimes it has, and always has all type parameters.
    let takes_lifetimes = takes_lifetimes && !to.any(&|t| t.get("use").is_some());
    let is_kept = |name: &Option<String>| match name.as_deref() {
        Some("'static") => false,
        Some(name) if !name.starts_with('\'') => true,
        _ => takes_lifetimes,
    };
    let args = inputs.iter().enumerate().filter_map(|(i, x)| Some((i, x.items().get(1)?)));
    let has_impl = |t: &Json| t.any(&|t| t.get("impl_trait").is_some());

    // For an `impl Shape + 'a`, only what is borrowed for `'a` has to last, and `lends` finds that.
    // Except what is in a `&'a impl Shape`, which has no name.
    if let Some(one) = the_lifetime_of(to) {
        let lifetime = |t: &Json| t.get("borrowed_ref").map(|b| b.has("lifetime").is_some());
        let can_last = |t: &Json| has_impl(t) && lifetime(t).is_some_and(|is_named| is_named || one == "'_");
        return args.filter(|(_, t)| can_last(t)).map(|(i, _)| (i, true)).collect();
    }

    args.flat_map(|(i, t)| {
        let is_open = has_impl(t);
        let kept = borrows(t, of_self).into_iter().filter(|b| is_kept(&b.0)).map(move |b| (i, b.1));
        kept.chain(is_open.then(|| (i, t.get("borrowed_ref").is_some()))).collect::<Vec<_>>()
    })
    .collect()
}

/// Is there an `impl Trait` in the brackets of this `impl Trait`?
fn has_impl_inside(t: &Json) -> bool {
    t.get("impl_trait").is_some_and(|bounds| bounds.any(&|t| t.get("impl_trait").is_some()))
}

/// The `'a` of an `impl Shape + 'a`, if each `impl Trait` in here says that one.
fn the_lifetime_of(t: &Json) -> Option<&str> {
    let mut found = Vec::new();
    lifetimes_of_impls(t, &mut found);
    found.dedup();
    found.pop().filter(|_| found.is_empty())?
}

/// `None` for one without a lifetime.
fn lifetimes_of_impls<'j>(t: &'j Json, found: &mut Vec<Option<&'j str>>) {
    if let Some(bounds) = t.get("impl_trait") {
        let all: Vec<_> = bounds.items().iter().filter_map(|b| b.get("outlives")?.str()).map(Some).collect();
        found.extend(if all.is_empty() { vec![None] } else { all });
    }

    match t {
        Json::Array(all) => all.iter().for_each(|t| lifetimes_of_impls(t, found)),
        Json::Object(fields) => fields.iter().for_each(|f| lifetimes_of_impls(&f.1, found)),
        _ => {}
    }
}

/// `'b: 'a`: the lifetimes, each with those that it is at least as long as.
fn longer_lifetimes(data: &Json) -> Vec<(String, Vec<&Json>)> {
    let list = |key: &str| data.get("generics").and_then(|g| g.get(key)).map(|p| p.items()).unwrap_or_default();
    let params = list("params").iter().filter_map(|p| Some((name(p).to_string(), p.get("kind")?.get("lifetime")?)));
    let asked = list("where_predicates").iter().filter_map(|w| w.get("lifetime_predicate"));
    let asked = asked.filter_map(|w| Some((w.get("lifetime")?.str()?.to_string(), w)));
    params.chain(asked).map(|(own, about)| (own, vec![about])).collect()
}

/// This lifetime or type parameter, and the lifetimes that it is at least as long as.
fn with_shorter(name: Option<String>, generics: &[(String, Vec<&Json>)]) -> Vec<Option<String>> {
    let mut all = vec![name];
    let mut next = 0;

    while let Some(own) = all.get(next).cloned() {
        next += 1;
        let bounds = generics.iter().filter(|g| Some(&g.0) == own.as_ref()).flat_map(|g| &g.1);

        for shorter in bounds.filter_map(|b| b.get("outlives")) {
            // A lifetime has a list of them.
            let names = shorter.items().iter().chain([shorter]).filter_map(Json::str);
            let names = names.filter(|n| *n != "'static").map(|n| Some(n.to_string()));
            let new: Vec<_> = names.filter(|n| !all.contains(n)).collect();
            all.extend(new);
        }
    }

    all
}

/// What an argument of this type can borrow. An `Old: IntoDiffInput<'old>` can be a borrow
/// for `'old`, and so can an `Old: 'old`.
fn given(t: &Json, of_self: &[String], generics: &[(String, Vec<&Json>)]) -> Vec<(Option<String>, bool)> {
    let own = borrows(t, of_self).into_iter();
    let mut all: Vec<_> =
        own.flat_map(|(name, inside)| with_shorter(name, generics).into_iter().map(move |n| (n, inside))).collect();
    all.extend(
        t.get("generic").and_then(Json::str).into_iter().flat_map(|own| lifetimes_of_bounds(own, &[], generics)),
    );
    all
}

/// The `S` of an `L::Service` where `L: Layer<S>`: that type can have one in it.
fn of_parts(to: &Json, generics: &[(String, Vec<&Json>)]) -> Vec<(Option<String>, bool)> {
    let of = |tr: &Json| tr.get("id").and_then(id);
    let is_named = |own: &str, asked: &Json| {
        to.any(&|t| {
            let part = t.get("qualified_path");
            let is_own = part.and_then(|p| p.get("self_type")?.get("generic")?.str()) == Some(own);
            is_own && part.and_then(|p| of(p.get("trait")?)) == of(asked)
        })
    };
    let asked = generics.iter().flat_map(|(own, bounds)| bounds.iter().filter_map(move |b| Some((own, trait_of(b)?))));
    let asked = asked.filter(|(own, tr)| is_named(own, tr)).filter_map(|(_, tr)| tr.has("args"));
    asked.flat_map(|args| borrows(args, &[])).map(|b| (b.0, false)).collect()
}
/// The `'a` of a `T: Trait<'a>`.
fn lifetimes_of_bounds(
    own: &str,
    of_self: &[String],
    generics: &[(String, Vec<&Json>)],
) -> Vec<(Option<String>, bool)> {
    let bounds = generics.iter().filter(|g| g.0 == own).flat_map(|g| &g.1);
    let args = bounds.filter_map(|bound| trait_of(bound)?.has("args"));
    let is_borrow = |n: &String| n.starts_with('\'') || of_self.contains(n);
    args.flat_map(|args| borrows(args, of_self)).filter(|b| b.0.as_ref().is_some_and(is_borrow)).collect()
}
/// The `'a` of a `Trait<'a>`.
fn lifetimes_in(t: &Json) -> Vec<String> {
    borrows(t, &[]).into_iter().filter_map(|b| b.0).filter(|n| n.starts_with('\'')).collect()
}

/// The arguments that can stay in what a `&mut` argument leads to: those with a lifetime
/// or a type parameter that is in there too, as in `put(&mut Sink<'a>, &'a str)`. Also
/// in what a `&` leads to, if its type `fixes` what it borrows.
fn keeps(
    inputs: &[Json],
    of_self: &[String],
    generics: &[(String, Vec<&Json>)],
    fixes: impl Fn(usize) -> bool,
) -> Vec<(usize, usize, bool)> {
    let args: Vec<_> = inputs.iter().filter_map(|x| x.items().get(1)).collect();
    let mut out = Vec::new();

    for (into, t) in args.iter().enumerate() {
        let is_changed = t.get("borrowed_ref").and_then(|r| r.get("is_mutable")).is_some_and(Json::is_true);

        if !is_changed && !fixes(into) {
            continue;
        }

        let has: Vec<_> = borrows(t, of_self).into_iter().filter(|b| b.1).filter_map(|b| b.0).collect();

        for (from, t) in args.iter().enumerate() {
            let kept =
                given(t, of_self, generics).into_iter().filter(|b| b.0.as_ref().is_some_and(|n| has.contains(n)));
            // A `&'a mut Sink<'a>` is lent to itself, for as long as it is there.
            out.extend(kept.filter(|b| from != into || !b.1).map(|b| (into, from, b.1)));
        }
    }

    out.sort_unstable();
    out.dedup();
    out
}

/// The arguments that have to be `Send` (`false`) and `Sync` (`true`).
fn to_threads(inputs: &[Json], generics: &[(String, Vec<&Json>)], docs: &Docs) -> Vec<(usize, bool)> {
    let mut out = Vec::new();

    for (i, t) in inputs.iter().enumerate().filter_map(|(i, input)| Some((i, input.items().get(1)?))) {
        let own = t.get("generic").and_then(Json::str);
        let bounds: Vec<&Json> = match t.get("impl_trait") {
            Some(bounds) => bounds.items().iter().collect(),
            None if own.is_some() => {
                generics.iter().find(|g| Some(g.0.as_str()) == own).map(|g| g.1.clone()).unwrap_or_default()
            }
            // `Box<dyn FnOnce() + Send>`
            None => {
                let object = t.get("resolved_path").and_then(dyn_inside);
                object.and_then(|d| d.get("traits")).map(|t| t.items().iter().collect()).unwrap_or_default()
            }
        };

        for (tr, shared) in [("Send", false), ("Sync", true)] {
            if asks_std(&bounds, tr, docs) {
                out.push((i, shared));
            }
        }
    }

    out
}

/// Is all that this item asks of the type parameter `own` on which threads it can be, and that a
/// function takes or gives it? With `'static`, a crate could ask which type it is.
fn is_only_carried(own: &str, open: &[(String, Vec<&Json>)], data: &Json, docs: &Docs) -> bool {
    let is_own = |t: &Json| t.get("generic").and_then(Json::str) == Some(own);
    let is_mark = |b: &&Json| {
        let is_maybe = b.get("trait_bound").and_then(|b| b.get("modifier")).and_then(Json::str) == Some("maybe");
        !is_maybe && ["Send", "Sync", "Unpin", "Sized"].iter().any(|tr| asks_std(&[*b], tr, docs))
    };

    open.iter().all(|(name, bounds)| match name == own {
        true => bounds.iter().all(is_mark),
        false => !bounds.iter().any(|b| is_asked_in(b, own)),
    }) && predicates(data)
        .filter(|(t, _)| !is_own(t))
        .all(|(t, bounds)| !is_asked_in(t, own) && !bounds.iter().any(|b| is_asked_in(b, own)))
}

/// The `T` of `fn write_u16<T: ByteOrder>(&mut self, n: u16)`. Rust says it in the brackets of a
/// call, which Nozomi doesn't have.
fn unsaid_type<'j>(data: &'j Json, sig: &Json) -> Option<&'j str> {
    fn has(t: &Json, own: &str) -> bool {
        match t {
            Json::Array(all) => all.iter().any(|t| has(t, own)),
            Json::Object(fields) => {
                fields.iter().any(|(key, t)| key == "generic" && t.str() == Some(own) || has(t, own))
            }
            _ => false,
        }
    }

    let is_own = |t: &Json, own: &str| t.get("generic").and_then(Json::str) == Some(own);
    let params = data.get("generics")?.get("params")?.items();
    let is_said = |own: &str| {
        has(sig, own)
            || params.iter().any(|p| name(p) != own && has(p, own))
            || predicates(data)
                .any(|(t, bounds)| !is_own(t, own) && (has(t, own) || bounds.iter().any(|b| has(b, own))))
    };
    // One that is written as `impl Read` is an argument.
    let is_written = |t: &Json| !t.get("is_synthetic").is_some_and(Json::is_true);
    let types = params.iter().filter(|p| p.get("kind").and_then(|kind| kind.get("type")).is_some_and(is_written));
    types.map(name).find(|own| !is_said(own))
}

/// Is the type parameter in there, and not only as what an `FnOnce(A) -> B` takes or gives?
fn is_asked_in(t: &Json, own: &str) -> bool {
    match t {
        Json::Array(all) => all.iter().any(|t| is_asked_in(t, own)),
        Json::Object(fields) => fields.iter().any(|(key, t)| match key.as_str() {
            "generic" => t.str() == Some(own),
            "parenthesized" => false,
            _ => is_asked_in(t, own),
        }),
        _ => false,
    }
}

/// Is this trait of Rust's library one of the bounds?
fn asks_std(bounds: &[&Json], tr: &str, docs: &Docs) -> bool {
    let is_std = |id| docs.declared(id).is_some_and(|d| STD.contains(&d.path[0].as_str()));
    bounds.iter().filter_map(|b| bound(b)).any(|b| b.trait_ == tr && b.id.is_some_and(is_std))
}

/// The types in the brackets of an `impl<I, O> Parser<I, O> for …`, for what is asked there.
fn scope_of_impl(docs: &Rc<Docs>, imp: &Json, args: &[RustTy]) -> Scope {
    let own = imp.get("trait").and_then(|t| t.has("args")?.get("angle_bracketed")?.get("args"));
    let own = own.map(|a| a.items()).unwrap_or_default().iter().filter(|a| a.get("lifetime").is_none());
    let named = own.zip(args).filter_map(|(own, given)| {
        let name = own.get("type")?.get("generic")?.str()?;
        Some((name.to_string(), given.clone()))
    });

    Scope {
        docs: docs.clone(),
        self_ty: None,
        types: named.collect(),
        associated: HashMap::new(),
        is_result: false,
        lifetimes: vec![],
        asked: vec![],
    }
}
fn owned_generic(name: String) -> Generic {
    Generic {
        name,
        text: TextAs::Owned,
        is_free: false,
        is_carried: false,
        function: None,
        like: None,
        made_of: vec![],
        is_array: false,
        takes_string: false,
        is_lent: false,
        is_awaited: false,
        of_any_length: None,
    }
}

/// What is around the `dyn Trait` of a parameter, and how text is passed for it.
fn dyn_param(t: &Json) -> Option<(fn(Box<RustTy>) -> RustTy, TextAs)> {
    let is_dyn = |t: &Json| t.get("dyn_trait").is_some();

    if let Some(r) = t.get("borrowed_ref") {
        let mutable = r.get("is_mutable").is_some_and(Json::is_true);
        let around: fn(_) -> _ = if mutable { |t| RustTy::Ref(true, t) } else { |t| RustTy::Ref(false, t) };
        return r.get("type").is_some_and(is_dyn).then_some((around, TextAs::Borrowed));
    }

    let path = t.get("resolved_path")?;
    let boxed = path.get("path")?.str()?.ends_with("Box") && dyn_inside(path).is_some();
    boxed.then_some((RustTy::Box, TextAs::Owned))
}
/// The traits of the `dyn Trait` in a parameter.
fn dyn_traits(t: &Json) -> impl Iterator<Item = &Json> {
    let behind = t.get("borrowed_ref").and_then(|r| r.get("type")?.get("dyn_trait"));
    let of = behind.or_else(|| dyn_inside(t.get("resolved_path")?));
    of.and_then(|d| d.get("traits")).map(|t| t.items()).unwrap_or_default().iter()
}
/// The `dyn Trait` that is the first type in the brackets of a path.
fn dyn_inside(path: &Json) -> Option<&Json> {
    path.has("args")?.get("angle_bracketed")?.get("args")?.items().first()?.get("type")?.get("dyn_trait")
}
/// Can threads share a `dyn` with these traits?
fn is_sync(inside: &Json) -> bool {
    let traits = inside.get("traits").map(|t| t.items()).unwrap_or_default();
    traits.iter().filter_map(bound).any(|t| t.trait_ == "Sync")
}

/// Can Rust use a value with these bounds on another thread, or later?
fn goes_away(bounds: &[&Json]) -> bool {
    is_static(bounds) || bounds.iter().filter_map(|b| bound(b)).any(|b| b.trait_ == "Send")
}

fn is_static(bounds: &[&Json]) -> bool {
    bounds.iter().any(|b| b.get("outlives").and_then(Json::str) == Some("'static"))
}

/// How text is passed for the type parameter `own`, which has these bounds.
fn text_as<'t>(own: &str, bounds: &[&Json], params: impl IntoIterator<Item = &'t RustTy>, ret: &RustTy) -> TextAs {
    let modifier =
        |b: &&Json| b.get("trait_bound").and_then(|b| b.get("modifier")).and_then(Json::str) == Some("maybe");
    let params: Vec<&RustTy> = params.into_iter().filter(|t| t.mentions(own)).collect();
    // The `T: ?Sized` that `Itertools` is for has items, and those have a size.
    let is_behind =
        |t: &&RustTy| matches!(t, RustTy::Ref(_, t) | RustTy::AnyRange(t) if matches!(**t, RustTy::Param(_)));
    // What Rust changes is put back.
    let is_changed = |t: &&RustTy| matches!(t, RustTy::Ref(true, _));

    if bounds.iter().any(modifier) && params.iter().all(is_behind) {
        TextAs::Unsized
    } else if is_static(bounds) || ret.mentions(own) || params.iter().any(is_changed) {
        TextAs::Owned
    } else {
        TextAs::Borrowed
    }
}

/// The method of a trait can have a type parameter called like one of the type that has the
/// trait: `fn rank<K>(&self, key: K)` for a `Table<K, V>`. Here that `K` becomes a `K2`.
fn with_own_names<'j>(item: &'j Json, scope: &Scope) -> Cow<'j, Json> {
    fn rename(json: &mut Json, from: &str, to: &str) {
        match json {
            Json::Array(all) => all.iter_mut().for_each(|x| rename(x, from, to)),
            Json::Object(fields) => {
                let is_param = fields.iter().any(|f| f.0 == "kind");

                for (key, value) in fields {
                    let is_name = key == "generic" || key == "name" && is_param;

                    match value {
                        Json::Str(text) if is_name && text == from => *text = to.into(),
                        value => rename(value, from, to),
                    }
                }
            }
            _ => {}
        }
    }

    let params: Vec<String> = type_params(inner(item).1).into_iter().map(|p| p.0).collect();
    let is_taken = |name: &str| scope.self_ty.as_ref().is_some_and(|t| t.mentions(name));
    let mut item = Cow::Borrowed(item);

    for name in params.iter().filter(|p| is_taken(p)) {
        let own = another_name(name, &|n| is_taken(n) || params.iter().any(|p| p == n));
        rename(item.to_mut(), name, &own);
    }

    item
}
/// `K2` for a `K`, or `K22` if that is taken too.
fn another_name(name: &str, is_taken: &dyn Fn(&str) -> bool) -> String {
    let mut own = format!("{name}2");

    while is_taken(&own) {
        own.push('2');
    }

    own
}

/// The type parameters of an item, numbers included, and whether each keeps its
/// default. In `Either<A, B = A>`, `B` is as much a parameter as `A`, and so is the
/// `S` of an `enum Host<S = String>` that has one in a variant.
fn type_params(data: &Json) -> Vec<(String, bool)> {
    let params = data.get("generics").and_then(|g| g.get("params")).map(|p| p.items()).unwrap_or_default();
    params
        .iter()
        .filter_map(|p| {
            let (kind, about) = p.get("kind")?.only()?;
            (kind != "lifetime").then(|| (name(p).to_string(), keeps_default(about)))
        })
        .collect()
}
fn keeps_default(param: &Json) -> bool {
    param.has("default").is_some_and(|default| default.get("generic").is_none())
        && !starts_as_unit(param)
        && param.get(SEEN).is_none()
}
/// The `S = ()` of a `Router<S>` is only what it is if nothing says otherwise.
fn starts_as_unit(param: &Json) -> bool {
    param.has("default").and_then(|t| t.get("tuple")).is_some_and(|ts| ts.items().is_empty())
}
/// `&'static str`
fn is_static_text(input: &Json) -> bool {
    let of = input.items().last().and_then(|t| t.get("borrowed_ref"));
    let is_text = |r: &Json| r.get("type").and_then(|t| t.get("primitive")).and_then(Json::str) == Some("str");
    of.is_some_and(|r| is_text(r) && is_lent_for_ever(r))
}
/// Is this borrow a `&'static T`?
fn is_lent_for_ever(borrow: &Json) -> bool {
    borrow.has("lifetime").and_then(Json::str) == Some("'static")
}
fn has_number(data: &Json) -> bool {
    let params = data.get("generics").and_then(|g| g.get("params")).map(|p| p.items()).unwrap_or_default();
    params.iter().any(|p| p.get("kind").is_some_and(|k| k.has("const").is_some()))
}
/// Which of the type parameters that don't keep a default are numbers.
fn numbers_in(data: &Json) -> Vec<bool> {
    let params = data.get("generics").and_then(|g| g.get("params")).map(|p| p.items()).unwrap_or_default();
    let kinds = params.iter().filter_map(|p| p.get("kind")?.only());
    let kinds = kinds.filter(|(kind, about)| *kind != "lifetime" && !keeps_default(about));
    kinds.map(|(kind, _)| kind == "const").collect()
}
fn lifetimes(data: &Json) -> usize {
    lifetime_params(data).len()
}
fn lifetime_params(data: &Json) -> Vec<String> {
    let params = data.get("generics").and_then(|g| g.get("params")).map(|p| p.items()).unwrap_or_default();
    params
        .iter()
        .filter(|p| p.get("kind").is_some_and(|k| k.get("lifetime").is_some()))
        .map(|p| name(p).into())
        .collect()
}

/// What the parameters in `made` are, where it is the type `given`.
fn learn(made: &RustTy, given: &RustTy, types: &mut HashMap<String, RustTy>) {
    if let RustTy::Param(p) = made {
        types.insert(p.clone(), given.clone());
    }

    for (made, given) in made.parts().into_iter().zip(given.parts()) {
        learn(made, given, types);
    }
}

/// Is this `impl … for Type`, and not `for &Type`?
fn is_for_the_type(imp: &Json, ty: Id) -> bool {
    imp.get("for").and_then(|f| f.get("resolved_path")).and_then(|p| p.get("id")).and_then(id) == Some(ty)
}

/// Is it an `impl PartialEq<Other> for Type`?
fn is_with_another(imp: &Json, tr: &Json) -> bool {
    let of = |t: &Json| t.get("resolved_path").and_then(|p| p.get("id")).and_then(id);
    let other = only_type_arg(tr.get("args"));
    other.is_some_and(|t| t.get("generic").is_none() && of(t) != imp.get("for").and_then(of))
}

/// What makes this type a future, or something that becomes one.
pub(super) fn future_impl<'a>(docs: &'a Docs, of: Id, data: &'a Json) -> Option<&'a Json> {
    let is_it = |imp: &&Json| {
        let tr = imp.has("trait").and_then(|t| t.get("id")).and_then(id).and_then(|id| docs.declared(id));
        let tr = tr.filter(|tr| STD.contains(&tr.path[0].as_str())).and_then(|tr| tr.path.last());
        tr.is_some_and(|tr| tr == "Future" || tr == "IntoFuture")
            && imp.has("blanket_impl").is_none()
            && is_for_the_type(imp, of)
    };
    let impls = ids(data.get("impls")).into_iter().filter_map(|id| docs.item(id));
    impls.map(|i| inner(i).1).find(is_it)
}

/// Does this trait make a type a future or a stream, or something that becomes one?
fn is_waiting(tr: &str) -> bool {
    matches!(tr, "Future" | "IntoFuture" | "AsyncIterator") || tr.ends_with("Stream")
}

fn is_from(tr: &Json) -> bool {
    tr.get("path").and_then(Json::str).is_some_and(|p| p.rsplit("::").next() == Some("From"))
}

/// Is it `impl<T> From<T> for Arc<T>`?
fn is_from_any(imp: &Json) -> bool {
    fn first(args: Option<&Json>) -> Option<&str> {
        args?.get("angle_bracketed")?.get("args")?.items().iter().find_map(|a| a.get("type")?.get("generic")?.str())
    }

    let Some(tr) = imp.has("trait").filter(|tr| is_from(tr)) else { return false };
    let own = imp.get("for").and_then(|t| first(t.get("resolved_path")?.has("args")));
    imp.has("blanket_impl").is_none() && own.is_some() && own == first(tr.has("args"))
}

/// `anyhow` asks for a trait that only the crate can see, and that each error has.
fn is_hidden_error(docs: &Docs, tr: Id) -> bool {
    let is_named = docs.declared(tr).and_then(|d| d.path.last()).is_some_and(|n| n == "StdError");
    is_named && docs.public(tr).is_none()
}

/// Rust's docs also have what only another system has, as `std::os::windows::fs::FileExt`.
fn is_of_another_system(path: &str) -> bool {
    let here = match path.strip_prefix("std::os::").and_then(|p| p.split("::").next()) {
        Some("windows") => cfg!(windows),
        Some("unix" | "fd") => cfg!(unix),
        Some("linux") => cfg!(target_os = "linux"),
        Some("darwin" | "macos") => cfg!(target_os = "macos"),
        Some("wasi") => false,
        _ => true,
    };
    !here
}

/// Does this type have a `Deref`?
fn has_deref(p: &Pending) -> bool {
    let impls = p.docs.item(p.id).map(|item| ids(inner(item).1.get("impls"))).unwrap_or_default();

    impls.into_iter().filter_map(|id| p.docs.item(id)).any(|item| {
        let imp = inner(item).1;
        let tr = imp.has("trait").and_then(|t| t.get("path")).and_then(Json::str).unwrap_or("");
        tr.rsplit("::").next() == Some("Deref") && is_for_the_type(imp, p.id)
    })
}

/// Has this `impl` a method with `&mut self`?
fn changes_itself(docs: &Docs, imp: Id) -> bool {
    let methods = docs.item(imp).map(|item| ids(inner(item).1.get("items"))).unwrap_or_default();

    methods.into_iter().filter_map(|id| docs.item(id)).any(|item| {
        let inputs = inner(item).1.get("sig").and_then(|sig| sig.get("inputs")).map(|i| i.items()).unwrap_or_default();
        let Some([of, t]) = inputs.first().map(|input| input.items()) else { return false };
        let is_changed = t.get("borrowed_ref").and_then(|b| b.get("is_mutable")).is_some_and(Json::is_true);
        of.str() == Some("self") && is_changed
    })
}

/// Does it have fields that only its crate can see?
fn has_hidden(fields: &Json) -> bool {
    fields.get("has_stripped_fields").is_some_and(Json::is_true)
}

fn is_non_exhaustive(item: &Json) -> bool {
    let attributes = item.get("attrs").map(|a| a.items()).unwrap_or_default();
    attributes.iter().any(|a| a.str() == Some("non_exhaustive"))
}

pub(super) fn trait_of(bound: &Json) -> Option<&Json> {
    // Those of a `dyn` have no more around them.
    bound.get("trait_bound").unwrap_or(bound).get("trait")
}
fn bound(b: &Json) -> Option<Bounded<'_>> {
    let tr = trait_of(b)?;
    let path = tr.get("path")?.str()?;
    let trait_ = path.rsplit("::").next().unwrap_or(path).to_string();
    Some(Bounded { trait_, id: tr.get("id").and_then(id), args: tr.has("args") })
}

/// `Fn` and what it takes and gives, of the bound `Fn(A) -> B`.
fn function_in(b: &Json) -> Option<(String, &Json)> {
    let b = bound(b)?;
    Some((b.trait_, b.args?.get("parenthesized")?))
}
/// `fn tag<T, I>(tag: T) -> impl Fn(I) -> Found<I>` as a `fn tag<T, I>(tag: T, input: I) -> Found<I>`.
fn called_twice(item: &Json) -> Option<Json> {
    let (kind, about) = inner(item);
    let [gives] = about.get("sig")?.has("output")?.get("impl_trait")?.items() else { return None };
    let inputs = function_in(gives)?.1.get("inputs")?.items().iter();
    let output = function_in(gives)?.1.get("output")?.clone();

    let mut item = item.clone();
    let sig = item.at_mut(&["inner", kind, "sig"])?;

    if let Json::Array(all) = sig.at_mut(&["inputs"])? {
        all.extend(inputs.map(|t| Json::Array(vec![Json::Str("input".into()), t.clone()])));
    }

    *sig.at_mut(&["output"])? = output;
    Some(item)
}

/// The type of a `self: Pin<&mut Self>`.
fn pinned_self(function: &Json) -> Option<&Json> {
    let of_self = inner(function).1.get("sig")?.get("inputs")?.items().first()?.items().get(1)?;
    let path = of_self.get("resolved_path")?.get("path")?.str()?;
    path.ends_with("Pin").then_some(of_self)
}

/// Is there a type in the brackets of this trait, as in `From<T>`? Not if it is `own`.
fn has_type_args(asked: &Bounded, own: &str) -> bool {
    let args = asked.args.and_then(|a| a.get("angle_bracketed")?.get("args")).map(|a| a.items()).unwrap_or_default();
    let is_own = |a: &Json| a.get("type").and_then(|t| t.get("generic")).and_then(Json::str) == Some(own);
    args.iter().any(|a| a.get("lifetime").is_none() && !is_own(a))
}

/// What the checker needs to know of a `Like`.
fn asked_like(like: &Like) -> (String, Type) {
    let [args, text] = [&like.args, &like.text].map(|ts| RustTy::Tuple(ts.clone()));
    let all = RustTy::Tuple(vec![args, like.function.clone(), text]);
    let of = if like.is_for_parts { PARTS } else { "" };
    (format!("{LIKE}{of}{}", like.trait_), written_type(&all))
}

fn same_as((part, is): &(RustTy, RustTy)) -> (String, Type) {
    (SAME.into(), written_type(&RustTy::Tuple(vec![part.clone(), is.clone()])))
}

/// Where the type of a crate or of Rust's library is declared.
fn declared_path(docs: &Docs, t: &Json) -> Option<String> {
    let declared = docs.declared(t.get("resolved_path")?.get("id").and_then(id)?)?;
    Some(declared.path.join("::"))
}

/// The `T` of `Into<T>`, if that is all there is in the brackets.
pub fn only_type_arg(args: Option<&Json>) -> Option<&Json> {
    let args = args?.get("angle_bracketed")?.get("args")?.items();
    let mut args = args.iter().filter(|a| a.get("lifetime").is_none());
    let first = args.next()?.get("type")?;
    args.next().is_none().then_some(first)
}

/// Is there more than lifetimes in the brackets of this path?
fn has_types(args: Option<&Json>) -> bool {
    let args = args.and_then(|a| a.get("angle_bracketed")?.get("args")).map(|a| a.items()).unwrap_or_default();
    args.iter().any(|a| a.get("lifetime").is_none())
}

/// `asked Rust.serde.Serialize` for `serde::Serialize`.
fn asked_name(path: &str) -> String {
    format!("{ASKED}Rust.{}", path.replace("::", "."))
}

/// What Nozomi calls a type of Rust with this name.
fn name_here(name: &str) -> &str {
    OWN_TYPES.iter().find(|t| t.0 == name).map_or(name, |t| t.1)
}

/// What the `impl` of a trait is for. A borrow has what the value has. `params` are
/// the traits that the type parameters of the impl need.
fn having(t: &Json, params: &HashMap<String, Vec<String>>, docs: &Docs) -> Having {
    let any = Having::With(vec![]);
    let Some((kind, about)) = t.only() else { return any };
    let one = |t: Option<&Json>| t.map_or(any.clone(), |t| having(t, params, docs));

    match kind {
        "generic" => Having::With(about.str().and_then(|p| params.get(p)).cloned().unwrap_or_default()),
        "borrowed_ref" => one(about.get("type")),
        "slice" => Having::Type("Vector".into(), vec![one(Some(about))]),
        // An empty list is passed as a Vec too.
        "array" if about.get("len").and_then(Json::str) == Some("0") => Having::Type(kind.into(), vec![]),
        "array" => Having::Type("Vector".into(), vec![one(about.get("type"))]),
        "tuple" => {
            let items: Vec<Having> = about.items().iter().map(|t| one(Some(t))).collect();
            Having::Type(format!("({})", items.len()), items)
        }
        "primitive" => {
            let name = about.str().unwrap_or_default();
            Having::Type(if name == "str" { "String" } else { name }.into(), vec![])
        }
        "resolved_path" => {
            let declared = about.get("id").and_then(id).and_then(|id| docs.declared(id));
            // The crate can `use` it by another name.
            let name = declared.and_then(|d| d.path.last()).map_or("", |n| n.as_str());

            // `Response<T>` of `axum` is `http::Response<T>`.
            let other = about.get("id").and_then(id).and_then(|id| Some(inner(docs.item(id)?)));

            if let Some(("type_alias", data)) = other {
                return data.get("type").map_or(any, |t| having(t, &HashMap::new(), docs));
            }

            // Any type can be behind another name, but not behind Rust's `NonZeroU8` and `AtomicU8`.
            let is_open = |d: &Declared| {
                let is_number = ["NonZero", "Atomic", "Infallible"].iter().any(|n| name.starts_with(n));
                d.kind == "type_alias" && !(is_number && STD.contains(&d.path[0].as_str()))
            };

            if declared.is_none_or(is_open) {
                return any;
            }

            let own = name_here(name);
            let args = about.has("args").and_then(|a| a.get("angle_bracketed")?.get("args"));
            let args = args.map(|a| a.items()).unwrap_or_default().iter().filter_map(|a| a.get("type"));
            Having::Type(own.into(), args.map(|t| one(Some(t))).collect())
        }
        // No value of Nozomi's own is one of these.
        "dyn_trait" | "function_pointer" | "raw_pointer" => Having::Type(kind.into(), vec![]),
        _ => any,
    }
}

/// Do only ranges have this trait? Then a parameter with it is a range.
fn only_ranges(docs: &Docs, id: Id) -> bool {
    let Some(item) = docs.item(id) else { return false };
    let implementations = ids(inner(item).1.get("implementations"));
    !implementations.is_empty()
        && implementations.iter().all(|i| {
            let of = docs.item(*i).and_then(|i| inner(i).1.get("for")?.get("resolved_path")?.get("path")?.str());
            of.is_some_and(|p| p.rsplit("::").next().unwrap_or(p).starts_with("Range"))
        })
}

fn having_of(t: &RustTy) -> Having {
    match t {
        RustTy::Param(_) => Having::With(vec![]),
        RustTy::Unit => Having::Type("()".into(), vec![]),
        RustTy::Prim(p) | RustTy::Number(p) => Having::Type(p.clone(), vec![]),
        RustTy::Text(_) => Having::Type("String".into(), vec![]),
        RustTy::Vec(t) | RustTy::Slice(t) | RustTy::Array(t, _) | RustTy::Iter(t) => {
            Having::Type("Vector".into(), vec![having_of(t)])
        }
        RustTy::Option(t) => Having::Type("Option".into(), vec![having_of(t)]),
        RustTy::Result(a, b) => Having::Type("Result".into(), vec![having_of(a), having_of(b)]),
        RustTy::Map(k, v) => Having::Type("Map".into(), vec![having_of(k), having_of(v)]),
        RustTy::Tuple(ts) => Having::Type(format!("({})", ts.len()), ts.iter().map(having_of).collect()),
        RustTy::Box(t) | RustTy::Cow(t) | RustTy::Impl(t) | RustTy::Ref(_, t) => having_of(t),
        RustTy::Named(n, args) => Having::Type(n.clone(), args.iter().map(having_of).collect()),
        RustTy::Duration(n) => Having::Type(n.clone(), vec![]),
        RustTy::Error => Having::Type("Error".into(), vec![]),
        _ => Having::With(vec![]),
    }
}

/// This type in the name of another one, which a `.` would divide.
fn in_a_name(t: &RustTy) -> Option<String> {
    if hidden_in(t).is_some() {
        return None;
    }

    Some(match t {
        RustTy::Unit => "()".into(),
        RustTy::Prim(name) | RustTy::Number(name) => name.clone(),
        RustTy::Text(Text::String) => "String".into(),
        RustTy::Named(name, args) => {
            let args = args.iter().map(in_a_name).collect::<Option<Vec<_>>>()?;
            let args = if args.is_empty() { String::new() } else { format!("({})", args.join(", ")) };
            format!("{}{args}", name.trim_start_matches("Rust.").replace('.', "::"))
        }
        _ => return None,
    })
}

/// A type that the program writes in the brackets of a Rust one, if Rust has it too.
fn from_written(t: &Type) -> Option<RustTy> {
    let Type::Path { segments, args } = t else { return None };
    let [name] = &segments[..] else { return None };

    if name.starts_with("Rust.") {
        return Some(RustTy::Named(name.clone(), args.iter().map(from_written).collect::<Option<_>>()?));
    }

    let is_prim = crate::check::INTS.contains(&name.as_str()) || crate::check::FLOATS.contains(&name.as_str());

    match name.as_str() {
        "String" => Some(RustTy::Text(Text::String)),
        "bool" | "char" => Some(RustTy::Prim(name.clone())),
        _ if is_prim => Some(RustTy::Prim(name.clone())),
        _ if name.bytes().all(|b| b.is_ascii_digit()) => Some(RustTy::Number(name.clone())),
        _ => None,
    }
}

/// A Rust type as the checker sees it: borrows and boxes don't show.
pub fn written_type(t: &RustTy) -> Type {
    written(t, false)
}

/// A Rust type in the brackets of another one: an array keeps its exact Rust
/// type there, as `RustTy::exactly` does.
fn written_exact(t: &RustTy) -> Type {
    written(t, true)
}

fn written(t: &RustTy, inside: bool) -> Type {
    let path = |name: &str, args: Vec<Type>| Type::Path { segments: vec![name.to_string()], args };
    let one = |t: &RustTy| Box::new(written(t, inside));

    match t {
        RustTy::Unit => Type::Tuple(vec![]),
        RustTy::Prim(p) if p == "never" => Type::Tuple(vec![]),
        // `Self.Item`
        RustTy::Param(p) => Type::Path { segments: p.split('.').map(String::from).collect(), args: vec![] },
        RustTy::Prim(p) | RustTy::Number(p) | RustTy::Duration(p) => path(p, vec![]),
        RustTy::Text(_) => path("String", vec![]),
        RustTy::Vec(t) | RustTy::Slice(t) | RustTy::Iter(t) => path("Vector", vec![written(t, inside)]),
        RustTy::Array(t, len) if inside => {
            path(&format!("Rust.({ARRAY})"), vec![written(t, inside), path(len, vec![])])
        }
        RustTy::Array(t, _) => path("Vector", vec![written(t, inside)]),
        RustTy::Option(t) => Type::Option(one(t)),
        RustTy::Result(a, b) => path("Result", vec![written(a, inside), written(b, inside)]),
        RustTy::Tuple(ts) => Type::Tuple(ts.iter().map(|t| written(t, inside)).collect()),
        RustTy::Box(t) | RustTy::Cow(t) | RustTy::Impl(t) => written(t, inside),
        RustTy::Ref(mutable, t) => Type::Ref { mutable: *mutable, inner: one(t) },
        RustTy::Set(n, t) => path(n, vec![written(t, inside)]),
        RustTy::SortedMap(n, k, v) => path(n, vec![written(k, inside), written(v, inside)]),
        RustTy::Map(k, v) => path("Map", vec![written(k, inside), written(v, inside)]),
        RustTy::Range(t) | RustTy::AnyRange(t) => path("Range", vec![written(t, inside)]),
        RustTy::Fn(ps, r, called) => {
            let ps = if ps.is_empty() { &[RustTy::Unit][..] } else { ps };
            let ret = if called.gives_future() { path(ASYNC, vec![written(r, inside)]) } else { written(r, inside) };
            Type::Fn { params: ps.iter().map(|t| written(t, inside)).collect(), ret: Box::new(ret) }
        }
        RustTy::Error => path("Error", vec![]),
        RustTy::Named(n, args) => path(n, args.iter().map(written_exact).collect()),
        RustTy::Twin(Ty::Named(n, _)) => path(n, vec![]),
        RustTy::Core(Ty::Named(n, args)) if args.is_empty() => path(n, vec![]),
        RustTy::Assoc(name, args) => path(name, args.iter().map(|t| written(t, inside)).collect()),
        RustTy::Core(_) | RustTy::Twin(_) | RustTy::Kept(_) => Type::Infer,
    }
}

/// Without these, the crate has nothing for a program to start with.
fn features(krate: &str) -> &'static str {
    match krate {
        "serde" | "clap" => " --features derive",
        "tokio" => " --features full",
        _ => "",
    }
}
