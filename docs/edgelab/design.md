# Edge Lab: design, assumptions and how to read it

Edge Lab answers one question before real money is at stake: **does a setup make
money after costs, on our own history, with the rules the live engine trades by?**

A run has one of three **modes**: *Whole universe* (a setup and its growth
variants on every liquid stock: §1–§9), *Shortlists* (every screen's daily list
crossed with entry models, each pair its own book, judged with a correction for
testing many pairs: §10–§13, and whether keeping the strongest names helps: §17) and *Momentum portfolio* (a monthly-rebalanced
portfolio of the strongest stocks against NIFTY: §14). The owner's guide to the
matrix is §15.
It replays the trading rulebook (docs/trading-rulebook.md) over the daily and
5-min bars the server keeps, with charges and slippage, and reports statistics
that are meant to be distrusted in the right places.

| Part | Where |
|---|---|
| Backtester (pure logic, no I/O) | `crates/edgelab` (`tradoor-edgelab`) |
| Screens (the live screener's rules, shared) | `crates/screens` (`tradoor-screens`) |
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
   (conservative); in one down bar, the +4% level first. On an ORB **entry bar**
   that closed up, the low is taken to come *before* the buy-stop's trigger, so
   that low never stops the new trade out (only a close at or under the stop
   does); on a down entry bar the walk goes trigger → high → low. See the stress
   tests (§11a) for the pessimistic alternative.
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
| `GET /api/edgelab/runs/{id}/pairs/{pair}` | a shortlist run's pair: its full result (trades, breakdowns, equity) |
| `GET /api/edgelab/today/pairs` | the newest shortlist run's passing pairs with today's names on their lists |

A shortlist run's main file holds the matrix; each pair is its own file under
`runs/{id}.pairs/` (0600), written when the run ends and removed with the run.
A pair's file keeps its latest 1000 trades (`tradesTotal` says how many the
figures are on). At most 8 shortlist runs are kept (besides the 40 of all).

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


## 10. Shortlist mode: every screen as a daily list

The owner's discretionary edge is the daily shortlist: a screen narrows the
market to a few names, and the entry rule is traded only on those. Tested on the
whole liquid universe, S1 was −0.26R a trade (5,775 trades, 2020–2026): the rule
alone is noise, so the question becomes *which list, with which entry*.

**Same code as live.** The screens' rules (`RULES`, Top Picks' `pick_of`, the RS
rating, the helpers) moved out of `bins/server/src/screens.rs` into
`crates/screens` (`tradoor-screens`). The server's screens page calls
`tradoor_screens::run`; the backtest calls `tradoor_screens::evaluate`, the
function `run` is built on, so a rule changed for the page is changed for the
backtest. A test (`crates/screens` `the_live_output_is_what_it_was_before_the_move`)
pins every screen's output on a fixed market to the hash of the JSON the old
server code produced; another (`crates/edgelab`
`a_list_is_the_live_screens_output_as_of_the_close_before`) checks that a
backtest list is the live `run()` output on the same bars, name for name, in the
same order.

**Point in time** (`crates/edgelab/src/lists.rs`). The list for session D is the
one the page would have shown after D−1's close:

