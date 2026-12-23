#!/usr/bin/env bash
# Usage: amazon-publish.sh <apk>; sends it, with the store/ icons and screenshots, to Amazon review. Env: APP (the application API URL), AMAZON_TAG,
# CLIENT_ID, CLIENT_SECRET, AMAZON_DISPATCH (true when an `amazon_tag` dispatch asked for this upload).
set -euo pipefail
apk_file=$1

# Only an error body is printed: a successful one carries the token.
resp=$(curl -sS --fail-with-body https://api.amazon.com/auth/o2/token \
  -d grant_type=client_credentials -d scope=appstore::apps:readwrite \
  --data-urlencode "client_id=$CLIENT_ID" --data-urlencode "client_secret=$CLIENT_SECRET") \
  || { echo "::error::Amazon token request failed: $resp"; exit 1; }
token=$(jq -r '.access_token // empty' <<<"$resp")
[ -n "$token" ] || { echo "::error::Amazon token response has no access_token"; exit 1; }
auth="Authorization: Bearer $token"
# Amazon explains a refusal only in the body, so a failed call prints it.
api() {
  local out
  out=$(curl -sS --fail-with-body -H "$auth" "$@") \
    || { echo "::error::Amazon ${*: -1} failed: $out" >&2; return 1; }
  printf '%s' "$out"
}
etag() { api -D - "$1" | awk 'tolower($1)=="etag:" {print $2}' | tr -d '\r'; }

# Only one edit can be open per app: reuse the one a failed run left behind. A committed edit
# stays the open one, SUBMITTED or REVIEW, until Amazon's review ends, and nothing in it can change.
active=$(curl -s -H "$auth" "$APP/edits" || true)
edit=$(jq -r '.id // empty' <<<"$active" 2>/dev/null || true)
status=$(jq -r '.status // empty' <<<"$active" 2>/dev/null || true)
case $status in
  '' | IN_PROGRESS) ;;
  SUBMITTED | REVIEW)
    message="$AMAZON_TAG not sent to Amazon: the previous release is still in review"
    # A tag defers to the next one; an `amazon_tag` dispatch asked for this very upload, so it fails.
    [ "${AMAZON_DISPATCH:-}" = true ] && { echo "::error::$message"; exit 1; }
    echo "::warning::$message"
    exit 0 ;;
  *) echo "::error::Amazon edit $edit is $status, neither in progress nor in review"; exit 1 ;;
esac
[ -n "$edit" ] || edit=$(api -X POST "$APP/edits" | jq -r .id)

# The Vega OS package of the same listing is listed here too, as VPKG<n>; this API can't replace it.
apk=$(api "$APP/edits/$edit/apks" | jq -er 'map(select(.name // "" | startswith("VPKG") | not))[0].id') \
  || { echo "::error::Amazon edit $edit has no APK to replace"; exit 1; }
api -X PUT -H "If-Match: $(etag "$APP/edits/$edit/apks/$apk")" \
  -H 'Content-Type: application/octet-stream' -H 'fileName: fliks.apk' \
  --data-binary @"$apk_file" "$APP/edits/$edit/apks/$apk/replace" > /dev/null

# Validation refuses an edit without release notes for en-US. fr-FR is
# optional: only a listing the app already has is updated.
notes() {
  local url="$APP/edits/$edit/listings/$1" listing
  listing=$(curl -sf -H "$auth" "$url") || { [ "$1" != en-US ] && return 0; api "$url"; return 1; }
  jq --arg n "$2" '.recentChanges = $n' <<<"$listing" \
    | api -X PUT -H "If-Match: $(etag "$url")" -H 'Content-Type: application/json' \
        --data-binary @- "$url" > /dev/null
}
notes en-US 'Bug fixes and improvements.'
notes fr-FR 'Corrections de bugs et améliorations.'

# store/ holds every Amazon image; the images API returns ids only, no checksum, so each set of a
# locale with a listing is replaced whole.
store="$(dirname "$0")/../../store"
replace() {
  local url="$APP/edits/$edit/listings/$1/$2" f
  shift 2
  api -X DELETE -H "If-Match: $(etag "$url")" "$url" > /dev/null
  for f in "$@"; do
    api -X POST -H "If-Match: $(etag "$url")" -H 'Content-Type: application/octet-stream' \
      --data-binary @"$f" "$url/upload" > /dev/null
  done
}
for dir in "$store"/screenshots/*/; do
  lang=$(basename "$dir")
  curl -sf -H "$auth" "$APP/edits/$edit/listings/$lang" > /dev/null || continue
  replace "$lang" small-icons "$store/amazon/icon-114x114.png"
  replace "$lang" large-icons "$store/amazon/icon-512x512.png"
  replace "$lang" screenshots "$dir"tablet/*.[jp][pn]g
  replace "$lang" firetv-icons "$store/amazon/tv/icon-tv-1280x720.png"
  replace "$lang" firetv-backgrounds "$store/amazon/tv/background-1920x1080.png"
  replace "$lang" firetv-screenshots "$dir"tv/*.[jp][pn]g
done

api -X POST "$APP/edits/$edit/validate" > /dev/null
api -X POST -H "If-Match: $(etag "$APP/edits/$edit")" "$APP/edits/$edit/commit" > /dev/null
echo "$AMAZON_TAG sent to Amazon for review"
