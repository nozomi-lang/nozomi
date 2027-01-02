//! Operators and `Deref` on the types of Rust crates.

use super::module::few;
use super::*;
use crate::link::is_duration;
use crate::lower::mentions;
use crate::rust_crates::{is_error_trait, renamed, state_in, trait_of_dyn, traits_of, AN_ERROR, HANDLER};

/// The impl of an operator: what it takes and returns.
pub(super) struct Operator {
    takes: Vec<Ty>,
    ret: Ty,
    /// What has to be known about its types.
    waits: Vec<Deferred>,
}

/// What Nozomi calls this trait of Rust's library.
fn own_name(tr: &str) -> &str {
    match tr {
        "PartialEq" => "Eq",
        "PartialOrd" => "Ord",
        _ => tr,
    }
}

/// The types that Rust has one of its own for.
const RUST_HAS: [&str; 6] = ["String", "Vector", "Option", "Result", "Map", "Range"];

/// The types that an impl is for, and the associated type that it gives them.
type Gives = (Vec<Ty>, Ty);

/// The name of what an impl for each `&T` or `&mut T` gives, such as `Ref`.
fn borrowed_head((takes, gives): &Gives) -> Option<&str> {
    match (takes.first()?, gives) {
        (Ty::Param(_), Ty::Con(n, _)) if !is_family(n) => Some(n),
        _ => None,
    }
}

/// Is a type of the kind an impl is for?
#[derive(PartialEq)]
enum Fits {
    Yes,
    No,
    /// Not known yet.
    Maybe,
}

impl<'a> Checker<'a> {
    pub(super) fn is_rust(&self, t: &Ty) -> bool {
        matches!(self.resolve(t), Ty::Con(n, _) if n.starts_with("Rust."))
    }

    /// `false` if this type surely lacks a trait that a Rust function asks for.
    /// `asked` are the questions that lead to this one.
    pub(super) fn may_have(&self, t: &Ty, tr: &str, asked: &mut Vec<(Ty, String)>) -> bool {
        let t = self.resolve(t);

        // Rust writes text into a text, and bytes into a list of bytes.
        if is_for_text(tr) && self.is_our_own(&t) {
            return matches!(&t, Ty::Con(n, _) if n == "String");
        }

        if tr.starts_with(HANDLER) {
            return self.lacks_for_handler(&t, tr).is_none();
        }

        if is_any_error(tr) {
            return !self.is_our_own(&t) || self.is_error_for_rust(&t);
        }

        if let Some(has) = self.has_from_serde(&t, tr) {
            return has;
        }

        let Some(all) = self.rust_traits.and_then(|traits| traits.get(tr)) else {
            return !is_of_std(tr) || self.may_have_of_std(&t, crate::link::short_name(tr));
        };
        let question = (t, tr.to_string());

        if asked.contains(&question) {
            return false;
        }

        let short = crate::link::short_name(tr);
        let is_plain = !is_of_std(tr) && !tr.contains(['<', ':']) && !self.has_rust_traits(&renamed(tr));
        let impls = self.impls_of_crate_type(&question.0).filter(|_| is_plain);

        if impls.is_some_and(|(_, all)| all.iter().any(|own| own == short)) {
            return self.impl_fits(&question.0, short, asked);
        }

        asked.push(question.clone());
        // Its other types with bytes are Rust's to know.
        let is_known =
            impls.is_some() || self.is_our_own(&question.0) || self.is_of_rust(&question.0) && !tr.contains("AsRef<");
        let has = !is_known || all.iter().any(|of| self.may_be(&question.0, of, asked));
        asked.pop();
        // `rustdoc` can hide the impls for longer tuples.
        let is_listed =
            |is: &dyn Fn(&str) -> bool| all.iter().any(|of| matches!(of, Having::Type(name, _) if is(name)));
        let has_any = is_listed(&|name| name.starts_with('(') && !["()", "(0)"].contains(&name));
        let may_hide = |n: usize| has_any && !is_listed(&|name| name == format!("({n})"));
        has || matches!(&question.0, Ty::Tuple(ts) if !ts.is_empty() && may_hide(ts.len()))
    }

    /// Has a type of the program this trait of `serde`, if all its Rust derives are from there? Each of
    /// them gives it just one, where a derive of another crate could give it anything.
    fn has_from_serde(&self, t: &Ty, tr: &str) -> Option<bool> {
        let needs = match crate::link::short_name(tr) {
            "Serialize" => "Serialize",
            "Deserialize" | "DeserializeOwned" => "Deserialize",
            _ => return None,
        };
        let Ty::Con(name, _) = t else { return None };
        let mut derives = self.rust_derives(name).peekable();
        let is_from_serde = |tr: &String| tr.starts_with("Rust.serde.");

        if derives.peek().is_none() || !derives.all(is_from_serde) {
            return None;
        }

        Some(self.impls[name].iter().any(|tr| crate::link::short_name(tr) == needs))
    }

    /// The impl of a trait for this type of a crate can need something of what is in its brackets, as
    /// that for a `Json<T>` does. Only what handlers need is known.
    fn impl_fits(&self, t: &Ty, tr: &str, asked: &mut Vec<(Ty, String)>) -> bool {
        let Ty::Con(name, parts) = t else { return true };
        let all = self.rust_traits.and_then(|traits| traits.get(&format!("{name} {tr}")));
        all.is_none_or(|all| {
            all.iter().any(|of| match of {
                Having::Type(_, needs) => parts.iter().zip(needs).all(|(t, of)| self.may_be(t, of, asked)),
                Having::With(_) => true,
            })
        })
    }

    /// The value in the brackets of a type of a crate that lacks what an impl for it needs, and that
    /// trait: `Note` and `Serialize` for the `IntoResponse` of a `Json<Note>`.
    fn lacks_inside(&self, t: &Ty, tr: &str) -> (Ty, String) {
        let t = self.resolve(t);
        let of = |name: &str| self.rust_traits.and_then(|all| all.get(name)).into_iter().flatten();
        let own = match &t {
            Ty::Con(name, _) => format!("{name} {}", crate::link::short_name(tr)),
            _ => String::new(),
        };

        // What is `Deserialize` is `DeserializeOwned` too.
        if let [Having::With(traits)] = of(tr).collect::<Vec<_>>()[..] {
            if let Some(tr) = traits.iter().find(|tr| self.surely_lacks(&t, tr)) {
                return self.lacks_inside(&t, tr);
            }
        }

        for of in of(&own).chain(of(tr)) {
            let Having::Type(name, needs) = of else { continue };

            for (part, needs) in self.parts_of(&t, name).unwrap_or_default().iter().zip(needs) {
                let Having::With(traits) = needs else { continue };

                if let Some(tr) = traits.iter().find(|tr| self.surely_lacks(part, tr)) {
                    return self.lacks_inside(part, tr);
                }
            }
        }

        (t, tr.to_string())
    }

    /// The parameter of this function or its result that surely can't be there in a handler of a crate,
    /// and the trait that it lacks.
    fn lacks_for_handler(&self, t: &Ty, tr: &str) -> Option<(Ty, String)> {
        let [Having::With(takes), Having::With(gives)] = self.rust_traits?.get(tr)?.as_slice() else { return None };
        // A function that takes nothing is an `async` here.
        let (params, ret) = match self.resolve(t) {
            Ty::Fn(params, ret) => (params, self.resolve(&ret)),
            t => (vec![], t),
        };
        let lacks = |t: &Ty, traits: &[String]| {
            let surely = !traits.is_empty() && traits.iter().all(|tr| self.surely_lacks(t, tr));
            let mut all = traits.iter().filter(|_| surely).map(|tr| self.lacks_inside(t, tr)).peekable();
            let first = all.peek().cloned();
            all.find(|(part, _)| *part != self.resolve(t)).or(first)
        };
        let gives_it = |ret: &Ty| match ret {
            Ty::Con(n, args) if n == ASYNC => lacks(&args[0], gives),
            _ => None,
        };

        params.iter().find_map(|p| lacks(&p.ty, takes)).or_else(|| gives_it(&ret))
    }

    /// A `get seats` for a `seats` that takes a `State<Arc<Room>>` can only be in a `Router<Arc<Room>>`:
    /// what gives the router another state is wrong, and not the function.
    pub(super) fn states_given(&mut self, given: &[(Ty, Span)]) {
        for (handler, state) in std::mem::take(&mut self.states) {
            let Some((_, span)) = given.iter().find(|(t, _)| *t == handler) else { continue };
            let Ty::Fn(params, _) = self.resolve(&handler) else { continue };

            for param in params {
                let Ty::Con(name, parts) = self.resolve(&param.ty) else { continue };
                let places = self.rust_traits.and_then(|all| all.get(&state_in(&name)));
                let Some([Having::Type(makes, places)]) = places.map(Vec::as_slice) else { continue };

                for (part, place) in parts.iter().zip(places) {
                    let is_state = matches!(place, Having::With(all) if !all.is_empty());

                    if is_state && self.is_whole_state(part, makes) {
                        self.expect(&state, part, span);
                    }
                }
            }
        }
    }

