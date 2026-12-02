#!/usr/bin/env bash
# Usage: field-retention.sh <released scenarios dir> <current scenarios dir> [wire-breaks.txt]
# Fails when a JSON key path of a recorded response body (parity scenarios) of the last release is gone or has
# another type now. Arrays collapse to [] (data[].id); null <-> another type is allowed (nullable values vary).
# Exemptions: `METHOD /path keypath` lines of wire-breaks.txt (keypath `*` = the whole route); a line that
# excuses no actual difference fails, like in route-retention.sh.
set -euo pipefail
export LC_ALL=C
allowed=${3:-"$(dirname "$0")/../../server/wire-breaks.txt"}
extract() { # file, route, status, key path, type
  (cd "$1" && find . -name '*.json' | sort | while read -r f; do
    jq -r --arg f "${f#./}" '
      def kt($p): {p:$p,t:type}, (if type=="object" then to_entries[] | .key as $k | .value | kt(if $p=="" then $k else "\($p).\($k)" end)
        elif type=="array" then (if length==0 then {p:"\($p)[]",t:"none"} else .[] | kt("\($p)[]") end) else empty end);
      .. | objects | select(has("method") and has("path") and (.expect|type)=="object" and (.expect|has("body")))
      | "\(.method) \(.path)" as $r | .expect.status as $s | .expect.body
      | kt("") | [$f,$r,($s|tostring),(if .p=="" then "$" else .p end),.t] | @tsv' "$f"
  done) | sort -u
}
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
extract "$1" > "$tmp/old"
extract "$2" > "$tmp/new"
{ grep -v '^#' "$allowed" || true; } | awk 'NF==3 { print $1 " " $2 "\t" $3 }' | sort -u > "$tmp/ex"
awk -F'\t' -v OFS='\t' '
  FILENAME ~ /ex$/ { ex[$1 OFS $2]; next }
  FILENAME ~ /old$/ { k = $1 OFS $2 OFS $3 OFS $4; if ($5 != "null" && $5 != "none" && index(o[k], " " $5) == 0) o[k] = o[k] " " $5; seen[k]; next }
  { k = $1 OFS $2 OFS $3 OFS $4; if ($5 != "null" && $5 != "none" && index(n[k], " " $5) == 0) n[k] = n[k] " " $5; here[k]; files[$1]; rt[$1 OFS $2 OFS $3] }
  function under(pre, kp,   i, c) { # an ancestor of kp that is null or an empty array now excuses it
    for (i = length(kp); i > 0; i--) { c = substr(kp, 1, i); if (substr(kp, i + 1, 1) ~ /^[.[]$/ && (pre OFS c) in here && n[pre OFS c] == "") return 1 }
    return 0
  }
  END {
    for (k in seen) {
      split(k, a, OFS)
      r3 = a[1] OFS a[2] OFS a[3]
      if (!(r3 in rt)) why = (a[1] in files) ? "response no longer recorded" : "scenario file gone"
      else if (!(k in here) && !under(r3, a[4])) why = "gone"
      else if (k in here && o[k] != "" && n[k] != "" && o[k] != n[k]) why = "type" o[k] " ->" n[k]
      else continue
      if ((a[2] OFS a[4]) in ex) { used[a[2] OFS a[4]]; continue }
      if ((a[2] OFS "*") in ex) { used[a[2] OFS "*"]; continue }
      if (r3 in rt) print a[1], a[2], a[3], a[4], why
      else if (!(r3 in said)) { print a[1], a[2], a[3], "*", why; said[r3] }
    }
    for (e in ex) if (!(e in used)) print "STALE", e
  }' "$tmp/ex" "$tmp/old" "$tmp/new" | sort > "$tmp/out"
# a stale line excuses no key path that is actually gone or retyped
bad=$(grep -v '^STALE' "$tmp/out" || true)
stale=$(grep '^STALE' "$tmp/out" | cut -f2- || true)
[ -z "$bad" ] || { echo "Response key paths of the last release gone or retyped (file, route, status, key path, change):" >&2; echo "$bad" >&2; }
[ -z "$stale" ] || { echo "Lines of wire-breaks.txt that exempt nothing, delete them:" >&2; echo "$stale" >&2; }
[ -z "$bad$stale" ]
