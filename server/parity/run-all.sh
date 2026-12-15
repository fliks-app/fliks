#!/usr/bin/env bash
# One command for the whole parity suite: builds, starts every stub/fixture/engine/target it needs, runs each
# scenario group in each mode, prints one table, tears everything down. Usage: server/parity/run-all.sh [filter]
# Ports 4960-4999 are reserved: 4960 arr stub, 4961 livetv fixture, 4962 emby stub, 4963 engine stub,
# 4964 provider stub, 4965 engine, 4966 fliks-server.
set -uo pipefail

SERVER=$(cd "$(dirname "$0")/.." && pwd)
ROOT=$(dirname "$SERVER")
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$SERVER/target}
export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-4} SQLX_OFFLINE=true
RUN=$CARGO_TARGET_DIR/run-all
export FLIKS_PARITY_ROOT=$RUN/root # media and fixtures of this run only; other runs keep /tmp/fliks-parity
DBPFX=${PARITY_DB_PREFIX:-pall_}
HEAVY=${HEAVY-fliks-heavy} # HEAVY= runs cargo unwrapped (CI)
FILTER=$* # scenario path substrings, any of which selects a scenario
# PARITY_SHARD=<k>/<n>: the scenario group directories dealt onto n shards by size (largest first); this run takes shard k
if [ -n "${PARITY_SHARD:-}" ]; then
  FILTER=$(for d in "$SERVER"/parity/scenarios/*/; do echo "$(find "$d" -name '*.json' | wc -l) $(basename "$d")"; done |
    LC_ALL=C sort -k1,1nr -k2 | awk -v k="${PARITY_SHARD%/*}" -v n="${PARITY_SHARD#*/}" \
      '{ m = 1; for (i = 2; i <= n; i++) if (load[i] < load[m]) m = i; load[m] += $1; if (m == k) printf "scenarios/%s/ ", $2 }')
fi
# PGHOST set (CI): the PostgreSQL the PG* env names, local psql. Else the PARITY_PG container, psql inside it.
export PARITY_PG=${PARITY_PG:-fliks-postgres-1}
P_ARR=4960 P_LIVETV=4961 P_EMBY=4962 P_ESTUB=4963 P_PROV=4964 P_ENGINE=4965 P_TARGET=4966
PIDS=()

log() { echo "[run-all] $*" >&2; }
die() { log "$*"; exit 2; }

if [ -n "${PGHOST:-}" ]; then
  psql_admin() { psql -v ON_ERROR_STOP=1 -q "$@"; }
else
  psql_admin() { docker exec -i "$PARITY_PG" sh -c 'psql -U "$POSTGRES_USER" -v ON_ERROR_STOP=1 -q "$@"' _ "$@"; }
fi

stop_all() {
  local p
  for p in "${PIDS[@]:-}"; do [ -n "$p" ] && kill -TERM -- "-$p" 2>/dev/null; done
  sleep 1
  for p in "${PIDS[@]:-}"; do [ -n "$p" ] && kill -KILL -- "-$p" 2>/dev/null; done
  PIDS=()
}
cleanup() {
  trap - EXIT INT TERM
  stop_all
  psql_admin -d postgres -At -c "SELECT datname FROM pg_database WHERE datname LIKE '${DBPFX//_/\\_}%'" 2>/dev/null |
    while read -r d; do psql_admin -d postgres -c "DROP DATABASE IF EXISTS \"$d\" WITH (FORCE)" </dev/null 2>/dev/null; done
}
trap 'exit 130' INT TERM

# start <name> <cwd> <cmd...>: own process group (setsid), no inherited lock fd; the group id is recorded for teardown.
start() {
  local name=$1 dir=$2; shift 2
  (cd "$dir" && exec setsid "$@" >"$RUN/$name.log" 2>&1 3>&- </dev/null) &
  PIDS+=($!)
}
wait_http() { # wait_http <url> [seconds]: any answer but a refused connection or the boot 503 (boot.rs)
  local i code
  for i in $(seq "${2:-60}"); do
    code=$(curl -s -o /dev/null -w '%{http_code}' "$1") && [ "$code" != 000 ] && [ "$code" != 503 ] && return 0
    sleep 1
  done
  return 1
}

