//! `impl Rust.my_engine.System for Physics`: a function for each method that Rust calls.
//! `rust/implement.rs` prints the `impl` around them.

use super::*;
use crate::core::{RustImpl, RustMethod};
use crate::link::shared_names::without_traits;
use crate::rust_crates::{Asks, AttributeFn, Text, ITERATOR};

impl<'a> Lowerer<'a> {
    /// What this type has an `impl` for, of the traits of crates.
    pub(super) fn rust_impls(&mut self, ty: &Ty) -> Vec<RustImpl> {
        let Ty::Named(n, _) = ty else { return vec![] };
        let crates = self.crates;
        let mut traits: Vec<&String> = crates.traits.iter().filter(|t| t.1.of.contains_key(n)).map(|t| t.0).collect();
        traits.sort();
        // Only what a program asks for can be wrong.
        traits.retain(|tr| *tr != ITERATOR || self.can_iterate_in_rust(ty));
        traits.into_iter().map(|tr| self.one_rust_impl(ty, n, tr)).collect()
    }

    /// Can Rust get a value of this type that it writes with the program's own `Display`? One
    /// with a Rust derive has a twin there, and a derive can say how that looks.
    pub(super) fn is_shown_to_rust(&self, ty: &Ty) -> bool {
        self.crates.is_used()
            && match self.crates.inside(ty) {
                RustTy::Core(_) => true,
                RustTy::Twin(_) => self.own_display(ty).is_some_and(|fmt| !is_foreign(fmt)),
                _ => false,
            }
    }

    /// Can Rust ask for the `Default` of this type?
    pub(super) fn is_made_in_rust(&self, ty: &Ty) -> bool {
        self.crates.is_used() && matches!(self.crates.inside(ty), RustTy::Core(_) | RustTy::Twin(_))
    }

    fn one_rust_impl(&mut self, ty: &Ty, n: &str, tr: &str) -> RustImpl {
        let about = &self.crates.traits[tr];
        let methods = self.t.methods.get(n).into_iter().flatten();
        let methods: Vec<&'a FnDef> = methods.filter(|m| m.1.as_deref() == Some(tr)).map(|m| m.0).collect();
        let itself = self.crates.inside(ty);
        let mut known = HashMap::from_iter([("Self".to_string(), itself.clone())]);
        let mut types = Vec::new();

        for name in &about.types {
            let is = self.item_of(ty, name);
            let (is_function, span) = (matches!(is, Ty::Fn(..)), methods.first().map_or(0..0, |m| m.span.clone()));

            if is_function || self.holds(&is) {
                let has = if is_function { "a function" } else { "a type with a borrow in it" };
                self.unsupported(&span, &format!("{has} as the `{name}` of a Rust trait"));
            }

            let is = self.crates.inside(&is);
            self.plain(&is, &span);
            known.insert(format!("Self.{name}"), is.clone());
            types.push((name.clone(), is));
        }

        let made = methods.into_iter().filter_map(|def| {
            let name = without_traits(&def.name);
            let f = about.fns.get(&name)?;
            let filled = |t: &RustTy| self.crates.settled(&t.with(&known));
            let (params, gives): (Vec<_>, _) = (f.params.iter().map(filled).collect(), filled(&f.ret));
            let given = params.iter().map(|t| self.given_by_rust(t, &def.span)).collect();
            let want = self.given_by_rust(&gives, &def.span);
            let owner = Owner { name: n.into(), ty: Some(ty.clone()) };
            let (core, needs, ret) = self.instance(def, Some(owner), None, given, Some(want.strip()));
            // `check_rust_impls` looks at those that only a crate for Rust shows.
            let has_derive = self.crates.derives.get(n).is_some_and(|d| !d.paths.is_empty());
            let is_from_copy = gives.holds_borrow() && has_derive;

            if ret != want {
                let (is, needed) = if self.holds(&ret) { ("borrow", "value") } else { ("value", "borrow") };
                let message = format!("`{name}` returns a {is}, and Rust wants a {needed}");
                let help = format!("in Rust the method is `{}`", about.shown[&name][0]);
                self.error("move-out-of-borrow", &def.span, message).help = Some(help);
            } else if is_from_copy || !gives.can_be_lent() || self.is_copied(&gives, &def.span) {
                let why = match () {
                    _ if is_from_copy => "a type with a Rust derive",
                    _ if gives.can_be_lent() => "a type that is `Copy`",
                    _ => "text or a list that Rust has another type for",
                };
                self.unsupported(&def.span, &format!("a method of a Rust trait that returns a borrow of {why}"));
            }

            let lends = f.lends.iter().map(|l| l.0).collect();
            let error = about.errors.get(&name).cloned();
            Some(RustMethod {
                name,
                has_self: def.receiver.is_some(),
                core,
                params,
                needs,
                gives,
                ret,
                lends,
                error,
                span: def.span.clone(),
            })
        });
        let methods = made.collect();
        RustImpl { tr: tr.into(), itself, types, methods, span: about.of[n].clone() }
    }

