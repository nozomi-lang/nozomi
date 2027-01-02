//! What can be said about declarations before any type is known: nothing is
//! declared twice, and the methods of an `impl` are those of its trait.

use super::rust_types::as_in_rust;
use super::*;

/// The language's own traits that a program implements by hand, with the
/// method each needs: `impl Drop for File` with `let drop &mut self = …`.
const BY_HAND: [(&str, &str, Receiver, &str); 3] = [
    ("Clone", "clone", Receiver::Ref, "Self"),
    ("Display", "fmt", Receiver::Ref, "String"),
    ("Drop", "drop", Receiver::RefMut, "()"),
];

/// Those that a program can only derive.
const DERIVED: [&str; 3] = ["Copy", "Debug", "Hash"];

/// The language's traits that an `impl` can name.
pub fn traits_by_hand() -> impl Iterator<Item = &'static str> {
    STD_TRAITS.iter().copied().filter(|tr| !DERIVED.contains(tr))
}

/// The language's traits that work as a program's own do.
fn language_traits() -> &'static [Stmt] {
    static TRAITS: std::sync::OnceLock<Vec<Stmt>> = std::sync::OnceLock::new();
    TRAITS.get_or_init(|| {
        let text = "trait Iterator\n  type Item\n  val next : &mut self -> Self.Item?\n\
                    trait Eq\n  val eq : &self -> &Self -> bool\n\
                    trait Ord\n  val cmp : &self -> &Self -> i32\n\
                    trait Default\n  val default : () -> Self\n";
        let (mut file, errors) = nozomi_syntax::parser::parse_file(text);
        assert!(errors.is_empty(), "{errors:?}");

        // These lines aren't in the program, so no error can show them.
        for item in &mut file.items {
            let Stmt::Trait(t) = item else { continue };

            for item in &mut t.items {
                match item {
                    Stmt::Val(v) => v.span = NOWHERE,
                    Stmt::Type(t) => t.span = NOWHERE,
                    _ => {}
                }
            }
        }

        file.items
    })
}

fn written(r: Option<Receiver>) -> &'static str {
    match r {
        Some(Receiver::Ref) => "`&self`",
        Some(Receiver::RefMut) => "`&mut self`",
        Some(Receiver::Value) => "`self`",
        None => "no `self`",
    }
}

fn functions(items: &[Stmt]) -> impl Iterator<Item = &FnDef> {
    items.iter().filter_map(|i| if let Stmt::Fns { fns, .. } = i { Some(fns) } else { None }).flatten()
}

fn type_items(items: &[Stmt]) -> impl Iterator<Item = &TypeItem> {
    items.iter().filter_map(|i| if let Stmt::Type(t) = i { Some(t) } else { None })
}

impl<'a> Checker<'a> {
    pub(super) fn collect_language_traits(&mut self) {
        self.collect(language_traits());
    }