| Input | As the backtest builds it |
|---|---|
| Bars | each stock's last 260 daily bars up to D−1; only stocks that traded on D−1 (live screens only stocks traded on the newest day) |
| RS rating | ranked among that day's liquid stocks, as live |
| NIFTY | its closes; the rules read only the days in a stock's window |
| Group strength (Top Picks' sector part) | each industry's (else sector's) mean 3-month return less NIFTY's, from the stocks that traded on D−1, as `sectors.rs` |
| Quarterly figures | rebuilt from the quarters usable by D−1 (quarter end + 60 days): sales and profit growth on the same quarter a year before, for the latest quarter and the two before it, the year-ago profit. **ROE, ROCE, P/E and debt are kept only as screener.in shows them today**: left out (none). The *Quality* screen reads nothing else, so it is not tested (refused with the reason); Top Picks loses its ROE/ROCE points (5 of 100) |
| Delivery | NSE's delivery files are kept for about a year (`bhavcopy.rs`, 260 days): the delivery screens find nothing before that, and Top Picks' delivery point is never given earlier |

Nothing of D or later is read: a test changes every bar after the list's day
(and NIFTY's) and the list does not move.

**Whole lists.** The live page shows at most 200 names a screen (50 gainers or
losers, Top Picks 15); the backtest keeps the whole list in the screen's own order
(its sort key; Top Picks by score). Top Picks' "Screens" part still counts the
page's cut lists, as live. Then the backtest's **liquidity floor** (20-day
average traded value ≥ ₹10 cr and close ≥ ₹50, configurable) drops names too
thin for the slippage assumed: the screens' own floor (₹50 lakh, ₹20) is far
lower. A list may be empty, or hold hundreds of names.

**Defaults.** Every long-bias screen is chosen; the bearish ones (losers, 52-week
low, death cross, 4% breakdown, gap down, RSI overbought) are offered but off;
*Quality* cannot be chosen. *Whole liquid universe* is a row too (off by default):
the rule alone, for comparison.

**The books.** Every screen × every column (an entry model with one exit) is its
own book: the rulebook's limits apply to each separately (0.5% risk, 2% open
risk, 2% net daily loss, the day's trade limit, 50% notional, MIS margin).
What gets taken is what the limits allow; same-time signals go by the list's
order (the screen's rank), then RVol; the universe row goes by RVol as before.

## 11. Entry models

**S1 · PDH breakout** — the rulebook's entry and stop through the engine
(`evaluate_bar`, `prepare_entry`), unchanged (§1, §2).

**ORB on stocks in play** (after Zarattini, Barbon & Aziz, *A Profitable Day
Trading Strategy for the U.S. Equity Market*, 2024):

- Opening range: the first 5, 15 or 30 minutes (default 5), every one of its
  5-min bars present.
- In play: of the list's names (that day, with 5-min bars), those whose opening
  range volume over the average of the same window in the 14 sessions before (at
  least 7 of them with bars) is highest; the top K (default 20), and above 1×.
  Point in time: the range's own bars and earlier sessions only.
- Direction: long only; by default only when the range closed above its open
  (the paper trades the first candle's direction).
- Entry: a buy-stop a tick over the range's high, placed at the range's close,
  working until the entry window's end (14:00 + the engine's grace). Filled when
  the bar's path reaches it, at the trigger plus slippage, or at a gap's open
  plus slippage. The day's limits are checked when it triggers, so with several
  in play the first to break out are taken (same bar: the list's order). One
  trade a stock a day.
- Stop: **a fraction of daily ATR(14) under the fill, default 10%** (the paper's
  choice), or the range's low (a tick under). The model's stop is kept as it is:
  it is *not* widened to the rulebook's 1% floor (the position is opened as the
  manual path does). Size: the rulebook's (0.5% risk, 50% notional, margin).
  Why the paper's stop as the default: it is what was published and tested;
  the owner can pick the range's low. Expect it to suffer from costs: a 10%-ATR
  stop is often 0.3% of the price, so the round trip's charges and slippage
  (about 0.13%) are a third of a R or more; the hold-to-close column shows it
  plainly.
- Exits: *hold to close* is the paper's (the stop, then 15:15); the other exit
  variants are offered too.

**Stress tests of the fills (§11a).** A 5-min bar does not say whether its
high or its low came first. With ORB's 10%-of-ATR stop (often 0.2–0.3% of the
price, less than one 5-min bar's range) that ambiguity can decide most trades,
so two stress tests can be run beside the default:

- **Fill rule.** *Default* is the bar-colour path of §2 (an up bar open → low →
  high → close, a down bar open → high → low → close). *Stop first* walks every
  intraday bar open → (a waiting buy-stop's trigger, when the bar reaches it) →
  low → high → close: a stop inside a bar's range is taken before any target,
  partial or trail exit, and the entry bar's low is taken to come after the
  entry, so a low at or under the stop stops the trade out in its own bar (at
  the stop less slippage). The open is still the first price: a gap through the
  stop sells at the open (`stopGap`), the same under both rules. Carried
  positions' daily bars and the dip's days are low first under both rules
  already.
- **Slippage multiple** ×1, ×2, ×3 (up to ×5 through the API): the run's
  `slippagePct` times it on every fill that slips (market-like entries, buy-stop
  fills, stops, partials, trail and square-off exits, the carry, the dip's
  open fills and exits). Limit fills reached inside a bar stay at their limit.

Both are a run setting (`stress`: the Shortlists Run tab's *Stress, every
column*) and a model's own (`models[].stress`); a column runs with the stricter
of the two (stop first if either says so, the larger multiple). The presets
offer three stressed copies of the paper's ORB, **not chosen by default**:
*ORB 5m · in play · stop first* (`orb5sf`), *· 2× slippage* (`orb5x2`) and
*· stop first, 2× slippage* (`orb5sfx2`), each with hold-to-close and rulebook
exits, so one run shows the default and the stressed figures as neighbouring
columns. Each column names its stress under its header; the run head names the
run's; the saved config keeps both. Every trade records the rupees it gave up
to slippage, and a pair's summary and matrix cell the average trade's costs in R
((charges + interest + slippage) ÷ initial risk). Old runs read with no stress
and no cost figures.

Why columns, not only a run switch: the owner compares the same entries side by
side, in rupees as well as R. Each stressed column is one more book per screen
(cheap for ORB: the in-play names only), but it also adds pairs to Holm's
family: run the stress presets on the few screens in question rather than all
of them.

**Dip in a strong stock** (short-term reversal; Connors & Alvarez's RSI(2)):

- Signal at a close: on the list, close above its 50-day average, and RSI(2)
  under 10 (default; Wilder's smoothing) or N lower closes in a row.
- Entry the next session at the open plus slippage (default), or a buy limit X%
  under the signal close, for that session only.
- Stop 2 daily ATR(14) under the entry (default), or a tick under the last three
  sessions' lowest low.
- Exit: the next open after a close above the 5-day average (default), or after
  10 sessions; the stop any time. Decisions at a close are sold at the next open
  (nobody sells at a close they only know once it prints).
- Held days on daily bars, low before high (the stop before anything else, the
  entry day too). Delivery (CNC) charges by the journal's model; with MTF on,
  interest a calendar night on the financed part and 4× buying power within the
  MTF cap.
- Limits: 0.5% risk, 50% notional a trade, all positions' value ≤ capital (CNC),
  2% open risk, no entries once the day's net loss and open stops reach 2%, the
  day's trade limit.

**Exit variants** for the intraday models, each its own column so the owner sees
which exit leaks:

| Variant | How |
|---|---|
| Rulebook | S1: the position manager's own partial (50% at +4%), breakeven and 5-min EMA − ATR trail, as live. ORB: the engine's *Rulebook* exit-plan preset (the same rules as a plan) |
| Hold to close | an exit plan with no target and no trail: the stop, then 15:15 |
| Trail only | the 5-min EMA(trailEma) − trailAtrMult × ATR trail from the entry, no partial, no breakeven |
| Wide trail | the same with a larger ATR multiple (default 2) |

All are the engine's exit plans (`ExitPlanSpec` → `Position::attach_plan`) with
the trail warmed on the 120 bars before the session and the session's bars up to
the fill, as live. The 15:00 carry is modelled only for S1 with its own exits.

## 12. How a shortlist run is computed, and how long it takes

1. **Lists**, for every session's previous close, in chunks of 120 days (each
   stock's bars of the chunk and the 400 sessions before it in memory, never the
   whole history), the days of a chunk spread over up to 3 threads; with the
   daily facts the models need (ATR, RSI(2), the 50-day, down closes, the next
   day's bar).
2. **S1 candidates**: the universe pass (§2) keeping only stock-days on some list.
3. **Sessions**, a chunk of 42 at a time: the 5-min bars of every stock-day a
   book needs (S1: on a list and able to trigger; ORB: every listed name, to rank
   who is in play) are read **once per stock per chunk** (`cases.rs`; reading a
   case day by day decodes a year's 5-min file each time, about 1.4 ms, ten times
   the chunk's cost) and kept compact (f32 prices rounded back to the paisa, as
   the server's own cache does). The RVol baseline and the trail's warm-up are
   exactly the universe mode's (`session_case`). Each session the intraday books
   run side by side on up to 3 threads (they share nothing but the bars); the dip
   books on daily bars.
4. Each pair's result (§4's statistics), then the matrix (§13).

Threads are spawned from the run's own thread, which runs at nice 19: they
inherit it. The run still rests a quarter of its working time after each
session.

**Measured** (release build, this 4-core machine shared with other builds;
synthetic market, the default 34 screens × 7 columns = 238 pairs): 400 stocks,
190 sessions with 5-min bars: 19.5 s in all, the lists 0.3 s, the sessions 92 ms
each with about 235 cases a session (0.4 ms a case across the 238 books).

**Extrapolated to a full real run** (about 2,000 stocks of daily bars, 800 above
the ₹10 cr floor, 1,700 sessions 2020–2026, ~600 listed stock-days a session
needing 5-min bars): lists ~20–40 s, S1 candidates ~1 min, sessions ~0.25 s each
≈ 7 min, 5-min reads ~1.5–2.5 min (40 chunks × ~700 stocks × ~3 ms), plus the
quarter rest: **about 12–15 minutes** on this machine, less on an M-series Mac's
faster cores. Memory: the lists and their daily facts (the facts of every name
on some list, every session, ~150 bytes each, kept as sorted vectors: with the
broad lists, uncut, several hundred names a session, so ~600 × 1,700 sessions ≈
150 MB; the lists' ids ~20 MB), a chunk's compact cases (~60 MB), and every
pair's trades until the run ends (~0.6 KB a trade: 200,000 trades ≈ 120 MB).

## 13. Many pairs: the correction (multiple testing)

With N pairs tested, about 5% of the pairs that have no edge at all still show
their whole 90% interval above zero by luck: the run says so in a banner
("N pairs tested: expect ~0.05·N false positives"). The matrix judges a pair by
(`matrix.rs`):

1. **Enough trades**: at least `minTrades` (50 by default) to be judged at all;
   fewer is *too few trades*.
2. **A one-sided test** of "expectancy ≤ 0": z = expectancy ÷ its bootstrap
   standard error (the spread of the day-clustered bootstrap's resampled means,
   §4), p = 1 − Φ(z) (a normal approximation of the bootstrap distribution: with
   2,000 resamples the bootstrap's own tail cannot resolve p-values of 0.0003).
3. **Holm's step-down** (Holm 1979) over the m judged pairs at family error rate
   α = 0.05 (the one-sided 5% that a 90% two-sided interval's low end tests):
   sorted by p, the k-th passes while p ≤ α / (m − k + 1). It keeps the chance of
   even one false edge among the m at 5%, and is uniformly more powerful than
   plain Bonferroni.
4. **The corrected interval** shown beside the plain one is Bonferroni's:
   expectancy ± z(1 − α/m) standard errors. Holm passes every pair whose
   corrected interval's low end is above zero, and sometimes a few more.
5. **Out of sample**: an edge also needs at least 15 trades in the held-out
   latest 30% and a positive expectancy there.

Verdicts, in order: *too few trades*; *no edge* (expectancy ≤ 0 or the whole
plain interval below zero); *inconclusive* (under 15 out-of-sample trades);
*fades out of sample*; *could be luck* (inconclusive: positive but not through
Holm); *edge*. The pair's own result (clicked from the matrix) carries the same
corrected verdict. The universe mode's verdicts are as before (§4): it compares
at most 6 variants and warns that the best of several looks better than it is.

Pairs are not independent: one screen under four exits trades the same
entries, and overlapping screens share names. Holm's guarantee holds under any
dependence (it is only more conservative), but two neighbouring cells passing
are one finding, not two confirmations. The out-of-sample part is also inside
the whole-period test: it guards against a decaying edge, it is not a second,
independent test. A pair with no bootstrap standard error (bootstrap off, or
every trade on one day) gets p = 1: it cannot pass.

What the correction does not fix: the owner looking at matrix after matrix,
changing a setting and running again, is more testing than one run counts.
Decide before rerunning, and confirm on paper.

## 14. Momentum portfolio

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

## 15. How to read the matrix (for the owner)

- **Rows are your screens, columns are ways to get in and out.** Each square is
  one test: "if I had traded only this screen's names, with this entry and these
  exits, every day since 2020, what would have happened?"
- **The number is the expectancy**: what an average trade made, after all costs,
  in R (1R = what the stop risked). The small number under it is the trade count.
  ✓ marks an edge; ↘ one that did well early and then stopped working.
- **Colour**: green = passed every test; amber = positive but not proven (could be
  luck); red = lost money; grey = too few trades to say anything. Deeper colour =
  further from zero.
- **Read the banner first.** With 200 squares, about 10 would look good by pure
  luck at the usual 90% interval. That is why a square is only green when it
  survives the correction *and* the last 30% of the period (the part held out)
  agrees.
- **Click a square** to see that pair like the first Edge Lab: the verdict, both
  intervals, in- vs out-of-sample, the equity curve, every trade on a chart, and
  breakdowns by year, regime, entry time, exit reason and **list rank** (do the
  screen's top names do better than its tail?).
- **Compare along a row** to see which exit leaks for that screen (the same entry
  with four exits), and **down a column** to see which list gives that entry its
  edge.
- **A green square is a reason to paper-trade, not proof.** Every run, and every
  change made after looking, is more testing. Pick before you look again.
- **The Today tab** lists tomorrow's names of the pairs that passed in your
  newest shortlist run, with their tested figures. Nothing is added by itself:
  tick names and confirm, and they go to the Trade Plan in confirm mode.

## 16. Tests for the modes

- `cargo test -p tradoor-screens`: every screen on hand-made bars; the live
  output identical to the pre-move server code (hash of the JSON).
- `cargo test -p tradoor-edgelab`: a list is the live `run()`'s, as of the close
  before, and does not move when later bars change; point-in-time figures (lag,
  the year-ago and the two quarters before, nothing historical for ROE/ROCE);
  RSI(2) and down days by hand; the opening range against its 14 sessions; a case
  read back as kept; ORB's buy-stop at the range's high (trigger fill, gap fill,
  15-minute range, the up-range rule, a break after the window, untriggered
  orders, an ATR-fraction and a range-low stop); the four exit variants on one
  trade; the stress tests (the entry bar's low under the stop, a stop and a
  target in one bar, a gap through the stop under both rules, the slippage
  multiple on every fill, stop first never better than the default over a
  synthetic shortlist run, old runs without stress); the dip's entry at the open and exit at the next open, low before high
  on the entry day, a gap through the stop, a limit entry and the time stop,
  cash and open-risk limits; the normal tail and quantile, Holm by hand, the
  matrix's verdicts (luck among many pairs, too few, fades); a whole shortlist
  run (each pair's trades on its own list with its rank, ORB only in play,
  deterministic); old runs read as the universe mode; momentum's scores, buffer,
  metrics and years by hand and a whole run against NIFTY.
- `cargo test -p tradoor-server edgelab`: shortlist and momentum runs through the
  API, a pair's file, today's pairs, a refused untestable screen, owner-only
  routes, the pairs removed with the run.
- `web`: `src/lib/edgelab.test.ts` (columns, pair counts, luck, grouping, the
  grid, colours, log-scale lines, parsing).

## 17. Does keeping the strongest help?

The Trade Plan's **Keep strongest** cuts a pasted list to its N strongest. A
shortlist run can test that on history: *Also test the strongest and weakest N
names* on the Run tab (`shortlist.strongest`, off by default).

**The score** is the Trade Plan's own function (`crates/engine/src/strength.rs`),
not a copy: per stock, the log returns over 5, 21 and 63 trading days, each over
the standard deviation of its daily log returns of the last 63 days; per period,
the share of the list's other names it beats (a tie is half), which is what a
round robin of A/B charts counts; the score is the average of the three. Equal
scores go by the 63-day rank, the 21-day, the 5-day, then the name. The list for
session D is ranked on closes up to D−1 (a test changes every later bar and the
picks do not move). A name with under 61 of the last 64 days traded has no rank:
among the strongest only when there is room, never among the weakest.

**The books.** Each screen becomes three rows: its whole list, its strongest N,
its weakest N (after the liquidity floor), each × entry its own book with the same
rules, costs and hold-out. Same-time signals keep the list's own order: only who is
on the list differs. All of them are pairs of the matrix.

**The comparison** (`crates/edgelab/src/strongest.rs`), above the matrix, reads only
the days whose list had more than N ranked names: on the rest the three are the
same trades. It shows trades, expectancy, win rate, profit factor, net ₹ and
drawdown (of realised P&L) for each, and tests two numbers a pair: the strongest's
expectancy less the *weakest's* (does strength order the trades?) and less the
*whole list's* (is it worth pruning for? the whole list is what he would trade
otherwise). Both gaps of every judged comparison join the matrix's family, so
Holm's correction (§13) counts them with the pairs.

- **Noise.** The run's sessions are resampled with all three books' trades of a
  session together, so the gaps are paired by day. A trade held for days overlaps
  the next, so sessions are drawn in blocks of consecutive ones (a circular block
  bootstrap) as long as nine in ten of the trades were held: one session for
  intraday entries, about a week for the dip. This is for these comparisons; the
  matrix's own cells keep §4's plain days.
- **All pairs together** give the run's one line. Each is compared only with
  itself, and a stock entered on one day under several screens or exits counts as
  one entry shared among them, not several.

| The line says | When |
|---|---|
| Too thin | on any side under `minTrades` entries, or entries on under 20 different days (ten blocks' worth when trades are held longer); or no list ever longer than N |
| No help | the strongest did no better than the weakest |
| Did not hold | better than the weakest overall, not in the held-out latest part |
| Not proven | the lead on the weakest is not through the correction; or under 15 held-out entries, or 10 days with one, a side; or the whole list did no better than the weakest |
| In order, not better | the lead on the weakest stands, the one on the whole list does not (correction or held-out part): nothing gained by pruning is shown |
| Strength helps | both stand, in the held-out part too. If the strongest still lost money after costs it says so |

Whenever the strongest made less ₹ in total than the whole list, on fewer trades,
the line says that too.

**Reading it.** Each screen, entry and exit added is another test and raises the
bar for all: pick one or two screens and one exit. A list between N and 2N names
puts some in both halves, which hides part of any gap. The screens' lists stand in
for the owner's own pasted lists, which are not kept as history. The rest of §5's
biases apply, survivorship most of all: a weak stock that was later delisted is
missing from the weakest.

**Tests.** The score by hand, ties, gaps and short histories, and against a round
robin played out (`tradoor-engine` `strength`); a synthetic market in which leaders'
breakouts follow through (the run says strength helps) and the same one in which
they do not (it does not say so); the picks against the Trade Plan's own way of
ranking; thin, fading and mixed-up evidence by hand (`tradoor-edgelab` `strongest`).
