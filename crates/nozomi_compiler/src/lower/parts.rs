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

impl<'a> Lowerer<'a> {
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

    /// An index, which can be a range without an end.
    pub(super) fn places(&mut self, i: &'a crate::ast::Expr) -> Expr {
        match &i.kind {
            ExprKind::Range { start, end, .. } if matches!(end.kind, ExprKind::End) => places_from(self.scalar(start)),
            _ if matches!(self.type_of(i), Ty::Range(_)) => self.scalar(i),
            _ => self.expr(i, None),
        }
    }

    /// `&mut xs[2..5]`, for the calls that can change a part.
    pub(super) fn borrow_part_mut(&mut self, part: Expr) -> Expr {
        let part = place_of_part(part);
        let mut whole = &part;

        while let (true, Kind::Index(of, _)) = (is_changed_part(whole), &whole.kind) {
            whole = of;
        }

        self.need_mut(whole);
        self.temp_mut(part)
    }

    /// The same for an argument, if it is one.
    pub(super) fn given_part(&mut self, a: &Arg<'a>) -> Option<Expr> {
        let Arg::Ast(e) = a else { return None };
        let ExprKind::Ref { mutable: true, expr } = &e.kind else { return None };
        let ExprKind::Index(_, places) = &expr.kind else { return None };

        if !matches!(self.type_of(places), Ty::Range(_)) || !matches!(self.type_of(expr), Ty::Vector(_)) {
            return None;
        }

        let part = self.expr(expr, None);
        Some(if is_part_of_vector(&part) { self.borrow_part_mut(part) } else { self.temp_mut(part) })
    }
}

pub(super) fn is_part_of_vector(e: &Expr) -> bool {
    is_part(e) && matches!(e.ty, Ty::Vector(_)) || is_changed_part(e)
}

/// A part that is changed is a place as `xs[2]` is, with a range for the index.
fn place_of_part(part: Expr) -> Expr {
    let Kind::Std(name, xs) = part.kind else { return part };
    let [vector, places] = <[Expr; 2]>::try_from(xs).expect("a Vector and a range");

    let vector = match vector.kind {
        Kind::Ref(place) => *place,
        _ => deref(vector),
    };

    let vector = if is_part_of_vector(&vector) { place_of_part(vector) } else { vector };

    let places = if name == "vector.part_from" { places_from(places) } else { places };
    ex(Kind::Index(bx(vector), bx(places)), part.ty, &part.span)
}

/// The `2..` of `xs[2..]`.
pub(super) fn places_from(start: Expr) -> Expr {
    let (ty, span) = (Ty::Range(bx(start.ty.clone())), start.span.clone());
    ex(Kind::Std("places.from", vec![start]), ty, &span)
}
