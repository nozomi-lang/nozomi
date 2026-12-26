import pathlib
import sys


def adler32(data):
    s1, s2 = 1, 0
    for start in range(0, len(data), 5552):
        for b in data[start : start + 5552]:
            s1 += b
            s2 += s1
        s1 %= 65521
        s2 %= 65521
    return s2 << 16 | s1


def poly_hash(data):
    h1, h2 = 17, 31
    for _ in range(3):
        for x in data:
            h1 = (h1 * 131 + x + 1) % 2147483647
            h2 = (h2 * 257 + h1 + x) % 2147483647
    return h1 ^ h2 << 32


def compress(data):
    out = bytearray()
    size = len(data)
    i = 0
    while i < size:
        b = data[i]
        run = 1
        while i + run < size and run < 130 and data[i + run] == b:
            run += 1
        if run >= 4:
            out.append(128 + run - 3)
            out.append(b)
            i += run
            continue
        start = i
        while i < size and i - start < 127:
            if i + 3 < size and data[i] == data[i + 1] == data[i + 2] == data[i + 3]:
                break
            i += 1
        out.append(i - start - 1)
        out += data[start:i]
    return out


data = pathlib.Path(sys.argv[1]).read_bytes()
compressed = compress(data)
print(f"{len(data)} {adler32(data):08x} {poly_hash(data):016x} {len(compressed)} {adler32(compressed):08x}")
