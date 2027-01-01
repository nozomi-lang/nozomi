"""What the races in this folder share: they build a tool, make its input, let it
take turns with other tools, and print a table. Import it, there is nothing to run."""

import json, os, pathlib, platform, shutil, statistics, subprocess, sys, time

ROOT = pathlib.Path(__file__).resolve().parent.parent
NOZOMI = str(ROOT / "target/release/nozomi")
CORES = os.cpu_count()
# How long to measure one row, and how often at least and at most.
SECONDS, FEWEST, MOST = 1.8, 6, 30
# A smaller difference than this is never one.
SMALL = 0.03


def need(*tools):
    missing = [tool for tool in tools if not shutil.which(tool)]
    if missing:
        sys.exit(f"this needs {' and '.join(missing)}: install it and try again")


def build(source, work):
    """Builds a program from a copy, so that its crates aren't built next to the source."""
    for file in (source, source.parent / "package.toml", source.parent / "package.lock"):
        shutil.copy(file, work)
    subprocess.run([NOZOMI, "build", work / source.name, "-o", work / source.parent.name], check=True)


def build_all(folder, names, work):
    """Builds each program of a folder in every language it is there in, as they are built for
    `benches`: `{"simple.rs": "…/simple.rs.out"}`."""
    built = {}
    for name in names:
        for language in ("nz", "rs", "go"):
            source, program = folder / f"{name}.{language}", str(work / f"{name}.{language}.out")
            if source.exists():
                built[source.name] = program
                subprocess.run(
                    {
                        "nz": [NOZOMI, "build", source, "-o", program],
                        "rs": ["rustc", "--edition=2021", "-Copt-level=3", "-Cpanic=abort", source, "-o", program],
                        "go": ["go", "build", "-o", program, source],
                    }[language],
                    check=True,
                )
    return built


def lines(path):
    """The lines of a program, without empty ones and comments."""
    text = path.read_text()
    if path.suffix == ".py":
        text = text.split('"""', 2)[2]
    comment = "#" if path.suffix == ".py" else "//"
    return sum(1 for line in text.splitlines() if line.strip() and not line.strip().startswith(comment))


def run(command, work, env):
    """The milliseconds a program takes, the most memory it uses, in MB, and what it prints."""
    start = time.perf_counter()
    quiet = subprocess.DEVNULL
    child = subprocess.Popen(command, stdin=quiet, stdout=subprocess.PIPE, stderr=quiet, env=env, cwd=work)
    printed = child.stdout.read()
    _, status, used = os.wait4(child.pid, 0)
    took = (time.perf_counter() - start) * 1000
    child.returncode = os.waitstatus_to_exitcode(status)
    # 1 is what tools like `grep` say if they find nothing.
    assert child.returncode == 0 or child.returncode == 1 and not printed, command
    return took, used.ru_maxrss / (2**20 if sys.platform == "darwin" else 2**10), printed


def race(tools, work, env, as_same=lambda printed: printed, seldom={}):
    """Every tool has to print the same, after `as_same`. Then they take turns. `seldom` has
    those that are far behind, and how often to run them."""
    first = {tool: run(command, work, env) for tool, command in tools.items()}
    printed = [as_same(result[2]) for result in first.values()]
    assert all(one == printed[0] for one in printed), f"not the same: {list(tools.values())[0]}"
    rounds = int(SECONDS * 1000 / sum(first[tool][0] for tool in tools if tool not in seldom))
    times = {tool: [] for tool in tools}

    # There and back, so that a busy moment hurts all of them.
    for turn in range(min(max(rounds, FEWEST), MOST)):
        for tool in list(tools)[:: -1 if turn % 2 else 1]:
            if turn < seldom.get(tool, MOST):
                times[tool].append(run(tools[tool], work, env)[0])

    # Those that run no more often than that.
    for tool in tools:
        times[tool] = times[tool] or [first[tool][0]]

    return times, {tool: result[1] for tool, result in first.items()}, first


# How one gets from the source to what the program prints: what the table says, which source it
# reads, the command that compiles it, and the one that runs it. The flags are those of `nozomi build`.
OPTIMIZED, QUICK = ["rustc", "--edition=2024", "-Copt-level=3"], ["rustc", "--edition=2024"]
WAYS = [
    ("`nozomi run`", "nz", None, [NOZOMI, "run", "{source}"]),
    ("`nozomi build`, then run", "nz", [NOZOMI, "build", "{source}", "-o", "{program}"], ["{program}"]),
    ("`rustc -Copt-level=3`, then run", "rs", [*OPTIMIZED, "{source}", "-o", "{program}"], ["{program}"]),
    ("`rustc` without optimization, then run", "rs", [*QUICK, "{source}", "-o", "{program}"], ["{program}"]),
    ("Python", "py", None, [sys.executable, "{source}"]),
]
SMALL_FILE, LARGE_FILE = 1_000, 100_000


