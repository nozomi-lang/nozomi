# task_list

A task list for the terminal, with [`ratatui`](https://ratatui.rs) and `crossterm`.

`src/app.nz` has the tasks and what each key changes, without anything of the terminal.
`src/view.nz` draws them, with two widgets of its own (`impl Widget for Footer`).
`src/store.nz` keeps them in a JSON file, with the derives of `serde`. `src/main.nz` reads the
keys.

## Run

```sh
nozomi run
nozomi run -- --file work.json
```

`a` adds a task, and `?` shows the other keys. A `!` in front of a task makes it important, and
a `~` unimportant.

## Test

```sh
nozomi test
```

The tests need no terminal: they press keys with `board.apply`, and draw on the `TestBackend`
of `ratatui`.
