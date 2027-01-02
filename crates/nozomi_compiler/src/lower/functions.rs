//! The program: one copy of each function for each set of argument types.

use super::borrows::{adds_borrows, borrows_in, only_borrows_differ, says_more, without_borrows};
use super::calls::mentions;
use super::generic::params_in;
use super::*;
use crate::check::{open_types::borrows_of_closure, FLOATS};
use crate::core::{DynType, RustImpl};
use crate::rust_crates::{has_unnamed, is_open_inside, why_private};
use std::collections::BTreeSet;

/// A function, and the type it is a method of.
pub(super) type Root<'a> = (Option<String>, &'a FnDef);

pub(super) fn is_concrete(t: &check::Ty) -> bool {
    match t {
        check::Ty::Var(_) | check::Ty::Param(_) | check::Ty::Error => false,
        check::Ty::Con(_, ts) | check::Ty::Tuple(ts) => ts.iter().all(is_concrete),
        check::Ty::Fn(ps, r) => ps.iter().all(|p| is_concrete(&p.ty)) && is_concrete(r),
    }
}

/// Is the open type `t` a part of this one?
fn has_open(of: &check::Ty, t: &check::Ty) -> bool {
    of == t
        || match of {
            check::Ty::Con(_, ts) | check::Ty::Tuple(ts) => ts.iter().any(|of| has_open(of, t)),
            check::Ty::Fn(ps, r) => ps.iter().any(|p| has_open(&p.ty, t)) || has_open(r, t),
            _ => false,
        }
}

/// Is it the `main` that `link.rs` made of a script's statements?
pub(crate) fn is_script(def: &FnDef) -> bool {
    def.name == "main" && def.span == def.body.span
}

/// Is this parameter a `(x: T)`? Then `T` can be a borrow.
pub(super) fn can_hold(def: &FnDef, ps: &[check::FnParam], i: usize) -> bool {
    let first = def.receiver.is_some() as usize;
    let is_written = matches!(def.params.get(i).map(|p| &p.ty), Some(Some(Type::Path { .. })));
    is_written && matches!(ps.get(first + i), Some(p) if matches!(p.ty, check::Ty::Param(_)))
}

/// Can this parameter keep the borrow `a`? A `(x: T)` can, and one without any type keeps a `&mut`
/// that the call writes.
fn keeps(def: &FnDef, ps: &[check::FnParam], i: usize, a: &Ty) -> bool {
    can_hold(def, ps, i) || matches!(a, Ty::RefMut(_)) && def.params.get(i).is_some_and(|p| p.ty.is_none())
}

/// Is a type parameter in this type known to be a borrow?
fn takes_borrow(t: &check::Ty, known: &Subst) -> bool {
    match t {
        check::Ty::Param(p) => matches!(known.params.get(p), Some(Ty::Ref(_))),
        check::Ty::Con(_, args) | check::Ty::Tuple(args) => args.iter().any(|t| takes_borrow(t, known)),
        _ => false,
    }
}

