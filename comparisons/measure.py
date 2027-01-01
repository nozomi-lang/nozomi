#!/usr/bin/env python3
"""Compares the programs in this folder, and prints the tables of its README.

    cargo build --release
    python3 comparisons/measure.py

It builds each program in every language, checks that all print the same, counts
their lines, and measures the two that take time. Then it changes one line of `word_count`,
and measures the way from there to the result: with `nozomi run`, compiled by Nozomi and by
`rustc`, and in Python. It needs `cargo`, `go` and
Python 3.12 or newer, and nothing else. What it makes is in `target/comparisons`.
"""

import os, pathlib, platform, random, shutil, statistics, subprocess, sys, time

import racing

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parent
WORK = ROOT / "target/comparisons"
NOZOMI = str(ROOT / "target/release/nozomi")
TASKS = ["word_count", "todos", "json", "primes", "expressions"]
LANGUAGES = {"Nozomi": "nz", "Rust": "rs", "Go": "go", "Python": "py"}
RUNS = 10


def said(*command):
    return subprocess.run(command, check=True, capture_output=True, text=True, cwd=ROOT).stdout


def lines(path):
    """The lines of a program, without empty ones and comments."""
    text = path.read_text()
    if path.suffix == ".py":
        text = text.split('"""', 2)[2]
    comment = "#" if path.suffix == ".py" else "//"
    return sum(1 for line in text.splitlines() if line.strip() and not line.strip().startswith(comment))


def build(task, language):
    """The command that runs a program."""
    source, program = WORK / task / f"main.{LANGUAGES[language]}", WORK / f"{task}-{language}"
    match language:
        case "Nozomi":
            said(NOZOMI, "build", str(source), "-o", str(program))
        case "Rust":
            shutil.copy(WORK / f"target/release/{task}", program)
        case "Go":
            said("go", "build", "-C", str(WORK), "-o", str(program), f"./{task}")
        case "Python":
            return [sys.executable, str(source)]
    return [str(program)]


def run(command):
    """The seconds a program takes, and the most memory it uses, in MB."""
    start = time.perf_counter()
    child = subprocess.Popen(command, stdout=subprocess.DEVNULL, cwd=ROOT)
    _, status, used = os.wait4(child.pid, 0)
    seconds = time.perf_counter() - start
    child.returncode = os.waitstatus_to_exitcode(status)
    assert child.returncode == 0, command
    return seconds, used.ru_maxrss / (2**20 if sys.platform == "darwin" else 2**10)


def many_words(path):
    """Five million words, the same ones every time."""
    chosen = random.Random(1)
    letters = "etaoinshrdlu"
    words = ["".join(chosen.choices(letters, k=chosen.randint(2, 9))) for _ in range(100_000)]
    # A few words are common and most are rare, as in real text.
    picked = (words[int(len(words) * chosen.random() ** 4)] for _ in range(5_000_000))
    path.write_text("".join(word + ("\n" if i % 12 == 11 else " ") for i, word in enumerate(picked)))


def table(head, rows):
    print("| " + " | ".join(head) + " |\n| --- |" + " ---: |" * (len(head) - 1))
    for row in rows:
        print("| " + " | ".join(row) + " |")
    print()


shutil.copytree(HERE, WORK, dirs_exist_ok=True, ignore=shutil.ignore_patterns("target"))
said("cargo", "build", "--release", "--locked", "--manifest-path", str(WORK / "Cargo.toml"), "--target-dir", str(WORK / "target"))

commands, rows = {}, []
for task in TASKS:
    args = pathlib.Path(WORK / task / "main.args")
    args = args.read_text().split() if args.exists() else []
    row = [f"[{task}]({task})"]
    for language, ending in LANGUAGES.items():
        source = WORK / task / f"main.{ending}"
        if not source.exists():
            row.append("")
            continue
        commands[task, language] = build(task, language)
        printed = said(*commands[task, language], *args)
        assert printed == (HERE / task / "main.out").read_text(), f"{task} in {language} printed:\n{printed}"
        row.append(str(lines(source)))
    rows.append(row)
table(["Lines", *LANGUAGES], rows)

text = WORK / "words.txt"
many_words(text)
for task, args in [("word_count", [str(text)]), ("primes", [])]:
    measured = {language: [] for language in LANGUAGES if (task, language) in commands}
    # In turns, so that a busy moment hurts all of them. The first round only warms up.
    for turn in range(RUNS + 1):
        for language, results in measured.items():
            result = run(commands[task, language] + args)
            if turn > 0:
                results.append(result)
    rows = []
    for language, results in measured.items():
        times = [seconds * 1000 for seconds, _ in results]
        memory = statistics.median(used for _, used in results)
        rows.append([language, f"{statistics.median(times):.0f} ms", f"{min(times):.0f} ms", f"{memory:.0f} MB"])
    table([task, "median", "fastest", "memory"], rows)

width = ("{n:>", 7)
sources = {ending: HERE / f"word_count/main.{ending}" for ending in ("nz", "rs", "py")}
rows = racing.from_source("word_count", sources, {"nz": width, "rs": width}, text, {}, WORK, dict(os.environ))
table(["From a change to the result", *racing.FROM_SOURCE], rows)

if sys.platform == "darwin":
    chip = said("sysctl", "-n", "machdep.cpu.brand_string").strip()
else:
    chip = platform.machine()
print(f"{chip}, {os.cpu_count()} cores, {platform.platform()}, load {os.getloadavg()[0]:.1f} at the end")
print(said("rustc", "--version").strip(), said("go", "version").strip(), f"Python {platform.python_version()}", sep="; ")
