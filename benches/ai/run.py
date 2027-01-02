#!/usr/bin/env python3
"""How well does an AI write Nozomi, compared with languages it knows?

    benches/ai/run.py haiku                 30 tasks in 4 languages
    benches/ai/run.py haiku nozomi          one language
    benches/ai/run.py haiku nozomi rpn csv  some of the tasks
    benches/ai/run.py haiku --runs=3        everything three times: one run says little
    benches/ai/run.py haiku nozomi --guide=old.md
                                            with another text than `nozomi guide`
    benches/ai/run.py --replay              the saved first answers, without a model

The model gets a task and one example. When its program doesn't compile or
prints the wrong thing, it sees why and tries again, up to four times. For
Nozomi it also gets `nozomi guide`, because it has never seen the language.

Needs `claude` (logged in), `rustc`, `go`, `python3` and `target/release/nozomi`.
Every answer is kept in `target/ai`, and a second run only asks for what isn't
there yet. The folder also names the guide and the commit, so a changed compiler
or guide never reuses an old answer.

`written` is what the model writes for a task, with its thoughts and every try.
`read` is what it reads: for Nozomi, that is mostly the guide.

`--replay` reads the first answers in `benches/ai/answers` and prints how many
pass as written, how many after `nozomi fix`, and the errors left that have no
edit, by message. It asks no model.
"""

import collections, concurrent.futures, hashlib, json, os, pathlib, re, subprocess, sys

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parent.parent
WORK = ROOT / "target/ai"
ANSWERS = HERE / "answers"
NOZOMI = os.environ.get("NOZOMI", str(ROOT / "target/release/nozomi"))
ATTEMPTS = 4
SECONDS = 10

# The file, how to compile it, and how to run it.
LANGUAGES = {
    "nozomi": ("main.nz", [NOZOMI, "build", "main.nz", "-o", "program"], ["./program"]),
    "rust": ("main.rs", ["rustc", "--edition=2024", "-O", "main.rs", "-o", "program"], ["./program"]),
    "go": ("main.go", ["go", "build", "-o", "program", "main.go"], ["./program"]),
    "python": ("main.py", ["python3", "-m", "py_compile", "main.py"], ["python3", "main.py"]),
}

SYSTEM = """You write programs in {language}. Answer with one code block that has the whole program, and nothing else."""

ASK = """{task}

The program reads its input from standard input and prints to standard output. Use only the standard library.

For the input
```
{given}
```
it prints
```
{wanted}
```"""

AGAIN = """{ask}

This was your last try:
```
{program}
```
{problem}

Write the whole program again, without the mistake."""


def read_task(name):
    text, *cases = (HERE / f"tasks/{name}.txt").read_text().split("\n--- in\n")
    return text, [case.removesuffix("\n").split("\n--- out\n") for case in cases]


def commit():
    out = subprocess.run(["git", "-C", str(ROOT), "rev-parse", "--short", "HEAD"], capture_output=True, text=True)
    return out.stdout.strip() or "nocommit"


def short_hash(text):
    return hashlib.sha256(text.encode()).hexdigest()[:8]


def label(language, guide):
    """The folder of a language's answers, apart by guide and by commit."""
    return f"{language}-{short_hash(guide)}-{commit()}"


def ask_model(model, language, prompt, guide):
    system = SYSTEM.format(language=language.capitalize())
    if language == "nozomi":
        system += "\n\n" + guide
    command = ["claude", "-p", "--model", model, "--system-prompt", system, "--tools", "", "--setting-sources", ""]
    command += ["--strict-mcp-config", "--disable-slash-commands", "--no-session-persistence"]
    command += ["--output-format", "json"]
    empty = WORK / "empty"
    empty.mkdir(parents=True, exist_ok=True)
    out = subprocess.run(command, input=prompt, capture_output=True, text=True, cwd=empty, timeout=900)
    answer = json.loads(out.stdout)
    if answer.get("is_error"):
        raise RuntimeError(answer.get("result"))
    usage = answer["usage"]
    read = sum(usage.get(k, 0) for k in ("input_tokens", "cache_creation_input_tokens", "cache_read_input_tokens"))
    return answer["result"], usage["output_tokens"], read, answer["total_cost_usd"]


def code_in(answer):
    blocks = re.findall(r"```[^\n]*\n(.*?)\n?```", answer, re.DOTALL)
    return max(blocks, key=len, default=answer) + "\n"


