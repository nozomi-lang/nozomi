use std::io::Write;
use std::sync::Mutex;
use std::thread;

const SIZE: usize = 4000;
const WIDTH: usize = SIZE / 8;

/// Eight points next to each other, with a bit for each that is in the set.
fn points(x: [f64; 8], y: f64) -> u8 {
    let (mut real, mut imaginary) = ([0.0_f64; 8], [0.0_f64; 8]);
    let (mut real_square, mut imaginary_square) = ([0.0; 8], [0.0; 8]);

    for _ in 0..50 {
        let mut any = false;

        for i in 0..8 {
            imaginary[i] = (real[i] + real[i]).mul_add(imaginary[i], y);
            real[i] = real[i].mul_add(real[i], x[i] - imaginary_square[i]);
            real_square[i] = real[i] * real[i];
            imaginary_square[i] = imaginary[i] * imaginary[i];
            any |= real_square[i] + imaginary_square[i] < 4.0;
        }

        if !any {
            return 0;
        }
    }

    (0..8).fold(0, |bits, i| bits << 1 | (real_square[i] + imaginary_square[i] < 4.0) as u8)
}

fn main() {
    let places: Vec<f64> = (0..SIZE).map(|i| 2.0 * i as f64 / SIZE as f64).collect();
    let mut image = vec![0; SIZE * WIDTH];
    let rows = Mutex::new(image.chunks_mut(WIDTH).enumerate());
    let threads = thread::available_parallelism().map_or(1, |n| n.get());

    thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| loop {
                let Some((y, row)) = rows.lock().unwrap().next() else { break };

                for (bits, x) in row.iter_mut().zip(places.chunks_exact(8)) {
                    *bits = points(std::array::from_fn(|i| x[i] - 1.5), places[y] - 1.0);
                }
            });
        }
    });

    let mut out = std::io::stdout().lock();
    write!(out, "P4\n{SIZE} {SIZE}\n").unwrap();
    out.write_all(&image).unwrap();
}
