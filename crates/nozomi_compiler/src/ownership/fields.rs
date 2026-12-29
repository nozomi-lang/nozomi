//! A method borrows only the fields of `self` that it uses:
//!
//! ```text
//! for order in self.orders
//!   self.write_log "sent #{order.id}"   // only needs `self.log`
//! ```
//!
//! Most calls don't need that. In a function where one does, each method that
//! it calls gets a second version, which takes a borrow of each field in place
//! of `self`. They come last, so the arguments can read them first, but not change them:
//!
//! ```text
//! let write_log_fields line log = log.push line
//! ```

use super::CheckError;
use crate::ast::Span;
use crate::core::*;
use crate::lower::source_name;
use nozomi_syntax::table::{HashMap, HashSet, New};
use std::collections::BTreeMap;

/// What a method does with `self`.
#[derive(Clone, Default, PartialEq)]
struct Uses {
    /// The fields it uses: whether it changes one, and where it is used.
    fields: BTreeMap<String, (bool, Span)>,
    /// Where it uses `self` as a whole.
    whole: Option<Span>,
}

pub struct Methods {
    /// What a call borrows.
    uses: HashMap<String, Uses>,
    /// What the body uses, of a method whose `val` line lists fields.
    bodies: HashMap<String, Uses>,
    /// The ones that borrow all of `self`, because their `val` line says so. The line,
    /// if it isn't one of the library.
    listed: HashMap<String, Option<Span>>,
    /// The second versions that are in the program.
    made: HashSet<String>,
}

fn version(name: &str) -> String {
    format!("{name}_fields")
}

/// `Shop` for a method that takes a `&Shop` or a `&mut Shop`.
fn self_of(f: &Function) -> Option<(&str, &Ty)> {
    match f.params.first() {
        Some((name, Ty::Ref(of) | Ty::RefMut(of))) if source_name(name) == Some("self") && f.generics.is_empty() => {
            matches!(**of, Ty::Named(..)).then_some((name, of))
        }
        _ => None,
    }
}

fn short_name(of: &Ty) -> String {
    let Ty::Named(name, _) = of else { return String::new() };
    crate::link::short_name(name).to_string()
}

fn fields_of<'a>(types: &'a Table<Ty, TypeDef>, of: &Ty) -> &'a [Field] {
    match types.get(of).map(|t| &t.kind) {
        Some(TypeKind::Struct(fields)) => fields,
        _ => &[],
    }
}

/// `self`, and not one of its fields.
fn is_self(e: &Expr, own: &str) -> bool {
    match &e.kind {
        Kind::Deref(x) => matches!(&x.kind, Kind::Local(name) if name == own),
        _ => false,
    }
}

/// What the receiver of a call is, if its fields can be borrowed apart.
fn receiver(e: &Expr) -> Option<Expr> {
    let is_plain = |mut e: &Expr| loop {
        match &e.kind {
            Kind::Local(_) => return true,
            Kind::Field(x, ..) | Kind::Deref(x) => e = x,
            _ => return false,
        }
    };

    match &e.kind {
        Kind::Ref(x) | Kind::RefMut(x) => is_plain(x).then(|| (**x).clone()),
        Kind::Copy(x) if is_plain(x) => match &x.ty {
            Ty::Ref(of) => Some(Expr { kind: Kind::Deref(x.clone()), ty: (**of).clone(), span: x.span.clone() }),
            _ => None,
        },
        _ => None,
    }
}

impl Methods {
    pub fn find(p: &mut Program, library: &[Span]) -> Methods {
        let mut m =
            Methods { uses: HashMap::new(), bodies: HashMap::new(), listed: HashMap::new(), made: HashSet::new() };
        for f in p.fns.iter() {
            let is_struct = |of| !fields_of(&p.types, of).is_empty();
            let Some(_) = self_of(f).filter(|s| is_struct(s.1) && !super::lending::is_core(f, library)) else {
                continue;
            };
            let mut uses = Uses::default();

            match &f.own_fields {
                OwnFields::Used => {}
                OwnFields::All(None) => continue,
                OwnFields::All(Some(line)) => {
                    let line = super::is_own(f, library).then(|| line.clone());
                    m.listed.insert(f.name.clone(), line);
                }
                OwnFields::Listed(fields, line) => {
                    let is_changed = matches!(f.params[0].1, Ty::RefMut(_));
                    uses.fields = fields.iter().map(|name| (name.clone(), (is_changed, line.clone()))).collect();
                    m.bodies.insert(f.name.clone(), Uses::default());
                }
            }

            m.uses.insert(f.name.clone(), uses);
        }

        // A method uses what the ones it calls use.
        loop {
            let mut is_done = true;

            for f in p.fns.iter_mut() {
                if !m.uses.contains_key(&f.name) {
                    continue;
                }

                let own = f.params[0].0.clone();
                let mut found = Uses::default();
                m.read(&mut f.body, &own, false, &mut found);
                let known = m.bodies.get_mut(&f.name).or(m.uses.get_mut(&f.name)).expect("it is a method");
                is_done &= *known == found;
                *known = found;
            }

            if is_done {
                break;
            }
        }

        m
    }

