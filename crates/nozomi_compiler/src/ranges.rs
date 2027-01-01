//! Finds the arithmetic that can't overflow, which needs no check.
//!
//! It goes through each function once, in the order the program runs, and
//! keeps the least and the greatest value that each whole number can have:
//!
//! ```text
//! for n in 2..size            // 2 to 4999999, if `size` is 5000000
//!   let mut multiple = n * n  // fits
//!   while multiple < size     // below 5000000 in the loop
//!     multiple += n           // fits
//! ```
//!
//! A loop is read twice: first as if the names it changes could be anything,
//! and then with what that leaves for the start of each round.
//!
//! On the way, `lengths.rs` finds the indices that are inside their Vector. `sums.rs` then finds
//! the sums that still need a check, but not one after each item, and `changes.rs` the loops that
//! only change each item. Before all that, `joined.rs` and `kept.rs` put the lazy chains together,
//! and `calls.rs` says what the functions know about each other.

mod calls;
mod chains;
mod changes;
pub mod claims;
mod joined;
mod kept;
mod lengths;
mod notes;
mod sums;

use crate::ast::BinOp;
use crate::check::INTS;
use crate::core::*;
use calls::{name_of, Others, Place, Shape, Talk};
use nozomi_syntax::table::{HashMap, HashSet, New};

pub use notes::{Index, Notes, Number};
pub use sums::is_simple;

/// The least and the greatest value.
pub(crate) type Range = (i128, i128);

/// No Vector or text is longer: its bytes have to fit in the memory. One whose items take no
/// memory can be, see `takes_memory`.
const LONGEST: i128 = i64::MAX as i128;
/// Nothing can be counted further.
const MOST_COUNTED: i128 = u64::MAX as i128;
/// Loops deeper than this are read once.
const DEEP: usize = 3;

pub(crate) fn prove(program: &mut Program) {
    let empty = Empty::of(program);

    joined::join(program);
    let mut all_names = Vec::new();

    for f in program.fns.iter_mut() {
        kept::join(&mut f.body);
        let mut names = Names::default();
        names.read(&mut f.body, false);
        all_names.push(names);
    }

    if claims::proofs() == claims::Proofs::Left {
        return;
    }

    let mut others = Others::of(program);
    let mut notes = program.notes.take();

    calls::read_all(program.fns.len(), &mut others, &mut |i, others| {
        let f = &mut program.fns[i];
        let mut p = Prover::new(&all_names[i], &empty, others);
        p.notes = notes.as_ref().map(|_| Notes::default());
        let mut st = State::default();
        p.params(&f.name, &f.params, &mut st);
        p.gives = Some(Shape::Never);
        p.value(&mut f.body, &mut st);
        let result = p.gives.take().unwrap_or_default().or(p.made.clone());
        p.gives_result(&f.name, result);
        notes.iter_mut().zip(p.notes.take()).for_each(|(all, notes)| drop(all.insert(f.name.clone(), notes)));
        p.talk
    });

    program.notes = notes;

    if claims::proofs() == claims::Proofs::Claimed {
        return claims::write(program, &all_names, &empty, &others);
    }

    for (f, names) in program.fns.iter_mut().zip(&all_names) {
        chains::prove(&mut f.body, names);
        sums::find(&mut f.body, names);
        changes::find(&mut f.body, &empty);
    }
}

/// The types of the program that may take no memory.
#[derive(Default)]
struct Empty {
    types: HashSet<Ty>,
    /// Those of them that may have no value at all, as an `enum` without variants.
    never: HashSet<Ty>,
}

impl Empty {
    fn of(program: &Program) -> Empty {
        let mut empty = Empty::default();

        loop {
            let has_none = |t: &&TypeDef| match &t.kind {
                TypeKind::Struct(fields) => fields.iter().any(|f| empty.has_none(&f.ty)),
                TypeKind::Enum(variants) => variants.iter().all(|v| v.fields.iter().any(|f| empty.has_none(&f.ty))),
            };
            let never: HashSet<Ty> = program.types.iter().filter(has_none).map(|t| t.ty.clone()).collect();

            if never.len() == empty.never.len() {
                break;
            }

            empty.never = never;
        }

        let is_empty = |t: &&TypeDef| match &t.kind {
            TypeKind::Struct(fields) => fields.iter().all(|f| !matches!(f.ty, Ty::Int(_) | Ty::Float(_) | Ty::Str)),
            // One that nothing can have needs no number.
            TypeKind::Enum(variants) => {
                variants.iter().filter(|v| !v.fields.iter().any(|f| empty.has_none(&f.ty))).count() < 2
            }
        };
        empty.types = program.types.iter().filter(is_empty).map(|t| t.ty.clone()).collect();
        empty
    }

    /// Maybe a type without a value.
    fn has_none(&self, ty: &Ty) -> bool {
        match ty {
            Ty::Named(name, _) => name.starts_with("Rust.") || self.never.contains(ty),
            Ty::Tuple(parts) => parts.iter().any(|t| self.has_none(t)),
            Ty::Result(a, b) => self.has_none(a) && self.has_none(b),
            Ty::Param(_) => true,
            _ => false,
        }
    }

    /// Does each value of this type take memory?
    fn takes_memory(&self, ty: &Ty) -> bool {
        match ty {
            // A Rust type may be empty too.
            Ty::Named(name, _) => !name.starts_with("Rust.") && !self.types.contains(ty),
            Ty::Unit | Ty::Tuple(_) | Ty::Param(_) | Ty::Fn(..) => false,
            Ty::Option(x) => !self.has_none(x),
            Ty::Result(a, b) => !self.has_none(a) && !self.has_none(b),
            _ => true,
        }
    }
}

pub(crate) fn range_of(ty: &Ty) -> Option<Range> {
    let Ty::Int(name) = ty.strip() else { return None };
    debug_assert!(INTS.contains(name));

    let bits: u32 = match name.trim_start_matches(['i', 'u']) {
        "size" => 64,
        "128" => return None,
        n => n.parse().ok()?,
    };

    let half = 1i128 << (bits - 1);
    Some(if name.starts_with('i') { (-half, half - 1) } else { (0, half * 2 - 1) })
}

pub(crate) fn within(inner: Range, outer: Range) -> bool {
    outer.0 <= inner.0 && inner.1 <= outer.1
}

