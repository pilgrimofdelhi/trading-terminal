# Phase D design: the automatic trade journal

Rules: docs/trading-rulebook.md (Journal row). The owner does not journal by hand, so **every figure is captured without input**; tags, notes and a 1–5 rating are optional extras.

## Decisions

| # | Decision | Why |
|---|---|---|
| 1 | **A new journal beside the existing one, not inside it** (the old one is now retired: see "Top bar and journal"). `bins/server/src/journal.rs` (+ `migrations/V29/V31/V43`, `web/src/journal/`) is the chart-drawn journal of *crypto* long/short drawings, kept in Postgres per Telegram account and walked against exchange minutes. Stonky's trades are NSE paper/Dhan positions, owner-only, already written to private files by the trade service. Different source, owner model, storage and maths. The new code is the submodule `journal::auto` (`bins/server/src/journal/auto/`) and shares the `/api/journal/…` prefix on paths that do not collide (`/journal/trades`, `/journal/stats`, `/journal/export.csv`; the old ones are `/journal`, `/journal/{id}`, `/journal/sync`, `/journal/reviews`). | Reusing the DB journal would force a per-browser owner, a schema for paper-engine fields (R, MAE/MFE, reviews, carries) and a second copy of facts the journal files already hold. |
| 2 | **Records are derived, never stored.** They are rebuilt from `{data}/trade/journal/*.jsonl` and `{data}/account/trades/*.jsonl` whenever a file there changes (a name/size/mtime check before each answer and every 30 s). | The backfill at startup and live updates are the same code; a rebuild is idempotent by construction (tested). A personal account's year of lines rebuilds in milliseconds. |
| 3 | **Owner edits live apart**: `{data}/journal/edits.json`, by record id (`paper-{positionId}`, `paper-m-{YYYYMMDD}-{SYM}-{n}`, `dhan-{YYYYMMDD}-{SYM}-{n}`). | Rebuilds never lose them; ids are stable because they come from the position id or a deterministic FIFO order. |
| 4 | **The trade service journals four more facts** (additive line types; nothing existing changed): `entryOrder` (origin `auto`/`ticket`/`manual`, entry no., limit, stop, basis, risk, product, PDH, RVol, before the fill), `ticketRejected`, `ticketExpired`, `entryCancelled`; `mtfInterest` gains `items:[{market, positionId, charged}]`; a restart's `reconciled` adoption gains `entry`, `stop`, `product`. | Template (PDH breakout vs Manual), RVol and distance above PDH for manual entries, per-trade MTF interest and the rule-adherence counts were not derivable otherwise. Older journals still build: the template is inferred from a same-day ticket whose limit equals the fill's expected price; an `mtfInterest` without items is shared among open MTF positions by value. |
| 5 | **Templates**: `PDH breakout` for the engine's entries (auto or confirmed ticket), `Manual` for everything else (manual orders, adopted positions, unmanaged paper round trips, unlinked Dhan trades). | As asked; more templates come when the engine has more setups. |
| 6 | **Auto tags** (`re-entry`, `partial`, `carried`, `gap`, `kill`, `override`, `adopted`, `linked`) are added by the builder and filter/break down like the owner's tags, but are not editable. | Most useful grouping happens with no typing. |
| 7 | **Dhan round trips**: per stock and product in time order, a trade opens when the position leaves flat and closes when flat again; sales are matched FIFO (realised P&L); an intraday sale past flat flips into a short; an intraday long still open when a later CNC/MTF sale of the stock comes is treated as converted (MIS→MTF / MIS→CNC); a delivery sale with nothing bought in the files is an *orphan* (entry unknown, no P&L, counted nowhere in stats). Each exchange trade id is used once. | The broker's book has no conversions or position ids; this is the reading that matches how the account behaves. |
| 8 | **Linking**: a long Dhan trade and a paper position of the same stock entered the same IST day within 30 minutes are linked both ways; the Dhan trade takes the paper template, initial stop, basis, PDH and RVol, so its risk and R are known. | "R/stop unknown unless a matching Trade Plan position exists". The two stay separate trades (different accounts); `source=both` counts both. |
| 9 | **Unmanaged paper fills** (`paperFill` lines: manual CNC buys, sells, the broker's square-off, a reset's close) become round trips the same way, less what the engine's own fills of that market at that instant account for, so nothing is counted twice. | Every paper rupee is in the journal, once. |
| 10 | **Charges are an estimate**, documented in `journal/auto/charges.rs` and configurable by `{data}/journal/charges.json` (any field; the rest default): brokerage 0.03% capped ₹20 per executed order (intraday and delivery), STT 0.025% on intraday sells / 0.1% both sides delivery, NSE transaction 0.00297%, SEBI ₹10/crore, GST 18% on brokerage+exchange+SEBI(+DP), stamp 0.003% intraday / 0.015% delivery on buys, DP ₹12.50+GST per stock per day sold from delivery. A carried MIS→MTF trade is charged as delivery throughout, both legs of the carry's sale and buy back included. Net P&L = gross − charges − MTF interest. | Close to a contract note for NSE cash equity without pretending to be one; the stats response carries `chargesModel` so the numbers are explainable. |
| 11 | **Dating and win/loss**: a trade is dated by the IST day it closed (open ones by entry day); a win is net > 0, a loss < 0, exactly 0 a scratch. Expectancy R is the mean R over trades with a known R; profit factor = net wins ÷ |net losses|; drawdown is the deepest fall of the cumulative series from a running peak starting at 0, in ₹ (net) and R. | Realised results belong to the day they were realised; net is what the account keeps. |
| 12 | **The "screenshot" is data**: each trade's 5-min bars, 09:15 of the entry day to 15:30 of the exit day (≤ 10 sessions), read unadjusted from the intraday store and kept as `{data}/journal/bars/{id}.json` once its last day is over (on first view or by the background refresh, 10 a round). The browser draws them on a canvas with entry/partial/exit markers and the stop as steps. | Small, private, always matches the trade's prices; no image pipeline. |
| 13 | **Owner-only and private**: every route uses the `/api/trade` gate (401 signed out, 403 others). `{data}/journal/` is 0700 with 0600 files and is not under what `/data` serves. Logs carry counts only. | Same rules as the paper account and the broker account. |
| 14 | **Web**: a lazy panel **Trade Journal** (type `journal`) in the add-panel menu, the command palette and the mobile menu, and the top bar's **Journal** button (see "Top bar and journal": the crypto drawing journal that button used to open is retired). Styles `jr-` in a CSS file loaded with the panel; nothing is added to the first load. | Clear naming; app js budget (88 kB). |

