# Phase C design: Trade Plan, triggers, risk, order ticket (paper only)

Rules: docs/trading-rulebook.md (authoritative). Everything in Phase C trades the **PaperBroker** (crates/brokers/src/paper.rs). No real-broker order path exists or may be added.

## Pieces
1. **`crates/engine`** (`tradoor-engine`), pure logic, no IO: rules/settings, indicators (EMA, Wilder ATR, reuse tradoor-core where it exists), entry evaluation, stop & sizing, risk limits, position manager (partial, breakeven, trail, square-off), 15:00 carry review, MTF overnight stop. Deterministic, clock injected, fully unit-tested.
2. **Server `bins/server/src/trade/`**: stores settings, plan, positions, tickets; drives the engine from LiveHub (ticks, 1m→5m bars), RVol, daily bars (PDH, daily ATR, NIFTY 50 50-day average), calendar (results/board meetings), MTF list; places orders on the PaperBroker; persists to `{data}/trade/` (private); owner-only API below; journal events to `{data}/trade/journal/{YYYYMMDD}.jsonl`.
   - **Daily inputs** (PDH, daily ATR, previous day's low, NIFTY closes) must be the **previous trading day's** (NseClock). If that day's bar is missing, the item is `blocked` with reason "No data for YYYY-MM-DD…", no entry is taken on older figures, and the bars are read again every minute until they come. Trail warm-up 5-min bars are split-adjusted as the charts show them.
   - **Files**: `book.json` holds the state and the PaperBroker's snapshot of one moment (`{generation, state, paper}`, replaced whole); the older `state.json` + `paper.json` pair is read once and removed. On a restart the positions are made to agree with the paper broker's books (the truth): a position holding more than its book is cut, intraday/MTF shares no position holds become a managed position (keeping a stop the broker still works, else at a rule stop), and every open position gets a stop if it has none (journal `reconciled`). Order-tag counters are moved past every tag the broker has that day: a tag is never reused.
   - **Journal lines** besides the engine's: `entryOrder` (origin auto/ticket/manual, limit, stop, basis, risk, PDH, RVol), `ticketRejected`, `ticketExpired`, `ticketRefused`, `entryCancelled`, `paperFill`, `paperCancel`, `mtfInterest` (`items` per position), `reconciled`, `stopReconciled`, `carryFailed`, `kill`, `paperReset`. The trade journal (docs/phase-d/design.md) is built from them.
- **Stops**: one broker-side stop order per position. Moving it changes that order (cancel-then-place if a change is refused), never adds a second. A stop refused because the shares are already on sell orders is reconciled (orphan stops cancelled, journal `stopReconciled`), never turned into an exit. After each close every carried position's stop is placed again (day orders expire); the next morning changes it.
3. **Web**: Trade Plan panel, order ticket pop-up, paper positions & risk bar, settings section.
4. **Replay mode** (development only, docs/phase-c/replay.md): a past day's real 1-minute bars played back as the live feed on an accelerated clock (`TRADOOR_REPLAY`), to try the plan, the paper service and the journal end to end.

## Settings (`GET/PUT /api/trade/settings`)
`PUT` merges the body over the saved settings: a partial body changes only the fields it names (the whole object works as before); the result is validated.
```
{ "capital": 1000000, "paper": true, "mode": "confirm"|"auto"|"off",
  "riskPct": 0.5, "maxNotionalPct": 50, "openRiskPct": 2, "dailyLossPct": 2,
  "entryStart": "09:15", "entryEnd": "14:00", "rvolMin": 2, "maxAbovePdhPct": 3, "reentries": 1,
  "entryLimitPct": 0.1, "minStopPct": 1, "atrStopMult": 0.5, "slLimitGapPct": 0.5,
  "partialAtPct": 4, "partialFrac": 0.5, "trailEma": 24, "trailAtrMult": 1,
  "reviewAt": "15:00", "squareOff": "15:15", "carryMinR": 1, "carryTopRangePct": 30, "eventDays": 3,
  "marketSma": 50, "marketMaxDropPct": 1, "mtfMaxCapitalX": 2.5, "gapPct": 5, "ticketTtlSec": 120 }
```

## Plan (`GET /api/trade/plan?date=YYYY-MM-DD`, `PUT /api/trade/plan`)
PUT body `{date, items:[{market:"index:RELIANCE_NS", mode:"inherit"|"confirm"|"auto"|"off", product:"auto"|"mis"|"swing"}]}` (web parses pasted text into markets).
- `product: "swing"` on an MTF-eligible stock: its entries (auto, ticket) are bought **as MTF** from the start (`ItemProduct::entry_product`): sized at the stock's MTF-list leverage, refused (`blocked`, kind `mtfCap`) if the MTF total would pass `mtfMaxCapitalX` × capital, its stop an MTF stop, never reviewed at 15:00 (no MIS position to review), managed overnight like a carried position. A swing stock not on the MTF list trades as MIS and is never carried.
GET → `{date, items:[{market, symbol, mode, product, mtf:{eligible:bool, leverage:number|null},
  state:{pdh, ltp, distPct, rvol, dayLow, atrDaily, status:"waiting"|"armed"|"ticket"|"in-trade"|"done"|"skipped"|"blocked", reason:string|null, entries:int}}]}`
- `armed` = price above PDH but no qualifying 5-min close yet; `blocked` = a risk limit stopped it (reason says which).

## Tickets (one-tap confirm)
`GET /api/trade/tickets` → `[{id, market, symbol, side:"buy", qty, entryLimit, stop, slLimit, riskRs, riskPct, notional, rvol, reason, product:"intraday"|"mtf", created, expires}]` (`mtf`: a swing stock's MTF entry; its confirm is sized again at the MTF leverage and checked against the MTF cap)
`POST /api/trade/tickets/{id}/confirm` (optional body `{qty}` to reduce), `POST /api/trade/tickets/{id}/reject`. Unconfirmed tickets expire after `ticketTtlSec` (at most 600).
A confirm is checked again at the tap (409 with the reason, the ticket dropped, journal `ticketRefused`): the item's and the day's mode not Off and the kill switch not on; inside the entry window (until `entryEnd` plus one minute, so the bar that closes at `entryEnd` can be taken); daily bars present; the last price above the ticket's stop and its entry limit not more than `maxAbovePdhPct` above PDH. The entry limit, stop and qty are sized again at the price now (never more than the ticket's qty). A working entry order (signal or ticket) is cancelled unfilled at `min(placed + ticketTtlSec, entryEnd + 1 min)`.

## Manual orders
`POST /api/trade/orders` `{market, side, qty, kind:"limit"|"market"|"sl"|"slm", price?, trigger?, product:"intraday"|"mtf"|"cnc", stop?}`: goes through the same risk checks (blocked → 409 with reason).
- **Buys.** An intraday or MTF buy needs `stop` (409 "A stop is required…"; the web ticket fills in the rule stop: the farthest of today's low, `minStopPct` and `atrStopMult` × daily ATR) and becomes a managed position like a signal's. Intraday and MTF buys are taken from 09:15 to `squareOff` on trading days (only automatic entries keep to `entryEnd`); CNC buys during the session. A CNC buy stays unmanaged, but every paper holding no managed position accounts for counts in the risk book: open risk at a rule stop below its average price, and its realised P&L in the daily figure. No buy after the kill switch.
- **Sells.** Long-only: a sell is at most what is held in that product less what is already on sell orders (409 otherwise), and not while a managed position is open in the stock (exit it from Positions).

## Positions (paper)
`GET /api/trade/positions` → `[{id, market, symbol, product:"intraday"|"mtf", qty, entry, initialStop, stop, slLimit, ltp, pnl, r, rMultiple, partialDone, trailing:bool, carried:bool, mae, mfe, opened, status:"open"|"closed", exitReason?}]`
`POST /api/trade/positions/{id}/exit` (optional `{qty}`), `POST /api/trade/positions/{id}/stop` `{stop}` (up only unless `force`).

## Risk & review
`GET /api/trade/risk` → `{capital, openRisk, openRiskPct, dailyRealised, dailyWorst, dailyLossPct, locked:bool, lockReason, mtfValue, mtfCapitalX, gapLoss:{pct:5, rs}, paper:{capital, cash, equity, available, flat:bool}}` (`paper`: the PaperBroker's own starting cash and money now)
`GET /api/trade/review` → `[{positionId, market, carry:bool, checks:{mtf, rMultiple, closeInRange, noEvents, marketOk, margin}, reasons:[string], decidedBy:"rules"|"owner"}]`; `POST /api/trade/review/{positionId}` `{carry:bool}` overrides before 15:15; carrying still needs MTF eligibility and the margin (409 with the reason otherwise).

**The carry (at `squareOff`)** is a sale and a buy back, not a conversion (`Action::SwitchToMtf`): the position's intraday orders are cancelled, all its intraday shares are sold with a market order (tag `{id}:carry-sell:{n}`) and the kept ones bought back as MTF with another (`{id}:carry-buy:{n}`), each paying the paper account's market-order slippage; the trim (shares over the carried-risk cap) is the part sold and not bought back. Checked just before: still MTF-eligible, margin for the buy back after the sale frees the intraday margin, the MTF cap; otherwise it is squared off (journal `carryFailed`); a buy back refused after the sale ends the position at the sale's price. It stays one position (same id, same entry): `Position::switched_to_mtf` realises the trim and the switch's cost, (buy − sell) × kept, in its P&L and the day's risk book, and one stop is placed for the MTF shares at the carry day's low. The two orders are not journalled as `paperFill`; the engine's `carry` line carries both legs (`sold`, `sellPrice`, `buyPrice`, `switchCost`), so the trade journal shows one MIS→MTF trade with both fills and the cost.

**Phase E note.** Dhan's Convert Position takes `CNC`, `INTRADAY` or `MARGIN` as the target product, never MTF (docs/brokers/dhan-api.md §0.12): MTF can only be chosen when an order is placed. So the live carry will be the same two orders (sell MIS, buy MTF), not a conversion; the paper account rehearses exactly that.
`POST /api/trade/kill` → cancel all paper orders, exit all intraday positions, set mode "off" for the day: no tickets, automatic entries or manual buys until tomorrow; exits and stop raises still work. Each MTF position is kept with one stop for all its shares (a working trim dropped; a working exit sent again).
`dailyRealised` includes the realised P&L of unmanaged sales and the MTF interest charged that day (a cost). Intraday positions still open at the day's close (a missed square-off) are squared off then; one left without a price exits at the next session's first price.

## Paper account reset
The PaperBroker's starting cash is fixed when the account is made; changing `capital` in the settings does not change it. `PUT /api/trade/settings` answers the settings plus `paperCapital` (the paper account's starting cash) and `paperFlat`, so the web can offer a reset when they differ.
`POST /api/trade/paper/reset` (optional body `{capital?, force?, slippageBps?}`; `capital` defaults to the settings'; `slippageBps`, 0–100, is the new account's market-order slippage, by default the old account's, 0 for an account made before) → `{ok:true, capital}`. While a paper position is open or an order works: 409 "Exit or close your paper positions first", unless `force:true`, which first cancels every paper order and closes every paper position at the last price (each journalled: `paperCancel`, the engine's `exit`/`closed`, `paperFill` with `reset:true`; 409 if a position has no price, nothing done). The account it replaces (`state.json`, `paper.json`) is kept in `{data}/trade/archive/{YYYYMMDD-HHMMSS-mmm}/` (0700/0600); a fresh PaperBroker with the capital (the old one's fill config kept), a new risk book, no positions, tickets or per-market counters; settings, today's plan, the kill switch and the day's schedule stay. Journal: `{"type":"paperReset", capital, at, forced, slippageBps}`.

All routes: owner only (same check as `PUT /api/broker/{id}/token`): 401 signed out, 403 others. Live updates: the web polls every 2 s while the Trade Plan panel is visible (market hours), 30 s otherwise.
