package main

import (
	"bufio"
	"os"
	"strings"
)

func main() {
	data, err := os.ReadFile(os.Args[1])
	if err != nil {
		panic(err)
	}
	out := bufio.NewWriter(os.Stdout)
	defer out.Flush()
	for line := range strings.Lines(string(data)) {
		if strings.Contains(line, "ERROR: upstream timeout") {
			out.WriteString(line)
		}
	}
}
