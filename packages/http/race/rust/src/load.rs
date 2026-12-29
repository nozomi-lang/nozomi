//! Asks a server as fast as it answers: `load ADDRESS PATH CONNECTIONS THREADS SECONDS`.
//! Prints how many answers came, after a short warm-up.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

/// The first answer of a connection, which says how long all others are.
fn first(socket: &mut TcpStream) -> Vec<u8> {
    let (mut all, mut part) = (vec![], [0; 4096]);

    loop {
        let count = socket.read(&mut part).unwrap();
        assert!(count > 0, "the server hung up");
        all.extend_from_slice(&part[..count]);
        let text = std::str::from_utf8(&all).unwrap().to_lowercase();
        let Some((head, body)) = text.split_once("\r\n\r\n") else { continue };
        let size = head.split_once("content-length: ").unwrap().1.lines().next().unwrap();

        if body.len() == size.parse::<usize>().unwrap() {
            return all;
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (address, path) = (&args[0], &args[1]);
    let (connections, threads): (usize, usize) = (args[2].parse().unwrap(), args[3].parse().unwrap());
    let time = Duration::from_secs_f64(args[4].parse().unwrap());
    let request = format!("GET {path} HTTP/1.1\r\nHost: {address}\r\nUser-Agent: load\r\nAccept: */*\r\n\r\n");

    let work = || {
        let mut sockets: Vec<_> = (0..connections / threads).map(|_| TcpStream::connect(address).unwrap()).collect();
        let mut expected = vec![];

        for socket in &mut sockets {
            socket.set_nodelay(true).unwrap();
            socket.write_all(request.as_bytes()).unwrap();
            expected = first(socket);
            assert!(expected.starts_with(b"HTTP/1.1 200 "));
        }

        let body = expected.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        let mut answer = vec![0; expected.len()];
        let start = Instant::now() + Duration::from_millis(200);
        let mut count = 0u64;

        while start.elapsed() < time {
            for socket in &mut sockets {
                socket.write_all(request.as_bytes()).unwrap();
            }

            for socket in &mut sockets {
                socket.read_exact(&mut answer).unwrap();
                assert!(answer.starts_with(b"HTTP/1.1 200 ") && answer[body..] == expected[body..]);
            }

            if Instant::now() >= start {
                count += sockets.len() as u64;
            }
        }

        count
    };

    let count: u64 = std::thread::scope(|scope| {
        let all: Vec<_> = (0..threads).map(|_| scope.spawn(work)).collect();
        all.into_iter().map(|thread| thread.join().unwrap()).sum()
    });

    println!("{count}");
}
