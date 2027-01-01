// Prints columns of a file, as `cut` does, or with `--total 5` adds up column 5 for each
// name in the other one, as people do with `awk`.
package main

import (
	"bufio"
	"bytes"
	"flag"
	"fmt"
	"io"
	"log"
	"os"
	"slices"
	"strconv"
	"strings"
)

// How much of the file it reads at a time.
const partSize = 1 << 17

func main() {
	separator := flag.String("separator", ",", "")
	total := flag.Int("total", 0, "")
	flag.Parse()
	var wanted []int
	for column := range strings.SplitSeq(flag.Arg(0), ",") {
		n, err := strconv.Atoi(column)
		if err != nil {
			log.Fatal(err)
		}
		wanted = append(wanted, n)
	}
	file, err := os.Open(flag.Arg(1))
	if err != nil {
		log.Fatal(err)
	}
	in, out := bufio.NewReader(file), bufio.NewWriter(os.Stdout)
	defer out.Flush()
	if *total > 0 {
		printTotals(out, in, []byte(*separator), wanted[0], *total)
	} else {
		printColumns(out, in, []byte(*separator), wanted)
	}
}

// The next lines: as many as a part has, and the rest of the last one. False at the end.
func nextLines(file *bufio.Reader, part []byte) ([]byte, bool) {
	n, err := io.ReadFull(file, part)
	if err != nil && err != io.EOF && err != io.ErrUnexpectedEOF {
		log.Fatal(err)
	}
	rest, err := file.ReadBytes('\n')
	if err != nil && err != io.EOF {
		log.Fatal(err)
	}
	return bytes.TrimSuffix(append(part[:n], rest...), []byte("\n")), n > 0
}

// A line without a separator is printed as it is.
func printColumns(out *bufio.Writer, in *bufio.Reader, separator []byte, wanted []int) {
	part := make([]byte, partSize, 2*partSize)
	for text, ok := nextLines(in, part); ok; text, ok = nextLines(in, part) {
		for line := range bytes.SplitSeq(text, []byte("\n")) {
			if !bytes.Contains(line, separator) {
				out.Write(line)
			} else {
				column, count := 0, 0
				for field := range bytes.SplitSeq(line, separator) {
					column++
					if slices.Contains(wanted, column) {
						if count > 0 {
							out.Write(separator)
						}
						out.Write(field)
						count++
					}
				}
			}
			out.WriteByte('\n')
		}
	}
}

// The totals are in the order in which their names came.
func printTotals(out *bufio.Writer, in *bufio.Reader, separator []byte, names, amounts int) {
	places := map[string]int{}
	var order []string
	var totals []float64
	part := make([]byte, partSize, 2*partSize)
	for text, ok := nextLines(in, part); ok; text, ok = nextLines(in, part) {
		for line := range bytes.SplitSeq(text, []byte("\n")) {
			var name []byte
			amount, column := 0.0, 0
			for field := range bytes.SplitSeq(line, separator) {
				column++
				if column == names {
					name = field
				}
				if column == amounts {
					// What isn't a number counts as 0.
					amount, _ = strconv.ParseFloat(string(bytes.TrimSpace(field)), 64)
				}
			}
			place, isKnown := places[string(name)]
			if !isKnown {
				place = len(order)
				places[string(name)] = place
				order = append(order, string(name))
				totals = append(totals, 0)
			}
			totals[place] += amount
		}
	}
	for place, name := range order {
		fmt.Fprintf(out, "%s%s%.2f\n", name, separator, totals[place])
	}
}
