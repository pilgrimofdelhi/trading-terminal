# One order ticket, every broker

The chart's order ticket (web `trade/ChartTrade.tsx`, `lib/order-model.ts`, `lib/ticket-flow.ts`) fills in one **broker-agnostic order**; each broker is a pure mapping from it. Today only the **Paper** broker (Trade Plan's paper trading service, `/api/trade/orders`, docs/phase-c/design.md) takes orders. Dhan and Zerodha are shown in the ticket's broker switch but disabled: *Live orders arrive with the cloud server (Phase E)*, since Dhan's order APIs need a whitelisted static IP (dhan-api.md §7.1). No code path sends a real order; enabling a broker is writing its adapter's `Orders` (crates/brokers `traits.rs`) with the payloads below.

Code: Rust `crates/brokers/src/order_model.rs` (`TicketOrder`, `caps`, `problems`, `to_dhan`, `to_kite`, golden-JSON tests); TypeScript `web/src/lib/order-model.ts` (the same model, the ticket's checks, `toPaper`, the chart-line helpers; tests in `order-model.test.ts`).

## Using it

1. Open an NSE stock's chart (`RELIANCE`, not an index, BSE, a future or crypto — there the buttons hide). **SELL** and **BUY** sit at the top left under the symbol, with the bid and ask (and the spread) where the server streams NSE's book, else the last price. Chart settings → Status line → *Show buy/sell buttons* turns them off for that chart; under 300 px of plot, and on a phone, they hide.
2. Click one: the **quick order** popover opens under the buttons (type, entry, stop, size by risk, place); its ⤢ opens the full ticket, which the buttons then open from then on. **Shift+B** / **Shift+S** on the chart in use, or a right-click on the chart (*Buy limit at …*, *Sell limit at …*, *Buy stop at …*, the price under the pointer), open the full ticket, docked over the chart's right side; drag its header to move it anywhere (double-click it, or ⇲, to dock it back).
3. The ticket (docs/design/order-ticket.md), one screen in the order a trader decides: broker (Paper places; Dhan and Zerodha can be picked to see their own fields, placing disabled until Phase E) and product (MIS / CNC / MTF with its leverage) as quiet selects beside the Buy / Sell toggle; Market / Limit / Stop / Stop-limit; the entry with − / + a tick (↑ / ↓, Shift ×10); the **rulebook's stop** (the farthest of today's low, 1% and 0.5×ATR, marked *rule*; a price or `1.5%` typed); the **size by risk** in % of capital, ₹ or shares, the shares following the stop; an optional target at 1.5R / 2R / 3R (or a price, `3%`, `2r`), its reward beside it (it exits the whole position); *Advanced*: Day / IOC, disclosed qty, AMO, the tag, the broker's own fields. Risk, R:R, margin, value, the paper account's available money and the charges estimate sit over the button, which says the whole order (`Buy 120 RELIANCE · ₹1,283.70 limit`, tagged PAPER).
4. While it is open its **entry, stop-loss and target are dashed lines on the chart**: drag one and its field follows (the entry carries the bracket with it); type a price and the line moves.
5. **Buy/Sell** (or Enter) shows the review in the ticket — *Paper — no real order* — and **Place** (or Enter again) places it; Esc goes back. A buy with a stop-loss is a managed Trade Plan position (its stop at the paper broker, the target held by the service).
6. Afterwards the stock's charts show each working paper order (side, qty, type; drag to move it, its × to cancel), a managed entry's stop and target, and each open position at its average with its P&L, its stop and its target (drag to move them; stops move up only, as the rules say).

## Sources and how sure