impl<'a> Lowerer<'a> {
    /// The program, unless this round finds something new about its functions. With it, how many of
    /// them `main` needs, and the notes of each, from the last one to the first.
    pub(super) fn program(
        &mut self,
        main: Option<&'a FnDef>,
        tests: &[&'a FnDef],
        [roots, generic]: &[Vec<Root<'a>>; 2],
        listed: Option<&Listed>,
    ) -> Option<(Program, usize, Vec<Noted<'a>>)> {
        let mut p = Program { crates: self.crates.clone(), ..Program::default() };
        self.cx = Ctx { scopes: vec![HashMap::new()], ..Ctx::default() };
        let main = main.filter(|def| !self.is_left_out(def));

        self.starts = main.iter().chain(tests).map(|def| *def as *const _).collect();

        if let Some(main) = main {
            (p.main, p.args) = self.main(main);
            let check::Ty::Fn(_, ret) = &self.t.fns[&(main as *const _)] else { unreachable!() };
            p.gives_code = check::gives_code(main, ret);
            p.about = main.docs.first().cloned().unwrap_or_default();
        }

        p.tests = tests.iter().map(|test| self.instance(test, None, None, vec![], None).0).collect();

        for def in main.iter().chain(tests) {
            self.error_text(def, &mut p);
        }

        if let Some(listed) = listed {
            let (all, made) = match listed.is_for_c {
                true => (self.listed_for_c(listed), vec![]),
                false => self.listed(listed),
            };
            p.listed = all;
            made.into_iter().for_each(|f| p.fns.push(f.name.clone(), f));
        }

        for (number, c) in self.worked_out.clone().iter().enumerate() {
            let f = self.worked_out(number, c);
            p.tests.push(f.name.clone());
            p.fns.push(f.name.clone(), f);
        }

        // With roots, this is only to look for mistakes in.
        let is_built = roots.is_empty() && generic.is_empty() && self.worked_out.is_empty();

        // All of the core Vector and String, since the runtime uses them too.
        if is_built {
            for (tn, def) in self.core_methods() {
                self.generic(tn, def);
            }
        }

        let mut glue: HashMap<Ty, ([Option<String>; 6], Vec<RustImpl>)> = HashMap::new();
        let mut as_dyn = Vec::new();
        let mut roots = roots.iter();
        // The generic functions that nothing calls, once the others are done.
        let mut unused = None;
        let mut fns = Vec::new();
        // How many functions `main` needs.
        let mut used = None;

        loop {
            while let Some(job) = self.jobs.pop() {
                let lowered = self.again(&job).unwrap_or_else(|| self.anew(job));

                for pair in &lowered.notes.dyns {
                    if !self.dyns.contains(pair) {
                        self.dyns.push(pair.clone());
                    }
                }

                fns.push(lowered);
            }

            // After everything `main` needs.
            if let Some((self_name, def)) = roots.next() {
                // Its calls say more than its types.
                if self.given_mut.contains(&(*def as *const _)) || self.is_left_out(def) {
                    continue;
                }

                self.is_used = false;
                used.get_or_insert(fns.len());
                self.root(self_name.clone(), def);
                continue;
            }

            if let Some((self_name, def)) = unused.get_or_insert_with(|| self.unused(generic)).next() {
                self.is_used = false;
                used.get_or_insert(fns.len());
                self.unused_generic(self_name, def);
                continue;
            }

            for ty in self.types[glue.len()..].to_vec() {
                let shown = if self.is_shown_to_rust(&ty) { "Display" } else { "" };
                let made = if self.is_made_in_rust(&ty) { "Default" } else { "" };
                let of = ["Drop", "Clone", "Eq", "Ord", shown, made].map(|tr| self.trait_fn(&ty, tr));
                let rust_impls = self.rust_impls(&ty);
                glue.insert(ty, (of, rust_impls));
            }

            while let Some((of, to)) = self.dyns.get(as_dyn.len()).cloned() {
                let methods = self.dyn_impl(&of, &to);
                as_dyn.push((of, to, methods));
            }

            if self.jobs.is_empty() && glue.len() == self.types.len() {
                break;
            }
        }

        self.last.clear();

        if self.leave_out_more(&fns) {
            self.start_over();
            return None;
        }

        if self.changed {
            self.keep(fns);
            self.of_types = Notes::default();
            return None;
        }

        let used = used.unwrap_or(fns.len());
        let (fns, notes): (Vec<_>, Vec<_>) = fns.into_iter().map(|f| (f.function, (f.job, f.notes))).unzip();
        fns.into_iter().rev().for_each(|f| p.fns.push(f.name.clone(), f));
        let mut i = 0;

        while i < self.types.len() {
            let ty = self.types[i].clone();
            i += 1;
            let Ty::Named(n, _) = &ty else { continue };

            if is_rust(&ty) {
                if self.is_copy(&ty) {
                    p.rust_copies.insert(ty.clone());
                }

                p.rust_types.push(ty);
                continue;
            }

            if is_dyn(n) {
                let methods = self.dyn_methods(&ty);
                let impls = as_dyn.iter().filter(|d| d.1 == ty).map(|d| (d.0.clone(), d.2.clone())).collect();
                p.dyns.push(DynType { ty, methods, impls, keeps: vec![] });
                continue;
            }

            let vs = self.variants(&ty);

            let is_c = self.structs.get(n).is_some_and(|s| s.is_c);
            let collection = self.structs.get(n).and_then(|s| crate::link::collection(s, self.library));
            let place = self.structs.get(n).map(|s| s.span.start).or(self.enums.get(n).map(|e| e.span.start));
            let of_library = place.is_some_and(|at| self.library.iter().any(|part| part.contains(&at)));
            let of_package = place.is_some_and(|at| self.other_packages.iter().any(|part| part.contains(&at)));
            let kind = if self.structs.contains_key(n) {
                TypeKind::Struct(vs.into_iter().next().unwrap().fields)
            } else if self.enums.contains_key(n) {
                TypeKind::Enum(vs)
            } else {
                self.unsupported(&(0..0), &format!("the type `{n}`"));
                continue;
            };

            let copy = self.is_copy(&ty);
            let mut deriving = self.deriving(n).to_vec();
            deriving.retain(|tr| !matches!(tr.as_str(), "Eq" | "Ord" | "Hash") || self.compares(&ty, tr));
            let ([drop, clone, eq, cmp, display, default], rust_impls) = glue.remove(&ty).unwrap_or_default();
            let has_error = rust_impls.iter().any(|i| crate::rust_crates::is_error_trait(&i.tr));
            let is_error = (of_library || of_package) && display.is_some() && !has_error;
            let cloneable = self.cloneable(&ty, &mut HashSet::new());
            let is_single = self.crates.is_hidden(&ty) && self.is_single(&ty, &mut HashSet::new());
            let def = TypeDef {
                ty,
                copy,
                cloneable,
                is_single,
                deriving,
                is_c,
                collection,
                of_library,
                kind,
                drop,
                clone,
                eq,
                cmp,
                display,
                is_error,
                default,
                rust_impls,
            };
            p.types.push(def.ty.clone(), def);
        }

        p.lent_types = self.crates.lent_types();
        p.types_using_borrows = self.crates.types_using_borrows();
        drop_unlent(&mut p);
        self.notes.add(std::mem::take(&mut self.of_types));
        Some((p, used, notes))
    }

    pub(super) fn add_notes(&mut self, p: &mut Program, all: Vec<Noted>) {
        all.into_iter().for_each(|(_, notes)| self.notes.add(notes));
        p.needed = self.all_needed();
        p.index_places = std::mem::take(&mut self.notes.index_places);
        p.piped_indexes = std::mem::take(&mut self.notes.piped_indexes);
        p.filled_maps = std::mem::take(&mut self.notes.filled);
        p.twins = std::mem::take(&mut self.notes.twins);
        p.borrows = self.notes.borrows();
        p.typed_borrows = std::mem::take(&mut self.notes.typed_borrows);
        p.named_values = std::mem::take(&mut self.notes.named_values);
        p.own_names = std::mem::take(&mut self.notes.own_names);
    }

    fn main(&mut self, main: &'a FnDef) -> (String, Vec<MainArg>) {
        let check::Ty::Fn(ps, _) = self.signature(main) else { unreachable!() };
        let mut args = Vec::new();
        // An argument whose type nothing fixes is text, as in `nozomi run`.
        let text = |t: Ty| if t == Ty::Unit { Ty::Str } else { t };
        let tys: Vec<Ty> = ps.iter().map(|p| text(self.ty(&p.ty))).collect();

        for ((p, ty), docs) in main.params.iter().zip(&tys).zip(main.docs.iter().skip(1)) {
            let default = p.default.as_ref().map(|d| {
                let e = self.expr(d, Some(ty));
                self.own_as(e, ty)
            });
            let name = p.label.clone().unwrap_or_else(|| crate::print::pat(&p.pat));
            args.push(MainArg { name, docs: docs.clone(), ty: ty.clone(), flag: p.label.is_some(), default });
        }

        (self.instance(main, None, None, tys, None).0, args)
    }

    /// A program that fails with an error that has its own `Display` ends with that text. For another
    /// type of the program, `main` also says how to give it one.
    fn error_text(&mut self, start: &'a FnDef, p: &mut Program) {
        let check::Ty::Fn(_, ret) = self.signature(start) else { return };
        let Ty::Result(_, error) = self.ty(&ret) else { return };

        if p.error_texts.contains_key(&error) {
            return;
        }

        let borrowed = Ty::Ref(error.clone());
        let e = ex(Kind::Local("e".into()), borrowed.clone(), &start.span);

        let body = match (self.own_display(&error), &self.t.main_error) {
            (Some(fmt), _) => self.shown_by(fmt, e),
            (None, Some(name)) if p.tests.is_empty() => {
                let help = Part::Text(crate::lower::no_display(name));
                ex(Kind::Format(vec![Part::Hole(e, Some("?".into())), help]), Ty::Str, &start.span)
            }
            _ => return,
        };
        let name = self.function_name("error_text", "");
        p.error_texts.insert(*error, name.clone());
        p.fns.push(name.clone(), made_function(name, vec![("e".into(), borrowed)], body));
    }

    /// The functions of the program: those without type parameters, and the generic ones.
    pub(super) fn roots(&self, file: &'a ast::File) -> [Vec<Root<'a>>; 2] {
        let is_library = |def: &FnDef| file.library.iter().any(|l| l.contains(&def.span.start));
        let is_rust = |name: &str| name.starts_with("Rust.");
        let mut roots = Vec::new();

        for item in &file.items {
            if let ast::Stmt::Fns { fns, .. } = item {
                roots.extend(fns.iter().map(|def| (None, def)));
            }
        }

        for (name, methods) in &self.t.methods {
            roots.extend(methods.iter().map(|(def, _)| (Some(name.clone()), *def)));
        }

        roots.retain(|(of, def)| {
            !is_library(def)
                && !crate::rust_crates::is_foreign(def)
                && self.t.fns.contains_key(&(*def as *const _))
                && !is_rust(of.as_ref().unwrap_or(&def.name))
        });
        roots.sort_by_key(|(_, def)| def.span.start);
        let (concrete, generic) = roots.into_iter().partition(|(_, def)| is_concrete(&self.t.fns[&(*def as *const _)]));
        [concrete, generic]
    }

    /// The ones that have no instance yet.
    fn unused(&self, generic: &[Root<'a>]) -> std::vec::IntoIter<Root<'a>> {
        let used: HashSet<*const FnDef> = self.names.keys().map(|key| key.0).collect();
        let is_unused = |def: &FnDef| !used.contains(&(def as *const _)) && !self.is_left_out(def);
        let unused = generic.iter().filter(|(_, def)| is_unused(def));
        unused.cloned().collect::<Vec<_>>().into_iter()
    }

    /// An instance to look for mistakes in. Each type parameter is the type that allows the
    /// most, so what is wrong here is wrong for all types that the program has.
    fn unused_generic(&mut self, self_name: Option<String>, def: &'a FnDef) {
        let id = def as *const _;
        let of = self.t.self_types.get(&id).cloned();
        let sig = self.signature(def);
        let mut found = BTreeSet::new();
        params_in(&sig, &mut found);
        of.iter().for_each(|of| params_in(of, &mut found));
        let mut subst = Subst::default();

        for p in found {
            // `T.Item` follows from `T`.
            if !self.t.param_items.contains_key(&p) {
                let Some(ty) = self.easiest_type(p) else { return };
                subst.params.insert(p, ty);
            }
        }

        let check::Ty::Fn(params, ret) = sig else { unreachable!("a function") };
        self.cx = Ctx { scopes: vec![HashMap::new()], ..Ctx::default() };
        let mut types: Vec<Ty> = params.iter().map(|p| self.ty_with(&p.ty, &subst)).collect();
        self.give_borrows_of_impl(def, &mut types);
        let ret = self.ty_with(&ret, &subst);
        let of = self_name.map(|name| Owner { name, ty: of.map(|of| self.ty_with(&of, &subst)) });
        self.instance(def, of, None, types, Some(&ret));
    }

    /// A type with the bounds of this type parameter, if there is one: a number or another
    /// small value if possible, since those can be used after a move.
    fn easiest_type(&self, param: u32) -> Option<Ty> {
        let bounds = &self.t.params[param as usize].1;
        let has_all = |t: &Ty| bounds.iter().all(|tr| self.has_trait(t, tr));
        let plain = INTS.iter().map(|n| Ty::Int(n)).chain(FLOATS.iter().map(|n| Ty::Float(n)));

        if let Some(t) = plain.chain([Ty::Bool, Ty::Char, Ty::Str]).find(has_all) {
            return Some(t);
        }

        let structs = self.structs.iter().filter(|(_, s)| s.generics.is_empty()).map(|(name, _)| name);
        let enums = self.enums.iter().filter(|(_, e)| e.generics.is_empty()).map(|(name, _)| name);
        let mut own: Vec<Ty> = structs.chain(enums).map(|name| Ty::Named(name.clone(), vec![])).collect();
        own.retain(has_all);
        own.into_iter().min_by_key(|t| (!self.is_copy(t), t.to_string()))
    }

    /// In an `impl Roads<&Town>`, `self` has a `&Town` in it. A call gives the type with the borrow,
    /// but nobody calls a root.
    fn give_borrows_of_impl(&mut self, def: &FnDef, types: &mut [Ty]) {
        let own = self.impl_types.get(&(def as *const _)).copied().filter(|_| def.receiver.is_some());

        if let (Some(own), Some(ty)) = (own, types.first_mut()) {
            *ty = self.with_borrows(own, ty.clone());
        }
    }

    pub(super) fn root(&mut self, self_name: Option<String>, def: &'a FnDef) -> (String, Vec<Ty>, Ty) {
        let check::Ty::Fn(ps, _) = self.signature(def) else { unreachable!() };
        self.cx = Ctx { scopes: vec![HashMap::new()], ..Ctx::default() };
        let mut tys: Vec<Ty> = ps.iter().map(|p| self.ty(&p.ty)).collect();
        self.give_borrows_of_impl(def, &mut tys);
        let jobs = self.jobs.len();
        let root = self.instance(def, self_name.map(Owner::from), None, tys, None);

        if let Some(job) = self.jobs.get(jobs) {
            self.guessed.insert(job.key.clone());
        }

        root
    }

    /// The one method of `impl Drop for …`, or of `Clone`, `Eq`, `Ord`, `Display` or `Default`.
    pub(super) fn trait_fn(&mut self, ty: &Ty, tr: &str) -> Option<String> {
        let Ty::Named(n, _) = ty else { return None };
        let def = self.trait_def(ty, tr)?;
        let actual = vec![ty.clone(); def.receiver.is_some() as usize + def.params.len()];
        // Without a `self`, nothing else says which type it is.
        let owner = Owner { name: n.clone(), ty: def.receiver.is_none().then(|| ty.clone()) };
        Some(self.instance(def, Some(owner), None, actual, None).0)
    }

    /// The same, for who only wants to know if there is one.
    pub(super) fn trait_def(&mut self, ty: &Ty, tr: &str) -> Option<&'a FnDef> {
        let Ty::Named(n, args) = ty else { return None };

        // Entries<T> implements Clone only when its items do.
        if tr == "Clone" && n == "Nozomi.Core.Entries" && !self.cloneable(&args[0], &mut HashSet::new()) {
            return None;
        }

        if matches!(tr, "Eq" | "Ord") && !self.compares(ty, tr) {
            return None;
        }

        self.t.methods.get(n)?.iter().find(|m| m.1.as_deref() == Some(tr)).map(|m| m.0)
    }

    /// The type of a function as it is written, for any type parameters.
    pub(super) fn signature(&mut self, def: &'a FnDef) -> check::Ty {
        let id = def as *const _;

        if !self.t.fns.contains_key(&id) {
            self.check_if_waiting(def);
        }

        self.t.fns[&id].clone()
    }

    fn check_if_waiting(&mut self, def: &'a FnDef) {
        self.t.check_if_waiting(def);

        if !self.t.exprs.is_empty() {
            Rc::make_mut(&mut self.types_of).extend(std::mem::take(&mut self.t.exprs));
        }
    }

    /// The methods of the types in `std/core/vector.nz` and
    /// `std/core/string.nz`, with those types.
    fn core_methods(&self) -> Vec<(String, &'a FnDef)> {
        let mut types: Vec<&String> = self.t.methods.keys().filter(|n| crate::link::is_single(n)).collect();
        types.sort();
        types.into_iter().flat_map(|n| self.t.methods[n].iter().map(|(def, _)| (n.clone(), *def))).collect()
    }
    /// The one instance of a method that works for every type: its name.
    pub(super) fn generic(&mut self, tn: String, def: &'a FnDef) -> String {
        let id = def as *const _;

        if !self.generic_names.contains_key(&id) {
            let params = self.t.params.iter().enumerate();
            let params = params.map(|(i, (name, _))| (i as u32, Ty::Param(name.clone()))).collect();
            let any = Subst { params, ..Subst::default() };
            let check::Ty::Fn(ps, r) = self.signature(def) else { unreachable!() };
            let of_caller = std::mem::take(&mut self.notes);
            let actual = ps.iter().map(|p| self.ty_with(&p.ty, &any)).collect();
            let ret = self.ty_with(&r, &any);
            let name = self.instance(def, Some(tn.into()), None, actual, Some(&ret)).0;
            let notes = std::mem::replace(&mut self.notes, of_caller);
            self.generic_names.insert(id, (name, Rc::new(notes)));
        }

        // Each function that calls it says the same, whoever is the first one.
        let (name, said) = self.generic_names[&id].clone();
        self.notes.asked.extend(said.asked.iter().cloned());
        said.types.iter().for_each(|(t, is_exact)| _ = self.notes.types.add(t, *is_exact));
        name
    }
    /// The type parameters of an instance, with their bounds.
    fn generics(&self, actual: &[Ty], ret: &Ty, subst: &Subst) -> Vec<(String, Vec<String>)> {
        let mut names = Vec::new();
        actual.iter().chain([ret]).for_each(|t| t.params(&mut names));
        let bounds = |name: &String| {
            let ids = subst.params.iter().filter(|(_, t)| matches!(t, Ty::Param(p) if p == name));
            let mut all: Vec<String> = ids.flat_map(|(id, _)| self.t.params[*id as usize].1.clone()).collect();
            all.sort();
            all.dedup();
            all
        };
        names.into_iter().map(|n| (n.clone(), bounds(&n))).collect()
    }

    /// The copy of `def` for these argument types: its name, the types its
    /// parameters are passed as, and its result.
    pub(super) fn instance(
        &mut self,
        def: &'a FnDef,
        of: Option<Owner>,
        local: Option<&LocalFn<'a>>,
        actual: Vec<Ty>,
        hint: Option<&Ty>,
    ) -> (String, Vec<Ty>, Ty) {
        if self.leaves_core_empty && !self.t.fns.contains_key(&(def as *const _)) {
            self.t.give_if_written(def);
        }

        let sig = self.signature(def);
        let check::Ty::Fn(ps, r) = &sig else { unreachable!() };
        let awaited = |r: &'_ check::Ty| match r {
            check::Ty::Con(_, args) if def.is_async => args[0].clone(),
            r => r.clone(),
        };
        let r = &awaited(r);
        // What a call gives.
        let given = |ret: Ty| if def.is_async { Ty::Future(bx(ret)) } else { ret };
        // A local function shares the type arguments of the function around it.
        let mut subst = if local.is_some() { self.cx.subst.clone() } else { Subst::default() };
        // `&mut &String` and a captured `let mut x = &y` can get another borrow,
        // so that one stays.
        let first = def.receiver.is_some() as usize;
        let last = first + def.params.len();

        let is_open = |i: usize| i >= first && matches!(ps.get(i), Some(p) if matches!(p.ty, check::Ty::Param(_)));
        let promised = self.t.promised.get(&(def as *const _)).copied();
        // The `&mut` that only the trait writes is put around the type later.
        let is_mut_in_trait = |i: usize| {
            let in_trait = promised.and_then(|v| v.params.get(i)).map(|p| &p.ty);
            matches!(in_trait, Some(Type::Ref { mutable: true, .. })) && def.params[i].ty.is_none()
        };

        let mut actual: Vec<Ty> = actual
            .iter()
            .enumerate()
            .map(|(i, t)| match t {
                Ty::Ref(_) if i >= last => t,
                Ty::Ref(of) if i >= first && can_hold(def, ps, i - first) && !self.is_copy(of) => t,
                // `lent_type` leaves only one that the call hands over.
                Ty::RefMut(_) if i >= first && keeps(def, ps, i - first, t) && !is_mut_in_trait(i - first) => t,
                _ => borrow_there(t).filter(|_| is_open(i)).unwrap_or(t.strip()),
            })
            .cloned()
            .collect();

        if let (Some(own), Some(ty)) =
            (self.t.self_types.get(&(def as *const _)), of.as_ref().and_then(|of| of.ty.as_ref()))
        {
            self.learn(own, ty, &mut subst);
        }

        let through = self.only_known_borrows(def, ps, r, &mut actual, &subst);

        // Each type behind a `dyn` has one method for all calls, and it is lent its functions.
        if matches!(actual.first().map(Ty::strip), Some(Ty::Named(n, _)) if is_dyn(n)) {
            for a in &mut actual {
                if let Ty::Stored(function) = a {
                    *a = (**function).clone();
                }
            }
        }

        // `(key: &T -> K)`: the function is lent its arguments.
        for (p, a) in def.params.iter().zip(actual.iter_mut().skip(first)) {
            if let (Some(Type::Fn { params, .. }), Ty::Fn(ps, _)) = (&p.ty, a) {
                for (t, p) in params.iter().zip(ps) {
                    if matches!(t, Type::Ref { mutable: false, .. }) && !matches!(p, Ty::Ref(_)) && !self.is_copy(p) {
                        *p = p.clone().by_ref();
                    }
                }
            }
        }

        if def.is_c {
            actual = ps.iter().map(|p| c_functions::c_param(self.ty_with(&p.ty, &subst))).collect();
        }

        let mut of_impl = subst.clone();

        if let (Some(p), Some(a), true) = (ps.first(), actual.first(), def.receiver.is_some()) {
            self.learn_inside(&p.ty, a, &mut of_impl);
        }

        let own = self.impl_types.get(&(def as *const _)).copied();
        let self_type = std::mem::replace(&mut self.self_type, own);
        let says_more = |t: &&Type| says_more(t) || own.is_some() && mentions(t, &["Self".into()]);

        for ((p, scheme), a) in def.params.iter().zip(&ps[first..]).zip(actual.iter_mut().skip(first)) {
            if let Some(written) = p.ty.as_ref().filter(says_more) {
                // A `T` can be a borrow, also that of an `impl<T>`.
                let given = if mentions(written, &def.generics) || takes_borrow(&scheme.ty, &of_impl) {
                    a.clone()
                } else {
                    without_borrows(a)
                };
                let found = self.with_borrows(written, given);
                *a = borrow_there(&found).unwrap_or(found.strip()).clone();
            }
        }

        let rank = |a: &Ty| match a {
            Ty::Ref(_) => 0,
            Ty::RefMut(_) => 1,
            _ => 2,
        };
        let known_as = actual.iter().enumerate().map(|(i, a)| if through.contains(&i) { a.strip() } else { a });
        let mut given_first: Vec<_> = ps.iter().zip(known_as).collect();
        given_first.sort_by_key(|(_, a)| rank(a));

        for (p, a) in given_first {
            self.learn_inside(&p.ty, a, &mut subst);
        }

        match hint {
            Some(Ty::Future(h)) if def.is_async => self.learn(r, h, &mut subst),
            Some(h) => self.learn(r, h, &mut subst),
            None => {}
        }

        // In a `Map<K, &V>` the value to insert is a borrow.
        for (i, (p, a)) in ps.iter().zip(&mut actual).enumerate() {
            let found = self.ty_with(&p.ty, &subst);

            if let (Ty::Fn(..), Ty::Stored(function)) = (&*a, &found) {
                if only_borrows_differ(a, function) {
                    *a = (**function).clone();
                }
            } else if *a == *found.strip() || *a == without_borrows(&found) {
                *a = found;
            } else if let (Ty::Fn(given, _), Ty::Fn(taken, _)) = (a, found) {
                // A `&T` where `T` has borrows in it.
                let written = match i.checked_sub(first).and_then(|i| def.params.get(i)).map(|p| &p.ty) {
                    Some(Some(Type::Fn { params, .. })) => params.as_slice(),
                    _ => &[],
                };

                for (i, (p, found)) in given.iter_mut().zip(taken).enumerate() {
                    // The `&` of a `&mut` to a number is that number.
                    let is_read = matches!(written.get(i), Some(Type::Ref { mutable: false, .. }));

                    if is_read && matches!(&found, Ty::RefMut(t) if *p == **t) {
                        continue;
                    }

                    if matches!(p, Ty::Ref(_)) && adds_borrows(found.strip(), p.strip()) {
                        *p = found.strip().clone().by_ref();
                    } else if *p == without_borrows(&found) {
                        *p = found;
                    }
                }
            }
        }

        let ret = self.ty_with(r, &subst).stored();
        // A function without `self` can ask its type for more than it takes and
        // returns: `T.zero`.
        let own_type = self.t.self_types.get(&(def as *const _)).cloned().map(|t| self.ty_with(&t, &subst));
        let key: Key = (def, actual.clone(), ret.clone(), own_type);
        let self_name = of.map(|of| of.name);
        // `-> &Vector<Entry>` and `-> &Entry?` lend a part of a parameter.

        let ret = match def.ret.as_ref().or(promised.map(|v| &v.ret).filter(says_more)) {
            Some(written) => self.with_borrows(written, ret),
            None => match self.next_item(def, self_name.as_deref(), actual.first()) {
                Some(item) => item,
                // `let above n = move fun (x: &Order) -> …`: the `&` stands in the `fun`.
                None => borrows_of_closure(&def.body).map_or(ret.clone(), |t| self.with_borrows(&t, ret)),
            },
        };

        self.self_type = self_type;

        // How each parameter is passed: as written, in the trait if not here,
        // or as inferred.
        let mut written: Vec<Option<Mode>> = Vec::new();

        if let Some(r) = def.receiver {
            written.push(Some(match r {
                Receiver::Ref => Mode::Read,
                Receiver::RefMut => Mode::Mut,
                Receiver::Value => Mode::Own,
            }));
        }

        for (i, p) in def.params.iter().enumerate() {
            let in_trait = promised.and_then(|v| v.params.get(i)).map(|p| &p.ty);
            written.push(p.ty.as_ref().or(in_trait).map(|t| match t {
                Type::Ref { mutable: true, .. } => Mode::Mut,
                Type::Ref { .. } | Type::Slice(_) => Mode::Read,
                _ => Mode::Own,
            }));
        }

        if self.main == Some(def as *const _) {
            written.iter_mut().for_each(|w| *w = Some(Mode::Own));
        }

        let is_given_mut = |(t, w): (&Ty, &Option<Mode>)| matches!(t, Ty::RefMut(_)) && w.is_none();

        if actual.iter().zip(&written).any(is_given_mut) && self.given_mut.insert(def) {
            self.changed = true;
        }

        let inferred = self.modes.entry(key.clone()).or_insert_with(|| vec![Mode::Read; actual.len()]).clone();
        let params: Vec<Ty> = actual
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let mode = written.get(i).copied().flatten().unwrap_or(inferred[i]);

                match mode {
                    _ if written.get(i).is_some_and(|w| is_given_mut((t, w))) => t.clone(),
                    // Its type doesn't say which, so the body does.
                    _ if matches!(t, Ty::Fn(..)) && inferred[i] == Mode::Own => t.clone().stored(),
                    // `(f: &T) : &T`: what it gives is a borrow of one in a value, and so it gets one.
                    _ if matches!(t, Ty::Fn(..)) && ret.has(&t.clone().stored().by_ref()) => {
                        t.clone().stored().by_ref()
                    }
                    _ if matches!(t, Ty::Fn(..)) => t.clone().by_ref(),
                    // Its steps run once, so nobody needs it afterwards.
                    _ if matches!(t, Ty::Lazy(_)) => t.clone(),
                    Mode::Mut => Ty::RefMut(bx(t.clone())),
                    Mode::Read if !self.is_copy(t) => t.clone().by_ref(),
                    _ => t.clone(),
                }
            })
            .collect();
        if let Some(name) = self.names.get(&key) {
            let name = name.clone();
            self.notes.errors.extend(self.refused.get(&key).into_iter().flatten().cloned());
            self.notes.asked.push((Rc::new(Asked { key, modes: inferred, name: name.clone() }), true));
            return (name, params, given(ret));
        }

        let errors = self.notes.errors.len();

        // Who calls an `unsafe` function vouches for what is behind a pointer, also for how long.
        let is_vouched = def.is_unsafe && params.iter().any(|t| matches!(t, Ty::Ptr(..)));

        if matches!(&ret, Ty::Ref(_) | Ty::RefMut(_)) && !is_vouched && !params.iter().any(|t| self.holds(t)) {
            let e = no_borrow_to_return(&def.name, &def.span);

            // A text and a constant are there for ever. The ownership check knows it better.
            let is_of_rust = |name: &str| self.crates.fns.get(name).is_some_and(|f| f[0].is_value);
            let is_own = |name: &str| self.consts.contains_key(name) || self.t.free_fns.contains_key(name);
            let is_there = |name: &str| is_own(name) || is_of_rust(name);

            match &ret {
                Ty::RefMut(_) => self.notes.errors.push(e),
                _ if gives_variable(&def.body, &is_there) => self.if_others.push(e),
                _ => {}
            }
        }

        let parts = params.iter().map(|t| ("gets", t)).chain([("gives", &ret)]);

        if let Some((how, t)) = parts.into_iter().find(|(_, t)| has_unnamed(t)) {
            let why = why_private(t).unwrap_or("a part of that type has no name".into());
            let message = format!("`{}` {how} a `{}`, and {why}", def.name, t.strip());
            let can_say = how == "gives" && is_open_inside(t);
            let more = if can_say { ", or write its type if all of it has a name" } else { "" };
            self.error("unsupported", &def.span, message).help =
                Some(format!("use such a value in the function that makes it{more}"));
        }

        match &self.notes.errors[errors..] {
            [] => _ = self.refused.remove(&key),
            errors => _ = self.refused.insert(key.clone(), errors.to_vec()),
        }

        let generics = self.generics(&key.1, &key.2, &subst);

        let name = match &self_name {
            // `vector_push`: there is only one, and the runtime calls it.
            Some(tn) if crate::link::is_single(tn) => {
                format!("{}_{}", crate::link::short_name(tn).to_lowercase(), def.name)
            }
            of => {
                let mut of = of.clone().unwrap_or_default();

                if !subst.vars.is_empty() || !subst.params.is_empty() {
                    of += &format!("{:?}", (&key.1, &key.2, &key.3));
                }

                self.function_name(&def.name, &of)
            }
        };

        if self.cx.key.as_ref().is_some_and(|caller| self.guessed.contains(caller)) {
            self.guessed.insert(key.clone());
        }

        if !(subst.vars.is_empty() && subst.params.is_empty()) && self.is_endless(&key, def) {
            self.notes.asked.push((Rc::new(Asked { key, modes: inferred, name: name.clone() }), false));
            return (name, params, given(ret));
        }

        self.names.insert(key.clone(), name.clone());
        self.notes.asked.push((Rc::new(Asked { key: key.clone(), modes: inferred, name: name.clone() }), true));
        self.jobs.push(Rc::new(Job {
            key,
            name: name.clone(),
            def,
            params: params.clone(),
            ret: ret.clone(),
            subst,
            generics,
            self_name,
            local: local.cloned(),
        }));
        (name, params, given(ret))
    }

