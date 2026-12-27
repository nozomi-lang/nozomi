package main

import (
	"bufio"
	"fmt"
	"os"
)

type orders struct {
	// In cents.
	prices []int32
	// Below zero for those that came back.
	units []int32
}

func random(seed *uint32, most uint32) int32 {
	*seed = (*seed*3877 + 29573) % 139968
	return int32(*seed % most)
}

func makeOrders(count int) orders {
	seed := uint32(42)
	var all orders
	for range count {
		all.prices = append(all.prices, random(&seed, 20000)+1)
		all.units = append(all.units, random(&seed, 12)-2)
	}
	return all
}

// What all orders are worth.
func revenue(all orders) int64 {
	var total int64
	for i, price := range all.prices {
		total += int64(price) * int64(all.units[i])
	}
	return total
}

// How many orders have a price of at least `limit`.
func countFrom(prices []int32, limit int32) uint32 {
	var count uint32
	for _, price := range prices {
		if price >= limit {
			count++
		}
	}
	return count
}

func totalFrom(prices []int32, limit int32) int64 {
	var total int64
	for _, price := range prices {
		if price >= limit {
			total += int64(price)
		}
	}
	return total
}

func totalUnits(units []int32) int32 {
	var total int32
	for _, one := range units {
		total += one
	}
	return total
}

func main() {
	all := makeOrders(1_000_000)
	out := bufio.NewWriter(os.Stdout)
	defer out.Flush()
	fmt.Fprintf(out, "%d units for %d\n", totalUnits(all.units), revenue(all))
	for step := range int32(100) {
		limit := step * 200
		fmt.Fprintf(out, "from %d: %d orders, %d\n", limit, countFrom(all.prices, limit), totalFrom(all.prices, limit))
	}
}
