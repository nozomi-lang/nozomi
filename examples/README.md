# Examples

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
| [`ids`](ids) | A package that uses a Rust crate, `regex` |
| [`shop`](shop) | A Rust workspace, and a Nozomi tool that uses its types. In `shop/report`: `nozomi run ../orders.txt --late`. Its crate `pricing` is [written in Nozomi](shop/pricing/pricing.nz), for a program in Rust. In `shop`: `cargo run -p checkout orders.txt` |

There is more to read in [`benches`](../benches), where most programs have a twin in Rust,
and in the [standard library](../std).
