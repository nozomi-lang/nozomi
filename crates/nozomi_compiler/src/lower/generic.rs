//! Generic functions that a crate for Rust code has. Rust gets one function with type
//! parameters, and Nozomi has an instance for each combination of types that it can be: a
//! number, a `bool`, a `char`, a String, or a type of the `.nzi`.

use super::listed::{named, Listed};
use super::*;
use crate::check::FLOATS;
use crate::link::short_name;
use std::collections::BTreeSet;

/// Names that `lib.rs` uses for what Rust means by them.
const TAKEN: [&str; 14] = [
    "Box", "Err", "Error", "Fn", "FnMut", "HashMap", "HashSet", "None", "Ok", "Option", "Result", "Some", "String",
    "Vec",
];

/// Most monomorphized combinations for one generic function in a Rust crate.
const MAX_INSTANCES: usize = 512;

impl<'a> Lowerer<'a> {
    pub(super) fn generic_function(
        &mut self,
        def: &'a FnDef,
        of: Option<&String>,
        shown: &str,
        span: &Span,
        listed: &Listed,
        number: usize,
    ) -> ListedFn {
        let mut found = Vec::new();
        ordered_params_in(&self.t.fns[&(def as *const _)], &mut found);
        let bound = match of {
            Some(ty) => format!("{}{}", short_name(ty), trait_name(&def.name)),
            None => trait_name(&def.name),
        };
        let is_taken = listed.types.iter().any(|t| short_name(&t.0) == bound) || TAKEN.contains(&bound.as_str());

        if is_taken {
            let why = format!("Rust gets a trait `{bound}` with it, and there is another `{bound}`");
            self.refuse(shown, span, &why, "give the function another name");
            return ListedFn::new(String::new(), vec![], Ty::Unit, span);
        }

        if found.is_empty() || found.iter().any(|p| self.t.param_items.contains_key(p)) {
            self.refuse(
                shown,
                span,
                "its type parameter has associated types",
                "list one for the types that Rust needs",
            );
            return ListedFn::new(String::new(), vec![], Ty::Unit, span);
        }

        let all_types = self.types_for_rust(listed);
        let mut param_tys = Vec::with_capacity(found.len());
        let mut candidates = Vec::with_capacity(found.len());

        for &param in &found {
            let (name, traits) = self.t.params[param as usize].clone();
            param_tys.push(Ty::Param(name));
            let matching: Vec<Ty> =
                all_types.iter().filter(|ty| traits.iter().all(|tr| self.has_trait(ty, tr))).cloned().collect();

            if matching.is_empty() {
                let traits: Vec<&str> = traits.iter().map(|tr| short_name(tr)).collect();
                let why = format!("no type here has {}", traits.join(" and "));
                self.refuse(shown, span, &why, &format!("write one that has it in `{}`", listed.file));
                return ListedFn::new(String::new(), vec![], Ty::Unit, span);
            }

            candidates.push(matching);
        }

        let total = candidates.iter().try_fold(1usize, |acc, c| acc.checked_mul(c.len()));
        if total.is_none_or(|n| n > MAX_INSTANCES) {
            self.refuse(
                shown,
                span,
                "its type parameters make too many combinations for Rust",
                "add trait bounds, or list functions for the types that Rust needs",
            );
            return ListedFn::new(String::new(), vec![], Ty::Unit, span);
        }

        let (jobs, types) = (self.jobs.len(), self.types.len());
        let mut f = self.instance_for(def, of, &found, &param_tys, span, listed, number);
        // Only its types count: nothing calls it.
        self.jobs.truncate(jobs);
        self.types.drain(types..).for_each(|t| _ = self.known_types.remove(&t));
        self.names.retain(|_, core| *core != f.core);
        self.check_listed(&f, shown, listed);

        if !self.errors.is_empty() {
            return f;
        }

        let mut combos = vec![Vec::with_capacity(found.len())];
        for list in &candidates {
            let mut next = Vec::with_capacity(combos.len() * list.len());
            for prefix in &combos {
                for ty in list {
                    let mut c = prefix.clone();
                    c.push(ty.clone());
                    next.push(c);
                }
            }
            combos = next;
        }

        for combo in combos {
            let instance = self.instance_for(def, of, &found, &combo, span, listed, number);
            self.take_from_rust(&instance);
            f.instances.push((combo, instance));
        }

        f
    }
    fn instance_for(
        &mut self,
        def: &'a FnDef,
        of: Option<&String>,
        params_ids: &[u32],
        tys: &[Ty],
        span: &Span,
        listed: &Listed,
        number: usize,
    ) -> ListedFn {
        let check::Ty::Fn(params, ret) = self.t.fns[&(def as *const _)].clone() else { unreachable!("a function") };
        let subst = Subst { params: params_ids.iter().copied().zip(tys.iter().cloned()).collect(), ..Subst::default() };
        self.cx = Ctx { scopes: vec![HashMap::new()], ..Ctx::default() };
        let types = params.iter().map(|p| self.ty_with(&p.ty, &subst)).collect();
        let ret = self.ty_with(&ret, &subst);
        let (core, types, ret) = self.instance(def, of.cloned().map(Into::into), None, types, Some(&ret));
        ListedFn::new(core, named(def, types, listed, number), ret, span)
    }

