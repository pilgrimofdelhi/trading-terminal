# Exit test (Holdings → Analytics)

Two questions of the owner's, worked out on his server when the view is opened.
Pure parts: `crates/edgelab/src/exits.rs` and `rsi_weeks.rs`. Server:
`bins/server/src/tradebook/exits.rs` (`GET /api/tradebook/exits`, `/exits/rsi`; the
owner's alone, private, kept until the tradebook or the days change). Page:
`web/src/panels/ExitTest.tsx`, words in `web/src/lib/exit-test.ts`; both are in the
Analytics export.

## 1. His own buys, with other exits

**Unit**: a delivery position from nothing held to nothing held, or to today, as
`roundsOf` reads the tradebook. Left out and counted: parked funds, positions held
through a rights issue, demerger or unexplained fall, those with no price here at
the buy, those whose price paid is not the chart's. A stock that stopped trading
stays in at its last close.

**The list is fixed** (each more tried makes the best likelier to be luck): what he
did; held to today; a stop 8, 10, 15 or 20% under the first buy price; 20% under the
highest close since; a close under the 50-day average once there has been one over
it; the same with a 15% stop; the second, or third, weekly RSI of 80 with a 15% stop.

**Mechanics**: signal on a close, sale at the next open less 0.1%, his charges. A
stop the price gapped over fills at that open. A day at one price all day under the
close before (locked at the lower limit), or without trades, is passed over and told.
That is read off daily bars: past price bands are not kept. No re-entry, and nothing
credited for money freed early.

**Two readings**: *equal money*, one buy on the first day; *real money*, his lots
bought before the rule's exit day, his own part sales not made, later lots left out
and told. A rule watches the first buy in both. A position holds any number of dated
buys (`Position::lots`).

**Shaken out**: sold by the stop under the price paid, and later closed 25% or more
over that price.

**Verdict**, on equal money: the average paired difference from what he did, months of
entry resampled in blocks of 3 to 12 months (as long as the middle position was
held), two-sided, Holm over all rules. *Clearly better* or *worse* also needs the same
sign in both halves of the entries and without the 3 positions that differ most.
Under 30 positions, or entries in under 8 blocks, it is *too few to judge*: *held to
today* mostly is, as every such result ends on the same day.

## 2. Weekly RSI at 80 a second and third time

**His idea**: RSI passes 80, falls back while price rises on, passes 80 again a month
or two later, and price stalls.

**Episode**: first weekly close at 80 or more after 13 weeks without one; the second is
the next after a close under 80, within 9 weeks of the first; the third after another
dip, in the same 9. 13 weeks is shown as the one other setting, not judged.
Companies listed on NSE, liquid that week (₹10 crore a day over 20 days, ₹50).

**Measured** from the next open over 4, 8, 13 and 26 weeks, less NIFTY. A stall is doing
worse than otherwise, so the second and third are set against (a) every liquid stock at
RSI 70 to 80 in the same week and in no episode, week by week, and (b) every first
time. The same stocks' own first times are shown but **not tested**: a stock only gets a
second time if its price held up after the first, so they look good by how they were
picked and would make the idea look true whatever is.

**Verdict**: 16 one-sided tests (2 times, 2 controls, 4 spans), weeks resampled in blocks as
long as the span, Holm, the latest 30% of the weeks agreeing; at least 30 events in 20
weeks and 8 separate spans. *Holds* needs both controls over one span; one alone is
*half*. Under 3 years of weeks it says the history is too short.

**Bias**: companies delisted since are missing, and mostly fell first.
