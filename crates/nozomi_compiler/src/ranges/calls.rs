//! What is known about the values that go from one function to another.
//!
//! ```text
//! let file_of (square: u8) = i8.truncate_from (square % 8)   // gives 0 to 7
//!
//! let around (file: i8) (steps: &Vector<i8>) =               // file is 0 to 7, each step -2 to 2
//!   for step in steps
//!     look (file + step)                                     // fits
//!
//! around (file_of here) [-2, -1, 1, 2]
//! ```
//!
//! There are three kinds of places where values meet: a parameter has what any call gives it, the
//! result of a function what any end of it gives, and a field of a struct what is put in it
//! anywhere. At first nothing is known about them. Then all functions are read, which shows what
//! can be there, and those that use one of these places are read again with that. Each time, what
//! is known holds for every run of the program, so it is right to stop after any number of times.
//!
//! A place is only followed if the program has each value that gets there: not the parameters of
//! `main`, or of a method that Rust's own code calls, and not the fields of a type that Rust makes.

use super::*;
use std::cell::{Cell, RefCell};

/// The functions are read at most so many times.
const TIMES: usize = 6;
/// A function is opened at its call if it has at most so many parts.
const SMALL: usize = 40;
/// So many calls inside each other are opened.
const DEEP_CALLS: usize = 4;

/// What is known about a value of any type.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) enum Shape {
    #[default]
    Any,
    /// No value gets here, as with the item of `[]`.
    Never,
    Number(Range),
    Tuple(Vec<Shape>),
    /// Each item, and how many there are at least.
    List(Box<Shape>, i128),
    /// What is in an Option, if something is.
    Option(Box<Shape>),
}

impl Shape {
    pub(super) fn number(&self) -> Option<Range> {
        if let Shape::Number(r) = self {
            Some(*r)
        } else {
            None
        }
    }
    /// An item of a list or of the steps of a chain.
    pub(super) fn item(&self) -> Shape {
        if let Shape::List(item, _) = self {
            Shape::clone(item)
        } else {
            Shape::Any
        }
    }
    pub(super) fn inside(&self) -> Shape {
        if let Shape::Option(x) = self {
            Shape::clone(x)
        } else {
            Shape::Any
        }
    }
    pub(super) fn count(&self) -> i128 {
        if let Shape::List(_, count) = self {
            *count
        } else {
            0
        }
    }
    /// The steps of a chain with this item.
    pub(super) fn steps(item: Shape) -> Shape {
        Shape::List(Box::new(item), 0)
    }

    /// What holds for both.
    pub(super) fn or(self, other: Shape) -> Shape {
        use Shape::*;

        match (self, other) {
            (Never, x) | (x, Never) => x,
            (Number(a), Number(b)) => Number((a.0.min(b.0), a.1.max(b.1))),
            (Tuple(a), Tuple(b)) if a.len() == b.len() => Tuple(a.into_iter().zip(b).map(|(a, b)| a.or(b)).collect()),
            (List(a, n), List(b, m)) => List(Box::new(a.or(*b)), n.min(m)),
            (Option(a), Option(b)) => Option(Box::new(a.or(*b))),
            _ => Any,
        }
    }

    /// The same for a place whose items may change.
    fn without_items(self) -> Shape {
        match self {
            Shape::Tuple(xs) => Shape::Tuple(xs.into_iter().map(Shape::without_items).collect()),
            Shape::List(_, count) => Shape::List(Box::default(), count),
            Shape::Option(x) => Shape::Option(Box::new(x.without_items())),
            shape => shape,
        }
    }

    /// Does it say nothing?
    fn is_empty(&self) -> bool {
        match self {
            Shape::Any => true,
            Shape::Tuple(xs) => xs.iter().all(Shape::is_empty),
            Shape::List(item, count) => *count == 0 && item.is_empty(),
            Shape::Option(x) => x.is_empty(),
            Shape::Never | Shape::Number(_) => false,
        }
    }
}

/// Where values of several functions meet.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum Place {
    /// A parameter of a function, by its number.
    Param(String, usize),
    Result(String),
    /// A field of a struct. All instances of a generic one share it.
    Field(String, String),
}

pub(super) type Places = HashMap<Place, Shape>;

/// All that a function can ask about the rest of the program.
#[derive(Default)]
pub(super) struct Others {
    known: Places,
    /// The functions that are only called by code of the program.
    called: HashSet<String>,
    /// The structs that only code of the program makes.
    made: HashSet<String>,
    /// The functions that only work something out from their parameters.
    small: HashMap<String, (Vec<String>, Expr)>,
}

