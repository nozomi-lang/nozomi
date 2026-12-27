package main

import (
	"bytes"
	"encoding/json"
	"fmt"
	"math"
	"os"
	"strconv"
)

type sum struct {
	values, bytes uint64
	numbers       int64
}

func (s *sum) text(text string) {
	for i := range len(text) {
		s.bytes += uint64(text[i])
	}
}

func (s *sum) value(value any) {
	s.values++
	switch value := value.(type) {
	case bool:
		if value {
			s.bytes++
		}
	case float64:
		s.numbers += whole(value)
	case string:
		s.text(value)
	case []any:
		for _, item := range value {
			s.value(item)
		}
	case map[string]any:
		for name, field := range value {
			s.text(name)
			s.value(field)
		}
	}
}

func read(text []byte) (value any) {
	if err := json.Unmarshal(text, &value); err != nil {
		panic(err)
	}
	return value
}

func write(value any) []byte {
	var out bytes.Buffer
	encoder := json.NewEncoder(&out)
	encoder.SetEscapeHTML(false)
	if err := encoder.Encode(value); err != nil {
		panic(err)
	}
	return bytes.TrimSuffix(out.Bytes(), []byte("\n"))
}

func whole(n float64) int64 {
	if math.Abs(n) < 512 {
		n *= 9007199254740992
	}
	return int64(n)
}

func show(value any) {
	var all sum
	all.value(value)
	fmt.Println(all.values, all.numbers, all.bytes)
}

func main() {
	text, err := os.ReadFile(os.Args[1])
	if err != nil {
		panic(err)
	}
	rounds, err := strconv.Atoi(os.Args[2])
	if err != nil {
		panic(err)
	}
	var value any
	var written []byte
	for range rounds {
		value = read(text)
		written = write(value)
	}
	show(value)
	show(read(written))
}
