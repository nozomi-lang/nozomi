//! What to say where a part of a text, such as `line.trim`, can't be kept, and the edit that
//! copies it.

use super::*;

/// The text that something borrows from, for messages.
#[derive(Clone)]
pub(super) struct Whole {
    /// Its name, if it has one.
    name: Option<String>,
    /// `text.trim` gives a part. What a function of the program gives can be anything.
    is_part: bool,
}

impl Whole {
    fn relation(&self) -> String {
        match (&self.name, self.is_part) {
            (Some(name), true) => format!("only a part of {name}"),
            (Some(name), false) => format!("borrowed from {name}"),
            (None, true) => "only a part of a text".into(),
            (None, false) => "borrowed".into(),
        }
    }
}

impl<'a> Lowerer<'a> {
    /// The text that `e` has parts of, if the text itself isn't meant.
    pub(super) fn whole_of(&self, e: &Expr) -> Option<Whole> {
        match &e.kind {
            Kind::Ref(b) | Kind::RefMut(b) | Kind::Deref(b) | Kind::Copy(b) | Kind::Move(b) | Kind::Field(b, ..) => {
                self.whole_of(b)
            }
            Kind::Local(n) => self.texts.get(self.bound.get(n)?).cloned(),
            Kind::Std(_, xs) => xs.iter().find_map(|x| self.whole_of(x)).or_else(|| self.lends_part(e, xs)),
            Kind::Call(_, xs) => self.lends_part(e, xs),
            // `try` names the value itself.
            Kind::Match(x, arms) if has_text_borrow(&e.ty) => {
                arms.iter().find_map(|a| self.whole_of(&a.body)).or_else(|| self.whole_of(x))
            }
            _ => None,
        }
    }
    fn lends_part(&self, e: &Expr, xs: &[Expr]) -> Option<Whole> {
        let is_text = |x: &&Expr| x.ty == Ty::Str.by_ref();

        // The items of a loop have a type of their own.
        if !has_text_borrow(&e.ty) && !matches!(e.kind, Kind::Std(name, _) if name.starts_with("string.each_")) {
            return None;
        }

        let is_part = match &e.kind {
            Kind::Std(name, _) => gives_parts(name),
            Kind::Call(name, _) => gives_parts(name),
            _ => false,
        };
        // `text.trim.words` has parts of `text`.
        let text = xs.iter().find(is_text)?;
        let place = if let Kind::Ref(place) | Kind::Copy(place) = &text.kind { place } else { text };
        let name = root(place).and_then(source_name).map(|n| format!("`{n}`"));
        let inner = if name.is_none() { self.whole_of(text) } else { None };
        Some(inner.unwrap_or(Whole { name, is_part }))
    }

    /// A text of its own is needed, and `place` is only a part of `whole`.
    pub(super) fn need_text(&mut self, place: &Expr, whole: &Whole) {
        let name = root(place).and_then(source_name);
        let what = name.map_or("this".into(), |n| format!("`{n}`"));
        let reason = self.reason(&place.span);
        let help = if self.is_result(&place.span) && reason.is_none() {
            "copy it with `.clone`, or write that the function gives a `&String`"
        } else {
            "copy it with `.clone`"
        };
        let message = format!("{what} is {}, and a text of its own is needed here", whole.relation());
        let is_field = matches!(&place.kind, Kind::Deref(b) if matches!(b.kind, Kind::Local(_)));
        let is_simple = name.is_some() || is_field || has_no_arguments(place);
        let copy = if is_simple { ".clone" } else { " |> .clone" };
        let fix = Fix::after(&place.span, copy).filter(|_| name.is_some() || is_all_written(place));
        let e = self.error("move-out-of-borrow", &place.span, message);
        (e.help, e.fix, e.notes) = (Some(help.into()), fix, reason.into_iter().collect());
    }

    /// The same for a value that has parts in it: a `Vector<&String>`, or a pair. Is `e` one?
    pub(super) fn need_texts(&mut self, e: &Expr, code: &'static str) -> bool {
        let ty = e.ty.strip();

        let Some(whole) = self.whole_of(e).filter(|_| has_text_borrow(ty)) else { return false };
        let name = root(e).and_then(source_name).map(|n| format!("`{n}`"));
        let relation = whole.relation();
        let is_one = matches!(ty, Ty::Option(t) if **t == Ty::Str.by_ref());

        let message = if is_one {
            let what = name.as_deref().unwrap_or("this");
            format!("{what} is {relation}, and a text of its own is needed here")
        } else {
            let what = name.as_ref().map_or("each text in this".into(), |name| format!("each text in {name}"));
            format!("{what} is {relation}, and texts of their own are needed here")
        };

        let (copy, fix) = self.copy_texts(e);
        let help = if self.is_result(&e.span) {
            format!("{copy}, or write that the function gives a `{ty}`")
        } else {
            format!("{copy}, or write `{ty}` where this goes")
        };
        let err = self.error(code, &e.span, message);
        (err.help, err.fix) = (Some(help), fix);
        err.label = Some(format!("this is a `{ty}`"));
        true
    }

