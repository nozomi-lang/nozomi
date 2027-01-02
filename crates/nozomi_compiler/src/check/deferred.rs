//! Questions that wait until more types are known.

use super::module::values;
use super::rust_types::{is_for_text, is_of_std};
use super::unify::only_rust_boxes;
use super::*;
use crate::link::shared_names::methods_of_built_in;
use crate::rust_crates::{trait_of_box, trait_of_dyn, IMPLS, SAID};
use std::collections::BTreeSet;

/// The start of a help that is for each `try` with these two errors.
const ADD_VARIANT: &str = "add a variant `";

impl<'a> Checker<'a> {
    /// The types of the program with this field or method, if they are few and no other type has it.
    fn owners_of(&self, name: &str) -> Vec<String> {
        const BUILT_IN: [&str; 8] = ["String", "Vector", "Map", "Set", "Option", "Result", "i64", "f64"];
        let has_field = self.structs.iter().filter(|(_, s)| s.fields.iter().any(|f| f.0 == name)).map(|(of, _)| of);
        let has_method = self.methods.iter().filter(|(_, all)| all.iter().any(|m| m.0 == name)).map(|(of, _)| of);
        let owners: BTreeSet<&String> = has_field.chain(has_method).collect();
        let is_own = |of: &&String| {
            let is_library = self.structs.get(*of).is_some_and(|s| s.is_library);
            !is_library && !["Nozomi.", "Rust."].iter().any(|start| of.starts_with(start))
        };
        let is_built_in = BUILT_IN.iter().any(|of| methods_of_built_in(of).any(|m| m == name));

        if owners.len() > 2 || is_built_in || !owners.iter().all(is_own) {
            return Vec::new();
        }

        owners.into_iter().map(|of| crate::link::short_name(of).to_string()).collect()
    }

    /// Is this a method of a number? Then the only mistake is that the number has no type.
    /// In `best.max gap` it is that of the `gap`.
    fn number_has(&mut self, number: u32, name: &str, called: &Ty) -> bool {
        let is_whole = matches!(self.vars[number as usize].kind, Kind::Int | Kind::Num | Kind::Parsed);

        if !is_whole || !methods_of_built_in("i64").any(|m| m == name) {
            return false;
        }

        if let (Ty::Fn(given, _), "max" | "min" | "clamp") = (self.resolve(called), name) {
            let given = given.iter().map(|p| self.resolve(&p.ty));
            let whole = given.filter_map(|t| match t {
                Ty::Con(n, _) if INTS.contains(&n.as_str()) => Some(n),
                _ => None,
            });
            let whole: Vec<String> = whole.take(1).collect();
            self.could_become.entry(number).or_insert(whole);
        }

        true
    }

