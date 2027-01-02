//! Copies, moves and borrows.

use super::borrows::without_borrows;
use super::*;
use crate::rust_crates::{has_unnamed, has_unwritable, Path, RustFn};

pub(super) const A_PART_OF_RUST: &str = "a change of this part of a Rust value";
const A_NAME_IN_RUST: &str = "a name for the `&mut` of text or a list inside a Rust value";

/// The texts of a `Texts` are one long text.
pub(super) const READ_TEXTS: &str = "its texts are kept in one piece: use a `Vector<String>` to change them one by one";

/// So many functions say why they need a value that one gives to the next.
const MOST_NEEDED: usize = 3;

impl<'a> Lowerer<'a> {
    pub(super) fn upgrade(&mut self, var: &str, mode: Mode, place: &Span) -> bool {
        let Some(i) = self.param_of(var) else { return false };
        let Some(key) = self.cx.key.clone() else { return false };
        let modes = self.modes.get_mut(&key).unwrap();

        if modes[i] < mode {
            modes[i] = mode;
            self.changed = true;
            let given = self.giving.as_ref().filter(|g| g.place.start == place.start && g.place.end >= place.end);
            let to = given.filter(|g| mode == Mode::Mut || g.place == *place).map(|g| (g.to.key.clone(), g.param));
            let name = source_name(var).unwrap_or_default().to_string();
            let function = crate::link::short_name(self.cx.function).to_string();
            self.needed.insert((key, i), Needed { mode, function, name, at: place.clone(), to });
        } else if self.cx.parts.contains_key(var) {
            return false;
        }

        true
    }
    /// What each function does with the parameters that it changes or takes, and no type says so.
    pub(super) fn all_needed(&self) -> HashMap<(String, usize), Vec<(Span, String)>> {
        let named = self.needed.keys().filter_map(|of| Some((self.names.get(&of.0)?, of)));
        named.map(|(name, of)| ((name.clone(), of.1), self.why_needed(of))).collect()
    }

    /// If a function only gives it to another one, that one says more.
    fn why_needed<'n>(&'n self, mut of: &'n (Key, usize)) -> Vec<(Span, String)> {
        let mut notes: Vec<(Span, String)> = Vec::new();

        while let Some(Needed { mode, function, name, at, to }) = self.needed.get(of) {
            let is_library = self.library.iter().any(|part| part.contains(&at.start));

            if is_library || notes.len() == MOST_NEEDED || notes.iter().any(|n| n.0 == *at) {
                break;
            }

            let does = if *mode == Mode::Own { "takes" } else { "changes" };
            notes.push((at.clone(), format!("`{function}` {does} `{name}`, because of this")));
            let Some(next) = to else { break };
            of = next;
        }