    /// How to copy the texts that a value borrows.
    pub(super) fn copy_texts(&self, e: &Expr) -> (String, Option<Fix>) {
        if let Some(fix) = self.copy_in_fun(e) {
            return ("copy each one in the `fun`, with `.clone`".into(), Some(fix));
        }

        if let Some(copy) = copier(&e.ty) {
            let has_name = root(e).and_then(source_name).is_some();
            let fix = Fix::after(&e.span, &copy).filter(|_| has_name || is_all_written(e));
            return (format!("copy what it borrows with `{}`", copy.trim_start_matches(" |> ")), fix);
        }

        let first = list_of_parts(e).and_then(|list| Fix::after(&list.span, " |> .map .clone"));
        ("copy the texts first, as in `.map .clone`".into(), first)
    }

    /// `["a "].map .trim`: the list is gone after it, so each text is copied before that.
    fn copy_in_fun(&self, e: &Expr) -> Option<Fix> {
        match &e.kind {
            Kind::Call(_, xs) | Kind::Std(_, xs) => {
                let list = xs.first()?;

                if let Some(fix) = self.copy_in_fun(list) {
                    return Some(fix);
                }

                xs.iter().skip(1).find_map(|x| match &x.kind {
                    Kind::Closure { params, body, .. } if takes_items(list) => {
                        let copy =
                            if body.ty == Ty::Str.by_ref() { copy_of_one(body).to_string() } else { copier(&body.ty)? };
                        let has_name = params.first().is_some_and(|p| source_name(&p.0).is_some());
                        let fix = Fix::after(&body.span, &copy)?;
                        if has_name {
                            Some(fix)
                        } else {
                            fix.with_fun(x.span.start)
                        }
                    }
                    _ => None,
                })
            }
            Kind::Ref(b) | Kind::Deref(b) | Kind::Move(b) => self.copy_in_fun(b),
            _ => None,
        }
    }

    /// `lines = kept`, where `lines` has parts and `kept` has texts of its own. The copies are
    /// made where `lines` gets its first value.
    pub(super) fn has_own_texts(&mut self, e: &Expr, want: &Ty) -> bool {
        if has_text_borrow(&e.ty) || !has_text_borrow(want) {
            return false;
        }

        let made = self.assigned.as_ref().and_then(|n| Some((shown(n), self.made.get(self.bound.get(n)?)?.clone())));
        let Some((name, (span, fix))) = made else { return false };
        let message = format!("{name} has parts of a text, and this has texts of its own");
        let err = self.error("type-mismatch", &e.span, message);
        err.notes.push((span, format!("{name} gets the parts here")));
        err.help = Some(format!("copy the texts where {name} gets them, with `.clone`"));
        err.fix = Some(fix);
        true
    }
    /// Remembers how the parts that a variable gets could be copied.
    pub(super) fn note_made(&mut self, pat: &ast::Pat, value: &Expr) {
        let copy = if value.ty == Ty::Str.by_ref() { Some(copy_of_one(value).into()) } else { copier(&value.ty) };

        if let (PatKind::Bind { .. }, Some(copy), Some(_)) = (&pat.kind, copy, self.whole_of(value)) {
            if let Some(fix) = Fix::after(&value.span, &copy) {
                self.made.insert(pat.span.start, (value.span.clone(), fix));
            }
        }
    }

    fn is_result(&self, span: &Span) -> bool {
        self.results.contains(span)
    }
    pub(super) fn reason(&self, place: &Span) -> Option<(Span, String)> {
        let around = self.reasons.iter().rev().find(|(x, _)| x.start <= place.start && place.end <= x.end);
        around.map(|(_, why)| why.clone())
    }

    /// If one side of an `if` gives a text of its own, the other one has to do that too.
    pub(super) fn sides(&mut self, e: E<'a>) {
        let sides: Vec<E<'a>> = match &e.kind {
            ExprKind::If { then, else_: Some(other), .. } | ExprKind::IfLet { then, else_: Some(other), .. } => {
                vec![then, other]
            }
            ExprKind::Match { arms, .. } => arms.iter().map(|a| &a.body).collect(),
            _ => return,
        };
        let is_own = |e: &&E<'a>| matches!(&e.kind, ExprKind::Str(parts) if parts.len() > 1);
        let Some(own) = sides.iter().find(is_own).or(sides.last().filter(|_| sides.len() == 2)) else { return };
        let why = (own.span.clone(), "this is a text of its own, so the other side must be one too".to_string());

        for side in sides.iter().filter(|s| s.span != own.span) {
            self.reasons.push((side.span.clone(), why.clone()));
        }
    }
}

