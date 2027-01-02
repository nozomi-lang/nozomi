//! The type checker.
//!
//! OCaml-style inference over a whole module: types flow through
//! each body, callees are checked before callers and a `rec` group
//! together. What a body leaves open is fixed by the module's call
//! sites: a number type, or a value a body only calls methods on.
//! Whatever is still open at the end is `annotation-needed`. Integer
//! literals have no default type.
//!
//! Ownership isn't checked here: `rustc` does that for `nozomi build`.

mod brackets;
mod constants;
pub use constants::Constant;
mod counted;
mod declarations;
mod deferred;
mod destructors;
mod exhaustive;
mod expressions;
mod given;
mod habits;
mod hints;
mod lanes;
mod lazy;
mod lengths;
mod lets;
mod members;
mod module;
pub(crate) mod names;
mod null;
pub mod open_types;
mod other_languages;
mod outside;
mod par_for;
mod patterns;
mod points;
mod rust_types;
mod statements;
mod taken_apart;
mod unify;
mod unused_types;
mod waiting;
mod within;
mod written_bytes;

use crate::ast::*;
use crate::dyn_traits::{dyn_type, is_dyn};
use crate::fix::{Applies, Fix};
use crate::lanes::lanes;
use crate::link::{written_name, Sources, STOPPED};
use crate::lint::Found;
use crate::rust_crates::{
    is_behind_own, is_by_use, is_family, is_foreign, is_version_of, operator_key, operator_trait, refused_key,
    trait_method, trait_of_object, ASKED, EQ, FROM, INDEX, INTO_FUTURE, ITEM, LENT_ITEM, LIKE, MOVED_ITEM, NEG, NOT,
    OBJECT, OUTPUT, PARTS, SAME, STATE,
};
use crate::Whole;
pub use declarations::traits_by_hand;
use exhaustive::*;
use expressions::*;
pub use hints::{is_written_as_method, nearest};
use hints::{no_trait, own_word};
pub(crate) use lets::{instead_of_nothing, taken_by_pattern};
pub use members::{builtin_members, builtin_signature};
use module::*;
pub(crate) use module::{few, missing_fields, reads_text, FROM_STR};
pub(crate) use names::{bound_by, refs_expr, refs_fn, refs_stmt, way};
pub use names::{names_after, names_in, names_in_fn};
use nozomi_syntax::parser::{is_made_up, parse_type, CHANGE_IN_CLOSURE, EVENT, SELECT};
use nozomi_syntax::table::{HashMap, HashSet, New};
use open_types::{is_shorthand, Place};
pub(crate) use par_for::RACE_HELP;
use par_for::*;
use std::sync::Arc;
pub(crate) use unify::impl_args;

// ------------------------------------------------------------- types

#[derive(Clone, Debug, PartialEq)]
pub enum Ty {
    Var(u32),
    Con(String, Vec<Ty>),
    Fn(Vec<FnParam>, Box<Ty>),
    Tuple(Vec<Ty>),
    /// A type parameter inside its generic function: `T` in
    /// `let largest<T: Shape> …`. It equals only itself (rigid).
    Param(u32),
    /// After an error: unifies with anything, so one mistake gives one error.
    Error,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FnParam {
    pub label: Option<String>,
    pub ty: Ty,
    pub optional: bool,
}

fn con(name: &str) -> Ty {
    Ty::Con(name.to_string(), vec![])
}
/// `async T`
fn future(awaited: Ty) -> Ty {
    Ty::Con(ASYNC.into(), vec![awaited])
}
fn unit() -> Ty {
    Ty::Tuple(vec![])
}
fn fn_ty(params: Vec<Ty>, ret: Ty) -> Ty {
    Ty::Fn(params.into_iter().map(|ty| FnParam { label: None, ty, optional: false }).collect(), Box::new(ret))
}

pub const INTS: &[&str] = &["i8", "i16", "i32", "i64", "i128", "u8", "u16", "u32", "u64", "u128", "usize", "isize"];
pub const FLOATS: &[&str] = &["f32", "f64"];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Any,
    Int,
    Float,
    Num,
    /// What `parse` makes of a text: a number, or a Rust type.
    Parsed,
}

struct VarInfo {
    link: Option<Ty>,
    rank: u8,
    kind: Kind,
    /// The span that first gave this variable a type, for "this makes it a
    /// `u64`" notes, and the span that created it.
    fixed_at: Option<Span>,
    born_at: Span,
}

/// `u32.from x`, or a call of a function that does that with what it gets.
#[derive(Clone, Debug)]
struct Conversion {
    span: Span,
    /// `u32`
    to: String,
    /// `from`
    name: String,
    /// The type of `x`.
    from: Ty,
    /// Is it in a function that is called here?
    is_inside: bool,
}

#[derive(Clone, Debug)]
struct Scheme {
    vars: Vec<u32>,
    /// Type parameters, replaced by fresh variables at each use; their
    /// bounds become obligations there.
    params: Vec<u32>,
    /// What Rust functions ask of the types with these variables.
    asks: Vec<(Ty, String)>,
    /// The numbers that it converts, whose types the calls say.
    converts: Vec<Conversion>,
    ty: Ty,
}

impl Scheme {
    fn mono(ty: Ty) -> Self {
        Scheme { vars: vec![], params: vec![], asks: vec![], converts: vec![], ty }
    }
}

struct ParamInfo {
    name: String,
    bounds: Vec<String>,
    /// Its `T.Item`s: other parameters, or what `T: Container<Item = u32>`
    /// says.
    items: Vec<(String, Ty)>,
    /// For a `T.Item`: the `T` and the name.
    of: Option<(u32, String)>,
}

struct TraitInfo<'a> {
    supers: &'a [String],
    vals: Vec<&'a ValDef>,
    bodies: Vec<&'a FnDef>,
    types: Vec<&'a TypeItem>,
}

/// What `==` needs: an `Eq`, or a float, which has none because of NaN.
const EQUALS: &str = "==";

/// The traits that the compiler can write for a type.
pub const DERIVABLE: [&str; 7] = ["Eq", "Ord", "Hash", "Copy", "Clone", "Debug", "Default"];

/// The place of a line that isn't in the program.
const NOWHERE: Span = 0..0;

/// Traits the standard library will define; their impls on built-in types
/// are known to the checker (`builtin_impl`).
pub const STD_TRAITS: &[&str] =
    &["Eq", "Ord", "Hash", "Copy", "Clone", "Debug", "Display", "Default", "Iterator", "Drop"];

#[derive(Clone)]
struct Binding {
    scheme: Scheme,
    /// A function defined with `()`: naming it calls it.
    auto_call: bool,
    /// The place in `Checker::constants` of a `const` in a function that needs none of its
    /// variables.
    constant: Option<usize>,
    /// The place in `Checker::lets` of the `let` that it is from.
    of_let: Option<usize>,
    /// Which variable it is, where a program has several with its name. 0 is a function or a constant.
    number: usize,
}

// ------------------------------------------------------------- errors

#[derive(Debug, Clone)]
pub struct CheckError {
    pub code: &'static str,
    pub message: String,
    pub span: Span,
    pub label: Option<String>,
    pub notes: Vec<(Span, String)>,
    pub help: Option<String>,
    pub fix: Option<Fix>,
    /// A help that is better than `help`, if its edit solves the error. Only trying it says so.
    pub better: Option<(String, Fix)>,
    /// Where the name of a `wrapping_` method ends that an operator can
    /// replace. The fix is made later, since it needs the text.
    pub wraps: Option<usize>,
    /// The name of the type that is wrong. It stands somewhere behind the start of `span`,
    /// and the text says where.
    pub of_type: Option<String>,
    /// The name that this changes. Only the text says what is written where it gets its value.
    pub changes: Option<crate::fix::Changed>,
    /// The parameter that takes the value that is wrong here.
    pub given_to: Option<crate::fix::GivenTo>,
    /// The name that is wrong here, if the docs of a crate may say which one is meant.
    pub misspelt: Option<Box<Misspelt>>,
}

/// A name after a dot that isn't there.
#[derive(Debug, Clone)]
pub struct Misspelt {
    pub name: String,
    /// The types that were asked for it: a value's own one, and what it leads to.
    pub of: Vec<Ty>,
    /// Is it `x.name`, and not `T.name`?
    pub is_on_value: bool,
}

impl CheckError {
    pub fn new(code: &'static str, span: &Span, message: impl Into<String>) -> CheckError {
        let (span, message) = (span.clone(), message.into());
        CheckError {
            code,
            message,
            span,
            label: None,
            notes: vec![],
            help: None,
            fix: None,
            better: None,
            wraps: None,
            of_type: None,
            changes: None,
            given_to: None,
            misspelt: None,
        }
    }

    /// Nothing in the program says what is in the brackets of this value's type.
    pub fn open_type(span: &Span) -> CheckError {
        let message = "nothing says which type this is, or what is in its brackets";
        let help = "give it a name with its whole type, as in `let all: Stack<u32> = …`";
        CheckError { help: Some(help.into()), ..CheckError::new("annotation-needed", span, message) }
    }

