//! Says `hello` to every request, over HTTP and HTTPS: `server CERTIFICATE KEY`. It prints both
//! addresses. Each connection has a thread, and stays open unless the client says `close`.

use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::{ServerConfig, ServerConnection, StreamOwned};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;

fn talk(mut client: impl Read + Write) {
    let (mut all, mut part) = (vec![], [0; 4096]);

    while let Ok(count @ 1..) = client.read(&mut part) {
        all.extend_from_slice(&part[..count]);

        if all.ends_with(b"\r\n\r\n") {
            let is_last = String::from_utf8_lossy(&all).to_lowercase().contains("connection: close");
            all.clear();

            if client.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 5\r\n\r\nhello").is_err() || is_last {
                return;
            }
        }
    }
}

fn serve(listener: TcpListener, talk: impl Fn(TcpStream) + Clone + Send + 'static) {
    for client in listener.incoming().flatten() {
        let talk = talk.clone();
        client.set_nodelay(true).unwrap();
        std::thread::spawn(move || talk(client));
    }
}

fn main() {
    let files: Vec<String> = std::env::args().skip(1).collect();
    let own = CertificateDer::from_pem_file(&files[0]).unwrap();
    let key = PrivateKeyDer::from_pem_file(&files[1]).unwrap();
    #[allow(deprecated)]
    let ring = Arc::new(rustls::crypto::ring::default_provider());
    let config = ServerConfig::builder_with_provider(ring).with_safe_default_protocol_versions().unwrap();
    let config = Arc::new(config.with_no_client_auth().with_single_cert(vec![own], key).unwrap());
    let (open, hidden) = (TcpListener::bind("127.0.0.1:0").unwrap(), TcpListener::bind("127.0.0.1:0").unwrap());
    println!("http://{}/", open.local_addr().unwrap());
    println!("https://{}/", hidden.local_addr().unwrap());

    std::thread::spawn(|| serve(open, talk));
    serve(hidden, move |client| {
        let mut tls = StreamOwned::new(ServerConnection::new(config.clone()).unwrap(), client);
        talk(&mut tls);
        tls.conn.send_close_notify();
        let _ = tls.flush();
    });
}
