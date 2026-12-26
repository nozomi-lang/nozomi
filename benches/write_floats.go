package main

import (
	"os"
	"strconv"
)

func main() {
	const half = 500000
	var numbers []float64
	random := uint64(157)
	for i := range half * 2 {
		random = random*6364136223846793005 + 1442695040888963407
		var size float64
		if i < half {
			size = float64(10000001+(random>>20)%1790000000) / 10000000
		} else {
			size = float64(35184372088833+(random>>11)%8972000000000000) / 35184372088832
		}
		if i%2 == 0 {
			size = -size
		}
		numbers = append(numbers, size)
	}
	var text []byte
	for _, number := range numbers {
		text = strconv.AppendFloat(text, number, 'g', -1, 64)
		text = append(text, '\n')
	}
	os.Stdout.Write(append(text, '\n'))
}