    /// Those that Rust and Nozomi can each have a copy of.
    fn types_for_rust(&mut self, listed: &Listed) -> Vec<Ty> {
        let numbers = INTS.iter().map(|n| Ty::Int(n)).chain(FLOATS.iter().map(|n| Ty::Float(n)));
        let own =
            listed.types.iter().filter(|(_, gs, _)| gs.is_empty()).map(|(name, _, _)| Ty::Named(name.clone(), vec![]));
        let mut all: Vec<Ty> = numbers.chain([Ty::Bool, Ty::Char, Ty::Str]).chain(own).collect();
        all.retain(|t| self.not_copied(t).is_none());
        all
    }
    pub(super) fn has_trait(&self, t: &Ty, tr: &str) -> bool {
        let own = |name: &str, tr: &str| self.t.impls.get(name).is_some_and(|all| all.iter().any(|own| own == tr));
        let is_std = ["Eq", "Ord", "Hash", "Copy", "Clone", "Debug", "Display", "Default"].contains(&tr);

        match t {
            Ty::Named(name, _) => own(name, tr) || tr == "Debug" || tr == "Clone" && own(name, "Copy"),
            Ty::Float(_) if matches!(tr, "Eq" | "Ord" | "Hash") => false,
            Ty::Str if tr == "Copy" => false,
            t => is_std || own(&t.to_string(), tr),
        }
    }

    /// Has this type `Eq`, `Ord` or `Hash` with these type arguments? A `Cell<T>` that derives
    /// `Eq` has it only if the `T` does. Rust has a `==` for floats too.
    pub(super) fn compares(&self, t: &Ty, tr: &str) -> bool {
        let all = |ts: &[Ty]| ts.iter().all(|t| self.compares(t, tr));

        match t {
            Ty::Named(n, _) if !self.t.impls.get(n).is_some_and(|all| all.iter().any(|own| own == tr)) => false,
            Ty::Named(n, args) if is_rust(t) => {
                let needs = self.crates.types.get(n).and_then(|of| of.needs.get(tr));
                needs
                    .is_none_or(|needs| args.iter().zip(needs).all(|(t, is_needed)| !is_needed || self.compares(t, tr)))
            }
            Ty::Named(n, args) => match self.t.conditions.get(&(n.clone(), tr.to_string())) {
                Some(bounds) => args.iter().zip(bounds).all(|(t, bounds)| {
                    bounds.iter().all(|tr| match tr.as_str() {
                        "Eq" | "Ord" | "Hash" => self.compares(t, tr),
                        _ => self.has_trait(t, tr),
                    })
                }),
                None => self.marker(n) || all(args),
            },
            Ty::Vector(t) | Ty::Option(t) | Ty::Range(t) | Ty::Ref(t) | Ty::RefMut(t) => self.compares(t, tr),
            Ty::Map(a, b) => tr == "Eq" && self.compares(a, tr) && self.compares(b, tr),
            Ty::Result(a, b) => self.compares(a, tr) && self.compares(b, tr),
            Ty::Tuple(ts) => all(ts),
            Ty::Float(_) => tr != "Hash",
            Ty::Unit | Ty::Bool | Ty::Int(_) | Ty::Char | Ty::Str | Ty::Param(_) => true,
            _ => false,
        }
    }
}

pub(super) fn params_in(t: &check::Ty, found: &mut BTreeSet<u32>) {
    match t {
        check::Ty::Var(_) | check::Ty::Error => {}
        check::Ty::Param(p) => drop(found.insert(*p)),
        check::Ty::Con(_, ts) | check::Ty::Tuple(ts) => ts.iter().for_each(|t| params_in(t, found)),
        check::Ty::Fn(params, ret) => {
            params.iter().for_each(|p| params_in(&p.ty, found));
            params_in(ret, found);
        }
    }
}

fn ordered_params_in(t: &check::Ty, found: &mut Vec<u32>) {
    match t {
        check::Ty::Var(_) | check::Ty::Error => {}
        check::Ty::Param(p) => {
            if !found.contains(p) {
                found.push(*p);
            }
        }
        check::Ty::Con(_, ts) | check::Ty::Tuple(ts) => ts.iter().for_each(|t| ordered_params_in(t, found)),
        check::Ty::Fn(params, ret) => {
            params.iter().for_each(|p| ordered_params_in(&p.ty, found));
            ordered_params_in(ret, found);
        }
    }
}

/// `total_area` works with types that have `TotalArea`, as `sum` does with `Sum` in Rust.
pub(crate) fn trait_name(function: &str) -> String {
    let big = |word: &str| word[..1].to_uppercase() + &word[1..];
    function.split('_').filter(|word| !word.is_empty()).map(big).collect()
}
