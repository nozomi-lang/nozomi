//! What lowering finds that could be simpler: it knows which places change,
//! and what every value is.

use super::*;
use crate::fix::{Applies, Fix};

impl<'a> Lowerer<'a> {
    /// `let mut name`, and whether anything changes it.
    pub(super) fn note_mutable(&mut self, p: &APat, name: &str) {
        self.notes.mutable.insert(p.span.start, (p.span.clone(), name.to_string()));
    }

    /// Where the name that is bound here is in each alternative of its pattern.
    pub(super) fn in_alternatives(&self, at: usize) -> HashSet<usize> {
        let mut all = HashSet::from_iter([at]);

        // The alternatives inside of another one come before it.
        for (name, other) in self.notes.same_names.iter().rev() {
            if all.contains(name) {
                all.insert(*other);
            }
        }

        all
    }

    pub(super) fn warnings(&mut self) -> Vec<CheckError> {
        let mut all = std::mem::take(&mut self.notes.warnings);

        for at in std::mem::take(&mut self.notes.changed_names) {
            self.notes.changed_names.extend(self.in_alternatives(at));
        }

        for (_, (span, name)) in self.notes.mutable.drain().filter(|(at, _)| !self.notes.changed_names.contains(at)) {
            let mut w = CheckError::new("unused-mut", &span, format!("`{name}` never changes"));
            w.help = Some("leave out the `mut`".into());
            w.fix = Fix::replace(Applies::Machine, span, name);
            all.push(w);
        }

        all
    }

    /// A change that Nozomi makes only in a Map of its own: all items leave the one of Rust, and go
    /// back.
    pub(super) fn check_whole_map(&mut self, span: &Span) {
        let says = "this takes the whole Map out of Rust and puts it back, item by item";
        let mut w = CheckError::new("whole-map", span, says);
        let help = "`get`, `insert`, `remove` and `clear` don't, and nothing does in Nozomi's own `Mutex` with a Map";
        w.help = Some(help.into());
        self.notes.warnings.push(w);
    }

    /// `n.clone` of a number, which is copied anyway.
    pub(super) fn check_clone(&mut self, value: &Expr, span: &Span) {
        let is_generic = !self.cx.subst.vars.is_empty() || !self.cx.subst.params.is_empty();
        let is_plain = is_place(value) && !matches!(value.ty, Ty::Ref(_) | Ty::RefMut(_)) && self.is_copy(&value.ty);

        if is_generic || !is_plain || value.span.end >= span.end {
            return;
        }

        let mut w = CheckError::new("needless-clone", span, "this value is copied without `.clone` too");
        w.help = Some("leave out the `.clone`".into());
        w.fix = Fix::replace(Applies::Machine, value.span.end..span.end, "");
        self.notes.warnings.push(w);
    }

    /// `f &x`, where the function borrows `x` without the `&` too.
    pub(super) fn check_borrow(&mut self, a: &Arg<'a>) {
        let Arg::Ast(e) = a else { return };

        if self.t.led_anyway.contains(&e.span) {
            return self.needless_stars(e);
        }

        let ExprKind::Ref { mutable: false, expr } = &e.kind else { return };

        let (place, extra) = match &expr.kind {
            // A `&*x` can lend what `x` leads to. For any other `x`, the `*` does nothing.
            ExprKind::Unary(UnOp::Deref, x) => {
                let t = self.type_of(x);

                if is_rust(t.strip()) || matches!(t.strip(), Ty::Ptr(..)) {
                    return;
                }

                (x, "&*")
            }
            _ => (expr, "&"),
        };

        let sign = e.span.start..place.span.start;
        let mut w = CheckError::new("needless-borrow", &sign, "a call borrows this by itself");
        w.help = Some(format!("leave out the `{extra}`"));
        w.fix = Fix::replace(Applies::Machine, sign, "");
        self.notes.warnings.push(w);
    }

    /// `total == 0.3`. An `.ieee_eq` says that this is meant.
    pub(super) fn equal_floats(&mut self, span: &Span) {
        let mut w = CheckError::new("float-equality", span, "floats are rarely exactly equal after a calculation");
        w.help = Some(
            "`(a - b).abs < 0.001` allows a small difference, and `a.ieee_eq b` says that it has to be exact".into(),
        );
        self.notes.warnings.push(w);
    }

    /// `f &*x`, where `x` is a pointer of Rust that a call looks inside of.
    fn needless_stars(&mut self, e: E<'a>) {
        let mut pointer = e;

        while let ExprKind::Ref { expr, .. } | ExprKind::Unary(UnOp::Deref, expr) = &pointer.kind {
            pointer = expr;
        }

        let signs = if matches!(e.kind, ExprKind::Ref { .. }) { "&*" } else { "*" };
        let place = e.span.start..pointer.span.start;
        let mut w = CheckError::new("needless-borrow", &place, "a call looks inside this by itself");
        w.help = Some(format!("leave out the `{signs}`"));
        w.fix = Fix::replace(Applies::Machine, place, "");

        // `&*(*x)`
        if let Some(fix) = w.fix.as_mut().filter(|_| pointer.span.end < e.span.end) {
            let end = Fix::replace(Applies::Machine, pointer.span.end..e.span.end, "");
            fix.edits.extend(end.into_iter().flat_map(|end| end.edits));
        }

        self.notes.warnings.push(w);
    }
}
