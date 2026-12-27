//! `lanes.nz` uses SIMD types inside, which needs no nightly Rust.

#[test]
fn a_function_can_use_lanes_inside() {
    let numbers = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
    assert_eq!(lanes::dot(&numbers, &numbers), 91.0);
}
