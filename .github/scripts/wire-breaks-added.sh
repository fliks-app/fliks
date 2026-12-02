#!/usr/bin/env bash
# Reads a diff of server/wire-breaks.txt on stdin and fails when it adds or rewrites an exemption line: only
# that widens what the retention checks let go, so only that needs the `wire-break` label.
set -euo pipefail
added=$(grep -E '^\+[[:space:]]*[^+#[:space:]]' || true)
[ -z "$added" ] || { echo "Exemptions added to server/wire-breaks.txt; the PR needs the wire-break label:" >&2; echo "$added" | cut -c2- >&2; }
[ -z "$added" ]
