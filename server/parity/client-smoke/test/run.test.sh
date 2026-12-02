#!/usr/bin/env bash
# run.sh against stub psql/fliks-server/smoke (test/stubs): which databases it creates and drops, never a real cluster.
# Needs bash, curl, setsid, flock and node. Usage: test/run.test.sh
set -uo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
RUNSH=$HERE/../run.sh
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT
export REAL_NODE=$(command -v node)
export PATH=$HERE/stubs:$PATH STUB_STATE=$TMP/state PGHOST=stub PGUSER=stub PGPASSWORD=stub
mkdir -p "$TMP/client" && echo '<!doctype html>' >"$TMP/client/index.html"
export SMOKE_CLIENT=$TMP/client SMOKE_BIN=$HERE/stubs/fliks-server
fails=0

reset() { rm -rf "$STUB_STATE" && mkdir -p "$STUB_STATE" && printf 'fliks\nsmoke_run\n' >"$STUB_STATE/dbs" && : >"$STUB_STATE/calls"; }
calls() { awk -F'\t' -v t="$1" '$1 == t { print $2 }' "$STUB_STATE/calls"; }
psql_calls() { calls "$1" | grep -c '^psql'; }
created() { calls "$1" | sed -n 's/^psql -d postgres CREATE DATABASE \([a-z0-9_]*\).*/\1/p'; }
dropped() { calls "$1" | sed -n 's/^psql -d postgres DROP DATABASE IF EXISTS \([a-z0-9_]*\).*/\1/p'; }
dbs() { sort "$STUB_STATE/dbs" | tr '\n' ' '; }
check() { if eval "$2"; then echo "ok   $1"; else echo "FAIL $1"; fails=$((fails + 1)); fi; }
run() { local tag=$1; shift; STUB_TAG=$tag SMOKE_DIR=$TMP/run-$tag "$@" "$RUNSH" >"$TMP/$tag.log" 2>&1; }

echo '# preflight failures make no database call'
reset
run nobin env SMOKE_BIN=$TMP/missing; rc=$?
check 'missing binary exits 2' '[ $rc = 2 ]'
check 'missing binary: zero psql calls' '[ "$(psql_calls nobin)" = 0 ]'
check 'missing binary: lock not taken' '[ ! -e "$TMP/run-nobin/.lock" ]'
run noclient env SMOKE_CLIENT=$TMP/empty; rc=$?
check 'missing client exits 2' '[ $rc = 2 ]'
check 'missing client: zero psql calls' '[ "$(psql_calls noclient)" = 0 ]'
node -e 'require("http").createServer((q, s) => s.end()).listen(0, "127.0.0.1", function () { console.log(this.address().port); })' >"$TMP/busy" &
busy=$!
for _ in $(seq 50); do [ -s "$TMP/busy" ] && break; sleep 0.1; done
check 'existing databases untouched' '[ "$(dbs)" = "fliks smoke_run " ]'

echo '# a port taken by someone else is refused before the server starts'
run busyport env SMOKE_PORT="$(cat "$TMP/busy")"; rc=$?
kill $busy
check 'busy port exits 2' '[ $rc = 2 ] && grep -q "already in use" "$TMP/busyport.log"'
check 'busy port: server never started' '! grep -q "listening on" "$TMP/run-busyport/server.log" 2>/dev/null'
check 'busy port: drops only its own database' '[ "$(dropped busyport)" = "$(created busyport)" ] && [ "$(dbs)" = "fliks smoke_run " ]'

echo '# a name that already exists is never adopted nor dropped'
reset
run collide env STUB_COLLIDE=1; rc=$?
name=$(created collide)
check 'collision exits 2' '[ $rc = 2 ]'
check 'collision: one CREATE of a smoke_ name' '[ "$(created collide | wc -l)" = 1 ] && [[ $name == smoke_* ]] && [ "$name" != smoke_run ]'
check 'collision: no DROP' '[ -z "$(dropped collide)" ]'
check 'collision: the other database survives' 'grep -qx "$name" "$STUB_STATE/dbs"'
check 'collision: lock released' '[ ! -e "$TMP/run-collide/.lock" ]'