def from_source(name, sources, changes, text, options, work, env, rounds=5):
    """The rows of a table: how long it takes from a change of one line to the result, for a file
    of `SMALL_FILE` lines and one of `LARGE_FILE`. `sources`, `options` and `changes` have an entry
    for each ending. A change is a number and what stands before it. It grows in each round, so
    that no compiler can use what it kept. A new file can take longer to start for the first time, so
    that has a column of its own, and both sums have it."""
    folder = work / "from_source"
    folder.mkdir(exist_ok=True)
    files = []
    for lines in (SMALL_FILE, LARGE_FILE):
        with open(text, "rb") as whole, open(folder / f"{lines}.txt", "wb") as part:
            part.writelines(line for line, _ in zip(whole, range(lines)))
        files.append(f"{lines}.txt")

    compiled, ran = {way[0]: [] for way in WAYS}, {way[0]: ([], []) for way in WAYS}
    first = {way[0]: [] for way in WAYS}
    # The first round only warms up, so its numbers go away.
    for turn in range(rounds + 1):
        printed = {}
        for i, (way, ending, compile, start) in enumerate(WAYS):
            source, program = folder / f"{name}_{i}.{ending}", folder / f"{name}_{i}"
            code = sources[ending].read_text()
            if ending in changes:
                before, number = changes[ending]
                assert f"{before}{number}" in code, f"no {before}{number} in {sources[ending]}"
                code = code.replace(f"{before}{number}", f"{before}{number + turn}", 1)
            source.write_text(code)
            fill = lambda command: [part.format(source=source, program=program) for part in command]
            if compile:
                compiled[way].append(run(fill(compile), folder, env)[0])
                first[way].append(run([*fill(start), *options.get(ending, []), files[0]], folder, env)[0])
            for file, times in zip(files, ran[way]):
                # A large file takes the interpreter long, and its first run says enough.
                if way == "`nozomi run`" and file == files[1] and turn > 0:
                    continue
                took, _, printed[way, file] = run([*fill(start), *options.get(ending, []), file], folder, env)
                times.append(took)
        for file in files:
            # Python has no changed line, so it only agrees in the first round.
            same = {printed[way[0], file] for way in WAYS if (way[0], file) in printed and (turn == 0 or way[1] != "py")}
            assert len(same) == 1, f"{name} prints different things for {file}"

    rows = []
    for way, *_ in WAYS:
        keep = lambda times: statistics.median(times[1:] or times)
        compile = keep(compiled[way]) if compiled[way] else None
        runs = [keep(times) for times in ran[way]]
        # How much longer the first start took than the next one with the same file.
        check = max(keep(first[way]) - runs[0], 0) if compile else 0
        before = [short(compile), short(check)] if compile else ["-", "-"]
        cells = [cell for took in runs for cell in (short(took), short((compile or 0) + check + took))]
        rows.append([f"`{name}`: {way}", *before, *cells])
    return rows


FROM_SOURCE = ["Compile", "First start", *(cell for lines in (SMALL_FILE, LARGE_FILE) for cell in (f"Run, {lines:,} lines", "Together"))]


def short(took):
    return f"{took:.1f} ms" if took < 100 else f"{took:.0f} ms" if took < 10_000 else f"{took / 1000:.0f} s"


def verdict(ours, theirs):
    """Medians, and only a difference that is larger than the noise of both."""
    ratio = statistics.median(ours) / statistics.median(theirs)
    noise = max(SMALL, *(statistics.median(times) / min(times) - 1 for times in (ours, theirs)))

    if max(ratio, 1 / ratio) <= 1 + noise:
        return "no clear difference"

    return f"{ratio:.2f}x slower" if ratio > 1 else f"{1 / ratio:.2f}x faster"


def head(names, words=1):
    """The first lines of a table. After the first few columns there are numbers."""
    return f"| {' | '.join(names)} |\n|" + " --- |" * words + " ---: |" * (len(names) - words)


def line(cells):
    return "| " + " | ".join(cells) + " |"


def ms(times):
    return f"{statistics.median(times):.1f} ms"


def said(*command):
    """The first line that a command prints, or nothing if it fails."""
    done = subprocess.run(command, capture_output=True, text=True, stdin=subprocess.DEVNULL)
    return done.stdout.strip().partition("\n")[0] if done.returncode == 0 else ""


def version(tool):
    """What a tool says about itself. Some of macOS have no `--version`."""
    name = pathlib.Path(tool).name
    system = f"macOS {platform.mac_ver()[0]}" if sys.platform == "darwin" else platform.system()
    first = said(tool, "--version") or f"of {system}"
    return first if name in first or not (first[0].isdigit() or first.startswith("of ")) else f"{name} {first}"


def computer():
    chip = said("sysctl", "-n", "machdep.cpu.brand_string") if sys.platform == "darwin" else platform.machine()
    return f"{chip}, {CORES} cores, {platform.system()} {platform.release()}"


def save(path, results):
    path.write_text(json.dumps(results, indent=2, ensure_ascii=False) + "\n")
