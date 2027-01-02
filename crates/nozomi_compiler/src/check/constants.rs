//! Works out the constants of a program, so that one that stops is an error here and not when the
//! program runs.

use super::names::{refs_expr, way};
use super::*;
use crate::ast::type_last_name;
use crate::engine::Ready;
use crate::link::Sources;
use crate::lower::lower_constants;
use crate::rust_crates::Crates;
use crate::world::RtError;
use std::sync::LazyLock;

pub struct Constant<'a> {
    pub name: &'a str,
    /// The type that is written.
    pub ty: Option<&'a Type>,
    pub value: &'a Expr,
    span: Span,
    /// Is it in a function?
    pub is_local: bool,
    /// The constants that it mentions, by their places in `Checker::constants`.
    pub uses: Vec<usize>,
    /// Can it be worked out here?
    is_plain: bool,
}

/// The constant that is being checked.
#[derive(Clone, Copy)]
pub(super) struct InConstant<'a> {
    name: &'a str,
    /// For one in a function: the scopes around it, which its value sees only the constants of.
    around: Option<usize>,
    is_told: bool,
}

impl<'a> InConstant<'a> {
    pub(super) fn global(name: &'a str) -> Self {
        InConstant { name, around: None, is_told: false }
    }
}

/// These do more than give a value, or can take any time and memory.
const NOT_NOW: [&str; 7] = ["print", "eprint", "Io", "Intrinsics", "Task", "repeat", "filled"];

impl<'a> Checker<'a> {
    /// A `const` in a function is one by the same rules as outside: nothing of the function is known
    /// before the program runs.
    #[inline(never)]
    pub(super) fn local_constant(&mut self, name: &'a str, ty: Option<&'a Type>, value: &'a Expr, span: &Span) {
        let here = InConstant { name, around: Some(self.scopes.len()), is_told: false };
        let outer = self.in_constant.replace(here);
        let ret = std::mem::take(&mut self.ret);
        let jumps = std::mem::replace(&mut self.jumps, Jumps::OutsideLoops);

        let t = self.constant(ty, value, span);
        self.solve(false);
        (self.in_constant, self.ret, self.jumps) = (outer, ret, jumps);

        if let Some(ty) = ty {
            self.check_count(ty, value);
        }

        self.note_written(name, value, true);
        let constant = Some(self.note_constant(name, ty, value, span, true));
        let binding = Binding { scheme: Scheme::mono(t), auto_call: false, constant, of_let: None, number: 0 };
        self.scopes.last_mut().unwrap().insert(name.into(), binding);
    }

    /// Says that `name`, a variable or a function in a function, isn't known to the constant that
    /// is being checked.
    pub(super) fn not_constant(&mut self, name: &str, span: &Span) {
        let Some(InConstant { around: Some(around), is_told: false, .. }) = self.in_constant else { return };
        let found = self.scopes[..around].iter().rev().find_map(|scope| scope.get(name));
        let is_fun = self.local_defs.contains_key(name);

        match found {
            // A function of the program, which has its own words.
            None | Some(Binding { constant: Some(_), .. }) => return,
            Some(b) if matches!(b.scheme.ty, Ty::Error) && self.lookup_is_global(name) => return,
            Some(_) => {}
        }

        let message = if is_fun {
            crate::constants::cannot_use(name)
        } else {
            format!("`{name}` isn't constant, so a `const` can't use it")
        };
        self.told_in_constant();
        let help = self.let_in_place();
        let e = self.error("const-call", span, message);
        e.help = Some(help);

        if !is_fun {
            e.label = Some("only the running program knows it".into());
        }
    }

