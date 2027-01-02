//! A function of the core as a graph of steps.

use super::threads::{self, Need};
use super::CheckError;
use crate::ast::Span;
use crate::constants::{KEPT, LENT, VALUE};
use crate::core::*;
use crate::fix::{Applies, Fix};
use crate::lower::{asked_iterator, copier, gives_parts, has_no_arguments, has_text_borrow, is_rust, source_name};
use crate::rust::needs_header;
use crate::rust_crates::{has_unnamed, Called, Path, RustFn, RustTy};
use nozomi_syntax::table::{HashMap, HashSet, New};
use std::ops::Range;

/// A variable, or a value that has no name.
pub struct Local {
    /// Its name in the source, unless it has none.
    pub name: Option<String>,
    pub ty: Ty,
    /// Can it hold a borrow?
    pub holds: bool,
    /// Is it moved, and not copied?
    pub moves: bool,
    /// What it is, if it is a function that can't be copied.
    pub function: FnValue,
    /// The header of a borrowed part of a Vector or String.
    pub is_part: bool,
    /// What Rust gets instead of a value whose type is another one there.
    pub is_rust_copy: bool,
    /// It is what a `dyn` of a Rust crate leads to: the `&str` of a text.
    pub is_for_dyn: bool,
    /// It is what a `dyn` of a borrowed text or list leads to. See `needs_header`.
    pub is_header: bool,
    /// Rust lent this text from something longer, and Nozomi copied it.
    pub is_rust_lent: bool,
    /// What Rust lends to a function only as long as that runs.
    pub is_lent_briefly: bool,
    /// It is out of its place in a Rust value while that changes.
    pub is_out_of_rust: bool,
    /// Is it a function from Rust that two threads can't call at the same time?
    pub is_for_one_thread: bool,
    /// What this function uses that threads can't share, and the type that says so.
    pub stays: Option<Stays>,
    /// Is it a function from Rust that takes only one kind of borrow, which lasts as long as it does?
    pub keeps_arguments: bool,
    /// Does it have a `drop` that can still use what it holds?
    pub has_drop: bool,
    /// What those use of the borrows that it holds.
    pub drop_uses: Uses,
    /// Is something done with it at its end, also after a panic?
    pub has_end: bool,
    /// It holds what a closure is called with.
    pub given: Option<Given>,
    /// For what holds the borrows that a closure's parameter gets: what those lead to in the
    /// closure.
    pub leads_to: Vec<(usize, Origin)>,
    /// It is what the caller has in a `Channel<&String>` that this function takes over.
    pub is_in_channel: bool,
    /// It stands for all borrows in a value whose type has one lifetime for them. See `as_one`.
    pub is_one: bool,
    /// It holds what a function gives. The variables before this one are not that
    /// function's.
    pub result_of: Option<usize>,
    /// It stands for what a function calls a closure with, or holds what it gives
    /// then, if that ends before the function does.
    pub is_brief: bool,
    /// The closure that gives what this holds.
    pub closure: Option<Closure>,
    /// It stands for what a closure owns, or changes if the borrow of it is a `&mut`. That
    /// borrow has to end before the closure is gone, or is called again.
    pub is_env: bool,
    /// It stands for what a `for` goes through.
    pub is_loop: bool,
    /// Is it a parameter of the function, or of a closure in it?
    pub is_param: bool,
    /// What gives it a copy instead of the borrow that it has.
    pub copy: Option<Fix>,
    /// The first step of the value that `copy` is for.
    pub first: usize,
}

pub struct Closure {
    pub span: Span,
    /// The `Local::is_env` that stands for what it has.
    pub env: usize,
    /// Does it give a future, which can borrow what the closure has?
    pub gives_future: bool,
    /// The first thing that it changes.
    pub changes: Option<(Place, Span)>,
}

/// A parameter of a closure that has a name, or that is stored somewhere.
pub struct Given {
    pub number: usize,
    /// Its name in the core.
    pub name: String,
    /// The variables before this one are not the closure's.
    pub first: usize,
    /// What holds the borrows that the closure gives.
    pub result: Option<usize>,
    /// See `core::is_exact`.
    pub is_exact: bool,
    /// What the closure does with the variables around it.
    pub how: How,
    /// What it borrows, if it is a borrow of a value with more of them.
    pub origins: Vec<(usize, Origin)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Uses {
    Nothing,
    /// Only some, as in a `(Loud, &String)`. See `Act::Uses`.
    Part,
    All,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Field(String),
    /// An element. Which one isn't known, but two of the same pattern, which has a number, are
    /// different ones.
    Item(Option<(usize, usize)>),
    /// Through a reference; `true` if it is a `&mut`.
    Deref(bool),
}

/// What a parameter borrows.
#[derive(Clone, Copy, PartialEq)]
pub enum Origin {
    /// The value it leads to, if it is a borrow itself.
    Value,
    /// What the borrows inside its value are of.
    Inside,
    /// What a `&mut` inside its value leads to: `sink.out`.
    Behind,
}

/// A variable, and the way from it: `order.items[_].price`.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub local: usize,
    pub path: Vec<Step>,
}

impl Local {
    fn unnamed() -> Local {
        Local {
            name: None,
            ty: Ty::Unit,
            holds: true,
            moves: false,
            function: FnValue::default(),
            is_part: false,
            is_rust_copy: false,
            is_for_dyn: false,
            is_header: false,
            is_rust_lent: false,
            is_lent_briefly: false,
            is_out_of_rust: false,
            is_for_one_thread: false,
            stays: None,
            keeps_arguments: false,
            has_drop: false,
            drop_uses: Uses::Part,
            has_end: false,
            given: None,
            leads_to: Vec::new(),
            is_in_channel: false,
            is_one: false,
            result_of: None,
            is_brief: false,
            closure: None,
            is_env: false,
            is_loop: false,
            is_param: false,
            copy: None,
            first: 0,
        }
    }
}

impl Place {
    fn of(local: usize) -> Place {
        Place { local, path: Vec::new() }
    }
    fn then(mut self, step: Step) -> Place {
        self.path.push(step);
        self
    }
    pub fn is_behind_reference(&self) -> bool {
        self.references() > 0
    }
    /// How many references the way goes through.
    pub fn references(&self) -> usize {
        self.path.iter().filter(|s| matches!(s, Step::Deref(_))).count()
    }
}

/// What a value holds that comes from another one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum From {
    /// The same borrows: a copy, or a part of it.
    Same(usize),
    /// The items of a chain in Rust: the same without what only its closures use. `texts` are
    /// those of the program, and not of the `Vec<&str>` that Rust got.
    Items { of: usize, texts: bool },
    /// The borrows inside what it points to: `pop` of a `&mut Vector<&T>`.
    Inside(usize),
    /// The same one `&mut` further: `pair.first.text` of a `&mut Pair` with a `&mut` in `first`.
    Behind(usize),
    /// The borrows that this function gives when it is called.
    Result(usize),
    /// This argument of a call of `function`, if that gives it back.
    Argument { function: usize, param: usize, value: usize },
}

#[derive(Clone, Debug)]
pub enum Act {
    Read(Place),
    Move(Place),
    /// The whole place gets a new value.
    Write(Place),
    /// `place += …`
    Change(Place),
    Borrow {
        to: usize,
        place: Place,
        mutable: bool,
        carries: bool,
    },
    /// `to` holds the borrows that the value in `place` holds.
    Load {
        to: usize,
        place: Place,
        /// What the `&mut` in a parameter leads to, if this value isn't that `&mut`: `pair.text`.
        beside: Option<usize>,
    },
    Hold {
        to: usize,
        from: Vec<From>,
    },
    /// What `into` points to can now also hold these: `names.push name`.
    Store {
        into: usize,
        /// Is it a `&mut`? A Channel keeps things through a `&` too.
        mutable: bool,
        /// Is it behind another `&mut` in there? See `Kept`.
        behind: bool,
        from: Vec<From>,
    },
    /// The same for a place.
    StoreAt {
        into: Place,
        from: usize,
    },
    /// The closure `to` is called with these, as its parameter `param`.
    Give {
        to: usize,
        param: usize,
        from: Vec<From>,
        /// Does it want a closure that takes any borrow, however short?
        is_brief: bool,
    },
    /// This new value has a `drop` that uses all that it holds.
    Uses(usize),
    Use(usize),
    /// Several futures that this function gives are there at the same time.
    Together(usize),
    /// A Rust crate gets this function, which can then have several of its futures at once, unless
    /// it calls it only once.
    ForRust {
        function: usize,
        once: bool,
        /// Is it still there when its futures are done? A variable is, and a closure that is called
        /// once goes along with its future.
        stays: bool,
    },
    /// A function is stored. Which of its parameters can its result borrow?
    Stored {
        function: usize,
        /// Which of its parameters can hold a borrow?
        takes: Vec<bool>,
        lends: Vec<bool>,
        ty: Ty,
    },
    /// Other tasks run here, while these may have a lock.
    Wait(Vec<usize>),
    /// The same in a function that goes on on another thread. These have to stay on this one.
    Leave(Vec<usize>),
    Start(usize),
    End(usize),
    Return(usize),
    Nothing,
}

pub struct Node {
    /// A borrow that `x.clone` makes, and where that expression ends.
    pub clone_until: Option<usize>,
    /// Is it a step of a closure that is made here? The closure has its own
    /// checks.
    pub is_inside: bool,
    /// Is it the borrow of a function that a call gets a future from?
    pub is_call: bool,
    /// Is it the borrow of a stored function whose futures can borrow what it has? Those
    /// need this borrow too.
    pub is_lending: bool,
    /// Is it what a closure does with a variable around it?
    pub is_capture: bool,
    /// Is it the borrow of a function that a future calls later?
    pub is_for_later: bool,
    /// Is it the borrow of something that has to stay as it is while the rest of a call, or
    /// its index, is worked out?
    pub lent: Option<Lent>,
    /// What the borrow of a text is for, if that gives parts of it.
    pub part: Option<TextPart>,
    /// What copies the items that `ages.keys` lends.
    pub copy: Option<Fix>,
    /// What makes the closure that borrows this have it itself.
    pub to_move: Option<ToMove>,
    /// Can what is moved or borrowed here be copied with `.clone`?
    pub can_copy: bool,
    /// What gets all that is moved here.
    pub moved_to: Option<To>,
    pub act: Act,
    pub span: Span,
    pub next: Vec<usize>,
}

/// A `move` before a closure that has none.
#[derive(Clone)]
pub struct ToMove {
    pub fix: Fix,
    /// The variables that are gone then. It gets a copy of the others: a number, or a borrow.
    pub gone: Vec<usize>,
}

pub enum To {
    /// The name that a `let` gives it.
    Name(usize),
    /// A function of the program, and the number of its parameter.
    Call(String, usize),
}

/// `text.trim` borrows `text`, and gives a part of it.
#[derive(Clone)]
pub struct TextPart {
    pub kind: PartKind,
    /// All of `text.trim`.
    pub span: Span,
    /// What copies it.
    pub copy: Option<Fix>,
    /// Is it given to a field that is a `&String`?
    pub is_field: bool,
}

#[derive(Clone, Copy, PartialEq)]
pub enum PartKind {
    Bytes,
    One,
    List,
    Option,
    /// The parts that a loop goes through.
    Loop,
    /// They are inside something else.
    Other,
}

#[derive(Clone, Copy)]
pub struct Lent {
    pub to: LentTo,
    /// The last step of that.
    pub until: usize,
}

#[derive(Clone, Copy, PartialEq)]
pub enum LentTo {
    Call,
    Index,
}

/// What a closure uses of a variable around it.
pub struct Capture {
    how: How,
    pub place: Place,
    span: Span,
    /// Does the closure have it, or a copy of it, instead of a borrow?
    is_own: bool,
    /// Can a borrow of it, made in the body, not last longer than a call?
    pub is_short: bool,
}

pub struct Body {
    /// Is it a `fun`, and not the function itself?
    pub is_closure: bool,
    /// `.words`, which has no name for the text.
    pub is_short: bool,
    pub nodes: Vec<Node>,
    /// Its own variables, with those of the closures in it.
    pub locals: Range<usize>,
    /// Nothing, if it isn't a closure.
    pub captures: Vec<Capture>,
}

/// The steps of a function, and of each closure in it.
pub struct Graph {
    pub has_lent_by_rust: bool,
    pub locals: Vec<Local>,
    /// Is there a `let count = &mut …`?
    pub keeps_mut_borrow: bool,
    /// Is there a variable with `Uses::Part`?
    pub has_mixed: bool,
    /// The function's own is the last one.
    pub bodies: Vec<Body>,
    /// Stand-ins for what the parameters borrow, with the parameter's number.
    pub origins: Vec<(usize, usize, Origin)>,
    /// Errors that need no more than one step to see.
    pub errors: Vec<CheckError>,
    /// Errors if that parameter of that function can be called by another thread.
    pub errors_in_threads: Vec<(String, usize, CheckError)>,
    /// What `build_returned` is for.
    pub returned: Vec<Returned>,
    /// The name of a function that returns a borrow and gets none, and where it is. It can only
    /// give what is there for ever, such as a text of a constant.
    pub gets_no_borrow: Option<(String, Span)>,
    /// Does it give a future that nothing in it awaits?
    pub gives_future: bool,
    pub span: Span,
}

/// A `return` that leaves the function.
pub struct Returned {
    pub call: Span,
    /// The step after its value.
    pub at: usize,
    /// The variables that are there then.
    pub left: Vec<usize>,
    /// What was made for the value.
    pub made: Range<usize>,
}

/// How a function calls the closure that it gets.
struct Calls {
    /// What it gives to each parameter. The last ones all get the same.
    with: Vec<Vec<From>>,
    is_brief: bool,
}

struct Scope {
    locals: Vec<usize>,
    /// Values without a name live until the end of the statement.
    is_statement: bool,
    /// Those that are functions live until the library is done with them.
    is_std: bool,
}

struct Loop {
    head: usize,
    exit: usize,
    scopes: usize,
}

struct Builder<'a> {
    program: &'a Program,
    function: &'a Function,
    /// What is known of `uses`.
    uses: HashMap<Ty, Uses>,
    /// What is known of `can_copy`.
    copies: HashMap<Ty, bool>,
    /// The types of values that a function of the program can change. Its type has
    /// one lifetime for all that is in them.
    changed: HashSet<Ty>,
    lent_types: &'a HashSet<String>,
    /// The types of the fields of Rust values, where they are used.
    rust_fields: HashMap<(Ty, String), Ty>,
    locals: Vec<Local>,
    keeps_mut_borrow: bool,
    names: HashMap<String, usize>,
    /// The names of a pattern with alternatives, which all bind the same ones.
    in_all: HashMap<String, usize>,
    bodies: Vec<Body>,
    nodes: Vec<Node>,
    /// The step before the next one.
    at: usize,
    scopes: Vec<Scope>,
    loops: Vec<Loop>,
    /// The `Kind::Inline` that a `return` here leaves: its end, and its value.
    inline: Option<(Loop, Option<usize>)>,
    /// The parameters that still have what they hold when the function returns, such
    /// as a `&mut Vector<&String>`. The body of a `Task.scope` has its tasks as a
    /// parameter, and waits for them.
    lasting: Vec<usize>,
    /// The scope of the variable that this is for. A value without a name, made
    /// here, lives as long as it: `let r = &make x`.
    lasts: Option<usize>,
    is_async: bool,
    /// For each step of a chain, what holds the borrows in its items.
    items: HashMap<usize, usize>,
    /// What the next closure is called with, for each parameter. Nothing, if
    /// that isn't known yet.
    given: Option<Calls>,
    /// The variables before this one are outside of the closure that is read now.
    first_own: usize,
    /// Is the next closure for a function that isn't written in Nozomi? What
    /// that gives holds all that the closure does.
    is_for_std: bool,
    /// Can it only be called once?
    is_for_one_call: bool,
    /// Rust keeps the next closure.
    is_kept_by_rust: bool,
    /// The next closure is an argument of a Rust function.
    is_for_rust: bool,
    /// What the borrows that the next closure gets lead to is gone when it ends.
    is_lent_briefly: bool,
    /// Indices that were worked out before the place they are in.
    made: HashSet<*const Expr>,
    /// Does it matter where borrows come from that the caller has?
    is_open: bool,
    origins: Vec<(usize, usize, Origin)>,
    /// What the `&mut` in a parameter leads to.
    behind: HashMap<usize, usize>,
    gives_outside: bool,
    errors: Vec<CheckError>,
    errors_in_threads: Vec<(String, usize, CheckError)>,
    returned: Option<Vec<Returned>>,
    /// Is text or a list that Rust lends a borrow from there, and not one of a copy?
    stays_in_rust: bool,
    has_lent_by_rust: bool,
    /// The next value is such a borrow.
    is_lent_by_rust: bool,
}

pub fn build(p: &Program, f: &Function) -> Graph {
    build_with(p, f, false)
}
/// With what is there at each `return`.
pub fn build_returned(p: &Program, f: &Function) -> Graph {
    build_with(p, f, true)
}
fn build_with(p: &Program, f: &Function, has_returned: bool) -> Graph {
    let (graph, gives_outside) = build_as(p, f, false, has_returned, false);
    // What a closure gives can come from a parameter, so that needs its borrows as well.
    if gives_outside {
        build_as(p, f, true, has_returned, false).0
    } else {
        graph
    }
}
/// With a stand-in for everything that the parameters borrow.
pub fn build_open(p: &Program, f: &Function) -> Graph {
    build_as(p, f, true, false, true).0
}
/// With text and lists that Rust lends as borrows from the Rust value. Otherwise they can be
/// copies that end in this function. `None` if there are none.
pub fn build_lent_by_rust(p: &Program, f: &Function) -> Option<Graph> {
    let (graph, gives_outside) = build_as(p, f, false, false, true);
    let graph = if gives_outside { build_as(p, f, true, false, true).0 } else { graph };
    graph.has_lent_by_rust.then_some(graph)
}
/// The second one: can a closure that is called with borrows give one of a parameter?
fn build_as<'a>(
    p: &'a Program,
    f: &'a Function,
    is_open: bool,
    has_returned: bool,
    stays_in_rust: bool,
) -> (Graph, bool) {
    let mut b = Builder {
        program: p,
        function: f,
        uses: HashMap::new(),
        copies: HashMap::new(),
        changed: HashSet::new(),
        lent_types: &p.lent_types,
        rust_fields: HashMap::new(),
        locals: Vec::new(),
        keeps_mut_borrow: false,
        names: HashMap::new(),
        in_all: HashMap::new(),
        bodies: Vec::new(),
        nodes: Vec::new(),
        at: 0,
        scopes: Vec::new(),
        loops: Vec::new(),
        inline: None,
        lasting: Vec::new(),
        lasts: None,
        is_async: f.is_async,
        items: HashMap::new(),
        given: None,
        first_own: 0,
        is_for_std: false,
        is_for_one_call: false,
        is_kept_by_rust: false,
        is_for_rust: false,
        is_lent_briefly: false,
        made: HashSet::new(),
        is_open,
        origins: Vec::new(),
        behind: HashMap::new(),
        gives_outside: false,
        errors: Vec::new(),
        errors_in_threads: Vec::new(),
        returned: has_returned.then(Vec::new),
        stays_in_rust,
        has_lent_by_rust: false,
        is_lent_by_rust: false,
    };
    b.body(&f.params, &f.body);
    let nodes = std::mem::take(&mut b.nodes);
    let locals = 0..b.locals.len();
    b.bodies.push(Body { nodes, locals, captures: Vec::new(), is_closure: false, is_short: false });
    let mut has_mixed = false;

    for l in b.locals.iter_mut().filter(|l| l.drop_uses == Uses::Part && l.has_drop) {
        if b.changed.contains(&l.ty) {
            l.drop_uses = Uses::All;
        }

        has_mixed |= l.drop_uses == Uses::Part;
    }

    // `found.push &words[0]` and then `words = &other`: `found` has all that `words` ever was.
    let can_store = f.params.iter().any(|(_, t)| param_has_behind(p, t) || matches!(t, Ty::RefMut(of) if p.holds(of)));
    let has_name = |l: &Local| l.holds && l.name.is_some();
    let is_replaced =
        |n: &Node| matches!(&n.act, Act::Write(to) if to.path.is_empty() && has_name(&b.locals[to.local]));
    let gives_outside = b.gives_outside || can_store && b.bodies.iter().any(|body| body.nodes.iter().any(is_replaced));
    let gives_outside = gives_outside && f.params.iter().any(|(_, t)| p.holds(t));
    let graph = Graph {
        has_mixed,
        has_lent_by_rust: b.has_lent_by_rust,
        locals: b.locals,
        keeps_mut_borrow: b.keeps_mut_borrow,
        bodies: b.bodies,
        origins: b.origins,
        errors: b.errors,
        errors_in_threads: b.errors_in_threads,
        returned: b.returned.unwrap_or_default(),
        gets_no_borrow: gets_no_borrow(p, f),
        gives_future: !f.is_async && matches!(f.ret, Ty::Future(_)),
        span: f.span.clone(),
    };
    (graph, gives_outside)
}

