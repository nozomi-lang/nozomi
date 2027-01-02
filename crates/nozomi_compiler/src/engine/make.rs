//! Turns the lowered form of a program into steps.
//!
//! It starts at `main` and takes only the functions that are needed from there. What it doesn't
//! know, it refuses with a name for it, before the program has done anything.

mod constants;
mod dyns;
mod ends;
mod functions;
mod lanes;
mod library;
mod maps;
mod patterns;
mod places;
mod types;
mod used;

use super::ends::Ends;
use super::lanes::Does;
use super::place::{From, Place, Way};
use super::show::{Format, Piece, Spec};
use super::start::{Argument, Failure, Kind as Argued, Start};
use super::steps::*;
use super::types::{Form, FormId};
use super::wide;
use crate::ast::{BinOp, Span};
use crate::core::{Arm, Expr, Iter, Kind as Is, MainArg, Part, Pat, Program, Stmt, Ty};
use crate::dyn_traits::is_dyn;
use crate::link::Sources;
use crate::rust::is_duration;
use crate::Whole;
use constants::is_of_constant;
use nozomi_syntax::table::{HashMap, HashSet, New};
use patterns::Held;

/// What is missing in the engine for a program.
pub type Made<T> = Result<T, String>;

/// The code of a program, the functions that it can start with, and what they take.
pub fn make(
    program: &Program,
    starts: &[String],
    args: &[MainArg],
    sources: &Sources,
    library: &[Span],
) -> Made<(Code, Vec<Start>, Vec<Argument>)> {
    let mut maker = Maker {
        program,
        sources,
        functions: HashMap::new(),
        left: Vec::new(),
        inside: Vec::new(),
        here: Vec::new(),
        fixed: Vec::new(),
        texts: HashMap::new(),
        written: HashMap::new(),
        kept: HashMap::new(),
        keeps: Vec::new(),
        kept_slots: 0,
        places: Vec::new(),
        depths: Vec::new(),
        depth: 0,
        deepest: 0,
        forms: Vec::new(),
        form_ids: HashMap::new(),
        nodes: HashMap::new(),
        is_parallel: false,
        sees_drops: crate::rust::order::sees_drops(program),
        ends: HashMap::new(),
        running: "",
        last_calls: None,
        names: Vec::new(),
        lent_names: Vec::new(),
        taken_borrows: Vec::new(),
        is_kept: false,
        body: None,
        keeps_all: None,
        asked: Vec::new(),
        unnamed: Vec::new(),
        lasting: Vec::new(),
        quiet: HashSet::new(),
        quiet_types: HashMap::new(),
        slots: 0,
        fixed_slots: 0,
    };
    maker.byte();

    let starts = starts.iter().map(|name| maker.start(name)).collect::<Made<_>>()?;
    let mut arguments = Vec::new();
    let mut defaults = Vec::new();

    for a in args {
        let default = match &a.default {
            Some(default) => {
                (maker.slots, maker.running) = (0, "");
                let body = maker.scoped(default)?;
                let slots = maker.slots as usize;
                defaults.push(Function {
                    name: None,
                    of_library: true,
                    is_inside: false,
                    at: 0,
                    parameters: 0,
                    slots,
                    depth: 0,
                    body,
                });
                Some(defaults.len() as u32 - 1)
            }
            None => None,
        };
        let kind = maker.argument(&a.ty)?;
        arguments.push(Argument { name: a.name.clone(), docs: a.docs.clone(), is_flag: a.flag, kind, default });
    }

    // Each of them can need more.
    let mut functions = Vec::new();

    while functions.len() < maker.left.len() {
        functions.push(maker.body_of(maker.left[functions.len()])?);
    }

    for default in arguments.iter_mut().filter_map(|a| a.default.as_mut()) {
        *default += functions.len() as u32;
    }

    functions.append(&mut defaults);
    let (has_own, is_small) = maker.facts();
    let code = Code {
        functions,
        inside: maker.inside,
        here: maker.here,
        fixed: maker.fixed,
        fixed_slots: maker.fixed_slots as usize,
        kept: maker.keeps,
        kept_slots: maker.kept_slots as usize,
        places: maker.places,
        depths: maker.depths,
        library: library.to_vec(),
        forms: maker.forms,
        has_own,
        is_small,
        is_parallel: maker.is_parallel,
        sees_drops: maker.sees_drops,
    };
    Ok((code, starts, arguments))
}