# ---- preconditions ----
for t in ffmpeg python3 node curl sha256sum ss; do command -v "$t" >/dev/null || die "missing tool: $t"; done
if [ -n "${PGHOST:-}" ]; then
  command -v psql >/dev/null || die "missing tool: psql"
  psql_admin -d postgres -c 'SELECT 1' >/dev/null || die "PostgreSQL $PGHOST is not reachable"
else
  command -v docker >/dev/null || die "missing tool: docker"
  docker exec "$PARITY_PG" true 2>/dev/null || die "docker container $PARITY_PG is not running"
fi
for p in $P_ARR $P_LIVETV $P_EMBY $P_ESTUB $P_PROV $P_ENGINE $P_TARGET; do
  ss -ltn | grep -q "[:.]$p " && die "port $p is in use (4960-4999 are reserved for run-all.sh)"
done
trap cleanup EXIT # only now: a second run stopped by the port check must not drop the first run's databases
mkdir -p "$RUN"
[ -n "${PGHOST:-}" ] || export PATH=$SERVER/parity/bin:$PATH # pg_dump/psql run inside the postgres container
rm -rf "$RUN"/{target-*,*.log}

# ---- build once ----
# PARITY_PREBUILT=<dir> holding fliks-server and it (the parity runner): CI shards reuse one build job's binaries
if [ -n "${PARITY_PREBUILT:-}" ]; then
  BIN=$PARITY_PREBUILT/fliks-server TESTEXE=$PARITY_PREBUILT/it
  [ -x "$BIN" ] && [ -x "$TESTEXE" ] || die "PARITY_PREBUILT lacks fliks-server or it"
