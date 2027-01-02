//! `type Row = Vector<u32>` is another name for a type, and
//! `type UserId = distinct u64` a type of its own. Both are gone after
//! this: the first is replaced by what it stands for, and the second is a
//! struct with one field:
//!
//! ```text
//! struct UserId deriving …
//!   value: u64
//!
//! impl UserId
//!   let from value = Self { value }
//! ```

use super::*;
use crate::check::{FLOATS, INTS};

/// What a distinct type gets from the type in it.
const TAKEN_OVER: [&str; 6] = ["Eq", "Ord", "Hash", "Copy", "Clone", "Debug"];

/// Another name for a type.
#[derive(Clone)]
pub(super) struct Alias {
    generics: Vec<String>,
    ty: Type,
    span: Span,
    /// The file it is in. One of a Rust crate has none.
    module: Option<usize>,
    /// See `Aliased`.
    open: Option<(Vec<String>, Type)>,
}

/// Each `distinct` type as a struct.
pub(super) fn wrappers_as_structs(items: Vec<Stmt>) -> Vec<Stmt> {
    let as_struct = |item| match item {
        Stmt::Type(TypeItem { name, generics, is_distinct: true, ty: Some(ty), span, .. }) => Stmt::Struct(StructDef {
            name,
            generics,
            fields: vec![("value".into(), ty)],
            deriving: vec![],
            attributes: vec![],
            is_distinct: true,
            is_c: false,
            span,
        }),
        other => other,
    };
    items.into_iter().map(as_struct).collect()
}

fn wrappers(items: &[Stmt]) -> impl Iterator<Item = &StructDef> {
    items.iter().filter_map(|i| if let Stmt::Struct(s) = i { s.is_distinct.then_some(s) } else { None })
}

/// `Container<Item = u32> + Eq`
fn traits_of(b: &Bound) -> String {
    let items: Vec<String> = b.items.iter().map(|(name, ty)| format!("{name} = {}", crate::print::ty(ty))).collect();
    let items = if items.is_empty() { String::new() } else { format!("<{}>", items.join(", ")) };
    let traits = b.traits.iter().enumerate();
    traits.map(|(i, tr)| if i == 0 { format!("{tr}{items}") } else { tr.clone() }).collect::<Vec<_>>().join(" + ")
}

/// What `struct Point deriving Default` stands for:
/// `let default () = Self { x: i32.default }`.
fn default_impl(s: &StructDef) -> String {
    let fields: Vec<String> = s.fields.iter().map(|(name, ty)| format!("{name}: {}", default_of(ty))).collect();
    let needed = |g: &String| s.fields.iter().any(|(_, ty)| needs_default_of(ty, g));
    let bounds: Vec<String> = s.generics.iter().filter(|g| needed(g)).map(|g| format!("{g}: Default")).collect();
    let bounds = if bounds.is_empty() { String::new() } else { format!("<{}>", bounds.join(", ")) };
    let of = if s.generics.is_empty() { String::new() } else { format!("<{}>", s.generics.join(", ")) };
    format!("impl{bounds} Default for {}{of}\n  let default () = Self {{ {} }}\n", s.name, fields.join(", "))
}

fn default_of(ty: &Type) -> String {
    match ty {
        Type::Path { segments, .. } if *segments != [crate::ast::ASYNC] => format!("{}.default", segments.join(".")),
        Type::Option(_) => "None".into(),
        Type::Array { .. } | Type::Slice(_) => "[]".into(),
        Type::Tuple(ts) => format!("({})", ts.iter().map(default_of).collect::<Vec<_>>().join(", ")),
        // The checker says that these have none.
        _ => "()".into(),
    }
}

/// Does a default of this type hold a default `param`?
fn needs_default_of(ty: &Type, param: &str) -> bool {
    match ty {
        Type::Path { segments, args } => {
            let is_empty = matches!(segments[0].as_str(), "Vector" | "Map" | "Option");
            segments[0] == param || !is_empty && args.iter().any(|t| needs_default_of(t, param))
        }
        Type::Tuple(ts) => ts.iter().any(|t| needs_default_of(t, param)),
        _ => false,
    }
}

fn has_own_from(items: &[Stmt], of: &str) -> bool {
    let impls = items.iter().filter_map(|i| if let Stmt::Impl(i) = i { Some(i) } else { None });
    let own = impls.filter(|i| i.trait_name.is_none() && crate::eval::type_last_name(&i.ty).as_deref() == Some(of));
    own.flat_map(|i| &i.items).any(|i| matches!(i, Stmt::Fns { fns, .. } if fns.iter().any(|f| f.name == "from")))
}

