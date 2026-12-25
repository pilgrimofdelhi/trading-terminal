# Stonky trading rulebook (v1)

These are the rules the trade engine follows once Phase C is built. It is a personal-use tool. The broker is Dhan first, with Zerodha Kite later.

| Area | Rule |
|---|---|
| Capital | A fixed number in Settings. The owner can change it daily |
| Universe | The owner's daily manual shortlist of 10–15 names, pasted into **Trade Plan**. Each name is marked MTF-eligible ✓/✗ from Dhan's MTF list |
| Keep strongest | A long list (up to 200) can be cut to its strongest names, **only when the owner clicks**. Each stock is ranked against the rest of the list: its returns over 5, 21 and 63 trading days, each divided by its own volatility (the standard deviation of its daily returns over the last 63 days), are turned into the share of the list it beats, and the three shares are averaged (0–100). That is what charting every pair A/B would say. Adjusted daily closes, up to the last completed session before the list's day, one close for all: while a day's file is still coming in, the session before. No sector limit (the owner's choice). A stock with under 61 of the last 64 days traded has no rank and comes last. "Stretched" (7 or more daily ATRs above the 50-day average) is a mark only. The rest go **on the bench**: Off for new entries whatever their mode, not deleted, brought back one by one or all together. Benching during the day withdraws a ticket not yet confirmed and cancels the rules' own unfilled entry; open positions, their stops and exits, and the owner's manual orders go on. Whether it helps is not shown: Edge Lab's test of it was taken out (docs/edgelab/what-was-tried.md) |
| Per-stock override | Auto / MIS only / Swing. **Swing**: an MTF-eligible stock is bought as **MTF directly** (MTF margin at the stock's MTF-list leverage, within the MTF total cap) and is never reviewed at 15:00; a swing stock that is not MTF-eligible trades as normal intraday (MIS) and is never carried |
| Entry | All three must hold: price crosses the previous day's high (PDH; gap-ups allowed); a 5-min candle closes above PDH; time-of-day RVol ≥ 2. Window 09:15–14:00, with no new automatic trades after 14:00 (a ticket is confirmed only inside the window, checked again at the tap). Skip if price is more than 3% above PDH. PDH, daily ATR and the previous low are the previous trading day's: no entry if that day's bar is missing. One re-entry per stock per day, only after a stop-out: a stop hit at any level (breakeven included) counts; trail and target exits do not. A rejected or expired ticket does not drop the stock: it is offered again at the next qualifying 5-min close inside the window |
| Stop | The farthest of: today's low at entry, 1% below entry, 0.5×daily ATR(14) below entry (so never closer than 1%). Placed at the broker as **SL-Limit**: trigger at the stop, limit 0.5% below; if price gaps past the limit, exit with an aggressive limit |
| Size | 0.5% of capital at risk ÷ stop distance. Notional per trade is capped at 50% of capital, and size is also limited by margin (no liquidity cap). Leverage is allowed within these limits. **Scale risk by market regime** (a trade setting, off unless turned on): the shares the risk gives × the market regime's multiplier (Uptrend ×1, Choppy ×0.6, Downtrend ×0.3; never below one share), before the notional and margin caps, which still bind, as do open risk and the daily loss limit. It applies to every entry the rules size: Auto mode's own orders, tickets (and their re-check at the confirm) and the tickets' Size by risk. The regime is the latest report's most likely state at the decision, never a later day's; with none (not built, too short a history, or more than 3 trading days old) the size is the rules' own (×1). Each order, position and Journal record sized so says "Regime: Choppy ×0.6" |
| Open risk | The sum of (entry − current stop) × qty must be ≤ 2% of capital. Unrealised profit does not free risk; moving the stop to breakeven or higher does |
| Daily loss limit | 2% of capital, counting the day's net realised P&L if negative (charges included; an earlier profit offsets later losses: the owner's choice) plus the worst case at current stops. No new entries once it is hit |
| Exits | Book 50% at a +4% move, then move the stop to breakeven. Trail the rest: for MIS, 24 EMA − 1×ATR(14) on the 5-min chart, moving up only. Entry orders: limit at last price +0.1% after the trigger candle closes |
| Product | Every trade starts as MIS (intraday), except a Swing stock on the MTF list, which starts as MTF |
| 15:00 review | Carry the trade to **MTF** (not CNC) only if all of these hold: the stock is MTF-eligible; the trade is in profit (≥ +1R, stop not hit); the close is strong (top ~30% of the day's range); there are no results or board meeting in the next 3 days; the market is OK (NIFTY 50 above its 50-day average and not down more than 1% today); margin is OK. Otherwise square off by 15:15. A carry is done at 15:15 as **sell the MIS position and buy it back as MTF** (two orders, each paying the market-order slippage; the journal shows one MIS→MTF trade with the switch's cost), only if margin allows; if it cannot be done the position is squared off. When carrying, set a new overnight stop (one broker-side stop for the MTF shares), and book a partial (shares sold and not bought back) if the carried risk is above 0.5%. Why not a conversion: Dhan's Convert Position cannot make MTF (its target products are CNC, INTRADAY and MARGIN), so live orders (Phase E) will do the same sale and buy back |
| MTF trail | Night 1: the carry day's low. Then below the previous completed day's low, moving up only |
| MTF total | No limit on position count; total MTF value up to 2–2.5× capital |
| Overnight risk | Show gap exposure only (for example, "a 5% gap down costs ₹X"). No cap |
| Modes | The manual order ticket is always available. One-tap confirm and full auto can each be set per day or per stock |
| Manual orders | Long-only. An intraday or MTF buy needs a stop (the ticket fills in the rule stop, which the owner may change); buys are taken from 09:15 to the square-off. Sells never go short. Every holding counts in the risk limits. **The rules above (Stop floor, Exits, 15:00 review, MTF trail) are for automatic trading only** (the Trade Plan's auto mode and its one-tap/confirm tickets): see "Manual orders" below |
| Journal | Logged automatically: fills, slippage, stop moves, MIS→MTF decisions with reasons, R-multiple, MAE/MFE, MTF interest and screenshots. Daily and weekly stats by template and tag |
| Safety | A broker-side stop on every fill (one stop order per position, changed in place; each leg of a manual ladder is its own position with its own), a kill switch (intraday out, no new buys for the day, MTF kept with its stop; exits and stop raises still allowed), reconciliation with the broker on restart (the broker's books win), idempotent orders, and paper mode first |
| Daily loss | MTF interest counts as a realised cost of the day |

## Manual orders

The rulebook manages **automatic** trades only: the Trade Plan's auto mode and
its one-tap and confirm tickets. A manual order from the chart's order ticket
(`POST /api/trade/orders`) is the owner's, and comes off only as the owner asked:

| | Manual order |
|---|---|
| Stop | Exactly the owner's: not lowered to the 1% / 0.5×ATR floor, never moved by a rule (no breakeven at +4%, no 5-min trail, no MTF morning raise). The owner may move it |
| Target | All the shares held are sold once the price reaches it (no 50% at +4% first) |
| Exit plan | Only when the owner picks one with a single order or a breakout: targets in tranches, breakeven after the first, a trail, a time exit (docs/design/exit-plans.md). The **Rulebook** preset is one the owner may pick. Not on a ladder (refused): each leg has its own stop and target |
| Neither | Only the stop |
| Entry | A single order, a breakout (on touch, or on a 5-min close above a level) or a scale-in ladder (docs/design/entries.md). No rule checks |
| Ladder | Every leg is its own trade: a limit buy (2–20, a gap apart from a start, between two prices, or as listed) that becomes its own position when it fills, with **its own stop order** for exactly its shares (% or ₹ below its own buy, or one price; fixed at placing from its limit) and its own optional target (% or ₹ above, or one price). A leg's stop or target sells only that leg's shares; the other legs, filled or waiting, go on. Waiting legs go only by the owner (one leg, or the ladder), at the day's end, the kill switch, or the 15:15 square-off (MIS: the held legs squared off too). Risk is every leg filled and stopped out at its own stop, Σ qty × (buy − stop). No trail or breakeven per leg. A ladder from an older book finishes under its old rules (one stop price, one stop order per filled leg) |
| Intraday | Squared off at 15:15, as the broker would. No 15:00 review and no carry to MTF |
| Journal | Exits read target, target N (a plan's tranche), stop, trail (a plan's), time exit or square-off |

Risk limits (risk per trade, open risk, daily loss, notional and MTF caps)
and the kill switch apply to manual orders as to any other.

## Phases
| Phase | Scope |
|---|---|
| A | Broker interfaces, Dhan live data, intraday history, RVol, MTF tracker, paper broker skeleton. **No orders** |
| B | Account sync (read-only) |
| C | Trade Plan, triggers, risk and sizing, order ticket, all in paper |
| D | Position manager and auto-journal |
| E | Live orders (needs a static IP) |
| F | Cloud server and Telegram |
| Edge Lab | Prove or disprove an idea before real money, on the server's history after costs and slippage, corrected for the many looks at it: buying in parts, the owner's setups with their exits, a momentum portfolio; and one of them followed on paper on days to come. These rules' own test (S1, the previous day's high) lost money after costs and was taken out: docs/edgelab/what-was-tried.md. Design: docs/edgelab/design.md |