    /// The errors in `val` lines with fields.
    pub fn check_listed(&self, p: &Program) -> Vec<CheckError> {
        let mut errors = Vec::new();

        for f in p.fns.iter() {
            let (OwnFields::Listed(fields, line), Some((_, of))) = (&f.own_fields, self_of(f)) else { continue };
            let known = fields_of(&p.types, of);

            if let Some(name) = fields.iter().find(|name| !known.iter().any(|field| field.name == **name)) {
                let message = format!("`{of}` has no field `{name}`");
                errors.push(CheckError::new("interface-mismatch", line, message));
                continue;
            }

            let Some(uses) = self.bodies.get(&f.name) else { continue };
            let other = uses.fields.iter().find(|(name, _)| !fields.contains(name));

            let more = match (&uses.whole, other) {
                (Some(at), _) => Some(("all of `self`".to_string(), at, "leave the list out")),
                (_, Some((name, (_, at)))) => {
                    Some((format!("`self.{name}`"), at, "add the field to that line, or leave the list out"))
                }
                _ => None,
            };

            if let Some((what, at, help)) = more {
                let listed = fields.iter().map(|name| format!("`{name}`")).collect::<Vec<_>>().join(", ");
                let message = format!("this uses {what}, but the `val` line of the method lists only {listed}");
                errors
                    .push(CheckError { help: Some(help.into()), ..CheckError::new("interface-mismatch", at, message) });
            }
        }

        errors.sort_by_key(|e| e.span.start);
        errors
    }

    /// Adds what `e` does with the `self` called `own`. `changes`: it is a
    /// place that is changed.
    fn read(&self, e: &mut Expr, own: &str, changes: bool, out: &mut Uses) {
        let span = e.span.clone();

        match &mut e.kind {
            Kind::Field(x, name) if is_self(x, own) => {
                let field = out.fields.entry(name.clone()).or_insert((false, span));
                field.0 |= changes;
            }
            Kind::Local(name) if name == own => drop(out.whole.get_or_insert(span)),
            Kind::Dispatch(_, names) if names.iter().any(|n| n == own) => drop(out.whole.get_or_insert(span)),
            Kind::Field(x, ..) => self.read(x, own, changes, out),
            Kind::Index(x, i) => {
                self.read(x, own, changes, out);
                self.read(i, own, false, out);
            }
            Kind::Deref(x) => {
                let changes = changes && matches!(x.ty, Ty::RefMut(_));
                self.read(x, own, changes, out);
            }
            Kind::RefMut(x) => self.read(x, own, true, out),
            Kind::Call(name, xs) if self.is_on_self(name, xs, own) => {
                let uses = &self.uses[name];

                for (field, (is_changed, _)) in &uses.fields {
                    out.fields.entry(field.clone()).or_insert((false, span.clone())).0 |= is_changed;
                }

                if uses.whole.is_some() || self.listed.contains_key(name) {
                    out.whole.get_or_insert(span);
                }

                xs[1..].iter_mut().for_each(|x| self.read(x, own, false, out));
            }
            _ => {
                if let Kind::Block(stmts, _) = &mut e.kind {
                    for s in stmts {
                        if let Stmt::Assign(place, _) | Stmt::Update(place, ..) = s {
                            self.read(place, own, true, out);
                        }
                    }
                }

                e.parts(&mut |x| self.read(x, own, false, out));
            }
        }
    }

    fn is_on_self(&self, name: &str, xs: &[Expr], own: &str) -> bool {
        self.uses.contains_key(name) && receiver(&xs[0]).is_some_and(|x| is_self(&x, own))
    }

    /// The fields that a call of this method borrows, if not all of them.
    fn split(&self, name: &str, ignore_listed: bool) -> Option<&Uses> {
        let is_listed = self.listed.contains_key(name) && !ignore_listed;
        self.uses.get(name).filter(|uses| uses.whole.is_none() && !is_listed)
    }

