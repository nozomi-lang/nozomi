//! Futures that only this crate can name, without a type in their brackets.

pub struct Clock {
    pub ticks: u32,
}

impl Clock {
    pub fn tick(&mut self) -> inside::Tick {
        self.ticks += 1;
        inside::Tick(self.ticks)
    }

    /// Only a borrow is in the brackets.
    pub fn wind(&mut self) -> inside::Wind<'_> {
        inside::Wind(self)
    }

    /// Its first type is always the same.
    pub fn named<T: Unpin>(&self, name: T) -> inside::Named<u32, T> {
        inside::Named(self.ticks, Some(name))
    }
}

pub fn midnight() -> inside::Midnight {
    inside::Midnight
}

mod inside {
    use super::Clock;
    use std::future::Future;
    use std::pin::Pin;
    use std::task::{Context, Poll};

    pub struct Tick(pub u32);

    impl Future for Tick {
        type Output = u32;
        fn poll(self: Pin<&mut Self>, _: &mut Context) -> Poll<u32> {
            Poll::Ready(self.0)
        }
    }

    pub struct Wind<'a>(pub &'a mut Clock);

    impl Future for Wind<'_> {
        type Output = Result<u32, String>;
        fn poll(mut self: Pin<&mut Self>, _: &mut Context) -> Poll<Self::Output> {
            self.0.ticks += 10;
            Poll::Ready(if self.0.ticks > 20 { Err("wound up".into()) } else { Ok(self.0.ticks) })
        }
    }

    pub struct Named<N, T>(pub N, pub Option<T>);

    impl<T: Unpin> Future for Named<u32, T> {
        type Output = (T, u32);
        fn poll(mut self: Pin<&mut Self>, _: &mut Context) -> Poll<(T, u32)> {
            let name = self.1.take().expect("a future is polled until it is done");
            Poll::Ready((name, self.0))
        }
    }

    pub struct Midnight;

    impl Future for Midnight {
        type Output = Clock;
        fn poll(self: Pin<&mut Self>, _: &mut Context) -> Poll<Clock> {
            Poll::Ready(Clock { ticks: 0 })
        }
    }
}
