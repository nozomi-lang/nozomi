# Nozomi for VS Code

Support for the [Nozomi](https://github.com/nozomi-lang/nozomi) language in `.nz` and `.nzi` files:

- colours,
- errors and warnings while you type, with quick fixes,
- completion of names, fields, methods and variants,
- types and documentation on hover,
- the types that the code leaves out, next to the names,
- the parameters of a call while you write it,
- the outline of a file, and where you are in it at the top of the editor,
- go to definition, find references and rename,
- formatting,
- breakpoints, for a [debugger](https://github.com/nozomi-lang/nozomi/tree/main/editors#a-debugger).

The colours and the breakpoints are in the extension. Everything else comes from `nozomi lsp`, which is part of the `nozomi` program. The
extension looks for `nozomi` on the `PATH`. If yours is somewhere else, set `nozomi.path` to its
full path in your user settings.

After you install a new version of `nozomi`, run **Nozomi: Restart Language Server** from the
command palette.

## Folders You Don't Trust

A Nozomi project can use Rust crates, and to learn their types the language server runs `cargo`,
which can run code of that project. So in a folder that you haven't trusted in VS Code, you get
only colours, and the server doesn't start.

A project can't choose which program is started: `nozomi.path` in the settings of a folder is
ignored, and a `nozomi` inside the opened folder isn't picked up.
