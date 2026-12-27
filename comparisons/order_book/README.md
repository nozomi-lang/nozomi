# An Order Book

An exchange keeps the orders of those who want to buy and of those who want to sell, until two of
them agree on a price. This program does that for one product. It is written in plain Nozomi,
without a library, and has no `unsafe`.

```sh
nozomi build comparisons/order_book/src/generate.nz -o generate
nozomi build comparisons/order_book/src/main.nz -o book
./generate day.bin --count 10000000
./book day.bin
./book day.bin --trades > trades.txt
```

It knows limit orders, market orders, cancelling and changing. The best price trades first, and
at the same price the oldest order. An order that only gets smaller keeps its place, and any other
change sends it to the end. What a market order can't get at once is gone.

- **[book.nz](src/book.nz)** has the book and its rules. All orders are in one `Pool`, and those with
  the same price are linked by their ids, so an order can leave from anywhere in the queue. The
  places of orders that are gone are used again.
- **[prices.nz](src/prices.nz)** finds the best price. Each of the 262,144 prices has a bit, and two
  smaller layers above say where a bit is set. So it takes three steps, however far away the next
  price is.
- **[market.nz](src/market.nz)** makes up the messages, always the same ones for a seed.
- **[times.nz](src/times.nz)** measures.
- **[tests.nz](src/tests.nz)** has the rules. The last test compares the book with
  [one that is as simple as possible](src/simple.nz), which looks through all orders each time.

Of the 10 million messages, 48 % are new limit orders, 47 % cancel one, 5 % change one, and
0.5 % are market orders. More than half can't be cancels, since each cancelled order had to
come first. About 1 message in 15 trades.

## The Race

```sh
cargo build --release
python3 comparisons/order_book/race.py
```

The [Rust](main.rs) and the [C++](main.cpp) program have the same structure, and use only what their
languages come with. Rust has no `unsafe` either. The script checks that all three make
the same trades: one by one for ten small files, and with a checksum over every trade for the
large one.

|  | Nozomi | Rust | C++ |
| --- | ---: | ---: | ---: |
| million messages in a second | 81 | 92 | 93 |
| a message | 12.3 ns | 10.8 ns | 10.7 ns |
| Nozomi against it |  | 1.14x slower | 1.15x slower |

Each message, on average over 50 days:

|  | mean | median | p99 | p99.9 | p99.99 | slowest |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Nozomi | 27 ns | 26 ns | 64 ns | 90 ns | 117 ns | 194 ns |
| Rust | 22 ns | 22 ns | 32 ns | 58 ns | 83 ns | 114 ns |
| C++ | 17 ns | 17 ns | 33 ns | 57 ns | 79 ns | 114 ns |

Only the clock, on average:

|  | mean | median | p99 | p99.9 | p99.99 | slowest |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Nozomi | 20 ns | 20 ns | 27 ns | 29 ns | 32 ns | 89 ns |
| Rust | 20 ns | 20 ns | 27 ns | 29 ns | 31 ns | 71 ns |
| C++ | 14 ns | 14 ns | 21 ns | 23 ns | 25 ns | 46 ns |

Each message, once:

|  | mean | median | p99 | p99.9 | p99.99 | slowest |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Nozomi | 29 ns | 41 ns | 83 ns | 125 ns | 167 ns | 32,709 ns |
| Rust | 27 ns | 41 ns | 42 ns | 84 ns | 166 ns | 20,792 ns |
| C++ | 20 ns | 0 ns | 42 ns | 84 ns | 125 ns | 21,417 ns |

64 messages at once:

|  | mean | median | p99 | p99.9 | p99.99 | slowest |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Nozomi | 778 ns | 750 ns | 1,083 ns | 1,250 ns | 5,666 ns | 11,875 ns |
| Rust | 678 ns | 667 ns | 917 ns | 1,042 ns | 4,166 ns | 21,625 ns |
| C++ | 679 ns | 667 ns | 875 ns | 1,000 ns | 4,833 ns | 19,084 ns |

