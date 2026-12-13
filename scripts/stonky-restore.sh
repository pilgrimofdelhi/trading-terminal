#!/usr/bin/env bash
# Put a backup made by stonky-backup.sh back: the data folder and the database.
# What Stonky holds now is replaced by the backup's.
#
#   ./scripts/stonky-restore.sh backups/stonky-20261213-2100
set -euo pipefail
cd "$(dirname "$0")/.."
from="${1:?which backup? e.g. ./scripts/stonky-restore.sh backups/stonky-20261213-2100}"
[ -f "$from/data.tar.gz" ] && [ -f "$from/database.sql.gz" ] || { echo "No data.tar.gz and database.sql.gz in $from"; exit 1; }
compose=(docker compose -f compose.mac.yml)
volume="tradoor-mac_data"

read -r -p "This replaces Stonky's current data with the backup's. Type yes to go on: " ok
[ "$ok" = "yes" ] || { echo "Nothing changed."; exit 1; }

echo "1/4  Stopping the server…"
"${compose[@]}" stop server
echo "2/4  Putting the data folder back…"
docker run --rm -v "$volume":/data -v "$PWD/$from":/backup:ro alpine sh -c 'rm -rf /data/* && tar xzf /backup/data.tar.gz -C /data'
echo "3/4  Putting the database back…"
"${compose[@]}" up -d postgres
"${compose[@]}" exec -T postgres sh -c 'psql -q -U "$POSTGRES_USER" -d postgres -c "DROP DATABASE IF EXISTS \"$POSTGRES_DB\" WITH (FORCE);" -c "CREATE DATABASE \"$POSTGRES_DB\";"'
gunzip -c "$from/database.sql.gz" | "${compose[@]}" exec -T postgres sh -c 'psql -q -U "$POSTGRES_USER" -d "$POSTGRES_DB"' > /dev/null
echo "4/4  Starting Stonky…"
"${compose[@]}" up -d
echo "Done. Open the app and press Cmd+Shift+R."
