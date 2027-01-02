//! AST and checker types to the typed core (`core.rs`).
//!
//! - **Generics:** each function is copied once per set of argument types.
//!   Only the functions of `std/core/vector.nz` stay generic.
//! - **Borrow modes:** a parameter without an annotation starts as a
//!   read-only borrow. When its body changes it, it becomes `&mut`; when its
//!   body moves it, it is taken by value. The whole program is lowered again
//!   until no mode changes.
//! - **Local functions** become top-level functions; what they capture is
//!   passed along as extra parameters, whose modes are inferred the same way.
//!
//! What this can't compile yet is an `unsupported` error, never wrong code.

mod again;
mod beside;
use again::MOST_ROUNDS;
pub(crate) use again::TAKES_AGAIN;
pub use beside::Beside;
mod borrows;
mod futures;
pub(crate) use borrows::{has_borrow, lends_text_only};
pub(crate) use functions::{is_script, no_borrow_to_return};
mod c_functions;
mod calls;
mod changing;
mod constants;
mod copied_chains;
pub(crate) use calls::{first_method, is_method_step, last_call, mentions, section};
pub(crate) use constants::whole;
mod dyn_values;
mod empty;
mod expressions;
mod functions;
mod funs;
use funs::is_mut_name;
mod generic;
mod guards;
mod implement;
mod in_place;
mod library;
mod lints;
mod listed;
mod listed_for_c;
mod maps;
mod notes;
mod open_rust;
mod ownership;
mod parts;
mod patterns;
mod read_first;
mod rust_asks;
mod rust_calls;
mod statements;
mod text_parts;
mod types;
mod walks;

use crate::ast::{
    self, Arm, BinOp, EnumDef, ExprKind, FnDef, Pat as APat, PatKind, Receiver, Rest, Span, StrPart, StructDef,
    TryLabel, Type, UnOp, VariantPayload,
};
use crate::check::{self, CheckError, Constant, Typed};
use crate::core::*;
use crate::dyn_traits::{dyn_type, is_dyn};
use crate::fix::{Applies, Changed, Edit, Fix, GivenTo, Held};
use crate::lanes::lanes;
use crate::rust::is_duration;
use crate::rust_crates::{is_foreign, Crates, RustTy, EQ, FROM, NEG, NOT};
use again::{Asked, Lowered, Noted};
use borrows::Inside;
use futures::number;
pub(crate) use generic::trait_name;
pub use listed::{Listed, ListedAs};
use notes::{Notes, CANT_COMPILE};
use nozomi_syntax::parser::{is_made_up, SELECT};
use nozomi_syntax::table::{HashMap, HashSet, New};
use parts::is_part_of_vector;
use patterns::{alternatives, is_looked_at, names_a_rest};
pub(crate) use rust_calls::is_rust;
use rust_calls::{
    has_brackets, has_lent_copy, is_from_copy, is_lent_copy, items_in_rust, lent_items, list_in_rust, starts_in_rust,
};
pub use statements::is_from_call;
use std::rc::Rc;
pub(crate) use text_parts::{copier, gives_parts, has_no_arguments, has_text_borrow};
use text_parts::{sides_of, Whole};
pub(crate) use walks::{asked_iterator, is_steps};

type E<'a> = &'a ast::Expr;

pub(crate) use check::INTS;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Mode {
    Read,
    Mut,
    Own,
}

type Key = (*const FnDef, Vec<Ty>, Ty, Option<Ty>);

/// Whose method it is: the name of the type, and the type itself where only
/// the call knows it, as in `T.zero`.
#[derive(Clone)]
struct Owner {
    name: String,
    ty: Option<Ty>,
}

impl From<&str> for Owner {
    fn from(name: &str) -> Owner {
        Owner { name: name.into(), ty: None }
    }
}

impl From<String> for Owner {
    fn from(name: String) -> Owner {
        Owner { name, ty: None }
    }
}

#[derive(Clone)]
struct Var {
    ty: Ty,
    mutable: bool,
    /// Which parameter this is, if its mode is inferred, and whether it is a
    /// captured variable.
    param: Option<(usize, bool)>,
}

struct Needed {
    mode: Mode,
    function: String,
    /// What the function calls it.
    name: String,
    at: Span,
    /// The function that only gets it from this one, and which parameter it is there.
    to: Option<(Key, usize)>,
}

#[derive(Clone)]
struct Giving {
    to: Rc<Asked>,
    param: usize,
    /// The argument, without a `&mut` before it.
    place: Span,
}

#[derive(Clone)]
enum Entry<'a> {
    Var(String),
    Fn(LocalFn<'a>),
    Const(Rc<LocalConst<'a>>),
}

/// A `const` in a function, or one that is worked out before the program is lowered.
struct LocalConst<'a> {
    ty: Option<&'a Type>,
    value: E<'a>,
    /// The constants of the function that its value can use.
    around: HashMap<String, Entry<'a>>,
    /// Two uses with the same one have the same value.
    identity: String,
}

