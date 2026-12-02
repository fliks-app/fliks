#!/usr/bin/env bash
# Released-client smoke: the web client of the latest release against this checkout's fliks-server on the `wire` seed,
# driven by headless Chrome; fails on JS errors and unexpected /api failures (see parity/README.md).
# Env: SMOKE_BIN (fliks-server binary), SMOKE_CLIENT (built client dir, default: build the latest release into $RUN/web),
# SMOKE_TAG, SMOKE_DIR, SMOKE_PORT, CHROME, PGHOST/PGUSER/PGPASSWORD (CI) or PARITY_PG (docker container, local).
# Each run owns its SMOKE_DIR (locked), a free port and a database it creates under a unique name; it drops only that one.
set -uo pipefail

SERVER=$(cd "$(dirname "$0")/../.." && pwd)
ROOT=$(dirname "$SERVER")
HERE=$(cd "$(dirname "$0")" && pwd)
RUN=${SMOKE_DIR:-$SERVER/target/client-smoke}
BIN=${SMOKE_BIN:-$SERVER/target/debug/fliks-server}
PIDS=()
LOCKED='' DB_CREATED=''

log() { echo "[client-smoke] $*" >&2; }
die() { log "$*"; exit 2; }
if [ -n "${PGHOST:-}" ]; then
  psql_admin() { psql -v ON_ERROR_STOP=1 -q "$@"; }
else
  PARITY_PG=${PARITY_PG:-fliks-postgres-1}
  psql_admin() { docker exec -i "$PARITY_PG" sh -c 'psql -U "$POSTGRES_USER" -v ON_ERROR_STOP=1 -q "$@"' _ "$@"; }
fi
cleanup() {
  trap - EXIT
  local p i
  for p in "${PIDS[@]:-}"; do
    [ -n "$p" ] || continue
    kill -TERM -- "-$p" 2>/dev/null
    for i in $(seq 50); do kill -0 "$p" 2>/dev/null || break; sleep 0.2; done
    kill -KILL -- "-$p" 2>/dev/null
  done
  if [ -n "$DB_CREATED" ]; then
    psql_admin -d postgres -c "DROP DATABASE IF EXISTS $DB WITH (FORCE)" </dev/null || log "could not drop $DB, drop it by hand"
  fi
  if [ -n "$LOCKED" ] && [ "$(cat "$RUN/.lock/pid" 2>/dev/null)" = "$$" ]; then
    rm -f "$RUN/.lock/pid"; rmdir "$RUN/.lock"
  fi
}
trap cleanup EXIT
trap 'exit 130' INT TERM

# ---- preflight: nothing is created or dropped before it passes ----
[ -x "$BIN" ] || die "fliks-server not found at $BIN (cargo build -p fliks-server, or SMOKE_BIN)"
for c in node curl setsid; do command -v "$c" >/dev/null || die "$c not found"; done
for f in "$SERVER/parity/media-gen.sh" "$SERVER/parity/seed/base.sql" "$SERVER/parity/seed/wire.sql"; do
  [ -f "$f" ] || die "missing $f"
done
[ -z "${SMOKE_CLIENT:-}" ] || [ -f "$SMOKE_CLIENT/index.html" ] || die "no index.html in $SMOKE_CLIENT"
if [ -n "${PGHOST:-}" ]; then
  command -v psql >/dev/null || die "psql not found"
  DBHOST=$PGHOST DBPORT=${PGPORT:-5432} DBUSER=${PGUSER:-} DBPASS=${PGPASSWORD:-}
else
  command -v docker >/dev/null || die "docker not found (or set PGHOST)"
  [ "$(docker inspect -f '{{.State.Running}}' "$PARITY_PG" 2>/dev/null)" = true ] || die "postgres container $PARITY_PG is not running"
  DBHOST=$(docker inspect -f '{{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}' "$PARITY_PG") DBPORT=5432
  DBUSER=$(docker exec "$PARITY_PG" sh -c 'printf %s "$POSTGRES_USER"')
  DBPASS=$(docker exec "$PARITY_PG" sh -c 'printf %s "$POSTGRES_PASSWORD"')
fi

# ---- per-run resources ----
mkdir -p "$RUN" || die "cannot create $RUN"
mkdir "$RUN/.lock" 2>/dev/null && LOCKED=1 ||
  die "$RUN is in use by pid $(cat "$RUN/.lock/pid" 2>/dev/null || echo '?'): set SMOKE_DIR, or remove a stale $RUN/.lock"
