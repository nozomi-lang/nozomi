//! The order in which the fields of a value are dropped: from last to first,
//! like variables. Rust drops them as the type declares them, so a type where
//! that can be seen declares them the other way round. The parts of a variant
//! then need names.

use nozomi_syntax::table::HashSet;

use super::Printer;
use crate::core::{Field, Program, Ty, TypeDef, TypeKind};

/// The types, and the variants of each, that declare their fields from last to
/// first. A struct has the variant `""`.
pub type Reversed = HashSet<(Ty, String)>;

/// Can a program see when any value is dropped?
pub(crate) fn sees_drops(p: &Program) -> bool {
    let has_own = |t: &TypeDef| {
        t.drop.is_some() && !only_frees(&t.ty) || matches!(&t.ty, Ty::Named(n, _) if n.starts_with("Rust."))
    };
    p.types.iter().any(has_own) || !p.rust_types.is_empty()
}

impl Printer<'_> {
    pub(super) fn find_reversed(&mut self, p: &Program) {
        self.sees_drops = sees_drops(p);

        if !self.sees_drops {
            return;
        }

        for t in p.types.iter() {
            let several = |fields: &[Field]| fields.iter().filter(|f| runs_code(p, &f.ty, &mut Vec::new())).count() > 1;
            let names: Vec<&str> = match &t.kind {
                TypeKind::Struct(fields) => several(fields).then_some("").into_iter().collect(),
                TypeKind::Enum(vs) => vs.iter().filter(|v| several(&v.fields)).map(|v| v.name.as_str()).collect(),
            };

            self.reversed.extend(names.into_iter().map(|n| (t.ty.clone(), n.to_string())));
        }
    }

    pub(super) fn is_reversed(&self, t: &Ty, variant: &str) -> bool {
        !self.reversed.is_empty() && self.reversed.contains(&(t.strip().clone(), variant.to_string()))
    }

    /// Is a tuple of these types one of the runtime's, such as `nz::Tuple2`?
    /// Rust's own drops its parts from first to last.
    pub(super) fn is_last_first(&self, ts: &[Ty]) -> bool {
        self.sees_drops && is_last_first(self.program, ts)
    }
    /// A tuple of these types, as a value or a pattern.
    pub(super) fn tuple(&self, ts: &[Ty], parts: &[String]) -> String {
        if !self.is_last_first(ts) {
            return format!("({},)", parts.join(", "));
        }

        let named: Vec<String> = parts.iter().enumerate().map(|(i, p)| format!("p{i}: {p}")).collect();
        format!("nz::Tuple{} {{ {} }}", parts.len(), named.join(", "))
    }

    /// The parts of a variant after its name, in a pattern or a value.
    pub(super) fn payload(&self, t: &Ty, variant: &str, parts: &[String]) -> String {
        if parts.is_empty() {
            return String::new();
        }

        if !self.is_reversed(t, variant) {
            return format!("({})", parts.join(", "));
        }

        let parts: Vec<String> = parts.iter().enumerate().map(|(i, p)| format!("p{i}: {p}")).collect();
        format!(" {{ {} }}", parts.join(", "))
    }
    /// The same where the type is declared.
    pub(super) fn declared(&self, t: &Ty, variant: &str, types: &[String], open: &str) -> String {
        if types.is_empty() || !self.is_reversed(t, variant) {
            let types: Vec<String> = types.iter().map(|t| format!("{open}{t}")).collect();
            return self.payload(t, variant, &types);
        }

        let parts: Vec<String> = types.iter().enumerate().rev().map(|(i, t)| format!("{open}p{i}: {t}")).collect();
        format!(" {{ {} }}", parts.join(", "))
    }

    /// `impl PartialOrd` and `Ord` for a type that has these fields in the
    /// other order, which is the one that Rust would derive them from.
    pub(super) fn orders(&mut self, t: &TypeDef, name: &str, args: &str) {
        let (own, is_whole) = (&self.names[&t.ty], self.is_whole(t));

        let body = match &t.kind {
            TypeKind::Struct(fields) => {
                compared(fields.iter().map(|f| (format!("self.f_{}", f.name), format!("o.f_{}", f.name))))
            }
            TypeKind::Enum(vs) if name == own => {
                let ranks: String =
                    vs.iter().enumerate().map(|(i, v)| format!("Self::V_{} {{ .. }} => {i}_u32, ", v.name)).collect();
                let mut body = format!("let rank = |x: &Self| match x {{ {ranks}}}; ");
                body += &compared([("rank(self)".to_string(), "rank(o)".to_string())].into_iter());

                for v in vs.iter().filter(|v| !v.fields.is_empty()) {
                    let count = if super::is_boxed(&v.fields) { 1 } else { v.fields.len() };
                    let parts = |of: char| (0..count).map(|i| format!("{of}{i}")).collect::<Vec<_>>();
                    let variant = if count == 1 { "" } else { v.name.as_str() };
                    let both =
                        ['a', 'b'].map(|of| format!("Self::V_{}{}", v.name, self.payload(&t.ty, variant, &parts(of))));
                    let steps = compared(parts('a').into_iter().zip(parts('b')));
                    body += &format!("if let ({}) = (self, o) {{ {steps}}} ", both.join(", "));
                }

                body
            }
            TypeKind::Enum(vs) => {
                let v = vs.iter().find(|v| name == format!("{own}_{}", v.name)).expect("the box of a variant");
                compared((0..v.fields.len()).map(|i| (format!("self.p{i}"), format!("o.p{i}"))))
            }
        };

        self.out.push_str(&format!(
            "impl{args} PartialOrd for {name}{args} {{ fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {{ {body}Some(std::cmp::Ordering::Equal) }} }}\n"
        ));

        if is_whole {
            self.out.push_str(&format!(
                "impl{args} Ord for {name}{args} {{ fn cmp(&self, o: &Self) -> std::cmp::Ordering {{ self.partial_cmp(o).unwrap() }} }}\n"
            ));
        }
    }
}

