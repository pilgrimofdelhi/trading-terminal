# Phase A design: live data (broker-agnostic, Dhan first)

The exact Dhan protocol facts are in `docs/brokers/dhan-api.md`. Where that file and this one disagree, that file wins.

## 0. What already exists
- **Chart history.** `index:*_NS` has no manifest, so `openSeries` (web/src/engine/history.ts) treats it as an `exchange` series. `venueRows` (history-venues.ts) then asks `/api/index/candles` at the chart's interval. What blocks intraday today is the guard in `indices::candles` ("daily bars only") and `Bhavcopy::bars`, which returns nothing below 1d.
- **Live forming bar.** `StreamHub.subscribe` (web/src/engine/streams.ts) sends `index` klines to `Poller`, which polls `/api/index/latest` every 15 s (streams-more.ts). The watchlist and values panels use a 1d kline through `watchDay` (web/src/lib/day-feed.ts). A real stream fits the existing `Protocol` interface. The `KlineMsg.lastTradeId`/`TradeMsg` semantics (crates/core/src/live.rs) stop the bar going backwards.
- **Storage.** `DataDir` (crates/store/src/data.rs) keys by `base.as_str()`. `BASES` and the codec support M1 and M5. 1m rolls up to Month files and 5m to Year files, and the current month is kept as Day files (`Period::for_bar`). An NSE session (03:45–10:00 UTC) sits inside one UTC day.
- **Paper pattern.** The training module (training.rs) holds the socket and fills orders on the server.

## (a) Layout
New crate `crates/brokers` (`tradoor-brokers`):
- **No** axum dependency. Dependencies are tokio, reqwest, tokio-tungstenite, serde, futures-util, tradoor-core and tradoor-limits.
- Adapters sit behind cargo features (`dhan`, later `kite`).

```
crates/brokers/src/
  lib.rs types.rs error.rs caps.rs traits.rs
  config.rs   token state; JWT `exp` decoded (not verified)
  clock.rs    NSE session and holidays (server copy of web/src/lib/market-clock.ts) + {data}/nse/sessions.json overrides
  bars.rs     TickAggregator: ticks -> 1m bars; fold to 5m/15m/30m/1h/1d on IST anchors
  rvol.rs     pure baseline and live math
  paper.rs    PaperBroker
  fake.rs     FakeBroker (feature "fake", used by tests)
  dhan/{mod.rs, instruments.rs, rest.rs, feed.rs, packets.rs}
crates/brokers/tests/fixtures/dhan/*
```

New server modules, flat, in bins/server/src:

| Module | Purpose |
|---|---|
| `brokers.rs` | Env and token handling; `/api/broker/*` |
| `live.rs` | LiveHub and planner |
| `live_ws.rs` | `/api/live/ws` |
| `intraday.rs` | Intraday store and serving |
| `intraday_backfill.rs` | Overnight history download |
| `rvol.rs` | Time-of-day RVol |
| `mtf.rs` | MTF eligibility list |

Existing files to edit:
- `indices.rs`: routing.
- `api.rs`: AppState and routes.
- `main.rs`: wiring.
- `bhavcopy.rs`: add `tickers_by_turnover(days)`.
- `crates/limits/src/lib.rs`: add `Bucket::Dhan`.

