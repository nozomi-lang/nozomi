package main

import (
	"bytes"
	"os"
)

const width = 60

// The letter on the other strand, for every byte. All others stay as they are.
func complementsOfAll() *[256]byte {
	var out [256]byte
	for i := range out {
		out[i] = byte(i)
	}
	from, to := "ACGTUMRWSYKVHDBN", "TGCAAKYWSRMBDHVN"
	for i := range from {
		out[from[i]] = to[i]
		out[from[i]+32] = to[i]
	}
	return &out
}

func appendTurned(out, sequence []byte, complements *[256]byte) []byte {
	for len(sequence) > 0 {
		start := max(len(sequence)-width, 0)
		line := sequence[start:]
		for i := len(line) - 1; i >= 0; i-- {
			out = append(out, complements[line[i]])
		}
		out = append(out, '\n')
		sequence = sequence[:start]
	}
	return out
}

func main() {
	text, err := os.ReadFile(os.Args[1])
	if err != nil {
		panic(err)
	}
	complements := complementsOfAll()
	var out, sequence []byte
	for line := range bytes.Lines(text) {
		line = bytes.TrimSuffix(line, []byte("\n"))
		if bytes.HasPrefix(line, []byte(">")) {
			out = appendTurned(out, sequence, complements)
			sequence = sequence[:0]
			out = append(out, line...)
			out = append(out, '\n')
		} else {
			sequence = append(sequence, line...)
		}
	}
	out = appendTurned(out, sequence, complements)
	os.Stdout.Write(out)
}
