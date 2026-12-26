use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::thread;

fn header_end(bytes: &[u8]) -> Option<usize> {
    bytes.windows(4).position(|w| w == b"\r\n\r\n").map(|at| at + 4)
}

fn content_length(headers: &[u8]) -> usize {
    let needle = b"content-length:";
    let Some(at) = headers.windows(needle.len()).position(|w| w.eq_ignore_ascii_case(needle)) else { return 0 };
    let value = headers[at + needle.len()..].iter().skip_while(|b| **b == b' ' || **b == b'\t');
    value.take_while(|b| b.is_ascii_digit()).fold(0, |all, b| all * 10 + (b - b'0') as usize)
}

/// The length of the headers and of the body, once all of a message is there.
fn message(pending: &[u8]) -> Option<(usize, usize)> {
    let head = header_end(pending)?;
    let body = content_length(&pending[..head]);
    (pending.len() >= head + body).then_some((head, body))
}

fn client(address: SocketAddr) -> usize {
    let mut socket = TcpStream::connect(address).unwrap();
    socket.set_nodelay(true).unwrap();
    let request = format!(
        "POST /echo HTTP/1.1\r\nHost: localhost\r\nContent-Length: 64\r\nConnection: keep-alive\r\n\r\n{}",
        "x".repeat(64)
    );
    let (mut pending, mut chunk, mut total) = (Vec::new(), [0; 4096], 0);
    for _ in 0..500 {
        socket.write_all(request.as_bytes()).unwrap();
        loop {
            if let Some((head, body)) = message(&pending) {
                total += body;
                pending.drain(..head + body);
                break;
            }
            let count = socket.read(&mut chunk).unwrap();
            assert!(count > 0, "the server closed the connection too early");
            pending.extend_from_slice(&chunk[..count]);
        }
    }
    total
}

fn serve(mut socket: TcpStream) {
    socket.set_nodelay(true).unwrap();
    let (mut pending, mut chunk, mut response) = (Vec::new(), [0; 4096], Vec::new());
    loop {
        if let Some((head, body)) = message(&pending) {
            response.clear();
            write!(response, "HTTP/1.1 200 OK\r\nContent-Length: {body}\r\nConnection: keep-alive\r\n\r\n").unwrap();
            response.extend_from_slice(&pending[head..head + body]);
            socket.write_all(&response).unwrap();
            pending.drain(..head + body);
            continue;
        }
        let count = socket.read(&mut chunk).unwrap();
        if count == 0 {
            return;
        }
        pending.extend_from_slice(&chunk[..count]);
    }
}

fn main() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let count = 4 * thread::available_parallelism().unwrap().get();
    thread::scope(|threads| {
        let clients: Vec<_> = (0..count).map(|_| threads.spawn(move || client(address))).collect();
        for _ in 0..count {
            let (socket, _) = listener.accept().unwrap();
            threads.spawn(move || serve(socket));
        }
        println!("{}", clients.into_iter().map(|client| client.join().unwrap()).sum::<usize>());
    });
}
