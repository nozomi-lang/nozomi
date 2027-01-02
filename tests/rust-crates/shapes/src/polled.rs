//! What may not move once somebody asks it for an item, as the `Stream` of `futures`.

use std::marker::PhantomPinned;
use std::ops::DerefMut;
use std::pin::Pin;

pub trait Flow {
    type Item;

    fn poll(self: Pin<&mut Self>) -> Option<Self::Item>;
}

impl<F: Flow + Unpin + ?Sized> Flow for Box<F> {
    type Item = F::Item;

    fn poll(mut self: Pin<&mut Self>) -> Option<F::Item> {
        Pin::new(&mut **self).poll()
    }
}

impl<P> Flow for Pin<P>
where
    P: DerefMut,
    P::Target: Flow,
{
    type Item = <P::Target as Flow>::Item;

    fn poll(self: Pin<&mut Self>) -> Option<Self::Item> {
        self.as_deref_mut().poll()
    }
}

pub trait FlowExt: Flow {
    fn take_one(&mut self) -> Option<Self::Item>
    where
        Self: Unpin,
    {
        Pin::new(self).poll()
    }
    fn boxed<'a>(self) -> BoxFlow<'a, Self::Item>
    where
        Self: Sized + Send + 'a,
    {
        Box::pin(self)
    }
}

impl<F: Flow + ?Sized> FlowExt for F {}

pub type BoxFlow<'a, T> = Pin<Box<dyn Flow<Item = T> + Send + 'a>>;

/// Has an address of its own, as a future of an `async fn` has.
pub struct Counting {
    left: u32,
    _stays: PhantomPinned,
}

impl Flow for Counting {
    type Item = Result<String, String>;

    fn poll(self: Pin<&mut Self>) -> Option<Self::Item> {
        // SAFETY: Nothing is moved.
        let left = unsafe { &mut self.get_unchecked_mut().left };
        *left = left.checked_sub(1)?;
        Some(if *left == 0 { Err("empty".into()) } else { Ok(format!("cup {left}")) })
    }
}

pub fn named(left: u32) -> Counting {
    Counting { left, _stays: PhantomPinned }
}

pub fn counting(left: u32) -> impl Flow<Item = Result<String, String>> {
    named(left)
}
