//! This crate says how its type becomes one of Rust's library.

use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::num::Saturating;

pub struct Door(pub u16);

impl From<Door> for SocketAddr {
    fn from(door: Door) -> SocketAddr {
        SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, door.0))
    }
}

/// Nobody else makes one from something.
impl From<Door> for Saturating<u16> {
    fn from(door: Door) -> Saturating<u16> {
        Saturating(door.0)
    }
}

impl From<&Door> for Saturating<u16> {
    fn from(door: &Door) -> Saturating<u16> {
        Saturating(door.0 + 1)
    }
}

pub struct Gate(pub u16);

impl From<Door> for Gate {
    fn from(door: Door) -> Gate {
        Gate(door.0)
    }
}

impl From<&Door> for Gate {
    fn from(door: &Door) -> Gate {
        Gate(door.0 + 1)
    }
}
