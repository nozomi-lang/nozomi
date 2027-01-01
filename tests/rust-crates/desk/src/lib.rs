//! Runs `async` functions of others on its own threads, with the same traits as `axum` and
//! without a network. After each wait, a handler goes on on another thread.

use std::collections::HashMap;
use std::future::Future;
use std::ops::{Deref, DerefMut};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Wake, Waker};
use std::time::Duration;

pub mod labels;
pub mod services;
pub mod states;
pub mod told;

type Boxed<T> = Pin<Box<dyn Future<Output = T> + Send>>;

/// What a handler answers with.
pub struct Reply(u16, String);

pub trait IntoReply {
    fn into_reply(self) -> Reply;
}

impl IntoReply for () {
    fn into_reply(self) -> Reply {
        Reply(200, String::new())
    }
}
impl IntoReply for String {
    fn into_reply(self) -> Reply {
        Reply(200, self)
    }
}
impl IntoReply for (u16, String) {
    fn into_reply(self) -> Reply {
        Reply(self.0, self.1)
    }
}
impl<T: IntoReply, E: IntoReply> IntoReply for Result<T, E> {
    fn into_reply(self) -> Reply {
        match self {
            Ok(x) => x.into_reply(),
            Err(e) => e.into_reply(),
        }
    }
}

/// What a handler can ask for.
pub trait FromPath<S>: Sized {
    fn from_path(path: &str, state: &S) -> Result<Self, Reply>;
}

/// What all handlers share.
#[derive(Clone, Copy, Debug)]
pub struct State<S>(pub S);

impl<S: Clone> FromPath<S> for State<S> {
    fn from_path(_: &str, state: &S) -> Result<Self, Reply> {
        Ok(State(state.clone()))
    }
}
impl<S> Deref for State<S> {
    type Target = S;
    fn deref(&self) -> &S {
        &self.0
    }
}
impl<S> DerefMut for State<S> {
    fn deref_mut(&mut self) -> &mut S {
        &mut self.0
    }
}

/// The last part of the path.
#[derive(Clone, Copy, Debug)]
pub struct Last<T>(pub T);

impl<S, T: std::str::FromStr> FromPath<S> for Last<T> {
    fn from_path(path: &str, _: &S) -> Result<Self, Reply> {
        let last = path.rsplit('/').next().unwrap_or_default();
        last.parse().map(Last).map_err(|_| Reply(400, format!("what is {last}?")))
    }
}
impl<T> Deref for Last<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
    }
}

pub trait Handler<T, S>: Clone + Send + Sync + Sized + 'static {
    type Future: Future<Output = Reply> + Send + 'static;
    fn call(self, path: String, state: S) -> Self::Future;
}

macro_rules! handler {
    ($($ty:ident),*) => {
        #[allow(non_snake_case, unused_variables)]
        impl<F, Fut, S, Res, $($ty,)*> Handler<($($ty,)*), S> for F
        where
            F: FnOnce($($ty,)*) -> Fut + Clone + Send + Sync + 'static,
            Fut: Future<Output = Res> + Send,
            S: Send + Sync + 'static,
            Res: IntoReply,
            $($ty: FromPath<S> + Send,)*
        {
            type Future = Boxed<Reply>;

            fn call(self, path: String, state: S) -> Boxed<Reply> {
                Box::pin(async move {
                    $(let $ty = match $ty::from_path(&path, &state) {
                        Ok(x) => x,
                        Err(reply) => return reply,
                    };)*
                    self($($ty,)*).await.into_reply()
                })
            }
        }
    };
}

handler!();
handler!(A);
handler!(A, B);
handler!(A, B, C);

type Way<S> = Arc<dyn Fn(String, S) -> Boxed<Reply> + Send + Sync>;

/// The functions, and the start of the path that each one is for.
pub struct Desk<S = ()>(Vec<(String, Way<S>)>, Option<S>);

impl<S: Clone + Send + Sync + 'static> Desk<S> {
    pub fn new() -> Desk<S> {
        Desk(vec![], None)
    }

    pub fn on<H: Handler<T, S>, T: 'static>(mut self, start: &str, handler: H) -> Desk<S> {
        self.0.push((start.into(), Arc::new(move |path, state| Box::pin(handler.clone().call(path, state)))));
        self
    }

    pub fn with_state(self, state: S) -> Open {
        let ways = self.0;
        Open(Arc::new(move |path: String| {
            let way = ways.iter().find(|w| path.starts_with(&w.0)).map(|w| w.1.clone());
            match way {
                Some(way) => way(path, state.clone()),
                None => Box::pin(async { Reply(404, "nobody is here".into()) }),
            }
        }))
    }
}

/// A desk that answers.
#[derive(Clone)]
pub struct Open(Arc<dyn Fn(String) -> Boxed<Reply> + Send + Sync>);

