//! Multi-core async HTTP/1.1 keep-alive echo server rivals: raw `tokio` and `hyper`.

use crate::ArgRace;
use bytes::Bytes;
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Request, Response};
use hyper_util::rt::TokioIo;
use std::convert::Infallible;
use std::net::SocketAddr;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinSet;

pub fn races() -> Vec<ArgRace> {
    vec![("http_echo", "tokio", |_| http_echo_tokio()), ("http_echo", "hyper", |_| http_echo_hyper())]
}

fn header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n").map(|i| i + 4)
}

fn content_length(headers: &[u8]) -> usize {
    let needle = b"content-length:";
    for i in 0..headers.len().saturating_sub(needle.len()) {
        if headers[i..i + needle.len()].eq_ignore_ascii_case(needle) {
            let mut at = i + needle.len();
            while at < headers.len() && (headers[at] == b' ' || headers[at] == b'\t') {
                at += 1;
            }
            let mut val = 0usize;
            while at < headers.len() && headers[at].is_ascii_digit() {
                val = val * 10 + (headers[at] - b'0') as usize;
                at += 1;
            }
            return val;
        }
    }
    0
}

async fn client_conn(address: SocketAddr) -> usize {
    let mut socket = TcpStream::connect(address).await.unwrap();
    socket.set_nodelay(true).unwrap();
    let request = format!(
        "POST /echo HTTP/1.1\r\nHost: localhost\r\nContent-Length: 64\r\nConnection: keep-alive\r\n\r\n{}",
        "x".repeat(64)
    );
    let mut pending = Vec::with_capacity(512);
    let mut chunk = [0u8; 4096];
    let mut total = 0usize;

    for _ in 0..500 {
        socket.write_all(request.as_bytes()).await.unwrap();
        loop {
            if let Some(h_end) = header_end(&pending) {
                let body_len = content_length(&pending[..h_end]);
                let total_len = h_end + body_len;
                if pending.len() >= total_len {
                    total += body_len;
                    pending.drain(..total_len);
                    break;
                }
            }
            let n = socket.read(&mut chunk).await.unwrap();
            assert!(n > 0, "server closed connection early");
            pending.extend_from_slice(&chunk[..n]);
        }
    }
    total
}

async fn serve_tokio_conn(mut socket: TcpStream) {
    let mut pending = Vec::with_capacity(512);
    let mut chunk = [0u8; 4096];
    let mut response = Vec::with_capacity(512);

    loop {
        let mut need_more = false;
        match header_end(&pending) {
            None => need_more = true,
            Some(h_end) => {
                let body_len = content_length(&pending[..h_end]);
                let total_len = h_end + body_len;
                if pending.len() < total_len {
                    need_more = true;
                } else {
                    response.clear();
                    let head =
                        format!("HTTP/1.1 200 OK\r\nContent-Length: {body_len}\r\nConnection: keep-alive\r\n\r\n");
                    response.extend_from_slice(head.as_bytes());
                    response.extend_from_slice(&pending[h_end..total_len]);
                    socket.write_all(&response).await.unwrap();
                    pending.drain(..total_len);
                }
            }
        }
        if need_more {
            let n = socket.read(&mut chunk).await.unwrap();
            if n == 0 {
                return;
            }
            pending.extend_from_slice(&chunk[..n]);
        }
    }
}

fn http_echo_tokio() {
    tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap().block_on(async {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let count = 4 * std::thread::available_parallelism().unwrap().get();
        let mut clients = JoinSet::new();
        let mut servers = JoinSet::new();
        for _ in 0..count {
            clients.spawn(client_conn(address));
        }
        for _ in 0..count {
            let (socket, _) = listener.accept().await.unwrap();
            socket.set_nodelay(true).unwrap();
            servers.spawn(serve_tokio_conn(socket));
        }
        println!("{}", clients.join_all().await.iter().sum::<usize>());
        servers.join_all().await;
    });
}

async fn handle_hyper(req: Request<Incoming>) -> Result<Response<Full<Bytes>>, Infallible> {
    let body = req.into_body().collect().await.unwrap().to_bytes();
    Ok(Response::new(Full::new(body)))
}

fn http_echo_hyper() {
    tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap().block_on(async {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let count = 4 * std::thread::available_parallelism().unwrap().get();
        let mut clients = JoinSet::new();
        let mut servers = JoinSet::new();
        for _ in 0..count {
            clients.spawn(client_conn(address));
        }
        for _ in 0..count {
            let (socket, _) = listener.accept().await.unwrap();
            socket.set_nodelay(true).unwrap();
            servers.spawn(async move {
                let io = TokioIo::new(socket);
                let _ = http1::Builder::new().serve_connection(io, service_fn(handle_hyper)).await;
            });
        }
        println!("{}", clients.join_all().await.iter().sum::<usize>());
        servers.join_all().await;
    });
}
