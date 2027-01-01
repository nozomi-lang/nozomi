//! A service that answers until a future of its caller is done, as the one of `axum`.

use crate::Boxed;
use std::future::{Future, IntoFuture};
use std::sync::Arc;
use std::task::{Context, Wake, Waker};
use std::thread::{current, park, Thread};

pub struct Service(Vec<String>);

pub fn service(asked: Vec<String>) -> Service {
    Service(asked)
}

impl Service {
    pub fn with_graceful_shutdown<F>(self, signal: F) -> Graceful<F>
    where
        F: Future<Output = ()> + Send + 'static,
    {
        Graceful(self.0, signal)
    }

    /// The same, but not with the name that is for this.
    pub fn until<F>(self, signal: F) -> Graceful<F>
    where
        F: Future<Output = ()> + Send + 'static,
    {
        Graceful(self.0, signal)
    }
}

pub struct Graceful<F>(Vec<String>, F);

impl<F: Future<Output = ()> + Send + 'static> IntoFuture for Graceful<F> {
    type Output = Result<String, std::fmt::Error>;
    type IntoFuture = Boxed<Self::Output>;

    fn into_future(self) -> Self::IntoFuture {
        let stopped = std::thread::spawn(move || wait_for(self.1));
        Box::pin(async move {
            while !stopped.is_finished() {
                crate::pause(1).await;
            }

            Ok(format!("answered {}", self.0.join(" and ")))
        })
    }
}

struct Here(Thread);

impl Wake for Here {
    fn wake(self: Arc<Here>) {
        self.0.unpark();
    }
}

fn wait_for(work: impl Future<Output = ()>) {
    let waker = Waker::from(Arc::new(Here(current())));
    let mut work = Box::pin(work);

    while work.as_mut().poll(&mut Context::from_waker(&waker)).is_pending() {
        park();
    }
}
