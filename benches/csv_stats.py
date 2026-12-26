import pathlib
import sys

groups = {}
lines = pathlib.Path(sys.argv[1]).read_text(encoding="utf-8").splitlines()
for line in lines[1:]:
    if not line:
        continue
    parts = line.split(",")
    if len(parts) != 6:
        continue
    units = int(parts[3])
    price = int(parts[4])
    discount = int(parts[5])
    net = units * price * (10000 - discount) // 10000
    key = f"{parts[1]},{parts[2]}"
    entry = groups.get(key)
    if entry is None:
        groups[key] = [1, units, net, net]
    else:
        entry[0] += 1
        entry[1] += units
        entry[2] += net
        if net > entry[3]:
            entry[3] = net

for key in sorted(groups):
    rows, units, net_cents, max_net = groups[key]
    print(f"{key} {rows} {units} {net_cents} {max_net}")