    pub(super) fn check_declared_once(&mut self, items: &'a [Stmt]) {
        let types = items.iter().filter_map(|i| match i {
            Stmt::Struct(s) => Some((&s.name, &s.span)),
            Stmt::Enum(e) => Some((&e.name, &e.span)),
            Stmt::Trait(t) => Some((&t.name, &t.span)),
            Stmt::Type(t) => Some((&t.name, &t.span)),
            Stmt::Const { name, span, .. } => Some((name, span)),
            _ => None,
        });
        self.once("in this file", types);

        // A type and the function that makes it may share a name.
        let called: HashSet<&String> = functions(items).map(|f| &f.name).collect();
        let functions_and_constants = items.iter().flat_map(|i| match i {
            Stmt::Fns { fns, .. } => fns.iter().map(|f| (&f.name, &f.span)).collect(),
            Stmt::Const { name, span, .. } if called.contains(name) => vec![(name, span)],
            _ => vec![],
        });
        self.once("in this file", functions_and_constants.filter(|(name, _)| !name.starts_with('(')));
        functions(items).for_each(|f| self.no_self(f));
        functions(items).for_each(|f| self.not_assert(f));
        let in_impls =
            items.iter().filter_map(|i| if let Stmt::Impl(i) = i { Some(functions(&i.items)) } else { None });

        // One of a crate has the names of its `impl` too, and Rust has checked it.
        for f in functions(items).chain(in_impls.flatten()).filter(|f| !crate::rust_crates::is_foreign(f)) {
            self.once("in this function", f.generics.iter().map(|g| (g, &f.span)));
        }

        let of_traits = items.iter().flat_map(|i| match i {
            Stmt::Trait(t) if !t.name.starts_with("Rust.") => &t.items[..],
            _ => &[],
        });

        for item in items.iter().chain(of_traits) {
            let (bounds, span, place) = match item {
                Stmt::Impl(i) if !functions(&i.items).any(crate::rust_crates::is_foreign) => {
                    (&i.bounds, &i.span, "in this `impl`")
                }
                Stmt::Val(v) => (&v.bounds, &v.span, "in this function"),
                _ => continue,
            };
            self.once(place, bounds.iter().map(|b| (&b.param, span)));
        }

        let mut methods = Vec::new();

        for item in items {
            match item {
                Stmt::Struct(s) => {
                    self.once("in this type", s.generics.iter().map(|g| (g, &s.span)));
                    self.once("in this type", s.fields.iter().map(|f| (&f.0, &s.span)));
                }
                Stmt::Enum(e) => {
                    self.once("in this type", e.generics.iter().map(|g| (g, &e.span)));
                    self.once("in this type", e.variants.iter().map(|v| (&v.name, &e.span)));

                    for v in &e.variants {
                        if let VariantPayload::Record(fields) = &v.payload {
                            self.once("in this variant", fields.iter().map(|f| (&f.0, &e.span)));
                        }
                    }
                }
                Stmt::Trait(t) => {
                    let vals = t.items.iter().filter_map(|i| if let Stmt::Val(v) = i { Some(v) } else { None });
                    self.once("in this trait", vals.map(|v| (&v.name, &v.span)));
                    self.once("in this trait", type_items(&t.items).map(|t| (&t.name, &t.span)));
                    self.once("in this trait", functions(&t.items).map(|f| (&f.name, &f.span)));
                    self.check_trait(t);
                }
                Stmt::Impl(i) => {
                    // `impl Pair<u32>` has the same methods as `impl<T> Pair<T>`: a call knows only the name.
                    let of = match &i.trait_name {
                        None if !functions(&i.items).any(crate::rust_crates::is_foreign) => {
                            crate::eval::type_last_name(&i.ty).unwrap_or_default()
                        }
                        tr => format!("{tr:?} {:?}", i.ty),
                    };
                    methods.extend(functions(&i.items).map(|f| (format!("{of} {}", f.name), f)));
                }
                _ => {}
            }
        }

        let mut seen: HashMap<String, &FnDef> = HashMap::new();

        for (key, f) in methods {
            match seen.get(&key) {
                Some(first) => self.twice(&f.name, "for this type", &f.span, &first.span),
                None => drop(seen.insert(key, f)),
            }
        }
    }

    /// `struct Node` with a `next: Node` needs another one for each one.
    pub(super) fn check_endless(&mut self, items: &'a [Stmt]) {
        for item in items {
            let (name, span) = match item {
                Stmt::Struct(s) => (&s.name, &s.span),
                Stmt::Enum(e) => (&e.name, &e.span),
                _ => continue,
            };

            let mut again = false;

            if !self.ends(name, &HashMap::new(), &mut vec![], &mut again) && again {
                let e = self.error("endless-type", span, format!("a `{name}` never ends: it always holds another one"));
                e.help = Some(format!("put it in an Option, as in `next: {name}?`, or in a Vector"));
            }
        }

        self.check_growing(items);
    }

