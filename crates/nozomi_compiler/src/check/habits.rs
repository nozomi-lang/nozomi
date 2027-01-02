//! What Python has a word for, and what needs one here: `not x`, `range(10)`, and `total = 0` for
//! a new name.

use super::expressions::ends_line;
use super::hints::{nearest, own_word, word_of_others};
use super::other_languages::path;
use super::{con, Checker, Kind, Ty, INTS};
use crate::arguments::distance;
use crate::ast::{Arg, BinOp, Expr, ExprKind, Pat, PatKind, Span};
use crate::fix::{Applies, Edit, Fix, BEFORE_NAME};
use nozomi_syntax::templates::STAYS_ON_LINE;

fn edits(all: Vec<(Span, &str)>) -> Option<Fix> {
    let edit = |(span, new): (Span, &str)| Edit { span, new: new.into(), from: None, after: None };
    Some(Fix { applies: Applies::Machine, edits: all.into_iter().map(edit).collect() })
}

/// `cuont` for `count`, but not `names` beside a `name`, or `x2` beside an `x1`.
fn is_typo(name: &str, near: &str) -> bool {
    let is_plural = name.strip_suffix('s') == Some(near) || near.strip_suffix('s') == Some(name);
    let has_number = name.ends_with(|c: char| c.is_ascii_digit());
    name.len() > 3 && !is_plural && !has_number && distance(name, near) == 1
}

/// `len(xs)`, `xs.length` and the others that give a whole number, if `e` has one on its outside.
fn whole_of_theirs(e: &Expr) -> Option<&Span> {
    match &e.kind {
        ExprKind::Binary(_, a, b) => whole_of_theirs(a).or_else(|| whole_of_theirs(b)),
        ExprKind::Call(f, _) => match &f.kind {
            ExprKind::Name(name) if matches!(&**name, "len" | "sum" | "max" | "min" | "abs") => Some(&e.span),
            _ => None,
        },
        ExprKind::Field(_, name) if name == "length" => Some(&e.span),
        _ => None,
    }
}

pub(super) const NO_LOOP_OVER_TEXT: &str = "a String can't be looped over directly";
pub(super) const WHOLE: &str =
    "Between whole numbers, `/` gives a whole number: `f64.from a / f64.from b` gives a fraction";

impl<'a> Checker<'a> {
    fn is_call_of(&self, f: &Expr, word: &str) -> bool {
        matches!(&f.kind, ExprKind::Name(name) if name == word) && self.lookup(word).is_none()
    }

    /// `total = 0` where nothing has that name yet. The name is there from now on, so that the
    /// missing `let` is one error.
    #[inline(never)]
    pub(super) fn first_value(&mut self, target: &Expr, op: Option<BinOp>, value: &'a Expr) -> bool {
        let ExprKind::Name(name) = &target.kind else { return false };

        if op.is_some() || name == "_" || !self.is_new_name(name) {
            return false;
        }

        let e = self.error("unknown-name", &target.span, format!("`{name}` is new here, so it needs a `let`"));
        e.help = Some(format!("write `let {name} = …`"));
        e.fix = Fix::insert(Applies::Machine, target.span.start, "let ");
        let t = self.infer(value);
        self.bind(name, t);

        if self.gives_whole(value) {
            self.may_want_a_fraction(&target.span);
        }

        self.first_values.insert(name.clone(), target.span.clone());
        true
    }

    /// A name that gets another value later needs a `let mut`.
    pub(super) fn changes_first_value(&mut self, changed: &Expr) {
        let ExprKind::Name(name) = &changed.kind else { return };
        let Some(at) = self.first_values.remove(name) else { return };

        if let Some(e) = self.errors.iter_mut().find(|e| e.span == at && e.code == "unknown-name") {
            let applies = e.fix.as_ref().map_or(Applies::Machine, |fix| fix.applies);
            e.help = Some(format!("write `let mut {name} = …`: it changes later"));
            e.fix = Fix::insert(applies, at.start, "let mut ");

            if applies == Applies::Maybe {
                self.may_want_a_fraction(&at);
            }
        }
    }

