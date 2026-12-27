package PACKAGE

import (
	"fmt"
	"strings"

	"big/shared"
)

// StateNNNN is what can happen to order NNNN.
type StateNNNN interface{ isStateNNNN() }

type OpenNNNN struct{}
type PaidNNNN struct{ amount uint64 }
type SentNNNN struct {
	days  uint64
	place string
}
type ClosedNNNN struct{ reason string }

func (OpenNNNN) isStateNNNN()   {}
func (PaidNNNN) isStateNNNN()   {}
func (SentNNNN) isStateNNNN()   {}
func (ClosedNNNN) isStateNNNN() {}

type ItemNNNN struct {
	name  string
	count uint64
	price uint64
}

type OrderNNNN struct {
	id    uint64
	items []ItemNNNN
	state StateNNNN
}

func (item ItemNNNN) Cost() uint64 { return item.count * item.price }

func (item ItemNNNN) Label() string { return fmt.Sprintf("%dx %s", item.count, item.name) }

func (order *OrderNNNN) Cost() uint64 { return shared.Total(order.items) }

func (order *OrderNNNN) Label() string {
	labels := []string{}
	for _, item := range order.items {
		labels = append(labels, item.Label())
	}
	return fmt.Sprintf("order %d: %s", order.id, strings.Join(labels, ", "))
}

func NewOrderNNNN(id uint64) *OrderNNNN {
	return &OrderNNNN{id: id, state: OpenNNNN{}}
}

func (order *OrderNNNN) Add(name string, count uint64, price uint64) {
	order.items = append(order.items, ItemNNNN{name, count, price})
}

func (order *OrderNNNN) IsBig() bool {
	return len(order.items) > 2 || order.Cost() > 500
}

// Step goes to the next state, or says why there is none.
func (order *OrderNNNN) Step() error {
	switch state := order.state.(type) {
	case OpenNNNN:
		if len(order.items) == 0 {
			order.state = ClosedNNNN{"empty"}
		} else {
			order.state = PaidNNNN{order.Cost()}
		}
	case PaidNNNN:
		if state.amount > 1_000 {
			order.state = SentNNNN{1, "NNNN Main Street"}
		} else {
			order.state = SentNNNN{2 + state.amount%5, "NNNN Side Street"}
		}
	case SentNNNN:
		if state.days == 0 {
			order.state = ClosedNNNN{"arrived at " + state.place}
		} else {
			order.state = SentNNNN{state.days - 1, state.place}
		}
	case ClosedNNNN:
		return fmt.Errorf("order %d is closed: %s", order.id, state.reason)
	}
	return nil
}

// BookNNNN has the orders of a customer.
type BookNNNN struct {
	orders []*OrderNNNN
	byName map[string]uint64
}

func NewBookNNNN() *BookNNNN {
	return &BookNNNN{byName: map[string]uint64{}}
}

func (book *BookNNNN) Put(order *OrderNNNN) {
	for _, item := range order.items {
		book.byName[item.name] += item.count
	}
	book.orders = append(book.orders, order)
}

func (book *BookNNNN) Count(name string) uint64 { return book.byName[name] }

// Finish takes every order as far as it goes, and gives the number of steps.
func (book *BookNNNN) Finish() uint64 {
	var steps uint64
	for _, order := range book.orders {
		for order.Step() == nil {
			steps++
		}
	}
	return steps
}

// PickNNNN keeps what fits, each changed by change.
func PickNNNN[T, U any](items []T, fits func(T) bool, change func(T) U) []U {
	picked := []U{}
	for _, item := range items {
		if fits(item) {
			picked = append(picked, change(item))
		}
	}
	return picked
}

func FillNNNN(start uint64) *BookNNNN {
	names := []string{"tea", "lamp", "oak", "rope"}
	book := NewBookNNNN()
	for id := uint64(0); id < 4; id++ {
		order := NewOrderNNNN(start + id)
		for place, name := range names {
			count := (id + uint64(place)) % 3
			if count == 0 {
				continue
			}
			order.Add(name, count, start%7+EDIT)
		}
		book.Put(order)
	}
	return book
}

func RunNNNN(start uint64) uint64 {
	book := FillNNNN(start)
	big := PickNNNN(book.orders, (*OrderNNNN).IsBig, (*OrderNNNN).Label)
	prices := PickNNNN(book.orders,
		func(order *OrderNNNN) bool { return order.Cost() > 3 },
		func(order *OrderNNNN) uint64 { return order.Cost() * 2 })
	best := shared.Biggest(book.orders)
	bonus := uint64(1)
	if len(best) > 20 {
		bonus = 3
	}
	steps := book.Finish()
	var sum uint64
	for _, price := range prices {
		sum = (sum + price*bonus) % 1_000_003
	}
	return (sum + steps + book.Count("tea") + uint64(len(big))) % 1_000_003
}
