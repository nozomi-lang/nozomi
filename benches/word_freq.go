package main

import (
	"bufio"
	"cmp"
	"fmt"
	"os"
	"slices"
	"strings"
)

type entry struct {
	word  string
	count uint32
}

func main() {
	data, err := os.ReadFile(os.Args[1])
	if err != nil {
		panic(err)
	}
	counts := make(map[string]uint32, 32768)
	for _, word := range strings.Fields(strings.ToLower(string(data))) {
		counts[word]++
	}
	pairs := make([]entry, 0, len(counts))
	for word, count := range counts {
		pairs = append(pairs, entry{word, count})
	}
	slices.SortFunc(pairs, func(a, b entry) int {
		if c := cmp.Compare(b.count, a.count); c != 0 {
			return c
		}
		return cmp.Compare(a.word, b.word)
	})
	out := bufio.NewWriter(os.Stdout)
	defer out.Flush()
	for i := 0; i < 20 && i < len(pairs); i++ {
		fmt.Fprintf(out, "%7d  %s\n", pairs[i].count, pairs[i].word)
	}
}