/// A handler that runs, and who waits for its answer.
struct Task {
    work: Mutex<Option<Boxed<Reply>>>,
    answer: Mutex<(Option<Reply>, Option<Waker>)>,
}

impl Wake for Task {
    fn wake(self: Arc<Task>) {
        std::thread::spawn(move || {
            let mut work = self.work.lock().unwrap();
            let Some(running) = work.as_mut() else { return };

            if let Poll::Ready(reply) = running.as_mut().poll(&mut Context::from_waker(&self.clone().into())) {
                *work = None;
                let mut answer = self.answer.lock().unwrap();
                answer.0 = Some(reply);
                answer.1.take().into_iter().for_each(Waker::wake);
            }
        });
    }
}

struct Asked(Arc<Task>);

impl Future for Asked {
    type Output = String;
    fn poll(self: Pin<&mut Self>, context: &mut Context) -> Poll<String> {
        let mut answer = self.0.answer.lock().unwrap();
        answer.1 = Some(context.waker().clone());
        answer.0.take().map_or(Poll::Pending, |r| Poll::Ready(format!("{} {}", r.0, r.1)))
    }
}

impl Open {
    fn start(&self, path: &str) -> Arc<Task> {
        let task = Arc::new(Task { work: Mutex::new(Some((self.0)(path.into()))), answer: Mutex::new((None, None)) });
        task.clone().wake();
        task
    }

    /// The answer to a request.
    pub async fn ask(&self, path: &str) -> String {
        Asked(self.start(path)).await
    }

    /// Asks, and leaves before there is an answer.
    pub fn leave(&self, path: &str) {
        let task = self.start(path);
        std::thread::sleep(Duration::from_millis(200));
        let left = task.work.lock().unwrap().take();
        drop(left);
    }
}

/// Waits on no thread: another one wakes it.
pub async fn pause(millis: u64) {
    struct Pause(u64, Arc<AtomicU32>);
    impl Future for Pause {
        type Output = ();
        fn poll(self: Pin<&mut Self>, context: &mut Context) -> Poll<()> {
            if self.1.load(Relaxed) == 2 {
                return Poll::Ready(());
            }

            if self.1.swap(1, Relaxed) == 0 {
                let (millis, state, waker) = (self.0, self.1.clone(), context.waker().clone());
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(millis));
                    state.store(2, Relaxed);
                    waker.wake();
                });
            }

            Poll::Pending
        }
    }

    Pause(millis, Arc::default()).await
}

impl<S: Clone + Send + Sync + 'static> Desk<S> {
    /// Also answers what the other one does.
    pub fn merge(mut self, other: impl Into<Desk<S>>) -> Desk<S> {
        self.0.extend(other.into().0);
        self
    }
}

/// What an answer says about itself, before its text.
pub trait IntoParts {
    fn into_parts(self) -> String;
}

impl<K: std::fmt::Display, V: std::fmt::Display, const N: usize> IntoParts for [(K, V); N] {
    fn into_parts(self) -> String {
        self.iter().map(|(k, v)| format!("{k}: {v}; ")).collect()
    }
}
impl<P: IntoParts, R: IntoReply> IntoReply for (P, R) {
    fn into_reply(self) -> Reply {
        let Reply(code, text) = self.1.into_reply();
        Reply(code, self.0.into_parts() + &text)
    }
}
impl<P: IntoParts, R: IntoReply> IntoReply for (u16, P, R) {
    fn into_reply(self) -> Reply {
        let Reply(_, text) = (self.1, self.2).into_reply();
        Reply(self.0, text)
    }
}
impl IntoReply for Reply {
    fn into_reply(self) -> Reply {
        self
    }
}
impl std::fmt::Display for Reply {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{} {}", self.0, self.1)
    }
}

/// The text of a letter, which is in the program or made while it runs.
#[derive(Clone, Debug)]
pub struct Paper(std::borrow::Cow<'static, str>);

impl From<&'static str> for Paper {
    fn from(text: &'static str) -> Paper {
        Paper(text.into())
    }
}
impl From<String> for Paper {
    fn from(text: String) -> Paper {
        Paper(text.into())
    }
}
impl Paper {
    pub fn is_made(&self) -> bool {
        matches!(self.0, std::borrow::Cow::Owned(_))
    }
}

/// Something with an address on it.
#[derive(Clone, Debug)]
pub struct Parcel<T>(String, T);

impl Parcel<()> {
    pub fn to(who: &str) -> Parcel<()> {
        Parcel(who.into(), ())
    }
}
impl<T> Parcel<T> {
    pub fn new(inside: T) -> Parcel<T> {
        Parcel("nobody".into(), inside)
    }