def shortened(text, most=3000):
    return text if len(text) <= most else text[:most] + "\n…"


def sandboxed(folder, command):
    """The program can't use the network, or write outside its folder."""
    if sys.platform != "darwin":
        return command
    rules = f'(version 1)(allow default)(deny network*)(deny file-write*)(allow file-write* (subpath "{folder}"))'
    return ["sandbox-exec", "-p", rules + '(allow file-write* (literal "/dev/null"))', *command]


def problem_with(language, folder, program, cases):
    """What is wrong with a program, and in which way, or nothing."""
    name, build, run = LANGUAGES[language]
    (folder / name).write_text(program)
    built = subprocess.run(build, cwd=folder, capture_output=True, text=True)
    if built.returncode != 0:
        return "compile", "It doesn't compile:\n```\n" + shortened(built.stderr + built.stdout) + "\n```"
    for given, wanted in cases:
        case = f"For the input\n```\n{shortened(given, 1000)}\n```\n"
        try:
            ran = subprocess.run(
                sandboxed(folder, run), input=given + "\n", cwd=folder, capture_output=True, text=True, timeout=SECONDS
            )
        except subprocess.TimeoutExpired:
            return "slow", case + f"it takes longer than {SECONDS} seconds."
        except UnicodeDecodeError:
            return "wrong", case + "it prints something that isn't UTF-8."
        if ran.returncode != 0:
            return "crash", case + "it stops with\n```\n" + shortened(ran.stderr) + "\n```"
        if ran.stdout.rstrip("\n") != wanted.rstrip("\n"):
            should = f"but it should print\n```\n{shortened(wanted, 1000)}\n```"
            return "wrong", case + f"it prints\n```\n{shortened(ran.stdout, 1000)}\n```\n" + should
    return None


def after_fix(program, folder, cases):
    """Does the program pass once `nozomi fix` has made its edits?"""
    folder.mkdir(parents=True, exist_ok=True)
    (folder / "main.nz").write_text(program)
    subprocess.run([NOZOMI, "fix", "--allow-dirty", "main.nz"], cwd=folder, capture_output=True, text=True)
    return problem_with("nozomi", folder, (folder / "main.nz").read_text(), cases) is None


def errors_without_edit(folder):
    """The messages of the errors left that no fix edits away."""
    out = subprocess.run([NOZOMI, "check", "--json", "main.nz"], cwd=folder, capture_output=True, text=True)
    found = [json.loads(line) for line in out.stdout.splitlines() if line.strip().startswith("{")]
    return [e["message"] for e in found if e.get("level") == "error" and not e.get("fix")]


def solve(model, language, name, run, guide, label):
    folder = WORK / model / label / name / f"run{run}"
    kept = folder / "result.json"
    if kept.exists():
        return json.loads(kept.read_text())
    folder.mkdir(parents=True, exist_ok=True)
    task, cases = read_task(name)
    ask = prompt = ASK.format(task=task, given=cases[0][0], wanted=cases[0][1])
    result = {"language": language, "task": name, "solved": False, "problems": []}
    result |= {"written": 0, "read": 0, "dollars": 0, "characters": 0}
    for attempt in range(1, ATTEMPTS + 1):
        answer, written, read, dollars = ask_model(model, language, prompt, guide)
        result["written"] += written
        result["read"] += read
        result["dollars"] += dollars
        program = code_in(answer)
        (folder / f"try{attempt}.txt").write_text(program)
        problem = problem_with(language, folder, program, cases)
        if attempt == 1 and language == "nozomi":
            result["fixed"] = after_fix(program, folder / "fixed", cases)
        if problem is None:
            result["solved"] = True
            result["characters"] = len(program)
            break
        kind, text = problem
        result["problems"].append(kind)
        (folder / f"problem{attempt}.txt").write_text(text)
        prompt = AGAIN.format(ask=ask, program=program, problem=text)
    kept.write_text(json.dumps(result))
    return result