    /// Does `f` call `f (Some x)`? Each type makes its own function, and there would be no end to
    /// them. A few that grow can still end, where a trait has another method for each type.
    fn is_endless(&mut self, key: &Key, def: &FnDef) -> bool {
        const MANY: usize = 2_000;
        const IN_A_ROW: usize = 5;
        const IS_KNOWN: usize = usize::MAX;

        if let Some(caller) = &self.cx.key {
            self.asked_by.insert(key.clone(), caller.clone());
        }

        let size = |key: &Key| key.1.iter().chain([&key.2]).chain(&key.3).map(Ty::size).sum::<usize>();
        let all = self.asked_sizes.entry(key.0).or_default();

        if *all == IS_KNOWN {
            return true;
        }

        *all += size(key);

        if *all < MANY {
            return false;
        }

        let mut growing = vec![key];
        let mut at = key;

        while let Some(caller) = self.asked_by.get(at) {
            if caller.0 == key.0 && size(caller) < size(growing[growing.len() - 1]) {
                growing.push(caller);
            }

            at = caller;
        }

        let [.., third, second, first] = &growing[..] else { return false };

        if growing.len() < IN_A_ROW {
            return false;
        }

        let i = (0..first.1.len()).find(|&i| first.1[i] != second.1[i]);
        let types = i.map(|i| [first, second, third].map(|key| key.1[i].strip()));
        self.asked_sizes.insert(key.0, IS_KNOWN);
        let calls = match types {
            Some([a, b, c]) => format!("with a `{a}` it needs itself with a `{b}`, then with a `{c}`, and so on"),
            None => "each call of it needs another one with a larger type".into(),
        };
        let help = "each type makes a function of its own: call it with the same type each time";
        self.error("endless-type", &def.span, format!("there is no end to `{}`: {calls}", def.name)).help =
            Some(help.into());
        true
    }

