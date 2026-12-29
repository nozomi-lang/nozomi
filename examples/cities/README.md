# cities

Finds the cities that are nearest to one, with SQLite as its C library.

`src/database.nz` has an `extern` block with the functions of `sqlite3.h` that it needs, and around
them a type that can't be used wrongly: the rest of the program has no `unsafe`. The SQL in
`src/main.nz` calls `distance`, which is a function in Nozomi.

[Using C Libraries](../../docs/c-libraries.md) explains it. To only use SQLite, a crate such as
`rusqlite` is less work: see [`notes`](../notes).

## Run

```sh
nozomi run -- Zagreb
nozomi run -- Tokyo --count 1
```

SQLite and `pkg-config` have to be installed: `brew install sqlite pkgconf`, or
`apt install libsqlite3-dev pkg-config`.

## Test

```sh
nozomi test
```