| Broker | Source | Status |
|---|---|---|
| Dhan v2 | docs/brokers/dhan-api.md §7 (Dhan's docs export + DhanHQ-py 2.3.0) | **Docs-verified** field names and enums; never called (no static IP yet). |
| Zerodha Kite Connect v3 | `kite.trade/docs` is blocked from this build machine. Read instead: Zerodha's official Python client, pykiteconnect `kiteconnect/connect.py` at commit `2f67c46` (github.com/zerodha/pykiteconnect) | **SDK-verified**: routes, parameter names, `variety`, `order_type`, `product` (MIS/CNC/NRML/CO), `validity` (DAY/IOC/TTL), `market_protection`, GTT payload shape, form-encoded bodies. **From memory, verify** before Phase E: the `MTF` product value, `tag` ≤ 20 alphanumeric, disclosed ≥ 10 %, iceberg 2–50 legs, `validity_ttl` in minutes, GTTs not taking `MIS`, IOC not on SL/SL-M. |

## The common order

| Field (TS / JSON) | Meaning | Values |
|---|---|---|
| `broker` | where it goes | `paper` (active), `dhan`, `zerodha` (disabled) |
| `instrument` | `{market, exchange, symbol, securityId?, tick, lot}`; `market` is Stonky's id (`index:RELIANCE_NS`) | NSE/BSE cash equity |
| `side` | | `buy`, `sell` |
| `qty` | shares (a multiple of `lot`; 1 for equity) | ≥ 1 |
| `product` | what the position is | `intraday`, `delivery`, `mtf` |
| `type` | how it is priced | `market`, `limit`, `stop` (stop-market), `stopLimit` |
| `price` | limit price | `limit`, `stopLimit` |
| `trigger` | trigger price | `stop`, `stopLimit` |
| `validity` | | `day`, `ioc` |
| `disclosedQty` | iceberg-style display | optional |
| `amo` | after-market order | bool |
| `tag` | the caller's idempotency key (one per ticket open) | `[A-Za-z0-9_-]` |
| `bracket` | `{stopLoss?, target?}` for the position the order opens | prices |
| `extras.dhan` | `{amoTime?, trailingJump?}` | Dhan only |
| `extras.kite` | `{icebergLegs?, validityTtl?, marketProtection?}` | Kite only |

## Mapping

| Common | Paper `/api/trade/orders` | Dhan `POST /v2/orders` | Kite `POST /orders/{variety}` |
|---|---|---|---|
| instrument | `market` | `exchangeSegment` `NSE_EQ`/`BSE_EQ` + `securityId` | `exchange` `NSE`/`BSE` + `tradingsymbol` |
| side | `side` `buy`/`sell` | `transactionType` `BUY`/`SELL` | `transaction_type` `BUY`/`SELL` |
| qty | `qty` | `quantity` | `quantity` |
| product intraday | `intraday` | `INTRADAY` | `MIS` |
| product delivery | `cnc` | `CNC` | `CNC` |
| product mtf | `mtf` | `MTF` | `MTF` *(memory)* |
| type market | `market` | `MARKET` | `MARKET` (+ `market_protection=-1`) |
| type limit | `limit` | `LIMIT` | `LIMIT` |
| type stop | `slm` | `STOP_LOSS_MARKET` | `SL-M` (+ `market_protection`) |
| type stopLimit | `sl` | `STOP_LOSS` | `SL` |
| price / trigger | `price` / `trigger` | `price` / `triggerPrice` (0 when unused) | `price` / `trigger_price` (left out when unused) |
| validity | `validity` `day`/`ioc` | `validity` `DAY`/`IOC` | `validity` `DAY`/`IOC` (`TTL` + `validity_ttl` from extras) |
| disclosedQty | checked ≤ qty, unused | `disclosedQuantity` (≥ 30 %) | `disclosed_quantity` (≥ 10 %, memory) |
| amo | refused (400) | `afterMarketOrder` + `amoTime` (`PRE_OPEN`/`OPEN`/`OPEN_30`/`OPEN_60`, default `OPEN`) | variety `amo` |
| tag | `tag` (≤ 40; same tag same day = same order) | `correlationId` (≤ 30, `[a-zA-Z0-9 _-]`) | `tag` (≤ 20, memory) |
| bracket stopLoss | `stop` (required on an intraday/MTF buy: a managed position with its stop at the paper broker) | super order `stopLossPrice` on a market/limit entry with both legs; else a `STOP_LOSS_MARKET` exit placed after the fill | after the fill: GTT (delivery/MTF) or an `SL-M` exit (intraday) |
| bracket target | `target` (the service sells the whole position at it) | super order `targetPrice`; else a `LIMIT` exit after the fill | GTT two-leg (OCO) with the stop, or a `LIMIT` exit (intraday) |
| extras | — | `trailingJump` (super order) | `iceberg_legs` → variety `iceberg`, `iceberg_quantity` = ⌈qty / legs⌉ |

Golden payloads for each case are the tests in `order_model.rs` (`dhan_*_golden`, `kite_*_golden`).

## Broker-only fields in the ticket

The ticket's **Broker** switch shows a short "extras" row for the broker picked: Dhan — AMO time, trailing jump (super orders); Zerodha — iceberg legs, TTL minutes, market protection. They are kept in `extras` and ignored by the others. With Paper picked, there are none.

## Checks before sending (`problems` / `orderProblems`)

Per the broker's capabilities (`caps`):

- quantity ≥ 1 and a multiple of the lot;
- price and trigger on the tick (the instrument's, 0.05 by default), and inside today's circuit (`/api/circuit`: Dhan's limits, else NSE's band on the last close);
- a buy stop triggers above the last price, a sell stop below; a buy stop-limit's price at or above its trigger, a sell's at or below;
- MTF only on the MTF list (`/api/mtf`), shown with its leverage;
- IOC only on market and limit orders;
- disclosed quantity ≤ quantity and ≥ the broker's minimum (Dhan 30 %, Kite 10 %);
- AMO only outside market hours, and not on Paper;
- the tag's length and characters;
- a bracket on the right sides of the entry (a buy's stop below, target above);
- Paper's rules (Phase C): an intraday or MTF buy needs a stop-loss; a sell closes what is held (long-only, no bracket); a delivery buy is unmanaged (no stop-loss or target). The server checks again and answers 409 with its reason (risk per trade, open risk, daily loss, notional cap, kill switch, the window).

## What placing does on Paper

The ticket sends `toPaper(order)` to `POST /api/trade/orders`. A bracketed buy becomes a managed position (Trade Plan's): its stop is a paper stop order from the fill; its target is held by the service and sells the whole position when reached (exit reason `target`). Working orders (`GET /api/trade/orders`) and open positions (`GET /api/trade/positions`) are drawn on the stock's charts; dragging an order line modifies it (`/orders/{id}/modify`), its × cancels it (`/orders/{id}/cancel`), dragging a position's stop or target line moves them (`/positions/{id}/stop`, `/positions/{id}/target`).
