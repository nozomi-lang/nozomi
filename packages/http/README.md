# http

Asks servers on the web, over HTTP and HTTPS, and [is a server](#a-server) itself, over HTTP.
Other tasks go on meanwhile.

```sh
nozomi add http --git https://github.com/nozomi-lang/nozomi
```

```fsharp
use Http.{Error, read, send}

let async main () : Result<(), Error> =
  print (try await read "https://example.org/")

  let headers = [("content-type", "application/json")]
  let order = send "POST" "https://example.org/orders" ~headers ~body:"{\"tea\": 2}".bytes
  let answer = try await within (secs 5) order
  print "#{answer.status} #{answer.is_ok}"
  Ok ()
```

- `read` gives the text at an address, and an error if the status isn't one from 200 to 299.
- `send` gives any answer: its `status`, `headers` and `body`, which are bytes, and `text`.
- `join_all`, `race` and `within` work as with everything that waits. **Give each request a
  deadline with `within`**: a server can take as long as it likes.
- An answer may have up to 100 MB. `~limit:1_000` changes that.
- A `GET` or a `HEAD` goes where something has moved, up to 10 times, and never from `https`
  to `http`. Another server gets no `authorization` and no `cookie`.

[src/lib.nzi](src/lib.nzi) has the rest. After `use Http` alone, all of it is there with the
name in front: `Http.read`, `Http.send`.

### Many Requests to One Server

`read` and `send` open a connection for each request and close it again. A `Client` keeps its
connections open for the next request to the same server:

```fsharp
use Http.{Client, Error}

let async main () : Result<(), Error> =
  let client = Client.new

  for name in ["tea", "cake"]
    let price = try await client.read "https://example.org/prices/#{name}"
    print "#{name}: #{price}"

  Ok ()
```

- `client.read` and `client.send` take the same as the functions. Several tasks can use one client
  at the same time, and each core needs one of its own.
- **The connections close with the client**, at the end of its scope. Until then it keeps up to 8
  free ones for each server and 64 in all, and uses none that was free for more than 15 seconds.
  `Client.with_limits ~per_server:2 ~in_all:10 ~idle:(secs 5)` changes that.
- A server can hang up on a free connection at any moment, also while a request is on its way. A
  `GET`, `HEAD`, `PUT` or `DELETE` that gets no answer then is sent once more. **A `POST` isn't**,
  and gives an error: the server may have done what it says.

Microseconds for one small request after the other, on an Apple M4 Max:

| Client | HTTP, a new connection each | HTTP, one that is kept | HTTPS, a new connection each | HTTPS, one that is kept |
| --- | ---: | ---: | ---: | ---: |
| Nozomi | **61.7** | **17.5** | 1,062 | **19.0** |
| Rust, `ureq` 3.6 | 78.3 | 19.1 | 1,067 | 21.1 |

Client and server are on one computer here. Over a real network a new connection costs far more,
because each message takes long. Both use `ring` for TLS here. `ureq` alone would take `aws-lc-rs`,
and needs a fifth less time for a new HTTPS connection with it.
[race/clients.py](race/clients.py) repeats it in about half a minute. It needs `cargo`.

## Which Servers Are Trusted

[rustls](https://github.com/rustls/rustls) does the TLS, and the HTTP is written in Nozomi. The
certificates that it trusts are those that Firefox trusts. **They are a part of your program,
so they age with it:** new ones come and old ones are taken back, a few each year. Run
`nozomi update` and build a program again from time to time, even if nothing else changes.

The encryption is that of [ring](https://github.com/briansmith/ring), because a program with it is
1.5 MB smaller and its first build takes half as long as with `aws-lc-rs`, the default of rustls. The
package also works beside a crate that turns on `aws-lc-rs`.

For the certificate of a company or of a test, name a file with it in `SSL_CERT_FILE`. It is
trusted besides the others:

```sh
SSL_CERT_FILE=company.pem ./my-program
```

## A Server

```fsharp
use Http.{Request, Response, serve}

struct Shop
  names: Vector<String>
  visits: Atomic<u64>

let async answer (shop: &Shop) (request: &Request) : Result<Response, String> =
  _ = shop.visits.fetch_add 1 .Relaxed
  match (request.method, request.path) with
    | ("GET", "/") -> Ok (Response.new 200 "hello")
    | ("GET", path) when path.starts_with "/names/" -> Ok (name_of shop path)
    | _ -> Ok (Response.new 404 "there is nothing here")

let name_of (shop: &Shop) (path: &String) =
  let id: Result<usize, _> = path.replace "/names/" "" |> .parse
  let Ok id = id else return Response.new 400 "this isn't a number"
  let Some name = shop.names.get id else return Response.new 404 "nobody has the number #{id}"
  let mut person = Map.new
  person["name"] = Json.Value.Text name.clone
  Response.new 200 (Json.Value.Object person).to_text ~content_type:"application/json"

let async main () =
  let shop = Shop { names: ["Ann", "Bo"], visits: Atomic.new 0 }
  let listener = Net.listen "127.0.0.1:8080" |> .unwrap
  par for _ in 0..Task.cores
    _ = await serve listener (fun request -> answer shop request) ~until:Process.asked_to_stop
  print "#{shop.visits.load .Relaxed} visits"
```

`serve` takes a listener and a function from a request to its answer. A `match` on the method
and the path says who answers what. `par for` uses every core; without it, all runs on one.

**An error is a 500, but a crash ends the server.** If the function gives an `Err`, the client
gets a 500 without the reason, and the server goes on. But an index that is out of bounds, an
`unwrap` of nothing or a number that gets too large ends the whole program, as everywhere in
Nozomi, and with it all other answers. So look at what a client sends with `get` and `match`, and
let something start the program again, such as `systemd` with `Restart=always`. What this package
does itself with a request never crashes, whatever a client sends.

**On Ctrl-C it finishes what it does**, and also when `kill`, `systemd` or Docker stop it:
`Process.asked_to_stop` ends, and with it `~until`. Then `serve` takes no new requests, the
answers that still run have `~deadline` to end, and `main` goes on. A second Ctrl-C ends the
program at once. Without `~until`, the first one does, in the middle of the answers.

- **Put a proxy in front of it** if others than you can reach it, such as nginx or Caddy. There is
  no TLS here, so without one everybody in between can read and change what is sent. A proxy also
  has the certificates, renews them, and speaks HTTP/2.
- The time of the function has no limit. Give it one: `within` stops what it waits for.

  ```fsharp
  let async answer (request: &Request) : Result<Response, Error> =
    await within (secs 5) (send "GET" "https://example.org#{request.path}")
  ```

  This passes on what another server says, and gives a 500 after 5 seconds. It can only stop the
  function at an `await`. A long calculation or a question to SQLite runs to its end, and its core
  answers nobody else until then.
- **A connection to SQLite works for one thread at a time.** In a `Mutex`, all cores can share one,
  and a slow question makes every other one wait. So open one for each core:

  ```fsharp
  let async main () : Result<(), Error> =
    let listener = try Net.listen "127.0.0.1:8080"
    let mut shops = Vector.new
    for _ in 0..Task.cores
      shops.push (try Shop.open "shop.db")
    par for shop in move shops
      _ = await serve listener (fun request -> answer shop request) ~until:Process.asked_to_stop
    Ok ()
  ```

  Then two requests can look at the same row before one of them changes it. Put the question and
  the change in one transaction that starts with the right to write: `TransactionBehavior.Immediate`
  in `rusqlite`.
- A path is given as it was sent, so a space is `%20`. Split it at `/` first, then decode each
  part: `Http.decode "caf%C3%A9"` is `café`. `request.param` does this for a query.
- A request has 30 seconds to arrive, an answer has as long to leave, and a connection may be
  silent for as long: `~deadline:(secs 5)` changes all three.
- A body may have up to 1 MB (`~limit`), and the first line and the headers together 64 KB. A
  client with more gets a 413, 414 or 431.
- `~connections` is how many can be open at once in one call of `serve`, 1000 without it. One more
  gets a 503. All of them together can take `~limit` times `~connections` bytes of memory.
- For each 500 there is one line on the error output, with the method, the path and the reason. The
  query, the headers and the body aren't in it.
- A request with a `content-length` and a `transfer-encoding`, or with two of them, is refused with
  a 400, as is every line that doesn't end with `\r\n`. A proxy could understand them in
  another way, and let a second request through.

### How Fast It Is

Answers a second on an Apple M4 Max, with 64 connections that stay open. `hello` is a short text,
and `JSON` is an object with a number, a text and a list that is written for each request:

| Server | `hello`, 1 thread | JSON, 1 thread | `hello`, 4 threads | JSON, 4 threads |
| --- | ---: | ---: | ---: | ---: |
| Nozomi | 287,488 | 277,344 | 193,536 | 193,072 |
| Go 1.27, `net/http` | 165,232 | 153,520 | 190,512 | 188,624 |
| Rust, `hyper` 1.13 | **313,472** | **309,232** | 190,208 | 190,192 |

**With one thread, `hyper` is faster:** Nozomi gives 8% fewer answers, and 10% fewer with JSON. It
gives 1.7 to 1.8 times as many as Go.

**The numbers for 4 threads say little about the servers.** Clients and server are on one computer,
and its system is what limits them: it takes 13 to 15 µs for each answer then, and less than 3 µs
with one thread. So all three are equally fast, and slower than with one thread.

[race/race.py](race/race.py) repeats it in about a minute, with the programs in the folders next to
it. It needs `go` and `cargo`, and also prints how much the rounds differ, the processor time and
the memory.

## What Is Missing

Whole requests and answers are in memory. There are no compressed answers, no proxies, no cookies
that are kept, and no HTTP/2. The server has no TLS, no files and no WebSockets.

## Tests

```sh
SSL_CERT_FILE=$PWD/tests/certificates/trusted.pem nozomi test
```

They start servers on this computer that lie, hang up in the middle or never stop, and clients that
do the same.
`tests/certificates/make.sh` makes their certificates.
