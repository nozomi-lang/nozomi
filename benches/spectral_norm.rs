const SIZE: usize = 1000;

fn cell(row: usize, column: usize) -> f64 {
    1.0 / ((row + column) * (row + column + 1) / 2 + row + 1) as f64
}

fn times(v: &[f64]) -> Vec<f64> {
    (0..v.len()).map(|row| v.iter().enumerate().map(|(column, x)| cell(row, column) * x).sum()).collect()
}

/// The same with rows and columns the other way round.
fn times_turned(v: &[f64]) -> Vec<f64> {
    (0..v.len()).map(|row| v.iter().enumerate().map(|(column, x)| cell(column, row) * x).sum()).collect()
}

fn times_both(v: &[f64]) -> Vec<f64> {
    times_turned(&times(v))
}

fn main() {
    let mut u = vec![1.0; SIZE];
    let mut v = Vec::new();

    for _ in 0..10 {
        v = times_both(&u);
        u = times_both(&v);
    }

    let uv: f64 = u.iter().zip(&v).map(|(a, b)| a * b).sum();
    let vv: f64 = v.iter().map(|x| x * x).sum();
    println!("{:.9}", (uv / vv).sqrt());
}