    pub(super) fn solve(&mut self, final_pass: bool) {
        loop {
            let mut progress = false;
            let pending = std::mem::take(&mut self.deferred);

            for d in pending {
                match self.try_deferred(d) {
                    None => progress = true,
                    Some(d) => self.deferred.push(d),
                }
            }

            if !progress {
                break;
            }
        }

        if !final_pass {
            return;
        }

        self.settle_logic();
        self.settle_keys();
        self.settle_made_of();

        // In `let far: Feet<f32> = Feet.from (Metres 2.5)`, the impl says what the number is.
        while self.settle_families(|name| name.starts_with(IMPLS)) {
            self.solve(false);
        }

        if self.is_eval {
            self.numbers_are_i64();
        }

        // A number with a point is an `f64`, if nothing says otherwise.
        let floats: Vec<(Ty, Span)> = self
            .deferred
            .iter()
            .filter_map(|d| match d {
                Deferred::Member { recv, span, .. } | Deferred::Impl { ty: recv, span, .. } => match self.resolve(recv)
                {
                    Ty::Var(v) if self.vars[v as usize].kind == Kind::Float => Some((recv.clone(), span.clone())),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        let mut open = Vec::new();

        for d in &self.deferred {
            if let Deferred::Family { args, span, .. } = d {
                let mut inside = Vec::new();
                args.iter().for_each(|t| self.free_vars(t, &mut inside));
                let floats = inside.into_iter().filter(|v| self.vars[*v as usize].kind == Kind::Float);
                open.extend(floats.map(|v| (Ty::Var(v), span.clone())));
            }
        }

        for (t, span) in floats.into_iter().chain(open) {
            self.expect(&con("f64"), &t, &span);
        }

        for (t, usual, span) in std::mem::take(&mut self.usual) {
            if self.has_open(&t) && self.could_be(&t, &usual) {
                self.expect(&usual, &t, &span);
            }
        }

        self.settle_bytes();
        self.settle_defaults();

        self.solve(false);

        // What one of them tells can be inside another: `(&Place, &u32)`.
        while self.settle_families(|_| true) {
            self.solve(false);
        }

        self.settle_borrowed();

        // Converts with an open target: the function's error type is the
        // error it passes on. A function that can fail with any error, as those of
        // `winnow`, fails with the error that is wanted.
        let pending = std::mem::take(&mut self.deferred);
        let mut rest = Vec::new();

        for d in pending {
            if let Deferred::Convert { from, to, span, .. } = &d {
                if [from, to].iter().any(|t| matches!(self.resolve(t), Ty::Var(_))) {
                    let (f, t, s) = (from.clone(), to.clone(), span.clone());
                    self.expect(&t, &f, &s);
                    continue;
                }
            }

            // Nothing says which `.Relaxed` it is: that of the program, if it has one.
            if let Deferred::Variant { name, ty, span, .. } = &d {
                if is_ordering(name) && matches!(self.resolve(ty), Ty::Var(_)) {
                    match self.enums_named_with(name).len() {
                        0 => self.expect(ty, &con("Ordering"), span),
                        1 => drop(self.variant_payload(name, ty, span)),
                        _ => {}
                    }
                }
            }

            rest.push(d);
        }

        self.deferred = rest;
        self.solve(false);
        self.settle_open_defaults();

        let mut seen_open = HashSet::new();
        let mut mistaken = Vec::new();
        self.mistaken.iter().for_each(|t| self.free_vars(t, &mut mistaken));

        for d in std::mem::take(&mut self.deferred) {
            // One error for each unknown type. What comes out of such a value has none of its own.
            if let Deferred::Member { recv: of, result, .. }
            | Deferred::Index { base: of, result, .. }
            | Deferred::Iter { coll: of, elem: result, .. } = &d
            {
                let of = self.resolve(of);
                let mut is_told = matches!(of, Ty::Error) || matches!(of, Ty::Var(v) if mistaken.contains(&v));
                let mut lost = Vec::new();
                self.free_vars(result, &mut lost);

                // A number has an error of its own, also where it is the result: `best = best.max gap`.
                match &of {
                    Ty::Var(v) if self.vars[*v as usize].kind != Kind::Any => {
                        if let Deferred::Member { name, .. } = &d {
                            if self.number_has(*v, name, result) {
                                is_told = true;
                                lost.retain(|other| other != v);
                            }
                        }
                    }
                    _ => self.give_up(&of),
                }

                lost.into_iter().for_each(|v| self.give_up(&Ty::Var(v)));

                if is_told {
                    continue;
                }
            }

            match d {
                Deferred::Member { name, span, .. } if self.is_behind_words(&name, &span) => {}
                Deferred::Member { name, span, .. } => {
                    let owners = self.owners_of(&name);
                    let e = self.error(
                        "annotation-needed",
                        &span,
                        format!("the type of this value isn't known here, so `.{name}` can't be looked up"),
                    );
                    e.label = Some("a method call or a field needs the receiver's type".into());
                    e.help = Some(match name.as_str() {
                        "into" => "`T.from x` makes a `T` of `x`: write the type that is needed for the `T`".into(),
                        _ => match &owners[..] {
                            [] => "annotate the binding or parameter this value comes from".into(),
                            [one] => format!("`{one}` has a `.{name}`: write the type, as in `(x: &{one})`"),
                            [one, ..] => {
                                let all: Vec<String> = owners.iter().map(|o| format!("`{o}`")).collect();
                                let all = all.join(" and ");
                                format!("{all} have a `.{name}`: write which type it is, as in `(x: &{one})`")
                            }
                        },
                    });
                }
                Deferred::Dyn { result, span, .. } => {
                    if matches!(self.resolve(&result), Ty::Var(_)) {
                        let e = self.error("annotation-needed", &span, "which trait is this a `dyn` of?");
                        e.help = Some("say it, as in `let shape: &dyn Shape = dyn &circle`".into());
                    }
                }
                Deferred::Index { span, .. } => {
                    self.error(
                        "annotation-needed",
                        &span,
                        "the type of this value isn't known here, so it can't be indexed",
                    );
                }
                Deferred::Iter { span, .. } => {
                    self.error(
                        "annotation-needed",
                        &span,
                        "the type of this value isn't known here, so it can't be looped over",
                    );
                }
                Deferred::Convert { from, to, span, .. } => {
                    let (f, t) = (self.show(&from), self.show(&to));
                    self.error("type-mismatch", &span, format!("`try` can't turn a `{f}` error into `{t}`"));
                }
                // Still unknown: this reports it.
                Deferred::Variant { name, ty, span, .. } | Deferred::RecordVariant { name, ty, span, .. } => {
                    drop(self.variant_payload(&name, &ty, &span))
                }
                Deferred::Spawn { child, span, .. } => self.expect(&unit(), &child, &span),
                // Still unknown: another error already covers the type.
                Deferred::Family { name, args, span, .. } if name.starts_with(IMPLS) => {
                    self.no_such_impl(&name, &args, &span);
                }
                Deferred::Family { name, args, is, span } => {
                    // One for all types that this value leaves open.
                    let is_told = self.errors.iter().any(|e| e.span.start == span.start);

                    // What a `dyn Handler<Out = u32>` has is in its own brackets.
                    let of = args.first().map(|t| self.resolve(t));
                    let is_object = matches!(of, Some(Ty::Con(n, _)) if n.contains(OBJECT));

                    if args.iter().any(|t| self.holds_error(t)) {
                        let _ = self.unify(&Ty::Error, &is, &span);
                        continue;
                    }
                    if is_told || is_object {
                        continue;
                    }

                    let name = name.rsplit('.').next().unwrap_or_default();

                    if args.iter().any(|t| self.has_open(t)) {
                        let message =
                            format!("the type of this isn't known: Rust's `{name}` depends on what is open in it");
                        self.error("annotation-needed", &span, message).help =
                            Some("annotate the binding or parameter this value comes from".into());
                    } else if let Some(of) = args.first().filter(|t| self.is_derived(t)) {
                        let of = self.show(of);
                        let message = format!("only a macro knows the `{name}` that a derive gives `{of}`");
                        self.error("unsupported", &span, message).help =
                            Some("what needs it can't be used from Nozomi".into());
                        let _ = self.unify(&Ty::Error, &is, &span);
                    } else {
                        let of = args.iter().map(|t| format!("`{}`", self.show(t))).collect::<Vec<_>>().join(", ");

                        match self.refused_part(&args[0], name) {
                            Some(why) => {
                                self.error("unsupported", &span, format!("this can't be used yet: {why}"));
                                let _ = self.unify(&Ty::Error, &is, &span);
                            }
                            None if name == "Output" && self.gives_future(&args[0]) => {
                                let message = "this needs a future, and gets a function that gives one";
                                self.error("type-mismatch", &span, message).help =
                                    Some("call it here, with all that it takes".into());
                            }
                            None => drop(self.error("missing-impl", &span, format!("Rust has no `{name}` for {of}"))),
                        }
                    }
                }
                Deferred::Impl { ty, tr, span, .. } if tr.starts_with(ASKED) && self.has_open(&ty) => {
                    let is_told = self.errors.iter().any(|e| e.span.start == span.start);
                    if !is_told && !self.holds_error(&ty) {
                        let as_unit = self.with_unit(&ty);
                        let empty_list_as_unit = matches!(
                            self.resolve(&ty),
                            Ty::Con(ref n, ref args) if n == "Vector" && matches!(args.first().map(|a| self.resolve(a)), Some(Ty::Var(_)))
                        ) && self.may_have(&unit(), &tr, &mut Vec::new());
                        let is_said = tr.starts_with(SAID);

                        if is_said || !self.may_have(&as_unit, &tr, &mut Vec::new()) && !empty_list_as_unit {
                            let mut open = Vec::new();
                            self.free_vars(&ty, &mut open);
                            // A number gets its type later, and a function without written
                            // types gets them from its calls.
                            let is_number = |v: u32| self.vars[v as usize].kind != Kind::Any;
                            open.retain(|v| !is_number(*v) && !self.left_to_calls.contains(v));
                            if open.into_iter().any(|v| seen_open.insert(v)) {
                                let short = crate::link::short_name(tr.trim_start_matches(SAID));
                                let message =
                                    format!("the type of this isn't known, and this Rust call needs `{short}`");
                                self.error("annotation-needed", &span, message).help = Some(
                                    match is_said {
                                        true => "say what it gives: `let pairs: Vector<(&u32, &u32)> = …`",
                                        false => {
                                            "give the binding or argument a type, as in `let out: Vector<u8> = []`"
                                        }
                                    }
                                    .into(),
                                );
                            }
                        }
                    }
                }
                Deferred::Impl { ty, tr, span, param: Some(_) } => {
                    if matches!(self.resolve(&ty), Ty::Var(_)) {
                        self.open_calls.push((span, tr));
                    }
                }
                // Rust gives a sum of numbers as any type that can add them up.
                Deferred::Item { of, name, result, span } if matches!(&*name, "asked Sum" | "asked Product") => {
                    let is_told = self.errors.iter().any(|e| e.span.start == span.start);

                    if !is_told && matches!(self.resolve(&of), Ty::Var(_)) && !self.holds_error(&result) {
                        let item = self.resolve(&result);
                        let like = if self.has_open(&item) { "u32".into() } else { self.show(&item) };
                        self.error("annotation-needed", &span, "the type of this result isn't known").help =
                            Some(format!("give it a name with a type, as in `let total: {like} = …`"));
                    }
                }
                Deferred::Impl { .. }
                | Deferred::Item { .. }
                | Deferred::Items { .. }
                | Deferred::Logic { .. }
                | Deferred::Scope { .. } => {}
                Deferred::Within { of, result, span, .. } => self.expect(&result, &of, &span),
            }
        }
    }

    /// The receiver of a method is known, and with it what the method gives: `await parts.next` is a
    /// `Bytes?` for a `BoxStream<Bytes>`. What comes after this can need it at once.
    pub(super) fn settle_new_families(&mut self, before: usize) {
        loop {
            let count = self.deferred.len();

            for d in self.deferred.split_off(before.min(count)) {
                let left = if matches!(d, Deferred::Family { .. }) { self.try_deferred(d) } else { Some(d) };
                self.deferred.extend(left);
            }

            // One of them can say what another one is for.
            if self.deferred.len() >= count {
                return;
            }
        }
    }

    /// `Xlsx<_>` is a `Reader<BufReader<File>>` only if the `_` is a `BufReader<File>`: a
    /// type can be told by the only impl that fits.
    ///
    /// Of `let place: Ref<Place> = (world.get one).unwrap` only the result is known: that is
    /// the `Ref` of `&Place`.
    fn settle_families(&mut self, is_meant: impl Fn(&str) -> bool) -> bool {
        let open = self.deferred.iter().filter_map(|d| match d {
            Deferred::Family { name, args, is, span } if is_meant(name) => {
                Some((name.clone(), args.clone(), is.clone(), span.clone()))
            }
            _ => None,
        });
        let mut is_new = false;

        for (name, args, is, span) in open.collect::<Vec<_>>() {
            let only = match args.first().map(|t| self.resolve(t)) {
                None => continue,
                Some(Ty::Var(_)) => self.only_family_of(&name, &is),
                Some(_) => self.only_family(&name, &args).map(|takes| (takes, HashMap::new())),
            };
            let Some((takes, known)) = only else { continue };
            let before = self.known_in(&args);
            let mut params = Vec::new();
            takes.iter().for_each(|t| self.free_params(t, &mut params));
            let mut fresh: HashMap<u32, Ty> = params.into_iter().map(|p| (p, self.fresh(Kind::Any, &span))).collect();
            fresh.extend(known);

            for (takes, given) in takes.iter().zip(&args) {
                let takes = self.subst_params(takes, &fresh);
                let _ = self.unify(&takes, given, &span);
            }

            is_new |= self.known_in(&args) != before;
        }

        is_new
    }
    /// What is known of these types, and how many others are still open in them.
    fn known_in(&self, types: &[Ty]) -> (Vec<String>, usize) {
        let mut open = Vec::new();
        types.iter().for_each(|t| self.free_vars(t, &mut open));
        (types.iter().map(|t| self.show(t)).collect(), open.len())
    }

    /// Rust has no `MadeFrom<Metres<f64>>` for a `Feet<f32>`, but one for a `Feet<f64>`.
    fn no_such_impl(&mut self, name: &str, args: &[Ty], span: &Span) {
        let [of, given] = args else { return };
        let is_told = self.errors.iter().any(|e| e.span.start == span.start);

        if is_told || self.has_open(of) || self.has_open(given) || args.iter().any(|t| self.holds_error(t)) {
            return;
        }

        let Ty::Con(head, parts) = self.resolve(of) else { return };
        let open = Ty::Con(head, parts.iter().map(|_| self.fresh(Kind::Any, span)).collect());
        let Some(takes) = self.only_family(name, &[open, given.clone()]) else { return };
        let mut params = Vec::new();
        takes.iter().for_each(|t| self.free_params(t, &mut params));
        let known = params.into_iter().map(|p| (p, self.fresh(Kind::Any, span))).collect();
        let [is, takes] = [&takes[0], &takes[1]].map(|t| self.subst_params(t, &known));

        if self.unify(&takes, given, span).is_err() {
            return;
        }

        let short = name.rsplit('.').next().unwrap_or_default();
        let [of, given, is] = [of, given, &is].map(|t| self.show(t));
        let message = format!("`{of}` doesn't implement `{short}<{given}>`, which this Rust function needs");
        self.error("missing-impl", span, message).help = Some(format!("it is there for `{is}`"));
    }

    /// Of all lists, Rust writes only to one of bytes: the `Vector.new` in
    /// `ZlibEncoder.new Vector.new …` is a `Vector<u8>`.
    fn settle_bytes(&mut self) {
        let lists = self.deferred.iter().filter_map(|d| match d {
            Deferred::Impl { ty, tr, span, .. } => {
                let is_for_bytes =
                    is_of_std(tr) && !is_for_text(tr) && matches!(crate::link::short_name(tr), "Read" | "Write");
                is_for_bytes.then(|| (ty.clone(), span.clone()))
            }
            _ => None,
        });

        for (list, span) in lists.collect::<Vec<_>>() {
            let Ty::Con(name, items) = self.resolve(&list) else { continue };

            if name == "Vector" && self.has_open(&items[0]) {
                self.expect(&con("u8"), &items[0], &span);
            }
        }
    }

    /// If a crate makes its `Color` only of a `(u8, u8, u8)`, the numbers in
    /// `text.color (0, 255, 136)` are of that type.
    fn settle_made_of(&mut self) {
        let given = self.deferred.iter().filter_map(|d| match d {
            Deferred::Impl { ty, tr, span, .. } if tr.contains(".Into<") && self.has_open(ty) => {
                let all = self.rust_traits?.get(tr)?;
                Some((all.iter().filter_map(|of| self.numbers_for(ty, of)).collect::<Vec<_>>(), span.clone()))
            }
            _ => None,
        });

        for (fits, span) in given.collect::<Vec<_>>() {
            let is_only = fits.iter().all(|other| *other == fits[0]);

            for (number, name) in fits.into_iter().flatten() {
                match is_only {
                    true => self.expect(&con(&name), &Ty::Var(number), &span),
                    false => self.could_become.entry(number).or_default().push(name),
                }
            }
        }
    }

    /// The types of the open numbers in `t`, if it is one of these. `None` if it can't be one.
    fn numbers_for(&self, t: &Ty, of: &Having) -> Option<Vec<(u32, String)>> {
        let Having::Type(name, needs) = of else { return Some(Vec::new()) };

        let parts = match self.resolve(t) {
            // The items of `[]` can be anything.
            Ty::Var(v) if self.vars[v as usize].kind == Kind::Any => return Some(Vec::new()),
            Ty::Var(v) => {
                let is_it = needs.is_empty() && self.kind_accepts(self.vars[v as usize].kind, &con(name));
                return is_it.then(|| vec![(v, name.clone())]);
            }
            Ty::Tuple(parts) if *name == format!("({})", parts.len()) => parts,
            Ty::Con(n, parts) if n == *name && parts.len() == needs.len() => parts,
            _ => return None,
        };

        let numbers = parts.iter().zip(needs).map(|(t, of)| self.numbers_for(t, of));
        Some(numbers.collect::<Option<Vec<_>>>()?.concat())
    }

    /// Nothing says whether these are of a `&T` or of a `&mut T`.
    fn settle_borrowed(&mut self) {
        for d in std::mem::take(&mut self.deferred) {
            if let Deferred::Family { name, args, is, span } = &d {
                if let Some(found) = self.family(name, args, None, span) {
                    self.expect(&found, is, span);
                    continue;
                }
            }

            self.deferred.push(d);
        }

        self.solve(false);
    }

    /// `f` is `xs.zip` or `xs.extend`, and `at` is where it gets its items.
    pub(super) fn items_given(&mut self, f: &Span, at: &Span) {
        for d in &mut self.deferred {
            if let Deferred::Items { span, .. } = d {
                if span == f {
                    *span = at.clone();
                }
            }
        }

        self.settle_items(false);
    }

    /// The same for each argument of a Rust function that can be an iterator. `params` are
    /// the types of its parameters.
    pub(super) fn walks_given(&mut self, params: &[(Ty, Span)]) {
        let mut is_there = false;

        for d in &mut self.deferred {
            match d {
                Deferred::Items { given, is_for_rust: true, span, .. } => {
                    if let Some((_, at)) = params.iter().find(|(t, _)| t == given) {
                        *span = at.clone();
                        is_there = true;
                    }
                }
                // The `start: G::NodeId` of a `G: Graph`.
                Deferred::Family { is: Ty::Var(v), .. } => {
                    let given = params.iter().find(|(t, _)| *t == Ty::Var(*v));
                    self.families_given.extend(given.map(|(_, at)| (*v, at.clone())));
                }
                _ => {}
            }
        }

        if is_there {
            self.settle_items(false);
        }
    }

    fn expect_items(&mut self, wanted: &Ty, items: &Ty, is_for_rust: bool, span: &Span) {
        let errors = self.errors.len();
        self.expect(wanted, items, span);

        if is_for_rust && self.errors.len() > errors {
            let (wanted, items) = (self.show(wanted), self.show(items));
            let e = &mut self.errors[errors];
            e.message = format!("Rust takes items of type `{wanted}` here, and these are of type `{items}`");
            e.label = None;
        }
    }

    /// Settle what `xs.zip` and `xs.extend` take. At the end of a function
    /// that doesn't say it, that is a Vector.
    pub(super) fn settle_items(&mut self, is_end: bool) {
        for d in std::mem::take(&mut self.deferred) {
            let is_items = matches!(d, Deferred::Items { .. });

            match if is_items { self.try_deferred(d) } else { Some(d) } {
                Some(Deferred::Items { given, elem, span, .. }) if is_end => {
                    self.expect(&Ty::Con("Vector".into(), vec![elem]), &given, &span);
                }
                left => self.deferred.extend(left),
            }
        }
    }

    /// Makes an `i64` of each whole number that nothing says the type of. One with a method
    /// comes first: in `3.pow 4`, that tells what the 4 is.
    fn numbers_are_i64(&mut self) {
        let receiver = |d: &Deferred| if let Deferred::Member { recv, .. } = d { Some(recv.clone()) } else { None };

        while let Some(t) = self.deferred.iter().filter_map(receiver).find(|t| self.is_open_number(t)) {
            self.took_i64 = true;
            self.expect(&con("i64"), &t, &NOWHERE);
            self.solve(false);
        }

        for v in 0..self.vars.len() as u32 {
            if self.is_open_number(&Ty::Var(v)) {
                self.took_i64 = true;
                self.expect(&con("i64"), &Ty::Var(v), &NOWHERE);
            }
        }

        self.solve(false);
    }

    fn is_open_number(&self, t: &Ty) -> bool {
        matches!(self.resolve(t), Ty::Var(v) if matches!(self.vars[v as usize].kind, Kind::Int | Kind::Num | Kind::Parsed))
    }

    /// Nothing says what the `S` of a `Router<S = ()>` is, and Rust asks something of it.
    fn settle_defaults(&mut self) {
        let asked = self.deferred.iter().filter_map(|d| match d {
            // The impls can still say it.
            Deferred::Family { name, .. } if name.starts_with(IMPLS) => None,
            Deferred::Family { args, span, .. } => Some((args.clone(), span.clone())),
            _ => None,
        });
        let asked: Vec<(Vec<Ty>, Span)> = asked.collect();
        let mut open = Vec::new();

        for (args, span) in asked {
            args.iter().for_each(|t| self.find_defaults(t, &span, &mut open));
        }

        open.iter().for_each(|(usual, t, span)| self.expect(usual, t, span));
    }

    /// Nothing at all says what the `T` of a `Metres<T = f32>` is, so it is an `f32`.
    fn settle_open_defaults(&mut self) {
        if self.shapes.is_none_or(|all| all.is_empty()) {
            return;
        }

        let all: Vec<Ty> = self.expr_types.values().cloned().collect();
        let mut open = Vec::new();
        all.iter().for_each(|t| self.find_defaults(t, &NOWHERE, &mut open));

        let mut open: Vec<(u32, Ty)> = open
            .into_iter()
            .filter_map(|(usual, t, _)| match self.resolve(&t) {
                Ty::Var(v) if self.vars[v as usize].kind == Kind::Any => Some((v, usual)),
                _ => None,
            })
            .filter(|(v, _)| !self.left_to_calls.contains(v))
            .collect();
        open.sort_by_key(|(v, usual)| (*v, self.show(usual)));
        open.dedup_by_key(|(v, _)| *v);
        open.iter().for_each(|(v, usual)| self.expect(usual, &Ty::Var(*v), &NOWHERE));
        self.solve(false);
    }

    /// The open parameters in `t` that have a default in Rust, after what it is.
    fn find_defaults(&mut self, t: &Ty, span: &Span, open: &mut Vec<(Ty, Ty, Span)>) {
        let parts = match self.resolve(t) {
            Ty::Con(name, args) => {
                for (i, t) in args.iter().enumerate() {
                    let default = self.is_open(t).then(|| self.default_of(&name, &args[..i], span)).flatten();
                    open.extend(default.map(|usual| (usual, t.clone(), span.clone())));
                }

                args
            }
            Ty::Tuple(parts) => parts,
            _ => return,
        };

        parts.iter().for_each(|t| self.find_defaults(t, span, open));
    }

    /// An `&&` or `||` between values that nothing says the type of is one
    /// between `bool`s.
    pub(super) fn settle_logic(&mut self) {
        let (logic, others) =
            std::mem::take(&mut self.deferred).into_iter().partition(|d| matches!(d, Deferred::Logic { .. }));
        self.deferred = others;

        for d in logic {
            if let Some(Deferred::Logic { sides, span }) = self.try_deferred(d) {
                self.expect(&con("bool"), &sides, &span);
            }
        }

        self.solve(false);
    }

    /// `seen.contains 1`: a number that nothing else says the type of has that of the keys.
    fn settle_keys(&mut self) {
        let is_number = |t: &Ty| match self.resolve(t) {
            Ty::Var(v) => matches!(self.vars[v as usize].kind, Kind::Int | Kind::Float | Kind::Num),
            _ => false,
        };
        let mut found = Vec::new();

        for d in &self.deferred {
            let Deferred::Item { of, name, result, span } = d else { continue };
            let is_key = name.starts_with(ASKED) && name.ends_with(" Borrow");

            if is_key && is_number(result) && !self.has_open(of) && self.could_be(result, of) {
                found.push((of.clone(), result.clone(), span.clone()));
            }
        }

        for (of, key, span) in found {
            self.expect(&of, &key, &span);
        }

        self.solve(false);
    }

    /// The numbers in a list or a tuple that nothing else says the type of are `only`.
    fn numbers_inside(&mut self, t: &Ty, only: &Ty, span: &Span) {
        let (Ty::Tuple(parts) | Ty::Con(_, parts)) = t else { return };

        for part in parts {
            match self.resolve(part) {
                Ty::Var(v) if self.vars[v as usize].kind != Kind::Any => self.expect(only, part, span),
                part => self.numbers_inside(&part, only, span),
            }
        }
    }

    /// Is it an `async` function that nobody called yet?
    fn gives_future(&self, t: &Ty) -> bool {
        matches!(self.resolve(t), Ty::Fn(_, gives) if matches!(self.resolve(&gives), Ty::Con(n, _) if n == ASYNC))
    }

    /// A future that a function gets gives another type than the function asks for.
    fn gives_another(&mut self, needed: &Ty, found: &Ty, span: &Span) {
        let [needed, found] = [needed, found].map(|t| self.show(t));
        let message = format!("this needs a future that gives `{needed}`, and gets one that gives `{found}`");
        let e = self.error("type-mismatch", span, message);
        e.help = Some(format!("give it an `async` function that awaits yours and then gives `{needed}`"));
    }

    /// Is this `fun order -> order.item.clone ()`, where the name alone calls the method, and it
    /// wasn't known yet what that is? Says so if it is.
    fn was_called_already(&mut self, result: &Ty, given: &Ty, member: &Span) -> bool {
        let Ty::Fn(_, gives) = self.resolve(result) else { return false };

        if matches!(self.resolve(given), Ty::Fn(..) | Ty::Var(_) | Ty::Error) {
            return false;
        }

        let call = self.late_calls.iter().find(|call| call.0 == *result);
        let Some([(None, unit, at)]) = call.map(|call| &call.1[..]) else { return false };
        let (unit, at) = (unit.clone(), at.clone());

        if !matches!(self.resolve(&unit), Ty::Tuple(all) if all.is_empty()) {
            return false;
        }

        self.needless_unit(given, member.end..at.end, &(member.start..at.end));
        self.expect(&gives, given, member);
        true
    }

    /// Try to settle one deferred constraint; give it back if its type is
    /// still unknown.
    pub(super) fn try_deferred(&mut self, d: Deferred) -> Option<Deferred> {
        match d {
            Deferred::Variant { name, ty, payload, span } => {
                if matches!(self.resolve(&ty), Ty::Var(_)) {
                    return Some(Deferred::Variant { name, ty, payload, span });
                }

                let is_order = matches!(self.resolve(&ty), Ty::Con(n, _) if n == "Ordering");

                if is_order && is_ordering(&name) && payload.is_empty() {
                    return None;
                }

                if let Some((found, _)) = self.variant_payload(&name, &ty, &span) {
                    if found.len() == payload.len() {
                        for (a, b) in found.iter().zip(&payload) {
                            self.expect(a, b, &span);
                        }
                    } else {
                        self.error(
                            "type-mismatch",
                            &span,
                            format!("`.{name}` holds {}, but {} were given", values(found.len()), payload.len()),
                        );
                    }
                }

                None
            }
            Deferred::RecordVariant { name, ty, fields, span } => {
                if matches!(self.resolve(&ty), Ty::Var(_)) {
                    return Some(Deferred::RecordVariant { name, ty, fields, span });
                }

                self.record_variant(&name, &ty, &fields, &span);
                None
            }
            Deferred::Member { recv, name, result, span, trusted } => {
                if matches!(self.resolve(&recv), Ty::Var(_)) {
                    return Some(Deferred::Member { recv, name, result, span, trusted });
                }

                let outer = std::mem::replace(&mut self.trusted, trusted);
                let mut t = self.member(&recv, &name, &span);
                self.trusted = outer;

                if let Ty::Fn(params, _) = self.resolve(&result) {
                    let given: Vec<_> = params.into_iter().map(|p| (p.label, p.ty, span.clone())).collect();
                    t = self.fit_char(&span, t, &given);
                }

                // A call of it was checked without knowing what it takes.
                if let Ty::Fn(params, _) = self.resolve(&t) {
                    let calls = std::mem::take(&mut self.late_calls);
                    let (its, others): (Vec<_>, Vec<_>) = calls.into_iter().partition(|c| c.0 == result);
                    self.late_calls = others;
                    let before = self.errors.len();

                    for (_, args) in its {
                        self.label_order(&params, &args);
                        let is_plain = args.len() == params.len() && args.iter().all(|a| a.0.is_none());

                        for (param, (_, given, at)) in params.iter().zip(&args).filter(|_| is_plain) {
                            if !self.could_be(&param.ty, given) {
                                self.expect(&param.ty, given, at);
                            }
                        }

                        for (label, _, at) in &args {
                            if label.is_some() && !params.iter().any(|p| p.label == *label) {
                                let label = label.as_deref().unwrap_or_default();
                                self.error("type-mismatch", at, format!("there is no parameter `~{label}`"));
                            }
                        }
                    }

                    // The call didn't have this shape: one mistake, one message.
                    if self.errors.len() > before {
                        t = Ty::Error;
                    }
                }

                if self.was_called_already(&result, &t, &span) {
                    return None;
                }

                self.expect(&result, &t, &span);
                None
            }
            Deferred::Dyn { value, result, span } => {
                let of = match self.resolve(&result) {
                    Ty::Var(_) => return Some(Deferred::Dyn { value, result, span }),
                    Ty::Con(of, _) if is_dyn(&of) => of,
                    Ty::Con(of, _) if trait_of_dyn(&of).is_some() => {
                        if let Ty::Var(_) = self.resolve(&value) {
                            return Some(Deferred::Dyn { value, result, span });
                        }

                        self.check_rust_dyn(&value, &of, &span);
                        return None;
                    }
                    Ty::Error => return None,
                    of => {
                        let boxed = if let Ty::Con(of, _) = &of { trait_of_box(of) } else { None };
                        let (message, help) = match boxed {
                            Some(tr) => (
                                format!("expected a `Box` with a `{}`, found a borrow", self.show(&result)),
                                only_rust_boxes(&tr),
                            ),
                            None => (format!("a `dyn` can't be a `{}`", self.show(&result)), "remove the `dyn`".into()),
                        };
                        self.error("type-mismatch", &span, message).help = Some(help);
                        return None;
                    }
                };

                let tr = of.trim_start_matches(&dyn_type("")).to_string();
                let is_same = matches!(self.resolve(&value), Ty::Con(n, _) if n == of);

                match self.implements(&value, &tr) {
                    None => return Some(Deferred::Dyn { value, result, span }),
                    Some(false) if !is_same => self.impl_error(&value, &tr, &span, None),
                    _ => {}
                }

                None
            }
            Deferred::Within { of, result, is_of_crate, span } => {
                let is_known = match self.resolve(&of) {
                    Ty::Var(_) => false,
                    Ty::Con(n, args) if n == "Result" => !matches!(self.resolve(&args[1]), Ty::Var(_)),
                    _ => true,
                };

                if !is_known {
                    return Some(Deferred::Within { of, result, is_of_crate, span });
                }

                let is_foreign = match self.resolve(&of) {
                    Ty::Con(n, args) if n == "Result" => {
                        matches!(self.resolve(&args[1]), Ty::Con(n, _) if n.starts_with("Rust."))
                    }
                    _ => false,
                };
                let gives = if is_foreign || is_of_crate && !self.has_place_for_stopped(&of, &span) {
                    if matches!(&self.resolve(&of), Ty::Con(n, _) if n == "Result") {
                        self.twice.push((span.clone(), of.clone()));
                    }

                    Ty::Con("Result".into(), vec![of, con(STOPPED)])
                } else {
                    of
                };
                self.expect(&result, &gives, &span);
                None
            }
            Deferred::Spawn { child, error, span } => {
                match self.resolve(&child) {
                    Ty::Var(_) => return Some(Deferred::Spawn { child, error, span }),
                    Ty::Con(n, of) if n == "Result" => {
                        self.expect(&unit(), &of[0], &span);
                        self.expect(&error, &of[1], &span);
                    }
                    t if t == unit() || t == Ty::Error => {}
                    t => {
                        let message = format!("this task gives a `{}` that nothing uses", self.show(&t));
                        self.error("unused-result", &span, message).help =
                            Some("a task gives `()` or a `Result<(), …>`; `join` has the results of several".into());
                    }
                }

                None
            }
            Deferred::Scope { result, error, span } => {
                match self.resolve(&result) {
                    Ty::Var(_) => return Some(Deferred::Scope { result, error, span }),
                    Ty::Con(n, of) if n == "Result" => self.expect(&of[1], &error, &span),
                    _ => self.calm_scopes.push((error, span)),
                }

                None
            }
            Deferred::Family { name, args, is, span } => {
                let Some(found) = self.family(&name, &args, Some(&is), &span) else {
                    return Some(Deferred::Family { name, args, is, span });
                };

                // A value without the trait has no such type either.
                if self.errors.iter().any(|e| e.span == span) {
                    let _ = self.unify(&found, &is, &span);
                } else if !self.is_future(&args[0]) {
                    let given = if let Ty::Var(v) = &is { self.families_given.get(v).cloned() } else { None };
                    self.expect(&found, &is, &given.unwrap_or(span));
                } else if let Err((needed, found)) = self.unify(&is, &found, &span) {
                    self.gives_another(&needed, &found, &span);
                }

                None
            }
            // A `Router` for one with a `State` has that state too. Any other type is made into it.
            Deferred::Item { of, name, result, span } if name.starts_with(ASKED) && name.ends_with(" Into") => {
                match (self.resolve(&of), self.resolve(&result)) {
                    (Ty::Var(_), _) => return Some(Deferred::Item { of, name, result, span }),
                    (Ty::Con(n, _), Ty::Con(m, _)) if n == m => self.expect(&result, &of, &span),
                    _ => {}
                }

                None
            }
            // `P: Parser<I, O>`, where the `P` is an `impl Parser<A, B>` or a function.
            Deferred::Item { of, name, result, span } if name.starts_with(LIKE) => {
                let Ty::Tuple(all) = self.resolve(&result) else { return None };
                let [asked, function, text] = &all[..] else { return None };

                if let (Ty::Tuple(parts), Some(tr)) = (self.resolve(&of), name[LIKE.len()..].strip_prefix(PARTS)) {
                    for of in parts {
                        let (name, result, span) = (format!("{LIKE}{tr}"), result.clone(), span.clone());
                        self.deferred.push(Deferred::Item { of, name, result, span });
                    }

                    return None;
                }

                match (self.resolve(&of), self.resolve(asked)) {
                    (Ty::Var(_), _) => return Some(Deferred::Item { of, name, result, span }),
                    (t @ Ty::Fn(..), _) => self.expect(function, &t, &span),
                    (Ty::Con(n, _), Ty::Tuple(asked)) if n == "String" => {
                        if let Ty::Tuple(has) = self.resolve(text) {
                            asked.iter().zip(&has).for_each(|(asked, has)| self.expect(asked, has, &span));
                        }
                    }
                    (Ty::Con(n, has), Ty::Tuple(asked))
                        if trait_of_object(&n).as_deref() == name.strip_prefix(LIKE) =>
                    {
                        asked.iter().zip(&has).for_each(|(asked, has)| self.expect(asked, has, &span));
                    }
                    _ => {}
                }

                None
            }
            Deferred::Item { of, name, result, span } if name.starts_with(ASKED) => {
                let key = self.resolve(&result);

                // `seen.contains None`: a key is looked up by its own type.
                if name.ends_with(" Borrow")
                    && !self.has_open(&key)
                    && self.is_our_own(&key)
                    && self.could_be(&key, &of)
                {
                    self.expect(&key, &of, &span);
                }

                if self.has_open(&of) || self.has_open(&result) {
                    return Some(Deferred::Item { of, name, result, span });
                }

                self.rust_relation(&of, name.trim_start_matches(ASKED), &result, &span);
                None
            }
            Deferred::Item { of, name, result, span } => match self.resolve(&of) {
                Ty::Var(_) => Some(Deferred::Item { of, name, result, span }),
                of => {
                    let t = self.item_of(&of, &name, &span);

                    if let Err((needed, found)) = self.unify(&result, &t, &span) {
                        if self.is_future(&of) {
                            self.gives_another(&needed, &found, &span);
                        } else {
                            let [needed, found, of] = [&needed, &found, &of].map(|t| self.show(t));
                            let message =
                                format!("the `{name}` of `{of}` is `{found}`, but it must be `{needed}` here");
                            self.error("type-mismatch", &span, message);
                        }
                    }

                    None
                }
            },
            Deferred::Index { base, idx, result, span } => match self.resolve(&base) {
                Ty::Var(_) => Some(Deferred::Index { base, idx, result, span }),
                b => {
                    let t = self.index_type(&b, &idx, &span);
                    self.expect(&result, &t, &span);
                    None
                }
            },
            Deferred::Iter { coll, elem, is_moved, span } => match self.resolve(&coll) {
                Ty::Var(_) => Some(Deferred::Iter { coll, elem, is_moved, span }),
                c => {
                    let t = match &c {
                        Ty::Con(n, _) if is_moved && self.has_method(n, MOVED_ITEM) => {
                            self.library_member(&c, MOVED_ITEM, &span)
                        }
                        c => self.elem_type(c, &span),
                    };
                    self.item_is(&elem, &t, &span);
                    None
                }
            },
            Deferred::Logic { sides, span } => {
                match self.resolve(&sides) {
                    Ty::Var(_) => return Some(Deferred::Logic { sides, span }),
                    t if is_int(&t) => {}
                    _ => self.expect(&con("bool"), &sides, &span),
                }

                None
            }
            Deferred::Items { given, elem, is_for_rust, span } => {
                let found = self.resolve(&given);
                let only_has_iter = |t: &Ty| matches!(t, Ty::Con(n, _) if n != "Range" && !self.has_method(n, "next"));

                match &found {
                    Ty::Var(_) => return Some(Deferred::Items { given, elem, is_for_rust, span }),
                    t if self.has_items(t) && !(is_for_rust && only_has_iter(t)) => {
                        let items = self.elem_type(t, &span);
                        self.expect_items(&elem, &items, is_for_rust, &span);
                    }
                    _ => self.expect(&Ty::Con("Vector".into(), vec![elem]), &found, &span),
                }

                None
            }
            Deferred::Impl { ty, tr, span, param } if self.shapes.is_some_and(|s| s.contains_key(&tr)) => {
                match self.resolve(&ty) {
                    Ty::Var(v) if tr.starts_with("integer ") && self.vars[v as usize].kind != Kind::Any => {
                        let shape = self.shapes.and_then(|s| s.get(&tr)).expect("checked just now");
                        let only = self.conv_type(shape, &HashMap::new(), &span);
                        self.expect(&only, &ty, &span);
                    }
                    Ty::Var(_) => return Some(Deferred::Impl { ty, tr, span, param }),
                    t @ Ty::Fn(..) => {
                        let shape = self.shapes.and_then(|s| s.get(&tr)).expect("checked just now");
                        let shape = self.conv_type(shape, &HashMap::new(), &span);
                        self.expect(&shape, &t, &span);
                    }
                    Ty::Con(name, of) if name == "Option" && tr.starts_with("option ") => {
                        // The type of a `None`, or of the number in a `Some 2`.
                        if matches!(self.resolve(&of[0]), Ty::Var(_)) {
                            let shape = self.shapes.and_then(|s| s.get(&tr)).expect("checked just now");
                            let only = self.conv_type(shape, &HashMap::new(), &span);
                            self.expect(&only, &of[0], &span);
                        }
                    }
                    t if tr.starts_with("integers ") => {
                        let shape = self.shapes.and_then(|s| s.get(&tr)).expect("checked just now");
                        let only = self.conv_type(shape, &HashMap::new(), &span);
                        self.numbers_inside(&t, &only, &span);
                    }
                    _ => {}
                }

                None
            }
            Deferred::Impl { ty, tr, span, param } if tr.starts_with(ASKED) => {
                if self.has_open(&ty) {
                    return Some(Deferred::Impl { ty, tr, span, param });
                }

                if !self.may_have(&ty, &tr, &mut Vec::new()) {
                    self.no_rust_trait(&ty, &tr, &span);
                }

                None
            }
            Deferred::Impl { ty, tr, span, param } => match self.implements(&ty, &tr) {
                None => Some(Deferred::Impl { ty, tr, span, param }),
                Some(true) => {
                    self.note_impl(&ty, if tr == EQUALS { "Eq" } else { &tr }, &span);
                    None
                }
                Some(false) => {
                    self.impl_error(&ty, &tr, &span, param);
                    None
                }
            },
            Deferred::Convert { from, to, good, is_written, span } => {
                let (f, t) = (self.resolve(&from), self.resolve(&to));

                if matches!(t, Ty::Var(_)) || matches!(f, Ty::Var(_)) {
                    return Some(Deferred::Convert { from, to, good, is_written, span });
                }

                if self.unify(&t, &f, &span).is_ok() {
                    return None;
                }

                if t == con("Error") {
                    if let Some(name) = self.without_display(&f).filter(|_| self.tries_in_main.contains(&span)) {
                        self.plain_errors.insert(span, name);
                    }

                    return None;
                }

                if let Ty::Con(en, args) = &t {
                    if let Some(info) = self.enums.get(en) {
                        let params = info.params.clone();
                        let froms: Vec<(String, Type)> = info
                            .variants
                            .iter()
                            .filter(|v| v.from && v.payload.len() == 1)
                            .map(|v| (v.name.clone(), v.payload[0].clone()))
                            .collect();
                        let map: HashMap<String, Ty> = params.into_iter().zip(args.iter().cloned()).collect();

                        for (variant, p) in froms {
                            let pt = self.conv_type(&p, &map, &span);

                            if self.unify(&pt, &f, &span).is_ok() {
                                self.wrapped_errors.insert(span, (en.clone(), variant));
                                return None;
                            }
                        }
                    }
                }

                if self.makes_error(&f, &t, is_written, &span) {
                    return None;
                }

                let is_library = match &t {
                    Ty::Con(en, _) => match self.enums.get(en) {
                        Some(info) => info.at == 0 || self.library.iter().any(|r| r.contains(&info.at)),
                        None => true,
                    },
                    _ => true,
                };
                let is_of_crate = self.is_rust(&t);
                let is_of_package = matches!(&t, Ty::Con(n, _) if self.is_declared_in(n, self.other_packages));
                let (fs, ts) = (self.show(&f), self.show(&t));
                let good = match self.resolve(&good) {
                    Ty::Var(_) | Ty::Error => "…".into(),
                    good => self.show(&good),
                };
                let help = self.takes_any_error(&t).then(|| self.help_for_any_error(&f, &t, is_written));
                let (variant, at) = self.variant_for(&t, &fs);
                let e = self.error("type-mismatch", &span, format!("`try` can't turn a `{fs}` error into `{ts}`"));
                e.help = Some(if let Some(help) = help {
                    help
                } else if is_of_crate {
                    "`try` uses the `impl From` that a crate has for two of its errors, and there is none for these. \
                     Make the error with `.map_err`, or return a `Result<…, Error>`, which takes any error"
                        .into()
                } else if is_library {
                    format!(
                        "write `: Result<{good}, Error>` on the function so `try` can take errors of different types"
                    )
                } else if is_of_package {
                    format!(
                        "`{ts}` belongs to another package: return an enum of your own, with a variant \
                         `| Name {ts} from` and a variant `| Name {fs} from`"
                    )
                } else {
                    e.fix = at.and_then(|at| crate::fix::add_variant(&format!("{variant} {fs} from"), at));
                    format!("{ADD_VARIANT}| {variant} {fs} from` to `{ts}`, or name one here: `try … else .Variant`")
                });
                None
            }
        }
    }

    /// A name for the variant that holds an `of`, such as `Store` for a `StoreError`, and where the
    /// enum is.
    fn variant_for(&self, t: &Ty, of: &str) -> (String, Option<usize>) {
        let Ty::Con(name, _) = t else { return ("Name".into(), None) };
        let Some(info) = self.enums.get(name) else { return ("Name".into(), None) };
        let path = of.split('<').next().unwrap_or(of);
        let mut words = path.rsplit('.').map(|word| word.strip_suffix("Error").unwrap_or(word));
        let word = words.find(|word| !word.is_empty()).unwrap_or("Name");
        let mut variant = word.to_string();
        variant[..1].make_ascii_uppercase();

        if info.variants.iter().any(|v| v.name == variant) {
            variant += "Error";
        }

        let is_free = info.variants.iter().all(|v| v.name != variant);
        (variant, Some(info.at).filter(|_| is_free))
    }

    /// One variant is enough for each `try` with the same two errors.
    pub(super) fn join_missing_variants(&mut self) {
        let is_one = |e: &CheckError| e.help.as_ref().is_some_and(|help| help.starts_with(ADD_VARIANT));
        let mut places: HashMap<String, Vec<usize>> = HashMap::new();

        for e in self.errors.iter().filter(|e| is_one(e)) {
            places.entry(e.message.clone()).or_default().push(e.span.start);
        }

        places.values_mut().for_each(|all| all.sort());
        self.errors.retain(|e| !is_one(e) || places[&e.message][0] == e.span.start);

        for e in self.errors.iter_mut().filter(|e| is_one(e)) {
            e.count_others(places[&e.message].len() - 1);
        }
    }
}
