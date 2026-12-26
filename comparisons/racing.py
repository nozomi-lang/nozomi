"""What the races in this folder share: they build a tool, make its input, let it
take turns with other tools, and print a table. Import it, there is nothing to run."""

import json, os, pathlib, platform, random, shutil, statistics, subprocess, sys, time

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


def write_log(path, lines):
    """The lines of a server's log, about 97 bytes each."""
    pick = random.Random(1)
    cities = ["Zagreb", "Zürich", "ZÜRICH", "München", "東京", "Oslo", "Porto", "Lyon"]
    services = ["gateway", "payments", "auth", "search", "billing", "orders", "cache", "mailer"]
    usual = ["INFO request served", "INFO cache hit", "INFO session renewed", "DEBUG pool has room"]
    rare = ["ERROR upstream timeout", "ERROR Connection lost", "WARN token expired", "ERROR connection refused"]

    with path.open("w") as file:
        for i in range(lines):
            chance = pick.random()
            what = "ERROR deadlock found" if chance < 0.0002 else pick.choice(rare if chance < 0.02 else usual)
            when = f"2026-12-{i // 86400 + 1:02}T{i // 3600 % 24:02}:{i // 60 % 60:02}:{i % 60:02}Z"
            service, city = pick.choice(services), pick.choice(cities) if chance > 0.9 else "Split"
            path = f"/api/v{'12'[chance < 0.05]}/items" if chance > 0.03 else "/node7/health"
            file.write(f"{when} {service} {what} city={city} path={path} req={i} took {pick.randrange(900)}ms\n")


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
