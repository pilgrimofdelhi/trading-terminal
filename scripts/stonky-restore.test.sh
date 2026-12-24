#!/usr/bin/env bash
# stonky-backup.sh and stonky-restore.sh for real against a scratch PostgreSQL,
# with a stand-in for `docker` that runs their commands here instead.
#
#   PGHOST=127.0.0.1 PGPORT=5544 PGUSER=postgres ./scripts/stonky-restore.test.sh
#
# It makes and drops the databases stonky_test and stonky_test_restore there.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
: "${PGHOST:?a scratch PostgreSQL: PGHOST, PGPORT, PGUSER}"
case "$PGHOST" in 127.0.0.1 | localhost | /*) ;; *) echo "only on this machine"; exit 1 ;; esac
work="$(mktemp -d)"
trap 'rm -rf "$work"; psql -qX -d postgres -c "DROP DATABASE IF EXISTS stonky_test WITH (FORCE)" -c "DROP DATABASE IF EXISTS stonky_test_restore WITH (FORCE)" 2>/dev/null' EXIT
export WORK="$work" POSTGRES_USER="${PGUSER:-postgres}" POSTGRES_DB=stonky_test
mkdir -p "$work/bin" "$work/repo/scripts" "$work/data/journal"
cp "$here"/stonky-{backup,restore}.sh "$work/repo/scripts/"

cat > "$work/bin/docker" <<'SHIM'
#!/usr/bin/env bash
set -euo pipefail
echo "$*" >> "$WORK/log"
if [ "$1" = compose ]; then
  shift 3
  if [ "$1" = exec ]; then shift 3; exec "$@"; fi
  exit 0
fi
[ -z "${FAIL_DATA:-}" ] || { echo "no space left on device" >&2; exit 1; }
# run --rm -v VOLUME:/data[:ro] -v HOST:/backup[:ro] alpine …
host="${6%:ro}"; host="${host%:/backup}"
shift 7
args=()
for a in "$@"; do a="${a//\/data.tar.gz/@@}"; a="${a//\/data/$WORK/data}"; a="${a//\/backup/$host}"; args+=("${a//@@//data.tar.gz}"); done
exec "${args[@]}"
SHIM
chmod +x "$work/bin/docker"
export PATH="$work/bin:$PATH"

sql() { psql -qAtX -v ON_ERROR_STOP=1 -d "${2:-stonky_test}" -c "$1"; }
ok() { echo "ok    $1"; }
bad() { echo "FAIL  $1"; exit 1; }
is() { [ "$2" = "$3" ] && ok "$1" || bad "$1: $2, not $3"; }
now() { echo "$(sql 'SELECT string_agg(price::text, $$,$$ ORDER BY id) FROM alert') $(cat "$work/data/journal/stops.json")"; }
# What the restore says, and that it went as `$1` says.
restore() { local want="$1"; shift; local code=0; : > "$work/log"; out="$(echo yes | "$work/repo/scripts/stonky-restore.sh" "$@" 2>&1)" || code=$?; [ "$want" = yes ] && [ $code = 0 ] || { [ "$want" = no ] && [ $code != 0 ]; } || bad "restore $*: code $code: $out"; }
untouched() {
  is "$1: nothing replaced" "$(now)" "$2"
  case "$out" in *"Nothing was replaced"*) ok "$1: said" ;; *) bad "$1: not said: $out" ;; esac
  ! grep -q "stop server" "$work/log" && ok "$1: the server was left running" || bad "$1: the server was stopped"
}

sql "DROP DATABASE IF EXISTS stonky_test WITH (FORCE)" postgres
sql "CREATE DATABASE stonky_test" postgres
sql "CREATE TABLE alert (id BIGINT PRIMARY KEY, price DOUBLE PRECISION, message TEXT); INSERT INTO alert VALUES (1, 1300, 'a ''quoted'' one'), (2, 260.5, NULL)"
echo '{"A":1}' > "$work/data/journal/stops.json"; echo x > "$work/data/.hidden"
(cd / && "$work/repo/scripts/stonky-backup.sh" > /dev/null)
made="$(ls -d "$work"/repo/backups/stonky-*)"
was="$(now)"

sql "UPDATE alert SET price = 1; CREATE TABLE newer (x INT)"
echo '{"A":2}' > "$work/data/journal/stops.json"; touch "$work/data/newer"
later="$(now)"

# A dump that fails half way, one cut short, one damaged, a data folder damaged.
for what in wrong short damaged data; do
  b="$work/repo/backups/$what"; cp -r "$made" "$b"
  case $what in
    wrong) { echo "INSERT INTO nowhere VALUES (1);"; gunzip -c "$made/database.sql.gz"; } | gzip > "$b/database.sql.gz" ;;
    short) gunzip -c "$made/database.sql.gz" | head -n 30 | gzip > "$b/database.sql.gz" ;;
    damaged) head -c 200 "$made/database.sql.gz" > "$b/database.sql.gz" ;;
    data) head -c 60 "$made/data.tar.gz" > "$b/data.tar.gz" ;;
  esac
  restore no "backups/$what"
  untouched "$what" "$later"
done

FAIL_DATA=1 restore no "backups/${made##*/}"
case "$out" in *"half way"*"run this again"*) ok "a full disk half way: said" ;; *) bad "half way: $out" ;; esac

restore yes "backups/${made##*/}"
is "the backup is back" "$(now)" "$was"
is "what came after it is gone" "$(sql "SELECT to_regclass('newer') IS NULL")$([ -e "$work/data/newer" ] && echo there)" t
is "no second database left" "$(sql "SELECT count(*) FROM pg_database WHERE datname = 'stonky_test_restore'" postgres)" 0
restore yes "$made"
is "by its full path, again" "$(now)" "$was"