/// Does a function take over a `Channel<&String>` with this parameter? The caller may still have
/// the other end, so what goes in lasts as long as the borrows that are in there.
pub(super) fn has_channel(p: &Program, param: &Ty) -> bool {
    !matches!(param, Ty::Ref(_) | Ty::RefMut(_)) && is_pinned(p, param)
}

/// Does this type of a program have a `&` to other borrows, and the same lifetime for both?
fn has_one_lifetime(p: &Program, t: &Ty) -> bool {
    fn has_two(p: &Program, t: &Ty, seen: &mut HashSet<Ty>) -> bool {
        match t {
            Ty::Ref(of) => p.holds(of),
            Ty::Vector(t) | Ty::Option(t) => has_two(p, t, seen),
            Ty::Map(a, b) | Ty::Result(a, b) => has_two(p, a, seen) || has_two(p, b, seen),
            Ty::Tuple(ts) => ts.iter().any(|t| has_two(p, t, seen)),
            Ty::Named(..) if seen.insert(t.clone()) => p.fields(t).iter().any(|f| has_two(p, &f.ty, seen)),
            _ => false,
        }
    }

    let is_own = matches!(t, Ty::Named(..)) && p.types.get(t).is_some();
    is_own && p.holds(t) && !has_behind(p, t) && has_two(p, t, &mut HashSet::new())
}

fn gets_no_borrow(p: &Program, f: &Function) -> Option<(String, Span)> {
    let name = f.written.as_ref().filter(|_| matches!(f.ret, Ty::Ref(_)))?;
    let name = name.rsplit('.').next().unwrap_or(name);
    (!f.params.iter().any(|(_, t)| p.holds(t))).then(|| (name.into(), f.span.clone()))
}

/// Does Rust go through a `&Vector<&Town>` as `&Town`s, which don't need the list itself?
fn gives_items_inside(t: &RustTy, given: &Ty) -> bool {
    matches!((t, given), (RustTy::Iter(item), Ty::Ref(_)) if !is_lent_twice(item))
}
/// Is it a `&&str`? Rust gets that for a `&name` where it wants an `&impl Shape`.
fn is_lent_twice(t: &RustTy) -> bool {
    matches!(t, RustTy::Ref(_, t) if matches!(**t, RustTy::Ref(..)))
}

/// Are the other arguments worked out before `&mut xs`?
pub fn is_early(xs: &[Expr]) -> bool {
    xs.first().is_some_and(is_lent_variable) && !xs[1..].iter().all(is_simple)
}
/// Is it a `&mut` of a variable, or of a part of one? If a call gives the place, as in
/// `ages[name].push 1`, that call comes before the other arguments.
fn is_lent_variable(x: &Expr) -> bool {
    matches!(&x.kind, Kind::RefMut(of) if matches!(root(of).kind, Kind::Local(_)))
}
/// What a place such as `rows[i].cells` starts with.
fn root(place: &Expr) -> &Expr {
    match &place.kind {
        Kind::Field(of, _) | Kind::Index(of, _) | Kind::Deref(of) => root(of),
        _ => place,
    }
}

/// The indices of a place such as `&mut rows[i].cells[j]`, from left to right.
/// They are worked out before the place is borrowed.
pub fn indices(place: &Expr) -> Vec<&Expr> {
    indexed(place).into_iter().map(|(_, index)| index).collect()
}
/// The same, each with the item it is the index of.
pub fn indexed(place: &Expr) -> Vec<(&Expr, &Expr)> {
    match &place.kind {
        Kind::Index(base, index) => {
            let mut found = indexed(base);
            found.push((place, index));
            found
        }
        Kind::Field(base, _) | Kind::Deref(base) | Kind::RefMut(base) => indexed(base),
        _ => Vec::new(),
    }
}

/// Are the arguments worked out before `f`, which changes something, is borrowed?
pub fn is_late(f: &Expr, xs: &[Expr]) -> bool {
    matches!(f.kind, Kind::RefMut(_)) && !xs.iter().all(is_simple)
}

/// Everything else in a call can be worked out after `&mut xs`.
fn is_simple(x: &Expr) -> bool {
    match &x.kind {
        Kind::Int(_) | Kind::Bool(_) | Kind::Char(_) | Kind::Float(_) | Kind::Closure { .. } => true,
        Kind::Copy(p) | Kind::Move(p) => matches!(p.kind, Kind::Local(_)),
        // One with `move` copies what it uses, which can be a part of the place.
        Kind::Ref(f) | Kind::RefMut(f) => matches!(f.kind, Kind::Closure { moves: false, .. }),
        _ => false,
    }
}

/// The arguments that are worked out before the first one, which Rust changes,
/// is borrowed: `set.insert set.len`.
pub fn early_for_rust(f: &RustFn, xs: &[Expr]) -> Vec<usize> {
    let changes = xs.first().is_some_and(|x| is_lent_variable(x) && !f.params[0].is_swapped());
    let is_simple = |x: &Expr, t: &RustTy| {
        matches!(t, RustTy::Fn(..))
            || t.is_swapped()
            || match &x.kind {
                Kind::Int(_) | Kind::Bool(_) | Kind::Char(_) | Kind::Float(_) | Kind::Str(_) => true,
                Kind::Copy(p) | Kind::Move(p) | Kind::Ref(p) => matches!(p.kind, Kind::Local(_) | Kind::Str(_)),
                _ => false,
            }
    };
    (1..xs.len()).filter(|i| changes && !is_simple(&xs[*i], &f.params[*i])).collect()
}

/// A variable that a function uses and that its thread has alone.
#[derive(Clone)]
pub struct Stays {
    name: Option<String>,
    ty: Ty,
}

/// The name, the value and the closure of a function that Rust gets and that a call gives, as in
/// `steps.map found.unwrap`. Rust can want it on other threads, where only a borrow of it can go. So
/// it lives as long as the statement. See `made_fn`.
pub fn lent_function<'a>(p: &Program, x: &'a Expr) -> Option<(&'a str, &'a Expr, &'a Expr)> {
    let Kind::Block(first, Some(closure)) = &x.kind else { return None };
    let [Stmt::Let { pat: Pat::Bind(name, ..), value, .. }] = &first[..] else { return None };
    (!p.changing_stored.contains(&value.ty)).then_some((name, value, closure))
}

/// What is in a `Some &name` or a `Some "tea"` that Rust gets as an `Option<&str>`. It can keep
/// that borrow for longer than the `Some`.
pub fn lent_in_some<'a>(x: &'a Expr, t: &RustTy) -> Option<&'a Expr> {
    let Kind::Ref(some) = &x.kind else { return None };
    let Kind::Variant(_, xs) = &some.kind else { return None };
    let is_borrow = matches!(t, RustTy::Option(t) if matches!(**t, RustTy::Ref(false, _))) && !t.is_or_lends_copy();

    xs.first().filter(|x| is_borrow && (matches!(x.ty, Ty::Ref(_)) || matches!(x.kind, Kind::Str(_))))
}

/// Is it a text in the program, or a `None`? A borrow of those never ends.
fn is_always_there(x: &Expr) -> bool {
    match &x.kind {
        Kind::Str(_) => true,
        Kind::Variant(_, xs) => xs.is_empty() && matches!(x.ty, Ty::Option(_)),
        _ => false,
    }
}

/// Is it a `&mut` of a value? `lower/changing.rs` makes those of functions.
fn is_mut_borrow(ty: &Ty) -> bool {
    matches!(ty, Ty::RefMut(t) if !matches!(**t, Ty::Fn(..)))
}

/// Is it a call, or a part of what one gives?
fn is_called(x: &Expr) -> bool {
    match &x.kind {
        Kind::Field(of, ..) | Kind::Index(of, _) | Kind::Deref(of) | Kind::Ref(of) => is_called(of),
        Kind::Copy(of) | Kind::Move(of) => is_called(of) || is_variable(of),
        kind => matches!(kind, Kind::Call(..) | Kind::CallValue(..) | Kind::Std(..)),
    }
}

/// Does the function need no more than a borrow of this parameter? Its end isn't what the call is for,
/// as that of a file would be.
pub fn only_reads(p: &Program, f: &Function, param: usize) -> Option<String> {
    let (core, ty) = f.params.get(param)?;
    let name = source_name(core).filter(|_| f.written.is_some() && !f.is_async && is_data(p, ty, &mut Vec::new()))?;
    let graph = build(p, f);
    let is_it = |l: &Local| l.is_param && l.name.as_deref() == Some(name);
    let local = graph.locals.iter().position(is_it)?;
    let needs_more = |node: &Node| match &node.act {
        Act::Move(p) | Act::Write(p) | Act::Change(p) | Act::Borrow { place: p, mutable: true, .. } => p.local == local,
        _ => false,
    };
    (!graph.bodies.iter().any(|b| b.nodes.iter().any(needs_more))).then(|| name.to_string())
}
fn is_data(p: &Program, ty: &Ty, seen: &mut Vec<Ty>) -> bool {
    match ty {
        Ty::Str => true,
        Ty::Vector(t) | Ty::Option(t) => is_data(p, t, seen),
        Ty::Map(a, b) | Ty::Result(a, b) => is_data(p, a, seen) && is_data(p, b, seen),
        Ty::Tuple(ts) => ts.iter().all(|t| is_data(p, t, seen)),
        Ty::Named(..) if !seen.contains(ty) => {
            seen.push(ty.clone());
            let fields = |def: &TypeDef| match &def.kind {
                TypeKind::Struct(fields) => fields.iter().map(|f| f.ty.clone()).collect::<Vec<_>>(),
                TypeKind::Enum(variants) => variants.iter().flat_map(|v| &v.fields).map(|f| f.ty.clone()).collect(),
            };
            let def = p.types.get(ty).filter(|t| t.drop.is_none() && !is_rust(ty));
            def.is_some_and(|def| fields(def).iter().all(|t| is_data(p, t, seen)))
        }
        ty => matches!(ty, Ty::Named(..) | Ty::Bool | Ty::Char | Ty::Int(_) | Ty::Float(_) | Ty::Unit | Ty::Error),
    }
}

/// See `Builder::can_copy`.
fn copies(p: &Program, ty: &Ty, seen: &mut Vec<Ty>) -> bool {
    match ty {
        Ty::RefMut(_) | Ty::Fn(..) | Ty::Stored(_) | Ty::Future(_) | Ty::Tasks(_) | Ty::Lazy(_) | Ty::Atomic(_) => {
            false
        }
        Ty::Vector(t) | Ty::Option(t) => copies(p, t, seen),
        Ty::Map(a, b) | Ty::Result(a, b) => copies(p, a, seen) && copies(p, b, seen),
        Ty::Tuple(ts) => ts.iter().all(|t| copies(p, t, seen)),
        Ty::Named(..) if !seen.contains(ty) => {
            seen.push(ty.clone());
            let Some(def) = p.types.get(ty) else { return is_rust(ty) && crate_copies(p, ty) };

            def.clone.is_some()
                || def.cloneable && def.drop.is_none() && {
                    let fields: Vec<&Field> = match &def.kind {
                        TypeKind::Struct(fields) => fields.iter().collect(),
                        TypeKind::Enum(variants) => variants.iter().flat_map(|v| &v.fields).collect(),
                    };
                    fields.iter().all(|f| copies(p, &f.ty, seen))
                }
        }
        _ => true,
    }
}
fn crate_copies(p: &Program, ty: &Ty) -> bool {
    matches!(ty, Ty::Named(n, _) if p.crates.types.get(n).is_none_or(|t| t.clone))
}

fn is_variable(x: &Expr) -> bool {
    match &x.kind {
        Kind::Field(of, ..) | Kind::Index(of, _) | Kind::Deref(of) => is_variable(of),
        kind => matches!(kind, Kind::Local(_)),
    }
}

/// Is it written in the call itself?
fn is_closure(x: &Expr) -> bool {
    match &x.kind {
        Kind::Ref(x) | Kind::RefMut(x) => is_closure(x),
        kind => matches!(kind, Kind::Closure { .. }),
    }
}

/// Is it the variable, or all that it leads to?
fn is_whole(place: &Place) -> bool {
    place.path.iter().all(|step| matches!(step, Step::Deref(_)))
}

