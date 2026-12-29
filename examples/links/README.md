# links

Finds dead links in a folder of Markdown files.

It reads every `.md` file below a folder, finds `[text](target)` links and bare web addresses,
and skips fenced code blocks and inline code. It checks that local files and `#heading` anchors
exist. With `--web`, it also checks web addresses concurrently through `packages/http`, each
with a deadline. It prints plain lines (`file:line: target: reason`) or `--json`, and exits
with code 1 if any link is dead.

## Run

```sh
nozomi run -- ../../docs
nozomi run -- ../../docs --json
nozomi run -- ../../docs --web --timeout-ms 5000
```

## Test

```sh
nozomi test
```

The tests never use the network. `src/web.nz` starts local TCP servers on `127.0.0.1:0` with a
short deadline.

## Calling from Cargo

`caller` is a Cargo workspace that calls `lib/src/lib.nz` as a Rust crate (`links_check`).
`caller/crates/links_check/build.rs` runs `nozomi build --crate` with `--depfile` so Cargo
rebuilds whenever a `.nz` or `.nzi` file changes. If `nozomi` is not on your `PATH`, set
`NOZOMI` to its path.

```sh
cd caller
cargo run -- ../../../docs
```
