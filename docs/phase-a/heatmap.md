# NSE order book heatmap (Dhan depth)

The crypto heatmap (bins/server `heatmap.rs`, `crates/heatmap-wasm`, web `components/Heatmap.tsx`, `engine/heat-worker.ts`) drawn on NSE stock charts from Dhan's full market depth. Same renderer, same controls, same column format; only where the columns come from is new.

## How to use it
1. Sign in as the server's owner (local mode's account, or the account `TRADOOR_OWNER` names). Dhan must be set up with a valid token (Settings → Broker (Dhan)).
2. Open a chart of an NSE stock (for example `RELIANCE`) and press **Heatmap** in the chart's toolbar (the flame). Everything under the toolbar's settings (colormap, range, sides, lens, extend…) works as on a coin. The Aggregate tab is hidden: no other exchange to sum.
3. In market hours a column arrives every 3 s. The chart opened last gets 200 levels a side, the others 20.
4. For the Trade Plan's stocks, and for any stock whose heatmap was opened today (to the close, even after the chart is shut), the book is recorded. Opening the heatmap later, after the close or on another day, shows what was recorded. Scroll back to see earlier columns.
5. To set our book beside the broker's depth window: hover the book now at the chart's right edge (or Heatmap settings → **Book ladder**, or **Book** in the quick toolbar). It shows the best ten bids and asks with their shares, the spread, and each side's total three ways: **NSE total** (every order resting, however far from the price: the "Total" under Dhan's 5-level window), the levels the server holds (20 or 200 a side, to the farthest price shown), and **Drawn** (within the heatmap's rows: what the curves sum). The ends of the book now carry the first and the last: `Asks 6,352 · 818 drawn` over it, `Bids 4,221 · 2,989 drawn` under it.
6. Settings → Broker (Dhan) → **Order book recordings**: disk used, days kept (7, 14, 30, 60 or 90; default 30), **Delete recordings now**.

If no column comes, the chart says why: not signed in, not the owner, or the broker has no depth for that market. Outside market hours nothing streams, and only recorded columns show. On an index (NIFTY 50…) the heatmap only says "Indices have no order book. Open NIFTY futures for depth.": nothing trades on an index.

## Pieces
| Piece | File |
|---|---|
| Packet decoders, subscribe messages, connections | `crates/brokers/src/dhan/depth.rs` (`DepthFeed`), held by `Dhan` (`dhan.depth()`, `dhan.depth_events()`) |
| Book, columns, recorder, endpoints | `bins/server/src/depth.rs` (`DepthBook`) |
| Live topic | `bins/server/src/live_ws.rs`: `d:{SYM}` on `/api/live/ws` (docs/phase-a/live-wire.md) |
| Ladder | `GET /api/depth/book?market=`: the book the newest column was taken from (`Ladder`), and NSE's totals from the main feed's quote (`LiveHub::book_totals`), the owner's alone; asked only while the ladder shows |
| History | `GET /api/depth/history?market=&from=&to=&every=`: deflated heat columns, step in `x-heat-step` (the same contract as `/api/heatmap`) |
| Settings | `GET/PUT/DELETE /api/depth/recordings` |
| Web | `web/src/lib/nse-depth.ts` (socket, frame decoding), `components/Heatmap.tsx` (NSE path in `record`), `engine/heat-worker.ts` (history from `/api/depth/history`), `components/DepthRecordings.tsx` |

## Decisions
**Server-side sampling.** Coins are sampled in the browser from the exchange's book. Dhan's book must not reach anyone but the owner, and it reaches the server anyway, so the server sums it into the heatmap's 256-row columns every 3 s (the crypto cadence) and sends only the column. A column is ~0.3 to 1.5 KB of JSON every 3 s instead of 200 levels a side many times a second. The browser posts it to the heatmap worker as a `col` message, exactly as it does for a coin's sample, so the wasm renderer, lens, levels and IndexedDB keeping are reused unchanged.

**Transport.** A `d:{SYM}` topic on the existing `/api/live/ws` (same sign-in, limits, ping and 60 s silence rule) rather than a new socket endpoint. The heatmap chunk opens its own connection to it (one for all charts), so the engine worker and the app bundle are untouched. `d:` topics are refused to anyone but the owner; the owner check is the same as the token endpoint's (`Brokers::caller`), with local mode's account read once when the socket opens.

**Row height (step).** The crypto heatmap uses ~0.04% of the price. On an NSE stock that is 2 to 5 ticks, and a 20-level book would light only a handful of rows. NSE uses a round step near **1 basis point**, never finer than the tick and a whole number of ticks (RELIANCE ₹1,284 with tick ₹0.10 → ₹0.20 rows; 256 rows ≈ ±2%). It is chosen once per stock and carried from day to day in the day files while it stays within ×2 of a fresh one, so recorded days line up with each other and with the live column (the wasm drops columns of another step).

**Columns under their bars.** The heatmap places a column by its time. A coin's bars follow each other every bar's length, so time alone told where a column goes; a stock's chart has no bars for its nights, weekends and holidays, and by time alone each day's columns were squeezed into a sliver and today's pushed right of the newest bar (the first live report). The engine now sends, with each view, the newest bar's index and where the bars in view start a run of time (`time_runs` in crates/render, `[newest, bar, open time, …]`); the heatmap's wasm maps a time to its bar within its run, gives the hours between runs no width, and never stretches one copy of the picture across them (`View::with_runs`, `cut_after`). A coin's chart is one run: the same as before.

**Column width on a stock's chart.** A tape holds 3,600 columns of clock time. At a coin's width (a twentieth of a bar) a 5-minute chart would hold 15 hours, today alone; an NSE stock trades 6¼ hours in 24, so its columns are a fifth of a bar (5m → 1 min, 60 hours: the session before too; 15m → 5 min; 1h → 15 min, five weeks).

**A book drawn bids under asks.** Each side of a book is the newest packet of that side. In continuous trading, where one side is older, its levels the newer side has crossed are dropped (the price went through them); sides that come with every bid over every ask are read the other way round, with a warning in the log once per market (it would mean 41/51 are the other way round from the docs). In the pre-open and closing auctions a crossed book is real, and kept as sent.

**Which way up, and why one side can look the heavier.** Checked against the owner's MACPOWER report (2026-12-15: Dhan's window had sellers at 60%, our book now's lower half was the longer). Nothing is upside down: 41 is bids in the docs and in Dhan's SDK (`fulldepth.py`), every level is placed by its own price (rows `floor(price / step)` up from `base`), the rows are centred on the mid (`base` = the mid's row − 128, ±128 rows: ₹2,459 at ₹0.30 rows is ±₹38), asks are drawn over the price and bids under it, and each curve sums its side out from the price (tests: `depth::tests::macpowers_book_is_drawn_the_right_way_up_and_centred`, heatmap-wasm `the_book_now_stands_asks_over_bids_and_sums_each_side`). The broker's totals are every order resting, however far away; the curves are the orders within the rows. Sellers resting past +1.5% make NSE's sell total the larger while the bids within the rows outweigh the asks, and the lower curve is the longer: both are true. Hence the totals written at the curves' ends and the ladder. The empty band at the price is the spread (₹4.10 on MACPOWER: 13 rows). Two presentation fixes came with it: the book's colours were the candles' the wrong way round (bids in the falling candles' colour), now bids take the rising candles' and asks the falling ones'; and in an auction (the pre-open, the close) a book that crosses is kept as sent, where it used to be read as sides labelled the wrong way round.

**Which book.** Each market keeps both books; a column is taken from the 200-level book while it was updated in the last 60 s, else from the 20-level book while it was updated in the last 10 minutes.

**Connections.** Dhan allows 5 WebSocket connections per user (docs §5.1; whether the depth sockets count against the same 5 is not documented, so we assume they do). The server uses at most 4: the main feed, up to two 20-level connections (50 instruments each: charts open first, then the Trade Plan's markets, then positions), and one 200-level connection. An instrument stays on the 20-level connection it was given while it is wanted, so a change to the shortlist unsubscribes and subscribes only the difference.

**200-level switching.** One instrument per connection. Another market closes the connection (`{"RequestCode":12}`) and opens a new one, instead of unsubscribe/subscribe on the same socket: whether Dhan accepts code 25 on the 200-level socket is undocumented. The 200 levels go to the market whose heatmap was opened last; when every chart is closed the last one keeps them for 5 minutes (`KEEP_MS`), then the connection is let go.

**Shortlist.** `LiveHub::trade_markets()`, a new read-only accessor of what the trade service already hands the hub (`set_trade_markets`: the plan's items, then open paper positions). Nothing under `bins/server/src/trade` was changed.

**Recorded to the close.** A market whose heatmap was opened today stays on a 20-level connection (after the charts open now and the shortlist) until the day ends, so its book is recorded for the rest of the session and opening it again shows the day.

**Hours.** Feeds connect and columns are recorded only within `live::feed_hours` (09:00 IST pre-open to 5 minutes after the close, NSE calendar incl. special sessions). The pre-open auction's book is recorded as it comes; a crossed book still makes a column.

**Recording format.** `{data}/depth/{SYMBOL}/{YYYYMMDD}.heat` (IST date): `TDH1`, the step (f64 LE), then blocks of `u32` LE length + the columns packed as heatmap.rs packs them (`tradoor_codec::heat::encode`, deflated). Columns are appended every 5 minutes (and at the end of hours and at shutdown); a crash loses at most 5 minutes, and a torn last block is ignored on reading. Files rather than the crypto heatmap's Postgres table: the owner asked for files with a per-day retention and a disk figure, and Dhan data then never mixes with the public crypto tables.

**Retention.** `{data}/depth/settings.json` `{"retentionDays":30}` (1 to 365). Day files dated before today − retention are deleted every hour (so within an hour of midnight), and at once when the setting is lowered.

**Privacy.** Nothing is under a public path: `/data` serves venue folders only (`api::public_data_path`; `depth/…` is a 404, tested). Every endpoint and the topic check `Caller::Owner`. History responses are `Cache-Control: private, no-store`. The token is URL-encoded into the socket URL and never logged; errors are described without the URL (tested).

## Storage estimate
Measured with a simulated day (`depth::tests::a_day_of_columns_takes_well_under_a_megabyte`: 7,900 columns, 09:00–15:35, 40% of levels changing every 3 s, a pessimistic churn):
- 20 levels: **~170 KB a stock a day**. 50 stocks × ~21 trading days in 30 calendar days ≈ **180 MB** at the default retention.
- 200 levels (a chart's heatmap open all day): **~1.35 MB a day** for that stock.

Real books change less of their depth every 3 s than the simulation; expect less. Settings shows the real figure.

## Verified vs needs market hours
Verified here, with tests: decoders on hand-built byte fixtures (stacked packets, truncation, 200-level rows field and length-field fallback, both disconnect layouts, fuzzed nonsense); subscribe JSON; connection manager against a mock WebSocket server (paths, URL-encoded token, subscribe/unsubscribe differences, 200-level reconnect to switch, idle disconnect, 805 backoff, 807 stop until a new token, HTTP 401, unreachable backoff without the token in reasons); the server's columns, step, book choice, planning (charts, shortlist, hours, release after 5 min), recording, read-back, torn blocks, prune, retention, delete, owner-only topic; the web frame decoding.

Not verifiable from the sandbox (Dhan's sockets take the token in the URL, which the proxy cannot carry), to check on the first market day:
1. The 20- and 200-level URLs accept the connection with `authType=2` (from the docs and the SDK).
2. Packet layout as documented: header `len i16, code u8, seg u8, secId i32, u32`, 16-byte levels `f64 price, u32 qty, u32 orders`; bid 41 / ask 51.
3. On the 200-level feed, bytes 8–11 are the rows sent (else the length field is used).
4. Which disconnect layout Dhan sends (both are read).
5. Whether depth sockets count against the 5-connection limit (a 6th would drop the oldest with 805: watch the log for `Dhan depth: disconnected by the server reason=805`).
6. How often Dhan pushes depth (the 40 s silence rule assumes Dhan pings every 10 s as on the main feed).

`TRADOOR_DHAN_RECORD=/some/dir` also records the depth sockets' raw frames (`dhan-depth20-*.bin`, `dhan-depth200-*.bin`; read back by `dhan::feed::read_recording`) for fixtures from the first real session.
