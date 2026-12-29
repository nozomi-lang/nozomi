//! `hyper` on `tokio`.

use std::convert::Infallible;
use std::time::Duration;

use bytes::Bytes;
use http_body_util::Full;
use hyper::body::Incoming;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Method, Request, Response};
use hyper_util::rt::{TokioIo, TokioTimer};
use serde::Serialize;
use tokio::net::TcpListener;
use tokio::runtime::Builder;

#[derive(Serialize)]
struct User {
    id: u32,
    name: &'static str,
    tags: Vec<&'static str>,
}

async fn answer(request: Request<Incoming>) -> Result<Response<Full<Bytes>>, Infallible> {
    let (status, kind, body) = match (request.method(), request.uri().path()) {
        (&Method::GET, "/hello") => (200, "text/plain; charset=utf-8", Bytes::from_static(b"hello")),
        (&Method::GET, "/json") => {
            let user = User { id: 7, name: "Ann", tags: vec!["tea", "cake"] };
            (200, "application/json", serde_json::to_vec(&user).unwrap().into())
        }
        _ => (404, "text/plain; charset=utf-8", Bytes::from_static(b"not found")),
    };

    let answer = Response::builder().status(status).header("content-type", kind);
    Ok(answer.body(Full::new(body)).unwrap())
}

async fn serve() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    println!("{}", listener.local_addr().unwrap());

    loop {
        let (socket, _) = listener.accept().await.unwrap();
        socket.set_nodelay(true).unwrap();

        tokio::spawn(async move {
            let mut server = http1::Builder::new();
            // The deadline that Nozomi has by itself.
            server.timer(TokioTimer::new()).header_read_timeout(Duration::from_secs(30));
            let _ = server.serve_connection(TokioIo::new(socket), service_fn(answer)).await;
        });
    }
}

fn main() {
    let threads: usize = std::env::args().nth(1).unwrap().parse().unwrap();

    let runtime = match threads {
        1 => Builder::new_current_thread().enable_all().build(),
        _ => Builder::new_multi_thread().worker_threads(threads).enable_all().build(),
    };

    runtime.unwrap().block_on(serve());
}
