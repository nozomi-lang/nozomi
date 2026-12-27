#!/usr/bin/env python3
"""Races the programs in this folder, which solve `related_post_gen`.

    cargo build --release
    python3 comparisons/related_posts/race.py

It builds them, checks each with the posts and the checker of the contest, and lets them take
turns with 5,000, 20,000 and 60,000 posts. All have to write the same. It needs `rustc`, `go`,
Python 3.12 or newer, and the network for the files of the contest. What it makes is in
`target/comparisons`."""

import json, os, pathlib, re, statistics, subprocess, sys, urllib.request

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
import more_posts, racing

VERSION = "a28d01499695c314197f966f672453cd469646a2"
WORK = racing.ROOT / "target/comparisons/related_posts"
CONTEST = WORK / "contest"
COUNTS = [5_000, 20_000, 60_000]


def official(file):
    path = CONTEST / file
    if not path.exists():
        with urllib.request.urlopen(f"https://raw.githubusercontent.com/zupat/related_post_gen/{VERSION}/{file}") as answer:
            path.write_bytes(answer.read())
    return path


def run(program, posts, to):
    """The time the program prints, the time of the whole run, and its memory."""
    whole, memory, printed = racing.run([program, posts, to], WORK, os.environ)
    return float(re.search(rb"([0-9.]+) ?ms", printed)[1]), whole, memory


def race(programs, posts):
    """Checks that all write the same relations, and returns what `run` says for each round."""
    written = []
    for program in programs.values():
        run(program, posts, WORK / "related.json")
        written.append(json.loads((WORK / "related.json").read_text()))
    assert all(one == written[0] for one in written), f"not the same for {posts.name}"

    results = {name: [] for name in programs}
    for turn in range(15):
        for name in list(programs)[:: -1 if turn % 2 else 1]:
            if turn < 5 or "fast" in name:
                results[name].append(run(programs[name], posts, WORK / "related.json"))
    return results


def main():
    racing.need("rustc", "go")
    CONTEST.mkdir(parents=True, exist_ok=True)
    programs = racing.build_all(HERE, ["simple", "fast"], WORK)
    checker, posts, _ = [official(file) for file in ("verify.py", "posts.json", "correct_related.json")]

    for name, program in programs.items():
        run(program, posts, CONTEST / "related.json")
        said = subprocess.run([sys.executable, "-I", checker, "related.json"], cwd=CONTEST, capture_output=True, text=True).stdout
        assert "Success" in said, f"{name}: {said}"

    results = []
    for count in COUNTS:
        posts = WORK / f"{count}.json"
        more_posts.write(posts, count)
        results.append(race(programs, posts))

    def time(name, at, place=0):
        return [one[place] for one in results[at][name]]

    print("The checker of the contest accepts all of them.\n")
    print(racing.head(["", "lines", *[f"{count:,} posts" for count in COUNTS], "against Rust", "whole run", "memory"]))
    for name in programs:
        rival = name.partition(".")[0] + ".rs"
        against = "" if name == rival else racing.verdict(time(name, -1), time(rival, -1))
        times = [racing.ms(time(name, at)) for at in range(len(COUNTS))]
        memory = statistics.median(time(name, -1, 2))
        cells = [f"[{name}]({name})", str(racing.lines(HERE / name)), *times, against, racing.ms(time(name, -1, 1)), f"{memory:.0f} MB"]
        print(racing.line(cells))

    ours, theirs = racing.lines(HERE / "posts.nz"), racing.lines(HERE / "posts.rs")
    print(f"\nReading and writing JSON is {ours} more lines in posts.nz, and {theirs} in posts.rs.")
    print(f"{racing.computer()}, load {os.getloadavg()[0]:.1f} at the end; {racing.version('rustc')}; {racing.said('go', 'version')}")


if __name__ == "__main__":
    main()
