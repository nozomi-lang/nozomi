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