    pub fn with<U>(self, inside: U) -> Parcel<U> {
        Parcel(self.0, inside)
    }

    pub fn who(&self) -> String {
        self.0.clone()
    }

    pub fn inside(&self) -> &T {
        &self.1
    }
}

/// Most parcels are letters.
pub type Letter<T = Paper> = Parcel<T>;

/// A line to somebody who asks more than once.
#[derive(Debug)]
pub struct Line(Vec<u32>);

impl Line {
    pub async fn next(&mut self) -> Option<u32> {
        pause(1).await;
        self.0.pop()
    }
}

/// Runs what waits on a line, on a thread of its own.
pub fn on_line<F, Fut>(numbers: Vec<u32>, work: F) -> std::thread::JoinHandle<()>
where
    F: FnOnce(Line) -> Fut + Send + 'static,
    Fut: Future<Output = ()> + Send + 'static,
{
    std::thread::spawn(move || {
        let task = Arc::new(Task {
            work: Mutex::new(Some(Box::pin(async move { work(Line(numbers)).await.into_reply() }))),
            answer: Mutex::new((None, None)),
        });
        task.clone().wake();

        while task.answer.lock().unwrap().0.is_none() {
            std::thread::sleep(Duration::from_millis(1));
        }
    })
}

/// Runs before each handler of a desk. What `F` has to be is only said where a desk gets this.
#[derive(Clone)]
pub struct Before<F, T>(F, std::marker::PhantomData<fn(T)>);

pub fn before<F, T>(work: F) -> Before<F, T> {
    Before(work, std::marker::PhantomData)
}

pub trait Look<T>: Send + Sync + 'static {
    fn look(&self, path: String) -> Boxed<String>;
}

impl<F, Fut, T: From<String> + Send> Look<T> for F
where
    F: Fn(T) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = String> + Send + 'static,
{
    fn look(&self, path: String) -> Boxed<String> {
        Box::pin(self(path.into()))
    }
}

impl Open {
    /// The handlers get the path that `first` makes of each one.
    pub fn after<F: Look<T>, T: 'static>(self, first: Before<F, T>) -> Open {
        let first = Arc::new(first.0);
        Open(Arc::new(move |path| {
            let (first, next) = (first.clone(), self.0.clone());
            Box::pin(async move { next(first.look(path).await).await })
        }))
    }
}

/// Gives one item after the other.
pub trait Flow {
    type Item;

    fn give(&mut self) -> Option<Self::Item>;
}

/// What every `Flow` can do.
pub trait FlowExt: Flow {
    fn all(mut self) -> Vec<Self::Item>
    where
        Self: Sized,
    {
        std::iter::from_fn(|| self.give()).collect()
    }

    fn changed<B, F: FnMut(Self::Item) -> B>(self, change: F) -> Changed<Self, F>
    where
        Self: Sized,
    {
        Changed(self, change)
    }

    /// Awaits each item, one after the other.
    fn awaited(self) -> Awaited<Self>
    where
        Self: Sized,
        Self::Item: Future,
    {
        Awaited(self)
    }

    /// Awaits all items at once.
    fn at_once(self) -> AtOnce<Self::Item>
    where
        Self: Sized,
        Self::Item: Future,
    {
        AtOnce(self.all().into_iter().map(|future| (Arc::new(Called::new()), Box::pin(future))).collect())
    }
}
impl<W: Flow> FlowExt for W {}

/// Futures with a `Waker` for each, as in `FuturesUnordered`: one is polled again only after its
/// own was called.
pub struct AtOnce<F>(Vec<(Arc<Called>, Pin<Box<F>>)>);

/// Was it called, and who waits for it?
struct Called(AtomicBool, Mutex<Option<Waker>>);

impl Called {
    fn new() -> Called {
        Called(AtomicBool::new(true), Mutex::default())
    }
}

impl Wake for Called {
    fn wake(self: Arc<Called>) {
        self.0.store(true, Relaxed);
        let outside = self.1.lock().unwrap().take();
        outside.into_iter().for_each(Waker::wake);
    }
}

/// Items that come one after the other, as those of `Stream`.
pub trait Coming {
    type Item;

    fn poll_next(&mut self, context: &mut Context) -> Poll<Option<Self::Item>>;
}

pub trait ComingExt: Coming {
    /// Waits for the next one.
    #[allow(async_fn_in_trait)]
    async fn next(&mut self) -> Option<Self::Item>
    where
        Self: Sized,
    {
        std::future::poll_fn(|context| self.poll_next(context)).await
    }
}
impl<C: Coming> ComingExt for C {}

impl<F: Future> Coming for AtOnce<F> {
    type Item = F::Output;

