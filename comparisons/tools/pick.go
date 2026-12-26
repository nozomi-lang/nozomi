// Prints the values at a place in a JSON file, as `jq` does: `.items[].name`.
package main

import (
	"bufio"
	"encoding/json"
	"flag"
	"fmt"
	"log"
	"maps"
	"os"
	"slices"
	"strconv"
	"strings"
)

// `[]`, next to a name (string) and `[0]` (int).
type every struct{}

func main() {
	raw := flag.Bool("raw", false, "")
	flag.Parse()
	steps, err := readSteps(flag.Arg(0))
	if err != nil {
		log.Fatal(err)
	}
	content, err := os.ReadFile(flag.Arg(1))
	if err != nil {
		log.Fatal(err)
	}
	if len(content) == 0 {
		return
	}
	var value any
	if err := json.Unmarshal(content, &value); err != nil {
		log.Fatal(err)
	}
	out := bufio.NewWriter(os.Stdout)
	encoder := json.NewEncoder(out)
	encoder.SetEscapeHTML(false)
	encoder.SetIndent("", "  ")
	err = pick(value, steps, func(value any) error {
		if text, isText := value.(string); isText && *raw {
			_, err := fmt.Fprintln(out, text)
			return err
		}
		return encoder.Encode(value)
	})
	out.Flush()
	if err != nil {
		log.Fatal(err)
	}
}

func readSteps(place string) ([]any, error) {
	if !strings.HasPrefix(place, ".") {
		return nil, fmt.Errorf("a place starts with a `.`, as in `.items[].name`")
	}
	var steps []any
	for part := range strings.SplitSeq(place, ".") {
		for i, step := range strings.Split(part, "[") {
			if i == 0 && step != "" {
				steps = append(steps, step)
			} else if i > 0 && step == "]" {
				steps = append(steps, every{})
			} else if i > 0 {
				n, err := strconv.Atoi(strings.TrimSuffix(step, "]"))
				if err != nil {
					return nil, err
				}
				steps = append(steps, n)
			}
		}
	}
	return steps, nil
}

// Goes the first step, and the others from there.
func pick(value any, steps []any, show func(any) error) error {
	if len(steps) == 0 {
		return show(value)
	}
	step, left := steps[0], steps[1:]
	switch value := value.(type) {
	case nil:
		if step != (every{}) {
			return pick(nil, left, show)
		}
	case []any:
		if i, isIndex := step.(int); isIndex {
			if i >= len(value) {
				return pick(nil, left, show)
			}
			return pick(value[i], left, show)
		}
		if step == (every{}) {
			for _, item := range value {
				if err := pick(item, left, show); err != nil {
					return err
				}
			}
			return nil
		}
	case map[string]any:
		if name, isName := step.(string); isName {
			return pick(value[name], left, show)
		}
		if step == (every{}) {
			// A map has no order.
			for _, name := range slices.Sorted(maps.Keys(value)) {
				if err := pick(value[name], left, show); err != nil {
					return err
				}
			}
			return nil
		}
	}
	return fmt.Errorf("there is no step %v from a %T", step, value)
}
