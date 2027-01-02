//! Comparing and cloning, also where a type has its own `impl Eq`, `impl Ord` or `impl Clone`.

use super::ends::Owner;
use super::map::{key_at, value_at, Map, GAP};
use super::room;
use super::run::{Machine, Out};
use super::steps::At;
use super::types::{Form, FormId, Named, Own, BYTE};
use super::value::{another_type, Start, Value};
use std::cmp::Ordering;
use std::rc::Rc;

impl Machine<'_> {
    /// Are these two the same? They are borrows, and one side can have borrows in it where the
    /// other one has values.
    pub fn same(&mut self, a: &Value, b: &Value, [of, with]: [FormId; 2], at: At) -> Result<bool, Out> {
        if !self.code.has_own[of as usize] {
            let order = self.order_of(a, b, [of, with]);
            self.was_room(at)?;
            return Ok(order == Some(Ordering::Equal));
        }

        // An `impl Ord` alone says nothing about `==`.
        let own = self.own_of(of);

        match own.eq {
            Some(eq) => Ok(self.call_own(eq, own, a, b, at)?.bool()),
            None => {
                let order = self.inside(at, |m| m.parts_in_order(a, b, of, at, true))?;
                Ok(order == Some(Ordering::Equal))
            }
        }
    }

    /// Which one comes first? `None` if there is a NaN in them.
    pub fn order(&mut self, a: &Value, b: &Value, [of, with]: [FormId; 2], at: At) -> Result<Option<Ordering>, Out> {
        if !self.code.has_own[of as usize] {
            let order = self.order_of(a, b, [of, with]);
            self.was_room(at)?;
            return Ok(order);
        }

        let own = self.own_of(of);

        match own.cmp {
            Some(cmp) => Ok(Some(self.call_own(cmp, own, a, b, at)?.int().cmp(&0))),
            None => self.inside(at, |m| m.parts_in_order(a, b, of, at, false)),
        }
    }
    fn own_of(&self, form: FormId) -> Own {
        match &self.code.forms[form as usize] {
            Form::Struct(named) => named.own,
            Form::Enum(_, own) => *own,
            _ => Own::default(),
        }
    }

    fn call_own(&mut self, function: u32, own: Own, a: &Value, b: &Value, at: At) -> Result<Value, Out> {
        self.give_own(own, a);
        self.give_own(own, b);
        self.call(function, at)
    }
    /// What a function of the type gets: the value itself if it is `Copy`, or else the borrow.
    fn give_own(&mut self, own: Own, borrow: &Value) {
        let given = if own.is_copied { self.behind(borrow, Value::copy) } else { self.copy_to_read(borrow) };
        self.stack.push(given);
    }

    /// Part by part, where one of them has its own function for it.
    fn parts_in_order(
        &mut self,
        a: &Value,
        b: &Value,
        of: FormId,
        at: At,
        only_same: bool,
    ) -> Result<Option<Ordering>, Out> {
        let code = self.code;
        let tag_of = |m: &Self, v: &Value| m.behind(v, |v| if v.is_none() { 0 } else { v.tag() });

        let forms: Vec<FormId> = match &code.forms[of as usize] {
            Form::Lent(of) => {
                let [a, b] = [a, b].map(|v| self.without_outer(v));

                if only_same {
                    return Ok(self.same(&a, &b, [*of, *of], at)?.then_some(Ordering::Equal));
                }

                return self.order(&a, &b, [*of, *of], at);
            }
            Form::List(of) => {
                let lengths = [a, b].map(|v| self.length(v));

                if only_same && lengths[0] != lengths[1] {
                    return Ok(None);
                }

                for i in 0..lengths[0].min(lengths[1]) {
                    let order = self.part_in_order(a, b, i as u32, *of, at, only_same)?;

                    if order != Some(Ordering::Equal) {
                        return Ok(order);
                    }
                }

                return Ok(Some(lengths[0].cmp(&lengths[1])));
            }
            Form::Map(key, value) => {
                let is_same = self.maps_are_same(a, b, [*key, *value], at)?;
                return Ok(is_same.then_some(Ordering::Equal));
            }
            Form::Bare(of) => {
                let has = [a, b].map(|v| self.behind(v, |v| !v.is_none()));

                return match has {
                    [true, true] if only_same => Ok(self.same(a, b, [*of, *of], at)?.then_some(Ordering::Equal)),
                    [true, true] => self.order(a, b, [*of, *of], at),
                    [a, b] => Ok(Some(a.cmp(&b))),
                };
            }
            Form::Enum(cases, _) => {
                let tags = [a, b].map(|v| tag_of(self, v));

                if tags[0] != tags[1] {
                    return Ok(Some(tags[0].cmp(&tags[1])));
                }

                cases[tags[0] as usize].fields.iter().map(|f| f.1).collect()
            }
            Form::Struct(of) => of.fields.iter().map(|f| f.1).collect(),
            Form::Tuple(of) => of.clone(),
            _ => another_type(),
        };

        for (i, of) in forms.into_iter().enumerate() {
            let order = self.part_in_order(a, b, i as u32, of, at, only_same)?;

            if order != Some(Ordering::Equal) {
                return Ok(order);
            }
        }

        Ok(Some(Ordering::Equal))
    }
    fn part_in_order(
        &mut self,
        a: &Value,
        b: &Value,
        i: u32,
        of: FormId,
        at: At,
        only_same: bool,
    ) -> Result<Option<Ordering>, Out> {
        let (a, b) = (self.part(a, i, of), self.part(b, i, of));

        if only_same {
            Ok(self.same(&a, &b, [of, of], at)?.then_some(Ordering::Equal))
        } else {
            self.order(&a, &b, [of, of], at)
        }
    }

    /// Have both Maps the same keys with the same values, where those have an `impl Eq`?
    fn maps_are_same(&mut self, a: &Value, b: &Value, [key, value]: [FormId; 2], at: At) -> Result<bool, Out> {
        let count = |m: &Self, map| m.behind(map, |map| map.map().len());

        if count(self, a) != count(self, b) {
            return Ok(false);
        }

        let mut from = 0;

        while let Some(place) = self.behind(a, |map| map.map().next_from(from)) {
            let hash = self.behind(a, |map| map.map().hash(place));
            let other = self.place_in(b, &self.part(a, key_at(place), key), hash, key);
            let Some(other) = other else { return Ok(false) };
            let values = [self.part(a, value_at(place), value), self.part(b, value_at(other), value)];

            if !self.same(&values[0], &values[1], [value; 2], at)? {
                return Ok(false);
            }

            from = place + 1;
        }

        Ok(true)
    }

    /// The same where no type in it has a function for it. Also good to see if they are the same.
    pub fn order_of(&self, a: &Value, b: &Value, [of, with]: [FormId; 2]) -> Option<Ordering> {
        match (a, b) {
            (Value::Lent(_), _) | (_, Value::Lent(_)) if self.is_pointer(of) => {
                return is_one_place(a, b).then_some(Ordering::Equal);
            }
            (Value::Lent(_), _) => return self.behind(a, |a| self.order_of(a, b, [self.behind_form(of), with])),
            (_, Value::Lent(_)) => return self.behind(b, |b| self.order_of(a, b, [of, self.behind_form(with)])),
            (Value::Node(a), _) => return room::inside(|| self.order_of(&a.borrow(), b, [of, with])).flatten(),
            (_, Value::Node(b)) => return self.order_of(a, &b.borrow(), [of, with]),
            _ => {}
        }

        let each = |a: &[Value], b: &[Value], forms: &mut dyn Iterator<Item = [FormId; 2]>| {
            for ((a, b), forms) in a.iter().zip(b).zip(forms) {
                let order = self.order_of(a, b, forms);

                if order != Some(Ordering::Equal) {
                    return order;
                }
            }

            Some(a.len().cmp(&b.len()))
        };

        let forms = &self.code.forms;

        match (&forms[of as usize], &forms[with as usize], a, b) {
            (Form::Lent(of), ..) => self.order_of(a, b, [*of, with]),
            (_, Form::Lent(with), ..) => self.order_of(a, b, [of, *with]),
            (Form::Int(width), ..) if width.is_wide() => Some(super::wide::order(*width, a.wide(), b.wide())),
            (Form::Int(width), _, Value::Int(a), Value::Int(b)) => {
                Some(if width.is_unsigned() { (*a as u64).cmp(&(*b as u64)) } else { a.cmp(b) })
            }
            (.., Value::Bool(a), Value::Bool(b)) => Some(a.cmp(b)),
            (.., Value::Char(a), Value::Char(b)) => Some(a.cmp(b)),
            (.., Value::Float(a), Value::Float(b)) => a.partial_cmp(b),
            (.., Value::Single(a), Value::Single(b)) => a.partial_cmp(b),
            (Form::Text, _, Value::Text(a), Value::Text(b)) => Some(a.cmp(b)),
            (Form::List(x), Form::List(y), Value::Many(a), Value::Many(b)) => {
                each(a, b, &mut std::iter::repeat([*x, *y]))
            }
            // The bytes of a text on one side.
            (Form::List(_), Form::List(_), a, b) => {
                self.with_items(a, |a| self.with_items(b, |b| each(a, b, &mut std::iter::repeat([BYTE; 2]))))
            }
            (Form::Tuple(x), Form::Tuple(y), Value::Many(a), Value::Many(b)) => {
                each(a, b, &mut x.iter().zip(y).map(|(x, y)| [*x, *y]))
            }
            // They only have a `==`.
            (Form::Map(k, v), Form::Map(k2, v2), Value::Map(a), Value::Map(b)) => {
                self.same_maps(a, b, [[*k, *k2], [*v, *v2]]).then_some(Ordering::Equal)
            }
            (Form::Range(of), _, Value::Many(a), Value::Many(b)) => each(a, b, &mut std::iter::repeat([*of; 2])),
            (Form::Struct(x), Form::Struct(y), Value::Many(a), Value::Many(b)) => {
                each(a, b, &mut x.fields.iter().zip(&y.fields).map(|(x, y)| [x.1, y.1]))
            }
            (Form::Bare(_), _, Value::Empty, b) => {
                Some(if matches!(b, Value::Empty) { Ordering::Equal } else { Ordering::Less })
            }
            (Form::Bare(_), _, _, Value::Empty) => Some(Ordering::Greater),
            (Form::Bare(x), Form::Bare(y), ..) => self.order_of(a, b, [*x, *y]),
            (Form::Enum(x, _), Form::Enum(y, _), ..) => match a.tag().cmp(&b.tag()) {
                Ordering::Equal => {
                    let (Value::Variant(a), Value::Variant(b)) = (a, b) else { return Some(Ordering::Equal) };
                    let (x, y) = (&x[a.tag as usize].fields, &y[b.tag as usize].fields);

                    match self.order_of(&a.first, &b.first, [x[0].1, y[0].1]) {
                        Some(Ordering::Equal) => {
                            each(&a.others, &b.others, &mut x[1..].iter().zip(&y[1..]).map(|(x, y)| [x.1, y.1]))
                        }
                        order => order,
                    }
                }
                order => Some(order),
            },
            (.., Value::Empty, Value::Empty) => Some(Ordering::Equal),
            _ => another_type(),
        }
    }
    fn is_pointer(&self, form: FormId) -> bool {
        matches!(self.code.forms[self.behind_form(form) as usize], Form::Pointer)
    }
    /// How to sort these by what they are, which is fast: as numbers with a sign, or without one.
    /// The first of them alone doesn't tell, as a `None` can follow a number.
    pub fn sorts_unsigned(&self, form: FormId, first: Option<&Value>) -> Option<bool> {
        let Some(Value::Int(_)) = first else { return None };

        match self.code.forms[self.behind_form(form) as usize] {
            Form::Int(width) if !width.is_wide() => Some(width.is_unsigned()),
            _ => None,
        }
    }
    fn behind_form(&self, form: FormId) -> FormId {
        match self.code.forms[form as usize] {
            Form::Lent(of) => of,
            _ => form,
        }
    }

    /// What a borrow of a borrow leads to, which is a borrow too.
    fn without_outer(&self, borrow: &Value) -> Value {
        self.behind(borrow, |v| if let Value::Lent(_) = v { v.copy() } else { borrow.copy() })
    }

    /// A borrow of a part.
    pub fn part(&self, borrow: &Value, i: u32, form: FormId) -> Value {
        let part = self.lent_item(borrow, i);

        match part {
            // Without a place, it is a copy already, and can be a borrow of something else.
            Some(part) if self.code.is_small[form as usize] && matches!(borrow, Value::Lent(_)) => {
                self.behind(&part, Value::copy)
            }
            Some(part) => part,
            None => another_type(),
        }
    }

    /// A value of its own from this borrow of one.
    pub fn clone_of(&mut self, borrow: &Value, form: FormId, at: At) -> Result<Value, Out> {
        match self.code.forms[form as usize] {
            // Of what is small, the borrow is the value.
            Form::Pointer => return Ok(borrow.copy()),
            // A copy of a borrow is another borrow of the same.
            Form::Lent(_) => return Ok(self.without_outer(borrow)),
            _ => {}
        }
        if !self.code.has_own[form as usize] {
            let copy = self.behind(borrow, Value::copy);
            self.was_room(at)?;

            return Ok(match (&self.code.forms[form as usize], copy) {
                // The borrowed bytes of a text are the text itself.
                (Form::List(_), Value::Text(text)) => {
                    Value::many(text.bytes().map(|byte| Value::Int(byte.into())).collect())
                }
                (_, copy) => copy,
            });
        }

        self.inside(at, |m| m.clone_by_parts(borrow, form, at))
    }
    /// Somewhere in it is a type with its own function for that.
    fn clone_by_parts(&mut self, borrow: &Value, form: FormId, at: At) -> Result<Value, Out> {
        let code = self.code;

        let (tag, forms): (Option<u32>, Vec<FormId>) = match &code.forms[form as usize] {
            Form::Struct(Named { own: own @ Own { clone: Some(clone), .. }, .. })
            | Form::Enum(_, own @ Own { clone: Some(clone), .. }) => {
                self.give_own(*own, borrow);
                return self.call(*clone, at);
            }
            Form::Bare(of) => {
                return match self.behind(borrow, Value::is_none) {
                    true => Ok(Value::Empty),
                    false => self.clone_of(borrow, *of, at),
                };
            }
            Form::Map(key, value) => return self.clone_of_map(borrow, [*key, *value], at),
            Form::List(of) => (None, vec![*of; self.length(borrow)]),
            Form::Tuple(of) => (None, of.clone()),
            Form::Struct(of) => (None, of.fields.iter().map(|f| f.1).collect()),
            Form::Enum(cases, _) => {
                let tag = self.behind(borrow, Value::tag);
                (Some(tag), cases[tag as usize].fields.iter().map(|f| f.1).collect())
            }
            _ => another_type(),
        };
        let mut parts = Vec::with_capacity(forms.len());

        for (i, form) in forms.into_iter().enumerate() {
            let part = self.part(borrow, i as u32, form);
            parts.push(self.clone_of(&part, form, at)?);
        }

        let value = match tag {
            Some(tag) => Value::variant(tag, parts),
            None => Value::many(parts),
        };

        let ends = self.behind(borrow, |v| if let Value::Node(node) = v { Some(node.ends) } else { None });
        Ok(match ends {
            Some(ends) => Value::Node(Owner::new(value, ends)),
            None => value,
        })
    }
    fn clone_of_map(&mut self, map: &Value, [key, value]: [FormId; 2], at: At) -> Result<Value, Out> {
        let end = self.behind(map, |map| map.map().end());
        let mut copy = Map::default();

        for place in 0..end {
            let hash = self.behind(map, |map| map.map().hash(place));

            if hash != GAP {
                let [old_key, old_value] =
                    [(key_at(place), key), (value_at(place), value)].map(|(i, form)| self.part(map, i, form));
                let (key, hash) = self.clone_of_key(&old_key, hash, key, at)?;
                let value = self.clone_of(&old_value, value, at)?;
                copy.add(hash, key, value);
            }
        }

        Ok(Value::Map(Box::new(copy)))
    }
    /// A clone that a program makes itself can be another value, with another hash.
    pub fn clone_of_key(&mut self, key: &Value, hash: u32, form: FormId, at: At) -> Result<(Value, u32), Out> {
        let has_own = self.code.has_own[form as usize];
        let key = self.clone_of(key, form, at)?;
        let hash = if has_own { self.hash_of(&key, form) } else { hash };
        Ok((key, hash))
    }
}

/// Do these two pointers lead to one place? One can be null.
fn is_one_place(a: &Value, b: &Value) -> bool {
    let (Value::Lent(a), Value::Lent(b)) = (a, b) else { return false };

    match (a.way(), b.way()) {
        ((Start::Slot(a), way), (Start::Slot(b), other)) => a == b && way == other,
        ((Start::Node(a), way), (Start::Node(b), other)) => Rc::ptr_eq(&a, &b) && way == other,
        _ => false,
    }
}
