# HTTP parity

Scenarios replayed against `fliks-server`. A behaviour change edits the `expect`s it affects. CI runs all of it (`.github/workflows/parity.yml`, nightly, on a PR labelled `parity` or by hand; one job per mode and shard, not required): `PGHOST` set makes `run-all.sh` and the runner use the local `psql` and the `PG*` environment.
Locally it needs docker (a PostgreSQL container, `fliks-postgres-1` unless `PARITY_PG` names another), ffmpeg, python3 and `FLIKS_ENGINE_FIXTURES` (default `~/Documents/clement/code/fliks-engine/fixtures/probe`).

## Run everything

```bash
CARGO_TARGET_DIR=$HOME/Documents/clement/code/fliks/server/target/<worktree> server/parity/run-all.sh [filter]
# PARITY_MODES limits the modes (provider scenarios are `engine: down`: `up0` alone leaves their `expect`s stale);
# PARITY_SHARD=<k>/<n> runs the k-th of n size-balanced shares of the groups (CI); PARITY_ENGINE_VERSION=<x.y.z> tests another engine release than engine.lock
```

It builds Rust (parity feature) once, downloads the engine pinned in `engine.lock`, creates its own
`pall_*` databases, starts every stub and its own engine, runs each scenario group in each mode it needs
(engine up/down on the built-in default provider keys, engine stub for `markers`, engine up/down with the `tmdb-parity`/`tvdb-parity` keys), prints
one table and exits non-zero on any FAIL. Everything is torn down by process group on exit or
Ctrl-C; runtime dirs and logs are in `$CARGO_TARGET_DIR/run-all`. Needs docker (`fliks-postgres-1`), ffmpeg,
python3, node (the stubs). Reserved ports 4960-4999: 4960 arr stub, 4961 livetv fixture, 4962 emby stub, 4963 engine stub,
4964 provider stub (`stub.py`), 4965 engine, 4966 `fliks-server`. Media and fixtures live in
`$CARGO_TARGET_DIR/run-all/root` (`FLIKS_PARITY_ROOT`; the default `/tmp/fliks-parity` is what scenarios spell).

The sections below describe the pieces `run-all.sh` scripts, for debugging a single group or recording a new scenario.

```bash
./media-gen.sh      # tiny files under /tmp/fliks-parity (idempotent)
./seed/build.sh     # rebuilds template DB fliks_parity_tpl + seed/base.sql (drop the DBs freely); with PGHOST set it uses the local psql and writes no dump (CI)
# template from the committed dump only (no fixtures needed):
docker exec -i fliks-postgres-1 sh -c 'psql -U "$POSTGRES_USER" -qd postgres -c "DROP DATABASE IF EXISTS fliks_parity_tpl WITH (FORCE)" -c "CREATE DATABASE fliks_parity_tpl" && psql -U "$POSTGRES_USER" -qd fliks_parity_tpl' < seed/base.sql
# then bring it to the current schema (base.sql is only rebuilt by seed/build.sh):
DB_HOST=<postgres ip> DB_USERNAME=... DB_PASSWORD=... DB_NAME=fliks_parity_tpl cargo run -p fliks-server -- migrate
python3 external/stub.py 4964 &              # every run: the idle wait probes it (PARITY_STUB)
python3 external/livetv/server.py 4961 &     # livetv scenarios: PARITY_LIVETV=http://127.0.0.1:4961
```

From `server/`, with the `CARGO_*` env of `CLAUDE.md`:

```bash
cargo test -p fliks-server --test it parity::parity -- --ignored --nocapture 2>&1 | tail -40   # replay on :4849; PARITY_FILTER=<substring> [<substring>...]
PARITY_RECORD=1 cargo test -p fliks-server --test it parity::parity -- --ignored --nocapture   # fills only the steps without `expect`
```

Recording through the one command: `PARITY_RECORD=1 PARITY_MODES=up0 parity/run-all.sh <group>`. The run root is rewritten back to `/tmp/fliks-parity` when a scenario is saved.

Target (`fliks-server` alone on :4849, a scratch database reset as in the template step above):

