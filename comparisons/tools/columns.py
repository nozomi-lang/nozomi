"""Prints columns of a file, as `cut` does, or with `--total 5` adds up column 5 for each
name in the other one, as people do with `awk`."""

import argparse
import sys


# How much of the file it reads at a time.
PART = 1 << 17


def lines_of(file):
    while text := file.read(PART) + file.readline():
        yield from text.removesuffix("\n").split("\n")


def number(text):
    """What isn't a number counts as 0."""
    try:
        return float(text)
    except ValueError:
        return 0.0


def print_columns(lines, separator, wanted):
    """A line without a separator is printed as it is."""
    for line in lines:
        fields = line.split(separator)
        if len(fields) > 1:
            line = separator.join([fields[i - 1] for i in wanted if i <= len(fields)])
        sys.stdout.write(line + "\n")


def print_totals(lines, separator, names, amounts):
    totals = {}
    for line in lines:
        fields = line.split(separator)
        name = fields[names - 1] if names <= len(fields) else ""
        amount = number(fields[amounts - 1]) if amounts <= len(fields) else 0.0
        totals[name] = totals.get(name, 0.0) + amount
    for name, total in totals.items():
        print(f"{name}{separator}{total:.2f}")


parser = argparse.ArgumentParser()
parser.add_argument("--separator", default=",")
parser.add_argument("--total", type=int, default=0)
parser.add_argument("columns")
parser.add_argument("path")
args = parser.parse_args()
wanted = sorted({int(column) for column in args.columns.split(",")})
sys.stdout.reconfigure(encoding="utf-8", newline="\n")
with open(args.path, encoding="utf-8", newline="\n") as file:
    lines = lines_of(file)
    if args.total:
        print_totals(lines, args.separator, wanted[0], args.total)
    else:
        print_columns(lines, args.separator, wanted)