struct Maker<'p> {
    program: &'p Program,
    sources: &'p Sources,
    /// The number of each function that is needed, and those in the order of their numbers.
    functions: HashMap<&'p str, u32>,
    left: Vec<&'p str>,
    /// As in `Code`.
    inside: Vec<Function>,
    here: Vec<Here>,
    fixed: Vec<Step>,
    /// Where each text of the program is in `fixed`.
    texts: HashMap<String, u32>,
    /// The same for each list and the like that is written in it, by where its first item is.
    written: HashMap<Span, Vec<(&'p Expr, u32)>>,
    /// The number of each constant that has to be worked out.
    kept: HashMap<&'p str, u32>,
    keeps: Vec<Kept>,
    kept_slots: u32,
    places: Vec<Span>,
    depths: Vec<u16>,
    forms: Vec<Form>,
    form_ids: HashMap<Ty, FormId>,
    /// Does a type contain itself?
    nodes: HashMap<Ty, bool>,
    /// Can the program see when a value ends? And what it sees of each type.
    is_parallel: bool,
    sees_drops: bool,
    ends: HashMap<Ty, Ends>,

    // Of the function that it is in.
    /// How many steps are around the one that it makes.
    depth: u16,
    /// The most of them in this function.
    deepest: u16,
    running: &'p str,
    last_calls: Option<&'p HashSet<Span>>,
    /// Each name with its slot, the innermost last.
    names: Vec<(&'p str, u32)>,
    /// The slots that only have a borrow of what the name is: a `fun` uses a variable around it.
    lent_names: Vec<u32>,
    /// The borrows that a `fun` took out of a field, each with its way and its slot.
    taken_borrows: Vec<functions::TakenBorrow>,
    /// Is it in a chain that a name keeps? That outlives the place where it is written.
    is_kept: bool,
    /// The function that is made now.
    body: Option<&'p Expr>,
    /// Does each `fun` in it have to be a function of its own? See `keeps_all`.
    keeps_all: Option<bool>,
    /// The slots that were asked for, one after the other.
    asked: Vec<u32>,
    /// The slots of the values that end with the statement, and the values without a name that
    /// don't.
    unnamed: Vec<u32>,
    lasting: Vec<*const Expr>,
    /// The expressions in this function in which nothing ends that somebody sees, and what is known of
    /// the types.
    quiet: HashSet<*const Expr>,
    quiet_types: HashMap<Ty, bool>,
    slots: u32,
    /// How many of them the constants need.
    fixed_slots: u32,
}

impl<'p> Maker<'p> {
    fn start(&mut self, name: &'p str) -> Made<Start> {
        let f = self.program.fns.get(name).ok_or("a program without a `main`")?;
        let error = match &f.ret {
            Ty::Result(_, error) => {
                let text = self.program.error_texts.get(&**error).map(|name| self.function(name));
                Some(Failure { form: self.form(error)?, text })
            }
            _ => None,
        };
        // Nobody calls it the first time, so that is at no place where there can be a call.
        let at = self.at(&(f.body.span.start..f.body.span.start));
        Ok(Start { function: self.function(name), at, error })
    }
    fn function(&mut self, name: &'p str) -> u32 {
        *self.functions.entry(name).or_insert_with(|| {
            self.left.push(name);
            self.left.len() as u32 - 1
        })
    }

    fn body_of(&mut self, name: &'p str) -> Made<Function> {
        let f = self.program.fns.get(name).ok_or_else(|| format!("the function `{name}`"))?;

        if f.is_async {
            return Err("`async`".into());
        }
        if !f.generics.is_empty() {
            return Err(format!("the generic function `{name}`"));
        }

        (self.running, self.last_calls, self.slots) = (name, Some(&f.last_calls), 0);
        (self.depth, self.deepest) = (0, 0);
        self.names.clear();
        self.lent_names.clear();
        self.taken_borrows.clear();
        (self.body, self.keeps_all) = (Some(&f.body), None);
        self.asked.clear();
        self.unnamed.clear();
        self.lasting.clear();
        self.quiet.clear();

        if self.sees_drops {
            self.find_quiet(&f.body);
        }

        for (name, ty) in &f.params {
            self.form(ty)?;
            self.name(name);
        }

        let body = self.scope_from(0, |maker| maker.quietly(&f.body))?;
        let is_inside = self.sees_drops && self.program.types.iter().any(|def| def.drop.as_deref() == Some(name));
        let at = self.at(&f.body.span);
        let (name, parameters) = (Some(f.shown.clone()).filter(|name| !name.is_empty()), f.params.len());
        let of_library = f.written.is_none();
        let (slots, depth) = (self.slots as usize, self.deepest);
        Ok(Function { name, of_library, is_inside, at, parameters, slots, depth, body })
    }

    /// What a parameter of `main` is read as.
    fn argument(&mut self, ty: &Ty) -> Made<Argued> {
        self.form(ty)?;

        Ok(match ty {
            Ty::Str | Ty::Ref(_) if *ty.strip() == Ty::Str => Argued::Text,
            Ty::Int(_) => Argued::Whole(self.width(ty)?),
            Ty::Float("f32") => Argued::Single,
            Ty::Float(_) => Argued::Float,
            Ty::Bool => Argued::Bool,
            Ty::Char => Argued::Char,
            Ty::Option(t) => Argued::Option(Box::new(self.argument(t)?)),
            Ty::Vector(t) => Argued::Rest(Box::new(self.argument(t)?)),
            ty => return Err(format!("an argument that is a `{ty}`")),
        })
    }

    fn slot(&mut self) -> u32 {
        self.slots += 1;
        self.slots - 1
    }
    /// A slot for a new name.
    fn name(&mut self, name: &'p str) -> u32 {
        let slot = self.slot();
        self.names.push((name, slot));
        slot
    }
    fn at(&mut self, span: &Span) -> At {
        // Many steps in a row can stop at the same place.
        if self.places.last() != Some(span) {
            self.places.push(span.clone());
            self.depths.push(self.depth);
        }
        if let Some(depth) = self.depths.last_mut() {
            *depth = self.depth.max(*depth);
        }

        self.places.len() as At - 1
    }

    fn boxed(&mut self, e: &'p Expr) -> Made<Box<Step>> {
        Ok(Box::new(self.step(e)?))
    }
    fn two(&mut self, a: &'p Expr, b: &'p Expr) -> Made<Box<[Step; 2]>> {
        Ok(Box::new([self.step(a)?, self.step(b)?]))
    }
    fn steps(&mut self, all: &'p [Expr]) -> Made<Box<[Step]>> {
        all.iter().map(|e| self.step(e)).collect()
    }

    fn step(&mut self, e: &'p Expr) -> Made<Step> {
        self.depth = self.depth.saturating_add(1);
        self.deepest = self.deepest.max(self.depth);
        let step = self.step_inside(e);
        self.depth = self.depth.saturating_sub(1);
        step
    }
    fn step_inside(&mut self, e: &'p Expr) -> Made<Step> {
        Ok(match &e.kind {
            Is::Unit => Step::Empty,
            Is::Bool(b) => Step::Bool(*b),
            Is::Int(n) => match &e.ty {
                Ty::Float(_) => self.real(&e.ty, n.to_string().parse().map_err(|_| "this number")?)?,
                ty => self.number(*n, ty)?,
            },
            Is::Float(x) => self.real(&e.ty, *x)?,
            Is::Char(c) => Step::Char(*c),
            Is::Str(text) => Step::Text(text.as_str().into()),
            Is::Limit(name) => self.limit(name, &e.ty)?,

            Is::Copy(x) | Is::Move(x) if !is_place(x) || is_of_constant(x) => self.step(x)?,
            Is::Copy(x) => Step::Copy(self.place(x)?),
            // What is small stays there, which nobody sees.
            Is::Move(x) if self.stays(&x.ty) => Step::Copy(self.place(x)?),
            Is::Move(x) => Step::Take(self.place(x)?),
            Is::Local(_) | Is::Field(..) | Is::Index(..) | Is::Deref(_) => Step::Copy(self.place(e)?),
            Is::Ref(x) => self.lent(x)?,
            // It is already behind a borrow.
            Is::RefMut(x) if matches!(&x.ty, Ty::Named(name, _) if is_dyn(name)) => Step::Copy(self.place(x)?),
            // Nobody can change the constant itself.
            Is::RefMut(x) if is_of_constant(x) => {
                let value = From::Value(self.step(x)?, self.unnamed_slot(x));
                Step::Lend(Place::Far(Box::new(Way { from: value, turns: [].into() })))
            }
            Is::RefMut(x) => match self.part_to_change(x)? {
                Some(part) => part,
                None => Step::Lend(self.place(x)?),
            },

            Is::Arith(op, a, b, _) if matches!(e.ty, Ty::Lanes(..)) => {
                let does = Does::Math(math(*op)?);
                self.lanes(does, [&**a, &**b], e)?
            }
            Is::Neg(x) | Is::Not(x) if matches!(e.ty, Ty::Lanes(..)) => {
                let does = if let Is::Neg(_) = e.kind { Does::Negate } else { Does::Not };
                self.lanes(does, [&**x], e)?
            }
            Is::Arith(op, a, b, _) => self.arithmetic(*op, a, b, e)?,
            Is::Neg(x) => match &e.ty {
                Ty::Float(_) => Step::NegateReal(self.boxed(x)?),
                ty => match self.width(ty)? {
                    // `0 - x` stops with the same words.
                    width if width.is_wide() => {
                        let sides = Box::new([Step::Int(0), self.step(x)?]);
                        whole(Math::Sub, width, sides, self.at(&e.span))
                    }
                    width => Step::Negate(width, self.boxed(x)?, self.at(&e.span)),
                },
            },
            Is::Compare(op, a, b) => self.comparison(*op, a, b, &e.span)?,
            Is::And(a, b) => Step::And(Box::new([self.scoped(a)?, self.scoped(b)?])),
            Is::Or(a, b) => Step::Or(Box::new([self.scoped(a)?, self.scoped(b)?])),
            Is::Not(x) if e.ty == Ty::Bool => Step::Not(self.boxed(x)?),
            // The number with every bit turned around.
            Is::Not(x) => {
                let width = self.width(&e.ty)?;
                let sides = Box::new([self.step(x)?, Step::Int(width.cut(-1))]);
                whole(Math::Xor, width, sides, self.at(&e.span))
            }

            Is::Call(name, given) => self.call(name, given, e)?,
            Is::Std(name, given) => self.std(name, given, e)?,

            Is::Tuple(items) | Is::Vector(items) => {
                self.form(&e.ty)?;
                let items = Step::Many(self.steps(items)?);
                self.as_node(items, &e.ty)
            }
            Is::Range(a, b, is_inclusive) => self.range(a, b, *is_inclusive, e)?,
            Is::Struct(fields) => self.new_struct(fields, &e.ty)?,
            Is::Variant(name, fields) => self.new_variant(name, fields, &e.ty)?,
            Is::Update(base, fields) => {
                let base = self.step(base)?;
                let mut new = Vec::new();

                for (name, x) in fields {
                    new.push((self.field(&e.ty, name)?, self.step(x)?));
                }

                Step::Update(Box::new((base, new)))
            }
            Is::Format(parts) => Step::Format(Box::new(self.format(parts, &e.span)?)),

            Is::If(test, then, other) => {
                let (test, then) = (self.scoped(test)?, self.scoped(then)?);
                let other = other.as_ref().map_or(Ok(Step::Empty), |x| self.scoped(x))?;
                Step::If(Box::new([test, then, other]))
            }
            Is::Match(subject, arms) => self.scope(|maker| maker.choice(subject, arms))?,
            Is::Block(stmts, last) => self.scope(|maker| {
                let names = maker.names.len();
                let mut steps = Vec::with_capacity(stmts.len() + 1);

                for stmt in stmts {
                    maker.statement(&mut steps, |maker, steps| maker.stmt(stmt, steps))?;
                }

                match last {
                    Some(last) => steps.push(maker.step(last)?),
                    None => steps.push(Step::Empty),
                }

                maker.names.truncate(names);
                Ok(block(steps))
            })?,
            Is::Return(x) => Step::Return(self.boxed(x)?),
            Is::Inline(x) => Step::Inline(Box::new(self.scoped(x)?)),
            Is::Break => Step::Break,
            Is::Continue => Step::Continue,
            Is::Todo => Step::Stop("this isn't written yet".into(), self.at(&e.span)),
            Is::Exit(code) => Step::Exit(self.boxed(code)?, self.at(&e.span)),

            Is::Closure { .. } => self.new_fun(e)?,
            Is::CallValue(f, given) => self.call_value(f, given, e)?,
            Is::Dyn(x) => self.new_dyn(x, &e.ty)?,
            Is::Dispatch(_, parameters) => {
                let of = parameters.iter().map(|name| self.slot_of(name)).collect::<Made<Vec<u32>>>()?;
                self.method_of_dyn(&of, self.running, &e.span)?
            }
            Is::Ordering(_) => return Err("the ordering of an Atomic".into()),
            Is::Await(_) | Is::Scope(..) | Is::Keeping(..) => return Err("`async`".into()),
            Is::C(_) => return Err("a C library".into()),
            Is::Rust(..) | Is::FromRust(..) | Is::InRust { .. } | Is::Each(..) | Is::RustDyn(..) => {
                return Err("a crate".into())
            }
        })
    }

    fn real(&self, ty: &Ty, x: f64) -> Made<Step> {
        match ty {
            Ty::Float("f32") => Ok(Step::Single(x as f32)),
            Ty::Float(_) => Ok(Step::Float(x)),
            ty => Err(format!("a number as `{ty}`")),
        }
    }
    fn width(&self, ty: &Ty) -> Made<Width> {
        match ty {
            Ty::Int(name) => Width::of(name).ok_or_else(|| format!("the type `{name}`")),
            ty => Err(format!("a number as `{ty}`")),
        }
    }
    /// The type of the number that a Duration is multiplied with. In `time + other` there is none.
    fn factor(&self, ty: &Ty) -> Made<Width> {
        if is_duration(ty) {
            Ok(Width::U64)
        } else {
            self.width(ty)
        }
    }
    fn number(&self, n: Whole, ty: &Ty) -> Made<Step> {
        let width = self.width(ty)?;
        let n = wide::of_whole(if width.is_wide() { width } else { Width::I128 }, n);
        let n = n.ok_or_else(|| format!("this number as `{ty}`"))?;

        match i64::try_from(n) {
            Ok(n) if width.is_wide() => Ok(Step::Int(n)),
            Err(_) if width.is_wide() => Ok(Step::Big(Box::new(n))),
            _ => width.fit(n).map(Step::Int).ok_or_else(|| format!("this number as `{ty}`")),
        }
    }
    fn limit(&self, name: &str, ty: &Ty) -> Made<Step> {
        if let Ty::Float(of) = ty {
            let is_single = *of == "f32";
            return self.real(
                ty,
                match name {
                    "PI" => std::f64::consts::PI,
                    "INFINITY" => f64::INFINITY,
                    "MAX" if is_single => f32::MAX.into(),
                    "MIN" if is_single => f32::MIN.into(),
                    "MAX" => f64::MAX,
                    "MIN" => f64::MIN,
                    name => return Err(format!("`{name}`")),
                },
            );
        }

        let width = self.width(ty)?;

        if width.is_wide() {
            return Ok(Step::Big(Box::new(match (width, name) {
                (Width::U128, "MIN") => return Ok(Step::Int(0)),
                (Width::U128, _) => u128::MAX as i128,
                (_, "MIN") => i128::MIN,
                _ => i128::MAX,
            })));
        }

        let (least, most) = width.ends();
        Ok(Step::Int(if name == "MIN" { least as i64 } else { most as i64 }))
    }

    fn arithmetic(&mut self, op: BinOp, a: &'p Expr, b: &'p Expr, e: &'p Expr) -> Made<Step> {
        let math = math(op)?;

        Ok(match &e.ty {
            Ty::Float("f32") => Step::Real32(math, self.two(a, b)?),
            Ty::Float(_) => Step::Real(math, self.two(a, b)?),
            Ty::Bool if math == Math::Xor => Step::Compare(Test::Differ, Kind::Other, self.two(a, b)?, 0),
            ty if is_duration(ty) => {
                let number = if is_duration(&a.ty) { &b.ty } else { &a.ty };
                Step::Time(math, self.factor(number)?, self.two(a, b)?, self.at(&e.span))
            }
            ty => {
                let width = self.width(ty)?;
                whole(math, width, self.two(a, b)?, self.at(&e.span))
            }
        })
    }

    fn comparison(&mut self, op: BinOp, a: &'p Expr, b: &'p Expr, span: &Span) -> Made<Step> {
        let (left, right) = (self.step(a)?, self.step(b)?);
        self.comparison_of(op, (left, &a.ty), (right, &b.ty), span)
    }
    /// Both sides are borrows.
    fn comparison_of(&mut self, op: BinOp, (a, of): (Step, &Ty), (b, with): (Step, &Ty), span: &Span) -> Made<Step> {
        let test = test(op)?;

        let kind = match of.strip() {
            Ty::Int(_) => Some(Kind::of(self.width(of.strip())?)),
            Ty::Float(_) => Some(Kind::Real),
            Ty::Bool | Ty::Char | Ty::Unit => Some(Kind::Other),
            _ => None,
        };
        let at = self.at(span);

        if let Some(kind) = kind {
            let of = Box::new([self.seen(a, of)?, self.seen(b, with)?]);

            return Ok(compared(test, kind, of, at));
        }

        let (a, b) = match of.strip() {
            Ty::Ptr(..) => (self.seen(a, of)?, self.seen(b, with)?),
            _ => (a, b),
        };
        let forms = [self.form(of.strip())?, self.form(with.strip())?];
        Ok(Step::Order(Box::new(Order { test, of: [a, b], forms, at })))
    }
    /// The number or the like that a borrow leads to.
    fn seen(&mut self, step: Step, mut ty: &Ty) -> Made<Step> {
        while let Ty::Ref(t) = ty {
            ty = t;
        }

        // A borrow of a small value is that itself, but not one to change it.
        match ty {
            Ty::RefMut(t) if matches!(**t, Ty::Ref(_) | Ty::RefMut(_)) => Err("a `&mut` of a borrow".into()),
            Ty::RefMut(_) => Ok(Step::Copy(behind(step))),
            _ => Ok(step),
        }
    }

    fn call(&mut self, name: &'p str, given: &'p [Expr], e: &'p Expr) -> Made<Step> {
        if let Some(step) = self.core(name, given, e)? {
            return Ok(step);
        }
        if let Some(step) = self.map_call(name, given, e)? {
            return Ok(step);
        }

        if name == self.running && self.last_calls.is_some_and(|calls| calls.contains(&e.span)) {
            return Ok(Step::Again(self.steps(given)?));
        }

        if let Some(Is::Dispatch(..)) = self.program.fns.get(name).map(|f| &f.body.kind) {
            return self.call_of_dyn(name, given, &e.span);
        }

        // The arguments come first, also for a method that changes `self`: its place is worked out
        // before them, and nobody can change that meanwhile.
        let given = self.steps(given)?;
        let (function, at) = (self.function(name), self.at(&e.span));
        Ok(Step::Call(Box::new(Call { function, given, at })))
    }

    fn range(&mut self, a: &'p Expr, b: &'p Expr, is_inclusive: bool, e: &'p Expr) -> Made<Step> {
        self.form(&e.ty)?;
        let (from, to) = (self.step(a)?, self.step(b)?);
        let to = match is_inclusive {
            false => to,
            true => {
                let (width, at) = (self.width(&a.ty)?, self.at(&e.span));
                library::after(to, width, at)
            }
        };
        Ok(Step::Many([from, to].into()))
    }

    fn new_struct(&mut self, fields: &'p [(String, Expr)], ty: &Ty) -> Made<Step> {
        self.form(ty)?;
        let mut steps = Vec::with_capacity(fields.len());

        for (name, x) in fields {
            steps.push((self.field(ty, name)?, self.step(x)?));
        }

        let is_in_order = steps.iter().enumerate().all(|(i, step)| step.0 == i as u32);

        let new = if is_in_order {
            Step::Many(steps.into_iter().map(|step| step.1).collect())
        } else {
            // They are worked out as they are written.
            let mut all: Vec<Step> = Vec::with_capacity(steps.len() + 1);
            let mut kept: Vec<(u32, u32)> = Vec::new();

            for (field, step) in steps {
                let slot = self.slot();
                all.push(Step::Let(slot, Box::new(step)));
                kept.push((field, slot));
            }

            kept.sort();
            all.push(Step::Many(kept.into_iter().map(|(_, slot)| Step::Take(Place::Local(slot))).collect()));
            block(all)
        };
        Ok(self.as_node(new, ty))
    }

    fn new_variant(&mut self, name: &str, fields: &'p [Expr], ty: &Ty) -> Made<Step> {
        self.form(ty)?;

        if let (Ty::Option(_), true) = (ty, self.is_bare(ty)) {
            return fields.first().map_or(Ok(Step::Empty), |x| self.step(x));
        }

        let tag = self.tag(ty, name)?;
        let new = if fields.is_empty() { Step::Tag(tag) } else { Step::Variant(tag, self.steps(fields)?) };
        Ok(self.as_node(new, ty))
    }
    fn as_node(&mut self, new: Step, ty: &Ty) -> Step {
        if self.is_node(ty) {
            Step::Node(Box::new(new), self.ends_of(ty))
        } else {
            new
        }
    }

    fn format(&mut self, parts: &'p [Part], span: &Span) -> Made<Format> {
        let mut pieces = Vec::with_capacity(parts.len());
        let mut room = 0;

        for part in parts {
            match part {
                Part::Text(text) => {
                    room += text.len();
                    pieces.push(Piece::Text(text.as_str().into()));
                }
                Part::Hole(x, spec) => {
                    room += 10;
                    self.hole(x, spec.as_deref(), &mut pieces)?;
                }
            }
        }

        Ok(Format { pieces: pieces.into(), room, at: self.at(span) })
    }
    fn hole(&mut self, x: &'p Expr, spec: Option<&str>, pieces: &mut Vec<Piece>) -> Made<()> {
        let form = self.form(&x.ty)?;
        let unnamed = self.unnamed.len();
        let step = self.step(x)?;
        let spec = spec.map(|spec| self.spec(spec, &x.ty)).transpose()?;
        pieces.push(Piece::Hole(step, form, spec));

        if self.sees_drops {
            pieces.push(Piece::End(self.unnamed.drain(unnamed..).rev().collect()));
        }

        Ok(())
    }
    /// The text of a value, which is there before the values end that it was made with.
    fn text_of(&mut self, x: &'p Expr) -> Made<Format> {
        let mut pieces = Vec::new();
        self.hole(x, None, &mut pieces)?;
        Ok(Format { pieces: pieces.into(), room: 10, at: self.at(&x.span) })
    }
    fn spec(&self, spec: &str, ty: &Ty) -> Made<Box<Spec>> {
        let spec = crate::lower::parse_spec(spec).ok_or("this format")?;
        let is_number = matches!(ty.strip(), Ty::Int(_) | Ty::Float(_));
        let align = spec.align.unwrap_or(if is_number { '>' } else { '<' });
        Ok(Box::new(Spec { kind: spec.kind, precision: spec.precision, align, width: spec.width }))
    }

    /// `match`
    fn choice(&mut self, subject: &'p Expr, arms: &'p [Arm]) -> Made<Step> {
        if let Is::Std(crate::core::IN_ORDER, values) = &subject.kind {
            let Pat::Tuple(types, names) = &arms[0].pat else { return Err("this `match`".into()) };
            let names_before = self.names.len();
            let mut steps = Vec::new();

            for ((pat, ty), value) in names.iter().zip(types).zip(values) {
                let value = self.step(value)?;
                let spot = self.keep(value, &mut steps);
                self.bind(pat, &spot, ty, Held::Own, &mut steps)?;
            }

            steps.push(self.step(&arms[0].body)?);
            self.names.truncate(names_before);
            return Ok(block(steps));
        }

        let mut steps = Vec::new();
        let mut looked_at = None;
        self.lasts(subject);
        self.statement(&mut steps, |maker, steps| {
            looked_at = Some(maker.subject(subject, steps)?);
            Ok(())
        })?;
        let (spot, held) = looked_at.expect("just made");
        let ty = subject.ty.strip_one();
        let mut made = Vec::with_capacity(arms.len());

        for arm in arms {
            let names = self.names.len();
            let mut test = self.test(&arm.pat, &spot, ty)?.unwrap_or(Step::Bool(true));

            if let Some((pat, guard)) = &arm.guard {
                let mut binds = Vec::new();
                self.bind(pat, &spot, ty, Held::Ref, &mut binds)?;
                let asked = self.asked.len();
                let guard = self.scoped(guard)?;
                // Most guards need only one of the names.
                let is_needed = |n: &(&str, u32)| self.asked[asked..].contains(&n.1);
                let spare: Vec<u32> = self.names[names..].iter().filter(|n| !is_needed(n)).map(|n| n.1).collect();
                binds.retain(|step| !matches!(step, Step::Let(slot, _) if spare.contains(slot)));
                binds.push(guard);
                test = Step::And(Box::new([test, block(binds)]));
                self.names.truncate(names);
            }

            let body = self.scope(|maker| {
                let mut body = Vec::new();
                maker.bind(&arm.pat, &spot, ty, held, &mut body)?;
                body.push(maker.step(&arm.body)?);
                Ok(block(body))
            })?;
            self.names.truncate(names);
            made.push((test, body));
        }

        steps.push(Step::Match(made.into()));
        Ok(block(steps))
    }

    fn stmt(&mut self, stmt: &'p Stmt, steps: &mut Vec<Step>) -> Made<()> {
        match stmt {
            Stmt::Let { pat: Pat::Bind(name, ty, false), value, else_: None } => {
                self.form(ty)?;
                self.lasts(value);
                let value = self.step(value)?;
                let slot = self.name(name);
                steps.push(Step::Let(slot, Box::new(value)));
            }
            Stmt::Let { pat, value, else_ } => {
                self.lasts(value);
                let (spot, held) = self.subject(value, steps)?;

                if let Some(other) = else_ {
                    if let Some(test) = self.test(pat, &spot, value.ty.strip_one())? {
                        let other = self.step(other)?;
                        steps.push(Step::If(Box::new([test, Step::Empty, other])));
                    }
                }

                self.bind(pat, &spot, value.ty.strip_one(), held, steps)?;
            }
            // The new value first: it may read the place.
            Stmt::Assign(place, value) => {
                if crate::core::is_changed_part(place) {
                    return Err("a change of a part".into());
                }

                self.lasts(value);
                let value = self.step(value)?;
                steps.push(Step::Set(Box::new((self.place(place)?, value))));
            }
            Stmt::Update(place, op, value, span, _) => {
                let math = math(*op)?;

                if let Ty::Lanes(..) = place.ty {
                    steps.push(self.change_lanes(math, place, value, span)?);
                    return Ok(());
                }

                let by = &value.ty;
                let value = self.step(value)?;
                let of = Box::new((self.place(place)?, value));

                steps.push(match &place.ty {
                    Ty::Float(_) => Step::ChangeReal(math, of),
                    ty if is_duration(ty) => Step::ChangeTime(math, self.factor(by)?, of, self.at(span)),
                    ty => match self.width(ty)? {
                        width if width.is_wide() => Step::ChangeWide(math, width, of, self.at(span)),
                        width => Step::Change(math, width, of, self.at(span)),
                    },
                });
            }
            Stmt::For { pat, iter, body, par } => {
                self.is_parallel |= *par;
                let names = self.names.len();
                let step = self.for_loop(pat, iter, body, steps)?;
                steps.push(step);
                self.names.truncate(names);
            }
            Stmt::While(test, body) => {
                let step = Step::While(Box::new([self.scoped(test)?, self.scoped(body)?]));
                steps.push(step);
            }
            Stmt::Expr(e) => {
                let step = if let Some(constant) = self.kept(e)? { constant } else { self.step(e)? };
                steps.push(step);
            }
        }

        Ok(())
    }

    fn for_loop(&mut self, pat: &'p Pat, iter: &'p Iter, body: &'p Expr, steps: &mut Vec<Step>) -> Made<Step> {
        Ok(match iter {
            Iter::Range(from, to, is_inclusive) => {
                let width = self.width(&from.ty)?;
                let (from, to) = (self.scoped(from)?, self.scoped(to)?);
                let (name, body) = self.round(pat, &from_ty(iter), body)?;
                Step::Count(Box::new(Count { name, from, to, is_inclusive: *is_inclusive, width, body }))
            }
            Iter::Items(x) => {
                if let Ty::Range(of) = x.ty.strip() {
                    let width = self.width(of)?;
                    // What a range was made from ends before the first round.
                    let range = if let Ty::Range(_) = x.ty { self.scoped(x)? } else { self.step(x)? };
                    let (spot, _) = self.kept_subject(range, &x.ty, steps)?;
                    let [from, to] = [0, 1].map(|i| Step::Copy(spot.further(i).place()));
                    let (name, body) = self.round(pat, of, body)?;
                    return Ok(Step::Count(Box::new(Count { name, from, to, is_inclusive: false, width, body })));
                }

                if let Ty::Map(..) = x.ty.strip() {
                    return self.loop_over_map(pat, x, body);
                }

                let (items, gives, ty) = self.items(x)?;
                let home = self.unnamed_slot(x);
                // A copy of each item needs no borrow before it.
                let is_copied = gives == Gives::Borrow && matches!(pat, Pat::Bind(_, _, true));
                let (name, body, gives) = match pat {
                    Pat::Bind(name, ..) if is_copied => {
                        let name = self.name(name);
                        (Some(name), self.scoped(body)?, Gives::Copy)
                    }
                    pat => {
                        let (name, body) = self.round(pat, &ty, body)?;
                        (name, body, gives)
                    }
                };
                Step::Each(Box::new(Each { name, items, gives, home, body }))
            }
            Iter::User(x, next) => {
                let ret = &self.program.fns.get(next).ok_or("this loop")?.ret;
                let Ty::Option(item) = ret else { return Err("this loop".into()) };
                let of = self.step(x)?;
                let (home, name, at) = (self.unnamed_slot(x), self.slot(), self.at(&self.start_of_loop(x)));
                let body = self.round_with(name, pat, item, body)?;
                let is_bare = self.is_bare(ret);
                let next = self.function(next);
                Step::Next(Box::new(Next { name, next, home, of, is_bare, body, at }))
            }
            Iter::Rust(..) => return Err("a crate".into()),
        })
    }

    /// An error in `next` names the place of the `for`, and only what the loop goes through has one
    /// here.
    fn start_of_loop(&self, x: &Expr) -> Span {
        // A constant has no text here.
        let before = self.sources.whole().get(..x.span.start).unwrap_or_default();
        let is_word = |at: &usize| !before[..*at].ends_with(|c: char| c.is_alphanumeric() || c == '_');
        let start = before.rmatch_indices("for ").map(|found| found.0).find(is_word);
        start.map_or(x.span.clone(), |start| start..x.span.end)
    }

    /// The slot for the item of a loop, and its body with the names of the pattern.
    fn round(&mut self, pat: &'p Pat, item: &Ty, body: &'p Expr) -> Made<(Option<u32>, Step)> {
        match pat {
            Pat::Wild if !self.runs_code(item) => Ok((None, self.scoped(body)?)),
            Pat::Bind(name, _, false) => {
                let slot = self.name(name);
                Ok((Some(slot), self.scope_from(slot, |maker| maker.quietly(body))?))
            }
            pat => {
                let slot = self.slot();
                Ok((Some(slot), self.round_with(slot, pat, item, body)?))
            }
        }
    }
    fn round_with(&mut self, slot: u32, pat: &'p Pat, item: &Ty, body: &'p Expr) -> Made<Step> {
        self.scope_from(slot, |maker| {
            let (spot, held) = maker.spot_of(slot, item);
            let mut steps = Vec::new();
            maker.bind(pat, &spot, item.strip_one(), held, &mut steps)?;
            steps.push(maker.step(body)?);
            Ok(block(steps))
        })
    }

    /// What a loop goes through, what it gives of each item, and the type of that.
    fn items(&mut self, x: &'p Expr) -> Made<(Step, Gives, Ty)> {
        match (&x.kind, &x.ty) {
            (_, Ty::Lazy(t)) => Ok((self.step(x)?, Gives::Itself, (**t).clone())),
            (Is::Std("items.copied", of), Ty::Vector(t)) => Ok((self.step(&of[0])?, Gives::Copy, (**t).clone())),
            (Is::Std("items.borrowed", of), Ty::Vector(t)) => {
                let gives = if self.is_small(t.strip_one()) { Gives::Copy } else { Gives::Borrow };
                Ok((self.step(&of[0])?, gives, (**t).clone()))
            }
            (_, Ty::Vector(t)) => Ok(match self.list_of_constant(x)? {
                Some(list) => (list, Gives::Copy, (**t).clone()),
                None => (self.step(x)?, Gives::Itself, (**t).clone()),
            }),
            (_, Ty::Ref(list)) => {
                let Ty::Vector(t) = list.strip() else { return Err(format!("a loop over a `{}`", x.ty)) };
                let gives = if self.is_small(t) { Gives::Copy } else { Gives::Borrow };
                Ok((self.step(x)?, gives, (**t).clone().by_ref()))
            }
            (_, Ty::RefMut(list)) => {
                let Ty::Vector(t) = &**list else { return Err(format!("a loop over a `{}`", x.ty)) };
                Ok((self.step(x)?, Gives::Borrow, Ty::RefMut(t.clone())))
            }
            (_, ty) => Err(format!("a loop over a `{ty}`")),
        }
    }
}

fn from_ty(iter: &Iter) -> Ty {
    match iter {
        Iter::Range(from, ..) => from.ty.clone(),
        _ => Ty::Unit,
    }
}

/// Steps that run one after the other.
fn block(mut steps: Vec<Step>) -> Step {
    if steps.len() == 1 {
        return steps.remove(0);
    }

    Step::Block(steps.into())
}

/// Both sides are numbers or the like.
fn compared(test: Test, kind: Kind, of: Box<[Step; 2]>, at: At) -> Step {
    match (test, kind) {
        (Test::Same, Kind::Signed | Kind::Unsigned) => Step::Same(of),
        (Test::Less, Kind::Signed) => Step::Less(of),
        _ => Step::Compare(test, kind, of, at),
    }
}

/// What the borrow that this step gives leads to.
fn behind(borrow: Step) -> Place {
    Place::Far(Box::new(Way { from: From::Borrow(borrow), turns: [].into() }))
}

/// Does it already have a home, so that a borrow of it needs no new one?
fn is_place(e: &Expr) -> bool {
    matches!(e.kind, Is::Local(_) | Is::Field(..) | Is::Index(..) | Is::Deref(_))
}

fn whole(math: Math, width: Width, of: Box<[Step; 2]>, at: At) -> Step {
    match math {
        _ if width.is_wide() => Step::Wide(math, width, of, at),
        Math::Add => Step::Add(width, of, at),
        Math::Sub => Step::Sub(width, of, at),
        Math::Mul => Step::Mul(width, of, at),
        _ => Step::Whole(math, width, of, at),
    }
}

fn math(op: BinOp) -> Made<Math> {
    Ok(match op {
        BinOp::Add => Math::Add,
        BinOp::Sub => Math::Sub,
        BinOp::Mul => Math::Mul,
        BinOp::Div => Math::Div,
        BinOp::Rem => Math::Rem,
        BinOp::WrapAdd => Math::WrapAdd,
        BinOp::WrapSub => Math::WrapSub,
        BinOp::WrapMul => Math::WrapMul,
        BinOp::Shl => Math::Shl,
        BinOp::WrapShl => Math::WrapShl,
        BinOp::Shr | BinOp::Compose => Math::Shr,
        BinOp::Xor => Math::Xor,
        BinOp::And => Math::And,
        BinOp::Or => Math::Or,
        op => return Err(format!("`{}`", op.text())),
    })
}
fn test(op: BinOp) -> Made<Test> {
    Ok(match op {
        BinOp::Eq => Test::Same,
        BinOp::Ne => Test::Differ,
        BinOp::Lt => Test::Less,
        BinOp::Le => Test::AtMost,
        BinOp::Gt => Test::More,
        BinOp::Ge => Test::AtLeast,
        op => return Err(format!("`{}`", op.text())),
    })
}
