//! The types in the brackets of a Rust type that nothing says: the `K` and `V` of a `BTreeMap.new`.
//!
//! Rust can find some of them where the checker can't, as the `S` in `ground.with lines` for an
//! `fn with<L: Sheet<Self>>(self, sheet: L)`. Those are left to it.

use super::*;
use crate::rust_crates::{is_foreign, Path, RustFn};

/// The open types directly in the brackets of a Rust type, and those anywhere else.
#[derive(Default)]
struct Found {
    inside: HashSet<u32>,
    elsewhere: HashSet<u32>,
}

impl Found {
    fn look(&mut self, t: &check::Ty, is_inside: bool) {
        match t {
            check::Ty::Var(v) if is_inside => drop(self.inside.insert(*v)),
            check::Ty::Var(v) => drop(self.elsewhere.insert(*v)),
            check::Ty::Con(n, args) => args.iter().for_each(|t| self.look(t, n.starts_with("Rust."))),
            check::Ty::Tuple(ts) => ts.iter().for_each(|t| self.look(t, false)),
            check::Ty::Fn(ps, r) => {
                ps.iter().for_each(|p| self.look(&p.ty, false));
                self.look(r, false);
            }
            _ => {}
        }
    }
}

/// Is it an error that only says that a part of a type isn't known here?
fn is_about_open(e: &CheckError) -> bool {
    e.message.contains("has no name") || e.message.contains("`_`")
}

impl<'a> Lowerer<'a> {
    /// An error for each of them that the program needs and that Rust can't know either.
    pub(super) fn say_open_types(&mut self) {
        let used = std::mem::take(&mut self.notes.open_types);

        if used.is_empty() {
            return;
        }

        let calls = std::mem::take(&mut self.t.open_params);
        let mut found = Found::default();
        self.types_of.values().chain(self.t.pats.values()).for_each(|t| found.look(t, false));

        let [told, told_inside] = self.told_params(&calls);
        let mut asked = Found::default();
        let is_told = |c: &&check::OpenParam| {
            let is_inside = !matches!(c.ty, check::Ty::Var(_));
            c.param.is_some_and(|p| told.contains(&p) || is_inside && told_inside.contains(&p))
        };
        calls.iter().filter(is_told).for_each(|c| asked.look(&c.ty, true));

        // What is open elsewhere too can be a `()`, and then that says what it is for Rust.
        let is_stuck = self.notes.errors.iter().any(is_about_open);
        let is_lost = |v: &&u32| {
            let is_asked = asked.inside.contains(*v) || asked.elsewhere.contains(*v);
            used.contains(*v) && !is_asked && (is_stuck || !found.elsewhere.contains(*v))
        };
        let made = |v: &u32| {
            let has_it = |t: &check::Ty| {
                let mut own = Found::default();
                own.look(t, true);
                own.inside.contains(v) || own.elsewhere.contains(v)
            };
            calls
                .iter()
                .filter(|c| has_it(&c.ty))
                .min_by_key(|c| (!c.is_made, c.at.start, c.at.end))
                .map(|c| c.at.clone())
        };
        let mut places: Vec<Span> = found.inside.iter().filter(is_lost).filter_map(made).collect();
        // `Matrix.from_rows` can already ask for the number in the brackets.
        let is_said = |at: &Span| {
            self.notes
                .errors
                .iter()
                .any(|e| e.code == "annotation-needed" && e.span.start <= at.start && at.end <= e.span.end)
        };
        places.retain(|at| !is_said(at));
        places.sort_by_key(|at| (at.start, at.end));
        places.dedup();

        if !places.is_empty() {
            self.notes.errors.retain(|e| !is_about_open(e) && e.message != "this can't be copied");
            self.notes.errors.extend(places.iter().map(|at| CheckError::open_type(at)));
        }
    }

    /// The type parameters of Rust functions that these calls have and that a trait says for Rust,
    /// and those with a part that it can say. See `Told`.
    fn told_params(&self, calls: &[check::OpenParam]) -> [HashSet<u32>; 2] {
        let wanted: HashSet<u32> = calls.iter().filter_map(|c| c.param).collect();
        let free = self.t.free_fns.iter().map(|(name, def)| (name.clone(), *def));
        let methods = self.t.methods.iter().flat_map(|(of, all)| all.iter().map(move |m| (of, m.0)));
        let methods = methods.map(|(of, def)| (format!("{of}.{}", def.name), def));
        let mut found = [HashSet::new(), HashSet::new()];

        for (name, def) in free.chain(methods).filter(|(_, def)| is_foreign(def)) {
            let (Some(ty), Some(all)) = (self.t.fns.get(&(def as *const _)), self.crates.fns.get(&name)) else {
                continue;
            };
            let mut own = Vec::new();
            params_of(ty, &mut own);

            for param in own.into_iter().filter(|p| wanted.contains(p)) {
                let called = &self.t.params[param as usize].0;
                // Only some types can have the trait of a crate that this is a method of.
                let is_of_trait =
                    |f: &RustFn| matches!(&f.path, Path::Method(_, Some((of, _)), _) if !of.starts_with("::std::"));

                if all.iter().any(|f| is_of_trait(f) || f.told.is.contains(called)) {
                    found[0].insert(param);
                }

                if all.iter().any(|f| f.told.inside.contains(called)) {
                    found[1].insert(param);
                }
            }
        }

        found
    }
}

fn params_of(t: &check::Ty, out: &mut Vec<u32>) {
    match t {
        check::Ty::Param(p) => out.push(*p),
        check::Ty::Con(_, ts) | check::Ty::Tuple(ts) => ts.iter().for_each(|t| params_of(t, out)),
        check::Ty::Fn(ps, r) => {
            ps.iter().for_each(|p| params_of(&p.ty, out));
            params_of(r, out);
        }
        _ => {}
    }
}
