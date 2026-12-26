COUNT = 300_000
MODULUS = 1_000_000_007


def main():
    nodes = []
    labels = []
    state = 12607
    for i in range(COUNT):
        state = (state * 6364136223846793005 + 1442695040888963407) & 0xFFFFFFFFFFFFFFFF
        label = len(labels)
        labels.append(f"pkg_{(state >> 20) % 32}/mod_{(state >> 28) % 64}/sym_{i}")
        deps = []
        if i > 0:
            window = min(i, 512)
            base = i - window
            deps.append(base + (state >> 16) % window)
            if i > 2:
                deps.append(base + (state >> 29) % window)
            if i > 8 and state % 3 == 0:
                deps.append(base + (state >> 42) % window)
        nodes.append(((state >> 36) % 997 + 1, label, deps))

    costs = []
    depths = []
    total_cost = 0
    max_depth = 0
    for weight, _, deps in nodes:
        cost = weight
        depth = 1
        for dep in deps:
            at = nodes[dep][1]
            cost = (cost + costs[at]) % MODULUS
            depth = max(depth, depths[at] + 1)
        costs.append(cost)
        depths.append(depth)
        total_cost = (total_cost + cost) % MODULUS
        max_depth = max(max_depth, depth)

    label_bytes = 0
    pkg7 = 0
    for _, label, _ in nodes:
        name = labels[label]
        label_bytes += len(name)
        if name.startswith("pkg_7/"):
            pkg7 += 1
    print(len(nodes), total_cost, max_depth, label_bytes, pkg7)


main()
