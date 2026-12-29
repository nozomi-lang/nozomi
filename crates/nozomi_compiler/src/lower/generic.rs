//! Generic functions that a crate for Rust code has. Rust gets one function with a type
//! parameter, and Nozomi has an instance for each type that it can be: a number, a `bool`,
//! a `char`, a String, or a type of the `.nzi`.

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

impl<'a> Lowerer<'a> {
    pub(super) fn generic_function(&mut self, def: &'a FnDef, span: &Span, listed: &Listed, number: usize) -> ListedFn {
        let mut found = BTreeSet::new();
        params_in(&self.t.fns[&(def as *const _)], &mut found);
        let found: Vec<u32> = found.into_iter().collect();
        let bound = trait_name(&def.name);
        let is_taken = listed.types.iter().any(|t| short_name(&t.0) == bound) || TAKEN.contains(&bound.as_str());

        let wrong = match found[..] {
            [_] if is_taken => {
                let why = format!("Rust gets a trait `{bound}` with it, and there is another `{bound}`");
                Some((why, "give the function another name"))
            }
            [p] if !self.t.param_items.contains_key(&p) => None,
            _ => Some(("it has more than one type parameter".into(), "list one for the types that Rust needs")),
        };

        if let Some((why, help)) = wrong {
            self.refuse(&def.name, span, &why, help);
            return ListedFn::new(String::new(), vec![], Ty::Unit, span);
        }

        let param = found[0];
        let (name, traits) = self.t.params[param as usize].clone();
        let (jobs, types) = (self.jobs.len(), self.types.len());
        let mut f = self.instance_for(def, param, Ty::Param(name), span, listed, number);
        // Only its types count: nothing calls it.
        self.jobs.truncate(jobs);
        self.types.drain(types..).for_each(|t| _ = self.known_types.remove(&t));
        self.names.retain(|_, core| *core != f.core);
        self.check_listed(&f, &def.name, listed);

        for ty in self.types_for_rust(listed) {
            if traits.iter().all(|tr| self.has_trait(&ty, tr)) {
                let instance = self.instance_for(def, param, ty.clone(), span, listed, number);
                self.take_from_rust(&instance);
                f.instances.push((ty, instance));
            }
        }

        if f.instances.is_empty() {
            let traits: Vec<&str> = traits.iter().map(|tr| short_name(tr)).collect();
            let why = format!("no type here has {}", traits.join(" and "));
            self.refuse(&def.name, span, &why, &format!("write one that has it in `{}`", listed.file));
        }

        f
    }
    fn instance_for(
        &mut self,
        def: &'a FnDef,
        param: u32,
        ty: Ty,
        span: &Span,
        listed: &Listed,
        number: usize,
    ) -> ListedFn {
        let check::Ty::Fn(params, ret) = self.t.fns[&(def as *const _)].clone() else { unreachable!("a function") };
        let subst = Subst { params: [(param, ty)].into(), ..Subst::default() };
        self.cx = Ctx { scopes: vec![HashMap::new()], ..Ctx::default() };
        let types = params.iter().map(|p| self.ty_with(&p.ty, &subst)).collect();
        let ret = self.ty_with(&ret, &subst);
        let (core, types, ret) = self.instance(def, None, None, types, Some(&ret));
        ListedFn::new(core, named(def, types, listed, number), ret, span)
    }

    /// Those that Rust and Nozomi can each have a copy of.
    fn types_for_rust(&mut self, listed: &Listed) -> Vec<Ty> {
        let numbers = INTS.iter().map(|n| Ty::Int(n)).chain(FLOATS.iter().map(|n| Ty::Float(n)));
        let own = listed.types.iter().map(|(name, _)| Ty::Named(name.clone(), vec![]));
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

/// `total_area` works with types that have `TotalArea`, as `sum` does with `Sum` in Rust.
pub(crate) fn trait_name(function: &str) -> String {
    let big = |word: &str| word[..1].to_uppercase() + &word[1..];
    function.split('_').filter(|word| !word.is_empty()).map(big).collect()
}