    /// A `(x: T)` that gets `&a` or `&mut a` holds the borrow, unless something else says
    /// that `T` is the value. Gives the parameters without a type that are a `&mut T` then.
    fn only_known_borrows(
        &self,
        def: &FnDef,
        ps: &[check::FnParam],
        gives: &check::Ty,
        actual: &mut [Ty],
        known: &Subst,
    ) -> Vec<usize> {
        let first = def.receiver.is_some() as usize;
        let has_type = |i: usize| i >= first && can_hold(def, ps, i - first);
        let is_lent =
            |i: usize, a: &Ty| i >= first && keeps(def, ps, i - first, a) && matches!(a, Ty::Ref(_) | Ty::RefMut(_));
        let has_no_type = |i: usize| i >= first && def.params.get(i - first).is_some_and(|p| p.ty.is_none());
        // Beside a `&mut n`, a plain value is refused later. Without a type that is only for a
        // number that the function gives back, since that would be a copy.
        let has_mut = |t: &check::Ty| {
            ps.iter().zip(actual.iter()).any(|(p, a)| p.ty == *t && matches!(a, Ty::RefMut(_))) && !is_concrete(t)
        };
        let mut known = known.clone();

        for (i, (p, a)) in ps.iter().zip(actual.iter()).enumerate() {
            let is_copied = has_no_type(i) && self.is_copy(a) && has_open(gives, &p.ty);
            let is_beside = (has_type(i) || is_copied) && has_mut(&p.ty);

            if !is_lent(i, a) && !is_beside && !matches!(a, Ty::Fn(..)) {
                self.learn_inside(&p.ty, a, &mut known);
            }
        }

        let mut through = Vec::new();

        for (i, (p, a)) in ps.iter().zip(actual).enumerate() {
            let known = match &p.ty {
                check::Ty::Param(id) => known.params.get(id),
                check::Ty::Var(id) => known.vars.get(id),
                _ => None,
            };

            if !is_lent(i, a) || known.is_none_or(|t| matches!(t, Ty::Ref(_) | Ty::RefMut(_))) {
                continue;
            }

            if has_no_type(i) {
                through.push(i);
            } else {
                *a = a.strip().clone();
            }
        }

        through
    }