/// Every whole number that `a op b` can be, if it could be any size.
pub(crate) fn arith(op: BinOp, a: Range, b: Range) -> Option<Range> {
    use BinOp::*;
    let of_ends = |f: fn(i128, i128) -> Option<i128>| {
        let all = [f(a.0, b.0)?, f(a.0, b.1)?, f(a.1, b.0)?, f(a.1, b.1)?];
        Some((*all.iter().min()?, *all.iter().max()?))
    };

    match op {
        Add | WrapAdd => of_ends(i128::checked_add),
        Sub | WrapSub => of_ends(i128::checked_sub),
        Mul | WrapMul => of_ends(i128::checked_mul),
        Div if b.0 > 0 => of_ends(i128::checked_div),
        // It has the sign of `a`, and is closer to 0 than both.
        Rem if b.0 > 0 => Some((a.0.max(1 - b.1).min(0), a.1.min(b.1 - 1).max(0))),
        Shr if a.0 >= 0 && b.0 >= 0 && b.1 < 64 => Some((a.0 >> b.1, a.1 >> b.0)),
        And if a.0 >= 0 && b.0 >= 0 => Some((0, a.1.min(b.1))),
        // At most all bits up to the highest one of both.
        Or | Xor if a.0 >= 0 && b.0 >= 0 => {
            let bits = i128::MAX.checked_shr((a.1 | b.1).leading_zeros() - 1).unwrap_or(0);
            Some((if op == Or { a.0.max(b.0) } else { 0 }, bits))
        }
        // `0 << 64` has too many places too.
        Shl | WrapShl if a.0 >= 0 && b.0 >= 0 && b.1 < 64 => Some((a.0 << b.0, a.1.max(1).checked_mul(1 << b.1)?)),
        _ => None,
    }
}

/// What is known at one place of a function.
#[derive(Clone, Default)]
struct State {
    /// A name that isn't here can be anything that fits its type.
    ranges: HashMap<String, Range>,
    facts: lengths::Facts,
    /// The program never gets here.
    is_over: bool,
}

impl State {
    /// What is known when the program comes from either.
    fn join(&mut self, other: State) {
        if self.is_over {
            *self = other;
        } else if !other.is_over {
            self.ranges.retain(|name, r| {
                let Some(o) = other.ranges.get(name) else { return false };
                *r = (r.0.min(o.0), r.1.max(o.1));
                true
            });
            self.facts.join(&other.facts);
        }
    }
    /// How much it knows about numbers.
    fn size(&self) -> usize {
        self.ranges.len() + self.facts.fields()
    }
    fn set(&mut self, name: &str, r: Option<Range>) {
        match r {
            Some(r) => drop(self.ranges.insert(name.to_string(), r)),
            None => drop(self.ranges.remove(name)),
        }
    }
    fn forget(&mut self, changed: &Names) {
        if !changed.assigned.is_empty() {
            self.ranges.retain(|name, _| !changed.assigned.contains(name));
            self.facts.forget(&changed.assigned);
        }

        self.end_lists(changed);
    }
    /// The same for a loop: what is known at the start of each round.
    fn forget_in_loop(&mut self, changed: &Names) {
        self.ranges.retain(|name, _| !changed.assigned.contains(name));
        self.facts.forget_in_loop(&changed.assigned, &changed.raised);
        self.end_lists(changed);
    }
    fn end_lists(&mut self, changed: &Names) {
        self.facts.end(&changed.shorter);
        changed.lists.difference(&changed.shorter).for_each(|list| self.facts.grow(list, 0));
    }
    fn rebind(&mut self, name: &str) {
        self.set(name, None);
        self.facts.forget_name(name);
        self.facts.end_list(name);
    }
    fn over(&mut self) -> Option<Range> {
        self.is_over = true;
        None
    }
}

/// The names of a function that change.
#[derive(Default)]
struct Names {
    assigned: HashSet<String>,
    /// Changed through a `&mut` or inside a closure, so at any time.
    shared: HashSet<String>,
    /// The assigned ones, without those that something is only taken from. A
    /// number that was small enough still is after that.
    raised: HashSet<String>,
    /// The places whose lists may get another length, see `lengths.rs`.
    lists: HashSet<String>,
    /// Those of them that something else than a `push` changes, so they can get shorter.
    shorter: HashSet<String>,
    /// The places that a raw pointer leads to. No borrow says when it is used.
    addresses: HashSet<String>,
}

impl Names {
    fn read(&mut self, e: &mut Expr, in_closure: bool) {
        let mut change = |place: &Expr, is_shared: bool| {
            let mut root = place;

            while let Kind::Index(base, _) | Kind::Field(base, _) = &root.kind {
                root = base;
            }

            if let Kind::Local(name) = &root.kind {
                let names = if is_shared { &mut self.shared } else { &mut self.assigned };
                names.insert(name.clone());
                return Some(name.clone());
            }

            None
        };

        if let Some((place, list)) = lengths::pushed(e) {
            change(place, true);
            self.lists.insert(list);
            let Kind::Call(_, xs) = &mut e.kind else { unreachable!("a `push`") };
            return self.read(&mut xs[1], in_closure);
        }

        let mut shorter = |place: &Expr| {
            let list = lengths::changed(place);
            self.shorter.extend(list.clone());
            self.lists.extend(list);
        };

        match &e.kind {
            Kind::RefMut(place) => {
                change(place, true);
                shorter(place);
            }
            Kind::Move(place) => shorter(place),
            Kind::Std("ptr.from_mut" | "ptr.from_ref" | "ptr.place_mut" | "ptr.place", xs) => {
                self.addresses.extend(lengths::changed(&xs[0]));
            }
            Kind::Block(stmts, _) => {
                for s in stmts {
                    let (Stmt::Assign(place, _) | Stmt::Update(place, ..)) = s else { continue };
                    let name = change(place, in_closure);
                    shorter(place);

                    // `n -= x` stops the program if `n` would get below 0.
                    let is_lowered = matches!(s, Stmt::Update(_, BinOp::Sub, x, ..) if is_unsigned(&x.ty));

                    if !is_lowered {
                        self.raised.extend(name);
                    }
                }
            }
            _ => {}
        }

        let in_closure = in_closure || matches!(e.kind, Kind::Closure { .. } | Kind::Scope(..));
        e.parts(&mut |x| self.read(x, in_closure));
    }

    /// Can the variable or something in it change?
    fn changes(&self, name: &str) -> bool {
        self.assigned.contains(name)
            || self.shared.contains(name)
            || self.has_address(name)
            || self.lists.iter().any(|place| lengths::is_related(place, name))
    }

    fn has_address(&self, list: &str) -> bool {
        self.addresses.iter().any(|place| lengths::is_related(place, list))
    }
}

struct Loop {
    /// What is known at each `break` and `continue`.
    exits: Vec<State>,
    nexts: Vec<State>,
}

struct Prover<'p> {
    names: &'p Names,
    offsets: HashMap<(String, bool), (String, i128)>,
    empty: &'p Empty,
    loops: Vec<Loop>,
    /// What is known at each `return` that leaves the `Kind::Inline` around
    /// it. `None` outside of one, where a `return` leaves the function.
    returns: Option<Vec<State>>,
    /// What a `return` here gives: to the function, to the `Kind::Inline` or to the closure
    /// around it.
    gives: Option<Shape>,
    /// What `value` found last.
    made: Shape,
    /// The names that never change, and are no numbers.
    fixed: HashMap<String, Shape>,
    /// What the closure that is next gets.
    given: Vec<Shape>,
    others: &'p Others,
    talk: Talk,
    /// The most that one round of the loop adds to a name and takes from it.
    /// `None` when it changes in another way.
    added: HashMap<String, Option<Range>>,
    /// For `nozomi why`.
    notes: Option<Notes>,
    /// For tests, see `claims.rs`.
    claims: Option<claims::Claims>,
}