else
  log "building fliks-server (parity feature) and the parity runner"
  (cd "$SERVER" && $HEAVY cargo build -p fliks-server --features parity) || die "cargo build failed"
  TESTEXE=$(cd "$SERVER" && $HEAVY cargo test -p fliks-server --features parity --test it --no-run --message-format=json 2>/dev/null |
    python3 -c 'import sys,json
for l in sys.stdin:
    try: m=json.loads(l)
    except ValueError: continue
    if m.get("executable") and m.get("target",{}).get("name")=="it": print(m["executable"])' | tail -1)
  [ -x "$TESTEXE" ] || die "parity runner binary not found"
  BIN=$CARGO_TARGET_DIR/debug/fliks-server
fi

# ---- engine: the pinned release, checked against engine.lock ----
ENGVER=${PARITY_ENGINE_VERSION:-$(sed -n 's/^version=//p' "$ROOT/engine.lock")}
ENGSHA=$(sed -n 's/^sha256_linux_x64=//p' "$ROOT/engine.lock")
ENGURL=https://github.com/fliks-app/engine/releases/download/v$ENGVER
# another version (PARITY_ENGINE_VERSION) is checked against the sha256 published with that release
[ "$ENGVER" = "$(sed -n 's/^version=//p' "$ROOT/engine.lock")" ] || ENGSHA=$(curl -fsSL --retry 5 --retry-all-errors "$ENGURL/fliks-engine-linux-x64.sha256" | cut -d' ' -f1)
ENGBIN=$CARGO_TARGET_DIR/engine-$ENGVER
if [ ! -x "$ENGBIN" ]; then
  log "downloading engine v$ENGVER"
  curl -fsSL --retry 5 --retry-all-errors -o "$ENGBIN.tmp" "$ENGURL/fliks-engine-linux-x64" || die "engine download failed"
  [ "$(sha256sum "$ENGBIN.tmp" | cut -d' ' -f1)" = "$ENGSHA" ] || die "engine sha256 differs from engine.lock"
  chmod +x "$ENGBIN.tmp" && mv "$ENGBIN.tmp" "$ENGBIN"
fi

# ---- media, database template (builtin C.UTF-8: text order and case folding do not follow the image's libc) ----
"$SERVER/parity/media-gen.sh" || die "media-gen failed"
TPL=${DBPFX}tpl
DB=${DBPFX}run
psql_admin -d postgres -c "DROP DATABASE IF EXISTS $TPL WITH (FORCE)" -c "DROP DATABASE IF EXISTS $DB WITH (FORCE)" -c "CREATE DATABASE $TPL TEMPLATE template0 ENCODING 'UTF8' LOCALE_PROVIDER builtin BUILTIN_LOCALE 'C.UTF-8' LOCALE 'C.UTF-8'" || die "template db"
sed "s|/tmp/fliks-parity|$FLIKS_PARITY_ROOT|g" "$SERVER/parity/seed/base.sql" | psql_admin -d "$TPL" >/dev/null || die "base.sql"
if [ -n "${PGHOST:-}" ]; then
  DBHOST=$PGHOST DBPORT=${PGPORT:-5432} DBUSER=$PGUSER DBPASS=${PGPASSWORD:-}
else
  DBHOST=$(docker inspect -f '{{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}' "$PARITY_PG") DBPORT=5432
  DBUSER=$(docker exec "$PARITY_PG" sh -c 'printf %s "$POSTGRES_USER"')
  DBPASS=$(docker exec "$PARITY_PG" sh -c 'printf %s "$POSTGRES_PASSWORD"')
fi
# scenario databases are copies of the template: bring it to the current schema once
env -u DATABASE_URL DB_HOST=$DBHOST DB_PORT=$DBPORT DB_USERNAME=$DBUSER DB_PASSWORD=$DBPASS DB_NAME=$TPL "$BIN" migrate || die "migrating the template"
"$SERVER/parity/seed/image-keys.sh" | psql_admin -d "$TPL" >/dev/null || die "image key pads"

# ---- stubs that live for the whole run ----
start arr-stub "$SERVER/parity/stubs" env ARR_STUB_PORT=$P_ARR node arr-stub.mjs
start emby-stub "$SERVER/parity/stubs" node emby-stub.mjs $P_EMBY
start engine-stub "$SERVER/parity/stubs" node engine-stub.mjs $P_ESTUB
start provider-stub "$SERVER/parity/external" python3 stub.py $P_PROV
start livetv-fixture "$SERVER/parity/external/livetv" python3 server.py $P_LIVETV
for p in $P_ARR $P_EMBY $P_ESTUB $P_PROV $P_LIVETV; do wait_http "http://127.0.0.1:$p/" 20 || die "stub on $p did not start (see $RUN/*.log)"; done

# ---- modes ----
SUMMARY=()
FAILED=0
run_mode() { # run_mode <engine up|down|stub> <providers 0|1> <filter>
  local engine=$1 prov=$2 filter=$3 tag=$1/prov$2 d=$RUN/target-$1-$2
  local ENG_URL="" ENG_TOK="" HOST_TOK=""
  log "mode engine=$engine providers=$prov"
  rm -rf "$d" "$FLIKS_PARITY_ROOT/data"; mkdir -p "$d"/{conf,cache,runtime}
  "$SERVER/parity/media-gen.sh" || { SUMMARY+=("$tag|ERROR|0|0|media-gen"); FAILED=1; return; }
  case $engine in
    up)
      mkdir -p "$d/engine"
      start "engine-$1-$2" "$d" env FLIKS_ENGINE_TOKEN=pall-engine ENGINE_DATA_DIR="$d/engine/data" \
        FLIKS_CACHE_DIR="$d/engine/cache" FLIKS_TRANSCODE_DIR="$d/engine/transcode" "$ENGBIN" --listen 127.0.0.1:$P_ENGINE
      wait_http "http://127.0.0.1:$P_ENGINE/v1/hello" 20 || { log "engine did not start"; SUMMARY+=("$tag|ERROR|0|0|engine"); FAILED=1; stop_all_but_stubs; return; }
      ENG_URL=http://127.0.0.1:$P_ENGINE ENG_TOK=pall-engine ;;
    stub) ENG_URL=http://127.0.0.1:$P_ESTUB ENG_TOK=stub ;;
  esac
  local penv=(DB_HOST=$DBHOST DB_PORT=$DBPORT DB_USERNAME=$DBUSER DB_PASSWORD=$DBPASS DB_NAME=$DB
    PORT=$P_TARGET JWT_SECRET=parity-secret FLIKS_PLUGINS_DISABLED=1 FLIKS_DISABLE_UPDATE_CHECK=1 FLIKS_DISABLE_CRON=1 FLIKS_DISABLE_SEARCH_CACHE=1 FLIKS_SKIP_PRE_MIGRATION_BACKUP=1
    FLIKS_CAST_DIR="$ROOT/server/public" RUST_LOG=info
    FLIKS_CONF_DIR="$d/conf" FLIKS_DATA_DIR="$FLIKS_PARITY_ROOT/data" FLIKS_CACHE_DIR="$d/cache" FLIKS_RUNTIME_DIR="$d/runtime"
    FLIKS_ENGINE_URL=$ENG_URL FLIKS_ENGINE_TOKEN=$ENG_TOK)
  # provider hosts are the stub in every mode, so a keyless run never leaves loopback (rule 59)
  local S=http://127.0.0.1:$P_PROV over
  over=api.themoviedb.org=$S/tmdb,api4.thetvdb.com=$S/tvdb,thexem.info=$S/xem,image.tmdb.org=$S/img,artworks.thetvdb.com=$S/tvdb-art,musicbrainz.org=$S/mb,api.listenbrainz.org=$S/lb,coverartarchive.org=$S/caa
  for h in openlibrary.org covers.openlibrary.org archive.org www.googleapis.com books.google.com catalogue.bnf.fr \
    api.audnex.us m.media-amazon.com images-na.ssl-images-amazon.com api.audible.com api.audible.fr api.audible.de api.audible.co.uk \
    api.audible.it api.audible.es api.audible.ca api.audible.com.au api.audible.co.jp api.audible.in; do over+=,$h=$S/books; done
  penv+=(FLIKS_PLUGIN_UPSTREAM_OVERRIDE=$over FLIKS_SUBTITLE_PROVIDERS_URL=$S)
  psql_admin -d postgres -c "DROP DATABASE IF EXISTS $DB WITH (FORCE)" -c "CREATE DATABASE $DB TEMPLATE $TPL"
  [ "$prov" = 1 ] && psql_admin -d "$DB" -c "INSERT INTO app_settings (key, value) VALUES ('plugin.fliks.tmdb.apiKey', 'tmdb-parity'), ('plugin.fliks.tvdb.apiKey', 'tvdb-parity')"
  # The runner recreates the database from a template, so the template holds what a first boot writes
  # (bundled installs, registrations) and the keys: one boot, then the database becomes the template.
  local tenv=(env -u TMDB_API_KEY -u TVDB_API_KEY -u DATABASE_URL -u INVOCATION_ID -u pm_id -u FLIKS_SUPERVISED "${penv[@]}" "$BIN")
  start "prime-$1-$2" "$d" "${tenv[@]}"
  local prime=${PIDS[-1]}
  wait_http "http://127.0.0.1:$P_TARGET/api/auth/login" 90 || { log "priming boot failed, see $RUN/prime-$1-$2.log"; SUMMARY+=("$tag|ERROR|0|0|prime"); FAILED=1; stop_all_but_stubs; return; }
  kill -TERM -- "-$prime" 2>/dev/null; sleep 2; kill -KILL -- "-$prime" 2>/dev/null
  unset 'PIDS[-1]'
  # the boot import markers and the boot's task rows are not part of the seeded state: drop them and rewind the sequences
  psql_admin -d "$DB" -c "DELETE FROM tasks" -c "SELECT setval(pg_get_serial_sequence('tasks', 'id'), 1, false)" -c "DELETE FROM app_settings WHERE key IN ('metadata.env_keys_imported', 'streaming.env_limits_imported')" -c "SELECT setval(pg_get_serial_sequence('app_settings', 'id'), (SELECT max(id) FROM app_settings))" >/dev/null
  local PTPL=${DBPFX}tplp
  psql_admin -d postgres -c "DROP DATABASE IF EXISTS $PTPL WITH (FORCE)" -c "CREATE DATABASE $PTPL TEMPLATE $DB" -c "DROP DATABASE $DB WITH (FORCE)" -c "CREATE DATABASE $DB TEMPLATE $PTPL"
  start "target-$1-$2" "$d" "${tenv[@]}"
  if ! wait_http "http://127.0.0.1:$P_TARGET/api/auth/login" 90; then
    log "target did not start, see $RUN/target-$1-$2.log"; SUMMARY+=("$tag|ERROR|0|0|target"); FAILED=1
    stop_all_but_stubs; return
  fi
  if [ "$engine" = up ]; then
    sleep 2
    HOST_TOK=$(curl -s -H "Authorization: Bearer $ENG_TOK" "$ENG_URL/v1/config" |
      python3 -c 'import sys,json;d=json.load(sys.stdin);print(d.get("hostToken") or d.get("host_token") or "")')
  fi
  local out=$RUN/result-$1-$2.log
  # own group like the stubs: a background job ignores SIGINT, so Ctrl-C alone would orphan it
  (cd "$SERVER" && exec setsid env CARGO_MANIFEST_DIR="$SERVER/crates/server" PARITY_TARGET=http://127.0.0.1:$P_TARGET PARITY_DB=$DB PARITY_TPL=$PTPL \
    PARITY_ENGINE=$engine PARITY_PROVIDERS=$prov PARITY_STUB=http://127.0.0.1:$P_PROV PARITY_HOST_TOKEN="$HOST_TOK" \
    PARITY_FRONT=$ENG_URL PARITY_LIVETV=http://127.0.0.1:$P_LIVETV PARITY_FILTER="$filter" \
    "$TESTEXE" parity::parity --ignored --nocapture) >"$out" 2>&1 3>&- </dev/null &
  PIDS+=($!)
  wait $!
  local rc=$? line ok failed skipped
  line=$(grep -E '^parity: [0-9]+ passed' "$out" | tail -1)
  ok=$(sed -n 's/^parity: \([0-9]*\) passed.*/\1/p' <<<"$line"); failed=$(sed -n 's/.* \([0-9]*\) failed.*/\1/p' <<<"$line")
  skipped=$(sed -n 's/.* \([0-9]*\) skipped.*/\1/p' <<<"$line")
  if [ -z "$line" ]; then SUMMARY+=("$tag|ERROR|0|0|runner crashed rc=$rc"); FAILED=1
  else
    SUMMARY+=("$tag|$ok|${failed:-0}|${skipped:-0}|")
    [ "${failed:-0}" != 0 ] || [ "$rc" != 0 ] && FAILED=1
  fi
  grep -E '^FAIL' "$out" | cut -c1-400 >&2
  stop_all_but_stubs
}