    pub(super) fn function(&mut self, job: &Job<'a>) -> Function {
        let def = job.def;
        let is_library = self.library.iter().any(|part| part.contains(&def.span.start));
        let shown = match &job.self_name {
            Some(of) => format!("{}.{}", crate::link::short_name(of), def.name),
            None => crate::link::short_name(&def.name).to_string(),
        };
        let written = (!is_library).then(|| shown.clone());
        self.start_names();
        self.at = def.span.clone();
        self.notes.errors.extend(self.refused.get(&job.key).into_iter().flatten().cloned());
        self.cx = Ctx {
            key: Some(job.key.clone()),
            function: &def.name,
            scopes: vec![HashMap::new()],
            subst: job.subst.clone(),
            ret: vec![job.ret.clone()],
            is_async: def.is_async || is_script(def) && self.t.awaits_at_top,
            self_name: job.self_name.clone(),
            body: Some(&def.body),
            start: def.span.start,
            ..Ctx::default()
        };
        let promised = self.t.promised.get(&(def as *const _)).copied();
        let is_promised = promised.is_some();
        let sig = self.signature(def);
        let check::Ty::Fn(schemes, gives) = &sig else { unreachable!() };
        let is_left_out = self.is_left_out(def);
        let is_empty = is_left_out || self.needs_no_body(def, &job.generics, &job.params, &job.ret);

        if !is_empty {
            self.check_if_waiting(def);
        }

        let mut params = Vec::new();
        let mut stmts = Vec::new();
        let mut tys = job.params.iter().cloned();
        let mut i = 0;

        if def.receiver.is_some() {
            let ty = tys.next().unwrap();
            let name = self.declare("self", ty.clone(), false, None);
            params.push((name, ty));
            i = 1;
        }

        for (n, p) in def.params.iter().enumerate() {
            // `let fmt &self f`, which has one too many for `Display`. That is an error already.
            let Some(ty) = tys.next() else { break };
            let in_trait = promised.and_then(|v| v.params.get(n)).map(|p| &p.ty);
            // A `Copy` value is passed as itself, also where the trait says `&Self`.
            let is_copy_of_lent = matches!(in_trait, Some(Type::Ref { mutable: false, .. })) && self.is_copy(&ty);

            if is_copy_of_lent && p.ty.is_none() && !matches!(ty, Ty::Ref(_)) {
                self.note_borrows(&p.pat, &Ty::Ref(bx(ty.clone())));
            } else if p.ty.is_none() && !is_concrete(&schemes[i].ty) && has_open(gives, &schemes[i].ty) {
                // `same : A -> A`, where `A` can be a `&mut`.
                self.note_borrows(&p.pat, if matches!(ty, Ty::RefMut(_)) { ty.strip() } else { &ty });
            } else {
                self.note_param(p, &ty);
            }

            match &p.pat.kind {
                PatKind::Bind { name, mutable } => {
                    let is_function = matches!(ty.strip(), Ty::Fn(..)) || matches!(ty, Ty::Stored(_));
                    let is_lent = matches!(ty, Ty::RefMut(_));
                    let inferred = (p.ty.is_none() && !is_lent || is_function)
                        && !is_promised
                        && self.main != Some(def as *const _);
                    // A parameter the body takes over may also be changed.
                    let owned = inferred && !self.is_copy(&ty) && !matches!(ty, Ty::Ref(_) | Ty::RefMut(_));

                    if *mutable {
                        self.note_mutable(&p.pat, name);
                    }

                    let name = self.declare(name, ty.clone(), *mutable || owned, inferred.then_some((i, false)));

                    if p.label.is_none() {
                        self.bound.insert(name.clone(), p.pat.span.start);
                    }

                    self.cx.params.insert(name.clone(), (p.pat.span.clone(), is_promised));

                    params.push((name, ty));
                }
                _ => {
                    let name = self.fresh("param");
                    self.cx.vars.insert(
                        name.clone(),
                        Var {
                            ty: ty.clone(),
                            mutable: false,
                            param: (p.ty.is_none() && !is_promised).then_some((i, false)),
                        },
                    );
                    let e = ex(Kind::Local(name.clone()), ty.clone(), &p.pat.span);
                    let holds_mut = !matches!(ty, Ty::RefMut(_)) && self.has_mut_inside(&ty);
                    let value = match &ty {
                        _ if names_a_rest(&p.pat) || holds_mut => self.borrow_place(e),
                        Ty::Ref(_) => self.borrow_place(e),
                        Ty::RefMut(_) => self.borrow_mut(e),
                        _ => self.take(e),
                    };
                    let pat = self.pat(&p.pat, &value.ty.clone());

                    if p.ty.is_none() && !is_promised {
                        self.parts_of_param(&pat, &ty, i);
                    }

                    stmts.push(Stmt::Let { pat, value, else_: None });
                    params.push((name, ty));
                }
            }

            i += 1;
        }

        if let Some(l) = &job.local {
            for (name, constant) in &l.constants {
                self.cx.scopes[0].entry(name.clone()).or_insert(constant.clone());
            }

            // A parameter can have the name of a function: `let size (size: u32) = …`.
            for (name, def) in &l.fns {
                let f = LocalFn { def, ..l.clone() };
                self.cx.scopes[0].entry(name.clone()).or_insert(Entry::Fn(f));
            }

            for (source, core) in &l.captures {
                let ty = tys.next().unwrap();
                self.cx.vars.insert(core.clone(), Var { ty: ty.clone(), mutable: false, param: Some((i, true)) });
                self.cx.scopes[0].entry(source.clone()).or_insert(Entry::Var(core.clone()));
                params.push((core.clone(), ty));
                i += 1;
            }
        }

        if self.starts.contains(&(def as *const _)) {
            stmts.extend(self.late_constants());
        }

        let ret = job.ret.clone();
        let implicit_ok = matches!(&ret, Ty::Result(ok, _) if **ok == Ty::Unit)
            && crate::ast::fn_is_fallible(def)
            && self.type_of(&def.body) == Ty::Unit;
        let is_method_of_dyn = self.cx.self_name.as_deref().is_some_and(is_dyn);
        last_steps(&def.body, &mut self.last_steps);
        self.lent_texts.clear();
        last_values(&def.body, &mut self.results);
        self.self_type = self.impl_types.get(&(def as *const _)).copied();
        self.def = Some(def).filter(|_| self.cx.subst.vars.is_empty() && self.cx.subst.params.is_empty());

        if let Some(written) = def.ret.as_ref().filter(|t| borrows::has_borrow(t)) {
            let exact = self.in_brackets("Rust.", |l| l.with_borrows(written, ret.clone()));
            self.annotate(&def.body, &exact);
        }

        let mut body = if is_empty {
            ex(Kind::Todo, ret.clone(), &def.span)
        } else if def.is_c {
            self.c_function(def, &params, &ret)
        } else if is_method_of_dyn {
            let names = params.iter().map(|p| p.0.clone()).collect();
            ex(Kind::Dispatch(def.name.clone(), names), ret.clone(), &def.span)
        } else if implicit_ok {
            let b = self.tail(&def.body, &Ty::Unit);
            stmts.push(Stmt::Expr(b));
            let ok = ex(Kind::Variant("Ok".into(), vec![unit(&def.span)]), ret.clone(), &def.span);
            ex(Kind::Block(stmts, Some(bx(ok))), ret.clone(), &def.span)
        } else {
            let b = self.tail(&def.body, &ret);

            if stmts.is_empty() {
                b
            } else {
                ex(Kind::Block(stmts, Some(bx(b))), ret.clone(), &def.span)
            }
        };

        self.notes.is_wrong |= !self.t.left_out.is_empty() && super::beside::has_error(&sig);

        if is_left_out {
            (self.notes.errors, self.notes.warnings) = Default::default();
            self.notes.mutable.clear();
        }

        self.settle_futures(&mut body, false);
        self.refuse_borrowed_constants(&body);
        self.keep_new_values_whole(&body, true);
        Function {
            name: job.name.clone(),
            written,
            shown,
            generics: job.generics.clone(),
            params,
            is_async: def.is_async || is_script(def) && self.t.awaits_at_top,
            ret,
            writes_borrow: def.ret.as_ref().is_some_and(has_borrow),
            body,
            span: def.span.clone(),
            lending: Lending::default(),
            closures: Closures::default(),
            functions: HashMap::new(),
            last_calls: HashSet::new(),
            split: 0,
            own_fields: match &def.listed_self {
                Some(crate::ast::ListedSelf { fields: Some(fields), span }) => {
                    OwnFields::Listed(fields.clone(), span.clone())
                }
                Some(own) => OwnFields::All(Some(own.span.clone())),
                None if is_promised => OwnFields::All(None),
                None => OwnFields::Used,
            },
        }
    }

