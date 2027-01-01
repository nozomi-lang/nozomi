//! What stands in the brackets of a type: `Map<String, u32>`.

use super::*;
use crate::link::short_name;

impl Checker<'_> {
    /// How many of these `given` types `name` can have in its brackets.
    pub(super) fn most_types(&mut self, name: &str, given: usize, span: &Span) -> usize {
        // The linker has read the types of a crate, and nobody knows those of a type that isn't there.
        if given == 0 || name.starts_with("Rust.") || !(self.is_type_name(name) || is_of_language(name)) {
            return given;
        }

        let most = match name {
            "Atomic" | "Ptr" | "Task" | "Tasks" | ASYNC => 1,
            _ => self.arity(name),
        };

        if given > most {
            self.wrong_count(name, given, most, span);
        }

        most
    }

    /// `name` has `given` types in its brackets, where `takes` belong.
    pub(super) fn wrong_count(&mut self, name: &str, given: usize, takes: usize, span: &Span) {
        let params = self.params_of(name).cloned();
        let of_type = Some(name.to_string());
        let name = short_name(name);
        let count = match takes {
            0 => "no type".to_string(),
            1 => "one type".to_string(),
            _ => format!("{takes} types"),
        };
        let message = format!("`{name}` takes {count}, but has {given}");

        if !self.errors.iter().any(|e| e.span == *span && e.message == message) {
            let params = match (params, takes) {
                (Some(params), 1..) => format!("<{}>", params.join(", ")),
                (_, 0) => String::new(),
                (_, 1) => "<T>".into(),
                _ => "<K, V>".into(),
            };
            let e = self.error("type-mismatch", span, message);
            (e.help, e.of_type) = (Some(format!("write `{name}{params}`")), of_type);
        }
    }

    /// Nothing else says what an open type in a field is: a `Pair` there needs its types.
    pub(super) fn check_given(&mut self, t: &Type, params: &HashMap<String, Ty>, span: &Span) {
        match t {
            Type::Path { segments, args } => {
                let name = segments.join(".");
                let takes = self.params_of(&name).filter(|_| !name.starts_with("Rust.")).map(Vec::len);

                if let Some(takes) = takes.filter(|takes| args.len() < *takes && !params.contains_key(&name)) {
                    self.wrong_count(&name, args.len(), takes, span);
                }

                args.iter().for_each(|t| self.check_given(t, params, span));
            }
            Type::Ref { inner, .. } | Type::Ptr { inner, .. } | Type::Slice(inner) | Type::Option(inner) => {
                self.check_given(inner, params, span)
            }
            Type::Array { elem, .. } => self.check_given(elem, params, span),
            Type::Tuple(ts) => ts.iter().for_each(|t| self.check_given(t, params, span)),
            Type::Fn { params: ps, ret } => {
                ps.iter().for_each(|t| self.check_given(t, params, span));
                self.check_given(ret, params, span);
            }
            Type::Dyn(_) | Type::Infer => {}
        }
    }

    /// `Map<f64, u32>` and `Atomic<String>` can't be, used or not.
    pub(super) fn check_held(&mut self, name: &str, args: &[Ty], span: &Span) {
        match (name, args) {
            // The uses tell what an open one is.
            ("Map", [key, _]) if !self.has_open(key) => {
                self.map_keys.push((span.clone(), key.clone(), Some("Map".into())))
            }
            ("Atomic", [held]) => {
                let held = self.resolve(held);

                if !matches!(held, Ty::Param(_)) && self.implements(&held, ATOMIC) == Some(false) {
                    self.impl_error(&held, ATOMIC, span, None);
                }
            }
            _ => {}
        }
    }
}