        notes
    }

    /// The parameter that this variable is, or is a part of.
    fn param_of(&self, var: &str) -> Option<usize> {
        let param = self.cx.vars.get(var).and_then(|v| v.param).map(|(i, _)| i);
        param.or_else(|| self.cx.parts.get(var).copied())
    }

    /// The same for the value that a parameter borrows.
    fn upgrade_borrowed(&mut self, var: &str, mode: Mode, place: &Span) -> bool {
        !self.keeps_borrow(var) && self.upgrade(var, mode, place)
    }
    /// Is this a captured variable that is itself a borrow? The function can
    /// give it another one, but it can't change what is borrowed.
    pub(super) fn keeps_borrow(&self, var: &str) -> bool {
        let Some(Var { param: Some((i, true)), .. }) = self.cx.vars.get(var) else { return false };
        self.cx.key.as_ref().is_some_and(|key| matches!(key.1[*i], Ty::Ref(_)))
    }
    /// The type that a local function captures a variable as.
    pub(super) fn captured(&self, var: &str) -> Ty {
        let Var { ty, mutable, .. } = &self.cx.vars[var];

        match borrow_there(ty).unwrap_or(ty) {
            t @ Ty::Ref(_) if *mutable || self.keeps_borrow(var) => t.clone(),
            t => t.strip().clone(),
        }
    }

    pub(super) fn move_closure(&mut self, closure: &'a crate::ast::Expr, want: Option<&Ty>) -> Expr {
        let outside = self.cx.copied.clone();
        self.take_captures(closure, matches!(want, Some(Ty::Stored(_))));
        let mut x = self.expr(closure, want);
        self.cx.copied = outside;

        if let Kind::Closure { moves, .. } = &mut x.kind {
            *moves = true;
        }

        x
    }

    /// A `move fun` takes the variables it uses, or copies them.
    /// The functions it uses are only borrowed, unless it is stored.
    pub(super) fn take_captures(&mut self, closure: &'a crate::ast::Expr, is_stored: bool) {
        let mut names = Vec::new();
        check::names_in(closure, &mut names);

        for n in names {
            let Some(Entry::Var(core)) = self.lookup(&n) else { continue };
            let var = self.cx.vars[&core].clone();

            let is_taken = match var.ty.strip() {
                Ty::Fn(..) => is_stored,
                t => !self.is_copy(t),
            };

            if is_taken {
                self.upgrade_borrowed(&core, Mode::Own, &closure.span);
            } else if var.mutable {
                self.cx.copied.insert(core);
            }
        }
    }

    /// The `drop` of a value needs all of it, so none of its fields can be moved out.
    fn need_no_drop(&mut self, place: &Expr) {
        let mut e = place;

        while let Kind::Field(of, _) = &e.kind {
            if self.has_drop(&of.ty) {
                return self.taken_from_drop(&of.ty, &place.ty, &place.span);
            }

            e = of;
        }
    }

    /// `for size in (make ()).sizes` moves a part out of a value that has no name, and so do
    /// `match` and the steps of a Vector: what `take` hasn't seen.
    pub(super) fn keep_new_values_whole(&mut self, e: &Expr, is_moved: bool) {
        if is_moved && matches!(e.kind, Kind::Field(..)) && !is_place(e) && !self.is_copy(&e.ty) {
            let is_known = self.notes.errors.iter().any(|known| known.span == e.span);

            if !is_known {
                self.need_no_drop(e);
            }
        }

        let only_looks = matches!(
            e.kind,
            Kind::Ref(_) | Kind::RefMut(_) | Kind::Copy(_) | Kind::Field(..) | Kind::Index(..) | Kind::Deref(_)
        );
        e.parts_ref(&mut |x| self.keep_new_values_whole(x, !only_looks));
    }

    pub(super) fn has_drop(&mut self, ty: &Ty) -> bool {
        matches!(ty, Ty::Named(..)) && self.trait_fn(ty, "Drop").is_some()
    }
    pub(super) fn taken_from_drop(&mut self, of: &Ty, part: &Ty, span: &Span) {
        let message = format!("this would move a part out of `{of}`, whose `drop` needs all of it");
        let has_clone = self.can_copy(part);
        let e = self.error("move-out-of-borrow", span, message);
        e.label = Some("an owned value is needed here".into());
        e.help = Some(if has_clone { "copy it with `.clone`, or borrow it" } else { "borrow it" }.into());
    }

    /// Check that a place can be moved out of.
    pub(super) fn need_own(&mut self, place: &Expr) {
        if let Some(n) = root(place).filter(|n| self.cx.shared.contains(*n)) {
            let message = format!("every item of this `par for` would move {}", shown(n));
            let e = self.error("use-after-move", &place.span, message);
            e.help = Some("copy it with `.clone`".into());
            e.fix = Fix::insert(Applies::Maybe, place.span.end, ".clone");
            return;
        }

        let mut e = place;

        loop {
            match &e.kind {
                Kind::Local(_) => return self.need_no_drop(place),
                Kind::Field(b, ..) => e = b,
                Kind::Deref(b) => {
                    if let Kind::Local(n) = &b.kind {
                        if self.upgrade_borrowed(n, Mode::Own, &place.span) {
                            return self.need_no_drop(place);
                        }
                    }

                    break;
                }
                _ => break,
            }
        }

        if let Some(whole) = self.whole_of(place).filter(|_| place.ty == Ty::Str) {
            return self.need_text(place, &whole);
        }

        let and_sign = match &place.kind {
            Kind::Deref(b) if matches!(b.kind, Kind::Ref(_) | Kind::RefMut(_)) => {
                self.and_signs.get(&place.span.start).cloned()
            }
            _ => None,
        };

        if let (Kind::Deref(b), Some(sign)) = (&place.kind, &and_sign) {
            if matches!(&b.kind, Kind::Ref(x) if !is_place(x)) {
                let err = self.error("move-out-of-borrow", &place.span, "this is a borrow, because of the `&`");
                err.label = Some("an owned value is needed here".into());
                err.help = Some("leave out the `&`".into());
                err.fix = Fix::replace(Applies::Machine, sign.clone(), "");
                return;
            }
        }

        let piped = root(place).and_then(|n| self.piped.get(n)).cloned();
        let in_vector = matches!(e.kind, Kind::Index(..)) || is_part(e);
        let is_written = root(place).is_some_and(is_written);
        let called = called(e);
        let is_named = root(place).and_then(source_name).is_some();
        let name = root(place).map_or("this value".into(), shown);
        let is_dyn_value = matches!(&place.ty, Ty::Named(n, _) if is_dyn(n));
        // Neither an `Atomic` nor a `&mut` has a `.clone` of its own value.
        let has_clone = self.can_copy(&place.ty);
        let way_out = self.can_change(place).then_some(match place.ty {
            Ty::Option(_) => "take it out with `.take`, which leaves `None`",
            _ => "take it out with `replace`, which leaves another value there",
        });
        let or_way_out = way_out.map(|way| format!(", or {way}")).unwrap_or_default();
        let needed_by = self.reason(&place.span);
        let steps = self.t.led.get(&place.span).copied();
        let lent_from = root(place).and_then(|n| self.bound.get(n)).and_then(|at| self.lent_from.get(at)).cloned();
        // A borrow is enough for a name, and what is beside one can be one too.
        let is_named_only = self.notes.named_values.get(&place.span.end) == Some(&place.span.start);
        let beside = self.beside_borrows.get(&place.span.start).filter(|_| !self.is_result(&place.span)).cloned();
        let is_given_back = self.fun_results.iter().any(|r| r.start <= place.span.start && place.span.end <= r.end);
        let err = self.error(
            "move-out-of-borrow",
            &place.span,
            if in_vector {
                let what = if is_part(e) { "a part" } else { "an element" };
                format!("this would move {what} out of {name}")
            } else if is_named {
                format!("{name} is borrowed here, so its value can't be moved")
            } else {
                "this value is borrowed here, so it can't be moved".into()
            },
        );
        err.label = Some("an owned value is needed here".into());

        if let Some(from) = &lent_from {
            err.notes.push((from.span.clone(), format!("{name} is borrowed from here")));
        }

        let needs_own = needed_by.is_some();
        err.notes.extend(needed_by);

        if is_dyn_value {
            err.help = Some("a `dyn` is only ever a borrow: take it as `&x`".into());
            return;
        }

        if matches!(place.ty, Ty::Fn(..)) {
            let help = "a `fun` or a method of a trait only borrows the functions it is given, and can't keep them";
            err.help = Some(help.into());
            return;
        }

        let is_whole = |e: &Expr| matches!(&e.kind, Kind::Deref(b) if matches!(b.kind, Kind::Local(_)));

        if let (false, true, Some(value)) = (has_clone, is_whole(place), &piped) {
            err.help = Some("it can't be copied: write `move` before the value to give it away".into());
            err.fix = Fix::insert(Applies::Maybe, value.start, "move ");
            return;
        }

        if !has_clone {
            let owned = match lent_from {
                Some(from) => format!(", or take it with `move` in the {} that borrows it", from.by),
                None => String::new(),
            };
            let is_local = |e: &Expr| matches!(&e.kind, Kind::Ref(x) if matches!(x.kind, Kind::Local(_)));
            let is_own = matches!(&place.kind, Kind::Deref(b) if is_local(b));
            let help = match &and_sign {
                Some(_) if is_own => "it can't be copied: leave out the `&`, which gives the value itself away".into(),
                Some(_) => "it can't be copied, and only what owns it can give it away".into(),
                None => format!("it can't be copied: borrow it with `&`{owned}"),
            };
            err.help = Some(help + &or_way_out);
            err.fix = and_sign.filter(|_| is_own).and_then(|sign| Fix::replace(Applies::Maybe, sign, ""));
            return;
        }

        if let Some(steps) = steps {
            let place = format!("{}x{}", "(*".repeat(steps), ")".repeat(steps));
            err.help = Some(format!("a call only borrows what is behind this: write `{place}.clone` for a copy"));
            return;
        }

        if let Some(plain) = beside {
            err.help = Some("write `&` before each of them, or copy this with `.clone`".into());
            err.fix = Fix::insert_at(Applies::Maybe, plain, "&");
            return;
        }

        if is_named_only && !matches!(lent_from, Some(Lent { way: Some(_), is_loop: false, .. })) {
            err.help = Some(format!("borrow it with `&`, or copy it with `.clone`{or_way_out}"));
            err.fix = Fix::insert(Applies::Maybe, place.span.start, "&");
            return;
        }

        // `.name` is all of a function here: `tasks.map .name`.
        let is_section = !is_written && matches!(place.kind, Kind::Field(..)) && root(place).is_some();
        let can_follow = is_written || is_section || called.is_some_and(is_bytes_of_name);
        // A part is only copied to be kept, so the copy is what was meant.
        let applies = if is_part(place) || place.ty == Ty::Str { Applies::Machine } else { Applies::Maybe };
        err.fix = Fix::insert(applies, place.span.end, ".clone").filter(|_| can_follow);
        // For the result of a `fun`, only trying it says if a borrow is enough.
        let can_lend = can_follow && !is_section && !needs_own && is_given_back && lent_from.is_none();
        let lent = Fix::insert(applies, place.span.start, "&").filter(|_| can_lend);
        err.better = lent.map(|fix| (format!("borrow it with `&`, or copy it with `.clone`{or_way_out}"), fix));

        if let (Some(fix), Some(sign)) = (&mut err.fix, and_sign) {
            let without = Fix::replace(applies, sign, "").map(|f| f.edits);
            fix.edits.splice(0..0, without.into_iter().flatten());
        }

        let from_pattern;
        let help = if in_vector {
            "borrow it with `&` where a borrow is enough, or copy it with `.clone`"
        } else if let Some(from) =
            lent_from.as_ref().filter(|from| !matches!(from.way, Some(Way::First { has_move: true, .. })))
        {
            from_pattern =
                format!("copy it with `.clone`, or take the value with `move` in the {} that borrows it", from.by);
            &from_pattern
        } else if can_follow || called.is_some_and(is_call_written) {
            "copy it with `.clone`"
        } else if let Some(value) = piped {
            err.help = Some("copy it before this step, with `|> .clone`".into());
            err.fix = Fix::after(&value, " |> .clone").map(|fix| Fix { applies, ..fix });
            return;
        } else {
            err.help = Some("copy it in a closure that names it, as in `fun x -> f x.clone`".into());
            return;
        };
        err.help = Some(format!("{help}{or_way_out}"));

        if let Some(from @ Lent { way: Some(Way::Move { .. } | Way::First { .. }), .. }) = lent_from {
            self.parts_taken.insert(place.span.clone(), from);
        }
    }

    /// Where a pattern borrows a value and parts of it are taken, one `move` before the value does it
    /// for all of them. Trying it says if the value is needed later.
    pub(super) fn offer_the_whole(&mut self) {
        let mut taken = HashMap::<usize, usize>::new();
        let from = |parts: &HashMap<Span, Lent>, e: &CheckError| {
            parts.get(&e.span).filter(|_| e.code == "move-out-of-borrow").cloned()
        };

        for from in self.notes.errors.iter().filter_map(|e| from(&self.parts_taken, e)) {
            *taken.entry(from.span.start).or_default() += 1;
        }

        for e in &mut self.notes.errors {
            let Some(Lent { span, by, way: Some(way), .. }) = from(&self.parts_taken, e) else { continue };
            let sign = match way {
                Way::Move { sign, .. } => sign,
                Way::First { name, edits, also_inside, .. } => {
                    let inside = if also_inside { format!(" in the loop and `move` in the {by}") } else { "".into() };
                    let help =
                        format!("take the values themselves with `(move {name})`{inside}, or copy this with `.clone`");
                    e.better = Some((help, Fix { applies: Applies::Machine, edits }));
                    continue;
                }
                Way::Mut { .. } => continue,
            };

            let help = if taken[&span.start] > 1 {
                format!(
                    "take the whole value with `move` in the {by}, so that no part needs a copy, or copy this one \
                     with `.clone`"
                )
            } else {
                format!("take the value with `move` in the {by}, or copy this with `.clone`")
            };
            e.better = Fix::replace(Applies::Machine, sign, "move ").map(|fix| (help, fix));
        }
    }

    /// An Option that can't be moved lends what is in it.
    pub(super) fn owned_or_lent(&mut self, e: Expr, ty: Ty) -> (Expr, Ty) {
        let errors = self.notes.errors.len();
        let owned = self.own_as(e.clone(), &ty);

        match &ty {
            Ty::Option(t) if self.notes.errors.len() > errors => {
                self.notes.errors.truncate(errors);
                let lent = Ty::Option(bx((**t).clone().by_ref()));
                (self.own_as(e, &lent), lent)
            }
            _ => (owned, ty),
        }
    }

    /// Can the program put another value in this place?
    fn can_change(&self, place: &Expr) -> bool {
        match &place.kind {
            _ if is_part(place) => false,
            Kind::Local(n) => self.cx.vars[n].mutable,
            Kind::Field(b, ..) | Kind::Index(b, _) => self.can_change(b),
            Kind::Deref(b) => matches!(b.ty, Ty::RefMut(_)) && behind_shared(b).is_none(),
            _ => false,
        }
    }

    /// Check that a place can be changed.
    pub(super) fn need_mut(&mut self, place: &Expr) {
        if self.changes_guard(place) {
            return;
        }

        if let Some(n) = root(place).filter(|n| self.cx.shared.contains(*n)) {
            let name = shown(n);
            let e = self.error(
                "data-race",
                &place.span,
                format!("{name} is shared by every thread of this `par for`, so it can't be changed here"),
            );
            e.help = Some(check::RACE_HELP.into());
            return;
        }

        if root(place).is_some_and(|n| self.cx.copies_of_rust.contains(n)) {
            return self.unsupported(&place.span, A_NAME_IN_RUST);
        }

        if let Some(name) = root(place).filter(|n| self.cx.lent_copies.contains(*n)) {
            let copy = self.local(name, &place.span);
            return self.read_only(&copy);
        }

        if let Some(n) = root(place).filter(|n| self.cx.copied.contains(*n)) {
            let name = shown(n);
            let e = self.error(
                "changed-copy",
                &place.span,
                format!("this `move fun` has its own copy of {name}, so a change wouldn't be seen outside"),
            );
            e.help = Some(
                "return the new value, share it in an `Atomic`, or keep it in a struct, which `move fun` takes".into(),
            );
            return;
        }

        let is_borrow = |n: &str| matches!(self.cx.vars[n].ty, Ty::Ref(_) | Ty::RefMut(_));

        if let Some((n, items)) = root(place).filter(|n| !is_borrow(n)).and_then(|n| self.cx.lost.get_key_value(n)) {
            let (name, items) = (shown(n), items.clone());
            let e = self.error(
                "changed-copy",
                &place.span,
                format!("{name} is a copy of an item, so {} wouldn't change", items.name),
            );
            e.help = Some(by_place(&items) + ". To change the copy, give it a name with `let mut`");
            return;
        }

        if let Some(n) = root(place).filter(|n| !is_borrow(n) && self.cx.behind_mut.contains(*n)) {
            let message = format!("{} is a copy of what a `&mut` leads to, so that wouldn't change", shown(n));
            let e = self.error("changed-copy", &place.span, message);
            e.help = Some(format!("{BY_BORROW}. To change only the copy, give it a name with `let mut`"));
            return;
        }

        match &place.kind {
            Kind::Local(n) => {
                let v = self.cx.vars[n].clone();

                if v.mutable {
                    self.notes.changed_names.extend(self.bound.get(n));
                    return;
                }

                if matches!(v.param, Some((_, true))) && self.upgrade(n, Mode::Mut, &place.span) {
                    return;
                }

                self.note_changed_param(n);
                let name = source_name(n).map(String::from);
                let bound = self.bound.get(n).copied();
                let is_copied_part = bound.is_some_and(|at| self.copied_parts.contains(&at));
                let mut without_mut: Vec<usize> = bound.iter().flat_map(|at| self.in_alternatives(*at)).collect();
                without_mut.retain(|at| !self.notes.mutable.contains_key(at));
                without_mut.sort();
                let is_inferred = matches!(v.param, Some((_, false)));
                let changed = self.changed(n, if is_inferred { Held::Inferred } else { Held::Itself });
                let e = self.error("not-mutable", &place.span, format!("{} can't be changed", shown(n)));

                if is_copied_part {
                    e.help = Some(
                        "it is a copy, so the value it comes from wouldn't change: use `match &mut` or `for mut`"
                            .into(),
                    );
                    return;
                }

                // `slot: &mut u32?`
                if let Ty::Option(held) = &place.ty {
                    if let Ty::RefMut(of) = &**held {
                        e.help = Some(format!(
                            "{}. Or bind it with `mut` to put another borrow there",
                            borrow_of_option(of)
                        ));
                        return;
                    }
                }

                let Some(name) = name else {
                    e.help = Some("give it a name that can change, as in `fun (mut x) -> …`".into());
                    return;
                };

                if is_inferred {
                    e.help = Some(format!(
                        "write `&mut` before the argument in the call to change what is there, or `mut {name}` here to change only a copy"
                    ));
                    e.fix = bound.and_then(|at| Fix::insert(Applies::Maybe, at, "mut "));
                    e.changes = changed;
                    return;
                }

                e.changes = changed;
                e.help = Some(format!("bind it with `let mut {name}`"));
                e.fix = Fix::insert_at(Applies::Machine, without_mut, "mut ");
            }
            _ if is_part(place) || is_changed_part(place) => {
                let e = self.error("not-mutable", &place.span, "a part of a Vector can't be changed here");
                e.help = Some(PART_HELP.into());
            }
            Kind::Field(b, ..) | Kind::Index(b, _) => self.need_mut(b),
            // `range.start` looks like a field.
            Kind::Std("range.start" | "range.end", _) => self.not_a_place(place),
            _ if self.refuse_constant(place) => {}
            Kind::Deref(b) => {
                if matches!(b.ty, Ty::RefMut(_)) {
                    // A `&mut` that is itself behind a `&` can't change anything.
                    if let Some(shared) = behind_shared(b) {
                        self.need_mut(shared);
                    }

                    return;
                }

                if let Kind::Local(n) = &b.kind {
                    if self.upgrade_borrowed(n, Mode::Mut, &place.span) {
                        return;
                    }
                }

                self.read_only(b);
            }
            _ => {}
        }
    }

    /// Is this a constant or a part of one? What changes would be a copy that nothing reads.
    pub(super) fn refuse_constant(&mut self, place: &Expr) -> bool {
        let Some(UsedConstant { name, at, .. }) = self.constant_at(place) else { return false };
        let new = format!("let mut {}", name.to_lowercase());

        let e = self.error("not-mutable", &at, format!("`{name}` is a constant, so it can't be changed"));
        e.help = Some(format!("make a changeable value of it first: `{new} = {name}`"));
        e.fix = Fix::name_constant(&at, &new);
        true
    }

    /// The constant that this is a part of, and where the program uses it.
    fn constant_at(&self, place: &Expr) -> Option<UsedConstant> {
        let mut whole = place;

        loop {
            whole = match &whole.kind {
                Kind::Field(b, ..) | Kind::Index(b, _) => b,
                // An item of what isn't a place, as in `NAMES[0]`.
                Kind::Std("vector.remove", xs) => match &xs[0].kind {
                    Kind::RefMut(list) => list,
                    _ => break,
                },
                _ => break,
            };
        }

        self.constants.get(&whole.span).cloned()
    }

    /// Even a `&` can change an `Atomic`, and each use of a constant with one has its own. So
    /// `COUNT.fetch_add 1 .Relaxed` would add to one that nothing reads.
    pub(super) fn refuse_borrowed_constants(&mut self, body: &Expr) {
        if self.atomics == 0 {
            return;
        }

        let mut read = Vec::new();
        in_place(body, &mut read);

        for place in read {
            let Some(UsedConstant { name, at, has_atomic: true }) = self.constant_at(place) else { continue };

            if !self.has_part(&place.ty, &|_, t| matches!(t, Ty::Atomic(_)), &mut HashSet::new()) {
                continue;
            }

            let new = format!("let {}", name.to_lowercase());
            let e =
                self.error("not-mutable", &at, format!("each use of the constant `{name}` has an `Atomic` of its own"));
            e.help = Some(format!("make one value of it first: `{new} = {name}`"));
            e.fix = Fix::name_constant(&at, &new);
        }
    }

    /// Is a value of this type such a one, or can it have one in it?
    pub(super) fn has_part(&mut self, t: &Ty, is_it: &dyn Fn(&mut Self, &Ty) -> bool, seen: &mut HashSet<Ty>) -> bool {
        if is_it(self, t) {
            return true;
        }

        match t {
            Ty::Vector(t) | Ty::Option(t) | Ty::Ref(t) => self.has_part(t, is_it, seen),
            Ty::Map(a, b) | Ty::Result(a, b) => self.has_part(a, is_it, seen) || self.has_part(b, is_it, seen),
            Ty::Tuple(ts) => ts.iter().any(|t| self.has_part(t, is_it, seen)),
            Ty::Named(n, _) if !is_rust(t) && !is_dyn(n) && seen.insert(t.clone()) => {
                let fields: Vec<Field> = self.variants(t).into_iter().flat_map(|v| v.fields).collect();
                fields.iter().any(|f| self.has_part(&f.ty, is_it, seen))
            }
            _ => false,
        }
    }

    /// The first field that several threads can change at the same time.
    fn shared_field(&mut self, t: &Ty) -> Option<(String, &'static str)> {
        let fields = self.variants(t).into_iter().flat_map(|v| v.fields);
        let kind = |t: &Ty| match t {
            Ty::Atomic(_) => Some("Atomic"),
            Ty::Named(n, _) if matches!(crate::link::short_name(n), "Mutex" | "RwLock") => Some("Mutex"),
            _ => None,
        };
        fields.filter_map(|f| Some((f.name, kind(&f.ty)?))).next()
    }

    fn changed(&self, name: &str, held: Held) -> Option<Changed> {
        let is_self = source_name(name) == Some("self");
        let start = if is_self { Some(self.cx.start) } else { self.bound.get(name).copied() };
        let end = self.cx.body?.span.end;
        start.filter(|&at| at < end).map(|at| Changed { of: at..end, held, gets_borrow: false, shared: None })
    }

    /// The `&` that is written for this borrow, if a `&mut` could be there.
    pub(super) fn written_and(&self, borrow: &Expr) -> Option<Span> {
        let Kind::Ref(place) = &borrow.kind else { return None };
        let sign = self.and_signs.get(&place.span.start).filter(|s| !s.is_empty())?;
        (is_place(place) && !is_part(place) && behind_shared(place).is_none()).then(|| sign.clone())
    }

    /// `borrow` is a `&`, and something changes the value behind it.
    fn read_only(&mut self, borrow: &Expr) {
        if let Some(sign) = self.written_and(borrow) {
            let e = self.error("missing-mut-borrow", &borrow.span, "this is changed, and a `&` can only be read");
            e.help = Some("write `&mut` instead of `&`".into());
            e.fix = Fix::replace(Applies::Machine, sign, "&mut ");
            return;
        }

        if matches!(&borrow.kind, Kind::Ref(p) if p.ty == Ty::Str && is_part(p)) {
            self.error("not-mutable", &borrow.span, "an indexed text can only be read").help = Some(READ_TEXTS.into());
            return;
        }

        let name = root(borrow).and_then(source_name);
        let mut from = borrow;

        while let Kind::Deref(b) | Kind::RefMut(b) = &from.kind {
            from = b;
        }

        if let Kind::Rust(f, xs) = &from.kind {
            if matches!(&f.path, Path::Method(_, Some(_), name) if name == "deref") {
                return self.only_lends(&xs[0].ty, &xs[0].span);
            }
        }

        let is_part = matches!(from.kind, Kind::Field(..) | Kind::Index(..));

        let is_stored = match &from.kind {
            Kind::Local(n) => self.bound.get(n).is_some_and(|at| self.stored_borrows.contains(at)),
            // Or what a call gives a `&mut` to, such as the entry of a Map.
            _ => is_part || is_place(borrow),
        };

        let message = match name {
            Some(n) if is_part => {
                format!("`{n}` holds a read-only borrow here, so the value behind it can't be changed")
            }
            Some(n) => format!("`{n}` is a read-only borrow, so it can't be changed"),
            None => "this is a read-only borrow, so the value behind it can't be changed".into(),
        };

        let made = root(borrow).and_then(|n| self.made.get(self.bound.get(n)?)).filter(|_| is_part).cloned();
        let items = root(borrow).and_then(|n| self.cx.lost.get(n)).cloned();
        let is_behind_mut = !is_part && root(borrow).is_some_and(|n| self.cx.behind_mut.contains(n));
        let binding = root(borrow).filter(|_| !is_stored);
        let lent_from = binding.and_then(|n| self.lent_from.get(self.bound.get(n)?));
        let way = lent_from.filter(|from| !from.is_loop).and_then(|from| from.way.clone());
        let way = way.filter(|way| !matches!(way, Way::First { .. }));
        let is_mut_name = binding.is_some_and(|n| self.cx.vars[n].mutable);
        let is_entry =
            root(borrow).and_then(|n| self.lent_from.get(self.bound.get(n)?)).is_some_and(|from| from.is_map);
        let held = if is_stored && !is_entry { Held::StoredBorrow } else { Held::Borrow };
        let mut changed = root(borrow).filter(|_| !is_part).and_then(|n| self.changed(n, held));

        if let Some(changed) = changed.as_mut().filter(|_| name == Some("self")) {
            changed.shared = self.shared_field(borrow.ty.strip());
        }

        let found = root(borrow).filter(|_| !is_part).and_then(|n| self.found_in.get(self.bound.get(n)?)).cloned();
        let e = self.error("not-mutable", &borrow.span, message);

        if let (Some((span, fix)), Some(n)) = (made, name) {
            e.notes.push((span, format!("`{n}` gets the borrows here")));
            e.help = Some(format!("copy what `{n}` gets, with `.clone`"));
            e.fix = Some(fix);
            return;
        }

        if let Some(way) = way {
            let (help, sign, word) = match way {
                Way::Move { can_change: false, sign } => ("write `move` before the value to take it", sign, "move "),
                Way::Move { can_change: true, sign } => (
                    "write `move` before the value to take it, or `&mut` to change it in its place",
                    sign,
                    if is_mut_name { "move " } else { "&mut " },
                ),
                Way::Mut { sign } => ("write `&mut` before the value to change it in its place", sign, "&mut "),
                Way::First { .. } => unreachable!("left out above"),
            };
            e.help = Some(format!("the pattern only borrows what is in the value: {help}"));
            e.fix = Fix::replace(Applies::Maybe, sign, word);
            return;
        }

        if items.is_none() && !is_behind_mut {
            e.changes = changed;
        }

        e.help = Some(if let Some(found) = found {
            found
        } else if let Some(items) = items {
            by_place(&items)
        } else if is_behind_mut {
            BY_BORROW.into()
        } else if is_stored {
            "to change the value, store a `&mut` borrow of it instead, as in `[&mut a]`".into()
        } else {
            "borrow it mutably: `for mut`, `match &mut` or a `&mut` parameter, or change a copy made with `.clone`"
                .into()
        });
    }

    /// What a pattern borrows if it looks at `value`, and how to give it the value itself.
    pub(super) fn lent_by(&self, value: &Expr, by: &'static str) -> Option<Lent> {
        let place = match &value.kind {
            Kind::Ref(place) => place,
            _ => value,
        };

        let start = place.span.start;
        let sign = self.and_signs.get(&start).cloned().unwrap_or(start..start);

        // `match (self, kind) with` only looks at both.
        if let Kind::Tuple(_) = place.kind {
            let way = Some(Way::Move { can_change: false, sign });
            return Some(Lent { span: value.span.clone(), by, way, is_loop: false, is_map: false });
        }

        let mut from = place;
        let mut is_behind_mut = false;

        let way = loop {
            match &from.kind {
                Kind::Local(_) if is_behind_mut => break Some(Way::Mut { sign }),
                Kind::Local(_) => break Some(Way::Move { can_change: self.can_change(place), sign }),
                Kind::Field(x, ..) => from = x,
                Kind::Index(x, _) => (from, is_behind_mut) = (x, true),
                Kind::Deref(x) if matches!(x.ty, Ty::RefMut(_)) => (from, is_behind_mut) = (x, true),
                Kind::Deref(x) => match &x.kind {
                    Kind::Local(n) if self.cx.vars[n].param.is_some() && !self.keeps_borrow(n) => from = x,
                    // The loop has to take it too.
                    Kind::Local(n) => {
                        let outer = self.bound.get(n).and_then(|at| self.lent_from.get(at));
                        let mut way = outer.and_then(|outer| outer.way.clone());
                        let Some(Way::First { edits, also_inside, .. }) = &mut way else { break None };
                        edits.extend(Fix::replace(Applies::Machine, sign, "move ").into_iter().flat_map(|f| f.edits));
                        *also_inside = true;
                        break way;
                    }
                    _ => break None,
                },
                _ => break None,
            }
        };

        Some(Lent { span: value.span.clone(), by, way, is_loop: false, is_map: false })
    }

    /// How to take the items of `xs` in a loop over `xs.zip ys`, if `xs` is a value with a name.
    pub(super) fn first_of_steps(&self, steps: &Expr, all: Option<Span>) -> Option<Way> {
        let mut first = steps;

        while let Kind::Std(_, xs) | Kind::Call(_, xs) = &first.kind {
            first = xs.first()?;

            while let Kind::Ref(x) | Kind::Move(x) = &first.kind {
                first = x;
            }
        }

        let (is_steps, at) = (!std::ptr::eq(first, steps), first.span.clone());
        let mut names = names_of_place(first).filter(|_| is_steps)?;
        names[0] = source_name(names[0])?;
        let has_move = all.is_some();
        // Two edits can't stand in the same place.
        let (out, from) = match all {
            Some(all) if all.end == at.start => (None, all.start),
            Some(all) => (Fix::replace(Applies::Machine, all, ""), at.start),
            None => (None, at.start),
        };
        let take =
            [Fix::replace(Applies::Machine, from..at.start, "(move "), Fix::insert(Applies::Machine, at.end, ")")];
        let edits = [out].into_iter().chain(take).flatten().flat_map(|fix| fix.edits).collect();
        Some(Way::First { name: names.join("."), edits, has_move, also_inside: false })
    }

    /// An error if a `&` leads to `e`, unless that is a parameter whose `&` is
    /// only inferred.
    pub(super) fn refuse_shared(&mut self, e: &Expr) -> bool {
        if self.changes_guard(e) {
            return true;
        }

        let value = deref_all(e.clone());
        let Some(shared) = behind_shared(&value) else { return false };
        let Kind::Deref(borrow) = &shared.kind else { unreachable!("a `&` leads to it") };
        let is_inferred = matches!(&borrow.kind, Kind::Local(n) if self.param_of(n).is_some() && !self.keeps_borrow(n));

        if !is_inferred {
            self.read_only(borrow);
        }

        !is_inferred
    }

    /// The value itself: a copy, a move, or what the expression made. A
    /// reference stays a reference.
    pub(super) fn take(&mut self, e: Expr) -> Expr {
        if !is_place(&e) {
            if !self.is_copy(&e.ty) {
                self.need_no_drop(&e);
            }

            return e;
        }

        let (ty, span) = (e.ty.clone(), e.span.clone());

        if self.is_copy(&ty) {
            return ex(Kind::Copy(bx(e)), ty, &span);
        }

        if matches!(ty, Ty::RefMut(_)) {
            return self.take(deref(e));
        }

        self.need_own(&e);
        ex(Kind::Move(bx(e)), ty, &span)
    }

    /// What `drop` ends. A borrow has nothing to end, so that is a mistake.
    pub(super) fn dropped(&mut self, given: &Arg<'a>) -> Expr {
        // In a function for any type, only a call knows if it is a borrow.
        let is_any = match given {
            Arg::Ast(e) => self
                .types_of
                .get(&(*e as *const _))
                .is_none_or(|t| matches!(t, check::Ty::Param(_) | check::Ty::Var(_))),
            Arg::Core(_) => !self.cx.subst.vars.is_empty() || !self.cx.subst.params.is_empty(),
        };
        let x = self.arg(given, None);
        let is_lent = match &x.kind {
            Kind::Ref(of) | Kind::RefMut(of) => is_place(of),
            _ => is_place(&x) && matches!(x.ty, Ty::Ref(_) | Ty::RefMut(_)),
        };

        if is_lent && !is_any {
            let (note, help, fix) = self.to_drop_it(&x);
            let what = match &x.kind {
                Kind::Local(name) => shown(name),
                _ => "this value".into(),
            };
            let e = self.error(
                "move-out-of-borrow",
                &x.span,
                format!("{what} is only borrowed here, so `drop` does nothing to it"),
            );
            e.label = Some("`drop` needs the value itself".into());
            e.notes.extend(note);
            e.help = Some(help);
            e.fix = fix;
            return x;
        }

        let before = self.notes.errors.len();
        let (_, help, _) = self.to_drop_it(&x);
        let x = self.take(x);

        for e in self.notes.errors[before..].iter_mut().filter(|e| e.code == "move-out-of-borrow") {
            (e.help, e.fix, e.better) = (Some(help.clone()), None, None);
        }

        x
    }

    /// Where the borrow in a `drop` is from, and how to have the value there.
    fn to_drop_it(&self, x: &Expr) -> (Option<(Span, String)>, String, Option<Fix>) {
        const NOT_OURS: &str = "leave out this `drop`: a value ends with what owns it";

        if let Kind::Ref(of) | Kind::RefMut(of) = &x.kind {
            if let Some(sign) = self.and_signs.get(&of.span.start).cloned() {
                return (
                    None,
                    "leave out the `&`, if nothing needs the value after this".into(),
                    Fix::replace(Applies::Maybe, sign, ""),
                );
            }
        }

        fn is_item(x: &Expr) -> bool {
            matches!(&x.kind, Kind::Index(..)) || matches!(&x.kind, Kind::Field(of, _) | Kind::Deref(of) if is_item(of))
        }

        let Some(name) = root(x).filter(|_| !is_item(x)) else { return (None, NOT_OURS.into(), None) };
        let ty = self.cx.vars.get(name).map_or(&Ty::Unit, |v| v.ty.strip());

        if let Some(from) = self.bound.get(name).and_then(|at| self.lent_from.get(at)) {
            let note = (from.span.clone(), format!("{} is borrowed from here", shown(name)));
            let help =
                format!("take the value with `move` in the {} that borrows it, or leave out this `drop`", from.by);
            return (Some(note), help, None);
        }

        if source_name(name) == Some("self") {
            let help =
                "to take the value, write `self` without a `&` in the first line of the method, and in its `val` \
                        line if it has one";
            return (None, help.into(), None);
        }

        let Some((at, is_promised)) = self.cx.params.get(name) else { return (None, NOT_OURS.into(), None) };
        let note = (at.clone(), format!("the caller only lends {}", shown(name)));

        if *is_promised {
            return (Some(note), NOT_OURS.into(), None);
        }

        let name = source_name(name).unwrap_or(name);
        let help = format!(
            "to take the value, give the parameter its type without a `&`, as in `({name}: {ty})`, also in the `val` line \
             if there is one"
        );
        (Some(note), help, None)
    }

    /// `{ order with count: order.count + 1 }` reads `order` before the rest of it is taken. If a
    /// field goes into another one, or into its own new value, the record gets a place of its own
    /// where that field can be filled again. Gives what comes before the update.
    pub(super) fn read_before(&mut self, base: &mut Expr, fields: &mut Vec<(String, Expr)>) -> Vec<Stmt> {
        let (Kind::Move(place) | Kind::Copy(place)) = &base.kind else { return vec![] };
        let Some(names) = names_of_place(place) else { return vec![] };
        let (mut is_read, mut gone) = (false, HashSet::new());

        for (_, x) in fields.iter_mut() {
            each_part(x, &mut |x| match &x.kind {
                Kind::Local(name) => is_read |= name == names[0],
                Kind::Move(of) => {
                    let of = names_of_place(of).unwrap_or_default();
                    let inside = of.strip_prefix(&names[..]).unwrap_or_default();
                    gone.extend(inside.first().map(|field| field.to_string()));
                }
                _ => {}
            });
        }

        if !is_read {
            return vec![];
        }

        let (mut stmts, span) = (vec![], base.span.clone());

        if !gone.is_empty() {
            let last = names[names.len() - 1];
            let own = self.fresh_for(source_name(last).unwrap_or(last));
            let names: Vec<String> = names.into_iter().map(String::from).collect();
            stmts.push(self.let_name(&own, base.clone()));
            fields.iter_mut().for_each(|(_, x)| rename_place(x, &names, &own));
            let place = self.local(&own, &span);
            *base = self.take(place);
        }

        for (_, x) in fields.iter_mut() {
            let new = self.fresh("field");
            let (ty, span) = (x.ty.clone(), x.span.clone());
            stmts.push(self.let_name(&new, x.clone()));
            let new = self.local(&new, &span);
            *x = self.own_as(new, &ty);
        }

        if let Kind::Move(place) = &base.kind {
            for (f, x) in fields.extract_if(.., |(f, _)| gone.contains(f)) {
                let field = ex(Kind::Field(place.clone(), f), x.ty.clone(), &x.span);
                stmts.push(Stmt::Assign(field, x));
            }
        }

        stmts
    }
    pub(super) fn let_name(&mut self, name: &str, value: Expr) -> Stmt {
        let ty = value.ty.clone();
        self.cx.vars.insert(name.to_string(), Var { ty: ty.clone(), mutable: true, param: None });
        Stmt::Let { pat: Pat::Bind(name.to_string(), ty, false), value, else_: None }
    }

    /// A parameter `f: &(u8 -> u8)` can be any function, and a place for a `&(u8 -> u8)` only has
    /// one that is stored.
    #[inline(never)]
    fn borrowed_function_kept(&mut self, e: Expr) -> Expr {
        let message = "a borrow of a function can't be kept, as in a field or a list";
        self.error("unsupported", &e.span, message).help = Some(
            "keep the function itself: take it without the `&`, and write the type of the place without it".into(),
        );
        unit(&e.span)
    }

    /// A value of exactly type `want`.
    pub(super) fn own_as(&mut self, e: Expr, want: &Ty) -> Expr {
        if let (Ty::Lazy(_), Ty::Vector(_) | Ty::Range(_)) = (want, &e.ty) {
            let chain = self.kept_lazy(e);
            return self.own_as(chain, want);
        }

        if let Ty::RefMut(to) = want {
            if is_place(&e) {
                let e = self.borrow_mut_to(e, to);
                return self.same_borrows(e, want);
            }
        }

        if matches!(&e.ty, Ty::Stored(signature) if **signature == *want) {
            return self.take(e);
        }

        if let Ty::Stored(signature) = want {
            if e.ty == **signature {
                let span = e.span.clone();
                let value = self.take(e);
                return ex(Kind::Std("function.store", vec![value]), want.clone(), &span);
            }

            // One of several functions can take its items in another way than the others.
            let is_function = matches!(&e.ty, Ty::Fn(..) | Ty::Stored(_));

            if let Ty::Fn(params, ret) = &**signature {
                if is_function && e.ty != *want {
                    let value = self.take(e);
                    let f = self.made_fn(value, signature, params, ret);
                    return self.own_as(f, want);
                }
            }
        }

        if &e.ty == want || diverges(&e) {
            return self.take(e);
        }

        // An item of a `Vector<&String>`, for a method that takes any `&T`.
        if let Ty::Ref(item) = want {
            if matches!(**item, Ty::Ref(_)) {
                let (e, span) = (self.own_as(e.clone(), item), e.span);
                return ex(Kind::Ref(bx(e)), want.clone(), &span);
            }
        }

        // The `&` of a place with a `&mut`, for a method that gives any `&T`.
        if let (Kind::Ref(of), Ty::Ref(item)) = (&e.kind, want) {
            if let Kind::Deref(held) = &of.kind {
                if held.ty == **item {
                    return ex(Kind::Ref(held.clone()), want.clone(), &e.span);
                }
            }
        }

        if let Ty::Ref(_) | Ty::RefMut(_) = want {
            let e = if let Ty::RefMut(to) = want { self.borrow_mut_to(e, to) } else { self.borrow(e) };

            // An item of a `Vector<() -> u32>`, for a function that takes any `&T`.
            if let (Ty::Ref(held), Ty::Ref(function)) = (&e.ty, want) {
                if matches!(&**held, Ty::Stored(signature) if signature == function) {
                    return Expr { ty: want.clone(), ..e };
                }
            }

            if let (Ty::Ref(function), Ty::Ref(held)) = (&e.ty, want) {
                if matches!(&**held, Ty::Stored(signature) if signature == function) {
                    return self.borrowed_function_kept(e);
                }
            }

            return self.same_borrows(e, want);
        }

        if matches!(e.ty, Ty::Ref(_) | Ty::RefMut(_)) {
            return self.own_as(deref(e), want);
        }

        // `&String?` is a borrow, or `None`.
        if let (Ty::Option(t), Ty::Option(lent)) = (&e.ty, want) {
            if matches!(&**lent, Ty::Ref(l) if l == t) {
                let span = e.span.clone();
                let e = self.borrow(e);
                return ex(Kind::Std("option.lent", vec![e]), want.clone(), &span);
            }
        }

        // Rust lends each item. One that is `Copy` is the value itself here, as a number is.
        if let (Ty::Vector(lent), Ty::Vector(item)) = (&e.ty, want) {
            if matches!(&**lent, Ty::Ref(t) if t == item) && self.is_copy(item) {
                let (lent, span) = ((**lent).clone(), e.span.clone());
                let name = self.fresh("item");
                let (items, _) = self.items(e, &lent);
                let params = vec![(name.clone(), lent.clone())];
                let body = deref(ex(Kind::Local(name), lent.clone(), &span));
                let ty = Ty::Fn(vec![lent], item.clone());
                let copy = ex(Kind::Closure { params, body: bx(body), moves: false }, ty, &span);
                return super::library::step("steps.map", vec![items, copy], (**item).clone(), &span);
            }
        }

        // A deliberate `Range` where a Vector is wanted.
        if let (Ty::Range(_), Ty::Vector(_)) = (&e.ty, want) {
            let span = e.span.clone();
            let r = self.borrow(e);
            return ex(Kind::Std("range.to_vector", vec![r]), want.clone(), &span);
        }

        // What stands for an expression that already has an error.
        if matches!(e.kind, Kind::Unit) {
            return e;
        }

        if has_brackets(&e.ty) && has_brackets(want) {
            self.other_brackets(&e, want);
            return e;
        }

        if self.is_settled(&e, want) {
            return e;
        }

        if self.has_own_texts(&e, want) || self.need_texts(&e, "move-out-of-borrow") {
            return e;
        }

        if without_borrows(&e.ty) == e.ty {
            let message = format!("expected `{want}`, found `{}`", e.ty);
            // The same types, but for a `&`.
            let help = match &e.kind {
                // A list in a list is one of Rust there, and what it lends of that is gone after the call.
                Kind::Rust(f, _) => {
                    let is_collect = matches!(&f.path, Path::Method(_, _, name) if name == "collect");
                    let first = if is_collect { ", with `.cloned` before the `.collect`" } else { "" };
                    format!("Rust gets a copy of these, and can't lend yours: write `{}`{first}", e.ty)
                }
                _ if borrowed_option(want, &e.ty).is_some() => {
                    borrowed_option(want, &e.ty).map(borrow_of_option).unwrap_or_default()
                }
                _ => "a `&` inside a type counts too: write the type that the value has, or take the borrows of all \
                      items, as in `.map (fun x -> x)`"
                    .into(),
            };
            let is_same = without_borrows(want) == e.ty;
            self.error("type-mismatch", &e.span, message).help = is_same.then_some(help);
            return e;
        }

        // `slot.take`, where the `slot` has the mistake.
        let is_told =
            |x: &CheckError| x.code == "not-mutable" && e.span.start <= x.span.start && x.span.end <= e.span.end;

        if self.notes.errors.iter().any(is_told) {
            return e;
        }

        let label = format!("this is a `{}`", e.ty);
        let (mut copy, fix) = self.copy_borrowed(&e);
        let mut better = None;

        if self.is_result(&e.span) && (Self::lends_of_caller(&e) || text_parts::rust_lends_of_caller(&e)) {
            better = self.lending_result(&e.ty, &copy);
            copy += &format!(", or write that the function gives a `{}`", e.ty);
        }

        let err =
            self.error("move-out-of-borrow", &e.span, "this holds borrowed values, but owned ones are needed here");
        err.label = Some(label);
        err.help = Some(copy);
        err.fix = fix;
        err.better = better;
        e
    }

    /// `e` is a borrow, and what is in it must be borrowed as in `want`.
    pub(super) fn same_borrows(&mut self, e: Expr, want: &Ty) -> Expr {
        let (is, needed) = (e.ty.strip(), want.strip());

        if matches!((borrow_there(want), &e.ty), (Some(_), Ty::RefMut(of)) if **of == *needed) {
            let message = format!("expected a `&mut` of a `&{needed}`, found one of the `{needed}` itself");
            let help = "give the borrow a name that can change, as in `let mut rest = &text`, and write `&mut rest`";
            self.error("type-mismatch", &e.span, message).help = Some(help.into());
        } else if is != needed && has_brackets(is) && has_brackets(needed) {
            self.other_brackets(&e, needed);
        } else if is != needed && without_borrows(is) == without_borrows(needed) {
            if self.is_settled(&e, needed) {
                return e;
            }

            if self.has_own_texts(&e, want) || self.need_texts(&e, "type-mismatch") {
                return e;
            }

            let message = format!("expected `{needed}`, found `{is}`");
            let (copy, fix) = self.copy_borrowed(&e);
            // Copies don't help where borrows are needed.
            let is_plain = without_borrows(needed) == *needed;
            // A change of the copy would be lost.
            let is_changed = matches!(want, Ty::RefMut(_));
            let fix = fix.filter(|_| is_plain && !is_changed);
            let way = match (is_changed, is_plain) {
                (true, _) => String::new(),
                (_, true) => format!("{copy}, or "),
                (_, false) => "take the borrows of all items, as in `.map (fun x -> x)`, or ".into(),
            };
            let help = format!("a `&` inside a type counts too: {way}write the same type in both places");
            let err = self.error("type-mismatch", &e.span, message);
            (err.help, err.fix) = (Some(help), fix);
        }

        e
    }

    /// `e` is a Rust type with something else in its brackets than `want` has.
    fn other_brackets(&mut self, e: &Expr, want: &Ty) {
        let (is, needed) = (e.ty.strip(), want.strip());

        // The function that this value goes to, or comes from, has an error for it.
        if has_unnamed(is) && has_unnamed(needed) && self.notes.errors.iter().any(|e| e.code == "unsupported") {
            return;
        }

        let help = if has_unwritable(is) {
            "Nozomi has no name for that type: use the value where it comes from, or take out what is in it"
        } else {
            "Rust can't change what is in the brackets, and a `&` counts too: write the type that the value has"
        };
        let message = format!("expected `{needed}`, found `{is}`");
        self.error("type-mismatch", &e.span, message).help = Some(help.into());
    }

    pub(super) fn borrow(&mut self, e: Expr) -> Expr {
        let e = deref_all(e);
        let (ty, span) = (e.ty.clone().by_ref(), e.span.clone());

        match self.lasting_constant(&e) {
            Some(constant) => ex(constant, ty, &span),
            None => ex(Kind::Ref(bx(e)), ty, &span),
        }
    }
    /// The `&STANDARD` of a constant of a crate is there for as long as the program runs, if
    /// nothing in it can change.
    fn lasting_constant(&self, e: &Expr) -> Option<Kind> {
        let Kind::Rust(f, xs) = &e.kind else { return None };
        let (Path::Free(path), RustTy::Named(of, args)) = (&f.path, &f.ret) else { return None };
        let about = self.crates.types.get(of)?;

        if !f.is_value || !xs.is_empty() || !args.is_empty() || about.lifetimes > 0 || about.has_cell {
            return None;
        }

        let path = Path::Free(format!("const {{ &{path} }}"));
        let lent = RustFn { path, ret: RustTy::Ref(false, f.ret.clone().boxed()), ..(**f).clone() };
        Some(Kind::Rust(lent.into(), vec![]))
    }
    /// The `&mut` of a value. One that a `&` leads to can't be changed.
    pub(super) fn borrow_mut(&mut self, e: Expr) -> Expr {
        self.borrow_place_mut(deref_all(e))
    }
    /// The `&mut` of a place. What is there can itself be a borrow, and the
    /// place can get another one.
    pub(super) fn borrow_mut_of_place(&mut self, e: Expr) -> Expr {
        let e = match (&e.kind, &e.ty) {
            _ if self.crates.is_used() && is_from_copy(&e) => deref_all(e),
            (Kind::Field(..) | Kind::Index(..), Ty::Ref(_)) => e,
            (Kind::Local(n), Ty::Ref(_)) if self.cx.vars[n].mutable || self.keeps_borrow(n) => e,
            (_, t) if borrow_there(t).is_some() => deref(e),
            _ => deref_all(e),
        };

        self.borrow_place_mut(e)
    }
    /// The one of these two that gives a `&mut` to a `to`.
    pub(super) fn borrow_mut_to(&mut self, e: Expr, to: &Ty) -> Expr {
        if matches!((to, &e.ty), (Ty::Ref(_), Ty::Ref(_))) && is_place(&e) && !is_from_copy(&e) {
            self.borrow_place_mut(e)
        } else if matches!(to, Ty::Ref(_)) {
            self.borrow_mut_of_place(e)
        } else {
            self.borrow_mut(e)
        }
    }
    /// `&mut xs[0]` where the value is changed, and not which borrow is in `xs`.
    pub(super) fn mut_of_value(&mut self, e: Expr) -> Expr {
        if borrow_there(&e.ty).is_some() {
            self.borrow_mut(e)
        } else {
            e
        }
    }
    fn borrow_place_mut(&mut self, e: Expr) -> Expr {
        let before = self.notes.errors.len();

        if matches!(e.kind, Kind::FromRust(..)) {
            self.unsupported(&e.span, A_NAME_IN_RUST);
        } else if self.crates.is_used() && is_from_copy(&e) {
            // A number in a list of Rust is there as it is here, so it needs no copy.
            if let Some((there, _)) = self.rust_place(&e).filter(|(_, t)| t.is_same()) {
                return Expr { ty: Ty::RefMut(bx(e.ty)), ..there };
            }

            // Or that value only lets others read it, which has an error by now.
            if !self.notes.errors.iter().any(|x| e.span.contains(&x.span.start)) {
                self.unsupported(&e.span, A_PART_OF_RUST);
            }
        }

        if self.notes.errors.len() == before {
            self.need_mut(&e);
        }

        let (ty, span) = (Ty::RefMut(bx(e.ty.clone())), e.span.clone());
        ex(Kind::RefMut(bx(e)), ty, &span)
    }
    /// What `match` and `for` do with a place: borrow it, or copy a
    /// `Copy` value.
    pub(super) fn borrow_place(&mut self, e: Expr) -> Expr {
        if !is_place(&e) {
            return e;
        }

        let e = deref_all(e);

        if self.is_copy(&e.ty) {
            self.take(e)
        } else {
            self.borrow(e)
        }
    }
}

