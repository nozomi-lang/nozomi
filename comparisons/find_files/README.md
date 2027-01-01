# A Tool That Finds Files

[main.nz](main.nz) prints the files in a folder whose name has a text in it, as `fd` does. It has
29 lines, without empty ones and comments, and uses only what Nozomi comes with.

```sh
find_files invoice documents --extension pdf --ignore-case
```

It looks at all folders of one level at a time, on as many threads as `--threads` says, which is
all of them if you don't. Hidden files and folders are left out, unless you say `--hidden`.

`nozomi bench tool_find_name` checks whether a small tool like this is quick enough, next to `find`
and [`fd`](https://github.com/sharkdp/fd), in 2,550 folders with 50,000 files. That is no race between
equals, since those two do far more. The times are in the group "Tools" of
[the official results](../../benches/RESULTS.md).

## What It Can't Do

`fd` and `find` know patterns, and can also search for folders, sizes and dates. `fd` leaves out
what a `.gitignore` names. In the race it is told not to, since `find_files` can't.