    /// Can nobody make this from another state with the trait `makes`? For a type of a crate, that
    /// crate could, and for any the program.
    fn is_whole_state(&self, part: &Ty, makes: &str) -> bool {
        let Ty::Con(name, _) = self.resolve(part) else { return false };
        let is_of_crate = name.starts_with("Rust.") && !name.starts_with("Rust.std.");
        let has = self.impls.values().flatten().any(|tr| crate::link::short_name(tr) == makes);
        makes.is_empty() || !is_of_crate && !has && !self.has_open(part)
    }

    /// Is it known that this type doesn't have a trait that a crate asks for?
    pub(super) fn surely_lacks(&self, t: &Ty, tr: &str) -> bool {
        let t = self.resolve(t);
        let short = crate::link::short_name(tr);

        match &t {
            _ if self.has_trait_called(&t, short) => false,
            // Only an `impl` makes a type of the program a future.
            _ if short == "Future" && self.is_our_own(&t) => true,
            _ => !self.may_have(&t, tr, &mut vec![]),
        }
    }

    /// Does the program give this type such a trait, in an `impl` or with a derive?
    fn has_trait_called(&self, t: &Ty, short: &str) -> bool {
        let Ty::Con(name, _) = self.resolve(t) else { return false };
        self.impls.get(&name).is_some_and(|all| all.iter().any(|t| crate::link::short_name(t) == short))
    }

    /// `dyn &x` for the `dyn` type `of` of a crate.
    pub(super) fn check_rust_dyn(&mut self, value: &Ty, of: &str, span: &Span) {
        let Some(tr) = trait_of_dyn(of) else { return };
        let given = self.resolve(value);

        if matches!(&given, Ty::Con(n, _) if n == of) {
            return;
        }

        if self.surely_lacks(&given, &format!("{ASKED}{tr}")) {
            self.impl_error(value, &tr, span, None);

            if let Ty::Con(name, _) = &given {
                let help = format!("write an `impl {} for {name}`", crate::link::short_name(&tr));
                let is_own = self.structs.contains_key(name) || self.enums.contains_key(name);

                if let Some(e) = self.errors.last_mut().filter(|_| is_own) {
                    e.help = Some(help);
                }
            }

            return;
        }

        // A `&dyn Shape` can't be a `&(dyn Shape + Sync)`: nobody knows any more if it is `Sync`.
        let Ty::Con(name, _) = &given else { return };
        let autos = |name: &str| name.split(" + ").skip(1).map(String::from).collect::<Vec<_>>();
        let had = autos(name);

        if let Some(lacks) = autos(of).into_iter().find(|t| trait_of_dyn(name).is_some() && !had.contains(t)) {
            let (given, tr) = (self.show(&given), lacks);
            self.error("missing-impl", span, format!("`{given}` doesn't implement `{tr}`"));
        }
    }

    /// Could an impl for `of` be for this type?
    fn may_be(&self, t: &Ty, of: &Having, asked: &mut Vec<(Ty, String)>) -> bool {
        let t = self.resolve(t);

        let (name, needs) = match of {
            Having::With(traits) => return traits.iter().all(|tr| self.may_have(&t, tr, asked)),
            Having::Type(name, needs) => (name, needs),
        };

        // Whatever a derive gives it, it is none of the types of Rust.
        if self.is_derived(&t) {
            return false;
        }

        if !self.is_our_own(&t) && !self.is_of_rust(&t) {
            return self.impls_of_crate_type(&t).is_none_or(|(own, _)| own == name);
        }

        match &t {
            Ty::Con(..) | Ty::Tuple(_) => self
                .parts_of(&t, name)
                .is_some_and(|parts| parts.iter().zip(needs).all(|(t, of)| self.may_be(t, of, asked))),
            _ => true,
        }
    }

