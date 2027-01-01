//! Traits that only a value itself has and a borrow of it doesn't, as the `IntoUrl` of `reqwest`
//! and the `Widget` of `ratatui`.

pub struct Address(pub String);

/// This one has it lent too.
pub struct Road(pub String);

pub trait IntoAddress {
    fn into_address(self) -> Address;
}

impl IntoAddress for Address {
    fn into_address(self) -> Address {
        self
    }
}

impl IntoAddress for &str {
    fn into_address(self) -> Address {
        Address(self.into())
    }
}

impl IntoAddress for Road {
    fn into_address(self) -> Address {
        Address(self.0)
    }
}

impl IntoAddress for &Road {
    fn into_address(self) -> Address {
        Address(self.0.clone())
    }
}

pub fn visit(to: impl IntoAddress) -> String {
    to.into_address().0
}

/// It is made from an `Address` and from a lent `Road`.
pub struct Trip(pub String);

impl From<Address> for Trip {
    fn from(to: Address) -> Self {
        Trip(to.0)
    }
}

impl From<&Road> for Trip {
    fn from(to: &Road) -> Self {
        Trip(to.0.clone())
    }
}

pub fn travel(trip: impl Into<Trip>) -> String {
    trip.into().0
}
