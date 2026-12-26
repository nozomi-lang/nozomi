package main

import (
	"fmt"
	"math"
	"strconv"
	"strings"
)

const none = math.MaxUint32

type node struct {
	weight uint32
	label  int
	deps   [3]uint32
}

func main() {
	const count = 300000
	const modulus = 1000000007
	var nodes []node
	var labels []byte
	starts := []uint32{0}
	state := uint64(12607)

	for i := range count {
		state = state*6364136223846793005 + 1442695040888963407
		label := len(starts) - 1
		labels = append(labels, "pkg_"...)
		labels = strconv.AppendUint(labels, state>>20%32, 10)
		labels = append(labels, "/mod_"...)
		labels = strconv.AppendUint(labels, state>>28%64, 10)
		labels = append(labels, "/sym_"...)
		labels = strconv.AppendInt(labels, int64(i), 10)
		starts = append(starts, uint32(len(labels)))

		deps := [3]uint32{none, none, none}
		if i > 0 {
			window := min(i, 512)
			base := uint64(i - window)
			deps[0] = uint32(base + state>>16%uint64(window))
			if i > 2 {
				deps[1] = uint32(base + state>>29%uint64(window))
			}
			if i > 8 && state%3 == 0 {
				deps[2] = uint32(base + state>>42%uint64(window))
			}
		}
		nodes = append(nodes, node{uint32(state>>36%997 + 1), label, deps})
	}

	costs := make([]uint64, 0, count)
	depths := make([]uint32, 0, count)
	var totalCost uint64
	var maxDepth uint32
	for i := range nodes {
		node := &nodes[i]
		cost, depth := uint64(node.weight), uint32(1)
		for _, dep := range node.deps {
			if dep != none {
				at := nodes[dep].label
				cost = (cost + costs[at]) % modulus
				depth = max(depth, depths[at]+1)
			}
		}
		costs = append(costs, cost)
		depths = append(depths, depth)
		totalCost = (totalCost + cost) % modulus
		maxDepth = max(maxDepth, depth)
	}

	text := string(labels)
	labelBytes, pkg7 := 0, 0
	for i := range nodes {
		label := nodes[i].label
		name := text[starts[label]:starts[label+1]]
		labelBytes += len(name)
		if strings.HasPrefix(name, "pkg_7/") {
			pkg7++
		}
	}
	fmt.Println(len(nodes), totalCost, maxDepth, labelBytes, pkg7)
}
