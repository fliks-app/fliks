#!/usr/bin/env bash
# Self-test of wire-breaks-added.sh on inline diffs.
cd "$(dirname "$0")" || exit 1
hdr='--- a/server/wire-breaks.txt
+++ b/server/wire-breaks.txt
@@ -1,3 +1,3 @@'
n=0
run() { printf '%s\n%s\n' "$hdr" "$1" | ./wire-breaks-added.sh 2>/dev/null; }
run '-GET /api/x *' || { echo "FAIL: a deleted line needs no label"; n=1; }
run '+# why' || { echo "FAIL: an added comment needs no label"; n=1; }
run '+' || { echo "FAIL: an added blank line needs no label"; n=1; }
run '+GET /api/x data[].id' && { echo "FAIL: an added line needs the label"; n=1; }
run $'-GET /api/x *\n+GET /api/y *' && { echo "FAIL: a rewritten line needs the label"; n=1; }
: | ./wire-breaks-added.sh || { echo "FAIL: an untouched file needs no label"; n=1; }
exit $n
