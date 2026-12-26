// Prints columns of a file, as `cut` does, or with `--total 5` adds up column 5 for each
// name in the other one, as people do with `awk`.
package main

import (
	"bufio"
	"flag"
	"fmt"
	"log"
	"os"
	"slices"
	"strconv"
	"strings"
)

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
	content, err := os.ReadFile(flag.Arg(1))
	if err != nil {
		log.Fatal(err)
	}
	if len(content) == 0 {
		return
	}
	text := strings.TrimSuffix(string(content), "\n")
	out := bufio.NewWriter(os.Stdout)
	defer out.Flush()
	if *total > 0 {
		printTotals(out, text, *separator, wanted[0], *total)
	} else {
		printColumns(out, text, *separator, wanted)
	}
}

// A line without a separator is printed as it is.
func printColumns(out *bufio.Writer, text, separator string, wanted []int) {
	for line := range strings.SplitSeq(text, "\n") {
		if !strings.Contains(line, separator) {
			out.WriteString(line)
		} else {
			column, count := 0, 0
			for field := range strings.SplitSeq(line, separator) {
				column++
				if slices.Contains(wanted, column) {
					if count > 0 {
						out.WriteString(separator)
					}
					out.WriteString(field)
					count++
				}
			}
		}
		out.WriteByte('\n')
	}
}

// The totals are in the order in which their names came.
func printTotals(out *bufio.Writer, text, separator string, names, amounts int) {
	totals := map[string]float64{}
	var order []string
	for line := range strings.SplitSeq(text, "\n") {
		name, amount, column := "", 0.0, 0
		for field := range strings.SplitSeq(line, separator) {
			column++
			if column == names {
				name = field
			}
			if column == amounts {
				// What isn't a number counts as 0.
				amount, _ = strconv.ParseFloat(strings.TrimSpace(field), 64)
			}
		}
		if _, isKnown := totals[name]; !isKnown {
			order = append(order, name)
		}
		totals[name] += amount
	}
	for _, name := range order {
		fmt.Fprintf(out, "%s%s%.2f\n", name, separator, totals[name])
	}
}
