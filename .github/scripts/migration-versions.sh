#!/usr/bin/env bash
# Usage: migration-versions.sh <base rev> [head rev] [migrations dir]
# Fails when the head tree's migrations
# - give two files one version;
# - give a version the base tree lacks to other bytes than the base's history or one of its releases (v* tags)
#   ever had under it: a database that applied the earlier file fails its checksum (dev DBs on retired numbers);
# - drop, rename or edit a migration one of those releases shipped.
# Editing, renaming or deleting an unreleased version of the base tree (a consolidation) passes.
set -euo pipefail
export LC_ALL=C
base=$1 head=${2:-HEAD} dir=${3:-server/migrations}
[ "$(git rev-parse --is-shallow-repository)" = false ] || { echo "migration-versions.sh needs the full history" >&2; exit 2; }
# -z: unquoted names; the version is the leading integer, as sqlx parses it (0100 is 100)
lib='function name(p,  f) { f = p; sub(/.*\//, "", f); gsub(/[\t\n]/, "?", f); return f }
  function ver(f,  v) { v = f; sub(/_.*/, "", v); sub(/^0+/, "", v); return v == "" ? "0" : v }
  function mig(f) { return f ~ /^[0-9]+_.*\.sql$/ }'
files() { # <label> <rev> [tag]: label, version, file, blob[, tag]
  git ls-tree -z "$2" "$dir/" | awk -v RS='\0' -v l="$1" -v t="${3:-}" "$lib"'
    { i = index($0, "\t"); split(substr($0, 1, i - 1), m, " "); f = name(substr($0, i + 1))
      if (mig(f)) print l "\t" ver(f) "\t" f "\t" m[3] (t == "" ? "" : "\t" t) }'
}
out=$({
  files B "$base"
  files H "$head"
  # every file the base's history ever added or changed, under its version
  git log -z --no-renames --raw --no-abbrev --format= "$base" -- "$dir/" | awk -v RS='\0' "$lib"'
    /^\n*:/ { split($0, m, " "); next }
    $0 != "" { f = name($0); if (m[5] ~ /^[AM]/ && mig(f)) print "A\t" ver(f) "\t" f "\t" m[4] }'
  for t in $(git tag --merged "$base" --list 'v[0-9]*' | sort -V); do files T "$t" "$t"; done
} | awk -F'\t' '
  function took(v, f) { if (index(had[v] " ", " " f " ") == 0) had[v] = had[v] " " f; if (v + 0 > top) top = v + 0 }
  $1 == "B" { inbase[$2]; next }
  $1 == "A" { took($2, $3); bytes[$2, $4]; next }
  $1 == "T" { took($2, $3); bytes[$2, $4]; if (!(($2, $3) in shipped)) { shipped[$2, $3] = $4; tag[$2, $3] = $5 }; next }
  { n[$2]++; names[$2] = names[$2] " " $3; hf[$2] = $3; hb[$2] = $4; now[$2, $3] = $4; if ($2 + 0 > top) top = $2 + 0 }
  END {
    for (v in n) {
      if (n[v] > 1) print "version " v " is given to more than one file:" names[v]
      else if (!(v in inbase) && (v in had) && !((v, hb[v]) in bytes))
        print hf[v] ": version " v " was already given to" had[v] " and stays taken"
    }
    for (k in shipped) {
      split(k, p, SUBSEP)
      if (!(k in now)) print p[2] " shipped in " tag[k] " and is gone or renamed"
      else if (now[k] != shipped[k]) print p[2] " shipped in " tag[k] " and was edited"
    }
    printf "NEXT %.0f\n", top + 10
  }' | sort)
bad=$(grep -v '^NEXT ' <<< "$out" || true)
next=$(sed -n 's/^NEXT //p' <<< "$out")
[ -z "$bad" ] || { echo "Migration versions (a number main ever had stays taken):" >&2; echo "$bad" >&2; echo "Next free version: $next" >&2; }
[ -z "$bad" ]