    /// A `struct Tree<T>` with a `Vector<Tree<(T, T)>>` needs a type of each size, without an end.
    fn check_growing(&mut self, items: &'a [Stmt]) {
        let declared: HashMap<&str, &[String]> = items
            .iter()
            .filter_map(|item| match item {
                Stmt::Struct(s) => Some((s.name.as_str(), &s.generics[..])),
                Stmt::Enum(e) => Some((e.name.as_str(), &e.generics[..])),
                _ => None,
            })
            .filter(|(_, params)| !params.is_empty())
            .collect();
        let mut ways = Vec::new();

        for item in items {
            let mut inside = |name, t| ways_into(t, name, &declared, &mut ways);

            match item {
                Stmt::Struct(s) => s.fields.iter().for_each(|f| inside(&s.name, &f.1)),
                Stmt::Enum(e) => e.variants.iter().for_each(|v| match &v.payload {
                    VariantPayload::None => {}
                    VariantPayload::Tuple(ts) => ts.iter().for_each(|t| inside(&e.name, t)),
                    VariantPayload::Record(fields) => fields.iter().for_each(|f| inside(&e.name, &f.1)),
                }),
                _ => {}
            }
        }

        let mut found: Vec<(&str, String)> = Vec::new();

        for way in ways.iter().filter(|way| way.grows) {
            let is_new = found.iter().all(|(name, _)| *name != way.from.0);

            if is_new && leads_to(&ways, &way.to, &way.from) {
                found.push((way.from.0, crate::print::ty(way.of)));
            }
        }

        for item in items {
            let (name, span) = match item {
                Stmt::Struct(s) => (&s.name, &s.span),
                Stmt::Enum(e) => (&e.name, &e.span),
                _ => continue,
            };

            if let Some((_, inside)) = found.iter().find(|(of, _)| *of == name) {
                let message =
                    format!("there is no end to `{name}`: it holds a `{inside}`, which holds a larger one, and so on");
                let help = "give it the type parameters as they are: a larger one each time makes ever more types";
                self.error("endless-type", span, message).help = Some(help.into());
            }
        }
    }

    /// Can there be a value of this type? `args` has the answer for its type
    /// parameters, and `again` tells whether it is about the first one in `inside`.
    fn ends(&self, name: &str, args: &HashMap<&str, bool>, inside: &mut Vec<String>, again: &mut bool) -> bool {
        if inside.iter().any(|n| n == name) {
            *again |= inside[0] == name;
            return false;
        }

        inside.push(name.to_string());
        let mut all = |ts: &mut dyn Iterator<Item = &Type>| {
            ts.fold(true, |ends, t| self.type_ends(t, args, inside, again) && ends)
        };

        let ends = match (self.structs.get(name), self.enums.get(name)) {
            (Some(s), _) => all(&mut s.fields.iter().map(|f| f.1)),
            (_, Some(e)) if !e.variants.is_empty() => {
                e.variants.iter().fold(false, |ends, v| all(&mut v.payload.iter()) || ends)
            }
            _ => true,
        };

        inside.pop();
        ends
    }

    fn type_ends(&self, t: &Type, args: &HashMap<&str, bool>, inside: &mut Vec<String>, again: &mut bool) -> bool {
        match t {
            Type::Path { segments, args: of } => {
                let name = segments.join(".");

                if let Some(ends) = args.get(name.as_str()) {
                    return *ends;
                }

                let of: Vec<bool> = match name.as_str() {
                    "Vector" | "Map" | "Option" => return true,
                    _ => of.iter().map(|t| self.type_ends(t, args, inside, again)).collect(),
                };

                let params = self.structs.get(&name).map(|s| &s.params);
                let params = params.or(self.enums.get(&name).map(|e| &e.params));
                let args = params.into_iter().flatten().map(|p| p.as_str()).zip(of).collect();
                self.ends(&name, &args, inside, again)
            }
            Type::Tuple(ts) => ts.iter().fold(true, |ends, t| self.type_ends(t, args, inside, again) && ends),
            Type::Ref { inner, .. } => self.type_ends(inner, args, inside, again),
            // `[Row; 0]` has none.
            Type::Array { elem, len: Some(len) } if matches!(len.kind, ExprKind::Int(n, _) if n != 0.into()) => {
                self.type_ends(elem, args, inside, again)
            }
            _ => true,
        }
    }

    pub(super) fn once<'b>(&mut self, place: &str, names: impl Iterator<Item = (&'b String, &'b Span)>) {
        let mut seen: HashMap<&String, &Span> = HashMap::new();

