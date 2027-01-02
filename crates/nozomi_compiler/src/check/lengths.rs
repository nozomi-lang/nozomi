//! The length of `[u32; 3]`: it has to be a right one, and to fit the values of a constant.
//! `crate::lengths` holds every other value against it.

use super::*;

impl Checker<'_> {
    pub(super) fn check_length(&mut self, len: &Expr) {
        match &len.kind {
            ExprKind::Int(n, _) if usize::try_from(*n).is_ok() => {}
            ExprKind::Name(n) => match &mut self.early_lengths {
                Some(early) => early.push((n.clone(), len.span.clone())),
                None => self.check_named_length(n, &len.span),
            },
            _ => self.no_length(&len.span),
        }
    }

    /// The lengths that were written before the constants had their types.
    pub(super) fn check_early_lengths(&mut self) {
        for (name, span) in self.early_lengths.take().unwrap_or_default() {
            self.check_named_length(&name, &span);
        }
    }

    fn check_named_length(&mut self, name: &str, span: &Span) {
        let errors = self.errors.len();

        match self.lookup(name) {
            Some(Binding { constant: Some(_), scheme, .. }) => match self.resolve(&scheme.ty) {
                Ty::Con(n, _) if !INTS.contains(&n.as_str()) => self.no_length(span),
                Ty::Fn(..) | Ty::Tuple(_) => self.no_length(span),
                _ => {}
            },
            Some(_) => self.no_length(span),
            None if self.errors.iter().any(|e| e.span == *span) => {}
            None => {
                self.name(name, span);

                if self.errors.len() == errors {
                    self.no_length(span);
                }
            }
        }
    }

    /// Any function can stand for a function type, and anything can go to a `fun`, so nothing would
    /// look at a length there.
    pub(super) fn no_length_of_function(&mut self, t: &Type) {
        match t {
            Type::Array { len: Some(len), .. } => {
                let e = self.error("type-mismatch", &len.span, "nothing looks at the length of a list here");
                e.help = Some("write a `Vector<…>`".into());
            }
            Type::Array { elem: t, .. } | Type::Ref { inner: t, .. } | Type::Slice(t) | Type::Option(t) => {
                self.no_length_of_function(t);
            }
            Type::Tuple(ts) | Type::Path { args: ts, .. } => ts.iter().for_each(|t| self.no_length_of_function(t)),
            _ => {}
        }
    }

    fn no_length(&mut self, span: &Span) {
        if !self.errors.iter().any(|e| e.span == *span) {
            let e = self.error("type-mismatch", span, "this can't be the length of a list");
            e.help = Some("write a whole number, or the name of a `const` that is one".into());
        }
    }

    /// `const SIGNS: [String; 3]` has three values.
    pub(super) fn check_count(&mut self, ty: &Type, value: &Expr) {
        let (elem, len, values) = match (ty, &value.kind) {
            (Type::Ref { inner, .. }, ExprKind::Ref { expr, .. }) => return self.check_count(inner, expr),
            (Type::Array { elem, len: Some(len) }, ExprKind::Array(values)) => (elem, len, values),
            _ => return,
        };
        let constant = match &len.kind {
            ExprKind::Name(n) => self.lookup(n).and_then(|b| b.constant).map(|i| self.constants[i].value),
            _ => Some(&**len),
        };
        let says =
            constant.and_then(|e| if let ExprKind::Int(n, _) = &e.kind { usize::try_from(*n).ok() } else { None });

        if let Some(says) = says.filter(|says| *says != values.len()) {
            let has = values.len();
            let count = if has == 1 { "one value" } else { &format!("{has} values") };
            let e = self.error("type-mismatch", &value.span, format!("this list has {count}, and not {says}"));
            e.notes.push((len.span.clone(), "the length in its type".into()));
            e.help = Some(format!("write `{has}` as its length, or change the list"));
        }

        values.iter().for_each(|v| self.check_count(elem, v));
    }
}
