# Fliks' mpv: the upstream release plus the fixes carried until mpv ships them
# (branch `fliks` of the fork, one tag per revision). Sourced by every build-*mpv* script.
MPV_REPO=https://github.com/clementdelestre/mpv.git
MPV_VERSION=0.42.0-5
MPV_COMMIT=ffcc7ae7ad6b2e7b79c57614287b22914fbed7fe

# Shallow checkout of the tag into $1, held to the pinned commit.
mpv_checkout() {
  rm -rf "$1" && git init -q "$1"
  git -C "$1" fetch -q --depth 1 "$MPV_REPO" "refs/tags/v$MPV_VERSION:refs/tags/v$MPV_VERSION"
  git -C "$1" -c advice.detachedHead=false checkout -q "v$MPV_VERSION"
  [ "$(git -C "$1" rev-parse HEAD)" = "$MPV_COMMIT" ] || { echo "v$MPV_VERSION is not $MPV_COMMIT" >&2; return 1; }
}
