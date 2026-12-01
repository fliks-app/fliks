#!/usr/bin/env bash
# Self-test of client-release-notes.sh on a throwaway repository: path and scope filtering, sections, the
# previous stable tag skipping pre-releases, and the empty case.
script=$(cd "$(dirname "$0")" && pwd)/client-release-notes.sh
repo=$(mktemp -d)
trap 'rm -rf "$repo"' EXIT
cd "$repo" || exit 1
git init -q . && git config user.email t@t && git config user.name t
commit() { mkdir -p "$(dirname "$2")"; echo "$1" >> "$2"; git add -A; git commit -qm "$1"; }
commit 'feat(player): before the stable tag' client/src/a
git tag v1.0.0
commit 'feat(player): seek bar' client/src/a
commit 'feat(server): server only' server/b
commit 'fix(android): back button' client/android/c
commit 'feat(desktop): tray icon' desktop/d
commit 'feat(tv): focus ring' client/src/tv
git tag v1.1.0-beta.1
commit 'perf: faster grid' client/src/a
commit 'chore(client): not a release note' client/src/a
commit 'chore(main): release 1.1.0' version
n=0
check() {
  local name=$1 want=$2 out; shift 2
  out=$("$script" "$repo/notes.md" "$@" 2>&1 >/dev/null) || { echo "FAIL $name: $out"; n=1; return; }
  diff <(printf '%s' "$want") "$repo/notes.md" > /dev/null || { echo "FAIL $name:"; cat "$repo/notes.md"; n=1; }
}
check desktop $'### Features\n\n- **desktop:** tray icon\n- **player:** seek bar\n\n### Performance Improvements\n\n- faster grid\n\n' \
  'tv|android|ios|webos|tizen|mobile' client/src desktop
check android $'### Features\n\n- **tv:** focus ring\n- **player:** seek bar\n\n### Bug Fixes\n\n- **android:** back button\n\n### Performance Improvements\n\n- faster grid\n\n' \
  'desktop|windows|macos|linux|ios|webos|tizen|appletv|tvos' client/src client/android
check empty $'No changes to the app in this version.\n' 'x' docs
exit $n