    /// Lets the calls in these functions borrow only the fields they need.
    /// `ignore_listed`: also where a `val` line says all of them.
    pub fn split_calls(&mut self, p: &mut Program, fns: &[usize], ignore_listed: bool) {
        let mut needed = Vec::new();

        for &i in fns {
            self.calls(&mut p.fns[i].body, &p.types, None, ignore_listed, &mut needed);
        }

        while let Some(name) = needed.pop() {
            if !self.made.insert(name.clone()) {
                continue;
            }

            let Some(f) = p.fns.get(&name) else { continue };
            let mut f = f.clone();
            let (own, of) = self_of(&f).map(|(own, of)| (own.to_string(), of.clone())).expect("it has uses");
            self.calls(&mut f.body, &p.types, Some(&own), ignore_listed, &mut needed);
            let number = own.trim_start_matches("self");
            let borrows = borrows(&self.uses[&name], fields_of(&p.types, &of));
            let param =
                |(field, is_changed): &(&Field, bool)| (format!("{}{number}", field.name), lent(field, *is_changed));
            let params: Vec<(String, Ty)> = borrows.iter().map(param).collect();
            apart(&mut f.body, &own, &params);
            f.params.remove(0);
            f.split = params.len();
            f.params.extend(params);
            f.name = version(&name);

            if !ignore_listed {
                let method = name.rsplit_once('_').map_or(name.as_str(), |n| n.0);
                let fields = borrows.iter().map(|b| b.0.name.clone()).collect();
                p.own_fields.insert([short_name(&of), method.to_string()], fields);
            }

            p.fns.push(f.name.clone(), f);
        }
    }

    /// Calls the second versions. With `own`, only for calls on that `self`.
    fn calls(
        &self,
        e: &mut Expr,
        types: &Table<Ty, TypeDef>,
        own: Option<&str>,
        ignore: bool,
        needed: &mut Vec<String>,
    ) {
        e.parts(&mut |x| self.calls(x, types, own, ignore, needed));
        let Kind::Call(name, xs) = &mut e.kind else { return };
        let Some(uses) = self.split(name, ignore) else { return };
        let Some(of) = receiver(&xs[0]).filter(|x| own.is_none_or(|own| is_self(x, own))) else { return };
        let span = xs.remove(0).span;

        for (field, is_changed) in borrows(uses, fields_of(types, &of.ty)) {
            let place = Kind::Field(Box::new(of.clone()), field.name.clone());
            let place = Box::new(Expr { kind: place, ty: field.ty.clone(), span: span.clone() });
            let kind = if is_changed { Kind::RefMut(place) } else { Kind::Ref(place) };
            xs.push(Expr { kind, ty: lent(field, is_changed), span: span.clone() });
        }

        needed.push(name.clone());
        *name = version(name);
    }

    /// The method that is called at `at`, if its `val` line borrows more than
    /// it uses: its name, that line, and the fields it uses.
    pub fn listed_at(&self, p: &mut Program, i: usize, at: &[&Span]) -> Option<(String, Span, Vec<String>)> {
        let mut found = None;
        let mut look = |name: &str, span: &Span| {
            if at.contains(&span) && self.split(name, true).is_some() {
                found = self.listed.get(name).cloned().flatten().map(|line| (name.to_string(), line));
            }
        };
        each_call(&mut p.fns[i].body, &mut look);
        let (name, line) = found?;
        let fields = self.uses[&name].fields.keys().cloned().collect();
        Some((name.rsplit_once('_').map_or(name.clone(), |n| n.0.into()), line, fields))
    }
}

fn borrows<'a>(uses: &Uses, fields: &'a [Field]) -> Vec<(&'a Field, bool)> {
    let of = |f: &'a Field| uses.fields.get(&f.name).map(|(is_changed, _)| (f, *is_changed));
    fields.iter().filter_map(of).collect()
}

fn lent(field: &Field, is_changed: bool) -> Ty {
    let of = Box::new(field.ty.clone());

    if is_changed {
        Ty::RefMut(of)
    } else {
        Ty::Ref(of)
    }
}

/// `self.log` is what the parameter `log` points to.
fn apart(e: &mut Expr, own: &str, params: &[(String, Ty)]) {
    match &e.kind {
        Kind::Field(x, name) if is_self(x, own) => {
            let number = own.trim_start_matches("self");
            let (param, ty) = params.iter().find(|p| p.0 == format!("{name}{number}")).expect("a field it uses");
            let param = Expr { kind: Kind::Local(param.clone()), ty: ty.clone(), span: e.span.clone() };
            e.kind = Kind::Deref(Box::new(param));
        }
        _ => e.parts(&mut |x| apart(x, own, params)),
    }
}

fn each_call(e: &mut Expr, f: &mut dyn FnMut(&str, &Span)) {
    if let Kind::Call(name, xs) = &e.kind {
        f(name, &e.span);
        f(name, &xs.first().unwrap_or(e).span);
    }

    e.parts(&mut |x| each_call(x, f));
}
