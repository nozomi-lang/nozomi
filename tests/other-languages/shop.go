package main

import "fmt"

type Item struct {
	Name  string
	Price int
}

func total(items []Item) int {
	sum := 0
	for _, item := range items {
		sum += item.Price
	}
	return sum
}

func size(n int) string {
	switch n {
	case 0:
		return "none"
	case 1, 2:
		return "few"
	default:
		return fmt.Sprintf("many (%d)", n)
	}
}

func main() {
	items := []Item{
		{Name: "tea", Price: 3},
		{Name: "cake", Price: 5},
	}
	sum := total(items)
	if sum > 5 {
		fmt.Println(len(items), "items cost", sum)
	} else {
		fmt.Println("cheap")
	}
	fmt.Println(size(sum), items[0].Name)
}
