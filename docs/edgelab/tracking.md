# Paper tracking

Edge Lab → Tracking. The studies (swing-plans.md, my-exit-plan.md, my-entry-and-exit.md) looked
at the same past years three times. This follows one fixed rule on days that had not come when it
was begun. On paper: no broker, no order, nothing of the paper account or the journal.

Rules and sums: `crates/edgelab/src/plans/track.rs`. Files and evenings:
`bins/server/src/edgelab/tracking.rs`. Page: `web/src/panels/Tracking.tsx`; words
`web/src/lib/tracking.ts`; file `tracking-export.ts`.

## The rules, version 1

The main setup of My entry and exit at the next open; the 15% stop on the close, then the 20%
trailing one; ₹10 lakh, 1% risked, so 6.67% a position, ten at most; the order of an evening's
signals by a hash of symbol and day. All by the study's own functions. Beside it:

- his own plan with a 5% stop, from the same signals;
- 50 lists: each evening, as many stocks as there are signals, by a hash of symbol, list and day,
  from the same strong stocks, in the setup or not; sold as the main one;
- NIFTY 50 and 500 from the first evening's close.

A track of another version is read and not gone on with. The charges are kept with the rules.

## An evening

It waits for NSE's own files of the day, stocks and indices, not the broker's provisional ones; five
minutes more; then for the turn of the heavy jobs, at the lowest priority. Every session since the
last one written is done in order, each from the prices up to it. One written after the next session
opened is marked late. If the prices are built again meanwhile, it stops and begins again later.

One file a day, `{data}/edgelab/tracks/{id}/days/{day}.json`, written whole and never again: the
bars of the stocks followed, buys, sales, every account's operations with their charges, the
signals and the draws. The state is what the files add up to; there is no other. A year is about
20 MB. The data folder's backup has them. An older Stonky does not look there.

- **A corrected bar** is noted; the bar kept stays.
- **A split** shows as all of a stock's older prices scaled by one factor: what is held is scaled with
  them. A rename is found by the same days under another name.
- **A torn price** (over 40% down or two thirds up overnight) sets the trade aside at the last close
  before it; it is not counted. The study, looking back, leaves such a trade out from the start.
- **A stock that stopped trading** is written out at its last close after ten days; the study, looking
  back, does so the day after its last.

## When it says something

One question, asked once: every main signal, a place in the account or not, against the trades of
the first five lists of the same evenings, over NIFTY 50 for each year in the market, by the study's
own test. The account alone closes far too few trades to tell.

The time is fixed at Start from the newest My entry and exit result on that computer. Its 90% range
for main / next open / 20% trailing against random days gives a standard error `s` over `T` years.
Errors shrink with the square root of time, so a difference of 10 points a year is found 8 times in
10 after `T × (2.8 s / 10)²` years. Not less than five stretches as long as a trade (the test's own
least) nor than a year. The closed trades are what the study's rate gives by then, less those still
open. Without a study: 36 months and 100. Until both are reached the page says "too early to tell".
