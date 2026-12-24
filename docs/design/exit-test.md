# Exit test (Holdings → Analytics)

Four questions of the owner's, worked out on his server when the view is opened.
Pure parts: `crates/edgelab/src/exits.rs`, `building.rs`, `rsi_weeks.rs` and `uptrends.rs`. Server:
`bins/server/src/tradebook/exits.rs` (`GET /api/tradebook/exits`, `/exits/rsi`, `/exits/trends`; the
owner's alone, private, kept until the tradebook or the days change). Page:
`web/src/panels/ExitTest.tsx` and `ExitTrends.tsx`, words in `web/src/lib/exit-test.ts` and
`exit-trends.ts`; all are in the Analytics export.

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

## 3. Ways to build a position

₹1 lakh planned for each case, on (a) the day and price of each of his first buys and
(b) every uptrend start of part 4, put in five ways: all on day one; a fortieth a
session for 40; 40%, then 30% after the first close 10% over the first price and 30%
after the first 20% over; 40%, then the rest over the next 40 sessions; the same, a
day's part left out for good when the close before was under the average paid.

Buys after the first are at the open plus 0.1%, on what the close before told; a day
that cannot be bought passes its money to the next. Charges are each order's own: his
broker charges no fixed sum on a delivery buy, so many small buys cost what one does,
and only a sale has one. Shares are fractions.

**Holds**: a 15% stop under the average paid, else 12 months; 6 months; 12 months (126 and
252 sessions). A case too young for a hold is out of it whole, also one already stopped.

**Told**: result on money planned and on money put in, money never put in, the price paid
over the first, the worst fall (from the plan's best close), how often stopped. Result
and worst fall are judged against one buy: paired, blocks of months as long as the
hold, Student's t with one degree less than there are such stretches (at least 5, and 30
cases), Holm over ways, holds and both measures, both halves agreeing.

## 4. How long uptrends last

**His claim**: a new uptrend generally runs one to two years with pullbacks in between.

**Start**: the highest close of 252 sessions, 50-day average over the 200-day, the
200-day over its own 20 sessions before, none such in 126 sessions, liquid. It needs 378
sessions of prices. Bought at the next open. **End**: the 50-day under the 200-day, or 30%
under the highest close. Unfinished trends count as running for as long as known
(Kaplan and Meier). Gains are of trends begun 504 sessions ago or more, chosen by when
they began; by year they are so far.

**Pullbacks** (5% or more, before a new high) are told apart for trends of 12 months or more
and for those that failed: known only afterwards. The fall a trend ended in is apart.
**Stops** of 8, 10, 15 and 20% under the start price and trailing: how many of the good
trends sold in their first 12 months, how many of the failed cut before their end.

**Judged** in one Holm family, 12-month blocks: more or fewer than half past 12 months, in
both readings; and each group by the year before (50 to 100, 100 to 200, over 200%) against
under 50%, by the next 12 months over NIFTY and the deepest fall in them.