/// A type with an order can be compared with `==` too.
pub(super) fn order_includes_equality(items: &mut [Stmt]) {
    let by_hand = impls_of(items);

    for item in items {
        let (name, deriving) = match item {
            Stmt::Struct(s) => (&s.name, &mut s.deriving),
            Stmt::Enum(e) => (&e.name, &mut e.deriving),
            _ => continue,
        };

        let has = |tr: &str| deriving.iter().any(|d| d == tr);

        if has("Ord") && !has("Eq") && !is_by_hand(&by_hand, name, "Eq") {
            deriving.push("Eq".into());
        }
    }
}

/// The types that have an `impl` of a trait, and the trait.
fn impls_of(items: &[Stmt]) -> Vec<(String, String)> {
    let last = crate::eval::type_last_name;
    let of = |i: &Stmt| if let Stmt::Impl(i) = i { Some((last(&i.ty)?, last(i.trait_name.as_ref()?)?)) } else { None };
    items.iter().filter_map(of).collect()
}

fn is_by_hand(impls: &[(String, String)], ty: &str, tr: &str) -> bool {
    impls.iter().any(|(t, own)| t == ty && own == tr)
}

/// Give each `distinct` type the traits of the type in it.
pub(super) fn take_over_traits(items: &mut [Stmt]) {
    let mut found = HashMap::new();
    let by_hand = impls_of(items);

    for s in wrappers(items) {
        let own = |tr: &str| is_by_hand(&by_hand, &s.name, tr);
        let traits = TAKEN_OVER.iter().filter(|tr| !own(tr) && has(items, &s.fields[0].1, &s.generics, tr, 0));
        found.insert(s.name.clone(), traits.map(|t| t.to_string()).collect::<Vec<_>>());
    }

    for item in items {
        if let Stmt::Struct(s) = item {
            if s.is_distinct {
                s.deriving = found.remove(&s.name).unwrap_or_default();
            }
        }
    }
}

/// Does this type have the trait?
fn has(items: &[Stmt], ty: &Type, generics: &[String], tr: &str, depth: usize) -> bool {
    // A type that holds itself is an error, which the checker reports.
    if depth > 50 {
        return false;
    }

    let all = |tys: &[Type]| tys.iter().all(|t| has(items, t, generics, tr, depth + 1));

    match ty {
        Type::Option(inner) => has(items, inner, generics, tr, depth + 1),
        Type::Tuple(tys) => all(tys),
        Type::Array { elem, .. } => tr != "Copy" && has(items, elem, generics, tr, depth + 1),
        Type::Path { segments, args } => {
            let name = segments.join(".");

            if generics.contains(&name) || INTS.contains(&name.as_str()) || matches!(name.as_str(), "bool" | "char") {
                return true;
            }

            if FLOATS.contains(&name.as_str()) || crate::lanes::lanes(&name).is_some() {
                return matches!(tr, "Copy" | "Clone" | "Debug");
            }

            match name.as_str() {
                "String" => tr != "Copy",
                "Vector" => tr != "Copy" && all(args),
                "Map" => !matches!(tr, "Copy" | "Ord" | "Hash") && all(args),
                "Option" | "Result" => all(args),
                _ => items.iter().any(|item| match item {
                    Stmt::Struct(s) if s.name == name && s.is_distinct && tr != "Default" => {
                        has(items, &s.fields[0].1, &s.generics, tr, depth + 1)
                    }
                    Stmt::Struct(StructDef { name: n, deriving, .. })
                    | Stmt::Enum(EnumDef { name: n, deriving, .. }) => {
                        *n == name && deriving.iter().any(|d| d == tr || d == "Copy" && tr == "Clone")
                    }
                    Stmt::Impl(i) => {
                        let is =
                            |t: &Type, n: &str| matches!(t, Type::Path { segments, .. } if segments.join(".") == n);
                        is(&i.ty, &name) && i.trait_name.as_ref().is_some_and(|t| is(t, tr))
                    }
                    _ => false,
                }),
            }
        }
        _ => tr == "Debug",
    }
}

impl Linker {
    /// The `from` of each `distinct` type that doesn't write its own, and
    /// the `==` of one with nothing but an `impl Ord`.
    pub(super) fn add_impls(&mut self, items: &mut Vec<Stmt>) {
        let mut text = String::new();
        let by_hand = impls_of(items);

        for i in items.iter() {
            let Stmt::Impl(ImplDef { trait_name: Some(tr), ty, bounds, .. }) = i else { continue };
            let last = crate::eval::type_last_name;
            let (Some("Ord"), Some(name)) = (last(tr).as_deref(), last(ty)) else { continue };
            let derives = |i: &Stmt| match i {
                Stmt::Struct(s) => s.name == name && (s.is_distinct || s.deriving.iter().any(|d| d == "Eq")),
                Stmt::Enum(e) => e.name == name && e.deriving.iter().any(|d| d == "Eq"),
                _ => false,
            };

            if is_by_hand(&by_hand, &name, "Eq") || items.iter().any(derives) {
                continue;
            }

            let bounds: Vec<String> = bounds.iter().map(|b| format!("{}: {}", b.param, traits_of(b))).collect();
            let bounds = if bounds.is_empty() { String::new() } else { format!("<{}>", bounds.join(", ")) };
            text.push_str(&format!(
                "impl{bounds} Eq for {}\n  let eq &self other = (self.cmp other) == 0\n",
                crate::print::ty(ty)
            ));
        }

        for item in items.iter() {
            let Stmt::Struct(s) = item else { continue };

            if s.deriving.iter().any(|d| d == "Default") {
                text.push_str(&default_impl(s));
            }
        }

        for s in wrappers(items) {
            if has_own_from(items, &s.name) {
                continue;
            }

            let of = if s.generics.is_empty() { String::new() } else { format!("<{}>", s.generics.join(", ")) };
            text.push_str(&format!("impl {}{of}\n  let from value = Self {{ value }}\n", s.name));
        }

        if !text.is_empty() {
            let start = self.sources.add(WRITTEN_FOR_TYPES.into(), &text);
            let part = start..start + text.len();
            items.extend(self.parse(part.clone()));
            self.written_for_types.push(part);
        }
    }