## API

All owner-only. Filters on every route: `from`, `to` (`YYYY-MM-DD`), `source` (`paper`, `dhan`, `both`), `template`, `tag`, `product` (`mis`, `mis-mtf`, `mtf`, `cnc`, `mis-cnc`, `margin`), `symbol`, `status` (`open`, `closed`).

- `GET /api/journal/trades?…&page=1&limit=50` → `{total, page, limit, trades:[row], options:{tags:[{tag,count}], templates, products:[{key,label}], symbols}}`, newest first. A row is the record without `timeline`, `fills`, `stopMoves` (+ `partialCount`, `stopMoveCount`).
- `GET /api/journal/trades/{id}` → the whole record + `bars: [[t, o, h, l, c, v]]`.
- `PATCH /api/journal/trades/{id}` `{tags?, notes?, rating?}` (unknown fields 400; ≤ 20 tags of ≤ 32 chars, deduped case-insensitively; notes ≤ 4000 chars; rating 1–5, 0/null clears) → the row.
- `GET /api/journal/stats?…` → `{summary, equity:[{ts,id,symbol,r,net,cumR,cumNet}], daily, weekly, byTemplate, byTag, byProduct, byTimeBucket, byWeekday, bySymbol, bySource, adherence, options, chargesModel, range}`; breakdown rows `{key, trades, wins, losses, winRate, grossPnl, netPnl, totalR, avgR, profitFactor}`. `summary`: trades, open, wins, losses, scratches, winRate, avgWinRs/avgLossRs, avgWinR/avgLossR, expectancyR/expectancyRs, profitFactor, grossPnl, charges, interest, netPnl, totalR, rTrades, maxDrawdownRs/R, best, worst, avgHoldingMs, avgMaeR, avgMfeR, partialPct, carriedPct, carried (a row). `adherence`: blocked (+ `blockedBy:[{key,label,count}]`), ticketsRejected, ticketsExpired, ticketsRefused, entriesCancelled, ownerOverrides, manualStopMoves, manualExits, manualTrades, killDays (paper only).
- `GET /api/journal/export.csv?…` → one row per trade (41 columns), text cells guarded against spreadsheet formulas.