    /// Says that the constant that is being checked needs itself, if it does so by way of `used`.
    pub(super) fn needs_itself(&mut self, used: &str, span: &Span) -> bool {
        let Some(InConstant { name, around: None, .. }) = self.in_constant else { return false };
        let uses = |of: &str| {
            let mut names = Vec::new();

            let values = self.written.iter().filter_map(|item| match item {
                Stmt::Const { name, value, .. } if name == of => Some(value),
                _ => None,
            });
            values.for_each(|value| refs_expr(value, &mut names, &mut Vec::new()));
            names
        };

        let rest = if used == name { Some(Vec::new()) } else { way(used, name, &uses) };
        let Some(rest) = rest else { return false };
        let written = |name: &str| format!("`{}`", crate::link::written_name(name));
        let needs: Vec<String> = rest.iter().map(String::as_str).chain([name]).map(written).collect();

        let help = if rest.is_empty() {
            format!("give it a value without {} in it", written(name))
        } else {
            "give one of them a value that needs none of the others".into()
        };
        let label = format!("{} needs {}", written(name), needs.join(", which needs "));
        let e = self.error("const-stops", span, "this constant can't be made: it needs itself");
        (e.label, e.help) = (Some(label), Some(help));
        true
    }

    /// Says that no function is around a constant that `what` could leave, or wait in.
    pub(super) fn not_in_constant(&mut self, what: &str, span: &Span) -> bool {
        let Some(InConstant { around, .. }) = self.in_constant.filter(|_| self.ret.is_empty()) else { return false };

        if !self.is_told_in_constant() {
            self.told_in_constant();
            let help = if around.is_some() { self.let_in_place() } else { crate::constants::DO_IN_MAIN.into() };
            let message = format!("a `const` can't use `{what}`: it is only a value, and no function is around it");
            self.error("const-call", span, message).help = Some(help);
        }

        true
    }

    pub(super) fn told_in_constant(&mut self) {
        self.in_constant.iter_mut().for_each(|c| c.is_told = true);
    }

    /// One reason is enough for a `let`.
    pub(super) fn is_told_in_constant(&self) -> bool {
        self.in_constant.is_some_and(|c| c.is_told && c.around.is_some())
    }

    /// What to write in place of the constant.
    pub(super) fn let_in_place(&self) -> String {
        let Some(InConstant { name, around, .. }) = self.in_constant else { return String::new() };
        let name = crate::link::short_name(name).to_lowercase();

        if around.is_some() {
            crate::constants::let_instead(&name)
        } else {
            format!("write a function in place of the constant: `let {name} () = …`")
        }
    }

    /// Notes a `const`, and gives its place in `constants`.
    pub(super) fn note_constant(
        &mut self,
        name: &'a str,
        ty: Option<&'a Type>,
        value: &'a Expr,
        span: &Span,
        is_local: bool,
    ) -> usize {
        let mut names = Vec::new();
        refs_expr(value, &mut names, &mut Vec::new());
        let mut uses = Vec::new();

        for name in names {
            if let Some(Binding { constant: Some(n), .. }) = self.lookup(&name) {
                uses.push(n);
            }
        }

        self.constants.push(Constant { name, ty, value, span: span.clone(), is_local, uses, is_plain: false });
        self.constants.len() - 1
    }
}

/// What came of working out a constant.
enum Done {
    Fine,
    Stops(RtError),
    /// It needs more than is known here.
    NotNow,
}

