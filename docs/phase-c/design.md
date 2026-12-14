# Phase C design: Trade Plan, triggers, risk, order ticket (paper only)

Rules: docs/trading-rulebook.md (authoritative). Everything in Phase C trades the **PaperBroker** (crates/brokers/src/paper.rs). No real-broker order path exists or may be added.

## Pieces
1. **`crates/engine`** (`tradoor-engine`), pure logic, no IO: rules/settings, indicators (EMA, Wilder ATR, reuse tradoor-core where it exists), entry evaluation, stop & sizing, risk limits, position manager (partial, breakeven, trail, square-off), 15:00 carry review, MTF overnight stop. Deterministic, clock injected, fully unit-tested.
2. **Server `bins/server/src/trade/`**: stores settings, plan, positions, tickets; drives the engine from LiveHub (ticks, 1m→5m bars), RVol, daily bars (PDH, daily ATR, NIFTY 50 50-day average), calendar (results/board meetings), MTF list; places orders on the PaperBroker; persists to `{data}/trade/` (private); owner-only API below; journal events to `{data}/trade/journal/{YYYYMMDD}.jsonl`.
3. **Web**: Trade Plan panel, order ticket pop-up, paper positions & risk bar, settings section.

## Settings (`GET/PUT /api/trade/settings`)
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
GET → `{date, items:[{market, symbol, mode, product, mtf:{eligible:bool, leverage:number|null},
  state:{pdh, ltp, distPct, rvol, dayLow, atrDaily, status:"waiting"|"armed"|"ticket"|"in-trade"|"done"|"skipped"|"blocked", reason:string|null, entries:int}}]}`
- `armed` = price above PDH but no qualifying 5-min close yet; `blocked` = a risk limit stopped it (reason says which).

## Tickets (one-tap confirm)
`GET /api/trade/tickets` → `[{id, market, symbol, side:"buy", qty, entryLimit, stop, slLimit, riskRs, riskPct, notional, rvol, reason, created, expires}]`
`POST /api/trade/tickets/{id}/confirm` (optional body `{qty}` to reduce), `POST /api/trade/tickets/{id}/reject`. Unconfirmed tickets expire after `ticketTtlSec`.

## Manual orders
`POST /api/trade/orders` `{market, side, qty, kind:"limit"|"market"|"sl"|"slm", price?, trigger?, product:"intraday"|"mtf"|"cnc", stop?}`: goes through the same risk checks (blocked → 409 with reason).

## Positions (paper)
`GET /api/trade/positions` → `[{id, market, symbol, product:"intraday"|"mtf", qty, entry, initialStop, stop, slLimit, ltp, pnl, r, rMultiple, partialDone, trailing:bool, carried:bool, mae, mfe, opened, status:"open"|"closed", exitReason?}]`
`POST /api/trade/positions/{id}/exit` (optional `{qty}`), `POST /api/trade/positions/{id}/stop` `{stop}` (up only unless `force`).

## Risk & review
`GET /api/trade/risk` → `{capital, openRisk, openRiskPct, dailyRealised, dailyWorst, dailyLossPct, locked:bool, lockReason, mtfValue, mtfCapitalX, gapLoss:{pct:5, rs}, paper:{capital, cash, equity, available, flat:bool}}` (`paper`: the PaperBroker's own starting cash and money now)
`GET /api/trade/review` → `[{positionId, market, carry:bool, checks:{mtf, rMultiple, closeInRange, noEvents, marketOk, margin}, reasons:[string], decidedBy:"rules"|"owner"}]`; `POST /api/trade/review/{positionId}` `{carry:bool}` overrides before 15:15.
`POST /api/trade/kill` → cancel all paper orders, exit all intraday positions, set mode "off" for the day.

## Paper account reset
The PaperBroker's starting cash is fixed when the account is made; changing `capital` in the settings does not change it. `PUT /api/trade/settings` answers the settings plus `paperCapital` (the paper account's starting cash) and `paperFlat`, so the web can offer a reset when they differ.
`POST /api/trade/paper/reset` (optional body `{capital?, force?}`; `capital` defaults to the settings') → `{ok:true, capital}`. While a paper position is open or an order works: 409 "Exit or close your paper positions first", unless `force:true`, which first cancels every paper order and closes every paper position at the last price (each journalled: `paperCancel`, the engine's `exit`/`closed`, `paperFill` with `reset:true`; 409 if a position has no price, nothing done). The account it replaces (`state.json`, `paper.json`) is kept in `{data}/trade/archive/{YYYYMMDD-HHMMSS-mmm}/` (0700/0600); a fresh PaperBroker with the capital (the old one's fill config kept), a new risk book, no positions, tickets or per-market counters; settings, today's plan, the kill switch and the day's schedule stay. Journal: `{"type":"paperReset", capital, at, forced}`.

All routes: owner only (same check as `PUT /api/broker/{id}/token`): 401 signed out, 403 others. Live updates: the web polls every 2 s while the Trade Plan panel is visible (market hours), 30 s otherwise.
