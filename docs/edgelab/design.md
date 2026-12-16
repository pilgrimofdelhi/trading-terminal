# Edge Lab: design, assumptions and how to read it

Edge Lab answers one question before real money is at stake: **does a setup make
money after costs, on our own history, with the rules the live engine trades by?**
It replays the trading rulebook (docs/trading-rulebook.md) over the daily and
5-min bars the server keeps, with charges and slippage, and reports statistics
that are meant to be distrusted in the right places.

| Part | Where |
|---|---|
| Backtester (pure logic, no I/O) | `crates/edgelab` (`tradoor-edgelab`) |
| Rules it runs | `crates/engine` (`tradoor-engine`), unchanged: the live engine's own functions |
| Charges | `tradoor_engine::charges` (moved there from the journal; the journal re-exports it) |
| Server: data, runs, API | `bins/server/src/edgelab.rs` (`/api/edgelab/*`) |
| Panel | `web/src/panels/EdgeLabPanel.tsx`, `web/src/lib/edgelab.ts`, `edgelab.css` |

## 1. Same rules as live, not a copy of them

Nothing about the rules is re-implemented. A run calls, for every simulated session:

- **Entry**: `entry::evaluate_bar` (through the setup's `on_bar`) with an
  `EntryInput` built from the bars seen so far: PDH, today's low so far, daily
  ATR(14) as of the previous close, RVol at the bar's close, entries taken today,
  whether the last trade was stopped out.
- **Sizing and risk**: `sizing::prepare_entry` (stop = farthest of today's low,
  1% and 0.5×ATR; qty from 0.5% risk, capped by 50% notional and by margin at
  MIS 5×) and the day's `RiskBook` (2% open risk, 2% daily loss with its sticky
  lock).
- **Position**: `Position::open`, `on_tick`, `on_bar` (with `Trail5m` warmed on
  the 120 5-min bars before the session and the session's bars up to the fill, as
  the live service seeds it), `on_fill`, `exit`, `carry`, `switched_to_mtf`,
  `on_session_open`.
- **15:00 review**: `review::review`.
- **Charges**: `ChargesModel::estimate` on the trade's fills, delivery rates for a
  carried trade, as the journal does. The server passes the owner's
  `{data}/journal/charges.json` over the defaults.

What Edge Lab adds is the *market* (the bars, in order) and the *broker*: the
engine returns actions (`PlaceStop`, `ModifyStop`, `PartialExit`, `Exit`,
`SwitchToMtf`), the simulator keeps them as working orders and fills them against
historical prices.

## 2. The simulation, step by step

**Pass 1, daily bars only** (`prepare.rs`). The trading calendar is NIFTY 50's
days (every stock's, if NIFTY has none). Per calendar day, as of its close:
NIFTY's 50-day SMA and 63-session return, breadth (share of stocks with 50 days
behind them above their 50-DMA; needs ≥ 10 stocks), each sector's average
3-month return less NIFTY's (needs ≥ 3 stocks). Per stock-day, a **candidate**
when: the previous trading day's bar exists (the live rule: no PDH, no entry);
the stock has 5-min bars kept for that day; 20-day average traded value (close ×
volume, the 20 sessions before) ≥ ₹10 cr; previous close ≥ ₹50; and the setup's
prefilter says it *could* trigger (the day's own high above PDH and its low under
PDH × 1.03). The prefilter reads the day's own daily bar, but only as an upper
bound: it drops days on which no 5-min close above PDH within the band is
possible, never one on which it is. Everything a candidate carries (PDH, ATR,
liquidity, RS, growth) is as of the previous close or earlier.

