//! The same as `simple.rs`, but on every core, and for 64 posts at a time. A tag has one bit
//! for each post, and to add up the tags of a post is to add up such rows of bits.
mod posts;

use posts::Post;
use std::collections::HashMap;
use std::sync::Mutex;
use std::thread;
use std::time::Instant;

/// How many posts a core takes at a time.
const PART: usize = 256;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let [_, from, to] = &args[..] else { return Err("which files?".into()) };
    let posts = posts::read_posts(from)?;
    let start = Instant::now();
    let related = find_related(&posts)?;
    println!("Processing time (w/o IO): {:.2}ms", start.elapsed().as_secs_f64() * 1000.0);
    posts::write_related(to, &posts, &related)?;
    Ok(())
}

fn find_related(posts: &[Post]) -> std::io::Result<Vec<Vec<usize>>> {
    let mut numbers: HashMap<&str, usize> = HashMap::new();
    let mut rows: Vec<Vec<u64>> = Vec::new();
    let mut tags: Vec<Vec<usize>> = Vec::with_capacity(posts.len());

    for (i, post) in posts.iter().enumerate() {
        let mut own = Vec::with_capacity(post.tags.len());

        for tag in &post.tags {
            let number = *numbers.entry(tag).or_insert(rows.len());

            if number == rows.len() {
                rows.push(vec![0; posts.len().div_ceil(64)]);
            }

            rows[number][i / 64] |= 1 << (i % 64);
            own.push(number);
        }

        tags.push(own);
    }

    let cores = thread::available_parallelism()?.get();
    let mut related = vec![Vec::new(); posts.len()];
    let parts = Mutex::new(related.chunks_mut(PART).enumerate());

    thread::scope(|s| {
        for _ in 0..cores {
            s.spawn(|| {
                let mut sums = Sums { bits: Vec::new(), carry: Vec::new(), same: Vec::new() };

                loop {
                    let Some((number, part)) = parts.lock().unwrap().next() else { return };

                    for (i, found) in (number * PART..).zip(part) {
                        sums.add_all(tags[i].iter().map(|tag| &rows[*tag][..]));
                        *found = sums.top_five(i, tags[i].len(), posts.len());
                    }
                }
            });
        }
    });

    Ok(related)
}

/// How often each post is in some rows. A number has its lowest bit in the first of `bits`,
/// the next one in the second, and so on, so 64 numbers are added at once.
struct Sums {
    bits: Vec<Vec<u64>>,
    carry: Vec<u64>,
    same: Vec<u64>,
}

impl Sums {
    fn add_all<'a>(&mut self, rows: impl Iterator<Item = &'a [u64]>) {
        self.bits.iter_mut().for_each(|bits| bits.fill(0));

        for (added, row) in rows.enumerate() {
            self.carry.clear();
            self.carry.extend_from_slice(row);
            let needed = (added + 1).ilog2() as usize + 1;

            while self.bits.len() < needed {
                self.bits.push(vec![0; row.len()]);
            }

            for bits in &mut self.bits[..needed] {
                for (bit, carry) in bits.iter_mut().zip(&mut self.carry) {
                    (*bit, *carry) = (*bit ^ *carry, *bit & *carry);
                }
            }
        }
    }

    /// The first posts with the largest numbers, which are at most `most`.
    fn top_five(&mut self, post: usize, most: usize, posts: usize) -> Vec<usize> {
        let mut top = Vec::with_capacity(5);

        for count in (0..=most).rev() {
            // The posts with just this number.
            self.same.clear();
            self.same.resize(posts.div_ceil(64), u64::MAX);

            for (level, bits) in self.bits.iter().enumerate() {
                let flip = if count >> level & 1 == 1 { 0 } else { u64::MAX };
                self.same.iter_mut().zip(bits).for_each(|(same, bit)| *same &= bit ^ flip);
            }

            for (word, same) in self.same.iter().enumerate() {
                let mut same = *same;

                while same != 0 {
                    let place = word * 64 + same.trailing_zeros() as usize;
                    same &= same - 1;

                    if place != post && place < posts {
                        top.push(place);

                        if top.len() == 5 {
                            return top;
                        }
                    }
                }
            }
        }

        top
    }
}
