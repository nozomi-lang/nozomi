//! Maps: the library has them in `std/core/map.nz`, and the engine has its own.

use super::super::entries::{EachEntry, Entries, NextEntry, Want};
use super::super::library as does;
use super::super::steps::{Do, Native, Step};
use super::super::walk::Part;
use super::library::native;
use super::patterns::Held;
use super::{block, Made, Maker};
use crate::core::{Expr, Kind as Is, Pat, Ty};
use crate::link::CORE_MAP;
use crate::lower::source_name;

/// The types of the keys and the values.
fn types_of(map: &Ty) -> Made<(&Ty, &Ty)> {
    match map.strip() {
        Ty::Map(key, value) => Ok((key, value)),
        ty => Err(format!("the entries of a `{ty}`")),
    }
}

impl<'p> Maker<'p> {
    /// A call of a method in `std/core/map.nz`.
    pub(super) fn map_call(&mut self, name: &'p str, given: &'p [Expr], e: &'p Expr) -> Made<Option<Step>> {
        let Some(f) = self.program.fns.get(name) else { return Ok(None) };
        let of = f.params.first().map_or(&f.ret, |first| &first.1);

        if !matches!(of.strip(), Ty::Named(of, _) if of == CORE_MAP) {
            return Ok(None);
        }

        let (key, value) = types_of(given.first().map_or(&e.ty, |map| &map.ty))?;
        let form = self.form(key)?;
        self.form(value)?;

        let (run, is_copied): (Native, bool) = match source_name(name).unwrap_or(name) {
            "new" => (does::map_new, false),
            "len" => (does::map_len, false),
            "is_empty" => (does::map_is_empty, false),
            "contains_key" => (does::map_contains_key, false),
            "get" => {
                let Ty::Option(seen) = &e.ty else { return Err("this `get`".into()) };
                (does::map_get, self.want(seen, value) == Want::Copy)
            }
            // A value that is a `&mut` itself is given as that.
            "get_mut" => (does::map_get, matches!(&e.ty, Ty::Option(seen) if **seen == *value)),
            "insert" => (does::map_insert, false),
            "remove" => (does::map_remove, false),
            "entry" => (does::map_entry, false),
            "change" => {
                let is_bare = self.is_bare(&Ty::Option(Box::new(value.clone())));
                let change = Do { form, is_bare, ..native(does::map_change, []) };
                return self.library_step(change, given, e).map(Some);
            }
            // How much room there is doesn't matter here.
            "fit" | "room_for" => (does::drop, false),
            "entry_from" => {
                let Ty::Option(entry) = &e.ty else { return Err("this `entry_from`".into()) };
                let Ty::Tuple(parts) = &**entry else { return Err("this `entry_from`".into()) };
                let wants = [self.want(&parts[1], key), self.want(&parts[2], value)];
                let (map, place) = (self.step(&given[0])?, self.step(&given[1])?);
                return Ok(Some(Step::NextEntry(Box::new(NextEntry { map, place, wants }))));
            }
            name => return Err(format!("`Map.{name}`")),
        };
        let is_bare = self.is_bare(&e.ty);
        self.library_step(Do { form, is_bare, is_copied, ..native(run, []) }, given, e).map(Some)
    }

    /// Is a part of an entry seen as itself, or as a borrow of what it is?
    fn want(&mut self, seen: &Ty, own: &Ty) -> Want {
        if seen == own || matches!(seen, Ty::Ref(_)) && self.is_small(own) {
            Want::Copy
        } else {
            Want::Borrow
        }
    }