impl<'p> Prover<'p> {
    fn new(names: &'p Names, empty: &'p Empty, others: &'p Others) -> Self {
        Prover {
            offsets: HashMap::new(),
            names,
            empty,
            loops: Vec::new(),
            returns: None,
            gives: None,
            made: Shape::Any,
            fixed: HashMap::new(),
            given: Vec::new(),
            others,
            talk: Talk::default(),
            added: HashMap::new(),
            notes: None,
            claims: None,
        }
    }

    /// Go through `e`, and find what it can be when it is a whole number.
    fn value(&mut self, e: &mut Expr, st: &mut State) -> Option<Range> {
        let any = range_of(&e.ty);
        let given = std::mem::take(&mut self.given);
        let mut made = Shape::Any;

        if let Some((place, list)) = lengths::pushed(e) {
            let place = place.clone();
            let Kind::Call(_, xs) = &mut e.kind else { unreachable!("a `push`") };
            self.value(&mut xs[1], st);
            self.puts(&place, Shape::Any);
            st.facts.grow(&list, 1);
            self.made = if st.is_over { Shape::Never } else { Shape::Any };
            return None;
        }

        let found = match &mut e.kind {
            Kind::Int(n) => n.to_string().parse().ok().map(|n| (n, n)),
            Kind::Local(name) => {
                made = self.fixed.get(name).cloned().unwrap_or_default();
                st.ranges.get(name).copied()
            }
            Kind::Copy(x) | Kind::Ref(x) | Kind::Deref(x) => {
                let found = self.value(x, st);
                made = self.shape(x, st);
                found
            }
            Kind::Move(x) => {
                let found = self.value(x, st);
                made = self.shape(x, st);
                end_lists(x, st);
                found
            }
            Kind::RefMut(x) => {
                let found = self.value(x, st);
                self.puts(x, Shape::Any);
                end_lists(x, st);
                found
            }
            Kind::Field(of, name) => {
                self.value(of, st);
                made = match (&self.made, name.parse::<usize>()) {
                    (Shape::Tuple(xs), Ok(i)) => xs.get(i).cloned().unwrap_or_default(),
                    _ => self.field(of, name),
                };
                let found = made.number();
                let place = lengths::path(e).filter(|_| any.is_some());
                place.and_then(|place| st.facts.number_at(&place)).or(found)
            }
            Kind::Index(_, places) if matches!(places.ty, Ty::Range(_)) => {
                self.operands(e, st);
                None
            }
            Kind::Index(_, index) => {
                if self.claims.is_none() {
                    lengths::checked_index(index);
                }

                let shapes = self.operands(e, st);
                let Kind::Index(list, index) = &mut e.kind else { unreachable!() };

                if self.claims.is_none() {
                    self.settle_index(list, index, shapes[1].number(), st);
                }

                self.note_index(list, index, st);
                made = shapes[0].item();
                made.number()
            }
            Kind::Arith(op, a, b, fits) => {
                let (x, y) = (self.value(a, st), self.value(b, st));
                self.note_numbers(*op, &e.span, [(a, x), (b, y)], st);
                let found = self.calculated(*op, (a, x), (b, y), st);
                let found = self.settle(*op, found, any, fits);

                if matches!(op, BinOp::Shr | BinOp::WrapShl) && !matches!(b.kind, Kind::Int(_)) {
                    *fits = y.zip(any).is_some_and(|(y, any)| within(y, (0, bits(any) - 1)));
                }

                st.facts.both(e, found)
            }
            Kind::Neg(x) => self.value(x, st).map(|x| (-x.1, -x.0)).filter(|_| any.is_some()),
            Kind::Std(name, xs) if is_of_number(name) => {
                let args: Vec<_> = xs.iter_mut().map(|x| self.value(x, st)).collect();
                of_number(name, &args, any)
            }
            // What an `unsafe` function needs is true: its callers vouch for it.
            Kind::Std("assert" | "debug_check", xs) => {
                self.value(&mut xs[0], st);
                self.learn(&mut xs[0], true, st);
                None
            }
            Kind::Std("vector.part", xs) if self.claims.is_none() => {
                lengths::checked_index(&mut xs[1]);
                self.operands(e, st);
                let Kind::Std(_, xs) = &mut e.kind else { unreachable!() };
                self.settle_part(xs, st);
                None
            }
            Kind::Std(name, _) => {
                let name = *name;
                let shapes = self.operands(e, st);
                made = calls::made_by(name, &shapes);

                if let ("steps.enumerate", Kind::Std(_, xs)) = (name, &e.kind) {
                    let last = (self.most_items(&xs[0], st) - 1).max(0);
                    made = Shape::steps(Shape::Tuple(vec![Shape::Number((0, last)), shapes[0].item()]));
                }

                if name == crate::constants::LENT {
                    made = shapes[0].clone();
                }

                made.number()
            }
            Kind::Call(name, _) => {
                let name = name.clone();
                let shapes = self.operands(e, st);
                made = self.calls(&name, &shapes);
                let Kind::Call(_, xs) = &e.kind else { unreachable!() };

                if name == "vector_filled" {
                    let count = shapes[0].number().map_or(0, |n| n.0.max(0));
                    made = Shape::List(Box::new(shapes[1].clone()), count);
                }

                match (self.length(e, st), any) {
                    (Some(length), _) => Some(length),
                    (_, None) => None,
                    _ => {
                        let found = self.known_call(&name, xs, st);
                        narrower(found, made.number())
                    }
                }
            }
            Kind::Tuple(_) => {
                made = Shape::Tuple(self.operands(e, st));
                None
            }
            Kind::Vector(xs) => {
                let count = xs.len() as i128;
                let item = self.operands(e, st).into_iter().fold(Shape::Never, Shape::or);
                made = Shape::List(Box::new(item), count);
                None
            }
            Kind::Range(_, _, inclusive) => {
                let more = i128::from(!*inclusive);
                let shapes = self.operands(e, st);

                if let [Shape::Number(a), Shape::Number(b)] = shapes[..] {
                    let numbers = (a.0, b.1 - more);
                    let item = if numbers.0 > numbers.1 { Shape::Never } else { Shape::Number(numbers) };
                    made = Shape::steps(item);
                }

                None
            }
            Kind::Struct(fields) => {
                let names: Vec<_> = fields.iter().map(|f| f.0.clone()).collect();
                let shapes = self.operands(e, st);
                names.into_iter().zip(shapes).for_each(|(name, shape)| self.fills(&e.ty, &name, shape));
                None
            }
            Kind::Update(_, fields) => {
                let names: Vec<_> = fields.iter().map(|f| f.0.clone()).collect();
                let shapes = self.operands(e, st).split_off(1);
                names.into_iter().zip(shapes).for_each(|(name, shape)| self.fills(&e.ty, &name, shape));
                None
            }
            Kind::Variant(name, _) if matches!(e.ty, Ty::Option(_)) => {
                let is_none = name == "None";
                let inside = self.operands(e, st).pop();
                made = Shape::Option(Box::new(if is_none { Shape::Never } else { inside.unwrap_or_default() }));
                None
            }
            Kind::And(a, b) => {
                self.value(a, st);
                let mut short = st.clone();
                self.learn(a, false, &mut short);
                self.learn(a, true, st);
                self.value(b, st);
                st.join(short);
                None
            }
            Kind::Or(a, b) => {
                self.value(a, st);
                let mut short = st.clone();
                self.learn(a, true, &mut short);
                self.learn(a, false, st);
                self.value(b, st);
                st.join(short);
                None
            }
            Kind::If(test, then, other) => {
                self.value(test, st);
                let mut otherwise = st.clone();
                self.learn(test, true, st);
                self.value(then, st);
                let a = std::mem::take(&mut self.made);
                self.learn(test, false, &mut otherwise);
                self.made = Shape::Any;
                other.iter_mut().for_each(|x| _ = self.value(x, &mut otherwise));
                made = a.or(std::mem::take(&mut self.made));
                st.join(otherwise);
                made.number()
            }
            Kind::Match(subject, arms) => {
                self.value(subject, st);
                let matched = self.shape(subject, st);
                made = Shape::Never;
                let mut after = State { is_over: true, ..State::default() };
                let mut changed = Names::default();
                arms.iter_mut().filter_map(|arm| arm.guard.as_mut()).for_each(|g| changed.read(&mut g.1, false));
                let is_same = changed.assigned.is_empty() && changed.lists.is_empty();

                for arm in arms {
                    let mut inside = st.clone();

                    if is_same {
                        self.learn_pattern(subject, &arm.pat, true, &mut inside);
                    }

                    if let Some((pat, guard)) = &mut arm.guard {
                        self.bind(pat, &matched, &mut inside);
                        self.value(guard, &mut inside);
                        // The next arm comes after a guard that is false, or
                        // after a pattern that doesn't match.
                        st.join(inside.clone());
                    }

                    self.bind(&arm.pat, &matched, &mut inside);
                    self.value(&mut arm.body, &mut inside);
                    made = made.or(std::mem::take(&mut self.made));
                    after.join(inside);

                    if is_same && arm.guard.is_none() {
                        self.learn_pattern(subject, &arm.pat, false, st);
                    }
                }

                *st = after;
                made.number()
            }
            Kind::Block(stmts, last) => {
                stmts.iter_mut().for_each(|s| self.stmt(s, st));
                let found = last.as_mut().and_then(|x| self.value(x, st));
                made = if last.is_some() { std::mem::take(&mut self.made) } else { Shape::Any };
                found
            }
            Kind::Closure { .. } | Kind::Scope(..) => {
                let params = if let Kind::Closure { params, .. } = &e.kind { params.clone() } else { vec![] };
                let (Kind::Closure { body, .. } | Kind::Scope(_, body)) = &mut e.kind else { unreachable!() };
                // It runs later, when a name that changes may have changed.
                let mut inside = State::default();
                let is_fixed = |name: &String| !self.names.assigned.contains(name);
                inside.ranges = st.ranges.iter().filter(|r| is_fixed(r.0)).map(|(n, r)| (n.clone(), *r)).collect();
                inside.facts = st.facts.clone();
                inside.facts.forget(&self.names.assigned);
                inside.facts.end(&self.names.lists);
                let (loops, added) = (std::mem::take(&mut self.loops), std::mem::take(&mut self.added));
                let returns = self.returns.take();
                let gives = self.gives.replace(Shape::Never);

                for (i, (name, ty)) in params.into_iter().enumerate() {
                    let shape = given.get(i).cloned().unwrap_or_default();
                    self.bind(&Pat::Bind(name, ty, false), &shape, &mut inside);
                }

                self.value(body, &mut inside);
                made = std::mem::take(&mut self.made).or(self.gives.take().unwrap_or_default());
                (self.loops, self.added, self.returns, self.gives) = (loops, added, returns, gives);

                // It has what it changes from here on.
                let mut changed = Names::default();
                changed.read(body, false);
                st.facts.end(&changed.lists);
                None
            }
            Kind::Inline(body) => {
                let around = (self.returns.replace(Vec::new()), self.gives.replace(Shape::Never));
                self.value(body, st);
                made = std::mem::take(&mut self.made).or(self.gives.take().unwrap_or_default());
                let returns = self.returns.take();
                (self.returns, self.gives) = around;
                returns.into_iter().flatten().for_each(|s| st.join(s));
                made.number()
            }
            Kind::Return(x) => {
                self.value(x, st);
                let shape = std::mem::take(&mut self.made);
                self.gives = self.gives.take().map(|gives| gives.or(shape));

                if let Some(returns) = &mut self.returns {
                    returns.push(st.clone());
                }

                st.over()
            }
            Kind::Exit(code) => {
                self.value(code, st);
                st.over()
            }
            Kind::Break => {
                self.loops.last_mut().expect("a loop").exits.push(st.clone());
                st.over()
            }
            Kind::Continue => {
                self.loops.last_mut().expect("a loop").nexts.push(st.clone());
                st.over()
            }
            _ => {
                match &e.kind {
                    Kind::InRust { name, .. } => st.rebind(name),
                    Kind::Keeping(values, _) => values.iter().for_each(|v| st.rebind(&v.0)),
                    _ => {}
                }

                self.operands(e, st);
                None
            }
        };

        // What doesn't fit has stopped the program.
        let found = any.map(|any| found.map_or(any, |r| (r.0.clamp(any.0, any.1), r.1.clamp(any.0, any.1))));

        if let Some(claims) = &mut self.claims {
            claims.add(e, found.filter(|_| !st.is_over));
        }

        self.made = match (found, &e.kind) {
            _ if st.is_over => Shape::Never,
            // Who has the borrow can change it.
            (_, Kind::RefMut(_)) => Shape::Any,
            // A function that gives a number, and not a number.
            (_, Kind::Closure { .. } | Kind::Scope(..)) => made,
            (Some(r), _) => Shape::Number(r),
            (None, _) if matches!(e.ty.strip(), Ty::Int(_)) => Shape::Any,
            _ => made,
        };

        found
    }