```bash
export DB_NAME=fliks_parity PORT=4849 JWT_SECRET=parity-secret FLIKS_PLUGINS_DISABLED=1 FLIKS_DISABLE_CRON=1 FLIKS_DISABLE_SEARCH_CACHE=1 FLIKS_CONF_DIR=/tmp/fliks-parity/conf
export FLIKS_CAST_DIR=$PWD/public   # from server/
# engine up: also FLIKS_ENGINE_URL / FLIKS_ENGINE_TOKEN of the engine on :4860, and PARITY_HOST_TOKEN for the runner; engine down: neither
"$CARGO_TARGET_DIR"/debug/fliks-server
```

Record mode never overwrites an existing `expect`: edit it by hand in the PR that changes the behaviour.
A key added to the contract is recorded in the PR that adds it: `PARITY_RECORD=1 PARITY_MERGE=1` copies the keys of
the live body that an `expect` lacks and keeps its other values; a key that varies per run goes in the scenario's `ignore`.

- Actors log in as `<name>` / `<name>-pass` (`admin user readonly other manager`); `engine` sends Bearer `PARITY_HOST_TOKEN`.
- Group `tasks` (`scenarios/tasks/`, seed `tasks`, hand-written `expect`s: record only the steps that differ) pins `/api/tasks*` and the tasks half of `/api/system/activity`; group `commands` keeps its `expect`s as the oracle of the `/api/commands` projection over `tasks` (seed `commands`).
- Seed profiles: a scenario `"seed": "<name>"` other than `base` runs on `base` plus `seed/<name>.sql` (built once per run as `<tpl>_<name>`); `PARITY_DB` / `PARITY_TPL` rename the working and template databases so runs can be parallel. `media-query` adds 31 media, a `noread` actor and the catalog fixtures of `docs/spec/media-query.md`.
- Provider scenarios (any `"stub": true` step) need a target whose `plugin.fliks.tmdb.apiKey` and `plugin.fliks.tvdb.apiKey` settings are `tmdb-parity` and `tvdb-parity` (the recorded bodies carry that key; `run-all.sh` inserts them before that boot) and `external/stub.py`; run them with `PARITY_PROVIDERS=1` (only they run) and every other scenario on a target on the built-in default keys. Every mode starts the target with `FLIKS_PLUGIN_UPSTREAM_OVERRIDE` pointing the provider hosts (TMDB, TVDB, their image hosts and every book host, MusicBrainz, ListenBrainz and Cover Art Archive) at the stub, so nothing leaves loopback, the built-in default keys included; `stub.py` answers any book path with 404. The plugins emit the real `image.tmdb.org` and `artworks.thetvdb.com` URLs, which the override also routes for the image store (`image-store.md` rule 26); the live TV fixture's loopback logos are refused. `run-all.sh` boots the target once per mode on a scratch database and turns it into the template the runner recreates scenario databases from, so the bundled installs, their registrations and the keys survive every reset. The target runs with `FLIKS_PLUGINS_DISABLED=1`, which also skips the catalog refresh but spares the bundled providers.
- Step extras: `baseEnv` (the step goes to that env var's URL when it is set and non-empty, else to the target), `ignore` (step-level paths dropped from that step's body), `ignoreBody` (step-level: the body is not compared, e.g. an SSE step that only waits), `headers`, `auth` (`bearer|query`), `multipart` (`file`|`content`|`size` bytes, `filename`, `contentType`, `fields` text parts sent before the file), `sse` (`events`, `timeoutMs`, `after` sub-steps); scenario `unordered` (paths whose arrays are compared as sets).
- Scenario `fs`: rebuilds `/tmp/fliks-parity/<fsDir>` (default `s5-ingest/work`) before the steps (`{path, from}` copies a generated file, `{path, text}`, `{dir}`, `{link, to}`); `fsAfter` `{exists, absent}` checks the tree after them (write-path scenarios).
- `"engine": "up"|"down"|"stub"` on a scenario needs that engine state (`PARITY_ENGINE`, default `up`; others are skipped). `stub` is the markers detection: run `node parity/stubs/engine-stub.mjs 4963`, start the target with `FLIKS_ENGINE_URL=http://127.0.0.1:4963 FLIKS_ENGINE_TOKEN=stub` and `PARITY_ENGINE=stub PARITY_FILTER=scenarios/markers/`.
  Untagged scenarios must pass in both. `down`: the target without `FLIKS_ENGINE_URL`.
- Engine-up recordings use the dev-stack `engine` service via `docker compose run` (cargo watch on `../fliks-engine`),
  media mounted from `/tmp/fliks-parity`; `PARITY_HOST_TOKEN` is read from the engine's `GET /v1/config`.