/// Does this method of a text give parts of it? The last four are written in Nozomi.
pub(crate) fn gives_parts(name: &str) -> bool {
    name.starts_with("string_")
        || name.starts_with("string.each_")
        || ["split_once_", "split_where_", "strip_prefix_", "strip_suffix_"].iter().any(|n| name.starts_with(n))
}

fn copy_of_one(e: &Expr) -> &'static str {
    if has_no_arguments(e) {
        ".clone"
    } else {
        " |> .clone"
    }
}

/// What copies the texts in a value of this type, written after it.
pub(crate) fn copier(t: &Ty) -> Option<String> {
    match t.strip() {
        Ty::Vector(item) | Ty::Option(item) if has_text_borrow(item) => {
            Some(format!(" |> .map {}", copying_fun(item, &mut ('a'..='z'))?))
        }
        _ => None,
    }
}
/// `.clone`, or `fun (a, b) -> (a.clone, b)`.
fn copying_fun(t: &Ty, names: &mut impl Iterator<Item = char>) -> Option<String> {
    if *t == Ty::Str.by_ref() {
        return Some(".clone".into());
    }

    let (pat, value) = copied(t, names)?;
    Some(format!("fun {pat} -> {value}"))
}
/// A name for a value of this type, and what copies it.
fn copied(t: &Ty, names: &mut impl Iterator<Item = char>) -> Option<(String, String)> {
    if let Ty::Tuple(ts) = t {
        let all: Vec<_> = ts.iter().map(|t| copied(t, names)).collect::<Option<_>>()?;
        let (pats, values): (Vec<_>, Vec<_>) = all.into_iter().unzip();
        return Some((format!("({})", pats.join(", ")), format!("({})", values.join(", "))));
    }

    let name = names.next()?;

    let value = match t {
        Ty::Vector(item) | Ty::Option(item) if has_text_borrow(item) => {
            let fun = copying_fun(item, names)?;
            let is_long = fun.starts_with("fun");
            format!("{name}.map {}", if is_long { format!("({fun})") } else { fun })
        }
        _ if *t != Ty::Str.by_ref() && has_text_borrow(t) => return None,
        Ty::Bool | Ty::Char | Ty::Int(_) | Ty::Float(_) => name.to_string(),
        _ => format!("{name}.clone"),
    };
    Some((name.to_string(), value))
}

/// The list of parts that a chain starts with: `text.words` in `text.words |> .tally`.
fn list_of_parts(e: &Expr) -> Option<&Expr> {
    match &e.kind {
        Kind::Ref(b) | Kind::Deref(b) | Kind::Move(b) | Kind::Copy(b) => list_of_parts(b),
        Kind::Std("string.each_word" | "string.each_line" | "string.each_part", _) => Some(e),
        Kind::Call(name, _) if ["string_words", "string_lines", "string_split"].contains(&name.as_str()) => Some(e),
        Kind::Call(_, xs) | Kind::Std(_, xs) => list_of_parts(xs.first()?),
        _ => None,
    }
}
/// Does this step give the items of a list that is gone after it?
fn takes_items(list: &Expr) -> bool {
    match &list.kind {
        Kind::Std("items.owned", _) => true,
        Kind::Std(name, xs) if name.starts_with("steps.") => xs.first().is_some_and(takes_items),
        _ => false,
    }
}

pub(crate) fn has_text_borrow(t: &Ty) -> bool {
    match t {
        Ty::Ref(t) if **t == Ty::Str => true,
        Ty::Ref(t) | Ty::Vector(t) | Ty::Option(t) => has_text_borrow(t),
        Ty::Tuple(ts) | Ty::Named(_, ts) => ts.iter().any(has_text_borrow),
        Ty::Map(a, b) | Ty::Result(a, b) => has_text_borrow(a) || has_text_borrow(b),
        _ => false,
    }
}

/// `line.trim` or `.trim`, and not `line.get (0..3)`.
pub(crate) fn has_no_arguments(place: &Expr) -> bool {
    match &place.kind {
        Kind::Deref(b) | Kind::Ref(b) | Kind::Field(b, ..) => has_no_arguments(b),
        Kind::Block(_, Some(b)) => has_no_arguments(b),
        Kind::Call(_, xs) | Kind::Std(_, xs) => {
            xs.len() == 1 && (xs[0].span.start == place.span.start || !is_all_written(&xs[0]))
        }
        _ => false,
    }
}
/// Does the program have all of it, so that something can be written after it? In
/// `words.map .trim`, there is no name for the word.
fn is_all_written(e: &Expr) -> bool {
    match &e.kind {
        Kind::Deref(b) | Kind::Ref(b) | Kind::Field(b, ..) | Kind::Copy(b) | Kind::Move(b) => is_all_written(b),
        Kind::Call(_, xs) | Kind::Std(_, xs) => xs.iter().all(is_all_written),
        Kind::Local(n) => is_written(n),
        _ => true,
    }
}
