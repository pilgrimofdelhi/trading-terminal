# Manual entries: breakouts and ladders (Phase 2: paper, server side)

The chart ticket's buy can enter three ways: a **single** order (as before), a
**breakout** at a level, or a scale-in **ladder**. Like every manual order they
are the owner's, never the rulebook's: the position exits only by its stop,
its target or its exit plan (docs/design/exit-plans.md), and an intraday one at
the 15:15 square-off. Risk limits and the kill switch apply as to any buy.
Paper only: nothing here reaches a broker. Auto and one-click trading are
unchanged.

**Buys only.** Manual shorts are not supported: a paper sell only closes what is
held, so a breakout or ladder on a sell is refused ("Breakouts and ladders are
buys").

## Breakout

`entry: { "type": "breakout", "level": 1520, "buffer": 1.55, "on": "touch" | "close5m", "validity": "day" | "gtc" }`

| | On touch | On a 5-min close |
|---|---|---|
| At the broker | A stop-limit buy now: trigger = level, limit = level + buffer | Nothing yet: the breakout is **armed** on the server |
| When it buys | The price trades through the level | A completed 5-min bar (the same NSE 09:15-anchored bars the auto triggers use, `on_bar1m`) closes above the level, after it was armed. A touch inside the bar is not enough. No rule checks: only the order's own (session, kill switch, risk) are done again when it fires |
| The order then | The stop-limit fills at the price, up to the limit | A marketable limit at level + buffer. A price already over the cap leaves it working until the price comes back |
| Refused | The price already at or above the level: "buy with a limit, or wait for a 5-min close above it" | When it fires and the order is refused (say the daily loss limit), it ends with that reason |
| The stop | Below the level, either way: the buy fills at or above it, so a stop between the level and the limit would be hit as it fills ("The stop (200.50) must be below the breakout level (200.00): the buy fills at or above the level"). A stop under the level but over today's price is fine | |

- **Buffer**: absent, three ticks or 0.1% of the level, the larger (`default_buffer`); at most 2%.
- **Bounds** (every manual order): at most 10,00,000 shares an order (all legs together, and each leg) and prices
  (limit, trigger, stop, target, level, a ladder's start, ends and levels) at most ₹10,00,000; sums are checked, so a
  huge number is a plain 400 ("At most 1000000 shares an order", "Prices must be at most ₹10,00,000"), never an overflow.
- **Size by risk** uses the limit (level + buffer): the worst price it pays.
- **Validity**: `day` ends at the square-off (MIS) or the day's end (CNC, MTF);
  `gtc` (CNC and MTF only) is placed again each session until it buys or is
  cancelled. On touch, a new session's order goes in once today has a price under
  the level (over it, the breakout ends).
- CNC breakouts are plain orders (no stop); MIS and MTF ones are managed
  positions with their stop, target or exit plan, set at the fill.

## Ladder: every leg its own trade

The owner: "each leg should be acting independently as a limit order… placing limit orders at different levels for
buying, and then their counterpart stop loss orders for closing the specific order… if the buy gets triggered, the SL is
already in the system for that specific leg. And if it gets hit and we have certain buy orders below that, it's not an
issue."

`entry: { "type": "ladder", … }` with the order's `qty` (the total), and the legs one of three ways:

| Legs | Fields | Shares |
|---|---|---|
| A gap (the ticket's default) | `start`, `gap`, `gapUnit` (`pct` or `rs`), `count` | `qtys` (one per leg, top first), else the order's `qty` split equally |
| Two ends | `from`, `to`, `rungs`, `distribution` (`equal` / `weighted`) | `qtys`, else the order's `qty` by the distribution |
| As listed | `levels: [{ price, qty }, …]` | each level's |

Each leg's stop: `rungStop: { mode: "pct" | "rs" | "same", value }`, else the order's `stop` for every leg. Its
target: `rungTarget` the same way, else the order's `target` for every leg, else none (both: refused). The legs'
shares must add up to the order's `qty`.

- **Legs**: 2–20 limit buys (the most was 10). A gap goes **down** from the start: leg i (0 the top) at
  `start × (1 − i × gap / 100)` for a percent, `start − i × gap` for rupees, each on the nearest tick. Legs the tick
  puts on the price above are merged, with a warning ("Legs closer than a tick merged: 3 legs"); fewer than two is
  refused. 10 buys 0.1% apart from ₹1,500: 1,500, 1,498.50, … 1,486.50. `crates/engine/src/ladder.rs`
  (`gap_prices`, `from_levels`, `equal_qtys`, `ladder`), mirrored to the paisa by `web/src/lib/ladder.ts`
  (`gapPrices`, `fromLevels`, `ladderOf`); both test the same numbers.
- **Each leg's stop, fixed at placing from its limit price**: % below, `floor_tick(price × (1 − X/100))`; ₹ below,
  `floor_tick(price − X)`; or one price, `floor_tick(X)`. Its target: `ceil_tick(price × (1 + Y/100))`,
  `ceil_tick(price + Y)`, or one price. The limit, not the fill: the ticket's preview is what is placed, and paper fills
  a limit buy at its limit. A leg's order dragged on the chart moves its buy, not its stop (fixed at placing; the
  move is refused under it). Every stop above zero and under its own buy, every target over it, in plain words
  ("Leg 3's stop (1497.00) must be below its buy (1497.00)").
- **A leg at or over the last price buys now**, at about the last price, not at its limit: its stop must be under the
  last price as well, or it would be stopped out as it fills ("Leg 1 (205.00) is at or above the last price (200.00),
  so it buys now at about 200.00: its stop (202.95) must be below that"; `ladder::check_marketable`, the ticket's
  `marketableProblem`). The stop is not moved for you: start the ladder lower or widen the stop.
- **Risk** is every leg filled and stopped out at its own stop: Σ qty × (buy − its stop). It is checked as for any
  manual order: the risk per trade (0.5%), the open risk and the daily loss limit (each waiting leg counts as an
  entry working, with its own stop), the notional and MTF caps, the kill switch.
- **No exit plans on a ladder.** Targets in parts, a trail, breakeven or a time exit: refused, "Exit plans (targets in
  parts, a trail, breakeven, a time exit) are for single orders and breakouts: on a ladder, each leg takes its own stop
  and, if you like, its own target". All at target alone is one target for every leg. No trail or breakeven per leg
  in this version.

**How it runs (paper).** The ladder (`ladderId`) is no position. Each leg is a limit buy whose entry is a position of
its own, `{ladderId}-r{n}`, a manual one (exits only as the owner asked):

- The moment a leg fills, its position opens and its **own stop order** goes in for exactly its shares (and its target
  is set). A part fill would grow that leg's position and its stop (paper fills all or nothing).
- **A leg's stop or target sells only that leg's shares**: the target's sale and the cancel of that leg's stop are
  one step (the position's exit). Every other leg, filled or waiting, is untouched. A higher leg stopped out while
  lower legs wait is not an issue: they stay, fill later if the price comes, and get their own stops.
- **Never more than held**: each leg's stop is its own shares, so the working sells add up to what is held, per leg
  and in all (`free_to_sell`, reduce-only, as for every managed position).
- **Waiting legs go only** by the owner (the × on a leg's line cancels that leg alone; "cancel ladder",
  `POST /api/trade/entries/{id}/cancel`, all of its waiting legs), at the day's end (ladders are day orders), at the
  kill switch, or at the **15:15 square-off** (MIS), which also sells every held MIS leg and cancels its stop.
- **Journal per leg**: `ladderPlaced` (each leg's price, shares, stop and target, the risk), `ladderRung` at each fill
  (its position, price, stop, target), then that leg's own `entryOrder`, `fill`, `exit` and `closed` lines with its P&L.
- **The Trade Plan item is not touched.** A manual entry (a single order, a breakout, a ladder's leg) is the owner's:
  its fill, its close and its expiry leave the plan item's entries, status, reason and re-entry flag as they are (a
  test runs a day with and without a manual trade in a plan stock and compares the item). While a manual position is
  open in a plan stock the rules still see the stock as busy, as before. (Known, left as is: after a restart that
  lost the book, shares the paper broker holds that no position knows are adopted by `reconcile` as rulebook
  positions, not manual ones, since where they came from is not known then.)
- **A leg refused at placing** (the paper broker refuses leg k after the legs above it were placed): with no leg
  filled, the legs placed are cancelled and the order is refused as before (409). If a leg above it **filled as it
  was placed** (it was at or over the price), that leg is kept, its stop goes in and its fill is journalled; the other
  legs placed are cancelled (no half ladder left working), and the answer is `200` with `status: "partial"`, the
  legs (`filled`, `cancelled`) and a warning: "Leg 3 was refused (…). Leg 1 filled as it was placed and keeps its
  stop; the other legs were cancelled, so this ladder is partial". The order's tag keeps that answer, so sending it
  again does not buy again.

**Older ladders.** A `book.json` from before (a ladder without `independent`, its legs entries of one position with one
stop price and one stop order per filled leg) loads and finishes under its old rules: last in, first out cuts before a
target, breakeven and trail move every leg's stop, a leg's stop that fills cancels the unfilled legs, an exit takes
every leg's stop. Those rules are kept in `put_rung_stops`, `end_unfilled_rungs` and `rung_stops.rs`, and tested by
placing a ladder in the old shape through a test-only switch (`legacy_ladders`).

## The ticket

Breakout and Ladder are order types: the type's select (`Limit ▾` in `Paper ▾ MIS ▾ Limit ▾`) lists Market, Limit,
Stop, Stop-limit, Breakout and Ladder in one flat list (since v7; Breakout and Ladder only for paper buys). No new control on the top line; the rows below change (the ladder's: docs/design/order-ticket.md, v5):

```
Breakout at                      1,518.00     Start [Gap|Range]                 1,500.00
On touch  5-min close       +0.53% vs last    Gap [% ₹]                             0.10
Buffer                               1.55     Legs ☑ Same qty                        10
Today ▾ (CNC/MTF)      buys up to ₹1,519.55   10 buys ₹1,500 → ₹1,486.50 · 0.1% apart · 500 sh · risk ₹3,750
                                              Stop per leg [% ₹ Same]               1.00
                                              Qty per leg [% ₹ Qty]                   50
                                              Target per leg [None % ₹ Same]        None
```

A breakout's stop, size, target and exit area are as before. A ladder's are its own rows; Same qty off shows the leg
list (each leg's price and shares, its stop and risk). The button says `Buy 118 X · above ₹1,518.00` or
`Buy 500 X · 10-leg ladder`; the review says the whole entry.

**On the chart, calm.** While typing: the top leg (dragged to move the start, or the two ends on Range) and the bottom
one named, the legs between as plain dashed lines, the top's and the bottom's stop and target. Live: each waiting leg
dashed, the top and bottom named (`L4 · buy 10`), each × cancelling that leg alone; each filled leg dotted at its buy
with its P&L in its tip; each filled leg's **own stop (and target) as a short line from its fill**, named only `L2`,
dragged to move that leg's stop, its figures in its tip. One summary on the top line:
`Ladder 4/10 filled · 3 stops working`, every leg's buy, stop, target and P&L in its tip. A breakout's level is as
before. An older ladder is drawn as before (one stop line counting its orders).

## The server

- `POST /api/trade/orders` with `entry`: the answer adds `breakoutId`, or for a
  ladder `ladderId`, `positionId: null` (each leg's position is
  `{ladderId}-r{n}` once it fills), `rungs` (each `{ n, price, qty, status,
  orderId, fillPrice, stop, target, positionId }`) and the preview line as
  `message` (`10 buys ₹1500.00 → ₹1486.50 · avg ₹1493.25 · 500 sh · risk ₹3750`).
  An armed breakout answers `status: "armed"` and no `orderId`.
- `GET /api/trade/entries`: `{ breakouts: [...], ladders: [...] }`, each with its
  status (`armed`, `working`, `filled`, `cancelled`, `ended` and a `reason`); a
  ladder's legs with their order ids, fill prices, own stop, target and
  position; an independent ladder adds `independent: true`, `openRungs`,
  `heldQty` and `stopsWorking` (legs holding shares with a stop order working).
- `GET /api/trade/orders`: a leg's buy has `rung` and `ladderId` (its
  `positionId` the leg's own); a breakout's `breakoutId`. An older ladder's
  leg stop has `role: "stop"` and `rung`.
- `GET /api/trade/positions`: an independent leg's position has `ladderId`
  and `rung` and is like any manual position (one stop, its target, its P&L).
  An older ladder's position has `stops`, one per filled leg in fill order:
  `{ rung, qty, filledQty, heldQty, orderId, status }`. Other positions have
  neither.
- **Persistence** (`book.json`, backward compatible): `breakouts` and
  `ladders` in the state, left out when empty; a ladder's `independent` (left
  out when false: an older ladder), each independent leg's `stop`, `target`
  and `positionId`; a pending entry's `rung`, `ladder` and `breakout`; a leg
  position's `ladder: { ladder, rung }`. All left out when not set, so a book
  without ladders is written as before and an older book loads. A restart
  finds every leg's position and its one stop like any position's. An older
  ladder's position keeps its `rungs` lots and each leg stop's `rung`.
- **Journal**: `breakoutArmed`, `breakoutTriggered`, `breakoutPlaced` (again
  next session), `breakoutDone` (filled, cancelled or ended, with the reason),
  `ladderPlaced` (`independent: true`, each leg's price, shares, stop and
  target, `riskRs`), `ladderRung` (per leg fill: its position, shares,
  price, stop, target), `ladderCancelled` (with a `reason` when not the
  owner's: the square-off); then each leg's own `entryOrder`, `fill`, `exit`
  and `closed` lines. An older ladder also writes `rungStops` and
  `rungStopFilled`.
- Code: `EntrySpec`, `Breakout`, `LadderBook`, `RungOf`, `order_in`,
  `place_rungs` (independent), `place_ladder` (older), `entry_filled`,
  `entries_sweep`, `square_off`, `breakouts_on_bar`, `breakouts_replace`,
  `end_breakouts`, `end_unfilled_rungs`, `put_rung_stops` (older) in
  `bins/server/src/trade/service.rs`; the gap, the levels and each leg's stop
  and target in `crates/engine/src/ladder.rs`; an older ladder's leg lots in
  `crates/engine/src/rung_stops.rs`; tests in
  `bins/server/src/trade/tests.rs` ("manual entries", "older ladders",
  "independent ladder legs").
