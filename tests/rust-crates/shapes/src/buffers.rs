//! A service around another one, as the `Buffer` of `tower`: its type has the other one's future.

use super::services::Service;
use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll};

pub struct Buffer<Request, F> {
    service: Box<dyn FnMut(Request) -> F + Send>,
    pub calls: usize,
}

pub fn buffer<Request, S>(mut service: S) -> Buffer<Request, S::Future>
where
    S: Service<Request> + Send + 'static,
    S::Future: Send,
{
    Buffer { service: Box::new(move |request| service.call(request)), calls: 0 }
}

impl<Request, R, E, F> Service<Request> for Buffer<Request, F>
where
    F: Future<Output = Result<R, E>> + Send + 'static,
{
    type Response = R;
    type Error = E;
    type Future = Answer<F>;

    fn call(&mut self, request: Request) -> Answer<F> {
        self.calls += 1;
        Answer { inside: Box::pin((self.service)(request)) }
    }
}

pub struct Answer<F> {
    inside: Pin<Box<F>>,
}

impl<F, R, E> Future for Answer<F>
where
    F: Future<Output = Result<R, E>>,
{
    type Output = Result<R, E>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Result<R, E>> {
        self.inside.as_mut().poll(cx)
    }
}

/// A type that is only there for a service, and whose answer is one.
pub struct Once<S: Service<Request>, Request> {
    answer: Pin<Box<S::Future>>,
}

pub fn once<S: Service<Request>, Request>(mut service: S, request: Request) -> Once<S, Request> {
    Once { answer: Box::pin(service.call(request)) }
}

impl<S: Service<Request>, Request> Future for Once<S, Request> {
    type Output = Result<S::Response, S::Error>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        self.answer.as_mut().poll(cx)
    }
}

/// One of two, which is a future if both are, as the `Either` of `either` is.
pub enum Side<A, B> {
    Left(A),
    Right(B),
}

impl<A: Future + Unpin, B: Future<Output = A::Output> + Unpin> Future for Side<A, B> {
    type Output = A::Output;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<A::Output> {
        match self.get_mut() {
            Side::Left(a) => Pin::new(a).poll(cx),
            Side::Right(b) => Pin::new(b).poll(cx),
        }
    }
}