#[derive(Clone)]
struct LocalFn<'a> {
    def: &'a FnDef,
    /// Captured variables, by their name in the core.
    captures: Vec<(String, String)>,
    /// The constants of the function around it, by their names in the program.
    constants: Vec<(String, Entry<'a>)>,
    /// The local functions its body can call.
    fns: Vec<(String, &'a FnDef)>,
}

/// A constant, where the program uses it.
#[derive(Clone)]
struct UsedConstant {
    name: String,
    at: Span,
    /// Is there an `Atomic` in its value, which even a `&` can change?
    has_atomic: bool,
}

/// The variable whose items a chain gives.
#[derive(Clone)]
struct Items {
    name: String,
    is_map: bool,
}

/// The function being lowered.
#[derive(Default)]
struct Ctx<'a> {
    key: Option<Key>,
    /// What the program calls the function.
    function: &'a str,
    scopes: Vec<HashMap<String, Entry<'a>>>,
    vars: HashMap<String, Var>,
    subst: Subst,
    ret: Vec<Ty>,
    /// Is this an `async` function?
    is_async: bool,
    /// What each `return` gives in the closure whose type is looked for, and how many functions
    /// are around those.
    returned: Option<(usize, Vec<Option<Ty>>)>,
    self_name: Option<String>,
    /// Inside a `par for`: the variables from outside, which its threads
    /// share.
    shared: HashSet<String>,
    /// The variables a `move fun` around this has a copy of.
    copied: HashSet<String>,
    /// The names of a loop for the items of a chain, and the variable that has them.
    lost: HashMap<String, Items>,
    /// The names in the pattern of a parameter without a type, and which one that is.
    parts: HashMap<String, usize>,
    /// Its parameters by their names, where each one is, and whether a trait says how it is passed.
    params: HashMap<String, (Span, bool)>,
    /// The names in a pattern for what a `&mut` leads to, where the value that has the
    /// `&mut` is only looked at.
    behind_mut: HashSet<String>,
    /// The guards whose value is in a variable of its own here, as Rust has it in another way.
    taken_out: HashMap<String, String>,
    /// The names in a pattern for a `&mut` to a Rust value, which have a copy of their part.
    copies_of_rust: HashSet<String>,
    /// The names for what a Rust value lends, where Nozomi has a copy of it.
    lent_copies: HashSet<String>,
    /// The types of the lazy chains that are arguments.
    chains: HashMap<*const ast::Expr, Ty>,
    /// The names for places inside Rust values, and what is there.
    in_rust: HashMap<String, RustTy>,
    /// What the next name with the type `Ty::hidden().by_ref()` is in Rust.
    in_place: Option<RustTy>,
    /// The steps that read items in Rust where they are, by the names for those.
    written: HashMap<String, in_place::Written<'a>>,
    body: Option<E<'a>>,
    /// Where the function starts, with `self` as its first parameter.
    start: usize,
}

#[derive(Default, Clone)]
struct Subst {
    vars: HashMap<u32, Ty>,
    params: HashMap<u32, Ty>,
}

struct Job<'a> {
    key: Key,
    name: String,
    def: &'a FnDef,
    params: Vec<Ty>,
    ret: Ty,
    subst: Subst,
    generics: Vec<(String, Vec<String>)>,
    self_name: Option<String>,
    local: Option<LocalFn<'a>>,
}

/// An argument: source, or something already lowered.
#[derive(Clone)]
enum Arg<'a> {
    Ast(E<'a>),
    Core(Expr),
}
type Args<'a> = Vec<(Option<String>, Arg<'a>)>;

/// A value that a pattern only looks at.
#[derive(Clone)]
struct Lent {
    span: Span,
    /// Where the pattern is: "`match` or `for`".
    by: &'static str,
    /// How to have the value itself in the pattern, if one word does it.
    way: Option<Way>,
    /// Is it a loop, where `for mut` is for a change?
    is_loop: bool,
    /// Does a loop go over a Map?
    is_map: bool,
}

#[derive(Clone)]
enum Way {
    /// Write `move`. `can_change` says that `&mut` works too.
    Move { can_change: bool, sign: Span },
    /// Write `&mut`, since a `&mut` leads to it.
    Mut { sign: Span },
    /// A loop goes over `xs.zip ys`: write `(move xs).zip ys`, and `move` in the pattern inside it
    /// if that is `also_inside`. Does a `move` stand before all of it, where it does nothing?
    First { name: String, edits: Vec<Edit>, has_move: bool, also_inside: bool },
}

