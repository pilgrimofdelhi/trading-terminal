# Setup quality: how often setups like this one worked

The owner trades by hand from the Screener's lists. Each NSE screener row gets
one plain figure, **Quality %**: of past setups like this one, the share that
reached **+2× a normal day's move before −1×** within 10 sessions of buying at
the next open. The maths stays behind "How this works".

| Part | Where |
|---|---|
| Events, labels, features, model, check (pure logic) | `crates/quality` (`tradoor-quality`) |
| Lists, point in time | `crates/edgelab` `lists::build` (the live screens' own code) |
| Market regime readings | `crates/regime`, served in `regime.json` |
| Server: weekly training, daily scoring, API | `bins/server/src/quality.rs` |
| Screener column, Stock 360 line, CSV column | `web/src/components/QualityParts.tsx`, `web/src/lib/quality.ts`, `ScreenerPanel.tsx`, `Stock360Panel.tsx`, `lib/sheet-rows.ts` |
| Edge Lab's Quality filter view | `web/src/panels/QualityFilter.tsx` (Results → Quality filter) |

## 1. Events

Every stock on a **long-bias screen's list**, every session since 2020 (the
default lists: Top Picks and every rule but the
bearish ones and Quality compounders). The lists are the Edge Lab crate's (`lists.rs`): the live
screens' code over each day's bars up to its close, RS ranked that day,
quarterly figures usable by then, Edge Lab's liquidity floor (₹10 cr a day,
₹50), each cut as the live page cuts it (200 names, the day's gainers 50, Top
Picks 15). **One event = (stock, day, screen).**

A real run sees a couple of million events. Above 400,000, whole stock-days
are kept by a fixed hash at the highest rate of ½, ¼, … that fits: the same
data always keeps the same events, and a stock-day keeps every screen it was
on. The pass runs 250 sessions at a time, each stock's bars read once a pass.

## 2. Labels: the triple barrier

- **Entry**: the next session's open O (the stock must trade on it).
- **Barriers**: upper O + 2A, lower O − A, with A the **daily ATR(14)** at the
  setup's close (the live engine's ATR). ATR rather than the HAR σ: it is known
  for every stock on every day since 2020 from daily bars alone; the HAR
  forecast needs 5-minute bars, kept only lately. The rulebook's stops are in
  ATR too.
- **Time barrier**: 10 sessions, the entry's included.
- Each session: a later session's **open** beyond a barrier exits at that open;
  then the **low first** (a day that spans both barriers is a loss:
  pessimistic); then the high.
- **Label 1** when the upper barrier is reached first; **0** for the lower
  barrier **and for the time barrier**. Drifting up 1 ATR in two weeks is not
  what a breakout is bought for.
- No label until all 10 sessions have traded: the last two weeks' setups are
  scored, never trained on.

The same trade is priced as Edge Lab prices a daily trade, for the filter
check: in at the open plus slippage; out at the barrier (or the gap's open) or
the tenth close, less slippage; sized by the rulebook (0.5% risk over the
1 ATR, at most 50% of capital); the journal's charges (delivery when held
overnight, intraday when out the same day); R = net rupees over the risk. Also
kept: the forward 10-session return (the tenth close over the entry).

## 3. Features (all known at the setup's close)

| Feature | How |
|---|---|
| RS rating | the screens' rating that day, 1–99 |
| Relative volume | the day's volume over the 50 sessions before |
| Pocket pivot today | an up close on more volume than any down day of the 10 sessions before (Morales & Kacher) |
| Pocket pivots, 20 days | how many of the last 20 sessions were |
| Base tightness | the last 10 sessions' range over ATR(14) (the VCP contraction) |
| From the 52-week high | percent |
| Vs the 50- and 200-day, 50-day slope | percent; the slope over 10 sessions |
| Sales, profit YoY | the latest quarter usable that day (end + 60 days) against the same quarter a year before |
| Industry strength | its industry's (else sector's) 3 months against NIFTY, ranked among the day's stocks, 0–100 |
| Market P(up), market state | the regime model's **filtered** reading that day (no smoothing: no look-ahead). Missing only before its first out-of-sample day, which would make "missing" mean "early" (a stand-in for the date): those setups are **left out** of training and the check (the report says how many); when the readings start so late that over half the setups precede them, the regime's two features are blanked on every setup instead (`model::regime_cut`, VERSION 2) |
| Volatility percentile | the HAR's three horizons (the day, the week and the month of daily range variance, Garman–Klass plus the overnight gap) averaged, ranked in the stock's own year. The fitted HAR per stock-day would need 5-minute bars back to 2020 |
| Gap | the day's open over the close before |
| Screens it is on | how many long-bias screens list it that day |
| ATR % | ATR over the close |
| Screen's record | the screen's own hit rate, **from each fold's training events only** (target encoding, smoothed toward the overall rate with 50 events' weight) |

**No delivery %**: the owner reads pocket pivots for institutional buying.
Missing figures stay missing; the trees learn which side they go.