    /// With the names of types as the program writes them.
    pub fn with_written_names(&mut self) {
        let notes = self.notes.iter_mut().map(|n| &mut n.1);
        let (better, its_fix) = self.better.as_mut().map(|(help, fix)| (help, fix)).unzip();
        let edits = self.fix.iter_mut().chain(its_fix).flat_map(|f| &mut f.edits).map(|e| &mut e.new);
        let helps = self.help.iter_mut().chain(better);

        for text in [&mut self.message].into_iter().chain(&mut self.label).chain(helps).chain(notes).chain(edits) {
            let plain = crate::link::shared_names::without_traits(text);
            *text = crate::rust_crates::with_dyn_first(&plain.replace(crate::link::OWN, ""));
        }

        let notes = self.notes.iter_mut().map(|n| &mut n.1);

        for text in [&mut self.message].into_iter().chain(&mut self.label).chain(&mut self.help).chain(notes) {
            *text = with_kinds_of_numbers(text);
        }
    }
}

/// A number whose type isn't known is `{integer}` in the checker, and "a whole number" for who
/// reads it: `Vector<{integer}>` is a `Vector<whole number>`.
fn with_kinds_of_numbers(text: &str) -> String {
    let kinds = [("{integer}", "whole number"), ("{float}", "number with a point"), ("{number}", "number")];
    let mut text = text.to_string();

    for (kind, words) in kinds {
        for alone in [format!("a `{kind}`"), format!("`{kind}`")] {
            text = text.replace(&alone, &format!("a {words}"));
        }

        // `#{float}` is the variable `float` in a text.
        let hole = format!("#{kind}");
        text = text.split(&hole).map(|part| part.replace(kind, words)).collect::<Vec<_>>().join(&hole);
    }

    text
}

// ------------------------------------------------------------- type definitions

struct StructInfo<'a> {
    /// Where it is declared.
    at: usize,
    params: Vec<String>,
    fields: Vec<(String, &'a Type)>,
    is_distinct: bool,
    is_library: bool,
}

struct VariantSig {
    name: String,
    payload: Vec<Type>,
    record: Option<Vec<String>>,
    from: bool,
}

struct EnumInfo {
    /// Where it is, or 0 for one of the language itself.
    at: usize,
    params: Vec<String>,
    variants: Vec<VariantSig>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum NodeId {
    Free(usize),
    Method(usize),
    /// A trait's default method, checked once with `Self` abstract.
    Default(usize),
}

/// A field in a literal, with the type and the place of its value.
type GivenField = (String, Ty, Span);

enum Deferred {
    Member {
        recv: Ty,
        name: String,
        result: Ty,
        span: Span,
        trusted: bool,
    },
    /// `dyn &value`, where a `result` is needed.
    Dyn {
        value: Ty,
        result: Ty,
        span: Span,
    },
    Index {
        base: Ty,
        idx: Ty,
        result: Ty,
        span: Span,
    },
    Iter {
        coll: Ty,
        elem: Ty,
        is_moved: bool,
        span: Span,
    },
    /// What `xs.zip`, `xs.extend` and some Rust functions take: a Vector, a Range or an iterator.
    /// It is a Vector when the function doesn't say.
    Items {
        given: Ty,
        elem: Ty,
        /// A type with only an `iter` isn't an iterator in Rust.
        is_for_rust: bool,
        span: Span,
    },
    /// Both sides of an `&&` or `||`: a `bool` or an integer. It is a `bool`
    /// when the function doesn't say.
    Logic {
        sides: Ty,
        span: Span,
    },
    /// A variant that several enums have: where it is used decides.
    Variant {
        name: String,
        ty: Ty,
        payload: Vec<Ty>,
        span: Span,
    },
    /// The same for one with named values.
    RecordVariant {
        name: String,
        ty: Ty,
        fields: Vec<GivenField>,
        span: Span,
    },
    /// `try` without a label: the error converts into the function's error
    /// type, directly or through a `from` variant.
    Convert {
        from: Ty,
        to: Ty,
        /// What the function gives if nothing fails.
        good: Ty,
        /// Does the function say itself what its result is?
        is_written: bool,
        span: Span,
    },
    /// `within d f`, which gives the `result` of `f`. The error of a Rust crate has no place for
    /// `Stopped`, so then there is a Result around it. The same goes for what a future of a crate
    /// gives, if that has no error at all.
    Within {
        of: Ty,
        result: Ty,
        is_of_crate: bool,
        span: Span,
    },
    /// `tasks.spawn child`: it gives `()`, or a `Result` with the error of the
    /// scope.
    Spawn {
        child: Ty,
        error: Ty,
        span: Span,
    },
    /// `Task.scope`: its `result` has the errors of its tasks.
    Scope {
        result: Ty,
        error: Ty,
        span: Span,
    },
    /// `result` is the `T.Item` of `T`, once that is known.
    Item {
        of: Ty,
        name: String,
        result: Ty,
        span: Span,
    },
    /// `is` is an associated type of a Rust trait, once `args` are known.
    Family {
        name: String,
        args: Vec<Ty>,
        is: Ty,
        span: Span,
    },
    /// `ty` must implement trait `tr`: from `==`, `<`, `#{x}`, or a bound
    /// on the type parameter `param` of a generic that was called.
    Impl {
        ty: Ty,
        tr: String,
        span: Span,
        param: Option<u32>,
    },
}

struct MatchRecord<'a> {
    span: Span,
    ty: Ty,
    arms: Vec<(&'a Pat, bool)>,
    what: String,
}

/// A pattern with no other arm to go to.
struct OnlyPattern<'a> {
    pat: &'a Pat,
    ty: Ty,
    /// For one that has to match every value, and doesn't.
    help: Option<&'static str>,
}

/// What is around this code, for the jumps it can make.
#[derive(Clone, Copy, PartialEq)]
enum Jumps {
    OutsideLoops,
    InLoop,
    /// Right in the body of a `par for`: no jump has a meaning.
    InPar,
    /// In a loop inside that body: `break` and `continue` leave that loop.
    InInnerLoop,
}

impl Jumps {
    fn in_loop(self) -> Jumps {
        match self {
            Jumps::OutsideLoops | Jumps::InLoop => Jumps::InLoop,
            Jumps::InPar | Jumps::InInnerLoop => Jumps::InInnerLoop,
        }
    }
}

#[derive(Clone)]
struct RetCtx {
    ret: Ty,
    is_written: bool,
    /// Is it a `main` that nobody wrote a type for? A `try` anywhere makes it one that can fail.
    is_open_main: bool,
    is_main: bool,
    /// Can it `await`?
    awaits: Awaits,
}

#[derive(Clone, Copy, PartialEq)]
enum Awaits {
    No,
    /// A `fun`.
    Closure,
    Yes,
    /// The statements of a script, which become `async` when one does.
    AtTop,
}

/// What the checker learned that the interpreter uses: the integer type of
/// each arithmetic operation, by its span, so a `u8` traps at 256.
#[derive(Debug, Default, Clone)]
pub struct Facts {
    pub int_ops: HashMap<Span, &'static str>,
    /// Where a number or an operation is an `f32`.
    pub singles: HashSet<Span>,
    /// And where it is an `f64`.
    pub doubles: HashSet<Span>,
    /// Where an operation gives a Duration.
    pub durations: HashSet<Span>,
    /// The enum of each `.Variant`, by its span: two enums can have
    /// variants of the same name.
    pub variants: HashMap<Span, String>,
    /// The enum and the variant that each `try` wraps its error in, if it does.
    pub wrapped_errors: HashMap<Span, (String, String)>,
    /// See `Typed::plain_errors`.
    pub plain_errors: HashMap<Span, String>,
    /// See `Typed::main_error`.
    pub main_error: Option<String>,
    /// What each `try` makes of a crate's error with the `impl From` of a crate, if it does.
    pub made_errors: HashMap<Span, Ty>,
    /// The types of `main`'s parameters: what the command line is read as.
    pub main: Vec<Ty>,
    /// `main` gives the code that the program ends with.
    pub gives_code: bool,
    /// The type each `m[k].push x` starts an entry with.
    pub map_entries: HashMap<Span, String>,
    /// The `m[k]` of each `m[k] = x`, where `m` is a Map or a SortedMap.
    pub map_targets: HashSet<Span>,
    /// The place of each `place += value` where someone could tell that its indices come first.
    pub ordered_updates: HashSet<Span>,
    /// The `xs[i].name` in the place of an assignment that call the method `name`.
    pub calls_in_places: HashSet<Span>,
    /// The parameters without a type that the method's trait takes as a value.
    pub value_params: HashSet<Span>,
    /// Bodies that can end with `ages.insert name 1` and still give nothing.
    pub dropped_results: HashSet<Span>,
    /// Written `fun`s whose result is dropped where `... -> ()` is wanted.
    pub dropped_closures: HashSet<Span>,
    /// The program has a `par for`, which the interpreter runs on one core.
    pub is_parallel: bool,
    /// Has it an `async` function or an `await`?
    pub is_async: bool,
    /// The calls that a function makes of itself and that start it again, as in a loop.
    pub last_calls: HashSet<Span>,
    /// See `Program::own_names`.
    pub own_names: HashSet<Span>,
    /// Each `windows` whose items are copied, because more than one window owns them.
    pub copied_windows: HashSet<Span>,
}

/// What a call has for a type parameter of the function.
#[derive(Debug, Clone)]
pub struct OpenParam {
    pub at: Span,
    /// None if the function doesn't write it.
    pub param: Option<u32>,
    /// Only the result has it, no argument.
    pub is_made: bool,
    pub ty: Ty,
}

