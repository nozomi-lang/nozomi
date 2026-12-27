//! Finds the five posts that share the most tags with each post of a blog:
//! https://github.com/jinyus/related_post_gen
mod posts;

use posts::Post;
use std::cmp::Reverse;
use std::collections::HashMap;
use std::time::Instant;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let [_, from, to] = &args[..] else { return Err("which files?".into()) };
    let posts = posts::read_posts(from)?;
    let start = Instant::now();
    let related = find_related(&posts);
    println!("Processing time (w/o IO): {:.2}ms", start.elapsed().as_secs_f64() * 1000.0);
    posts::write_related(to, &posts, &related)?;
    Ok(())
}

fn find_related(posts: &[Post]) -> Vec<Vec<usize>> {
    let mut tagged: HashMap<&str, Vec<usize>> = HashMap::new();

    for (i, post) in posts.iter().enumerate() {
        for tag in &post.tags {
            tagged.entry(tag).or_default().push(i);
        }
    }

    let mut related = Vec::new();
    let mut shared = vec![0u32; posts.len()];

    for (i, post) in posts.iter().enumerate() {
        shared.fill(0);

        for tag in &post.tags {
            for other in &tagged[tag.as_str()] {
                shared[*other] += 1;
            }
        }

        related.push(top_five(i, &shared));
    }

    related
}

/// The other posts with the five largest numbers, with the largest first.
fn top_five(post: usize, shared: &[u32]) -> Vec<usize> {
    let mut top: Vec<usize> = Vec::with_capacity(6);

    for (place, count) in shared.iter().enumerate() {
        if place != post && (top.len() < 5 || *count > shared[top[4]]) {
            let after = top.partition_point(|other| Reverse(shared[*other]) <= Reverse(*count));
            top.insert(after, place);
            top.truncate(5);
        }
    }

    top
}
