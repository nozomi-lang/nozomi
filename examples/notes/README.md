# notes

Keeps notes in a SQLite database, and finds them again.

`src/store.nz` has the database, with [`rusqlite`](https://docs.rs/rusqlite): transactions,
tags in a table of their own, and the full-text search of SQLite. What can go wrong is an enum
with the derive of `thiserror`. `src/main.nz` has the commands, with `clap`.

## Run

```sh
nozomi run -- add Buy green tea --tag shop
nozomi run -- list
nozomi run -- search tea
nozomi run -- export
```

The notes are in `notes.db`, or in the file that `--file` or `NOTES_FILE` names. SQLite is built
from its source, so it doesn't have to be installed. That needs a C compiler.

## Test

```sh
nozomi test
```

The tests keep their notes in memory.
