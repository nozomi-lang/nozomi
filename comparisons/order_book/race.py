#!/usr/bin/env python3
"""Puts the same messages through the order book in Nozomi, Rust and C++, and times them.

    cargo build --release
    python3 comparisons/order_book/race.py

It builds everything and writes a day of 10 million messages with `generate.nz`. Every program has
to make the same trades, one by one for small files, and with the same checksum for the large one.
It counts how often the programs ask for memory. After that they take turns. It needs `rustc`, a
C++ compiler with C++23 and Python 3.12 or newer. What it makes is in
`target/comparisons/order_book`, and takes 170 MB. `--delete` removes that again.
"""

import concurrent.futures, os, pathlib, shutil, statistics, subprocess, sys

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
import racing

WORK = racing.ROOT / "target/comparisons/order_book"
MESSAGES, TURNS = 10_000_000, 7
RUST = ["rustc", "--edition=2024", "-Copt-level=3", "-Cpanic=abort"]
CPP = ["c++", "-std=c++23", "-O3"]
BUILD = {
    "generate": [racing.NOZOMI, "build", HERE / "src/generate.nz"],
    "Nozomi": [racing.NOZOMI, "build", HERE / "src/main.nz"],
    "Rust": [*RUST, HERE / "main.rs"],
    "C++": [*CPP, HERE / "main.cpp"],
    # The same programs, but these count how often they ask for memory.
    "Nozomi, counted": [*RUST, "-Awarnings", WORK / "counted_nozomi.rs"],
    "Rust, counted": [*RUST, WORK / "counted_rust.rs"],
    "C++, counted": [*CPP, HERE / "main.cpp", HERE / "counted/memory.cpp"],
}
LANGUAGES = ["Nozomi", "Rust", "C++"]


def printed(program, *options):
    return subprocess.run([WORK / program, *options], check=True, capture_output=True, text=True)


def write_counted():
    """Puts a counter around the memory of the Nozomi and the Rust program."""
    counter = (HERE / "counted/memory.rs").read_text()
    nozomi = [racing.NOZOMI, "build", "--rust", HERE / "src/main.nz"]
    rust = subprocess.run(nozomi, check=True, capture_output=True, text=True).stdout
    own = "static MEMORY: nz::SmallBlocks = nz::SmallBlocks;"
    assert rust.count(own) == 1, "the memory of a Nozomi program has another name now"
    counted = "static MEMORY: Counted<{0}> = Counted({0});"
    (WORK / "counted_nozomi.rs").write_text(rust.replace(own, counted.format("nz::SmallBlocks")) + counter)
    own = f"\n#[global_allocator]\n{counted.format('std::alloc::System')}\n"
    (WORK / "counted_rust.rs").write_text((HERE / "main.rs").read_text() + counter + own)


def check_trades():
    """Ten small files with another seed each. All programs print the same trades."""
    count = 0

    for seed in range(1, 11):
        file = WORK / f"small{seed}.bin"
        printed("generate", file, "--count", "20000", "--seed", str(seed))
        trades = [printed(language, file, "--trades").stdout for language in LANGUAGES]
        assert trades[0] and all(one == trades[0] for one in trades), f"other trades with the seed {seed}"
        count += trades[0].count("\n")

    print(f"{count:,} trades in small files are the same, one by one.")


def check_memory():
    """More days with the same messages don't ask for memory once more."""
    for language in LANGUAGES:
        few, many = (int(printed(f"{language}, counted", WORK / "small1.bin", "--days", days).stderr) for days in ("2", "50"))
        assert few == many, f"{language} asks for memory in a book that is warm: {few} and {many} times"
        print(f"{language} asks for memory {few} times, whether there are 2 more days or 50.")


def measure(day):
    """The numbers after each name that the programs print, for each turn."""
    results = {language: {} for language in LANGUAGES}

    for turn in range(TURNS):
        for language in LANGUAGES[:: -1 if turn % 2 else 1]:
            for line in printed(language, day).stdout.splitlines():
                name, _, numbers = line.partition(": ")
                results[language].setdefault(name, []).append(numbers.split())

    trades = {tuple(one) for result in results.values() for one in result.pop("trades")}
    assert len(trades) == 1, f"other trades: {trades}"
    return trades.pop(), results


def main():
    if "--delete" in sys.argv:
        return shutil.rmtree(WORK, ignore_errors=True)

    racing.need("rustc", "c++")
    WORK.mkdir(parents=True, exist_ok=True)
    write_counted()

    with concurrent.futures.ThreadPoolExecutor(4) as pool:
        for one in [pool.submit(subprocess.run, [*command, "-o", WORK / name], check=True) for name, command in BUILD.items()]:
            one.result()

    check_trades()
    check_memory()
    day = WORK / "day.bin"
    printed("generate", day, "--count", str(MESSAGES))
    (trades, checksum), results = measure(day)
    print(f"The large file has {MESSAGES:,} messages and {int(trades):,} trades, with the checksum {checksum} in all.\n")
    middle = lambda language, name, i=0: statistics.median(float(one[i]) for one in results[language][name])
    rounds = {language: [float(one[0]) for one in results[language]["all"]] for language in LANGUAGES}

    print(racing.head(["", *LANGUAGES]))
    print(racing.line(["million messages in a second", *(f"{MESSAGES * 1000 / middle(one, 'all'):.0f}" for one in LANGUAGES)]))
    print(racing.line(["a message", *(f"{middle(one, 'all') / MESSAGES:.1f} ns" for one in LANGUAGES)]))
    print(racing.line(["Nozomi against it", "", *(racing.verdict(rounds["Nozomi"], rounds[one]) for one in LANGUAGES[1:])]))

    for title, name in {
        "Each message, on average over 50 days": "average",
        "Only the clock, on average": "clock",
        "Each message, once": "single",
        "64 messages at once": "batch",
    }.items():
        print(f"\n{title}:\n")
        print(racing.head(["", "mean", "median", "p99", "p99.9", "p99.99", "slowest"]))
        for language in LANGUAGES:
            print(racing.line([language, *(f"{middle(language, name, i):,.0f} ns" for i in range(6))]))

    print(f"\n{racing.computer()}, load {os.getloadavg()[0]:.1f} at the end; {racing.version('rustc')}; {racing.version('c++')}")


main()
