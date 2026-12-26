"""Works out a sum, and shows it as text."""

from collections import namedtuple

Number = namedtuple("Number", "n")
Add = namedtuple("Add", "a b")
Times = namedtuple("Times", "a b")
Minus = namedtuple("Minus", "a")

def value(e):
    match e:
        case Number(n): return n
        case Add(a, b): return value(a) + value(b)
        case Times(a, b): return value(a) * value(b)
        case Minus(a): return -value(a)

def show(e):
    match e:
        case Number(n): return str(n)
        case Add(a, b): return f"({show(a)} + {show(b)})"
        case Times(a, b): return f"{show(a)} * {show(b)}"
        case Minus(a): return f"-{show(a)}"

expr = Times(Add(Number(2), Number(5)), Minus(Number(6)))
print(f"{show(expr)} = {value(expr)}")
