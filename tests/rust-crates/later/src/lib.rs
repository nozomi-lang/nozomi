//! Async functions that need no runtime: another thread wakes them.

pub mod held;
pub mod parcels;
pub mod plain;
pub mod pots;
pub mod wakes;

use std::future::{Future, IntoFuture};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};
use std::time::Duration;

/// Is done after a while, on a thread of its own.
struct Pause(Arc<Mutex<(bool, Option<Waker>)>>);

fn pause(millis: u64) -> Pause {
    let state = Arc::new(Mutex::new((false, None::<Waker>)));
    let there = state.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(millis));
        let mut state = there.lock().unwrap();
        state.0 = true;
        state.1.take().into_iter().for_each(Waker::wake);
    });
    Pause(state)
}

impl Future for Pause {
    type Output = ();
    fn poll(self: Pin<&mut Self>, context: &mut Context) -> Poll<()> {
        let mut state = self.0.lock().unwrap();
        state.1 = Some(context.waker().clone());
        if state.0 {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    }
}

pub type Boxed<'a, T> = Pin<Box<dyn Future<Output = T> + 'a>>;

#[derive(Debug, Clone)]
pub struct Shop {
    tea: String,
    pub price: u32,
}

impl Shop {
    pub async fn open(tea: &str) -> Result<Shop, String> {
        pause(5).await;
        if tea.is_empty() {
            Err("no tea".into())
        } else {
            Ok(Shop { tea: tea.into(), price: 3 })
        }
    }

    /// Borrows itself and the text until it is done.
    pub fn order<'a>(&'a self, name: &'a str) -> impl Future<Output = String> + 'a {
        async move {
            pause(5).await;
            format!("{} for {name}", self.tea)
        }
    }

    pub fn costs(&mut self, price: u32) -> Boxed<'_, u32> {
        Box::pin(async move {
            pause(5).await;
            std::mem::replace(&mut self.price, price)
        })
    }

    /// It can't go to another thread.
    pub async fn count(&self, all: Vec<String>) -> usize {
        let count = std::rc::Rc::new(std::cell::Cell::new(0));
        for name in all {
            pause(1).await;
            count.set(count.get() + name.len());
        }
        count.get()
    }
}

/// Gives what it gets, whatever that is.
pub async fn give<T>(value: T) -> T {
    value
}

/// It only becomes a future, and the type of that one has no name outside.
pub struct Delivery<'a> {
    shop: &'a Shop,
    pub count: u32,
}

impl Shop {
    pub fn delivery(&self) -> Delivery<'_> {
        Delivery { shop: self, count: 1 }
    }
}

impl Delivery<'_> {
    pub fn of(mut self, count: u32) -> Self {
        self.count = count;
        self
    }
}

mod private {
    pub struct Arrives<'a>(pub super::Boxed<'a, Result<String, String>>);
}

impl<'a> IntoFuture for Delivery<'a> {
    type Output = Result<String, String>;
    type IntoFuture = private::Arrives<'a>;
    fn into_future(self) -> private::Arrives<'a> {
        private::Arrives(Box::pin(async move {
            pause(1).await;
            if self.count == 0 {
                Err("nothing to bring".into())
            } else {
                Ok(format!("{} {}", self.count, self.shop.tea))
            }
        }))
    }
}

impl Future for private::Arrives<'_> {
    type Output = Result<String, String>;
    fn poll(mut self: Pin<&mut Self>, context: &mut Context) -> Poll<Self::Output> {
        self.0.as_mut().poll(context)
    }
}

/// A future with a name, and with a method of its own, such as the `JoinHandle` of Tokio.
pub struct Ticket<T>(Pause, Option<T>);

impl<T: Unpin> Ticket<T> {
    pub fn new(value: T) -> Ticket<T> {
        Ticket(pause(1), Some(value))
    }

    pub fn is_open(&self) -> bool {
        self.1.is_some()
    }
}

impl<T: Unpin> Future for Ticket<T> {
    type Output = Vec<T>;
    fn poll(mut self: Pin<&mut Self>, context: &mut Context) -> Poll<Vec<T>> {
        Pin::new(&mut self.0).poll(context).map(|()| self.1.take().into_iter().collect())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NoPrice;

impl std::fmt::Display for NoPrice {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("there is no price")
    }
}

/// Its futures never have an answer. It knows how many of them there are.
#[derive(Clone, Default)]
pub struct Line(Arc<std::sync::atomic::AtomicU32>);

impl Line {
    pub fn new() -> Line {
        Line::default()
    }

    pub fn waiting(&self) -> u32 {
        self.0.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub async fn wait(&self) -> String {
        struct Waits<'a>(&'a Line);
        impl Drop for Waits<'_> {
            fn drop(&mut self) {
                self.0 .0.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
            }
        }

        self.0.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let _waits = Waits(self);
        std::future::pending().await
    }

    /// Never has an answer either, but says that there could be an error.
    pub async fn price(&self) -> Result<u32, NoPrice> {
        self.wait().await;
        Err(NoPrice)
    }
}

/// Awaits both. Nothing in this crate has an associated type of its own.
pub async fn both<F: Future<Output = String>>(first: F, then: F) -> String {
    first.await + " and " + &then.await
}

/// Blocks this thread until it is done, as `block_on` of `futures` does.
pub fn wait_for<F: Future>(future: F) -> F::Output {
    struct Unpark(std::thread::Thread);
    impl std::task::Wake for Unpark {
        fn wake(self: Arc<Unpark>) {
            self.0.unpark();
        }
    }

    let waker = Arc::new(Unpark(std::thread::current())).into();
    let mut future = std::pin::pin!(future);

    loop {
        match future.as_mut().poll(&mut Context::from_waker(&waker)) {
            Poll::Ready(value) => return value,
            Poll::Pending => std::thread::park(),
        }
    }
}

/// The same, without waiting for a `Waker`: it looks again and again.
pub fn look_until<F: Future>(future: F) -> F::Output {
    let mut future = std::pin::pin!(future);

    loop {
        if let Poll::Ready(value) = future.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
            return value;
        }

        std::thread::yield_now();
    }
}

/// Another thread wakes what waits for it.
pub async fn from_a_thread(millis: u64) -> u64 {
    pause(millis).await;
    millis
}
