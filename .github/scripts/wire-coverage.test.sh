#!/usr/bin/env bash
# Self-test of wire-coverage.sh on an inline openapi, client and scenarios.
cd "$(dirname "$0")" || exit 1
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/sc" "$tmp/cl"
echo '{"paths":{"/api/a/{id}":{"get":{}},"/api/b":{"get":{}}}}' > "$tmp/api.json"
echo 'const u = `/api/a/${id}`; const v = "/api/b";' > "$tmp/cl/x.ts"
rec() { echo '{"steps":[{"method":"GET","path":"/api/a/7?x=1","expect":{"status":200,"body":'"$1"'}}]}' > "$tmp/sc/a.json"; }
printf '# c\nGET /api/a/{}\nGET /api/b\n' > "$tmp/all.txt"
printf 'GET /api/b\n' > "$tmp/b.txt"
printf 'GET /api/b\nGET /api/c\n' > "$tmp/stale.txt"
n=0
run() { ./wire-coverage.sh "$tmp/api.json" "$tmp/sc" "$tmp/cl" "$tmp/$1" 2>/dev/null; }
rec '{"id":1}'
run b.txt || { echo "FAIL: a covered route and a listed gap must pass"; n=1; }
run all.txt && { echo "FAIL: a listed covered route must fail"; n=1; }
run stale.txt && { echo "FAIL: a stale line must fail"; n=1; }
rec '[]'
run b.txt && { echo "FAIL: an empty body is not coverage"; n=1; }
run all.txt || { echo "FAIL: listed gaps must pass"; n=1; }
exit $n