## (b) Core types and traits
```rust
pub struct InstrumentId(pub String);            // broker-native, e.g. "NSE_EQ:2885"
pub struct Instrument { id, market: String /* "index:RELIANCE_NS" */, segment: Segment /*NseEq|BseEq|Index*/, ticker, isin: Option<String>, tick: f64, lot: u32 }
pub struct Tick { market: Arc<str>, ltp: f64, ltq: u32, ltt_ms: i64, cum_volume: u64, day_ohl: Option<[f64;3]>, prev_close: Option<f64>, atp: Option<f64>, seq: u64 }
pub enum FeedEvent { Tick(Tick), Status(FeedStatus) }
pub enum FeedStatus { Connecting, Live { subscribed: usize }, Down { reason: String, retry_in_ms: i64 }, AuthExpired }
pub struct Capabilities { live_ticks, max_live: usize, sub_batch: usize,
  history: Option<HistorySpec { intervals, max_days_per_request, depth_days, per_sec }>,
  account_read, orders, order_kinds, mtf, paper }
pub enum BrokerError { Auth { expired }, RateLimited { retry_ms }, Unsupported(&'static str), NotFound(String), Upstream { status, code, msg }, Network(String), Decode(String) }

pub trait Broker: Send + Sync { id(); caps(); token() -> TokenInfo; set_token(Secret) -> Result<TokenInfo>; renew_token() -> Result<TokenInfo> /* default Unsupported */ }
pub trait MarketData: Broker {
  instruments() -> BoxFuture<Result<Vec<Instrument>>>;   // daily refresh
  resolve(market) -> Option<Instrument>;
  set_wanted(&[InstrumentId]);                            // declarative; adapter diffs and resubscribes on reconnect
  events() -> mpsc::Receiver<FeedEvent>;                  // taken once by LiveHub
  history(&Instrument, Interval, from, to) -> BoxFuture<Result<Vec<Candle>>>; // adapter chunks internally
}
pub trait Account: Broker { funds, holdings, positions, orders_today, trades_today }  // Phase B; default Unsupported
pub trait Orders: Broker { place(OrderRequest), modify, cancel, status }            // Dhan: Unsupported until Phase E
pub struct OrderRequest { market, side, qty, kind: Market|Limit|Sl|SlM, product: Cnc|Intraday|Mtf, price, trigger, tag /* idempotency */ }
pub trait PriceSource: Send + Sync { fn last(&self, market:&str) -> Option<(f64,i64)>; }  // LiveHub implements; PaperBroker uses
```

**Config (environment variables):**
- `TRADOOR_DHAN_CLIENT_ID` and `TRADOOR_DHAN_ACCESS_TOKEN`, hidden with `hide_env_values`.
- `TRADOOR_LIVE_MAX`: default 1000.
- `TRADOOR_INTRADAY_UNIVERSE`: a cap on the NSE stocks kept, by turnover; empty or 0 (the default) for every stock the bhavcopy lists.

**Token handling:**
- A token pasted in the UI is saved to `{secrets}/dhan/token.json` (mode 0600; `TRADOOR_SECRETS_DIR`, default `{data}/secrets`, never served by `/data`). Of it and the environment variable's, the valid one that runs out later is used. Only the server's owner may paste it: local mode's account, else `TRADOOR_OWNER`.
- Expiry is read from the JWT `exp` claim.
- Automatic renewal (`TRADOOR_DHAN_AUTO_RENEW`, default `true`): once a valid token has under 3 h left, the server calls `GET /v2/RenewToken` (headers `access-token`, `dhanClientId`), checked every minute and at start; a failure is retried every 15 min (longer when Dhan rate-limits), never after expiry, and not for a token Dhan refused. The new token must be a JWT for the configured client id that runs out later than the old; it is saved like a pasted one. A connected feed keeps going and uses it at its next connection. The owner's `/api/broker/status` carries `renew: {enabled, lastAttempt, lastOk, lastError, nextAttempt}`. The server must be running (the Mac awake) when renewal is due.
- The server warns through `notify::Notifier` on `AuthExpired`, and 60 min before expiry when the token was not renewed: "renewal failed, paste a new token" (with renewal off: "paste a new token"). A successful renewal is logged with its new expiry, never the token, and told to nobody.

## (c) Data flows
**Live:**
```
Dhan WS -binary-> dhan::feed (packets.rs) -FeedEvent-> LiveHub (live.rs)
  per-market TickAggregator: today's 1m bars, last price/seq; session gate from clock.rs
   ├─► tokio::broadcast<LiveEvent> (RVol; later the trigger engine and paper broker)
   ├─► today's 1m/5m bars flushed every 5 min to Day partitions (intraday.rs)
   └─► live_ws.rs topics "k:{SYM}:{iv}" and "t:{SYM}", at most 2 frames/s per topic -> browser
Browser: StreamHub -'stonky-live' Protocol-> Connection -> worker LiveFeed (charts) / watchDay (watchlist, values)
Fallback (stream down or signed out): existing Poller -> /api/index/latest (also splices in the live forming bar)
```

**Planner.** Runs every 5 minutes and whenever demand changes. It fills slots in this priority order, up to `min(TRADOOR_LIVE_MAX, caps.max_live)`:
1. NSE indices.
2. Positions and holdings (Phase B).
3. The day's shortlist.
4. Watchlist `index:*_NS` markets, read from the `workspace.doc` JSONB panels with `type='watchlist'`.
5. Browser demand: reference-counted topics, kept 10 minutes on a least-recently-used basis.
6. The turnover universe.

