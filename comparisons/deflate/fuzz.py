#!/usr/bin/env python3
"""Changes many small compressed files at random, and checks that our program and `zlib` agree.

    cargo build --release
    python3 comparisons/deflate/fuzz.py [HOW_MANY]

Both have to refuse the same files, and make the same of the others. The files are the same each
time. What it makes is in `target/comparisons/deflate`.
"""

import collections, pathlib, random, struct, subprocess, sys, time, zlib

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
import racing

WORK = racing.ROOT / "target/comparisons/deflate"
LIMIT = 1 << 20
RAW, ZLIB, GZIP = -15, 15, 31


def content(chance):
    """Bytes of very different kinds, so that all kinds of blocks and codes come up."""
    size = int(2 ** chance.uniform(0, 14))
    letters = [chance.randrange(256) for _ in range(chance.choice([1, 2, 5, 30, 256]))]
    # Some are a lot more common than others, which makes long codes.
    weights = [chance.choice([1, 1.3, 2]) ** -i for i in range(len(letters))]
    made = bytearray(chance.choices(letters, weights, k=size))

    for _ in range(chance.choice([0, 0, 3, 40])):
        start, end = sorted(chance.randrange(len(made)) for _ in range(2))
        made += made[start : min(end, start + 3000)]

    return bytes(made)


def compress(data, bits, chance):
    strategy = chance.choice([zlib.Z_DEFAULT_STRATEGY, zlib.Z_FIXED, zlib.Z_HUFFMAN_ONLY, zlib.Z_RLE, zlib.Z_FILTERED])
    maker = zlib.compressobj(chance.randrange(10), zlib.DEFLATED, bits, chance.randint(1, 9), strategy)
    cut = chance.randrange(len(data) + 1)
    # A full flush ends a block, and puts an empty one after it.
    return maker.compress(data[:cut]) + maker.flush(chance.choice([zlib.Z_NO_FLUSH, zlib.Z_FULL_FLUSH])) + maker.compress(data[cut:]) + maker.flush()


def change(data, chance):
    data = bytearray(data)

    for _ in range(chance.choice([0, 1, 1, 1, 2, 5])):
        at = chance.randrange(len(data) + 1)
        # The start is where the codes are, so it gets more than its part.
        at = chance.choice([at, min(at, chance.randrange(80))])

        match chance.randrange(6):
            case 0:
                del data[at:]
            case 1:
                del data[at : at + chance.randint(1, 4)]
            case 2:
                data[at:at] = chance.randbytes(chance.randint(1, 4))
            case _ if at < len(data):
                data[at] ^= 1 << chance.randrange(8)

    return bytes(data)


def expected(data, bits):
    """What `zlib` says: the size and the CRC-32, or nothing if the file is wrong."""
    if bits != RAW:
        bits = GZIP if data[:2] == b"\x1f\x8b" else ZLIB
    out = b""

    while True:
        reader = zlib.decompressobj(bits)
        try:
            out += reader.decompress(data, LIMIT + 1)
        except zlib.error:
            return None
        if not reader.eof or len(out) > LIMIT:
            return None
        data = reader.unused_data
        if not data or bits == GZIP and not any(data):
            return f"{len(out)} {zlib.crc32(out)}"
        if bits != GZIP:
            return None


def main():
    how_many = int(sys.argv[1]) if len(sys.argv) > 1 else 50_000
    WORK.mkdir(parents=True, exist_ok=True)
    program, files = WORK / "fuzz", WORK / "fuzz.bin"
    subprocess.run([racing.NOZOMI, "build", HERE / "src/fuzz.nz", "-o", program], check=True)
    chance = random.Random(131)
    cases = []

    for _ in range(how_many // 20):
        bits = chance.choice([RAW, RAW, ZLIB, GZIP])
        good = compress(content(chance), bits, chance)
        if bits == GZIP and chance.random() < 0.3:
            good += compress(content(chance), bits, chance)
        cases += [(change(good, chance), bits) for _ in range(20)]

    files.write_bytes(b"".join(struct.pack("<IB", len(data), bits != RAW) + data for data, bits in cases))
    start = time.perf_counter()
    done = subprocess.run([program, files, str(LIMIT)], capture_output=True, text=True)
    took = time.perf_counter() - start
    files.unlink()
    ours = done.stdout.splitlines()
    assert done.returncode == 0, f"it stopped at file {len(ours)}: {done.stderr}"
    assert len(ours) == len(cases)

    for i, ((data, bits), one) in enumerate(zip(cases, ours)):
        theirs = expected(data, bits)
        same = one == theirs if theirs else one.isalpha()
        assert same, f"file {i} ({bits}): {one}, but zlib says {theirs}: {data.hex()}"

    kinds = collections.Counter(one if one.isalpha() else "right" for one in ours)
    print(f"{len(cases)} files in {took:.1f} s, and always the same as zlib {zlib.ZLIB_RUNTIME_VERSION}:")
    print(", ".join(f"{count} {kind}" for kind, count in kinds.most_common()))


main()
