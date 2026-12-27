#!/usr/bin/env python3
"""Makes the input of the One Billion Row Challenge, the same rows each time.

    python3 comparisons/billion_rows/measurements.py measurements.txt 10000000

The generator of the contest needs Java, and makes other rows each time. This does
what it does: it takes a station out of its list, and a temperature around the mean of
that station. The list is read from the contest's own file, at a fixed version. A
million rows are 13.8 MB."""

import concurrent.futures, pathlib, random, re, sys, urllib.request

VERSION = "db064194be375edc02d6dbcd21268ad40f7e2869"
LIST = f"https://raw.githubusercontent.com/gunnarmorling/1brc/{VERSION}/src/main/java/dev/morling/onebrc/CreateMeasurements.java"
PIECE = 500_000


def stations():
    with urllib.request.urlopen(LIST) as answer:
        text = answer.read().decode()
    found = re.findall(r'new WeatherStation\("([^"]+)", (-?[0-9.]+)\)', text)
    assert len(found) == 413, "another list of stations"
    return [(name, float(mean)) for name, mean in found]


def rows(names, piece, count):
    pick = random.Random(piece)
    chosen = pick.choices(names, k=count)
    return "".join(f"{name};{pick.gauss(mean, 10):.1f}\n".replace(";-0.0", ";0.0") for name, mean in chosen).encode()


def write(path, count):
    names = stations()
    pieces = [(at, min(PIECE, count - at)) for at in range(0, count, PIECE)]
    with concurrent.futures.ProcessPoolExecutor() as pool, open(path, "wb") as file:
        # A few at a time, so that they never all wait in memory.
        for first in range(0, len(pieces), 32):
            group = pieces[first : first + 32]
            for part in pool.map(rows, [names] * len(group), *zip(*group)):
                file.write(part)


if __name__ == "__main__":
    write(pathlib.Path(sys.argv[1]), int(sys.argv[2]))
