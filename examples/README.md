# Examples

## Short ones

Each shows one thing in at most 25 lines, and has the same in Rust next to it. A test runs all
of them.

| Program | What it shows |
| --- | --- |
| [`no_lifetimes.nz`](short/no_lifetimes.nz) | The compiler works out how long a borrow lives |
| [`data_race.nz`](short/data_race.nz) | A loop that isn't safe on several cores doesn't compile |
| [`missing_case.nz`](short/missing_case.nz) | A `match` that forgets a case doesn't compile |
| [`every_core.nz`](short/every_core.nz) | One word, `par`, and a loop uses every core |
| [`command.nz`](short/command.nz) | The parameters of `main` are the options of the command |
| [`errors_as_values.nz`](short/errors_as_values.nz) | The type says what can go wrong, and `try` shows where |
| [`overflow.nz`](short/overflow.nz) | A number that gets too large stops the program |
| [`one_pass.nz`](short/one_pass.nz) | A chain makes no list in between |
| [`must_escape.nz`](short/must_escape.nz) | 32 bytes at once, without `unsafe` |
| [`tasks.nz`](short/tasks.nz) | When one task fails, the others stop |
| [`word_counts.nz`](short/word_counts.nz) | A Map counts words and keeps the top five |
| [`csv_sum.nz`](short/csv_sum.nz) | Reads a CSV file and adds up a column |
| [`shapes.nz`](short/shapes.nz) | A struct with methods and a trait |
| [`rust_crate`](short/rust_crate) | `serde_json`, with the derive of `serde` |

## Longer ones

Each is a whole program, and its `.out` file has what it prints. Start one with
`nozomi run examples/orders.nz`.

| Program | What it shows |
| --- | --- |
| [`departures.nz`](departures.nz) | Enums, structs and `match` |
| [`orders.nz`](orders.nz) | One problem, solved with a loop and with a chain |
| [`errors.nz`](errors.nz) | Errors as values, with `try` and `fail` |
| [`calculator.nz`](calculator.nz) | A small language: a lexer, a parser and an interpreter, with scopes that borrow each other |
| [`primes.nz`](primes.nz) | A loop on every core with `par for` |
| [`wordcount.nz`](wordcount.nz) | A command-line tool in ten lines: `nozomi run examples/wordcount.nz LICENSE --top 5` |
| [`todos.nz`](todos.nz) | Searches a folder: `nozomi run examples/todos.nz src` |
| [`git_lines.nz`](git_lines.nz) | Runs another program and reads what it prints: `nozomi run examples/git_lines.nz .` |
| [`payments.nz`](payments.nz) | Tries every order of events with `Verify`, and finds how a customer pays twice |
| [`qr.nz`](qr.nz) | A QR code in the terminal, with Reed-Solomon error correction: `nozomi run examples/qr.nz https://nozomi-lang.org` |
| [`ids`](ids) | A package that uses a Rust crate, `regex` |
| [`shop`](shop) | A Rust workspace, and a Nozomi tool that uses its types. In `shop/report`: `nozomi run ../orders.txt --late`. Its crate `pricing` is [written in Nozomi](shop/pricing/pricing.nz), for a program in Rust. In `shop`: `cargo run -p checkout orders.txt` |
| [`links`](links) | Finds dead links and missing `#heading` anchors in Markdown files, with `clap`, `serde_json`, `packages/http`, `Test.check`, `Test.record`, and a Cargo caller using `nozomi build --crate` with `--depfile` |
| [`task_list`](task_list) | A task list for the terminal, with `ratatui` and `crossterm`: widgets of its own, a JSON file, and tests that draw on a screen in memory |
| [`logs`](logs) | Counts and searches large log files on every core, with `clap`, `par for` and lines that borrow from the file's text |
| [`notes`](notes) | Keeps notes in SQLite and searches them, with `rusqlite`, `clap`, `serde` and an error type of `thiserror` |
| [`purse`](purse) | Keeps track of what you spend, with `clap`, `rusqlite`, `chrono`, `serde_json` and `colored`: budgets, a report, and CSV and JSON in and out |
| [`teas`](teas) | A small web service on `axum`: handlers with shared state and JSON, an end at ctrl-c that still answers the open requests, and a test that asks it over the network |
| [`room`](room) | Takes measurements over HTTP with `axum`, and sends them on live: a WebSocket, middleware of its own, a background task that shares the state, and tests that ask the router itself |
| [`cities`](cities) | Finds the nearest cities with the C library of SQLite, whose SQL calls a function in Nozomi |
| [`shortener`](shortener) | A web service that makes short links: a JSON API over `packages/http`, with its data in SQLite, and tests that ask it over the network |

There is more to read in [`benches`](../benches), where most programs have a twin in Rust,
and in the [standard library](../std).