/// The constants that stop, and notes in `typed` those that only the program itself can work out.
pub(super) fn that_stop<'a>(file: &'a File, mut all: Vec<Constant<'a>>, typed: &mut Typed<'a>) -> Vec<CheckError> {
    let is_library = |at: &Span| file.library.iter().any(|part| part.contains(&at.start));
    let has_work = |c: &Constant| !is_library(&c.span) && !is_literal(c.value) && !is_fun(c.value);

    if !all.iter().any(has_work) {
        return Vec::new();
    }

    let impls = file.items.iter().filter_map(|item| match item {
        Stmt::Impl(d) if !is_library(&d.span) => {
            Some((type_last_name(d.trait_name.as_ref()?)?, type_last_name(&d.ty)?))
        }
        _ => None,
    });
    let (drops, by_hand): (Vec<_>, Vec<_>) = impls.partition(|(tr, _)| tr == "Drop");
    let by_hand: HashSet<String> = by_hand.into_iter().map(|(_, of)| of).collect();
    let is_built_in = |e: &Expr| typed.exprs.get(&(e as *const _)).is_none_or(|t| !has_any(t, &by_hand));

    for i in 0..all.len() {
        let (mut names, mut members) = (Vec::new(), Vec::new());
        refs_expr(all[i].value, &mut names, &mut members);
        all[i].is_plain = all[i].uses.iter().all(|n| all[*n].is_plain)
            && !names.iter().chain(&members).any(|name| NOT_NOW.contains(&name.as_str()))
            && !names.iter().any(|name| name.starts_with("Rust."))
            && is_plain(all[i].value, &is_built_in);
    }

    let wanted: Vec<usize> = (0..all.len()).filter(|n| all[*n].is_plain && has_work(&all[*n])).collect();
    let mut stopped = HashSet::new();
    let mut errors = Vec::new();

    for (n, done) in wanted.iter().zip(work_out(file, &all, &wanted, typed)) {
        let c = &mut all[*n];

        // One that uses it has the same error.
        if c.uses.iter().any(|n| stopped.contains(n)) {
            stopped.insert(*n);
            continue;
        }

        match done {
            Done::Fine => {}
            Done::NotNow => c.is_plain = false,
            Done::Stops(e) => {
                stopped.insert(*n);
                errors.push(c.stops(&e));
            }
        }
    }

    let own = file.items.iter().filter_map(|item| match item {
        Stmt::Struct(s) => Some(s.name.clone()),
        Stmt::Enum(e) => Some(e.name.clone()),
        _ => None,
    });
    let own: HashSet<String> = own.collect();
    // A constant is there for ever, so no `drop` may run at the start.
    let may_drop = |c: &Constant| !drops.is_empty() && has_any(&typed.exprs[&(c.value as *const _)], &own);
    let late = all.iter().filter(|c| !c.is_plain && !is_library(&c.span) && !is_fun(c.value) && !may_drop(c));
    let (local, global): (Vec<_>, Vec<_>) = late.partition(|c| c.is_local);
    typed.late_constants = global.into_iter().map(|c| c.name.to_string()).collect();
    typed.late_in_functions = local.into_iter().map(|c| c.value as *const _).collect();
    errors
}

impl Constant<'_> {
    fn stops(&self, e: &RtError) -> CheckError {
        let why = e.msg.split(" (").next().unwrap_or(&e.msg);
        let is_inside = self.value.span.start <= e.span.start && e.span.end <= self.value.span.end;
        let at = if is_inside { &e.span } else { &self.span };
        let name = crate::link::short_name(self.name);
        let mut error = CheckError::new("const-stops", at, format!("this constant can't be made: {why}"));
        error.label = Some(format!("`{name}` is worked out before the program runs"));
        error
    }
}

/// Works out the constants with these numbers, which need nothing of the program but each other.
fn work_out<'a>(file: &'a File, all: &[Constant<'a>], wanted: &[usize], typed: &mut Typed<'a>) -> Vec<Done> {
    static NO_CRATES: LazyLock<Crates> = LazyLock::new(Crates::default);

    if wanted.is_empty() {
        return Vec::new();
    }

    let (program, left) = lower_constants(file, std::mem::take(typed), &NO_CRATES, all, wanted);
    *typed = left;

    let ready = program.and_then(|mut program| {
        crate::ownership::find_lending(&mut program, &file.library);
        let errors = crate::ownership::check(&mut program, &file.library);
        errors.is_empty().then(|| Ready::new(&program, &program.tests, &Sources::default(), &file.library).ok())?
    });

    match ready {
        Some(ready) => {
            let work_out = |number| ready.work_out(number).map_or_else(Done::Stops, |()| Done::Fine);
            (0..wanted.len()).map(work_out).collect()
        }
        None if wanted.len() == 1 => vec![Done::NotNow],
        // The others can be fine.
        None => wanted.iter().flat_map(|n| work_out(file, all, &[*n], typed)).collect(),
    }
}

