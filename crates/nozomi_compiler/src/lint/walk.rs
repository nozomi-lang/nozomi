//! What the text of a program shows: names that nothing uses, names that
//! change their type, and code that can't run.

use super::{Endless, Found, Place};
use crate::ast::*;
use crate::check::{CheckError, Typed, INTS};
use crate::fix::{Applies, Fix};
use crate::link::{short_name, STOPPED};
use nozomi_syntax::parser::is_made_up;
use nozomi_syntax::table::{HashMap, HashSet, New};

#[derive(Clone, Copy, PartialEq)]
enum What {
    /// `true` for one that `let mut` made, so giving it a value doesn't use it.
    Variable(bool),
    /// `{ width, height }`: the name says which field it is.
    Field,
    /// The name of a `..rest`.
    Rest,
    Function,
    /// Its name is given, or it is a part of a struct: no warning.
    Fixed,
}

struct Local {
    name: String,
    span: Span,
    what: What,
    /// The same name on the sides of a `|` before this one.
    others: Vec<(Span, What)>,
    ty: Option<String>,
    is_used: bool,
    is_changed: bool,
}

struct Walker<'a, S> {
    typed: &'a Typed<'a>,
    /// The enums of the program itself.
    enums: HashMap<&'a str, &'a EnumDef>,
    show: S,
    scopes: Vec<Vec<Local>>,
    constants: HashSet<&'a str>,
    /// The functions of the main file.
    functions: HashSet<&'a str>,
    /// Is this in a method?
    has_self: bool,
    /// Texts that are only `{name}`: often what a `replace` looks for.
    whole: HashSet<String>,
    /// Where a text is that is printed as it stands.
    printed: Option<usize>,
    /// The functions and constants that the current one uses.
    uses: HashSet<String>,
    /// The comments that are only a number or a name, in order.
    comments: &'a [Comment],
    /// Where those start that have the value in front of them already.
    valued: HashSet<usize>,
    /// The loops around this, in the same function.
    loops: Vec<Loop>,
    /// What the function around this is, for a loop in it.
    around: Around,
    /// The enums of the library that say why a task has to stop.
    stoppable: HashSet<&'a str>,
    uses_crates: bool,
    out: Found,
}

#[derive(Default)]
struct Loop {
    /// Is it `while true`?
    is_open: bool,
    /// Something in it can leave it, or looks at what an `await` gives.
    can_end: bool,
    /// The first `_ = await Time.sleep every` in it, and the `await`.
    thrown: Option<(Span, Span)>,
}

#[derive(Clone, Copy, PartialEq)]
enum Around {
    /// Nothing stops the program's own task.
    Main,
    /// It can give `()`, so a loop at its end can end.
    Unit,
    Other,
}

/// `show` writes a type.
pub(crate) fn walk<'a>(file: &'a File, typed: &'a Typed<'a>, show: impl Fn(&crate::check::Ty) -> String) -> Found {
    let is_own = |span: &Span| !file.library.iter().any(|l| l.contains(&span.start));
    let own_enum = |s: &'a Stmt| match s {
        Stmt::Enum(e) if is_own(&e.span) => Some((e.name.as_str(), e)),
        _ => None,
    };
    let enums = file.items.iter().filter_map(own_enum).collect();
    let functions_of = |s: &'a Stmt| if let Stmt::Fns { fns, .. } = s { fns.as_slice() } else { &[] };
    let constant = |s: &'a Stmt| match s {
        Stmt::Const { name, .. } => Some(name.as_str()),
        _ => None,
    };
    let mut w = Walker {
        typed,
        enums,
        show,
        scopes: Vec::new(),
        constants: file.items.iter().filter_map(constant).collect(),
        functions: file.items.iter().flat_map(functions_of).map(|f| f.name.as_str()).collect(),
        has_self: false,
        whole: HashSet::new(),
        printed: None,
        uses: HashSet::new(),
        comments: &file.short_comments,
        valued: HashSet::new(),
        loops: Vec::new(),
        around: Around::Other,
        stoppable: file.items.iter().filter_map(|s| stoppable(s).filter(|_| !is_own(&span_of(s)))).collect(),
        uses_crates: file.items.iter().any(is_of_crate),
        out: Found::default(),
    };
    w.attributes(&file.items);
    // What always runs or can be called from outside, and what each item uses.
    let mut used: Vec<String> = Vec::new();
    let mut items: HashMap<&str, (&Span, HashSet<String>)> = HashMap::new();

    for item in &file.items {
        match item {
            Stmt::Fns { fns, .. } => {
                for f in fns {
                    w.function(f, false);

                    if crate::lower::is_script(f) {
                        w.main_value(f);
                    }

                    items.insert(&f.name, (&f.span, std::mem::take(&mut w.uses)));
                }
            }
            Stmt::Const { name, value, span, .. } => {
                w.expr(value);
                items.insert(name, (span, std::mem::take(&mut w.uses)));
            }
            Stmt::Impl(d) => {
                w.attributes(&d.items);
                w.methods(&d.items, d.trait_name.is_some());
                used.extend(std::mem::take(&mut w.uses));
            }
            Stmt::Trait(d) => {
                w.methods(&d.items, true);
                used.extend(std::mem::take(&mut w.uses));
            }
            _ => {}
        }
    }

    if items.contains_key("main") {
        used.push("main".into());
        used.extend(typed.named_lengths.iter().cloned());
        used.extend(file.tests.iter().map(|t| t.name.clone()));
        used.extend(
            items.keys().filter(|name| crate::link::in_attributes::is_for_rust(name)).map(|name| name.to_string()),
        );
        used.extend(file.interfaces.iter().flat_map(|i| i.functions.iter().cloned()));
        let mut reached = HashSet::new();

        while let Some(name) = used.pop() {
            if let Some((_, uses)) = items.get(name.as_str()).filter(|_| reached.insert(name.clone())) {
                used.extend(uses.iter().cloned());
            }
        }

        let left = items.iter().filter(|(name, _)| !reached.contains(**name) && !name.starts_with("Rust."));

        for (name, (span, _)) in left {
            let name = short_name(name);

            if !name.starts_with('_') && is_own(span) {
                w.warn("unused-function", span, format!("nothing uses `{name}`")).help =
                    Some("remove it, or list it in the module's `.nzi` file".into());
            }
        }
    }

    // A template, as in `text.replace "{name}" name`.
    let whole = std::mem::take(&mut w.whole);
    w.out.braces.retain(|(_, inside)| !whole.contains(inside));
    w.out
}

