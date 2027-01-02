//! What a Rust function asks of the types it gets, where a borrow and the value itself have
//! different answers. The checker's types have no borrows, so only here it can be known.

use super::*;
use crate::rust_crates::{Ask, Text};

impl<'a> Lowerer<'a> {
    /// An error for each bound that `types`, the type parameters of a call, surely don't meet.
    pub(super) fn check_asks(&mut self, asks: &[(String, Ask)], types: &HashMap<String, RustTy>, span: &Span) {
        let mut said = Vec::new();

        for (name, ask) in asks {
            let Some(t) = types.get(name) else { continue };

            let message = match ask {
                Ask::Std(tr) => {
                    let Some(lacks) = self.first_without(t, tr) else { continue };
                    let (whole, lacks) = (self.shown(t, span), self.shown(&lacks, span));
                    let why = if whole == lacks { String::new() } else { format!(", because `{lacks}` doesn't") };
                    format!("`{whole}` doesn't implement `{tr}`, which this Rust function needs{why}")
                }
                Ask::Written(tr) => {
                    let Some(lacks) = self.first_not_copied(t, tr, &mut HashSet::new()) else { continue };
                    let (whole, lacks) = (self.shown(t, span), self.shown(&RustTy::Twin(lacks), span));
                    let message = format!("`{whole}` doesn't implement `{tr}`, which this Rust function needs");

                    if !said.contains(&message) {
                        self.error("missing-impl", span, message.clone()).help = Some(needs_copy(tr, &lacks));
                        said.push(message);
                    }

                    continue;
                }
                Ask::Extend(item) => {
                    let item = self.crates.settled(&item.with(types));

                    if matches!(item, RustTy::Assoc(..)) || self.may_extend(t, &item, span) {
                        continue;
                    }

                    let (t, item) = (self.shown(t, span), self.shown(&item, span));
                    format!("a `{t}` can't be extended with a `{item}`, which this Rust function does")
                }
                Ask::Collect(item) => {
                    let item = self.crates.settled(&item.with(types));

                    if matches!(item, RustTy::Assoc(..)) {
                        continue;
                    }

                    if item.is_swapped() {
                        let RustTy::Ref(_, of) = &item else { unreachable!("it is a `&mut`") };
                        let of = self.shown(of, span);
                        let message = format!("a list can't keep the `&mut` of a `{of}` that Rust has in its own form");
                        let help = "change each one where it is, with `.for_each`";
                        self.error("missing-impl", span, message).help = Some(help.into());
                        continue;
                    }

                    if changes_what_is_only_lent(t, &item) {
                        let message = "a list can't have a `&mut` of items that are only lent with a `&`";
                        let help = "collect them with a `&`, or make the iterator from a `&mut` of the list";
                        self.error("missing-impl", span, message).help = Some(help.into());
                        continue;
                    }

                    if !self.may_extend(t, &item, span) {
                        format!("a `{}` can't be collected from a `{}`", self.shown(t, span), self.shown(&item, span))
                    } else if owns_what_is_lent(t, &item) {
                        let message = format!("a `{}` owns its items, and these are borrowed", self.shown(t, span));
                        let help = "write `.map .clone` before it, which copies each item";
                        self.error("missing-impl", span, message).help = Some(help.into());
                        continue;
                    } else {
                        continue;
                    }
                }
                Ask::OfText(tr, has) => {
                    let Some(i) = kind_of_text(t).filter(|i| !has[*i]) else { continue };
                    let kinds = ["str", "&str", "String"];
                    let other = kinds.iter().zip(has).find(|(_, has)| **has).map_or("", |(kind, _)| kind);
                    format!("Rust gets this text as a `{}`, and only a `{other}` implements `{tr}`", kinds[i])
                }
                Ask::Value(tr, names, is_for_changes) => {
                    let RustTy::Ref(changes, of) = t else { continue };
                    let RustTy::Named(name, _) = &**of else { continue };

                    let has_it = self.crates.types.get(name).is_some_and(|t| names.contains(&t.declared));

                    if *changes && *is_for_changes || !has_it {
                        continue;
                    }

                    let (lent, of) = (self.shown(t, span), self.shown(of, span));
                    let lent = if lent == of { format!("&{of}") } else { lent };
                    let message = format!("`{lent}` doesn't implement `{tr}`, which this Rust function needs");
                    let help = format!("give it the `{of}` itself, or a `.clone` of it");
                    self.error("missing-impl", span, message).help = Some(help);
                    continue;
                }
                Ask::Lent(_, names) => {
                    let RustTy::Named(name, _) = t else { continue };

                    if !self.crates.types.get(name).is_some_and(|t| names.contains(&t.declared)) {
                        continue;
                    }

                    let of = self.shown(t, span);
                    let message = format!("this Rust function needs a `&{of}`, and this is the `{of}` itself");
                    self.error("missing-impl", span, message).help = Some("lend it with `&`".into());
                    continue;
                }
                Ask::Io("Write") if is_lent_list(t) => {
                    let t = self.shown(t, span);
                    let message =
                        format!("Rust writes into this, and a `&{}` can't be changed", t.trim_start_matches('&'));

                    // Each call of what writes there has the same type.
                    if self.notes.errors.iter().all(|e| e.message != message) {
                        self.error("missing-impl", span, message).help = Some("lend it with `&mut`".into());
                    }

                    continue;
                }
                // `call_rust` knows if a list is lent.
                Ask::Io(_) | Ask::Hidden => continue,
                Ask::Owned => {
                    let Some(lent) = self.first_with_borrows(t) else { continue };
                    let message = format!("`{lent}` holds borrows, and this Rust function has nothing to lend it");
                    let help = format!("let `{lent}` own its texts, as `String`, or read it from a text that stays");
                    self.error("borrow-outlives-value", span, message).help = Some(help);
                    continue;
                }
            };

            if !said.contains(&message) {
                self.error("missing-impl", span, message.clone());
                said.push(message);
            }
        }
    }

