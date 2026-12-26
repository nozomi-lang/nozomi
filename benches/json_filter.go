package main

import (
	"bufio"
	"encoding/json"
	"fmt"
	"os"
	"strings"
)

type event struct {
	ID        uint64 `json:"id"`
	Service   string `json:"service"`
	Level     string `json:"level"`
	LatencyMs uint64 `json:"latency_ms"`
}

func main() {
	data, err := os.ReadFile(os.Args[1])
	if err != nil {
		panic(err)
	}
	out := bufio.NewWriter(os.Stdout)
	defer out.Flush()
	for line := range strings.Lines(string(data)) {
		var e event
		if err := json.Unmarshal([]byte(line), &e); err != nil {
			panic(err)
		}
		if e.Level == "error" && e.LatencyMs >= 250 {
			fmt.Fprintln(out, e.ID, e.Service, e.LatencyMs)
		}
	}
}
