"""Prints the values at a place in a JSON file, as `jq` does: `.items[].name`."""

import argparse
import json
import re
import sys

EVERY = object()


def read_steps(place):
    if not re.fullmatch(r"\.([^.\[\]]*(\[\d*\])*\.?)*", place):
        sys.exit("a place looks like `.items[].name` or `.items[0]`")
    for name, index in re.findall(r"([^.\[\]]+)|\[(\d*)\]", place):
        yield name or (int(index) if index else EVERY)


def pick(value, steps):
    """Goes the first step, and the others from there."""
    if not steps:
        yield value
        return
    step, *left = steps
    if step is EVERY:
        for item in value.values() if isinstance(value, dict) else value:
            yield from pick(item, left)
    elif value is None:
        yield from pick(None, left)
    elif isinstance(step, str):
        yield from pick(value.get(step), left)
    else:
        yield from pick(value[step] if step < len(value) else None, left)


parser = argparse.ArgumentParser()
parser.add_argument("--raw", action="store_true")
parser.add_argument("place")
parser.add_argument("path")
args = parser.parse_args()
sys.stdout.reconfigure(encoding="utf-8")
with open(args.path, encoding="utf-8") as file:
    text = file.read()
if text:
    for value in pick(json.loads(text), list(read_steps(args.place))):
        is_raw = args.raw and isinstance(value, str)
        print(value if is_raw else json.dumps(value, indent=2, ensure_ascii=False))
