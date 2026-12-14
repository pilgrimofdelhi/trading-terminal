# Stonky trading rulebook (v1)

These are the rules the trade engine follows once Phase C is built. It is a personal-use tool. The broker is Dhan first, with Zerodha Kite later.

| Area | Rule |
|---|---|
| Capital | A fixed number in Settings. The owner can change it daily |
| Universe | The owner's daily manual shortlist of 10–15 names, pasted into **Trade Plan**. Each name is marked MTF-eligible ✓/✗ from Dhan's MTF list |
| Per-stock override | Auto / MIS only / Swing |
| Entry | All three must hold: price crosses the previous day's high (PDH; gap-ups allowed); a 5-min candle closes above PDH; time-of-day RVol ≥ 2. Window 09:15–14:00, with no new trades after 14:00. Skip if price is more than 3% above PDH. One re-entry per stock per day |
| Stop | The farthest of: today's low at entry, 1% below entry, 0.5×daily ATR(14) below entry (so never closer than 1%). Placed at the broker as **SL-Limit**: trigger at the stop, limit 0.5% below; if price gaps past the limit, exit with an aggressive limit |
| Size | 0.5% of capital at risk ÷ stop distance. Notional per trade is capped at 50% of capital, and size is also limited by margin (no liquidity cap). Leverage is allowed within these limits |
| Open risk | The sum of (entry − current stop) × qty must be ≤ 2% of capital. Unrealised profit does not free risk; moving the stop to breakeven or higher does |
| Daily loss limit | 2% of capital, counting realised losses plus the worst case at current stops. No new entries once it is hit |
| Exits | Book 50% at a +4% move, then move the stop to breakeven. Trail the rest: for MIS, 24 EMA − 1×ATR(14) on the 5-min chart, moving up only. Entry orders: limit at last price +0.1% after the trigger candle closes |
| Product | Every trade starts as MIS (intraday) |
| 15:00 review | Carry the trade to **MTF** (not CNC) only if all of these hold: the stock is MTF-eligible; the trade is in profit (≥ +1R, stop not hit); the close is strong (top ~30% of the day's range); there are no results or board meeting in the next 3 days; the market is OK (NIFTY 50 above its 50-day average and not down more than 1% today); margin is OK. Otherwise square off by 15:15. When converting, set a new overnight stop, and book a partial if the carried risk is above 0.5% |
| MTF trail | Night 1: the carry day's low. Then below the previous completed day's low, moving up only |
| MTF total | No limit on position count; total MTF value up to 2–2.5× capital |
| Overnight risk | Show gap exposure only (for example, "a 5% gap down costs ₹X"). No cap |
| Modes | The manual order ticket is always available. One-tap confirm and full auto can each be set per day or per stock |
| Journal | Logged automatically: fills, slippage, stop moves, MIS→MTF decisions with reasons, R-multiple, MAE/MFE, MTF interest and screenshots. Daily and weekly stats by template and tag |
| Safety | A broker-side stop on every fill, a kill switch, reconciliation with the broker on restart, idempotent orders, and paper mode first |

## Phases
| Phase | Scope |
|---|---|
| A | Broker interfaces, Dhan live data, intraday history, RVol, MTF tracker, paper broker skeleton. **No orders** |
| B | Account sync (read-only) |
| C | Trade Plan, triggers, risk and sizing, order ticket, all in paper |
| D | Position manager and auto-journal |
| E | Live orders (needs a static IP) |
| F | Cloud server and Telegram |