impl Builder<'_> {
    // ------------------------------------------------------------- steps

    fn add(&mut self, act: Act, span: &Span) -> usize {
        let (span, next) = (span.clone(), Vec::new());
        self.nodes.push(Node {
            clone_until: None,
            is_inside: false,
            is_call: false,
            is_lending: false,
            is_capture: false,
            is_for_later: false,
            lent: None,
            part: None,
            copy: None,
            to_move: None,
            can_copy: true,
            moved_to: None,
            act,
            span,
            next,
        });
        self.nodes.len() - 1
    }
    fn then(&mut self, act: Act, span: &Span) {
        let node = self.add(act, span);
        self.go_to(node);
        self.at = node;
    }
    fn go_to(&mut self, node: usize) {
        self.nodes[self.at].next.push(node);
    }
    /// The program ends here. To Rust, what was done before still has to last as long as the
    /// parameters that got it.
    fn end_here(&mut self, span: &Span) {
        self.then(Act::Nothing, span);
        self.stop();
    }
    /// What follows is never reached.
    fn stop(&mut self) {
        self.at = self.add(Act::Nothing, &(0..0));
    }

    fn holds(&self, ty: &Ty) -> bool {
        self.holds_in(ty, &mut Vec::new())
    }
    fn holds_in(&self, ty: &Ty, seen: &mut Vec<Ty>) -> bool {
        match ty {
            Ty::Ref(_) | Ty::RefMut(_) | Ty::Fn(..) | Ty::Stored(_) | Ty::Future(_) | Ty::Tasks(_) | Ty::Lazy(_) => {
                true
            }
            Ty::Vector(t) | Ty::Option(t) | Ty::Ptr(t, _) => self.holds_in(t, seen),
            Ty::Map(a, b) | Ty::Result(a, b) => self.holds_in(a, seen) || self.holds_in(b, seen),
            Ty::Tuple(ts) => ts.iter().any(|t| self.holds_in(t, seen)),
            Ty::Named(n, args) if n.starts_with("Rust.") => {
                self.lent_types.contains(n) || args.iter().any(|t| self.holds_in(t, seen))
            }
            Ty::Named(..) if !seen.contains(ty) => {
                seen.push(ty.clone());
                self.fields(ty).iter().any(|f| self.holds_in(&f.ty, seen))
            }
            _ => false,
        }
    }

    /// Is there a guard of a `Mutex` in this type?
    fn has_lock(&self, ty: &Ty, seen: &mut Vec<Ty>) -> bool {
        match ty {
            Ty::Vector(t) | Ty::Option(t) => self.has_lock(t, seen),
            Ty::Map(a, b) | Ty::Result(a, b) => self.has_lock(a, seen) || self.has_lock(b, seen),
            Ty::Tuple(ts) => ts.iter().any(|t| self.has_lock(t, seen)),
            Ty::Named(n, _) if n == "Mutex.Guard" => true,
            Ty::Named(..) if !seen.contains(ty) => {
                seen.push(ty.clone());
                self.fields(ty).iter().any(|f| self.has_lock(&f.ty, seen))
            }
            _ => false,
        }
    }

    /// Can something of this type spawn tasks?
    fn spawns(&self, ty: &Ty) -> bool {
        self.spawns_in(ty, &mut Vec::new())
    }
    fn spawns_in(&self, ty: &Ty, seen: &mut Vec<Ty>) -> bool {
        match ty.strip() {
            Ty::Tasks(_) => true,
            Ty::Vector(t) | Ty::Option(t) => self.spawns_in(t, seen),
            Ty::Map(a, b) | Ty::Result(a, b) => self.spawns_in(a, seen) || self.spawns_in(b, seen),
            Ty::Tuple(ts) => ts.iter().any(|t| self.spawns_in(t, seen)),
            ty @ Ty::Named(..) if !seen.contains(ty) => {
                seen.push(ty.clone());
                self.fields(ty).iter().any(|f| self.spawns_in(&f.ty, seen))
            }
            _ => false,
        }
    }

    /// Does using a value of this type as a whole move it?
    fn is_moved(&self, ty: &Ty) -> bool {
        match ty {
            Ty::Str | Ty::Vector(_) | Ty::Map(..) | Ty::RefMut(_) | Ty::Error | Ty::Atomic(_) => true,
            Ty::Stored(_) | Ty::Future(_) | Ty::Tasks(_) | Ty::Lazy(_) => true,
            Ty::Option(t) => self.is_moved(t),
            Ty::Result(a, b) => self.is_moved(a) || self.is_moved(b),
            Ty::Tuple(ts) => ts.iter().any(|t| self.is_moved(t)),
            Ty::Named(..) if is_rust(ty) => !self.program.rust_copies.contains(ty),
            Ty::Named(..) => self.program.types.get(ty).is_some_and(|t| !t.copy),
            _ => false,
        }
    }
    fn fields(&self, ty: &Ty) -> Vec<&Field> {
        match self.program.types.get(ty).map(|t| &t.kind) {
            Some(TypeKind::Struct(fields)) => fields.iter().collect(),
            Some(TypeKind::Enum(variants)) => variants.iter().flat_map(|v| &v.fields).collect(),
            None => self.program.kept_in(ty),
        }
    }
    /// Can the end of such a value use what it holds? The end of a Vector of
    /// borrows doesn't.
    fn drop_uses(&self, ty: &Ty, seen: &mut Vec<Ty>) -> bool {
        match ty {
            Ty::Stored(_) | Ty::Future(_) | Ty::Lazy(_) => true,
            Ty::Vector(t) | Ty::Option(t) => self.drop_uses(t, seen),
            Ty::Map(a, b) | Ty::Result(a, b) => self.drop_uses(a, seen) || self.drop_uses(b, seen),
            Ty::Tuple(ts) => ts.iter().any(|t| self.drop_uses(t, seen)),
            Ty::Named(n, args) if n.starts_with("Rust.") => {
                self.has_own_drop(ty) && self.holds(ty) || args.iter().any(|t| self.drop_uses(t, seen))
            }
            Ty::Named(..) if !seen.contains(ty) => {
                seen.push(ty.clone());
                self.has_own_drop(ty) && self.holds(ty) || self.fields(ty).iter().any(|f| self.drop_uses(&f.ty, seen))
            }
            _ => false,
        }
    }
    fn has_own_drop(&self, ty: &Ty) -> bool {
        match ty {
            Ty::Named(n, _) if n.starts_with("Rust.") => self.program.types_using_borrows.contains(n),
            _ => self.program.types.get(ty).is_some_and(|t| t.drop.is_some()),
        }
    }
    /// To `rustc`, the parts of a tuple hold their borrows apart.
    fn drop_uses_all(&self, ty: &Ty) -> bool {
        let each = |t: &Ty| !self.holds(t) || self.drop_uses_all(t);

        match ty {
            Ty::Stored(_) | Ty::Future(_) | Ty::Lazy(_) => true,
            Ty::Vector(t) | Ty::Option(t) => each(t),
            Ty::Map(..) => self.drop_uses(ty, &mut Vec::new()),
            Ty::Result(a, b) => each(a) && each(b),
            Ty::Tuple(ts) => ts.iter().all(each),
            Ty::Named(_, args) => self.has_own_drop(ty) || self.drop_uses(ty, &mut Vec::new()) && args.iter().all(each),
            _ => false,
        }
    }
    fn uses(&mut self, ty: &Ty) -> Uses {
        if let Some(known) = self.uses.get(ty) {
            return *known;
        }

        let uses = match self.holds(ty) {
            true if self.drop_uses_all(ty) => Uses::All,
            true if self.drop_uses(ty, &mut Vec::new()) => Uses::Part,
            _ => Uses::Nothing,
        };

        self.uses.insert(ty.clone(), uses);
        uses
    }
    /// Has a value of this type a `.clone` that gives another one like it?
    fn can_copy(&mut self, ty: &Ty) -> bool {
        if !matches!(ty, Ty::Named(..) | Ty::Vector(_) | Ty::Option(_) | Ty::Map(..) | Ty::Result(..) | Ty::Tuple(_)) {
            return copies(self.program, ty, &mut Vec::new());
        }

        if let Some(known) = self.copies.get(ty) {
            return *known;
        }

        let can_copy = copies(self.program, ty, &mut Vec::new());
        self.copies.insert(ty.clone(), can_copy);
        can_copy
    }
    /// Does it still borrow something after a copy of what it lends?
    fn still_lends(&self, ty: &Ty) -> bool {
        match ty {
            Ty::Ref(t) => self.holds(t),
            Ty::Vector(t) | Ty::Option(t) => self.still_lends(t),
            Ty::Tuple(ts) => ts.iter().any(|t| self.still_lends(t)),
            t => self.holds(t),
        }
    }
    /// `for name in &names.clone` has the same items as `for name in names`.
    fn lend_copy_of(&mut self, p: &Expr, start: usize) -> Option<Fix> {
        let (at, is_written) = (p.span.start, start + 1 == p.span.start);

        if !is_variable(p) || !(is_written || start == at) || !self.can_copy(&p.ty) {
            return None;
        }

        let copy = Fix::insert(Applies::Maybe, p.span.end, ".clone");
        let mut fix = if is_written { None } else { Fix::insert(Applies::Maybe, at, "&") }.or(copy.clone())?;
        fix.edits.extend(copy.filter(|_| !is_written).into_iter().flat_map(|f| f.edits));
        Some(fix)
    }
    /// How to give a name a copy of this value that lends something. It is written from `start` on.
    fn copy_of(&mut self, value: &Expr, start: usize) -> Option<Fix> {
        if self.still_lends(&value.ty) {
            return None;
        }

        if let Kind::Ref(p) = &value.kind {
            let is_written = start + 1 == p.span.start && value.span.end == p.span.end;

            if is_written && self.can_copy(&p.ty) && is_variable(p) {
                let mut fix = Fix::replace(Applies::Maybe, start..p.span.start, "")?;
                let is_number = matches!(p.ty, Ty::Bool | Ty::Char | Ty::Int(_) | Ty::Float(_));
                let copy = Fix::insert(Applies::Maybe, p.span.end, ".clone").filter(|_| !is_number);
                fix.edits.extend(copy.into_iter().flat_map(|f| f.edits));
                return Some(fix);
            }

            return None;
        }

        let copy = match &value.ty {
            Ty::Ref(t) if self.can_copy(t) => if has_no_arguments(value) { ".clone" } else { " |> .clone" }.into(),
            Ty::Vector(_) | Ty::Option(_) if self.can_copy(&value.ty) => copier(&value.ty)?,
            _ => return None,
        };
        let is_one = is_variable(value) || is_called(value);
        Fix::after(&(start..value.span.end), &copy).filter(|_| is_one).map(|fix| Fix { applies: Applies::Maybe, ..fix })
    }
    fn has_end(&self, ty: &Ty, seen: &mut Vec<Ty>) -> bool {
        match ty {
            Ty::Stored(_) | Ty::Str | Ty::Vector(_) | Ty::Map(..) | Ty::Error | Ty::Lazy(_) => true,
            Ty::Option(t) => self.has_end(t, seen),
            Ty::Result(a, b) => self.has_end(a, seen) || self.has_end(b, seen),
            Ty::Tuple(ts) => ts.iter().any(|t| self.has_end(t, seen)),
            Ty::Named(n, _) if n.starts_with("Rust.") => self.program.crates.can_have_end(n),
            Ty::Named(..) if !seen.contains(ty) => {
                seen.push(ty.clone());
                self.has_own_drop(ty) || self.fields(ty).iter().any(|f| f.boxed || self.has_end(&f.ty, seen))
            }
            _ => false,
        }
    }
    /// The type of what is in a place, if it's a variable or a field.
    fn type_of(&self, place: &Place) -> Option<Ty> {
        let mut ty = self.locals[place.local].ty.clone();

        for step in &place.path {
            let Step::Field(name) = step else { return None };
            ty = self.field_of(&ty, name)?;
        }

        Some(ty)
    }
    /// The type of the last part on the way to a place that is known.
    fn type_within(&self, place: &Place) -> Ty {
        let mut ty = self.locals[place.local].ty.clone();

        for step in &place.path {
            let part = match (step, &ty) {
                (Step::Deref(_), Ty::Ref(t) | Ty::RefMut(t)) => Some((**t).clone()),
                (Step::Field(name), ty) => self.field_of(ty, name),
                _ => None,
            };
            let Some(part) = part else { break };
            ty = part;
        }

        ty
    }
    fn field_of(&self, ty: &Ty, name: &str) -> Option<Ty> {
        if let Ty::Tuple(ts) = ty {
            return ts.get(name.parse::<usize>().ok()?).cloned();
        }

        if let Some(t) = self.rust_fields.get(&(ty.clone(), name.to_string())) {
            return Some(t.clone());
        }

        match &self.program.types.get(ty)?.kind {
            TypeKind::Struct(fields) => fields.iter().find(|f| f.name == *name).map(|f| f.ty.clone()),
            TypeKind::Enum(_) => None,
        }
    }

    // ------------------------------------------------------------- variables

    fn local(&mut self, name: Option<String>, ty: &Ty) -> usize {
        let holds = self.holds(ty);
        let moves = self.is_moved(ty) && !is_rust(ty);
        let has_drop = self.drop_uses(ty, &mut Vec::new());
        let drop_uses = self.uses(ty);
        let has_end = self.is_async || self.has_end(ty, &mut Vec::new());
        let ty = ty.clone();
        self.locals.push(Local { name, ty, holds, moves, has_drop, drop_uses, has_end, ..Local::unnamed() });
        self.locals.len() - 1
    }
    fn declare(&mut self, name: &str, ty: &Ty, span: &Span) -> usize {
        let local = self.local(source_name(name).map(String::from), ty);

        if let Some(function) = self.function.functions.get(name) {
            self.locals[local].moves |= function.is_moved();
            self.locals[local].function = function.clone();
        }

        self.names.insert(name.to_string(), local);
        self.scopes.last_mut().unwrap().locals.push(local);
        self.then(Act::Start(local), span);
        local
    }
    fn unnamed(&mut self) -> usize {
        self.locals.push(Local::unnamed());
        self.locals.len() - 1
    }
    /// A value that holds borrows for a while, and has no place of its own.
    fn held(&mut self, from: Vec<From>, span: &Span) -> usize {
        let to = self.unnamed();
        self.then(Act::Hold { to, from }, span);
        to
    }
    /// A place for a value that has no name.
    fn temporary(&mut self, value: Option<usize>, ty: &Ty, span: &Span, lasts: Option<usize>) -> usize {
        let local = self.local(None, ty);
        let statement = self.scopes.iter().rposition(|s| s.is_statement);
        let scope = lasts.or(statement).expect("a statement has a scope");
        self.scopes[scope].locals.push(local);
        self.then(Act::Start(local), span);

        if let Some(value) = value {
            self.locals[local].holds = true;
            self.then(Act::Hold { to: local, from: vec![From::Same(value)] }, span);
        }

        local
    }

    fn scope<T>(&mut self, is_statement: bool, f: impl FnOnce(&mut Self) -> T) -> T {
        self.scope_as(Scope { locals: Vec::new(), is_statement, is_std: false }, f)
    }
    fn scope_as<T>(&mut self, scope: Scope, f: impl FnOnce(&mut Self) -> T) -> T {
        self.scopes.push(scope);
        let value = f(self);
        let scope = self.scopes.pop().unwrap();
        self.end(&scope.locals);
        value
    }
    /// The scope that a `let` here puts its names in.
    fn scope_of_names(&self) -> Option<usize> {
        self.scopes.iter().rposition(|s| !s.is_statement)
    }
    fn end(&mut self, locals: &[usize]) {
        for &local in locals.iter().rev() {
            self.then(Act::End(local), &(0..0));
        }
    }
    /// A jump ends the scopes it leaves.
    fn leave(&mut self, scopes: usize) {
        let left: Vec<usize> = self.scopes[scopes..].iter().flat_map(|s| s.locals.clone()).collect();
        self.end(&left);
    }

    /// Where a program stops early, as in a panic, Rust still runs each `drop` and frees each value.
    /// Nozomi has to say so where the end of the scope is never reached: after a `Process.exit`, and
    /// around a `while true`.
    fn drop_all(&mut self) {
        let all: Vec<usize> = self.scopes.iter().flat_map(|s| s.locals.clone()).collect();
        let ends = |b: &mut Self, l: usize| {
            let ty = b.locals[l].ty.clone();
            b.locals[l].holds || b.has_end(&ty, &mut Vec::new()) || !matches!(b.uses(&ty), Uses::Nothing)
        };
        let ended: Vec<usize> = all.into_iter().filter(|l| !self.lasting.contains(l) && ends(self, *l)).collect();
        self.end(&ended);
        self.use_lasting();
    }

    // ------------------------------------------------------------- functions

    /// Gives what its parameters borrow, as in `origins`.
    fn body(&mut self, params: &[(String, Ty)], body: &Expr) -> Vec<(usize, usize, Origin)> {
        self.at = self.add(Act::Nothing, &body.span);
        self.scopes.push(Scope { locals: Vec::new(), is_statement: false, is_std: false });
        let is_open = std::mem::take(&mut self.is_open);
        let is_lent_briefly = std::mem::take(&mut self.is_lent_briefly);
        let before = self.origins.len();

        for (i, (name, ty)) in params.iter().enumerate() {
            let local = self.declare(name, ty, &body.span);
            self.locals[local].is_param = true;

            if self.holds(ty) {
                self.then(Act::Hold { to: local, from: vec![] }, &body.span);
            }

            let is_kept = matches!(ty, Ty::Ref(of) | Ty::RefMut(of) if self.holds(of));

            if is_kept || self.spawns(ty) {
                self.lasting.push(local);
            }

            if let (true, false, Ty::Ref(of) | Ty::RefMut(of)) = (is_lent_briefly, is_kept, ty) {
                let there = self.local(self.function_param(name, body), of);
                self.locals[there].is_lent_briefly = true;
                self.scopes.last_mut().unwrap().locals.push(there);
                let mutable = matches!(ty, Ty::RefMut(_));
                let place = Place::of(there);
                self.then(Act::Start(there), &body.span);
                self.then(Act::Borrow { to: local, place, mutable, carries: false }, &body.span);
            }

            // A copy of a shared borrow leads to the same value.
            if is_open && self.holds(ty) || is_kept || has_channel(self.program, ty) {
                self.origin(i, local, ty, &body.span);
            }
        }

        let origins = self.origins[before..].to_vec();

        let result = self.tail(body);
        self.use_lasting();
        self.give_back(result, &last(body).span);
        self.end_params();
        self.then(Act::Nothing, &body.span);
        self.scopes.pop();
        origins
    }
    /// The name that the source has for a parameter: `fun a -> …` can start with `let a = arg_1_`.
    fn function_param(&self, name: &str, body: &Expr) -> Option<String> {
        fn is_it(x: &Expr, name: &str) -> bool {
            match &x.kind {
                Kind::Local(n) => n == name,
                Kind::Copy(x) | Kind::Move(x) | Kind::Ref(x) | Kind::RefMut(x) | Kind::Deref(x) => is_it(x, name),
                _ => false,
            }
        }

        let first = if let Kind::Block(stmts, _) = &body.kind { stmts.first() } else { None };
        let given = match first {
            Some(Stmt::Let { pat: Pat::Bind(given, ..), value, .. }) if is_it(value, name) => given,
            _ => name,
        };
        source_name(given).map(String::from)
    }
    /// Lets a parameter start with a borrow of something outside.
    fn origin(&mut self, i: usize, param: usize, ty: &Ty, span: &Span) {
        let leads_on = !matches!(ty, Ty::Ref(_)) && param_has_behind(self.program, ty);
        let has_channel = !leads_on && has_channel(self.program, ty);
        let has_behind = leads_on || has_channel;
        let mut outside = |origin| {
            let to = self.unnamed();
            self.origins.push((to, i, origin));
            to
        };
        let (value, inside) = (outside(Origin::Value), outside(Origin::Inside));
        let behind = has_behind.then(|| outside(Origin::Behind));

        if let Some(behind) = behind.filter(|_| leads_on) {
            self.behind.insert(param, behind);
        }

        self.locals[inside].result_of = matches!(ty.strip(), Ty::Fn(..)).then_some(0);

        if let Some(behind) = behind.filter(|_| has_channel) {
            self.locals[behind].is_in_channel = true;
            self.lasting.push(behind);
        }

        let mut borrow = |to, of, mutable| {
            self.then(Act::Borrow { to, place: Place::of(of), mutable, carries: true }, span);
        };
        borrow(inside, inside, false);

        if let Some(behind) = behind {
            borrow(behind, behind, false);
            borrow(if let Ty::RefMut(_) = ty { value } else { param }, behind, leads_on);
        }

        match ty {
            Ty::Ref(_) | Ty::RefMut(_) => {
                borrow(value, inside, false);
                borrow(param, value, matches!(ty, Ty::RefMut(_)));
            }
            _ => borrow(param, inside, false),
        }
    }
    fn use_lasting(&mut self) {
        for local in self.lasting.clone() {
            self.then(Act::Use(local), &(0..0));
        }
    }
    /// A value that the function was given is gone at its end, and what its borrows lead to isn't.
    fn end_params(&mut self) {
        let own: Vec<usize> = self.scopes[0].locals.iter().copied().filter(|l| !self.lasting.contains(l)).collect();
        self.end(&own);
        self.use_lasting();
    }
    fn give_back(&mut self, result: Option<usize>, span: &Span) {
        if let Some(result) = result {
            self.then(Act::Return(result), span);
        }
    }

    /// A value whose temporaries end with it, before the variables around it.
    fn tail(&mut self, e: &Expr) -> Option<usize> {
        if self.lasts.is_some() {
            return self.value(e);
        }

        self.scope(true, |b| b.value(e))
    }

    /// The step for `e`'s value, and what holds its borrows, if it can have
    /// any.
    fn value(&mut self, e: &Expr) -> Option<usize> {
        let value = self.steps(e);

        if let Some(local) = value.filter(|v| self.locals[*v].ty == Ty::Unit) {
            self.locals[local].drop_uses = self.uses(&e.ty);
        }

        let is_new = matches!(e.kind, Kind::Struct(_) | Kind::Variant(..) | Kind::Call(..) | Kind::CallValue(..));

        if is_new && has_one_lifetime(self.program, &e.ty) {
            value.into_iter().for_each(|value| self.as_one(value, &e.span));
        }

        value
    }
    /// A `struct View` with a `part: &Vector<&String>` has one lifetime in Rust. So who has a
    /// `view.part[0]` also needs the borrow of the Vector.
    fn as_one(&mut self, value: usize, span: &Span) {
        let all = self.held(vec![From::Same(value)], span);
        self.locals[all].is_one = true;

        for to in [all, value] {
            self.then(Act::Borrow { to, place: Place::of(all), mutable: false, carries: true }, span);
        }
    }
    /// A new value, of which Rust only knows that it holds all of these.
    fn made(&mut self, from: Vec<From>, ty: &Ty, span: &Span) -> usize {
        let to = self.held(from, span);

        if self.uses(ty) != Uses::Nothing {
            self.then(Act::Uses(to), span);
        }

        to
    }
    fn steps(&mut self, e: &Expr) -> Option<usize> {
        let lasts = std::mem::take(&mut self.lasts);
        let span = &e.span;

        match &e.kind {
            Kind::Unit
            | Kind::Bool(_)
            | Kind::Int(_)
            | Kind::Float(_)
            | Kind::Char(_)
            | Kind::Str(_)
            | Kind::Limit(_)
            | Kind::Ordering(_) => None,
            Kind::Local(_) | Kind::Field(..) | Kind::Index(..) | Kind::Deref(_) => {
                let place = self.place(e);
                self.read(place, &e.ty, span)
            }
            // `fun` values that only borrow can be used again after a move.
            Kind::Copy(p) | Kind::Move(p) if matches!(p.ty, Ty::Fn(..)) && !self.is_moved_function(p) => self.value(p),
            Kind::Copy(p) if !matches!(p.ty, Ty::Fn(..)) => self.value(p),
            Kind::Copy(p) | Kind::Move(p) => {
                let place = self.place(p);
                let value = self.holds(&p.ty).then(|| self.load(place.clone(), span, Some(&p.ty)));
                self.then(Act::Move(place), span);
                self.nodes[self.at].can_copy = self.can_copy(&p.ty);
                value
            }
            Kind::Ref(p) if is_always_there(p) => Some(self.held(vec![], span)),
            Kind::Std(LENT | VALUE, _) => Some(self.held(vec![], span)),
            Kind::Std(KEPT, xs) => self.value(&xs[0]),
            // It is a borrow of what the part is in, and needs nothing that ends here.
            Kind::Ref(p) if is_part(p) => self.value(p),
            Kind::Ref(p) if self.stays_in_rust && p.from_rust().is_some_and(RustTy::is_lent_as_it_is) => {
                self.has_lent_by_rust = true;
                self.is_lent_by_rust = true;
                self.value(p)
            }
            Kind::Ref(p) => Some(self.borrow(p, false, lasts, span)),
            Kind::RefMut(p) => Some(self.borrow(p, true, lasts, span)),
            Kind::Arith(_, a, b, _) | Kind::Compare(_, a, b) | Kind::Range(a, b, _) => {
                let values = [self.value(a), self.value(b)];
                self.use_all(&values, span);
                None
            }
            Kind::And(a, b) | Kind::Or(a, b) => {
                self.tail(a);
                let short = self.at;
                self.tail(b);
                self.join(&[short, self.at]);
                None
            }
            Kind::Not(a) | Kind::Neg(a) => self.value(a),
            Kind::Call(name, xs) => self.call(name, xs, e),
            Kind::CallValue(f, xs) => self.scope(false, |b| b.call_value(f, xs, e)),
            Kind::Std("function.store", xs) => {
                let first = self.nodes.len();
                let value = self.parts(xs.iter(), e, lasts);

                self.takes_any_borrow(&xs[0]);

                if !self.program.changing_stored.contains(&e.ty) {
                    self.can_be_shared(&xs[0]);
                }

                let value = value?;

                let params = if let Ty::Fn(params, _) = xs[0].ty.strip() { params.as_slice() } else { &[] };
                let takes = params.iter().map(|t| self.holds(t)).collect();
                let lends = params.iter().map(|t| lends(self.program, t)).collect();

                if params.iter().any(|t| param_has_behind(self.program, t)) {
                    let message = "Nozomi can't compile a stored function that gets a `&mut` to borrows inside \
                                   another value yet";
                    let help = "let it take the `&mut` itself, without the value around it".to_string();
                    self.errors.push(CheckError { help: Some(help), ..CheckError::new("unsupported", span, message) });
                }

                self.then(Act::Stored { function: value, takes, lends, ty: e.ty.clone() }, span);

                // It can be called as long as it is stored.
                for node in &mut self.nodes[first..] {
                    node.is_for_later |= matches!(node.act, Act::Borrow { .. });
                }

                Some(value)
            }
            // The index of a place that a value goes into later.
            Kind::Std("index.first", xs) => {
                let Kind::Ref(of) = &xs[0].kind else { unreachable!("a borrow") };
                let place = self.place(of);
                self.index(&place, &xs[1], &of.span);
                None
            }
            Kind::Std(name, xs) => self.std(name, xs, e),
            Kind::Closure { params, body, moves } => Some(self.closure(params, body, *moves, false, span)),
            Kind::Await(x) => {
                let result = match &x.kind {
                    Kind::Call(name, xs) => self.call(name, xs, e),
                    Kind::Rust(f, xs) if f.is_async => self.rust_call(f, xs, e),
                    _ => {
                        let value = self.value(x);
                        self.use_all(&[value], span);
                        let from = value.map(From::Same).into_iter().collect();
                        self.holds(&e.ty).then(|| self.held(from, span))
                    }
                };

                let all = self.scopes.iter().flat_map(|s| &s.locals).copied();
                let locks: Vec<usize> = all.filter(|l| self.has_lock(&self.locals[*l].ty, &mut Vec::new())).collect();

                if !locks.is_empty() {
                    self.then(Act::Wait(locks), span);
                }

                if self.program.sent.contains(&self.function.name) {
                    let all = self.scopes.iter().flat_map(|s| &s.locals).copied();
                    let stays = |l: &usize| threads::stays(self.program, &self.locals[*l].ty, Need::Send).is_some();
                    let staying: Vec<usize> = all.filter(stays).collect();
                    self.then(Act::Leave(staying), span);
                }

                result
            }
            Kind::Scope(name, body) => {
                let Ty::Future(result) = &e.ty else { unreachable!() };
                let error = if let Ty::Result(_, e) = &**result { e.clone() } else { Box::new(Ty::Unit) };
                Some(self.closure(&[(name.clone(), Ty::Tasks(error))], body, false, true, span))
            }
            Kind::Keeping(values, work) => self.keeping(values, work, e),
            Kind::Tuple(xs) | Kind::Variant(_, xs) => self.parts(xs.iter(), e, lasts),
            Kind::Vector(xs) => self.parts(xs.iter(), e, None),
            Kind::Struct(fields) => {
                let first = self.nodes.len();
                let value = self.parts(fields.iter().map(|f| &f.1), e, lasts);
                let is_text = |span: &Span| fields.iter().any(|(_, x)| x.span == *span && x.ty == Ty::Str.by_ref());

                for part in self.nodes[first..].iter_mut().filter_map(|n| n.part.as_mut()) {
                    part.is_field |= is_text(&part.span);
                }

                value
            }
            Kind::Update(base, fields) => self.parts([&**base].into_iter().chain(fields.iter().map(|f| &f.1)), e, None),
            Kind::Format(parts) => {
                self.holes(parts, span);
                None
            }
            Kind::If(c, t, f) => {
                self.tail(c);
                let test = self.at;
                let result = self.result(&e.ty);
                self.lasts = lasts;
                let value = self.tail(t);
                self.hold_result(result, value, span);
                let then = self.at;
                self.at = test;

                if let Some(f) = f {
                    self.lasts = lasts;
                    let value = self.tail(f);
                    self.hold_result(result, value, span);
                }

                self.lasts = None;
                self.join(&[then, self.at]);
                result
            }
            Kind::Match(subject, arms) => self.scope(false, |b| b.arms(subject, arms, e, lasts)),
            Kind::Block(stmts, tail) => self.scope(false, |b| {
                for s in stmts {
                    b.stmt(s);
                }

                b.lasts = lasts;
                let value = tail.as_ref().and_then(|t| b.tail(t));
                b.lasts = None;
                value
            }),
            Kind::Return(x) => {
                let first = self.locals.len();
                let value = self.tail(x);

                if let Some((end, result)) = &self.inline {
                    let (scopes, exit, result) = (end.scopes, end.exit, *result);
                    self.hold_result(result, value, span);
                    self.leave(scopes);
                    self.go_to(exit);
                    self.stop();
                    return None;
                }

                if self.returned.is_some() {
                    self.then(Act::Nothing, span);
                }

                if let Some(returned) = &mut self.returned {
                    let left = self.scopes.iter().flat_map(|s| s.locals.clone()).collect();
                    returned.push(Returned { call: span.clone(), at: self.at, left, made: first..self.locals.len() });
                }

                self.leave(1);

                if !self.lasting.is_empty() {
                    // What they hold has to be there after this.
                    self.use_lasting();
                }

                self.give_back(value, &last(x).span);
                self.end_params();
                self.stop();
                None
            }
            Kind::Break | Kind::Continue => {
                let around = self.loops.last().expect("a loop");
                let (scopes, to) =
                    (around.scopes, if matches!(e.kind, Kind::Break) { around.exit } else { around.head });
                self.leave(scopes);
                self.go_to(to);
                self.stop();
                None
            }
            Kind::Inline(body) => {
                let exit = self.add(Act::Nothing, &(0..0));
                let result = self.result(&e.ty);
                let end = Loop { head: exit, exit, scopes: self.scopes.len() };
                let outer = self.inline.replace((end, result));
                self.scope(false, |b| {
                    let value = b.tail(body);
                    b.hold_result(result, value, span);
                });
                self.inline = outer;
                self.go_to(exit);
                self.at = exit;
                result
            }
            Kind::Dyn(x) => {
                self.goes_to_threads(None, x.ty.strip(), Need::Sync, Threads::OfDyn, &x.span);
                let value = self.value(x);

                if !needs_header(x) {
                    return value;
                }

                let local = self.temporary(None, x.ty.strip(), span, lasts);
                self.locals[local].is_header = true;
                let made = self.borrow_local(local, span);
                Some(self.held([Some(made), value].into_iter().flatten().map(From::Same).collect(), span))
            }
            Kind::RustDyn(x, t) => {
                if !t.is_lent_as_copy(Some(x.ty.strip())) {
                    self.lasts = lasts;
                    let value = self.value(x);
                    self.lasts = None;
                    return value;
                }

                // In a `let`, what is made for Rust here lasts as long as the variable. What it
                // is made from does so only if nothing in there leads to it.
                let RustTy::Ref(_, copy) = t else { unreachable!("it is a borrow") };
                self.lasts = lasts.filter(|_| !copy.holds_borrow());
                let value = self.value(x);
                self.lasts = None;
                let local = self.temporary(None, x.ty.strip(), span, lasts);
                self.locals[local].is_for_dyn = true;
                let made = self.borrow_local(local, span);
                Some(self.held([Some(made), value].into_iter().flatten().map(From::Same).collect(), span))
            }
            Kind::Exit(code) => {
                self.value(code);
                self.drop_all();
                self.end_here(span);
                None
            }
            Kind::Todo => {
                self.drop_all();
                self.end_here(span);
                None
            }
            Kind::Dispatch(..) => {
                self.stop();
                None
            }
            Kind::C(_) => self.result(&e.ty),
            Kind::Rust(f, xs) => self.rust_call(f, xs, e),
            Kind::FromRust(_, x) => {
                let is_held = self.is_lent_by_rust || self.holds(&e.ty);
                let v = self.value(x);
                self.is_lent_by_rust = false;
                is_held.then(|| self.held(v.into_iter().map(From::Same).collect(), span))
            }
            Kind::InRust { name, place, body, .. } => self.scope(false, |b| {
                let there = b.value(place);
                let local = b.declare(name, &Ty::Unit, span);
                b.locals[local].is_out_of_rust = true;
                let value = b.value(body);
                b.use_all(&[there], span);
                value
            }),
            // The iterator keeps what it goes through, also if its items are only numbers.
            Kind::Each(_, x) => {
                self.is_lent_by_rust = matches!(x.kind, Kind::Rust(..));
                let from = vec![From::Same(self.value(x)?)];
                let items = if self.holds(&e.ty) { from.clone() } else { vec![] };
                let (steps, items) = (self.held(from, span), self.held(items, span));
                self.items.insert(steps, items);
                Some(steps)
            }
        }
    }

    /// `e` is the call, or the `await` of it: then it has what comes out of the future.
    fn rust_call(&mut self, f: &RustFn, xs: &[Expr], e: &Expr) -> Option<usize> {
        let span = &e.span;
        let lends = if matches!(e.kind, Kind::Await(_)) { &f.lends_after_await } else { &f.lends };
        // `Unit` is what a call has whose result a `for` goes through. That can hold borrows too.
        let is_walked = f.ret == RustTy::Core(Ty::Unit);
        let is_held = std::mem::take(&mut self.is_lent_by_rust) || is_walked || self.holds(&e.ty);
        // In `place = value`, Rust has the value first.
        let is_set = matches!(f.path, Path::Set);
        let early = if is_set { vec![] } else { early_for_rust(f, xs) };
        let mut values: Vec<_> = xs.iter().map(|_| None).collect();
        let mut late: Vec<usize> = (0..xs.len()).filter(|i| !early.contains(i)).collect();

        if is_set {
            late.reverse();
        }

        let lent = (!early.is_empty()).then(|| self.lend_place(&xs[0]));

        for &i in &early {
            values[i] = self.value_for_rust(f, i, &xs[i]);
        }

        if let Some(lent) = lent {
            self.lent_until_here(lent, LentTo::Call);
        }

        for i in late {
            values[i] = self.value_for_rust(f, i, &xs[i]);
        }

        self.use_all(&values, span);
        // Rust makes a list of its own kind of text, for one.
        let is_copied = |i: usize, inside: bool| {
            let from = xs.get(i).map(|x| x.ty.strip());
            let is_it = |t: &RustTy| t.lends_copies() || !inside && t.is_lent_as_copy(from);
            f.params.get(i).is_some_and(is_it)
        };
        let kept = f.keeps.iter().map(|k| (k.1, k.2));
        let used = lends.iter().copied().filter(|_| is_held).chain(kept);
        let copied: HashSet<usize> = used.filter(|&(i, inside)| is_copied(i, inside)).map(|u| u.0).collect();
        let mut copies = HashMap::new();

        for (i, x) in xs.iter().enumerate().filter(|(i, _)| copied.contains(i)) {
            // What Rust changes goes back into the list at the end of the statement.
            let goes_back = values[i].filter(|_| matches!(f.params[i], RustTy::Ref(true, _)));
            let lends = |t: &RustTy| t.is_list_of_lent_texts() || is_lent_twice(t);
            let still_lent = values[i].filter(|_| lends(&f.params[i]));
            let local = self.temporary(goes_back.or(still_lent), x.ty.strip(), &x.span, None);
            self.locals[local].is_rust_copy = true;

            if goes_back.is_some() {
                self.locals[local].has_drop = true;
                self.locals[local].drop_uses = Uses::All;
            }

            copies.insert(i, self.borrow_local(local, &x.span));
        }

        // The `&str`s of a `&[&str]` can be those of the Vector itself.
        let is_moved_on = |x: &Expr| matches!(&x.ty, Ty::RefMut(t) if matches!(**t, Ty::Ref(_)));
        let has_inside: Vec<bool> = xs.iter().map(|x| is_moved_on(x) || self.holds(x.ty.strip())).collect();
        let lent = |i: usize, inside: bool| {
            let v = (*values.get(i)?)?;
            let inside = inside || gives_items_inside(&f.params[i], &xs[i].ty) && has_inside[i];

            match copies.get(&i) {
                Some(copy) if is_copied(i, inside) => Some(From::Same(*copy)),
                _ if inside && has_inside[i] => Some(From::Inside(v)),
                // An `L::Service` can only have what the `L` of a `&Builder<L>` has.
                _ if inside && !has_unnamed(xs[i].ty.strip()) && !is_lent_twice(&f.params[i]) => None,
                _ => Some(From::Same(v)),
            }
        };

        for &(into, from, inside) in &f.keeps {
            let (Ty::Ref(t) | Ty::RefMut(t)) = &xs[into].ty else { continue };
            let (holds, mutable) = (self.holds(t), matches!(xs[into].ty, Ty::RefMut(_)));

            if let (true, Some(into), Some(from)) = (holds, values[into], lent(from, inside)) {
                self.then(Act::Store { into, mutable, behind: false, from: vec![from] }, span);
            }
        }

        let stays_in_rust =
            |t: &RustTy| matches!(t, RustTy::Named(..) | RustTy::Iter(_) | RustTy::Impl(_) | RustTy::Fn(..));
        let has_items = !is_walked && !is_rust(e.ty.strip()) && !f.ret.any(&stays_in_rust);
        let texts = f.ret.any(&|t| matches!(t, RustTy::Kept(_)));
        let from = lends.iter().filter_map(|&(i, inside)| lent(i, inside));
        let from = from.map(|from| match from {
            From::Same(of) if has_items => From::Items { of, texts },
            from => from,
        });
        let from = from.collect();
        let inside: Vec<From> = f.lends_inside.iter().filter_map(|&(i, inside)| lent(i, inside)).collect();
        is_held.then(|| {
            let result = self.held(from, span);

            // What a `&View<'a>` leads to has a borrow too, which a copy of the `View` keeps.
            if !inside.is_empty() {
                let of = self.unnamed();
                let all = inside.into_iter().chain([From::Same(of)]).collect();
                self.then(Act::Hold { to: of, from: all }, span);
                self.then(Act::Borrow { to: result, place: Place::of(of), mutable: false, carries: true }, span);
            }

            result
        })
    }

    /// Read a place that stays as it is.
    fn read(&mut self, place: Place, ty: &Ty, span: &Span) -> Option<usize> {
        self.then(Act::Read(place.clone()), span);

        // A closure knows nothing of what such a borrow has, but what goes through it lasts longer.
        if matches!(ty, Ty::Ref(of) if is_pinned(self.program, of)) && place.local < self.first_own {
            let to = self.held(vec![], span);
            let place = place.then(Step::Deref(false));
            self.then(Act::Borrow { to, place, mutable: false, carries: true }, span);
            return Some(to);
        }

        self.holds(ty).then(|| self.load(place, span, Some(ty)))
    }
    /// Is it a variable with a function that can't be copied?
    fn is_moved_function(&self, e: &Expr) -> bool {
        matches!(&e.kind, Kind::Local(name) if self.names.get(name).is_some_and(|&l| self.locals[l].moves))
    }
    fn load(&mut self, place: Place, span: &Span, ty: Option<&Ty>) -> usize {
        let to = self.held(vec![], span);
        let is_beside = ty.is_some_and(|t| !has_behind(self.program, t));
        let beside = self.behind.get(&place.local).copied().filter(|_| is_beside);
        self.then(Act::Load { to, place, beside }, span);
        to
    }

    fn place(&mut self, e: &Expr) -> Place {
        match &e.kind {
            Kind::Local(name) => match self.names.get(name) {
                Some(&local) => Place::of(local),
                None => Place::of(self.held(vec![], &e.span)),
            },
            Kind::Field(b, name) => {
                if is_rust(b.ty.strip()) {
                    self.rust_fields.insert((b.ty.strip().clone(), name.clone()), e.ty.clone());
                }

                self.place(b).then(Step::Field(name.clone()))
            }
            Kind::Index(b, i) => {
                self.lasts = None;
                let place = self.place(b);

                if !self.made.contains(&std::ptr::from_ref(&**i)) {
                    self.index(&place, i, &b.span);
                }

                place.then(Step::Item(None))
            }
            Kind::Deref(b) => self.place(b).then(Step::Deref(matches!(b.ty, Ty::RefMut(_)))),
            _ => {
                let lasts = self.lasts;
                let value = self.value(e);
                let local = self.temporary(value, &e.ty, &e.span, lasts);
                self.locals[local].is_part = is_part(e);
                self.mark_rust_lent(local, e);
                Place::of(local)
            }
        }
    }

    /// Remembers a temporary that is a copy of text or a list that Rust lends from longer.
    fn mark_rust_lent(&mut self, local: usize, e: &Expr) {
        let is_lent = matches!(e.from_rust(), Some(RustTy::Ref(false, _)));
        self.locals[local].is_rust_lent = is_lent && matches!(e.ty, Ty::Str | Ty::Vector(_));
    }

    /// The index of an item in `place`, which has to stay as it is until then.
    fn index(&mut self, place: &Place, index: &Expr, span: &Span) {
        if is_simple(index) {
            self.value(index);
            return;
        }

        let lent = self.lend(place.clone(), span);
        self.value(index);
        self.lent_until_here(lent, LentTo::Index);
    }
    /// Lets nothing change this place until `lent_until_here`. Reading it is fine.
    fn lend(&mut self, place: Place, span: &Span) -> usize {
        let to = self.held(vec![], span);
        self.then(Act::Borrow { to, place, mutable: false, carries: false }, span);
        self.at
    }
    fn lent_until_here(&mut self, lent: usize, to: LentTo) {
        let Act::Borrow { to: holder, .. } = self.nodes[lent].act else { unreachable!() };
        let changes = |act: &Act| match act {
            Act::Move(_) | Act::Write(_) | Act::Change(_) => true,
            Act::Borrow { mutable, .. } => *mutable,
            _ => false,
        };

        if !self.nodes[lent + 1..].iter().any(|n| changes(&n.act)) {
            // It could only clash with an older `&mut`, and that only reads here.
            self.nodes[lent].act = Act::Nothing;
            return;
        }

        self.then(Act::Use(holder), &self.nodes[lent].span.clone());
        self.nodes[lent].lent = Some(Lent { to, until: self.at });
    }

    fn borrow(&mut self, p: &Expr, mutable: bool, lasts: Option<usize>, span: &Span) -> usize {
        self.lasts = lasts;
        let place = self.place(p);
        self.lasts = None;
        let to = self.held(vec![], span);
        let carries = self.holds(&p.ty) || is_part(p);
        self.then(Act::Borrow { to, place, mutable, carries }, span);
        self.nodes[self.at].is_lending = self.program.lending_stored.contains(p.ty.strip());
        self.nodes[self.at].can_copy = self.can_copy(p.ty.strip());
        to
    }

    fn use_all(&mut self, values: &[Option<usize>], span: &Span) {
        for value in values.iter().flatten() {
            self.then(Act::Use(*value), span);
        }
    }

    /// The parts of a new value, which holds what they hold.
    fn parts<'e>(&mut self, xs: impl Iterator<Item = &'e Expr>, e: &Expr, lasts: Option<usize>) -> Option<usize> {
        let mut values = Vec::new();

        for x in xs {
            self.keeps_mut_borrow |= is_mut_borrow(&x.ty);
            self.lasts = lasts;
            values.push(self.value(x));
        }

        self.lasts = None;
        let from = values.into_iter().flatten().map(From::Same).collect();
        // The parts of a tuple stay apart, and those of a type of the program don't.
        let is_one = self.uses(&e.ty) == Uses::All;
        self.holds(&e.ty).then(|| if is_one { self.made(from, &e.ty, &e.span) } else { self.held(from, &e.span) })
    }

    /// A future and the values that it takes along, which are gone when it is. So the
    /// function that it runs can't keep a borrow of one in something else.
    fn keeping(&mut self, values: &[(String, Expr)], work: &Expr, e: &Expr) -> Option<usize> {
        self.scope(false, |b| {
            let mut from = Vec::new();

            for (name, x) in values {
                b.keeps_mut_borrow |= is_mut_borrow(&x.ty);
                let value = b.value(x);
                let local = b.declare(name, &x.ty, &x.span);

                if let Kind::Move(of) = &x.kind {
                    if let Kind::Local(name) = &of.kind {
                        b.locals[local].name = source_name(name).map(String::from);
                    }
                }

                if let Some(value) = value {
                    b.then(Act::Hold { to: local, from: vec![From::Same(value)] }, &x.span);
                    from.push(From::Same(value));
                }
            }

            b.scope(true, |b| b.value(work));
            b.holds(&e.ty).then(|| b.made(from, &e.ty, &e.span))
        })
    }

    fn holes(&mut self, parts: &[Part], span: &Span) {
        for part in parts {
            if let Part::Hole(x, _) = part {
                self.scope(true, |b| {
                    let value = b.value(x);
                    b.use_all(&[value], span);
                });
            }
        }
    }

    // ------------------------------------------------------------- calls

    /// Arguments, in the order that `rust.rs` works them out.
    fn arguments(&mut self, name: &str, xs: &[Expr]) -> Vec<Option<usize>> {
        // `replace` has an order of its own: the new value comes before the place.
        let is_replace = name == "replace";

        if !is_early(xs) {
            let mut values = Vec::new();
            let split = self.program.fns.get(name).map_or(0, |f| f.split);
            let own = &xs[xs.len() - split..];
            let lent: Vec<usize> = own.iter().map(|x| self.lend_place(x)).collect();
            let mut borrows = Vec::new();

            for (i, x) in xs.iter().enumerate() {
                if i == xs.len() - split {
                    lent.iter().for_each(|&l| self.lent_until_here(l, LentTo::Call));
                }

                let first = self.nodes.len();
                self.given = is_closure(x).then(|| self.given_by(name, i, xs, &values));
                self.is_for_std = is_closure(x) && self.program.fns.get(name).is_none();
                self.is_for_one_call = is_closure(x) && is_called_once(name);
                let mut value = self.value(x);

                if is_closure(x) && self.is_kept(name, i) {
                    // It is gone after the statement, and what borrows it isn't.
                    let local = self.temporary(value, &x.ty, &x.span, None);
                    value = Some(self.borrow_local(local, &x.span));
                }

                values.push(value);

                if is_mut_borrow(&x.ty) {
                    let is_borrow = |i: &usize| matches!(self.nodes[*i].act, Act::Borrow { mutable: true, .. });
                    borrows.extend((first..self.nodes.len()).filter(is_borrow));
                }
            }

            // They are there until the last argument is worked out.
            for b in borrows {
                self.nodes[b].lent = Some(Lent { to: LentTo::Call, until: self.at });
            }

            return values;
        }

        let lent = self.lend_place(&xs[0]);
        let mut values = self.early_arguments(&xs[1..]);

        if is_replace || !is_mut_borrow(&xs[0].ty) {
            self.nodes[lent].act = Act::Nothing;
        } else {
            self.lent_until_here(lent, LentTo::Call);
        }

        values.insert(0, self.value(&xs[0]));
        values
    }
    /// Works out where a borrowed argument leads. It is borrowed only after the others, which
    /// can still read what is there: `xs.push xs.len`.
    fn lend_place(&mut self, x: &Expr) -> usize {
        let (Kind::RefMut(of) | Kind::Ref(of)) = &x.kind else { unreachable!("a borrow") };
        let place = self.place(of);
        self.made.extend(indices(of).into_iter().map(std::ptr::from_ref));
        self.lend(place, &x.span)
    }
    /// Does this function keep the parameter, or return a borrow of it?
    fn is_kept(&self, name: &str, i: usize) -> bool {
        let Some(f) = self.program.fns.get(name) else { return false };
        let returned = f.lending.returned.contains(&(i, false));
        returned || f.lending.kept.iter().any(|k| (k.from, k.inside) == (i, false))
    }
    /// Arguments that get a name of their own before the call.
    fn early_arguments(&mut self, xs: &[Expr]) -> Vec<Option<usize>> {
        let mut values = Vec::new();

        for x in xs {
            self.lasts = self.scope_of_names();
            let value = self.scope(true, |b| b.value(x));
            self.lasts = None;
            values.push(value);
        }

        values
    }

    /// What a call with these arguments gives to the closure `xs[i]`.
    fn given_by(&mut self, name: &str, i: usize, xs: &[Expr], values: &[Option<usize>]) -> Calls {
        let f = self.program.fns.get(name).filter(|f| f.lending.given.is_some());

        let mut all: Vec<From> = match f {
            // The type parameters can stand for borrows too.
            Some(f) if f.generics.is_empty() => vec![],
            _ => self.not_functions(xs, values).into_iter().map(|(x, v)| self.items_of(x, v)).collect(),
        };

        if let Some(f) = f {
            let given = f.lending.given.iter().flatten().filter(|g| g.0 == i);
            all.extend(given.filter_map(|&(_, from, inside)| lent(f, values, from, inside)));
        }

        let ends_early = match f {
            Some(f) => f.lending.brief.contains(&i),
            None => lends_briefly(name, &xs[0].ty, &xs[i].ty),
        };

        if ends_early {
            let brief = self.unnamed();
            self.locals[brief].is_brief = true;
            let act = Act::Borrow { to: brief, place: Place::of(brief), mutable: false, carries: false };
            self.then(act, &xs[i].span);
            all.push(From::Same(brief));
        }

        let with = match (name, values) {
            // It makes the borrow itself.
            ("steps.next", _) => vec![],
            ("items.fold" | "steps.scan", [Some(items), _]) => vec![all, vec![self.items_of(&xs[0], *items)]],
            _ => vec![all],
        };

        Calls { with, is_brief: ends_early || f.is_none() }
    }
    /// The borrows in the items of `x`: each one of a `&Vector<&String>` can last
    /// longer than the Vector.
    fn items_of(&self, x: &Expr, value: usize) -> From {
        let is_borrow = |t: &Ty| matches!(t, Ty::Ref(_) | Ty::RefMut(_));

        match (self.items.get(&value), &x.ty) {
            (Some(items), _) => From::Same(*items),
            (_, Ty::Ref(of) | Ty::RefMut(of)) => match &**of {
                Ty::Vector(t) | Ty::Option(t) if is_borrow(t) => From::Inside(value),
                Ty::Named(_, args) if args.iter().any(is_borrow) => From::Inside(value),
                _ => From::Same(value),
            },
            _ => From::Same(value),
        }
    }
    /// The same for a function that isn't written in the call itself.
    fn give_functions(&mut self, name: &str, xs: &[Expr], values: &[Option<usize>], span: &Span) {
        for (i, (x, value)) in xs.iter().zip(values).enumerate() {
            let (Ty::Fn(params, _), Some(to)) = (x.ty.strip(), *value) else { continue };

            if is_closure(x) && !is_early(xs) {
                // It had that when it was made.
                continue;
            }

            let Calls { with, is_brief } = self.given_by(name, i, xs, values);

            for (param, _) in params.iter().enumerate() {
                if let Some(from) = with.get(param).or(with.last()) {
                    self.then(Act::Give { to, param, from: from.clone(), is_brief }, span);
                }
            }
        }
    }

    fn call_value(&mut self, f: &Expr, xs: &[Expr], e: &Expr) -> Option<usize> {
        let span = &e.span;
        // `f (f 1)`: it borrows the function that it changes only after that.
        let is_late = is_late(f, xs);
        let early = is_late.then(|| self.early_arguments(xs));
        let is_future = matches!(e.ty, Ty::Future(_));
        let stored = matches!(f.ty.strip(), Ty::Stored(_));
        let kept_in = self.variable_in(f).filter(|&local| self.locals[local].keeps_arguments);

        let f = if stored {
            Some(self.borrow(f, self.program.changing_stored.contains(f.ty.strip()), None, &f.span))
        } else if is_future {
            Some(self.called(f))
        } else {
            self.value(f)
        };

        let values = early.unwrap_or_else(|| xs.iter().map(|x| self.value(x)).collect());
        self.use_all(&values, span);
        self.use_all(&[f], span);

        // A stored function can't keep an argument. What it gives holds borrows of those,
        // or of what it captures if there are none.
        if stored {
            let lent = |(x, v): (&Expr, &Option<usize>)| v.filter(|_| lends(self.program, &x.ty)).map(From::Same);
            let mut from: Vec<From> = xs.iter().zip(&values).filter_map(lent).collect();

            let is_own = !xs.iter().any(|x| lends(self.program, &x.ty));

            if is_own {
                from.extend(f.map(From::Inside));
            }

            return self.holds(&e.ty).then(|| {
                let value = self.made(from, &e.ty, span);
                self.as_stored(value, is_own, &e.ty, span)
            });
        }

        for (param, value) in values.iter().enumerate() {
            if let (Some(to), Some(value)) = (f, value) {
                let from = vec![From::Same(*value)];
                self.then(Act::Give { to, param, from, is_brief: false }, span);
            }
        }

        if let Some(function) = kept_in {
            for &from in values.iter().flatten() {
                self.then(Act::StoreAt { into: Place::of(function), from }, span);
            }
        }

        let mut same: Vec<From> = if is_future {
            // It runs later, with all that it is given.
            values.iter().flatten().map(|v| From::Same(*v)).collect()
        } else {
            let of = |(param, (x, value)): (usize, (&Expr, &Option<usize>))| match (*value, f) {
                _ if matches!(x.ty.strip(), Ty::Fn(..)) => None,
                (Some(value), Some(function)) => Some(From::Argument { function, param, value }),
                (value, _) => value.map(From::Same),
            };
            xs.iter().zip(&values).enumerate().filter_map(of).collect()
        };

        same.extend(f.map(From::Result));
        self.holds(&e.ty).then(|| self.made(same, &e.ty, span))
    }
    /// Its type has one lifetime for what it captures and for all borrows in what it gives, so a text
    /// of a `&Vector<&String>` lasts no longer than the others.
    fn as_stored(&mut self, value: usize, is_own: bool, ty: &Ty, span: &Span) -> usize {
        if is_own && self.leads_on(ty) {
            self.as_one(value, span);
        }

        value
    }
    /// Is there a borrow in it that leads to more borrows?
    fn leads_on(&self, ty: &Ty) -> bool {
        let is_it = matches!(ty, Ty::Ref(of) | Ty::RefMut(of) if self.holds(of));
        is_it || ty.inside().any(|of| self.leads_on(of))
    }
    /// What a stored function gives holds borrows of what it is called with, or, if there are none, of
    /// what it captures. So it also does where it is given to a function that calls it.
    fn of_stored(&self, f: &Expr, value: Option<usize>) -> Option<From> {
        // Whoever calls it gets a borrow of it as of any function.
        let mut stored = f;

        while let (Ty::Fn(..), Kind::Ref(of) | Kind::RefMut(of) | Kind::Deref(of) | Kind::Copy(of)) =
            (stored.ty.strip(), &stored.kind)
        {
            stored = of;
        }

        let Ty::Stored(of) = stored.ty.strip() else { return None };
        let Ty::Fn(params, ret) = &**of else { return None };
        let has_own = self.holds(ret) && !params.iter().any(|t| lends(self.program, t));
        value.filter(|_| has_own).map(From::Inside)
    }
    fn variable_in(&self, mut e: &Expr) -> Option<usize> {
        while let Kind::Copy(x) | Kind::Move(x) | Kind::Ref(x) = &e.kind {
            e = x;
        }

        let Kind::Local(name) = &e.kind else { return None };
        self.names.get(name).copied()
    }
    /// A borrow of the function that gives a future, which can need it as long as that.
    fn called(&mut self, f: &Expr) -> usize {
        let to = match &f.kind {
            Kind::RefMut(p) => self.borrow(p, true, None, &f.span),
            Kind::Copy(p) | Kind::Move(p) if self.is_moved_function(p) => {
                // The call is all that it is for.
                let value = self.value(f);
                let here = Some(self.scopes.len() - 1);
                let local = self.temporary(value, &f.ty, &f.span, here);
                self.borrow_local(local, &f.span)
            }
            Kind::Copy(p) | Kind::Move(p) => return self.called(p),
            _ => self.borrow(f, false, None, &f.span),
        };

        self.nodes[self.at].is_call = true;
        to
    }
    fn borrow_local(&mut self, local: usize, span: &Span) -> usize {
        let to = self.held(vec![], span);
        self.then(Act::Borrow { to, place: Place::of(local), mutable: false, carries: true }, span);
        to
    }

    /// The arguments that a result can hold borrows of.
    fn not_functions<'e>(&self, xs: &'e [Expr], values: &[Option<usize>]) -> Vec<(&'e Expr, usize)> {
        let all = xs.iter().zip(values).filter(|(x, _)| !matches!(x.ty.strip(), Ty::Fn(..)));
        all.filter_map(|(x, v)| Some((x, (*v)?))).collect()
    }

    fn call(&mut self, name: &str, xs: &[Expr], e: &Expr) -> Option<usize> {
        // The borrows in a guard would have to last exactly as long as these.
        if matches!(&e.ty, Ty::Named(n, of) if n == "Mutex" && self.holds(&of[0])) {
            self.errors.push(CheckError {
                help: Some("give it a value of its own, such as a copy made with `.clone`".into()),
                ..CheckError::new("move-out-of-borrow", &e.span, "a `Mutex` can't hold borrowed values")
            });
        }

        let f = self.program.fns.get(name);
        self.scope(false, |b| {
            let first = b.nodes.len();
            let values = b.arguments(name, xs);

            for (i, x) in xs.iter().enumerate().filter(|_| f.is_some_and(|f| f.written.is_some())) {
                if matches!(x.kind, Kind::Move(_)) {
                    let is_it = |n: &&mut Node| matches!(n.act, Act::Move(_)) && n.span == x.span;
                    let moved = b.nodes[first..].iter_mut().filter(is_it);
                    moved.for_each(|n| n.moved_to = Some(To::Call(name.into(), i)));
                }
            }

            b.use_all(&values, &e.span);
            b.give_functions(name, xs, &values, &e.span);
            b.called_in_threads(name, xs, &values);

            for &i in f.iter().flat_map(|f| &f.lending.together) {
                if let (Ty::RefMut(_), Some(value)) = (&xs[i].ty, values[i]) {
                    b.then(Act::Together(value), &xs[i].span);
                }
            }

            let given = b.not_functions(xs, &values);
            let is_generic = f.is_some_and(|f| !f.generics.is_empty());

            if !is_generic {
                let changed = xs.iter().filter_map(|x| if let Ty::RefMut(t) = &x.ty { Some(&**t) } else { None });
                b.changed.extend(changed.cloned());
            }

            let stored: Vec<Option<From>> = xs.iter().zip(&values).map(|(x, v)| b.of_stored(x, *v)).collect();
            let lent = |&(i, inside): &(usize, bool)| -> Option<Vec<From>> {
                let lent = lent(f?, &values, i, inside)?;
                Some([lent].into_iter().chain(stored[i].clone()).collect())
            };

            if let Some(f) = f.filter(|_| is_generic) {
                // `extend &mut more` keeps what is inside.
                let is_lent = |i: usize| matches!(f.params[i].1, Ty::RefMut(_) | Ty::Ref(_));
                b.store(xs, &values, is_lent, &e.span);
            }

            if (0..xs.len()).any(|i| matches!(xs[i].ty.strip(), Ty::Fn(..)) && b.is_kept(name, i)) {
                // What keeps a function can call it later.
                for node in &mut b.nodes[first..] {
                    let Act::Borrow { place, .. } = &node.act else { continue };
                    node.is_for_later |= matches!(b.locals[place.local].ty.strip(), Ty::Fn(..));
                }
            }

            for k in f.iter().flat_map(|f| &f.lending.kept) {
                let from = match values[k.from].filter(|_| k.from == k.into && !k.behind) {
                    Some(value) => Some(vec![From::Behind(value)]),
                    None => lent(&(k.from, k.inside)),
                };

                if let (Some(into), Some(from)) = (values[k.into], from) {
                    let is_borrowed = matches!(xs[k.into].ty, Ty::RefMut(_));
                    let has_channel = has_channel(b.program, &xs[k.into].ty);
                    let (mutable, behind) = (is_borrowed || k.behind && !has_channel, is_borrowed && k.behind);
                    b.then(Act::Store { into, mutable, behind, from }, &e.span);
                }
            }

            if !b.holds(&e.ty) {
                return None;
            }

            let from: Vec<From> = match f.map(|f| &f.lending.returned) {
                _ if matches!(e.ty, Ty::Future(_)) && f.is_some_and(|f| f.is_async) => {
                    values.iter().flatten().map(|v| From::Same(*v)).collect()
                }
                // A function that calls itself is asked before it is known.
                Some(returned) if !returned.is_empty() || f.is_some_and(|f| f.lending.given.is_some()) => {
                    returned.iter().filter_map(lent).flatten().collect()
                }
                _ if is_generic => given.iter().map(|(x, v)| inside(x, *v)).collect(),
                _ => given.iter().map(|(_, v)| From::Same(*v)).collect(),
            };

            for node in &mut b.nodes[first..] {
                node.is_for_later |= matches!(node.act, Act::Borrow { to, .. } if from.contains(&From::Same(to)));
            }

            b.mark_parts(first, name, xs, e);

            let is_of_stored = stored.iter().flatten().any(|of| from.contains(of));
            let value = if is_generic { b.held(from, &e.span) } else { b.made(from, &e.ty, &e.span) };
            Some(b.as_stored(value, is_of_stored, &e.ty, &e.span))
        })
    }

    fn std(&mut self, name: &str, xs: &[Expr], e: &Expr) -> Option<usize> {
        if let ("print" | "eprint", Kind::Ref(x)) = (name, &xs.first().map_or(&Kind::Unit, |x| &x.kind)) {
            if let Kind::Format(parts) = &x.kind {
                self.holes(parts, &e.span);
                return None;
            }
        }

        let is_statement = matches!(name, "print" | "eprint" | "assert");
        let is_step = name.starts_with("steps.")
            || matches!(name, "items.copied" | "items.borrowed" | "items.owned" | "lazy.kept");
        self.scope_as(Scope { locals: Vec::new(), is_statement, is_std: !is_step }, |b| {
            let first = b.nodes.len();
            let values = b.arguments(name, xs);
            let is_of_part = |x: &Expr| matches!(&x.kind, Kind::Ref(p) if is_part(p));

            if name == "clone" && !is_of_part(&xs[0]) {
                let borrow = b.nodes[first..].iter_mut().rfind(|n| matches!(n.act, Act::Borrow { .. }));
                borrow.into_iter().for_each(|n| n.clone_until = Some(e.span.end));
            }

            // The function that was there leaves the place, and its futures don't need that one.
            if name == "replace" {
                let is_place = |n: &&mut Node| matches!(n.act, Act::Borrow { to, .. } if Some(to) == values[0]);
                b.nodes[first..].iter_mut().filter(is_place).for_each(|n| n.is_lending = false);
            }

            if is_on_all_cores(name) {
                b.sorts_on_threads(name, xs);
            }

            b.use_all(&values, &e.span);
            b.give_functions(name, xs, &values, &e.span);
            let lent = b.given_back(name, xs, &values);
            let given = b.not_functions(xs, &values);

            if matches!(name, "vector.insert" | "vector.append" | "replace") {
                b.store(xs, &values, |_| name == "vector.append", &e.span);
            }

            if name.starts_with("tasks.") {
                b.store(xs, &values, |_| false, &e.span);
            }

            if let ("steps.next", [walk, Expr { kind: Kind::Closure { body, .. }, .. }]) = (name, xs) {
                b.check_items(&walk.ty, body, &e.span);
            }

            // To copy the one item that `people.first` gives is less than to copy the list.
            let is_one = matches!(e.ty, Ty::Option(_)) && (name.starts_with("items.") || name.starts_with("option."));

            if is_step || is_one || name == "items.collect" {
                b.mark_items(first, xs, e);
            }

            // Nothing can be written before this step of `pairs.unzip`.
            if name == "items.unzip" {
                let is_inside = |f: &Fix| f.edits[0].span.end == e.span.end;
                b.nodes[first..].iter_mut().for_each(|n| n.copy = n.copy.take().filter(|f| !is_inside(f)));
            }

            // What a `fun` gives that is written here is new, and `lent` has what it holds.
            let is_new = matches!(name, "steps.map" | "steps.filter_map" | "steps.flat_map" | "option.map")
                && xs.iter().any(is_closure);

            // The steps of a chain keep all they use until the last one.
            if is_step {
                let from = values.iter().flatten().map(|v| From::Same(*v)).chain(lent.clone()).collect();
                let steps = b.held(from, &e.span);
                let of = match name {
                    _ if is_new => &[],
                    // An item of `scan` can be its start.
                    "steps.chain" | "steps.scan" => &given[..],
                    _ if name.starts_with("steps.zip") => &given[..],
                    _ => &given[..given.len().min(1)],
                };
                let item_of = |x: &Expr, v: usize| match name {
                    // Each is a value of its own, which holds what the one in the list does.
                    "items.copied" => inside(x, v),
                    _ => b.items_of(x, v),
                };
                let items = of.iter().map(|(x, v)| item_of(x, *v)).chain(lent).collect();
                let items = b.held(items, &e.span);
                b.items.insert(steps, items);
                return Some(steps);
            }

            // The characters are copied if a borrow of the text is in the way.
            if !b.holds(&e.ty) && !is_part(e) {
                return None;
            }

            b.mark_parts(first, name, xs, e);

            if name.starts_with("string.each_") {
                // The loop needs the text and what it looks for, and a part only the text.
                let all = b.held(given.iter().map(|(_, v)| From::Same(*v)).collect(), &e.span);
                let parts = b.held(vec![From::Same(given[0].1)], &e.span);
                b.items.insert(all, parts);
                return Some(all);
            }

            let lends = is_part(e) || matches!(name, "map.keys" | "map.values" | "option.lent" | "string.part_of");
            // `unwrap_or` can give back its default as it is.
            let is_same = |x: &Expr| lends || x.ty == e.ty;
            let given = if is_new { &[] } else { &given[..] };
            let from = given.iter().map(|(x, v)| match b.items.get(v) {
                Some(items) => From::Same(*items),
                None if is_same(x) => From::Same(*v),
                None => inside(x, *v),
            });
            let from = from.chain(lent).collect();
            let is_made = xs.iter().any(|x| matches!(x.ty.strip(), Ty::Fn(..)));
            Some(if is_made { b.made(from, &e.ty, &e.span) } else { b.held(from, &e.span) })
        })
    }

    fn copy_after(&self, e: &Expr, copy: &str) -> Option<Fix> {
        let fix = Fix::after(&e.span, copy)?;
        let is_inside = |s: &Span| s.start <= e.span.start && e.span.end <= s.end;
        let is_typed = self.program.typed_borrows.iter().any(is_inside);
        Some(Fix { applies: if is_typed { Applies::Maybe } else { fix.applies }, ..fix })
    }

    /// Remembers how to copy what a chain lends.
    fn mark_items(&mut self, first: usize, xs: &[Expr], e: &Expr) {
        let of = &xs[0].span;
        let is_piped = e.span.start >= of.end;
        let is_step = e.span.start == of.start && e.span.end > of.end || e.span == *of || is_piped;
        let is_enough = is_step && !self.still_lends(&e.ty);
        let copy = copier(&e.ty).and_then(|copy| self.copy_after(e, &copy)).filter(|_| is_enough);

        for node in &mut self.nodes[first..] {
            if matches!(node.act, Act::Borrow { .. }) && of.start <= node.span.start && node.span.end <= of.end {
                node.copy = copy.clone();
            }
        }
    }

    /// Remembers what the borrows of a text in the first argument are for. The last call of
    /// `text.trim.words` says it best.
    fn mark_parts(&mut self, first: usize, name: &str, xs: &[Expr], e: &Expr) {
        let Some(of) = xs.first() else { return };
        let is_new = gives_parts(name);

        let kind = match &e.ty {
            _ if name == "string_bytes" => PartKind::Bytes,
            _ if name.starts_with("string.each_") => PartKind::Loop,
            Ty::Ref(t) if **t == Ty::Str => PartKind::One,
            Ty::Vector(t) if **t == Ty::Str.by_ref() => PartKind::List,
            Ty::Option(t) if **t == Ty::Str.by_ref() => PartKind::Option,
            t if has_text_borrow(t) => PartKind::Other,
            _ => return,
        };
        let copy = match kind {
            PartKind::One => self.copy_after(e, if has_no_arguments(e) { ".clone" } else { " |> .clone" }),
            _ => copier(&e.ty).and_then(|copy| self.copy_after(e, &copy)),
        };

        for node in &mut self.nodes[first..] {
            let is_there = of.span.start <= node.span.start && node.span.end <= of.span.end;

            if is_there && matches!(node.act, Act::Borrow { .. }) && (is_new || node.part.is_some()) {
                // In `text.words |> .to_set` the words can be copied, but not a Set with them.
                let copy = copy.clone().or(node.part.take().and_then(|p| p.copy));
                node.part = Some(TextPart { kind, span: e.span.clone(), copy, is_field: false });
            }
        }
    }

    /// What the library gets from the functions in `xs`.
    fn given_back(&mut self, name: &str, xs: &[Expr], values: &[Option<usize>]) -> Vec<From> {
        let mut all = Vec::new();

        for (x, value) in xs.iter().zip(values) {
            let (Ty::Fn(_, ret), Some(mut value)) = (x.ty.strip(), *value) else { continue };

            if !self.holds(ret) {
                continue;
            }

            let mut is_changing = matches!(x.ty, Ty::RefMut(_));

            if matches!(x.kind, Kind::Closure { .. }) {
                // The library takes it, and drops it when it is done.
                is_changing |= self.bodies.last().is_some_and(|b| b.captures.iter().any(|c| c.how == How::Change));
                let here = self.scopes.iter().rposition(|s| s.is_std || s.is_statement);
                let local = self.temporary(Some(value), &x.ty, &x.span, here);
                value = self.borrow_local(local, &x.span);
            }

            if is_changing && !is_called_once(name) {
                self.then(Act::Together(value), &x.span);
            }

            all.push(From::Result(value));
        }

        all
    }

    /// A step can keep an item while it asks for the next one.
    fn check_items(&mut self, of: &Ty, next: &Expr, span: &Span) {
        let Kind::Call(next, _) = &next.kind else { return };

        if self.program.fns.get(next).is_some_and(|f| f.lending.returned.contains(&(0, false))) {
            let message = format!("the items of a `{of}` are borrowed from it only until the next one");
            self.errors.push(CheckError {
                help: Some("use a loop, which is done with an item before it asks for the next".into()),
                ..CheckError::new("borrow-outlives-value", span, message)
            });
        }
    }

    /// The first argument can keep the others: `names.push name`.
    fn store(&mut self, xs: &[Expr], values: &[Option<usize>], is_lent: impl Fn(usize) -> bool, span: &Span) {
        let (Some(Expr { ty: Ty::RefMut(t), .. }), Some(Some(into))) = (xs.first(), values.first()) else { return };

        if !self.holds(t) {
            return;
        }

        let kept =
            |(i, v): (usize, &Option<usize>)| v.map(|v| if is_lent(i) { From::Inside(v) } else { From::Same(v) });
        let from: Vec<From> = values.iter().enumerate().skip(1).filter_map(kept).collect();

        if !from.is_empty() {
            self.then(Act::Store { into: *into, mutable: true, behind: false, from }, span);
        }
    }

    // ------------------------------------------------------------- closures

    /// A closure borrows, or takes, what its body uses from outside. The body
    /// of a `Task.scope` runs only `once`.
    fn closure(&mut self, params: &[(String, Ty)], body: &Expr, moves: bool, once: bool, span: &Span) -> usize {
        let is_brief = self.given.as_ref().is_some_and(|g| g.is_brief);
        let given = self.given.take().map(|g| g.with);
        let is_for_std = std::mem::take(&mut self.is_for_std);
        let is_for_one_call = std::mem::take(&mut self.is_for_one_call);
        let is_kept_by_rust = std::mem::take(&mut self.is_kept_by_rust);
        let is_for_rust = std::mem::take(&mut self.is_for_rust);
        let first = self.locals.len();
        let outer_first = std::mem::replace(&mut self.first_own, first);
        let at = self.at;
        let nodes = std::mem::take(&mut self.nodes);
        let scopes = std::mem::take(&mut self.scopes);
        let loops = std::mem::take(&mut self.loops);
        let inline = self.inline.take();
        let lasting = std::mem::take(&mut self.lasting);
        let is_async = std::mem::replace(&mut self.is_async, once);
        let around = self.origins.len();
        let origins = self.body(params, body);
        // Those of the function itself stay: a closure numbers its parameters anew.
        self.origins.truncate(around);
        let locals = first..self.locals.len();
        self.is_async = is_async;
        self.first_own = outer_first;
        let inner = std::mem::replace(&mut self.nodes, nodes);
        self.scopes = scopes;
        self.loops = loops;
        self.inline = inline;
        self.lasting = lasting;
        self.at = at;

        let to = self.held(vec![], span);
        let mut captures = captures(&inner, first, moves);
        let is_changing = captures.iter().any(|c| c.how == How::Change);
        let is_used_up = captures.iter().any(|c| c.how == How::Take);

        for c in &mut captures {
            if self.spawns(&self.locals[c.place.local].ty) {
                // What it spawns could borrow from the function itself.
                let message = "a `fun` or an inner scope can't use the tasks of the scope around it";
                self.errors.push(CheckError {
                    help: Some("spawn them in a loop, or in the scope itself".into()),
                    ..CheckError::new("unsupported", &c.span, message)
                });
            }

            let ty = self.type_of(&c.place);
            let is_function = c.place.path.is_empty() && self.locals[c.place.local].moves;

            // A field that it changes is its own too: nobody else sees what it has then.
            let is_changed_field = c.how == How::Change && !c.place.path.is_empty();

            if moves && (is_function || is_changed_field || ty.as_ref().is_some_and(|t| self.is_moved(t))) {
                c.how = How::Take;
            }

            c.is_own = moves || c.how == How::Take;
            c.is_short = match once {
                true => c.is_own && !matches!(ty, Some(Ty::RefMut(_))),
                false => c.is_own || c.how == How::Change,
            };
        }

        if is_kept_by_rust {
            captures.iter().for_each(|c| self.kept_by_rust(c, moves));
        }

        // It can have parentheses: `(.split_once "=")`.
        let is_short = body.span.start <= span.start + 1;
        let to_move = Some(&captures).filter(|_| !moves && !is_short).and_then(|c| self.to_move(c, span));

        for c in captures.iter().filter(|c| !c.is_own) {
            let (place, mutable, carries) = (c.place.clone(), c.how == How::Change, self.locals[c.place.local].holds);
            self.then(Act::Borrow { to, place, mutable, carries }, &c.span);
            self.nodes[self.at].is_capture = true;
            self.nodes[self.at].to_move = to_move.clone();
        }

        let gives = !once && self.holds(&body.ty);
        let result = gives.then(|| self.held(vec![], span));

        if let Some(result) = result {
            let has_borrows = params.iter().any(|(_, t)| self.holds(t));
            self.gives_outside |= has_borrows && captures.iter().any(|c| self.locals[c.place.local].holds);
            let env = self.own_values();

            // One call uses what the closure changes only once.
            for c in captures.iter_mut().filter(|c| !c.is_own) {
                c.is_short &= !is_for_one_call && !self.is_given_function(c.place.local);
            }

            let changes = captures.iter().find(|c| c.how == How::Change).map(|c| (c.place.clone(), c.span.clone()));
            let gives_future = matches!(&body.ty, Ty::Future(t) if !self.holds(t));
            self.locals[result].closure = Some(Closure { span: span.clone(), env, gives_future, changes });
            self.locals[result].result_of = Some(first);
            self.locals[result].is_brief = is_brief && !is_for_std && has_borrows;
            self.then(Act::Borrow { to, place: Place::of(result), mutable: false, carries: true }, span);
        }

        self.locals[to].stays = captures.iter().find_map(|c| self.stays(&c.place));

        let how = captures.iter().map(|c| c.how).fold(How::Look, |a, b| if b > a { b } else { a });
        // What it takes along when it is made is its own: it can still change that, or give it away.
        let how = match how {
            How::Take if is_used_up => How::Take,
            How::Take if moves && is_changing => How::Change,
            How::Take if moves => How::Look,
            how => how,
        };
        let is_exact = params.iter().any(|(_, t)| match t {
            Ty::RefMut(of) => self.holds(of),
            t => is_exact(self.program, t),
        });
        let of = |number, name: &str| {
            let origins = origins.iter().filter(|o| o.1 == number).map(|o| (o.0, o.2)).collect();
            Given { number, name: name.into(), first, result, is_exact, how, origins }
        };
        let own = self.given_params(params, given, to, of, span);

        // A crate can say that it calls the closure with exactly this value.
        for &(origin, number, at) in origins.iter().filter(|_| !is_for_rust) {
            if let Some(&holder) = own.get(&self.names[&params[number].0]) {
                self.locals[holder].leads_to.push((origin, at));
            }
        }

        self.store_captured(&inner, first, &captures, &own, result, span);

        for c in captures.iter().filter(|c| c.is_own) {
            let place = c.place.clone();

            if self.locals[place.local].holds {
                self.then(Act::Load { to, place: place.clone(), beside: None }, &c.span);
            }

            if c.how != How::Take {
                self.then(Act::Read(place), &c.span);
            } else if self.lasting.contains(&place.local) {
                // The caller still has what the parameter leads to.
                let from = self.load(place.clone(), &c.span, None);
                self.then(Act::Move(place.clone()), &c.span);
                self.then(Act::StoreAt { into: place, from }, &c.span);
            } else {
                self.then(Act::Move(place), &c.span);
                self.nodes[self.at].is_capture = true;
            }
        }

        self.bodies.push(Body { nodes: inner, locals, captures, is_closure: true, is_short });
        to
    }

    /// What can't threads share of this place, which a function uses?
    fn stays(&self, place: &Place) -> Option<Stays> {
        let ty = self.type_within(place);

        if matches!(ty.strip(), Ty::Fn(..)) && is_whole(place) {
            return self.stays_in(place.local);
        }

        let name = self.locals[place.local].name.clone();
        threads::stays(self.program, &ty, Need::Sync).map(|_| Stays { name, ty })
    }
    /// The same for a function that this variable has, or a borrow of one.
    fn stays_in(&self, function: usize) -> Option<Stays> {
        let (mut seen, mut left) = (HashSet::new(), vec![function]);

        while let Some(local) = left.pop() {
            if let Some(stays) = &self.locals[local].stays {
                return Some(stays.clone());
            }
            if !seen.insert(local) {
                continue;
            }

            for node in &self.nodes {
                match &node.act {
                    Act::Hold { to, from } if *to == local => {
                        left.extend(from.iter().filter_map(|f| if let From::Same(of) = f { Some(*of) } else { None }));
                    }
                    Act::Borrow { to, place, .. } | Act::Load { to, place, .. } if *to == local => {
                        left.extend(Some(place.local).filter(|_| is_whole(place)));
                    }
                    _ => {}
                }
            }
        }

        None
    }
    /// The function `name` may let other threads call those that it gets.
    fn called_in_threads(&mut self, name: &str, xs: &[Expr], values: &[Option<usize>]) {
        for (i, x) in xs.iter().enumerate().filter(|(_, x)| matches!(x.ty.strip(), Ty::Fn(..))) {
            let Some(stays) = values[i].and_then(|value| self.stays_in(value)) else { continue };
            let errors = self.errors.len();
            self.goes_to_threads(stays.name.as_deref(), &stays.ty, Need::Sync, Threads::OfCalled, &x.span);
            let found = self.errors.drain(errors..).map(|e| (name.to_string(), i, e));
            self.errors_in_threads.extend(found);
        }
    }

    /// How can a closure that only reads these take them along?
    fn to_move(&self, captures: &[Capture], span: &Span) -> Option<ToMove> {
        let mut gone = Vec::new();

        for Capture { how, place, .. } in captures {
            let local = place.local;
            let is_moved = self.locals[local].moves && place.path.is_empty() || self.is_moved(&self.type_of(place)?);
            let is_behind = place.path.iter().any(|s| matches!(s, Step::Deref(_)));

            if *how == How::Change || is_behind || is_moved && !place.path.is_empty() || self.lasting.contains(&local) {
                return None;
            }

            gone.extend(Some(local).filter(|_| is_moved));
        }

        Some(ToMove { fix: Fix::insert(Applies::Maybe, span.start, "move ")?, gone })
    }

    /// Is it a parameter with a function that changes something? What that gives is only
    /// known where the function around it is called.
    fn is_given_function(&self, local: usize) -> bool {
        let function = &self.locals[local].function;
        function.changes.is_none() && !function.calls.is_empty()
    }

    /// For each parameter of a closure that can hold borrows, what holds those
    /// that it is called with.
    fn given_params(
        &mut self,
        params: &[(String, Ty)],
        given: Option<Vec<Vec<From>>>,
        closure: usize,
        of: impl Fn(usize, &str) -> Given,
        span: &Span,
    ) -> HashMap<usize, usize> {
        let mut all = HashMap::new();

        for (i, (name, ty)) in params.iter().enumerate() {
            if !self.holds(ty) {
                continue;
            }

            let holder = match &given {
                Some(given) => self.held(given.get(i).or(given.last()).cloned().unwrap_or_default(), span),
                None => {
                    // Whoever has a borrow of this has what comes in later.
                    let holder = self.held(vec![], span);
                    self.locals[holder].given = Some(of(i, name));

                    for to in [holder, closure] {
                        let place = Place::of(holder);
                        self.then(Act::Borrow { to, place, mutable: false, carries: true }, span);
                    }

                    holder
                }
            };

            all.insert(self.names[name], holder);
        }

        all
    }

    /// Stands for what a closure owns or changes. See `Local::is_env`.
    fn own_values(&mut self) -> usize {
        let env = self.unnamed();
        self.locals[env].is_env = true;
        env
    }
    /// What the body stores in variables from outside, they can hold as soon as
    /// the closure is made: nobody knows when it runs, or how often. So its
    /// steps come here too, without those that only the closure's own checks
    /// need. `params` says what holds the borrows that each parameter gets, and
    /// `result` those that the closure gives.
    fn store_captured(
        &mut self,
        inner: &[Node],
        first: usize,
        captures: &[Capture],
        params: &HashMap<usize, usize>,
        result: Option<usize>,
        span: &Span,
    ) {
        let stores = |act: &Act| match act {
            Act::Store { .. } | Act::StoreAt { .. } | Act::Give { .. } => true,
            Act::Return(_) => result.is_some(),
            // Only here is it known what a function from outside can give.
            Act::Stored { .. } => true,
            _ => false,
        };

        if !inner.iter().any(|n| stores(&n.act)) {
            return;
        }

        self.then(Act::Nothing, span);
        let start = self.at;
        let end = self.add(Act::Nothing, span);
        let offset = self.nodes.len();
        let env = result.and_then(|r| self.locals[r].closure.as_ref()).map(|c| c.env);
        // A closure in it can lend what this one owns, also if this one lends nothing.
        let has_closures = self.locals[first..].iter().any(|l| l.given.is_some());
        let env = env.or_else(|| has_closures.then(|| self.own_values()));
        let mut lent = Vec::new();

        for (i, node) in inner.iter().enumerate() {
            let mut next: Vec<usize> = node.next.iter().map(|n| n + offset).collect();

            if stores(&node.act) {
                next.push(end);
            }

            let act = match &node.act {
                Act::Borrow { to, place, mutable, .. } if place.local < first => {
                    if let (Some(env), Some(c)) = (env, short_capture(place, captures)) {
                        let (place, mutable) = (Place::of(env), !c.is_own);
                        lent.push((offset + i, Act::Borrow { to: *to, place, mutable, carries: false }));
                    }

                    captured_borrow(*to, place, *mutable, captures).unwrap_or(node.act.clone())
                }
                Act::Hold { to, from } if from.is_empty() && params.contains_key(to) => {
                    Act::Hold { to: *to, from: vec![From::Same(params[to])] }
                }
                Act::Write(p) if p.local < first => Act::Nothing,
                Act::Return(from) if result.is_some() => Act::StoreAt { into: Place::of(result.unwrap()), from: *from },
                Act::Read(_)
                | Act::Move(_)
                | Act::Change(_)
                | Act::Use(_)
                | Act::Wait(_)
                | Act::Leave(_)
                | Act::Return(_) => Act::Nothing,
                act => act.clone(),
            };

            let (span, is_call, is_lending) = (node.span.clone(), node.is_call, node.is_lending);
            let (is_for_later, part, copy) = (node.is_for_later, node.part.clone(), node.copy.clone());
            self.nodes.push(Node {
                can_copy: true,
                to_move: None,
                moved_to: None,
                clone_until: None,
                is_inside: true,
                is_call,
                is_lending,
                is_capture: false,
                is_for_later,
                lent: None,
                part,
                copy,
                act,
                span,
                next,
            });
        }

        for (at, act) in lent {
            let more = self.add(act, &self.nodes[at].span.clone());
            self.nodes[more].is_inside = true;
            self.nodes[more].next = std::mem::replace(&mut self.nodes[at].next, vec![more]);
        }

        self.nodes[start].next.extend([offset, end]);
        self.nodes[end].next.push(start);
        self.at = end;
    }

    // ------------------------------------------------------------- branches

    /// What holds the result of a branch, whichever is taken.
    fn result(&mut self, ty: &Ty) -> Option<usize> {
        self.holds(ty).then(|| self.unnamed())
    }
    fn hold_result(&mut self, result: Option<usize>, value: Option<usize>, span: &Span) {
        if let (Some(to), Some(value)) = (result, value) {
            self.then(Act::Hold { to, from: vec![From::Same(value)] }, span);
        }
    }
    fn join(&mut self, ends: &[usize]) {
        let node = self.add(Act::Nothing, &(0..0));

        for &end in ends {
            self.nodes[end].next.push(node);
        }

        self.at = node;
    }

    /// The value of a `match` or a `let` with a pattern, in a place of its own.
    fn subject(&mut self, e: &Expr) -> Place {
        self.lasts = self.scope_of_names();
        let value = self.scope(true, |b| b.value(e));
        self.lasts = None;
        let local = self.temporary(value, &e.ty, &e.span, self.scope_of_names());
        self.mark_rust_lent(local, e);
        Place::of(local)
    }

    /// A name for all of the subject has it now. After any other pattern, what is left of it
    /// still has its `drop`.
    fn leave_subject(&mut self, on: Place, pat: &Pat, span: &Span) {
        if matches!(pat, Pat::Bind(_, _, false)) && self.locals[on.local].has_drop {
            self.then(Act::Move(on), span);
        }
    }

    fn arms(&mut self, subject: &Expr, arms: &[Arm], e: &Expr, lasts: Option<usize>) -> Option<usize> {
        let on = match &subject.kind {
            Kind::Std(IN_ORDER, xs) => {
                let value = self.parts(xs.iter(), subject, lasts);
                Place::of(self.temporary(value, &subject.ty, &subject.span, lasts))
            }
            _ => self.subject(subject),
        };
        let result = self.result(&e.ty);
        let mut ends = Vec::new();

        for arm in arms {
            self.then(Act::Use(on.local), &subject.span);
            let test = self.at;
            let mut otherwise = vec![test];
            self.scope(false, |b| {
                if let Some((pat, guard)) = &arm.guard {
                    b.scope(false, |b| {
                        b.bind_borrowed(pat, on.clone(), &subject.ty, &guard.span);
                        b.tail(guard);
                    });
                    otherwise.push(b.at);
                }

                b.bind(&arm.pat, on.clone(), &subject.ty, &arm.body.span);
                b.leave_subject(on.clone(), &arm.pat, &subject.span);
                b.lasts = lasts;
                let value = b.tail(&arm.body);
                b.lasts = None;
                b.hold_result(result, value, &arm.body.span);
            });
            ends.push(self.at);
            self.join(&otherwise);
        }

        self.join(&ends);
        result
    }

    // ------------------------------------------------------------- patterns

    fn bind(&mut self, pat: &Pat, value: Place, ty: &Ty, span: &Span) {
        if matches!(pat, Pat::Bind(_, _, false)) {
            return self.bind_part(pat, value, None, span);
        }

        let (value, seen) = through(value, ty, None);
        self.bind_part(pat, value, seen, span);
    }
    fn bind_borrowed(&mut self, pat: &Pat, value: Place, ty: &Ty, span: &Span) {
        let (value, seen) = through(value, ty, Some(false));
        self.bind_part(pat, value, seen.map(|_| false), span);
    }

    /// `seen` says if the part is behind a reference, and if that is a `&mut`.
    fn bind_part(&mut self, pat: &Pat, place: Place, seen: Option<bool>, span: &Span) {
        match pat {
            Pat::Wild | Pat::Bool(_) | Pat::Int(_) | Pat::Char(_) | Pat::Range(..) | Pat::Str(_) => {}
            Pat::Rust(t, p) => {
                // Only a name for a part of an owned value gets the part itself.
                let is_lent = seen.is_some() || !matches!(**p, Pat::Bind(..));
                let part = self.part_of_rust(t, place, is_lent, span);
                self.bind_part(p, Place::of(part), None, span);
            }
            Pat::Bind(name, ty, copy) => {
                let from_rust = place.path.is_empty() && self.locals[place.local].is_rust_lent;
                let held = match seen {
                    Some(mutable) if !copy => {
                        let to = self.held(vec![], span);
                        let carries = matches!(ty, Ty::Ref(t) | Ty::RefMut(t) if self.holds(t));
                        self.then(Act::Borrow { to, place, mutable, carries }, span);
                        Some(to)
                    }
                    _ => self.holds(ty).then(|| self.load(place, span, Some(ty))),
                };

                let local = match self.in_all.get(name) {
                    Some(&local) => local,
                    None => self.declare(name, ty, span),
                };
                self.locals[local].is_rust_lent |= from_rust;
                self.hold_result(Some(local), held, span);
            }
            Pat::Deref(mutable, p) => self.bind_part(p, place.then(Step::Deref(*mutable)), Some(*mutable), span),
            Pat::As(p, b) => {
                self.bind_part(p, place.clone(), seen, span);
                self.bind_part(b, place, seen, span);
            }
            Pat::Or(ps) => {
                for (name, ty) in ps[0].names() {
                    if !self.in_all.contains_key(name) {
                        let local = self.declare(name, ty, span);
                        self.in_all.insert(name.clone(), local);
                    }
                }

                let start = self.at;
                let mut ends = Vec::new();

                for p in ps {
                    self.at = start;
                    self.bind_part(p, place.clone(), seen, span);
                    ends.push(self.at);
                }

                self.join(&ends);
            }
            Pat::Tuple(_, ps) => {
                for (i, p) in ps.iter().enumerate() {
                    self.bind_part(p, place.clone().then(Step::Field(i.to_string())), seen, span);
                }
            }
            Pat::Struct(_, fields) => {
                for (field, p) in fields {
                    self.bind_part(p, place.clone().then(Step::Field(field.name.clone())), seen, span);
                }
            }
            Pat::Variant(_, variant, ps) => {
                for (i, p) in ps.iter().enumerate() {
                    let step = Step::Field(format!("{}.{i}", variant.name));
                    self.bind_part(p, place.clone().then(step), seen, span);
                }
            }
            Pat::Slice { before, rest, after, .. } => {
                let pattern = self.locals.len();

                for (i, p) in before.iter().chain(after).enumerate() {
                    self.bind_part(p, place.clone().then(Step::Item(Some((pattern, i)))), seen, span);
                }

                if let Some(rest) = rest {
                    self.bind_part(rest, place, seen, span);
                }
            }
        }
    }

    /// What a part of a Rust value holds: the borrows in it, or one of the part itself.
    fn part_of_rust(&mut self, t: &RustTy, place: Place, is_lent: bool, span: &Span) -> usize {
        let mutable = match t {
            RustTy::Ref(mutable, of) if is_lent && !of.holds_borrow() => *mutable,
            _ => return self.load(place, span, None),
        };

        let to = self.held(vec![], span);
        self.then(Act::Borrow { to, place, mutable, carries: false }, span);
        to
    }

    /// Does this `move fun` take something along whose end can use what it borrows? That ends with
    /// the function.
    fn takes_a_drop(&self, fun: &Expr) -> bool {
        match &fun.kind {
            Kind::Block(_, Some(fun)) => self.takes_a_drop(fun),
            Kind::Closure { body, moves: true, .. } => self.names_a_drop(body),
            _ => false,
        }
    }
    fn names_a_drop(&self, x: &Expr) -> bool {
        if let Kind::Local(name) = &x.kind {
            return self.names.get(name).is_some_and(|&local| self.locals[local].has_drop);
        }

        let mut is_named = false;
        x.parts_ref(&mut |part| is_named |= self.names_a_drop(part));
        is_named
    }

    // ------------------------------------------------------------- statements

    fn stmt(&mut self, s: &Stmt) {
        match s {
            Stmt::Let { pat, value, else_ } => {
                self.keeps_mut_borrow |= is_mut_borrow(&value.ty);
                let first = self.nodes.len();
                let on = self.subject(value);

                if let Some(e) = else_ {
                    self.then(Act::Use(on.local), &value.span);
                    let test = self.at;
                    self.tail(e);
                    self.stop();
                    self.at = test;
                }

                self.bind(pat, on.clone(), &value.ty, &value.span);

                if let Pat::Bind(name, ..) = pat {
                    let local = self.names[name];

                    if matches!(value.ty.strip(), Ty::Fn(..)) {
                        self.locals[local].stays = self.stays_in(on.local);
                    }

                    // Its end can use what it borrows, as the end of a `Box<dyn Fn() + '_>` does.
                    if let (Some(function), Ty::Fn(..)) = (value.from_rust(), &value.ty) {
                        self.locals[local].has_drop = true;
                        self.locals[local].drop_uses = Uses::All;
                        self.locals[local].is_for_one_thread = function.is_for_one_thread();
                        self.locals[local].keeps_arguments = function.called().is_some_and(|c| c.is_for_one);
                    }

                    if matches!(value.ty, Ty::Fn(..)) && self.takes_a_drop(value) {
                        self.locals[local].has_drop = true;
                        self.locals[local].drop_uses = Uses::All;
                    }

                    if let (Some(other), Ty::Fn(..)) = (self.variable_in(value), &value.ty) {
                        self.locals[local].keeps_arguments = self.locals[other].keeps_arguments;

                        if self.locals[other].has_drop {
                            self.locals[local].has_drop = true;
                            self.locals[local].drop_uses = Uses::All;
                        }
                    }

                    if let Some(&start) = self.program.named_values.get(&value.span.end) {
                        self.locals[local].copy = self.copy_of(value, start);
                        self.locals[local].first = first;
                        let is_it = |n: &&mut Node| matches!(n.act, Act::Move(_)) && n.span == value.span;
                        self.nodes[first..].iter_mut().filter(is_it).for_each(|n| n.moved_to = Some(To::Name(local)));
                    }
                }

                if self.locals[on.local].name.is_none() && self.has_lock(&value.ty, &mut Vec::new()) {
                    // The names of the pattern have it now.
                    self.then(Act::Move(on), &value.span);
                } else {
                    self.leave_subject(on, pat, &value.span);
                }
            }
            Stmt::Assign(place, value) => {
                self.lasts = self.scope_of_names();
                let new = self.scope(true, |b| b.value(value));
                self.lasts = None;
                self.scope(true, |b| {
                    let into = b.place(place);
                    b.then(Act::Write(into.clone()), &place.span);

                    if let Some(from) = new {
                        b.then(Act::StoreAt { into, from }, &place.span);
                    }
                });
            }
            Stmt::Update(place, _, value, ..) => {
                self.scope(true, |b| b.value(value));
                self.scope(true, |b| {
                    let into = b.place(place);
                    b.then(Act::Change(into), &place.span);
                });
            }
            Stmt::For { par, pat, iter, body } => self.scope(true, |b| b.for_loop(*par, pat, iter, body)),
            Stmt::While(test, body) => {
                self.then(Act::Nothing, &test.span);
                let head = self.at;
                self.tail(test);
                self.repeat(head, !matches!(test.kind, Kind::Bool(true)), |b| {
                    b.tail(body);
                });
            }
            Stmt::Expr(e) => {
                self.scope(true, |b| b.value(e));
            }
        }
    }

    /// Go round from `head`, or on after the loop if it `ends` without a
    /// `break`.
    fn repeat(&mut self, head: usize, ends: bool, body: impl FnOnce(&mut Self)) {
        let exit = self.add(Act::Nothing, &(0..0));

        if ends {
            self.go_to(exit);
        } else {
            // With what an earlier round left.
            let before = std::mem::replace(&mut self.at, head);
            self.drop_all();
            self.at = before;
        }

        self.loops.push(Loop { head, exit, scopes: self.scopes.len() });
        self.scope(false, |b| {
            // Tasks go on while the loop runs, even if it never ends.
            let all = b.scopes.iter().flat_map(|s| &s.locals).copied();
            let tasks: Vec<usize> = all.filter(|l| b.spawns(&b.locals[*l].ty)).collect();
            tasks.into_iter().for_each(|l| b.then(Act::Use(l), &(0..0)));
            body(b)
        });
        self.go_to(head);
        self.loops.pop();
        self.at = exit;
    }

    fn for_loop(&mut self, par: bool, pat: &Pat, iter: &Iter, body: &Expr) {
        let (items, item) = match iter {
            // What is made for a range is let go of before the first round.
            Iter::Range(a, b, _) => {
                self.scope(true, |it| it.value(a));
                self.scope(true, |it| it.value(b));
                (None, a.ty.clone())
            }
            Iter::Items(x) if matches!(x.ty, Ty::Range(_)) => {
                self.scope(true, |it| it.value(x));
                let Ty::Range(item) = &x.ty else { unreachable!("just seen") };
                (None, (**item).clone())
            }
            Iter::Items(x) => {
                let wrap = |t: &Ty| match &x.ty {
                    Ty::Ref(_) => t.clone().by_ref(),
                    Ty::RefMut(_) => Ty::RefMut(Box::new(t.clone())),
                    _ => t.clone(),
                };

                let item = match x.ty.strip() {
                    Ty::Vector(t) => wrap(t),
                    Ty::Map(k, v) => {
                        let key = if matches!(x.ty, Ty::Map(..)) { (**k).clone() } else { (**k).clone().by_ref() };
                        Ty::Tuple(vec![key, wrap(v)])
                    }
                    Ty::Range(t) => (**t).clone(),
                    _ => Ty::Unit,
                };

                (self.value(x), item)
            }
            Iter::User(x, next) => {
                let value = self.value(x);

                let item = match self.program.fns.get(next).map(|f| &f.ret) {
                    Some(Ty::Option(item)) => (**item).clone(),
                    _ => Ty::Unit,
                };

                (value, item)
            }
            Iter::Rust(x, item) => (self.value(x), crate::rust::taken(item)),
        };

        if let (Some(items), Iter::Items(x) | Iter::User(x, _) | Iter::Rust(x, _)) = (items, iter) {
            self.locals[items].is_loop = true;

            if let Some(&start) = self.program.named_values.get(&x.span.end) {
                self.locals[items].copy = match &x.kind {
                    Kind::Ref(p) => self.lend_copy_of(p, start),
                    _ => self.copy_of(x, start),
                };
            }
        }

        let span = &body.span;
        self.then(Act::Nothing, span);
        let head = self.at;
        self.use_all(&[items], span);

        if let (true, Iter::Items(x)) = (par, iter) {
            self.goes_to_threads(None, &item, Need::Send, Threads::OfParFor, &x.span);
        }

        self.repeat(head, true, |b| {
            let (first, start) = (b.locals.len(), b.nodes.len());
            let from = items.map(|all| From::Same(*b.items.get(&all).unwrap_or(&all)));
            let value = b.held(from.into_iter().collect(), span);
            b.bind(pat, Place::of(value), &item, span);
            b.scope(true, |b| b.value(body));

            if par {
                for c in captures(&b.nodes[start..], first, false) {
                    if let Some(Stays { name, ty }) = b.stays(&c.place) {
                        b.goes_to_threads(name.as_deref(), &ty, Need::Sync, Threads::OfParFor, &c.span);
                    }
                }
            }
        });
    }

    /// Rust can call the closure that uses this whenever it wants.
    fn kept_by_rust(&mut self, c: &Capture, moves: bool) {
        let name = self.locals[c.place.local].name.as_deref().unwrap_or("this").to_string();
        let ty = self.type_of(&c.place).unwrap_or_else(|| self.type_within(&c.place));
        let is_function = matches!(ty.strip(), Ty::Fn(..) | Ty::Stored(_));

        if !c.is_own || is_function || self.holds(&ty) {
            let what = if is_function { "use the function" } else { "borrow" };
            let help = match () {
                _ if is_function => "call a function of the module instead, or write here what it does",
                _ if !moves => "write `move fun`, which takes what it uses, or copies it",
                _ => "give it a value of its own, such as a copy made with `.clone` before it",
            };
            let message = format!("Rust keeps this function for as long as it wants, so it can't {what} `{name}`");
            let e = CheckError::new("borrow-outlives-value", &c.span, message);
            self.errors.push(CheckError { help: Some(help.into()), ..e });
        }
    }

    /// The same for a function that isn't written in the call.
    fn kept_unseen(&mut self, x: &Expr) {
        let message = "Rust keeps this function for as long as it wants, so it has to be written here";
        self.errors.push(CheckError {
            help: Some("write a `move fun` in the call, so that it is known what is in it".into()),
            ..CheckError::new("borrow-outlives-value", &x.span, message)
        });
    }

    /// The future of the last closure goes to another thread with all that it uses, so a change
    /// there would be one of a copy.
    fn changes_elsewhere(&mut self) {
        let captures = self.bodies.last().map(|b| b.captures.as_slice()).unwrap_or_default();
        let changed = captures.iter().find(|c| c.how == How::Change && !c.is_own);

        if let Some(c) = changed {
            let name = self.locals[c.place.local].name.as_deref().unwrap_or("this").to_string();
            let message = format!("Rust can run this function on another thread, so it can't change `{name}`");
            self.errors.push(CheckError {
                help: Some("share the value in an `Atomic` or a `Mutex`".into()),
                ..CheckError::new("data-race", &c.span, message)
            });
        }
    }

    /// The argument `i` of a Rust function, which another thread may get.
    fn value_for_rust(&mut self, f: &RustFn, i: usize, x: &Expr) -> Option<usize> {
        let errors = self.errors.len();
        // What a task gets is worked out before it: see `task_for_rust`.
        let called = f.params[i].called();
        let is_written = is_closure(x) || called.is_some_and(|c| c.is_task);
        self.is_kept_by_rust = f.params[i].is_kept_function();
        self.is_for_rust = is_written;
        self.is_lent_briefly = is_closure(x) && called.is_some_and(|c| c.is_brief);

        if self.is_kept_by_rust && !is_written {
            self.kept_unseen(x);
        }

        let start = self.nodes.len();
        let value = self.value(lent_in_some(x, &f.params[i]).unwrap_or(x));

        // There is no `fun` in the program that takes these along.
        if called.is_some_and(|c| c.is_task) {
            self.nodes[start..].iter_mut().for_each(|node| node.is_capture = false);
        }

        (self.is_kept_by_rust, self.is_for_rust, self.is_lent_briefly) = (false, false, false);

        if self.errors.len() > errors {
            return value;
        }

        if called.is_some_and(|c| c.is_awaited) && is_written {
            self.changes_elsewhere();
        }

        if let (Some(function), Ty::Fn(..) | Ty::Stored(_)) = (value, x.ty.strip()) {
            // Rust sees what the future of an `async` closure borrows. `Arc.new (fun …)` only
            // stores the function.
            let is_stored = f.path.is_of_std() && called.is_none_or(|c| c == Called::default());

            if !is_stored && !called.is_some_and(|c| c.gives_future()) {
                let once = called.is_some_and(|c| c.once);
                let stays = match &x.kind {
                    Kind::Closure { .. } => once,
                    Kind::Ref(of) | Kind::RefMut(of) => is_variable(of),
                    _ => matches!(x.ty, Ty::Ref(_) | Ty::RefMut(_)),
                };
                self.then(Act::ForRust { function, once, stays }, &x.span);
            }
        }

        // An iterator goes there itself, and not a Vector of its items.
        let of = asked_iterator(x).map_or(&x.ty, |x| &x.ty);

        for need in f.to_threads.iter().filter(|t| t.0 == i).map(|t| if t.1 { Need::Sync } else { Need::Send }) {
            if !is_written || matches!(x.kind, Kind::Ref(_) | Kind::RefMut(_)) {
                self.goes_to_threads(None, of, need, Threads::OfRust, &x.span);
                continue;
            }

            let captures = self.bodies.last().map(|b| b.captures.as_slice()).unwrap_or_default();
            let captures: Vec<_> =
                captures.iter().map(|c| (c.place.clone(), c.how, c.is_own, c.span.clone())).collect();

            for (place, how, is_own, span) in captures {
                // A closure with a `&` to it shares it.
                let need = if is_own || how == How::Change { need } else { Need::Sync };
                let name = self.locals[place.local].name.clone();
                self.goes_to_threads(name.as_deref(), &self.type_within(&place), need, Threads::OfRust, &span);
            }
        }

        let lent = lent_function(self.program, x).filter(|_| !called.is_some_and(|c| c.is_task));

        if let (RustTy::Fn(..), Some((_, made, _))) = (&f.params[i], lent) {
            let local = self.temporary(value, &made.ty, &x.span, None);
            let lent = self.borrow_local(local, &x.span);
            // Rust keeps the function itself, and not only a future that it gave.
            self.nodes[self.at].is_for_later = true;
            return Some(lent);
        }

        value
    }

    /// `method` is one that sorts a Vector on all cores, maybe with a function.
    fn sorts_on_threads(&mut self, method: &str, xs: &[Expr]) {
        let of = Threads::OfSort(
            method.trim_start_matches("vector.par_").trim_end_matches("_numbers").trim_end_matches("_lent"),
        );
        let errors = self.errors.len();

        if let Ty::Vector(item) = xs[0].ty.strip() {
            // They move, and two threads may compare the same one.
            self.goes_to_threads(None, item, Need::Send, of, &xs[0].span);

            if self.errors.len() == errors {
                self.goes_to_threads(None, item, Need::Sync, of, &xs[0].span);
            }
        }

        let Some(function) = xs.get(1).filter(|_| self.errors.len() == errors) else { return };

        if let Ty::Fn(_, key) = function.ty.strip() {
            self.goes_to_threads(None, key, Need::Send, of, &function.span);
        }

        if matches!(function.kind, Kind::Closure { .. }) {
            let captures = self.bodies.last().map(|b| b.captures.as_slice()).unwrap_or_default();
            let captures: Vec<_> = captures.iter().map(|c| (c.place.clone(), c.span.clone())).collect();

            for (place, span) in captures {
                let name = self.locals[place.local].name.clone();
                self.goes_to_threads(name.as_deref(), &self.type_within(&place), Need::Sync, of, &span);
            }
        }
    }

    /// Whoever has a stored function can call it with any borrow.
    fn takes_any_borrow(&mut self, function: &Expr) {
        let is_for_one = function.from_rust().and_then(RustTy::called).is_some_and(|c| c.is_for_one);
        let local = self.variable_in(function);

        if is_for_one || local.is_some_and(|local| self.locals[local].keeps_arguments) {
            let message = "this function of Rust can't be stored: it takes only borrows that last as long as it does";
            self.errors.push(CheckError {
                help: Some("call it where it was made, and store what it gives".into()),
                ..CheckError::new("borrow-outlives-value", &function.span, message)
            });
        }
    }
    /// Any thread can call a function that is stored, so all that it uses has to be shared.
    fn can_be_shared(&mut self, function: &Expr) {
        let is_for_one = |b: &Self, place: &Place| place.path.is_empty() && b.locals[place.local].is_for_one_thread;
        let mut stays = function.from_rust().is_some_and(RustTy::is_for_one_thread);

        let local = self.variable_in(function);
        stays |= local.is_some_and(|local| is_for_one(self, &Place::of(local)));

        if is_closure(function) {
            let captures = self.bodies.last().map(|b| b.captures.as_slice()).unwrap_or_default();
            let captures: Vec<_> = captures.iter().map(|c| (c.place.clone(), c.span.clone())).collect();

            for (place, span) in captures {
                stays |= is_for_one(self, &place);

                if let Some(Stays { name, ty }) = self.stays(&place) {
                    self.goes_to_threads(name.as_deref(), &ty, Need::Sync, Threads::OfStored, &span);
                }
            }
        } else if let Some(Stays { name, ty }) = local.and_then(|local| self.stays_in(local)) {
            self.goes_to_threads(name.as_deref(), &ty, Need::Sync, Threads::OfStored, &function.span);
        }

        if stays {
            let message = "this function of Rust can't be stored: its type doesn't say that threads can share it";
            self.errors.push(CheckError {
                help: Some("call it where it was made, and store what it gives".into()),
                ..CheckError::new("data-race", &function.span, message)
            });
        }
    }

    /// Another thread gets the variable `name`, or a value if there is no name.
    fn goes_to_threads(&mut self, name: Option<&str>, ty: &Ty, need: Need, of: Threads, span: &Span) {
        let Some(stays) = threads::stays(self.program, ty, need) else { return };
        let is_rc = matches!(&stays, Ty::Named(n, _) if n == "Rust.std.rc.Rc");

        let (why, help) = if threads::stays(self.program, &stays, Need::Send).is_some() {
            let help = match of {
                _ if is_rc => "use `Rust.std.sync.Arc`".into(),
                Threads::OfParFor => "use an ordinary `for`, or tasks".into(),
                Threads::OfRust if matches!(stays, Ty::Future(_)) => {
                    "for tasks of yours, there are `Task.scope`, `race` and `within`".into()
                }
                Threads::OfRust => "make it on the thread that uses it".into(),
                Threads::OfCalled => "work out what the function needs of it before this call".into(),
                Threads::OfStored => "store what the function needs of it, such as a `.clone` of what is in it".into(),
                Threads::OfDyn => "use it with its own type, or through a type parameter".into(),
                Threads::OfSort(sort) => format!("use `{sort}`, which stays on this thread"),
            };
            (format!("a `{stays}` stays on the thread that made it"), help)
        } else {
            let help = match (of, name) {
                (Threads::OfParFor, None) => {
                    "write `move` before the list, so that each item goes to one thread".into()
                }
                (Threads::OfSort(sort), None) => format!("use `{sort}`, which stays on this thread"),
                _ => "put it in a `Mutex`".into(),
            };
            (format!("only one thread at a time can use a `{stays}`"), help)
        };

        let what = name.map_or("this".into(), |name| format!("`{name}`"));
        let used = match of {
            Threads::OfParFor => "used in a `par for`",
            Threads::OfRust => "given to another thread",
            Threads::OfSort(_) => "used by several threads",
            Threads::OfCalled => "used in a function that other threads may call",
            Threads::OfStored => "used in a function that is stored, which any thread can call",
            Threads::OfDyn => "a `dyn`, which any thread can use",
        };
        self.errors.push(CheckError {
            help: Some(help),
            ..CheckError::new("data-race", span, format!("{what} can't be {used}: {why}"))
        });
    }
}