/// Every type the checker found, for the backends (`lower/`). Nodes are
/// keyed by address, so the `File` must not move while this is used.
#[derive(Default)]
pub struct Typed<'a> {
    /// The type of each expression.
    pub exprs: HashMap<*const Expr, Ty>,
    /// The type of what each pattern looks at, for the editor.
    pub pats: HashMap<Span, Ty>,
    /// The type of each function, method and local function; a receiver is
    /// the first parameter.
    pub fns: HashMap<*const FnDef, Ty>,
    /// The constants that only the program itself can work out, at its start.
    pub late_constants: Vec<String>,
    /// The values of those in functions, which are worked out where they stand.
    pub late_in_functions: HashSet<*const Expr>,
    /// Does it write a type such as `[u32; 5]`?
    pub writes_length: bool,
    /// The constants that such a type names.
    pub named_lengths: HashSet<String>,
    pub free_fns: HashMap<String, &'a FnDef>,
    /// The name of the library's `SortedMap`, whose entries are places.
    /// The program may have a type of its own with that name.
    pub sorted_map: Option<String>,
    /// The same for `Set`.
    pub set: Option<String>,
    /// The library's types that a new entry of a map can start as, with `.new`.
    pub starts_empty: HashSet<String>,
    /// Methods by type name, with the trait they implement.
    pub methods: HashMap<String, Vec<(&'a FnDef, Option<String>)>>,
    /// Default methods by trait name.
    pub defaults: HashMap<String, Vec<&'a FnDef>>,
    /// The type parameter that stands for `Self` in each trait.
    pub trait_self: HashMap<String, Ty>,
    /// Type name -> the traits it implements.
    pub impls: HashMap<String, Vec<String>>,
    /// Each `try` in `main` that ends the program with an error of this package that has no `Display`,
    /// and the name of its type.
    pub plain_errors: HashMap<Span, String>,
    /// The same for an error that `main` has in its type.
    pub main_error: Option<String>,
    /// What an `impl` of a type and a trait asks of each type argument.
    pub conditions: HashMap<(String, String), Vec<Vec<String>>>,
    /// The name and the bounds of each type parameter.
    pub params: Vec<(String, Vec<String>)>,
    /// The open types that can only be a number, and what an error calls it: "whole number".
    pub numbers: HashMap<u32, &'static str>,
    /// The parameters that are the `T.Item` of another one.
    pub param_items: HashMap<u32, (u32, String)>,
    /// What each `impl` says `Item` is, by the type's name.
    pub items: Items<'a>,
    /// What a trait says that a method without a written type returns.
    pub promised: HashMap<*const FnDef, &'a ValDef>,
    /// Where the program calls a method of a Rust trait on a Nozomi value.
    pub trait_calls: HashMap<Span, String>,
    /// Which version of a Rust method a call means, if it isn't the first one.
    pub versions: HashMap<Span, String>,
    /// How often `Deref` is followed for an argument: twice for the `Board` that a parameter
    /// takes and a `State<Arc<Board>>` leads to.
    pub led: HashMap<Span, usize>,
    /// The arguments with a `&*` or a `*` that the call would do by itself.
    pub led_anyway: HashSet<Span>,
    /// The type that each `T.default` and `Self.zero` asks.
    pub asked: HashMap<Span, Ty>,
    /// The type of each function in an `impl` that has no `self`.
    pub self_types: HashMap<*const FnDef, Ty>,
    /// Does the script `await` outside its functions?
    pub awaits_at_top: bool,
    /// The calls that ask a trait of a type which nothing says.
    pub open_calls: Vec<(Span, String)>,
    /// In a program with Rust crates: the type parameters for which nothing says all.
    pub open_params: Vec<OpenParam>,
    /// The functions with an error in them, if the rest is looked at all the same: see
    /// `lower/beside.rs`. And whether the error is only in the body.
    pub(crate) left_out: HashMap<*const FnDef, bool>,
    /// Is a module of `std/core` missing for a constant?
    pub(crate) lacks_core: bool,
    /// The checker, if functions of `std/core` still wait for it.
    waiting: Option<Box<Checker<'a>>>,
}

/// `type Item = u32` in an `impl`, by the type's name and its own.
pub type Items<'a> = HashMap<(String, String), (&'a ImplDef, &'a Type)>;

/// `try await x |> .m`: with each word, the type that is behind it and where that is.
struct WordsBefore {
    behind: Vec<(String, Ty, Span)>,
    value: Span,
    whole: Span,
}

