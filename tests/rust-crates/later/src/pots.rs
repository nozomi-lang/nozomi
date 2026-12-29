//! Futures that nobody else can name, as those of `AsyncReadExt` in `tokio`.

use pour::{Next, Pour};

pub struct Pot(pub Vec<u8>);

pub trait Pours {
    fn take(&mut self, most: usize) -> Vec<u8>;
}

impl Pours for Pot {
    fn take(&mut self, most: usize) -> Vec<u8> {
        self.0.drain(..most.min(self.0.len())).collect()
    }
}

pub trait PoursExt: Pours {
    /// Fills the cup, and says how much is in it.
    fn pour<'a>(&'a mut self, cup: &'a mut [u8]) -> Pour<'a, Self>
    where
        Self: Unpin,
    {
        Pour { from: self, cup, is_new: true }
    }
}

impl<P: Pours + ?Sized> PoursExt for P {}

/// Gives what is in a list, one after the other.
pub struct Row<T>(pub Vec<T>);

impl<T: Unpin> Row<T> {
    pub fn next(&mut self) -> Next<'_, T> {
        Next(self)
    }
}

mod pour {
    use super::{Pours, Row};
    use std::future::Future;
    use std::pin::Pin;
    use std::task::{Context, Poll};

    pub struct Pour<'a, P: ?Sized> {
        pub from: &'a mut P,
        pub cup: &'a mut [u8],
        pub is_new: bool,
    }

    impl<P: Pours + Unpin + ?Sized> Future for Pour<'_, P> {
        type Output = Result<usize, String>;

        fn poll(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
            if std::mem::take(&mut self.is_new) {
                context.waker().wake_by_ref();
                return Poll::Pending;
            }

            let this = &mut *self;
            let tea = this.from.take(this.cup.len());

            if tea.is_empty() {
                return Poll::Ready(Err("the pot is empty".into()));
            }

            this.cup[..tea.len()].copy_from_slice(&tea);
            Poll::Ready(Ok(tea.len()))
        }
    }

    pub struct Next<'a, T>(pub &'a mut Row<T>);

    impl<Item: Unpin> Future for Next<'_, Item> {
        type Output = Option<Item>;

        fn poll(mut self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Option<Item>> {
            Poll::Ready(self.0 .0.pop())
        }
    }
}