    /// An error if Rust can't order the keys of a SortedMap in one of these types: it gets a
    /// `BTreeMap` of its own.
    pub(super) fn check_keys<'t>(&mut self, types: impl Iterator<Item = &'t RustTy>, span: &Span) {
        if self.crates.sorted_map.is_none() {
            return;
        }

        let mut seen = HashSet::new();
        let Some((key, lacks)) = types.into_iter().find_map(|t| self.first_unordered_key(t, &mut seen)) else { return };
        let (key, lacks) = (self.shown(&key, span), self.shown(&RustTy::Twin(lacks), span));
        let message = format!("`{key}` doesn't implement `Ord`, which this Rust function needs");
        self.error("missing-impl", span, message).help = Some(needs_copy("Ord", &lacks));
    }
    /// The key, and the type in it whose own `impl` Rust can't use.
    fn first_unordered_key(&mut self, t: &RustTy, seen: &mut HashSet<Ty>) -> Option<(RustTy, Ty)> {
        if let RustTy::SortedMap(_, key, _) = t {
            if let Some(lacks) = self.first_not_copied(key, "Ord", &mut HashSet::new()) {
                return Some(((**key).clone(), lacks));
            }
        }

        let RustTy::Twin(of) = t else {
            return t.parts().into_iter().find_map(|t| self.first_unordered_key(t, seen));
        };

        if self.crates.is_hidden(of) || !seen.insert(of.clone()) {
            return None;
        }

        let fields: Vec<Ty> = self.variants(of).into_iter().flat_map(|v| v.fields).map(|f| f.ty).collect();
        fields.iter().find_map(|t| self.first_unordered_key(&self.crates.inside(t), seen))
    }

    /// The type of the program in this one that holds borrows.
    fn first_with_borrows(&mut self, t: &RustTy) -> Option<Ty> {
        match t {
            RustTy::Twin(t) => self.holds(t).then(|| t.clone()),
            t => t.parts().into_iter().find_map(|t| self.first_with_borrows(t)),
        }
    }

    fn shown(&mut self, t: &RustTy, span: &Span) -> String {
        match t {
            RustTy::Ref(true, of) => format!("&mut {}", self.shown(of, span)),
            t => self.plain(t, span).to_string(),
        }
    }

    /// The type in this one that surely lacks `Clone`, `Copy` or `Debug`, or the type itself.
    fn first_without(&mut self, t: &RustTy, tr: &str) -> Option<RustTy> {
        let lacks = |is: bool| is.then(|| t.clone());

        match t {
            RustTy::Ref(changes, _) if tr != "Debug" => lacks(*changes),
            RustTy::Text(kind) => lacks(tr == "Copy" && *kind != Text::Str),
            RustTy::Vec(_)
            | RustTy::Set(..)
            | RustTy::Map(..)
            | RustTy::SortedMap(..)
            | RustTy::Box(_)
            | RustTy::Cow(_)
            | RustTy::Range(_)
                if tr == "Copy" =>
            {
                lacks(true)
            }
            RustTy::Named(n, args) => {
                let of = self.crates.types.get(n)?;

                if of.lacks.contains(&tr) {
                    return lacks(true);
                }

                let needs = match tr {
                    "Clone" => &of.clone_if,
                    "Copy" => &of.copy_if,
                    _ => &of.debug_if,
                };
                args.iter().zip(needs).filter(|(_, needs)| **needs).find_map(|(t, _)| self.first_without(t, tr))
            }
            RustTy::Fn(..) | RustTy::Core(Ty::Fn(..)) => lacks(tr == "Debug"),
            RustTy::Twin(of) if tr == "Debug" => self.first_without_debug(of, &mut HashSet::new()),
            RustTy::Core(of) if tr == "Clone" => {
                let (can_be_copied, is_single) =
                    (self.cloneable(of, &mut HashSet::new()), self.is_single(of, &mut HashSet::new()));
                lacks(!can_be_copied || is_single)
            }
            RustTy::Ref(..)
            | RustTy::Vec(_)
            | RustTy::Set(..)
            | RustTy::Map(..)
            | RustTy::SortedMap(..)
            | RustTy::Box(_)
            | RustTy::Cow(_)
            | RustTy::Range(_)
            | RustTy::Slice(_)
            | RustTy::Array(..)
            | RustTy::Option(_)
            | RustTy::Result(..)
            | RustTy::Tuple(_) => t.parts().into_iter().find_map(|t| self.first_without(t, tr)),
            _ => None,
        }
    }

    /// The type in this one whose own `impl` Rust can't use, because it would need a copy.
    fn first_not_copied(&mut self, t: &RustTy, tr: &str, seen: &mut HashSet<Ty>) -> Option<Ty> {
        let RustTy::Twin(of) = t else {
            return t.parts().into_iter().find_map(|t| self.first_not_copied(t, tr, seen));
        };

        if self.crates.is_hidden(of) || !seen.insert(of.clone()) || self.cloneable(of, &mut HashSet::new()) {
            return None;
        }

        let Ty::Named(name, _) = of else { return None };
        let has_own = |(here, there): &(&str, &str)| {
            let mut written = self.t.methods.get(name).into_iter().flatten();
            written.any(|(f, tr)| tr.as_deref() == Some(here) && !is_foreign(f))
                && self.crates.derives.get(name).is_some_and(|derives| derives.lack(there))
        };
        let asked = match tr {
            "Display" => &[("Display", "Display")][..],
            "PartialEq" | "Eq" => &[("Eq", "PartialEq")],
            // What has an order has an `==` too.
            _ => &[("Eq", "PartialEq"), ("Ord", "PartialOrd")],
        };

        if asked.iter().any(has_own) {
            return Some(of.clone());
        }

        if tr == "Display" {
            return None;
        }

        let fields: Vec<Ty> = self.variants(of).into_iter().flat_map(|v| v.fields).map(|f| f.ty).collect();
        fields.iter().find_map(|t| self.first_not_copied(&self.crates.inside(t), tr, seen))
    }

    /// The same for a type with a Rust derive. Rust shows a copy of it, or else each part.
    fn first_without_debug(&mut self, of: &Ty, seen: &mut HashSet<Ty>) -> Option<RustTy> {
        if self.crates.is_hidden(of) || !seen.insert(of.clone()) || self.cloneable(of, &mut HashSet::new()) {
            return None;
        }

        let fields: Vec<Ty> = self.variants(of).into_iter().flat_map(|v| v.fields).map(|f| f.ty).collect();

        fields.iter().find_map(|t| {
            let whole = self.crates.inside(t);
            let mut left = vec![&whole];

            while let Some(t) = left.pop() {
                left.extend(t.parts());

                let lacks = match t {
                    RustTy::Twin(of) => self.first_without_debug(of, seen),
                    RustTy::Named(..) => self.first_without(t, "Debug"),
                    _ => None,
                };

                if lacks.is_some() {
                    return lacks;
                }
            }

            None
        })
    }

    /// `false` if Rust surely can't put such an item into this list, map or text.
    fn may_extend(&mut self, t: &RustTy, item: &RustTy, span: &Span) -> bool {
        let item = self.plain(item, span);

        let takes = match t {
            RustTy::Vec(of) | RustTy::Set(_, of) => self.plain(of, span),
            RustTy::Map(k, v) | RustTy::SortedMap(_, k, v) => Ty::Tuple(vec![self.plain(k, span), self.plain(v, span)]),
            RustTy::Text(_) => return matches!(item, Ty::Str | Ty::Char),
            _ => return true,
        };
        takes == item
    }
}

