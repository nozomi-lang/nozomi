# purse

Keeps track of what you spend: `nozomi run -- add 12.50 food two teas --tag work` writes an entry
down, `budget food 200` sets a limit, and `report` says how the month will end if it goes on like
this. `--help` shows the rest, and `nozomi test` runs the tests. All is in `purse.db`, or in the
file that `--file` or `PURSE_FILE` names.

It uses `clap` for the options, `rusqlite` for the file, `chrono` for the days, `serde` and
`serde_json` for JSON, and `colored` for the report.
