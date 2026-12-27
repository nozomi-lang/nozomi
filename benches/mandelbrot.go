package main

import (
	"bufio"
	"fmt"
	"os"
	"runtime"
	"sync"
	"sync/atomic"
)

const size = 4000
const width = size / 8

// Eight points next to each other, with a bit for each that is in the set.
func points(x *[8]float64, y float64) byte {
	var real, imaginary, realSquare, imaginarySquare [8]float64

	for range 50 {
		inside := false
		for i := range 8 {
			b := (real[i]+real[i])*imaginary[i] + y
			a := realSquare[i] - imaginarySquare[i] + x[i]
			real[i], imaginary[i] = a, b
			realSquare[i], imaginarySquare[i] = a*a, b*b
			if realSquare[i]+imaginarySquare[i] < 4 {
				inside = true
			}
		}
		if !inside {
			return 0
		}
	}

	var bits byte
	for i := range 8 {
		bits <<= 1
		if realSquare[i]+imaginarySquare[i] < 4 {
			bits |= 1
		}
	}
	return bits
}

func main() {
	var places [size]float64
	for i := range places {
		places[i] = 2 * float64(i) / size
	}

	image := make([]byte, size*width)
	var next atomic.Int64
	var threads sync.WaitGroup
	for range runtime.GOMAXPROCS(0) {
		threads.Go(func() {
			for {
				y := int(next.Add(1)) - 1
				if y >= size {
					return
				}
				row := image[y*width:][:width]
				for at := range row {
					var x [8]float64
					for i := range x {
						x[i] = places[at*8+i] - 1.5
					}
					row[at] = points(&x, places[y]-1)
				}
			}
		})
	}
	threads.Wait()

	out := bufio.NewWriter(os.Stdout)
	defer out.Flush()
	fmt.Fprintf(out, "P4\n%d %d\n", size, size)
	out.Write(image)
}
