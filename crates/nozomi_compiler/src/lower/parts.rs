//! A part of a Vector, `xs[2..5]`. It is a place inside `xs`, so nothing is
//! copied until something needs a Vector of its own.

use super::*;

/// The same part as a Vector of its own. Its items can be copied.
pub(super) fn copied(part: Expr) -> Expr {
    let Kind::Std(name, xs) = part.kind else { unreachable!() };
    let name = if name == "vector.part" { "vector.slice" } else { "vector.slice_from" };
    Expr { kind: Kind::Std(name, xs), ..part }
}

/// A part that is lent as a Vector needs a header, which only lasts until the
/// end of the statement. What is borrowed from its items can last longer, if
/// the header itself can't be in there.
fn lend_items(e: &mut Expr) {
    let Kind::Ref(p) = &e.kind else { return };

    if !is_part(p) || p.ty == Ty::Str {
        return;
    }

    let Kind::Std(name, xs) = p.kind.clone() else { unreachable!() };
    e.kind = Kind::Std(if name == "vector.part" { "vector.lent" } else { "vector.lent_from" }, xs);
}

/// Is the second one of these a text like `"#{x}, "`, whose values are all numbers or
/// the like? It can then be written straight into the first one. Other values might
/// borrow that very text.
pub(super) fn writes_scalars(xs: &[Expr]) -> bool {
    let [_, Expr { kind: Kind::Ref(text), .. }] = xs else { return false };
    let Kind::Format(parts) = &text.kind else { return false };
    let scalar = |t: &Ty| matches!(t.strip(), Ty::Int(_) | Ty::Float(_) | Ty::Char | Ty::Bool);
    parts.iter().all(|p| !matches!(p, Part::Hole(x, _) if !scalar(&x.ty)))
}

/// Is it `&xs[2..5]`?
pub(super) fn is_part_borrow(e: &Expr) -> bool {
    matches!(&e.kind, Kind::Ref(p) if is_part(p))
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
            (self.borrow_items(vector), ["vector.part", "vector.part_from"])
        } else {
            (vector, ["vector.cut", "vector.cut_from"])
        };

        ex(Kind::Std(names[to_the_end as usize], vec![vector, places]), ty, span)
    }

    /// A borrow of a Vector that only its items are read from.
    pub(super) fn borrow_items(&mut self, vector: Expr) -> Expr {
        let mut borrow = self.borrow(vector);
        lend_items(&mut borrow);
        borrow
    }

    /// Can something of this type have a borrow of a `vector` in it?
    pub(super) fn keeps(&mut self, t: &Ty, vector: &Ty, seen: &mut Vec<Ty>) -> bool {
        match t {
            Ty::Ref(t) | Ty::RefMut(t) if **t == *vector => true,
            Ty::Ref(t) | Ty::RefMut(t) | Ty::Vector(t) | Ty::Option(t) | Ty::Ptr(t, _) => self.keeps(t, vector, seen),
            Ty::Map(a, b) | Ty::Result(a, b) => self.keeps(a, vector, seen) || self.keeps(b, vector, seen),
            Ty::Tuple(ts) => ts.iter().any(|t| self.keeps(t, vector, seen)),
            // A future has all that it was made with, and a task too.
            Ty::Fn(..) | Ty::Stored(_) | Ty::Future(_) | Ty::Tasks(_) => true,
            Ty::Named(n, _) if is_rust(t) || is_dyn(n) => true,
            Ty::Named(..) if !seen.contains(t) => {
                seen.push(t.clone());
                let fields: Vec<Ty> = self.variants(t).into_iter().flat_map(|v| v.fields).map(|f| f.ty).collect();
                fields.iter().any(|t| self.keeps(t, vector, seen))
            }
            _ => false,
        }
    }

    /// The arguments of a call whose result can't have the header of a part.
    pub(super) fn lend_parts(&mut self, args: &mut [Expr], result: &Ty) {
        for i in 0..args.len() {
            if is_part_borrow(&args[i]) && !self.stays(args, i, result) {
                lend_items(&mut args[i]);
            }
        }
    }
    /// Can the borrow in `args[i]` be somewhere after a call that gives a `result`?
    pub(super) fn stays(&mut self, args: &[Expr], i: usize, result: &Ty) -> bool {
        let of = args[i].ty.strip().clone();
        // `jobs.try_send job` keeps the job, though it only borrows the channel.
        let mut can_store = |t: &Ty| !matches!(t, Ty::Ref(t) if !self.has_pointer(t, &mut Vec::new()));
        let others: Vec<Ty> = args.iter().map(|a| a.ty.clone()).filter(|t| can_store(t)).collect();
        let mut all = others.iter().map(Ty::strip).chain([result]);
        all.any(|t| self.keeps(t, &of, &mut Vec::new()))
    }
    fn has_pointer(&mut self, t: &Ty, seen: &mut Vec<Ty>) -> bool {
        match t {
            Ty::Ptr(..) => true,
            Ty::Named(n, _) if is_rust(t) || is_dyn(n) => true,
            Ty::Named(..) if !seen.contains(t) => {
                seen.push(t.clone());
                self.variants(t).into_iter().flat_map(|v| v.fields).any(|f| self.has_pointer(&f.ty, seen))
            }
            Ty::Ref(t) | Ty::RefMut(t) | Ty::Vector(t) | Ty::Option(t) => self.has_pointer(t, seen),
            Ty::Map(a, b) | Ty::Result(a, b) => self.has_pointer(a, seen) || self.has_pointer(b, seen),
            Ty::Tuple(ts) => ts.iter().any(|t| self.has_pointer(t, seen)),
            _ => false,
        }
    }
}
