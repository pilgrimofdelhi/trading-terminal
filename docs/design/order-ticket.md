# The chart's order ticket

Code: `web/src/trade/ChartTrade.tsx` (`TicketDock`, `QuickTrade`), `web/src/trade/chart-trade.css`, its behaviour in `web/src/lib/ticket-flow.ts` (tested in `ticket-flow.test.ts`), the order itself in `web/src/lib/order-model.ts` (docs/brokers/order-fields.md). The order model, the paper API, the lines on the chart, the right-click menu and Shift+B / Shift+S are unchanged.

## What was wrong (owner: "not very intuitive, the user has to scroll a lot")

Measured on the first version, at 1024×700 (the dock 572 px tall):

1. **It scrolled two screens.** A buy's body was 1,018 px of content in 479 px. At 1024×700 the stop-loss, target, R:R, risk and every figure were below the fold. Even at 1920×1080 the value, margin, risk and charges were out of sight when you pressed Buy.
2. **The fields were in the wrong order.** Broker came before side. Product and validity came before the stop, as full-width sections. Quantity came before the stop it is sized from.
3. **Size by risk was a puzzle.** It had an empty box with a % / ₹ switch and a *Use* button. It filled the quantity only once, and moving the stop afterwards did not resize it.
4. **The default stop was wrong.** It was always 1% below, not the rulebook's stop (the farthest of today's low, 1% and 0.5×ATR), and nothing said where it came from.
5. **The target was always on, at 2R,** although it is optional, and it took as much room as the stop.
6. **Each stop and target took about 140 px.** That was a checkbox, a PRICE stepper, a separate % box and two lines of rupees.
7. **Rare things were always on show.** The broker (two of its three choices disabled), Day/IOC, and a two-line PAPER banner.
8. **The hierarchy was weak.** Every label was the same tiny capitals. Buy or sell showed only on two buttons.
9. **Problems showed one at a time, under the button,** away from the field at fault.
10. **The confirmation was a modal** that dimmed the whole screen and showed the order again as a paragraph.
11. **It had no keyboard flow.** There were no ↑/↓ on prices, Enter opened a dialog, and nothing had focus when it opened.

## The v1 layout (superseded by v2 below)

The panel is 300 px, the full chart height, and nothing scrolls on the common path at 1024×700:

```
┌ ⠿ MACPOWER 1,531.16            ⤡  × ┐  header: drag to move, ⤡ quick, ⇲ dock back (when moved), ×
│ [Paper|Dhan|Zerodha]  [MIS|CNC|MTF4.5×]│  broker and product chips
│ [    Sell     ][      Buy      ]      │  side, which also tints the panel (top edge, button)
│ [Market|Limit|Stop|Stop-limit]        │  type
│ LIMIT   [−][ 1531.15 ][+]   +0.00%    │  entry (trigger and limit for a stop-limit)
│ STOP    [−][ 1489.00 ][+]   −2.75%    │  the rulebook's stop, with a "rule" badge
│ rule                        ₹42.15/sh │
│ RISK %  [−][   0.50  ][+]  [%|₹|Qty]  │  size: % of capital, ₹ at risk, or shares
│         118 sh · risk ₹4,974 (0.50%)  │
│ TARGET  [+ Target] 1.5R 2R 3R         │  optional; a preset turns it on
│ ▸ Advanced  Day · disclosed · AMO · tag│
├───────────────────────────────────────┤
│ RISK ₹4,974·0.50%  R:R –   MARGIN …   │  one strip: risk, R:R, margin,
│ VALUE …           AVAILABLE …  CHG ≈ …│  value, available, charges
│ [ Buy 118 MACPOWER @ ₹1,531.15 Limit · Paper ] │
└───────────────────────────────────────┘
```

When you press Buy or hit Enter, the footer turns into the **review**. The fields dim and lock, and in their place you see the order in one sentence, the risk, R:R, margin and charges, and *Edit (Esc)* and *Place paper buy (Enter)*. The confirm step is still there, but it happens inside the panel, not in a modal.

**Quick order.** The chart's BUY and SELL buttons open a small popover under them: type, entry, stop, size, the risk, R:R and margin, and the place button. Its ⤢ opens the full panel, and from then on the buttons open the full panel (remembered per browser); ⤡ in the full panel goes back to quick. Shift+B / Shift+S and the right-click menu always open the full panel.

**Moving it.** Drag the header (or the ⠿ handle) anywhere on the page. The position is kept per browser and clamped to the window when the window is resized. To dock it back to the chart's right side, double-click the header or use ⇲. From the keyboard: focus ⠿, use the arrows to move it (Shift moves farther), and Home docks it. A narrow chart (under 520 px) shows the panel as a full-width sheet over the chart, which does not move. Phones show no buttons, as before.