    /// `ages.keys`, `ages.values` and `ages.to_vector` in a chain.
    pub(super) fn entries(&mut self, name: &str, given: &'p [Expr], e: &'p Expr) -> Made<Step> {
        let part = match name {
            "steps.keys" => Some(Part::Key),
            "steps.values" => Some(Part::Value),
            _ => None,
        };
        let entries = if part.is_some() { &given[0] } else { e };

        match &entries.kind {
            Is::Std("steps.entries", of) if matches!(of[0].ty.strip(), Ty::Map(..)) => {
                let Ty::Vector(entry) = &entries.ty else { return Err(format!("`{name}`")) };
                let Ty::Tuple(seen) = &**entry else { return Err(format!("`{name}`")) };
                let (key, value) = types_of(&of[0].ty)?;
                let mut wants = [self.want(&seen[0], key), self.want(&seen[1], value)];

                match part {
                    Some(Part::Key) => wants[1] = Want::Nothing,
                    Some(Part::Value) => wants[0] = Want::Nothing,
                    None => {}
                }

                self.form(&of[0].ty)?;
                Ok(Step::Entries(Box::new(Entries { map: self.step(&of[0])?, wants, part })))
            }
            // Those of a SortedMap are pairs already.
            Is::Std("steps.entries", of) if part.is_none() => self.step(&of[0]),
            _ => {
                let (Some(part), entries) = (part, self.step(&given[0])?) else { return Err(format!("`{name}`")) };
                Ok(Step::PartOf(Box::new(entries), part))
            }
        }
    }

    /// `for (key, value) in map`
    pub(super) fn loop_over_map(&mut self, pat: &'p Pat, map: &'p Expr, body: &'p Expr) -> Made<Step> {
        self.form(&map.ty)?;
        let (key, value) = types_of(&map.ty)?;
        // The keys stay as they are.
        let (key, value) = match &map.ty {
            Ty::Ref(_) => (key.clone().by_ref(), value.clone().by_ref()),
            Ty::RefMut(_) => (key.clone().by_ref(), Ty::RefMut(Box::new(value.clone()))),
            _ => (key.clone(), value.clone()),
        };
        let map = self.step(map)?;
        let first = self.slots;
        let mut steps = Vec::new();

        let (names, wants) = if let Pat::Tuple(_, parts) = pat {
            let (key, key_want) = self.part_of_entry(&parts[0], &key, &mut steps)?;
            let (value, value_want) = self.part_of_entry(&parts[1], &value, &mut steps)?;
            ([key, value], [key_want, value_want])
        } else {
            // The whole entry as a pair.
            let wants = [self.want_of(&key), self.want_of(&value)];
            let names = [self.slot(), self.slot()];
            let pair = Step::Many(names.map(|name| Step::Take(super::Place::Local(name))).into());
            let spot = self.keep(pair, &mut steps);
            self.bind(pat, &spot, &Ty::Tuple(vec![key, value]), Held::Own, &mut steps)?;
            (names.map(Some), wants)
        };
        let body = self.scope_from(first, |maker| {
            steps.push(maker.step(body)?);
            Ok(block(steps))
        })?;
        Ok(Step::EachEntry(Box::new(EachEntry { map, names, wants, body })))
    }
    fn want_of(&mut self, seen: &Ty) -> Want {
        self.want(seen, seen.strip_one())
    }
    /// The slot for a key or a value, and the steps that give it its names.
    fn part_of_entry(&mut self, pat: &'p Pat, ty: &Ty, steps: &mut Vec<Step>) -> Made<(Option<u32>, Want)> {
        let want = self.want_of(ty);
        // A borrowed one is seen through its borrow.
        let pat = if let Pat::Deref(_, inner) = pat { inner } else { pat };

        match pat {
            Pat::Wild => Ok((None, Want::Nothing)),
            Pat::Bind(name, _, is_copied) => {
                let want = if *is_copied { Want::Copy } else { want };
                Ok((Some(self.name(name)), want))
            }
            pat => {
                let slot = self.slot();
                let (spot, held) = self.spot_of(slot, ty);
                self.bind(pat, &spot, ty.strip_one(), held, steps)?;
                Ok((Some(slot), want))
            }
        }
    }
}