impl<S: Fn(&crate::check::Ty) -> String> Walker<'_, S> {
    fn warn(&mut self, code: &'static str, span: &Span, message: impl Into<String>) -> &mut CheckError {
        self.out.warnings.push(CheckError::new(code, span, message));
        self.out.warnings.last_mut().expect("it was just pushed")
    }

    fn attributes(&mut self, statements: &[Stmt]) {
        let is_attribute = |s: &Stmt| matches!(s, Stmt::Decl { kind: "attribute", .. });

        for (i, s) in statements.iter().enumerate() {
            if let Stmt::Decl { kind: "attribute", span } = s {
                let next = statements[i + 1..].iter().find(|s| !is_attribute(s));
                self.out.attributes.push((span.clone(), next.map_or(0..0, span_of)));
            }
        }
    }

    // ------------------------------------------------------------- names

    fn scope(&mut self, f: impl FnOnce(&mut Self)) {
        self.scopes.push(Vec::new());
        f(self);

        for l in self.scopes.pop().unwrap_or_default() {
            if l.is_used || l.what == What::Fixed || l.name.starts_with('_') || is_made_up(&l.name) || l.name == "self"
            {
                continue;
            }

            let name = &l.name;

            if l.what == What::Function {
                self.warn("unused-function", &l.span, format!("nothing uses `{name}`")).help = Some("remove it".into());
                continue;
            }

            let message = match l.is_changed {
                true => format!("`{name}` gets a value, but nothing reads it"),
                false => format!("nothing uses `{name}`"),
            };

            let w = self.warn("unused-variable", &l.span, message);
            // Every side of a `|` has to have it, or none.
            let spans: Vec<Span> = l.others.iter().map(|o| o.0.clone()).chain([l.span.clone()]).collect();
            let is_same = l.others.iter().all(|o| o.1 == l.what);
            let there = if l.others.is_empty() { "" } else { " on each side of the `|`" };

            if l.what == What::Field && is_same {
                w.help = Some(format!("leave it out{there}, and end the pattern with `..`"));
                continue;
            }

            if l.what == What::Rest && is_same {
                w.help = Some(format!("leave out its name{there}: `..`"));
                w.fix = Fix::replace_each(Applies::Machine, spans, "..");
                continue;
            }

            w.help = Some(match there {
                "" => format!("remove it, or call it `_{name}` if this is on purpose"),
                _ => format!("remove it{there}, or call it `_{name}` there if this is on purpose"),
            });
            let are_alone = is_same && spans.iter().all(|span| span.len() == name.len());
            let starts = spans.iter().map(|span| span.start).collect();
            w.fix = Fix::insert_at(Applies::Maybe, starts, "_").filter(|_| are_alone);

            if l.is_changed {
                let unread = self.out.warnings.pop();
                self.out.unread.extend(unread);
            }
        }
    }

    /// `for (_, mut n) in ages` with `n += 1`, which nothing sees. What is unread from `first` on is
    /// about this loop.
    fn changed_copies(&mut self, first: usize, pat: &Pat, items: &Expr) {
        let (place, sign) = match &items.kind {
            ExprKind::Ref { mutable: false, expr } => (&**expr, items.span.start..expr.span.start),
            _ => (items, items.span.start..items.span.start),
        };
        let Some(name) = self.name_of(place) else { return };

        for w in &mut self.out.unread[first..] {
            if !(pat.span.start < w.span.start && w.span.end <= pat.span.end) {
                continue;
            }

            let Some(copy) = w.message.split('`').nth(1).map(String::from) else { continue };
            w.code = "changed-copy";
            w.message = format!("`{copy}` is a copy, so `{name}` doesn't change, and nothing reads `{copy}`");
            w.help = Some(format!("write `&mut` before `{name}` to change what is in it"));
            w.fix = Fix::replace(Applies::Maybe, sign.clone(), "&mut ");
        }
    }

    /// `book.pages`, if `pages` is a field.
    fn name_of(&self, place: &Expr) -> Option<String> {
        match &place.kind {
            ExprKind::Name(name) => Some(name.clone()),
            ExprKind::Field(of, field) => {
                let ty = self.typed.exprs.get(&(&**of as *const Expr))?;
                let crate::check::Ty::Con(n, _) = ty else { return None };
                let mut methods = self.typed.methods.get(n).into_iter().flatten();
                let is_method = methods.any(|(m, _)| m.name == *field) || crate::prelude::is_builtin_type(n);
                (!is_method).then(|| self.name_of(of).map(|of| format!("{of}.{field}")))?
            }
            _ => None,
        }
    }

    /// `let main =` in a script was meant to be the function `main`.
    fn main_value(&mut self, script: &FnDef) {
        let ExprKind::Block(statements) = &script.body.kind else { return };

        for s in statements {
            let Stmt::Let { pat, value, .. } = s else { continue };

            if !matches!(&pat.kind, PatKind::Bind { name, .. } if name == "main") {
                continue;
            }

            let mut unused = self.out.warnings.iter_mut().filter(|w| w.code == "unused-variable");
            let Some(w) = unused.find(|w| w.span == pat.span) else { continue };
            w.message = "nothing uses `main`: it is a value here, not the function that a program starts with".into();

            if statements.len() > 1 {
                w.help = Some("write `let main () =`, and move the other statements into it".into());
                w.fix = None;
                continue;
            }

            let ty = self.typed.exprs.get(&(value as *const Expr));
            let is_unit = matches!(ty, Some(crate::check::Ty::Tuple(parts)) if parts.is_empty());
            let applies = if is_unit { Applies::Machine } else { Applies::Maybe };
            w.help = Some("write `let main () =`".into());
            w.fix = Fix::replace(applies, pat.span.clone(), "main ()");
        }
    }

    fn bind(&mut self, name: &str, span: &Span, what: What, ty: Option<String>) {
        let l = Local {
            name: name.into(),
            span: span.clone(),
            what,
            others: Vec::new(),
            ty,
            is_used: false,
            is_changed: false,
        };
        self.scopes.last_mut().expect("a name is in a scope").push(l);
    }

    fn find(&mut self, name: &str) -> Option<&mut Local> {
        self.scopes.iter_mut().rev().flat_map(|s| s.iter_mut().rev()).find(|l| l.name == name)
    }

    fn use_name(&mut self, name: &str) {
        match self.find(name) {
            Some(l) => l.is_used = true,
            None => drop(self.uses.insert(name.to_string())),
        }
    }

    fn pat(&mut self, p: &Pat, what: What, ty: Option<String>) {
        match &p.kind {
            PatKind::Bind { name, .. } => self.bind(name, &p.span, what, ty),
            PatKind::As(inner, name) => {
                self.pat(inner, what, None);
                self.bind(name, &p.span, what, ty);
            }
            PatKind::Tuple(items) => items.iter().for_each(|i| self.pat(i, what, None)),
            PatKind::Variant { name, args, record, .. } => {
                // It can be a constant.
                self.uses.insert(name.clone());
                args.iter().for_each(|i| self.pat(i, what, None));
                record.iter().flat_map(|r| &r.0).for_each(|f| self.field(f, what));
            }
            PatKind::Struct { fields, .. } => fields.iter().for_each(|f| self.field(f, what)),
            PatKind::Slice { before, rest, after } => {
                before.iter().chain(after).for_each(|i| self.pat(i, what, None));

                if let Some(Rest { name: Some(name), span }) = rest {
                    self.bind(name, span, What::Rest, None);
                }
            }
            // Every side has the same names.
            PatKind::Or(sides) => {
                let known = self.scopes.last().map_or(0, Vec::len);

                for side in sides {
                    let scope = self.scopes.last_mut().expect("a pattern is in a scope");
                    let before = scope.split_off(known);
                    self.pat(side, what, None);

                    for l in before {
                        if let Some(same) = self.find(&l.name) {
                            same.others.splice(0..0, l.others.into_iter().chain([(l.span, l.what)]));
                        }
                    }
                }
            }
            PatKind::Lit(e) => self.expr(e),
            PatKind::Range { start, end, .. } => {
                self.expr(start);
                self.expr(end);
            }
            PatKind::Wild | PatKind::Unit => {}
        }
    }

    /// Those with a `mut` in the pattern: to change them isn't to use them.
    fn own_variables(&mut self, p: &Pat) {
        match &p.kind {
            PatKind::Bind { name, mutable: true } => {
                if let Some(l) = self.find(name) {
                    l.what = What::Variable(true);
                }
            }
            PatKind::Tuple(items) => items.iter().for_each(|i| self.own_variables(i)),
            _ => {}
        }
    }

    fn field(&mut self, (field, p): &(String, Pat), what: What) {
        let is_short = matches!(&p.kind, PatKind::Bind { name, .. } if name == field);
        self.pat(p, if is_short && what != What::Fixed { What::Field } else { what }, None);
    }

    /// `let rows = rows.len` hides a name with something else.
    fn check_hidden(&mut self, name: &str, span: &Span, ty: &str) {
        let Some(old) = self.find(name) else { return };
        let Some(before) = old.ty.clone().filter(|t| t != ty && is_known(t) && is_known(ty)) else { return };
        let note = (old.span.clone(), format!("it is a `{before}` here"));
        let w = self.warn("shadow-type-change", span, format!("`{name}` is a `{ty}` from here on"));
        w.notes = vec![note];
        w.help = Some("give the new value a name of its own".into());
    }

    /// `let sorted = xs.sort`
    fn named_nothing(&mut self, name: &str, span: &Span, value: &Expr) {
        if name.starts_with('_') || is_made_up(name) || name == "main" {
            return;
        }

        let (help, fix) = crate::check::instead_of_nothing(name, value, self.typed);
        let w = self.warn("named-nothing", span, format!("`{name}` is only a `()`, since this gives nothing"));
        (w.help, w.fix) = (Some(help), fix);
    }

    // ------------------------------------------------------------- functions

    fn methods(&mut self, items: &[Stmt], in_trait: bool) {
        for item in items {
            if let Stmt::Fns { fns, .. } = item {
                fns.iter().for_each(|f| self.function(f, in_trait));
            }
        }
    }

    /// With `in_trait`, the trait decides the parameters.
    fn function(&mut self, f: &FnDef, in_trait: bool) {
        // `...`: not written yet, or in Rust.
        if matches!(f.body.kind, ExprKind::Todo) {
            return;
        }

        // Without a type, it still waits for its check: a function of `std/core`.
        let Some(ty) = self.typed.fns.get(&(f as *const FnDef)) else { return };
        let types = match ty {
            crate::check::Ty::Fn(ps, _) => ps.iter().map(|p| (self.show)(&p.ty)).collect(),
            _ => Vec::new(),
        };

        // `_`: a function that never ends could give anything.
        let gives = match ty {
            crate::check::Ty::Fn(_, t) => (self.show)(t),
            _ => String::new(),
        };
        let around = match gives.trim_start_matches("async ") {
            _ if f.name == "main" => Around::Main,
            "()" | "_" => Around::Unit,
            _ => Around::Other,
        };

        let mut types = types.into_iter().skip(f.receiver.is_some() as usize);
        self.has_self = f.receiver.is_some();
        self.apart(around, |w| {
            for p in &f.params {
                let what = if in_trait || p.label.is_some() { What::Fixed } else { What::Variable(false) };
                w.pat(&p.pat, what, types.next());
                p.default.iter().for_each(|d| w.expr(d));
            }

            w.expr(&f.body);
        });
    }

    /// The body of a function, whose `return` leaves no loop around it.
    fn apart(&mut self, around: Around, f: impl FnOnce(&mut Self)) {
        let loops = std::mem::take(&mut self.loops);
        let before = std::mem::replace(&mut self.around, around);
        self.scope(f);
        (self.loops, self.around) = (loops, before);
    }

    // ------------------------------------------------------------- loops

    fn in_loop(&mut self, is_open: bool, f: impl FnOnce(&mut Self)) -> Loop {
        self.loops.push(Loop { is_open, ..Loop::default() });
        f(self);
        self.loops.pop().expect("it was just pushed")
    }

    /// A `while` whose condition and body are these.
    fn while_loop(&mut self, cond: &Expr, body: &Expr) {
        let is_open = matches!(cond.kind, ExprKind::Bool(true));
        let found = self.in_loop(is_open, |w| {
            w.expr(cond);
            w.expr(body);
        });
        let Some((statement, waits)) = found.thrown.filter(|_| !found.can_end && self.around != Around::Main) else {
            return;
        };

        let all = if let ExprKind::Block(all) = &body.kind { all.as_slice() } else { &[] };
        let is_it = |s: Option<&Stmt>| s.is_some_and(|s| span_of(s) == statement);

        let place = match () {
            _ if is_it(all.first()) => Place::First,
            _ if is_it(all.last()) => Place::Last,
            _ if all.iter().any(|s| is_it(Some(s))) => Place::Between,
            _ => Place::Deeper,
        };
        let can_edit = all.len() > 1 && self.around == Around::Unit;
        self.out.endless.push(Endless { cond: cond.span.clone(), statement, waits, place, can_edit });
    }

    /// Something that leaves the function, or that can look at why the task has to stop.
    fn can_end(&mut self) {
        self.loops.iter_mut().for_each(|l| l.can_end = true);
    }

    /// `_ = await Time.sleep every`: what it waits for.
    fn thrown<'e>(&self, pat: &Pat, value: &'e Expr) -> Option<&'e Expr> {
        let ExprKind::Await(of) = &value.kind else { return None };
        let t = self.typed.exprs.get(&(value as *const Expr))?;
        let crate::check::Ty::Con(result, args) = t else { return None };
        let Some(crate::check::Ty::Con(error, _)) = args.get(1).filter(|_| result == "Result") else { return None };
        let is_it = matches!(pat.kind, PatKind::Wild) && self.stoppable.contains(error.as_str());
        is_it.then_some(of)
    }

    // ------------------------------------------------------------- statements

    fn block(&mut self, statements: &[Stmt]) {
        self.attributes(statements);

        for (i, s) in statements.iter().enumerate() {
            self.stmt(s);

            if let Some(next) = statements.get(i + 1).filter(|_| never_ends(s)) {
                let note = (span_of(s), "nothing after this runs".to_string());
                self.warn("unreachable-code", &span_of(next), "this never runs").notes = vec![note];
                // Names that only the dead code uses are fine.
                statements[i + 1..].iter().for_each(|s| self.stmt(s));
                return;
            }
        }
    }

    fn stmt(&mut self, s: &Stmt) {
        match s {
            Stmt::Let { pat, ty: written, value, else_, .. } => {
                match self.thrown(pat, value) {
                    Some(of) => {
                        self.expr(of);

                        if let Some(around) = self.loops.iter_mut().rfind(|l| l.is_open) {
                            around.thrown.get_or_insert((span_of(s), value.span.clone()));
                        }
                    }
                    None => self.expr(value),
                }

                else_.iter().for_each(|e| self.expr(e));
                let known = self.typed.exprs.get(&(value as *const Expr));

                if let (PatKind::Bind { name, mutable }, Some(other)) = (&pat.kind, else_) {
                    let message = format!("this never runs: `{name}` takes any value");
                    let w = self.warn("unreachable-code", &other.span, message);

                    if let Some(case) = known.and_then(crate::check::taken_by_pattern) {
                        w.help = Some(format!("write `let {case} {name} = …` to take the value out"));
                        w.fix = Fix::insert(Applies::Maybe, pat.span.start, format!("{case} ")).filter(|_| !mutable);
                    }
                }

                let ty = known.map(|t| (self.show)(t));

                if let (PatKind::Bind { name, .. }, Some(ty)) = (&pat.kind, &ty) {
                    self.check_hidden(name, &pat.span, ty);

                    if ty == "()" && written.is_none() {
                        self.named_nothing(name, &pat.span, value);
                    }
                }

                // Through `let count = &mut total` or a `MutexGuard`, a change
                // is a use.
                let is_own = matches!(pat.kind, PatKind::Bind { mutable: true, .. });
                let is_rust = matches!(known, Some(crate::check::Ty::Con(n, _)) if n.starts_with("Rust."));
                let is_borrow = is_rust || matches!(value.kind, ExprKind::Ref { .. });
                self.pat(pat, What::Variable(is_own && !is_borrow), ty);
            }
            Stmt::Fns { fns, .. } => {
                fns.iter().for_each(|f| self.bind(&f.name, &f.span, What::Function, None));

                for f in fns {
                    // A call of itself doesn't count.
                    let was_used = self.find(&f.name).is_some_and(|l| l.is_used);
                    self.function(f, false);

                    if let Some(l) = self.find(&f.name).filter(|_| fns.len() == 1) {
                        l.is_used = was_used;
                    }
                }
            }
            Stmt::Const { name, value, span, .. } => {
                self.expr(value);
                self.bind(name, span, What::Fixed, None);
            }
            Stmt::Assign { target, value, .. } => {
                self.expr(value);

                if let ExprKind::Name(name) = &target.kind {
                    if let Some(l) = self.find(name).filter(|l| l.what == What::Variable(true)) {
                        l.is_changed = true;
                        return;
                    }
                }

                self.expr(target);
            }
            Stmt::For { mutable, pat, iter, body, .. } => {
                self.expr(iter);
                // In `for (mut x, y) in …`, `x` is a variable of its own.
                let items = self.typed.exprs.get(&(iter as *const Expr)).map(&self.show);
                let has_own = !mutable && items.is_some_and(|t| !t.contains("&mut"));
                let before = self.out.unread.len();
                self.scope(|w| {
                    w.pat(pat, What::Variable(false), None);

                    if has_own {
                        w.own_variables(pat);
                    }

                    w.in_loop(false, |w| w.expr(body));
                });
                self.changed_copies(before, pat, iter);
            }
            Stmt::While { cond, body, .. } => self.while_loop(cond, body),
            Stmt::Return { value, guard, .. } => {
                self.can_end();
                value.iter().chain(guard).for_each(|e| self.expr(e));
            }
            Stmt::Break { guard, .. } => {
                self.loops.iter_mut().last().into_iter().for_each(|l| l.can_end = true);
                guard.iter().for_each(|e| self.expr(e));
            }
            Stmt::Continue { guard, .. } => guard.iter().for_each(|e| self.expr(e)),
            Stmt::Fail { value, guard, .. } => {
                self.can_end();
                self.expr(value);
                guard.iter().for_each(|e| self.expr(e));
            }
            Stmt::Expr(e) => self.expr(e),
            _ => {}
        }
    }

    // ------------------------------------------------------------- expressions

    fn expr(&mut self, e: &Expr) {
        if !self.comments.is_empty() {
            self.check_slashes(e);
        }

        match &e.kind {
            ExprKind::Name(name) => self.use_name(name),
            ExprKind::Block(statements) => self.scope(|w| w.block(statements)),
            ExprKind::Closure { params, body, .. } => self.apart(Around::Other, |w| {
                params.iter().for_each(|p| w.pat(p, What::Variable(false), None));
                w.expr(body);
            }),
            ExprKind::Function(arms) => self.arms(arms),
            ExprKind::Match { scrutinee, arms } => {
                self.expr(scrutinee);
                self.check_wildcard(scrutinee, arms);
                self.arms(arms);
            }
            ExprKind::If { cond, then, else_ } => {
                self.expr(cond);
                self.expr(then);
                else_.iter().for_each(|e| self.expr(e));
            }
            ExprKind::IfLet { pat, value, then, else_ } => {
                self.expr(value);
                self.scope(|w| {
                    w.pat(pat, What::Variable(false), None);
                    w.expr(then);
                });
                else_.iter().for_each(|e| self.expr(e));
            }
            ExprKind::Binary(op, a, b) => {
                self.check_bool(e, *op, a, b);
                self.check_self_comparison(e, *op, a, b);
                self.expr(a);
                self.expr(b);
            }
            ExprKind::Index(a, b) => {
                self.expr(a);
                self.expr(b);
            }
            ExprKind::Range { start, end, .. } => {
                self.expr(start);
                self.expr(end);
            }
            ExprKind::Field(a, _)
            | ExprKind::Unary(_, a)
            | ExprKind::Dyn(a)
            | ExprKind::Move(a)
            | ExprKind::Unsafe(a)
            | ExprKind::Ref { expr: a, .. } => self.expr(a),
            ExprKind::Await(a) => {
                let gives = self.typed.exprs.get(&(e as *const Expr)).map(&self.show);

                // The future of a crate ends the function too.
                if self.uses_crates || gives.is_none_or(|t| t != "()") {
                    self.can_end();
                }

                self.expr(a);
            }
            ExprKind::Call(f, args) => {
                self.expr(f);

                if matches!(&f.kind, ExprKind::Name(n) if n == "print" || n == "eprint") {
                    self.printed = args.first().map(|a| a.value.span.start);
                }

                for a in args {
                    if !(is_route(&a.value) && self.is_of_crate(f)) {
                        self.expr(&a.value);
                    }
                }
            }
            ExprKind::Try { expr, label } => {
                self.can_end();
                self.expr(expr);

                match label {
                    Some(TryLabel::Context(e) | TryLabel::Error(e) | TryLabel::Variant { payload: Some(e), .. }) => {
                        self.expr(e)
                    }
                    _ => {}
                }
            }
            ExprKind::Tuple(items) | ExprKind::Array(items) => items.iter().for_each(|i| self.expr(i)),
            ExprKind::Struct { fields, .. } => fields.iter().for_each(|(_, v)| self.expr(v)),
            ExprKind::RecordUpdate { base, fields } => {
                self.expr(base);
                fields.iter().for_each(|(_, v)| self.expr(v));
            }
            ExprKind::Str(parts) => {
                self.check_braces(e, parts);
                self.parts(parts);
            }
            ExprKind::Tagged { tag, parts } => {
                self.use_name(tag);
                self.parts(parts);
            }
            ExprKind::Unit
            | ExprKind::Bool(_)
            | ExprKind::Int(..)
            | ExprKind::Float(..)
            | ExprKind::Char(_)
            | ExprKind::Bytes(_)
            | ExprKind::Variant(_)
            | ExprKind::End
            | ExprKind::Todo => {}
            ExprKind::Exit(code) => {
                self.can_end();
                self.expr(code);
            }
        }
    }

    /// Does a crate have this function?
    fn is_of_crate(&self, f: &Expr) -> bool {
        let is_named = |e: &Expr| matches!(&e.kind, ExprKind::Name(n) if n.starts_with("Rust."));
        let ExprKind::Field(of, _) = &f.kind else { return is_named(f) };
        let t = self.typed.exprs.get(&(&**of as *const Expr));
        is_named(of) || matches!(t, Some(crate::check::Ty::Con(n, _)) if n.starts_with("Rust."))
    }

    /// `"hello {name}"`, where there is a `name`.
    fn check_braces(&mut self, e: &Expr, parts: &[StrPart]) {
        for part in parts {
            let StrPart::Text(text) = part else { continue };

            for piece in text.split('{').skip(1) {
                let Some((inside, _)) = piece.split_once('}') else { continue };
                let (value, format) = inside.split_once(':').unwrap_or((inside, "?"));

                if format.is_empty() || format.contains(char::is_whitespace) {
                    continue;
                }

                if let Some(names) = self.names_in_braces(value) {
                    let found = (e.span.clone(), inside.to_string());

                    if text.len() == inside.len() + 2 && parts.len() == 1 && self.printed != Some(e.span.start) {
                        self.whole.insert(found.1);
                    } else if !self.out.braces.contains(&found) {
                        names.into_iter().for_each(|name| self.use_name(name));
                        self.out.braces.push(found);
                    }
                }
            }
        }
    }

    /// The names in `price`, `i + 1` or `mask word tried`, if all of them are there and the program
    /// could mean a value with it.
    fn names_in_braces<'t>(&mut self, value: &'t str) -> Option<Vec<&'t str>> {
        let words: Vec<&str> = value.split(' ').collect();
        let is_sign = |w: &str| matches!(w, "+" | "-" | "*" | "/" | "%");
        let is_number = |w: &str| w.starts_with(|c: char| c.is_ascii_digit()) && w.parse::<f64>().is_ok();
        let is_name = |n: &str| {
            n.starts_with(|c: char| c.is_alphabetic() || c == '_') && n.chars().all(|c| c.is_alphanumeric() || c == '_')
        };
        let mut names = Vec::new();

        for (i, word) in words.iter().enumerate() {
            let is_last = i + 1 == words.len();

            if is_sign(word) && i > 0 && !is_last && !is_sign(words[i - 1]) || is_number(word) && i > 0 {
                continue;
            }

            if !word.split('.').all(is_name) {
                return None;
            }

            let first = word.split('.').next().unwrap_or_default();
            // Only a function has an argument behind it.
            let is_called = words.get(i + 1).is_some_and(|next| !is_sign(next));
            let is_first = i == 0 || is_sign(words[i - 1]);
            let is_function = self.find(first).is_none() && self.functions.contains(first);
            let is_there = match first {
                "self" => self.has_self,
                _ => self.find(first).is_some() || self.constants.contains(first),
            };

            if !(if is_first && is_called { is_function } else { is_there }) {
                return None;
            }

            names.push(first);
        }

        Some(names)
    }

    fn parts(&mut self, parts: &[StrPart]) {
        for p in parts {
            if let StrPart::Hole { expr, .. } = p {
                self.expr(expr);
            }
        }
    }

    fn arms(&mut self, arms: &[Arm]) {
        for a in arms {
            self.scope(|w| {
                w.pat(&a.pat, What::Variable(false), None);
                a.guard.iter().for_each(|g| w.expr(g));
                w.expr(&a.body);
            });
        }
    }

    /// `| _ -> …` on an enum of this program: a variant that is new one day
    /// would go there without a word.
    fn check_wildcard(&mut self, value: &Expr, arms: &[Arm]) {
        let Some(crate::check::Ty::Con(name, _)) = self.typed.exprs.get(&(value as *const Expr)) else { return };
        let (Some(def), Some(last)) = (self.enums.get(name.as_str()), arms.last()) else { return };

        if !matches!(last.pat.kind, PatKind::Wild) || last.guard.is_some() {
            return;
        }

        let mut named = Vec::new();
        arms.iter().for_each(|a| variants_in(&a.pat, &mut named));
        let left = def.variants.iter().filter(|v| !named.contains(&v.name.as_str()));
        let left: Vec<String> = left
            .map(|v| match &v.payload {
                VariantPayload::None => format!(".{}", v.name),
                VariantPayload::Tuple(items) => format!(".{}{}", v.name, " _".repeat(items.len())),
                VariantPayload::Record(_) => format!(".{} {{ .. }}", v.name),
            })
            .collect();
        if left.is_empty() {
            return;
        }

        let w = self.warn("wildcard-match", &last.pat.span, format!("this also takes variants that don't exist yet"));
        w.help = Some("name what it is for, so that a new variant shows up here".into());
        w.fix = Fix::replace(Applies::Maybe, last.pat.span.clone(), left.join(" | "));
    }

    /// `total // 2` in front of the end of a line: the whole value, so not for `print total // 2`.
    fn check_slashes(&mut self, e: &Expr) {
        let next = self.comments.partition_point(|c| c.after.end < e.span.end);
        let Some(comment) = self.comments.get(next).filter(|c| c.after.start <= e.span.end) else { return };

        // The value is the last one in these.
        if matches!(e.kind, ExprKind::Block(_) | ExprKind::If { .. } | ExprKind::IfLet { .. } | ExprKind::Match { .. })
        {
            return;
        }

        if !self.valued.insert(comment.start) {
            return;
        }

        let is_whole = |ty: &crate::check::Ty| ty_name(ty).is_some_and(|n| INTS.contains(&n));
        let value = match &e.kind {
            ExprKind::Range { end, .. } => end,
            _ => e,
        };

        if !self.typed.exprs.get(&(value as *const Expr)).is_some_and(is_whole) {
            return;
        }

        let by = comment.word.as_str();
        let is_number = by.bytes().all(|b| b.is_ascii_digit() || b == b'_');
        let is_known = match self.find(by) {
            Some(local) => local.ty.as_ref().is_none_or(|t| INTS.contains(&t.trim_start_matches('&'))),
            None => self.constants.contains(by),
        };

        if is_number || is_known {
            // It was meant to be used.
            self.use_name(by);
            let message = "`//` starts a comment, so nothing is divided here";
            let w = self.warn("double-slash", &(comment.start..comment.start + 2), message);
            w.help = Some("`/` divides whole numbers, and gives a whole number: 3 for `7 / 2`".into());
        }
    }

    /// `done == true` is `done`.
    fn check_bool(&mut self, e: &Expr, op: BinOp, a: &Expr, b: &Expr) {
        let (value, constant) = match (&a.kind, &b.kind) {
            (_, ExprKind::Bool(c)) => (a, *c),
            (ExprKind::Bool(c), _) => (b, *c),
            _ => return,
        };

        let is_same = match op {
            BinOp::Eq => constant,
            BinOp::Ne => !constant,
            _ => return,
        };

        let is_simple = matches!(value.kind, ExprKind::Name(_) | ExprKind::Field(..));
        let sides = [e.span.start..value.span.start, value.span.end..e.span.end];

        let new = match (is_same, is_simple) {
            (true, _) => ["", ""],
            (false, true) => ["!", ""],
            (false, false) => ["!(", ")"],
        };

        let edits = sides.into_iter().zip(new).filter(|(s, new)| !s.is_empty() || !new.is_empty());
        let edits =
            edits.map(|(span, new)| crate::fix::Edit { span, new: new.into(), from: None, after: None }).collect();
        let w = self.warn("bool-comparison", &e.span, format!("comparing with `{constant}` isn't needed"));
        w.help = Some(if is_same { "use the value itself" } else { "use `!` in front of the value" }.into());
        w.fix = Some(Fix { applies: Applies::Machine, edits });
    }

    /// `total == total` or `a.len < a.len` is almost always a typo.
    fn check_self_comparison(&mut self, e: &Expr, op: BinOp, a: &Expr, b: &Expr) {
        let always_true = match op {
            BinOp::Eq | BinOp::Le | BinOp::Ge => true,
            BinOp::Ne | BinOp::Lt | BinOp::Gt => false,
            _ => return,
        };

        if !self.same_pure_value(a, b) {
            return;
        }

        // Floats are only partially ordered (e.g. `NaN` is not ordered with itself).
        if self.typed.exprs.get(&(a as *const Expr)).and_then(ty_name).is_some_and(|n| matches!(n, "f32" | "f64")) {
            return;
        }

        let w = self.warn("self-comparison", &e.span, "comparing a value with itself");
        w.help = Some(
            if always_true {
                "this is always true; check if one side meant another variable or field"
            } else {
                "this is always false; check if one side meant another variable or field"
            }
            .into(),
        );
    }

    fn same_pure_value(&self, a: &Expr, b: &Expr) -> bool {
        match (&a.kind, &b.kind) {
            (ExprKind::Name(x), ExprKind::Name(y)) => x == y && !self.typed.free_fns.contains_key(x),
            (ExprKind::Field(a1, f1), ExprKind::Field(b1, f2)) => {
                f1 == f2 && self.same_pure_value(a1, b1) && !self.may_change(a1, f1)
            }
            (ExprKind::Index(a1, i1), ExprKind::Index(b1, i2)) => {
                self.same_pure_value(a1, b1) && self.same_pure_index(i1, i2)
            }
            _ => false,
        }
    }

    fn same_pure_index(&self, a: &Expr, b: &Expr) -> bool {
        match (&a.kind, &b.kind) {
            (ExprKind::Int(x, _), ExprKind::Int(y, _)) => x == y,
            (ExprKind::Char(x), ExprKind::Char(y)) => x == y,
            (ExprKind::Bool(x), ExprKind::Bool(y)) => x == y,
            _ => self.same_pure_value(a, b),
        }
    }

    /// Can this field or method give something else the second time? A method of the program or of a
    /// crate can, also with a `&self`: `clock.next`.
    fn may_change(&self, base: &Expr, field: &str) -> bool {
        // `Level.High` is a variant.
        if field.starts_with(char::is_uppercase) {
            return false;
        }

        // The `Instant` of `Instant.now` is a type, and has none.
        let Some(type_name) = self.typed.exprs.get(&(base as *const Expr)).and_then(ty_name) else {
            return true;
        };
        type_name.starts_with("Rust.")
            || crate::check::changes_builtin(type_name, field)
            || self.typed.methods.get(type_name).is_some_and(|all| all.iter().any(|(f, _)| f.name == field))
    }
}

