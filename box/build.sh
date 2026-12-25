#!/bin/sh
# The server file of a Fliks Box, from a published image: box/build.sh IMAGE OUT.squashfs [ARCH]
# Runs nothing of the image, so any machine can build for arm64. Needs docker, python3, readelf, dpkg-deb, mksquashfs.
set -eu
[ $# -ge 2 ] || { echo "usage: box/build.sh IMAGE OUT.squashfs [ARCH]" >&2; exit 1; }
here=$(cd "$(dirname "$0")" && pwd)
image=$1 out=$2 arch=${3:-arm64}
t=$(mktemp -d)
trap 'chmod -R u+rwX "$t" || true; rm -rf "$t"' EXIT
mkdir "$t/image" "$t/packages" "$t/deb" "$t/root"

docker pull -q --platform "linux/$arch" "$image" >/dev/null
id=$(docker create --platform "linux/$arch" "$image")
docker export "$id" | tar -x -C "$t/image" --exclude='dev/*'
docker rm "$id" >/dev/null

# From the two repositories the image is made of, checked by apt with the keys it carries.
suite=$(sed -n 's/^VERSION_CODENAME=//p' "$t/image/etc/os-release")
mirror=http://ports.ubuntu.com/ubuntu-ports
[ "$arch" != amd64 ] || mirror=http://archive.ubuntu.com/ubuntu
{
	echo "deb [arch=$arch signed-by=/etc/apt/keys/pgdg.asc] http://apt.postgresql.org/pub/repos/apt $suite-pgdg main"
	for pocket in "$suite" "$suite-updates" "$suite-security"; do
		echo "deb [arch=$arch signed-by=/etc/apt/keys/ubuntu.gpg] $mirror $pocket main universe"
	done
} > "$t/sources.list"
tools=$(sed -n 's/^FROM //p' "$here/Dockerfile")
docker run --rm -v "$t:/t" -v "$t/image/usr/share/keyrings/pgdg.asc:/etc/apt/keys/pgdg.asc:ro" \
	-v "$t/image/usr/share/keyrings/ubuntu-archive-keyring.gpg:/etc/apt/keys/ubuntu.gpg:ro" "$tools" sh -ec "
	dpkg --add-architecture $arch
	rm -f /etc/apt/sources.list.d/*
	cp /t/sources.list /etc/apt/sources.list
	apt-get update -qq
	apt-get -s -o APT::Architecture=$arch -o Dir::State::status=/t/image/var/lib/dpkg/status upgrade > /t/upgrade
	cd /tmp && apt-get download -qq postgresql-18:$arch liburing2:$arch
	cp *.deb /t/deb/ && chown -R $(id -u):$(id -g) /t/deb /t/upgrade"
# Each package is recorded as the image records its own, for root.py to name it.
dpkg=$t/packages/var/lib/dpkg
mkdir -p "$dpkg/info"
for deb in "$t"/deb/*.deb; do
	dpkg-deb -x "$deb" "$t/packages"
	{ dpkg-deb -f "$deb" Package Version Source; echo; } >> "$dpkg/status"
	dpkg-deb --fsys-tarfile "$deb" | tar -t | sed 's|^\.||' > "$dpkg/info/$(dpkg-deb -f "$deb" Package).list"
done

FLIKS_IMAGE=$image python3 "$here/root.py" "$t/root" "$t/image" "$t/packages"
# The image's packages in the file that the archive has moved past: a newer image brings them.
sed -n 's/^Inst \([^ :]*\)[^ ]* \[\([^]]*\)\] (\([^ ]*\).*/\1 \2 \3/p' "$t/upgrade" |
	while read -r package old new; do
		! grep -q "^$package " "$t/root/usr/share/doc/SOURCES.txt" || echo "behind: $package $old, now $new" >&2
	done
mksquashfs "$t/root" "$t/out.squashfs" -all-root -comp zstd -Xcompression-level 15 -quiet -no-progress
mv "$t/out.squashfs" "$out"
ls -l "$out"
