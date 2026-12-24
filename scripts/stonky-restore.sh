#!/usr/bin/env bash
# Put a backup made by stonky-backup.sh back: the data folder and the database.
# What Stonky holds now is replaced by the backup's.
#
#   ./scripts/stonky-restore.sh backups/stonky-20261213-2100
set -euo pipefail
cd "$(dirname "$0")/.."
from="${1:?which backup? e.g. ./scripts/stonky-restore.sh backups/stonky-20261213-2100}"
compose=(docker compose -f compose.mac.yml)
volume="tradoor-mac_data"
in_postgres() { "${compose[@]}" exec -T postgres sh -c "$1"; }

# What is said if it stops before the end.
state="Nothing was replaced: Stonky is as it was."
trap '[ $? = 0 ] || { echo; echo "NOT RESTORED. $state"; } >&2' EXIT

[ -f "$from/data.tar.gz" ] && [ -f "$from/database.sql.gz" ] || { echo "No data.tar.gz and database.sql.gz in $from"; exit 1; }
from="$(cd "$from" && pwd)"
echo "Reading the backup…"
gunzip -t "$from/database.sql.gz" || { echo "$from/database.sql.gz is damaged."; exit 1; }
tar tzf "$from/data.tar.gz" > /dev/null || { echo "$from/data.tar.gz is damaged."; exit 1; }
# pg_dump's last words: a dump cut short has none.
[ "$(gunzip -c "$from/database.sql.gz" | tail -n 20 | grep -c 'PostgreSQL database dump complete')" -ge 1 ] || { echo "$from/database.sql.gz was cut short."; exit 1; }

read -r -p "This replaces Stonky's current data with the backup's. Type yes to go on: " ok
[ "$ok" = "yes" ] || { echo "You did not type yes."; exit 1; }

echo "1/4  Putting the backup's database beside the one in use…"
"${compose[@]}" up -d --wait postgres
in_postgres 'psql -q -v ON_ERROR_STOP=1 -U "$POSTGRES_USER" -d postgres -c "DROP DATABASE IF EXISTS \"${POSTGRES_DB}_restore\" WITH (FORCE);" -c "CREATE DATABASE \"${POSTGRES_DB}_restore\";"'
gunzip -c "$from/database.sql.gz" | in_postgres 'psql -q -v ON_ERROR_STOP=1 -U "$POSTGRES_USER" -d "${POSTGRES_DB}_restore"' > /dev/null
echo "2/4  Stopping the server…"
"${compose[@]}" stop server
echo "3/4  Putting the data folder and the database back…"
state="It stopped half way, with the server off. The backup itself is untouched: put right what is said above (a full disk?) and run this again."
docker run --rm -v "$volume":/data -v "$from":/backup:ro alpine sh -c 'find /data -mindepth 1 -delete && tar xzf /backup/data.tar.gz -C /data'
in_postgres 'psql -q -v ON_ERROR_STOP=1 -U "$POSTGRES_USER" -d postgres -c "DROP DATABASE IF EXISTS \"$POSTGRES_DB\" WITH (FORCE);" -c "ALTER DATABASE \"${POSTGRES_DB}_restore\" RENAME TO \"$POSTGRES_DB\";"'
echo "4/4  Starting Stonky…"
state="The backup is back, but Stonky did not start: docker compose -f compose.mac.yml up -d"
"${compose[@]}" up -d --pull never
echo "Done. Open the app and press Cmd+Shift+R."
