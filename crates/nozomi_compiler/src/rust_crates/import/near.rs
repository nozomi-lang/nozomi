//! What a program means with a name that a type of a crate doesn't have.
//!
//! The docs say which names there are. Only a program with such an error pays for looking.

use super::*;
use crate::arguments::distance;
use crate::check::{nearest, Misspelt, Ty as Checked};

/// A method or a constant of a type, and the trait that the program has to name for it.
struct Near {
    name: String,
    needs: Option<String>,
}

impl AlreadyRead {
    /// Say what is near the names that the types of crates don't have.
    pub fn name_what_is_near(&mut self, errors: &mut [CheckError]) {
        if self.homes.is_empty() && self.traits.is_empty() || errors.iter().all(|e| e.misspelt.is_none()) {
            return;
        }

        let mut importer = Importer::after(std::mem::take(self));

        for e in errors {
            let Some(wrong) = e.misspelt.take() else { continue };

            match importer.near(&wrong) {
                Some(Near { name, needs }) => e.offer_near(&wrong, &name, needs.as_deref()),
                None if e.help.is_none() => e.help = importer.what_it_has(&wrong),
                None => {}
            }
        }

        *self = importer.leave();
    }
}

impl Importer {
    /// To ask once more about what a program uses, without reading it again.
    fn after(mut read: AlreadyRead) -> Importer {
        let (homes, traits) = (std::mem::take(&mut read.homes), std::mem::take(&mut read.traits));
        let (docs, seen_in) = (std::mem::take(&mut read.docs), std::mem::take(&mut read.seen_in));
        let package = read.package.take();
        Importer {
            homes,
            traits,
            seen_in,
            package,
            docs: docs.into_iter().map(|(name, docs)| (name, Ok(docs))).collect(),
            ..Importer::new("", vec![], CratesFor::Run, read, String::new())
        }
    }

    /// What the next check of the same program doesn't have to read again.
    pub(super) fn leave(&mut self) -> AlreadyRead {
        let docs = std::mem::take(&mut self.docs);
        AlreadyRead {
            package: self.package.take().or(self.read.package.take()),
            docs: docs.into_iter().filter_map(|(name, docs)| Some((name, docs.ok()?))).collect(),
            crates_first: false,
            homes: std::mem::take(&mut self.homes),
            traits: std::mem::take(&mut self.traits),
            seen_in: std::mem::take(&mut self.seen_in),
        }
    }

    fn near(&mut self, wrong: &Misspelt) -> Option<Near> {
        let mut found: Vec<Near> = vec![];

        for of in &wrong.of {
            self.of_its_impls(of, wrong, &mut found);
            self.of_named_traits(of, wrong, &mut found);
        }

        // The right name can only lack the `use` of its trait.
        found.retain(|near| near.name != wrong.name || near.needs.is_some());

        // Few people get the first letter wrong.
        let has_other_start = |name: &str| name.chars().next() != wrong.name.chars().next();
        found.into_iter().min_by_key(|near| {
            let far = distance(&wrong.name, &near.name);
            (far, near.needs.is_some(), has_other_start(&near.name), near.name.clone(), near.needs.clone())
        })
    }

    /// What the type of a crate has itself, if no name is near.
    fn what_it_has(&self, wrong: &Misspelt) -> Option<String> {
        let of = wrong.of.first()?;
        let Checked::Con(type_name, _) = of else { return None };
        let (docs, id) = self.homes.get(type_name)?;
        let mut names: Vec<String> = Vec::new();

        for imp in ids(inner(docs.item(*id)?).1.get("impls")).iter().filter_map(|id| docs.item(*id)) {
            let imp = inner(imp).1;

            if imp.has("trait").is_none() && self.fits(docs, imp.get("for"), of) {
                let items = ids(imp.get("items"));
                let meant = items.iter().filter_map(|id| docs.item(*id)).filter(|item| is_meant(item, wrong));
                names.extend(meant.map(|item| format!("`{}`", name(item))));
            }
        }

        let what = if wrong.is_on_value { "it".into() } else { format!("`{}`", crate::link::short_name(type_name)) };
        (!names.is_empty()).then(|| format!("{what} has {}", crate::check::few(&names)))
    }

    /// What the impls of a crate's type have, its own and those of traits.
    fn of_its_impls(&mut self, of: &Checked, wrong: &Misspelt, found: &mut Vec<Near>) {
        let Checked::Con(type_name, _) = of else { return };
        let Some((docs, id)) = self.homes.get(type_name).cloned() else { return };
        let p = Pending { name: type_name.clone(), docs, id, span: 0..0 };
        let here = p.docs.item(id).map(|item| ids(inner(item).1.get("impls"))).unwrap_or_default();
        let mut all = self.impls_elsewhere(&p);
        all.insert(0, (p, here));

        for (p, impls) in &all {
            for imp in impls.iter().filter_map(|id| p.docs.item(*id)).map(|item| inner(item).1) {
                let is_blanket = imp.has("blanket_impl").is_some();
                let is_for_it = is_blanket || is_for_the_type(imp, p.id) && self.fits(&p.docs, imp.get("for"), of);

                if is_for_it {
                    self.of_impl(&p.docs, imp, (is_blanket, true), wrong, found);
                }
            }
        }
    }