        for (name, span) in names {
            match seen.get(name) {
                Some(first) => self.twice(name, place, span, first),
                None => drop(seen.insert(name, span)),
            }
        }
    }

    /// `let drop &mut self = …` outside an `impl`.
    pub(super) fn no_self(&mut self, f: &FnDef) {
        if f.receiver.is_some() {
            let message = format!("only a method has a `self`, and `{}` isn't in an `impl` or a `trait`", f.name);
            self.error("type-mismatch", &f.span, message);
        }
    }

    /// `assert` takes all that follows it, so a function of the
    /// program couldn't be given its arguments.
    pub(super) fn not_assert(&mut self, f: &FnDef) {
        if f.name.rsplit('.').next() == Some("assert") {
            let message = "`assert` is part of the language, so no function can be called that";
            self.error("duplicate-name", &f.span, message).help = Some("give it another name".into());
        }
    }

    /// `Point { x: 1, x: 2 }`, as a value or as a pattern.
    pub(super) fn given_once<T>(&mut self, fields: &[(String, T)], span: fn(&T) -> &Span) {
        for (i, (name, given)) in fields.iter().enumerate() {
            if fields[..i].iter().any(|f| f.0 == *name) {
                self.error("duplicate-name", span(given), format!("the field `{name}` is given twice"));
            }
        }
    }

    fn twice(&mut self, name: &str, place: &str, span: &Span, first: &Span) {
        let e = self.error("duplicate-name", span, format!("`{name}` is declared twice {place}"));

        if span != first {
            e.notes.push((first.clone(), "it is already declared here".into()));
        }
    }

    fn check_trait(&mut self, t: &'a TraitDef) {
        // Rust has checked it.
        if t.name.starts_with("Rust.") {
            return;
        }

        for s in &t.supers {
            self.is_known_trait(s, &t.span, false);
        }

        let supers = self.with_supers(&t.supers);

        if supers.contains(&t.name) {
            self.error("type-mismatch", &t.span, format!("the trait `{}` builds on itself", t.name));
        }

        for item in type_items(&t.items).filter(|i| i.ty.is_some()) {
            let message = format!("each `impl` says what `{}` is, not the trait", item.name);
            self.error("type-mismatch", &item.span, message);
        }

        for item in &t.items {
            let Stmt::Val(v) = item else { continue };

            if v.default && !functions(&t.items).any(|f| f.name == v.name) {
                let message = format!("the default method `{}` has no body", v.name);
                self.error("missing-method", &v.span, message).help =
                    Some(format!("write `let {} … = …` for it, or remove `default`", v.name));
            }
        }

        for f in functions(&t.items) {
            if let Some(val) = self.trait_val(&t.name, &f.name) {
                self.promise(f, val);
                continue;
            }

            let e = self.error("annotation-needed", &f.span, format!("`{}` has no `val` line in its trait", f.name));
            e.help = Some(format!("write its type above it{}", line_for(f)));
        }
    }

    /// `val` says what this method takes and gives.
    fn promise(&mut self, f: &'a FnDef, val: &'a ValDef) {
        self.promised.insert(f as *const _, val);
        let is_value = |t: &Type| !matches!(t, Type::Ref { mutable: true, .. });
        let values = f.params.iter().zip(&val.params).filter(|(p, v)| p.ty.is_none() && is_value(&v.ty));
        self.value_params.extend(values.map(|(p, _)| p.pat.span.clone()));
    }

    pub(super) fn check_impls(&mut self) {
        for imp in self.impl_defs.clone() {
            let Some(tr) = imp.trait_name.as_ref().and_then(crate::eval::type_last_name) else { continue };
            let Some(of) = crate::eval::type_last_name(&imp.ty) else {
                let ty = crate::print::ty(&imp.ty);
                let message = format!("`{ty}` can't have an `impl`: only a type with a name can");
                self.error("unsupported", &imp.span, message).help =
                    Some("put the value in a struct, and write the `impl` for that one".into());
                continue;
            };

            if tr.starts_with("Rust.") && !self.can_have_rust_trait(imp, &tr, &of) {
                continue;
            }

            if !self.is_library(&imp.span) && !self.can_have_trait(imp, &tr, &of) {
                continue;
            }

            self.check_derived(imp, &tr, &of);
            let given: Vec<&FnDef> = functions(&imp.items).collect();

            if let Some(by_hand) = BY_HAND.iter().find(|b| b.0 == tr) {
                self.check_items(imp, &tr);
                self.check_methods(imp, &tr, &given, &[(by_hand.1.to_string(), Some(by_hand.2), true)]);
                continue;
            }

            self.check_items(imp, &tr);
            let Some(info) = self.traits.get(&tr) else {
                self.is_known_trait(&tr, &imp.span, false);
                continue;
            };

            for s in info.supers.to_vec() {
                if s.starts_with(ASKED) {
                    if !self.may_have(&Ty::Con(of.clone(), vec![]), &s, &mut Vec::new()) {
                        let s = &s[ASKED.len()..];
                        let (of, short) = (crate::link::short_name(&of), crate::link::short_name(s));
                        let message = format!("`{of}` must be a `{short}` to be a `{}`", crate::link::short_name(&tr));
                        let e = self.error("missing-impl", &imp.span, message);
                        e.help = Some(format!("Rust's trait needs that one, so write `impl {s} for {of}` too"));
                    }

                    continue;
                }

                if self.implements(&Ty::Con(of.clone(), vec![]), &s) == Some(false) {
                    let add = if self.traits.contains_key(&s) || BY_HAND.iter().any(|b| b.0 == s && s != "Clone") {
                        format!("write `impl {s} for {of}` too")
                    } else {
                        format!("add `deriving {s}` to `{of}`")
                    };

                    let e = self.error("missing-impl", &imp.span, format!("`{of}` must be a `{s}` to be a `{tr}`"));
                    e.help = Some(format!("the trait is `{tr}: {s}`, so {add}"));
                }
            }

            for f in &given {
                if let Some(val) = self.trait_val(&tr, &f.name) {
                    self.promise(f, val);
                }
            }

            let info = &self.traits[&tr];
            let has_body = |name: &String| info.bodies.iter().any(|b| b.name == *name);
            let vals = info.vals.iter().map(|v| (v.name.clone(), v.receiver, !v.default && !has_body(&v.name)));
            let is_val = |name: &String| info.vals.iter().any(|v| v.name == *name);
            let bodies = info.bodies.iter().filter(|b| !is_val(&b.name)).map(|b| (b.name.clone(), b.receiver, false));
            let methods: Vec<_> = vals.chain(bodies).collect();
            self.check_methods(imp, &tr, &given, &methods);
        }
    }

    /// Is this an `impl` of a trait without type parameters, for one type that there is?
    fn can_have_trait(&mut self, imp: &ImplDef, tr: &str, of: &str) -> bool {
        let has_args = matches!(&imp.trait_name, Some(Type::Path { args, .. }) if !args.is_empty());

        let is_ours = self.traits.contains_key(tr) || BY_HAND.iter().any(|b| b.0 == tr);

        // A name such as Rust's `From` gets its own error.
        if has_args && is_ours && !tr.starts_with("Rust.") {
            let message = format!("the trait `{}` has no type parameters", crate::link::short_name(tr));
            let e = self.error("unsupported", &imp.span, message);
            e.help = Some("leave out the `<…>`. What differs from type to type is a `type` line in the trait".into());
            return false;
        }

        if imp.bounds.iter().any(|b| b.param == of) {
            let message = format!("an `impl` is for one type, and `{of}` can be any");
            let e = self.error("unsupported", &imp.span, message);
            e.help = Some(format!(
                "write one for each type, or a function that takes them all: `let f<{of}> (x: &{of}) = …`"
            ));
            return false;
        }

        self.structs.contains_key(of) || self.enums.contains_key(of) || self.known_type(of, &imp.span)
    }

    /// Can this type have an `impl` of a trait of a crate? The linker says why it doesn't know
    /// the trait.
    fn can_have_rust_trait(&mut self, imp: &ImplDef, tr: &str, of: &str) -> bool {
        if !self.traits.contains_key(tr) {
            return false;
        }

        let at = self.structs.get(of).map(|s| s.at).or_else(|| self.enums.get(of).map(|e| e.at));

        if at.is_some_and(|at| !of.starts_with("Rust.") && !self.library.iter().any(|l| l.contains(&at))) {
            return true;
        }

        let (of, short) = (crate::print::ty(&imp.ty), crate::link::short_name(tr));
        let message = format!("`{of}` isn't a type of this program, so Rust doesn't let it have `{short}`");
        let e = self.error("foreign-impl", &imp.span, message);
        e.help = Some(format!("make one of its own: `type Own = distinct {of}`"));
        false
    }

    /// A field and a method with one name: `x.len` would be either.
    pub(super) fn check_field_names(&mut self, items: &[Stmt]) {
        let mut methods: HashMap<String, Vec<&FnDef>> = HashMap::new();

        for (of, f, _) in &self.method_defs {
            methods.entry(of.clone()).or_default().push(f);
        }

        for item in items {
            let Stmt::Struct(s) = item else { continue };

            // A Rust type has the names it has.
            if s.name.starts_with("Rust.") {
                continue;
            }

            for (field, _) in &s.fields {
                let mut own = methods.get(&s.name).into_iter().flatten();
                let own = own.find(|f| f.name == *field && f.receiver.is_some()).map(|f| (f.span.clone(), None));
                let traits = self.impls.get(&s.name).into_iter().flatten();
                let has_it = |tr: &&String| match tr.as_str() {
                    "Clone" | "Copy" => field == "clone",
                    "Ord" => field == "cmp",
                    tr => self.trait_val(tr, field).is_some_and(|v| v.receiver.is_some()),
                };
                let from_trait = || traits.into_iter().find(has_it).map(|tr| (s.span.clone(), Some(tr.clone())));
                let Some((span, tr)) = own.or_else(from_trait) else { continue };
                let of = crate::link::short_name(&s.name);
                let from = tr.map(|tr| format!(" from `{}`", crate::link::short_name(&tr))).unwrap_or_default();
                let message = format!("`{of}` has a field `{field}` and a method `{field}`{from}");
                let e = self.error("field-method-clash", &span, message);
                e.help = Some(format!("rename one of them: `x.{field}` could be either"));
            }
        }
    }

    /// What a type can't both derive and have an `impl` for.
    fn check_derived(&mut self, imp: &ImplDef, tr: &str, of: &str) {
        if self.is_library(&imp.span) {
            return;
        }

        let kind = if self.enums.contains_key(of) { "enum" } else { "struct" };

        if DERIVED.contains(&tr) && !is_dyn(of) {
            let e = self.error("unsupported", &imp.span, format!("`{tr}` can't be written by hand"));
            e.help = Some(match tr {
                "Debug" => format!(
                    "every type has it: `#{{x:?}}` shows its fields. For a text of your own, write \
                     `impl Display for {}`, and show it with `#{{x}}`",
                    crate::link::short_name(of)
                ),
                _ => format!("derive it: `{} {of} deriving {tr}`", kind),
            });
            return;
        }

        let traits = &self.impls[of];

        if traits.iter().filter(|t| *t == tr).count() > 1 {
            let e = self.error("duplicate-name", &imp.span, format!("`{of}` has `{tr}` twice"));
            e.help = Some(format!("remove this `impl`, or the `deriving {tr}` of `{of}`"));
        } else if (tr == "Eq" || tr == "Ord" && self.equal_by_order(of)) && traits.iter().any(|t| t == "Hash") {
            let message = format!("`{of}` can't derive `Hash`, because it says itself which values are equal");
            let e = self.error("unsupported", &imp.span, message);
            e.help = Some("two equal values must have the same hash, and the derived one looks at every field".into());
        }
    }

    /// Does its `==` come from its `cmp`?
    fn equal_by_order(&self, of: &str) -> bool {
        let last = |t: &Type| crate::eval::type_last_name(t);
        self.impl_defs.iter().any(|i| {
            let is_eq = i.trait_name.as_ref().and_then(last).is_some_and(|t| t == "Eq");
            is_eq && last(&i.ty).is_some_and(|t| t == of) && self.is_library(&i.span)
        })
    }

    /// The `type` lines of an `impl` are those of its trait.
    fn check_items(&mut self, imp: &'a ImplDef, tr: &str) {
        let wanted = self.traits.get(tr).map_or(vec![], |t| t.types.clone());
        let given: Vec<&TypeItem> = type_items(&imp.items).collect();
        let of = crate::eval::type_last_name(&imp.ty).unwrap_or_default();

        for t in &wanted {
            let Some(own) = given.iter().find(|g| g.name == t.name) else {
                let tr = if tr.starts_with("Rust.") { crate::link::short_name(tr) } else { tr };
                let message = format!("`impl {tr} for {of}` doesn't say what `{}` is", t.name);
                self.error("missing-type", &imp.span, message).help = Some(format!("add `type {} = …` to it", t.name));
                continue;
            };
            let mut names = HashMap::new();
            self.new_params(&imp.bounds, &mut names, &imp.span);

            for name in impl_args(imp).filter(|n| n.len() == 1) {
                if !names.contains_key(&name) {
                    let param = self.new_param(&name, Vec::new());
                    names.insert(name, param);
                }
            }

            let Some(ty) = &own.ty else { continue };
            let ty = self.conv_type(ty, &names, &own.span);

            for b in &t.bounds {
                if self.implements(&ty, b) == Some(false) {
                    let shown = self.show(&ty);
                    let message = format!("`{}` must be `{b}`, and `{shown}` isn't", t.name);
                    self.error("missing-impl", &own.span, message)
                        .notes
                        .push((t.span.clone(), "it says so here".into()));
                }
            }
        }

        for g in given {
            if g.ty.is_none() {
                let message = format!("`type {}` doesn't say which type it is", g.name);
                self.error("missing-type", &g.span, message).help = Some(format!("write `type {} = …`", g.name));
            } else if !wanted.iter().any(|t| t.name == g.name) {
                self.error("unknown-name", &g.span, format!("the trait `{tr}` has no type `{}`", g.name));
            }

            let first = self.items.get(&(of.clone(), g.name.clone()));

            if let Some((first, _)) = first.filter(|(first, _)| !std::ptr::eq(*first, imp)) {
                let first = first.span.clone();
                self.twice(&g.name, &format!("for `{of}`"), &g.span, &first);
            }
        }
    }

    /// `name &self a b`, for a function that an `impl` of the trait still has to have.
    fn head(&self, tr: &str, name: &str, receiver: Option<Receiver>) -> String {
        let vals = self.traits.get(tr).map(|t| &t.vals);
        let params = vals.and_then(|vals| vals.iter().find(|v| v.name == name)).map(|v| &v.params[..]);
        let params = params.unwrap_or_default();
        let count = params.iter().filter(|p| p.label.is_none()).count();
        let mut letters = 'a'..='z';
        let mut words = vec![name.to_string()];
        words.extend(receiver.map(|r| written(Some(r)).trim_matches('`').to_string()));
        words.extend(params.iter().map(|p| {
            let of = if let Type::Ref { inner, .. } = &p.ty { inner } else { &p.ty };
            let is_other = count == 1 && matches!(of, Type::Path { segments, .. } if segments == &["Self"]);
            match &p.label {
                Some(label) => format!("~{label}"),
                // `val zero : () -> Self` takes nothing.
                None if matches!(&p.ty, Type::Tuple(parts) if parts.is_empty()) => "()".into(),
                None if is_other => "other".into(),
                None => letters.next().unwrap_or('z').into(),
            }
        }));

        if words.len() == 1 {
            words.push("()".into());
        }

        words.join(" ")
    }

    /// `methods` are the trait's, with how they take `self` and whether an
    /// `impl` needs them.
    fn check_methods(
        &mut self,
        imp: &ImplDef,
        tr: &str,
        given: &[&FnDef],
        methods: &[(String, Option<Receiver>, bool)],
    ) {
        let tname = crate::eval::type_last_name(&imp.ty).unwrap_or_default();
        let full = tr;
        let in_rust = |name: &str| self.signature_in(full, name).map(as_in_rust);
        let in_rust: HashMap<&String, String> = methods.iter().filter_map(|m| Some((&m.0, in_rust(&m.0)?))).collect();
        let tr = if in_rust.is_empty() { tr } else { crate::link::short_name(tr) };

        let missing = methods.iter().filter(|m| m.2 && !given.iter().any(|f| f.name == m.0));
        let missing: Vec<&(String, Option<Receiver>, bool)> = missing.collect();
        let heads: Vec<String> = missing.iter().map(|m| self.head(full, &m.0, m.1)).collect();

        for (i, (m, _, _)) in missing.iter().enumerate() {
            let e = self.error("missing-method", &imp.span, format!("`impl {tr} for {tname}` is missing `{m}`"));
            let help = || match heads.len() {
                1 => format!("add `let {} = ???`, with a typed hole for its body", heads[0]),
                count if i == 0 => format!("add the {count} missing functions, with a typed hole for each body"),
                _ => format!("`{tr}` requires `{m}`; add `let {m} …` to the impl"),
            };
            e.help = Some(in_rust.get(m).cloned().unwrap_or_else(help));

            if i == 0 && in_rust.is_empty() {
                e.fix = crate::fix::add_functions(&heads, &imp.span);
            }
        }

        for f in given {
            let Some((_, receiver, _)) = methods.iter().find(|m| m.0 == f.name) else {
                self.error("unknown-name", &f.span, format!("`{}` isn't a method of `{tr}`", f.name));
                continue;
            };

            if *receiver != f.receiver {
                let (is, needed) = (written(f.receiver), written(*receiver));
                let e = self.error("type-mismatch", &f.span, format!("`{}` takes {is} here", f.name));
                let help = || format!("in the trait `{tr}` it takes {needed}, so write that here too");
                e.help = Some(in_rust.get(&f.name).cloned().unwrap_or_else(help));
            }
        }
    }

    /// The type that the language gives a method of one of its own traits.
    pub(super) fn agree_with_language(&mut self, tr: &str, t: &Ty, self_ty: &Ty, def: &FnDef) {
        let Some((_, name, _, ret)) = BY_HAND.iter().find(|b| b.0 == tr && b.1 == def.name) else { return };
        let Ty::Fn(params, given) = t else { return };

        if params.len() > 1 || def.receiver.is_none() && !params.is_empty() {
            let e = self.error("type-mismatch", &def.span, format!("`{name}` of `{tr}` takes nothing but `self`"));

            if tr == "Display" {
                e.help = Some("it gives the text, as in `let fmt &self = \"#{self.name}\"`".into());
            }

            return;
        }

        let ret = match *ret {
            "Self" => self_ty.clone(),
            "()" => Ty::Tuple(vec![]),
            name => Ty::Con(name.into(), vec![]),
        };

        self.expect(&ret, given, &def.span);
    }
}