**Pass 2, session by session** (`run.rs`). For each session in the period, the
candidates that pass at least one variant's daily filters get their 5-min bars
read once: the session's, and the 30 calendar sessions before it, which make the
**RVol baseline** with `tradoor_brokers::rvol::baseline` (rvol.rs's own maths:
the latest 20 usable sessions of ≥ 60 slots, at least 10) and the trail's warm-up.
RVol at a bar is the session's cumulative volume through that bar over the
baseline's expectation at the bar's close: nothing after the bar is read (a test
inflates a later bar's volume and checks the earlier readings do not move). Every
variant's book then trades the session over the cases its filters pass.

**Inside a session** (`sim.rs`), slot by slot from 09:15:

1. **The bar's path.** Up (or flat) bars walk open → low → high → close; down
   bars open → high → low → close. Between two points the price passes every
   level on the way; the walk stops at each level that matters (a waiting entry's
   limit, the stop's trigger, the +4% partial level) so the engine sees the tick
   it would have seen. A stop and the +4% level in one up bar: the stop first
   (conservative).
2. **Entry fill.** A signal at a bar's close places a buy limit at that close +
   0.1% (the rulebook's "last + 0.1%", up to a tick). It fills **only in the next
   bar of that stock**: at the open plus slippage when the open is at or under the
   limit (never above the limit), else at the limit if the bar's path reaches it.
   It never fills after the live ticket's deadline either (`entry_deadline`: the
   ticket's time to live, `ticketTtlSec`, and never past `entryEnd` + 1 minute), so
   a 14:00 signal fills only in the 14:00 bar's first minute: at its open, or at the
   limit if the walk reaches it by 14:01. Not reached, it is cancelled (counted as
   *unfilled*) and the stock may signal again at a later close, as live (a rejected
   or expired ticket does not drop the stock).
3. **Stops and sells.** The SL-limit fills at its trigger less slippage, never
   below its limit. A price already under its limit (a gap through) is the
   engine's: it sells at an aggressive limit, filled at that price less slippage
   (`stopGap`). The partial and the trail/square-off exits fill at the price less
   slippage, never below their limit.
4. **Bar close.** Each open intraday position's `Trail5m` takes the bar and
   `on_bar` moves the stop or exits (`trail`). The daily-loss lock is updated.
5. **Times.** At 15:00 (`reviewAt`) the review, when carry is on; at 15:15
   (`squareOff`) carry or square off at the last price less slippage.
6. **Signals.** Each watched stock with no position and no waiting entry: the
   setup's `on_bar`. Signals at one close are taken in order of RVol (then
   symbol); each goes through `prepare_entry`, the day's entry limit (4 by
   default, waiting entries counted) and the open-risk check (waiting entries'
   risk counted too: see §5).

**Carry (off by default).** With carry on, the 15:00 review runs with every stock
taken as MTF-eligible, no results/board-meeting dates (none kept historically, so
that check passes), margin assumed, NIFTY's last 5-min close at 15:00 (its daily
close where its 5-min bars are missing: 30 minutes of look-ahead, counted as
`reviewDailyNifty`). A carried trade sells and buys back at the 15:15 price with
slippage both ways (the live carry). Each later session runs on the stock's
**daily bar**: `on_session_open` (stop up to the previous day's low; an open at
or under it exits at the open), then the day's path as one bar, always open →
low → high → close (a day is too long to guess the order: the stop goes before
the +4% partial, whichever way the day closed). MTF interest is
charged per calendar night at 15.49% a year on the financed 75% (the paper
broker's figures) and booked as a realised cost of the day, as the rulebook
says. A carried stop above entry that fills is reported as `mtfTrail` (the engine
calls it breakeven). It is off by default because two of the review's six checks
cannot be judged historically and held days are coarse.

## 3. Setups and variants

A setup (`setup.rs`, trait `Setup`) answers two things: *could it trigger today*
(the daily prefilter) and *does this bar trigger* (at each 5-min close). Stops,
sizing, risk and exits are always the rulebook's. Today there is one:

- **S1 · PDH breakout**: the rulebook's entry via `evaluate_bar`.

A **variant** is a setup plus filters, defined in the run's config, so new
combinations need no code. Filters (`config.rs`), all point in time:

| Filter | Reads |
|---|---|
| `salesYoy {minPct}` | latest usable quarter's sales vs the quarter ~1 year before |
| `profitYoy {minPct}` | the same for net profit; a year-ago profit ≤ 0 fails (growth undefined) |
| `niftyAboveSma` | NIFTY's previous close above its `marketSma`-day SMA |
| `niftyNotDown {maxDropPct}` | NIFTY not down more than this at the trigger bar's close (its last closed 5-min bar; without 5-min bars, its open's gap) |
| `breadth {minPct}` | share of stocks above their 50-DMA at the previous close |
| `relStrength {sectorLeading}` | stock's 3-month return above NIFTY's; with `sectorLeading` its sector's average too |

