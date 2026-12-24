# Going back to the version of before

For Stonky on a Mac from the image (`compose.mac.yml`). Nothing here needs any
code. Type each line in Terminal, in Stonky's folder, and press Return.

## Before every update

    ./scripts/stonky-backup.sh

Wait for `Done: backups/stonky-…`: that folder holds everything (layouts,
drawings, alerts, journal, prices). Then note the version you are on, to be able
to name it later:

    docker tag ghcr.io/pilgrimofdelhi/trading-terminal:personal stonky:before

Then update as always:

    docker compose -f compose.mac.yml pull && docker compose -f compose.mac.yml up -d

## If the update is no good

Which of the two depends on what you are going back to.

**To a version of 24 December 2026 or later** (it has this page): its server
starts on the newer database as it is. Nothing is lost.

    docker tag stonky:before ghcr.io/pilgrimofdelhi/trading-terminal:personal
    docker compose -f compose.mac.yml up -d --pull never

**To a version of before that** (the one you had when you first got this page):
its server refuses a database the new one has been at, and would start over and
over. It needs its own database back, from the backup made before the update.
**Drawings, alerts and journal notes made since that backup are lost.**

1. Keep what there is now as well, in case you want it after all:

       ./scripts/stonky-backup.sh

2. Take the old version:

       docker tag stonky:before ghcr.io/pilgrimofdelhi/trading-terminal:personal

3. Put the backup of before the update back (its folder's name, not the one
   just made: `ls backups` lists them by date). It asks you to type `yes`:

       ./scripts/stonky-restore.sh backups/stonky-YYYYMMDD-HHMM

4. Open http://127.0.0.1:8080 and press Cmd+Shift+R.

Do not run `pull` until there is a newer version you want: it would bring the
one you left back.

## How to tell it worked

    docker compose -f compose.mac.yml ps

`server` says `Up` and stays so for a minute. If it says `Restarting`, step 2
or 3 was missed: do them again. Neither step touches the backups.