    /// What is in the brackets of this type, if an impl for a `name` is for it.
    fn parts_of<'t>(&self, t: &'t Ty, name: &str) -> Option<&'t [Ty]> {
        let (is_it, parts) = match t {
            Ty::Con(n, parts) if n.starts_with("Rust.") => (crate::link::short_name(n) == name, parts),
            Ty::Con(n, parts) => {
                let is_set = name == "HashSet" && self.set.as_ref() == Some(n);
                (n == name || is_set || name == "Duration" && is_duration(n), parts)
            }
            Ty::Tuple(parts) => (name == format!("({})", parts.len()), parts),
            _ => return None,
        };
        is_it.then_some(parts.as_slice())
    }

    /// The part of this type without which it lacks the trait, and the trait which that one lacks: the
    /// `Money` of a `(u32, Money)` that is given for some `Params`, and `ToSql`.
    fn part_without(&self, t: &Ty, tr: &str) -> Option<(Ty, String)> {
        let t = self.resolve(t);
        let all = self.rust_traits?.get(tr)?;

        all.iter().find_map(|of| {
            let Having::Type(name, needs) = of else { return None };
            let mut parts = self.parts_of(&t, name)?.iter().zip(needs);

            parts.find_map(|(part, needs)| {
                let Having::With(traits) = needs else { return None };
                let lacks = traits.iter().find(|tr| !self.may_have(part, tr, &mut vec![]))?;
                Some(self.part_without(part, lacks).unwrap_or_else(|| (self.resolve(part), lacks.clone())))
            })
        })
    }

    /// Is it known which traits of a crate this type has? Not for a type of a crate, or
    /// one with a Rust derive, which can give it several.
    pub(super) fn is_our_own(&self, t: &Ty) -> bool {
        match t {
            Ty::Tuple(_) => true,
            Ty::Con(n, _) if n.starts_with("Rust.") => false,
            Ty::Con(n, _) if self.structs.contains_key(n) || self.enums.contains_key(n) => !self.has_rust_derive(n),
            Ty::Con(n, _) => is_scalar(n) || RUST_HAS.contains(&n.as_str()),
            _ => false,
        }
    }

    /// The name that a type of a crate has there, and its traits: see `traits_of`.
    fn impls_of_crate_type(&self, t: &Ty) -> Option<(&'a String, &'a Vec<String>)> {
        let Ty::Con(n, _) = t else { return None };

        match self.rust_traits?.get(&traits_of(n)).filter(|_| !n.starts_with("Rust.std."))?.as_slice() {
            [Having::Type(name, _), Having::With(all)] => Some((name, all)),
            _ => None,
        }
    }
    fn has_rust_traits(&self, key: &str) -> bool {
        self.rust_traits.is_some_and(|all| all.contains_key(key))
    }

    /// Is it a type of Rust's library? Only the crate of a trait can give it to those. The
    /// numbers have two names there.
    fn is_of_rust(&self, t: &Ty) -> bool {
        let Ty::Con(n, _) = t else { return false };
        let short = crate::link::short_name(n);
        n.starts_with("Rust.std.") && !short.starts_with("NonZero") && !short.starts_with("Atomic")
    }

    /// Is it known which types have this trait, as a `T: Rust.serde.Serialize` asks for it?
    pub(super) fn is_rust_bound(&self, tr: &str) -> bool {
        tr.starts_with("Rust.") && self.rust_traits.is_some_and(|traits| traits.contains_key(tr))
    }

    /// What to derive if a type lacks a trait of `is_rust_bound`.
    pub(super) fn rust_derive_for(&self, t: &Ty, tr: &str) -> Option<String> {
        let mut last = self.is_rust_bound(tr).then_some(tr)?;

        // `DeserializeOwned` has no derive, but `Deserialize` has.
        while let Some([Having::With(all)]) = self.rust_traits?.get(last).map(Vec::as_slice) {
            let [one] = &all[..] else { break };
            last = one;
        }

        let short = crate::link::short_name(last);
        let lacks = match t {
            Ty::Con(n, _) if self.has_rust_derive(n) => n.clone(),
            _ => self.first_without_derive(t, short)?,
        };
        Some(format!("if its crate has a derive for `{short}`, add it to `{lacks}`"))
    }

    /// Does a type with these traits have `tr` too? It can be another name for one of them, or
    /// a trait that all those types have, as `DeserializeOwned` is for `Deserialize`.
    pub(super) fn brings(&self, had: &[String], tr: &str) -> bool {
        let Some(traits) = self.rust_traits else { return false };
        let named = |tr: &str| {
            traits.get(tr).into_iter().flatten().filter_map(|of| match of {
                Having::With(all) => Some(all),
                Having::Type(..) => None,
            })
        };
        let had: Vec<&String> =
            had.iter().filter(|tr| tr.starts_with("Rust.")).flat_map(|tr| named(tr).flatten()).collect();
        let (mut ways, mut seen) = (vec![tr], HashSet::new());

        while let Some(tr) = ways.pop() {
            for all in named(tr) {
                if all.iter().all(|tr| had.contains(&tr)) {
                    return true;
                }

                // More than one could each come from somewhere else.
                if let [one] = &all[..] {
                    if seen.insert(one) {
                        ways.push(one);
                    }
                }
            }
        }

        false
    }

    pub(super) fn has_rust_derive(&self, name: &str) -> bool {
        self.rust_derives(name).next().is_some()
    }
    fn rust_derives<'n>(&'n self, name: &'n str) -> impl Iterator<Item = &'n String> {
        // An `impl` gives it just that one.
        let by_hand = |tr: &String| self.conditions.contains_key(&(name.to_string(), tr.clone()));
        let all = self.impls.get(name).into_iter().flatten();
        all.filter(move |tr| tr.starts_with("Rust.") && !by_hand(tr))
    }
    /// Is it a type of the program with a Rust derive?
    pub(super) fn is_derived(&self, t: &Ty) -> bool {
        matches!(self.resolve(t), Ty::Con(n, _) if !n.starts_with("Rust.") && self.has_rust_derive(&n))
    }
    /// Is it a type of the program whose Rust derives surely don't give it a `Default`?
    fn derives_no_default(&self, name: &str) -> bool {
        let is_sure = |tr: &String| self.rust_traits.is_some_and(|all| all.contains_key(&format!("{tr} Default")));
        let is_own = self.structs.contains_key(name) || self.enums.contains_key(name);
        is_own && !name.starts_with("Rust.") && self.rust_derives(name).all(is_sure)
    }

    /// How Rust writes this method, if a trait of a crate asks for it.
    pub(super) fn rust_signature(&self, n: NodeId) -> Option<&'a [String; 2]> {
        let NodeId::Method(i) = n else { return None };
        let (_, def, tr) = &self.method_defs[i];
        self.signature_in(tr.as_ref()?, &def.name)
    }

    pub(super) fn signature_in(&self, tr: &str, name: &str) -> Option<&'a [String; 2]> {
        self.rust_signatures?.get(&format!("{tr}.{name}"))
    }

    /// The same as `agree_with_val`, for a trait that has no line in the program to show.
    pub(super) fn agree_with_rust(&mut self, vt: &Ty, t: &Ty, v: &'a ValDef, def: &'a FnDef, signature: &[String; 2]) {
        let (Ty::Fn(vp, vr), Ty::Fn(dp, dr)) = (vt, t) else { return };

        // `check_methods` compares how they take `self`.
        if v.receiver != def.receiver {
            return;
        }

        let own = def.receiver.is_some() as usize;
        let count = |n: usize| if n == 1 { "one value".to_string() } else { format!("{n} values") };
        let lent = |t: &Type| if let Type::Ref { mutable, .. } = t { Some(*mutable) } else { None };

        let label = if vp.len() != dp.len() {
            Some(format!("it takes {} here, and {} in Rust", count(dp.len() - own), count(vp.len() - own)))
        } else {
            let written = def.params.iter().zip(&v.params).zip(vp[own..].iter().zip(&dp[own..]));
            let other = written.filter_map(|((given, asked), (a, b))| {
                let is_other = self.unify(&a.ty, &b.ty, &def.span).is_err();
                let ty = given.ty.as_ref().filter(|ty| is_other || lent(ty) != lent(&asked.ty))?;
                let (is, needed) = (crate::print::ty(ty), crate::print::ty(&asked.ty));
                Some(format!("it takes a `{is}` here, and has to take a `{needed}`"))
            });
            let other = other.collect::<Vec<_>>().into_iter().next();
            other.or_else(|| {
                let (a, b) = self.unify(vr, dr, &def.span).err()?;
                Some(format!("it returns a `{}`, and has to return a `{}`", self.show(&b), self.show(&a)))
            })
        };

        if let Some(label) = label {
            let tr = crate::link::short_name(&self.trait_of(def)).to_string();
            let message = format!("`{}` isn't the method that `{tr}` asks for", def.name);
            let e = self.error("type-mismatch", &def.span, message);
            e.label = Some(label);
            e.help = Some(as_in_rust(signature));
        }
    }

    /// The trait that this method is for.
    fn trait_of(&self, def: &FnDef) -> String {
        let found = self.method_defs.iter().find(|m| std::ptr::eq(m.1, def));
        found.and_then(|m| m.2.clone()).unwrap_or_default()
    }

    /// Does this type of a crate have a trait of Nozomi that some of its kind have? A `Found<T>`
    /// has an `==` only if the `T` has one.
    pub(super) fn rust_type_has(&self, t: &Ty, tr: &str) -> Option<bool> {
        let in_rust = match tr {
            "Eq" => "PartialEq",
            "Compare" => "PartialOrd",
            "Ord" | "Hash" | "Display" => tr,
            // Lowering looks at what is copied.
            _ => return Some(true),
        };

        match self.may_have_of_std(t, in_rust) {
            true if self.has_open(t) => None,
            has => Some(has),
        }
    }

    /// The same for a trait of Rust's library, for the types that are Rust's there too.
    fn may_have_of_std(&self, t: &Ty, tr: &str) -> bool {
        let t = self.resolve(t);

        let (name, parts) = match &t {
            Ty::Con(n, parts) => (n.as_str(), parts),
            Ty::Tuple(parts) => ("()", parts),
            _ => return true,
        };

        // The impls of a type of a crate say it.
        if let Some(all) = self.rust_traits.and_then(|traits| traits.get(&format!("{name} {tr}"))) {
            return all.iter().any(|of| match of {
                Having::Type(_, needs) => parts.iter().zip(needs).all(|(t, of)| self.may_be(t, of, &mut vec![])),
                Having::With(_) => true,
            });
        }

        if is_duration(name) {
            let lacks =
                ["Display", "ToString", "Write", "Read", "Fn", "FnMut", "FnOnce", "Future", "Iterator", "IntoIterator"];
            return !lacks.contains(&tr);
        }

        let is_float = FLOATS.contains(&name);
        let is_list = matches!(name, "Vector" | "Map") || self.set.as_deref() == Some(name);
        let is_own = is_list || matches!(name, "()" | "String" | "Option" | "Result" | "Range") || is_scalar(name);

        if !is_own {
            // A type of the program has these in Rust only if it has them here.
            let here = own_name(tr);
            let is_same = matches!(here, "Eq" | "Ord" | "Hash" | "Default") && self.is_our_own(&t)
                || here == "Default" && self.derives_no_default(name);
            let is_no_error = tr == "Error"
                && match self.impls_of_crate_type(&t) {
                    Some((_, all)) => !all.iter().any(|own| own == tr),
                    None => self.is_our_own(&t) && !self.is_error_for_rust(&t),
                };
            return !is_no_error && (!is_same || self.implements(&t, here) != Some(false));
        }

        let all = || parts.iter().all(|t| self.may_have_of_std(t, tr));

        match tr {
            "Display" | "ToString" => is_scalar(name) || name == "String",
            "Write" | "Read" => {
                name == "Vector" && matches!(parts.first().map(|t| self.resolve(t)), Some(Ty::Con(n, _)) if n == "u8")
            }
            // Text on its own can be a `&str`, and inside another type it is a `String`.
            "Copy" => {
                let has_text = parts.iter().any(|t| matches!(self.resolve(t), Ty::Con(n, _) if n == "String"));
                !is_list && name != "Range" && !has_text && all()
            }
            // An empty one asks nothing of what would be in it.
            "Default" => is_list || name == "Option" || name != "Result" && all(),
            "Eq" => !is_float && all(),
            "PartialEq" => all(),
            "PartialOrd" => (name == "Vector" || !is_list) && name != "Range" && all(),
            "Hash" => !is_float && (name == "Vector" || !is_list) && all(),
            "Ord" => !is_float && (name == "Vector" || !is_list) && name != "Range" && all(),
            "Error" | "Fn" | "FnMut" | "FnOnce" | "Future" => false,
            "Iterator" => name == "Range",
            "IntoIterator" => is_list || matches!(name, "Option" | "Result" | "Range"),
            _ => true,
        }
    }

    /// What a Rust function asks of two types together.
    pub(super) fn rust_relation(&mut self, t: &Ty, tr: &str, other: &Ty, span: &Span) {
        let is_fine = if tr == "Borrow" { self.may_be_same(t, other) } else { self.may_add_up(tr, t, other) };

        if is_fine {
            return;
        }

        let is_number =
            |t: &Ty| matches!(self.resolve(t), Ty::Con(n, _) if is_scalar(&n) && n != "bool" && n != "char");
        let are_numbers = is_number(t) && is_number(other);
        let [t, other] = [t, other].map(|t| self.show(t));

        if tr == "Borrow" {
            let e = self.error("type-mismatch", span, format!("expected `{other}`, found `{t}`"));
            e.label = Some(format!("this looks for a `{t}` where each one is a `{other}`"));
            return;
        }

        let how = if tr == "Sum" { "adding" } else { "multiplying" };
        let message = format!("{how} items of type `{other}` can't give a `{t}`");
        let help = match are_numbers {
            true => format!("the total has the type of the items: make each one a `{t}` first"),
            false => "this works for numbers".into(),
        };
        self.error("missing-impl", span, message).help = Some(help);
    }

    /// `false` if these surely are two types.
    fn may_be_same(&self, a: &Ty, b: &Ty) -> bool {
        let (a, b) = (self.resolve(a), self.resolve(b));

        match (&a, &b) {
            _ if !self.is_our_own(&a) || !self.is_our_own(&b) => true,
            (Ty::Con(n, xs), Ty::Con(m, ys)) => n == m && xs.iter().zip(ys).all(|(x, y)| self.may_be_same(x, y)),
            (Ty::Tuple(xs), Ty::Tuple(ys)) => {
                xs.len() == ys.len() && xs.iter().zip(ys).all(|(x, y)| self.may_be_same(x, y))
            }
            _ => false,
        }
    }

    /// `false` if Rust surely can't add up or multiply these items to such a total.
    fn may_add_up(&self, tr: &str, total: &Ty, item: &Ty) -> bool {
        let (total, item) = (self.resolve(total), self.resolve(item));

        match (&total, &item) {
            _ if !self.is_our_own(&total) || !self.is_our_own(&item) => true,
            // The first `None` or `Err` is the total.
            (Ty::Con(n, xs), Ty::Con(m, ys)) if n == m && matches!(n.as_str(), "Option" | "Result") => {
                self.may_add_up(tr, &xs[0], &ys[0])
            }
            (Ty::Con(n, _), Ty::Con(m, _)) if tr == "Sum" && is_duration(n) => n == m,
            (Ty::Con(n, _), Ty::Con(m, _)) => n == m && (is_int(&total) || FLOATS.contains(&n.as_str())),
            _ => false,
        }
    }

    /// The crate of the first type in this one that comes from a crate can have `serde` as a feature.
    pub(super) fn feature_for_serde(&self, t: &Ty) -> Option<String> {
        let t = self.resolve(t);

        match &t {
            Ty::Con(n, _) if self.impls_of_crate_type(&t).is_some() => {
                let krate = n.split('.').nth(1)?;
                Some(format!("`{krate}` may have a feature for it, in `package.toml`: `features = [\"serde\"]`"))
            }
            Ty::Con(_, parts) | Ty::Tuple(parts) => parts.iter().find_map(|t| self.feature_for_serde(t)),
            _ => None,
        }
    }

    pub(super) fn no_rust_trait(&mut self, t: &Ty, tr: &str, span: &Span) {
        if let Some((part, lacks)) = self.lacks_for_handler(t, tr) {
            return self.no_rust_trait(&part, &lacks, span);
        }

        if is_any_error(tr) {
            let message = format!("a `{}` is no error for Rust, and this function of a crate needs one", self.show(t));
            let help = self.make_an_error(t);
            self.error("missing-impl", span, message).help = Some(help);
            return;
        }

        let (shown, short) = (self.show(t), crate::link::short_name(tr));
        let lacks = self.first_without_derive(t, short);
        let here = own_name(short);
        let is_fixed = |name: &String| {
            let has_it = self.impls.get(name).is_some_and(|all| all.iter().any(|t| t == here));
            has_it || self.structs.get(name).is_some_and(|s| s.is_library)
        };
        let all = self.rust_traits.filter(|_| tr.contains(['<', ':'])).and_then(|traits| traits.get(tr));
        let mut takes: Vec<String> = all.into_iter().flatten().filter_map(taken).collect();
        // Text comes first, and the types of the crate come last.
        takes.sort_by_key(|n| (n != "String", !is_scalar(n), n.starts_with('('), n.clone()));
        takes.dedup();
        let takes: Vec<String> = takes.iter().map(|n| format!("`{n}`")).collect();
        let lacks =
            lacks.filter(|name| !is_of_std(tr) && !tr.contains(':') || DERIVABLE.contains(&here) && !is_fixed(name));
        let lacking = match short.split_once(": ") {
            // `StandardUniform: Distribution<T>`
            Some((who, what)) => format!("`{who}` doesn't implement `{what}<{shown}>`"),
            None => format!("`{shown}` doesn't implement `{short}`"),
        };
        let is_enum = lacks.as_ref().is_some_and(|name| self.enums.contains_key(name));
        let inside = self.part_without(t, tr).filter(|(_, lacks)| !is_of_std(lacks) && lacks != tr);
        let is_for_serde = matches!(short, "Serialize" | "Deserialize" | "DeserializeOwned");
        let other_number = self.number_with(t, tr);
        let help = match lacks {
            _ if inside.is_some() => inside.map(|(part, tr)| {
                let (part, tr) = (self.show(&part), crate::link::short_name(&tr).to_string());
                format!("it would if `{part}` implemented `{tr}`")
            }),
            Some(name) if here == "Default" && is_enum => {
                Some(format!("write an `impl Default for {name}`, with a `default` that says which one"))
            }
            Some(name) if !is_of_std(tr) => {
                // That one is no derive: a `Deserialize` that borrows nothing gives it.
                let short = if short == "DeserializeOwned" { "Deserialize" } else { short };
                Some(format!(
                    "if a crate has a derive for `{short}`, add it to `{name}`: `deriving Rust.<crate>.{short}`"
                ))
            }
            Some(name) => Some(format!("add it to `{name}`: `deriving {here}`")),
            None if !takes.is_empty() => Some(format!("it takes {}", few(&takes))),
            None if is_for_serde => self.feature_for_serde(t),
            None if other_number.is_some() => other_number,
            None if is_for_text(tr) => Some("this writes text: it can write into a `String`".into()),
            None if is_of_std(tr) && short == "Write" => {
                Some("this writes bytes: it can write into a `Vector<u8>`".into())
            }
            None => None,
        };
        self.error("missing-impl", span, format!("{lacking}, which this Rust function needs")).help = help;
    }

    /// The numbers that have the trait, where this one hasn't: SQLite has an `i64`, and no `usize`.
    fn number_with(&self, t: &Ty, tr: &str) -> Option<String> {
        let Ty::Con(from, _) = self.resolve(t) else { return None };
        let is_number = |n: &str| INTS.contains(&n) || FLOATS.contains(&n);

        if !is_number(&from) || is_of_std(tr) {
            return None;
        }

        let all = ["i64"].into_iter().chain(INTS.iter().chain(FLOATS).copied().filter(|n| *n != "i64"));
        let have: Vec<&str> = all.filter(|n| !self.surely_lacks(&con(n), tr)).collect();
        let to = have.iter().find(|to| always_fits(&from, to)).or(have.first())?;
        let convert = |from: &str, to: &str| match always_fits(from, to) {
            true => format!("`{to}.from x`"),
            false if INTS.contains(&from) && INTS.contains(&to) => format!("`{to}.try_from x`"),
            false => format!("`{to}.truncate_from x`"),
        };
        let shown: Vec<String> = have.iter().map(|n| format!("`{n}`")).collect();
        let (there, back) = (convert(&from, to), convert(to, &from));
        let verb = if have.len() == 1 { "does" } else { "do" };
        Some(format!("{} {verb}: {there} makes a `{to}` of it, and {back} goes back", few(&shown)))
    }

    /// A type of the program in this one that has no Rust derive. `tr` is what this one lacks.
    fn first_without_derive(&self, t: &Ty, tr: &str) -> Option<String> {
        let t = self.resolve(t);
        let (Ty::Con(_, parts) | Ty::Tuple(parts)) = &t else { return None };
        let has_impl = |n: &str| {
            let all = self.rust_traits.and_then(|traits| traits.get(&format!("{n} {tr}")));
            all.is_some_and(|all| !all.is_empty())
        };

        match &t {
            // A derive can't help a `Cell`, but it can help what is in an `Rc`.
            Ty::Con(n, _) if n.starts_with("Rust.") && !has_impl(n) => None,
            Ty::Con(n, _)
                if !n.starts_with("Rust.")
                    && !matches!(n.as_str(), "Option" | "Result")
                    && (self.structs.contains_key(n) || self.enums.contains_key(n)) =>
            {
                let is_known = !self.has_rust_derive(n)
                    || tr == "Default" && self.derives_no_default(n)
                    || self.has_from_serde(&t, tr) == Some(false);
                is_known.then(|| n.clone())
            }
            _ => parts.iter().find_map(|t| self.first_without_derive(t, tr)),
        }
    }

    pub(super) fn is_open(&self, t: &Ty) -> bool {
        matches!(self.resolve(t), Ty::Var(_))
    }

    /// Could these be the same type, once everything is known?
    pub(super) fn could_be(&self, a: &Ty, b: &Ty) -> bool {
        match (self.resolve(a), self.resolve(b)) {
            (Ty::Error, _) | (_, Ty::Error) => true,
            (Ty::Var(x), Ty::Var(y)) => {
                Self::join_kinds(self.vars[x as usize].kind, self.vars[y as usize].kind).is_some()
            }
            (Ty::Var(x), t) | (t, Ty::Var(x)) => self.kind_accepts(self.vars[x as usize].kind, &t),
            (Ty::Con(n, xs), Ty::Con(m, ys)) => {
                n == m && xs.len() == ys.len() && xs.iter().zip(&ys).all(|(x, y)| self.could_be(x, y))
            }
            (Ty::Tuple(xs), Ty::Tuple(ys)) => {
                xs.len() == ys.len() && xs.iter().zip(&ys).all(|(x, y)| self.could_be(x, y))
            }
            // What a function in a Rust type gets follows from the rest of the type.
            (Ty::Fn(xs, a), Ty::Fn(ys, b)) => xs.len() == ys.len() && self.could_be(&a, &b),
            (a, b) => a == b,
        }
    }

    /// The impls of an operator that take these values: what each takes, and
    /// what it returns, which is `made` if that is known. Those that only differ in what they
    /// borrow are one.
    pub(super) fn rust_impls(&mut self, key: &str, given: &[Ty], made: Option<&Ty>, span: &Span) -> Vec<Operator> {
        let mut out: Vec<Operator> = Vec::new();

        for id in self.operators.get(key).cloned().unwrap_or_default() {
            let before = self.deferred.len();
            let Ty::Fn(params, ret) = self.node_scheme_ty(id, span) else { continue };
            let waits = self.deferred.split_off(before);
            let takes: Vec<Ty> = params.into_iter().map(|p| p.ty).collect();
            let fits = takes.len() == given.len()
                && takes.iter().zip(given).all(|(a, b)| self.could_be(a, b))
                && made.is_none_or(|t| self.could_be(&ret, t));
            let shown = |c: &Self, ts: &[Ty]| ts.iter().map(|t| c.show(t)).collect::<Vec<_>>();

            if fits && !out.iter().any(|o| shown(self, &o.takes) == shown(self, &takes)) {
                out.push(Operator { takes, ret: *ret, waits });
            }
        }

        out
    }

    /// Does this type have an `impl<E: Error> From<E>`, as the `Error` of `anyhow` does?
    pub(super) fn takes_any_error(&self, t: &Ty) -> bool {
        let Ty::Con(name, _) = self.resolve(t) else { return false };
        let named = |t: &Option<Type>| match t {
            Some(Type::Path { segments, .. }) => Some(segments.join(".")),
            _ => None,
        };

        self.operators.get(FROM).into_iter().flatten().any(|id| {
            let def = self.node_def(*id);
            let from = def.params.first().and_then(|p| named(&p.ty));
            named(&def.ret).is_some_and(|ret| ret == name) && from.is_some_and(|from| def.generics.contains(&from))
        })
    }

    /// The traits of crates that such an error needs: the `Diagnostic` of `miette`.
    fn asked_of_any_error(&self, t: &Ty) -> Vec<&'a String> {
        let Ty::Con(name, _) = self.resolve(t) else { return vec![] };
        let is_for_it = |def: &FnDef| match &def.ret {
            Some(Type::Path { segments, .. }) => segments.join(".") == name,
            _ => false,
        };
        let all = self.operators.get(FROM).into_iter().flatten().map(|id| self.node_def(*id));
        let bounds = all.filter(|def| is_for_it(def)).flat_map(|def| &def.bounds);
        bounds.flat_map(|b| &b.traits).filter(|tr| tr.starts_with(ASKED) && !is_of_std(tr)).collect()
    }

    /// Would Rust take this type of ours as an error? One of the library or of another package can
    /// go there as its text.
    fn is_error_for_rust(&self, t: &Ty) -> bool {
        let Ty::Con(name, _) = self.resolve(t) else { return false };
        let is_from_outside = [self.library, self.other_packages].iter().any(|all| self.is_declared_in(&name, all));

        matches!(name.as_str(), "Error" | "Io.Error")
            || is_from_outside && self.implements(t, "Display") == Some(true)
            || self.impls.get(&name).is_some_and(|all| all.iter().any(is_error_trait))
    }
    pub(super) fn is_declared_in(&self, name: &str, parts: &[Span]) -> bool {
        let at = self.enums.get(name).map(|e| e.at).or_else(|| self.structs.get(name).map(|s| s.at));
        at.is_some_and(|at| parts.iter().any(|part| part.contains(&at)))
    }

    /// The name of a type of this package that has no `Display`.
    pub(super) fn without_display(&self, t: &Ty) -> Option<String> {
        let Ty::Con(name, _) = self.resolve(t) else { return None };
        let is_type = self.enums.contains_key(&name) || self.structs.contains_key(&name);
        let is_from_outside = name.starts_with("Rust.")
            || [self.library, self.other_packages].iter().any(|p| self.is_declared_in(&name, p));
        let is_plain = is_type && !is_from_outside && !matches!(name.as_str(), "Option" | "Result");
        (is_plain && !self.has_trait_called(t, "Display")).then(|| crate::link::short_name(&name).to_string())
    }

    /// Why `try` can't turn this error into one that takes any.
    pub(super) fn help_for_any_error(&self, from: &Ty, to: &Ty, is_written: bool) -> String {
        let (shown, wanted) = (self.show(from), self.show(to));

        if !is_written && (self.is_rust(from) || self.is_error_for_rust(from)) {
            return format!("only a function whose result is written does that, as in `: Result<…, {wanted}>`");
        }

        if let Some(tr) = self.asked_of_any_error(to).first() {
            let tr = crate::link::short_name(tr);
            return format!("it takes an error that has the `{tr}` of its crate, by a derive or an `impl`");
        }

        format!("a `{shown}` is no error for Rust: {}", self.make_an_error(from))
    }

    /// How a type becomes an error for Rust.
    fn make_an_error(&self, t: &Ty) -> String {
        let is_own = |n: &str| {
            (self.enums.contains_key(n) || self.structs.contains_key(n))
                && !self.is_declared_in(n, self.library)
                && !self.is_declared_in(n, self.other_packages)
        };

        match self.resolve(t) {
            Ty::Con(n, _) if !self.is_rust(t) && is_own(&n) => {
                format!("add `impl Rust.std.error.Error for {}`, which needs a `Display`", self.show(t))
            }
            _ => "make one with `.map_err`".into(),
        }
    }

    /// Does a crate have an `impl From` that makes this error of another one? `try` uses it.
    pub(super) fn makes_error(&mut self, from: &Ty, to: &Ty, is_written: bool, span: &Span) -> bool {
        let takes_any = self.is_rust(to) && self.takes_any_error(to);

        if !self.is_rust(to) || takes_any && !is_written {
            return false;
        }

        if !self.is_rust(from) {
            let asked = self.asked_of_any_error(to);
            let is_made = takes_any
                && match asked.is_empty() {
                    true => self.is_error_for_rust(from),
                    false => asked.iter().all(|tr| self.has_trait_called(from, crate::link::short_name(tr))),
                };

            if is_made {
                self.made_errors.insert(span.clone(), self.resolve(to));
            }

            return is_made;
        }

        let has_error = |(_, all): (_, &Vec<String>)| all.iter().any(|tr| tr == "Error");

        if takes_any && !self.impls_of_crate_type(&self.resolve(from)).is_none_or(has_error) {
            return false;
        }

        let mut fits = self.rust_impls(FROM, std::slice::from_ref(from), Some(to), span);

        let Some(Operator { takes, ret, waits }) = fits.pop().filter(|_| fits.is_empty()) else { return false };
        self.expect(&takes[0], from, span);
        self.expect(&ret, to, span);
        self.deferred.extend(waits);
        self.made_errors.insert(span.clone(), self.resolve(to));
        true
    }

    /// An error for an operator that a derive gives a type of the program. Is it one?
    pub(super) fn is_operator_of_derive(&mut self, key: &str, t: &Ty, span: &Span) -> bool {
        let Ty::Con(name, _) = self.resolve(t) else { return false };
        let Some(tr) = operator_trait(key).filter(|_| !name.starts_with("Rust.")) else { return false };

        if !self.rust_derives(&name).any(|derive| derive.rsplit('.').next() == Some(tr)) {
            return false;
        }

        let of = self.show(t);
        let method = format!("write a method in an `impl {of}`");

        let (message, help) = if self.implements(t, "Copy") == Some(true) {
            (format!("only Rust can use the `{tr}` that a derive gives `{of}`"), method)
        } else {
            let message = format!("an operator never moves or allocates, so `{of}` needs `Copy` for it");
            let help =
                if self.can_be_copied(&name, span) { format!("derive `Copy` for `{of}`, or {method}") } else { method };
            (message, help)
        };

        self.error("unsupported", span, message).help = Some(help);
        true
    }

    /// Could this struct derive `Copy`?
    fn can_be_copied(&mut self, name: &str, span: &Span) -> bool {
        let Some(info) = self.structs.get(name) else { return false };
        let fields: Vec<_> = info.fields.iter().map(|f| f.1).collect();
        fields.into_iter().all(|t| {
            let ty = self.conv_type(t, &HashMap::new(), span);
            self.implements(&ty, "Copy") != Some(false)
        })
    }

    /// Is there an impl of this operator for this type, of a crate or from a derive?
    pub(super) fn has_rust_operator(&self, key: &str, t: &Ty) -> bool {
        let Ty::Con(name, _) = self.resolve(t) else { return false };

        // Nozomi's own operators of a Duration take more numbers than those of Rust.
        if is_duration(&name) {
            return false;
        }

        let is_for_it = |id: &NodeId| {
            let NodeId::Free(i) = id else { return false };
            let first = self.free_fns[*i].params.first().and_then(|p| p.ty.as_ref());
            let of = if let Some(Type::Ref { inner, .. }) = first { Some(&**inner) } else { first };
            matches!(of, Some(Type::Path { segments, .. }) if segments.join(".") == name)
        };

        // A crate can have one for a `u32` too, and then that is still a number.
        let is_own = self.structs.contains_key(&name);
        name.starts_with("Rust.") || is_own && self.operators.get(key).is_some_and(|all| all.iter().any(is_for_it))
    }

    /// The type of an operator on Rust values: the impl for them says.
    pub(super) fn rust_operator(&mut self, key: &str, given: &[Ty], span: &Span) -> Ty {
        if given.iter().any(|t| self.is_open(t)) {
            self.solve(false);
        }

        let mut fits = self.rust_impls(key, given, None, span);
        // A generic impl comes after one for exactly this type.
        let exact = fits.iter().position(|f| !f.takes.iter().any(|t| self.is_open(t))).unwrap_or(0);
        let open = given.iter().any(|t| self.is_open(t));

        if fits.is_empty() || open && fits.len() > 1 {
            let shown = |ts: &[Ty], i: usize| ts.get(i).map(|t| format!("`{}`", self.show(t))).unwrap_or_default();
            let op = if key == INDEX { "[…]" } else { key.trim_end_matches('x') };

            let (code, message, help) = if fits.is_empty() {
                let values = if given.len() == 1 {
                    format!("a {}", shown(given, 0))
                } else {
                    format!("a {} and a {}", shown(given, 0), shown(given, 1))
                };

                let help = given.iter().find_map(|t| self.uncalled(t));
                ("type-mismatch", format!("Rust has no `{op}` for {values}"), help)
            } else {
                let i = given.iter().position(|t| self.is_open(t)).unwrap_or(0);
                let mut types: Vec<String> = fits.iter().map(|f| shown(&f.takes, i)).collect();
                types.sort();
                let of = self.resolve(&given[i]);
                let literal = self.int_lits.iter().find(|(_, _, t)| self.resolve(t) == of).map(|l| l.1);
                let written = literal.and_then(|n| {
                    let names = || types.iter().map(|t| t.trim_matches('`'));
                    let fits = |t: &&str| INTS.contains(t) && (int_range(t).0..=int_range(t).1).contains(&n);
                    let usual = names().find(|t| *t == type_for(n));
                    Some(format!("{n}{}", usual.or_else(|| names().find(fits))?))
                });
                let how = match written {
                    Some(number) => format!("write it after the digits, as in `{number}`"),
                    None => "annotate the binding it comes from".into(),
                };
                (
                    "annotation-needed",
                    format!("the type of one side of this `{op}` isn't known"),
                    Some(format!("it can be {}: {how}", few(&types))),
                )
            };

            self.error(code, span, message).help = help;

            for t in given {
                self.expect(&Ty::Error, t, span);
            }

            return Ty::Error;
        }

        let Operator { takes, ret, waits } = fits.swap_remove(exact);
        self.deferred.extend(waits);

        for (a, b) in takes.iter().zip(given) {
            self.expect(a, b, span);
        }

        ret
    }

    /// Which version of a method does this type have, and what is its type? `of`
    /// is `None` if nothing says what is in the brackets of the type.
    pub(super) fn rust_version(&mut self, name: &str, of: Option<&Ty>, tn: &str, span: &Span) -> Option<(NodeId, Ty)> {
        let ids = self.versions_here(tn, name, span);
        let refused = self.refused_here(tn, name, span);

        if let ([one], None, None) = (&ids[..], of, refused) {
            return Some((*one, self.node_scheme_ty(*one, span)));
        }

        if of.is_some_and(|t| self.has_open(t)) {
            self.solve(false);
        }

        let mut fits: Vec<(NodeId, Ty, Ty)> = Vec::new();
        let mut waits = Vec::new();

        for id in ids {
            let before = self.deferred.len();
            let (is_for, t) = self.with_self(id, span);
            let waiting = self.deferred.split_off(before);

            if of.is_none_or(|of| self.could_be(&is_for, of)) {
                fits.push((id, is_for, t));
                waits.push(waiting);
            }
        }

        // Rust keeps a method for every matrix away from those that have their own
        // with a bound, so the one that says most about the type is meant.
        let sure = |f: &(NodeId, Ty, Ty)| of.is_some_and(|of| self.is_kind_of(of, &f.1));
        let open = |f: &(NodeId, Ty, Ty)| {
            let mut open = Vec::new();
            self.free_vars(&f.1, &mut open);
            open.len()
        };
        let best_of = |fits: &[(NodeId, Ty, Ty)]| {
            (0..fits.len()).filter(|&i| sure(&fits[i])).min_by_key(|&i| open(&fits[i])).unwrap_or(0)
        };
        let mut best = best_of(&fits);

        if fits.get(best).is_some_and(|f| self.trait_with(tn, f.0).is_some()) {
            let is_meant = self.of_meant_trait(tn, &fits, span);
            let all = fits.into_iter().zip(waits).zip(is_meant);
            (fits, waits) = all.filter(|one| one.1).map(|one| one.0).unzip();
            best = best_of(&fits);
            // A trait can be there several times, as `From` is.
            let is_there =
                |tr: &&TraitMethod| fits.iter().any(|f| self.trait_with(tn, f.0).is_some_and(|t| t.name == tr.name));
            let refused = refused.filter(|tr| !is_there(tr));

            if let Some((message, help)) = self.no_one_trait(tn, name, &fits, refused, span) {
                let code = if refused.is_some() { "unsupported" } else { "type-mismatch" };
                self.error(code, span, message).help = help;
                return Some((fits[best].0, Ty::Error));
            }
        }

        let rivals = fits.iter().filter(|f| !self.could_be(&f.1, &fits[best].1)).count();

        if rivals > 0 {
            let (kinds, first) = (self.kinds_with(tn, name), &self.impl_of(fits[best].0).ty);
            let mut letters = Vec::new();
            collect_letters(first, &mut |l| letters.push(l.to_string()));
            let letters = if letters.is_empty() { String::new() } else { format!("<{}>", letters.join(", ")) };

            let help = match of {
                Some(_) => "annotate the binding the value comes from".into(),
                None => format!(
                    "give the one you mean a name, as in `type One{letters} = {}`, and call `One.{name}`",
                    crate::print::ty(first)
                ),
            };

            let message = format!("which `{name}` this is isn't known: {kinds} have their own");
            self.error("annotation-needed", span, message).help = Some(help);
        }

        if fits.is_empty() {
            return None;
        }

        let (id, is_for, t) = fits.swap_remove(best);
        self.deferred.append(&mut waits[best]);

        if let Some(of) = of {
            self.expect(&is_for, of, span);
        }

        Some((id, t))
    }

    /// Does the type that a value should have say which of several functions makes it?
    pub(super) fn says_which(&mut self, tn: &str, name: &str, of: &Ty, span: &Span) -> bool {
        let ids = self.versions_here(tn, name, span);
        let before = self.deferred.len();

        let fits = ids.iter().filter(|id| {
            let is_for = self.with_self(**id, span).0;
            self.could_be(&is_for, of)
        });
        let count = fits.count();

        self.deferred.truncate(before);
        (1..ids.len()).contains(&count)
    }

    /// The trait that gives a crate's type this method.
    fn trait_with(&self, tn: &str, method: NodeId) -> Option<&'a TraitMethod> {
        self.trait_uses?.get(&format!("{tn}.{}", self.node_def(method).name))
    }

    /// The methods of this name that a crate's type has in this file.
    pub(super) fn versions_here(&self, tn: &str, name: &str, span: &Span) -> Vec<NodeId> {
        let all = self.methods.get(tn).into_iter().flatten().filter(|(m, _)| is_version_of(m, name));
        let is_here = |id: &NodeId| self.trait_with(tn, *id).is_some_and(|tr| is_named_here(tr, span));
        let all = all.filter(|(_, id)| self.is_of_meant_trait(self.trait_with(tn, *id)));
        let is_asked = |m: &str| self.meant_trait.is_some() || !is_behind_own(m);
        all.filter(|(m, id)| is_asked(m) && (!is_by_use(m) || is_here(id))).map(|m| m.1).collect()
    }

    /// In a `Heat.level x`, only those of `Heat` count.
    pub(super) fn is_of_meant_trait(&self, tr: Option<&TraitMethod>) -> bool {
        self.meant_trait.is_none() || tr.map(|tr| &tr.name) == self.meant_trait.as_ref()
    }

    /// A trait that this file names, and whose method of this name can't be used yet.
    fn refused_here(&self, tn: &str, name: &str, span: &Span) -> Option<&'a TraitMethod> {
        let all = self.trait_uses?;
        let mut refused = (0..).map_while(|i| all.get(&refused_key(&format!("{tn}.{name}"), i)));
        refused.find(|tr| is_named_here(tr, span))
    }

    /// Of methods from several traits, which are of one that this file names? If it names none,
    /// all are.
    fn of_meant_trait(&self, tn: &str, fits: &[(NodeId, Ty, Ty)], span: &Span) -> Vec<bool> {
        let traits: Vec<_> = fits.iter().map(|f| self.trait_with(tn, f.0)).collect();
        let is_named = |tr: &TraitMethod| tr.is_known || is_named_here(tr, span);
        let names_one = traits.iter().flatten().any(|tr| is_named(tr));
        traits.iter().map(|tr| tr.is_none_or(|tr| !names_one || is_named(tr))).collect()
    }

    /// Why no trait is the one that is meant, and what to do.
    fn no_one_trait(
        &self,
        tn: &str,
        name: &str,
        fits: &[(NodeId, Ty, Ty)],
        refused: Option<&TraitMethod>,
        span: &Span,
    ) -> Option<(String, Option<String>)> {
        if let Some(tr) = refused {
            let why = tr.refused.as_deref().unwrap_or_default();
            return Some((format!("the `{name}` of `{}` can't be used yet: {why}", tr.name), None));
        }

        let traits: Vec<_> = fits.iter().filter_map(|f| Some((self.trait_with(tn, f.0)?, &f.1))).collect();
        let rivals = traits.iter().enumerate().find_map(|(i, (a, for_a))| {
            let other = traits[i + 1..].iter().find(|(b, for_b)| a.name != b.name && self.could_be(for_a, for_b))?;
            Some((*a, other.0))
        });

        let has_self = fits.iter().all(|f| self.node_def(f.0).receiver.is_some());
        Some(which_trait(name, rivals?, has_self, span))
    }

    /// Does this type of a crate have a `from` that takes the other one?
    pub(super) fn is_made_from(&mut self, tn: &str, t: &Ty, other: &Ty, span: &Span) -> bool {
        let mut ids = if tn.starts_with("Rust.") { self.versions_here(tn, "from", span) } else { vec![] };
        ids.retain(|id| self.trait_with(tn, *id).is_none_or(|tr| tr.is_known));
        let before = self.deferred.len();

        let is_one = ids.into_iter().any(|id| match self.with_self(id, span) {
            (is_for, Ty::Fn(params, _)) => self.could_be(&is_for, t) && self.could_be(&params[0].ty, other),
            _ => false,
        });

        self.deferred.truncate(before);
        is_one
    }

    /// Is `t` of this kind, whatever is still open in it?
    fn is_kind_of(&self, t: &Ty, kind: &Ty) -> bool {
        match (self.resolve(t), self.resolve(kind)) {
            (_, Ty::Var(_)) => true,
            (Ty::Con(n, xs), Ty::Con(m, ys)) => {
                n == m && xs.len() == ys.len() && xs.iter().zip(&ys).all(|(x, y)| self.is_kind_of(x, y))
            }
            (Ty::Tuple(xs), Ty::Tuple(ys)) => {
                xs.len() == ys.len() && xs.iter().zip(&ys).all(|(x, y)| self.is_kind_of(x, y))
            }
            (Ty::Fn(xs, a), Ty::Fn(ys, b)) => xs.len() == ys.len() && self.is_kind_of(&a, &b),
            (t, kind) => t == kind,
        }
    }

    /// The same for a call in the program, which the backend has to know about.
    pub(super) fn rust_method(&mut self, name: &str, of: Option<&Ty>, tn: &str, span: &Span) -> Option<(NodeId, Ty)> {
        let found = self.rust_version(name, of, tn, span)?;
        let version = &self.node_def(found.0).name;

        if version != name || self.meant_trait.is_some() {
            self.versions.insert(span.clone(), version.clone());
        }

        Some(found)
    }

    fn impl_of(&self, id: NodeId) -> &'a ImplDef {
        let NodeId::Method(i) = id else { unreachable!("it is a method") };
        self.method_impls[i]
    }
    /// The kinds of a Rust type that have this method.
    pub(super) fn kinds_with(&self, tn: &str, name: &str) -> String {
        let ms = self.methods.get(tn).into_iter().flatten().filter(|(m, _)| is_version_of(m, name));
        let mut kinds: Vec<String> = ms.map(|m| format!("`{}`", crate::print::ty(&self.impl_of(m.1).ty))).collect();
        kinds.dedup();
        few(&kinds)
    }

    /// The type of a method, and the type it is for.
    fn with_self(&mut self, id: NodeId, span: &Span) -> (Ty, Ty) {
        self.is_scheme = true;
        let is_for = self.node_self_ty(id, span);
        self.is_scheme = false;
        let both = Ty::Tuple(vec![is_for, self.node_ty[&id].ty.clone()]);
        let both = self.generalize(&both);
        let Ty::Tuple(mut both) = self.instantiate(&both, span) else { unreachable!() };
        let t = both.pop().expect("there are two");
        let t = self.with_walks(id, t, span);
        (both.pop().expect("there are two"), t)
    }

    pub(super) fn holds_error(&self, t: &Ty) -> bool {
        match self.resolve(t) {
            Ty::Error => true,
            Ty::Con(_, ts) | Ty::Tuple(ts) => ts.iter().any(|t| self.holds_error(t)),
            Ty::Fn(ps, r) => ps.iter().any(|p| self.holds_error(&p.ty)) || self.holds_error(&r),
            Ty::Var(_) | Ty::Param(_) => false,
        }
    }
    pub(super) fn has_open(&self, t: &Ty) -> bool {
        let mut open = Vec::new();
        self.free_vars(t, &mut open);
        !open.is_empty()
    }
    /// Replace any remaining open type variables with `()`, as lowering does.
    pub(super) fn with_unit(&self, t: &Ty) -> Ty {
        match self.resolve(t) {
            Ty::Var(_) => unit(),
            Ty::Con(n, args) => Ty::Con(n, args.iter().map(|a| self.with_unit(a)).collect()),
            Ty::Tuple(ts) => Ty::Tuple(ts.iter().map(|a| self.with_unit(a)).collect()),
            Ty::Fn(ps, r) => Ty::Fn(
                ps.into_iter().map(|p| FnParam { ty: self.with_unit(&p.ty), ..p }).collect(),
                Box::new(self.with_unit(&r)),
            ),
            other => other,
        }
    }

    pub(super) fn read_families(&mut self, families: &HashMap<String, Vec<Family>>) {
        self.is_scheme = true;

        for (name, all) in families {
            let read = |f: &Family, c: &mut Self| {
                let params = f.params.iter().zip(0..).map(|(p, i)| (p.clone(), Ty::Param(i))).collect();
                let args = f.args.iter().map(|t| c.conv_type(t, &params, &Span::default())).collect();
                (args, c.conv_type(&f.is, &params, &Span::default()))
            };
            let all = all.iter().map(|f| read(f, self)).collect();
            self.families.insert(name.clone(), all);
        }

        self.is_scheme = false;
    }

    /// The type with what its associated types are. One that depends on a type
    /// that isn't known yet is worked out later.
    pub(super) fn with_families(&mut self, t: Ty, span: &Span) -> Ty {
        if self.families.is_empty() {
            return t;
        }

        match self.resolve(&t) {
            Ty::Con(name, args) => {
                let args: Vec<Ty> = args.into_iter().map(|a| self.with_families(a, span)).collect();

                if !is_family(&name) {
                    return Ty::Con(name, args);
                }

                let is = self.fresh(Kind::Any, span);

                self.family(&name, &args, Some(&is), span).unwrap_or_else(|| {
                    self.deferred.push(Deferred::Family { name, args, is: is.clone(), span: span.clone() });
                    is
                })
            }
            Ty::Tuple(ts) => Ty::Tuple(ts.into_iter().map(|t| self.with_families(t, span)).collect()),
            Ty::Fn(ps, r) => {
                let ps = ps.into_iter().map(|p| FnParam { ty: self.with_families(p.ty.clone(), span), ..p }).collect();
                Ty::Fn(ps, Box::new(self.with_families(*r, span)))
            }
            t => t,
        }
    }

    /// What an `await` of this gives.
    fn output(&mut self, future: &Ty, span: &Span) -> Option<Ty> {
        let made = match self.resolve(future) {
            found if self.becomes_future(&found) => self.member(&found, INTO_FUTURE, span),
            found => found,
        };

        match self.resolve(&made) {
            Ty::Con(n, args) if n == ASYNC => Some(args[0].clone()),
            _ => None,
        }
    }

    /// What an associated type is for these types, if that is known already.
    ///
    /// The `Ref` of `&Place` can be a `Ref<Place>`, and that of `&mut Place` a `RefMut<Place>`.
    /// Types have no borrows here, so `result` says which one is meant, or the first is.
    pub(super) fn family(&mut self, name: &str, args: &[Ty], result: Option<&Ty>, span: &Span) -> Option<Ty> {
        if name == OUTPUT {
            return self.output(&args[0], span);
        }

        let all = self.families.get(name)?;
        let heads = all.iter().filter_map(|f| borrowed_head(f)).collect::<HashSet<_>>();
        let result = result.filter(|_| heads.len() > 1).map(|t| self.resolve(t));

        for family in all {
            let (takes, is) = family;

            match (&result, borrowed_head(family)) {
                (Some(Ty::Var(_)), Some(_)) => return None,
                (Some(Ty::Con(n, _)), Some(head)) if n != head && heads.contains(&n.as_str()) => continue,
                _ => {}
            }

            let mut known = HashMap::new();
            let fits = takes.iter().zip(args).map(|(a, b)| self.fits(a, b, &mut known)).collect::<Vec<_>>();

            if fits.contains(&Fits::No) {
                continue;
            }

            if fits.contains(&Fits::Maybe) {
                return None;
            }

            let is = self.subst_params(is, &known);

            // `impl<P: Places> Places for &P` only says that a borrow has what its value has.
            let same = |of: &[Ty]| of.iter().zip(args).all(|(a, b)| self.resolve(a) == self.resolve(b));

            if matches!(&is, Ty::Con(n, of) if n == name && same(of)) {
                continue;
            }

            return Some(self.with_families(is, span));
        }

        None
    }
    /// What the impl is for that has an associated type for these types, if just one can be
    /// meant.
    pub(super) fn only_family(&self, name: &str, args: &[Ty]) -> Option<Vec<Ty>> {
        let is_open = |t: &Ty| matches!(t, Ty::Con(n, _) if is_family(n));
        let may_fit = |takes: &[Ty]| {
            let mut known = HashMap::new();
            takes.iter().zip(args).all(|(a, b)| self.fits(a, b, &mut known) != Fits::No)
        };
        // `impl<S: Sink<Item>, Item> Sink<Item> for &mut S` has what the `S` has.
        let passes_on = |f: &&Gives| matches!(&f.1, Ty::Con(n, of) if n == name && *of == f.0);
        let own = self.families.get(name)?.iter().filter(|f| !passes_on(f)).map(|f| &f.0);
        let mut all = own.filter(|takes| may_fit(takes));
        let only = all.next().filter(|takes| all.next().is_none() && !takes.iter().any(is_open))?;
        Some(only.clone())
    }

    /// What the impl is for whose associated type is this one, if just one says that itself.
    /// With that come the parameters that follow from it.
    pub(super) fn only_family_of(&self, name: &str, is: &Ty) -> Option<(Vec<Ty>, HashMap<u32, Ty>)> {
        if matches!(self.resolve(is), Ty::Var(_) | Ty::Error) {
            return None;
        }

        let mut found: Vec<(&Gives, HashMap<u32, Ty>)> = Vec::new();

        for family in self.families.get(name)? {
            let mut known = HashMap::new();
            // `type Item = Q::Item` passes on that of another type.
            let passes_on = matches!(&family.1, Ty::Con(n, _) if is_family(n));

            if !passes_on && self.fits(&family.1, is, &mut known) != Fits::No {
                found.push((family, known));
            }
        }

        // Without their borrows, `&T` and `&mut T` are both just a `T`, which anything fits.
        let is_any = |f: &Gives| matches!(f, (takes, Ty::Param(p)) if matches!(takes[..], [Ty::Param(t)] if t == *p));

        if found.iter().any(|f| !is_any(f.0)) {
            found.retain(|f| !is_any(f.0));
        } else {
            found.truncate(1);
        }

        let (family, known) = found.pop().filter(|_| found.is_empty())?;
        Some((family.0.clone(), known))
    }

    fn fits(&self, wanted: &Ty, t: &Ty, known: &mut HashMap<u32, Ty>) -> Fits {
        let t = self.resolve(t);

        match (wanted, &t) {
            (_, Ty::Error) => Fits::Yes,
            // It follows from the others.
            (Ty::Con(n, _), _) if is_family(n) => Fits::Yes,
            (Ty::Param(p), _) => match known.get(p) {
                // Two that aren't known yet are shown alike.
                Some(k) if self.show(k) == self.show(&t) && (!self.has_open(&t) || self.zonk(k) == self.zonk(&t)) => {
                    Fits::Yes
                }
                Some(k) if self.could_be(k, &t) => Fits::Maybe,
                Some(_) => Fits::No,
                None => {
                    known.insert(*p, t);
                    Fits::Yes
                }
            },
            (_, Ty::Var(x)) if self.kind_accepts(self.vars[*x as usize].kind, wanted) => Fits::Maybe,
            (_, Ty::Param(_)) => Fits::Maybe,
            (Ty::Con(n, xs), Ty::Con(m, ys)) if n == m => self.all_fit(xs, ys, known),
            (Ty::Tuple(xs), Ty::Tuple(ys)) => self.all_fit(xs, ys, known),
            (Ty::Fn(xs, a), Ty::Fn(ys, b)) if xs.len() == ys.len() => self.fits(a, b, known),
            _ if *wanted == t => Fits::Yes,
            _ => Fits::No,
        }
    }
    fn all_fit(&self, wanted: &[Ty], ts: &[Ty], known: &mut HashMap<u32, Ty>) -> Fits {
        let fits: Vec<Fits> = wanted.iter().zip(ts).map(|(a, b)| self.fits(a, b, known)).collect();

        if wanted.len() != ts.len() || fits.contains(&Fits::No) {
            Fits::No
        } else if fits.contains(&Fits::Maybe) {
            Fits::Maybe
        } else {
            Fits::Yes
        }
    }

    /// The type that `Deref` leads to.
    pub(super) fn rust_target(&mut self, t: &Ty, span: &Span) -> Option<Ty> {
        let t = self.resolve(t);
        let Ty::Con(n, _) = &t else { return None };
        let n = Some(n).filter(|n| n.starts_with("Rust."))?;
        let Ty::Fn(params, ret) = self.rust_version("deref", Some(&t), n, span)?.1 else { return None };
        self.expect(&params[0].ty, &t, span);
        Some(*ret)
    }
}

