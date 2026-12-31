//! Rust that waits for functions of a crate from Nozomi, with Tokio.

#[test]
fn threads_of_the_crate_wait_with_a_tokio_of_its_own() {
    assert_eq!(teas::brew_all(&[3, 4, 5]), 12);
}
