// Counts the lines, words and bytes of a file, as `wc` does.
package main

import (
	"bytes"
	"flag"
	"fmt"
	"io"
	"log"
	"os"
)

// How much of the file it reads at a time.
const partSize = 1 << 17

func main() {
	lines := flag.Bool("lines", false, "")
	words := flag.Bool("words", false, "")
	size := flag.Bool("bytes", false, "")
	flag.Parse()
	path := flag.Arg(0)
	file, err := os.Open(path)
	if err != nil {
		log.Fatal(err)
	}
	all := flag.NFlag() == 0
	part := make([]byte, partSize)
	lineCount, wordCount, byteCount := 0, 0, 0
	afterSpace := true
	for {
		n, err := file.Read(part)
		if err == io.EOF {
			break
		}
		if err != nil {
			log.Fatal(err)
		}
		if *lines || all {
			lineCount += bytes.Count(part[:n], []byte("\n"))
		}
		if *words || all {
			wordCount += countWords(part[:n], &afterSpace)
		}
		byteCount += n
	}

	if *lines || all {
		fmt.Printf(" %7d", lineCount)
	}
	if *words || all {
		fmt.Printf(" %7d", wordCount)
	}
	if *size || all {
		fmt.Printf(" %7d", byteCount)
	}
	fmt.Printf(" %s\n", path)
}

// A word starts at each byte that isn't a space and comes after one that is, also if that was
// the last one of the part before.
func countWords(content []byte, afterSpace *bool) int {
	count := 0
	for _, b := range content {
		isSpace := b == ' ' || b >= '\t' && b <= '\r'
		if *afterSpace && !isSpace {
			count++
		}
		*afterSpace = isSpace
	}
	return count
}