struct Lowerer<'a> {
    library: &'a [Span],
    other_packages: &'a [Span],
    /// Where the program starts. A method can have that name too.
    main: Option<*const FnDef>,
    /// The type after `impl` for its methods, where that has a borrow in it: `impl Roads<&Town>`.
    impl_types: HashMap<*const FnDef, &'a Type>,
    /// The one of the function here, which is what `Self` means in it.
    self_type: Option<&'a Type>,
    t: Typed<'a>,
    /// The type of each expression.
    types_of: Rc<HashMap<*const ast::Expr, check::Ty>>,
    structs: HashMap<String, &'a StructDef>,
    /// See `link::Core::Guessed`.
    lacks_core: bool,
    /// See `needs_no_body`.
    leaves_core_empty: bool,
    /// Does it say which constants the engine of `nozomi run` can make once?
    keeps_constants: bool,
    /// Can a round take what the last one made of a function? See `again`.
    takes_again: bool,
    enums: HashMap<String, &'a EnumDef>,
    /// With the type that is written there.
    consts: HashMap<String, (Option<&'a Type>, E<'a>)>,
    /// The constants that are used, by the places of their values.
    constants: HashMap<Span, UsedConstant>,
    /// How many times an `Atomic` is made.
    atomics: usize,
    rust_constants: Vec<(String, Expr)>,
    typed_constants: Vec<(Type, Expr)>,
    /// The constants that `lower_constants` wants.
    worked_out: Vec<Rc<LocalConst<'a>>>,
    changing_stored: HashSet<Ty>,
    storing_futures: HashSet<String>,
    copied_windows: HashSet<Span>,
    refusing: HashSet<String>,
    /// The names of methods that give a `&mut`.
    lending: HashSet<String>,
    modes: HashMap<Key, Vec<Mode>>,
    /// Why a parameter without a type is changed or taken: what its function does with it first.
    needed: HashMap<(Key, usize), Needed>,
    /// The parameter that the argument being lowered is for.
    giving: Option<Giving>,
    /// The functions that get a `&mut` for a parameter without a type.
    given_mut: HashSet<*const FnDef>,
    /// The functions that are only looked at because the program has them, with the types that the
    /// checker knows. Those have no `&` inside them.
    guessed: HashSet<Key>,
    funs: funs::Funs,
    changed: bool,
    /// Does `main` need the function being lowered?
    is_used: bool,
    /// What the function being lowered says. Between two functions, what is said there.
    notes: Notes,
    /// What the types of the program say.
    of_types: Notes,
    /// The functions that have an error in their types, for each one that calls them. Those of the
    /// last round stay, since a caller that is taken from there doesn't look again.
    refused: HashMap<Key, Vec<CheckError>>,
    /// What the ownership check would say, for a program that doesn't get there.
    if_others: Vec<CheckError>,
    names: HashMap<Key, String>,
    /// Who asked first for each function with type parameters.
    asked_by: HashMap<Key, Key>,
    /// How large the types are, taken together, that each of those was asked for with.
    asked_sizes: HashMap<*const FnDef, usize>,
    /// See `generic`.
    generic_names: HashMap<*const FnDef, (String, Rc<Notes>)>,
    jobs: Vec<Rc<Job<'a>>>,
    /// What the last round made of each function, if this one only looks for mistakes.
    last: HashMap<*const FnDef, Vec<Lowered<'a>>>,
    types: Vec<Ty>,
    known_types: HashSet<Ty>,
    variants_cache: HashMap<(Ty, bool), Vec<Variant>>,
    inline_sccs: Option<(HashMap<String, usize>, HashMap<String, usize>)>,
    cloneable_cache: HashMap<Ty, bool>,
    holds_cache: HashMap<Ty, bool>,
    /// What the functions of this round say in `Notes::dyns`.
    dyns: Vec<(Ty, Ty)>,
    counter: usize,
    /// The names of the functions.
    functions: Names,
    /// The expression whose type was asked for last.
    at: Span,
    /// Where each variable gets its name.
    bound: HashMap<String, usize>,
    /// Names in patterns that are copies of a part of another value, by place,
    /// and whether the pattern being read makes such names.
    copied_parts: HashSet<usize>,
    /// Names for a `&` that another value holds, by place.
    stored_borrows: HashSet<usize>,
    sees_copies: bool,
    /// The pattern is for something with copies of what a Rust value lends.
    sees_lent: bool,
    /// The variable that the chain of a loop starts with, and whether it is a `for mut`.
    chain_of: Option<(Items, bool)>,
    /// The `move` before all that a loop goes over.
    moves_all: Option<Span>,
    /// What each name of a pattern is borrowed from, by the place of the name, and the same for
    /// the pattern being read.
    lent_from: HashMap<usize, Lent>,
    /// How to change what a name got from `sites.find`.
    found_in: HashMap<usize, String>,
    /// The errors about a part that a pattern borrows, whose value could be taken whole.
    parts_taken: HashMap<Span, Lent>,
    from: Option<Lent>,
    /// Where the `&` before each borrowed value is, by the place of the value.
    and_signs: HashMap<usize, Span>,
    /// Where the ranges are that Rust gets, which can have floats.
    rust_ranges: HashSet<usize>,
    /// The steps in Rust whose end gives borrowed texts, as in `names.par_iter.collect` for a
    /// `Vector<&String>`. The last one has the type that is needed.
    lent_texts: HashMap<Span, Option<RustTy>>,
    /// What `x` is in `x |> .name`, by the name that it gets.
    piped: HashMap<String, Span>,
    /// The new values at the start of steps such as `.a.b`, in place of the names of these.
    new_there: HashMap<String, Expr>,
    guards: guards::Guards<'a>,
    /// `main`, or each test: where the program can start.
    starts: Vec<*const FnDef>,
    /// The calls that a function returns the result of.
    last_steps: HashSet<Span>,
    /// The value of the last `let [a, b] = …`, and the pattern.
    taken_apart: Option<(Span, &'a ast::Pat)>,
    /// For the call in `let place: &mut Place = (world.one id).unwrap`, and the last one of a
    /// function: how many Options and Results are taken off what it gives, and the written type.
    annotated: HashMap<Span, (usize, Ty)>,
    /// What the closures that come next were asked for: their parameters, and what they give.
    asked_results: HashMap<*const ast::Expr, (Vec<Ty>, Ty)>,
    /// The function that is being made a value.
    value_of: Option<E<'a>>,
    /// Rust gets the function that comes next, and calls it itself.
    is_for_rust: bool,
    /// The function whose result has to be of the type that is wanted.
    gives_this: Option<E<'a>>,
    cx: Ctx<'a>,
    crates: &'a Crates,
    /// The types read now are in the brackets of a Rust one.
    is_exact: bool,
    empty: empty::Empty,
    /// The names of parts of a text, by place, with what they borrow from. And the same for
    /// the pattern being read.
    texts: HashMap<usize, Whole>,
    from_text: Option<Whole>,
    /// Where a variable gets parts of a text, and the fix that copies them, by its place.
    made: HashMap<usize, (Span, Fix)>,
    /// The variable that gets a new value now.
    assigned: Option<String>,
    /// Why values are needed at a place: where that shows, and what to say there.
    reasons: Vec<(Span, (Span, String))>,
    /// The places in a list, or on the sides of an `if`, where another one has a `&`: what
    /// writes a `&` before the others.
    beside_borrows: HashMap<usize, Vec<usize>>,
    /// What the function gives back.
    results: Vec<Span>,
    /// The function that is lowered now, if it has no types of its own.
    def: Option<&'a FnDef>,
    /// What a `fun` gives back that can lend, unless its type says otherwise.
    fun_results: Vec<Span>,
}

