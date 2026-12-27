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

func compress(input []byte, level int) ([]byte, error) {
	var out bytes.Buffer
	writer, err := gzip.NewWriterLevel(&out, level)
	if err != nil {
		return nil, err
	}
	if _, err = writer.Write(input); err != nil {
		return nil, err
	}
	err = writer.Close()
	return out.Bytes(), err
}

func main() {
	input, err := os.ReadFile(os.Args[1])
	if err != nil {
		panic(err)
	}
	rounds, _ := strconv.Atoi(os.Args[2])
	level, _ := strconv.Atoi(os.Args[3])
	var times []time.Duration
	var out []byte
	for range rounds {
		start := time.Now()
		if level > 0 {
			out, err = compress(input, level)
		} else {
			out, err = decompress(input)
		}
		if err != nil {
			panic(err)
		}
		times = append(times, time.Since(start))
	}
	if level > 0 {
		if err := os.WriteFile(os.Args[4], out, 0o644); err != nil {
			panic(err)
		}
	}
	fmt.Println(len(out), crc32.ChecksumIEEE(out))
	for _, took := range times {
		fmt.Println(took.Nanoseconds())
	}
}
