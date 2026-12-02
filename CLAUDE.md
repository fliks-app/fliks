# Fliks

## Comments

- Keep them short and rare. Comment only what the code can't say: a non-obvious constraint, a why.
- No verbose block comments, no restating the next line, no narrating a past bug — that belongs in the commit message.

## Engine

- The video/streaming engine lives in github.com/fliks-app/engine; its protocol is that repo's `PROTOCOL.md`.
- Background media jobs (sprites, keyframe scan, intro fingerprint, subtitle extraction) are engine jobs, run through the engine client in `server/crates/server/src/engine/`.
- Bump it with `scripts/bump-engine.sh <version>`, which rewrites `engine.lock` (version + sha256 per platform, for the desktop bundles, and the image's jellyfin-ffmpeg release, for parity), the `ENGINE_IMAGE` default in the `Dockerfile` (`ghcr.io/fliks-app/engine:<version>@sha256:<digest>`) and the `fliks-engine-core` tag of `server/crates/server/Cargo.toml` (and both `Cargo.lock`); `engine-lock.yml` fails a PR where they disagree.
- The image is built `FROM` the engine image (`ARG ENGINE_IMAGE`): ffmpeg, mkvmerge, fpcalc, OpenCL and the `fliks-engine` binary are defined in the engine repo, not here. Test an unreleased engine with `--build-arg ENGINE_IMAGE=ghcr.io/fliks-app/engine:main` (or the `engine_image` input of the publish workflow).
- The dev stack (`docker-compose.dev.example.yml`) mirrors production: the engine (`../fliks-engine`, cargo watch) is the front door on :3000 and forwards to `server` (`fliks-server`, cargo watch on `server/`, :3001), the whole HTTP API. The dev `server` builds against that same engine checkout through a Cargo patch kept in the container, with a container-private `Cargo.lock` (`resolver.lockfile-path`, reseeded from `server/Cargo.lock` at each rebuild), so `server/Cargo.lock` stays clean.
- The dev stack runs `docker-compose.dev.example.yml` itself, never a copy: `.env` sets `COMPOSE_FILE=docker-compose.dev.example.yml:docker-compose.local.yml`, and only local differences live in the gitignored `docker-compose.local.yml`.
- Client dependencies: `npm ci`, never `npm install` (it rewrites `package-lock.json`). The lock is generated with the npm pinned in `client/package.json` (`packageManager`, the one CI's Node ships); a dependency change regenerates it with that npm.

### Dev database re-baseline

Dev DBs built by TypeORM `synchronize` have an empty migrations ledger and `fliks-server migrate` refuses them. The same recipe fixes a DB that applied unreleased migrations later consolidated (sqlx `migration N was previously applied but is missing in the resolved migrations`, or `has been modified`). Once per dev DB, from the repo root (`dc` = `docker compose`, which reads `COMPOSE_FILE` from `.env`):

```bash
dc stop server
dc exec -T postgres sh -c 'pg_dump -U $POSTGRES_USER -Fc -T migrations -T _sqlx_migrations $POSTGRES_DB' > .dev/fliks.dump
dc exec postgres sh -c 'dropdb -U $POSTGRES_USER $POSTGRES_DB && createdb -U $POSTGRES_USER $POSTGRES_DB'
dc run --rm server cargo run -p fliks-server -- migrate
echo "SELECT 'TRUNCATE ' || string_agg(format('%I', tablename), ',') || ' CASCADE' FROM pg_tables WHERE schemaname = 'public' AND tablename <> '_sqlx_migrations' \gexec" | dc exec -T postgres sh -c 'psql -U $POSTGRES_USER $POSTGRES_DB'
dc exec -T postgres sh -c 'pg_restore -U $POSTGRES_USER -d $POSTGRES_DB --data-only --disable-triggers -n public' < .dev/fliks.dump
dc exec -T postgres sh -c 'pg_restore -U $POSTGRES_USER -d $POSTGRES_DB -N public' < .dev/fliks.dump  # plugin schemas, schema + data
dc up -d
```

The `TRUNCATE` clears rows seeded by migrations (e.g. `plugin_sources`). Expect `pg_restore` errors only for tables dropped by later migrations (e.g. `delay_profiles`) and their sequences, plus `migrations_id_seq`.

## Migrations

- Keep the number of files in `server/migrations/` low: one migration per PR, grouping every schema change of that PR (tables, columns, constraints, backfills), never one file per table or per step.
- Never reuse a migration version number: any version main ever had stays taken, shipped or not, even if its file was consolidated or deleted. `.github/scripts/migration-versions.sh` enforces it in CI and prints the next free version; consolidating in place under a version main still has is fine.
- A change to something your own PR introduced goes into that PR's migration, not a follow-up file. A migration already in a release is never edited; the unreleased ones of a large plan are consolidated before its verification.

## Cast dev app ID

- Never edit the prod Cast app ID (`66BF4DAE`) to test a receiver: put your own in the gitignored `.env.local` (`FLIKS_CAST_APP_ID`, see `cast-receiver/README.md`); dev builds read it, release builds never do.

## Angular conventions

- Always use external template files (`templateUrl`) instead of inline templates (`template`) in components.
- **Focus rings must never be clipped.** Any element that clips its content (`overflow-*` other than `visible`, a scroller, a `clip-path`) and holds focusables must leave room on every clipped side for the 4px `--focus-ring` plus the focus lift (`scale(1.04)`, `1.06` on TV): use `.scroll-ring-safe` (`px-1 -mx-1 py-1 scroll-py-1`) or the same padding-plus-negative-margin by hand, and more when a badge or the lift sticks out further. Check the first and last item of every row and grid you add, with the keyboard, before calling it done.
- Never hardcode user-facing strings. Use `TranslateService` (ngx-translate) for all text, including toast messages (e.g. `this.toast.success(this.translate.instant('key'))` not `this.toast.success('Settings saved')`).

## Git workflow

- **Prefer large pull requests over narrow ones**: group the related changes of one area or one piece of work (an audit's findings, a feature and its follow-ups) into one PR, not one PR per finding or per file. Split only when parts are independent and can land on their own schedule.
- **`main` is protected**: direct pushes are rejected (`protected branch hook declined`). Every change lands through a pull request: branch off `main`, push, open the PR, merge it once its required checks are green.
- **Merges are direct squash merges** (no merge queue; squash is the only merge method enabled): `gh pr merge <n> --squash --auto` (repository auto-merge) merges it once `commitlint`, `release-parser` and `ci-ok` are green on the PR. A draft PR runs no test job, so mark it ready and wait for its tests before merging. Nothing re-tests the PR against a newer `main`: when a PR touches code another PR just changed, rebase it onto `origin/main` and let CI run again before merging.
- **Required checks**: `commitlint`, `release-parser` and `ci-ok`, the aggregate of `.github/workflows/ci.yml` (jobs gated by the paths a change touches; a skipped job counts as passed). A PR last pushed before a change to these workflows has no `ci-ok` run and stays pending: rebase it onto `origin/main` and push.
- **Parity is not on the merge path**: `parity.yml` runs nightly on `main` and on a PR labelled `parity`. Label every PR that changes server behaviour, a parity seed or an `expect`.
- **Don't run `git push` against `main` directly**; it always fails. If you mistakenly committed straight to local `main`, move the commit onto a branch (`git checkout -b <branch>` while on the commit, then `git reset --hard origin/main` on `main`) before pushing.
- **A bad commit message blocks the merge, squash included**: `commitlint` and `release-parser` are required checks and lint every commit of the PR, so a squash with a clean title does not escape them. Check every commit body before pushing (`git log --format=%b origin/main..HEAD | awk 'length > 100'`). Fixing a published commit means rewording it (`git filter-branch --msg-filter … origin/main..HEAD`) and a force-push with `--force-with-lease`, which is destructive and needs explicit user approval.
- **Never merge `main` into a PR branch**: the merge commit (`Merge remote-tracking branch 'origin/main' into …`) is not a conventional commit and fails `release-parser`. Bring a branch up to date by rebasing onto `origin/main` before its first push; once it is published, catching up means a rebase and a force-push, which needs explicit user approval.
- **Local hooks**: see `.husky/` if present. Don't bypass them.
- **Write pull requests in English** — title and body — like commit messages and code comments, whatever language the conversation uses.

## Commit conventions

Two jobs in `.github/workflows/commit-lint.yml` check every commit of a PR, then the squash commit once it lands on `main`:

- `commitlint`: `wagoid/commitlint-github-action` with `@commitlint/config-conventional` defaults.
- `release-parser`: release-please's own, stricter parser (`.github/scripts/check-commit-parse.mjs`). release-please silently drops a message it can't parse from the changelog and the version bump. It rejects merge commits and an unbalanced `(` in the body.

Both are required status checks on `main`: a red one blocks the merge. **Always apply these rules**:

- **Header format**: `type(scope): subject` — type and scope lowercase, scope optional but encouraged.
- **Allowed types**: `feat`, `fix`, `chore`, `refactor`, `style`, `docs`, `test`, `perf`, `build`, `ci`, `revert`.
- **Subject case**: lowercase first word. Not sentence-case (`Add foo`), start-case (`Add Foo`), pascal-case (`AddFoo`), or upper-case (`ADD FOO`). Proper nouns and acronyms inside the subject are fine (`fix(player): patch HEVC remux`). When the natural subject would start with a capitalised proper noun, rephrase to avoid it (e.g. write `add show-more toggle on the mobile synopsis` not `Voir plus toggle on mobile synopsis`).
- **Subject ending**: no trailing period.
- **Header length**: keep ≤ 72 characters when possible; the limit is 100.
- **Body**: separate from the header with one blank line. Explain *why*, not *what*. Wrap each line at ≤ 100 characters. Keep every `(` closed: `release-parser` rejects an unbalanced one. Reference incidents, constraints, or prior bugs that motivated the change.
- **The squash message is built by GitHub, not by you**: GitHub squashes with the repository's settings (title: the single commit's headline, or the PR title for several commits, plus ` (#n)`; body: the commit messages). No `commit_message` can be passed, so every commit message on the branch must already be the final one: lines ≤ 100 characters, no line starting with `#` (commitlint reads it as a footer). `commit-lint.yml` lints the squash commit once it lands on `main`.
- **Footer**: blank line before, used for issue refs (`Refs: #123`) or `BREAKING CHANGE:` notes.
- **No `Co-Authored-By` lines** (overrides the default Claude Code template — see the user's global instructions).
- **Don't skip hooks** (`--no-verify`, `--no-gpg-sign`) unless explicitly asked.

Examples that pass:
```
feat(media-detail): add show-more toggle on the mobile synopsis
fix(spatial-nav): trap focus inside open dropdowns and selects
refactor(spatial-nav): unify sidebar traversal by relaxing scroller scope
chore(app-settings): redirect /app-settings to /display
```

Examples that fail and how to fix:
- `feat(media-detail): Voir plus / Voir moins toggle…` → subject starts upper-case. Rewrite as `add show-more toggle…`.
- `fix: Removed unused import.` → starts upper-case AND ends with a period. Rewrite as `fix: remove unused import`.
- `Update foo` → no type. Pick one (`chore: update foo`).
