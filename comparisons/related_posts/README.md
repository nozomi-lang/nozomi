# Related Posts

The task of [a contest](https://github.com/zupat/related_post_gen): for each post of a blog, find
the five others that have the most tags in common with it.

- **`simple`** counts, for each post, how many tags it shares with every other one, and takes
  the top five.
- **`fast`** uses every core. A tag is a row of bits, one for each post, and adding up such
  rows counts for 64 posts at a time. Neither language has `unsafe` in it.

Each uses only what its language comes with. We wrote all of them ourselves from the text of the
task, and sent none to the contest.

|  | lines | 5,000 posts | 20,000 posts | 60,000 posts | against Rust | whole run | memory |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| [simple.nz](simple.nz) | 23 | 26.6 ms | 376.7 ms | 3591.3 ms | 1.10x slower | 3683.4 ms | 73 MB |
| [simple.rs](simple.rs) | 46 | 25.2 ms | 341.2 ms | 3252.9 ms |  | 3358.8 ms | 117 MB |
| [simple.go](simple.go) | 84 | 23.9 ms | 324.0 ms | 3257.7 ms | no clear difference | 3506.6 ms | 222 MB |
| [fast.nz](fast.nz) | 88 | 1.3 ms | 4.1 ms | 25.1 ms | no clear difference | 114.3 ms | 80 MB |
| [fast.rs](fast.rs) | 100 | 1.3 ms | 4.9 ms | 26.8 ms |  | 138.3 ms | 119 MB |

An Apple M4 Max with 14 cores, macOS 27.2, rustc 1.100.1 and Go 1.27.5. The computer had other
work at the time. "Against Rust" is for 60,000 posts. Reading and writing JSON is 37 more lines in
[posts.nz](posts.nz), for both programs, and 186 in [posts.rs](posts.rs).

The times are what the programs print, as in the contest: without reading and writing JSON. The
"whole run" has everything, for 60,000 posts.

## The Race

```sh
cargo build --release
python3 comparisons/related_posts/race.py
```

- **The answers are right.** The checker of the contest accepts what each program writes for its
  5,000 posts. For the races, all have to write the same.
- **The posts are ours.** The generator of the contest needs two packages and makes other posts
  each time. [more_posts.py](more_posts.py) does the same, and always makes the same ones.
- **All check their input.** A post without a title, or a tag that isn't text, stops each of them
  with an error.
- **Rust comes without JSON**, so [posts.rs](posts.rs) has a small reader for it.

## What It Showed

- **`top_by` kept calling its function** for the items it had already, and went through another
  function for each of them. Now it remembers the results and is a step like `filter`.
