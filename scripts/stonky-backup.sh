#!/usr/bin/env bash
# Back up Stonky on a Mac (compose.mac.yml): everything the server keeps under
# /data (prices, delivery, corporate actions, announcements, financials, the
# sector indices, your tradebook) and the database (layouts, drawings, alerts,
# journal), into backups/stonky-YYYYMMDD-HHMM/ beside this repository's
# files.
#
#   ./scripts/stonky-backup.sh
#
# Run it from the folder compose.mac.yml is in, with Stonky running. The
# tradebooks you imported are in it (the data folder's journal/tradebook.json).
# An imported holdings file lives only in your browser and is not: keep that CSV.
# Restore with ./scripts/stonky-restore.sh backups/stonky-…
set -euo pipefail
cd "$(dirname "$0")/.."
compose=(docker compose -f compose.mac.yml)
volume="tradoor-mac_data"
out="backups/stonky-$(date +%Y%m%d-%H%M)"
mkdir -p "$out"

echo "1/2  Saving the database (layouts, drawings, alerts, journal)…"
"${compose[@]}" exec -T postgres sh -c 'pg_dump -U "$POSTGRES_USER" "$POSTGRES_DB"' | gzip > "$out/database.sql.gz"

echo "2/2  Saving the data folder (prices, announcements, financials…): this can take a few minutes…"
docker run --rm -v "$volume":/data:ro -v "$PWD/$out":/backup alpine tar czf /backup/data.tar.gz -C /data .

echo
echo "Done: $out"
du -sh "$out"/* | sed 's/^/  /'
