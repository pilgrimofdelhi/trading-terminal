# My exit plan

Edge Lab → Run, beside the swing plans: the owner's own way out, tested on strong stocks
in an uptrend. A study of its own: its trades, tables and tests touch nothing of the swing
plans'. Pure part `crates/edgelab/src/plans/mine.rs`; page `web/src/panels/MyExit.tsx`,
words `web/src/lib/my-exit.ts`, file `my-exit-export.ts`. Data, liquidity, slippage and
charges are the swing plans' (swing-plans.md).

## Entry

The Screener's own Trend template with an RS rating of 80 or more. The owner's day of buying
is discretionary, so none is made up: 50 lists are drawn by chance. In a list, every second
session one qualifying stock is bought at the next open, and not drawn again for 252
sessions. Beside each trade a random liquid stock is bought after the same close.

## Exit

- **Stop** on all shares, 3, 4, 5 and 6% (8, 10, 15% beside them) under the price paid, never moved.
- **25%** of the first shares at +40%, **25%** at +50%, limit orders.
- **50-day rule**: a close under the average sells what is held at the next open, from the buy on.
  Three variations begin it once the stock was 10% up in the day, 20% up, or both targets are sold.

One daily bar is read in this order: its open (a sale waiting from the close before; the stop, if
opened at or under it; a target, if opened over it), then the stop, then the targets, then the
close. A bar that touched stop and target is the stop's, and counted. The day bought counts whole.
A stock at one price all day under the close before, or not traded, sells nothing: a stop
touched then is sold at the first open that can be, wherever that is. Slippage is on every
sale but a limit's.

Compared with, on the same trades: the same stops decided on the close; and the swing plans'
200-day, 50-day, 20% trailing and 12-month exits as they are there (a 15% stop, on the close).

## Told

Best gain is by the day's high while held, the day of the sale counting only for what surely came
before it. *Given back*, of trades sold after a best gain of 20% or more: the part of it gone at the
last sale. *Round trips*: up 20% or more, ended at a loss. *Closed too early*: sold by the 50-day
rule before +40%, over +40% from the price paid within 252 sessions; the same is told of
stop-outs. Both only of sales at least that old.

**Judged** as the swing plans are, over all lists together, months in blocks. One Holm family:
each exit over NIFTY 50, over the random stocks and over the 200-day exit, for each year in the
market; each variation over his plan with that stop; each stop in the day less on the close.
That is 108 tests, so only large, steady differences pass.

**Accounts**: each list by itself, ₹10 lakh, ten positions, 1% or 0.5% risked and a fifth in one
stock at most, which decides the size for stops under 5% at 1%. Sales in the day are money the
next day.

**Later part**: from 2024. The swing plans had been read to the end of it before this was
written, so it is no clean check, and the page says so.

Since version 2, trades across a price that tore apart overnight are left out and listed
(my-entry-and-exit.md); `with_torn` of a row is what version 1 told.
