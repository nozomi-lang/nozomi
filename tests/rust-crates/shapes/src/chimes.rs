//! A future that is a type of its own and borrows, as the `Notified` of `tokio`.

use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll};

pub struct Chime {
    rings: u32,
}

#[derive(Debug)]
pub struct Silence;

pub struct Ring<'a> {
    chime: &'a Chime,
}

impl Chime {
    pub fn new(rings: u32) -> Chime {
        Chime { rings }
    }

    pub fn ring(&self) -> Ring<'_> {
        Ring { chime: self }
    }
}

impl Future for Ring<'_> {
    type Output = Result<u32, Silence>;

    fn poll(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Self::Output> {
        match self.chime.rings {
            0 => Poll::Pending,
            n => Poll::Ready(Ok(n)),
        }
    }
}
