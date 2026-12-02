#!/usr/bin/env bash
# Self-test of field-retention.sh on inline scenarios.
cd "$(dirname "$0")" || exit 1
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir "$tmp/old" "$tmp/same" "$tmp/lost" "$tmp/retyped" "$tmp/nulled" "$tmp/added" "$tmp/nofile"
sc() { echo '{"steps":[{"method":"GET","path":"/api/x","expect":{"status":200,"body":'"$1"'}}]}' > "$2/a.json"; }
sc '{"data":[{"id":1,"failed":["a"],"n":"x"}]}' "$tmp/old"
sc '{"data":[{"id":2,"failed":["b"],"n":"y"}]}' "$tmp/same"
sc '{"data":[{"id":1,"n":"x"}]}' "$tmp/lost"
sc '{"data":[{"id":"1","failed":["a"],"n":"x"}]}' "$tmp/retyped"
sc '{"data":[{"id":1,"failed":null,"n":null}]}' "$tmp/nulled"
sc '{"data":[{"id":1,"failed":["a"],"n":"x","more":true}]}' "$tmp/added"
printf '# c\nGET /api/x data[].failed\nGET /api/x data[].failed[]\n' > "$tmp/ex1.txt"
printf 'GET /api/x *\n' > "$tmp/ex2.txt"
printf 'GET /api/y *\n' > "$tmp/stale.txt"
printf 'GET /api/x data[].n\n' > "$tmp/stalekey.txt"
printf 'GET /api/x data[].failed\nGET /api/x data[].failed[]\nGET /api/x data[].n\n' > "$tmp/extra.txt"
printf 'GET /api/x data[].id\n' > "$tmp/ex3.txt"
: > "$tmp/none.txt"
n=0
run() { ./field-retention.sh "$tmp/old" "$tmp/$1" "$tmp/$2" 2>/dev/null; }
run same none.txt || { echo "FAIL: same keys with other values must pass"; n=1; }
run added none.txt || { echo "FAIL: an added key must pass"; n=1; }
run nulled none.txt || { echo "FAIL: null values must pass"; n=1; }
run lost none.txt && { echo "FAIL: a removed key must fail"; n=1; }
run retyped none.txt && { echo "FAIL: a retyped key must fail"; n=1; }
run nofile none.txt && { echo "FAIL: a deleted scenario must fail"; n=1; }
run lost ex1.txt || { echo "FAIL: an exempted key must pass"; n=1; }
run nofile ex2.txt || { echo "FAIL: an exempted route must pass"; n=1; }
run same stale.txt && { echo "FAIL: a stale exemption must fail"; n=1; }
run same ex2.txt && { echo "FAIL: a wildcard for a route the release has but nothing changed must fail"; n=1; }
run added stalekey.txt && { echo "FAIL: a key exemption for an unchanged key must fail"; n=1; }
run lost extra.txt && { echo "FAIL: an unneeded line beside needed ones must fail"; n=1; }
run lost ex2.txt || { echo "FAIL: a wildcard excusing a gone key must pass"; n=1; }
run retyped ex3.txt || { echo "FAIL: an exempted retyped key must pass"; n=1; }
exit $n