pub struct Checker<'a> {
    params: Vec<ParamInfo>,
    traits: HashMap<String, TraitInfo<'a>>,
    /// Type name -> the traits it implements (impls and `deriving`).
    impls: HashMap<String, Vec<String>>,
    /// `impl<T: Show> Show for Held<T>`: for (`Held`, `Show`), what each type
    /// argument has to have.
    conditions: HashMap<(String, String), Vec<Vec<String>>>,
    /// Top-level `val` lines by function name.
    vals: HashMap<String, &'a ValDef>,
    /// Trait default methods: (trait, def).
    default_defs: Vec<(String, &'a FnDef)>,
    /// Each trait's abstract `Self`.
    trait_self: HashMap<String, Ty>,
    promised: HashMap<*const FnDef, &'a ValDef>,
    value_params: HashSet<Span>,
    impl_defs: Vec<&'a ImplDef>,
    items: Items<'a>,
    int_ops: Vec<(Span, Ty)>,
    variant_enums: HashMap<Span, String>,
    /// The patterns such as `Reverse x`, where `Reverse` is a struct of a crate.
    tuple_structs: HashSet<Span>,
    /// The `try`s in `main`, and the last two of `Typed::plain_errors`.
    tries_in_main: HashSet<Span>,
    plain_errors: HashMap<Span, String>,
    /// See `Facts::wrapped_errors`.
    wrapped_errors: HashMap<Span, (String, String)>,
    /// See `Facts::made_errors`.
    made_errors: HashMap<Span, Ty>,
    int_lits: Vec<(Span, Whole, Ty)>,
    /// What a `main` without a written type fails with, where that is, and its `fail` or `try`.
    main_errors: Vec<(Ty, Span, Span)>,
    /// What the ranges go over. It has to stay a whole number.
    counted: Vec<Ty>,
    /// With what each number is as an `f64` and as an `f32`.
    float_lits: Vec<(Span, f64, f32, Ty)>,
    /// Each `a ^ b` right beside a `&&` or `||`, without parentheses.
    bare_xors: Vec<(BinOp, &'a Expr)>,
    /// The keys that a Map is asked for or gets, which need an `==` and a hash.
    /// With the name of the type, if the span is the line that it is in.
    map_keys: Vec<(Span, Ty, Option<String>)>,
    /// The `let`s of a name without a type, which is where a number gets one.
    untyped: Vec<(Span, Ty)>,
    /// What a function with type parameters leaves open for its calls: a parameter without a
    /// type, the name of the function, and its type parameters that this call doesn't have.
    left_open: Vec<(Span, String, Ty, Vec<u32>)>,
    /// The call in an `assert` that ends with a message, if one does, and what
    /// to take away to leave the message out.
    message_of_assert: Option<(Span, Span)>,
    /// The value of each `print`, by where that word starts.
    printed: HashMap<usize, Span>,
    /// The values that nothing takes: a statement, or the end of a loop's body.
    ignored: Vec<(Span, Ty, Vec<Span>, Option<RetCtx>)>,
    /// Where an `ignorable val` is named.
    ignorable: HashSet<Span>,
    dropped_results: HashSet<Span>,
    /// What nothing uses: statements, and the sides of an `if` or `match` that is one.
    unused: HashSet<Span>,
    /// Written `fun`s that end in calls of `ignorable val`: where each is written,
    /// its `fun` span, and its return type variable.
    droppable: HashMap<Span, (Span, u32)>,
    /// Return variables of those `fun`s that nothing has said the type of yet:
    /// variable, the type its body gives, its body span, and the `fun` span.
    pending_closures: HashMap<u32, (Ty, Span, Span)>,
    /// Written `fun`s whose result is dropped where `... -> ()` is wanted.
    dropped_closures: HashSet<Span>,
    /// Each `x == None`, with its `x` and the method that asks the same.
    none_compared: HashMap<Span, (Span, &'static str)>,
    /// The names that came without a `let`, and where.
    first_values: HashMap<String, Span>,
    /// Values that nothing was known of before an Option was needed there.
    became_options: HashSet<Span>,
    /// `low === null || item < low`: the last `low`s, and what is in it.
    known_there: Vec<(String, Vec<Span>, Ty)>,
    /// The items of `for _ in 0..10`.
    never_seen: Vec<Ty>,
    /// What the call around the next closure passes it.
    closure_params: Vec<Ty>,
    conversions: Vec<Conversion>,
    /// See `Typed::open_calls`.
    open_calls: Vec<(Span, String)>,
    /// See `Typed::open_params`.
    params_of_calls: Vec<OpenParam>,
    vars: Vec<VarInfo>,
    scopes: Vec<HashMap<String, Binding>>,
    structs: HashMap<String, StructInfo<'a>>,
    enums: HashMap<String, EnumInfo>,
    /// The enums that have a variant with this name.
    enums_with: HashMap<String, Vec<String>>,
    /// Each `try x`, for a place that needs the Option or the Result itself.
    tries: HashMap<Span, Tried>,
    /// `x.size` of each `x.size 3`, where nothing says yet what `x` is, with the whole call.
    called_late: HashMap<Span, LateCall<'a>>,
    /// Each `Err x`, and what a `fail` would replace: `Err`, or `return Err`.
    errs: HashMap<Span, Span>,
    /// The `Some ` or `Ok ` of each `Some x` and `Ok x`, and each `None`.
    wrapped: HashMap<Span, Span>,
    /// Methods by type name: (method name, its node).
    methods: HashMap<String, Vec<(String, NodeId)>>,
    /// The names of those with a `&mut self`.
    changing: HashSet<&'a str>,
    free_fns: Vec<&'a FnDef>,
    /// Where each of them is.
    free_by_name: HashMap<&'a str, usize>,
    /// The impls of Rust's operators, by operator.
    operators: HashMap<&'static str, Vec<NodeId>>,
    /// Methods in impls: (type name, def, the impl's trait).
    method_defs: Vec<(String, &'a FnDef, Option<String>)>,
    /// The impl each of them is in.
    method_impls: Vec<&'a ImplDef>,
    /// The type parameters of each impl.
    impl_params: HashMap<*const ImplDef, HashMap<String, Ty>>,
    node_ty: HashMap<NodeId, Scheme>,
    checked: HashSet<NodeId>,
    /// See `waiting.rs`: do the functions of `std/core` wait, and which ones?
    core_waits: bool,
    /// Are there warnings beside errors?
    always_warns: bool,
    waiting: HashMap<*const FnDef, NodeId>,
    waiting_by_name: HashMap<&'a str, Vec<NodeId>>,
    /// Those that are checked now.
    now: Vec<NodeId>,
    given: waiting::Given,
    /// The constant that is being checked.
    in_constant: Option<constants::InConstant<'a>>,
    constants: Vec<Constant<'a>>,
    /// What stands in the program outside of everything.
    written: &'a [Stmt],
    /// Each `const`, for `outside.rs`.
    written_constants: Vec<outside::WrittenConstant<'a>>,
    /// What names stand for, by where they are.
    uses: Vec<(Span, outside::Use<'a>)>,
    /// The methods of the program's own impls: of which type and trait.
    own_impls: Vec<(String, String, NodeId)>,
    /// Functions in functions, with their types.
    local_defs: HashMap<&'a str, (&'a FnDef, Ty)>,
    deferred: Vec<Deferred>,
    /// The types that a function without written ones leaves to each of its calls.
    left_to_calls: HashSet<u32>,
    /// From where a shift with the wrong type shows, to its amount.
    shifts: HashMap<(usize, usize), Span>,
    matches: Vec<MatchRecord<'a>>,
    only_patterns: Vec<OnlyPattern<'a>>,
    holes: Vec<(Span, Ty)>,
    ret: Vec<RetCtx>,
    /// How many scopes were open where the `par for` around this code
    /// began: names from those scopes are shared between its threads.
    par_depth: usize,
    /// Does a `break` leave the loop around this code?
    breaks: bool,
    /// Does the last `while` only end with a `return`?
    is_endless: bool,
    /// Inside an `unsafe`.
    trusted: bool,
    interfaces: &'a [Interface],
    /// The standard library's part of the text.
    library: &'a [Span],
    other_packages: &'a [Span],
    /// See `File::shared_names`.
    shared_names: Option<&'a HashSet<String>>,
    /// See `File::trait_files`.
    trait_files: Option<&'a HashMap<String, Arc<[Span]>>>,
    /// See `File::unknown_types`.
    unknown_types: Option<&'a HashMap<String, UnknownType>>,
    /// An error offers a near name.
    has_near_name: bool,
    /// It reads that near name in the place of the misspelt one.
    takes_near_names: bool,
    /// See `File::near_names`.
    near_names: Option<&'a HashMap<String, String>>,
    /// The trait `Rust.pots.Heat` of a `Heat.level x` that is looked at.
    meant_trait: Option<String>,
    /// See `Typed::sorted_map`.
    sorted_map: Option<String>,
    set: Option<String>,
    starts_empty: HashSet<String>,
    /// Methods of Rust types that can't be used, and why.
    refused: Option<&'a HashMap<String, String>>,
    /// The types of Rust crates that the program never names.
    unnamed: Option<&'a HashSet<String>>,
    /// See `File::lengths`.
    lengths: Option<&'a HashMap<String, String>>,
    /// The constants that are the length of a list, until the constants have their types.
    early_lengths: Option<Vec<(String, Span)>>,
    writes_length: bool,
    named_lengths: HashSet<String>,
    uses_crates: bool,
    /// Where a function of a crate is given what its `G::NodeId` is, by the variable of that type.
    families_given: HashMap<u32, Span>,
    /// The functions that the calls so far gave a crate to run, each with the state they get.
    states: Vec<(Ty, Ty)>,
    versions: HashMap<Span, String>,
    led: HashMap<Span, usize>,
    led_anyway: HashSet<Span>,
    /// The type before the stars of a `**x`, and how many there are.
    behind: HashMap<Span, (Ty, usize)>,
    aliased: Option<&'a HashMap<Span, Aliased>>,
    /// The type before a function that an alias names, and what it is if nothing says more.
    usual: Vec<(Ty, Ty, Span)>,
    /// What stands before each `.into`, which Nozomi doesn't have.
    intos: HashMap<Span, Ty>,
    /// The types in errors. Nothing says what the numbers in them are, but that is no other mistake.
    mistaken: Vec<Ty>,
    /// The associated types of Rust's traits: for these types, it is that one.
    families: HashMap<String, Vec<(Vec<Ty>, Ty)>>,
    /// A type is read that is for any `T`, so its associated types stay open.
    is_scheme: bool,
    /// See `File::shapes`.
    shapes: Option<&'a HashMap<String, Type>>,
    /// See `File::rust_traits`.
    rust_traits: Option<&'a HashMap<String, Vec<Having>>>,
    /// The types that an open number can have where a crate makes something of it.
    could_become: HashMap<u32, Vec<String>>,
    /// See `File::trait_methods`.
    trait_uses: Option<&'a HashMap<String, TraitMethod>>,
    /// See `File::rust_signatures`.
    rust_signatures: Option<&'a HashMap<String, [String; 2]>>,
    /// Methods of Rust traits for Nozomi's own types, by name.
    trait_methods: HashMap<String, Vec<NodeId>>,
    /// Where they are used.
    trait_calls: HashMap<Span, String>,
    asked: HashMap<Span, Ty>,
    self_types: HashMap<*const FnDef, Ty>,
    /// The type parameters each function's annotations can name.
    fn_generics: HashMap<*const FnDef, HashMap<String, Ty>>,
    /// Those of the functions around the code being checked.
    generics: Vec<HashMap<String, Ty>>,
    /// `m[k].push x`: the type an entry starts as.
    map_entries: Vec<(Span, Ty)>,
    map_targets: HashSet<Span>,
    ordered_updates: HashSet<Span>,
    calls_in_places: HashSet<Span>,
    /// Each `m[k]` that something changes, with the method that does if it's the whole of it.
    changed_entries: HashMap<Span, Option<String>>,
    /// Calls with labels of what isn't known yet: the callee, the arguments.
    late_calls: Vec<(Ty, Vec<(Option<String>, Ty, Span)>)>,
    /// The arguments that are a name or a literal.
    plain_args: HashSet<Span>,
    /// The arguments that are ranges.
    range_args: HashSet<Span>,
    /// Each `text.contains` and the like.
    searches: HashSet<Span>,
    /// The steps after a `try` or an `await` of something whose type isn't known yet.
    words_first: HashMap<usize, WordsBefore>,
    /// The `x.name` that get arguments, in a program with Rust crates.
    called: HashSet<Span>,
    /// The `','` in `text.split ','`, by its `text.split`.
    written_chars: HashMap<Span, (Span, char)>,
    /// The written characters that are a `u8`.
    wanted_bytes: HashSet<Span>,
    /// The enum that the place of a `.Ready` asks for.
    wanted_enums: HashMap<Span, Ty>,
    /// What gives a written character that is a `char` so far, by the place of that.
    written_chars_of: HashMap<Span, Vec<&'a Expr>>,
    is_eval: bool,
    /// Is a whole number an `i64` only because nothing says its type?
    took_i64: bool,
    is_parallel: bool,
    is_async: bool,
    awaits_at_top: bool,
    /// The next closure is the one that `Task.scope` takes.
    is_scope: bool,
    /// The error type of each task scope whose result has none.
    calm_scopes: Vec<(Ty, Span)>,
    /// The `let`s without a type, and the uses of those that hold no plain value.
    lets: Vec<lets::Let<'a>>,
    used: Vec<lets::Used>,
    /// Where the names from them are used.
    names_of_lets: Vec<(Span, usize)>,
    /// How many variables there are so far.
    variables: usize,
    /// Where a variable that is an Option or a Result is used as what is in it, by its number.
    used_whole: Vec<(Span, usize)>,
    /// What each `select` waits for.
    events: Vec<&'a Expr>,
    /// How many values the variant about to be checked is given.
    variant_args: usize,
    jumps: Jumps,
    self_ty: Vec<Ty>,
    /// The blocks whose last line has no value, and each `if` without an `else`: where the value is
    /// missing, and a variable that may be meant. It has no name if it is what the `if` gives.
    valueless: HashMap<Span, (Span, Option<(String, Ty)>)>,
    /// Where the blocks end whose last line is a loop.
    loop_ends: HashSet<usize>,
    expr_types: HashMap<*const Expr, Ty>,
    pats: Vec<(Span, Ty)>,
    chains: lazy::Chains<'a>,
    local_fns: Vec<(*const FnDef, Ty)>,
    /// What is written without a type; only collected for `open_types`.
    open: Option<Vec<open_types::Open>>,
    /// Each `within` that has a Result around the one of a Rust crate, and that one.
    twice: Vec<(Span, Ty)>,
    pub errors: Vec<CheckError>,
}

/// Check a whole file. Returns every error found, in source order.
pub fn check_file(file: &File) -> Vec<CheckError> {
    check_file_facts(file).0
}

/// Check a whole file; also return the facts the interpreter uses.
pub fn check_file_facts(file: &File) -> (Vec<CheckError>, Facts) {
    let (errors, facts, ..) = check_file_typed(file);
    (errors, facts)
}

/// What comes after `link::EVAL` to print the value of this expression, once it has no error, and
/// whether a whole number is an `i64` because nothing says its type.
pub fn printed_as(file: &File, sources: &Sources) -> Result<(&'static str, bool), Vec<CheckError>> {
    let mut c = Checker::new();
    c.check(file);

    if !c.errors.is_empty() {
        let mut errors = check_file(file);
        crate::fix::write_fixes(&mut errors, sources);
        return Err(errors);
    }

    let main = c.free_fns.iter().find(|f| f.name == "main").copied();
    let typed = c.typed();
    let value = main.and_then(crate::link::last_value).map(|value| &typed.exprs[&(value as *const _)]);

    let shown = match value.filter(|t| **t != unit()) {
        Some(t) if c.implements(t, "Display") == Some(true) => ":",
        Some(_) => ":?",
        None => "",
    };
    Ok((shown, c.took_i64))
}

/// Check a whole file and keep every type, for the backends.
pub fn check_file_typed(file: &File) -> (Vec<CheckError>, Facts, Typed<'_>, Found) {
    check_with(Checker::new(), file)
}

/// The same with the warnings about the text also if there are errors.
pub fn check_for_editor(file: &File) -> (Vec<CheckError>, Facts, Typed<'_>, Found) {
    check_with(Checker { always_warns: true, ..Checker::new() }, file)
}

/// The same for a program that is lowered next, which has the functions of `std/core` checked that
/// it needs.
pub fn check_to_lower(file: &File) -> (Vec<CheckError>, Facts, Typed<'_>, Found) {
    check_with(Checker { core_waits: true, ..Checker::new() }, file)
}

fn check_with<'a>(mut c: Checker<'a>, file: &'a File) -> (Vec<CheckError>, Facts, Typed<'a>, Found) {
    c.check(file);
    let mut typed = c.typed();
    let main = file.items.iter().rev().find_map(|item| match item {
        Stmt::Fns { fns, .. } => fns.iter().find(|f| f.name == "main"),
        _ => None,
    });

    if let Some(main) = main.filter(|_| !file.is_eval) {
        c.check_main(main, &typed);
    }

    let mut found = Found::default();

    if c.errors.is_empty() || c.always_warns {
        found = crate::lint::walk(file, &typed, |t| c.show(t));
    }

    let mut facts = Facts {
        variants: std::mem::take(&mut c.variant_enums),
        wrapped_errors: std::mem::take(&mut c.wrapped_errors),
        made_errors: std::mem::take(&mut c.made_errors),
        dropped_closures: std::mem::take(&mut c.dropped_closures),
        ..Facts::default()
    };

    for (span, t) in std::mem::take(&mut c.int_ops) {
        if let Ty::Con(n, _) = c.resolve(&t) {
            if let Some(name) = INTS.iter().find(|i| **i == n) {
                facts.int_ops.insert(span, *name);
            } else if n == "f32" {
                facts.singles.insert(span);
            } else if n == "f64" {
                facts.doubles.insert(span);
            } else if crate::link::is_duration(&n) {
                facts.durations.insert(span);
            }
        }
    }

    if let Some((def, Ty::Fn(params, ret))) = main.and_then(|main| Some((main, typed.fns.get(&(main as *const _))?))) {
        facts.main = params.iter().map(|p| p.ty.clone()).collect();
        facts.gives_code = gives_code(def, ret);
        facts.main_error = match &**ret {
            Ty::Con(n, args) if n == "Result" => c.without_display(&args[1]),
            _ => None,
        };
    }

    typed.main_error = facts.main_error.clone();
    facts.plain_errors = typed.plain_errors.clone();
    facts.is_parallel = c.is_parallel;
    facts.is_async = c.is_async;

    facts.map_targets = std::mem::take(&mut c.map_targets);
    facts.ordered_updates = std::mem::take(&mut c.ordered_updates);
    facts.calls_in_places = std::mem::take(&mut c.calls_in_places);
    facts.value_params = std::mem::take(&mut c.value_params);
    facts.dropped_results = std::mem::take(&mut c.dropped_results);

    for (span, t) in std::mem::take(&mut c.map_entries) {
        match c.resolve(&t) {
            Ty::Con(n, _) if matches!(n.as_str(), "Vector" | "Map" | "String") || c.starts_empty.contains(&n) => {
                drop(facts.map_entries.insert(span, n))
            }
            Ty::Error | Ty::Var(_) => {}
            t => {
                let s = c.show(&t);
                let e = c.error("type-mismatch", &span, format!("a new entry can't start as an empty `{s}`"));
                e.help = Some("put a value in with `m[k] = …` first, or look it up with `m.get k`".into());
            }
        }
    }

    for test in &file.tests {
        c.check_test(&test.name, &typed);
    }

    if c.errors.is_empty() {
        c.check_what_constants_do(&typed);
    }

    c.say_both_results(file);
    c.lead_to_lets(&typed);
    c.join_used_whole();
    c.join_missing_variants();
    c.lead_to_bodies(&file.library, &typed);
    let mut errors = errors_that_stay(file, std::mem::take(&mut c.errors), c.has_near_name);
    // What the library's code says doesn't help.
    let is_shown = |at: &Span| *at != NOWHERE && !file.library.iter().any(|part| part.contains(&at.start));

    for e in &mut errors {
        e.notes.retain(|n| is_shown(&n.0));
        e.with_written_names();
    }

    if errors.iter().any(|e| is_shown(&e.span)) {
        errors.retain(|e| is_shown(&e.span));
    }

    errors.sort_by_key(|e| e.span.start);
    let constants = std::mem::take(&mut c.constants);
    typed.waiting = Some(Box::new(c)).filter(|c| c.core_waits);

    if errors.is_empty() {
        errors = constants::that_stop(file, constants, &mut typed);
        errors.iter_mut().for_each(CheckError::with_written_names);
        errors.sort_by_key(|e| e.span.start);
    }

    (errors, facts, typed, found)
}

/// Without each "the type isn't known" that is only there because of a misspelt name: the right one
/// says the type.
fn errors_that_stay(file: &File, mut errors: Vec<CheckError>, has_near_name: bool) -> Vec<CheckError> {
    let is_open = |e: &CheckError| e.code == "annotation-needed";

    if has_near_name && errors.iter().any(is_open) {
        let mut repaired = Checker::new();
        repaired.takes_near_names = true;
        repaired.check(file);
        errors.retain(|e| !is_open(e) || repaired.errors.iter().any(|other| is_open(other) && other.span == e.span));
    }

    errors
}

/// `$body` with `$t` as the Rust type of this name. A `usize` has 64 bits, also
/// where the compiler itself runs with 32, as in a browser.
macro_rules! by_int_type {
    ($name:expr, $t:ident => $body:expr) => {
        by_int_type!(@ $name, $t, $body, i8 i16 i32 i64 i128 u8 u16 u32 u64 u128)
    };
    (@ $name:expr, $t:ident, $body:expr, $($of:ident)*) => {
        match $name {
            $(stringify!($of) => { type $t = $of; $body })*
            "usize" => { type $t = u64; $body }
            "isize" => { type $t = i64; $body }
            other => unreachable!("`{other}` isn't a whole number type"),
        }
    };
}
pub(crate) use by_int_type;

/// Does the program end with the number that `main` gives? Only if it says so with a type: a last
/// value that happens to be a `u8` is no code.
pub(crate) fn gives_code(main: &FnDef, ret: &Ty) -> bool {
    main.ret.is_some() && *unwrapped(ret) == con("u8")
}

/// What a call gives in the end: the value in a future or a `Result`.
fn unwrapped(mut t: &Ty) -> &Ty {
    while let Ty::Con(n, of) = t {
        if n != ASYNC && n != "Result" {
            break;
        }

        t = &of[0];
    }

    t
}

/// The smallest and largest number of an integer type.
pub fn int_range(name: &str) -> (Whole, Whole) {
    by_int_type!(name, T => (T::MIN.into(), T::MAX.into()))
}

impl<'a> Checker<'a> {
    fn new() -> Self {
        let mut c = Checker {
            params: Vec::new(),
            traits: HashMap::new(),
            impls: HashMap::new(),
            conditions: HashMap::new(),
            vals: HashMap::new(),
            default_defs: Vec::new(),
            trait_self: HashMap::new(),
            promised: HashMap::new(),
            value_params: HashSet::new(),
            impl_defs: Vec::new(),
            items: HashMap::new(),
            int_ops: Vec::new(),
            variant_enums: HashMap::new(),
            tuple_structs: HashSet::new(),
            tries_in_main: HashSet::new(),
            plain_errors: HashMap::new(),
            wrapped_errors: HashMap::new(),
            made_errors: HashMap::new(),
            par_depth: 0,
            breaks: false,
            is_endless: false,
            trusted: false,
            interfaces: &[],
            library: &[],
            other_packages: &[],
            shared_names: None,
            trait_files: None,
            unknown_types: None,
            near_names: None,
            has_near_name: false,
            takes_near_names: false,
            meant_trait: None,
            sorted_map: None,
            starts_empty: HashSet::new(),
            set: None,
            refused: None,
            unnamed: None,
            lengths: None,
            uses_crates: false,
            states: Vec::new(),
            families_given: HashMap::new(),
            twice: Vec::new(),
            shapes: None,
            rust_traits: None,
            could_become: HashMap::new(),
            trait_uses: None,
            rust_signatures: None,
            trait_methods: HashMap::new(),
            trait_calls: HashMap::new(),
            versions: HashMap::new(),
            led: HashMap::new(),
            led_anyway: HashSet::new(),
            behind: HashMap::new(),
            aliased: None,
            usual: Vec::new(),
            intos: HashMap::new(),
            mistaken: Vec::new(),
            families: HashMap::new(),
            is_scheme: false,
            asked: HashMap::new(),
            self_types: HashMap::new(),
            fn_generics: HashMap::new(),
            generics: Vec::new(),
            map_entries: Vec::new(),
            map_targets: HashSet::new(),
            ordered_updates: HashSet::new(),
            calls_in_places: HashSet::new(),
            changed_entries: HashMap::new(),
            late_calls: Vec::new(),
            plain_args: HashSet::new(),
            range_args: HashSet::new(),
            searches: HashSet::new(),
            words_first: HashMap::new(),
            called: HashSet::new(),
            written_chars: HashMap::new(),
            wanted_bytes: HashSet::new(),
            wanted_enums: HashMap::new(),
            written_chars_of: HashMap::new(),
            is_eval: false,
            took_i64: false,
            is_parallel: false,
            is_async: false,
            is_scope: false,
            awaits_at_top: false,
            calm_scopes: Vec::new(),
            lets: Vec::new(),
            used: Vec::new(),
            names_of_lets: Vec::new(),
            variables: 0,
            used_whole: Vec::new(),
            events: Vec::new(),
            variant_args: 0,
            jumps: Jumps::OutsideLoops,
            int_lits: Vec::new(),
            main_errors: Vec::new(),
            counted: Vec::new(),
            float_lits: Vec::new(),
            bare_xors: Vec::new(),
            map_keys: Vec::new(),
            untyped: Vec::new(),
            left_open: Vec::new(),
            message_of_assert: None,
            printed: HashMap::new(),
            ignored: Vec::new(),
            ignorable: HashSet::new(),
            dropped_results: HashSet::new(),
            unused: HashSet::new(),
            droppable: HashMap::new(),
            pending_closures: HashMap::new(),
            dropped_closures: HashSet::new(),
            none_compared: HashMap::new(),
            first_values: HashMap::new(),
            became_options: HashSet::new(),
            known_there: Vec::new(),
            never_seen: Vec::new(),
            closure_params: Vec::new(),
            conversions: Vec::new(),
            open_calls: Vec::new(),
            params_of_calls: Vec::new(),
            vars: Vec::new(),
            scopes: vec![HashMap::new()],
            structs: HashMap::new(),
            enums: HashMap::new(),
            methods: HashMap::new(),
            changing: HashSet::new(),
            free_fns: Vec::new(),
            free_by_name: HashMap::new(),
            enums_with: HashMap::new(),
            tries: HashMap::new(),
            called_late: HashMap::new(),
            errs: HashMap::new(),
            wrapped: HashMap::new(),
            operators: HashMap::new(),
            method_defs: Vec::new(),
            method_impls: Vec::new(),
            impl_params: HashMap::new(),
            node_ty: HashMap::new(),
            checked: HashSet::new(),
            core_waits: false,
            always_warns: false,
            waiting: HashMap::new(),
            waiting_by_name: HashMap::new(),
            now: Vec::new(),
            given: waiting::Given::default(),
            in_constant: None,
            written: &[],
            early_lengths: Some(Vec::new()),
            writes_length: false,
            named_lengths: HashSet::new(),
            constants: Vec::new(),
            written_constants: Vec::new(),
            uses: Vec::new(),
            own_impls: Vec::new(),
            local_defs: HashMap::new(),
            deferred: Vec::new(),
            left_to_calls: HashSet::new(),
            shifts: HashMap::new(),
            matches: Vec::new(),
            only_patterns: Vec::new(),
            holes: Vec::new(),
            ret: Vec::new(),
            self_ty: Vec::new(),
            valueless: HashMap::new(),
            loop_ends: HashSet::new(),
            expr_types: HashMap::new(),
            pats: Vec::new(),
            chains: lazy::Chains::default(),
            local_fns: Vec::new(),
            open: None,
            errors: Vec::new(),
        };
        let t = |s: &str| parse_type(s).unwrap();
        c.enums.insert(
            "Option".into(),
            EnumInfo {
                at: 0,
                params: vec!["T".into()],
                variants: vec![
                    VariantSig { name: "Some".into(), payload: vec![t("T")], record: None, from: false },
                    VariantSig { name: "None".into(), payload: vec![], record: None, from: false },
                ],
            },
        );
        c.enums.insert(
            "Result".into(),
            EnumInfo {
                at: 0,
                params: vec!["T".into(), "E".into()],
                variants: vec![
                    VariantSig { name: "Ok".into(), payload: vec![t("T")], record: None, from: false },
                    VariantSig { name: "Err".into(), payload: vec![t("E")], record: None, from: false },
                ],
            },
        );
        c
    }

    fn typed(&mut self) -> Typed<'a> {
        let mut t = Typed {
            impls: self.impls.clone(),
            trait_self: self.trait_self.clone(),
            writes_length: self.writes_length,
            named_lengths: std::mem::take(&mut self.named_lengths),
            plain_errors: std::mem::take(&mut self.plain_errors),
            ..Typed::default()
        };
        t.conditions = self.conditions.clone();
        t.awaits_at_top = self.awaits_at_top;
        t.sorted_map = self.sorted_map.clone();
        t.set = self.set.clone();
        t.starts_empty = self.starts_empty.clone();
        t.items = self.items.clone();

        for f in &self.free_fns {
            t.free_fns.insert(f.name.clone(), f);
        }

        for (ty, f, tr) in &self.method_defs {
            t.methods.entry(ty.clone()).or_default().push((f, tr.clone()));
        }

        for (tr, f) in &self.default_defs {
            t.defaults.entry(tr.clone()).or_default().push(f);
        }

        self.give_types(&mut t);
        self.give_signatures(&self.node_ty.keys().copied().collect::<Vec<_>>(), &mut t);
        t
    }

    fn give_signatures(&self, nodes: &[NodeId], t: &mut Typed<'a>) {
        for &n in nodes.iter().filter(|n| !self.is_waiting(**n)) {
            t.fns.insert(self.node_def(n), self.zonk(&self.node_ty[&n].ty));
        }
    }

    /// What is known since the last time.
    fn give_types(&mut self, t: &mut Typed<'a>) {
        let (vars, params) = (self.given.vars, self.given.params);

        // A float nothing fixes is an `f64`, as the interpreter has it.
        for v in &mut self.vars[vars..] {
            if v.link.is_none() && v.kind == Kind::Float {
                v.link = Some(con("f64"));
            }
        }

        t.promised.extend(std::mem::take(&mut self.promised));
        t.trait_calls.extend(std::mem::take(&mut self.trait_calls));
        t.versions.extend(std::mem::take(&mut self.versions));
        t.led.extend(std::mem::take(&mut self.led));
        t.led_anyway.extend(std::mem::take(&mut self.led_anyway));
        t.open_calls.append(&mut self.open_calls);

        for (span, of) in std::mem::take(&mut self.asked) {
            if !self.has_open(&of) {
                t.asked.insert(span, self.zonk(&of));
            }
        }

        for p in std::mem::take(&mut self.params_of_calls) {
            if self.has_open(&p.ty) {
                t.open_params.push(OpenParam { ty: self.zonk(&p.ty), ..p });
            }
        }

        let open = self.vars.iter().enumerate().skip(vars).filter(|(_, v)| v.link.is_none());
        t.numbers.extend(open.filter_map(|(i, v)| Some((i as u32, kind_of_number(v.kind)?))));
        t.params.extend(self.params[params..].iter().map(|p| (p.name.clone(), p.bounds.clone())));
        let of_others = self.params.iter().enumerate().skip(params);
        t.param_items.extend(of_others.filter_map(|(i, p)| Some((i as u32, p.of.clone()?))));

        for (e, ty) in std::mem::take(&mut self.expr_types) {
            t.exprs.insert(e, self.zonk(&ty));
        }

        for (span, ty) in std::mem::take(&mut self.pats) {
            t.pats.insert(span, self.zonk(&ty));
        }

        for (f, ty) in std::mem::take(&mut self.local_fns) {
            t.fns.insert(f, self.zonk(&ty));
        }

        for (def, ty) in std::mem::take(&mut self.self_types) {
            t.self_types.insert(def, self.zonk(&ty));
        }

        self.given = waiting::Given { vars: self.vars.len(), params: self.params.len() };
    }

    fn error(&mut self, code: &'static str, span: &Span, message: impl Into<String>) -> &mut CheckError {
        self.errors.push(CheckError::new(code, span, message));
        self.errors.last_mut().unwrap()
    }

    /// Can a `to` be made from this?
    fn check_conversion(&mut self, Conversion { span, to, name, from: t, is_inside }: &Conversion) {
        let from = match self.resolve(t) {
            Ty::Con(from, _) => from,
            Ty::Var(v) if self.vars[v as usize].kind == Kind::Float => "f64".into(),
            Ty::Var(v) => {
                let is_hole = self.holes.iter().any(|(_, hole)| self.resolve(hole) == Ty::Var(v));

                // That of a number is reported already.
                if self.vars[v as usize].kind == Kind::Any && !self.left_to_calls.contains(&v) && !is_hole {
                    let e = self.error("annotation-needed", span, "the type of the value here isn't known");
                    e.label = Some(match is_inside {
                        true => format!("this function needs it for `{to}.{name}`"),
                        false => format!("`{to}.{name}` needs it"),
                    });
                    e.help = Some("write the type where the value comes from, as in `let x: u32? = None`".into());
                }

                return;
            }
            Ty::Error => return,
            _ => String::new(),
        };

        let is_float = FLOATS.contains(&from.as_str());
        let is_int = INTS.contains(&from.as_str());
        let is_possible = is_int
            || match to.as_str() {
                "String" | "Vector" => true,
                "f32" | "f64" => is_float,
                "char" => false,
                _ if name == "truncate_from" => is_float,
                _ => from == "char" || from == "bool",
            };
        if is_possible {
            if name == "from" && !always_fits(&from, to) {
                let message = format!("`{to}.from` can't take a `{from}`: not every `{from}` fits a `{to}`");
                let other = if to == "char" { "" } else { &format!(", and `{to}.truncate_from x` keeps what fits") };
                self.error("type-mismatch", span, message).help =
                    Some(format!("`{to}.try_from x` gives a Result{other}"));
            }

            return;
        }

        let shown = self.show(t);
        let shown = if shown == "{float}" { "f64".into() } else { shown };

        let help = match from.as_str() {
            _ if is_float && INTS.contains(&to.as_str()) => Some(format!(
                "`{to}.truncate_from x` drops what is after the point; `{to}.truncate_from x.round` rounds"
            )),
            _ if self.wraps(t).is_some() => Some("what is in it is `.value`".into()),
            "String" => Some("`.parse` reads a number from text".into()),
            _ => self.uncalled(t),
        };

        let e = self.error("type-mismatch", span, format!("`{to}.{name}` can't take a `{shown}`"));
        e.label = is_inside.then(|| "this function does that with what it gets".into());
        e.help = help;
    }

    /// A test that gives something back checks nothing.
    fn check_test(&mut self, name: &str, typed: &Typed) {
        let Some(def) = typed.free_fns.get(name) else { return };
        let Some(Ty::Fn(_, ret)) = typed.fns.get(&(*def as *const _)) else { return };
        let ret = unwrapped(ret);

        if matches!(ret, Ty::Error | Ty::Var(_)) || *ret == unit() {
            return;
        }

        let shown = self.show(ret);
        let e = self.error(
            "wrong-test",
            &expressions::last_expr_span(&def.body),
            format!("nothing looks at this `{shown}`"),
        );
        e.help = Some("a test says what has to be true with `assert …`".into());
    }

    fn nothing_calls(&mut self, function: Span, params: &[FnParam]) {
        let is_called_alone = params.iter().all(|p| p.ty == unit());
        let e = self.error("unused-result", &function, "this is a function, and nothing calls it");
        e.fix = Fix::insert(Applies::Maybe, function.end, " ()").filter(|_| is_called_alone);
        e.help = e.fix.is_none().then(|| "give it its arguments".into());
    }

    fn check_main(&mut self, main: &FnDef, typed: &Typed) {
        let Some(Ty::Fn(params, ret)) = typed.fns.get(&(main as *const _)) else { return };

        for (p, param) in main.params.iter().zip(params) {
            let item = match &param.ty {
                Ty::Con(n, args) if n == "Vector" && p.label.is_none() => &args[0],
                // Without the flag, it's `None`. A `bool` is `false` without it.
                Ty::Con(n, args) if n == "Option" && p.label.is_some() && args[0] != con("bool") => &args[0],
                ty => ty,
            };

            let supported = match item {
                Ty::Con(n, _) => {
                    INTS.contains(&n.as_str())
                        || FLOATS.contains(&n.as_str())
                        || matches!(n.as_str(), "String" | "str" | "bool" | "char")
                }
                Ty::Var(_) | Ty::Error => true,
                Ty::Tuple(parts) => parts.is_empty(),
                _ => false,
            };

            if !supported {
                let shown = self.show(&param.ty);
                let kind = if p.label.is_some() { "flag" } else { "argument" };
                let message = format!("the command line can't give `main` a `{shown}` {kind}");
                let e = self.error("type-mismatch", &p.pat.span, message);
                e.help = Some("use text, a number, a character or a bool, or a positional Vector of them".into());
            }
        }

        // A script that ends with `let main = fun …` binds it and stops.
        let bound = match &main.body.kind {
            ExprKind::Block(stmts) if crate::lower::is_script(main) => match stmts.last() {
                Some(Stmt::Let { pat, value, .. }) => {
                    matches!(&pat.kind, PatKind::Bind { name, .. } if name == "main").then_some(value)
                }
                _ => None,
            },
            _ => None,
        };

        let given = unwrapped(ret);

        if let (Ty::Con(n, _), Some(_)) = (given, main.ret.as_ref().filter(|_| *given != con("u8"))) {
            if INTS.contains(&n.as_str()) {
                let message = format!("`main` gives the code that the program ends with, which is a `u8`: found `{n}`");
                let e = self.error("type-mismatch", &expressions::last_expr_span(&main.body), message);
                e.help = Some("write `let main () : u8 = …`".into());
            }
        }

        let (ty, span) = match bound {
            Some(value) => (&typed.exprs[&(value as *const _)], value.span.clone()),
            None => (&**ret, expressions::last_expr_span(&main.body)),
        };

        let Ty::Fn(params, _) = unwrapped(ty) else { return };

        // `xs.push` on the last line, and not a function that `main` is or makes.
        if bound.is_none() && !matches!(expressions::last_expr(&main.body).kind, ExprKind::Closure { .. }) {
            self.nothing_calls(span, params);
        } else {
            let message = "`main` must be a function with no parameters, or with the arguments of the command \
                           line: this one gives a function, which nothing calls";
            let e = self.error("type-mismatch", &span, message);
            e.help = Some("write `let main () =`, with what the program does on the lines below it".into());
        }
    }

    fn finish(&mut self) {
        let pending: Vec<u32> = self.pending_closures.keys().copied().collect();

        for v in pending {
            self.settle_closure(v);
        }

        for t in std::mem::take(&mut self.never_seen) {
            if let Ty::Var(v) = self.resolve(&t) {
                if self.vars[v as usize].kind == Kind::Int {
                    self.expect(&con("i64"), &t, &NOWHERE);
                }
            }
        }

        self.check_chains();
        self.take_known_out();

        // Literals that don't fit their type.
        for (span, t, calls, around) in std::mem::take(&mut self.ignored) {
            let t = self.resolve(&t);

            if t == unit() || matches!(t, Ty::Var(_) | Ty::Error) {
                continue;
            }

            if let Ty::Fn(params, _) = &t {
                self.nothing_calls(span, params);
                continue;
            }

            if self.is_future(&t) {
                self.unused_future(&span, "run it here with `await`, or next to other tasks with `tasks.spawn`");
                continue;
            }

            if calls.iter().all(|call| self.ignorable.contains(call)) {
                continue;
            }

            let shown = self.show(&t);
            self.ret.extend(around);
            let can_try = self.taken_out(&t).is_some_and(|(_, can_try)| can_try);
            self.ret.pop();
            // An `Err` that nobody sees is seldom meant.
            let (help, word) = match can_try {
                true => ("it may be an `Err`: `try` returns it, and `_ = …` ignores it", "try "),
                false => ("use it, or throw it away with `_ = …`", "_ = "),
            };
            let e = self.error("unused-result", &span, format!("this gives a `{shown}` that nothing uses"));
            e.help = Some(help.into());
            e.fix = Fix::insert(Applies::Maybe, span.start, word);
        }

        for (error, span) in std::mem::take(&mut self.calm_scopes) {
            let error = self.resolve(&error);

            if !matches!(error, Ty::Var(_) | Ty::Error) && error != unit() {
                let error = self.show(&error);
                let message = format!("a task in this scope can fail with a `{error}`, and the scope doesn't say so");
                self.error("type-mismatch", &span, message).help = Some("end the scope with `Ok ()`".into());
            }
        }

        for event in std::mem::take(&mut self.events) {
            if !self.is_event(event) {
                let message = "a `select` can't wait for this: it may be stopped halfway, and then work is lost";
                self.error("type-mismatch", &event.span, message).help = Some(
                    "it can wait for `recv`, `accept`, `read` and `Time.sleep`: do other work in a task that sends its result \
                     to a channel, or use `race` and an enum of events if nothing can be \
                     lost"
                        .into(),
                );
            }
        }

        let literals = std::mem::take(&mut self.int_lits);

        for (span, n, t) in &literals {
            if let Ty::Con(name, _) = self.resolve(t) {
                if INTS.contains(&name.as_str()) {
                    let (lo, hi) = int_range(&name);

                    if *n < lo || *n > hi {
                        let e = self.error("type-mismatch", span, format!("`{n}` doesn't fit in a `{name}`"));
                        e.label = Some(format!("a `{name}` holds {lo} to {hi}"));
                    }
                }
            }
        }

        for (span, double, single, t) in std::mem::take(&mut self.float_lits) {
            let (name, is_too_large, largest) = match self.resolve(&t) {
                Ty::Con(name, _) if name == "f32" => ("f32", single.is_infinite(), format!("{:?}", f32::MAX)),
                Ty::Con(..) | Ty::Var(_) => ("f64", double.is_infinite(), format!("{:?}", f64::MAX)),
                _ => continue,
            };

            if is_too_large {
                let minus = if double < 0.0 { "-" } else { "" };
                let e = self.error("type-mismatch", &span, format!("this number doesn't fit in an `{name}`"));
                e.label = Some(format!("an `{name}` goes up to {largest}"));
                e.help = Some(format!("write `{minus}{name}.INFINITY` if this should be infinite"));
            }
        }

        for (op, xor) in std::mem::take(&mut self.bare_xors) {
            self.check_bare_xor(op, xor);
        }

        for conversion in std::mem::take(&mut self.conversions) {
            self.check_conversion(&conversion);
        }

        // Typed holes report what they need.
        for (span, t) in std::mem::take(&mut self.holes) {
            let s = self.show(&t);
            let e = self.error("typed-hole", &span, format!("this hole needs a value of type `{s}`"));
            e.label = Some(format!("expected `{s}`"));
        }

        // Exhaustiveness.
        for m in std::mem::take(&mut self.matches) {
            let ty = self.zonk(&m.ty);

            if matches!(ty, Ty::Var(_) | Ty::Error) || m.arms.iter().any(|(p, _)| self.is_broken(p)) {
                continue;
            }

            let mut rows: Vec<Vec<SPat>> = Vec::new();

            for (p, is_guarded) in &m.arms {
                if !self.add_arm(&mut rows, p, &ty, *is_guarded) {
                    let of_arm = expand_or(&self.simplify(p)).into_iter().map(|(row, _)| row).collect();
                    self.never_matches("arm", &p.span, of_arm, &ty);
                }
            }

            if let Some(w) = self.missing(&rows, std::slice::from_ref(&ty)) {
                let tname = self.show(&ty);

                let (message, event) = match m.what.as_str() {
                    "`select`" => (format!("the arms for this don't cover every `{tname}`"), " <- …"),
                    what => (format!("this {what} doesn't cover every `{tname}`"), ""),
                };

                let e = self.error("non-exhaustive", &m.span, message);
                e.label = Some(format!("not matched: `{}`", w[0]));
                e.help =
                    Some(format!("add the missing arm, with a typed hole for its result: `| {}{event} -> ???`", w[0]));
            }
        }

        for only in std::mem::take(&mut self.only_patterns) {
            let ty = self.zonk(&only.ty);

            if matches!(ty, Ty::Var(_) | Ty::Error) || self.is_broken(only.pat) {
                continue;
            }

            let mut rows = Vec::new();

            if has_sides(only.pat) {
                self.add_arm(&mut rows, only.pat, &ty, false);
            } else {
                rows.push(vec![self.simplify(only.pat)]);
            }

            let Some(help) = only.help else { continue };

            if let Some(w) = self.missing(&rows, std::slice::from_ref(&ty)) {
                let e = self.error("non-exhaustive", &only.pat.span, "this pattern doesn't always match");
                e.label = Some(format!("not matched: `{}`", w[0]));
                e.help = Some(help.into());
            }
        }

        // Numbers with no type, reported once each. Another error may be why nothing says it.
        let applies = if self.errors.is_empty() { Applies::Machine } else { Applies::Maybe };
        let mut seen = HashSet::new();
        let mut mistaken = Vec::new();
        self.mistaken.iter().for_each(|t| self.free_vars(t, &mut mistaken));

        for v in 0..self.vars.len() {
            if self.vars[v].link.is_some() {
                continue;
            }

            let kind = self.vars[v].kind;

            if mistaken.contains(&(v as u32)) {
                continue;
            }

            if matches!(kind, Kind::Int | Kind::Num | Kind::Parsed) && seen.insert(v) {
                let span = self.vars[v].born_at.clone();

                if self.errors.iter().any(|e| e.span == span) {
                    continue;
                }

                let bound = self.untyped.iter().filter(|(_, t)| self.resolve(t) == Ty::Var(v as u32));
                let bound = bound.map(|(at, _)| at).min_by_key(|at| at.start).cloned();
                let literal = literals.iter().find(|(_, _, t)| self.resolve(t) == Ty::Var(v as u32));
                // Without a name for it, the mark is where the edit is.
                let span = bound.or(literal.map(|(at, ..)| at.clone())).unwrap_or(span);
                // Only some types are right for an `impl Into<Size>`.
                let taken = self.could_become.get(&(v as u32)).map(Vec::as_slice).unwrap_or_default();
                let fits =
                    |t: &&String, n| INTS.contains(&t.as_str()) && (int_range(t).0..=int_range(t).1).contains(&n);
                // A smaller type could overflow, and `nozomi fix` writes this one.
                let usual = |n: Whole| match taken.iter().filter(|t| fits(t, n)).max_by_key(|t| int_range(t).1) {
                    Some(taken) => taken.clone(),
                    None if i64::try_from(n).is_ok() => "i64".into(),
                    None => type_for(n).into(),
                };
                let help = match literal {
                    Some((_, n, _)) => format!("write its type after the digits, as in `{n}{}`", usual(*n)),
                    None => "write the type of a name or parameter that it flows into, as in `let n: u32 = …`".into(),
                };
                let fix = literal.and_then(|(at, n, _)| Fix::insert(applies, at.end, usual(*n)));
                let e = self.error("annotation-needed", &span, "the type of this number isn't known");
                e.fix = fix;
                e.label = Some("integers have no default type".into());
                e.help = Some(help);
            }
        }

        // Many literals can share one open type; keep the first per line.
        let mut lines = HashSet::new();
        self.errors
            .retain(|e| e.code != "annotation-needed" || !e.message.contains("number") || lines.insert(e.span.start));
    }
}

/// A type for the example in a help: the usual one that `n` fits in.
fn type_for(n: Whole) -> &'static str {
    let types = if n.is_negative() { ["i32", "i64", "i128"] } else { ["u32", "u64", "u128"] };
    let fits = |t: &&str| (int_range(t).0..=int_range(t).1).contains(&n);
    types.into_iter().find(fits).unwrap_or("u128")
}

