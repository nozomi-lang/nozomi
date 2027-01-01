# Installing Nozomi

There are no finished programs to download yet, so build it from source. You need macOS
or Linux, Git, a C compiler (`xcode-select --install`, or `sudo apt install gcc`) and
[Rust](https://rustup.rs) 1.95 or newer. It takes a few minutes. If you have just
installed Rust, open a new terminal first.

```sh
git clone https://github.com/nozomi-lang/nozomi
cd nozomi
cargo install --path crates/nozomi
```

That puts `nozomi` in `~/.cargo/bin`, which has to be on your `PATH`. `cargo
uninstall nozomi` removes it. Now make a first project:

```sh
nozomi new hello
cd hello
nozomi run
```

[The tour](tour.md) goes on from there, and there are extensions for
[editors](../README.md#editors).

## The Rust That Builds Your Programs

`nozomi build` (and `nozomi run` for `async`, `par for`, and Rust crates) compiles
Nozomi through Rust. It uses the `rustc` on `PATH` from version 1.85 on, or 1.95 for
Rust crates. The tests of Rust crates passed with 1.100, 1.101 and the beta of 1.102. If there
is none, it offers to download one:

```text
Building needs the Rust compiler, which isn't installed.
Download Rust 1.100.1 for Nozomi only? (97 MB, and 540 MB on the disk) [Y/n]
```

It goes in `~/.local/share/nozomi`, and a Rust that you have stays as it is. In a
script, `nozomi toolchain install` does the same without a question, and `nozomi
toolchain remove` removes it.

If yours is newer than any that Nozomi was tested with, an error that can come from that says so.
Then `nozomi toolchain use own` takes Nozomi's own, for all projects on this computer, until
`nozomi toolchain use path`.

A linker is needed too: `xcode-select --install` on macOS, or `gcc` from the package manager on
Linux.