## Record

`id, source, market, symbol, template, origin, side, product, productPath, status, entryTime, entryDay, entryPrice, plannedEntry, slippageRs, slippageBps, initialStop, stopBasis, qty, riskRs, riskPct, partials[], stopMoves[], exits[], exitTime, exitDay, exitPrice, exitReason, holdingMs, pnlGross, charges{brokerage,stt,exchange,sebi,gst,stamp,dp,total}, interest, pnlNet, rMultiple, maeR, mfeR, maeRs, mfeRs, rvol, pdh, abovePdhPct, entryNo, review{checks,reasons,decidedBy,carry}, carried, carry{ts,qty,stop,trimQty,sold,sellPrice,buyPrice,switchCost}, autoTags, tags, notes, rating, linked, timeline[{ts,kind,text}], fills[]`.

**A carry** (docs/phase-c/design.md, "The carry") is a sale of the intraday shares and a buy back as MTF. Its `carry` line names both legs; the record keeps one trade (its id, entry and initial stop): both legs join `fills` (roles `carry-sell`, `carry-buy`, each its own order for the charges), the trim (sold, not bought back) is a partial leg with the trim's reason, `carry.switchCost` = (buy − sell) × kept is shown as "MIS→MTF switch" in the details (already in the gross P&L, as the engine realised it), and the timeline says "Carried MIS→MTF: sold … bought … back as MTF … (switch cost …)". A `carry` line of before (no legs) reads as before.

MAE/MFE in R come from the engine's `closed` line; ₹ = R × initial risk. Risk % is against the capital the entry was sized on (from its `entryOrder`/`ticket`, or the last `paperReset`).

## What is automatic

Everything but tags/notes/rating: the record appears when the entry fills, updates on every stop move, partial, review, carry, interest charge and exit, and closes with P&L, R, MAE/MFE, charges and net; Dhan fills appear as the account sync writes them (10 s in market hours); bars are kept after the day; the stats and CSV are computed on request.

## Top bar and journal

The owner: *"We have so many sections now and things are getting cluttered. Replace the crypto journal with our new auto trade journal; take the good parts from it and retire the old journal."*

### The top bar

| Position | Button | Opens | Key |
|---|---|---|---|
| left | Stonky logo | Home: closes the drawer, Training and any dialog | |
| | Commands | the command palette | `/`, Ctrl K |
| trading group | **Plan** (flag) | Trade Plan | Alt+Shift+P |
| | **Account** (person) | Account (Dhan) | Alt+Shift+A |
| | **Journal** (pencil) | Trade Journal (the automatic one) | Alt+Shift+J |
| | **Screener** (filter) | Screener | Alt+Shift+S |
| | **Pulse** (line chart) | Market Pulse | Alt+Shift+M |
| | **More ▾** | Market Breadth, Sectors, Holdings, Stock 360, Financials, Announcements | |
| | Training | the crypto paper-trading view, as before | |
| | Layouts, desktops | as before | |
| right | camera, charts on screen, Dhan dot, SERVER, alerts, clock, settings, ? | as before | |

