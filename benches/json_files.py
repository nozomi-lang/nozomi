import json
import sys


class Sum:
    def __init__(self):
        self.values = self.numbers = self.bytes = 0

    def value(self, value):
        self.values += 1

        if isinstance(value, dict):
            for name, field in value.items():
                self.bytes += sum(name.encode())
                self.value(field)
        elif isinstance(value, list):
            for item in value:
                self.value(item)
        elif isinstance(value, str):
            self.bytes += sum(value.encode())
        elif isinstance(value, bool):
            self.bytes += value
        elif value is not None:
            self.numbers += whole(float(value))


def whole(n):
    return int(n * 9007199254740992.0 if abs(n) < 512.0 else n)


def show(value):
    all = Sum()
    all.value(value)
    print(all.values, (all.numbers + 2**63) % 2**64 - 2**63, all.bytes)


path, rounds = sys.argv[1:]

with open(path, encoding="utf-8") as file:
    text = file.read()

for _ in range(int(rounds)):
    value = json.loads(text)
    written = json.dumps(value, ensure_ascii=False, separators=(",", ":"))

show(value)
show(json.loads(written))
