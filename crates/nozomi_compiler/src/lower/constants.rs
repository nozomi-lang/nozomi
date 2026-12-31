//! Constants that a crate for Rust code has. A `pub const` there can be a number, text as
//! a `&str`, a list as a `&[T]`, and structs and enums of numbers. What needs memory of its
//! own is a function that gives it.

use super::*;
use crate::builtins::{int_neg, int_op};
use crate::check::int_range;
use crate::Whole;

impl<'a> Lowerer<'a> {
    pub(super) fn constant(&mut self, name: &str, span: &Span) -> (ListedFn, Option<Function>) {
        let (ty, value) = self.consts[name];
        self.start_names();
        self.cx = Ctx { scopes: vec![HashMap::new()], ..Ctx::default() };
        let x = self.constant_value(ty, value);
        let (core, ret) = (self.function_name(crate::link::short_name(name), ""), x.ty.clone());
        let constant = self.settled(&x, false);
        let listed = ListedFn { constant, ..ListedFn::new(core, vec![], ret, span) };

        if listed.constant.is_some() {
            return (listed, None);
        }

        let f = Function {
            name: listed.core.clone(),
            written: Some(crate::link::short_name(name).into()),
            generics: vec![],
            params: vec![],
            is_async: false,
            ret: x.ty.clone(),
            writes_borrow: false,
            span: x.span.clone(),
            body: x,
            lending: Lending::default(),
            closures: Closures::default(),
            functions: HashMap::new(),
            last_calls: HashSet::new(),
            split: 0,
            own_fields: OwnFields::Used,
        };
        (listed, Some(f))
    }

    /// The constants that nothing could work out before, for the start of `main`: if one stops, it
    /// does so there, whether the program uses it or not.
    pub(super) fn late_constants(&mut self) -> Vec<Stmt> {
        let scopes = std::mem::replace(&mut self.cx.scopes, vec![HashMap::new()]);
        let mut all = Vec::new();

        for name in self.t.late_constants.clone() {
            let (ty, value) = self.consts[&name];
            all.push(Stmt::Expr(self.constant_value(ty, value)));
        }

        self.cx.scopes = scopes;
        all
    }

    /// What a use of a constant is. If its type has a `&`, as in `[&String; 3]`, it holds borrows.
    pub(super) fn constant_value(&mut self, ty: Option<&Type>, value: E<'a>) -> Expr {
        let Some(ty) = ty.filter(|ty| borrows::has_borrow(ty)) else {
            let x = self.expr(value, None);
            return self.take(x);
        };

        let found = self.type_of(value);
        let want = self.with_borrows(ty, found);
        self.tail(value, &want)
    }

    /// The value without anything to work out, if Rust can have it as a constant. `in_type`:
    /// it is in a struct or an enum, whose text is a `String`.
    fn settled(&mut self, e: &Expr, in_type: bool) -> Option<Expr> {
        let kind = match &e.kind {
            Kind::Unit | Kind::Bool(_) | Kind::Int(_) | Kind::Char(_) | Kind::Float(_) | Kind::Limit(_) => {
                e.kind.clone()
            }
            Kind::Str(_) if !in_type => e.kind.clone(),
            Kind::Vector(xs) if !in_type => Kind::Vector(self.all_settled(xs, false)?),
            Kind::Tuple(xs) => Kind::Tuple(self.all_settled(xs, in_type)?),
            Kind::Variant(name, xs) if matches!(e.ty, Ty::Option(_)) => {
                Kind::Variant(name.clone(), self.all_settled(xs, in_type)?)
            }
            Kind::Variant(name, xs) if !self.has_box(&e.ty) => Kind::Variant(name.clone(), self.all_settled(xs, true)?),
            Kind::Struct(fields) if !self.has_box(&e.ty) && !self.crates.is_hidden(&e.ty) => {
                let settled = fields.iter().map(|(name, x)| Some((name.clone(), self.settled(x, true)?)));
                Kind::Struct(settled.collect::<Option<_>>()?)
            }
            // The fields by name first, then the variant with them in order.
            Kind::Block(stmts, Some(last)) if !self.has_box(&e.ty) => {
                let Kind::Variant(name, parts) = &last.kind else { return None };
                let mut fields = HashMap::new();

                for s in stmts {
                    let Stmt::Let { pat: Pat::Bind(name, ..), value, else_: None } = s else { return None };
                    fields.insert(name, self.settled(value, true)?);
                }

                let field = |x: &Expr| {
                    let x = if let Kind::Copy(x) | Kind::Move(x) = &x.kind { x } else { x };
                    if let Kind::Local(n) = &x.kind {
                        fields.remove(n)
                    } else {
                        None
                    }
                };
                Kind::Variant(name.clone(), parts.iter().map(field).collect::<Option<_>>()?)
            }
            Kind::Neg(x) => match (self.settled(x, in_type)?.kind, &e.ty) {
                (Kind::Int(n), Ty::Int(ty)) => Kind::Int(int_neg(n, ty)?),
                (Kind::Float(n), _) => Kind::Float(-n),
                _ => return None,
            },
            Kind::Arith(op, a, b, _) => {
                let [a, b] = [a, b].map(|x| self.settled(x, in_type));
                Kind::Int(whole(*op, &a?, &b?)?)
            }
            _ => return None,
        };
        Some(Expr { kind, ..e.clone() })
    }
    fn all_settled(&mut self, xs: &[Expr], in_type: bool) -> Option<Vec<Expr>> {
        xs.iter().map(|x| self.settled(x, in_type)).collect()
    }
    fn has_box(&mut self, t: &Ty) -> bool {
        self.variants(t).iter().flat_map(|v| &v.fields).any(|f| f.boxed)
    }
}

/// `a op b` on two whole numbers, unless it overflows.
pub(crate) fn whole(op: BinOp, a: &Expr, b: &Expr) -> Option<Whole> {
    let Ty::Int(ty) = a.ty else { return None };
    let limit = |e: &Expr| match &e.kind {
        Kind::Int(n) => Some(*n),
        Kind::Limit("MIN") => Some(int_range(ty).0),
        Kind::Limit("MAX") => Some(int_range(ty).1),
        _ => None,
    };
    int_op(op, limit(a)?, limit(b)?, ty)
}