    /// Go through the parts of `e`. Rust doesn't always run them in the order in
    /// which they are written: `rows[i + 1].push x` works out `x` first. So when
    /// one of them changes a name, the others know nothing about it. Gives what
    /// each of them is.
    fn operands(&mut self, e: &mut Expr, st: &mut State) -> Vec<Shape> {
        let (mut count, mut changed) = (0, Names::default());
        e.parts(&mut |x| {
            count += 1;

            // Nobody else can use a list that is moved away here, before or after.
            let is_moved =
                matches!(&x.kind, Kind::Move(list) if matches!(x.ty, Ty::Vector(_)) && lengths::path(list).is_some());

            if !is_moved && !(self.names.assigned.is_empty() && self.names.lists.is_empty()) {
                changed.read(x, false);
            }
        });

        if count < 2 {
            changed = Names::default();
        }

        let method = if let Kind::Std(name, _) = &e.kind { Some(*name) } else { None };
        let mut shapes = Vec::new();

        e.parts(&mut |x| {
            st.forget(&changed);

            if let (Some(method), Kind::Closure { .. }) = (method, &x.kind) {
                self.given = calls::given_by(method, &shapes);
            }

            self.value(x, st);
            shapes.push(self.shape(x, st));
        });
        st.forget(&changed);
        shapes
    }