    /// Is this a function of `std/core` that is only looked at from outside? Its own mistakes would
    /// be ours, and its types say all that others ask of it, unless there is a borrow or a `fun`
    /// in what it is given.
    fn needs_no_body(&mut self, def: &FnDef, generics: &[(String, Vec<String>)], params: &[Ty], ret: &Ty) -> bool {
        let is_core = self.cx.self_name.as_deref().and_then(crate::link::core_file_of).is_some();

        if !self.leaves_core_empty || !is_core {
            return false;
        }

        let says_how = self.t.promised.contains_key(&(def as *const _)) || def.params.iter().all(|p| p.ty.is_some());
        let subst = &self.cx.subst;
        let given: Vec<Ty> = subst.vars.values().chain(subst.params.values()).cloned().collect();
        says_how
            && !params.iter().any(|t| matches!(t.strip(), Ty::Fn(..)))
            && !given.iter().any(|t| matches!(t, Ty::Fn(..)) || self.holds(t))
            && (!self.holds(ret) || crate::ownership::says_by_types(generics, params.first(), ret))
    }

    /// `type Item = &T` says what a `next` without a written type returns.
    fn next_item(&mut self, def: &FnDef, of: Option<&str>, actual: Option<&Ty>) -> Option<Ty> {
        let (of, actual) = (of.filter(|_| def.name == "next")?, actual?);
        self.t.items.contains_key(&(of.to_string(), "Item".to_string())).then(|| option(self.item_of(actual, "Item")))
    }

