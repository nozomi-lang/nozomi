# A Ray Tracer in Four Languages

![A steam train at dusk, on a stone bridge over still water](train.jpg)

It follows light backwards, from the camera to where it comes from, as in
[Ray Tracing in One Weekend](https://raytracing.github.io). The same program is here in
Nozomi, Rust, C++ and Go, with only what each language comes with, and no `unsafe`. All of
them draw the same picture, byte by byte, with any number of threads.

| | Nozomi | Rust | C++ | Go |
| --- | ---: | ---: | ---: | ---: |
| Lines | 385 | [527](main.rs) | [424](main.cpp) | [489](main.go) |
| The tree in lanes | [96](wide.nz) | 113 | | |

Lines are counted without empty ones and comments.

- **[main.nz](main.nz)** draws the rows with `par for`, and writes the picture as a PPM.
- **[shape.nz](shape.nz)** has spheres and triangles, and **[material.nz](material.nz)** has
  matte things, metal, glass and lamps.
- **[tree.nz](tree.nz)** finds what a ray hits. It puts all shapes in a tree of boxes, which is
  in a `Pool`, so that a ray looks at only 7 of the 27 000 shapes, on average.
- **[wide.nz](wide.nz)** is the same tree with eight boxes in each node. A ray tests them all at
  once, with `f32x8`.
- **[scene.nz](scene.nz)** reads a scene, which is a text with a shape on each line.
- **[train.nz](train.nz)** writes the scene of the train.

## The Race

```sh
cargo build --release
python3 comparisons/ray_tracer/race.py
```

This builds everything, writes the scene, checks that all pictures are the same, and lets the
programs take turns. It needs `rustc`, `go`, a C++ compiler with C++23 and Python 3.12 or newer.
The numbers are the time, and the millions of rays in a second:

|  | Nozomi | Rust | C++ | Go | against the fastest other |
| --- | ---: | ---: | ---: | ---: | ---: |
| one thread | 770 ms, 5.1 | 744 ms, 5.2 | 782 ms, 5.0 | 904 ms, 4.3 | Rust: 1.03x slower |
| 14 threads | 599 ms, 58.5 | 608 ms, 57.6 | 660 ms, 53.1 | 1013 ms, 34.6 | Rust: no clear difference |

With eight boxes at once, in `f32x8` and in `[f32; 8]`:

|  | Nozomi | Rust | against the fastest other |
| --- | ---: | ---: | ---: |
| one thread | 521 ms, 7.5 | 564 ms, 6.9 | Rust: 1.08x faster |
| 14 threads | 399 ms, 87.8 | 474 ms, 73.9 | Rust: 1.19x faster |

The first picture has 400 x 200 pixels and the second one 1200 x 600, with 20 rays starting in
each pixel. The computer was an Apple M4 Max with 14 cores, macOS 27.2.1, rustc 1.100.1, Apple
clang 21.0.0 and Go 1.27.5. It had no other work.

## Why the Pictures Are the Same

- **Each row has its own random numbers**, which start from the number of the row. So it doesn't
  matter which thread draws it, or when.
- **The programs calculate only with `+`, `-`, `*`, `/` and square roots.** Every language has
  to round those in the same way. A sine may differ in the last digit, so only `train.nz` uses one.
- **Nobody may round `a * b + c` once instead of twice.** Nozomi and Rust never do that by
  themselves. C++ needs `-ffp-contract=off`, and Go a `float64` around each product.
- **Where two shapes meet, the first one counts**, and not the one that was found first. So the
  tree in lanes finds the same shapes, in another order.
- **A box is a little larger than what is in it.** Without that, rounding could lose a flat shape
  that is just at the edge of its box, and most of all with the numbers of `f32`.

Python isn't here, because it would be too slow: its test of a box alone, written by hand, would take
about seven minutes for the large picture, with one thread.

## Draw It Yourself

```sh
nozomi run comparisons/ray_tracer/train.nz > train.txt
nozomi build comparisons/ray_tracer/main.nz -o tracer
./tracer train.txt --lanes --samples 1000 > train.ppm
```

[to_png.nz](../deflate/to_png/to_png.nz) turns that into a PNG. More samples make the picture less
grainy. The one above has 1000 of them, and took half a minute on an Apple M4 Max with 14 threads.
`./tracer --help` shows the other options.