/// What is read where it is: by a borrow, a `for` or a `match`.
fn in_place<'e>(e: &'e Expr, out: &mut Vec<&'e Expr>) {
    match &e.kind {
        Kind::Std("clone", xs) => return xs.iter().for_each(|x| x.parts_ref(&mut |x| in_place(x, out))),
        // What a function inside this one uses of it. The error is at its use there.
        Kind::Call(_, xs) => return xs.iter().filter(|x| x.span != e.span).for_each(|x| in_place(x, out)),
        Kind::Local(_) if matches!(e.ty, Ty::Ref(_)) => out.push(e),
        Kind::Ref(x) | Kind::Match(x, _) => out.push(x),
        Kind::Block(stmts, _) => {
            for stmt in stmts {
                if let Stmt::For { iter: Iter::Items(items), .. } = stmt {
                    out.push(items);
                }
            }
        }
        _ => {}
    }

    e.parts_ref(&mut |x| in_place(x, out));
}

/// The nearest place under `e` that a `&` leads to.
fn behind_shared(e: &Expr) -> Option<&Expr> {
    match &e.kind {
        Kind::Field(b, ..) | Kind::Index(b, _) => behind_shared(b),
        Kind::Deref(b) if matches!(b.ty, Ty::Ref(_)) => Some(e),
        Kind::Deref(b) => behind_shared(b),
        _ => None,
    }
}

