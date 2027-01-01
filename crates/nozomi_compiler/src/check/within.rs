//! `within` around a future of a Rust crate. Such a future can't say that it was stopped, so a Result
//! around what it gives does.

use super::*;
use crate::ast::Type;
use crate::link::STOPPED;
use crate::rust_crates::is_foreign;

impl Checker<'_> {
    /// `within d work`, or `d |> within work`.
    pub(super) fn note_within(&mut self, f: &Expr, work: &Expr) {
        let of_this = |d: &Deferred| matches!(d, Deferred::Within { span, .. } if *span == f.span);
        let Some(at) = self.deferred.iter().position(of_this) else { return };
        let waits = self.is_future_of_crate(work);

        if let Deferred::Within { is_of_crate, .. } = &mut self.deferred[at] {
            *is_of_crate = waits;
        }
    }

    /// Does a function of a crate give this future, or is it a name for one?
    pub(super) fn is_future_of_crate(&mut self, e: &Expr) -> bool {
        match &e.kind {
            ExprKind::Call(f, _) => self.is_future_of_crate(f),
            ExprKind::Binary(BinOp::Pipe, _, step) => self.is_future_of_crate(step),
            ExprKind::Closure { body, .. } => self.is_future_of_crate(body),
            ExprKind::Name(name) if name.starts_with("Rust.") => {
                let (of, name) = name.rsplit_once('.').expect("it has one");
                self.own_method(of, name).is_none_or(is_foreign)
            }
            ExprKind::Name(name) => {
                self.lookup(name).and_then(|binding| binding.of_let).is_some_and(|i| self.lets[i].waits)
            }
            ExprKind::Field(of, name) => match &of.kind {
                // `Shop.open`
                ExprKind::Name(of) if of.starts_with("Rust.") => self.own_method(of, name).is_some_and(is_foreign),
                _ => self.known(of).is_some_and(|of| self.is_method_of_crate(of, name)),
            },
            _ => false,
        }
    }

    fn own_method(&self, of: &str, name: &str) -> Option<&FnDef> {
        let (_, id) = self.methods.get(of)?.iter().find(|(m, _)| m == name)?;
        Some(self.node_def(*id))
    }

    /// Is this method one of a crate? An `Arc<Shop>` leads to those of a `Shop` too.
    fn is_method_of_crate(&mut self, mut of: Ty, name: &str) -> bool {
        while let Ty::Con(n, _) = &of {
            if let Some(def) = self.own_method(n, name) {
                return is_foreign(def);
            }

            let Some(behind) = self.rust_target(&of, &(0..0)) else { return false };
            of = behind;
        }

        false
    }

    /// Is it a Result whose error can be a `Stopped`?
    pub(super) fn has_place_for_stopped(&mut self, t: &Ty, span: &Span) -> bool {
        let Ty::Con(result, parts) = self.resolve(t) else { return false };
        let Some(Ty::Con(error, args)) = parts.get(1).filter(|_| result == "Result").map(|e| self.resolve(e)) else {
            return false;
        };

        if error == STOPPED || error == "Error" {
            return true;
        }

        let Some(info) = self.enums.get(&error) else { return false };
        let map: HashMap<String, Ty> = info.params.iter().cloned().zip(args).collect();
        let froms: Vec<Type> = info.variants.iter().filter(|v| v.from).flat_map(|v| v.payload.clone()).collect();
        froms.iter().any(|t| matches!(self.conv_type(t, &map, span), Ty::Con(n, _) if n == STOPPED))
    }
}