echo $$ >"$RUN/.lock/pid"
export FLIKS_PARITY_ROOT=$RUN/root

TAG=${SMOKE_TAG:-}
if [ -z "${SMOKE_CLIENT:-}" ]; then
  "$HERE/build-client.sh" "$RUN/web" ${SMOKE_TAG:-} || die "client build failed"
  SMOKE_CLIENT=$RUN/web/client/dist/client/browser
  TAG=$(cat "$RUN/web/tag")
  [ -f "$SMOKE_CLIENT/index.html" ] || die "no index.html in $SMOKE_CLIENT"
fi

PORT=${SMOKE_PORT:-$(node -e 'const s = require("net").createServer().listen(0, "127.0.0.1", () => { console.log(s.address().port); s.close(); })')}
[ -n "$PORT" ] || die "no free port"

# ---- database: base dump, current schema, then the wire delta ----
"$SERVER/parity/media-gen.sh" || die "media-gen failed"
DB=smoke_$(date +%s)_$$_$RANDOM
log "database $DB, port $PORT, dir $RUN"
# no IF NOT EXISTS: a name this run did not create is never adopted, so never dropped
psql_admin -d postgres -c "CREATE DATABASE $DB TEMPLATE template0 ENCODING 'UTF8' LOCALE_PROVIDER builtin BUILTIN_LOCALE 'C.UTF-8' LOCALE 'C.UTF-8'" </dev/null &&
  DB_CREATED=1 || die "create db $DB"
sed "s|/tmp/fliks-parity|$FLIKS_PARITY_ROOT|g" "$SERVER/parity/seed/base.sql" | psql_admin -d "$DB" >/dev/null || die "base.sql"
penv=(DB_HOST=$DBHOST DB_PORT=$DBPORT DB_USERNAME=$DBUSER DB_PASSWORD=$DBPASS DB_NAME=$DB
  PORT=$PORT JWT_SECRET=smoke-secret FLIKS_PLUGINS_DISABLED=1 FLIKS_DISABLE_UPDATE_CHECK=1 FLIKS_DISABLE_CRON=1
  FLIKS_DISABLE_SEARCH_CACHE=1 FLIKS_SKIP_PRE_MIGRATION_BACKUP=1 RUST_LOG=info
  FLIKS_CAST_DIR="$ROOT/server/public" SERVE_STATIC_PATH="$SMOKE_CLIENT"
  FLIKS_CONF_DIR="$RUN/conf" FLIKS_DATA_DIR="$FLIKS_PARITY_ROOT/data" FLIKS_CACHE_DIR="$RUN/cache" FLIKS_RUNTIME_DIR="$RUN/runtime")
mkdir -p "$RUN"/{conf,cache,runtime}
env -u DATABASE_URL "${penv[@]}" "$BIN" migrate || die "migrate"
sed "s|/tmp/fliks-parity|$FLIKS_PARITY_ROOT|g" "$SERVER/parity/seed/wire.sql" | psql_admin -d "$DB" >/dev/null || die "wire.sql"

# ---- server (the client is served by it, as in the image) ----
curl -s -o /dev/null --max-time 2 "http://127.0.0.1:$PORT/" && die "port $PORT is already in use"
(exec setsid env -u DATABASE_URL "${penv[@]}" "$BIN" >"$RUN/server.log" 2>&1 3>&- </dev/null) &
PIDS+=($!)
# an answer counts only once our server logged its own listen on the port, so a foreign listener cannot pass
for _ in $(seq 90); do
  kill -0 "${PIDS[0]}" 2>/dev/null || die "server exited, see $RUN/server.log"
  grep -Eq "listening on [^ ]*:$PORT([^0-9]|\$)" "$RUN/server.log" &&
    code=$(curl -s -o /dev/null -w '%{http_code}' "http://127.0.0.1:$PORT/api/auth/login") && [ "$code" != 000 ] && [ "$code" != 503 ] && break
  sleep 1
done
[ "${code:-000}" != 000 ] && [ "$code" != 503 ] || die "server did not start, see $RUN/server.log"
kill -0 "${PIDS[0]}" 2>/dev/null || die "server exited, see $RUN/server.log"

log "client ${TAG:-$SMOKE_CLIENT}"
SMOKE_URL=http://127.0.0.1:$PORT SMOKE_OUT=$RUN/out SMOKE_CLIENT_TAG=$TAG node "$HERE/smoke.mjs"