The owner asked for "sales growth > 25% YoY, and same for revenue". On
screener.in sales and revenue are one line (banks call it Revenue), so the
likely meaning is sales **and** net profit. The Run tab's comparison runs all
three side by side: **(a)** S1 alone, **(b)** + sales YoY > 25%, **(c)** + sales
and net profit YoY > 25% (the default "S1 + growth"). The threshold is a field.
The regime and RS toggles add their filters to every variant (ids get `-mkt`,
`-rs`, so Today's list finds the run that tested the same thing).

**Fundamentals, point in time** (`fundamentals.rs`). Screener's quarterly table
(columns like `Dec 2024`) is read from the kept page. A quarter counts from its
end + 60 days (Indian companies must file within 45 days of a quarter, 60 for the
year's last; real filing dates are not kept, so the later bound is used and
growth is never known early). On a day, the latest usable quarter is compared
with the one ending 350–380 days before it (a missing column never pairs the
wrong quarters). Companies with no page are excluded when a growth filter is on
and counted (`noFundamentals`). A growth variant starts on the first day any
company's growth is usable; screener pages hold about 13 quarters, so expect
about 2½ years of growth-filtered history at most. Each variant reports its own
period.

## 4. Statistics and the verdict

All figures are **net**: P&L after charges, slippage and MTF interest. **R** is
net P&L over the initial risk (qty × (entry − initial stop)); a full stop-out is a
bit worse than −1R by design.

- Win rate (net > 0), average win and loss in R, **expectancy** in R and ₹,
  profit factor, net P&L and return on the fixed capital, a CAGR-like annual rate
  at that pace (250 sessions a year; shown only for ≥ ¼ year), max drawdown on the
  daily equity curve (₹ and % from the peak; carried positions marked at the
  close) and in R (running sum of R in exit order), longest losing streak,
  average hold, exposure (sessions with a position on).
- **Bootstrap 90% interval** of the expectancy: the trading *days* resampled
  with replacement 2000 times, each with all its trades (a cluster bootstrap),
  5th and 95th percentiles of the means, fixed seed. Breakouts of one day move
  together (a market-wide up day lifts them all): resampling trades one by one
  would count ten trades of one day as ten independent tries and narrow the
  interval by about √(trades a day).
- **In-sample vs out-of-sample**: the latest 30% of each variant's sessions are
  held out (configurable). The rules were not fitted to either half, so this is a
  stability check: an edge that lives only in the first 70% is luck or a regime.
- Fewer than **30 trades**: "not enough trades to judge". Fewer than **15
  out-of-sample trades** (or no hold-out at all): never *edge*, never *decays*,
  but *inconclusive*.
- Breakdowns: year, month, sector, NIFTY regime, breadth bucket, RVol bucket,
  entry time, exit reason (carried ones apart), partial booked, re-entry, stop
  basis. The R histogram is in half-R bins from −2R to +5R.
- The **verdict** (`stats::verdict`), in order: too few trades → *insufficient*;
  expectancy ≤ 0 or the whole interval below zero → *no edge*; under 15
  out-of-sample trades → *inconclusive*; positive overall but ≤ 0 out of sample
  → *fades out of sample*; interval includes zero → *inconclusive*; else *edge*,
  with a note when the hold-out has under 30 trades.
- **Warnings** (`run::warnings`, shown above the verdict): the period's
  stock-days liquid enough at the time (point in time, from the daily bars)
  against those with 5-min bars kept, under 90% → *incomplete universe*; a
  growth variant that lost over 20% of its candidates for want of results; more
  than one variant compared (best of N).

How to read it: read the warnings first, then the verdict, then the
out-of-sample column, then the interval. A +0.3R expectancy whose interval is +0.05…+0.55 over 200 trades is
worth paper trading; +0.8R over 25 trades is not evidence. Compare variants on
expectancy *and* trade count: a filter that halves the trades and lifts
expectancy a little may not be better in rupees. The funnel line (watched →
signals → entries, unfilled, blocked by risk, over the day's limit) says how much
the portfolio limits shaped the result.

## 5. Every simplification, and the biases they bring

| Simplification | Effect |
|---|---|
| **Survivorship**: the universe is the stocks the store has bars for. Stocks delisted before the store began, or never written to it, are missing; the 5-min download (intraday_backfill.rs) asks only for stocks listed now | Optimistic: the losers that left are not in the sample |
| **Fill order of the stores**: the 5-min history is downloaded busiest-by-*today's*-turnover first, screener pages biggest-*today* first | While either is incomplete the tested universe is today's winners: strongly optimistic for a breakout rule. The run measures it (liquid stock-days with 5-min bars, growth candidates without results) and warns; do not trust a run that warns |
| **Fundamentals as shown today**: screener's page holds the latest figures, restated ones replacing what was first reported, consolidated or standalone as the page keeps them | Slightly optimistic (restatements are not what traders saw); the 60-day lag covers the filing delay, not restatements |
| **Prices back-adjusted**: the ₹50 floor and the traded value read adjusted prices (volumes adjusted the same way, so traded value is right) | A stock that later split looks cheaper in the past than it was: the price floor drops a few old days it would have kept. Small |
| **Best of several variants**: three variants (more with toggles) on one period | The best looks better than it is by chance; the hold-out was not used to choose anything, but looking at it run after run makes it in-sample. Decide before rerunning |
| **Universe proxy**: live trades the owner's 10–15-name shortlist; the backtest trades every liquid stock (₹10 cr, ₹50) that passes the filters, best RVol first, at most 4 a day | It tests the rule, not the owner's picking; the picking may add or remove edge |
| **Bar path** O-L-H-C / O-H-L-C, levels in order | Within-bar order is unknown; the stop is taken before the +4% level in an up bar (conservative), a down bar's high comes first |
| **Entry fill** only in the next bar and by the live ticket's deadline, at the open (+ slippage, capped at the limit) or the limit | No queue position: a limit touched counts as filled |
| **Slippage** 0.05% a side on market-like fills; stop fills at the trigger less slippage | Fast markets slip more; gap-throughs use the gap price |
| **RVol** from the stored REST 5-min bars on both sides | Live adds the pre-open auction's volume back when the REST 09:15 bar is found to hold it; the backtest counts it as REST does on both sides, so ratios match in kind |
| **Daily ATR** from the 400 sessions before the day, as the live engine reads it; daily bars are the bhavcopy's (the broker's older days joined on in the charts are not used) | None in kind |
| **5-min bars** are the 5m store files only (a day kept only in 1-minute bars is not folded) | Such days are skipped |
| **Open risk and the daily loss worst case** count entries waiting to fill | Slightly stricter than live, where a ticket's risk counts only once filled (and tickets rarely overlap) |
| **Capital fixed** (no compounding), margin = capital less open positions' margin | Returns are on the settings' capital |
| **Carry**: MTF eligibility assumed, results/board-meeting check skipped, margin assumed, held days on daily bars, interest at the paper broker's rate | Off by default; when on, carries are somewhat more frequent than live would allow |
| **Fundamentals** usable 60 days after the quarter; ~13 quarters per page | Conservative on timing; short history for growth variants |
| **No corporate-action events intraday** beyond what the stores' adjustment does | Intraday bars are scaled to the daily bars' adjustment (intraday.rs `Auto`) |
| **Holidays**: the calendar is the data's own days | A missing NIFTY day drops that day for every stock |

## 6. Server, storage, API

`EdgeLab` (bins/server/src/edgelab.rs) builds a `ServerSource` per run: stocks
are the `series/index/*_NS/1d` folders (tickers from the bhavcopy listing,
sectors from `assets/sectors`), daily bars read from the store, 5-min bars from
the store's files through a small cache of decoded files (160, as compact f32
bars) and adjusted as charts are, quarters from `{data}/financials/{TICKER}.json`.

