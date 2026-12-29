#!/bin/bash
# Makes the certificates of the tests again. Nothing trusts them, and their key is no secret.
set -euo pipefail
cd "$(dirname "$0")"

authority() { # file, name
  openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:prime256v1 -nodes -keyout "$1.key" -out "$1.pem" \
    -days 36500 -subj "/CN=$2" -addext "keyUsage=critical,keyCertSign"
}
server() { # file, names, authority, dates
  openssl req -new -key server.key -subj "/CN=test" -out request
  printf 'subjectAltName=%s\nextendedKeyUsage=serverAuth\nbasicConstraints=CA:FALSE\n' "$2" > extensions
  # shellcheck disable=SC2086
  openssl x509 -req -in request -CA "$3.pem" -CAkey "$3.key" $4 -extfile extensions -out "$1.pem"
}

here=DNS:localhost,IP:127.0.0.1
authority trusted "Only for tests"
authority unknown "Unknown"
openssl ecparam -name prime256v1 -genkey -noout | openssl pkcs8 -topk8 -nocrypt -out server.key
server good "$here" trusted "-days 36500"
server other_name DNS:example.invalid trusted "-days 36500"
server expired "$here" trusted "-not_before 20200101000000Z -not_after 20210101000000Z"
server stranger "$here" unknown "-days 36500"
rm -f trusted.key unknown.key unknown.pem request extensions ./*.srl
