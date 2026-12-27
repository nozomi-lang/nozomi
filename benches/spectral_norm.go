package main

import (
	"fmt"
	"math"
)

const size = 1000

func cell(row, column int) float64 {
	return 1 / float64((row+column)*(row+column+1)/2+row+1)
}

// `float64` keeps Go from multiplying and adding in one step, which takes longer here.
func times(v []float64) []float64 {
	out := make([]float64, len(v))
	for row := range out {
		sum := 0.0
		for column, x := range v {
			sum += float64(cell(row, column) * x)
		}
		out[row] = sum
	}
	return out
}

// The same with rows and columns the other way round.
func timesTurned(v []float64) []float64 {
	out := make([]float64, len(v))
	for row := range out {
		sum := 0.0
		for column, x := range v {
			sum += float64(cell(column, row) * x)
		}
		out[row] = sum
	}
	return out
}

func timesBoth(v []float64) []float64 {
	return timesTurned(times(v))
}

func main() {
	u := make([]float64, size)
	for i := range u {
		u[i] = 1
	}
	var v []float64
	for range 10 {
		v = timesBoth(u)
		u = timesBoth(v)
	}

	var uv, vv float64
	for i, x := range v {
		uv += u[i] * x
		vv += x * x
	}
	fmt.Printf("%.9f\n", math.Sqrt(uv/vv))
}
