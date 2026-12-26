A package that `package.toml` lists under `[dependencies]` can't be used.

```toml
[dependencies]
shop = { path = "../shop" }
words = { git = "https://example.org/words", tag = "v1" }
```

A package is a folder with a `package.toml` and a `src/lib.nz`, next to a
`src/lib.nzi` that lists what other packages can use. There is no registry of
packages yet, so each one needs a `path` or a `git`.