/// Does the file with this place name the trait?
pub(super) fn is_named_here(tr: &TraitMethod, span: &Span) -> bool {
    tr.files.iter().any(|file| file.contains(&span.start))
}

/// The error for a method that two traits have, and how to say which one is meant.
pub(super) fn which_trait(
    name: &str,
    (a, b): (&TraitMethod, &TraitMethod),
    has_self: bool,
    span: &Span,
) -> (String, Option<String>) {
    let [a_here, b_here] = [a, b].map(|tr| is_named_here(tr, span));
    let (a, b) = ((&a.name).min(&b.name), (&a.name).max(&b.name));

    let help = match (a_here, b_here) {
        (true, true) if has_self => {
            let [a, b] = [a, b].map(|tr| crate::link::short_name(tr));
            format!("say which one: `{a}.{name} x` or `{b}.{name} x`")
        }
        (false, false) => format!("add `use {a}` or `use {b}` to this file, for the one you mean"),
        _ => "leave only one of them in the `use` lines of this file. A function in another file can call the other"
            .to_string(),
    };

    (format!("two traits have a `{name}` for this value: `{a}` and `{b}`"), Some(help))
}

/// `type Key<B> = GenericArray<u8, B::KeySize>`: nothing in a `Key` says what its `B` is, so
/// this makes it a `GenericArray<u8, _>`.
pub(super) fn without_lost_families(t: &Type, params: &[String]) -> Type {
    let Type::Path { segments, args } = t else { return t.clone() };
    let is_open = |t: &Type| matches!(t, Type::Path { segments, .. } if is_family(&segments.join(".")));
    let is_seen = |p: &String| args.iter().any(|t| !is_open(t) && mentions(t, std::slice::from_ref(p)));
    let lost: Vec<String> = params.iter().filter(|p| !is_seen(p)).cloned().collect();
    let args = args.iter().map(|t| if is_open(t) && mentions(t, &lost) { Type::Infer } else { t.clone() });

    Type::Path { segments: segments.clone(), args: args.collect() }
}

