//! What `nozomi/src/main.nz` does, with `ureq`: `ask URL COUNT [--keep]`.

use std::time::Instant;
use ureq::Agent;
use ureq::tls::{Certificate, RootCerts, TlsConfig};

fn agent() -> Agent {
    let trusted = std::fs::read(std::env::var("SSL_CERT_FILE").unwrap()).unwrap();
    let roots = RootCerts::new_with_certs(&[Certificate::from_pem(&trusted).unwrap()]);
    let tls = TlsConfig::builder().root_certs(roots).build();
    Agent::config_builder().tls_config(tls).build().into()
}

fn main() {
    // The package uses it too. `ureq` would take `aws-lc-rs`.
    #[allow(deprecated)]
    rustls::crypto::ring::default_provider().install_default().unwrap();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (url, count): (&str, u32) = (&args[0], args[1].parse().unwrap());
    let kept = args.get(2).map(|_| agent());
    let start = Instant::now();

    for _ in 0..count {
        let text = match &kept {
            Some(agent) => agent.get(url).call(),
            None => agent().get(url).header("connection", "close").call(),
        };
        assert_eq!(text.unwrap().body_mut().read_to_string().unwrap(), "hello");
    }

    println!("{:.2}", start.elapsed().as_secs_f64() * 1e6 / f64::from(count));
}