fn ty_name(mut ty: &crate::check::Ty) -> Option<&str> {
    loop {
        match ty {
            crate::check::Ty::Con(n, args)
                if matches!(n.as_str(), "&" | "&mut" | "Ref" | "RefMut") && args.len() == 1 =>
            {
                ty = &args[0];
            }
            crate::check::Ty::Con(n, _) => return Some(n.as_str()),
            _ => return None,
        }
    }
}

/// The variants that a pattern is about.
fn variants_in<'a>(p: &'a Pat, out: &mut Vec<&'a str>) {
    match &p.kind {
        PatKind::Variant { name, .. } => out.push(name),
        PatKind::Or(sides) => sides.iter().for_each(|s| variants_in(s, out)),
        PatKind::As(inner, _) => variants_in(inner, out),
        _ => {}
    }
}

fn is_known(ty: &str) -> bool {
    !ty.contains(['_', '{'])
}

/// The whole statement: for a function, with its body.
pub(crate) fn span_of(s: &Stmt) -> Span {
    match s {
        Stmt::Use { span, .. } | Stmt::Mod { span, .. } => span.clone(),
        Stmt::Fns { fns, .. } => fns.first().map_or(0..0, |f| f.span.start..fns[fns.len() - 1].body.span.end),
        Stmt::Impl(d) => d.items.iter().map(span_of).fold(d.span.clone(), |a, b| a.start..a.end.max(b.end)),
        Stmt::Trait(d) => d.items.iter().map(span_of).fold(d.span.clone(), |a, b| a.start..a.end.max(b.end)),
        Stmt::Struct(d) => d.span.clone(),
        Stmt::Enum(d) => d.span.clone(),
        s => crate::link::stmt_span(s),
    }
}