/// The call that gave the borrow which `e` is behind.
fn called(e: &Expr) -> Option<&Expr> {
    match &e.kind {
        Kind::Field(b, ..) | Kind::Deref(b) => called(b),
        Kind::Call(..) => Some(e),
        _ => None,
    }
}

/// Can the program write something behind this call? In `xs.map .bytes`, it can't.
fn is_call_written(call: &Expr) -> bool {
    let Kind::Call(_, xs) = &call.kind else { return false };
    xs.iter().all(|x| root(x).is_none_or(is_written))
}

/// Is it `text.bytes`, and not `String.bytes text`?
fn is_bytes_of_name(call: &Expr) -> bool {
    let Kind::Call(name, xs) = &call.kind else { return false };
    name == "string_bytes" && is_call_written(call) && xs[0].span.start == call.span.start
}

const PART_HELP: &str =
    "only `sort` and `par_sort`, `sort_by`, `sort_with`, `reverse`, `swap`, `fill` and Rust functions that \
     take a `&mut [T]` can change it. A loop over the range can change its items one by one, and a \
     function of your own can take the whole Vector and the range";
/// How to change what a `&mut` inside a value leads to.
/// The `u32` if a `(&mut u32)?` is wanted and there is a `u32?`.
fn borrowed_option<'t>(want: &'t Ty, found: &Ty) -> Option<&'t Ty> {
    match (want, found) {
        (Ty::Option(held), Ty::Option(own)) => match &**held {
            Ty::RefMut(of) if of == own => Some(of),
            _ => None,
        },
        _ => None,
    }
}

