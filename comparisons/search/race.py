#!/usr/bin/env python3
"""Races the search tool in this folder against ripgrep and grep.

    cargo build --release
    python3 comparisons/search/race.py

It builds the tool, makes a log and a folder of source code, and runs every search
in turns with one thread and with all. All tools have to print the same, through a
pipe. It needs `rg`, `grep` and Python 3.12 or newer. What it makes is in
`target/comparisons`.
"""

import itertools, os, pathlib, platform, random, shutil, statistics, subprocess, sys, time

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parent.parent
WORK = ROOT / "target/comparisons/search"
TOOL = WORK / "search"
CORES = os.cpu_count()
# How long to measure one search, and how often at least and at most. `grep` is far
# behind, and three runs show that.
SECONDS, FEWEST, MOST, OF_GREP = 1.8, 6, 30, 3
# A smaller difference than this is never one.
SMALL = 0.03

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


def write_log(path):
    """600,000 lines of a server's log, about 58 MB."""
    pick = random.Random(1)
    cities = ["Zagreb", "Zürich", "ZÜRICH", "München", "東京", "Oslo", "Porto", "Lyon"]
    services = ["gateway", "payments", "auth", "search", "billing", "orders", "cache", "mailer"]
    usual = ["INFO request served", "INFO cache hit", "INFO session renewed", "DEBUG pool has room"]
    rare = ["ERROR upstream timeout", "ERROR Connection lost", "WARN token expired", "ERROR connection refused"]

    with path.open("w") as file:
        for i in range(600_000):
            chance = pick.random()
            what = "ERROR deadlock found" if chance < 0.0002 else pick.choice(rare if chance < 0.02 else usual)
            when = f"2026-12-{i // 86400 + 1:02}T{i // 3600 % 24:02}:{i // 60 % 60:02}:{i % 60:02}Z"
            service, city = pick.choice(services), pick.choice(cities) if chance > 0.9 else "Split"
            path = f"/api/v{'12'[chance < 0.05]}/items" if chance > 0.03 else "/node7/health"
            file.write(f"{when} {service} {what} city={city} path={path} req={i} took {pick.randrange(900)}ms\n")


def write_source(folder):
    """3,000 files of code in 100 folders, about 40 MB, and some that a search leaves out."""
    pick = random.Random(2)
    words = "order price total item user name date count index value cache event token field".split()
    name = lambda: f"{pick.choice(words)}_{pick.choice(words)}"
    lines = [
        lambda: f"let {name()} = {name()}({pick.randrange(100)}, {name()});",
        lambda: f"if {name()} > {pick.randrange(1000)} {{ return {name()}; }}",
        lambda: f"{name()}.push({name()});",
        lambda: f"// The {pick.choice(words)} of each {pick.choice(words)}, as the {pick.choice(words)} has it.",
        lambda: "}",
        lambda: "",
    ]
    rare = [
        lambda: f"let {name()} = parse_{pick.choice(words)}({name()});",
        lambda: f"{name()}({pick.randrange(100)});",
        lambda: f"// {pick.choice(['TODO', 'todo', 'Todo'])}: {name()}",
        lambda: "fix_rounding(total);",
    ]

    def code(count):
        for _ in range(count):
            chance = pick.random()
            line = rare[3] if chance < 0.0001 else pick.choice(rare[:3] if chance < 0.005 else lines)
            yield "    " * pick.randrange(4) + line() + "\n"

    for i in range(100):
        part = folder / f"{words[i % 10]}{i}" / "src"
        part.mkdir(parents=True)

        for j in range(30):
            imports = f"import {name()};\n" if j % 3 else ""
            (part / f"{pick.choice(words)}{j}.rs").write_text(imports + "".join(code(pick.randrange(20, 700))))

        (part / "bundle.min.js").write_text("segfault fix_rounding import todo\n" * 1000)
        (part / "logo.png").write_bytes(b"\x89PNG\0segfault fix_rounding import todo\n" * 100)

    (folder / ".gitignore").write_text("*.min.js\n")


def run(command):
    """The milliseconds a program takes, the most memory it uses, in MB, and what it prints."""
    start = time.perf_counter()
    # The tool also says how many files it skipped.
    quiet = subprocess.DEVNULL
    child = subprocess.Popen(command, stdin=quiet, stdout=subprocess.PIPE, stderr=quiet, env=ENV, cwd=WORK)
    printed = child.stdout.read()
    _, status, used = os.wait4(child.pid, 0)
    took = (time.perf_counter() - start) * 1000
    child.returncode = os.waitstatus_to_exitcode(status)
    # 1 is what `rg` and `grep` say if they find nothing.
    assert child.returncode == 0 or child.returncode == 1 and not printed, command
    return took, used.ru_maxrss / (2**20 if sys.platform == "darwin" else 2**10), printed