/// Lower a checked file. The checker must have found no errors.
pub fn lower<'a>(file: &'a ast::File, typed: Typed<'a>, crates: &'a Crates) -> Result<Program, Vec<CheckError>> {
    lower_from(file, typed, crates, What::Main)
}

/// The tests instead of `main`.
pub fn lower_tests<'a>(file: &'a ast::File, typed: Typed<'a>, crates: &'a Crates) -> Result<Program, Vec<CheckError>> {
    lower_from(file, typed, crates, What::Tests)
}

/// The code of the only error if `Core::Guessed` was too little.
pub const LACKS_CORE: &str = "lacks-core";

/// With every function of the program, also those that `main` doesn't use. It
/// needs no `main`.
pub fn lower_all<'a>(file: &'a ast::File, typed: Typed<'a>, crates: &'a Crates) -> Result<Program, Vec<CheckError>> {
    lower_from(file, typed, crates, What::All { whole_core: true, anew: true, tests: false })
}

/// The same, only to look for mistakes in: the functions of `std/core` have no body where nobody
/// needs one.
pub fn lower_to_check<'a>(
    file: &'a ast::File,
    typed: Typed<'a>,
    crates: &'a Crates,
) -> Result<Program, Vec<CheckError>> {
    lower_from(file, typed, crates, What::All { whole_core: false, anew: false, tests: false })
}

/// The same for a program whose tests run next.
pub fn lower_tests_to_check<'a>(
    file: &'a ast::File,
    typed: Typed<'a>,
    crates: &'a Crates,
) -> Result<Program, Vec<CheckError>> {
    lower_from(file, typed, crates, What::All { whole_core: false, anew: false, tests: true })
}

/// The same with every function lowered anew in each round, for the test that this finds nothing
/// else.
pub fn lower_to_check_anew<'a>(
    file: &'a ast::File,
    typed: Typed<'a>,
    crates: &'a Crates,
) -> Result<Program, Vec<CheckError>> {
    lower_from(file, typed, crates, What::All { whole_core: false, anew: true, tests: false })
}

/// What a crate for Rust code has in it.
pub fn lower_listed<'a>(
    file: &'a ast::File,
    typed: Typed<'a>,
    crates: &'a Crates,
    listed: &Listed,
) -> Result<Program, Vec<CheckError>> {
    lower_from(file, typed, crates, What::Listed(listed))
}

/// A function for each of the constants with these numbers, which gives its value, unless one
/// of them has a mistake. Their names are in `Program::tests`. What is lowered next needs `typed`.
pub(crate) fn lower_constants<'a>(
    file: &'a ast::File,
    typed: Typed<'a>,
    crates: &'a Crates,
    all: &[Constant<'a>],
    wanted: &[usize],
) -> (Option<Program>, Typed<'a>) {
    let worked_out = constants::each_with_what_it_sees(all, wanted);
    let mut l = Lowerer { leaves_core_empty: true, keeps_constants: true, worked_out, ..lowerer(file, typed, crates) };
    let mut program = l.lowered(None, &[], &Default::default(), None).expect("only `again` gives up");
    crate::constants::lend(&mut program);

    l.t.exprs = Rc::unwrap_or_clone(l.types_of);
    l.t.lacks_core = l.lacks_core;
    (Some(program).filter(|_| l.notes.errors.is_empty() && !l.lacks_core), l.t)
}

enum What<'l> {
    Main,
    Tests,
    All { whole_core: bool, anew: bool, tests: bool },
    Listed(&'l Listed),
}

fn lower_from<'a>(
    file: &'a ast::File,
    typed: Typed<'a>,
    crates: &'a Crates,
    what: What<'_>,
) -> Result<Program, Vec<CheckError>> {
    let takes_again = TAKES_AGAIN && matches!(what, What::All { anew: false, .. });
    let anew = |typed: Box<_>| lower_once(file, *typed, crates, &what, false).ok().expect("only `again` gives up");
    lower_once(file, typed, crates, &what, takes_again).unwrap_or_else(anew)
}

