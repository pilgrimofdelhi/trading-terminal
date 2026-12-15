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

- **Buffer**: absent, three ticks or 0.1% of the level, the larger (`default_buffer`); at most 2%.
- **Size by risk** uses the limit (level + buffer): the worst price it pays.
- **Validity**: `day` ends at the square-off (MIS) or the day's end (CNC, MTF);
  `gtc` (CNC and MTF only) is placed again each session until it buys or is
  cancelled. On touch, a new session's order goes in once today has a price under
  the level (over it, the breakout ends).
- CNC breakouts are plain orders (no stop); MIS and MTF ones are managed
  positions with their stop, target or exit plan, set at the fill.

## Ladder

`entry: { "type": "ladder", "from": 1520, "to": 1480, "rungs": 5, "distribution": "equal" | "weighted" }` with the order's `qty` (the total), `stop`, and a `target` or `exitPlan`.

- **Rungs**: 2–10 limit buys evenly spaced between the two prices, on the tick,
  the top first (`crates/engine/src/ladder.rs`, mirrored to the paisa by
  `web/src/lib/ladder.ts`).
- **Shares**: whole lots, at least one lot a rung. `equal` the same at each;
  `weighted` more at the lower prices (the k-th rung from the top weighs k).
  The rest goes by the largest remainders, the lower price on a tie. Too few
  lots, or the prices too few ticks apart: fewer rungs, re-spaced, with a warning.
- **Checks**: MIS or MTF with a stop below the lowest rung; a target (and every
  exit-plan target) above the top rung. Risk is the loss at the stop if every
  rung fills, Σ (price − stop) × qty: the ticket's size by risk solves for it
  (`ladderQty`), and the server checks it against the 0.5% cap.
- **One stop, only on what filled.** The rungs are entry orders of **one**
  manual position. No stop is placed until a rung fills; then the position's
  stop goes in at the shared stop price for exactly that rung's shares, and each
  later rung's fill raises that stop's quantity by its own shares (one stop order
  at the broker, resized under the same lock as the fill, never more than
  held: `free_to_sell`). Unfilled rungs need no stop.
- **Targets and plans** apply to the filled quantity. A plan is sized on the
  first rung's fill and sized again on each later fill (`Position::add_entry`):
  R targets are figured from the average fill so far. Once a target has sold,
  the targets keep their shares and a later rung's shares go to the rest (on the
  stop, or the trail). The ticket's preview shows the plan as if every rung fills.
- **Cancel** (`POST /api/trade/entries/{id}/cancel`, or the × on a rung's line):
  the unfilled rungs go; the shares bought keep their stop. A rung's × or the
  ladder's cancel both mean the whole ladder's unfilled rungs.
- **When the position ends** (target, stop, time exit, the owner's exit), its
  unfilled rungs are cancelled: the trade is over. A rung that fills while the
  position is on its way out joins the exit (`Position::add_entry_exiting`).
- **15:15**: unfilled MIS rungs are cancelled and the shares squared off.
  Ladders are day orders.

## The server

- `POST /api/trade/orders` with `entry`: the answer adds `breakoutId`, or
  `ladderId` (= the position's id), `rungs` and the preview line as `message`
  (`5 buys ₹199.00–₹195.00 · avg ₹197.00 · 50 sh`). An armed breakout answers
  `status: "armed"` and no `orderId`.
- `GET /api/trade/entries`: `{ breakouts: [...], ladders: [...] }`, each with its
  status (`armed`, `working`, `filled`, `cancelled`, `ended` and a `reason`), a
  ladder's rungs with their order ids and fill prices.
- `GET /api/trade/orders`: a rung's order has `rung` and `ladderId`, a
  breakout's `breakoutId`.
- **Persistence**: `breakouts` and `ladders` in `book.json`'s state, left out
  when empty (old files load; files without entries are written as before); a
  pending entry's `rung` and `breakout` likewise.
- **Journal**: `breakoutArmed`, `breakoutTriggered`, `breakoutPlaced` (again
  next session), `breakoutDone` (filled, cancelled or ended, with the reason),
  `ladderPlaced`, `ladderRung` (per rung fill: shares, price, held, average,
  stop), `ladderCancelled`; the usual `entryOrder` and `fill` lines per rung.
- Code: `EntrySpec`, `Breakout`, `LadderBook`, `order_in`, `place_ladder`,
  `entry_filled`, `entries_sweep`, `breakouts_on_bar`, `breakouts_replace`,
  `end_breakouts` in `bins/server/src/trade/service.rs`; tests in
  `bins/server/src/trade/tests.rs` ("manual entries").

## The ticket

The order type's quiet select (`Limit ▾` in `Paper ▾ MIS ▾ Limit ▾`) has an
**Entries** group: Breakout and Ladder (paper buys). No new control on the
top line; the rows below change:

```
Breakout at                      1,518.00     Ladder:   From                 1,510.00
On touch  5-min close       +0.53% vs last              To                   1,479.00
Buffer                               1.55               Rungs  Equal More lower    5
Today ▾ (CNC/MTF)      buys up to ₹1,519.55             5 buys ₹1,510–1,479 · avg ₹1,494.50 · 87 sh
```

Stop, size, target and the exit area are as before (a ladder's rule stop is
figured under its lowest buy). The button says `Buy 118 X · above ₹1,518.00` or
`Buy 87 X · 5-rung ladder`; the review says the whole entry. On the chart, the
breakout's level and the ladder's rungs are lines (the two ends dragged, the
rungs between re-spaced); live, a working rung is dashed, a filled one dotted
with ✓, one stop line for the ladder until a rung fills, and an armed breakout's
level (its × cancels it). The quick popover and the narrow sheet work the same.