**Building bars from ticks:**
- **1m kline:** opens at the first tick of the minute. Volume is the difference in cumulative volume between ticks.
- **1d bar:** OHL comes from the packet's day OHLC. `openTime` is UTC midnight of the IST date, the same as the bhavcopy bars.
- **Trade messages:** carry `lastTradeId = seq`.

**History:**
```
nightly 16:30 IST (intraday_backfill.rs): universe = bhavcopy.tickers_by_turnover(20)[..1500]
  per symbol: cursor in {data}/intraday/backfill.json -> MarketData::history(5m, 90-day chunks, <=4 req/s via limits, half after a 429)
  -> IntradayStore::merge_write -> {data}/series/index/{SYM}/5m/*
  1m: shortlist, positions and on-demand charts (~90 days) -> .../1m/*
  first run walks back 1 year; later runs top up the last day and replace the live-built Day file (REST is authoritative)
GET /api/index/candles?symbol=X_NS&interval=5m -> intraday.rs: stored base ∪ today's live bars -> IST-anchored fold
  -> bhavcopy StockRef.actions factors applied before each ex-date (if Dhan intraday is unadjusted; verify)
```

## (d) Storage
- `{data}/series/index/{SYM}/{1m|5m}/{YYYY|YYYY-MM|YYYY-MM-DD}.tdc.gz`. Write no manifest: the browser reads through the API, which applies the session gate.
- `{data}/brokers/dhan/instruments/{YYYYMMDD}.csv.gz` and `instruments.json`; the token in `{secrets}/dhan/token.json`.
- `/data` serves only `/{venue}/{SYM}/manifest.json` and `/{venue}/{SYM}/{base}/{period}.tdc.gz`, and never an NSE market's 1m/5m bars (bins/server `api::public_data_path`).
- `{data}/intraday/backfill.json` and `{data}/intraday/rvol/{YYYYMMDD}.json`.
- `{data}/mtf/{YYYYMMDD}.json` and `current.json`.
- `{data}/nse/sessions.json`.
- **Paper state:** in memory plus a JSON snapshot for Phase A. Phase C adds a SQL migration.

Size estimate: ~3,500 stocks × 1 year of 5m bars ≈ 350 MB. The first download is ~17,500 requests (~1.2 h at 4 a second), a night's top-up ~3,500 (~15 min). A chart of a stock not fetched yet fetches its year on demand (`/api/index/candles` waits ~8 s for it).

## (e) API
| Route | Purpose |
|---|---|
| `GET /api/broker/status` | Per broker: caps, token `{valid, expiresAt}`, feed state, subscribed/max, backfill progress |
| `PUT /api/broker/{id}/token` | Paste the daily token (body is the token); account only |
| `GET /api/live/ws` | JSON. In: `{"op":"sub"/"unsub","topics":[…]}`. Out: `{"k":…}`, `{"t":…}`, `{"s":state}` |
| `GET /api/index/candles`, `/api/index/latest` | Accept 1m/5m/15m/30m/1h for `_NS` and `_NSEI` |
| `GET /api/rvol?markets=` | `{asOf, rows:{SYM:{rvol, cumVol, expected, slot, days}}}` |
| `GET /api/nse/session` | State, next open/close, holiday |
| `GET /api/mtf`, `POST /api/mtf/upload` (CSV) | `{asOf, source, stocks:{SYM:{leverage?}}}` |

Live and intraday data are served to a signed-in account only, because Dhan's data must not be redistributed. Daily bars stay public.

## (f) Web changes
- **`web/src/venues/stonky/live.ts` (new):** a `Protocol` with a same-origin `/api/live/ws`, quiet, a 15 s heartbeat, `topic()` for kline and trades.
- **`web/src/engine/streams.ts`:** `index` symbols matching `_NS$|_NSEI$` use `Connection(stonkyLive)` while the broker feed is live; otherwise they use the Poller.
- **`web/src/lib/day-feed.ts`:** also subscribe to trades for live NSE markets.
- **`web/src/lib/broker.ts` and `web/src/components/BrokerStatus.tsx` (new):** a top-bar dot with token expiry and a paste dialog, mounted in App.tsx, plus a Settings section.
- **RVol and MTF:** added to `web/src/lib/stock-info.ts` and the chart info box, with a badge in Stock360Panel.tsx.
- **Session anchor:** add `ChartTimeframe::align_at(ts, anchor_ms)` in crates/core/src/timeframe.rs and pass it through `fold_candles`/`bar_start` in crates/wasm/src/lib.rs. worker.ts passes 45 min for NSE markets and 0 for everything else, so NSE 30m and 1h bars open at 09:15.