    pub(super) fn declare(&mut self, name: &str, ty: Ty, mutable: bool, param: Option<(usize, bool)>) -> String {
        let core = if is_made_up(name) { self.fresh(&name.replace(' ', "made_")) } else { self.fresh_for(name) };

        if let Some(there) = self.cx.in_place.clone().filter(|_| *ty.strip() == Ty::hidden()) {
            self.cx.in_rust.insert(core.clone(), there);
        }

        self.cx.vars.insert(core.clone(), Var { ty, mutable, param });
        self.cx.scopes.last_mut().unwrap().insert(name.to_string(), Entry::Var(core.clone()));
        core
    }
    /// `note_borrows`, where a `&mut` is only the type if every call gives one.
    fn note_param(&mut self, p: &ast::Param, ty: &Ty) {
        if p.ty.is_none() && !matches!(ty, Ty::RefMut(_)) {
            self.notes.value_params.insert(p.pat.span.start);
        }

        self.note_borrows(&p.pat, ty);
    }

    /// `let first (a, _) = a` takes its parameter, since it gives a part of it away.
    fn parts_of_param(&mut self, pat: &Pat, ty: &Ty, i: usize) {
        for (name, part) in pat.names() {
            let is_stored = self.bound.get(name).is_some_and(|at| self.stored_borrows.contains(at));

            if matches!(ty, Ty::Ref(_) | Ty::RefMut(_)) {
                if !is_stored && matches!(part, Ty::Ref(_) | Ty::RefMut(_)) {
                    self.cx.parts.insert(name.clone(), i);
                }
            } else if !self.is_copy(part) && !self.holds(part) {
                // The body may also change what it takes over.
                self.cx.vars.get_mut(name).unwrap().mutable = true;
            }
        }
    }

