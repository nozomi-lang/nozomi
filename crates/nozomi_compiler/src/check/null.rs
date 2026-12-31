//! `null` and `undefined`, and what other languages ask with them: `x === null`, `x is None`.

use super::names::refs_expr;
use super::{con, Checker, Ty};
use crate::ast::{BinOp, Expr, ExprKind, Span};
use crate::fix::{Applies, Edit, Fix};

pub(super) const WORDS: [&str; 5] = ["null", "nil", "undefined", "NULL", "nullptr"];
const MISSING: &str = "a value that is missing is `None`";
pub(super) const IS_THERE: &str = "`.is_none` says that a value is missing, and `.is_some` that it is there";

/// `x == null`
struct Question<'a> {
    of: &'a Expr,
    /// The `null`.
    word: Span,
    is_none: bool,
}

impl<'a> Checker<'a> {
    pub(super) fn is_null(&self, e: &Expr) -> bool {
        matches!(&e.kind, ExprKind::Name(n) if WORDS.contains(&n.as_str()) && self.lookup(n).is_none())
    }

    fn question(&self, e: &'a Expr) -> Option<Question<'a>> {
        match &e.kind {
            ExprKind::Binary(op @ (BinOp::Eq | BinOp::Ne), a, b) => {
                let (of, word) = match (self.is_null(a), self.is_null(b)) {
                    (false, true) => (a, b),
                    (true, false) => (b, a),
                    _ => return None,
                };
                Some(Question { of, word: word.span.clone(), is_none: *op == BinOp::Eq })
            }
            ExprKind::Call(of, args) => {
                let is = |i: usize, word: &str| {
                    args.get(i).is_some_and(|a| matches!(&a.value.kind, ExprKind::Name(n) if n == word))
                };
                let is_none = args.len() == 2;
                let is_question = is(0, "is") && (is_none || args.len() == 3 && is(1, "not"));
                let last = &args.last()?.value;
                (is_question && is(args.len() - 1, "None") && self.lookup("is").is_none()).then(|| Question {
                    of,
                    word: args[0].value.span.start..last.span.end,
                    is_none,
                })
            }
            _ => None,
        }
    }

    /// `x == None` needs no `==` of what is in it as `x.is_none`.
    pub(super) fn asks_for_none(&self, e: &Span) -> Option<Fix> {
        self.none_compared.get(e).and_then(|(of, method)| Fix::asks(e, of, method))
    }

    /// Asks whether an Option has a value as we do.
    #[inline(never)]
    pub(super) fn asks_for_null(&mut self, e: &'a Expr) -> Option<Ty> {
        if let ExprKind::Binary(op @ (BinOp::Eq | BinOp::Ne), a, b) = &e.kind {
            let is_none = |e: &Expr| matches!(&e.kind, ExprKind::Name(n) if n == "None");

            if is_none(a) != is_none(b) {
                let of = if is_none(a) { b } else { a };
                let method = if *op == BinOp::Eq { "is_none" } else { "is_some" };
                self.none_compared.insert(e.span.clone(), (of.span.clone(), method));
                return None;
            }
        }

        let Question { of, word, is_none } = self.question(e)?;
        let t = self.infer(of);
        let found = self.resolve(&t);
        let shown = self.show(&found);
        let method = if is_none { "is_none" } else { "is_some" };
        let is_word = matches!(e.kind, ExprKind::Call(..));
        let message = if is_word { "Nozomi has no `is` operator" } else { MISSING };
        let error = self.error("unknown-name", &word, message);

        match &found {
            Ty::Con(name, _) if matches!(name.as_str(), "Ptr" | "MutPtr" | "ConstPtr") => {
                error.help = Some("a pointer says it with `.is_null`".into());
            }
            Ty::Con(name, _) if name != "Option" => {
                error.help =
                    Some(format!("a `{shown}` is always there: where it can be missing, its type is `{shown}?`"));
            }
            Ty::Error => error.help = Some(IS_THERE.into()),
            _ => {
                error.help = Some(IS_THERE.into());
                error.fix = Fix::asks(&e.span, &of.span, method);
            }
        }

        Some(con("bool"))
    }

    /// `if best !== undefined { … best.name … }`, where `best` is what is in it. Says so, and gives
    /// the type that it has in there.
    #[inline(never)]
    pub(super) fn has_value_inside(&mut self, cond: &'a Expr, then: &'a Expr) -> Option<(String, Ty)> {
        let Question { of, word, is_none: false } = self.question(cond)? else { return None };
        let ExprKind::Name(name) = &of.kind else { return None };
        let mut names = Vec::new();
        refs_expr(then, &mut names, &mut Vec::new());

        if !names.contains(name) {
            return None;
        }

        let t = self.infer(of);
        let Ty::Con(option, held) = self.resolve(&t) else { return None };

        if option != "Option" {
            return None;
        }

        let error = self.error("unknown-name", &word, MISSING);
        error.help = Some(format!("write `if let Some {name} = {name} then`: inside it, `{name}` is there"));
        error.fix = Fix::if_there(&cond.span, name, &then.span);
        Some((name.clone(), held[0].clone()))
    }

    /// `item < low` of `low === null || item < low`, where `low` is what is in it.
    #[inline(never)]
    pub(super) fn after_question(&mut self, op: BinOp, asked: &'a Expr, e: &'a Expr) -> Ty {
        let known = self.known_after(op, asked, e);
        self.with_value(known, |c| c.infer(e))
    }

    fn known_after(&mut self, op: BinOp, asked: &'a Expr, e: &'a Expr) -> Option<(String, Ty)> {
        // The last one of `a && b !== null && …`.
        let last = match &asked.kind {
            ExprKind::Binary(same, _, last) if *same == op => last,
            _ => asked,
        };
        let Question { of, is_none, .. } = self.question(last)?;
        let ExprKind::Name(name) = &of.kind else { return None };
        let (mut places, mut names) = (Vec::new(), Vec::new());
        places_of(name, e, &mut places);
        refs_expr(e, &mut names, &mut Vec::new());

        if is_none != (op == BinOp::Or) || places.is_empty() {
            return None;
        }

        // One in a closure or a block is another matter.
        if places.len() != names.iter().filter(|n| *n == name).count() {
            return None;
        }

        let t = self.infer(of);
        let Ty::Con(option, held) = self.resolve(&t) else { return None };
        let held = self.resolve(held.first()?);

        if option != "Option" || !matches!(held, Ty::Var(_)) && !self.is_copied(&held) {
            return None;
        }

        self.known_there.push((name.clone(), places, held.clone()));
        Some((name.clone(), held))
    }

    fn is_copied(&self, t: &Ty) -> bool {
        self.is_number(t) || matches!(t, Ty::Con(name, _) if name == "bool" || name == "char")
    }

    /// Where a name was the value in an Option, as in TypeScript, and is the Option here.
    pub(super) fn take_known_out(&mut self) {
        for (name, places, held) in std::mem::take(&mut self.known_there) {
            let held = self.resolve(&held);

            if held == Ty::Error {
                continue;
            }

            let is_copied = self.is_copied(&held);
            let message = format!("the question before this doesn't take the value out of `{name}`");
            let e = self.error("type-mismatch", &places[0], message);
            e.label = Some("this is still the Option".into());

            if is_copied {
                e.help = Some(format!("`{name}.unwrap` is the value: the question says that it is there"));
                let edit = |at: &Span| Edit { span: at.end..at.end, new: ".unwrap".into(), from: None, after: None };
                e.fix = Some(Fix { applies: Applies::Machine, edits: places.iter().map(edit).collect() });
            } else {
                e.help = Some(format!("`if let Some {name} = {name} then … else …` gives the value a name"));
            }
        }
    }

    pub(super) fn with_value<T>(&mut self, value: Option<(String, Ty)>, check: impl FnOnce(&mut Self) -> T) -> T {
        let Some((name, t)) = value else { return check(self) };
        self.scopes.push(Default::default());
        self.bind(&name, t);
        let result = check(self);
        self.scopes.pop();
        result
    }
}

/// Where `e` has this name, apart from its closures and blocks.
fn places_of(name: &str, e: &Expr, places: &mut Vec<Span>) {
    match &e.kind {
        ExprKind::Name(n) if n == name => places.push(e.span.clone()),
        ExprKind::Field(of, _) | ExprKind::Unary(_, of) => places_of(name, of, places),
        ExprKind::Binary(_, a, b) | ExprKind::Index(a, b) => {
            places_of(name, a, places);
            places_of(name, b, places);
        }
        ExprKind::Call(f, args) => {
            places_of(name, f, places);
            args.iter().for_each(|a| places_of(name, &a.value, places));
        }
        _ => {}
    }
}
