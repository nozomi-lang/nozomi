# shortener

A service that makes short links and counts their visits: a JSON API over `packages/http`, with
its data in SQLite.

`src/store.nz` has the tables and what can be done with a link, with [`rusqlite`](https://docs.rs/rusqlite)
and an error type of `thiserror`. `src/api.nz` turns a request into an answer, with the derives
of `serde`. `src/main.nz` reads the options with `clap`, and serves on every core until Ctrl-C.

## Run

```sh
nozomi run -- --file links.db --token secret
```

| Request | What it does |
| --- | --- |
| `POST /api/links` | Makes a link of `{"url": "https://…", "name": "docs"}`. Without a `name`, it gets a random one |
| `GET /api/links?q=docs&limit=20&offset=0` | Searches them, the newest first |
| `GET /api/links/docs` | One link, with its visits of each day |
| `PUT /api/links/docs` | Gives it another `url` |
| `DELETE /api/links/docs` | Removes it |
| `GET /docs` | Goes to its `url`, and counts the visit |

```sh
curl -H 'authorization: Bearer secret' localhost:8080/api/links -d '{"url": "https://example.org"}'
```

Only who has the token may change something. Without `--token` everybody may.

## Test

```sh
nozomi test
```

Most tests call `api.answer` with a request and a database in memory. One starts the service, and
asks it over the network.
