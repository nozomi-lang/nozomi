package main

import (
	"encoding/json"
	"fmt"
	"net"
	"net/http"
	"os"
	"runtime"
	"strconv"
	"time"
)

type User struct {
	ID   int      `json:"id"`
	Name string   `json:"name"`
	Tags []string `json:"tags"`
}

func main() {
	threads, _ := strconv.Atoi(os.Args[1])
	runtime.GOMAXPROCS(threads)
	routes := http.NewServeMux()

	routes.HandleFunc("GET /hello", func(w http.ResponseWriter, _ *http.Request) {
		w.Header().Set("Content-Type", "text/plain; charset=utf-8")
		w.Write([]byte("hello"))
	})

	routes.HandleFunc("GET /json", func(w http.ResponseWriter, _ *http.Request) {
		text, err := json.Marshal(User{7, "Ann", []string{"tea", "cake"}})
		if err != nil {
			http.Error(w, err.Error(), 500)
			return
		}
		w.Header().Set("Content-Type", "application/json")
		w.Write(text)
	})

	listener, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		panic(err)
	}
	fmt.Println(listener.Addr())
	// The deadlines that Nozomi has by itself.
	limit := 30 * time.Second
	server := http.Server{Handler: routes, ReadTimeout: limit, WriteTimeout: limit, IdleTimeout: limit}
	panic(server.Serve(listener))
}
