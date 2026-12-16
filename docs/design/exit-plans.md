# Exit plans (Phase 1: paper, server side)

A manual order's position (an intraday or MTF buy with a stop, from the chart
ticket) can carry an **exit plan**: how it comes off, chosen with the order.

## Manual orders

The rulebook (50% at +4%, breakeven, the 5-min trail, the 15:00 carry) is for
automatic trades only: the Trade Plan's auto mode and its one-tap and confirm
tickets, which are unchanged. A manual order exits only as the owner asked:
its own stop (never clamped to the 1% floor nor moved by a rule), its target
(all of it), its exit plan, or with neither, the stop alone. Intraday, it goes
at the 15:15 square-off; it is never reviewed or carried to MTF
(`override_review` refuses a carry). The position is marked `manual` (in its
JSON and `GET /api/trade/positions`); see `Position::open_manual`.

## The ticket's `target` and `exitPlan`

| Sent | What runs |
|---|---|
| neither | The stop alone |
| `target` alone | All the shares held sold once the price reaches the target (`Position.target`, exit reason `target`). On the tick, up (`ceil_tick`), on the working entry as on the position. A buy that fills at or past its target (a market buy's slippage) keeps its stop and gets **no target**: the answer's `warnings` say "Filled at ₹200.20, at or past the target ₹200.10: no target set, the position is on its stop. Set a new target from Positions" and the journal has `targetNotSet`. Not sold at once: the owner chose a price, and selling straight back would only pay the costs twice |
| `exitPlan` `{ "preset": "allAtTarget", "target": X }` (or the preset with the order's `target`) | **Exactly `target` alone**: the server turns it into the order's `target` and keeps no plan, so the answer, the position and the journal are the same bytes (a test runs both and compares them). With a trail, breakeven or time exit beside it: a plan of one target, 100% at X. With `targets`, refused: "All at target is one target: for more targets, use a custom plan" |
| any other `exitPlan` | The plan; no single target |
| `target` and another `exitPlan` | Refused (400): "Send a target or an exit plan, not both: the plan's targets replace the ticket's target". Two different prices for `allAtTarget`: "Two different targets: send the target once" |

`POST /api/trade/positions/{id}/target` on a planned position (or its working
entry) is refused (409): "This position has an exit plan: its targets come from the plan".

Code: `crates/engine/src/exit_plan.rs` (the rules, pure), `Position::attach_plan`,
`plan_tick`, `plan_bar`, `on_time` in `crates/engine/src/position.rs`, and the
server's `order`, `entry_filled`, `plan_clock`, `free_to_sell`, `plan_json` in
`bins/server/src/trade/service.rs`. Paper only: nothing here reaches a broker.

## Model

| Part | Rule |
|---|---|
| Targets (tranches) | Up to 6. Each is one of `price`, `r` (a multiple of entry − stop) or `movePct` (a percent move from the entry), and `pct` of the position. Their `pct`s add up to 100 at most; what is left is the **remainder**, on the stop (and the trail, if any). Prices must run away from the entry in order |
| Resolution | At the entry **fill**: R from the fill price and the stop the position opened with; prices on the tick away from the entry (a long's up) |
| Shares | Whole lots of the **filled** quantity (lot 1 for equity, the instrument's lot otherwise), at least one lot each. With targets at 100% the last takes the rounding. Too few shares: later targets merge into the earlier one (it sells at the nearer price) with a warning, e.g. "Too few shares to split: target 2 merged into target 1". A later entry fill sizes them again (`Position::add_entry`); after a target sold, a sale outside the plan only shrinks the targets, the last first |
| Breakeven | Optional (`breakevenAfterTp1`): when the first target is reached, the stop goes to the entry, up to a tick |
| Trail | `pct` or `points` from the best price since it came on (each tick); `atr`: best 5-min bar extreme − k × ATR(14) (each 5-min bar); `emaAtr`: EMA(n) − k × ATR(14), the rulebook's trail (`Trail5m`, warmed on the same bars). Moves only in the trade's favour. Starts at once, at an `activation` price, or `afterFirstTarget`. A trail level at or past the price exits. Unlike the rulebook's trail (intraday only), a plan's trail runs for MTF positions too |
| Time exit | `at` "HH:MM" IST: everything out then (intraday: must be before the square-off, 15:15; MTF: before the 15:30 close, "The time exit (20:00) must be before the 15:30 close: nothing sells after it"). `bars`: out after N completed 5-min bars of the session if no target was reached by then. The clock (`plan_clock`) acts only while NSE trades, and only session bars count, so nothing is ever sold after hours (a time that came due while the market was shut, as an older book could hold, sells at the next session) |

## How it is carried out (no oversell, no flip)

Indian brokers have no OCO and no reduce-only, so the server keeps it:

- **Targets are the server's, not resting orders.** When the price reaches a
  target, the one broker-side stop is first cut to the shares the targets do
  not take, then one marketable limit sells the target's shares (the
  rulebook's partial, done the same way). Targets reached on one price go as
  one order; one target order works at a time.
- The stop's quantity + the working target's quantity never pass what is held.
  The server also caps every sell it places or changes for a position (stop,
  target, exit) at what is held less the other working sells in that market
  and product (`free_to_sell`), and a stop that would not fit is reconciled,
  never over-placed (an intraday paper book would otherwise go short).
- Each fill is handled under the one lock, and the stop is changed to the
  shares left in the same step (cancel-and-replace per fill).
- The stop fills while a target order works: the target's shares are no longer
  under the stop, so they are sold at once with an aggressive limit.
- A target order that could take only part of its shares (others on other
  sells) gives the rest up, so it is not asked for again.

Short positions: the rules (`Dir`) are mirrored and tested in the engine. The
server's managed positions are long only today (manual orders are long-only),
so it asks for long plans only.

## Presets

`GET /api/trade/exit-presets` answers them with the settings' figures.

| id | Plan |
|---|---|
| `allAtTarget` | The ticket's own `target` (see above): everything held, at `target`. The ticket's default. The same as a custom plan `[{ "price": X, "pct": 100 }]` |
| `rulebook` | `partialFrac` (50%) at +`partialAtPct`% (4%), stop to breakeven, the rest trails the 5-min `trailEma` (24) EMA − `trailAtrMult` (1) × ATR. The rulebook's exact rule, from Settings: the same actions as an automatic position at the partial (a test holds them equal). A manual order runs it only when the owner picks it |
| `thirds` | ⅓ at 1.5R, ⅓ at 3R, breakeven after the first, ⅓ on the rulebook's trail |
| `custom` | As given |

A preset fills only what the request leaves out (its own `targets`,
`breakevenAfterTp1`, `trail` win).

## API

`POST /api/trade/orders` (owner only, as every `/api/trade/*`) takes an optional `exitPlan`:

```json
{ "market": "index:TCS_NS", "side": "buy", "qty": 90, "kind": "limit", "price": 4000,
  "product": "intraday", "stop": 3960,
  "exitPlan": {
    "preset": "custom",
    "targets": [{ "r": 1.5, "pct": 33.34 }, { "price": 4120, "pct": 33.33 }],
    "breakevenAfterTp1": true,
    "trail": { "kind": "emaAtr", "value": 1, "ema": 24, "afterFirstTarget": true },
    "timeExit": { "at": "15:00", "bars": 12 }
  } }
```

Other shapes: `{ "preset": "allAtTarget", "target": 4100 }`, `{ "preset": "thirds" }`,
`"trail": { "kind": "pct" | "points" | "atr", "value": 1.5, "activation": 4050 }`.

A plan that does not hold is refused with 400 and plain English, before
anything is placed: "Targets add up to 120% — max 100%", "Target 1 (3950.00)
must be above the entry (4000.00) for a buy", "The time exit (15:20) must be
before the 15:15 square-off for an intraday position", "All at target needs a
target price", "An exit plan goes with an intraday or MTF buy that has a stop",
"The quantity must be whole lots of 25", …

The answer adds `exitPlan` (the plan sized on the fill if it filled at once,
else on the order's figures) and `warnings` (e.g. "33.33% of the position has
no target and no trail: it stays on the stop until the square-off").

`POST /api/trade/exit-plan/check` (the ticket's preview; nothing placed or
journalled): `{ "market", "qty", "entry", "stop", "product": "intraday" | "mtf",
"exitPlan" }` → the plan as below, sized on those figures, with its `warnings`;
or 400 with the same plain English as the order.

`GET /api/trade/positions`: a planned position has `exitPlan`:

```json
{ "preset": null, "dir": "long",
  "targets": [{ "target": 1, "of": [1], "pct": 33.3, "price": 203.5, "qty": 30,
                "filledQty": 30, "workingQty": 0, "remainingQty": 0,
                "status": "done", "rewardRs": 135.0 }],
  "heldQty": 60, "trailQty": 30, "stop": 199.0, "stopQty": 60,
  "breakevenAfterTp1": true, "trail": null, "trailActive": false, "trailLevel": null,
  "timeExit": null, "deadline": null, "barsSeen": 2, "warnings": [] }
```

`status` is `waiting`, `working`, `done` or `dropped` (no shares left for it).
`rewardRs` is (price − entry) × qty, for a line per target. The web's types and
sums are `web/src/lib/exit-plan.ts`.

## Persistence and journal

The plan is part of the position (`exitPlan` on it, and on a pending entry) in
`{data}/trade/book.json`; both fields are left out when absent, so old files
load and files without plans are written as before. Journal lines: `planSet`
(at the fill: targets, shares, trail, time exit, warnings), `tranche` (a target
reached: shares and limit), `trancheFilled` (shares sold and shares left),
`stopMove` (`breakeven`, `trail`), `exit` with reason `timeExit`, `target` or `trail`.
The trade journal names a target's sale `Target 1` (`Targets 1+2` when two
went on one order), notes the plan (`Exit plan: 30 at ₹203.50, …`) and reads
the reasons as target, stop, breakeven stop, trail, time exit or square-off.

## The ticket

The chart ticket's exit area (docs/design/order-ticket.md, v3) picks the plan:
all at target (the default), Thirds, Rulebook or Custom, with breakeven, a
trail and a time exit; its targets are lines on the chart.

## Ladders (Phase 2)

A ladder's rungs are entry orders of one position (docs/design/entries.md): its plan is sized on the first rung's fill and
again on each later fill (`Position::add_entry`, R from the average so far), so the targets' shares follow what is
filled, never what is planned. Once a target has sold, later rungs' shares go to the rest.

The plan sells from the combined position, but a ladder's broker side is one stop order per filled rung, all at the
plan's stop. "The stop is cut first" then means: the rung stops come down to what the target leaves, the most recently
filled rung's first (last in, first out); breakeven and the trail move every rung's stop together, as one move.

## Not in Phase 1

Plans on auto/confirm tickets (manual orders only); short
positions on the server; resting target orders at the broker (live, Phase E);
partial entry fills on the server (the paper broker fills all or nothing;
the engine handles them, `Position::add_entry`).
