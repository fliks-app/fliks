#!/bin/sh
# image-starts.sh IMAGE: it serves the web client and the API, with the PostgreSQL of DATABASE_URL.
set -eu
url=${DATABASE_URL#postgres://}
login=${url%%@*} rest=${url#*@}
host=${rest%%:*} rest=${rest#*:}
id=$(docker run -d --network host -e DB_HOST="$host" -e DB_PORT="${rest%%/*}" -e DB_NAME="${rest#*/}" \
  -e DB_USERNAME="${login%%:*}" -e DB_PASSWORD="${login#*:}" "$1")
trap 'docker logs --tail 80 "$id" >&2; docker rm -f "$id" >/dev/null' EXIT
for _ in $(seq 60); do
  if curl -fsS -o /dev/null http://127.0.0.1:4848/api/auth/users-public 2>/dev/null; then
    curl -fsS -o /dev/null http://127.0.0.1:4848/
    trap 'docker rm -f "$id" >/dev/null' EXIT
    echo "started: $1"
    exit 0
  fi
  sleep 2
done
echo "did not answer in 120 s: $1" >&2
exit 1