def commands(pattern, option, place):
    """The same search with each tool. All of them print the path and the number of a line."""
    options = [option] if option else []
    short = [SHORT[option]] if option else []
    ours = lambda threads: [str(TOOL), pattern, place, *options, "--threads", str(threads)]
    # Only `.gitignore` files in the folder count for the tool, so also for `rg`.
    rules = ["--no-require-git", "--no-ignore-global", "--no-ignore-parent", "--no-ignore-dot", "--no-ignore-exclude"]
    rg = lambda threads: ["rg", "--no-config", "-nH", *rules, *short, f"-j{threads}", "-e", pattern, place]
    # `grep` knows no `.gitignore`, so it is told what to leave out.
    kind = "-E" if set(pattern) & set("[|*$") else "-F"
    grep = ["grep", "-rInH", kind, "--exclude=*.min.js", "--exclude=.gitignore", *short, "-e", pattern, place]
    return {"Nozomi": ours(1), "rg": rg(1), "grep": grep, "Nozomi, all": ours(CORES), "rg, all": rg(CORES)}


def is_same(printed, place):
    """Tools find the files of a folder in another order, so there the lines are sorted."""
    printed = printed.values()
    return len(set(printed if place == "log" else ("".join(sorted(p.decode().splitlines(True))) for p in printed))) == 1


def race(tools, place):
    first = {tool: run(command) for tool, command in tools.items()}
    assert is_same({tool: result[2] for tool, result in first.items()}, place), f"not the same: {tools['Nozomi']}"
    rounds = int(SECONDS * 1000 / sum(first[tool][0] for tool in tools if tool != "grep"))
    times = {tool: [] for tool in tools}

    # There and back, so that a busy moment hurts all of them.
    for turn in range(min(max(rounds, FEWEST), MOST)):
        for tool in list(tools)[:: -1 if turn % 2 else 1]:
            if tool != "grep" or turn < OF_GREP:
                times[tool].append(run(tools[tool])[0])

    memory = {tool: result[1] for tool, result in first.items()}
    return times, memory, first["Nozomi"][2].count(b"\n")


def verdict(ours, theirs):
    """Medians, and only a difference that is larger than the noise of both."""
    ratio = statistics.median(ours) / statistics.median(theirs)
    noise = max(SMALL, *(statistics.median(times) / min(times) - 1 for times in (ours, theirs)))

    if max(ratio, 1 / ratio) <= 1 + noise:
        return "no clear difference"

    return f"{ratio:.2f}x slower" if ratio > 1 else f"{1 / ratio:.2f}x faster"


ENV = {**os.environ, "LC_ALL": "en_US.UTF-8" if sys.platform == "darwin" else "C.UTF-8"}
missing = [tool for tool in ("rg", "grep") if not shutil.which(tool)]
if missing:
    sys.exit(f"this needs {' and '.join(missing)}: install it and try again")

shutil.rmtree(WORK, ignore_errors=True)
(WORK / "source").mkdir(parents=True)
for file in ("main.nz", "package.toml", "package.lock"):
    shutil.copy(HERE / file, WORK)
subprocess.run([ROOT / "target/release/nozomi", "build", WORK / "main.nz", "-o", TOOL], check=True)
write_log(WORK / "log")
write_source(WORK / "source")

columns = ["Nozomi", "rg", "grep", "against rg", "Nozomi, all", "rg, all", "against rg"]
used = {}
for place, group in itertools.groupby(SEARCHES, key=lambda search: search[3]):
    print(f"\n| In the {place} | lines | " + " | ".join(columns) + " |\n| --- |" + " ---: |" * (len(columns) + 1))

    for what, pattern, option, _ in group:
        times, memory, found = race(commands(pattern, option, place), place)
        ms = {tool: f"{statistics.median(took):.1f} ms" for tool, took in times.items()}
        one, every = verdict(times["Nozomi"], times["rg"]), verdict(times["Nozomi, all"], times["rg, all"])
        cells = [f"{found:,}", ms["Nozomi"], ms["rg"], ms["grep"], one, ms["Nozomi, all"], ms["rg, all"], every]
        shown = f"`{pattern}`".replace("|", "\\|")
        print(f"| {what}: {shown} | " + " | ".join(cells) + " |", flush=True)
        used = {tool: max(used.get(tool, 0), most) for tool, most in memory.items()}

print("\nThe most memory: " + ", ".join(f"{tool} {most:.0f} MB" for tool, most in used.items()))
versions = [subprocess.run([tool, "--version"], capture_output=True, text=True).stdout.splitlines()[0] for tool in ("rg", "grep")]
print(f"{platform.system()} {platform.machine()}, {CORES} cores, load {os.getloadavg()[0]:.1f} at the end; {'; '.join(versions)}")