/// As `with_kinds_of_numbers` says it.
fn kind_of_number(k: Kind) -> Option<&'static str> {
    match k {
        Kind::Int => Some("whole number"),
        Kind::Float => Some("number with a point"),
        Kind::Num | Kind::Parsed => Some("number"),
        Kind::Any => None,
    }
}

/// A call of a method of something whose type isn't known yet.
#[derive(Clone)]
struct LateCall<'a> {
    f: &'a Expr,
    args: &'a [Arg],
    span: Span,
}

/// A `try x`.
struct Tried {
    /// Where the `x` starts, and what it is.
    start: usize,
    ty: Ty,
    /// The end of `try x |> f`, where the `try` comes first.
    steps: Option<usize>,
}

fn kind_name(k: Kind) -> &'static str {
    match k {
        Kind::Int => "an integer",
        Kind::Float => "a float",
        Kind::Num | Kind::Parsed => "a number",
        Kind::Any => "a value",
    }
}

/// The methods that add something, and so start a new entry of a map: `m[k].push x`.
pub fn adds(name: &str) -> bool {
    matches!(name, "push" | "push_str" | "push_front" | "push_back" | "insert" | "extend" | "append" | "add")
}

/// The methods that take something out, so an empty value is nothing for them.
fn takes_out(name: &str) -> bool {
    matches!(name, "pop" | "pop_front" | "pop_back" | "pop_first" | "pop_last" | "remove" | "swap_remove" | "clear")
}