    /// What the traits that the program names give any type, such as the `shuffle` of a list. The name
    /// can also be right, and only the `use` of its trait is missing.
    fn of_named_traits(&mut self, of: &Checked, wrong: &Misspelt, found: &mut Vec<Near>) {
        let mut traits: Vec<(Rc<Docs>, Id)> = self.traits.iter().map(|t| (t.docs.clone(), t.id)).collect();

        for docs in self.docs.values().filter_map(|docs| docs.as_ref().ok()) {
            if !STD.contains(&docs.name.as_str()) {
                traits.extend(docs.traits_with(&wrong.name).into_iter().map(|id| (docs.clone(), id)));
            }
        }

        for (docs, id) in traits {
            let Some(about) = docs.item(id).map(|item| inner(item).1) else { continue };
            let names = ids(about.get("items"));
            let has_near = names.iter().filter_map(|id| docs.item(*id)).any(|item| is_near(wrong, name(item)));

            if !has_near {
                continue;
            }

            for imp in ids(about.get("implementations")).iter().filter_map(|id| docs.item(*id)) {
                let imp = inner(imp).1;

                if self.fits(&docs, imp.get("for"), of) && self.has_bounds(&docs, imp, of) {
                    self.of_impl(&docs, imp, (false, false), wrong, found);
                }
            }
        }
    }

    /// `is_listed`: the docs of the type list this impl. Then only what a trait of Rust's library gives
    /// it needs a `use`, and not what the impl writes.
    fn of_impl(
        &mut self,
        docs: &Rc<Docs>,
        imp: &Json,
        (is_blanket, is_listed): (bool, bool),
        wrong: &Misspelt,
        found: &mut Vec<Near>,
    ) {
        let is = |key: &str| imp.get(key).is_some_and(Json::is_true);
        let own = ids(imp.get("items"));
        let own = own.iter().filter_map(|id| docs.item(*id));
        let written: Vec<(String, bool)> =
            own.filter(|item| is_near(wrong, name(item))).map(|i| (name(i).into(), is_meant(i, wrong))).collect();
        let tr = imp.has("trait").and_then(|tr| tr.get("id")).and_then(id);
        let provided = imp.get("provided_trait_methods").map(|m| m.items()).unwrap_or_default();
        let mut provided: Vec<&str> = provided.iter().filter_map(Json::str).collect();
        provided.retain(|name| is_near(wrong, name));

        let of_trait = tr.and_then(|tr| docs.declared(tr));
        let short = of_trait.and_then(|d| d.path.last());

        // An iterator of a crate has the methods of a Vector here, and `clone_from` nothing has.
        if short.is_some_and(|name| name.ends_with("Iterator") || name == "Clone") {
            provided.clear();
        }

        if is("is_synthetic") || is("is_negative") || written.is_empty() && provided.is_empty() {
            return;
        }

        let needs = match tr {
            None => None,
            Some(tr) => match self.needed_for(docs, tr, is_blanket) {
                Some(needs) => needs,
                None => return,
            },
        };

        let is_of_std = of_trait.is_some_and(|d| STD.contains(&d.path[0].as_str()));
        let mut given: Vec<(String, bool)> = vec![];

        if let Some((docs, tr)) = tr.filter(|_| !provided.is_empty()).and_then(|tr| self.origin(docs, tr).ok()) {
            let items = docs.item(tr).map(|item| ids(inner(item).1.get("items"))).unwrap_or_default();
            let items = items.iter().filter_map(|id| docs.item(*id)).filter(|i| provided.contains(&name(i)));
            given.extend(items.map(|i| (name(i).to_string(), is_meant(i, wrong))));
        }

        for (all, needs_use) in [(written, !is_listed), (given, !is_listed || is_of_std)] {
            let names = all.into_iter().filter(|(_, is_meant)| *is_meant);
            found.extend(names.map(|(name, _)| Near { name, needs: needs.clone().filter(|_| needs_use) }));
        }
    }

    /// The `use` that the methods of this trait need, if the program lacks it. `None` if it can't
    /// call them at all.
    fn needed_for(&mut self, docs: &Rc<Docs>, tr: Id, is_blanket: bool) -> Option<Option<String>> {
        let declared = docs.declared(tr)?;
        let short = declared.path.last()?;
        let is_of_std = STD.contains(&declared.path[0].as_str());
        let is_operator = OPERATORS.iter().any(|o| o.0 == short && o.1 != FROM);

        let is_own_way = OWN_WAY.contains(&short.as_str()) && short != "Clone";

        if is_of_std && (is_blanket || is_operator || is_own_way) {
            return None;
        }

        if self.used_trait(&declared.path).is_some() || is_of_std && KNOWN_TRAITS.contains(&short.as_str()) {
            return Some(None);
        }

        let path = match is_of_std {
            true => self.trait_path(docs, tr).filter(|path| !is_of_another_system(path))?,
            false => self.known_path(docs, tr, &declared.path)?,
        };
        Some(Some(format!("Rust.{}", path.replace("::", "."))))
    }