/// The line of a trait that a default method needs, as far as its types are written.
fn line_for(f: &FnDef) -> String {
    let is_plain = f.generics.is_empty() && !f.is_unsafe && f.params.iter().all(|p| p.label.is_none());

    if !is_plain {
        return format!(", in a line that starts with `default val {}`", f.name);
    }

    let receiver = f.receiver.as_ref().map(|receiver| match receiver {
        Receiver::Ref => "&self",
        Receiver::RefMut => "&mut self",
        Receiver::Value => "self",
    });
    let nothing = (f.receiver.is_none() && f.params.is_empty()).then_some("()");
    let written = |ty: &Option<Type>| ty.as_ref().map_or("…".into(), crate::print::ty);
    let given = receiver.or(nothing).into_iter().map(String::from).chain(f.params.iter().map(|p| written(&p.ty)));
    let result = format!("{}{}", if f.is_async { "async " } else { "" }, written(&f.ret));
    let line = given.chain([result]).collect::<Vec<_>>().join(" -> ");
    let what = if line.contains('…') { ", with a type for each `…`" } else { "" };
    format!("{what}: `default val {} : {line}`", f.name)
}

/// A type parameter: the type it is of, and which one it is.
type Place<'a> = (&'a str, usize);

/// What `from` stands for is a part of what `to` stands for.
struct Way<'a> {
    from: Place<'a>,
    to: Place<'a>,
    /// Is there something around it, as in `Tree<(T, T)>`?
    grows: bool,
    of: &'a Type,
}

