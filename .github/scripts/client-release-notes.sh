#!/usr/bin/env bash
# The in-app update notes of one client: the feat, fix and perf commits since the last stable tag that
# touch its paths, minus the scopes of the other platforms.
# Usage: client-release-notes.sh <out.md> <excluded scopes, as a regex alternation> <path>...
set -eo pipefail
out=$1 excluded=$2
shift 2
prev=$(git describe --tags --abbrev=0 --match 'v[0-9]*' --exclude '*-*' HEAD^)
subjects=$(git log --format=%s "$prev..HEAD" -- "$@" | grep -vE "^[a-z]+\((${excluded})(-[a-z-]+)?\)") || true
: > "$out"
for section in 'feat:Features' 'fix:Bug Fixes' 'perf:Performance Improvements'; do
  lines=$(grep -E "^${section%%:*}(\(|!?:)" <<< "$subjects" \
    | sed -E 's/^[a-z]+(\(([^)]*)\))?!?: (.*)/- **\2:** \3/; s/^- \*\*:\*\* /- /') || true
  if [[ -n "$lines" ]]; then printf '### %s\n\n%s\n\n' "${section#*:}" "$lines" >> "$out"; fi
done
[[ -s "$out" ]] || echo 'No changes to the app in this version.' > "$out"
cat "$out"