/// The methods that can change `xs[2..5]`: they leave as many items there.
pub fn changes_part(name: &str) -> bool {
    matches!(
        name,
        "sort" | "sort_by" | "sort_with" | "par_sort" | "par_sort_by" | "par_sort_with" | "reverse" | "swap" | "fill"
    )
}

/// Does this method of a built-in type change its receiver?
pub fn changes_builtin(ty: &str, name: &str) -> bool {
    match ty {
        "Vector" => matches!(
            name,
            "push"
                | "pop"
                | "last_mut"
                | "insert"
                | "remove"
                | "swap"
                | "split_off"
                | "reverse"
                | "sort"
                | "sort_by"
                | "sort_with"
                | "par_sort"
                | "par_sort_by"
                | "par_sort_with"
                | "extend"
        ),
        "Map" => matches!(name, "get_mut" | "insert" | "remove" | "change"),
        "String" => matches!(name, "push" | "push_str" | "pop" | "clear" | "insert" | "remove"),
        _ => false,
    }
}

/// The memory orderings an atomic operation can name.
pub fn is_ordering(name: &str) -> bool {
    ORDERINGS.contains(&name)
}

pub const ORDERINGS: [&str; 5] = ["Relaxed", "Acquire", "Release", "AcqRel", "SeqCst"];

/// Is every `from` also a `to`? `usize` has 64 bits, and a float rounds.
fn always_fits(from: &str, to: &str) -> bool {
    let signed = |t: &str| t.starts_with('i');
    let bits = |t: &str| match t {
        "usize" | "isize" => 64,
        "char" => 21,
        "bool" => 1,
        t => t[1..].parse().unwrap_or(0),
    };

    match to {
        "char" => from == "u8",
        _ if !INTS.contains(&to) => true,
        _ if signed(from) => signed(to) && bits(from) <= bits(to),
        _ if signed(to) => bits(from) < bits(to),
        _ => bits(from) <= bits(to),
    }
}
