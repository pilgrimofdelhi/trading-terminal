# Volatility forecast: how far a stock normally moves

What the trader sees, in plain words: **"Normal daily move: ±₹32 (2.1%)"**,
and their stop measured against it. The maths stays behind "How this works".

## Where it shows

| Place | What | Code |
|---|---|---|
| Chart order ticket, under the stop-loss | Normal daily move; "Your stop is 0.6× a normal day's move: likely to be hit by noise" (under 1×) / "…: reasonable" (1–2.5×) / "…: wide" (over 2.5×); **Suggest stop** at entry − k × σ (k = 1.5, editable, remembered), with the shares the same risk buys there. Nothing changes the stop unless the button is pressed. | `web/src/trade/VolHint.tsx`, `web/src/lib/vol.ts` |
| Info box | "Exp. move ±2.1% · ₹32" after ATR; a field like any other (on by default, switched and moved in the box's settings). | `web/src/components/StockInfoBox.tsx` |
| Chart | Built-in indicator **Expected move (volatility forecast)**: a shaded band one σ either side of the close before, each session's. Daily charts and shorter. | `crates/frost-script/sources/expmove.frost`, read through `engine/delivery.ts` |

All of it is the server owner's: `/api/vol*` answers 401 signed out and 403
for another account, and the page then shows nothing.

## The model (crates/volatility)

1. **Each day's variance.** Realised variance from the 5-minute bars (sum of
   squared 5-minute log returns: the first bar's open to close, then close to
   close; at least 60 of the session's 75 bars) **plus the overnight return
   squared** (open against the previous close), so it is a close-to-close
   variance as someone holding overnight lives it. Without enough 5-minute
   bars: Garman–Klass on the daily bar plus the same overnight term, scaled
   by the stock's own median RV/GK ratio over days that have both (≥ 20 such
   days, kept within ½–3). Zero-range days (circuit-locked) are floored at 2%
   of the stock's median day.
2. **Log-HAR (Corsi 2009).** `ln v[t+1] = b0 + bd ln v[t] + bw ln mean5 + bm ln mean22`,
   OLS on the last 500 sessions, refitted weekly (every 5 sessions). A second
   fit predicts the mean of the next five days (the 5-day σ is √5 × it).
   Back to variance with the lognormal correction `exp(ŷ + s²/2)`.
3. **Shrinkage.** Each stock's slopes are `w = n/(n+250)` its own and `1 − w`
   those of a pool fitted over the 200 stocks with the most 20-day turnover
   (none of its own under 60 days). The intercept is re-anchored on the
   stock's own means, so its own level of volatility is kept.
4. **Outputs.** σ for the next session and the next five (%), the ±1σ band in
   ₹ at the last close, the last session's move as a multiple of the forecast
   for it, the percentile of today's forecast among the last 252 (low < 25,
   high > 75).

## Validation

Every refit the server re-runs an out-of-sample test over the liquid 200
(`/api/vol/validation`, `{data}/vol/validation.json`, and a log line): the last
250 sessions forecast one day ahead, the model refitted weekly on what came
before only, pool included. Benchmarks: ATR(14)/close squared and the mean
of the last 20 squared close-to-close returns, both also scaled by the
QLIKE-optimal constant from the training days. Losses: QLIKE (robust to a
noisy truth, punishes a forecast too low harder) and MSE, a Diebold–Mariano
t (Newey–West, 5 lags) on QLIKE. `cargo run -p tradoor-volatility --example
validate_dir -- DIR [TEST_DAYS] [MIN_TRAIN] [c2c]` runs it over a folder of
bar files; `c2c` scores against the squared close-to-close return instead
(no home advantage for the HAR's own measure).

First numbers, on real Dhan bars of 12 large NSE stocks (the replay fixture:
15 months of daily bars, only 28 days of 5-minute ones, so 82% of the truth
is the scaled daily range), 160 test sessions, Apr–Dec 2026:

| Truth | HAR | ATR(14) scaled | 20-day σ | 20-day σ scaled |
|---|---|---|---|---|
| Own measure, QLIKE | **0.314** | 0.352 (t 2.6, HAR better on 11/12) | 0.397 (t 4.6) | 0.451 |
| Close-to-close², QLIKE | 1.604 | **1.588** (t −0.7, not significant; 6/12) | 1.689 (t 3.4) | 1.674 |

Read honestly: the HAR clearly beats the 20-day σ, and beats ATR on its own
measure, but against plain squared returns it only ties ATR on this short
sample. The server's own figure, over two years of 5-minute history and 200
stocks, is the one to go by.
