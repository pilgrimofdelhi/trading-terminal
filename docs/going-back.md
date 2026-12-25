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

## If you have no `stonky:before`

Every version built from 24 December 2026 on is also kept under a name of its
own: `personal-`, its day and its commit, such as `personal-20261224-1a2b3c4`.
They are listed, only to you, on GitHub: the repository's page, **Packages**,
`trading-terminal`. Take the one you want (its name in place of the example's),
then go on below as if you had tagged it yourself:

    docker pull ghcr.io/pilgrimofdelhi/trading-terminal:personal-20261224-1a2b3c4
    docker tag ghcr.io/pilgrimofdelhi/trading-terminal:personal-20261224-1a2b3c4 stonky:before

A version of before that day has no such name: only the `docker tag` line above,
run before the update, keeps it.

## If the update is no good

Which of the two depends on what you are going back to.

**To a version of 24 December 2026 or later** (it has this page): its server
starts on the newer database as it is. Nothing is lost.

One thing to know if you set **trailing stops** (My position): a version of before
them reads each as a fixed stop at its last level, and does not tell you when a
day closes under one. If you change any stop there, all the trailing ones stay
fixed after you come back; if you change none, they trail again.

**Edge Lab**: a version of before 25 December 2026 does not list the runs made after it, and the
newer one does not list the tests taken out since. Neither changes the other's files: each is there
again in the version that made it. Your tracking goes on in both.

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
   just made: `ls backups` lists them by date). It asks you to type `yes`. It
   tries the whole backup first: if it says `Nothing was replaced`, nothing was:

       ./scripts/stonky-restore.sh backups/stonky-YYYYMMDD-HHMM

4. Open http://127.0.0.1:8080 and press Cmd+Shift+R.

Do not run `pull` until there is a newer version you want: it would bring the
one you left back.

## How to tell it worked

    docker compose -f compose.mac.yml ps

`server` says `Up` and stays so for a minute. If it says `Restarting`, step 2
or 3 was missed: do them again. Neither step touches the backups.
