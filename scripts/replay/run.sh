#!/usr/bin/env bash
# Runs the server in replay mode (docs/phase-c/replay.md): past 1-minute bars
# played back as the live feed on an accelerated clock, in local mode, against
# a throwaway database and data folder. Development only: paper orders alone,
# never a real one.
#
#   scripts/replay/run.sh FIXTURE_DIR DATA_DIR [PORT]
#
# DATABASE_URL must name a throwaway Postgres database (its tables are made at
# start). The web app is served from web/dist when it is built
# (`cd web && deno task build`). The clock starts paused at 09:00 of the first
# day: `POST /api/replay {"action":"resume"}` (scripts/replay/scenario.py does).
set -euo pipefail
fixture=${1:?fixture folder (manifest.json, bars/)}
data=${2:?a data folder of its own: never the real one}
port=${3:-8090}
: "${DATABASE_URL:?DATABASE_URL: a throwaway Postgres database}"
root=$(cd "$(dirname "$0")/../.." && pwd)
[ -f "$fixture/manifest.json" ] || { echo "no manifest.json in $fixture" >&2; exit 1; }
mkdir -p "$data"
web=()
[ -d "$root/web/dist" ] && web=(TRADOOR_WEB_DIR="$root/web/dist")
cd "$root"
cargo build -q -p tradoor-server
exec env TRADOOR_REPLAY="$fixture" TRADOOR_LOCAL_MODE=true TRADOOR_DATA_DIR="$data" TRADOOR_BIND="127.0.0.1:$port" \
  TRADOOR_LIQUIDATIONS= TRADOOR_OPEN_INTEREST= TRADOOR_DHAN_CLIENT_ID= "${web[@]}" \
  "$root/target/debug/tradoor-server"