## Decisions

- **The order of decisions is the order a trader makes them** (`FIELD_ORDER`): side, type, entry, stop, size, target. Broker and product are small chips at the top: you set them once and rarely change them. Validity (Day/IOC), disclosed qty, AMO, the tag and each broker's own fields sit behind one *Advanced* row. Its summary line shows what is set (`IOC · disclosed 50 · AMO on`), so nothing is hidden unseen.
- **The stop comes from the rulebook.** It is the farthest of today's low, `minStopPct` and `atrStopMult` × daily ATR (Trade Settings), using today's low and ATR from Trade Plan when the stock is on it, and the closest % otherwise. A **rule** badge says which of the three it is and where the broker's stop-limit limit will sit (0.5% lower). The stop follows the entry until you move it, by typing, a step or dragging its line.
- **The size comes from the risk.** The size box holds % of capital (the default, Trade Plan's 0.5%), ₹ at risk, or shares. In % and ₹ the shares follow the entry and stop as they move, capped by the largest position. The line under the box always shows the shares and the rupee and % risk.
- **The target is optional.** It starts off, and *+ Target* or 1.5R / 2R / 3R turns it on. A target picked in R follows the stop. Typing or dragging it makes it a plain price.
- **The stop and target boxes take more than prices.** Type `1.5%` for a distance from the entry, or `2r` in the target for R multiples of the stop.
- **Problems show under their own fields** (`problemField`). A problem with a field that is not on screen goes above the button. An empty quantity waiting for its size stays quiet until the first try. On a failed review the first field with a problem is focused, and Advanced (or the full panel) opens if that is where the problem is.
- **The keyboard comes first.** The entry box has focus when the ticket opens. Each segmented choice is one tab stop, with ← / → to move. ↑ / ↓ step a price by a tick or a size by its unit, and Shift steps ten. Enter reviews, Enter again places, Esc goes back and then closes.
- **Buy or sell shows across the panel:** a top edge in the side's colour, the side's word in quick mode, and the button's colour.
- **Paper is visible without a banner.** The Paper chip is drawn in the warning colour, the button ends in "· Paper", and the review says "Paper — no real order". Picking Dhan or Zerodha shows their fields. Their button reads "Dhan: live orders arrive in Phase E", and the reason why sits above it.
- **Drags don't reach the chart.** A drag on the header starts on the panel, whose pointer events never reach the chart. The ticket's lines on the chart are dragged as before.
- **It still loads only with the first stock chart that shows the buttons** (the `ChartTrade` chunk). The app's own JS is unchanged.

## v2: hierarchy (owner: "still too busy, too many elements competing")

v1 fixed the scrolling, but every element still had the same weight. Counted on v1's buy ticket: 4 segmented bars (broker, product, side, type), each control with a border; 4 boxed − / + steppers; coloured capital labels (STOP red, TARGET green); a boxed "rule" badge; a % note to the right of every row; a 6-cell figures grid; and a bright two-line button. That is about 30 bordered boxes in 300 px. The eye had no first place to land.

v2 keeps the behaviour (order model, keyboard flow, dragging, quick popover, lines on the chart) and redraws the layer above it in five levels:

```
┌ ⠿ MACPOWER 1,531.16                  ⤡  × ┐  1  the stock; the header washed in the side's colour, a 2 px edge of it
│ [ Buy | Sell ]        Paper ▾  MIS ▾  Limit ▾│  1  side (one two-state toggle) · secondary choices as quiet text
│                                            │
│ Limit price                       1,531.15 │  2  the three decisions: label left, a large number right,
│                               at the last price │     borderless (a hairline underline; ▴▾ on hover or focus)
│ Stop loss  rule                   1,489.00 │
│                          −2.75% · ₹42.15/sh │     one quiet line under each value, only what helps
│ Size  % ₹ Qty                         0.50 │
│                    118 shares · ₹4,974 risk │
│ Target  1.5R 2R 3R ×              1,657.60 │  3  optional; its reward next to it
│ Exits all 118 sh at target  +₹14,921 · 3.0R │
│ ▸ Advanced  validity, disclosed qty, AMO, tag │
├────────────────────────────────────────────┤  the one hairline
│ Risk ₹4,974 → Reward ₹14,921         1 : 3.0 │  4  summary: two key figures and R:R
│ Margin ₹36,135 · free ₹9,00,000 · fees ₹36  │     the rest quieter (value and the charges' parts in tips)
│ [ Buy 118 MACPOWER · ₹1,531.15 limit  PAPER ] │  5  the action
└────────────────────────────────────────────┘
```

- **Width 380 px** docked (320 px the quick popover; 448 and 340 since v5). The extra 80 px let a label and its value share a line with room between them, so nothing needs a box to separate it.
- **One accent per side.** Buy or sell tints the header (7 % wash, 2 px top edge), the picked side in the toggle and the button. Nothing else is coloured, apart from the reward (bull ink) and Paper (warning ink, as before).
- **Secondary choices are quiet.** Broker, product and type are native selects drawn as muted text with a caret: one tab stop each, keyboard and screen readers as native, the current choice's meaning in its tip. MTF shows its leverage (`MTF 4.5×`), or is disabled when the stock is not on the list.
- **Numbers carry the weight.** Values are 16 px (14 px since v5) semibold with tabular figures and Indian grouping (`1,531.15`; typing commas or ₹ still works). Labels are 13 px muted, in sentence case. The notes under the values are 11 px muted.
- **Steppers appear only when wanted:** small ▴ / ▾ beside a value on hover or focus (always shown on touch). ↑ / ↓ (Shift ×10) work as before.
- **The rule badge is now a dotted-underlined "rule" word.** Its tip is unchanged, and it is focusable.
- **The target says what it earns:** `+₹14,921 · 3.0R` beside it, the % from the entry in its tip, and `Exits all 118 sh at target`. The paper service's target sells the whole position (exit reason `target`, docs/brokers/order-fields.md), and the line says so. The summary becomes `Risk ₹4,974 → Reward ₹14,921 · 1 : 3.0`. Without a target it shows the risk's % of capital. A sell without a stop shows the order's value instead of a risk.
- **The button says the order without the broker** (`Buy 118 MACPOWER · ₹1,531.15 limit`, `goLabel`). Paper is a small outlined tag inside it. It is semibold, not bold, and a single line at 380 px.
- **Spacing is 4/8 px:** 16 px side padding, 16 px between sections, 12 px between rows. The only divider is the hairline above the summary.
- The review is unchanged in behaviour. It is drawn without its tinted box: a warning-ink heading, the order sentence, risk → reward, then Edit / Place.

The audits' ticket scenes pick Dhan through the broker select (`.ct-broker select`).

## v3: the exit (owner: manual orders sell as the owner asked, single target or scale-out)

A manual order is not managed by the rulebook (docs/trading-rulebook.md, "Manual orders"): it sells at its target,
all of it, or by an exit plan the owner picks (docs/design/exit-plans.md). The target row is now the **exit area**,
folded to one line, so the ticket stays as calm as v2:

```
│ Target  1.5R 2R 3R ×                 1,657.60 │  all at target (the default): the row as in v2,
│ ▸ Sells all 118 sh at target  +₹14,921 · 3.0R │  its note the exit's toggle
```

With a plan picked, the row becomes the plan's line and its total:

```
│ Exit             ▸ 2 targets · trail EMA−ATR │  what it folds to (the toggle)
│ TP1 39 · TP2 39 · 40 sh trail  +₹7,398 max · 1.5R │  who sells what; reward if every target is hit
```

Opened (▸ → ▾), below the row, without a box:

```
│ All at target  Rulebook  Thirds  Custom     │  the presets (GET /api/trade/exit-presets; built-in figures if absent)
│ ⅓ at 1.5R, ⅓ at 3R, the stop to breakeven…  │  the preset's own words
│        At        %   Shares   Reward        │  a plan's targets: price, R (1.5r) or a move (4%); % of the
│ TP1  1.5R    33.3      39   +₹2,467  ×      │  position; the shares the server would give it; its reward
│ TP2    3R    33.3      39   +₹4,932  ×      │
│ Rest  trail EMA−ATR 33.3  40                │  what no target takes: on the trail, or on the stop
│ + Add target                                │  up to six
│ ☑ Breakeven after TP1                       │
│ ☑ Trail  EMA − ATR ▾  1.00                  │  EMA − ATR (the rulebook's), ATR, %, ₹
│ ☐ Time exit                                 │  HH:MM, before the square-off for MIS
```

- **All at target is the target itself.** With nothing more, the order goes with `target` and no plan (byte for byte
  the server's old path); with a trail or a time exit it goes as `{ preset: "allAtTarget", … }` beside the target.
  Any other preset sends its rows as a custom plan (a preset edited becomes Custom, so the server never fills back
  what was taken out).
- **The numbers are the server's.** `lib/exit-plan` resolves the prices (R from the stop, on the tick) and splits the
  shares as the server does (whole lots, merged when too few). A moment after each change the ticket asks
  `POST /api/trade/exit-plan/check` (nothing placed) and shows its warnings under the area in warning ink, e.g. "Too
  few shares to split: target 2 merged into target 1"; a refusal shows in its plain words and stops the review there.
- **The summary counts the plan:** `Risk ₹4,974 → Reward ₹7,398 max · 1 : 1.5`, "max" meaning every target hit
  (the tip says so; the review says "if all targets hit"). The review's sentence lists each target's shares and price,
  the rest, breakeven, the trail and the time.
- **Chart lines.** Each target of the ticket's plan is a dashed line, `TP1 33% +₹2,467`, dragged like the target's to
  set its price (the plan becomes Custom). An open position with a plan shows each target's state (`TP1 33% · 400
  sold ✓`, `TP2 33% · 400 left · +₹…`) and its stop as `Trail stop` once it trails.
- Only the full ticket, for a paper buy with a stop (MIS or MTF): the quick popover, a sell and CNC keep v2.

## v4: entries (owner: Phase 2, breakouts and ladders)

The order type's select gains an **Entries** group: Breakout and Ladder, for paper buys (docs/design/entries.md).
Nothing new on the top line (`Paper ▾ MIS ▾ Breakout ▾`); the entry rows change in place: a breakout's level with
On touch / 5-min close, its buffer and (CNC/MTF) Today / Until cancelled; a ladder's From, To and Legs (Equal / More
lower) with a one-line preview. Size by risk, the checks under their fields, the review's sentence, the button, the
chart's lines (the ladder's two ends dragged) and the quick popover follow the entry.

## v5: independent ladder legs, a wider ticket, smaller type, grey fields, a body that scrolls

Owner: "make the order ticket wider… decrease the font sizes… placeholders that need input a bit greyish… the order
ticket does not support scrolling and bottom content is getting clipped." And the ladder's legs are now each their own
trade (docs/design/entries.md).

**The ladder's rows** (paper buys, MIS or MTF):

```
Start  [Gap|Range]            1,500.00     Gap   [% ₹]                         0.10
                         at the last price                          ≈ ₹1.50 between legs
Legs  ☑ Same qty                   10     Stop per leg  [% ₹ Same]           7.50
10 buys ₹1,500 → ₹1,486.50 · 0.1% apart · 500 sh · risk ₹3,750     ₹7.50 under each buy · ₹1,492.50 … ₹1,479.00
Qty per leg  [% ₹ Qty]             50     Target per leg [None % ₹ Same]     None
```

- **Gap is the default input**: a start, a gap (% of the start or ₹) and a count (2–20). **Range** (from, to, legs,
  Equal / More lower) is the small switch beside Start.
- **Same qty** on: one quantity for every leg, typed or sized by risk (% / ₹ fill it: every leg filled and stopped
  out at its own stop loses at most the risk). Off: a compact list under the size, each leg's price and shares in grey
  fields (defaulting to the one quantity), its stop and risk beside them, quieter. A price edited there sends the legs
  as listed (`levels`).
- **Stop per leg**: % below each leg's buy (default: the rulebook's closest stop, 1%), ₹ below, or one price for all.
  **Target per leg**: none (default), % above, ₹ above or one price. The exit area (Thirds, Custom, trail, breakeven)
  is not shown for a ladder; it stays for single orders and breakouts.
- The summary's risk and reward are every leg's to its own stop and target; the review says "each leg's own stop-loss
  1% under its buy · no target".
- On the chart while typing: the top leg (dragged to move the start) and the bottom one named, the legs between as
  plain dashed lines, and the top's and the bottom's stop and target.

**Width 448 px** docked and floating (was 380), 340 px the quick popover (was 320). The ladder's rows hold a label, a
three- or four-way choice and a value, and its list five columns; at 380 they pushed the value out. 448 is on the 8 px
grid and still leaves most of a 1280 px chart in view. It is never wider than the chart (`max-width: 100%`), and under
520 px of chart the narrow sheet takes over as before. A row too full for one line (the quick popover's ladder) puts
its value on the next line, still at the right.

**Type one step down**, the hierarchy kept by weight and colour: values 16 → 14 px semibold (tabular figures), labels
13 → 12 px muted, the side toggle, the summary's first line, the review's sentence and the symbol 13–15 → 12–14 px;
notes stay 11 px (the floor).

**Fields to type in are grey**: `--ct-field`, `color-mix(in oklab, var(--text) 7%, var(--surface))`, and 12 % on hover
and focus (`--ct-field-on`), where the underline thickens to 2 px of the text colour. From the theme's own colours, so it
reads in all 25 themes, light and dark. Every price, quantity, %, gap and count, the leg list's cells, the exit table's
cells, the time exit, Dhan's and Zerodha's own. Placeholders are the muted text colour (the contrast audit checks them).

**The scrolling bug.** The body was a `<fieldset>`. A fieldset's own content box never shrinks to a height it is not
given: docked (top and bottom set) it scrolled, but the quick popover and a floating ticket take their height from a
`max-height`, so their body was cut off and could not scroll at all (setting `scrollTop` left it at 0). It is a `<div>`
now (still `inert` during the review); the header and the footer are `flex: 0 0 auto`, only the body scrolls
(`overflow-y: auto`, `overscroll-behavior: contain`), and a wheel over the ticket scrolls it, never the chart (the root
stops the wheel before the chart's own listener). A ticket dragged low is clamped so its header, its footer and some of
its body stay in the window. Checked at 1024×700, 1280×720 and 1440×900 with a 20-leg ladder, Same qty off and
Advanced open: docked, floating near the bottom, quick and as the narrow sheet, each scrolls to its end with the place
button in view.

## v6: the owner's mockup (owner: "still doesn't look good… not intuitive")

The owner drew the ticket they want (a two-column panel of numbered cards). v6 redraws the ticket to it; the order
model, the checks, the review freeze, the keyboard, the lines on the chart and every server call are unchanged.

```
┌ ⠿ [M] MARINE            │ ₹440.00 [+1.36%]          ⤡ [pin] × ┐  logo tile, symbol, NSE · name; last price and the day's change
│ [■ Buy ■| Sell ]          [▤ Paper ▾] [⬡ MIS ▾] [ǂ Ladder ▾] │  side: a big filled switch; broker, product, type as pills
│ ┌ 1 Entry price   Where to start ┐ ┌ ǂ Ladder preview        ⤢ ┐ │
│ │ Start [Gap|Range]   [₹ 440.00] │ │ 10 orders · 0.2% gap       │ │
│ └────────────────────────────────┘ │ # Buy price Qty Stop Target │ │  each leg its own row: its own stop and
│ ┌ 2 Ladder                       ┐ │ 1 440.00   114 431.20 462.00│ │  target; Qty typed here (and only here)
│ │ Gap between legs [%|₹] [0.20%]│ │ …                           │ │  when Same quantity is off
│ │ Number of legs   [− 10 +]     │ └─────────────────────────────┘ │
│ │ ☑ Same quantity per leg ⓘ     │ ┌ Trade summary ──────────────┐ │
│ └────────────────────────────────┘ │ Total quantity        1,140 │ │
│ ┌ 3 Bracket (per leg)           ┐ │ Max risk (1.00%)     ₹9,964 │ │
│ │ [⊖ Stop-loss][2.00 %▾] 2% under each buy │ Potential reward ₹24,880 │ │
│ │ [◎ Target  ][5.00 %▾] 5% over each buy  │ Risk : Reward   [1 : 2.5] │ │
│ └────────────────────────────────┘ │ Est. margin ⓘ · charges ⓘ  │ │
│ ┌ 4 Quantity                     ┐ └─────────────────────────────┘ │
│ │ Size by ⓘ [Risk %|Risk ₹|Shares]│                                 │
│ │ Qty per leg [− 114 +]  · Total quantity 114 × 10 = 1,140 shares │
│ ⚙ Advanced                       Validity, disclosed qty, AMO, tag ▾│
│ ┌ Order preview (paper)                         Intraday · Today ┐ │  the order in words; Risk, Reward, R:R.
│ │ Buy 1,140 MARINE in 10 independent limit buys …               │ │  In the review it is the review
│ │ (shield) Risk ₹9,964 (1.00%) │ (◎) Reward ₹24,880 │ (bars) 1 : 2.5 │ │
├────────────────────────────────────────────────────────────────┤
│ ↺ Reset                      [✎ Edit Esc] [▶ Place paper buy Enter] │  edit: Reset and the button that says the order
└────────────────────────────────────────────────────────────────┘
```

- **Cards, numbered by the CSS** (a counter, so a ticket without a ladder or a bracket counts 1, 2, 3): **Entry price**
  (a single order's price fields, a ladder's Start with Gap | Range or its From and To), **Breakout** in its place for a
  breakout (level, On touch / 5-min close, buffer, how long it waits), **Ladder (entries)** (the gap with its % / ₹ and
  "≈ ₹0.88 between legs", the number of legs with − / +, Same quantity per leg; for Range the split), **Bracket**
  (the stop-loss and the target as a red and a green tinted name joined to their box, what they mean beside them; a
  ladder's say "2% under each buy", one unit select inside the box: %, ₹ or one price; a single order's keep the rule
  word, 1.5R / 2R / 3R and ×; the exit plan's presets open under it), **Quantity**. The number turns the side's colour
  while you are in its card.
- **The owner's two confusions.** The size's unit was "Qty / % / ₹", read as "a quantity per leg" overriding Same qty.
  It is now **Size by: Risk % | Risk ₹ | Shares**, with an ⓘ that says what it is (how the shares are worked out, not
  per-leg quantities). Per-leg quantities are typed **only in the Ladder preview's table, and only when Same quantity
  is off** (the separate leg list is gone). And each leg's stop and target are its own: the bracket's helper says
  "under each buy", its tip and the preview's **Stop** and **Target** columns show every leg's (the chart draws the
  top and the bottom leg's, as before). With Same qty off the table's price and Qty are grey fields and the Target
  column gives its room to them (each leg's target is in its stop's tip).
- **The right column**: the Ladder preview (the first leg highlighted; over ten legs, ⤢ shows them all), or for a
  single order or a breakout a **Position preview** (entry, stop and target or each TP of a plan, with their rupees);
  then the **Trade summary** (total quantity, max risk with its %, potential or max reward, R:R as a green pill, margin
  and charges with their parts in the ⓘ tips). A sell shows the order's value for the risk.
- **Full width under them**: Advanced as one row with its gear and what is set in it; the **Order preview (paper)**, a
  card in the side's colour with the product and validity, the order's sentence (the first clause strong, the rest
  muted) and Risk / Reward / R:R.
- **The review** happens in that card: its title becomes "Review · paper, no real order" (warning ink), it shows the
  frozen sentence, margin and charges and the send error, and it is scrolled into view; the footer shows Edit (Esc) and
  Place paper buy (Enter). The fields above it (the bar, the cards, Advanced) are `inert` during the review; the body
  itself is not, so the wheel still scrolls it to the review.
- **Reset** (footer, left) puts the ticket back as it opened for this side and entry: the type, the entry's defaults,
  all at target, the size by risk and Advanced closed. It keeps the broker.
- **The pin** floats a docked ticket a little in from where it is (then drag the header), and docks a floating one.
  The ⤡ / ⤢ quick switch, the ⠿ handle, double-click to dock and the keyboard moves are as before.
- **Width 760 px**, docked or floating, and never wider than the chart left of its price axis (`max-width`). Two columns
  (58 / 42) when the ticket is at least 640 px wide (a container query on the ticket), else one, the right-hand cards
  under the left ones. Under 520 px of chart the narrow sheet as before. The quick popover is 360 px, one column, the
  same cards tighter (no logo, no helpers, no target, no Advanced; the order preview only in the review).
- **Type**: 13 px body, 12 px helpers and notes, 14 px values (semibold, tabular), 15 px card titles, 18 px symbol,
  20 px last price, in the app's own font (`--font`; the mockup's sans is a drawing).
- **Colour only from the theme**: cards `color-mix(--text 2.5%, --surface)` with a `--text 12%` line, fields
  `--ct-field` as in v5, the active segment and the side's wash from `--ct-side`, the paper pill in `--warn`, stop and
  target tints from `--bear` and `--bull`. Checked in all 25 themes by the contrast audit.
- **Icons** are the ticket's own small line icons (inline SVG paths in ChartTrade, loaded with it), not the app's set.

## The review is frozen (the manual-order audit)

What Place sends is exactly what the review showed. On *Review* the ticket builds the order's body once (the order, a
breakout's or ladder's `entry`, the exit plan) and keeps it with the review's sentence; Place sends that body. While the
review is up, nothing that follows the price runs: the rulebook stop following the entry, the R target following the
stop, the size by risk and a gap ladder's total all wait (each effect returns while `stage() === 'review'`), and the
fields are `inert` (v6: the bar, the cards and Advanced; the body still scrolls to the review).

- **The market moved.** Place checks the frozen order against the market now (the same checks as the ticket). If it no
  longer holds, say its stop is now at or over the last price, it goes back to edit with "The market moved since the
  review: … Check the ticket and review it again." and nothing is sent.
- **A stop the fill would hit is caught before Review**, as the server refuses it: a limit at or over the market (or a
  market buy) needs its stop-loss under the last price; a breakout's stop goes under its level; a ladder's leg at or
  over the last price needs its own stop under it (`orderProblems`, `entryProblem`, `marketableProblem`). An MTF time
  exit at or after 15:30 is refused under the exit area.
- **One tag per order content** (`reviewTag`). The ticket's tag is kept for the same order reviewed again (a double
  click or a retry after a failed send places it once); any change to the order (qty, price, stop, legs, plan) gets a
  fresh tag, so the server never answers an edited order with the earlier one. If the server still answers
  `repeat: true` (the tag was used today), the toast says "Already placed: the earlier paper … was returned" with the
  earlier order's words, and nothing new was placed; it never describes the edited order as placed.
- A partial ladder (a leg refused after one filled, docs/design/entries.md) toasts "partly placed" with the warning.

## Audits

v6: the contrast audit's gap-ladder scene picks each leg's target through its unit select (`.ct-modes select`) and
sizes by Shares (`.ct-size`); it adds the ladder reviewed (the order preview as the review). The responsive audit adds
the ladder reviewed and the ticket in a chart beside a watchlist (one column), both checked to scroll to their end.

`web/scripts/responsive-audit.mjs` and `contrast-audit.mjs` have these chart-ticket scenes: the full ticket, its lines, the review, the right-click menu's sell, the quick popover, Advanced open with Dhan, a moved (floating) ticket, the exit area open on Thirds (and, in the contrast audit, a custom plan with a time exit), and, in the contrast audit, the sell ticket with Dhan's fields. v5 adds a 20-leg gap ladder with Same qty off (docked and quick; the responsive audit checks that its body scrolls to its end with the header and the button in the window), a ladder on Range weighted lower, and, in the contrast audit, the gap ladder's leg list with a target per leg.

## v7: flat order types, legs, the size cap shown, a tighter ticket

Owner: "Ladder and breakout are types of orders for us, not entries… rename Rung… why does raising the Risk % after
0.50% not increase the quantity?… some of the fonts are really too big and there's a lot of space between sections."

- **One flat list of order types**: Market, Limit, Stop, Stop-limit, Breakout, Ladder, no group header (Breakout and
  Ladder only where they work today: paper buys). The ladder's card is **Ladder**, not "Ladder (entries)".
- **Rung is now Leg** wherever it is read: the ticket (Number of legs, Gap between legs, Same quantity per leg, Bracket
  (per leg), Qty per leg), the preview table, the tips, the order sentence and the button (`10-leg ladder`), the chart's
  lines (`Ladder · L1 · buy 114`, `L10 stop`, `Leg 3/5 ✓`, `L2 ✓ 10`), the checks, and the server's messages (e.g.
  "Leg 3's stop (195.00) must be below its buy"). Code names, JSON fields (`rungs`, `rungStop`, `rung`), position ids
  (`{ladderId}-r{n}`) and the book's format are unchanged.
- **The size cap is shown.** Sized by risk, the shares stop at Trade Plan's *Largest position* (`maxNotionalPct`, % of
  capital, 50 by default; the server holds every order to it). When it bites, the Quantity card says so in warning ink:
  "Capped at 50% of capital (₹5,00,000): Largest position, in Trade Plan settings. Risk now ₹13,952 (1.40%), not the
  2.00% asked." The summary's Max risk and the preview's Risk are the risk of the shares actually sent (its tip notes
  the cap). The cap is kept, as the owner chose.
- **Tighter, about a third less height.** Width 760 → 664 px (two columns, 56 / 44, from 600 px of ticket; the quick
  popover 360 → 320 px). Card padding 12/14 → 7/10 px, the gaps between cards, rows and sections 12 → 8 px, rows 36 →
  30 px high (boxes, chips, the value stepper), segments 24 px, the side switch and the pills 30 px, the header 60 → 44 px,
  the footer's buttons 46 → 36 px, the ladder table's rows 28 → 22 px, the summary's 34 → 26 px. Type: symbol 14 px,
  last price 17 px, card titles 13 px, body 12 px, helpers 11 px, in the app's font.
- **Less dead space.** Advanced closes the right-hand column, under the trade summary (one column: after it), so the
  two columns end about level and the order preview runs full width under them. The bracket's stop and target are a
  chip and a full-width box, with what they mean on the line under them (they used to squeeze into a third column and
  wrap to three or four lines). A card with a sub-title puts it beside the title when there is room.

## v8: sliders (owner: "use sliders and stuff instead of manually inserting values")

Code: `web/src/trade/Slider.tsx` (the slider and the ladder's split bar), the maths in `web/src/lib/ticket-sliders.ts`
(tested in `ticket-sliders.test.ts`), a ladder's split in `web/src/lib/ladder.ts` (`tilt`). Two layouts were mocked:
sliders inside v7's cards, and **one plan card**, chosen: it reads as one plan with the shares directly under what
sets them, its tracks are aligned and longer (finer drag), and it is shorter.

```
┌ MACPOWER ₹1,510.05                                   ⤡ 📌 × ┐
│ [Buy|Sell]                         Paper ▾  MIS ▾  Limit ▾  │
│ ┌ the plan ───────────────────────────────────────────────┐ │
│ │ Limit price   ───────────○──────────────      [₹1,510.05]│ │  ±5 % around the last price, on the tick
│ │               −2% −1% LTP +1% +2%                        │ │
│ │ Risk          ────○──────────────────────      [ 0.50 %] │ │  0.10–2 %, ticks 0.25 0.5 1 1.5 2
│ │               ₹5,000 of ₹10,00,000   lost if the stop is hit
│ │ Stop-loss     ▒▒▒▒▒──○───────────────────      [ 1.30 ×] │ │  % / ₹ / × move; ▒ = inside one normal move
│ │ [% ₹ ×move]   at ₹1,467.90 · −2.79% · rule   1.3×: reasonable
│ │ Target ×      ──────────○────────────────      [  2.0 R] │ │  0.5–5R, ticks 1R 2R 3R
│ │               at ₹1,594.35 · +5.58%                +₹9,947│ │
│ │ Quantity      118 shares  ≈ ₹1,78,186 · set by …  [− 118 +]│ │  derived; − / + nudges (then "risk now")
│ └─────────────────────────────────────────────────────────┘ │
│ VolHint · exit plan · a breakout's or ladder's own cards │ Position preview · Trade summary · Advanced
│ Order preview / review                                       │
│ ↺ Reset   [▶ Buy 118 MACPOWER · ₹1,510.05 limit  PAPER Enter]│
```

- **One card, top to bottom: entry → risk → stop → target → quantity.** With room (the 664 px dock) one aligned grid:
  label | track | number box, the readout under the track; under 600 px each row stacks.
- **Every slider keeps a number box** for exact typing, in the slider's own unit (v8.1, after review: nothing typed
  is guessed into a bigger size or a far-off stop). Marks mean what they say: `2%`, `1.5×`, `2R`, `₹1462` (a price in
  the stop and target boxes, rupees in the risk box). A plain figure is read in the box's unit, or as a price only
  when the unit cannot hold it: a stop at most 30 % from the entry either way (1462 in the % box of a ₹1,500 buy is
  ₹1,462; 6 is 6 %, never a ₹6 stop), a target at most 20R. When both readings could be (18 in the % box of a ₹20
  stock) the box asks which. **The risk box:** a plain figure is always a percent; rupees only with ₹ or Rs; outside
  the slider's range (0.10 % to the account's top) it is refused, not clamped (5000 says "over the 2 % most … for
  rupees, type ₹5,000"). A refused figure changes nothing, its words show under the box until the next figure or the
  slider moves, and Enter on it stays in the ticket instead of reviewing. A price slider stretches to a limit already
  set outside its ±5 %, so a key steps from that price.
- **Keys:** arrows a step, Shift five, PageUp/PageDown ten, Home/End the ends (`sliderKey`); Enter still reviews.
  `aria-valuetext` says the value in words ("Risk 0.5 percent, ₹5,000"; "Stop 1.5 times a normal day's move, at
  ₹1,461.55"). On a coarse pointer the track and thumb grow.
- **Stop:** the unit (%, ₹ a share, × normal move from the volatility forecast) is kept per browser; the part of the
  track inside one normal move is shaded in every unit; the VolHint verdict moved onto the slider's readout (VolHint
  keeps the normal move, Suggest stop, which moves the slider, and How this works). The rulebook's stop still follows
  the entry until the stop is moved; the chart's stop line and the slider are the same value.
- **Risk:** starts at the account's risk setting; the range grows to it if it is above 2 %. The v7 cap note shows under
  the quantity when the largest-position cap binds. The Size by Shares / Risk % / Risk ₹ switch is gone: the shares
  follow the risk unless nudged with − / +, which shows "Risk now ₹X (0.43%) · Size by risk again".
- **Market regime:** with "Scale risk by market regime" on (the owner's trade setting `regimeScale`, on the server)
  and the server's regime in force under ×1 (`/api/regime`'s `sizing`), the risk readout says
  "0.5% × 0.6 regime = 0.3% · ₹3,000" with "Why smaller?". The risk's shares are scaled first and the largest-position
  cap binds after (lib/regime-qty `riskShares`), the server's own sum (crates/engine `size`, `regime_qty`, tested on
  the same vectors, crates/engine/src/regime-vectors.json), so a ticket here sizes as Auto mode's entries and the Trade
  Plan's tickets do. A single buy so sized is sent with `regimeSized`, and the server keeps the regime with the
  position. A ladder's risk budget is scaled.
- **Ladder split:** a Split slider (more at the top · even · more at the bottom) with a stacked bar of each leg's share
  (whole percents summing to 100, at least a lot a leg). Even is v7's equal split; off even the ticket sends each
  leg's shares (`qtys`), for a gap ladder and for a range (which the server takes with its ends). Sized by risk, the
  average a leg is checked down until the split's every-leg-stopped loss fits. It replaces the range's Equal / More
  lower switch.
- Unchanged: the review step and frozen order, one tag per order content, the double-click guard, the 30 s
  no-answer rule, exit plans, a ladder's per-leg stop and target, the quick popover (its target still hidden).

Checks: `scripts/trade-flows.mjs --only "ticket sliders"`; the contrast and responsive audits' `chart-ticket-sliders`.
