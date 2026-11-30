#!/usr/bin/env bash
# Released-client smoke: the web client of the latest release against this checkout's fliks-server on the `wire` seed,
# driven by headless Chrome; fails on JS errors and unexpected /api failures (see parity/README.md).
# Env: SMOKE_BIN (fliks-server binary), SMOKE_CLIENT (built client dir, default: build the latest release into $RUN/web),
# SMOKE_TAG, SMOKE_DIR, CHROME, PGHOST/PGUSER/PGPASSWORD (CI) or PARITY_PG (docker container, local).
set -uo pipefail

SERVER=$(cd "$(dirname "$0")/../.." && pwd)
ROOT=$(dirname "$SERVER")
RUN=${SMOKE_DIR:-$SERVER/target/client-smoke}
BIN=${SMOKE_BIN:-$SERVER/target/debug/fliks-server}
PORT=4966
DB=smoke_run
export FLIKS_PARITY_ROOT=$RUN/root
PIDS=()
mkdir -p "$RUN"

log() { echo "[client-smoke] $*" >&2; }
die() { log "$*"; exit 2; }
if [ -n "${PGHOST:-}" ]; then
  psql_admin() { psql -v ON_ERROR_STOP=1 -q "$@"; }
  DBHOST=$PGHOST DBPORT=${PGPORT:-5432} DBUSER=$PGUSER DBPASS=${PGPASSWORD:-}
else
  PARITY_PG=${PARITY_PG:-fliks-postgres-1}
  psql_admin() { docker exec -i "$PARITY_PG" sh -c 'psql -U "$POSTGRES_USER" -v ON_ERROR_STOP=1 -q "$@"' _ "$@"; }
  DBHOST=$(docker inspect -f '{{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}' "$PARITY_PG") DBPORT=5432
  DBUSER=$(docker exec "$PARITY_PG" sh -c 'printf %s "$POSTGRES_USER"')
  DBPASS=$(docker exec "$PARITY_PG" sh -c 'printf %s "$POSTGRES_PASSWORD"')
fi
cleanup() {
  trap - EXIT
  local p
  for p in "${PIDS[@]:-}"; do [ -n "$p" ] && kill -TERM -- "-$p" 2>/dev/null; done
  psql_admin -d postgres -c "DROP DATABASE IF EXISTS $DB WITH (FORCE)" 2>/dev/null </dev/null
}
trap cleanup EXIT
trap 'exit 130' INT TERM

[ -x "$BIN" ] || die "fliks-server not found at $BIN (cargo build -p fliks-server, or SMOKE_BIN)"
if [ -z "${SMOKE_CLIENT:-}" ]; then
  "$(dirname "$0")/build-client.sh" "$RUN/web" ${SMOKE_TAG:-} || die "client build failed"
  SMOKE_CLIENT=$RUN/web/client/dist/client/browser
fi
[ -f "$SMOKE_CLIENT/index.html" ] || die "no index.html in $SMOKE_CLIENT"

# ---- database: base dump, current schema, then the wire delta ----
"$SERVER/parity/media-gen.sh" || die "media-gen failed"
psql_admin -d postgres -c "DROP DATABASE IF EXISTS $DB WITH (FORCE)" -c "CREATE DATABASE $DB TEMPLATE template0 ENCODING 'UTF8' LOCALE_PROVIDER builtin BUILTIN_LOCALE 'C.UTF-8' LOCALE 'C.UTF-8'" || die "create db"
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
(exec setsid env -u DATABASE_URL "${penv[@]}" "$BIN" >"$RUN/server.log" 2>&1 3>&- </dev/null) &
PIDS+=($!)
for _ in $(seq 90); do
  code=$(curl -s -o /dev/null -w '%{http_code}' "http://127.0.0.1:$PORT/api/auth/login") && [ "$code" != 000 ] && [ "$code" != 503 ] && break
  sleep 1
done
[ "${code:-000}" != 000 ] && [ "$code" != 503 ] || die "server did not start, see $RUN/server.log"

log "client $(cat "$RUN/web/tag" 2>/dev/null || echo "$SMOKE_CLIENT")"
SMOKE_URL=http://127.0.0.1:$PORT SMOKE_OUT=$RUN/out node "$(dirname "$0")/smoke.mjs"