/// What the program does with its functions besides calling them.
#[derive(Default)]
struct Uses {
    /// Those that something else than a call names.
    named: HashSet<String>,
}

impl Uses {
    fn read(&mut self, e: &Expr) {
        match &e.kind {
            Kind::Local(name) => drop(self.named.insert(name.clone())),
            Kind::Block(stmts, _) => {
                for s in stmts {
                    if let Stmt::For { iter: Iter::User(_, next), .. } = s {
                        self.named.insert(next.clone());
                    }
                }
            }
            _ => {}
        }

        e.parts_ref(&mut |x| self.read(x));
    }
}

impl Others {
    pub(super) fn of(program: &Program) -> Others {
        let mut others = Others { small: small(program), ..Others::default() };

        // Rust code calls what a crate lists, and fills the fields of its types.
        if !program.listed.is_empty() {
            return others;
        }

        let mut uses = Uses::default();
        program.fns.iter().for_each(|f| uses.read(&f.body));
        let named = &mut uses.named;
        named.insert(program.main.clone());
        named.extend(program.tests.iter().cloned());
        named.extend(program.index_places.values().chain(program.filled_maps.values()).cloned());
        named.extend(program.sent.iter().chain(&program.storing_futures).cloned());

        for t in program.types.iter() {
            named.extend([&t.drop, &t.clone, &t.eq, &t.cmp, &t.display, &t.default].into_iter().flatten().cloned());
            named.extend(t.rust_impls.iter().flat_map(|i| &i.methods).map(|m| m.core.clone()));
        }

        for d in &program.dyns {
            named.extend(d.methods.iter().map(|m| m.call.clone()));
            named.extend(d.impls.iter().flat_map(|i| &i.1).map(|m| m.0.clone()));
        }

        // The runtime calls some functions of the library.
        let is_called =
            |f: &&Function| f.written.is_some() && f.generics.is_empty() && !f.is_async && !named.contains(&f.name);
        others.called.extend(program.fns.iter().filter(is_called).map(|f| f.name.clone()));
        others.made.extend(program.types.iter().filter(|t| is_made_here(t, program)).filter_map(|t| name_of(&t.ty)));
        others
    }

    fn asked(&self, place: &Place) -> Shape {
        self.known.get(place).cloned().unwrap_or_default()
    }
}

fn name_of(ty: &Ty) -> Option<String> {
    if let Ty::Named(name, _) = ty.strip() {
        Some(name.clone())
    } else {
        None
    }
}

/// Does each value of this struct come from code of the program that names its fields?
fn is_made_here(t: &TypeDef, program: &Program) -> bool {
    const HARMLESS: [&str; 6] = ["Copy", "Clone", "Eq", "Ord", "Hash", "Debug"];
    let Some(name) = name_of(&t.ty) else { return false };
    let is_library = crate::link::is_of_library(&name);
    matches!(t.kind, TypeKind::Struct(_))
        && !(is_library || t.is_c || t.collection.is_some() || program.twins.contains(&t.ty))
        && t.rust_impls.is_empty()
        && t.deriving.iter().all(|tr| HARMLESS.contains(&tr.as_str()))
}

/// The functions that are nothing but an expression of their parameters.
fn small(program: &Program) -> HashMap<String, (Vec<String>, Expr)> {
    let is_small = |f: &&Function| f.generics.is_empty() && !f.is_async && size(&f.body).is_some_and(|n| n <= SMALL);
    let names = |f: &Function| f.params.iter().map(|p| p.0.clone()).collect();
    program.fns.iter().filter(is_small).map(|f| (f.name.clone(), (names(f), f.body.clone()))).collect()
}

/// How many parts it has, if it only works something out and gives no names.
fn size(e: &Expr) -> Option<usize> {
    let is_plain = match &e.kind {
        Kind::Bool(_) | Kind::Int(_) | Kind::Local(_) => true,
        Kind::Copy(_) | Kind::Ref(_) | Kind::Deref(_) | Kind::Field(..) | Kind::Index(..) => true,
        Kind::Arith(..) | Kind::Compare(..) | Kind::And(..) | Kind::Or(..) | Kind::Not(_) | Kind::Neg(_) => true,
        Kind::If(_, _, other) => other.is_some(),
        Kind::Match(_, arms) => arms.iter().all(|arm| arm.guard.is_none() && !has_name(&arm.pat)),
        Kind::Block(stmts, last) => stmts.is_empty() && last.is_some(),
        Kind::Call(..) => true,
        Kind::Std(name, _) => name.starts_with("int.") || *name == "index.inside",
        _ => false,
    };

    let mut all = is_plain.then_some(1);
    e.parts_ref(&mut |x| all = all.and_then(|n| Some(n + size(x)?)).filter(|n| *n <= SMALL));
    all
}