    pub(super) fn note_borrows(&mut self, pat: &ast::Pat, ty: &Ty) {
        // A `T` that is a borrow here isn't one for every `T`.
        let subst = &self.cx.subst;
        let chosen: Vec<Ty> = subst.vars.values().chain(subst.params.values()).cloned().collect();
        let is_borrowed = chosen.iter().any(|t| self.holds(t));

        // A callback is passed by reference internally. Its signature still
        // says which of its arguments and results are borrows.
        let ty = match ty.strip() {
            f @ Ty::Fn(..) => f,
            _ if self.holds(ty) => ty,
            _ if chosen.is_empty() || is_borrowed => return,
            _ => ty,
        };

        self.notes.borrows.push((pat.span.start, borrows_in(ty), is_borrowed));
    }
    pub(super) fn lookup(&self, name: &str) -> Option<Entry<'a>> {
        self.cx.scopes.iter().rev().find_map(|s| s.get(name)).cloned()
    }
    pub(super) fn local(&mut self, core: &str, span: &Span) -> Expr {
        if let Some(t) = self.cx.in_rust.get(core).cloned() {
            return self.seen_in_rust(core, t, span);
        }

        ex(Kind::Local(core.to_string()), self.cx.vars[core].ty.clone(), span)
    }
    pub(super) fn scoped<T>(&mut self, f: impl FnOnce(&mut Self) -> T) -> T {
        self.cx.scopes.push(HashMap::new());
        let r = f(self);
        self.cx.scopes.pop();
        r
    }
}

/// A function that isn't in the source.
pub(super) fn made_function(name: String, params: Vec<(String, Ty)>, body: Expr) -> Function {
    Function {
        name,
        written: None,
        shown: String::new(),
        generics: vec![],
        params,
        is_async: false,
        ret: body.ty.clone(),
        writes_borrow: false,
        span: body.span.clone(),
        body,
        lending: Lending::default(),
        closures: Closures::default(),
        functions: HashMap::new(),
        last_calls: HashSet::new(),
        split: 0,
        own_fields: OwnFields::Used,
    }
}

/// The checker has a `MinSpanningTree<Graph>` where the program has a
/// `MinSpanningTree<&Graph>`, and Rust may not allow the first one at all.
fn drop_unlent(p: &mut Program) {
    let is_lent = |t: &Ty, of: &Ty| t != of && without_borrows(t) == *of;
    let doubtful: Vec<Ty> =
        p.rust_types.iter().filter(|of| p.rust_types.iter().any(|t| is_lent(t, of))).cloned().collect();

    if doubtful.is_empty() {
        return;
    }

    let mut used: HashSet<Ty> = p
        .types
        .iter()
        .flat_map(|t| match &t.kind {
            TypeKind::Struct(fields) => fields.iter().map(|f| f.ty.clone()).collect::<Vec<_>>(),
            TypeKind::Enum(variants) => variants.iter().flat_map(|v| &v.fields).map(|f| f.ty.clone()).collect(),
        })
        .collect();

    for f in p.fns.iter_mut() {
        used.extend(f.params.iter().map(|p| p.1.clone()).chain([f.ret.clone()]));
        add_types(&mut f.body, &mut used);
    }

    p.rust_types.retain(|t| !doubtful.contains(t) || used.iter().any(|u| u.has(t)));
}
fn add_types(e: &mut Expr, all: &mut HashSet<Ty>) {
    all.insert(e.ty.clone());
    e.parts(&mut |x| add_types(x, all));
}

/// Can `body` give a variable, or a part of one? `is_there`: the names that last for ever.
fn gives_variable(body: &ast::Expr, is_there: &impl Fn(&str) -> bool) -> bool {
    match &body.kind {
        ExprKind::Name(name) => !is_there(name),
        ExprKind::Field(of, _) | ExprKind::Index(of, _) | ExprKind::Ref { expr: of, .. } => {
            gives_variable(of, is_there)
        }
        ExprKind::If { then, else_: Some(other), .. } | ExprKind::IfLet { then, else_: Some(other), .. } => {
            gives_variable(then, is_there) || gives_variable(other, is_there)
        }
        ExprKind::Match { arms, .. } => arms.iter().any(|a| gives_variable(&a.body, is_there)),
        ExprKind::Block(stmts) => matches!(stmts.last(), Some(ast::Stmt::Expr(e)) if gives_variable(e, is_there)),
        _ => false,
    }
}

/// The error for a function that returns a borrow of what it made.
pub(crate) fn no_borrow_to_return(name: &str, span: &Span) -> CheckError {
    let message = format!("`{name}` returns a borrow, but none of its parameters is one");
    let help = "return the value itself, or a copy made with `.clone`: what a function makes is gone when it ends, \
                and only a text or a constant is there for ever";
    CheckError { help: Some(help.into()), ..CheckError::new("borrow-outlives-value", span, message) }
}