# keeps the long-lived stubs (first 5 pids), stops the per-mode engine/target
stop_all_but_stubs() {
  local keep=("${PIDS[@]:0:5}") p
  for p in "${PIDS[@]:5}"; do kill -TERM -- "-$p" 2>/dev/null; done
  sleep 1
  for p in "${PIDS[@]:5}"; do kill -KILL -- "-$p" 2>/dev/null; done
  PIDS=("${keep[@]}")
}

# PARITY_MODES limits the modes, e.g. "up0 down1" (default: all)
want() { [[ " ${PARITY_MODES:-up0 down0 stub0 up1 down1} " == *" $1 "* ]]; }
want up0 && run_mode up 0 "$FILTER"
want down0 && run_mode down 0 "$FILTER"
want stub0 && run_mode stub 0 "${FILTER:-scenarios/markers/}"
want up1 && run_mode up 1 "$FILTER"
want down1 && run_mode down 1 "$FILTER"

echo
printf '%-14s %8s %8s %8s  %s\n' MODE PASSED FAILED SKIPPED NOTE
for r in "${SUMMARY[@]}"; do IFS='|' read -r a b c d e <<<"$r"; printf '%-14s %8s %8s %8s  %s\n' "$a" "$b" "$c" "$d" "$e"; done
echo "logs: $RUN"
[ "$FAILED" = 0 ] && echo "parity: ALL GREEN" || echo "parity: FAILURES"
exit $FAILED