    /// `for c in text` goes over the characters in Python, Go and JavaScript. One that is called
    /// `line` was meant to be something else.
    #[inline(never)]
    pub(super) fn goes_over_characters(&mut self, errors: usize, pat: &Pat, text: &Expr) {
        let PatKind::Bind { name, .. } = &pat.kind else { return };

        if ["line", "word", "byte", "b", "w", "l"]
            .iter()
            .any(|one| *one == name || one.len() > 1 && name.starts_with(one))
        {
            return;
        }

        let is_it = |e: &&mut super::CheckError| e.span == text.span && e.message == NO_LOOP_OVER_TEXT;

        if let Some(e) = self.errors[errors..].iter_mut().find(is_it) {
            e.fix = Fix::replace(Applies::Machine, text.span.clone(), format!("{BEFORE_NAME}chars"));
        }
    }

    /// `cout << "a" << n << endl` of C++ is one mistake.
    #[inline(never)]
    pub(super) fn writes_like_c(&mut self, chain: (&'a Expr, &'a Expr)) -> bool {
        let (mut first, mut values) = (chain.0, vec![chain.1]);

        while let ExprKind::Binary(BinOp::Shl, before, value) = &first.kind {
            first = before;
            values.push(value);
        }

        let Some(name) = path(first) else { return false };
        let is_known = self.lookup(name.split('.').next().unwrap_or_default()).is_some();
        let word = match name.trim_start_matches("std.") {
            "cout" => "print",
            "cerr" => "eprint",
            _ => return false,
        };

        if is_known {
            return false;
        }

        let is_end = |e: &Expr| path(e).is_some_and(|name| matches!(name.trim_start_matches("std."), "endl" | "flush"));
        let is_over = is_end(values[0]) || matches!(values[0].kind, ExprKind::Str(_)) && ends_line(values[0]);
        values.into_iter().filter(|value| !is_end(value)).for_each(|value| drop(self.infer(value)));

        let help = match is_over {
            true => format!("write `{word} \"#{{a}} and #{{b}}\"`, with all of the line in one text"),
            false => STAYS_ON_LINE.to_string(),
        };
        let e = self.error("unknown-name", &first.span, format!("`{name}` is not defined"));
        e.help = Some(help);
        true
    }

    /// Is there a `/` between two whole numbers in this? Python and JavaScript give a fraction.
    pub(super) fn gives_whole(&self, value: &Expr) -> bool {
        let ExprKind::Binary(op, a, b) = &value.kind else { return false };
        let is_whole = |e: &Expr| {
            let t = self.expr_types.get(&(e as *const Expr)).map(|t| self.resolve(t));
            t.is_some_and(|t| match t {
                Ty::Var(v) => self.vars[v as usize].kind == Kind::Int,
                Ty::Con(name, _) => INTS.contains(&&*name),
                _ => false,
            })
        };

        *op == BinOp::Div && is_whole(a) && is_whole(b) || self.gives_whole(a) || self.gives_whole(b)
    }

    /// The edit for the error at `span` would make a whole number of a fraction, so it is only shown.
    fn may_want_a_fraction(&mut self, span: &Span) {
        let Some(e) = self.errors.iter_mut().rev().find(|e| e.span == *span) else { return };
        let help = e.help.take().unwrap_or_default();
        e.help = Some(format!("{help}. {WHOLE}"));
        e.fix.iter_mut().for_each(|fix| fix.applies = Applies::Maybe);
    }

    /// `len(grades) / 2`: a half in Python, and a whole number in Go.
    #[inline(never)]
    pub(super) fn divides_theirs(&mut self, a: &Expr, b: &Expr, types: [&Ty; 2], errors: usize) {
        if types.into_iter().any(|t| self.is_float(t)) {
            return;
        }

        let Some(span) = whole_of_theirs(a).or_else(|| whole_of_theirs(b)) else { return };
        let is_it = |e: &&super::CheckError| e.span.start >= span.start && e.span.end <= span.end && e.fix.is_some();
        let found = self.errors[errors..].iter().find(is_it).map(|e| e.span.clone());

        if let Some(at) = found {
            self.may_want_a_fraction(&at);
        }
    }