/// One that has lowered nothing yet.
fn lowerer<'a>(file: &'a ast::File, mut typed: Typed<'a>, crates: &'a Crates) -> Lowerer<'a> {
    let mut l = Lowerer {
        library: &file.library,
        other_packages: &file.other_packages,
        main: None,
        impl_types: HashMap::new(),
        self_type: None,
        types_of: Rc::new(std::mem::take(&mut typed.exprs)),
        lacks_core: typed.lacks_core,
        t: typed,
        structs: HashMap::new(),
        leaves_core_empty: false,
        keeps_constants: false,
        takes_again: false,
        enums: HashMap::new(),
        consts: HashMap::new(),
        constants: HashMap::new(),
        atomics: 0,
        rust_constants: Vec::new(),
        typed_constants: Vec::new(),
        worked_out: Vec::new(),
        changing_stored: HashSet::new(),
        storing_futures: HashSet::new(),
        copied_windows: HashSet::new(),
        refusing: HashSet::new(),
        lending: HashSet::new(),
        modes: HashMap::new(),
        needed: HashMap::new(),
        giving: None,
        given_mut: HashSet::new(),
        guessed: HashSet::new(),
        funs: funs::Funs::default(),
        changed: false,
        is_used: true,
        notes: Notes::default(),
        of_types: Notes::default(),
        refused: HashMap::new(),
        if_others: Vec::new(),
        names: HashMap::new(),
        asked_by: HashMap::new(),
        asked_sizes: HashMap::new(),
        generic_names: HashMap::new(),
        jobs: Vec::new(),
        last: HashMap::new(),
        types: Vec::new(),
        known_types: HashSet::new(),
        variants_cache: HashMap::new(),
        inline_sccs: None,
        cloneable_cache: HashMap::new(),
        holds_cache: HashMap::new(),
        dyns: Vec::new(),
        counter: 0,
        functions: Names::default(),
        at: 0..0,
        bound: HashMap::new(),
        copied_parts: HashSet::new(),
        stored_borrows: HashSet::new(),
        lent_from: HashMap::new(),
        found_in: HashMap::new(),
        parts_taken: HashMap::new(),
        and_signs: HashMap::new(),
        rust_ranges: HashSet::new(),
        lent_texts: HashMap::new(),
        piped: HashMap::new(),
        new_there: HashMap::new(),
        from: None,
        sees_copies: false,
        sees_lent: false,
        chain_of: None,
        moves_all: None,
        starts: Vec::new(),
        last_steps: HashSet::new(),
        taken_apart: None,
        annotated: HashMap::new(),
        guards: guards::Guards::default(),
        asked_results: HashMap::new(),
        value_of: None,
        is_for_rust: false,
        gives_this: None,
        cx: Ctx::default(),
        crates,
        is_exact: false,
        empty: empty::Empty::default(),
        texts: HashMap::new(),
        from_text: None,
        made: HashMap::new(),
        assigned: None,
        reasons: Vec::new(),
        beside_borrows: HashMap::new(),
        results: Vec::new(),
        def: None,
        fun_results: Vec::new(),
    };
    let methods = l.t.methods.values().flatten().map(|m| m.0).chain(l.t.defaults.values().flatten().copied());
    l.lending = methods.filter(|f| borrows::gives_mut(f)).map(|f| f.name.clone()).collect();

    for item in &file.items {
        match item {
            ast::Stmt::Struct(s) => {
                l.structs.insert(s.name.clone(), s);
            }
            ast::Stmt::Enum(e) => {
                l.enums.insert(e.name.clone(), e);
            }
            ast::Stmt::Const { name, ty, value, .. } => {
                l.consts.insert(name.clone(), (ty.as_ref(), value.on_its_own_line()));
            }
            ast::Stmt::Impl(d) if borrows::says_more(&d.ty) => {
                for item in &d.items {
                    let fns = if let ast::Stmt::Fns { fns, .. } = item { &fns[..] } else { &[] };
                    l.impl_types.extend(fns.iter().map(|def| (def as *const _, &d.ty)));
                }
            }
            _ => {}
        }
    }

    l
}

