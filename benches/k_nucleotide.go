package main

import (
	"bytes"
	"cmp"
	"fmt"
	"os"
	"slices"
)

const letters = "ACTG"

// The number of a letter in `letters`: two of its bits, also of a small letter.
func number(letter byte) byte {
	return letter >> 1 & 3
}

// The letters of the sequence `THREE`, as numbers.
func sequenceOf(text []byte) []byte {
	var out []byte
	inside := false
	for line := range bytes.Lines(text) {
		line = bytes.TrimSuffix(line, []byte("\n"))
		if bytes.HasPrefix(line, []byte(">")) {
			inside = bytes.HasPrefix(line, []byte(">THREE"))
		} else if inside {
			for _, letter := range line {
				out = append(out, number(letter))
			}
		}
	}
	return out
}

// How often each part of so many letters is there. A key has two bits for each letter.
func count(sequence []byte, size int) map[uint64]uint32 {
	counts := map[uint64]uint32{}
	mask := uint64(1)<<(2*size) - 1
	var key uint64
	left := size
	for _, letter := range sequence {
		key = (key<<2 | uint64(letter)) & mask
		if left > 1 {
			left--
		} else {
			counts[key]++
		}
	}
	return counts
}

func name(key uint64, size int) string {
	out := make([]byte, size)
	for i := range out {
		out[i] = letters[key>>(2*(size-1-i))&3]
	}
	return string(out)
}

func printAll(sequence []byte, size int) {
	type row struct {
		n    uint32
		name string
	}
	var rows []row
	for key, n := range count(sequence, size) {
		rows = append(rows, row{n, name(key, size)})
	}
	slices.SortFunc(rows, func(a, b row) int {
		return cmp.Or(cmp.Compare(b.n, a.n), cmp.Compare(a.name, b.name))
	})

	total := float64(len(sequence) + 1 - size)
	for _, row := range rows {
		fmt.Printf("%s %.3f\n", row.name, 100*float64(row.n)/total)
	}
	fmt.Println()
}

func printOne(sequence []byte, part string) {
	var key uint64
	for i := range len(part) {
		key = key<<2 | uint64(number(part[i]))
	}
	fmt.Printf("%d\t%s\n", count(sequence, len(part))[key], part)
}

func main() {
	text, err := os.ReadFile(os.Args[1])
	if err != nil {
		panic(err)
	}
	sequence := sequenceOf(text)
	printAll(sequence, 1)
	printAll(sequence, 2)
	for _, part := range []string{"GGT", "GGTA", "GGTATT", "GGTATTTTAATT", "GGTATTTTAATTTATAGT"} {
		printOne(sequence, part)
	}
}