- One run at a time, on its own thread at the lowest priority (nice 19 on
  Linux), resting a quarter of the time it works after each session (2 ms at
  least), so live trading always gets a core first; a second start answers 409.
  A panic inside a run fails that run (`failed`, with the reason) and frees the
  lab; it never leaves the lock taken.
- Memory: a session's cases at a time (5-min bars of the day's candidates), a
  cache of 160 decoded 5-min files, the candidates' daily facts. With carry on,
  the daily bars of every stock with a candidate are kept for the run (tens of
  MB per thousand stocks over several years).
- Runs are files `{data}/edgelab/runs/{id}.json` (0600; folders 0700) with the
  config, status (`running`, `done`, `failed`, `cancelled`), error and results.
  A run left running by a restart is marked failed when the server opens. The
  newest 40 are kept. The list reads each file's meta only.
- Defaults: the Trade Plan's settings (`GET /api/trade/settings`'s) and the
  journal's charges. A POST body overrides any field; `settings` merge field by
  field.

All routes are the owner's alone (the `/api/trade` check: 401 signed out, 403
for another account):

| Route | |
|---|---|
| `GET /api/edgelab/setups` | setups, filters, presets, the defaults |
| `GET /api/edgelab/coverage` | stocks with daily, 5-min and results; spans; by year; per stock (cached 10 min) |
| `POST /api/edgelab/runs` | start (`202 {id}`); 400 with every problem; 409 while one runs |
| `GET /api/edgelab/runs` | the list, newest first, without results |
| `GET /api/edgelab/runs/{id}` | config, status, `progress` while running, `result` when done |
| `POST /api/edgelab/runs/{id}/cancel` | 409 when not running |
| `DELETE /api/edgelab/runs/{id}` | 204; 409 while running |
| `GET /api/edgelab/today?variant=a\|b\|c&growth=25&regime=true&rs=true` | the A+ list and the tested figures of the latest run of the same variant |