- Sync points, never `sleepMs` for a wait: an SSE step whose `after` sub-steps cause the events; `retryMs` on a step (repeat it until its `expect` holds, at most that long, then fail on the last diff); `{"wait": "idle"|"busy"}`. Idle means: no stub request in flight (`/__inflight` of `PARITY_STUB` and of `PARITY_LIVETV` when set) and no running client query on the scenario DB, stable over two polls; an unreadable probe fails the run. Seeded active tasks (seeds `commands` and `tasks`) never settle, so the probe does not read the task list. Every run waits for idle before each reset, so no detached job reaches the next scenario's database; the reset also empties `<root>/data/backups`. `busy` is the same signal inverted (the two livetv `*-sync-409` scenarios rely on the fixture delay to keep it set). The remaining `sleepMs` are timers: `metadata/zz-breaker-open` (breaker cooldown), `livetv-live/livetv-zap` and `livetv-capacity-409` (channel idle plus slot release, see their `note`).
- Known limits: work that is invisible to every probe (e.g. an image resize in `spawn_blocking` between two awaits) can still outlive the idle wait; `after` sub-steps with `status: 0` or no `expect` (24 in `events/`, `importers/seerr-*`, `markers/detect-*`, `media-servers/import-*`, `provider-write/refresh-override-unresolvable`) are not checked, their expectations were never recorded (#1754).
- Only the DB is reset between scenarios: in-memory state (engine sessions, SSE, targets) persists, so scenarios close what they open.
- Subtitle scenarios (`scenarios/subtitles*`): generated media under `/tmp/fliks-parity/s6/subtitles-work` (scenario `fsDir`, seed `subtitles-work`). `scenarios/subtitles-provider/` needs the loopback stub (`PARITY_PROVIDERS=1`, `external/stub.py` serves a Subdl clone): the target is built with `--features parity` and gets `FLIKS_SUBTITLE_PROVIDERS_URL=<stub>`. Sync and OCR scenarios are `"engine": "up"`. The in-memory sync queue persists across scenarios: restart the target before a replay of `subtitles-provider`.
- Plugin scenarios (`scenarios/plugins/`, plugin-free only, `plugins.md` Vectors/parity): `FLIKS_PLUGINS_DISABLED=1`, `PARITY_ENGINE=up` (no engine is needed). The base seed carries catalog source #1, so the scenarios create and edit source #2; the refresh scenario points at `https://127.0.0.1:1` (`network-error`, no network).

## Released-client smoke

Parity compares bodies; it cannot see a released client choke on a body that still matches its recorded shape (a dropped field read as `e.failed.length`). `client-smoke/` builds the web client of the latest release tag (`build-client.sh`, `npm ci` and the production build from `git archive`), serves it from HEAD `fliks-server` (`SERVE_STATIC_PATH`, as the image does) on `base.sql` + `seed/wire.sql`, and drives headless Chrome over CDP (`smoke.mjs`, no dependency) through the home, detail (movie, series, episode, book, a searched wanted movie), requests, acquisition and admin settings routes. It fails on uncaught exceptions, `console.error`, `/api` responses of 4xx/5xx not listed in `EXPECTED`, a seed fixture its API lookup does not return, and a route that does not land on itself (a redirect, the not-found page, a detail page without its title); waits are network-idle, never sleeps. Routes only some released clients have (`VERSIONED`, since or until a tag) are skipped and listed by name for the others (`SMOKE_TAG`, or the tag it built; with no tag, all of them). Like `run-all.sh`, whose port 4966 it shares, the run checks its prerequisites and that port before it drops or creates anything: a second run stops there and leaves the `smoke_run` database of the first alone. `.github/workflows/client-smoke.yml` runs nightly, on a PR labelled `parity` and by hand, not required; a failure uploads the screenshots and `errors.json`, and the harness's own tests (`client-smoke/test/`: the port check, and `smoke.mjs` on a fake client in Chrome) run after the smoke, whatever its result.

```bash
cargo build -p fliks-server    # from server/
PARITY_PG=<postgres container> CHROME=chromium client-smoke/run.sh   # SMOKE_TAG=v7.3.1, SMOKE_CLIENT=<built dir>, SMOKE_BIN=<binary> to reuse builds; PGHOST for a local psql
client-smoke/test/run.test.sh && CHROME=chromium node client-smoke/test/smoke.test.mjs   # the harness's own tests, no database
```
