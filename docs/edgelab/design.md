# Edge Lab

What the owner's ideas would have made after costs, on the history this server keeps. Four
tests, a button each: Buying in parts (buying-in-parts.md), My entry and exit
(my-entry-and-exit.md), the Winners study (winners-study.md: what far risers had in common) and the Momentum portfolio (below). Tracking (tracking.md) follows one of
them on days to come. What was tried before and taken out: what-was-tried.md.

| | |
|---|---|
| Studies, tracking, momentum: pure logic | `crates/edgelab` (`plans/`, `momentum.rs`) |
| Data, runs, API | `bins/server/src/edgelab.rs`, `edgelab/tracking.rs` |
| Panel | `web/src/panels/EdgeLabPanel.tsx`, a view and a `lib/` file for each test |

The crate also holds Holdings → Analytics' exit test (`exits`, `building`, `uptrends`,
`rsi_weeks`) and the screens' lists day by day (`lists`) for the setup quality.

## What the studies share

**Data.** Companies listed now (INE ISINs, no funds), and every one the kept NSE files since 2018
have that no longer trades: `Bhavcopy::gone` reads those off the day files at each run, adjusted as
listed ones are. A trade in one is valued out at its last close. A stock counts on days it traded
₹10 crore a day over 20. No floor on price: prices are adjusted for later splits. Days are cleaned
first: no close, no day; no open, the close before.

**Dealing.** Decided on a close, done at the next open. A buy waits while the stock is locked at its
upper limit or not traded (ten days at most), a sale while locked at the lower. Slippage a side by
the 20-day value before: 0.1% from ₹100 crore, 0.2% from 25, 0.3% from 10, 0.5% from 5, else 1%.
Delivery charges an order. All out after 504 sessions.

**His plan's bar.** Read in this order: its open (a sale waiting; the stop, if opened at or under
it; a target, if opened over it), the stop, the targets, the close.

**Judged.** Months resampled in blocks as long as a trade is held (3 to 12), Student's t with one
degree less than there are blocks with a case (at least 5, and 30 cases), Holm over all of a
study's tests, both halves the same way. The later part is from 2024, which had been read before
these studies were written: no clean check.

**Accounts.** ₹10 lakh, ten positions, a fifth in one at most, 50 random orders of the signals.

**Cannot tell.** Dividends are in nothing. Companies gone before 2018 are in none of it.

## Momentum portfolio

A portfolio, not a trade rule (Jegadeesh & Titman 1993; NSE's Nifty200 Momentum
30 in spirit), on daily bars from the start of the daily store (2018 on the
owner's server):

- **Rebalance** on the last session of every month (or every N months): scores
  at that close, trades at the **next session's open** with slippage (default
  0.1% a side) and the journal's delivery charges.
- **Universe** at each rebalance, point in time: stocks that traded that day,
  with 273 sessions of history and a close ≥ the floor price, the top 300 by
  6-month average traded value.
- **Scores** (each its own portfolio): *12-1*, the return from 12 months back to
  1 month back; *volatility-adjusted*, the 6- and 12-month returns over the year's
  annualised volatility of daily log returns, each z-scored across the universe
  and averaged (NSE's method; its final normalisation keeps the order).
- **Holdings**: the top 25, equal weight when bought; a holding is kept while it
  ranks within 1.5 × 25 (the buffer cuts turnover); the rest go to the best not
  held. Kept holdings are not resized. A new name gets an equal share of the
  equity at the open, as cash allows. A stock with no bar on the open is sold (or
  bought) at its next open.
- **Regime** (a second version of each score, on by default): NIFTY's close at
  the rebalance under its 200-day average: everything to cash until a rebalance
  finds it above. Cash earns nothing.
- **Benchmarks**: NIFTY 50 bought and held (and NIFTY 200 when its daily bars are
  kept as `NIFTY_200_NSEI`), on the same days, no costs.
- **Figures**: CAGR, annualised volatility, Sharpe and Sortino against a
  risk-free 6% a year (configurable), max drawdown, worst and best month, months
  up, months beating NIFTY, turnover a year (half of all bought and sold over the
  average equity), charges; a table year by year against NIFTY; the equity curves
  on a log scale.
- **Biases, stated on the page**: *survivorship* (companies delisted before the
  store began are missing; they are mostly past losers, so the history leans
  optimistic, perhaps by a few percent a year); prices back-adjusted for splits
  and bonuses but **no dividends** on either side (both are price returns); fills
  at the open with a flat slippage (the 300 most traded stocks; small for them).

## Runs and the API

One run at a time, on its own thread at the lowest priority, resting between; a second start
answers 409; a panic fails that run and frees the lab. A run is `{data}/edgelab/runs/{id}.json`
(0600; folders 0700). One left running by a restart is marked failed. The newest 40 are kept. A
study on the same days with the same account and version is the answer there is. Runs of tests taken
out since stay on the disk: neither listed, counted nor removed.

All routes are the owner's alone (401 signed out, 403 for another account):

| Route | |
|---|---|
| `GET /api/edgelab/setups` | the defaults a run starts from |
| `GET /api/edgelab/coverage` | what data there is, by stock and year (cached 10 min) |
| `POST /api/edgelab/runs` | `{mode: parts, entryPlan, winners or momentum, …}`: `202 {id}`; 400 with the reason, also for a test no longer offered |
| `GET /api/edgelab/runs`, `…/{id}` | the list without results; one with its result, or its progress |
| `GET …/{id}/stories/{n}` | one case of a Winners study, drawn |
| `POST …/{id}/cancel`, `DELETE …/{id}` | 409 when not running; 409 while running |
| `/api/edgelab/tracks…` | tracking.md |
