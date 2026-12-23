#!/usr/bin/env bash
# Applies every migration to the empty database at DATABASE_URL, reverts them, and
# applies them again. Refuses to run on a database that has tables.
set -euo pipefail
cd "$(dirname "$0")/../migrations"
shopt -s nullglob

ups=(*.up.sql)
downs=(*.down.sql)
if [[ ${#ups[@]} -eq 0 || "${ups[*]%.up.sql}" != "${downs[*]%.down.sql}" ]]; then
    echo "every migration needs an .up.sql and a .down.sql" >&2
    exit 1
fi

tables=$(psql "$DATABASE_URL" -Atc "SELECT count(*) FROM pg_tables WHERE schemaname = 'public'")
if [[ $tables != 0 ]]; then
    echo "refusing to run: the database is not empty" >&2
    exit 1
fi

run() {
    echo "$1"
    psql "$DATABASE_URL" -q -v ON_ERROR_STOP=1 --single-transaction -f "$1"
}

for file in "${ups[@]}"; do run "$file"; done
for ((i = ${#downs[@]} - 1; i >= 0; i--)); do run "${downs[i]}"; done
for file in "${ups[@]}"; do run "$file"; done