    /// The functions of the program that the attributes of this type name: see
    /// `link/in_attributes.rs`.
    pub(super) fn attribute_fns(&mut self, ty: &Ty) -> Vec<RustMethod> {
        let Ty::Named(n, _) = ty else { return vec![] };
        let Some(derives) = self.crates.derives.get(n) else { return vec![] };
        derives.functions.iter().map(|f| self.attribute_fn(ty, f)).collect()
    }

    fn attribute_fn(&mut self, ty: &Ty, f: &AttributeFn) -> RustMethod {
        let def = self.t.free_fns[&f.name];
        let variants = self.variants(ty);
        let (variant, field) = f.member.split_once('.').unwrap_or(("", &f.member));
        let fields = variants.iter().filter(|v| variant.is_empty() || v.name == variant).flat_map(|v| &v.fields);
        let field = fields.into_iter().find(|f| f.name == field);

        if field.is_some_and(Field::has_box_in_rust) {
            self.unsupported(&f.span, "a function in an attribute of a field that holds its own type");
        }

        let mut about = field.map_or(ty, |field| &field.ty);

        for _ in 0..f.layers {
            if let Ty::Option(inside) | Ty::Vector(inside) = about {
                about = inside;
            }
        }

        let lent = match f.asks {
            Asks::Value => None,
            Asks::Parser => Some(RustTy::Text(Text::Str)),
            Asks::Test | Asks::Check => Some(self.crates.in_field(about)),
        };
        // `validator` gives a number itself.
        let is_given = f.asks == Asks::Check && matches!(about, Ty::Int(_) | Ty::Float(_));
        let params: Vec<RustTy> =
            lent.into_iter().map(|t| if is_given { t } else { RustTy::Ref(false, t.boxed()) }).collect();

        if let Some(t) = params.iter().find_map(|t| self.not_lent(t, None)) {
            let message = format!("Rust gets a copy of a `{t}`, which can't be copied");
            self.error("missing-impl", &f.span, message);
        }

        let given = params.iter().map(|t| self.given_by_rust(t, &f.span)).collect();
        let want = (f.asks == Asks::Value).then_some(about);
        let (core, needs, ret) = self.instance(def, None, None, given, want);
        let gives = self.crates.in_field(&ret);
        self.plain(&gives, &f.span);
        RustMethod {
            name: f.name.clone(),
            has_self: false,
            core,
            params,
            needs,
            gives,
            ret,
            lends: vec![],
            error: None,
            span: f.span.clone(),
        }
    }

    /// The type with what its associated types are, also those that the program's own impls say.
    pub(super) fn settled_type(&mut self, t: &RustTy) -> RustTy {
        let t = self.crates.settled(t).map(&mut |t| self.settled_type(t));
        let RustTy::Assoc(name, args) = &t else { return t };
        let Some(RustTy::Core(of) | RustTy::Twin(of)) = args.first() else { return t };
        let Ty::Named(n, _) = of else { return t };
        let Some((family, item)) = name.rsplit_once('.') else { return t };

        if !self.crates.traits.values().any(|tr| tr.family == family && tr.of.contains_key(n)) {
            return t;
        }

        let is = self.item_of(of, item);
        self.crates.inside(&is)
    }

    /// Can Rust use the program's own `impl Iterator` for this type?
    fn can_iterate_in_rust(&mut self, ty: &Ty) -> bool {
        let item = self.item_of(ty, "Item");
        let is_same = self.crates.is_used() && matches!(self.crates.inside(ty), RustTy::Core(_));
        is_same && !matches!(item, Ty::Fn(..)) && !self.holds(&item)
    }

    /// Is it a borrow in Rust of what is a value in Nozomi: `&u32`?
    fn is_copied(&mut self, t: &RustTy, span: &Span) -> bool {
        match t {
            RustTy::Option(t) => self.is_copied(t, span),
            RustTy::Ref(false, _) => !matches!(self.given_by_rust(t, span), Ty::Ref(_)),
            _ => false,
        }
    }

    /// The type of a value that Rust gives a method, and of one that it gets.
    fn given_by_rust(&mut self, t: &RustTy, span: &Span) -> Ty {
        match t {
            RustTy::Ref(true, t) => place_of(self.plain(t, span)),
            RustTy::Ref(false, t) => {
                let t = self.plain(t, span);
                self.lent(t)
            }
            RustTy::Option(t) if t.holds_borrow() => option(self.given_by_rust(t, span)),
            t => self.plain(t, span),
        }
    }
}
