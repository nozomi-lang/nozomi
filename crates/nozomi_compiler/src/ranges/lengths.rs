//! Finds the indices that are inside their Vector, which need no check.
//!
//! What is known at one place of a function is a list of facts, `i + room <= xs.len`.
//! `xs[i]` needs no check if there is one with a `room` of at least 1:
//!
//! ```text
//! let last = xs.len - 1  // last + 1 <= xs.len
//! for i in 0..last       // i + 2 <= xs.len
//!   xs[i + 1]            // inside
//! xs.pop                 // nothing is known about `xs.len` any more
//! ```
//!
//! A fact is about the values that a name and a length have right now. It ends
//! when the name gets another value, unless that is known to be small enough
//! too, and when something may change how many items the Vector has:
//!
//! - It, or a value that it is a part of, is assigned, moved or borrowed with
//!   `&mut`. That borrow may live on, but `xs.len` ends it, and each fact comes
//!   from reading `xs.len` or from making `xs`.
//! - A closure does one of these. The fact ends where the closure is made,
//!   because the calls can come at any time after that.
//! - A loop does one of these in its body: then nothing is known at the start
//!   of a round.
//!
//! `xs[i] = x` changes an item, and not how many there are.

use super::*;
use std::rc::Rc;

/// More facts than this are too slow to go through, and the oldest ones go.
const MOST: usize = 64;

/// `name + room <= list.len`
#[derive(Clone, Debug)]
struct Fact {
    name: Rc<str>,
    /// `name` is a list too, and this is about its length.
    is_length: bool,
    list: Rc<str>,
    room: i128,
}

/// The lists that a number fits in, and the room that it leaves.
pub(super) type Rooms = Vec<(Rc<str>, i128)>;

#[derive(Clone, Default)]
pub(super) struct Facts(Vec<Fact>);

impl Facts {
    fn of(&self, name: &str, is_length: bool) -> Rooms {
        let facts = self.0.iter().filter(|f| f.is_length == is_length && *f.name == *name);
        facts.map(|f| (f.list.clone(), f.room)).collect()
    }

    fn add(&mut self, name: &str, is_length: bool, (list, room): (Rc<str>, i128)) {
        if is_length && is_related(name, &list) {
            return;
        }

        let known = self.0.iter_mut().find(|f| f.is_length == is_length && *f.name == *name && f.list == list);

        if let Some(f) = known {
            f.room = f.room.max(room);
            return;
        }

        if self.0.len() == MOST {
            self.0.remove(0);
        }

        self.0.push(Fact { name: name.into(), is_length, list, room });
    }

    /// What holds in both.
    pub(super) fn join(&mut self, other: &Facts) {
        self.0.retain_mut(|f| {
            let same = |o: &&Fact| o.is_length == f.is_length && o.name == f.name && o.list == f.list;
            let Some(o) = other.0.iter().find(same) else { return false };
            f.room = f.room.min(o.room);
            true
        });
    }

    /// These names get other values.
    pub(super) fn forget(&mut self, names: &HashSet<String>) {
        self.0.retain(|f| f.is_length || !names.contains(&*f.name));
    }
    pub(super) fn forget_name(&mut self, name: &str) {
        self.0.retain(|f| f.is_length || *f.name != *name);
    }

    /// These lists may get another length.
    pub(super) fn end(&mut self, lists: &HashSet<String>) {
        lists.iter().for_each(|list| self.end_list(list));
    }
    pub(super) fn end_list(&mut self, list: &str) {
        self.0.retain(|f| !is_related(&f.list, list) && !(f.is_length && is_related(&f.name, list)));
    }
}

/// Is one of these places inside the other, as `world.rows` is in `world`?
pub(super) fn is_related(a: &str, b: &str) -> bool {
    let (long, short) = if a.len() > b.len() { (a, b) } else { (b, a) };
    long.strip_prefix(short).is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
}

