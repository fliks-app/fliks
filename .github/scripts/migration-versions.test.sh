#!/usr/bin/env bash
# Self-test of migration-versions.sh on a throwaway repository: v1.0.0 ships 1100; main then adds 1150 and
# 1310 and consolidates them into 1300, retiring both numbers. Each case is a branch off that main.
here=$(cd "$(dirname "$0")" && pwd) || exit 1
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cd "$tmp" || exit 1
git init -q . && git config user.email t@t && git config user.name t && git config commit.gpgsign false
m=server/migrations
mkdir -p $m
put() { printf '%s\n' "$2" > "$m/$1"; }
save() { git add -A && git commit -qm "$1"; }
put 1100_a.sql a; save shipped; git tag v1.0.0
put 1150_first.sql f; put 1310_links.sql l; save unreleased
git rm -q $m/1150_first.sql $m/1310_links.sql; put 1300_keys.sql 'k; l'; save consolidated
git branch -q main
n=0
case_() { # <ok|bad> <name> <commands>
  git checkout -q -b "c$((++i))" main && eval "$3" && save "$2"
  local got=0
  "$here/migration-versions.sh" main HEAD 2>/dev/null || got=1
  [[ $1 == ok && $got == 0 || $1 == bad && $got == 1 ]] || { echo "FAIL ($1): $2"; n=1; }
  git checkout -q main
}
case_ ok "a fresh version" "put 1320_new.sql n"
case_ bad "retired 1150 given again" "put 1150_other.sql o"
case_ bad "retired 1310 given again" "put 1310_tasks.sql t"
case_ ok "an unreleased version renamed and edited in place" "git mv $m/1300_keys.sql $m/1300_keys-links.sql; put 1300_keys-links.sql k2"
case_ ok "a two-stage enum change in two fresh versions" "put 1320_enum-add.sql 'ADD VALUE'; put 1330_enum-use.sql use"
case_ ok "an unreleased version deleted" "git rm -q $m/1300_keys.sql"
case_ ok "a retired file restored byte for byte" "put 1310_links.sql l"
case_ bad "retired 1310 given again under a quoted name" "put 1310_tâches.sql t"
case_ bad "retired 1150 given again zero-padded" "put 01150_other.sql o"
case_ bad "two files of one version" "put 1300_other.sql o"
case_ bad "two files of one version, one zero-padded" "put 01300_other.sql o"
case_ bad "a shipped migration edited" "put 1100_a.sql a2"
case_ bad "a shipped migration deleted" "git rm -q $m/1100_a.sql"
case_ bad "a shipped migration renamed" "git mv $m/1100_a.sql $m/1100_b.sql"
git checkout -q main
"$here/migration-versions.sh" main 2>/dev/null || { echo "FAIL (ok): main against itself"; n=1; }
"$here/migration-versions.sh" main c2 2>&1 | grep -q "Next free version: 1320$" || { echo "FAIL: next free version"; n=1; }
exit $n
