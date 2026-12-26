import pathlib
import sys

text = pathlib.Path(sys.argv[1]).read_text(encoding="utf-8")
numbers = [float(line) for line in text.splitlines()]

fingerprint = 0
for number in numbers:
    fingerprint = (fingerprint * 1_000_003 + int(number * 4503599627370496.0)) & 0xFFFFFFFFFFFFFFFF
if fingerprint >= 1 << 63:
    fingerprint -= 1 << 64
print(len(numbers), fingerprint)
