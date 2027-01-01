//! Operators and methods of the SIMD types.

use super::*;
use crate::lanes;

impl<'a> Checker<'a> {
    pub(super) fn lanes_of(&self, t: &Ty) -> Option<(String, &'static str)> {
        let Ty::Con(name, _) = self.resolve(t) else { return None };
        lanes(&name).map(|(of, _)| (name, of))
    }

    /// `a op b`, if one of them has lanes.
    pub(super) fn lanes_operator(&mut self, op: BinOp, a: &Ty, b: &Ty, span: &Span) -> Option<Ty> {
        use BinOp::*;
        let (name, of) = self.lanes_of(a).or_else(|| self.lanes_of(b))?;
        let one = [a, b].into_iter().find(|t| match self.resolve(t) {
            Ty::Con(n, _) => n == of,
            Ty::Var(v) => self.vars[v as usize].kind != Kind::Any,
            _ => false,
        });

        if let Some(one) = one {
            let one = self.show(one);
            let e = self.error("type-mismatch", span, format!("`{}` needs two `{name}`, found one `{one}`", op.text()));
            e.help = Some(format!("`{name}.all x` has the same number in every lane"));
            return Some(con(&name));
        }

        self.expect(a, b, span);

        if matches!(op, Eq | Ne | Lt | Le | Gt | Ge) {
            let method = match op {
                Eq | Ne => "equal",
                Lt | Ge => "less",
                _ => "greater",
            };

            let e = self.error(
                "type-mismatch",
                span,
                format!("`{}` gives one answer, but a `{name}` needs one for each lane", op.text()),
            );

            if of != "bool" {
                let call = format!("a.{method} b");
                let call = if matches!(op, Ne | Le | Ge) { format!("!({call})") } else { call };
                e.help = Some(format!("`{call}` answers for each lane, and `.any` or `.all` makes that one `bool`"));
            }

            return Some(con("bool"));
        }

        if !lanes::has_operator(of, op) {
            self.error("type-mismatch", span, format!("a `{name}` has no `{}`", op.text()));
        }

        self.int_ops.push((span.clone(), con(of)));
        Some(con(&name))
    }

    /// `-a` or `!a`, if it has lanes.
    pub(super) fn lanes_prefix(&mut self, op: UnOp, a: &Ty, span: &Span) -> Option<Ty> {
        let (name, of) = self.lanes_of(a)?;

        let (sign, fine) = match op {
            UnOp::Neg => ("-", lanes::has_neg(of)),
            UnOp::Not => ("!", lanes::has_not(of)),
            UnOp::Deref => return None,
        };

        if !fine {
            self.error("type-mismatch", span, format!("a `{name}` has no `{sign}`"));
        }

        self.int_ops.push((span.clone(), con(of)));
        Some(con(&name))
    }

    pub(super) fn lanes_method(&mut self, ty: &str, name: &str, span: &Span) -> Option<(Vec<FnParam>, Ty)> {
        let sig = lanes::method(ty, name)?;
        let Ty::Fn(params, ret) = self.sig(&sig, span) else { unreachable!() };

        if let Some(need) = lanes::needs(ty, name) {
            self.need(&ret, &need, span);
        }

        if let Some((of, _)) = lanes(ty) {
            self.int_ops.push((span.clone(), con(of)));
        }

        Some((params, *ret))
    }

    pub(super) fn lanes_function(&mut self, ty: &str, name: &str, span: &Span) -> Option<Ty> {
        let sig = self.sig(&lanes::function(ty, name)?, span);

        if let (Some(need), Ty::Fn(params, _)) = (lanes::needs(ty, name), &sig) {
            self.need(&params[0].ty, &need, span);
        }

        Some(sig)
    }
}
