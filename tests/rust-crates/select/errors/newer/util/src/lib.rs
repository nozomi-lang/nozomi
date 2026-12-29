//! Named like a crate whose events a `select` can wait for, with a version that nobody has read
//! the docs of.

pub mod sync {
    pub struct CancellationToken;

    impl CancellationToken {
        pub fn new() -> Self {
            CancellationToken
        }

        pub async fn cancelled(&self) {}
    }
}