    /// Can this be the type of the docs? Only if that is sure.
    fn fits(&self, docs: &Docs, seen: Option<&Json>, of: &Checked) -> bool {
        let Some((kind, about)) = seen.and_then(Json::only) else { return false };

        match (kind, of) {
            ("generic", _) | (_, Checked::Var(_) | Checked::Error) => true,
            ("borrowed_ref", Checked::Con(name, args)) if name.starts_with('&') => {
                self.fits(docs, about.get("type"), &args[0])
            }
            ("borrowed_ref", _) => self.fits(docs, about.get("type"), of),
            ("primitive", Checked::Con(name, _)) => match about.str() {
                Some("str") => name == "String",
                seen => seen == Some(name),
            },
            ("slice", Checked::Con(name, args)) => name == "Vector" && self.fits(docs, Some(about), &args[0]),
            ("tuple", Checked::Tuple(all)) => {
                let seen = about.items();
                seen.len() == all.len() && seen.iter().zip(all).all(|(seen, of)| self.fits(docs, Some(seen), of))
            }
            ("resolved_path", Checked::Con(name, args)) => {
                let Some(declared) = about.get("id").and_then(id).and_then(|id| docs.declared(id)) else {
                    return false;
                };
                let is_it = match self.homes.get(name) {
                    Some((home, id)) => home.declared(*id).is_some_and(|d| d.path == declared.path),
                    None => {
                        let short = declared.path.last().map_or("", String::as_str);
                        STD.contains(&declared.path[0].as_str()) && name_here(short) == name
                    }
                };
                let inside = about.get("args").and_then(|a| a.get("angle_bracketed")?.get("args"));
                let inside = inside.map(|a| a.items()).unwrap_or_default().iter().filter_map(|a| a.get("type"));
                is_it && inside.zip(args).all(|(seen, of)| self.fits(docs, Some(seen), of))
            }
            _ => false,
        }
    }

    /// Has this type what the `T` of an `impl<T: Stream> StreamExt for T` needs?
    fn has_bounds(&self, docs: &Docs, imp: &Json, of: &Checked) -> bool {
        let lent = imp.get("for").map(|t| t.get("borrowed_ref").and_then(|b| b.get("type")).unwrap_or(t));
        let Some(own) = lent.and_then(|t| t.get("generic")).and_then(Json::str) else { return true };
        let bounds = bounds_of(imp);
        let of_it = bounds.iter().filter(|(p, _)| p == own).flat_map(|(_, bounds)| bounds);
        of_it.filter_map(|b| bound(b)).all(|b| b.trait_ == "Sized" || self.fits_trait(docs, &b, of))
    }

    /// Is there an impl of this trait for the type, in the crate of the trait or in that of the type?
    fn fits_trait(&self, docs: &Docs, asked: &Bounded, of: &Checked) -> bool {
        let (Some(tr), Checked::Con(name, _)) = (asked.id, of) else { return false };

        if asked.trait_ == "Iterator" && matches!(name.as_str(), "Vector" | "Range") {
            return true;
        }

        let all =
            |docs: &Docs, of: Id, key: &str| docs.item(of).map(|item| ids(inner(item).1.get(key))).unwrap_or_default();
        let is_for_it = |imp: &Json| {
            let seen = inner(imp).1.get("for");
            seen.is_some_and(|t| t.get("generic").is_none()) && self.fits(docs, seen, of)
        };

        if all(docs, tr, "implementations").iter().filter_map(|id| docs.item(*id)).any(is_for_it) {
            return true;
        }

        let (Some(asked), Some((home, own))) = (docs.declared(tr), self.homes.get(name)) else { return false };
        let is_it = |imp: &Json| {
            let tr = inner(imp).1.has("trait").and_then(|tr| tr.get("id")).and_then(id);
            tr.and_then(|tr| home.declared(tr)).is_some_and(|tr| tr.path == asked.path)
        };
        all(home, *own, "impls").iter().filter_map(|id| home.item(*id)).any(is_it)
    }
}

fn is_near(wrong: &Misspelt, name: &str) -> bool {
    nearest(&wrong.name, [name].into_iter()).is_some()
}

/// Can it stand there? `x.name` needs a method with a `self`, and `T.name` one without.
fn is_meant(item: &Json, wrong: &Misspelt) -> bool {
    let (kind, about) = inner(item);
    let inputs = about.get("sig").and_then(|sig| sig.get("inputs")).map(|i| i.items()).unwrap_or_default();
    let first = inputs.first().and_then(|input| input.items().first()).and_then(Json::str);

    !is_hidden(item)
        && match wrong.is_on_value {
            true => kind == "function" && first == Some("self"),
            false => kind == "assoc_const" || kind == "function" && first != Some("self"),
        }
}