    pub(super) fn add_aliases(&mut self, module: usize) {
        for item in &self.modules[module].items {
            if let Stmt::Type(TypeItem { name, generics, ty: Some(ty), span, .. }) = item {
                let alias = Alias {
                    generics: generics.clone(),
                    ty: ty.clone(),
                    span: span.clone(),
                    module: Some(module),
                    open: None,
                };
                self.aliases.insert(self.modules[module].full(name), alias);
            }
        }
    }

    pub(super) fn add_rust_alias(
        &mut self,
        full: String,
        (generics, ty): (Vec<String>, Type),
        open: Option<(Vec<String>, Type)>,
        span: &Span,
    ) {
        self.aliases.entry(full).or_insert(Alias { generics, ty, span: span.clone(), module: None, open });
    }

    /// The same for an alias whose types are all written, also those that have a default.
    pub(super) fn open_meaning(&self, full: &str, types: usize) -> Option<(Vec<String>, Type)> {
        self.aliases.get(full)?.open.clone().filter(|(names, _)| names.len() == types)
    }

    /// The type that `full` stands for, if it is another name for one.
    pub(super) fn meaning(&mut self, full: &str) -> Option<(Vec<String>, Type)> {
        let Alias { generics, mut ty, span, module, .. } = self.aliases.get(full)?.clone();
        let Some(module) = module else { return Some((generics, ty)) };

        if self.inside_aliases.iter().any(|a| a == full) {
            let message = format!("`{}` stands for itself", short_name(full));
            self.error("unknown-type", &span, message, Some("write the type it should be".into()));
            return Some((generics, Type::Infer));
        }

        self.inside_aliases.push(full.to_string());
        // Its type is written with the names of its own file.
        let around = (self.at, std::mem::take(&mut self.uses), std::mem::take(&mut self.unused));
        self.at = module;
        self.use_lines(module);
        self.ty(&mut ty, &generics, &span);
        (self.at, self.uses, self.unused) = around;
        self.inside_aliases.pop();
        Some((generics, ty))
    }

    /// The Rust type that `full` is another name for.
    pub(super) fn rust_meaning(&mut self, full: &str) -> Option<Aliased> {
        let is_rust = |t: &Type| matches!(t, Type::Path { segments, .. } if segments[0].starts_with("Rust."));
        let (params, ty) = self.meaning(full).filter(|m| is_rust(&m.1))?;
        Some(Aliased { params, ty, open: self.aliases.get(full).and_then(|a| a.open.clone()), is_guess: false })
    }

    /// `type Row = Vector<u32>`: `Row.new` is `Vector.new`.
    pub(super) fn item_meaning(&mut self, full: String) -> String {
        match self.meaning(&full) {
            Some((_, Type::Path { segments, .. })) => segments.join("."),
            _ => full,
        }
    }
}

/// `ty` with these types in place of its parameters.
pub(crate) fn fill_in(ty: &mut Type, generics: &[String], args: &[Type]) {
    match ty {
        Type::Path { segments, args: own } => {
            if let ([name], true) = (&segments[..], own.is_empty()) {
                if let Some(i) = generics.iter().position(|g| g == name) {
                    *ty = args[i].clone();
                    return;
                }
            }

            own.iter_mut().for_each(|t| fill_in(t, generics, args));
        }
        Type::Ref { inner, .. } | Type::Ptr { inner, .. } | Type::Slice(inner) | Type::Option(inner) => {
            fill_in(inner, generics, args)
        }
        Type::Array { elem, .. } => fill_in(elem, generics, args),
        Type::Tuple(ts) => ts.iter_mut().for_each(|t| fill_in(t, generics, args)),
        Type::Fn { params, ret } => {
            params.iter_mut().for_each(|t| fill_in(t, generics, args));
            fill_in(ret, generics, args);
        }
        Type::Dyn(_) | Type::Infer => {}
    }
}
