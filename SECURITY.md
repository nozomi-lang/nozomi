# Security

## What Can Run on Your Computer

The Rust crates of a program are built by Cargo, which runs their `build.rs` and their macros. So
somebody else's project can run code before you run the program itself:

| Command | What can run |
| --- | --- |
| `check`, `lint`, `types`, `interface`, `why`, `fix`, and the language server in an editor | Nothing, if the program has no Rust crates. Otherwise the `build.rs` and the macros of each one, and of the crates and packages behind it |
| `build`, `asm` | The same |
| `run`, `test`, `bench`, `build --pgo`, `eval`, `repl` | The same, and the program, or what you type |
| `add`, `update` | No code of a crate or of the program, but a program that a settings file names |
| `remove`, `fmt`, `explain`, `guide` | Nothing |

The settings files are `.cargo/config.toml`, which Cargo reads, and `rust-toolchain.toml`, which
rustup reads. Both can name a program to run. That counts for the first three rows too, as soon as a
program has Rust crates, and for each build. Nozomi also asks Git, as `fix` does to know what has
changed. Of all commands, only `bench` then starts a program that `.git/config` names.

If you don't trust a project, read these files first, or open it in a container. VS Code and Zed
start the language server only in a folder that you trust. Neovim and Helix may start it in every
folder.

## What Is a Hole

- A program without `unsafe`, Rust crates and C reads or writes memory that isn't its own, or has a
  data race.
- A command runs code where the table says that it runs none.
- `nozomi toolchain install`, or getting a crate or a package, takes something else than it should.
- The library trusts what it shouldn't, such as `Http` a wrong certificate.

A program that stops with an error, as for an index past the end, has no hole. If it shouldn't
stop, write an ordinary [issue](https://github.com/nozomi-lang/nozomi/issues). A hole in a Rust crate
is for the people who make that crate. [Two tools](docs/packages.md#known-holes) find the known ones.

## How to Report One

Please don't write a public issue. [Report a
vulnerability](https://github.com/nozomi-lang/nozomi/security/advisories/new) instead: only the
people who take care of Nozomi see it. Add the smallest program that shows the hole, what
`nozomi --version` says, and your system.