    /// What `x` is, which `value` just went through.
    fn shape(&mut self, x: &Expr, st: &State) -> Shape {
        let made = std::mem::take(&mut self.made);

        if !matches!(x.ty.strip(), Ty::Vector(_)) || matches!(x.kind, Kind::RefMut(_)) || made == Shape::Never {
            return made;
        }

        match (made, self.least(x, st)) {
            (Shape::List(item, count), least) => Shape::List(item, count.max(least)),
            (made, 0) => made,
            (_, least) => Shape::List(Box::default(), least),
        }
    }

    /// `a op b`, if it could be any size.
    fn calculated(
        &self,
        op: BinOp,
        (a, x): (&Expr, Option<Range>),
        (b, y): (&Expr, Option<Range>),
        st: &State,
    ) -> Option<Range> {
        let (least, most) = arith(op, x?, y?)?;
        let known = if op == BinOp::Sub { self.difference(a, b, st) } else { None };
        Some(known.map_or((least, most), |known| (least.max(known), most.max(known))))
    }

    /// What a call of `len` can give.
    fn length(&self, e: &Expr, st: &State) -> Option<Range> {
        let Kind::Call(name, xs) = &e.kind else { return None };

        match name.as_str() {
            "map_len" => return Some((0, LONGEST)),
            "vector_len" if !self.takes_memory(xs[0].ty.strip()) => return None,
            "vector_len" | "string_len" => {}
            _ => return None,
        }

        if let Some(count) = lengths::written(&xs[0]) {
            return Some((count, count));
        }

        Some((lengths::measured(e).map_or(0, |list| st.facts.least(&list)).min(LONGEST), LONGEST))
    }

    /// `fits` becomes true if `op` needs no check. What it gives then.
    fn settle(&self, op: BinOp, found: Option<Range>, any: Option<Range>, fits: &mut bool) -> Option<Range> {
        let is_whole = found.zip(any).is_some_and(|(found, any)| within(found, any));
        let is_checked = matches!(op, BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Shl);
        *fits = is_whole && is_checked;
        found.filter(|_| is_whole || is_checked)
    }

    fn takes_memory(&self, of: &Ty) -> bool {
        matches!(of, Ty::Vector(item) if self.empty.takes_memory(item))
    }

    /// How many items these steps give at most.
    fn most_items(&self, steps: &Expr, st: &State) -> i128 {
        let Kind::Std(name, xs) = &steps.kind else {
            let is_stored = matches!(steps.ty.strip(), Ty::Map(..)) || self.takes_memory(steps.ty.strip());
            return if is_stored { LONGEST } else { MOST_COUNTED };
        };

        match name.trim_end_matches("_copied") {
            "items.range" => {
                let (Kind::Range(a, b, _), Ty::Range(item)) = (&xs[0].kind, &xs[0].ty) else { return MOST_COUNTED };
                let ends = self.known(a, st).zip(self.known(b, st)).map(|(a, b)| (a.0, b.1));
                let Some((first, last)) = ends.or_else(|| range_of(item)) else { return MOST_COUNTED };
                (last - first + 1).clamp(0, MOST_COUNTED)
            }
            // The ones of the library go through a text or a list.
            "steps.next" if name_of(&xs[0].ty).is_some_and(|name| crate::link::is_of_library(&name)) => LONGEST,
            "steps.zip" | "steps.zip_in_turn" => self.most_items(&xs[0], st).min(self.most_items(&xs[1], st)),
            "items.copied"
            | "items.borrowed"
            | "items.owned"
            | "steps.entries"
            | "steps.keys"
            | "steps.values"
            | "steps.map"
            | "steps.filter"
            | "steps.filter_map"
            | "steps.enumerate"
            | "steps.inspect"
            | "steps.scan"
            | "steps.skip"
            | "steps.skip_while"
            | "steps.take"
            | "steps.take_while"
            | "steps.step_by"
            | "steps.reversed"
            | "steps.reversed_later"
            | "steps.chunks"
            | "steps.chunks_of"
            | "steps.windows"
            | "steps.windows_of" => self.most_items(&xs[0], st),
            _ => MOST_COUNTED,
        }
    }

    fn stmt(&mut self, s: &mut Stmt, st: &mut State) {
        match s {
            Stmt::Let { pat, value, else_ } => {
                let found = self.value(value, st);
                let shape = self.shape(value, st);

                if let Some(e) = else_ {
                    self.value(e, &mut st.clone());
                }

                let rooms = self.rooms(value, st);
                self.bind(pat, &shape, st);

                if let Pat::Bind(name, ty, _) = pat {
                    match ty {
                        Ty::Int(_) => self.set_rooms(name, rooms, st),
                        _ => self.learn_length(name, value, st),
                    }
                }

                if let Pat::Bind(name, Ty::Int(_), _) = pat {
                    for upper in [false, true] {
                        if let Some(bound) = self.offset(value, upper) {
                            self.offsets.insert((name.clone(), upper), bound);
                        }
                    }

                    self.set(name, found, st);
                }
            }
            Stmt::Assign(place, value) => {
                let found = self.value(value, st);
                let shape = self.shape(value, st);
                let rooms = self.rooms(value, st);
                self.value(place, st);
                self.puts(place, shape);
                end_lists(place, st);
                self.remember(place, found, st);

                if let (Kind::Local(name), Ty::Int(_)) = (&place.kind, &place.ty) {
                    self.set(name, found, st);
                    self.set_rooms(name, rooms, st);
                    self.added.insert(name.clone(), None);
                }
            }
            Stmt::Update(place, op, value, span, fits) => {
                let by = self.value(value, st);
                let before = self.value(place, st);
                self.note_numbers(*op, span, [(place, before), (value, by)], st);
                let rooms = before
                    .zip(by)
                    .map(|(a, b)| lengths::rooms_after(*op, (self.rooms(place, st), a), (self.rooms(value, st), b)));
                let found = self.calculated(*op, (place, before), (value, by), st);
                let found = self.settle(*op, found, range_of(&place.ty), fits);
                self.puts(place, found.map_or(Shape::Any, Shape::Number));
                end_lists(place, st);
                self.remember(place, found, st);

                if let (Kind::Local(name), Ty::Int(_)) = (&place.kind, &place.ty) {
                    self.set(name, found, st);
                    self.set_rooms(name, rooms.unwrap_or_default(), st);

                    let by = match op {
                        BinOp::Add => by,
                        BinOp::Sub => by.map(|by| (-by.1, -by.0)),
                        _ => None,
                    };

                    self.add(name, by);
                }
            }
            Stmt::For { pat, iter, body, .. } => self.for_loop(pat, iter, body, st),
            Stmt::While(test, body) => {
                let mut changed = Names::default();
                changed.read(test, false);
                changed.read(body, false);
                self.repeat(st, changed, None, &mut |p, st| {
                    p.value(test, st);
                    let mut done = st.clone();
                    p.learn(test, false, &mut done);
                    p.learn(test, true, st);
                    p.value(body, st);
                    done
                });
            }
            Stmt::Expr(e) => {
                self.value(e, st);
            }
        }
    }

