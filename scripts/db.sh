#!/usr/bin/env bash
# Local Postgres in podman.
#
#   ./scripts/db.sh dev        # localhost:5433, data kept in a volume
#   ./scripts/db.sh test       # localhost:5498, in memory, no durability
#   ./scripts/db.sh stop       # stop both. The dev data is kept.
set -euo pipefail

IMAGE=docker.io/library/postgres:16
MODE=${1:-}

if [[ $MODE == stop ]]; then
    podman rm -f --ignore sapotea-dev-pg sapotea-test-pg >/dev/null
    exit 0
elif [[ $MODE == dev ]]; then
    NAME=sapotea-dev-pg
    PORT=5433
    STORAGE=(--volume sapotea-dev-pg:/var/lib/postgresql/data)
    OPTIONS=()
elif [[ $MODE == test ]]; then
    NAME=sapotea-test-pg
    PORT=5498
    STORAGE=(--tmpfs /var/lib/postgresql/data:rw,size=2g)
    OPTIONS=(-c fsync=off -c synchronous_commit=off -c full_page_writes=off -c max_connections=200)
else
    echo "usage: $0 dev|test|stop" >&2
    exit 1
fi

if ! podman container exists "$NAME"; then
    podman run -d --name "$NAME" -p "127.0.0.1:$PORT:5432" \
        -e POSTGRES_PASSWORD=postgres -e POSTGRES_DB=sapotea \
        "${STORAGE[@]}" "$IMAGE" "${OPTIONS[@]}" >/dev/null
else
    podman start "$NAME" >/dev/null
fi

# Over TCP: during initialisation Postgres only listens on its socket.
for _ in $(seq 1 100); do
    if podman exec "$NAME" pg_isready -q -h 127.0.0.1 -U postgres; then
        echo "$NAME ready on localhost:$PORT"
        exit 0
    fi
    sleep 0.2
done
echo "$NAME did not become ready; see: podman logs $NAME" >&2
exit 1
