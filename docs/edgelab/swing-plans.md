# Swing plans

Edge Lab's first mode, one button: which entry, exit, buy back and way of putting the
money in would have paid on every NSE company. The owner's question: "decide the initial
entry and SIP entries" and run it on the whole market instead of on his trades. All of it
was fixed before any result. Pure part `crates/edgelab/src/plans/` (`entries.rs`,
`trade.rs`, `account.rs`, `mod.rs`); a run like any other of `bins/server/src/edgelab.rs`
(one at a time, lowest priority, progress, stop). Page `web/src/panels/SwingPlans.tsx`,
words `web/src/lib/swing-plans.ts`, file `swing-plans-export.ts`.

## Data

- **Companies**: listed now (INE ISINs, no funds), and every one the kept NSE files since
  2018 have that no longer trades. Those are written nowhere else: `Bhavcopy::gone` reads
  them off the day files at each run, adjusted as listed ones are. A trade in one is
  valued out at its last close and counted.
- **Main time**: the store's own days, 2018 on. The broker's older ones, companies listed
  today alone and volumes not adjusted for splits, are run apart as "the years before":
  never judged, nor used to choose.
- A stock counts on days it traded ₹10 crore a day over 20. No floor on price: prices are
  adjusted for later splits, and a floor on them would drop just the stocks that rose.
- Days are cleaned first: no close, no day; no open, the close before.

## Dealing

Decided on a close, done at the next open. A buy waits while the stock is locked at its
upper limit or not traded (ten days at most, then it is not made and is counted), a sale
while locked at the lower. Slippage a side by the 20-day value before: 0.1% from ₹100
crore, 0.2% from 25, 0.3% from 10, 0.5% from 5, else 1%. Delivery charges an order.

## Steps

| | What | Against |
|---|---|---|
| A | New uptrend; pullback in an uptrend; already up 100%; breakout from a tight base (the Screener's own VCP, Flat base and Pocket pivot). One buy, 3, 6, 12 months | ten random liquid stocks a session, the same days |
| B | 14 exits on each entry, at most 24 months | the 15% stop |
| C | 10% and 15% stops with one buy back over the first price within 126 sessions | without |
| D | Five ways to put the money in, sold by E's exit | all at once |
| E | The best entry, exit and way over the first 60% of the time; then that one on the last 40% | NIFTY 50, and random stocks |
| F | It as an account of ₹10 lakh, 1% risked, ten positions, a fifth in one at most, strongest first | a plain plan, random stocks, NIFTY 50, 200, 500 |

**The measure** of B, D's choice and E: over NIFTY (the same money put in and taken out on
the same days), for each year in the market.

**E uses nothing later**: a trade still open when the first part ends is valued that day.

**Judged**: months resampled in blocks as long as a trade is held (3 to 12 months), Student's t
with one degree less than there are blocks with a case (at least 5, and 30 cases), Holm within
a step, both halves the same way. E is one look and both its gaps must pass, each at 5%.

**F**: signals beyond the places are taken by the Trade Plan's strength score; 200 random
orders show what that is worth against luck. The random account is the middle of its 200.

## Kept

An answer stands until NIFTY's last day kept changes: the button again on the same day, with
the same account, gives it back. `VERSION` in `mod.rs` makes older ones void.

## Cannot tell

Dividends are in nothing. Demergers and rights not in the exchange's previous close look like
falls. Companies gone before 2018 are in none of it.
