// Finds the five posts that share the most tags with each post of a blog:
// https://github.com/jinyus/related_post_gen
package main

import (
	"encoding/json"
	"fmt"
	"log"
	"os"
	"slices"
	"time"
)

type Post struct {
	ID    string   `json:"_id"`
	Title string   `json:"title"`
	Tags  []string `json:"tags"`
}

type Related struct {
	ID      string   `json:"_id"`
	Tags    []string `json:"tags"`
	Related []*Post  `json:"related"`
}

func main() {
	text, err := os.ReadFile(os.Args[1])
	if err != nil {
		log.Fatal(err)
	}
	var posts []Post
	if err := json.Unmarshal(text, &posts); err != nil {
		log.Fatal(err)
	}
	for _, post := range posts {
		if post.ID == "" || post.Title == "" || post.Tags == nil {
			log.Fatal("a post without an `_id`, title or tags")
		}
	}

	start := time.Now()
	related := findRelated(posts)
	fmt.Printf("Processing time (w/o IO): %.2fms\n", time.Since(start).Seconds()*1000)

	text, err = json.Marshal(related)
	if err != nil {
		log.Fatal(err)
	}
	if err := os.WriteFile(os.Args[2], text, 0o644); err != nil {
		log.Fatal(err)
	}
}

func findRelated(posts []Post) []Related {
	tagged := map[string][]int{}
	for i, post := range posts {
		for _, tag := range post.Tags {
			tagged[tag] = append(tagged[tag], i)
		}
	}

	related := make([]Related, len(posts))
	shared := make([]uint32, len(posts))

	for i, post := range posts {
		clear(shared)
		for _, tag := range post.Tags {
			for _, other := range tagged[tag] {
				shared[other]++
			}
		}

		related[i] = Related{post.ID, post.Tags, []*Post{}}
		for _, place := range topFive(i, shared) {
			related[i].Related = append(related[i].Related, &posts[place])
		}
	}
	return related
}

// The other posts with the five largest numbers, with the largest first.
func topFive(post int, shared []uint32) []int {
	top := make([]int, 0, 6)
	for place, count := range shared {
		if place == post || len(top) == 5 && count <= shared[top[4]] {
			continue
		}
		after, _ := slices.BinarySearchFunc(top, count, func(other int, count uint32) int {
			if shared[other] >= count {
				return -1
			}
			return 1
		})
		top = slices.Insert(top, after, place)
		top = top[:min(len(top), 5)]
	}
	return top
}
