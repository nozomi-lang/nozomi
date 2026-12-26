package main

import (
	"fmt"
	"os"
	"strconv"
	"strings"
)

func main() {
	data, err := os.ReadFile(os.Args[1])
	if err != nil {
		panic(err)
	}
	var numbers []float64
	for line := range strings.Lines(string(data)) {
		number, err := strconv.ParseFloat(strings.TrimSuffix(line, "\n"), 64)
		if err != nil {
			panic(err)
		}
		numbers = append(numbers, number)
	}
	var fingerprint int64
	for _, number := range numbers {
		fingerprint = fingerprint*1000003 + int64(number*4503599627370496)
	}
	fmt.Println(len(numbers), fingerprint)
}
