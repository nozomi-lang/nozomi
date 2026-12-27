"""The same as timed.nz, with the gzip that Python comes with."""

import gzip, sys, time, zlib

level = int(sys.argv[3])

with open(sys.argv[1], "rb") as file:
    data = file.read()

times = []
for _ in range(int(sys.argv[2])):
    start = time.perf_counter_ns()
    out = gzip.compress(data, level, mtime=0) if level else gzip.decompress(data)
    times.append(time.perf_counter_ns() - start)

if level:
    with open(sys.argv[4], "wb") as file:
        file.write(out)

print(len(out), zlib.crc32(out))
print(*times, sep="\n")
