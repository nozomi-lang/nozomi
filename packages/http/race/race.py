#!/usr/bin/env python3
"""Races the server of this package against `net/http` of Go and `hyper` of Rust.

    python3 race.py            builds all of them, and races for about a minute
    python3 race.py --built    without building them again

It needs `nozomi`, `go` and `cargo`. `NOZOMI` can name another compiler. Nothing else should run
on the computer meanwhile. All of it is on one computer, so a real network is not a part of it.
"""

import json
import os
import statistics
import subprocess
import sys
import urllib.request
from pathlib import Path

HERE = Path(__file__).resolve().parent
OUT = HERE / "target"
SERVERS = {"Nozomi": OUT / "nozomi", "Go net/http": OUT / "go", "Rust hyper": OUT / "rust/release/server"}
CONNECTIONS, CLIENT_THREADS, SECONDS, ROUNDS = 64, 4, 1, 5


def build():
    OUT.mkdir(exist_ok=True)
    nozomi = os.environ.get("NOZOMI", "nozomi")
    subprocess.run([nozomi, "build", "-o", SERVERS["Nozomi"]], cwd=HERE / "nozomi", check=True)
    subprocess.run(["go", "build", "-o", SERVERS["Go net/http"], "main.go"], cwd=HERE / "go", check=True)
    subprocess.run(["cargo", "build", "--release", "--locked", "--target-dir", OUT / "rust"], cwd=HERE / "rust", check=True)


def measure(server, threads, path):
    """Answers in a second, microseconds of processor time for each in the server itself and in
    the system, and the most memory in MB."""
    process = subprocess.Popen([server, str(threads)], stdout=subprocess.PIPE, text=True)

    try:
        address = process.stdout.readline().strip()

        with urllib.request.urlopen(f"http://{address}{path}") as answer:
            body = answer.read().decode()

        expected = "hello" if path == "/hello" else {"id": 7, "name": "Ann", "tags": ["tea", "cake"]}
        assert (body if path == "/hello" else json.loads(body)) == expected, body
        load = [OUT / "rust/release/load", address, path, str(CONNECTIONS), str(CLIENT_THREADS), str(SECONDS)]
        count = int(subprocess.run(load, stdout=subprocess.PIPE, check=True).stdout)
    finally:
        process.terminate()
        _, _, used = os.wait4(process.pid, 0)
        process.returncode = 0

    # The warm-up of 0.2 seconds is in the processor time, but not in the count.
    all_answers = count * (SECONDS + 0.2) / SECONDS
    memory = used.ru_maxrss / (2**20 if sys.platform == "darwin" else 2**10)
    return count / SECONDS, used.ru_utime * 1e6 / all_answers, used.ru_stime * 1e6 / all_answers, memory


def main():
    if "--built" not in sys.argv:
        build()

    print(f"{CONNECTIONS} connections, {ROUNDS} rounds of {SECONDS} second, the middle one of each\n")
    print("| Answer | Threads | Server | Answers a second | Slowest to fastest | CPU for each | In the system | Memory |")
    print("| --- | ---: | --- | ---: | ---: | ---: | ---: | ---: |")

    for path in ["/hello", "/json"]:
        for threads in [1, 4]:
            results = {name: [] for name in SERVERS}

            for i in range(ROUNDS):
                for name in list(SERVERS)[:: 1 if i % 2 == 0 else -1]:
                    results[name].append(measure(SERVERS[name], threads, path))

            for name, all_rounds in results.items():
                speeds, own, system, memory = zip(*all_rounds)
                middle = statistics.median(speeds)
                spread = f"{min(speeds) / middle:.2f} to {max(speeds) / middle:.2f}"
                print(f"| `{path}` | {threads} | {name} | {middle:,.0f} | {spread} | "
                      f"{statistics.median(own):.1f} µs | {statistics.median(system):.1f} µs | {statistics.median(memory):.1f} MB |", flush=True)


main()
