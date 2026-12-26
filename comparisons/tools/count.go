// Counts the lines, words and bytes of a file, as `wc` does.
package main

import (
	"bytes"
	"flag"
	"fmt"
	"log"
	"os"
)

func main() {
	lines := flag.Bool("lines", false, "")
	words := flag.Bool("words", false, "")
	size := flag.Bool("bytes", false, "")
	flag.Parse()
	path := flag.Arg(0)
	content, err := os.ReadFile(path)
	if err != nil {
		log.Fatal(err)
	}
	all := flag.NFlag() == 0
	if *lines || all {
		fmt.Printf(" %7d", bytes.Count(content, []byte("\n")))
	}
	if *words || all {
		fmt.Printf(" %7d", countWords(content))
	}
	if *size || all {
		fmt.Printf(" %7d", len(content))
	}
	fmt.Printf(" %s\n", path)
}

// A word starts at each byte that isn't a space and comes after one that is.
func countWords(content []byte) int {
	count := 0
	afterSpace := true
	for _, b := range content {
		isSpace := b == ' ' || b >= '\t' && b <= '\r'
		if afterSpace && !isSpace {
			count++
		}
		afterSpace = isSpace
	}
	return count
}
