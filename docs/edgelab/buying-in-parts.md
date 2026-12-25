# Buying in parts

Edge Lab → Run. The owner's framework: a larger position than a 15% stop allows, bought in parts
with one stop of 6 to 8% on the whole; 15% the absolute limit. The fourth look at the same years.
Pure part `crates/edgelab/src/plans/parts.rs`; page `web/src/panels/Parts.tsx`, words
`web/src/lib/parts.ts`, file `parts-export.ts`. Stocks, costs and judging are design.md's;
the signal and the random days my-entry-and-exit.md's: its main setup, bought at the next open.

## The plan, named before any result

40% at the open; 30% after a close 5% over the first price, 30% after one 10% over it, each at the
next open. The stop, on the close: 15% under the first price while that part is alone, then 7% under
the average of all held, never lower than before; and 20% under the highest close since the first
buy, whichever is higher. All out after 504 sessions. Full size: 1% of the account over 7%, 14.3%.

- **A part is turned down** if the stop with it in would be over 15% under its own price, or at or over
  it, or if the trailing stop is by then over that stop. The trailing stop is held against the stop
  *with* the part, not the 15% one before: that one is passed at +6.25%, and no second part would
  come. It is reckoned with the close that asks and again with the open. Asked for anew each close.
- **Asked for** by a close within 60 sessions of the first buy.
- **At risk** at the stop's own price: 0.86R with the first part, 0.70R with two, 1R with three. So
  "the same risk" as one buy is the planned one.

Beside it: 6% and 8% on the whole; four quarters at 0, +4, +8, +12%; the second part on a dip (back
within half an average day's range of the 20-day average after a whole range over it since the
buy, and not 7% under the first price; the third part does not wait for it); half sold at +50% over
the average; the trailing stop 15% once 100% up; sold on the 60th session if not 5% up.

Against: one buy with the 15% stop and 20% trail (Tracking's), one with a 7% stop, NIFTY 50.

## In R, and for the money

1R is 1% of the account in every row. A plan with 14.3% of the account in a stock makes more in R than
one with 6.7% when stocks rise, edge or none. So each is judged twice against one buy with 15%, trade
by trade: in R, and in points over NIFTY 50 a year for each rupee in the market (money times days).
Better in the first alone is said to be a larger bet. One Holm family of 26: nine plans twice against
one buy with 15%; the plan twice against one buy with 7%; the plan and both single buys against
NIFTY 50 and against the random days.

5R is +35% on a full position in parts and +75% for one buy with 15%, so it does not compare rises:
beside it stands how often the stock closed 50% over the first price while held, and how often a
trade made 50% on its money.

## Accounts

At 1% planned, ten places. **As the plan is**, told first: a position is begun only if all of it fits
in the cash, single buys too, and the money of the later parts is set aside for them. It is free
again when they are bought, when the trade ends, or from the close at which none can come any more:
the 60th session, half sold, or the trailing stop over every stop a part could still have (after a
close about 24% over the first price, with one part). **Money not set aside**: each buy takes what
cash there is, held positions' parts before new signals and both in the order drawn. The first
version had only this one and called it the plan. Every account tells what part of the money planned
for first buys and for later parts was bought, and the signals skipped for want of cash.

The three again, as the plan is, at a lower risk each until all have the least worst fall, or the
least money invested, of the three: levelled over all years, not in the later part by itself.

## The 50% rally

Counted on closes, before a close 7, 8 or 15% under the price paid, for buys whose 24 months are
over: a fall shows sooner than such a rise. A buy with a price that tore apart anywhere in those 24
months, sold by then or not, or in the year before, is left out and counted. The random days count
by the week of the setup's buys, as in every row.