/// A variable or a field of one, as `world.rows`. A borrow stands for what it
/// borrows, which nothing else can change while it is used.
pub(super) fn path(place: &Expr) -> Option<String> {
    match &place.kind {
        Kind::Local(name) => Some(name.clone()),
        Kind::Field(of, name) => Some(format!("{}.{name}", path(of)?)),
        Kind::Copy(x) | Kind::Ref(x) => path(x),
        Kind::Deref(x) if matches!(x.ty, Ty::Ref(_) | Ty::RefMut(_)) => path(x),
        // `text.bytes`
        Kind::Call(name, xs) if name == "string_bytes" => Some(format!("{}.utf8", path(&xs[0])?)),
        _ => None,
    }
}

/// The place whose lists may get another length when `place` changes. An item
/// of a Vector isn't one: the Vector still has as many.
pub(super) fn changed(place: &Expr) -> Option<String> {
    path(place).filter(|_| !matches!((&place.kind, &place.ty), (Kind::Local(_), Ty::Int(_))))
}

/// The Vector whose length this is. A String has as many bytes as its own one.
fn measured(e: &Expr) -> Option<String> {
    match &e.kind {
        Kind::Call(name, xs) if name == "vector_len" && matches!(xs[0].ty.strip(), Ty::Vector(_)) => path(&xs[0]),
        Kind::Call(name, xs) if name == "string_len" => Some(format!("{}.utf8", path(&xs[0])?)),
        _ => None,
    }
}

/// Is it made of names, numbers and lengths only? Then nothing in it changes
/// what another part of it reads.
fn is_plain(e: &Expr) -> bool {
    match &e.kind {
        Kind::Int(_) | Kind::Local(_) => true,
        Kind::Field(x, _) | Kind::Deref(x) | Kind::Copy(x) | Kind::Ref(x) => is_plain(x),
        Kind::Arith(_, a, b, _) => is_plain(a) && is_plain(b),
        Kind::Std("int.from" | "int.min" | "int.max", xs) => xs.iter().all(is_plain),
        Kind::Call(..) => measured(e).is_some(),
        _ => false,
    }
}

/// The same lists with this much more room.
pub(super) fn shifted(rooms: Rooms, by: i128) -> Rooms {
    rooms.into_iter().filter_map(|(list, room)| Some((list, room.checked_add(by)?))).collect()
}

/// The room of `a op b` in the lists that `a` and `b` fit in. The whole numbers
/// `op` gives are the real ones: it stops the program if they don't fit.
pub(super) fn rooms_after(op: BinOp, a: (Rooms, Range), b: (Rooms, Range)) -> Rooms {
    use BinOp::*;
    let ((mut rooms, a), (others, b)) = (a, b);

    match op {
        Add => {
            let mut all = shifted(rooms, -b.1);
            all.extend(shifted(others, -a.1));
            all
        }
        Sub => shifted(rooms, b.0),
        // At most `a`.
        Div if a.0 >= 0 && b.0 >= 0 => rooms,
        Shr if a.0 >= 0 => rooms,
        // At most `a`, and less than `b`.
        Rem if a.0 >= 0 && b.0 >= 0 => {
            rooms.extend(shifted(others, 1));
            rooms
        }
        // At most both.
        And if a.0 >= 0 && b.0 >= 0 => {
            rooms.extend(others);
            rooms
        }
        _ => Vec::new(),
    }
}