fn has_name(pat: &Pat) -> bool {
    match pat {
        Pat::Wild | Pat::Bool(_) | Pat::Int(_) | Pat::Char(_) | Pat::Range(..) | Pat::Str(_) => false,
        Pat::Tuple(_, ps) | Pat::Variant(_, _, ps) | Pat::Or(ps) => ps.iter().any(has_name),
        Pat::Deref(_, p) => has_name(p),
        _ => true,
    }
}

/// Does it bind a `&mut`?
fn changes(pat: &Pat) -> bool {
    match pat {
        Pat::Bind(_, ty, _) => matches!(ty, Ty::RefMut(_)),
        Pat::Tuple(_, ps) | Pat::Variant(_, _, ps) | Pat::Or(ps) => ps.iter().any(changes),
        Pat::Struct(_, fields) => fields.iter().any(|f| changes(&f.1)),
        Pat::Slice { before, rest, after, .. } => {
            before.iter().chain(after).any(changes) || rest.as_ref().is_some_and(|p| changes(p))
        }
        Pat::Deref(is_mutable, p) => *is_mutable || changes(p),
        Pat::Rust(_, p) => changes(p),
        Pat::As(a, b) => changes(a) || changes(b),
        Pat::Wild | Pat::Bool(_) | Pat::Int(_) | Pat::Char(_) | Pat::Range(..) | Pat::Str(_) => false,
    }
}

/// `body` with these expressions in place of the names.
fn replaced(body: &Expr, names: &[String], by: &[Expr]) -> Expr {
    fn put(e: &mut Expr, names: &[String], by: &[Expr]) {
        if let Kind::Local(name) = &e.kind {
            if let Some(i) = names.iter().position(|n| n == name) {
                *e = by[i].clone();
            }

            return;
        }

        e.parts(&mut |x| put(x, names, by));
    }

    let mut e = body.clone();
    put(&mut e, names, by);
    e
}

/// What one function says and asks about these places.
#[derive(Default)]
pub(super) struct Talk {
    pub(super) said: Vec<(Place, Shape)>,
    asked: RefCell<HashSet<Place>>,
    /// How many calls are open right now.
    open: Cell<usize>,
}

impl Talk {
    pub(super) fn ask(&self, place: Place, others: &Others) -> Shape {
        let shape = others.asked(&place);
        self.asked.borrow_mut().insert(place);
        shape
    }
    fn say(&mut self, place: Place, shape: Shape) {
        self.said.push((place, shape));
    }
}

/// Reads each function, and then those again for which there is news. `read` goes through one.
pub(super) fn read_all(fns: usize, others: &mut Others, read: &mut dyn FnMut(usize, &Others) -> Talk) {
    let mut talks: Vec<Talk> = (0..fns).map(|i| read(i, others)).collect();

    for _ in 1..TIMES {
        let mut known = Places::new();

        for (place, shape) in talks.iter().flat_map(|t| &t.said) {
            let before = known.remove(place).unwrap_or(Shape::Never);
            known.insert(place.clone(), before.or(shape.clone()));
        }

        known.retain(|_, shape| !shape.is_empty());
        let news: HashSet<Place> = known
            .iter()
            .filter(|(place, shape)| others.known.get(place) != Some(shape))
            .map(|(place, _)| place.clone())
            .chain(others.known.keys().filter(|place| !known.contains_key(place)).cloned())
            .collect();
        others.known = known;

        if news.is_empty() {
            return;
        }

        for (i, talk) in talks.iter_mut().enumerate() {
            if talk.asked.borrow().iter().any(|place| news.contains(place)) {
                *talk = read(i, others);
            }
        }
    }
}

