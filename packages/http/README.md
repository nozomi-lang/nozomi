# http

Asks servers on the web, over HTTP and HTTPS, while other tasks go on.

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

[src/lib.nzi](src/lib.nzi) has the rest.

## Which Servers Are Trusted

[rustls](https://github.com/rustls/rustls) does the TLS, and the HTTP is written in Nozomi. The
certificates that it trusts are those that Firefox trusts. **They are a part of your program,
so they age with it:** new ones come and old ones are taken back, a few each year. Run
`nozomi update` and build a program again from time to time, even if nothing else changes.

For the certificate of a company or of a test, name a file with it in `SSL_CERT_FILE`. It is
trusted besides the others:

```sh
SSL_CERT_FILE=company.pem ./my-program
```

## What Is Missing

Every request has a connection of its own, and the whole answer is in memory. There are no
compressed answers, no proxies, no cookies that are kept, and no HTTP/2.

## Tests

```sh
SSL_CERT_FILE=$PWD/tests/certificates/trusted.pem nozomi test
```

They start servers on this computer that lie, hang up in the middle or never stop.
`tests/certificates/make.sh` makes their certificates.