fn borrow_of_option(of: &Ty) -> String {
    format!("`&mut {of}?` is an Option with a borrow in it: a borrow of an Option is a `&mut ({of}?)`")
}

const BY_BORROW: &str =
    "write `&mut` or `move` before the value that the pattern is for, as in `match &mut pair` or `match move pair`";

/// How to change the items that a chain only gives.
fn by_place(Items { name: items, is_map }: &Items) -> String {
    let name = items.trim_matches('`');

    match is_map {
        true => format!("to change the values of {items}, write `for (_, value) in &mut {name}`"),
        false => format!("to change {items}, go over its places, as in `for i in 0..{name}.len` with `{name}[i]`"),
    }
}

fn each_part(e: &mut Expr, see: &mut dyn FnMut(&Expr)) {
    see(e);
    e.parts(&mut |x| each_part(x, see));
}
/// This place has the name `new` now.
fn rename_place(e: &mut Expr, names: &[String], new: &str) {
    if names_of_place(e).is_some_and(|all| all == names) {
        e.kind = Kind::Local(new.to_string());
    } else {
        e.parts(&mut |x| rename_place(x, names, new));
    }
}
/// `order`, `address` and `city` of `order.address.city`.
fn names_of_place(e: &Expr) -> Option<Vec<&str>> {
    match &e.kind {
        Kind::Local(name) => Some(vec![name]),
        Kind::Deref(of) => names_of_place(of),
        Kind::Field(of, field) => {
            let mut names = names_of_place(of)?;
            names.push(field);
            Some(names)
        }
        _ => None,
    }
}
