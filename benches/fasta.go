package main

import (
	"bufio"
	"os"
	"strings"
)

const width = 60
const n = 1_000_000
const alu = "GGCCGGGCGCGGTGGCTCACGCCTGTAATCCCAGCACTTTGGGAGGCCGAGGCGGGCGGATCACCTGAGGTCAGGAGTTCGAGACCAGCCTGGCCAACATGGTGAAACCCCGTCTCTACTAAAAATACAAAAATTAGCCGGGCGTGGTGGCGCGCGCCTGTAATCCCAGCTACTCGGGAGGCTGAGGCAGGAGAATCGCTTGAACCCGGGAGGCGGAGGTTGCAGTGAGCCGAGATCGCGCCACTGCACTCCAGCCTGGGCGACAGAGCGAGACTCCGTCTCAAAAA"

type chance struct {
	letter byte
	chance float64
}

// A letter, and how likely it or one before it is.
type letter struct {
	letter byte
	limit  float64
}

func letters(all []chance) []letter {
	var out []letter
	limit := 0.0
	for _, one := range all {
		limit += one.chance
		out = append(out, letter{one.letter, limit})
	}
	return out
}

func random(seed *uint32) float64 {
	*seed = (*seed*3877 + 29573) % 139968
	return float64(*seed) / 139968
}

func pick(letters []letter, at float64) byte {
	for i := range letters {
		if at < letters[i].limit {
			return letters[i].letter
		}
	}
	return letters[len(letters)-1].letter
}

// Writes a text again and again.
func writeRepeated(out *bufio.Writer, text string, count int) {
	twice := strings.Repeat(text, 2)
	for at := 0; count > 0; {
		size := min(count, width)
		out.WriteString(twice[at : at+size])
		out.WriteByte('\n')
		at = (at + size) % len(text)
		count -= size
	}
}

func writeRandom(out *bufio.Writer, letters []letter, count int, seed *uint32) {
	var line [width + 1]byte
	for count > 0 {
		size := min(count, width)
		for i := range line[:size] {
			line[i] = pick(letters, random(seed))
		}
		line[size] = '\n'
		out.Write(line[:size+1])
		count -= size
	}
}

func main() {
	out := bufio.NewWriterSize(os.Stdout, 1<<16)
	defer out.Flush()
	codes := []chance{
		{'a', 0.27}, {'c', 0.12}, {'g', 0.12}, {'t', 0.27}, {'B', 0.02}, {'D', 0.02}, {'H', 0.02}, {'K', 0.02},
		{'M', 0.02}, {'N', 0.02}, {'R', 0.02}, {'S', 0.02}, {'V', 0.02}, {'W', 0.02}, {'Y', 0.02},
	}
	human := []chance{{'a', 0.302954942668}, {'c', 0.1979883004921}, {'g', 0.1975473066391}, {'t', 0.3015094502008}}
	seed := uint32(42)

	out.WriteString(">ONE Homo sapiens alu\n")
	writeRepeated(out, alu, n*2)
	out.WriteString(">TWO IUB ambiguity codes\n")
	writeRandom(out, letters(codes), n*3, &seed)
	out.WriteString(">THREE Homo sapiens frequency\n")
	writeRandom(out, letters(human), n*5, &seed)
}