| # | Decision | Why |
|---|---|---|
| T1 | **A section opens where it is, else in a drawer.** A button whose panel is already in the layout shows it there (its tab opened, out from behind a maximized group, focused); one that is not opens in a drawer over the right of the workspace — the charts stay in view to its left — with **Pin to workspace**, which puts it in the layout beside the panel in use. The same button, Esc, or Home closes the drawer. | The old Journal covered the whole workspace, which hides the chart a trader is reading the journal against. Never a second copy of a panel that is already on screen; a drawer costs no layout change, and pinning keeps the existing panel model (no third way of showing things). |
| T2 | **Five buttons and More, not every India panel.** Plan, Account and Journal are what the owner trades from; Screener and Pulse are where the day's names come from. Breadth, Sectors, Holdings, Stock 360, Financials and Announcements are a click deeper in More. Training stays as it was. | The bar had room for about five more buttons at 1366 px; every panel would have overloaded it again. The add-panel menu and the command palette still list every panel. |
| T3 | **Icons with short labels; labels fold under 1400 px**, framed as one group (`tsb-` rules in styles.css; `tb-` was taken by the chart toolbar's `tb-word`). Each has a tip with its key. | Fits a 1366-px laptop; the icons stay. A phone has no top bar: its menu lists every panel, Trade Journal included. |
| T4 | **Keys: Alt+Shift+letter** (P, A, J, S, M). Ctrl+Shift letters belong to the browser (J console, P private window, A tab search), Alt+letter to the drawing tools, Alt+digit to desktops, bare letters to the symbol search; Alt+Shift+K stays the chart picture's. Listed in Help and the palette. | The only free family that works the same on Mac (by `KeyboardEvent.code`). |
| T5 | The drawer keeps one panel a section (`drawer-{type}`, store `detached`, now any panel type, not only Training's chart), linked as the chart in use was when it first opened, so a stock picked in it opens on that chart; it is remembered until the page closes. Its width is dragged at its left edge (360 px to the window less 240 px) and kept in this browser. Lazy (`app/SectionDrawer.tsx` + `section-drawer.css`): app js 86.66 kB of 88. | |

### What came over from the old journal

The old journal (`web/src/journal/Journal.tsx`, rsalianto's layout) was a crypto journal of positions drawn on charts. Its good parts that fit trades the server writes down by itself:

- **P&L calendar** (the Calendar tab, first): a month of days, Monday first, each shaded by its net and showing it short (`+₹12K`, `−₹1.2L`), each week's total beside it, a ₹/R switch kept in this browser, ‹ › through months. It asks `/api/journal/stats` for its own month with the other filters, so it is not limited to the range picked above. A day is a button: it sets the range to that day, and the list below shows its trades (the old one only had a tip).
- **Streak** card: the latest closed trades in a row that won, or lost, with the best and worst trade in range.
- **Net bars** in the breakdown tables (a bar from zero, as the old "Where it was made"); Template rows now filter like Stock and Tag rows.
- **A trade drawn on its chart** ("On chart" in a trade's details): a long/short position drawing from the fill to the exit — the initial stop, the farthest price taken (or 1R) as the target, each partial and exit a leg — on the chart in use, at the shortest bar that shows it (5m/15m/1h/1d), with the chart's existing "Save drawings" bar. Where the stop is unknown (an unlinked Dhan trade) it is drawn 1% away and the label says "stop unknown".
- **Keyboard flow**: in a trade's details ↑/↓ (or k/j) walk the listed trades; Esc closes the details first, then the drawer.

Not brought over, on purpose: adding or closing trades by hand, a strategy per trade and the weekly review's nine questions (the owner does not journal by hand; tags, notes and the rating are already there), venue/decimals handling and Telegram sign-in gating (the new journal is the owner's, behind the trade gate).

### What was removed

- Web: `web/src/journal/Journal.tsx`, `picture.ts`, `curve.ts`, `strategies.tsx` (+ tests), `web/src/trade/journal-sync.ts` and `trips.ts` (+ test; Training's/trading accounts' round trips posted to `/api/journal/sync`), the `journalOpen` state, the old top-bar and phone-menu Journal buttons, and the drawn position's journal section (strategy picker, notes, close by hand, journal status) in `PositionTicket`. Position maths that the chart and Training still use moved to `web/src/position/` (`legs.ts`, `Readout.tsx`, `trades.ts`, the latter trimmed of the API, the weeks and the review questions). The old journal's CSS that nothing else used is gone; what Training still uses is scoped under `.journal` so it no longer reaches the Trade Journal panel's `jr-` classes.
- Server: the routes `GET/POST /api/journal`, `PATCH/DELETE /api/journal/{id}`, `POST /api/journal/sync`, `GET /api/journal/reviews`, `PUT /api/journal/reviews/{week}`; the minute watcher (`journal::start`); the drawings API's `sync_drawing` (saving a long/short drawing no longer writes a trade). `journal.rs` keeps only `pub mod auto`.

### Old data dropped

The old journal's rows were mock data, so they are gone with it. `V65__drop_old_journal.sql` drops `journal_review` and `journal_trade` (created by V29, extended by V31, V36, V43; their indexes go with them, and no other table referenced them). With the tables went the short-lived CSV export (`GET /api/journal/legacy`, `/legacy/trades.csv`, `/legacy/reviews.csv`), the Trade Journal toolbar's **Old journal ▾** menu and `legacyCounts`, and the trade count in `account.rs`'s holdings (joining two accounts now weighs drawings and alerts). `journal.rs` is only `pub mod auto`.