    /// What the next one gives that is done.
    fn poll_next(&mut self, context: &mut Context) -> Poll<Option<F::Output>> {
        for i in 0..self.0.len() {
            let (called, future) = &mut self.0[i];
            *called.1.lock().unwrap() = Some(context.waker().clone());

            if !called.0.swap(false, Relaxed) {
                continue;
            }

            let waker = Waker::from(called.clone());

            if let Poll::Ready(result) = future.as_mut().poll(&mut Context::from_waker(&waker)) {
                self.0.remove(i);
                return Poll::Ready(Some(result));
            }
        }

        if self.0.is_empty() {
            Poll::Ready(None)
        } else {
            Poll::Pending
        }
    }
}

/// The items of an iterator.
pub struct Each<I>(I);

pub fn each<I: IntoIterator>(items: I) -> Each<I::IntoIter> {
    Each(items.into_iter())
}

impl<I: Iterator> Flow for Each<I> {
    type Item = I::Item;

    fn give(&mut self) -> Option<I::Item> {
        self.0.next()
    }
}

/// What a function makes of the items of another one.
pub struct Changed<W, F>(W, F);

impl<W: Flow, B, F: FnMut(W::Item) -> B> Flow for Changed<W, F> {
    type Item = B;

    fn give(&mut self) -> Option<B> {
        self.0.give().map(&mut self.1)
    }
}

/// What the items of a flow of futures give.
pub struct Awaited<W>(W);

impl<W: Flow> Flow for Awaited<W>
where
    W::Item: Future,
{
    type Item = <W::Item as Future>::Output;

    fn give(&mut self) -> Option<Self::Item> {
        let mut future = Box::pin(self.0.give()?);
        let mut context = Context::from_waker(std::task::Waker::noop());

        loop {
            if let Poll::Ready(item) = future.as_mut().poll(&mut context) {
                return Some(item);
            }

            std::thread::yield_now();
        }
    }
}

/// Where a crate has a `Duration`.
#[derive(Debug, Clone, Default)]
pub struct Timer {
    pub limit: Duration,
    pub grace: Option<Duration>,
    pub breaks: Vec<Duration>,
}

impl Timer {
    pub fn new(limit: Duration) -> Timer {
        Timer { limit, ..Timer::default() }
    }

    pub fn with_grace(mut self, grace: impl Into<Option<Duration>>) -> Timer {
        self.grace = grace.into();
        self
    }

    pub fn with_breaks(mut self, breaks: &[Duration]) -> Timer {
        self.breaks.extend(breaks);
        self
    }

    pub fn limit(&self) -> &Duration {
        &self.limit
    }

    pub fn longest(&self) -> Option<&Duration> {
        self.breaks.iter().max()
    }

    /// The time that `change` makes of each break.
    pub fn change(&mut self, mut change: impl FnMut(Duration) -> Duration) {
        self.breaks.iter_mut().for_each(|time| *time = change(*time));
    }

    pub fn by_name(&self) -> HashMap<String, Duration> {
        HashMap::from([("limit".to_string(), self.limit)])
    }
}

pub fn stretch(time: &mut Duration) {
    *time *= 2;
}

/// More than Nozomi's own can hold.
pub fn forever() -> Duration {
    Duration::MAX
}

/// A future whose result has a type parameter of its own.
pub struct Kept<F, T>(Pin<Box<F>>, std::marker::PhantomData<T>);

pub fn keep<F: Future<Output = T>, T>(future: F) -> Kept<F, T> {
    Kept(Box::pin(future), std::marker::PhantomData)
}

impl<F: Future<Output = T>, T> Kept<F, T> {
    pub async fn result(self) -> T {
        self.0.await
    }
}

/// Awaits all of them, up to the first error.
pub async fn try_each<F, T, E>(futures: Vec<F>) -> Result<Vec<T>, E>
where
    F: Future<Output = Result<T, E>>,
{
    let mut all = Vec::new();

    for future in futures {
        all.push(future.await?);
    }

    Ok(all)
}

pub trait KeepExt: Flow {
    fn keep_first<T>(mut self) -> Kept<Self::Item, T>
    where
        Self: Sized,
        Self::Item: Future<Output = T>,
    {
        keep(self.give().expect("there is one"))
    }
}
impl<W: Flow> KeepExt for W {}

/// Shows it as an error report does.
pub fn seen<T: std::fmt::Debug>(x: &T) -> String {
    format!("{x:?}")
}
/// The same for the error in a result.
pub fn seen_error<E: std::error::Error>(e: E) -> String {
    format!("{e:?}: {e}")
}
/// What an error says, and what each error it comes from says, as a crate reports them.
pub fn chain<E: std::error::Error + Send + Sync + 'static>(error: E) -> String {
    let mut text = error.to_string();
    let mut next = error.source();

    while let Some(error) = next {
        text += &format!(" <- {error}");
        next = error.source();
    }

    text
}