/// Who has the other threads.
#[derive(Clone, Copy)]
enum Threads<'a> {
    OfParFor,
    OfRust,
    /// The function goes to one with a `par for`.
    OfCalled,
    /// The function is in a value.
    OfStored,
    OfDyn,
    /// `par_sort_by`, and here it is the name of the method that uses only one thread.
    OfSort(&'a str),
}

/// Does a method of the runtime call this function with borrows that only last for the call? The items
/// of a chain are gone after it, and `sort_by` moves its own.
fn lends_briefly(name: &str, items: &Ty, function: &Ty) -> bool {
    let items = match items {
        Ty::Ref(of) if name == "steps.chunk_by_of" => of,
        Ty::RefMut(of) => of,
        _ => items,
    };
    let (Ty::Vector(item) | Ty::Lazy(item)) = items else { return false };
    let Ty::Fn(params, _) = function.strip() else { return false };
    params.iter().any(|t| matches!(t, Ty::Ref(of) if of == item))
}

/// The borrows that `Lending` means with `i` and `inside`, in a call of `f`.
fn lent(f: &Function, values: &[Option<usize>], i: usize, inside: bool) -> Option<From> {
    let value = (*values.get(i)?)?;
    Some(match &f.params[i].1 {
        t if matches!(t.strip(), Ty::Fn(..)) && inside => From::Result(value),
        Ty::Ref(_) | Ty::RefMut(_) if inside => From::Inside(value),
        _ => From::Same(value),
    })
}
fn inside(x: &Expr, value: usize) -> From {
    if matches!(x.ty, Ty::Ref(_) | Ty::RefMut(_)) {
        From::Inside(value)
    } else {
        From::Same(value)
    }
}
/// The value a reference leads to.
fn through(mut place: Place, ty: &Ty, seen: Option<bool>) -> (Place, Option<bool>) {
    match ty {
        Ty::Ref(_) | Ty::RefMut(_) => {
            let mutable = matches!(ty, Ty::RefMut(_));
            place = place.then(Step::Deref(mutable));
            (place, Some(mutable))
        }
        _ => (place, seen),
    }
}