def report(results, guide):
    print(f"guide {short_hash(guide) if guide else '-'}, commit {commit()}")
    print(f"{'':10}{'first try':>10}{'after `fix`':>12}{'solved':>8}{'tries':>7}{'written':>9}{'read':>8}{'length':>8}{'dollars':>9}   what went wrong")
    for language in LANGUAGES:
        rows = [r for r in results if r["language"] == language]
        if not rows:
            continue
        count = len(rows)
        solved = sum(r["solved"] for r in rows)
        first = sum(not r["problems"] for r in rows)
        known_fixed = [r["fixed"] for r in rows if "fixed" in r]
        tries = sum(len(r["problems"]) + r["solved"] for r in rows) / count
        written, read = (sum(r[key] for r in rows) / count for key in ("written", "read"))
        length = sum(r["characters"] for r in rows) / max(solved, 1)
        dollars = sum(r["dollars"] for r in rows)
        kinds = collections.Counter(p for r in rows for p in r["problems"])
        wrong = ", ".join(f"{n} {kind}" for kind, n in kinds.most_common())
        ratio = lambda n: f"{n}/{count}"
        after = ratio(sum(known_fixed)) if len(known_fixed) == count else ""
        print(f"{language:10}{ratio(first):>10}{after:>12}{ratio(solved):>8}{tries:7.2f}{written:9.0f}{read:8.0f}{length:8.0f}{dollars:9.2f}   {wrong}")
    left = sorted((r["language"], r["task"]) for r in results if not r["solved"])
    for language, task in left:
        print(f"not solved: {task} in {language}")


def replay(names):
    """Runs the saved first answers with this compiler, asking no model."""
    def one(name):
        program = (ANSWERS / f"{name}.nz").read_text()
        folder = WORK / "replay" / name
        folder.mkdir(parents=True, exist_ok=True)
        _, cases = read_task(name)
        as_written = problem_with("nozomi", folder, program, cases) is None
        fixed = after_fix(program, folder / "fixed", cases)
        left = errors_without_edit(folder / "fixed")
        return name, as_written, fixed, left

    print(f"commit {commit()}")
    count = len(names)
    with concurrent.futures.ThreadPoolExecutor(16) as pool:
        rows = list(pool.map(one, names))
    written = sum(as_written for _, as_written, _, _ in rows)
    fixed = sum(fixed for _, _, fixed, _ in rows)
    print(f"answers as written: {written}/{count}")
    print(f"after `fix`:        {fixed}/{count}")
    left = collections.Counter(message for _, _, _, messages in rows for message in messages)
    print("errors left without an edit:")
    for message, n in left.most_common():
        print(f"  {n:4}  {message}")


def main():
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    args = sys.argv[1:]
    options = dict((a[2:].split("=", 1) + [True])[:2] for a in args if a.startswith("--"))
    rest = [a for a in args if not a.startswith("--")]
    all_tasks = sorted(p.stem for p in (HERE / "tasks").glob("*.txt"))
    if options.get("replay"):
        tasks = [a for a in rest if a in all_tasks] or all_tasks
        found = sorted(p.stem for p in ANSWERS.glob("*.nz"))
        missing = [t for t in tasks if t not in found]
        if missing:
            sys.exit(f"no saved answer in {ANSWERS} for: {' '.join(missing)}")
        return replay(tasks)
    model, *rest = rest
    runs = int(options.get("runs", 1))
    other_guide = options.get("guide")
    languages = [a for a in rest if a in LANGUAGES] or list(LANGUAGES)
    tasks = [a for a in rest if a not in LANGUAGES] or all_tasks
    guide = ""
    if other_guide:
        guide = pathlib.Path(other_guide).read_text()
    elif "nozomi" in languages:
        guide = subprocess.run([NOZOMI, "guide"], capture_output=True, text=True, check=True).stdout
    results = []
    with concurrent.futures.ThreadPoolExecutor(16) as pool:
        jobs = {
            pool.submit(solve, model, l, t, run, guide, label(l, guide)): (l, t)
            for run in range(1, runs + 1)
            for t in tasks
            for l in languages
        }
        for job in concurrent.futures.as_completed(jobs):
            language, task = jobs[job]
            try:
                results.append(job.result())
            except (RuntimeError, ValueError, KeyError, subprocess.SubprocessError) as e:
                print(f"no answer for {task} in {language}: {e}", file=sys.stderr)
                continue
            r = results[-1]
            print(f"{language:8}{task:14}{'ok' if r['solved'] else 'FAILED':7}{' '.join(r['problems'])}", file=sys.stderr)
    report(results, guide)


if __name__ == "__main__":
    main()
