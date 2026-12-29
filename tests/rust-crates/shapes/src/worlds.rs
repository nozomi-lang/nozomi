//! A world of values that are looked up by their types, as `hecs` has it.

use std::any::{Any, TypeId};
use std::cell::{Ref, RefCell, RefMut};
use std::collections::HashMap;
use std::ops::{Deref, DerefMut};

#[derive(Default)]
pub struct World {
    parts: HashMap<TypeId, RefCell<Box<dyn Any>>>,
}
impl World {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add<T: 'static>(&mut self, part: T) {
        self.parts.insert(TypeId::of::<T>(), RefCell::new(Box::new(part)));
    }

    /// Only the result says which part it is.
    pub fn get<'a, T: Part<'a>>(&'a self) -> Option<T::Held> {
        T::held(self)
    }

    pub fn one_mut<Q: Query>(&mut self) -> Option<Q::Item<'_>> {
        Q::item(&mut self.parts.iter_mut().map(|(id, part)| (*id, part.get_mut())).collect())
    }
}

/// A part that is lent.
pub struct Held<'a, T>(Ref<'a, T>);
impl<T> Deref for Held<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
    }
}
/// A part that is lent to be changed.
pub struct HeldMut<'a, T>(RefMut<'a, T>);
impl<T> Deref for HeldMut<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
    }
}
impl<T> DerefMut for HeldMut<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        &mut self.0
    }
}

pub trait Part<'a> {
    type Held;
    #[doc(hidden)]
    fn held(world: &'a World) -> Option<Self::Held>;
}
impl<'a, T: 'static> Part<'a> for &'a T {
    type Held = Held<'a, T>;
    fn held(world: &'a World) -> Option<Held<'a, T>> {
        let part = world.parts.get(&TypeId::of::<T>())?.borrow();
        Ref::filter_map(part, |p| p.downcast_ref()).ok().map(Held)
    }
}
impl<'a, T: 'static> Part<'a> for &'a mut T {
    type Held = HeldMut<'a, T>;
    fn held(world: &'a World) -> Option<HeldMut<'a, T>> {
        let part = world.parts.get(&TypeId::of::<T>())?.borrow_mut();
        RefMut::filter_map(part, |p| p.downcast_mut()).ok().map(HeldMut)
    }
}

type Parts<'a> = HashMap<TypeId, &'a mut Box<dyn Any>>;

pub trait Query {
    type Item<'a>;
    #[doc(hidden)]
    fn item<'a>(parts: &mut Parts<'a>) -> Option<Self::Item<'a>>;
}
impl<T: 'static> Query for &'_ T {
    type Item<'a> = &'a T;
    fn item<'a>(parts: &mut Parts<'a>) -> Option<&'a T> {
        parts.remove(&TypeId::of::<T>())?.downcast_ref()
    }
}
impl<T: 'static> Query for &'_ mut T {
    type Item<'a> = &'a mut T;
    fn item<'a>(parts: &mut Parts<'a>) -> Option<&'a mut T> {
        parts.remove(&TypeId::of::<T>())?.downcast_mut()
    }
}
impl<A: Query, B: Query> Query for (A, B) {
    type Item<'a> = (A::Item<'a>, B::Item<'a>);
    fn item<'a>(parts: &mut Parts<'a>) -> Option<Self::Item<'a>> {
        Some((A::item(parts)?, B::item(parts)?))
    }
}
/// It gives what `Q` gives, if there is an `R` too.
pub struct With<Q, R>(Q, R);
impl<Q: Query, R: Query> Query for With<Q, R> {
    type Item<'a> = Q::Item<'a>;
    fn item<'a>(parts: &mut Parts<'a>) -> Option<Self::Item<'a>> {
        let found = Q::item(parts)?;
        R::item(parts)?;
        Some(found)
    }
}