These are medians of 7 turns, on an Apple M4 Max with macOS 27.2.1, rustc 1.100.1 and Apple's clang
21, while nothing else was measured.

| Lines | Nozomi | Rust | C++ |
| --- | ---: | ---: | ---: |
| the book and measuring it | 330 | 437 | 365 |

These are without empty lines and comments. The Nozomi program also has making up the messages, the
simple book and the tests, which aren't counted here.

## What These Numbers Mean

A message takes about 12 nanoseconds, and that is less than the clock of this computer can see.

- **How fine it is.** The clock counts in steps of 41.7 ns (`sysctl hw.tbfrequency` says 24 million in a
  second). So a single reading is 0, 41 or 42, 83 and so on, and says little about one message.
- **What it costs.** One look takes about 20 ns in Nozomi and Rust, and 14 in C++. All times but
  those of the first table have one look in them.

That is why there are several tables:

- **The first** has a whole day without looking at the clock in between. It says how many messages go
  through in a second.
- **"On average over 50 days"** repeats the first million messages 50 times. On each day a message
  begins somewhere else in a step of the clock, so its average is much finer than one step. So this
  is the table for the slow messages: those that trade with many orders, or that need memory which
  isn't in the cache. The slowest day of each message doesn't count.
- **"Only the clock"** does the same with no message at all, and shows what is left of the clock. Its
  p99.9 is 9 ns above its median, so differences of a few nanoseconds say nothing here.
- **"Once"** has the 10 million single readings. Its median says nothing but the step of the clock. It is
  there for the slowest ones, which are far longer than a step. Those are the interruptions
  by the system, which the averages leave out.
- **"64 messages at once"** is long enough for the clock, and has the interruptions too, but one slow
  message hides among 63 others.

## No Memory for a Message

Once the book has seen a day, it doesn't ask for memory again. The script proves this with
[a counter](counted) around the memory of each program: it is the same number of requests for 2 days
as for 50. [A test of the compiler](../../crates/nozomi/tests/comparisons.rs) checks it too.

The book grows with the orders that wait at the same time. It also has 4 bytes for each number
that an order can have, so a real exchange would start again from 0 now and then.

## Where Nozomi Loses

Nozomi needs about 1.5 ns more for a message on average, and its p99.9 is 90 ns, against 58 ns in Rust
and 57 in C++. Most messages are 1 to 3 ns behind. Those that trade are further behind, by
13 ns with one trade and more with each further one, and changes that move an order by 8 ns. This is
the average of each kind in the first million messages, with one look at the clock. The script
doesn't print this table:

|  | messages | Nozomi | Rust |
| --- | ---: | ---: | ---: |
| cancel | 459,924 | 23.7 ns | 22.6 ns |
| limit order, no trade | 425,984 | 27.2 ns | 23.9 ns |
| limit order, 1 trade | 19,715 | 36.6 ns | 23.5 ns |
| limit order, 2 trades | 25,011 | 44.5 ns | 25.9 ns |
| limit order, 3 trades | 10,716 | 60.8 ns | 32.8 ns |
| limit order, 4 or more | 3,441 | 82.1 ns | 49.9 ns |
| change that moves an order | 24,761 | 33.8 ns | 25.6 ns |

- **The function that hears of each trade** is called through a pointer in the Rust that Nozomi makes.
  If we change that Rust by hand so that the compiler knows the function, the gap at trades is gone.
  That can't be all of it, since the Rust program stays fast with such a pointer. We don't
  know the rest yet.
- **The three layers of the prices** are a `Vector` of `Vector`s, because Nozomi has no lists of a
  fixed size. With the same in Rust, a message takes 0.6 ns more there.
- **Checks.** Nozomi stops if a number overflows or a place isn't in a list. Rust checks only the
  places here, and C++ neither.

## What It Can't Do

There is one product and one thread, and the messages come from a file, not from a network. There
are no orders that hide their size, wait for a price, or have to be filled completely. Prices
are whole numbers below 262,144, which is enough for 2,621.43 in cents.

`race.py --delete` removes all that it made, which is 170 MB.