    /// A field has this number now.
    fn remember(&self, place: &Expr, found: Option<Range>, st: &mut State) {
        if let (Kind::Field(..), Ty::Int(_), Some(found)) = (&place.kind, &place.ty, found) {
            if let Some(path) = lengths::path(place).filter(|path| !self.names.has_address(path)) {
                st.facts.set_number_at(path, found);
            }
        }
    }

    fn set(&self, name: &str, r: Option<Range>, st: &mut State) {
        st.set(name, r.filter(|_| !self.names.shared.contains(name)));
    }

    /// A round of the loop adds `by` to `name`, maybe.
    fn add(&mut self, name: &str, by: Option<Range>) {
        let all = self.added.entry(name.to_string()).or_insert(Some((0, 0)));
        *all = all.zip(by).and_then(|(all, by)| arith(BinOp::Add, all, (by.0.min(0), by.1.max(0))));
    }

    /// A lower or upper bound relative to a fixed local. For example,
    /// max(0, x - 1)..min(width, x + 2) has at most three items.
    fn offset(&self, e: &Expr, upper: bool) -> Option<(String, i128)> {
        let literal = |e: &Expr| match &e.kind {
            Kind::Int(n) => n.to_string().parse::<i128>().ok(),
            _ => None,
        };

        match &e.kind {
            Kind::Local(x) if !self.names.assigned.contains(x) && !self.names.shared.contains(x) => {
                Some(self.offsets.get(&(x.clone(), upper)).cloned().unwrap_or((x.clone(), 0)))
            }
            Kind::Copy(x) | Kind::Ref(x) => self.offset(x, upper),
            Kind::Arith(op @ (BinOp::Add | BinOp::Sub), a, b, _) => {
                let (x, by) = self.offset(a, upper)?;
                let n = literal(b)?;
                Some((x, if *op == BinOp::Add { by.checked_add(n)? } else { by.checked_sub(n)? }))
            }
            Kind::Std("int.min", xs) if upper => self.offset(&xs[1], true).or_else(|| self.offset(&xs[0], true)),
            Kind::If(test, yes, Some(no)) if !upper && literal(no) == Some(0) => {
                // In the other arm x <= k, so zero is at least x - k.
                let Kind::Compare(BinOp::Gt, x, k) = &test.kind else { return None };
                let Kind::Ref(k) = &k.kind else { return None };
                let (base, shift) = self.offset(x, false)?;
                let (other, by) = self.offset(yes, false)?;
                (base == other).then_some((base, by.min(shift.checked_sub(literal(k)?)?)))
            }
            _ => None,
        }
    }

    /// The numbers that a loop from `a` to `b` goes through, and how many they are at most.
    fn numbers(
        &mut self,
        a: &mut Expr,
        b: &mut Expr,
        inclusive: bool,
        rooms: &mut lengths::Rooms,
        st: &mut State,
    ) -> (Option<Range>, Option<i128>) {
        let width = self.offset(a, false).zip(self.offset(b, true)).and_then(|((x, lo), (y, hi))| {
            (x == y).then_some(hi.checked_sub(lo)?.checked_add(i128::from(inclusive))?.max(0))
        });
        let first = self.value(a, st);
        let last = self.value(b, st);
        *rooms = lengths::shifted(self.rooms(b, st), i128::from(!inclusive));
        let end = last.map(|b| if inclusive { b.1 } else { b.1 - 1 });
        let item = first.zip(end).map(|(a, end)| (a.0, end)).filter(|r| r.0 <= r.1);
        (item, width.or_else(|| item.map(|r| r.1 - r.0 + 1)))
    }

    fn for_loop(&mut self, pat: &mut Pat, iter: &mut Iter, body: &mut Expr, st: &mut State) {
        let mut rooms = lengths::Rooms::new();
        let mut filled = lengths::Rooms::new();
        let mut shape = Shape::Any;
        let mut least = 0;
        let (item, times) = match iter {
            Iter::Range(a, b, inclusive) => {
                let found = self.numbers(a, b, *inclusive, &mut rooms, st);
                // Then working out one end doesn't change the other.
                let is_plain = lengths::is_plain(a) && lengths::is_plain(b);
                let ends = self.known(a, st).zip(self.known(b, st)).filter(|_| is_plain);
                least = ends.map_or(0, |(a, b)| b.0 - a.1 + i128::from(*inclusive));
                found
            }
            Iter::Items(x) => match range_backwards(x) {
                Some((a, b, inclusive)) => self.numbers(a, b, inclusive, &mut rooms, st),
                None => {
                    self.value(x, st);
                    shape = self.shape(x, st);
                    least = shape.count();
                    shape = shape.item();
                    // The steps of a chain aren't in the memory.
                    let is_stored = !matches!(x.kind, Kind::Std(..) | Kind::Each(..));
                    let list = matches!(x.ty.strip(), Ty::Vector(_)).then(|| lengths::path(x)).flatten();
                    filled.extend(list.filter(|list| !self.names.has_address(list)).map(|list| (list.into(), 1)));
                    (None, (is_stored && self.takes_memory(x.ty.strip())).then_some(LONGEST))
                }
            },
            Iter::User(x, next) => {
                self.value(x, st);
                shape = self.talk.ask(Place::Result(next.clone()), self.others).inside();
                (None, None)
            }
            Iter::Rust(x, _) => {
                self.value(x, st);
                (None, None)
            }
        };

        let mut changed = Names::default();
        changed.read(body, false);
        // They were found before the first round.
        let ends = |list: &str| {
            changed.shorter.iter().any(|c| lengths::is_related(c, list))
                || lengths::is_number_in(list, &changed.assigned)
        };
        rooms.retain(|(list, _)| !ends(list));
        filled.retain(|(list, _)| !ends(list));
        // Each round adds as many items to these.
        let longer: Vec<(String, i128)> = lengths::pushes_of_each_round(body)
            .into_iter()
            .filter(|(list, _)| least > 0 && !changed.shorter.iter().any(|c| lengths::is_related(c, list)))
            .map(|(list, count)| {
                let all = st.facts.least(&list) + least.min(LONGEST) * count;
                (list, all.min(LONGEST))
            })
            .collect();
        self.repeat(st, changed, times, &mut |p, st| {
            let done = st.clone();
            p.bind(pat, &shape, st);
            // There is a round, so there is an item.
            p.learn_least(0, &filled, st);

            if let Pat::Bind(name, Ty::Int(_), _) = pat {
                p.set(name, item.or(shape.number()), st);
                p.set_rooms(name, rooms.clone(), st);
            }

            if let Some((first, _)) = item {
                p.learn_least(first, &rooms, st);
            }

            p.value(body, st);
            done
        });

        for (list, count) in longer {
            self.learn_count(Some(list), count, st);
        }
    }