Tests: a day's figures equal those built on the market cut off at that close
(`dataset` `a_days_figures_are_the_same_with_the_future_cut_off`); every
bar-derived figure unchanged when every later bar is changed (`features`).

## 4. Model

Gradient-boosted trees written for this (`crates/quality/src/gbdt.rs`, no
outside crate): logloss, Newton steps, histogram splits on up to 32 quantile
bins a feature, a learned side for missing values, sample weights. Fixed
settings, **nothing tuned on the folds**: 150 trees, depth 3, learning rate
0.05, λ = 1, each leaf at least 1% of the tree's hessian, 80% of rows a tree
drawn by a seeded generator. Deterministic: the same data, the same model.

## 5. Validation

- **Uniqueness weights** (López de Prado ch. 4): per stock, each session's
  concurrency is the number of its events whose window covers it; an event
  weighs the mean of 1/concurrency over its window. The same stock on five
  screens on one day is one outcome: a fifth each.
- **Purged, embargoed walk-forward folds** (ch. 7): the events in time order cut
  into 6 blocks at day boundaries; each of blocks 2–6 is scored by trees trained
  on the blocks before it only. A training event whose window reaches the test
  block's first entry session is **purged**, and one that ends within **10
  sessions** before it is **embargoed**.
- **Reported** (Edge Lab → Results → Quality filter, `/api/quality/report`):
  AUC of the out-of-fold scores; the **lift** (each fold's events cut into
  fifths by score, pooled: hit rate, forward 10-session return, net R of the
  top fifth against the bottom and all); the **reliability table** (calibrated
  out-of-fold Quality by tenth against what happened); per period, the top
  fifth's hit rate against all; per screen, **every setup against Quality ≥ X**
  (X = 20, 25, 30, 35, 40, 50, 60 where 30 setups or more pass), net R with
  Edge Lab's costs; what the trees read most (split gain). A cell is coloured
  only when its net R is **clearly** better (green) or worse (red) than the
  rest of its screen's setups: Welch's z past the one-sided 5% level
  **Bonferroni-corrected over every cell of the table** (about 3.2 for 50
  cells; `filterZ` in the report). Picking the best-looking X per screen from
  ~50–100 cells would otherwise find a "winner" by luck. Same-day events are
  correlated, so even this is generous; no X is chosen automatically.
- **The verdict**: *lift* when the out-of-fold AUC ≥ 0.53, the top fifth hit
  at least 3 points more often than all events, its net R beat all events', and
  it beat all events in at least 60% of the folds. *Too few* under 600
  labelled events or 300 scored out of fold. Else *no lift*: **the Screener
  hides the column** and says so in one sentence, Stock 360 says "hidden — past
  setups gave no reliable edge".

What the check does not fix: events on one day share the market's move
(cross-sectional correlation), so the folds' numbers are less certain than
their counts suggest; the filter table compares one trade per event, not a
book with the rulebook's limits; survivorship (companies delisted before the store
began are missing).

## 6. Calibration

Isotonic regression (weighted pool-adjacent-violators) of the outcome on the
out-of-fold probability, read between its steps by straight lines. For the
report each fold is calibrated by a map fitted on the **other** folds
(cross-fitting); the served map is fitted on every fold and applied to the
served trees' output (trained on every event: their scale is close to the fold
models'). So "Quality 40%" means about 40% of such setups worked. The average
setup's rate is low (with +2/−1 ATR and the low first, about a quarter to a
third), so figures far above 50% are rare; the tooltip gives the average beside
the figure.

## 7. Reasons in plain words

Each prediction splits exactly into per-feature contributions along each
tree's path (child value less parent value, the "Saabas" attribution: tree SHAP's
cheap cousin). The three that lift it most and the two that hold it back most
are said as phrases with their values: "Strong RS (94)", "3 pocket pivots in 20
days", "Tight base", "Market in uptrend"; "Stretched 38% above its 50-day".
Stock 360 shows "Strong RS (94), 3 pocket pivots in 20 days, tight base; market
in uptrend".

## 8. Server

- Training: weekly (7 days after the last, or when the kept model is of
  another version, `VERSION`), on its own thread at the lowest priority, like
  the volatility job. About 40 s for 400,000 events on this 4-core machine
  (measured on a synthetic set of that size, release build), plus the lists
  pass (Edge Lab's: ~20–40 s for 2020–2026).
- Scoring: the newest close's lists, a quarter of an hour after a new day
  appears (checked every ten minutes).
- Files: `{data}/quality/model.json` (version, trees, calibration, the screens'
  records, the report), `{data}/quality/today.json`.
- API, the owner's alone (401 signed out, 403 other accounts):
  `GET /api/quality?screen=ID` → `{day, lift, verdict, headline, baseRate,
  trainedAt, rows: {"index:SYM_NS": {q, line, reasons, against, rank}}}`;
  `?market=index:SYM_NS` → `{…, best, screens: [{screen, name, q, …}]}` (404 when
  on no list); `/api/quality/report`.

## 9. Page

- **Screener** (NSE): a sortable **Quality** column after RS, a small bar and
  "41%" in the theme's colours (5 points over the average: the up colour; 5
  under: muted). Tooltip: "In the past, setups like this reached +2× a normal
  move before −1× about 41% of the time. The average setup did so 28% of the
  time. Why: … Against: …". A dash where a stock is not scored (under the
  floor, too new). Hidden, with a one-line note and "How this works", when the
  check found no lift (or is still training).
