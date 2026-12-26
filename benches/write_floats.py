half = 500_000
numbers = []
random = 157
for i in range(half * 2):
    random = (random * 6364136223846793005 + 1442695040888963407) & 0xFFFFFFFFFFFFFFFF
    if i < half:
        size = (10_000_001 + (random >> 20) % 1_790_000_000) / 10_000_000.0
    else:
        size = (35_184_372_088_833 + (random >> 11) % 8_972_000_000_000_000) / 35_184_372_088_832.0
    numbers.append(-size if i % 2 == 0 else size)

print("".join([f"{number!r}\n" for number in numbers]))
