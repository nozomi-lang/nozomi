//! What a crate needs of the `async` functions that it runs itself, such as the handlers of `axum`:
//! which traits their parameters and their result have.

use super::*;
use crate::rust_crates::HANDLER;

/// Who an impl is for in `impl<F, Fut, A, R> Handler<(A,)> for F where F: FnOnce(A) -> Fut,
/// Fut: Future<Output = R>`.
struct Handled<'j> {
    takes: Vec<&'j str>,
    gives: Option<&'j str>,
}

impl Importer {
    /// The name for what such a trait asks: the traits that a parameter can have, and those that the
    /// result needs.
    pub(super) fn handler(&mut self, docs: &Rc<Docs>, tr: Id) -> Option<String> {
        let (docs, tr) = self.origin(docs, tr).ok()?;
        let name = format!("{HANDLER}{}", self.trait_path(&docs, tr)?);

        if self.asked.contains_key(&name) {
            return Some(name);
        }

        let (mut takes, mut gives): (Vec<&Json>, Vec<&Json>) = Default::default();
        self.asked.insert(name.clone(), vec![]);

        for id in ids(inner(docs.item(tr)?).1.get("implementations")) {
            let Some(imp) = docs.item(id).map(|i| inner(i).1) else { continue };
            let bounds = bounds_of(imp);
            let of = |name: &str| bounds.iter().find(|b| b.0 == name).map(|b| b.1.as_slice()).unwrap_or_default();
            let own = imp.get("for").and_then(|f| f.get("generic")).and_then(Json::str);
            let Some(handled) = own.and_then(|own| handled(own, &bounds)) else { continue };
            handled.takes.iter().for_each(|name| takes.extend_from_slice(of(name)));
            handled.gives.iter().for_each(|name| gives.extend_from_slice(of(name)));
        }

        let all = [takes, gives].map(|bounds| {
            let mut seen = HashSet::new();
            let traits = bounds.iter().filter_map(|b| bound(b)?.id).filter(|tr| seen.insert(*tr));
            let names = traits.filter_map(|tr| self.trait_of_crate(&docs, tr)).collect();

            Having::With(names)
        });
        self.asked.insert(name.clone(), all.into());
        Some(name)
    }

    fn trait_of_crate(&mut self, docs: &Rc<Docs>, tr: Id) -> Option<String> {
        let (docs, tr) = self.origin(docs, tr).ok()?;

        if STD.contains(&docs.name.as_str()) {
            return None;
        }

        let name = asked_name(&self.trait_path(&docs, tr)?);
        Some(self.answered(name, |s| s.impls_for_handlers(&docs, tr)))
    }

    /// The types with this trait, as in `impls_of`. Its impls can ask for a trait with the state in its
    /// brackets, as `impl<S, T: FromRequestParts<S>> FromRequest<S> for T` does.
    fn impls_for_handlers(&mut self, docs: &Rc<Docs>, tr: Id) -> Vec<Having> {
        let mut all = Vec::new();
        let mut known: HashMap<Id, Option<String>> = HashMap::new();

        for id in ids(docs.item(tr).and_then(|i| inner(i).1.get("implementations"))) {
            let Some(imp) = docs.item(id).map(|i| inner(i).1) else { continue };
            let Some(of) = imp.get("for") else { continue };
            let mut params = HashMap::new();

            for (own, bounds) in bounds_of(imp) {
                let mut traits = Vec::new();

                for asked in bounds.iter().filter_map(|b| bound(b)) {
                    let Some(tr) = asked.id else { continue };

                    // The impls for long tuples ask for the same traits again and again.
                    let is_of_std = docs.declared(tr).is_none_or(|d| STD.contains(&d.path[0].as_str()));
                    let is_same = asked.args.is_none() || !is_of_std;

                    if !is_same || !known.contains_key(&tr) {
                        let has_state = has_type_args(&asked, "");
                        let name = self.asked_trait(docs, &own, &asked, false);
                        let name = name.or_else(|| has_state.then(|| self.trait_of_crate(docs, tr)).flatten());
                        known.insert(tr, name);
                    }

                    traits.extend(known[&tr].clone());
                }

                params.insert(own, traits);
            }

            all.push(having(of, &params, docs));
        }

        all
    }

    /// What the types in the brackets of a `Json<T>` need so that it can be in a handler.
    pub(super) fn needs_of_handlers(&mut self) {
        let of_handlers = self.asked.iter().filter(|(name, _)| name.starts_with(HANDLER)).flat_map(|(_, all)| all);
        let mut traits: Vec<String> = of_handlers
            .filter_map(|of| if let Having::With(traits) = of { Some(traits) } else { None })
            .flatten()
            .map(|tr| crate::link::short_name(tr).to_string())
            .collect();
        traits.sort();
        traits.dedup();

        for (name, docs, id) in std::mem::take(&mut self.generic_types) {
            let Some(data) = docs.item(id).map(|i| inner(i).1).filter(|_| !traits.is_empty()) else { continue };

            for imp in ids(data.get("impls")) {
                let Some(imp) = docs.item(imp).map(|i| inner(i).1) else { continue };
                let tr = imp.has("trait").and_then(|t| t.get("id")).and_then(super::super::docs::id);
                let Some(tr) = tr.and_then(|tr| docs.declared(tr)?.path.last()) else { continue };

                if !traits.contains(tr) || imp.has("blanket_impl").is_some() {
                    continue;
                }

                let mut params = HashMap::new();

                for (own, bounds) in bounds_of(imp) {
                    let asked = bounds.iter().filter_map(|b| self.asked_trait(&docs, &own, &bound(b)?, true)).collect();
                    params.insert(own, asked);
                }

                let of = having(imp.get("for").unwrap_or(&Json::Null), &params, &docs);
                self.asked.entry(format!("{name} {tr}")).or_default().push(of);
            }
        }
    }
}

fn handled<'j>(own: &str, bounds: &[(String, Vec<&'j Json>)]) -> Option<Handled<'j>> {
    let of = |name: &str| bounds.iter().find(|b| b.0 == name).map(|b| b.1.as_slice()).unwrap_or_default();
    let called = of(own).iter().find_map(|b| bound(b)?.args?.get("parenthesized"))?;
    let generic = |t: &'j Json| t.get("generic").and_then(Json::str);
    let future = of(generic(called.has("output")?)?);
    let gives = future.iter().filter_map(|b| bound(b)).find(|b| b.trait_ == "Future")?;
    let constraints = gives.args.and_then(|a| a.get("angle_bracketed")?.get("constraints"))?.items();
    let output = constraints.iter().find(|c| name(c) == "Output");
    let output = output.and_then(|c| c.get("binding")?.get("equality")?.get("type"));
    let takes = called.get("inputs").map(|all| all.items()).unwrap_or_default().iter().filter_map(generic);
    Some(Handled { takes: takes.collect(), gives: output.and_then(generic) })
}