fn is_literal(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Unit | ExprKind::Bool(_) | ExprKind::Int(..) | ExprKind::Float(..) | ExprKind::Char(_) => true,
        ExprKind::Str(parts) => parts.iter().all(|p| matches!(p, StrPart::Text(_))),
        ExprKind::Array(items) | ExprKind::Tuple(items) => items.iter().all(is_literal),
        _ => false,
    }
}

/// Nothing of it runs before someone calls it.
fn is_fun(e: &Expr) -> bool {
    matches!(e.kind, ExprKind::Closure { .. } | ExprKind::Function(_))
}

fn has_any(t: &Ty, types: &HashSet<String>) -> bool {
    match t {
        Ty::Con(n, args) => types.contains(n) || args.iter().any(|t| has_any(t, types)),
        Ty::Tuple(items) => items.iter().any(|t| has_any(t, types)),
        _ => false,
    }
}

/// Is this surely done soon, whatever its values are? A loop may not be, nor a function that the
/// program has for an operator of its types.
fn is_plain(e: &Expr, fits: &dyn Fn(&Expr) -> bool) -> bool {
    let plain = |e: &Expr| is_plain(e, fits);
    let some = |e: &Option<Box<Expr>>| e.as_ref().is_none_or(|e| is_plain(e, fits));
    let arms = |arms: &[Arm]| arms.iter().all(|arm| arm.guard.as_ref().is_none_or(plain) && plain(&arm.body));

    fits(e)
        && match &e.kind {
            ExprKind::Unit
            | ExprKind::Bool(_)
            | ExprKind::Int(..)
            | ExprKind::Float(..)
            | ExprKind::Char(_)
            | ExprKind::Bytes(_)
            | ExprKind::Name(_)
            | ExprKind::Variant(_)
            | ExprKind::End => true,
            ExprKind::Str(parts) => parts.iter().all(|part| match part {
                StrPart::Text(_) => true,
                // `:>1000000` makes a long text.
                StrPart::Hole { expr, spec } => plain(expr) && spec.as_ref().is_none_or(|spec| spec.len() < 6),
            }),
            ExprKind::Field(a, _)
            | ExprKind::Unary(_, a)
            | ExprKind::Dyn(a)
            | ExprKind::Move(a)
            | ExprKind::Ref { expr: a, .. }
            | ExprKind::Closure { body: a, .. } => plain(a),
            ExprKind::Call(f, args) => plain(f) && args.iter().all(|a| plain(&a.value)),
            ExprKind::Binary(_, a, b) => plain(a) && plain(b),
            ExprKind::Index(a, at) => {
                plain(a)
                    && match &at.kind {
                        ExprKind::Range { start, end, .. } => plain(start) && plain(end),
                        _ => plain(at),
                    }
            }
            ExprKind::Range { start, end, .. } => is_small(start) && is_small(end),
            ExprKind::Tuple(items) | ExprKind::Array(items) => items.iter().all(plain),
            ExprKind::Struct { fields, .. } => fields.iter().all(|(_, e)| plain(e)),
            ExprKind::RecordUpdate { base, fields } => plain(base) && fields.iter().all(|(_, e)| plain(e)),
            ExprKind::Function(all) => arms(all),
            ExprKind::Block(stmts) => stmts.iter().all(|s| match s {
                Stmt::Expr(e) | Stmt::Let { value: e, else_: None, .. } => plain(e),
                _ => false,
            }),
            ExprKind::If { cond, then, else_ } => plain(cond) && plain(then) && some(else_),
            ExprKind::IfLet { value, then, else_, .. } => plain(value) && plain(then) && some(else_),
            ExprKind::Match { scrutinee, arms: all } => plain(scrutinee) && arms(all),
            _ => false,
        }
}

fn is_small(e: &Expr) -> bool {
    matches!(e.kind, ExprKind::Int(n, _) if n < 1000.into())
}
