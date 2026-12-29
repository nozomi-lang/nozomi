#!/usr/bin/env python3
"""Asks a server many times, one request after the other, with this package and with `ureq` of
Rust, over HTTP and HTTPS: with a new connection for each request, and with one that is kept.

    python3 clients.py            builds all of them, and measures for about half a minute
    python3 clients.py --built    without building them again

It needs `nozomi` and `cargo`. `NOZOMI` can name another compiler. Client and server are on one
computer. Over a real network a new connection costs far more, because each message takes long.
"""

import os
import statistics
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
OUT = HERE / "target"
RUST = OUT / "clients/release"
CERTIFICATES = HERE.parent / "tests/certificates"
CLIENTS = {"Nozomi": OUT / "asker", "Rust, `ureq`": RUST / "ask"}
ROUNDS = 5


def build():
    OUT.mkdir(exist_ok=True)
    nozomi = os.environ.get("NOZOMI", "nozomi")
    subprocess.run([nozomi, "build", "-o", CLIENTS["Nozomi"]], cwd=HERE / "clients/nozomi", check=True)
    cargo = ["cargo", "build", "--release", "--locked", "--target-dir", OUT / "clients"]
    subprocess.run(cargo, cwd=HERE / "clients/rust", check=True)


def main():
    if "--built" not in sys.argv:
        build()

    server = [RUST / "server", CERTIFICATES / "good.pem", CERTIFICATES / "server.key"]
    server = subprocess.Popen(server, stdout=subprocess.PIPE, text=True)
    trust = {**os.environ, "SSL_CERT_FILE": str(CERTIFICATES / "trusted.pem")}
    print(f"Microseconds for one request, the middle one of {ROUNDS} rounds, and the fastest and slowest\n")
    print("| Client | Address | A connection for each | One that is kept |")
    print("| --- | --- | ---: | ---: |")

    try:
        for url in [server.stdout.readline().strip(), server.stdout.readline().strip()]:
            # Few new connections: the system keeps the port of each one for a while.
            ways = [["500"], ["20000", "--keep"]]
            times = {(name, way[0]): [] for name in CLIENTS for way in ways}

            for _ in range(ROUNDS):
                for name, program in CLIENTS.items():
                    for way in ways:
                        out = subprocess.run([program, url, *way], stdout=subprocess.PIPE, env=trust, check=True).stdout
                        times[name, way[0]].append(float(out))

            for name in CLIENTS:
                cells = [f"{statistics.median(t):.1f} ({min(t):.1f} to {max(t):.1f})" for t in (times[name, w[0]] for w in ways)]
                print(f"| {name} | {url.split(':')[0]} | {cells[0]} | {cells[1]} |")
    finally:
        server.kill()
        server.wait()


main()