## (g) Testing
- **Packet decoding:** byte fixtures for every response code, multi-packet frames, truncated input and code 50. Setting `TRADOOR_DHAN_RECORD=dir` saves raw frames for real fixtures.
- **REST:** against a local mock server, with base URLs injectable in DhanConfig. Cases: intraday JSON, auth errors, 429, 90-day chunk boundaries, and an instrument CSV of about 50 rows.
- **WebSocket lifecycle:** a tokio-tungstenite mock covering subscribe batching, re-subscribe after reconnect, changes to the wanted set, and auth expiry.
- **Pure tests:**
  - bars: minute rollover, cumulative-volume differences, out-of-order ticks, pre-open ticks, IST 1h folds.
  - clock: mirrors market-clock.test.ts.
  - rvol.
  - JWT `exp` decoding.
  - `merge_write` in a tempdir.
- **Server:** FakeBroker drives LiveHub and live_ws, and the planner's cap and priority are checked.
- **Web:** Deno tests for live.ts.
- **No order code.** Dhan's `Orders` returns `Unsupported`.

## (h) Work packages
| WP | Files | Depends on | Acceptance |
|---|---|---|---|
| 1 Skeleton | crates/brokers (stubs), types/error/caps/traits/config, fake.rs; api.rs/main.rs AppState fields + all new routes returning 501; stub server modules | – | workspace builds; FakeBroker passes trait tests |
| 2 Clock | brokers/clock.rs | 1 | holiday and session tests |
| 3 Aggregator + RVol math | brokers/bars.rs, rvol.rs | 1 | pure tests |
| 4 Dhan decode | dhan/packets.rs, instruments.rs, fixtures | 1, spec | ≥95% of bhavcopy NSE tickers map |
| 5 Dhan REST | dhan/rest.rs; limits Bucket::Dhan | 4 | chunked history from the mock; 429 backs off |
| 6 Dhan feed | dhan/feed.rs, dhan/mod.rs | 4 | mock WS tests; AuthExpired surfaced |
| 7 Intraday store/serve | store merge_write; server intraday.rs; indices.rs routing and gate; bhavcopy tickers_by_turnover | 1 | 5m/15m/1h served from a fixture store, split-adjusted; daily path unchanged |
| 8 Session anchor | core timeframe.rs, wasm lib.rs, worker.ts | – | NSE 1h opens at 09:15 IST; crypto unchanged |
| 9 LiveHub + brokers.rs | live.rs, brokers.rs | 2, 3, 7 | FakeBroker: planner, broadcast, flush, status and token endpoints |
| 10 Live WS + web stream | live_ws.rs; venues/stonky/live.ts, streams.ts, day-feed.ts | 9 | chart and watchlist tick live; Poller fallback |
| 11 Backfill | intraday_backfill.rs | 5, 7 | resumable; ≤4 req/s; nightly top-up |
| 12 RVol service | server rvol.rs; web stock-info.ts and info box | 3, 7, 9 | /api/rvol correct on a fixture |
| 13 MTF | mtf.rs; web badge in Stock360Panel | 1 | scrape or CSV upload; flag shown |
| 14 Paper broker | brokers/paper.rs | 1 | market, limit and SL fills against a fake PriceSource |
| 15 Broker UI | lib/broker.ts, BrokerStatus.tsx, Settings.tsx, App.tsx | 9 | expiry countdown; pasting a token restores the feed |

The work runs in three waves:
1. **Wave 1:** WP1.
2. **Wave 2:** 2, 3, 4, 7, 8, 13, 14.
3. **Wave 3:** 5, 6, 9, then 10, 11, 12, 15.

## (i) Risks
- The token is renewed automatically with `GET /v2/RenewToken` (see "Token handling"); a token whose renewal failed, or that ran out while the server was not running (Mac asleep), must still be pasted.
- Two Dhan facts must be confirmed with fixtures: whether LTT is in IST, and whether intraday history is adjusted for corporate actions.
- NSE's official close is a VWAP, not the last traded price. The live 1d bar is replaced by bhavcopy each evening.
- The first backfill is about 7,500 requests, roughly an hour at 2 requests/s.
- Live and intraday data must stay gated to the signed-in account.
- WP8 touches the chart core. Keep anchor = 0 as the default.
- Holidays are kept in both the web and the server.
- BSE-only stocks get no live feed in Phase A.