/// Where the type parameters of `name` go in `t`, which is inside of it. `declared` has the
/// parameters of each type.
fn ways_into<'a>(t: &'a Type, name: &'a str, declared: &HashMap<&'a str, &'a [String]>, ways: &mut Vec<Way<'a>>) {
    let Some(own) = declared.get(name) else { return };
    let mut each = |ts: &'a [Type]| ts.iter().for_each(|t| ways_into(t, name, declared, ways));

    match t {
        Type::Path { segments, args } => {
            each(args);
            let Some((of, _)) = declared.get_key_value(segments.join(".").as_str()) else { return };

            for (j, arg) in args.iter().enumerate() {
                for (i, param) in own.iter().enumerate() {
                    if crate::lower::mentions(arg, std::slice::from_ref(param)) {
                        let grows = !matches!(arg, Type::Path { segments, .. } if segments[..] == [param.clone()]);
                        ways.push(Way { from: (name, i), to: (of, j), grows, of: t });
                    }
                }
            }
        }
        Type::Tuple(ts) => each(ts),
        Type::Fn { params, ret } => {
            each(params);
            ways_into(ret, name, declared, ways);
        }
        Type::Ref { inner, .. } | Type::Ptr { inner, .. } | Type::Slice(inner) | Type::Option(inner) => {
            ways_into(inner, name, declared, ways)
        }
        Type::Array { elem, .. } => ways_into(elem, name, declared, ways),
        Type::Dyn(_) | Type::Infer => {}
    }
}

fn leads_to(ways: &[Way], start: &Place, end: &Place) -> bool {
    let mut seen = vec![*start];
    let mut next = 0;

    while let Some(&at) = seen.get(next) {
        if at == *end {
            return true;
        }

        for way in ways.iter().filter(|way| way.from == at) {
            if !seen.contains(&way.to) {
                seen.push(way.to);
            }
        }

        next += 1;
    }

    false
}