/// The expression that a block's value comes from.
fn last(e: &Expr) -> &Expr {
    match &e.kind {
        Kind::Block(_, Some(tail)) => last(tail),
        _ => e,
    }
}

#[derive(Clone, Copy, PartialEq, PartialOrd)]
pub enum How {
    Look,
    Change,
    Take,
}

/// What a closure owns or changes, if this place is in it. A borrow of that, made in the
/// body, can't last longer than until the next call.
pub fn short_capture<'c>(place: &Place, captures: &'c [Capture]) -> Option<&'c Capture> {
    let is_outside = place.path.contains(&Step::Deref(false));
    captures.iter().find(|c| !is_outside && c.is_short && place.is_in(&c.place))
}

/// The borrow that is made when the closure is, for one that its body makes of
/// this place. Nothing, if that is the same one.
fn captured_borrow(to: usize, place: &Place, mutable: bool, captures: &[Capture]) -> Option<Act> {
    let c = captures.iter().find(|c| place.is_in(&c.place))?;

    if c.is_own {
        // The closure's own value can't be lent for longer, but what it leads to can.
        // A write can keep a parameter inside the closure itself.
        return (!mutable).then(|| Act::Load { to, place: c.place.clone(), beside: None });
    }

    let rest = &place.path[c.place.path.len()..];
    let is_same = rest.iter().any(|s| matches!(s, Step::Deref(_)));
    let (place, mutable) = (c.place.clone(), c.how == How::Change);
    (!is_same).then_some(Act::Borrow { to, place, mutable, carries: true })
}

