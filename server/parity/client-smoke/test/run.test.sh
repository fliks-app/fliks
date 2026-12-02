#!/usr/bin/env bash
# run.sh stopped by its port check leaves the database alone: with 4966 held it exits 2 and never calls psql.
cd "$(dirname "$0")" || exit 1
tmp=$(mktemp -d)
trap 'kill "$holder" 2>/dev/null; rm -rf "$tmp"' EXIT
mkdir "$tmp/client" && : >"$tmp/client/index.html"
printf '#!/bin/sh\necho "$*" >>"%s/psql-calls"\n' "$tmp" >"$tmp/psql" && chmod +x "$tmp/psql"
# retries while a server that is shutting down still holds the port
node -e 'const s = require("net").createServer().on("error", () => setTimeout(listen, 200));
  const listen = () => s.listen(4966, "127.0.0.1", () => console.log("held")); listen();' >"$tmp/held" &
holder=$!
for _ in $(seq 50); do [ -s "$tmp/held" ] && break; sleep 0.1; done
PATH=$tmp:$PATH PGHOST=stub PGUSER=stub SMOKE_DIR=$tmp/run SMOKE_BIN=/bin/true SMOKE_CLIENT=$tmp/client ../run.sh 2>"$tmp/log"
rc=$?
[ $rc = 2 ] && grep -q 'port 4966 is in use' "$tmp/log" && [ ! -e "$tmp/psql-calls" ] && exit 0
echo "FAIL: exit $rc, psql calls: $(cat "$tmp/psql-calls" 2>/dev/null)"; cat "$tmp/log"; exit 1
