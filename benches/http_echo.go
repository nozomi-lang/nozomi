package main

import (
	"bytes"
	"fmt"
	"net"
	"runtime"
	"strings"
)

func contentLength(headers []byte) int {
	needle := []byte("content-length:")
	for i := 0; i+len(needle) < len(headers); i++ {
		if !bytes.EqualFold(headers[i:i+len(needle)], needle) {
			continue
		}
		value := 0
		for _, b := range bytes.TrimLeft(headers[i+len(needle):], " \t") {
			if b < '0' || b > '9' {
				break
			}
			value = value*10 + int(b-'0')
		}
		return value
	}
	return 0
}

// The length of the headers and of the body, once all of a message is there.
func message(pending []byte) (head, body int, ok bool) {
	end := bytes.Index(pending, []byte("\r\n\r\n"))
	if end < 0 {
		return 0, 0, false
	}
	head = end + 4
	body = contentLength(pending[:head])
	return head, body, len(pending) >= head+body
}

func client(address string, totals chan<- int) {
	socket, err := net.Dial("tcp", address)
	if err != nil {
		panic(err)
	}
	defer socket.Close()
	request := []byte("POST /echo HTTP/1.1\r\nHost: localhost\r\nContent-Length: 64\r\nConnection: keep-alive\r\n\r\n" +
		strings.Repeat("x", 64))
	var pending []byte
	chunk := make([]byte, 4096)
	total := 0
	for range 500 {
		if _, err := socket.Write(request); err != nil {
			panic(err)
		}
		for {
			if head, body, ok := message(pending); ok {
				total += body
				pending = append(pending[:0], pending[head+body:]...)
				break
			}
			count, err := socket.Read(chunk)
			if err != nil {
				panic(err)
			}
			pending = append(pending, chunk[:count]...)
		}
	}
	totals <- total
}

func serve(socket net.Conn) {
	defer socket.Close()
	var pending, response []byte
	chunk := make([]byte, 4096)
	for {
		if head, body, ok := message(pending); ok {
			response = fmt.Appendf(response[:0], "HTTP/1.1 200 OK\r\nContent-Length: %d\r\nConnection: keep-alive\r\n\r\n", body)
			response = append(response, pending[head:head+body]...)
			if _, err := socket.Write(response); err != nil {
				panic(err)
			}
			pending = append(pending[:0], pending[head+body:]...)
			continue
		}
		count, err := socket.Read(chunk)
		if err != nil {
			return
		}
		pending = append(pending, chunk[:count]...)
	}
}

func main() {
	listener, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		panic(err)
	}
	count := 4 * runtime.NumCPU()
	totals := make(chan int)
	for range count {
		go client(listener.Addr().String(), totals)
	}
	for range count {
		socket, err := listener.Accept()
		if err != nil {
			panic(err)
		}
		go serve(socket)
	}
	total := 0
	for range count {
		total += <-totals
	}
	fmt.Println(total)
}