- **Stock 360**: "Setup quality 52% Strong RS (94), 3 pocket pivots in 20 days,
  tight base; market in uptrend", what held it back, the other screens it is
  on, "How this works".
- **Edge Lab → Results → Quality filter**: the verdict, the lift table, the
  Quality ≥ X table per screen, folded: is the percentage honest, period by
  period, what it reads most.
- **Screener export**: the CSV gains a "Quality %" column after RVol when the
  column is shown; the pictures do not.

Everything loads with the panels that show it (`QualityParts`, `QualityFilter`
are their own chunks); the page's own js does not grow.

## 10. Tests

`cargo test -p tradoor-quality`: the triple barrier by hand (upper first, both
in a day, gaps, time, no label without the next session or the horizon, later
bars change nothing, net R with costs); uniqueness by hand; no training window
touches a test window and the embargo holds, a day never split; GBDT on
synthetic data (a step learned, noise ignored, missing values, weights,
determinism, contributions add up); isotonic calibration and AUC by hand; no
look-ahead in the features and the dataset; the cap by hash; a real signal
found and calibrated, noise called no lift, too little said, the screen's
record from training events only, model JSON round trip.
`cargo test -p tradoor-server quality`: the regime read from its report;
trained, scored, kept and read back; owner-only routes (401/403).
`web`: `src/lib/quality.test.ts`, `src/lib/sheet-rows.test.ts` (the CSV column).

Validation numbers on synthetic data (crate tests; real numbers come from the
owner's server after its first weekly training): a planted signal (RS, pocket
pivots, market) gives AUC > 0.6, the top fifth hits 15+ points more than the
bottom, calibration within 5 points a decile, verdict *lift*; pure noise gives
*no lift*. At 408,000 synthetic events: AUC 0.66, 40 s.

## 11. Review rulings (independent review, v2)

| Open decision | Ruling | Why |
|---|---|---|
| ATR as the barrier unit | Keep | Point-in-time for every stock-day since 2020 from daily bars; the HAR σ needs 5-minute history that does not go back. Open (low): the Screener's tooltip says "a normal move" for ATR(14), while the ticket's "normal move" is the HAR σ (ATR is the larger); Edge Lab says ATR |
| Time-barrier exits labelled 0 | Keep | The question asked is "+2 before −1"; a drift is not the setup working. The filter's net R still prices time exits at the tenth close, so the economics are not distorted |
| Events from page-cut lists, ₹10 cr floor | Keep | It matches what the owner can actually see and trade; the floor keeps fills realistic. Survivorship as Edge Lab |
| 400k cap by stock-day hash | Keep | Uniform in time (earlier segments re-thinned at each halving), deterministic, keeps a stock-day's screens together so uniqueness weights stay right |
| Fixed hyperparameters and verdict thresholds | Keep | Fixed before seeing real data is what keeps the out-of-fold numbers honest; tuning on the folds would need a further holdout |
| Scoring per (stock, screen), best shown | Keep | Screens differ only by the screen's record and count; the max over a stock's screens is mildly optimistic (a few points), stated as the best screen's figure |
| Regime missing before its first reading | **Fixed**: setups before it left out (or the regime blanked when it starts too late) | A missing value only in the early years lets trees learn the period through it, and a fold model trained on early blocks carries that into later ones |
| Calibration fitted on out-of-fold scores, applied to the all-data trees | Keep | The standard cross-validated calibration (as `CalibratedClassifierCV(ensemble=False)`); fixed settings keep the scale close. Watch the live reliability once outcomes arrive |
| Volatility percentile definition | Keep | Equal-weight HAR blend of day/week/month range variance, ranked in the stock's own trailing 252 sessions (not the calendar year): point-in-time |
| Quality only when the verdict is "lift" | Keep | Showing a number with no tested edge invites trading on noise; the verdict is re-run weekly |
| Per-screen "Quality ≥ X" table | **Fixed**: colour only cells clear after Bonferroni | Many cells: the best-looking threshold per screen is otherwise chance |

Also checked: features cut off at the day (tests), fundamentals lagged 60 days, the industry rank and RS from the day's
lists, the regime by day from its filtered history, the screen's record from each fold's training events only (inside
a training fold an event's own outcome is one of thousands in its screen's record: negligible), purge (window reaching
the test's first entry) and embargo (10 sessions), uniqueness per stock, the lift judged per fold and after costs.