/// What a closure's body uses of the variables before `first`.
fn captures(body: &[Node], first: usize, moves: bool) -> Vec<Capture> {
    let mut all: Vec<Capture> = Vec::new();

    for node in body.iter().filter(|n| !n.is_inside) {
        let (how, place) = match &node.act {
            Act::Read(p) | Act::Load { place: p, .. } | Act::Borrow { place: p, mutable: false, .. } => (How::Look, p),
            Act::Borrow { place: p, .. } | Act::Write(p) | Act::Change(p) => (How::Change, p),
            Act::Move(p) => (How::Take, p),
            _ => continue,
        };

        if place.local >= first {
            continue;
        }

        let mut place = place.clone();
        let is_end =
            |s: &Step| matches!(s, Step::Item(_)) || (moves || how == How::Take) && matches!(s, Step::Deref(_));

        if let Some(end) = place.path.iter().position(is_end) {
            place.path.truncate(end);
        }

        let mut how = how;
        // One borrow of `order` instead of one of it and one of `order.items`.
        all.retain(|other| {
            let p = &other.place;
            let overlaps = p.local == place.local && p.path.iter().zip(&place.path).all(|(a, b)| a == b);

            if overlaps {
                place.path.truncate(p.path.len());
                how = if other.how > how { other.how } else { how };
            }

            !overlaps
        });
        all.push(Capture { how, place, span: node.span.clone(), is_own: false, is_short: false });
    }

    all
}
