import os
import sys
from multiprocessing import Pool

SIZE = 4000
PLACES = [2.0 * i / SIZE for i in range(SIZE)]


def bits(row):
    """One row, with a bit for each point that is in the set."""
    y = PLACES[row] - 1.0
    out = bytearray()
    for start in range(0, SIZE, 8):
        byte = 0
        for place in PLACES[start : start + 8]:
            point = complex(place - 1.5, y)
            z = 0j
            byte <<= 1
            for _ in range(50):
                z = z * z + point
                if abs(z) >= 2.0:
                    break
            else:
                byte |= 1
        out.append(byte)
    return bytes(out)


def main():
    with Pool(os.cpu_count()) as pool:
        rows = pool.map(bits, range(SIZE), chunksize=8)
    out = sys.stdout.buffer
    out.write(b"P4\n%d %d\n" % (SIZE, SIZE))
    out.writelines(rows)


if __name__ == "__main__":
    main()
