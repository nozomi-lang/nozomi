//! A part of a Vector, `xs[2..5]`. It is a place inside `xs`, so nothing is
//! copied until something needs a Vector of its own.

use super::*;

/// Is the second one of these a text like `"#{x}, "`, whose values are all numbers or
/// the like? It can then be written straight into the first one. Other values might
/// borrow that very text.
pub(super) fn writes_scalars(xs: &[Expr]) -> bool {
    let [_, Expr { kind: Kind::Ref(text), .. }] = xs else { return false };
    let Kind::Format(parts) = &text.kind else { return false };
    let scalar = |t: &Ty| matches!(t.strip(), Ty::Int(_) | Ty::Float(_) | Ty::Char | Ty::Bool);
    parts.iter().all(|p| !matches!(p, Part::Hole(x, _) if !scalar(&x.ty)))
}

impl Lowerer<'_> {
    pub(super) fn indexes_text(&self, n: &str) -> bool {
        self.method_of(n, "index_text").is_some_and(|d| self.library.iter().any(|r| r.contains(&d.span.start)))
    }

    /// A library collection with a text field can finish a push after
    /// formatting straight into it.
    pub(super) fn write_text(&mut self, n: &str, base: Ty, call: Expr) -> Expr {
        let Kind::Call(_, xs) = &call.kind else { return call };

        if !writes_scalars(xs) {
            return call;
        }

        let Some(finish) = self.method_of(n, "finish_push") else { return call };
        let (f, _, _) = self.instance(finish, Some(n.into()), None, vec![base], None);
        let write = ex(Kind::Std("string.write", xs.clone()), xs[0].ty.clone(), &call.span);
        ex(Kind::Call(f, vec![write]), Ty::Unit, &call.span)
    }

    pub(super) fn index_text(&mut self, b: Expr, i: Expr, span: &Span) -> Expr {
        let Ty::Named(n, _) = b.ty.strip() else { unreachable!() };
        let def = self.method_of(n, "index_text").unwrap();
        let actual = vec![b.ty.strip().clone(), i.ty.clone()];
        let (name, _, ret) = self.instance(def, Some(n.clone().into()), None, actual, None);
        let bounds = ex(Kind::Call(name, vec![self.borrow(b), i]), ret, span);
        let part = ex(Kind::Std("string.part", vec![bounds]), Ty::Str, span);
        self.borrow(part)
    }

    /// `xs[2..5]`, or `xs[2..]`. Of a Vector that nothing else has, the rest is
    /// dropped.
    pub(super) fn part_of(&mut self, vector: Expr, places: Expr, to_the_end: bool, span: &Span) -> Expr {
        let ty = vector.ty.clone();

        let (vector, names) = if is_place(&vector) {
            (self.borrow(vector), ["vector.part", "vector.part_from"])
        } else {
            (vector, ["vector.cut", "vector.cut_from"])
        };

        ex(Kind::Std(names[to_the_end as usize], vec![vector, places]), ty, span)
    }
}
