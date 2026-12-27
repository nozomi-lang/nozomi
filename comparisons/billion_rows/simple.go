// The lowest, mean and highest temperature of each weather station, from lines such as
// `Hamburg;12.0`: https://github.com/gunnarmorling/1brc
package main

import (
	"bufio"
	"bytes"
	"fmt"
	"log"
	"maps"
	"math"
	"os"
	"slices"
	"strconv"
	"strings"
)

// In tenths of a degree, so that a sum is exact.
type Station struct {
	lowest, highest, sum, count int64
}

func main() {
	file, err := os.Open(os.Args[1])
	if err != nil {
		log.Fatal(err)
	}
	defer file.Close()

	stations := map[string]*Station{}
	lines := bufio.NewScanner(file)

	for lines.Scan() {
		name, number, found := bytes.Cut(lines.Bytes(), []byte(";"))
		if !found {
			log.Fatalf("no `;` in %q", lines.Text())
		}
		degrees, err := strconv.ParseFloat(string(number), 64)
		if err != nil {
			log.Fatal(err)
		}
		tenths := int64(math.Round(degrees * 10))

		if station := stations[string(name)]; station != nil {
			station.lowest = min(station.lowest, tenths)
			station.highest = max(station.highest, tenths)
			station.sum += tenths
			station.count++
		} else {
			stations[string(name)] = &Station{tenths, tenths, tenths, 1}
		}
	}
	if err := lines.Err(); err != nil {
		log.Fatal(err)
	}

	shown := []string{}
	for _, name := range slices.Sorted(maps.Keys(stations)) {
		shown = append(shown, show(name, stations[name]))
	}
	fmt.Printf("{%s}\n", strings.Join(shown, ", "))
}

func show(name string, station *Station) string {
	// The contest rounds a half up.
	mean := math.Floor(float64(station.sum)/float64(station.count) + 0.5)
	return fmt.Sprintf("%s=%.1f/%.1f/%.1f", name, float64(station.lowest)/10, mean/10, float64(station.highest)/10)
}
