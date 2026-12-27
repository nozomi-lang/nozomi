#!/usr/bin/env python3
"""Races the programs in this folder, which solve the One Billion Row Challenge.

    cargo build --release
    python3 comparisons/billion_rows/race.py 100000000

It builds them, checks each with all samples of the contest, makes a file with that many
rows, and lets them take turns. A hundred million rows are 1.4 GB. It needs `rustc`, `go`,
Python 3.12 or newer, and the network for the samples and the stations. What it makes is in
`target/comparisons`, and the rows are deleted at the end.
"""

import os, pathlib, statistics, subprocess, sys, urllib.request

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
import measurements, racing

WORK = racing.ROOT / "target/comparisons/billion_rows"
SAMPLES = ["1", "2", "3", "10", "20", "10000-unique-keys", "boundaries", "complex-utf8", "dot", "rounding", "short", "shortest"]
COUNT = int(sys.argv[1]) if len(sys.argv) > 1 else 10_000_000


def sample(file):
    path = WORK / file
    if not path.exists():
        url = f"https://raw.githubusercontent.com/gunnarmorling/1brc/{measurements.VERSION}/src/test/resources/samples/{file}"
        with urllib.request.urlopen(url) as answer:
            path.write_bytes(answer.read())
    return path


def main():
    racing.need("rustc", "go")
    WORK.mkdir(parents=True, exist_ok=True)
    programs = racing.build_all(HERE, ["simple", "fast"], WORK)

    for name in SAMPLES:
        given, expected = sample(f"measurements-{name}.txt"), sample(f"measurements-{name}.out").read_bytes()
        for program in programs.values():
            printed = subprocess.run([program, given], check=True, capture_output=True).stdout
            assert printed == expected, f"{program} is wrong for the sample {name}"

    rows = WORK / "measurements.txt"
    try:
        measurements.write(rows, COUNT)
        # Each program runs once before the race, so the file is in the memory of the system.
        tools = {name: [program, str(rows)] for name, program in programs.items()}
        racing.SECONDS = 12
        times, memory, _ = racing.race(tools, WORK, os.environ, seldom={name: 3 for name in tools if "simple" in name})
    finally:
        rows.unlink(missing_ok=True)

    print(f"All {len(SAMPLES)} samples of the contest are right.\n")
    print(racing.head([f"{COUNT:,} rows", "lines", "median", "fastest", "against Rust", "memory"]))
    for name in tools:
        rival = name.partition(".")[0] + ".rs"
        against = "" if name == rival else racing.verdict(times[name], times[rival])
        cells = [f"[{name}]({name})", str(racing.lines(HERE / name)), racing.ms(times[name]), racing.ms([min(times[name])]), against, f"{memory[name]:.0f} MB"]
        print(racing.line(cells))

    most = statistics.median(times["fast.nz"]) / COUNT * 1e9 / 1000
    print(f"\nA billion rows with fast.nz would take {most:.1f} s, if memory holds the file. That is an estimate.")
    print(f"{racing.computer()}, load {os.getloadavg()[0]:.1f} at the end; {racing.version('rustc')}; {racing.said('go', 'version')}")


# The processes that make the rows load this file too.
if __name__ == "__main__":
    main()
