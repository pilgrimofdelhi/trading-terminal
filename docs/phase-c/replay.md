# Replay mode: a past paper-trading day, end to end

A development tool for testing the Trade Plan, the paper trading service and the trade journal together, on real market data, in a few minutes. The server plays a past day's real 1-minute bars back as its live feed, on a clock that runs 300× faster (a market minute in 0.2 s), and everything else runs as it does live: the LiveHub makes its bars, RVol reads them, the trade service signals, sizes, places paper orders, reviews at 15:00, squares off at 15:15 and closes the day; the journal is built from what it wrote.

**Paper only.** Replay mode changes where prices come from and what time it is; the trade service still has nothing but its own PaperBroker (docs/phase-c/design.md). It is on only when `TRADOOR_REPLAY` is set, which no compose file or image does. Never point it at the real data folder: use a folder and a database of its own.

## Pieces

| Piece | Where | What |
|---|---|---|
| `ReplayBroker`, `ReplayClock`, `synth_ticks` | `crates/brokers/src/replay.rs` | A `MarketData` adapter: instruments, a feed, no history. Each 1m bar becomes four prints (open → high → low → close for an up bar, open → low → high → close for a down bar, at :00, :15, :30, :45, the volume split in four), after a pre-open print at 09:08. The clock runs `speed` × the wall clock, pauses, and jumps over nights (after a day's last print it runs on to 15:40, past the close routine, then jumps to the next day's 09:05). After the last day it pauses. |
| `Replay`, `ReplayInfo`, `/api/replay` | `bins/server/src/replay.rs` | Reads the fixture, writes its 5m history into the intraday store (RVol's baselines, the trail's warm-up), and gives the trade service its daily inputs (daily bars for PDH/ATR, NIFTY's closes, the MTF list, events). The LiveHub, RVol and the trade service run on the replay's clock; the trade service's timer every 50 ms. |
| `run.sh` | `scripts/replay/` | Starts the server in replay and local mode against `DATABASE_URL`, with its own data folder. |
| `fetch.py` | `scripts/replay/` | Fetches a fixture from Dhan's chart API (read only; `DHAN_ACCESS_TOKEN` from the environment, never printed or saved). |
| `scenario.py`, `shots.mjs` | `scripts/replay/` | A test day driven through the HTTP API as the web would, with checks, and Playwright screenshots of the Trade Plan and Trade Journal panels with the browser's clock set to the replay's. |

## Fixture

`{dir}/manifest.json`:
```json
{"days": ["2026-12-14", "2026-12-15"], "speed": 300,
 "markets": [{"symbol": "LODHA", "market": "index:LODHA_NS", "tick": 0.1, "mtfLeverage": 3.74, "segment": "NSE_EQ"},
             {"symbol": "NIFTY_50", "market": "index:NIFTY_50_NSEI", "tick": 0.05, "mtfLeverage": null, "segment": "IDX_I"}],
 "events": {"index:LODHA_NS": ["2026-12-16"]}}
```
and `{dir}/bars/{symbol}.json` `{"m1": [...], "m5": [...], "daily": [...]}`, each row `[epochSec, open, high, low, close, volume]` as Dhan's chart API answers (daily rows stamped 00:00 IST). `m1` holds the replayed days (09:15–15:29 IST), `m5` the sessions before the first day (RVol needs 10 to 20), `daily` enough days for ATR(14) and NIFTY's 50-day average. `mtfLeverage` null or absent: not MTF-eligible. NIFTY 50 must be there for the 15:00 review's market check.

The bars are the account's market data: keep the fixture out of the repository.

## Running it

```sh
# 1. A fixture (read-only calls to Dhan; the token never leaves the environment)
DHAN_ACCESS_TOKEN=… scripts/replay/fetch.py /tmp/replay 2026-12-14,2026-12-15 LODHA,SUNPHARMA,CIPLA,ETERNAL,RELIANCE,BAJFINANCE,HDFCBANK,INFY

# 2. A throwaway Postgres database, then the server (port 8090; the web app from web/dist if built)
createdb stonky_replay
DATABASE_URL=postgres://localhost/stonky_replay scripts/replay/run.sh /tmp/replay /tmp/replay-data 8090

# 3. The test day (the clock starts paused at 09:00 of the first day)
scripts/replay/scenario.py http://127.0.0.1:8090 /tmp/replay /tmp/replay-data /tmp/replay-out full
```

Or by hand: open `http://127.0.0.1:8090` (local mode signs this machine in), set up the plan, then `POST /api/replay {"action":"resume"}`. `GET /api/replay` → `{now, ist, paused, speed, day, sent, total, done, days}`; `POST /api/replay {"action":"pause"|"resume"|"speed", "speed"?}` (owner only). Set the browser's clock to the replay's (`page.clock.setFixedTime` in Playwright) so the Trade Plan shows the replayed day.

`scenario.py … full` relaxes the rules so trades happen whatever the day (RVol 0, 20% above PDH, a 1.5% partial, 4% open risk and daily loss): it confirms one ticket, rejects another, lets a third expire, places a manual intraday buy and raises its stop, a manual MTF buy with a stop under the day's low, has the owner carry one position at 15:00, checks the square-off, the next morning's overnight stop, the kill switch, a forced paper reset, and the journal (records, a carried trade's two legs and its MTF interest, stats, CSV), then takes the screenshots. `… rules` keeps the rulebook's settings and lets the rules alone enter, review and carry. Each writes `timeline.jsonl`, `checks.json`, `api/*.json` and `shots/*.png` under its output folder and exits non-zero if a check failed.

## What it does not do

No order book or partial fills (the paper broker fills all or nothing at the print), no corporate actions inside the replayed days, no broker account (Phase B) or depth. Prints come from bars, so a stop fills at the next print past it (the bar's low or high), which can be worse than live.
