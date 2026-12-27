// Package shared has what all parts use.
package shared

// Priced is what costs something.
type Priced interface {
	Cost() uint64
	Label() string
}

func Total[T Priced](items []T) uint64 {
	var sum uint64
	for _, item := range items {
		sum += item.Cost()
	}
	return sum
}

// Biggest gives the label of what costs the most.
func Biggest[T Priced](items []T) string {
	label := ""
	var most uint64
	for _, item := range items {
		if item.Cost() > most {
			most = item.Cost()
			label = item.Label()
		}
	}
	return label
}
