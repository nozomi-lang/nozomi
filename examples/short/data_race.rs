// Rust refuses this one too.
use rayon::prelude::*;

fn main() {
    let votes = ["tea", "coffee", "tea", "tea"];
    let mut tea = 0;

    votes.par_iter().for_each(|vote| {
        if *vote == "tea" {
            tea += 1;
        }
    });

    println!("{tea}");
}
