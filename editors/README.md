# Editors

| Folder | What it holds |
| --- | --- |
| [`tree-sitter-nozomi`](tree-sitter-nozomi) | A tree-sitter grammar, for Neovim, Helix and Zed |
| [`vscode`](vscode) | The VS Code extension: colours, and a client for the language server |
| [`zed`](zed) | The Zed extension: the same, with the tree-sitter grammar |
| [`vim`](vim) | A Vim plugin: filetype detection, colours, and the two-space indent |
| [`lldb`](lldb) | A script for `lldb`, also in VS Code: [a debugger](#a-debugger) shows values as Nozomi does |
| [`sublime`](sublime) | A `.sublime-syntax` file: colours in Sublime Text, and in `bat`, `delta` and `fzf` |

Nothing is published yet, so you install them from a checkout of this repository. Completion,
errors, hover, types in the code, the parameters of a call, the outline of a file, go to
definition, rename, formatting and fixes come from `nozomi lsp`, so put `nozomi` on your `PATH`.

The language server runs `cargo` in projects with Rust crates, and `cargo` can run code of the
project. VS Code and Zed start it only in a folder that you trust. Neovim and Helix may start it in
every folder.

## Vim

Plain Vim can't use the tree-sitter grammar, so `editors/vim` brings its own colours. Add the
folder to `runtimepath` and open a `.nz` or `.nzi` file:

```vim
set runtimepath+=/path/to/nozomi/editors/vim
filetype plugin on
syntax on
```

With a plugin manager, point it at `editors/vim` as a local plugin. The folder sets the filetype
for `.nz` and `.nzi`, colours keywords, types, numbers, comments and the `#{…}` inside texts, and
indents with two spaces, with `//` for comments.

## Sublime Text and `bat`

`editors/sublime/Nozomi.sublime-syntax` colours `.nz` files in Sublime Text, and in everything else
that reads a `.sublime-syntax`: [`bat`](https://github.com/sharkdp/bat), and through it `delta` and
`fzf`, which show the same colours in the terminal.

For `bat`, copy the file into its syntax folder and rebuild the cache:

```sh
mkdir -p "$(bat --config-dir)/syntaxes"
cp /path/to/nozomi/editors/sublime/Nozomi.sublime-syntax "$(bat --config-dir)/syntaxes/"
bat cache --build
bat examples/orders.nz
```

For Sublime Text, put the file in a folder of `Packages` (with `Package Control: Add Repository`,
or by copying it into `Packages/Nozomi`), and open a `.nz` file.

It colours comments (`//`, `///`, and `/* … */` that can be inside of each other), texts with
`#{…}` inside them, raw texts, characters, numbers, labels, attributes, keywords and types. Raw
texts have no escapes, so `r"\"` ends at the second quote; and a character `'"'` does not open a
text.

## Types in the Code

The language server shows the types that a program leaves out, in the places where
`nozomi types` writes them:

```text
let subtotal (items: &Vector<Item>) : u32 =
  let total: u32 = items.map .price |> .sum
  total
```

The file has only `let subtotal items =` and `let total =`. A type that the value says already,
as in `let name = "Ada"`, isn't shown. While a program has errors, you see only the types that are
certain, because what is borrowed isn't known yet.

A name for a function has no type if the function may take or give a `&` that the server doesn't
know, as in `let same = other`. Hover still shows what is known.

VS Code shows them from the start, and `editor.inlayHints.enabled` turns them off. The other
editors have a setting that turns them on, which is below.

## Parameters of a Call

While you write a call, the language server shows the type of the function and its doc comment, and
marks the argument that is next:

```text
order.discount ~by:0.2 ‸
val discount : &self -> ~by:f64 -> ~reason:&String = "" -> Order
                                   ^^^^^^^^^^^^^^^^^^^^
```

It comes up after a space, a `(` or a `~`, and goes away when the call has all its arguments.

VS Code and Helix show it from the start. Zed has a setting for it, which is below. In Neovim, press
`CTRL-S` while you write.

## VS Code

You need Node.js 22 or newer, and the command `code`. On a Mac, VS Code adds it when you run `Shell
Command: Install 'code' command in PATH` from its command palette.

```sh
cd editors/vscode
npm ci --ignore-scripts
npx @vscode/vsce package
code --install-extension nozomi-0.1.0.vsix
```

VS Code looks for `nozomi` on the `PATH` and in `~/.cargo/bin`. If it is elsewhere, set
`nozomi.path` in your user settings.

## A Debugger

`lldb` finds the lines of a program from `nozomi build`, and with `--debug` also its variables:

```sh
nozomi build --debug cart.nz -o cart
lldb cart
```

```text
(lldb) command script import /path/to/nozomi/editors/lldb/nozomi.py
(lldb) breakpoint set --file cart.nz --line 9
(lldb) run
(lldb) frame variable
```

The script shows numbers, texts, lists, `Map`, `Set`, and your structs and enums as `#{x:?}` prints
them, as in `items = [Item { name: "tea", price: 300 }]`. To load it each time, put its line into
`~/.lldbinit`. Three things look different:

- Fields of a variant have no names: `Move 3 4` is `Move { x: 3, y: 4 }`.
- `self` is `self_1`. And if two variables with the same name are needed at once, one of them has a
  number, as in `price_4`.
- Functions have a number too, as in `cost_01`.

In VS Code, install the extension
[CodeLLDB](https://marketplace.visualstudio.com/items?itemName=vadimcn.vscode-lldb) next to the one
above, and write two files into the folder `.vscode` of your project. In `tasks.json`:

```json
{
  "version": "2.0.0",
  "tasks": [
    {
      "label": "build for the debugger",
      "type": "process",
      "command": "nozomi",
      "args": ["build", "--debug", "src/main.nz", "-o", "target/debug-main"]
    }
  ]
}
```

And in `launch.json`:

```json
{
  "version": "0.2.0",
  "configurations": [
    {
      "name": "Debug",
      "type": "lldb",
      "request": "launch",
      "preLaunchTask": "build for the debugger",
      "program": "${workspaceFolder}/target/debug-main",
      "args": [],
      "cwd": "${workspaceFolder}",
      "initCommands": ["command script import /path/to/nozomi/editors/lldb/nozomi.py"]
    }
  ]
}
```

Click left of a line for a breakpoint, and press F5. VS Code then builds the program and stops there.

## Zed

You need Rust from [rustup](https://rustup.rs). Run `zed: install dev extension` from the command
palette, and choose the folder `editors/zed`. Zed fetches the grammar from GitHub, at the commit
that `rev` in `extension.toml` names. If Zed doesn't find `nozomi`, put its path in your settings:

```json
{ "lsp": { "nozomi": { "binary": { "path": "/full/path/to/nozomi" } } } }
```

For types in the code, add `"inlay_hints": { "enabled": true }`, and for the parameters of a call
`"auto_signature_help": true`.

## Neovim

You need Neovim 0.11 or newer and a C compiler.

```sh
cd editors/tree-sitter-nozomi
config=~/.config/nvim
mkdir -p $config/parser $config/queries/nozomi
cc -O2 -shared -fPIC -I src -o $config/parser/nozomi.so src/parser.c src/scanner.c
cp queries/*.scm $config/queries/nozomi/
```

And in `init.lua`:

```lua
vim.filetype.add({ extension = { nz = "nozomi", nzi = "nozomi" } })
vim.api.nvim_create_autocmd("FileType", {
  pattern = "nozomi",
  callback = function() vim.treesitter.start() end,
})
vim.lsp.config("nozomi", { cmd = { "nozomi", "lsp" }, filetypes = { "nozomi" } })
vim.lsp.enable("nozomi")
```

For types in the code, add `vim.lsp.inlay_hint.enable(true)`.

## Helix

In `~/.config/helix/languages.toml`, with the path of your checkout:

```toml
[language-server.nozomi]
command = "nozomi"
args = ["lsp"]

[[language]]
name = "nozomi"
scope = "source.nozomi"
file-types = ["nz", "nzi"]
comment-token = "//"
block-comment-tokens = { start = "/*", end = "*/" }
indent = { tab-width = 2, unit = "  " }
language-servers = ["nozomi"]

[[grammar]]
name = "nozomi"
source = { path = "/path/to/nozomi/editors/tree-sitter-nozomi" }
```

Then build the grammar and copy the queries:

```sh
hx --grammar build
mkdir -p ~/.config/helix/runtime/queries/nozomi
cp editors/tree-sitter-nozomi/queries/*.scm ~/.config/helix/runtime/queries/nozomi/
```

For types in the code, put `display-inlay-hints = true` under `[editor.lsp]` in `config.toml`.

## When the Language Changes

A new keyword goes into `tree-sitter-nozomi/grammar.js`, `tree-sitter-nozomi/queries/highlights.scm`
and `vscode/syntaxes/nozomi.tmLanguage.json`. `cargo test` fails while a grammar doesn't know one.
Zed's `highlights.scm` and `injections.scm` are copies of the ones in `tree-sitter-nozomi/queries`,
and `cargo test` compares them.

To change the grammar, install the
[tree-sitter command](https://tree-sitter.github.io/tree-sitter/creating-parsers/1-getting-started.html)
0.27, and run this in `tree-sitter-nozomi`, after a `cargo build`:

```sh
tree-sitter generate      # writes src/parser.c, which is in git
tree-sitter test          # the trees and colours in test/
python3 test/check.py     # reads every .nz and .nzi file of this repository
```

`src/scanner.c` is written by hand, and reads whatever is in a file. After a change to it, run
`test/fuzz.c` too. The first lines of that file say how.

Zed takes the grammar from GitHub, at the commit that `rev` in `zed/extension.toml` names. Change
`rev` when the grammar changes.

## Publishing

These steps need accounts, and nobody has done them yet.

**VS Code Marketplace.** Make the publisher `nozomi-lang` at
<https://marketplace.visualstudio.com/manage>, build the `.vsix` as above, and upload it on that page.

**Open VSX**, for VSCodium and Cursor. Sign the publisher agreement at <https://open-vsx.org>, make a
token there, and run:

```sh
npx ovsx create-namespace nozomi-lang -p <token>
npx ovsx publish nozomi-0.1.0.vsix -p <token>
```

**Zed.** Once this repository is public:

1. Set `rev` in `extension.toml` to a commit with the newest grammar.
2. Install the extension in Zed from the folder, and try it.
3. Open a pull request to [`zed-industries/extensions`](https://github.com/zed-industries/extensions)
   with this repository as the submodule `extensions/nozomi`, and an entry in `extensions.toml` with
   `path = "editors/zed"`.

**Neovim and Helix.** Propose the grammar to `nvim-treesitter` and Helix, so that their users have
nothing to install. Both can take it from the folder `editors/tree-sitter-nozomi`.
