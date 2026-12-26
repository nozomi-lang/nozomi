# All the Commands

| Command | What it does |
| --- | --- |
| `nozomi new name` | Starts a project in a new folder, with `git init` |
| `nozomi init` | Makes a project of this folder, and overwrites nothing |
| `nozomi run file.nz` | Checks and runs a program. It compiles only what the interpreter can't run, such as Rust crates, `async` and `par for` |
| `nozomi run --check-unsafe file.nz` | Runs a program slowly, and stops at the first wrong use of memory. It needs Miri, and says how to install it |
| `nozomi build file.nz` | Makes a native program. When it crashes, it shows the line and the calls that led there, as `run` does. On a Mac it needs files in `~/Library/Caches/nozomi` for the calls, so another computer shows only the line |
| `nozomi check file.nz` | Reports every error and warning, without running anything |
| `nozomi lint file.nz` | The same, but a warning fails too, for CI. `--pedantic` adds stricter ones |
| `nozomi fix file.nz` | Makes the fixes that need no decision, for errors and warnings. With the main file of a program, in its modules too. The files must be committed, or add `--allow-dirty` |
| `nozomi explain code` | Explains an error or a warning, such as `use-after-move`. `--last` takes the last one |
| `nozomi guide` | Prints [the whole language](language.md) on one page, for an AI. There is a [skill](../skills/nozomi/SKILL.md) that uses it |
| `nozomi types file.nz` | Shows the file with every type written out |
| `nozomi interface file.nz` | Shows a draft of a module's `.nzi`, with `_` where the code doesn't say the type |
| `nozomi fmt file.nz` | Formats a file |
| `nozomi toolchain` | Shows which Rust `build` uses. `install` downloads one for Nozomi only, and `remove` removes it |
| `nozomi lsp` | Runs the [language server](../README.md#editors) |
| `nozomi test` | Runs the functions with `#[test]` above them, and the examples in doc comments |
| `nozomi bench` | Times the programs in the folder `benches` against the last run, and shows their memory. In this repository it also has the best Rust and C++ libraries to compare with |
