package main

import (
	"fmt"
	"os"
)

func adler32(bytes []byte) uint32 {
	var s1, s2 uint32 = 1, 0
	for len(bytes) > 0 {
		chunk := bytes[:min(5552, len(bytes))]
		bytes = bytes[len(chunk):]
		for _, b := range chunk {
			s1 += uint32(b)
			s2 += s1
		}
		s1 %= 65521
		s2 %= 65521
	}
	return s2<<16 | s1
}

func polyHash(bytes []byte) uint64 {
	const modulus = 2147483647
	var h1, h2 uint64 = 17, 31
	for range 3 {
		for _, b := range bytes {
			x := uint64(b)
			h1 = (h1*131 + x + 1) % modulus
			h2 = (h2*257 + h1 + x) % modulus
		}
	}
	return h1 ^ h2<<32
}

func compress(bytes []byte) []byte {
	var out []byte
	size := len(bytes)
	for i := 0; i < size; {
		b := bytes[i]
		run := 1
		for i+run < size && run < 130 && bytes[i+run] == b {
			run++
		}
		if run >= 4 {
			out = append(out, byte(128+run-3), b)
			i += run
			continue
		}
		start := i
		for i < size && i-start < 127 {
			if i+3 < size && bytes[i] == bytes[i+1] && bytes[i] == bytes[i+2] && bytes[i] == bytes[i+3] {
				break
			}
			i++
		}
		out = append(out, byte(i-start-1))
		out = append(out, bytes[start:i]...)
	}
	return out
}

func main() {
	bytes, err := os.ReadFile(os.Args[1])
	if err != nil {
		panic(err)
	}
	compressed := compress(bytes)
	fmt.Printf("%d %08x %016x %d %08x\n", len(bytes), adler32(bytes), polyHash(bytes), len(compressed), adler32(compressed))
}