/// An enum with `| Stopped Stopped from`, or the `Stopped` itself.
fn stoppable(s: &Stmt) -> Option<&str> {
    let Stmt::Enum(e) = s else { return None };
    let is_stopped = |t: &Type| matches!(t, Type::Path { segments, .. } if segments.join(".") == STOPPED);
    let has_it = |v: &VariantDef| matches!(&v.payload, VariantPayload::Tuple(all) if all.iter().any(is_stopped));
    (e.name == STOPPED || e.variants.iter().any(has_it)).then_some(&e.name)
}

fn is_of_crate(s: &Stmt) -> bool {
    match s {
        Stmt::Struct(d) => d.name.starts_with("Rust."),
        Stmt::Enum(d) => d.name.starts_with("Rust."),
        Stmt::Fns { fns, .. } => fns.iter().any(|f| f.name.starts_with("Rust.")),
        _ => false,
    }
}

/// Does nothing after this statement run?
fn never_ends(s: &Stmt) -> bool {
    match s {
        Stmt::Return { guard: None, .. }
        | Stmt::Fail { guard: None, .. }
        | Stmt::Continue { guard: None, .. }
        | Stmt::Break { guard: None, .. } => true,
        Stmt::While { cond, body, .. } => matches!(cond.kind, ExprKind::Bool(true)) && !has_break(body),
        Stmt::Expr(e) => leaves(e),
        _ => false,
    }
}

