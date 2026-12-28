// Prints the lines of a file in the order of their bytes, as `sort` does.
package main

import (
	"cmp"
	"flag"
	"log"
	"os"
	"slices"
	"strings"
)

func main() {
	reverse := flag.Bool("reverse", false, "")
	unique := flag.Bool("unique", false, "")
	numeric := flag.Bool("numeric", false, "")
	flag.Parse()
	content, err := os.ReadFile(flag.Arg(0))
	if err != nil {
		log.Fatal(err)
	}
	if len(content) == 0 {
		return
	}
	lines := strings.Split(strings.TrimSuffix(string(content), "\n"), "\n")

	if *numeric {
		lines = inOrderOfNumbers(lines, *unique)
	} else {
		slices.Sort(lines)
		if *unique {
			lines = slices.Compact(lines)
		}
	}
	if *reverse {
		slices.Reverse(lines)
	}
	os.Stdout.WriteString(strings.Join(lines, "\n") + "\n")
}

type row struct {
	number number
	line   string
}

// Lines with the same number are in the order of their bytes. If each number should be
// there only once, the first line that has it stays.
func inOrderOfNumbers(lines []string, unique bool) []string {
	rows := make([]row, len(lines))
	for i, line := range lines {
		rows[i] = row{readNumber(line), line}
	}
	if unique {
		slices.SortStableFunc(rows, func(a, b row) int { return a.number.compare(b.number) })
		rows = slices.CompactFunc(rows, func(a, b row) bool { return a.number == b.number })
	} else {
		slices.SortFunc(rows, func(a, b row) int {
			return cmp.Or(a.number.compare(b.number), strings.Compare(a.line, b.line))
		})
	}
	sorted := make([]string, len(rows))
	for i, row := range rows {
		sorted[i] = row.line
	}
	return sorted
}

// The number at the start of a line, digit by digit, so that a long one isn't rounded.
type number struct {
	isNegative bool
	// How many digits are before the point.
	size int
	// Without zeros at both ends, and with the point.
	digits string
}

func (a number) compare(b number) int {
	if a.isNegative != b.isNegative {
		if a.isNegative {
			return -1
		}
		return 1
	}
	order := cmp.Or(cmp.Compare(a.size, b.size), strings.Compare(a.digits, b.digits))
	if a.isNegative {
		return -order
	}
	return order
}

// A line without a number counts as 0.
func readNumber(line string) number {
	line, hasMinus := strings.CutPrefix(strings.TrimLeft(line, " \t"), "-")
	line = strings.TrimLeft(line, "0")
	size := countDigits(line)
	digits := line[:size]
	if size < len(line) && line[size] == '.' {
		digits = line[:size+1+countDigits(line[size+1:])]
		digits = strings.TrimSuffix(strings.TrimRight(digits, "0"), ".")
	}
	return number{hasMinus && digits != "", size, digits}
}

func countDigits(text string) int {
	for i, c := range []byte(text) {
		if c < '0' || c > '9' {
			return i
		}
	}
	return len(text)
}
