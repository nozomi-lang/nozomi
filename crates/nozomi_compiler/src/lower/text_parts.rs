//! What to say where a part of a text, such as `line.trim`, can't be kept, and the edit that
//! copies it.

use super::maps::lent_map;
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
    /// How a text with the name `of` belongs to it.
    fn relation(&self, of: Option<&str>) -> String {
        match (&self.name, self.is_part) {
            // `let text = text.trim`
            (Some(name), true) if of == Some(name) => format!("only a part of the {name} before it"),
            (Some(name), false) if of == Some(name) => format!("borrowed from the {name} before it"),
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
    /// A `fun` that is kept somewhere can only lend if its type says so.
    pub(super) fn offer_lending_type(&mut self, fun: E<'a>, first_error: usize) {
        let ExprKind::Closure { body, .. } = &fun.kind else { return };
        let mut results = Vec::new();
        last_values(body, &mut results);

        for e in &mut self.notes.errors[first_error..] {
            let is_result = results.iter().any(|r| r.start <= e.span.start && r.end == e.span.end);

            if let (true, Some(help)) = (e.code == "move-out-of-borrow" && is_result, &mut e.help) {
                let copy = help.split(", or write").next().unwrap_or_default();
                *help =
                    format!("{copy}. A `fun` that is kept can only lend if its type says so, as in `u32 -> &String`");
            }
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
        // `text.trim.words` has parts of `text`, and `names.get key` lends from `names`.
        let text = match &e.kind {
            Kind::Call(..) if xs.first().is_some_and(|x| matches!(x.ty.strip(), Ty::Map(..))) => &xs[0],
            _ => xs.iter().find(is_text)?,
        };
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
        let message = format!("{what} is {}, and a text of its own is needed here", whole.relation(Some(&what)));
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
        let relation = whole.relation(name.as_deref());
        let is_one = matches!(ty, Ty::Option(t) if **t == Ty::Str.by_ref());

        let message = if is_one {
            let what = name.as_deref().unwrap_or("this");
            format!("{what} is {relation}, and a text of its own is needed here")
        } else {
            let what = name.as_ref().map_or("each text in this".into(), |name| format!("each text in {name}"));
            format!("{what} is {relation}, and texts of their own are needed here")
        };

        let (copy, fix) = self.copy_borrowed(e);
        let better = self.is_result(&e.span).then(|| self.lending_result(ty, &copy)).flatten();
        let help = if self.is_result(&e.span) {
            format!("{copy}, or write that the function gives a `{ty}`")
        } else {
            format!("{copy}, or write `{ty}` where this goes")
        };
        let err = self.error(code, &e.span, message);
        (err.help, err.fix, err.better) = (Some(help), fix, better);
        err.label = Some(format!("this is a `{ty}`"));
        true
    }

    /// The type of the result that this function needs to give borrows. It copies nothing, but who
    /// calls the function can need values of its own.
    pub(super) fn lending_result(&self, ty: &Ty, copy: &str) -> Option<(String, Fix)> {
        let fix = Fix::result_type(self.def?, &ty.to_string())?;
        Some((format!("write that the function gives a `{ty}`, or {copy}"), fix))
    }

    /// How to copy what a value borrows.
    pub(super) fn copy_borrowed(&mut self, e: &Expr) -> (String, Option<Fix>) {
        if let Some((list, name)) = self.replaced(e).and_then(|list| Some((list, source_name(root(list)?)?))) {
            let fix = Fix::replace(Applies::Machine, list.span.clone(), format!("(move {name})"));
            return (format!("write `(move {name})`, which gives its items away, as `{name}` is replaced"), fix);
        }

        let mut lent = Vec::new();
        lent_types(&e.ty, &mut lent);

        if !lent.iter().all(|t| self.can_copy(t)) {
            let help =
                "these values can't be copied: keep the borrows, or give the values away, as `(move xs).take 2` does";
            return (help.into(), None);
        }

        if let Some(both) = self.copy_of_both(e) {
            return both;
        }

        if let Some(fix) = self.copy_in_fun(e) {
            return ("copy each one in the `fun`, with `.clone`".into(), Some(fix));
        }

        // `names.map find`: nothing can be written after a call that isn't there.
        let is_called_by_name = matches!(&e.kind, Kind::CallValue(f, _) if f.span == e.span);

        if is_called_by_name || self.value_of.is_some_and(|f| f.span == e.span) {
            let copy = copier(&e.ty).unwrap_or(" |> .clone".into());
            return (format!("copy it in a `fun` that calls this, as in `fun x -> f x{copy}`"), None);
        }

        if let Some(copy) = copier(&e.ty) {
            let has_name = root(e).and_then(source_name).is_some();
            let fix = Fix::after(&e.span, &copy).filter(|_| has_name || is_all_written(e));
            return (format!("copy what it borrows with `{}`", copy.trim_start_matches(" |> ")), fix);
        }

        if let Some(list) = list_of_parts(e) {
            let first = Fix::after(&list.span, " |> .map .clone");
            return ("copy the texts first, as in `.map .clone`".into(), first);
        }

        // Nothing after `group_by` can copy the items, so it gets copies.
        match lent_items(e) {
            Some((list, copy)) => {
                // In `pairs.unzip`, the list is only a part of what has a place of its own.
                let is_apart = list.span.end < e.span.end;
                let fix = Fix::after(&list.span, &copy).filter(|_| is_apart && is_all_written(list));
                (format!("copy the items before this step, with `{}`", copy.trim_start_matches(" |> ")), fix)
            }
            None => ("copy them first, as in `.map .clone`".into(), None),
        }
    }

    /// Are they the items of a list that is still there after the function?
    pub(super) fn lends_of_caller(e: &Expr) -> bool {
        let mut place = lent_list(e);

        while let Some(Kind::Field(of, _) | Kind::Index(of, _)) = place.map(|p| &p.kind) {
            place = Some(of);
        }

        matches!(place.map(|p| &p.kind), Some(Kind::Deref(_)))
    }

    /// The `names` in `names = names.sorted`, a list that is gone after it.
    fn replaced<'e>(&self, e: &'e Expr) -> Option<&'e Expr> {
        let list = lent_list(e)?;
        let is_same = matches!(&list.kind, Kind::Local(n) if self.assigned.as_ref() == Some(n));
        (is_same && matches!(list.ty, Ty::Vector(_))).then_some(list)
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
    /// Remembers how the parts or the items that a variable gets could be copied.
    pub(super) fn note_made(&mut self, pat: &ast::Pat, value: &Expr) {
        let copy = if value.ty == Ty::Str.by_ref() { Some(copy_of_one(value).into()) } else { copier(&value.ty) };

        let is_lent = self.whole_of(value).is_some() || is_lent(value);

        if let (PatKind::Bind { .. }, Some(copy), true) = (&pat.kind, copy, is_lent) {
            if let Some(fix) = Fix::after(&value.span, &copy) {
                self.made.insert(pat.span.start, (value.span.clone(), fix));
            }
        }
    }

    pub(super) fn is_result(&self, span: &Span) -> bool {
        self.results.contains(span)
    }
    pub(super) fn reason(&self, place: &Span) -> Option<(Span, String)> {
        let around = self.reasons.iter().rev().find(|(x, _)| x.start <= place.start && place.end <= x.end);
        around.map(|(_, why)| why.clone())
    }

    /// `if is_first then ann else &bob`: only a `&` before both is without a copy.
    pub(super) fn note_borrows_beside(&mut self, sides: &[E<'a>]) {
        let is_plain = |e: &E| matches!(e.kind, ExprKind::Name(_) | ExprKind::Field(..) | ExprKind::Index(..));
        let borrows = sides.iter().filter_map(|e| match &e.kind {
            ExprKind::Ref { mutable: false, expr } => Some(expr.span.start),
            _ => None,
        });
        let borrows: Vec<usize> = borrows.collect();
        let plain: Vec<usize> = sides.iter().filter(|e| is_plain(e)).map(|e| e.span.start).collect();

        if !plain.is_empty() && !borrows.is_empty() && borrows.len() + plain.len() == sides.len() {
            borrows.iter().chain(&plain).for_each(|&at| drop(self.beside_borrows.insert(at, plain.clone())));
        }
    }

    /// If one side of an `if` gives a text of its own, the other one has to do that too.
    pub(super) fn sides(&mut self, e: E<'a>) {
        let sides = sides_of(e);
        let is_own = |e: &&E<'a>| matches!(&e.kind, ExprKind::Str(parts) if parts.len() > 1);
        let Some(own) = sides.iter().find(is_own).or(sides.last().filter(|_| sides.len() == 2)) else { return };
        let why = (own.span.clone(), "this is a text of its own, so the other side must be one too".to_string());

        for side in sides.iter().filter(|s| s.span != own.span) {
            self.reasons.push((side.span.clone(), why.clone()));
        }
    }
}

/// The values that an `if` or a `match` can give.
pub(super) fn sides_of(e: E) -> Vec<E> {
    match &e.kind {
        ExprKind::If { then, else_: Some(other), .. } | ExprKind::IfLet { then, else_: Some(other), .. } => {
            vec![then, other]
        }
        ExprKind::Match { arms, .. } => arms.iter().map(|a| &a.body).collect(),
        _ => vec![],
    }
}

/// Does this method of a text give parts of it? The last four are written in Nozomi.
pub(crate) fn gives_parts(name: &str) -> bool {
    name.starts_with("string_")
        || name.starts_with("string.each_")
        || ["split_once_", "rsplit_once_", "split_where_", "strip_prefix_", "strip_suffix_"]
            .iter()
            .any(|n| name.starts_with(n))
}

fn copy_of_one(e: &Expr) -> &'static str {
    if has_no_arguments(e) {
        ".clone"
    } else {
        " |> .clone"
    }
}

/// What copies the borrowed values in a value of this type, written after it.
pub(crate) fn copier(t: &Ty) -> Option<String> {
    match t.strip() {
        Ty::Vector(item) | Ty::Option(item) if has_borrow_in(item) => {
            Some(format!(" |> .map {}", copying_fun(item, &mut ('a'..='z'))?))
        }
        _ => None,
    }
}
/// `.clone`, or `fun (a, b) -> (a.clone, b)`.
fn copying_fun(t: &Ty, names: &mut impl Iterator<Item = char>) -> Option<String> {
    if is_one_borrow(t) {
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
        Ty::Vector(item) | Ty::Option(item) if has_borrow_in(item) => {
            let fun = copying_fun(item, names)?;
            let is_long = fun.starts_with("fun");
            format!("{name}.map {}", if is_long { format!("({fun})") } else { fun })
        }
        _ if !is_one_borrow(t) && has_borrow_in(t) => return None,
        Ty::Bool | Ty::Char | Ty::Int(_) | Ty::Float(_) => name.to_string(),
        _ => format!("{name}.clone"),
    };
    Some((name.to_string(), value))
}

/// The list of parts that a chain starts with: `text.words` in `text.words |> .to_set`.
fn list_of_parts(e: &Expr) -> Option<&Expr> {
    match &e.kind {
        Kind::Ref(b) | Kind::Deref(b) | Kind::Move(b) | Kind::Copy(b) => list_of_parts(b),
        Kind::Std("string.each_word" | "string.each_line" | "string.each_part", _) => Some(e),
        Kind::Call(name, _) if ["string_words", "string_lines", "string_split"].contains(&name.as_str()) => Some(e),
        Kind::Call(_, xs) | Kind::Std(_, xs) => list_of_parts(xs.first()?),
        _ => None,
    }
}
/// What a method such as `tasks.group_by .hours` gets items from that are lent, and what
/// copies them, written after it.
fn lent_items(e: &Expr) -> Option<(&Expr, String)> {
    let (Kind::Call(_, xs) | Kind::Std(_, xs)) = &e.kind else { return None };
    let from = xs.first()?;

    match &from.kind {
        Kind::Std("items.collect", _) => lent_items(from),
        Kind::Std("items.borrowed", _) => Some((lent_list(from)?, ".clone".into())),
        Kind::Std(name, _) if name.starts_with("steps.") => {
            lent_list(from).and_then(|_| Some((from, copier(&from.ty)?)))
        }
        _ => None,
    }
}
/// The list that a chain starts with, if that only lends its items.
pub(super) fn lent_list(e: &Expr) -> Option<&Expr> {
    match &e.kind {
        Kind::Std("items.borrowed" | "steps.chunks_of" | "steps.windows_of" | "steps.chunk_by_of", xs) => {
            match &xs[0].kind {
                Kind::Ref(list) => Some(list),
                _ => Some(&xs[0]),
            }
        }
        Kind::Std("steps.entries", _) => lent_map(e),
        Kind::Call(_, xs) | Kind::Std(_, xs) => lent_list(xs.first()?),
        _ => None,
    }
}
/// Does a chain start with what a Rust function lends, of something that is still there after
/// the function?
pub(super) fn rust_lends_of_caller(e: &Expr) -> bool {
    match &e.kind {
        Kind::Std(_, xs) => xs.first().is_some_and(rust_lends_of_caller),
        Kind::Each(_, x) | Kind::FromRust(_, x) => rust_lends_of_caller(x),
        Kind::Rust(f, xs) => !f.lends.is_empty() && f.lends.iter().all(|&(i, _)| is_of_caller(&xs[i])),
        _ => false,
    }
}
fn is_of_caller(x: &Expr) -> bool {
    match &x.kind {
        Kind::Ref(of) | Kind::Field(of, _) | Kind::Index(of, _) => is_of_caller(of),
        Kind::Deref(_) => true,
        _ => matches!(x.ty, Ty::Ref(_)) && matches!(x.kind, Kind::Local(_)),
    }
}
/// Does it give items, or parts, of a list that stays?
fn is_lent(e: &Expr) -> bool {
    match &e.kind {
        Kind::Std(
            "items.collect" | "items.borrowed" | "steps.chunks_of" | "steps.windows_of" | "steps.chunk_by_of",
            _,
        ) => lent_list(e).is_some(),
        _ => lent_items(e).is_some(),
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

/// A `&T`, with nothing else that is borrowed in the `T`.
fn is_one_borrow(t: &Ty) -> bool {
    matches!(t, Ty::Ref(t) | Ty::RefMut(t) if !has_borrow_in(t))
}
pub(super) fn has_borrow_in(t: &Ty) -> bool {
    let mut lent = Vec::new();
    lent_types(t, &mut lent);
    !lent.is_empty()
}
/// The `T` of each `&T` in a type.
fn lent_types(t: &Ty, out: &mut Vec<Ty>) {
    match t {
        Ty::Ref(t) | Ty::RefMut(t) => out.push((**t).clone()),
        Ty::Vector(t) | Ty::Option(t) => lent_types(t, out),
        Ty::Tuple(ts) | Ty::Named(_, ts) => ts.iter().for_each(|t| lent_types(t, out)),
        Ty::Map(a, b) | Ty::Result(a, b) => [a, b].into_iter().for_each(|t| lent_types(t, out)),
        _ => {}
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
