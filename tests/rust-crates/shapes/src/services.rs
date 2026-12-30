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