impl Prover<'_> {
    /// The parameters of a function, from all calls of it.
    pub(super) fn params(&mut self, f: &str, params: &[(String, Ty)], st: &mut State) {
        if !self.others.called.contains(f) {
            return;
        }

        for (i, (name, ty)) in params.iter().enumerate() {
            let shape = self.talk.ask(Place::Param(f.into(), i), self.others);
            self.bind(&Pat::Bind(name.clone(), ty.clone(), false), &shape, st);
        }
    }

    pub(super) fn gives_result(&mut self, f: &str, shape: Shape) {
        self.talk.say(Place::Result(f.into()), shape);
    }

    /// A call of `f` with these arguments.
    pub(super) fn calls(&mut self, f: &str, args: &[Shape]) -> Shape {
        if self.others.called.contains(f) {
            for (i, shape) in args.iter().enumerate() {
                self.talk.say(Place::Param(f.into(), i), shape.clone());
            }
        }

        self.talk.ask(Place::Result(f.into()), self.others)
    }

    /// `of.name`, for a struct.
    pub(super) fn field(&self, of: &Expr, name: &str) -> Shape {
        match name_of(&of.ty) {
            Some(ty) if self.others.made.contains(&ty) => self.talk.ask(Place::Field(ty, name.into()), self.others),
            _ => Shape::Any,
        }
    }

    /// `value` goes into this field of a struct of this type.
    pub(super) fn fills(&mut self, ty: &Ty, name: &str, value: Shape) {
        let Some(ty) = name_of(ty).filter(|ty| self.others.made.contains(ty)) else { return };

        self.talk.say(Place::Field(ty, name.into()), value.without_items());
    }

    /// `place` gets this value.
    pub(super) fn puts(&mut self, place: &Expr, value: Shape) {
        match &place.kind {
            Kind::Field(of, name) if name_of(&of.ty).is_some() => self.fills(&of.ty.clone(), name, value),
            // A part of a tuple
            Kind::Field(of, _) => self.puts(of, Shape::Any),
            _ => {}
        }
    }

    /// How many items this list has at least.
    pub(super) fn least(&self, list: &Expr, st: &State) -> i128 {
        let known = lengths::path(list).map_or(0, |list| st.facts.least(&list));

        fn field(e: &Expr) -> Option<(&Expr, &str)> {
            match &e.kind {
                Kind::Copy(x) | Kind::Ref(x) | Kind::RefMut(x) | Kind::Deref(x) => field(x),
                Kind::Field(of, name) => Some((of, name)),
                _ => None,
            }
        }

        let made = field(list).map_or(0, |(of, name)| self.field(of, name).count());
        lengths::written(list).unwrap_or(0).max(known).max(made)
    }

    /// Gives the names of a pattern what is known about their values.
    pub(super) fn bind(&mut self, pat: &Pat, shape: &Shape, st: &mut State) {
        match pat {
            Pat::Bind(name, ty, _) => {
                st.rebind(name);
                self.fixed.remove(name);

                // Someone else changes it.
                if matches!(ty, Ty::RefMut(_)) {
                    return;
                }

                if let Ty::Int(_) = ty.strip() {
                    self.set(name, shape.number(), st);
                } else if !shape.is_empty() {
                    if matches!(ty.strip(), Ty::Vector(_)) {
                        self.learn_count(Some(name.clone()), shape.count(), st);
                    }

                    if !self.names.changes(name) {
                        self.fixed.insert(name.clone(), shape.clone());
                    }
                }
            }
            Pat::Tuple(_, ps) => {
                for (i, p) in ps.iter().enumerate() {
                    let part = if let Shape::Tuple(xs) = shape { xs.get(i) } else { None };
                    self.bind(p, part.unwrap_or(&Shape::Any), st);
                }
            }
            Pat::Variant(ty, v, ps) => {
                let is_option = matches!(ty.strip(), Ty::Option(_)) && v.name == "Some";
                let inside = if is_option { shape.inside() } else { Shape::Any };
                ps.iter().for_each(|p| self.bind(p, &inside, st));
            }
            Pat::Struct(ty, fields) => {
                for (field, p) in fields {
                    if changes(p) {
                        self.fills(ty, &field.name, Shape::Any);
                    }

                    let inside = match name_of(ty) {
                        Some(ty) if self.others.made.contains(&ty) => {
                            self.talk.ask(Place::Field(ty, field.name.clone()), self.others)
                        }
                        _ => Shape::Any,
                    };
                    self.bind(p, &inside, st);
                }
            }
            Pat::Slice { before, rest, after, .. } => {
                let item = shape.item();
                before.iter().chain(after).for_each(|p| self.bind(p, &item, st));
                rest.iter().for_each(|p| self.bind(p, &Shape::steps(item.clone()), st));
            }
            Pat::Or(ps) => {
                ps.iter().for_each(|p| self.bind(p, shape, st));
                // Any of them can have given the names their values.

                for (name, ty) in pat.names() {
                    self.bind(&Pat::Bind(name.clone(), ty.clone(), false), &Shape::Any, st);
                }
            }
            Pat::Deref(_, p) => self.bind(p, shape, st),
            Pat::Rust(_, p) => self.bind(p, &Shape::Any, st),
            Pat::As(a, b) => [a, b].iter().for_each(|p| self.bind(p, shape, st)),
            Pat::Wild | Pat::Bool(_) | Pat::Int(_) | Pat::Char(_) | Pat::Range(..) | Pat::Str(_) => {}
        }
    }

    /// What a call of a small function works out, with the arguments in their places.
    fn opened(&self, f: &str, args: &[Expr], other: &mut dyn FnMut(usize, &Expr) -> Option<Expr>) -> Option<Expr> {
        let (params, body) = self.others.small.get(f).filter(|f| f.0.len() == args.len())?;
        let mut by = Vec::new();

        for (i, x) in args.iter().enumerate() {
            by.push(if lengths::is_plain(x) { x.clone() } else { other(i, x)? });
        }

        Some(replaced(body, params, &by))
    }

    /// The numbers that such a call can give. It was gone through already.
    pub(super) fn known_call(&self, f: &str, args: &[Expr], st: &State) -> Option<Range> {
        let open = self.talk.open.get();

        if open == DEEP_CALLS || !self.others.small.contains_key(f) || !args.iter().all(lengths::is_still) {
            return None;
        }

        // An argument that does more gets a name, which nothing else has.
        let mut inside = st.clone();
        let body = self.opened(f, args, &mut |i, x| {
            let name = format!("{open}.{i}");
            inside.rebind(&name);
            inside.set(&name, self.known(x, st));
            Some(Expr { kind: Kind::Local(name), ty: x.ty.clone(), span: x.span.clone() })
        })?;

        self.talk.open.set(open + 1);
        let found = self.known(&body, &inside);
        self.talk.open.set(open);
        found
    }

    /// Such a call gives this: `if is_on_board file rank then`
    pub(super) fn learn_call(&self, f: &str, args: &[Expr], is_true: bool, st: &mut State) {
        let open = self.talk.open.get();

        if open == DEEP_CALLS {
            return;
        }

        if let Some(body) = self.opened(f, args, &mut |_, _| None) {
            self.talk.open.set(open + 1);
            self.learn_from(&body, is_true, st);
            self.talk.open.set(open);
        }
    }
}