echo '# a failure after creation drops only what the run created'
reset
run migfail env STUB_MIGRATE_EXIT=1; rc=$?
check 'migrate failure exits 2' '[ $rc = 2 ]'
check 'migrate failure: drops the database it created' '[ -n "$(created migfail)" ] && [ "$(dropped migfail)" = "$(created migfail)" ]'
check 'migrate failure: cluster back to its start' '[ "$(dbs)" = "fliks smoke_run " ]'

echo '# two concurrent runs, each with its own dir, port and database'
reset
run a env STUB_SMOKE_SLEEP=2 & pa=$!
run b env STUB_SMOKE_SLEEP=2 & pb=$!
wait $pa; ra=$?
wait $pb; rb=$?
check 'both runs pass' '[ $ra = 0 ] && [ $rb = 0 ]'
check 'distinct databases' '[ -n "$(created a)" ] && [ -n "$(created b)" ] && [ "$(created a)" != "$(created b)" ]'
check 'each drops exactly its own' '[ "$(dropped a)" = "$(created a)" ] && [ "$(dropped b)" = "$(created b)" ]'
check 'each smoke saw its own server' 'calls a | grep -q "serves $(created a)\$" && calls b | grep -q "serves $(created b)\$"'
ua=$(calls a | sed -n 's/^smoke \(\S*\) .*/\1/p') ub=$(calls b | sed -n 's/^smoke \(\S*\) .*/\1/p')
check 'distinct ports' '[ -n "$ua" ] && [ "$ua" != "$ub" ]'
check 'servers stopped' '! curl -s -o /dev/null --max-time 2 "$ua" && ! curl -s -o /dev/null --max-time 2 "$ub"'
check 'cluster back to its start' '[ "$(dbs)" = "fliks smoke_run " ]'

echo '# a second run on a dir in use is refused before any database call'
reset
STUB_TAG=first SMOKE_DIR=$TMP/shared STUB_SMOKE_SLEEP=3 "$RUNSH" >"$TMP/first.log" 2>&1 & pf=$!
for _ in $(seq 100); do calls first | grep -q '^smoke' && break; sleep 0.1; done
STUB_TAG=second SMOKE_DIR=$TMP/shared "$RUNSH" >"$TMP/second.log" 2>&1; rs=$?
check 'second run leaves the first one its lock' '[ "$(cat "$TMP/shared/.lock/pid" 2>/dev/null)" = "$pf" ]'
wait $pf; rf=$?
check 'second run exits 2 naming the dir' '[ $rs = 2 ] && grep -q "is in use by pid $pf" "$TMP/second.log"'
check 'second run: zero psql calls' '[ "$(psql_calls second)" = 0 ]'
check 'first run still passes and cleans up' '[ $rf = 0 ] && [ "$(dropped first)" = "$(created first)" ] && [ ! -e "$TMP/shared/.lock" ]'

echo '# a failing smoke still cleans up and keeps its exit code'
reset
run smokefail env STUB_SMOKE_EXIT=1; rc=$?
check 'smoke failure exits 1' '[ $rc = 1 ]'
check 'smoke failure: drops its database' '[ "$(dropped smokefail)" = "$(created smokefail)" ] && [ "$(dbs)" = "fliks smoke_run " ]'

echo '# SIGTERM to the run (a cancelled job) stops its server and drops its database'
reset
STUB_TAG=term SMOKE_DIR=$TMP/run-term STUB_SMOKE_SLEEP=30 setsid "$RUNSH" >"$TMP/term.log" 2>&1 & pt=$!
for _ in $(seq 100); do calls term | grep -q '^smoke' && break; sleep 0.1; done
ut=$(calls term | sed -n 's/^smoke \(\S*\) .*/\1/p')
kill -TERM -- "-$pt"
wait $pt; rt=$?
check 'terminated run exits 130' '[ $rt = 130 ]'
check 'terminated run: server stopped' '[ -n "$ut" ] && ! curl -s -o /dev/null --max-time 2 "$ut"'
check 'terminated run: drops its own database, lock released' \
  '[ -n "$(created term)" ] && [ "$(dropped term)" = "$(created term)" ] && [ "$(dbs)" = "fliks smoke_run " ] && [ ! -e "$TMP/run-term/.lock" ]'

if [ $fails -gt 0 ]; then
  for f in "$TMP"/*.log; do echo "== $f"; cat "$f"; done
  echo "== calls"; cat "$STUB_STATE/calls"
  echo "run.test.sh: $fails failure(s)"; exit 1
fi
echo 'run.test.sh: all passed'
