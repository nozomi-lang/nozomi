//! What answers a request, as in `tower`: a function that is made into one, and layers around it.

use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll};

pub trait Service<Request> {
    type Response;
    type Error;
    type Future: Future<Output = Result<Self::Response, Self::Error>>;

    fn call(&mut self, request: Request) -> Self::Future;
}

/// What a function is made into.
#[derive(Clone)]
pub struct ServiceFn<T> {
    f: T,
}
pub fn service_fn<T>(f: T) -> ServiceFn<T> {
    ServiceFn { f }
}
impl<T, F, Request, R, E> Service<Request> for ServiceFn<T>
where
    T: FnMut(Request) -> F,
    F: Future<Output = Result<R, E>>,
{
    type Response = R;
    type Error = E;
    type Future = F;

    fn call(&mut self, request: Request) -> F {
        (self.f)(request)
    }
}

/// One request and its answer.
pub struct Oneshot<S: Service<Request>, Request> {
    service: S,
    request: Option<Request>,
    answer: Option<Pin<Box<S::Future>>>,
}
impl<S: Service<Request>, Request> Unpin for Oneshot<S, Request> {}
impl<S: Service<Request>, Request> Future for Oneshot<S, Request> {
    type Output = Result<S::Response, S::Error>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        if let Some(request) = self.request.take() {
            self.answer = Some(Box::pin(self.service.call(request)));
        }
        self.answer.as_mut().unwrap().as_mut().poll(cx)
    }
}

pub trait ServiceExt<Request>: Service<Request> {
    fn oneshot(self, request: Request) -> Oneshot<Self, Request>
    where
        Self: Sized,
    {
        Oneshot { service: self, request: Some(request), answer: None }
    }
}
impl<T: Service<Request> + ?Sized, Request> ServiceExt<Request> for T {}

/// Makes a service of another one.
pub trait Layer<S> {
    type Service;

    fn layer(&self, inner: S) -> Self::Service;
}

pub struct Identity;
impl<S> Layer<S> for Identity {
    type Service = S;

    fn layer(&self, inner: S) -> S {
        inner
    }
}

pub struct Stack<Inner, Outer> {
    inner: Inner,
    outer: Outer,
}
impl<S, Inner, Outer> Layer<S> for Stack<Inner, Outer>
where
    Inner: Layer<S>,
    Outer: Layer<Inner::Service>,
{
    type Service = Outer::Service;

    fn layer(&self, service: S) -> Self::Service {
        self.outer.layer(self.inner.layer(service))
    }
}

/// A service with a name.
pub struct Named<S> {
    pub inner: S,
    pub name: String,
}
impl<S: Service<Request>, Request> Service<Request> for Named<S> {
    type Response = S::Response;
    type Error = S::Error;
    type Future = S::Future;

    fn call(&mut self, request: Request) -> S::Future {
        self.inner.call(request)
    }
}
pub struct NameLayer(String);
impl NameLayer {
    pub fn new(name: &str) -> Self {
        Self(name.into())
    }
}
impl<S> Layer<S> for NameLayer {
    type Service = Named<S>;

    fn layer(&self, inner: S) -> Named<S> {
        Named { inner, name: self.0.clone() }
    }
}

pub struct ServiceBuilder<L> {
    layer: L,
}
impl ServiceBuilder<Identity> {
    pub fn new() -> Self {
        Self { layer: Identity }
    }
}
impl Default for ServiceBuilder<Identity> {
    fn default() -> Self {
        Self::new()
    }
}
impl<L> ServiceBuilder<L> {
    pub fn layer<T>(self, layer: T) -> ServiceBuilder<Stack<T, L>> {
        ServiceBuilder { layer: Stack { inner: layer, outer: self.layer } }
    }
    pub fn service<S>(&self, service: S) -> L::Service
    where
        L: Layer<S>,
    {
        self.layer.layer(service)
    }
    pub fn service_fn<F>(self, f: F) -> L::Service
    where
        L: Layer<ServiceFn<F>>,
    {
        self.service(service_fn(f))
    }
}
