#!/usr/bin/env python3
"""Races the search tool in this folder against ripgrep and grep.

    cargo build --release
    python3 comparisons/search/race.py

It builds the tool, makes a log and a folder of source code, and runs every search in
turns, with one thread and with as many as each tool takes by itself. All tools have to
print the same, through a pipe. It needs `rg`, `grep` and Python 3.12 or newer. What it
makes is in `target/comparisons`.
"""

import itertools, os, pathlib, shutil, sys

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
import inputs, racing
from racing import ms, verdict

WORK = racing.ROOT / "target/comparisons/search"
TOOL = WORK / "search"
# `grep` is far behind, and three runs show that.
SELDOM = {"grep": 3}

# What it is, the pattern, options, and where to search.
SEARCHES = [
    ("a rare word", "deadlock", "", "log"),
    ("a common word", "INFO", "", "log"),
    ("a common word, counted", "INFO", "--count", "log"),
    ("a word that isn't there", "segfault", "", "log"),
    ("a word that isn't ASCII", "Zürich", "", "log"),
    ("ignoring case", "connection lost", "--ignore-case", "log"),
    ("ignoring case, not ASCII", "zürich", "--ignore-case", "log"),
    ("a pattern with a fixed part", "ERROR .* timeout", "", "log"),
    ("one of three words", "refused|deadlock|expired", "", "log"),
    ("a pattern without a fixed part", "[a-z]+[3-9]/[a-z]+", "", "log"),
    ("the end of a line", "[0-9]7ms$", "", "log"),
    ("a rare word", "fix_rounding", "", "source"),
    ("a word that isn't there", "segfault", "", "source"),
    ("files with a common word", "import", "--files-with-matches", "source"),
    ("ignoring case", "todo", "--ignore-case", "source"),
    ("a pattern with a fixed part", "let [a-z_]+ = parse_[a-z]+", "", "source"),
    ("a pattern without a fixed part", "[a-z]+_[a-z]+[(][0-9]+[)]", "", "source"),
]

SHORT = {"--count": "-c", "--ignore-case": "-i", "--files-with-matches": "-l"}


def commands(pattern, option, place):
    """The same search with each tool. All of them print the path and the number of a line."""
    options = [option] if option else []
    short = [SHORT[option]] if option else []
    ours = lambda threads: [str(TOOL), pattern, place, *options, *threads]
    # Only `.gitignore` files in the folder count for the tool, so also for `rg`.
    rules = ["--no-require-git", "--no-ignore-global", "--no-ignore-parent", "--no-ignore-dot", "--no-ignore-exclude"]
    rg = lambda threads: ["rg", "--no-config", "-nH", *rules, *short, *threads, "-e", pattern, place]
    # `grep` knows no `.gitignore`, so it is told what to leave out.
    kind = "-E" if set(pattern) & set("[|*$") else "-F"
    grep = ["grep", "-rInH", kind, "--exclude=*.min.js", "--exclude=.gitignore", *short, "-e", pattern, place]
    one = {"Nozomi": ours(["--threads", "1"]), "rg": rg(["-j1"]), "grep": grep}
    return {**one, "Nozomi, many": ours([]), "rg, many": rg([])}


def in_order(printed):
    """Tools find the files of a folder in another order, so there the lines are sorted."""
    return sorted(printed.decode().splitlines(True))


ENV = {**os.environ, "LC_ALL": "en_US.UTF-8" if sys.platform == "darwin" else "C.UTF-8"}
racing.need("rg", "grep")
shutil.rmtree(WORK, ignore_errors=True)
WORK.mkdir(parents=True)
racing.build(HERE / "main.nz", WORK)
inputs.write(WORK, "log")
inputs.write(WORK, "source")

columns = ["Nozomi", "rg", "grep", "against rg", "Nozomi, many", "rg, many", "against rg"]
used = {}
for place, group in itertools.groupby(SEARCHES, key=lambda search: search[3]):
    print("\n" + racing.head([f"In the {place}", "lines", *columns]))
    as_same = in_order if place == "source" else bytes

    for what, pattern, option, _ in group:
        times, memory, first = racing.race(commands(pattern, option, place), WORK, ENV, as_same, SELDOM)
        one, every = verdict(times["Nozomi"], times["rg"]), verdict(times["Nozomi, many"], times["rg, many"])
        took = {tool: ms(all_times) for tool, all_times in times.items()}
        shown = f"`{pattern}`".replace("|", "\\|")
        found = first["Nozomi"][2].count(b"\n")
        cells = [took["Nozomi"], took["rg"], took["grep"], one, took["Nozomi, many"], took["rg, many"], every]
        print(racing.line([f"{what}: {shown}", f"{found:,}", *cells]), flush=True)
        used = {tool: max(used.get(tool, 0), most) for tool, most in memory.items()}

print("\nThe most memory: " + ", ".join(f"{tool} {most:.0f} MB" for tool, most in used.items()))
print(f"{racing.computer()}, load {os.getloadavg()[0]:.1f} at the end; {racing.version('rg')}; {racing.version('grep')}")