    fn is_new_name(&self, name: &str) -> bool {
        let variables = self.scopes.iter().flat_map(|s| s.keys().map(String::as_str));

        self.lookup(name).is_none()
            && !self.is_own_field(name)
            && !super::null::WORDS.contains(&name)
            && word_of_others(name).is_none()
            && own_word(name).is_none()
            && !nearest(name, variables).is_some_and(|near| is_typo(name, near))
    }

    /// `not x`, and `not x == y`, which asks about all of it.
    #[inline(never)]
    pub(super) fn word_not(&mut self, e: &'a Expr) -> Option<Ty> {
        let (call, is_compared) = match &e.kind {
            ExprKind::Binary(op, a, _) if op.is_comparison() => (&**a, true),
            _ => (e, false),
        };
        let ExprKind::Call(word, args) = &call.kind else { return None };

        if !self.is_call_of(word, "not") {
            return None;
        }

        let value = &args.first()?.value;
        let is_one = args.len() == 1 && !is_compared;
        let mut fix = if is_one {
            edits(vec![(word.span.start..value.span.start, "(!)")])
        } else {
            edits(vec![(word.span.start..value.span.start, "(!()"), (e.span.end..e.span.end, ")")])
        };
        let mut help = "write `!` before the value, as in `!ready` or `!(a && b)`";

        if is_one {
            let t = self.infer(value);

            match self.resolve(&t) {
                Ty::Con(name, _) if name == "Option" => {
                    help = super::null::IS_THERE;
                    fix = Fix::asks(&e.span, &value.span, "is_none");
                }
                Ty::Con(name, _) if matches!(name.as_str(), "String" | "Vector" | "Map" | "Set") => {
                    help = "`.is_empty` says that nothing is in it";
                    fix = Fix::asks(&e.span, &value.span, "is_empty");
                }
                _ => {}
            }
        }

        let e = self.error("unknown-name", &word.span, "`not` is not defined");
        (e.help, e.fix) = (Some(help.into()), fix);
        Some(con("bool"))
    }

    /// `a xor b`
    #[inline(never)]
    pub(super) fn word_xor(&mut self, e: &'a Expr) -> Option<Ty> {
        let ExprKind::Call(f, args) = &e.kind else { return None };
        let word = args.iter().position(|arg| arg.label.is_none() && self.is_call_of(&arg.value, "xor"))?;

        if word + 1 == args.len() {
            return None;
        }

        let left = self.infer(f);
        let others = args.iter().enumerate().filter(|(i, _)| *i != word);
        let types: Vec<Ty> = others.map(|(_, arg)| self.infer(&arg.value)).collect();
        let at = &args[word].value.span;
        let e = self.error("unknown-name", at, "`xor` is not defined");
        e.help = Some("write `^`, for two bools and for the bits of two numbers".into());
        e.fix = Fix::replace(Applies::Maybe, at.clone(), "^");

        match &types[..] {
            [_] => Some(left),
            _ => Some(Ty::Error),
        }
    }

    /// `xs = append(xs, x)` of Go
    #[inline(never)]
    pub(super) fn append_of_go(&mut self, target: &'a Expr, op: Option<BinOp>, value: &'a Expr) -> bool {
        let ExprKind::Call(f, args) = &value.kind else { return false };
        let (items, has_commas): (Vec<&Expr>, _) = match &args[..] {
            [Arg { value: Expr { kind: ExprKind::Tuple(items), .. }, .. }] => (items.iter().collect(), true),
            _ => (args.iter().map(|a| &a.value).collect(), false),
        };
        let [list, ref added @ ..] = items[..] else { return false };

        if op.is_some() || !self.is_call_of(f, "append") || !is_same_place(target, list) {
            return false;
        }

        let t = self.infer(target);
        let item = self.fresh(Kind::Any, &target.span);
        self.expect(&Ty::Con("Vector".into(), vec![item.clone()]), &t, &target.span);

        for &one in added {
            let t = self.infer(one);
            self.expect(&item, &t, &one.span);
        }

        let e = self.error("unknown-name", &f.span, "`append` is not defined");
        e.help = Some("write `xs.push x`, which changes the Vector where it is".into());

        if let [first, .., last] = added {
            let end = last.span.end..value.span.end;
            e.help = Some("write `xs.extend [x, y]`, which changes the Vector where it is".into());

            if has_commas {
                e.fix = edits(vec![(target.span.end..first.span.start, ".extend ["), (end, "]")]);
            }
        } else if let [one] = added {
            let is_one = matches!(
                one.kind,
                ExprKind::Name(_) | ExprKind::Int(..) | ExprKind::Float(..) | ExprKind::Str(_) | ExprKind::Field(..)
            );
            let (open, close) = if is_one { (".push ", "") } else { (".push (", ")") };
            let end = one.span.end..value.span.end;
            e.fix = edits(vec![(target.span.end..one.span.start, open), (end, close)]);
        }

        true
    }

