#!/bin/sh
# What `server` does with a dump to put back and on a Raspberry Pi, with a scripted database: box/server.test.sh
set -eu
here=$(cd "$(dirname "$0")" && pwd)
t=$(mktemp -d)
trap 'rm -rf "$t"' EXIT
mkdir "$t/bin"
sed -e "s#/data#$t/data#g" -e "s#/proc/device-tree/compatible#$t/compatible#" -e "s#^export PATH=.*#export PATH=$t/bin:/usr/bin:/bin#" "$here/server" > "$t/server"
# Each call takes the next answer of its list; the last one stays.
cat > "$t/bin/next" <<S
#!/bin/sh
f=$t/\$1; read -r code < "\$f"; [ "\$(wc -l < "\$f")" = 1 ] || sed -i 1d "\$f"
exit "\$code"
S
printf '#!/bin/sh\nexec next up\n' > "$t/bin/pg_isready"
printf '#!/bin/sh\necho x >> "%s/tries"\nexec next restore\n' "$t" > "$t/bin/fliks-server"
printf '#!/bin/sh\necho started\n' > "$t/bin/fliks-engine"
printf '#!/bin/sh\necho "$*" > "%s/sql"\n' "$t" > "$t/bin/psql"
chmod +x "$t/bin/"*
export CREDENTIALS_DIRECTORY="$t"
echo secret > "$t/db-password"

check() { # name, answers of pg_isready, answers of the restore, what is expected
	rm -rf "$t/data"; mkdir "$t/data"; echo dump > "$t/data/restore.dump"; : > "$t/tries"
	printf '%s\n' $2 > "$t/up"; printf '%s\n' $3 > "$t/restore"
	got="$(sh "$t/server" 2>/dev/null || echo stopped) $(cd "$t/data" && ls restore* 2>/dev/null) $(wc -l < "$t/tries")"
	got=$(echo $got)
	[ "$got" = "$4" ] || { echo "FAIL: $1: $got"; exit 1; }
	echo "ok: $1"
}
check "put back at the first try" 0 0 "started 1"
check "put back at the second" 0 "1 0" "started 2"
check "refused twice: put aside" 0 1 "started restore.failed.dump 2"
check "no database: kept, not tried" 1 0 "stopped restore.dump 0"
check "the database goes away: kept" "0 1" 1 "stopped restore.dump 2"
for board in "raspberrypi,4-model-b brcm,bcm2711:yes" "raspberrypi,5-model-b brcm,bcm2712:yes" "raspberrypi,3-model-b brcm,bcm2837:no" ":no"; do
	rm -rf "$t/sql" "$t/data"; mkdir "$t/data"; printf '%s\0' ${board%:*} > "$t/compatible"
	sh "$t/server" > /dev/null
	got=no; ! grep -qs "conversion_max', 'off') ON CONFLICT (key) DO NOTHING" "$t/sql" || got=yes
	[ "$got" = "${board##*:}" ] || { echo "FAIL: no conversion on '${board%:*}': $got"; exit 1; }
	echo "ok: no conversion on '${board%:*}': $got"
done