/// Compares these one after another, and returns at the first difference.
fn compared(pairs: impl Iterator<Item = (String, String)>) -> String {
    let step =
        |(a, b)| format!("match {a}.partial_cmp(&{b}) {{ Some(std::cmp::Ordering::Equal) => {{}} x => return x }} ");
    pairs.map(step).collect()
}

/// Is this one of the library's types whose destructor only drops what is in
/// it, and frees the memory?
pub(crate) fn only_frees(t: &Ty) -> bool {
    matches!(t, Ty::Named(n, _) if crate::link::owns_items(n) || n.starts_with("Nozomi.Core."))
}

/// Can a program see when a value of this type is dropped?
pub(crate) fn runs_code(p: &Program, t: &Ty, seen: &mut Vec<Ty>) -> bool {
    if seen.contains(t) {
        return false;
    }

    seen.push(t.clone());

    match t {
        Ty::Vector(t) | Ty::Option(t) | Ty::Atomic(t) => runs_code(p, t, seen),
        Ty::Map(a, b) | Ty::Result(a, b) => runs_code(p, a, seen) || runs_code(p, b, seen),
        Ty::Tuple(ts) => ts.iter().any(|t| runs_code(p, t, seen)),
        Ty::Named(_, args) if only_frees(t) => args.iter().any(|t| runs_code(p, t, seen)),
        Ty::Named(..) => p.types.get(t).is_none_or(|def| {
            def.drop.is_some()
                || match &def.kind {
                    TypeKind::Struct(fields) => fields.iter().any(|f| runs_code(p, &f.ty, seen)),
                    TypeKind::Enum(vs) => vs.iter().flat_map(|v| &v.fields).any(|f| runs_code(p, &f.ty, seen)),
                }
        }),
        Ty::Stored(_) | Ty::Fn(..) | Ty::Future(_) | Ty::Tasks(_) | Ty::Lazy(_) | Ty::Param(_) => true,
        _ => false,
    }
}

/// Is a tuple of these types one that drops its parts from last to first?
pub(crate) fn is_last_first(p: &Program, ts: &[Ty]) -> bool {
    let seen = |t: &&Ty| !matches!(t, Ty::Param(_)) && runs_code(p, t, &mut Vec::new());
    ts.len() <= 12 && ts.iter().filter(seen).count() > 1
}
