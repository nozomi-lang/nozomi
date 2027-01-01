//! Traits with types in their brackets that a function of a crate asks for, as in `M:
//! Service<Request>`. An impl for a type of Nozomi can be in the crate of the trait, and in the one of
//! those types.

use super::handlers::types_in;
use super::*;

impl Importer {
    /// Are all types in the brackets of this trait ones of the crate itself, of that of the trait, or
    /// of Rust's library? Then no other crate can have an impl for a type of Nozomi.
    pub(super) fn are_types_known(&self, docs: &Docs, asked: &Bounded) -> bool {
        let Some(tr) = asked.id.and_then(|id| docs.declared(id)) else { return false };
        types_in(asked.args).all(|t| {
            let declared = t.get("resolved_path").and_then(|p| p.get("id")).and_then(id);
            let declared = declared.and_then(|id| docs.declared(id));
            let is_near = |d: &Declared| d.own || d.path[0] == tr.path[0] || STD.contains(&d.path[0].as_str());
            t.get("primitive").is_some() || declared.is_some_and(is_near)
        })
    }

    /// The name of such a trait, if it can be known which types lack it.
    pub(super) fn asked_with_known_types(&mut self, docs: &Rc<Docs>, asked: &Bounded) -> Option<String> {
        if !self.are_types_known(docs, asked) {
            return None;
        }

        let (home, tr) = self.origin(docs, asked.id?).ok()?;
        let short = |t: &Json| {
            let declared = docs.declared(t.get("resolved_path")?.get("id").and_then(id)?)?;
            declared.path.last().cloned()
        };
        let types: Vec<String> = types_in(asked.args)
            .filter_map(|t| t.get("primitive").and_then(Json::str).map(String::from).or_else(|| short(t)))
            .collect();
        let name = format!("{}<{}>", asked_name(&self.trait_path(&home, tr)?), types.join(", "));

        Some(self.answered(name, |s| {
            let of_home = ids(home.item(tr).and_then(|i| inner(i).1.get("implementations")));
            let of_home = of_home.iter().filter_map(|id| home.item(*id)).map(|item| (&home, tr, inner(item).1));
            let here = home.declared(tr).filter(|_| home.name != docs.name).and_then(|d| docs.seen_as(&d.path));
            let here = here.into_iter().flat_map(|tr| docs.impls_of(tr, asked.args).map(move |imp| (docs, tr, imp)));
            let all = of_home.chain(here).filter(|(_, tr, imp)| !is_for_lent(imp, *tr));
            let having = |(docs, _, imp): (&Rc<Docs>, Id, &Json)| {
                let params = s.params_of(docs, imp);
                Some(having(imp.get("for")?, &params, docs))
            };
            all.filter_map(having).collect()
        }))
    }

    /// The types of a crate that have a trait of another one, and those whose borrows have it. `None`
    /// if any borrow can.
    pub(super) fn types_with_far_trait(
        &self,
        docs: &Docs,
        tr: &Declared,
        args: Option<&Json>,
    ) -> Option<(Vec<String>, Vec<String>)> {
        let (mut has, mut has_lent) = (Vec::new(), Vec::new());
        let named = |t: &Json| {
            let declared = docs.declared(t.get("resolved_path").and_then(|p| p.get("id")).and_then(id)?)?;
            declared.own.then(|| declared.path.last().cloned())?
        };

        for imp in docs.impls_of(docs.seen_as(&tr.path)?, args) {
            match imp.get("for").and_then(Json::only)? {
                ("generic", _) => return None,
                ("borrowed_ref", t) => match t.get("type")? {
                    t if t.get("generic").is_some() => return None,
                    t => has_lent.extend(named(t)),
                },
                _ => has.extend(imp.get("for").and_then(named)),
            }
        }

        Some((has, has_lent))
    }
}

/// Is it an `impl<R: Runs<Job>> Runs<Job> for &mut R`? It says nothing about the values themselves.
fn is_for_lent(imp: &Json, tr: Id) -> bool {
    let lent = imp.get("for").and_then(|of| of.get("borrowed_ref")?.get("type")?.get("generic")?.str());
    let bounds = bounds_of(imp);
    let of_it = bounds.iter().filter(|(own, _)| Some(own.as_str()) == lent).flat_map(|(_, all)| all);
    of_it.into_iter().any(|b| bound(b).is_some_and(|b| b.id == Some(tr)))
}