    /// A loop that changes `changed`, and goes round at most `times`. `round`
    /// goes through it, and gives what is known when it is done.
    fn repeat(
        &mut self,
        st: &mut State,
        changed: Names,
        times: Option<i128>,
        round: &mut dyn FnMut(&mut Self, &mut State) -> State,
    ) {
        let around = std::mem::take(&mut self.added);
        let returned = self.returns.as_ref().map_or(0, Vec::len);
        let (said, gives) = (self.talk.said.len(), self.gives.clone());
        let mut start = st.clone();
        start.forget_in_loop(&changed);
        let (end, mut after) = self.round(&start, round);
        // Each round starts with what stood before the loop, or with what the
        // round before it left.
        let mut known = st.clone();
        known.join(end);
        let total = |by: Option<Range>, times: Option<i128>| {
            by.zip(times).and_then(|(by, times)| arith(BinOp::Mul, by, (times, times)))
        };
        // At the start of a round, at least one of them is still to come.
        let before = times.map(|times| (times - 1).max(0));
        let mut ends = Vec::new();

        for name in &changed.assigned {
            let by = self.added.get(name).copied().flatten();
            let Some(first) = st.ranges.get(name) else { continue };
            let after = |times| total(by, times).and_then(|by| arith(BinOp::Add, *first, by));

            if let Some((start, end)) = after(before).zip(after(times)) {
                let now = known.ranges.get(name).copied();
                let both = |all: Range| now.map_or(all, |now| (now.0.max(all.0), now.1.min(all.1)));
                known.ranges.insert(name.clone(), both(start));
                ends.push((name, both(end)));
            }
        }

        if self.loops.len() < DEEP && known.size() > start.size() {
            self.added.clear();
            // The second reading finds the same ones, and knows more.
            self.returns.iter_mut().for_each(|all| all.truncate(returned));
            self.talk.said.truncate(said);
            self.gives = gives;
            after = self.round(&known, round).1;

            // What is known there is from the start of the last round.
            for (name, end) in ends {
                let all = after.ranges.get(name).map(|r| (r.0.min(end.0), r.1.max(end.1)));
                after.set(name, all);
            }
        }

        *st = after;
        let added = std::mem::replace(&mut self.added, around);

        for (name, by) in added {
            let by = if by == Some((0, 0)) { by } else { total(by, times) };
            self.add(&name, by);
        }
    }

    /// One round from `start`: what is known at its end, and after the loop.
    fn round(&mut self, start: &State, round: &mut dyn FnMut(&mut Self, &mut State) -> State) -> (State, State) {
        self.loops.push(Loop { exits: Vec::new(), nexts: Vec::new() });
        let mut end = start.clone();
        let mut after = round(self, &mut end);
        let Loop { exits, nexts } = self.loops.pop().expect("pushed above");
        nexts.into_iter().for_each(|s| end.join(s));
        exits.into_iter().for_each(|s| after.join(s));
        (end, after)
    }

    /// `test` is true here, or false.
    fn learn(&self, test: &mut Expr, is_true: bool, st: &mut State) {
        let mut changed = Names::default();
        changed.read(test, false);

        if changed.assigned.is_empty() {
            // It may read a length before it changes it, and again after that.
            st.facts.end(&changed.lists);
            self.learn_apart(test, is_true, &changed.lists, st);
        }
    }

    /// What each part of `test` says, but nothing that one part says about `changed` helps with
    /// the next.
    fn learn_apart(&self, test: &Expr, is_true: bool, changed: &HashSet<String>, st: &mut State) {
        match &test.kind {
            _ if changed.is_empty() => self.learn_from(test, is_true, st),
            Kind::Not(x) => self.learn_apart(x, !is_true, changed, st),
            Kind::Copy(x) => self.learn_apart(x, is_true, changed, st),
            Kind::Block(stmts, Some(last)) if stmts.is_empty() => self.learn_apart(last, is_true, changed, st),
            Kind::And(a, b) if is_true => {
                self.learn_apart(a, true, changed, st);
                self.learn_apart(b, true, changed, st);
            }
            Kind::Or(a, b) if !is_true => {
                self.learn_apart(a, false, changed, st);
                self.learn_apart(b, false, changed, st);
            }
            _ => {
                self.learn_from(test, is_true, st);
                st.facts.end(changed);
            }
        }
    }

    fn learn_from(&self, test: &Expr, is_true: bool, st: &mut State) {
        use BinOp::*;

        match &test.kind {
            Kind::Bool(b) => st.is_over |= *b != is_true,
            Kind::Not(x) => self.learn_from(x, !is_true, st),
            Kind::Copy(x) => self.learn_from(x, is_true, st),
            Kind::Block(stmts, Some(last)) if stmts.is_empty() => self.learn_from(last, is_true, st),
            Kind::Call(name, xs) => {
                if !is_true {
                    self.learn_not_empty(test, st);
                }

                self.learn_call(name, xs, is_true, st);
            }
            Kind::And(a, b) if is_true => {
                self.learn_from(a, true, st);
                self.learn_from(b, true, st);
            }
            Kind::Or(a, b) if !is_true => {
                self.learn_from(a, false, st);
                self.learn_from(b, false, st);
            }
            Kind::Compare(op, a, b) => {
                let (Some(ra), Some(rb)) = (self.known(a, st), self.known(b, st)) else { return };

                let op = match (op, is_true) {
                    (Lt, true) | (Ge, false) => Lt,
                    (Le, true) | (Gt, false) => Le,
                    (Gt, true) | (Le, false) => Gt,
                    (Ge, true) | (Lt, false) => Ge,
                    (Eq, true) | (Ne, false) => Eq,
                    // `xs.len != 0`
                    _ if rb == (ra.0, ra.0) => Gt,
                    _ if ra == (rb.0, rb.0) => Lt,
                    _ => return,
                };

                let least = |r: Range, more: i128| (r.0 + more, i128::MAX);
                let most = |r: Range, less: i128| (i128::MIN, r.1 - less);

                let (for_a, for_b) = match op {
                    Lt => (most(rb, 1), least(ra, 1)),
                    Le => (most(rb, 0), least(ra, 0)),
                    Gt => (least(rb, 1), most(ra, 1)),
                    Ge => (least(rb, 0), most(ra, 0)),
                    _ => (rb, ra),
                };

                match (lengths::is_still(a), lengths::is_still(b)) {
                    (true, true) => {
                        self.limit(a, for_a, st);
                        self.limit(b, for_b, st);
                    }
                    (true, false) => return self.limit(a, for_a, st),
                    (false, true) => return self.limit(b, for_b, st),
                    (false, false) => return,
                }

                match op {
                    Lt => self.learn_rooms(a, b, 1, st),
                    Le => self.learn_rooms(a, b, 0, st),
                    Gt => self.learn_rooms(b, a, 1, st),
                    Ge => self.learn_rooms(b, a, 0, st),
                    _ => {
                        self.learn_rooms(a, b, 0, st);
                        self.learn_rooms(b, a, 0, st);
                    }
                }
            }
            _ => {}
        }
    }

