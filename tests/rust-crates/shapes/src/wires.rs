//! A method with the name of one in Rust's library.
/// It has an `as_raw_fd` of its own, which isn't the one of Rust's library.
pub struct Wire(pub i32);
impl Wire {
    pub fn as_raw_fd(&self) -> i32 {
        self.0
    }
}
