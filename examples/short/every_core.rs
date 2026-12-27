// Rust has this in the crate `rayon`, and it is as short. Without a crate, you start the
// threads and share out the photos by yourself.
use rayon::prelude::*;

struct Photo {
    name: String,
    pixels: Vec<u8>,
}

impl Photo {
    fn brighten(&mut self) {
        for pixel in &mut self.pixels {
            *pixel = 255 - (255 - *pixel) / 2;
        }
    }
}

fn main() {
    let mut photos = Vec::new();

    for (name, light) in [("fuji", 40), ("kyoto", 90), ("nara", 200)] {
        photos.push(Photo { name: name.to_string(), pixels: vec![light; 1000000] });
    }

    photos.par_iter_mut().for_each(Photo::brighten);

    for photo in &photos {
        println!("{}: {}", photo.name, photo.pixels[0]);
    }
}