/// Gives `typed` back if it took functions from the last round and found no end: see `again`.
fn lower_once<'a>(
    file: &'a ast::File,
    typed: Typed<'a>,
    crates: &'a Crates,
    what: &What<'_>,
    takes_again: bool,
) -> Result<Result<Program, Vec<CheckError>>, Box<Typed<'a>>> {
    let mut l = Lowerer {
        leaves_core_empty: matches!(what, What::All { whole_core: false, .. }),
        keeps_constants: matches!(what, What::All { whole_core: false, .. }) && !crates.is_used(),
        takes_again,
        ..lowerer(file, typed, crates)
    };
    let mut main = None;
    let mut top_level = None;

    for item in &file.items {
        match item {
            ast::Stmt::Fns { fns, .. } => main = fns.iter().find(|f| f.name == "main").or(main),
            ast::Stmt::Struct(_)
            | ast::Stmt::Enum(_)
            | ast::Stmt::Const { .. }
            | ast::Stmt::Impl(_)
            | ast::Stmt::Trait(_)
            | ast::Stmt::Type(_)
            | ast::Stmt::Extern(_)
            | ast::Stmt::Decl { .. }
            | ast::Stmt::Mod { .. }
            | ast::Stmt::Use { .. }
            | ast::Stmt::Val(_) => {}
            other => top_level = top_level.or(Some(stmt_span(other))),
        }
    }

    l.main = main.map(|def| def as *const _);

    if let Some(span) = top_level {
        l.unsupported(&span, "a statement outside a function");
        return Ok(Err(l.notes.errors));
    }

    // Beside wrong types, `build` shows what `check` shows.
    if main.is_none() && matches!(what, What::Main) && l.t.left_out.is_empty() {
        l.error("no-main", &(0..0), "there is no `main` to build");
        return Ok(Err(l.notes.errors));
    }

    let roots = if let What::All { .. } = what { l.roots(file) } else { Default::default() };
    let is_test = |def: &&FnDef| file.tests.iter().any(|t| t.name == def.name);
    let functions = file.items.iter().filter_map(|i| if let ast::Stmt::Fns { fns, .. } = i { Some(fns) } else { None });
    let functions: Vec<&FnDef> = functions.flatten().collect();
    let mut tests: Vec<&FnDef> = functions.iter().copied().filter(is_test).collect();

    if !matches!(what, What::Tests | What::All { tests: true, .. }) {
        tests.clear();
    }

    let listed = if let What::Listed(listed) = what { Some(*listed) } else { None };
    let own_main = main;

    if matches!(what, What::Tests | What::Listed(_)) {
        main = None;
    }

    // As `file.tests` has them.
    tests.sort_by_key(|def| def.span.start);

    let Some(mut program) = l.lowered(main, &tests, &roots, listed) else {
        l.t.exprs = Rc::unwrap_or_clone(l.types_of);
        return Err(Box::new(l.t));
    };
    l.say_open_types();

    if l.lacks_core {
        return Ok(Err(vec![CheckError::new(LACKS_CORE, &(0..0), "a module of `std/core` is missing")]));
    }

    program.warnings = l.warnings();

    if !matches!(what, What::All { .. }) {
        program.unused = l.unused_part(file, own_main).map(Box::new);
    }

    if crates.is_used() {
        l.constants_of_rust(file);
        program.rust_constants = std::mem::take(&mut l.rust_constants);
    }

    if l.t.writes_length {
        l.constants_with_types(file);
        program.typed_constants = std::mem::take(&mut l.typed_constants);
    }

    crate::ownership::wait_in_listed(&mut program);
    crate::constants::lend(&mut program);
    program.unused.iter_mut().for_each(|p| crate::constants::lend(p));

    for item in &file.items {
        if let ast::Stmt::Struct(s) = item {
            l.c_struct(s);
        }
    }

    if !l.notes.errors.is_empty() {
        crate::ownership::find_readers(&program, &mut l.notes.errors);
        l.notes.errors.append(&mut l.if_others);
    }

    if !l.t.left_out.is_empty() {
        let beside = l.beside();
        l.notes.errors.retain(|e| beside.is_sure(e));
        program.beside = Some(beside);
    }

    l.notes.errors.sort_by_key(|e| e.span.start);
    l.notes.errors.dedup_by(|a, b| a.span == b.span && a.message == b.message);
    l.offer_the_whole();

    Ok(if l.notes.errors.is_empty() { Ok(program) } else { Err(l.notes.errors) })
}

fn stmt_span(s: &ast::Stmt) -> Span {
    use ast::Stmt::*;

    match s {
        Let { span, .. }
        | Assign { span, .. }
        | For { span, .. }
        | While { span, .. }
        | Return { span, .. }
        | Continue { span, .. }
        | Break { span, .. }
        | Fail { span, .. } => span.clone(),
        Expr(e) => e.span.clone(),
        _ => 0..0,
    }
}

fn ex(kind: Kind, ty: Ty, span: &Span) -> Expr {
    Expr { kind, ty, span: span.clone() }
}
fn unit(span: &Span) -> Expr {
    ex(Kind::Unit, Ty::Unit, span)
}
fn bx<T>(t: T) -> Box<T> {
    Box::new(t)
}
fn option(t: Ty) -> Ty {
    Ty::Option(bx(t))
}
fn vector(t: Ty) -> Ty {
    Ty::Vector(bx(t))
}
fn is_place(e: &Expr) -> bool {
    match &e.kind {
        Kind::Local(_) | Kind::Deref(_) => true,
        Kind::Field(b, ..) | Kind::Index(b, _) => is_place(b),
        _ => is_part(e),
    }
}
/// A value and what comes before it.
fn after(stmts: Vec<Stmt>, e: Expr) -> Expr {
    if stmts.is_empty() {
        return e;
    }

    let (ty, span) = (e.ty.clone(), e.span.clone());
    ex(Kind::Block(stmts, Some(bx(e))), ty, &span)
}
fn deref(e: Expr) -> Expr {
    let ty = match &e.ty {
        Ty::Ref(t) | Ty::RefMut(t) => (**t).clone(),
        _ => return e,
    };

    let span = e.span.clone();
    ex(Kind::Deref(bx(e)), ty, &span)
}
fn deref_all(mut e: Expr) -> Expr {
    while matches!(e.ty, Ty::Ref(_) | Ty::RefMut(_)) {
        e = deref(e);
    }

    e
}

/// The `&T` in a `&mut &T`, which is a place that has a borrow.
fn borrow_there(t: &Ty) -> Option<&Ty> {
    match t {
        Ty::RefMut(t) if matches!(**t, Ty::Ref(_)) => Some(t),
        _ => None,
    }
}
/// The `&mut` of a value of this type. One of a `&mut` leads to the same value.
fn place_of(t: Ty) -> Ty {
    match t {
        Ty::RefMut(_) => t,
        t => Ty::RefMut(bx(t)),
    }
}
/// The variable a place starts from, for messages.
fn root(e: &Expr) -> Option<&str> {
    match &e.kind {
        Kind::Local(n) => Some(n),
        Kind::Field(b, ..) | Kind::Index(b, _) | Kind::Deref(b) | Kind::Ref(b) | Kind::RefMut(b) => root(b),
        Kind::Std(_, xs) if is_part(e) => root(&xs[0]),
        _ => None,
    }
}
/// `count_12` was `count` in the source. A name that isn't from there ends with
/// a `_`: `arg_12_`.
pub fn source_name(core: &str) -> Option<&str> {
    let (name, number) = core.rsplit_once('_')?;
    number.parse::<usize>().is_ok().then_some(name)
}