/// What the function that a method like `any` gets is called with, one after another.
pub(super) fn given_by(method: &str, args: &[Shape]) -> Vec<Shape> {
    let Some((of, name)) = method.split_once('.') else { return vec![] };
    let first = args.first().cloned().unwrap_or_default();
    let name = name.trim_end_matches("_copied").trim_end_matches("_lent");

    match (of, name) {
        ("option", "map" | "filter" | "and_then" | "is_some_and") => vec![first.inside()],
        ("items", "any" | "all" | "find" | "position" | "partition") => vec![first.item()],
        ("items", "fold") => vec![Shape::Any, first.item()],
        (
            "steps",
            "map" | "filter" | "filter_map" | "flat_map" | "take_while" | "skip_while" | "inspect" | "map_while",
        ) => vec![first.item()],
        _ => vec![],
    }
}

/// What such a method gives. The last of `args` is what a function that it gets gives.
pub(super) fn made_by(method: &str, args: &[Shape]) -> Shape {
    let Some((of, name)) = method.split_once('.') else { return Shape::Any };
    let name = name.trim_end_matches("_copied").trim_end_matches("_lent");
    let arg = |i: usize| args.get(i).cloned().unwrap_or_default();

    match (of, name) {
        ("option", "unwrap" | "expect") => arg(0).inside(),
        ("option", "unwrap_or" | "unwrap_or_else") => arg(0).inside().or(arg(1)),
        ("option", "map") => Shape::Option(Box::new(arg(1))),
        ("option", "copied" | "cloned") => arg(0),
        ("items", "range" | "borrowed" | "owned" | "copied") => Shape::steps(arg(0).item()),
        ("items", "collect") => Shape::steps(arg(0).item()),
        ("items", "first" | "last" | "find" | "min" | "max") | ("steps", "last") => {
            Shape::Option(Box::new(arg(0).item()))
        }
        (
            "steps",
            "filter" | "take" | "take_while" | "skip" | "skip_while" | "step_by" | "inspect" | "reversed"
            | "reversed_later" | "of_lazy",
        ) => Shape::steps(arg(0).item()),
        ("steps", "map") => Shape::steps(arg(1)),
        ("steps", "chain") => Shape::steps(arg(0).item().or(arg(1).item())),
        ("steps", "enumerate") => Shape::steps(Shape::Tuple(vec![Shape::Number((0, LONGEST)), arg(0).item()])),
        ("steps", "zip" | "zip_in_turn") => Shape::steps(Shape::Tuple(vec![arg(0).item(), arg(1).item()])),
        _ => Shape::Any,
    }
}
