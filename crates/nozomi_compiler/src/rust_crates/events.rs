//! The functions of crates that a `select` can wait for.
//!
//! When another event is first, the future of such a function is dropped. So only those are here
//! whose own documentation says that nothing is lost then, which `tokio` calls "cancel safe". Not
//! `read_exact`, which can have read a part, and not `Notify::notified` or `Mutex::lock`, which
//! lose their place in a queue. `recv_many` isn't here either: it fills a copy of our Vector.
//!
//! The documentation can say something else in a version that changes other things too. So another
//! `1.x` of `tokio` is fine, and for `tokio 2` somebody has to read it again.

use super::{Crates, Path, RustFn, RustTy, INTO_FUTURE};

struct Checked {
    krate: &'static str,
    /// Whose documentation we read.
    version: &'static str,
    /// The type, trait or module, and what is in it.
    functions: &'static [(&'static str, &'static [&'static str])],
}

const EVENTS: &[Checked] = &[
    Checked {
        krate: "tokio",
        version: "1.55.1",
        functions: &[
            ("fs.ReadDir", &["next_entry"]),
            ("io.AsyncBufReadExt", &["fill_buf"]),
            ("io.AsyncReadExt", &["read", "read_buf", "read_i8", "read_u8"]),
            ("io.AsyncWriteExt", &["flush", "write", "write_buf"]),
            ("io.Lines", &["next_line"]),
            ("net.TcpListener", &["accept"]),
            ("net.TcpStream", &["peek", "readable", "ready", "writable"]),
            ("net.UdpSocket", &["readable", "ready", "recv", "recv_from", "send", "send_to", "writable"]),
            ("net.UnixDatagram", &["readable", "ready", "recv", "recv_from", "send", "send_to", "writable"]),
            ("net.UnixListener", &["accept"]),
            ("net.UnixStream", &["readable", "ready", "writable"]),
            ("process.Child", &["wait"]),
            ("signal.unix.Signal", &["recv"]),
            ("sync.SetOnce", &["wait"]),
            ("sync.broadcast.Receiver", &["recv"]),
            ("sync.mpsc.Receiver", &["recv"]),
            ("sync.mpsc.Sender", &["closed"]),
            ("sync.mpsc.UnboundedReceiver", &["recv"]),
            ("sync.mpsc.UnboundedSender", &["closed"]),
            ("sync.watch.Receiver", &["changed", "wait_for"]),
            ("sync.watch.Sender", &["closed"]),
            ("task.JoinSet", &["join_next", "join_next_with_id"]),
            ("time", &["sleep", "sleep_until"]),
            ("time.Interval", &["tick"]),
        ],
    },
    Checked { krate: "tokio_stream", version: "0.1.19", functions: &[("StreamExt", &["next", "try_next"])] },
    Checked {
        krate: "tokio_util",
        version: "0.7.20",
        functions: &[
            ("sync.CancellationToken", &["cancelled", "cancelled_owned"]),
            ("task.JoinMap", &["join_next"]),
            ("task.JoinQueue", &["join_next", "join_next_with_id"]),
            ("task.TaskTracker", &["wait"]),
        ],
    },
];

pub enum Event {
    Known,
    /// The list has this function, but for another version: the name of the crate, the version
    /// that we read, and the one that the program uses.
    OtherVersion(&'static str, &'static str, String),
    Unknown,
}

impl Crates {
    /// Can a `select` wait for what this function gives?
    pub fn event(&self, f: &RustFn) -> Event {
        let (place, name) = match &f.path {
            Path::Free(path) => path.rsplit_once("::").unwrap_or_default(),
            Path::Method(_, Some((path, _)), name) if name != INTO_FUTURE => (path.as_str(), name.as_str()),
            Path::Method(RustTy::Named(path, _), None, name) => (path.as_str(), name.as_str()),
            _ => return Event::Unknown,
        };
        let place = place.trim_start_matches("Rust.").trim_start_matches("::").replace("::", ".");
        let (krate, place) = place.split_once('.').unwrap_or((&place, ""));
        let Some((krate, version)) = self.versions.get(krate) else { return Event::Unknown };

        let is_it =
            |c: &&Checked| c.krate == krate && c.functions.iter().any(|(p, all)| *p == place && all.contains(&name));

        match EVENTS.iter().find(is_it) {
            Some(checked) if breaking(checked.version) == breaking(version) => Event::Known,
            Some(checked) => Event::OtherVersion(checked.krate, checked.version, version.clone()),
            None => Event::Unknown,
        }
    }
}

/// The part of a version that says whether two of them can differ in more than something new:
/// `1` of `1.55.1`, and `0.7` of `0.7.20`.
fn breaking(version: &str) -> &str {
    let numbers = if version.starts_with("0.") { 2 } else { 1 };
    version.match_indices('.').nth(numbers - 1).map_or(version, |(end, _)| &version[..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_first_number_is_another_version() {
        assert_eq!(breaking("1.55.1"), breaking("1.60.0"));
        assert_ne!(breaking("1.55.1"), breaking("2.0.0"));
        assert_eq!(breaking("0.7.20"), breaking("0.7.1"));
        assert_ne!(breaking("0.7.20"), breaking("0.8.0"));
    }
}