/// What a message calls a function: `Shop_Prices_total_12` is the `total` of a module.
pub fn function_name(core: &str) -> Option<&str> {
    let mut name = source_name(core)?;

    while let Some((_, rest)) = name.split_once('_').filter(|(start, _)| start.starts_with(char::is_uppercase)) {
        name = rest;
    }

    Some(name)
}

/// What a message calls a variable.
fn shown(core: &str) -> String {
    source_name(core).map_or("this value".into(), |name| format!("`{name}`"))
}

/// Is there something in the source that stands for just this variable: its
/// name, a `_`, or the start of a `.name`?
fn is_written(core: &str) -> bool {
    source_name(core).is_some() || core.starts_with("it_") || core.starts_with(|c: char| c.is_ascii_digit())
}

impl<'a> Lowerer<'a> {
    /// The program, once another round finds nothing new about its functions. Its errors are
    /// in `self.notes.errors`. There is none if that takes too many rounds with functions from the
    /// last one.
    fn lowered(
        &mut self,
        main: Option<&'a FnDef>,
        tests: &[&'a FnDef],
        roots: &[Vec<functions::Root<'a>>; 2],
        listed: Option<&Listed>,
    ) -> Option<Program> {
        let mut rounds = 0;

        loop {
            if self.takes_again && rounds == MOST_ROUNDS {
                return None;
            }

            rounds += 1;
            self.changed = false;
            self.is_used = true;
            self.notes = Notes::default();
            self.names.clear();
            self.asked_by.clear();
            self.asked_sizes.clear();
            self.generic_names.clear();
            self.types.clear();
            self.dyns.clear();
            self.known_types.clear();
            self.variants_cache.clear();
            self.holds_cache.clear();
            self.functions = Names::default();
            self.start_names();
            let Some((mut program, used, notes)) = self.program(main, tests, roots, listed) else { continue };

            if self.notes.errors.is_empty() && notes.iter().all(|(_, notes)| notes.errors.is_empty()) {
                self.find_changing(&mut program, used);

                if self.changed {
                    self.keep_all(program, notes);
                    continue;
                }

                program.changing_stored = self.changing_stored.clone();
                program.storing_futures = std::mem::take(&mut self.storing_futures);
                program.copied_windows = std::mem::take(&mut self.copied_windows);
                program.refusing = self.refusing.clone();
            }

            self.add_notes(&mut program, notes);
            return Some(program);
        }
    }

    /// The functions that the program doesn't have, for `build` to look for mistakes in. What
    /// they call is there too.
    fn unused_part(&mut self, file: &'a ast::File, main: Option<&'a FnDef>) -> Option<Program> {
        let used: HashSet<*const FnDef> = self.names.keys().map(|key| key.0).collect();
        let roots = self.roots(file).map(|mut all| {
            all.retain(|(_, def)| !used.contains(&(*def as *const _)));
            all
        });

        if roots.iter().all(Vec::is_empty) {
            return None;
        }

        let main = main.filter(|def| !used.contains(&(*def as *const _)));
        let errors = std::mem::take(&mut self.notes.errors);
        let unused = self.lowered(main, &[], &roots, None)?;
        // The program doesn't need these, so `build` doesn't have to know how to compile them.
        self.notes.errors.retain(|e| e.code != "unsupported");
        self.notes.errors.extend(errors);
        Some(unused)
    }

    fn error(&mut self, code: &'static str, span: &Span, message: impl Into<String>) -> &mut CheckError {
        self.notes.errors.push(CheckError::new(code, span, message));
        self.notes.errors.last_mut().unwrap()
    }
    /// Something the program can have as long as `main` doesn't need it.
    fn unsupported(&mut self, span: &Span, what: &str) {
        self.not_yet(span, what, None);
    }
    /// The same for what can be written in another way.
    fn unsupported_so(&mut self, span: &Span, what: &str, help: &str) {
        self.not_yet(span, what, Some(help.into()));
    }
    fn not_yet(&mut self, span: &Span, what: &str, help: Option<String>) {
        if !self.is_used {
            return;
        }

        let span = if span.is_empty() { &self.at.clone() } else { span };
        let message = format!("{CANT_COMPILE}{what} yet");

        if self.notes.errors.iter().any(|e| e.message == message) {
            return;
        }

        self.error("unsupported", span, message).help = help;
    }
    /// A name for something that has none in the source.
    fn fresh(&mut self, base: &str) -> String {
        format!("{}_", self.fresh_for(base))
    }
    /// The numbers of the names start again in each function, so that a change of one doesn't
    /// change the Rust code of the others. What was known by those names is gone, and what was
    /// known by place too: that can be from an earlier round, or from another instance.
    fn start_names(&mut self) {
        self.counter = 0;
        self.copied_parts.clear();
        self.stored_borrows.clear();
        self.lent_from.clear();
        self.found_in.clear();
        self.and_signs.clear();
        self.rust_ranges.clear();
        self.last_steps.clear();
        self.taken_apart = None;
        self.annotated.clear();
        self.asked_results.clear();
        self.texts.clear();
        self.made.clear();
        self.beside_borrows.clear();
        self.fun_results.clear();
        self.empty.start_function();
        self.bound.clear();
        self.piped.clear();
        self.reasons.clear();
        self.results.clear();
        self.guards.start_function();
    }
    /// A name for what the source calls `name`.
    fn fresh_for(&mut self, name: &str) -> String {
        self.counter += 1;
        format!("{}_{}", name.replace('.', "_"), self.counter)
    }
    /// A name for a function, or for a method or a generic one `of` some types. With the `0`, no
    /// variable has the same: `total_01`.
    fn function_name(&mut self, name: &str, of: &str) -> String {
        self.functions.add(&format!("{}_0", name.replace(['.', '#'], "_")), of)
    }
}

/// The calls that make the result of a body: `xs.take 2` in `Some (xs.take 2)`.
fn last_steps(body: &ast::Expr, out: &mut HashSet<Span>) {
    match &body.kind {
        ExprKind::Block(statements) => {
            if let Some(ast::Stmt::Expr(e)) = statements.last() {
                last_steps(e, out);
            }
        }
        ExprKind::If { then, else_, .. } | ExprKind::IfLet { then, else_, .. } => {
            last_steps(then, out);
            else_.iter().for_each(|e| last_steps(e, out));
        }
        ExprKind::Match { arms, .. } => arms.iter().for_each(|a| last_steps(&a.body, out)),
        ExprKind::Call(f, args) if matches!(&f.kind, ExprKind::Name(n) if matches!(n.as_str(), "Some" | "Ok" | "Err")) =>
        {
            args.iter().for_each(|a| last_steps(&a.value, out));
        }
        _ => {
            // The first step gives the elements away, so no later one may use
            // the Vector.
            let (mut at, mut later) = (body, Vec::new());
            let Some((mut from, mut name, mut args)) = step(at) else { return };

            while let Some(next) = step(from) {
                args.iter().for_each(|a| check::names_in(&a.value, &mut later));
                at = from;
                (from, name, args) = next;
            }

            let of_items = if takes_count(name) { args.get(1..).unwrap_or_default() } else { args };
            of_items.iter().for_each(|a| check::names_in(&a.value, &mut later));

            if matches!(&from.kind, ExprKind::Name(n) if !later.contains(n)) {
                // The call in `xs |> .take 2` is what comes after the `|>`.
                out.insert(match &at.kind {
                    ExprKind::Binary(_, _, to) => match &to.kind {
                        ExprKind::Closure { body, .. } => body.span.clone(),
                        _ => to.span.clone(),
                    },
                    _ => at.span.clone(),
                });
            }
        }
    }
}

/// Where the values are that a body gives.
fn last_values(body: &ast::Expr, out: &mut Vec<Span>) {
    match &body.kind {
        ExprKind::Block(statements) => {
            if let Some(ast::Stmt::Expr(e)) = statements.last() {
                last_values(e, out);
            }
        }
        ExprKind::If { then, else_, .. } | ExprKind::IfLet { then, else_, .. } => {
            last_values(then, out);
            else_.iter().for_each(|e| last_values(e, out));
        }
        ExprKind::Match { arms, .. } => arms.iter().for_each(|a| last_values(&a.body, out)),
        _ => out.push(body.span.clone()),
    }
}

/// `xs`, the name and the arguments, for `xs.take 2`, `xs |> .take 2` and `xs.reversed`.
fn step(e: &ast::Expr) -> Option<(&ast::Expr, &str, &[ast::Arg])> {
    match &e.kind {
        ExprKind::Call(f, args) => match &f.kind {
            ExprKind::Field(from, name) => Some((from, name, args)),
            _ => None,
        },
        ExprKind::Binary(BinOp::Pipe, from, to) => match &to.kind {
            ExprKind::Call(_, args) => Some((from, "", args)),
            ExprKind::Closure { params, body, .. } => {
                let (_, name, args) = section(params, body)?;
                Some((from, name, args))
            }
            _ => Some((from, "", &[])),
        },
        ExprKind::Field(from, name)
            if matches!(name.as_str(), "reversed" | "sorted" | "to_set" | "to_vector" | "keys" | "values") =>
        {
            Some((from, name, &[]))
        }
        _ => None,
    }
}

/// Is the first argument a number, and not a function that looks at the items?
fn takes_count(name: &str) -> bool {
    matches!(name, "take" | "skip" | "step_by" | "chunks" | "windows" | "top" | "top_by")
}

fn diverges(e: &Expr) -> bool {
    matches!(e.kind, Kind::Return(_) | Kind::Break | Kind::Continue | Kind::Todo | Kind::Exit(_))
}

/// `[align][width][.precision][?|x|X]`. A width such as `05` fills up with
/// zeros, which is the alignment `0`.
#[derive(Debug, Clone, PartialEq)]
pub struct Spec {
    pub align: Option<char>,
    pub width: usize,
    pub precision: Option<usize>,
    pub kind: Option<char>,
}

pub fn parse_spec(spec: &str) -> Option<Spec> {
    let mut chars: Vec<char> = spec.chars().collect();
    let kind = chars.last().copied().filter(|c| matches!(c, '?' | 'x' | 'X'));

    if kind.is_some() {
        chars.pop();
    }

    let align = chars.first().copied().filter(|c| matches!(c, '<' | '>' | '^') || *c == '0' && chars.len() > 1);
    let rest: String = chars[align.is_some() as usize..].iter().collect();

    let (width, precision) = match rest.split_once('.') {
        // Rust takes no more places than this.
        Some((w, p)) => (w.to_string(), Some(p.parse::<u16>().ok()?.into())),
        None => (rest, None),
    };

    let width = if width.is_empty() { 0 } else { width.parse().ok()? };
    Some(Spec { align, width, precision, kind })
}

/// After an error of the type `name` that ends the program, which has no text of its own.
pub fn no_display(name: &str) -> String {
    format!("\n  = help: an `impl Display for {name}` says it in your words")
}
