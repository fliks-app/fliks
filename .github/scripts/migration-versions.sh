#!/usr/bin/env bash
# Usage: migration-versions.sh [head rev] [migrations dir]. Fails when two migrations of the head tree share a
# version, or when one that a release merged into it shipped (v<x.y.z> tags) is gone, renamed or edited.
set -euo pipefail
export LC_ALL=C
head=${1:-HEAD} dir=${2:-server/migrations}
[ "$(git rev-parse --is-shallow-repository)" = false ] || { echo "migration-versions.sh needs the full history" >&2; exit 2; }
# -z: unquoted names; the version is the leading integer, as sqlx parses it (0100 is 100)
files() { # <label> <rev>: label, version, file, blob, rev
  git ls-tree -z "$2" "$dir/" | awk -v RS='\0' -v l="$1" -v t="$2" '
    { i = index($0, "\t"); split(substr($0, 1, i - 1), m, " "); f = substr($0, i + 1); sub(/.*\//, "", f); gsub(/[\t\n]/, "?", f)
      if (f !~ /^[0-9]+_.*\.sql$/) next
      v = f; sub(/_.*/, "", v); sub(/^0+/, "", v)
      print l "\t" (v == "" ? "0" : v) "\t" f "\t" m[3] "\t" t }'
}
tags=$(git tag --merged "$head" | { grep -Ex 'v[0-9]+\.[0-9]+\.[0-9]+' || true; } | sort -V)
out=$({
  files H "$head"
  for t in $tags; do files T "$t"; done
} | awk -F'\t' '
  { if ($2 + 0 > top) top = $2 + 0 }
  $1 == "T" { if (!(($2, $3) in shipped)) { shipped[$2, $3] = $4; tag[$2, $3] = $5 }; next }
  { n[$2]++; names[$2] = names[$2] " " $3; now[$2, $3] = $4 }
  END {
    for (v in n) if (n[v] > 1) print "version " v " is given to more than one file:" names[v]
    for (k in shipped) {
      split(k, p, SUBSEP)
      if (!(k in now)) print p[2] " shipped in " tag[k] " and is gone or renamed"
      else if (now[k] != shipped[k]) print p[2] " shipped in " tag[k] " and was edited"
    }
    printf "NEXT %.0f\n", top + 10
  }' | sort)
bad=$(grep -v '^NEXT ' <<< "$out" || true)
next=$(sed -n 's/^NEXT //p' <<< "$out")
[ -z "$bad" ] || { echo "Migration versions (one file per version, a released migration stays as shipped):" >&2; echo "$bad" >&2; echo "Next free version: $next" >&2; }
[ -z "$bad" ]