pub(crate) fn leaves(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Block(statements) => statements.iter().any(never_ends),
        ExprKind::If { then, else_: Some(other), .. } | ExprKind::IfLet { then, else_: Some(other), .. } => {
            leaves(then) && leaves(other)
        }
        ExprKind::Match { arms, .. } => !arms.is_empty() && arms.iter().all(|a| leaves(&a.body)),
        ExprKind::Unsafe(e) => leaves(e),
        ExprKind::Exit(_) => true,
        _ => false,
    }
}

/// Can a `break` leave the loop with this body?
fn has_break(e: &Expr) -> bool {
    let in_stmt = |s: &Stmt| match s {
        Stmt::Break { .. } => true,
        Stmt::Expr(e) => has_break(e),
        Stmt::Let { value, else_, .. } => has_break(value) || else_.as_ref().is_some_and(has_break),
        _ => false,
    };

    match &e.kind {
        ExprKind::Block(statements) => statements.iter().any(in_stmt),
        ExprKind::If { then, else_, .. } | ExprKind::IfLet { then, else_, .. } => {
            has_break(then) || else_.as_ref().is_some_and(|e| has_break(e))
        }
        ExprKind::Match { arms, .. } => arms.iter().any(|a| has_break(&a.body)),
        ExprKind::Unsafe(e) => has_break(e),
        _ => false,
    }
}

/// `"/notes/{id}"`, where the braces are for the crate.
fn is_route(e: &Expr) -> bool {
    let ExprKind::Str(parts) = &e.kind else { return false };
    matches!(&parts[..], [StrPart::Text(text)] if text.starts_with('/'))
}
