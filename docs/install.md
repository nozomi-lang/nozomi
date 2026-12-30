# Installing Nozomi

On macOS or Linux, install the latest release with Homebrew:

```sh
brew install nozomi-lang/tap/nozomi
```

Or with the install script:

```sh
curl -fsSL https://raw.githubusercontent.com/nozomi-lang/nozomi/main/packaging/install.sh | sh
```

The script downloads the archive and `SHA256SUMS` from the latest GitHub release,
checks the archive, and installs `nozomi` in `~/.local/bin`, or in the folder
`NOZOMI_INSTALL_DIR` names. To install a particular release, set `NOZOMI_VERSION`,
for example `NOZOMI_VERSION=v0.1.0`.

Then make something of your own:

```sh
nozomi new hello
cd hello
nozomi run
```

## Build from Source

You need macOS or Linux, and [Rust](https://rustup.rs) 1.95 or newer:

```sh
git clone https://github.com/nozomi-lang/nozomi
cd nozomi
cargo install --path crates/nozomi
```

That puts `nozomi` in `~/.cargo/bin`, which has to be on your `PATH`. `cargo
uninstall nozomi` removes it.

## The Rust That Builds Your Programs

`nozomi build` (and `nozomi run` for `async`, `par for`, and Rust crates) compiles
Nozomi through Rust. It uses the `rustc` on `PATH` from version 1.85 on, or 1.95 for
Rust crates. If there is none, it offers to download one:

```text
Building needs the Rust compiler, which isn't installed.
Download Rust 1.100.1 for Nozomi only? (97 MB, and 540 MB on the disk) [Y/n]
```

It goes in `~/.local/share/nozomi`, and a Rust that you have stays as it is. In a
script, `nozomi toolchain install` does the same without a question, and `nozomi
toolchain remove` removes it. A linker is needed too: `xcode-select --install` on
macOS, or `gcc` from the package manager on Linux.