/// The name of the type that an impl is for, unless Nozomi has none for it.
fn taken(of: &Having) -> Option<String> {
    let Having::Type(name, parts) = of else { return None };
    let parts = parts.iter().map(taken).collect::<Option<Vec<_>>>()?.join(", ");

    match name.as_str() {
        "Cow" => None,
        tuple if tuple.starts_with('(') => Some(format!("({parts})")),
        _ if parts.is_empty() => Some(name.clone()),
        _ => Some(format!("{name}<{parts}>")),
    }
}

/// A help line with both ways to write a method.
pub(super) fn as_in_rust([rust, here]: &[String; 2]) -> String {
    format!("in Rust it is `{rust}`, so write `{here}`")
}

/// Is this a trait of Rust's own library that a function asks for?
pub(super) fn is_of_std(asked: &str) -> bool {
    asked.strip_prefix(ASKED).is_some_and(|tr| tr.starts_with("Rust.std."))
}

/// See `AN_ERROR`.
fn is_any_error(asked: &str) -> bool {
    asked.strip_prefix(ASKED) == Some(AN_ERROR)
}

/// Is it Rust's `fmt::Write`, and not `io::Write`?
pub(super) fn is_for_text(asked: &str) -> bool {
    asked.strip_prefix(ASKED) == Some("Rust.std.fmt.Write")
}

/// Is this a number, a `bool` or a `char`?
fn is_scalar(name: &str) -> bool {
    INTS.contains(&name) || FLOATS.contains(&name) || matches!(name, "bool" | "char")
}
