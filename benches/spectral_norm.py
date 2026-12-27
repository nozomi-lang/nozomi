SIZE = 1000


def cell(row, column):
    return 1.0 / ((row + column) * (row + column + 1) // 2 + row + 1)


def times(v):
    return [sum([cell(row, column) * x for column, x in enumerate(v)]) for row in range(len(v))]


def times_turned(v):
    """The same with rows and columns the other way round."""
    return [sum([cell(column, row) * x for column, x in enumerate(v)]) for row in range(len(v))]


def times_both(v):
    return times_turned(times(v))


def main():
    u = [1.0] * SIZE
    for _ in range(10):
        v = times_both(u)
        u = times_both(v)
    uv = sum([a * b for a, b in zip(u, v)])
    vv = sum([x * x for x in v])
    print(f"{(uv / vv) ** 0.5:.9f}")


main()