    /// `str(x)`
    pub(super) fn text_of_value(&mut self, f: &Expr, args: &'a [Arg]) -> Option<Ty> {
        let [Arg { value, label: None }] = args else { return None };
        self.infer(value);
        let e = self.error("unknown-name", &f.span, "`str` is not defined");
        e.help = Some("write `\"#{x}\"`, which makes text of any value".into());
        e.fix = super::expressions::as_text(&(f.span.start..value.span.end), &[value], "");
        e.fix.iter_mut().for_each(|fix| fix.applies = Applies::Machine);
        Some(con("String"))
    }

    /// What a `for` goes over in Python: `range(10)` and `enumerate(xs)`.
    #[inline(never)]
    pub(super) fn items_of_python(&mut self, iter: &'a Expr) -> Option<Ty> {
        let ExprKind::Call(f, args) = &iter.kind else { return None };

        if self.is_call_of(f, "enumerate") {
            let [Arg { value, .. }] = &args[..] else { return None };
            let t = self.infer(value);
            let e = self.error("unknown-name", &f.span, "`enumerate` is not defined");
            e.help = Some("write `for (i, x) in xs.enumerate`".into());
            e.fix = Fix::asks(&iter.span, &value.span, "enumerate");
            return Some(self.member(&t, "enumerate", &iter.span));
        }

        if !self.is_call_of(f, "range") {
            return None;
        }

        let values: Vec<&Expr> = match &args[..] {
            [Arg { value: Expr { kind: ExprKind::Tuple(items), .. }, .. }] => items.iter().collect(),
            _ => args.iter().map(|a| &a.value).collect(),
        };
        let (from, to) = (f.span.start, iter.span.end);

        let (help, fix) = match values[..] {
            [end] => ("write `0..n`", vec![(from..end.span.start, "0.."), (end.span.end..to, "")]),
            [start, end] => (
                "write `a..b`",
                vec![(from..start.span.start, ""), (start.span.end..end.span.start, ".."), (end.span.end..to, "")],
            ),
            [start, end, ref step] if matches!(step.kind, ExprKind::Int(n, _) if !n.is_negative()) => (
                "write `(a..b).step_by n`",
                vec![
                    (from..start.span.start, "("),
                    (start.span.end..end.span.start, ".."),
                    (end.span.end..step.span.start, ").step_by "),
                    (step.span.end..to, ""),
                ],
            ),
            [_, _, _] => ("`(1..=10).rev` goes from 10 down to 1", vec![]),
            _ => return None,
        };

        if fix.is_empty() {
            self.error("unknown-name", &f.span, "`range` is not defined").help = Some(help.into());
            return Some(Ty::Error);
        }

        let types: Vec<Ty> = values.iter().take(2).map(|value| self.infer(value)).collect();

        if let [a, b] = &types[..] {
            self.expect(a, b, &values[1].span);
        }

        let e = self.error("unknown-name", &f.span, "`range` is not defined");
        e.help = Some(help.into());
        e.fix = edits(fix);
        Some(Ty::Con("Range".into(), vec![types[0].clone()]))
    }
}

/// `names` and `names`, or `self.names` and `self.names`
pub(super) fn is_same_place(a: &Expr, b: &Expr) -> bool {
    match (&a.kind, &b.kind) {
        (ExprKind::Name(a), ExprKind::Name(b)) => a == b,
        (ExprKind::Field(a, f), ExprKind::Field(b, g)) => f == g && is_same_place(a, b),
        _ => false,
    }
}
