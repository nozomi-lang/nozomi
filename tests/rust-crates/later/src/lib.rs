//! Async functions that need no runtime: another thread wakes them.

use std::future::Future;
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
        if state.0 { Poll::Ready(()) } else { Poll::Pending }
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
        if tea.is_empty() { Err("no tea".into()) } else { Ok(Shop { tea: tea.into(), price: 3 }) }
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
