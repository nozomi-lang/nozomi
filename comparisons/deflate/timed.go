// The same as timed.nz, with the gzip that Go comes with.
package main

import (
	"bytes"
	"compress/gzip"
	"fmt"
	"hash/crc32"
	"os"
	"strconv"
	"time"
)

func decompress(input []byte) ([]byte, error) {
	reader, err := gzip.NewReader(bytes.NewReader(input))
	if err != nil {
		return nil, err
	}
	var out bytes.Buffer
	_, err = out.ReadFrom(reader)
	return out.Bytes(), err
}

func main() {
	input, err := os.ReadFile(os.Args[1])
	if err != nil {
		panic(err)
	}
	rounds, _ := strconv.Atoi(os.Args[2])
	var times []time.Duration
	var result string
	for range rounds {
		start := time.Now()
		out, err := decompress(input)
		if err != nil {
			panic(err)
		}
		times = append(times, time.Since(start))
		result = fmt.Sprintln(len(out), crc32.ChecksumIEEE(out))
	}
	fmt.Print(result)
	for _, took := range times {
		fmt.Println(took.Nanoseconds())
	}
}