## 7. Today's A+ list

For the session after the latest daily bar: stocks that pass a variant's daily
filters as of that close (liquidity, price, growth usable on the next session,
regime, RS) and closed within 2% under tomorrow's trigger (today's high). Ranked
by a plain score shown in parts: **near** (0–40, 40 at the trigger), **strength**
(0–30, 3-month return less NIFTY's, full at +30 points), **growth** (0–30, average
of sales and profit YoY, full at +100%). The score and the 2% band are **not
tested**: the backtest trades every stock that passes the filters (best RVol
first at one close), so the ranking is a reading aid, not evidence. The tested figures of the latest finished
run of the same variant sit above the list. Ticked names are added to the Trade
Plan of the next weekday (holidays not known in the page) after a confirm, with
mode **confirm** and product "auto" (names already in the plan keep theirs): a
ticket asks the owner before anything is bought, whatever the day's default
mode. Nothing is ever added by itself. The page draws only the answer to its
latest request, and only one for the variant chosen (answers may arrive out of
order).

## 8. The panel

Lazy (`EdgeLabPanel` chunk), in the add-panel menu, the command palette and the
mobile menu as **Edge Lab**. Tabs: Run, Results, Trades, Today, Coverage. Body
text 12px, theme variables only, the app's font. A trade in the Trades tab draws
on a chart at its day with its entry, stop and sales (the journal's picture).

## 9. Tests

- `cargo test -p tradoor-edgelab`: the bar walk; entry on the close and fill in
  the next bar; no entry without RVol, too far above PDH or after 14:00; a later
  bar's volume never changes an earlier RVol; unfilled entries and the next
  signal; a stop inside a bar and a gap through it; the partial and breakeven; the
  trail; charges equal the journal model on the fills; the daily loss limit
  (waiting entries in its worst case); a 14:00 signal's fill deadline; a carried
  day's low before its high; the
  day's trade limit by RVol; one re-entry after a stop-out; a carry overnight with
  interest and a gap-open exit; point-in-time fundamentals (lag, missing columns,
  losses); stats by hand (drawdown, streak, profit factor), the bootstrap (a
  day's trades resampled together), the verdicts (a thin hold-out is
  inconclusive), the out-of-sample split; the universe warnings; whole runs on the synthetic market
  (deterministic, every trade inside its variant's period, growth variants only
  ever on stocks that had the growth, filters only narrowing, cancel, no data).
- `cargo test -p tradoor-server edgelab`: the stores read back as written; the
  API's 401/403; a run from start to results with merged settings; private file
  modes; today's list with the tested figures; cancel, delete, 409s; a restart
  mid-run; a run that panics fails and frees the lab; the run thread at nice 19.
- `web`: `src/lib/edgelab.test.ts`.

The synthetic market (`tradoor_edgelab::synth`) is for tests and screenshots
only. Its numbers say nothing about real stocks.
