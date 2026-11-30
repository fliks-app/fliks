#!/usr/bin/env bash
# Usage: wire-coverage.sh [openapi.json] [scenarios dir] [client src dir] [uncovered.txt]
# Fails when a GET operation the web client names (an /api literal under client/src) has no recorded non-empty
# 2xx body in the parity scenarios and is not in uncovered.txt, or when an uncovered.txt line is covered or unused.
set -euo pipefail
export LC_ALL=C
root=$(dirname "$0")/../..
api=${1:-$root/server/openapi.json}
sc=${2:-$root/server/parity/scenarios}
cl=${3:-$root/client/src}
allowed=${4:-$root/server/parity/uncovered.txt}
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
jq -r '.paths | to_entries[] | select(.value.get) | .key | gsub("\\{[^}]*\\}"; "{}")' "$api" | sort -u > "$tmp/get"
# The client literals, as client-route-gates.py reads them: ${..} becomes {}, the query and a trailing / are dropped.
find "$cl" -name '*.ts' ! -name '*.spec.ts' -print0 | xargs -0 perl -ne '
  while (/`(\/api\/(?:[^`\$]|\$\{(?:[^{}`]|\{[^{}]*\})*\})*)`|\x27(\/api\/[^\x27\s]*)\x27|"(\/api\/[^"\s]*)"/g) {
    $u = $1 // $2 // $3; $u =~ s/\$\{(?:[^{}]|\{[^{}]*\})*\}/{}/g; $u =~ s/\?.*//; $u =~ s{/$}{}; print "$u\n" }' | sort -u > "$tmp/lit"
comm -12 "$tmp/get" "$tmp/lit" > "$tmp/need"
find "$sc" -name '*.json' -print0 | xargs -0 jq -r '
  def ne: . != null and . != [] and . != {} and (if type=="object" and (.data|type)=="array" then (.data|length>0) else true end);
  .. | objects | select(.method=="GET" and (.path|type)=="string" and (.path|startswith("/api/")) and (.expect|type)=="object"
    and ((.expect.status // 200) | . >= 200 and . < 300) and (.expect.body | ne)) | .path | sub("\\?.*"; "")' | sort -u > "$tmp/rec"
# A template is covered when a recorded path fits it segment by segment.
awk '
  FILENAME ~ /rec$/ { r[++k] = $0; next }
  { m = split($0, t, "/"); for (i = 1; i <= k; i++) { c = split(r[i], s, "/"); if (c != m) continue
      for (j = 1; j <= m; j++) if (t[j] != "{}" && t[j] != s[j]) break
      if (j > m) { print; break } } }' "$tmp/rec" "$tmp/need" | sort -u > "$tmp/cov"
sed 's/^/GET /' "$tmp/need" | sort > "$tmp/needl"
sed 's/^/GET /' "$tmp/cov" | sort > "$tmp/covl"
comm -23 "$tmp/needl" "$tmp/covl" > "$tmp/gap"
{ grep -v '^#' "$allowed" || true; } | sed '/^[[:space:]]*$/d' | sort -u > "$tmp/allow"
missing=$(comm -23 "$tmp/gap" "$tmp/allow")
stale=$(comm -13 "$tmp/gap" "$tmp/allow")
[ -z "$missing" ] || { echo "GET routes the client calls with no recorded non-empty parity body; record them (optional fields populated), do not list them:" >&2; echo "$missing" >&2; }
[ -z "$stale" ] || { echo "Lines of uncovered.txt now covered or no longer called by the client, delete them:" >&2; echo "$stale" >&2; }
[ -z "$missing$stale" ]