    /// `e` is in this range, so what it is made of has limits too.
    fn limit(&self, e: &Expr, to: Range, st: &mut State) {
        match &e.kind {
            Kind::Copy(x) | Kind::Move(x) | Kind::Ref(x) => self.limit(x, to, st),
            Kind::Local(name) if matches!(e.ty, Ty::Int(_)) => {
                let Some(now) = self.known(e, st) else { return };
                let both = (now.0.max(to.0), now.1.min(to.1));

                if both.0 <= both.1 {
                    self.set(name, Some(both), st);
                }
            }
            Kind::Arith(op @ (BinOp::Add | BinOp::Sub), a, b, _) => {
                let (Some(ra), Some(rb)) = (self.known(a, st), self.known(b, st)) else { return };
                let minus = |x: Range, y: Range| (x.0.saturating_sub(y.1), x.1.saturating_sub(y.0));
                let plus = |x: Range, y: Range| (x.0.saturating_add(y.0), x.1.saturating_add(y.1));

                if *op == BinOp::Add {
                    self.limit(a, minus(to, rb), st);
                    self.limit(b, minus(to, ra), st);
                } else {
                    self.limit(a, plus(to, rb), st);
                    self.limit(b, minus(ra, to), st);
                }

                if self.is_of_locals(e) {
                    st.facts.limit(e, to);
                }
            }
            Kind::Arith(..) if self.is_of_locals(e) => st.facts.limit(e, to),
            Kind::Field(..) if matches!(e.ty, Ty::Int(_)) => {
                let Some(now) = self.known(e, st) else { return };
                let both = (now.0.max(to.0), now.1.min(to.1));
                self.remember(e, Some(both).filter(|r| r.0 <= r.1), st);
            }
            _ => {}
        }
    }

    /// Is it made of numbers in variables that only change where that is written?
    fn is_of_locals(&self, e: &Expr) -> bool {
        match &e.kind {
            Kind::Int(_) => true,
            Kind::Local(name) => matches!(e.ty, Ty::Int(_)) && !self.names.shared.contains(name),
            Kind::Copy(x) => self.is_of_locals(x),
            Kind::Arith(_, a, b, _) => self.is_of_locals(a) && self.is_of_locals(b),
            _ => false,
        }
    }

    /// As `value`, for an expression that it went through already. What it read before it changed
    /// that isn't known any more.
    fn known(&self, e: &Expr, st: &State) -> Option<Range> {
        let any = range_of(&e.ty)?;

        let found = match &e.kind {
            Kind::Copy(x) => self.known(x, st),
            Kind::Call(name, _) if !lengths::is_still(e) => {
                self.talk.ask(Place::Result(name.clone()), self.others).number()
            }
            _ if !lengths::is_still(e) => None,
            Kind::Int(n) => n.to_string().parse().ok().map(|n| (n, n)),
            Kind::Local(name) => st.ranges.get(name).copied(),
            Kind::Move(x) | Kind::Ref(x) | Kind::Deref(x) => self.known(x, st),
            Kind::Field(of, name) => {
                let place = lengths::path(e).and_then(|place| st.facts.number_at(&place));
                place.or_else(|| self.field(of, name).number())
            }
            Kind::Arith(op, a, b, _) => {
                let (a, b) = (self.known(a, st), self.known(b, st));
                let found = a.zip(b).and_then(|(a, b)| arith(*op, a, b));
                st.facts.both(e, self.settle(*op, found, Some(any), &mut false))
            }
            Kind::Neg(x) => self.known(x, st).map(|x| (-x.1, -x.0)),
            Kind::Std(name, xs) if is_of_number(name) => {
                let args: Vec<_> = xs.iter().map(|x| self.known(x, st)).collect();
                of_number(name, &args, Some(any))
            }
            Kind::Call(name, xs) => {
                let found = self.known_call(name, xs, st);
                let result = self.talk.ask(Place::Result(name.clone()), self.others);
                self.length(e, st).or_else(|| narrower(found, result.number()))
            }
            Kind::Block(stmts, Some(last)) if stmts.is_empty() => self.known(last, st),
            Kind::If(test, then, Some(other)) => {
                let either = [(then, true), (other, false)].map(|(x, is_true)| {
                    let mut inside = st.clone();
                    self.learn_from(test, is_true, &mut inside);
                    self.known(x, &inside)
                });
                let [Some(a), Some(b)] = either else { return Some(any) };
                Some((a.0.min(b.0), a.1.max(b.1)))
            }
            Kind::Match(_, arms) => {
                let all: Option<Vec<_>> = arms.iter().map(|arm| self.known(&arm.body, st)).collect();
                all.and_then(|all| all.into_iter().reduce(|a, b| (a.0.min(b.0), a.1.max(b.1))))
            }
            _ => None,
        };

        Some(found.map_or(any, |r| (r.0.clamp(any.0, any.1), r.1.clamp(any.0, any.1))))
    }
}

/// The start and the end of `(a..b).reversed`, and whether the end is in it.
fn range_backwards(steps: &mut Expr) -> Option<(&mut Expr, &mut Expr, bool)> {
    let Kind::Std("steps.reversed", xs) = &mut steps.kind else { return None };
    let Kind::Std("items.range", xs) = &mut xs[0].kind else { return None };
    let Kind::Range(a, b, inclusive) = &mut xs[0].kind else { return None };
    Some((a, b, *inclusive))
}

/// The lists in `place` may have another length from here on.
fn end_lists(place: &Expr, st: &mut State) {
    if let Some(list) = lengths::changed(place) {
        st.facts.end_list(&list);
    }
}

/// How many bits a type with this range has.
fn bits(any: Range) -> i128 {
    i128::from((any.1 - any.0).count_ones())
}

/// What both say about a number.
fn narrower(a: Option<Range>, b: Option<Range>) -> Option<Range> {
    match (a, b) {
        (Some(a), Some(b)) => Some((a.0.max(b.0), a.1.min(b.1))).filter(|r| r.0 <= r.1),
        (a, b) => a.or(b),
    }
}

/// Is it a method of a whole number that `of_number` knows?
fn is_of_number(method: &str) -> bool {
    matches!(
        method,
        "int.from"
            | "int.truncate_from"
            | "int.min"
            | "int.max"
            | "int.abs"
            | "int.count_ones"
            | "int.leading_zeros"
            | "int.trailing_zeros"
    )
}

/// What such a method can give for these numbers. `any`: all that its type has.
fn of_number(method: &str, args: &[Option<Range>], any: Option<Range>) -> Option<Range> {
    let a = args.first().copied().flatten()?;

    match method {
        "int.from" => Some(a),
        "int.truncate_from" => Some(a).filter(|a| any.is_some_and(|any| within(*a, any))),
        "int.abs" if a.0 >= 0 => Some(a),
        "int.abs" => Some(((-a.1).max(0), (-a.0).max(a.1))),
        "int.min" => args[1].map(|b| (a.0.min(b.0), a.1.min(b.1))),
        "int.max" => args[1].map(|b| (a.0.max(b.0), a.1.max(b.1))),
        // No type that has a range has more bits. One of them is set in all numbers but 0.
        _ => Some((0, if method != "int.count_ones" && (a.0 > 0 || a.1 < 0) { 63 } else { 64 })),
    }
}

fn is_unsigned(ty: &Ty) -> bool {
    range_of(ty).is_some_and(|r| r.0 == 0)
}
