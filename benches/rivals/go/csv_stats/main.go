package main

import (
	"bufio"
	"fmt"
	"os"
	"slices"
	"strconv"
	"strings"
)

type stats struct {
	rows     uint64
	units    uint64
	netCents uint64
	maxNet   uint64
}

func main() {
	data, err := os.ReadFile(os.Args[1])
	if err != nil {
		panic(err)
	}
	groups := make(map[string]*stats, 64)
	text := string(data)
	if nl := strings.IndexByte(text, '\n'); nl >= 0 {
		text = text[nl+1:]
	}
	for len(text) > 0 {
		var line string
		if nl := strings.IndexByte(text, '\n'); nl >= 0 {
			line = text[:nl]
			text = text[nl+1:]
		} else {
			line = text
			text = ""
		}
		if len(line) == 0 {
			continue
		}
		parts := strings.Split(line, ",")
		if len(parts) != 6 {
			continue
		}
		units, err1 := strconv.ParseUint(parts[3], 10, 64)
		price, err2 := strconv.ParseUint(parts[4], 10, 64)
		discount, err3 := strconv.ParseUint(parts[5], 10, 64)
		if err1 != nil || err2 != nil || err3 != nil {
			continue
		}
		net := units * price * (10000 - discount) / 10000
		key := parts[1] + "," + parts[2]
		s, ok := groups[key]
		if !ok {
			s = &stats{}
			groups[key] = s
		}
		s.rows++
		s.units += units
		s.netCents += net
		if net > s.maxNet {
			s.maxNet = net
		}
	}
	keys := make([]string, 0, len(groups))
	for k := range groups {
		keys = append(keys, k)
	}
	slices.Sort(keys)
	out := bufio.NewWriter(os.Stdout)
	defer out.Flush()
	for _, k := range keys {
		s := groups[k]
		fmt.Fprintf(out, "%s %d %d %d %d\n", k, s.rows, s.units, s.netCents, s.maxNet)
	}
}