impl Prover<'_> {
    /// The lists that the number `e` fits in, for an `e` that was worked out just now.
    pub(super) fn rooms(&self, e: &Expr, st: &State) -> Rooms {
        match &e.kind {
            Kind::Local(name) if matches!(e.ty, Ty::Int(_)) => st.facts.of(name, false),
            Kind::Copy(x) | Kind::Ref(x) | Kind::Deref(x) => self.rooms(x, st),
            Kind::Std("int.from", xs) => self.rooms(&xs[0], st),
            Kind::Std("int.min", xs) if xs.iter().all(is_plain) => xs.iter().flat_map(|x| self.rooms(x, st)).collect(),
            Kind::Arith(op, a, b, _) if is_plain(a) && is_plain(b) => {
                let (Some(ra), Some(rb)) = (self.known(a, st), self.known(b, st)) else { return Vec::new() };
                rooms_after(*op, (self.rooms(a, st), ra), (self.rooms(b, st), rb))
            }
            Kind::Call(..) => {
                let Some(list) = measured(e) else { return Vec::new() };
                let mut rooms = st.facts.of(&list, true);

                if !self.names.has_address(&list) {
                    rooms.push((list.into(), 0));
                }

                rooms
            }
            _ => Vec::new(),
        }
    }

    /// `name` has a new value, which fits in these lists.
    pub(super) fn set_rooms(&self, name: &str, rooms: Rooms, st: &mut State) {
        st.facts.forget_name(name);

        if !self.names.shared.contains(name) {
            rooms.into_iter().for_each(|room| st.facts.add(name, false, room));
        }
    }

    /// The number `e` fits in these lists, so what it is made of does too.
    pub(super) fn fit(&self, e: &Expr, rooms: Rooms, st: &mut State) {
        if rooms.is_empty() {
            return;
        }

        match &e.kind {
            Kind::Copy(x) | Kind::Ref(x) => self.fit(x, rooms, st),
            Kind::Std("int.from", xs) => self.fit(&xs[0], rooms, st),
            Kind::Local(name) if matches!(e.ty, Ty::Int(_)) && !self.names.shared.contains(name) => {
                rooms.into_iter().for_each(|room| st.facts.add(name, false, room));
            }
            Kind::Arith(op @ (BinOp::Add | BinOp::Sub), a, b, _) if is_plain(a) && is_plain(b) => {
                let (Some(ra), Some(rb)) = (self.known(a, st), self.known(b, st)) else { return };

                if *op == BinOp::Add {
                    self.fit(a, shifted(rooms.clone(), rb.0), st);
                    self.fit(b, shifted(rooms, ra.0), st);
                } else {
                    self.fit(a, shifted(rooms, -rb.1), st);
                }
            }
            Kind::Call(..) => {
                let Some(list) = measured(e).filter(|list| !self.names.has_address(list)) else { return };
                rooms.into_iter().for_each(|room| st.facts.add(&list, true, room));
            }
            _ => {}
        }
    }

    /// `a + more <= b`
    pub(super) fn learn_rooms(&self, a: &Expr, b: &Expr, more: i128, st: &mut State) {
        let rooms = shifted(self.rooms(b, st), more);
        self.fit(a, rooms, st);
    }

    /// `let name = value`: a Vector that is made with `count` items has them.
    pub(super) fn learn_length(&self, name: &str, value: &Expr, st: &mut State) {
        let Kind::Call(f, xs) = &value.kind else { return };

        if f == "vector_filled" && !self.names.has_address(name) {
            self.fit(&xs[0], vec![(name.into(), 0)], st);
        }
    }

    pub(super) fn fits_in(&self, list: &Expr, index: &Expr, st: &State) -> bool {
        matches!(list.ty, Ty::Vector(_))
            && path(list).is_some_and(|list| self.rooms(index, st).iter().any(|r| *r.0 == *list && r.1 >= 1))
    }

    /// Leaves out the check of `list[index]`, or puts it back.
    pub(super) fn settle_index(&self, list: &Expr, index: &mut Expr, st: &State) {
        if self.fits_in(list, index, st) {
            let bare = Expr { kind: Kind::Unit, ty: index.ty.clone(), span: index.span.clone() };
            let inner = std::mem::replace(index, bare);
            index.kind = Kind::Std("index.inside", vec![inner]);
        }
    }
}

/// An index as the program has it, with its check.
pub(super) fn checked_index(index: &mut Expr) {
    if let Kind::Std("index.inside", xs) = &mut index.kind {
        *index = xs.pop().expect("the index");
    }
}