/// Why Rust can't use the `impl` that the program wrote for this trait.
fn needs_copy(tr: &str, lacks: &str) -> String {
    let own = tr.trim_start_matches("Partial");
    format!("Rust uses your `impl {own}` with a copy, and a `{lacks}` can't be copied")
}
/// Does this list or map want a `&mut` of what the items have as a `&`?
fn changes_what_is_only_lent(t: &RustTy, item: &RustTy) -> bool {
    let is_only_lent =
        |(of, item): (&RustTy, &RustTy)| matches!((of, item), (RustTy::Ref(true, _), RustTy::Ref(false, _)));

    match (t, item) {
        (RustTy::Vec(of), item) => is_only_lent((of, item)),
        (RustTy::Map(k, v) | RustTy::SortedMap(_, k, v), RustTy::Tuple(ts)) => {
            [&**k, &**v].into_iter().zip(ts).any(is_only_lent)
        }
        (RustTy::Option(t), RustTy::Option(item)) | (RustTy::Result(t, _), RustTy::Result(item, _)) => {
            changes_what_is_only_lent(t, item)
        }
        _ => false,
    }
}
/// Does this list or map own what the items only lend it?
fn owns_what_is_lent(t: &RustTy, item: &RustTy) -> bool {
    let is_lent = |t: &RustTy| matches!(t, RustTy::Ref(..));

    match (t, item) {
        (RustTy::Vec(of) | RustTy::Set(_, of), item) => is_lent(item) && !is_lent(of),
        (RustTy::Map(k, v) | RustTy::SortedMap(_, k, v), RustTy::Tuple(ts)) => {
            [k, v].iter().zip(ts).any(|(of, item)| is_lent(item) && !is_lent(of))
        }
        (RustTy::Option(t), RustTy::Option(item)) | (RustTy::Result(t, _), RustTy::Result(item, _)) => {
            owns_what_is_lent(t, item)
        }
        _ => false,
    }
}

/// Only lent with a `&`.
fn is_lent_list(t: &RustTy) -> bool {
    matches!(t, RustTy::Ref(false, of) if matches!(**of, RustTy::Vec(_) | RustTy::Slice(_)))
}

/// The place of this kind of text in `Ask::OfText`.
fn kind_of_text(t: &RustTy) -> Option<usize> {
    match t {
        RustTy::Text(Text::Str) => Some(0),
        RustTy::Ref(false, of) if matches!(**of, RustTy::Text(Text::Str)) => Some(1),
        RustTy::Text(Text::String) => Some(2),
        _ => None,
    }
}
