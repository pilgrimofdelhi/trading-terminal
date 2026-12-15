# DhanHQ API v2: integration spec

For the engineer writing the Rust client. Facts come from the official docs plus live, read-only calls made on 2026-12-14 (Monday), between 19:40 and 19:50 IST, after market close.

- **Primary source:** `https://docs.dhanhq.co/docs-export.md`, the full docs export, "Generated on 2026-11-25T07:25:28.661Z", 165 documents. Old `https://dhanhq.co/docs/v2/<page>/` URLs now 301-redirect to `https://docs.dhanhq.co/api/v2/<page>/`.
- **SDK:** `dhanhq` 2.3.0 from PyPI, identical to `dhan-oss/DhanHQ-py@main` for `marketfeed.py`. SDK paths below are relative to `src/dhanhq/`.
- **Tags:** every section is marked **[Verified]** (checked with live calls), **[Docs only]**, or **[Mixed]**. Where the docs contradict themselves or contradict live behaviour, the live behaviour wins and the conflict is called out.
- **Secrets:** no client ID or token appears in this file. `<CLIENT_ID>` is a placeholder.

---

## 0. TL;DR for the implementer (surprises first)

1. **Chart timestamps and volumes are JSON floats, sometimes in scientific notation.** The real wire looks like `"timestamp":[1.7967015E9,...]` and `"volume":[529170.0,...]`. Deserialize as `f64`, then convert to `i64` with `as i64` after `round()`. Using `serde` `i64` directly **will fail**. [Verified]
2. **Intraday `toDate` is inclusive** when it is a plain date. The docs imply non-inclusive. Daily `toDate` **is** exclusive. [Verified]
3. **The intraday range limit is `toDate - fromDate <= 90` calendar days.** A 91-day range gets HTTP 400 `DH-905` "Data for Intraday Charts can be fetched for 90 days at a time". [Verified]
4. **Index intraday series can carry an extra candle after the close.** NIFTY (13) and INDIA VIX (21) returned a 19:45 IST candle with O=H=L=C and volume 0, after the 15:25 candle. **Drop candles outside 09:15 to 15:30 IST.** [Verified]
5. **Market-quote errors use a different JSON shape** from trading errors: `{"data":{"805":"Too many requests..."},"status":"failed"}` with HTTP 429. A missing `client-id` gives HTTP 401 with **capital-D** `{"Data":{"810":"ClientId is invalid"},"status":"failed"}`. The rate-limit page in the docs shows a third shape (`RL001`/`RATE_LIMIT_ERROR`) that was never seen live. [Verified]
6. **Market quote enforces 1 request/second hard.** The 2nd call within about 300 ms returned 429. [Verified]
7. **Unknown security IDs are silently dropped** from quote responses (`{"NSE_EQ":{}}`), and charts return empty arrays with HTTP 200. Invalid IDs never produce an error. [Verified]
8. **The scrip-master detailed CSV does not match the documented columns.** All `SELL_*` columns are missing, and there are 3 undocumented columns `SM_UPPER_LIMIT, SM_LOWER_LIMIT, SM_FREEZE_QTY` plus a trailing comma on every line (an empty 33rd field). In the detailed file the plain ticker (e.g. `RELIANCE`) is in **`UNDERLYING_SYMBOL`**, not `SYMBOL_NAME`, which holds the company name. [Verified]
9. **`TICK_SIZE` / `SEM_TICK_SIZE` is in paise for tradable instruments** (RELIANCE `10.0000` = ₹0.10, NIFTY option `5.0000` = ₹0.05) but **in rupees for indices** (`0.0500`). [Verified]
10. **WebSocket `RequestCode` values conflict across doc pages.** The Annexure says 11 = connect, 12 = disconnect. The 20/200-depth pages say 11 = disconnect and 41 = connect. The SDK sends 12 to disconnect on every feed. Use 12. [Docs only]
11. **The order-update WebSocket sample JSON has duplicate keys** (`Remarks` twice, plus `series`/`Series` etc.). `#[derive(Deserialize)]` on a struct errors on duplicate fields, so parse into `serde_json::Value` / `Map`, where the last value wins, or use a lenient custom visitor. [Docs only]
12. **MTF is not a valid `toProductType` in Convert Position.** The allowed values are `CNC`, `INTRADAY`, `MARGIN`. MTF can only be chosen at order placement. [Docs only]

---

## 1. Auth, headers, token lifecycle, profile: [Verified] (token generation flows: Docs only)

Doc: https://docs.dhanhq.co/api/v2/authentication , https://docs.dhanhq.co/api/v2/authentication/renew-token , https://docs.dhanhq.co/api/v2/authentication/generate-token

### 1.1 Base URLs

| Purpose | URL |
|---|---|
| REST (prod) | `https://api.dhan.co/v2` |
| REST (sandbox, orders/portfolio subset only) | `https://sandbox.dhan.co/v2` (separate token from cloud.dhanhq.co) |
| Auth service | `https://auth.dhan.co` |
| Market feed WS | `wss://api-feed.dhan.co` |
| 20-depth WS | `wss://depth-api-feed.dhan.co/twentydepth` |
| 200-depth WS | `wss://full-depth-api.dhan.co/twohundreddepth` (SDK `fulldepth.py:21` uses `wss://full-depth-api.dhan.co/`) |
| Order update WS | `wss://api-order-update.dhan.co` |
| Scrip master | `https://images.dhan.co/api-data/api-scrip-master.csv` (and `-detailed.csv`) |

### 1.2 REST headers

| Header | Value | When |
|---|---|---|
| `access-token` | JWT access token | **every** request |
| `client-id` | Dhan client ID (string of digits) | **required for `/marketfeed/*`**. Without it you get HTTP 401 `{"Data":{"810":"ClientId is invalid"},"status":"failed"}` [Verified]. **Not** needed for `/charts/*` [Verified] or `/profile`, `/fundlimit`, `/positions`, `/holdings`, `/orders`, `/trades` [Verified]. The SDK sends it always (`dhan_http.py:36-41`); do the same. |
| `Content-Type` | `application/json` | POST/PUT. The docs prose says "form-encoded", but every endpoint and the SDK use a JSON body. Use JSON. |
| `Accept` | `application/json` | recommended (SDK sends it) |

The SDK also injects `"dhanClientId": <client id>` into **every** POST/PUT JSON body (`dhan_http.py:52-54`). This is harmless for data endpoints and required on order bodies.

Responses are JSON, served through CloudFront. No rate-limit headers (`X-RateLimit-*`, `Retry-After`) are returned [Verified].

### 1.3 Token validity

- An access token generated on web.dhan.co (Profile → "Trading & Data APIs") is valid for **24 hours** (since v2.4, Sep 2025, per SEBI).
- An API key + secret is valid for 12 months. It is used in the 3-step OAuth-like consent flow below to mint 24h tokens.
- `GET /v2/RenewToken` with headers `access-token` and `dhanClientId: <id>` (note: the header name here is `dhanClientId`, not `client-id`) returns a new token valid for another 24h. It **only works on a still-active token**. Response: `{dhanClientId, dhanClientName, dhanClientUcc, givenPowerOfAttorney: bool, accessToken, expiryTime: "2025-01-01T09:00:00.000"}`. `expiryTime` has no zone and is assumed IST. [Docs only, not called]
  - Re-checked 2026-12-14 against the docs export (generated 2026-11-25) and DhanHQ-py 2.3.0 / 2.4.0rc1 / `main` (`auth.py`, `DhanLogin.renew_token`). Docs: "Renew an active **Dhan Web** access token for another 24 hours ... This only renews tokens which are active. Renewing an expired token returns an error." So only tokens generated on web.dhan.co are documented as renewable; tokens from the TOTP or API-key flows are not mentioned either way. The only header in the docs' table is `dhanClientId` (required); `access-token` appears in the samples. No error sample, no rate limit, no body.
  - SDK: `GET {API_BASE_URL}/RenewToken`, headers exactly `access-token` and `dhanClientId`, returns the JSON on HTTP 200, raises otherwise (and logs the whole response, so do not copy its error logging). Its docstring says "the current (**expired or expiring**) access token", which contradicts the docs; the docs are followed (never sent once expired).
  - Re-checked 2026-12-15 after a live failure (the owner's server: `400`, `DH-906`, Dhan's message not kept by the UI then). Sources, all agreeing on the request:
    - Docs page https://docs.dhanhq.co/api/v2/authentication/renew-token (markdown: https://docs.dhanhq.co/markdown/api/v2/authentication/renew-token.md; full export https://docs.dhanhq.co/llms-full.txt, generated 2026-11-25): `GET https://api.dhan.co/v2/RenewToken`, curl sample with `access-token` and `dhanClientId` only, no body. "Replace the access token with an active token generated from Dhan Web."
    - OpenAPI https://docs.dhanhq.co/openapi/dhan-api-v2.yaml (`/RenewToken`, `operationId: renewToken`): `get`, security `accessToken`, one parameter `dhanClientId` in header, required; no request body; only a `200` response is described.
    - DhanHQ-py `main` a7b384a (2026-11-26) `src/dhanhq/auth.py:122-149` (`DhanLogin.renew_token`): `requests.get(f"{API_BASE_URL}/RenewToken", headers={"access-token", "dhanClientId"})`, `API_BASE_URL = "https://api.dhan.co/v2"` (line 11).
    - DhanHQ-py issue #108 (2025-10-25): the same call made with **POST** answers `400 {"errorType":"Input_Exception","errorCode":"DH-905",...}`. So a wrong method is DH-905, not DH-906.
    - DH-906 in the annexure (export "Trading API Error"): `Order Error` — "Incorrect request for order — cannot be processed". In practice Dhan uses it as a catch-all refusal: issue #88 shows `DH-906` with `"error_message": "Invalid Token"` for tokens the (sandbox) server would not take, issue #118 `"Transactions Fails."` for a rejected order.
    - Our request was already that one (GET, `/v2/RenewToken`, `access-token` + `dhanClientId`), plus an `Accept: application/json` of ours; that header is now dropped so the request is byte-for-byte the docs' sample (reqwest's default `Accept: */*`, as curl's). Test: `crates/brokers/tests/dhan_rest.rs` `renew_sends_the_token_and_dhan_client_id_and_saves_the_new_token` asserts method, path, the exact header set and an empty body.
    - Most likely cause (not provable without Dhan's message): the token was not one Dhan renews. Only a token from web.dhan.co → Profile → Trading & Data APIs → **Generate Access Token** is documented as renewable; tokens from the API-key consent flow or PIN+TOTP are not mentioned. Other possibilities, unverified: renewal refused early (we ask from 3 h before expiry; no window is documented), a token that was itself a renewal, or a Static-IP check (documented for order APIs only).
    - Handling now: Dhan's error message (one line, ≤120 chars, anything like a JWT or 8+ digits blanked) is shown in the renewal status (`Dhan refused the renewal request (400, DH-906: <message>); it renews only a still-valid token generated on web.dhan.co`) and logged; a 4xx other than 401/429 is asked once more after 15 min, then never again for that token; a pasted token starts afresh.
  - **Unknown:** what DH-906 means for RenewToken (Dhan's message will say next time), whether the old token stops working once renewed (neither source says), whether a live feed connection made with it is dropped, how often renewal may be called, whether the new token's JWT `exp` equals `expiryTime` (the sample's `exp` 1735701400 is 08:46:40 IST against `expiryTime` 09:00). Our handling (bins/server `brokers.rs`, `dhan::Dhan::renew`): renew from 3 h before expiry, retry every 15 min (longer if rate-limited), stop for a token Dhan refuses (401/DH-901/807-809); trust the JWT `exp`, not `expiryTime`; keep a live feed on the old token and switch at the next connection, or at once if the feed is refused for the old token after a renewal.
- TOTP generation: `POST https://auth.dhan.co/app/generateAccessToken?dhanClientId=..&pin=..&totp=..` returns the same response shape. It is rate-limited to **once per 2 minutes** ("Token can be generated once every 2 minutes."). [Docs only]
- API-key flow [Docs only]:
  1. `POST https://auth.dhan.co/app/generate-consent?client_id=<id>` with headers `app_id`, `app_secret` returns `{consentAppId, consentAppStatus, status}`.
  2. The browser opens `https://auth.dhan.co/login/consentApp-login?consentAppId=..`, which 302-redirects to `{redirect_url}/?tokenId=..`.
  3. `POST https://auth.dhan.co/app/consumeApp-consent?tokenId=..` with headers `app_id`, `app_secret` returns `{dhanClientId, dhanClientName, dhanClientUcc, givenPowerOfAttorney, accessToken, expiryTime}`.

### 1.4 Profile: `GET /v2/profile` [Verified, 200, ~0.3-0.55 s]

The docs export has no field table, so the table below is the live response.

| Field | Type | Observed value / format |
|---|---|---|
| `dhanClientId` | string | `"<CLIENT_ID>"` (10 digits) |
| `tokenValidity` | string | `"15/12/2026 19:41"`, format **`dd/MM/yyyy HH:mm` in IST**. This was exactly 24h after the token was minted. |
| `activeSegment` | string | `"E, D, C, M, "`: comma+space separated with a **trailing `", "`**. E=Equity, D=Derivatives, C=Currency, M=Commodity. Split on `,`, trim, drop empties. |
| `ddpi` | string | `"Active"` / `"Deactive"` |
| `mtf` | string | `"Active"` / `"Deactive"` (this account: `Deactive`) |
| `dataPlan` | string | `"Active"`. Data APIs (charts, quotes, feed) need this. |
| `dataValidity` | string | `"2027-01-14 23:59:59.0"` (`yyyy-MM-dd HH:mm:ss.S`, IST) |

Use profile as the startup health check: parse `tokenValidity` and schedule renewal or re-login before it.

### 1.5 Detecting expiry or invalid auth

| Family | Expired/invalid token signal |
|---|---|
| Trading / portfolio REST | HTTP 401, body `{"errorType":"Invalid_Authentication","errorCode":"DH-901","errorMessage":"Client ID or user generated access token is invalid or expired."}` [Docs only: proxy injects a valid token, so not reproducible] |
| Data REST (`/marketfeed/*`, `/charts/*`) | `{"data":{"807":"Access token is expired"},"status":"failed"}` or `808`/`809`/`810` (shape verified with 810 → HTTP 401) |
| WebSocket feeds | Disconnect packet (code 50) with reason `807` (expired), `808` (auth failed), `809` (invalid token) |
| Order-update WS | undocumented; expect the socket to close |

Recommended approach: treat any HTTP 401, `DH-901`, or data codes `807`/`808`/`809` as "token dead". Do not retry; trigger re-auth.

---

## 2. Instrument master (scrip master): [Verified]

Doc: https://docs.dhanhq.co/api/v2/instruments

### 2.1 Files

| File | URL | Size (2026-12-14) | Rows | Cols |
|---|---|---|---|---|
| Compact | `https://images.dhan.co/api-data/api-scrip-master.csv` | 28,425,405 B (~27 MiB), ~3.8 s | 224,590 data rows + header | 16 |
| Detailed | `https://images.dhan.co/api-data/api-scrip-master-detailed.csv` | 38,207,607 B (~36 MiB), ~4.2 s | 224,590 + header | 32 + trailing empty |
| Per segment | `GET https://api.dhan.co/v2/instrument/{exchangeSegment}` (e.g. `NSE_EQ`, `IDX_I`) | NSE_EQ 1.6 MB (10,376 rows), IDX_I 28 KB | | same columns as the detailed file |

- **No auth needed** for any of these. The per-segment URL answers **HTTP 302** to a presigned S3 URL (`s3.ap-south-1.amazonaws.com/dhan-prod-images/api-data/scrip-master_NSE_EQ.csv?...`), so follow redirects.
- Served by CloudFront with `Last-Modified: Mon, 14 Dec 2026 02:50:06 GMT` (≈ 08:20 IST) and an `ETag`. Refresh daily after ~08:30 IST, using `If-None-Match`/`If-Modified-Since`.
- No quoting is used anywhere (0 `"` characters). Commas never appear inside fields, so a plain `split(',')` works. The last line has **no trailing newline**.
- Numbers can appear in scientific notation, e.g. compact `SEM_LOT_UNITS` = `9.99999999E8` for an NSE gold row. Parse lots as `f64`, then convert to `u32`/`u64`.

### 2.2 Compact columns (exact header order)

`SEM_EXM_EXCH_ID,SEM_SEGMENT,SEM_SMST_SECURITY_ID,SEM_INSTRUMENT_NAME,SEM_EXPIRY_CODE,SEM_TRADING_SYMBOL,SEM_LOT_UNITS,SEM_CUSTOM_SYMBOL,SEM_EXPIRY_DATE,SEM_STRIKE_PRICE,SEM_OPTION_TYPE,SEM_TICK_SIZE,SEM_EXPIRY_FLAG,SEM_EXCH_INSTRUMENT_TYPE,SEM_SERIES,SM_SYMBOL_NAME`

| # | Column | Meaning / observed |
|---|---|---|
| 1 | `SEM_EXM_EXCH_ID` | `NSE`, `BSE`, `MCX` |
| 2 | `SEM_SEGMENT` | `E` equity, `D` derivatives, `C` currency, `M` commodity, `I` **index** (undocumented in column table), `G` (6 NSE gold EGR rows; undocumented) |
| 3 | `SEM_SMST_SECURITY_ID` | security ID (integer as text). This is the key for every API. |
| 4 | `SEM_INSTRUMENT_NAME` | `EQUITY`, `INDEX`, `FUTIDX`, `OPTIDX`, `FUTSTK`, `OPTSTK`, `FUTCOM`, `OPTFUT`, `FUTCUR`, `OPTCUR` |
| 5 | `SEM_EXPIRY_CODE` | 0 for non-derivatives |
| 6 | `SEM_TRADING_SYMBOL` | exchange symbol: `RELIANCE`, `M&M`, `NIFTY`, `NIFTY-Dec2026-20000-CE` |
| 7 | `SEM_LOT_UNITS` | float text: `1.0`, `65.0`, `500.0` |
| 8 | `SEM_CUSTOM_SYMBOL` | Dhan display name: `Reliance Industries`, `Nifty 50` |
| 9 | `SEM_EXPIRY_DATE` | `YYYY-MM-DD HH:MM:SS` for derivatives (e.g. `2026-12-22 14:30:00`), `0001-01-01` for indices, empty for equities |
| 10 | `SEM_STRIKE_PRICE` | float. Empty for equity, `-0.01000` for futures. |
| 11 | `SEM_OPTION_TYPE` | `CE`/`PE`/`XX`/empty |
| 12 | `SEM_TICK_SIZE` | **paise** for tradables (`10.0000` = ₹0.10), **rupees** for `INDEX` rows (`0.0500`) |
| 13 | `SEM_EXPIRY_FLAG` | `M`/`W`/`NA`/empty |
| 14 | `SEM_EXCH_INSTRUMENT_TYPE` | NSE E: `ES` (equity shares, 3253), `ETF`, `DBT`, `DEB`, `GB`, `TB`, `MF`, `CB`, `InvITU`, `REIT`, `PTC`, `Other`. `INDEX` for indices. |
| 15 | `SEM_SERIES` | NSE: `EQ`, `BE`, `SM`, `ST`, `N0`... BSE: `A`, `B`, `T`, `X`, `M`... Index: `X` |
| 16 | `SM_SYMBOL_NAME` | exchange company name: `RELIANCE INDUSTRIES LTD` |

### 2.3 Detailed columns (exact header; note the trailing comma)

`EXCH_ID,SEGMENT,SECURITY_ID,ISIN,INSTRUMENT,UNDERLYING_SECURITY_ID,UNDERLYING_SYMBOL,SYMBOL_NAME,DISPLAY_NAME,INSTRUMENT_TYPE,SERIES,LOT_SIZE,SM_EXPIRY_DATE,STRIKE_PRICE,OPTION_TYPE,TICK_SIZE,EXPIRY_FLAG,BRACKET_FLAG,COVER_FLAG,ASM_GSM_FLAG,ASM_GSM_CATEGORY,BUY_SELL_INDICATOR,BUY_CO_MIN_MARGIN_PER,BUY_CO_SL_RANGE_MAX_PERC,BUY_CO_SL_RANGE_MIN_PERC,BUY_BO_MIN_MARGIN_PER,BUY_BO_PROFIT_RANGE_MAX_PERC,BUY_BO_PROFIT_RANGE_MIN_PERC,MTF_LEVERAGE,SM_UPPER_LIMIT,SM_LOWER_LIMIT,SM_FREEZE_QTY,`

How this differs from the documented column table:
- **Missing:** all `SELL_*` columns.
- **Extra:** `SM_UPPER_LIMIT`, `SM_LOWER_LIMIT` (circuit band, rupees), `SM_FREEZE_QTY` (`-1` on BSE). The limits are the **publishing day's session's**: RELIANCE's 1413.10 / 1156.30 in the file read 2026-12-14 (after the close) are the 11th's close 1284.70 ± 10%, rounded inward to the 0.10 tick — not the next session's. Indices carry 0 / 0. The file does not follow a band NSE revises intraday. [Verified against the daily-history fixture]
- **Equity rows:** `UNDERLYING_SECURITY_ID` is empty, and **`UNDERLYING_SYMBOL` holds the trading symbol**.
- **Index rows:** `ISIN` is `NA`, and `UNDERLYING_SECURITY_ID` equals the own ID.
- `EXPIRY_FLAG` is `NA` for equities.
- `MTF_LEVERAGE` is a float, e.g. `4.545455`.

### 2.4 Mapping rules

Annexure exchange segments (https://docs.dhanhq.co/api/v2/annexure#exchange-segment):

| API string | Feed numeric code | CSV (`EXCH`,`SEGMENT`) |
|---|---|---|
| `IDX_I` | 0 | (`NSE`\|`BSE`, `I`) |
| `NSE_EQ` | 1 | (`NSE`, `E`) |
| `NSE_FNO` | 2 | (`NSE`, `D`) |
| `NSE_CURRENCY` | 3 | (`NSE`, `C`) |
| `BSE_EQ` | 4 | (`BSE`, `E`) |
| `MCX_COMM` | 5 | (`MCX`, `M`) |
| `BSE_CURRENCY` | 7 | (`BSE`, `C`) |
| `BSE_FNO` | 8 | (`BSE`, `D`) |

Codes 3 and 7 come only from SDK `marketfeed.py:20-28,311-323`; the Annexure omits the currency segments.

**NSE/BSE equity ticker → security ID** (compact file):
`SEM_EXM_EXCH_ID == "NSE"` (or `"BSE"`) && `SEM_SEGMENT == "E"` && `SEM_INSTRUMENT_NAME == "EQUITY"` && `SEM_TRADING_SYMBOL == ticker` && `SEM_EXCH_INSTRUMENT_TYPE == "ES"` (add `"ETF"` if you want ETFs).

The `ES` filter is **required**. Without it, `SEM_TRADING_SYMBOL` is **not unique** within NSE E: `MOTHERSON` matches both 4204 (ES/EQ) and 25510 (DEB, an NCD), and `ELECTCAST` matches 928 (ES) and 18116 (CB warrant). BSE trading symbols were unique in this file. Then exchangeSegment = `NSE_EQ` / `BSE_EQ`.

Symbols with `&` and `-` appear verbatim (`M&M`, `BAJAJ-AUTO`), so no escaping is needed.

**Verified rows (compact):**
```
NSE,E,2885,EQUITY,0,RELIANCE,1.0,Reliance Industries,,,,10.0000,NA,ES,EQ,RELIANCE INDUSTRIES LTD
NSE,E,2031,EQUITY,0,M&M,1.0,Mahindra & Mahindra,,,,10.0000,NA,ES,EQ,MAHINDRA & MAHINDRA LTD
NSE,E,16669,EQUITY,0,BAJAJ-AUTO,1.0,Bajaj Auto,,,,100.0000,NA,ES,EQ,BAJAJ AUTO LIMITED
BSE,E,500325,EQUITY,0,RELIANCE,1.0,Reliance Industries,,,,5.0000,NA,ES,A,RELIANCE INDUSTRIES LTD.
BSE,E,500520,EQUITY,0,M&M,1.0,Mahindra & Mahindra,,,,5.0000,NA,ES,A,MAHINDRA & MAHINDRA LTD.
BSE,E,532977,EQUITY,0,BAJAJ-AUTO,1.0,Bajaj Auto,,,,5.0000,NA,ES,A,BAJAJ AUTO LTD.
NSE,I,13,INDEX,0,NIFTY,1.0,Nifty 50,0001-01-01,,XX,0.0500,,INDEX,X,NIFTY
NSE,I,25,INDEX,0,BANKNIFTY,1.0,Nifty Bank,0001-01-01,,XX,0.0500,,INDEX,X,BANKNIFTY
NSE,I,5,INDEX,0,NIFTY SMALLCAP 100,1.0,NIFTY Smallcap 100,0001-01-01,,XX,0.0500,,INDEX,X,NIFTY SMALLCAP 100
NSE,I,21,INDEX,0,INDIA VIX,1.0,India VIX,0001-01-01,,XX,0.0500,,INDEX,X,INDIA VIX
BSE,I,51,INDEX,0,SENSEX,1.0,Sensex,0001-01-01,,XX,0.0100,,INDEX,X,SENSEX
```
**Verified rows (detailed):**
```
NSE,E,2885,INE002A01018,EQUITY,,RELIANCE,RELIANCE INDUSTRIES LTD,Reliance Industries,ES,EQ,1.0,,,,10.0000,NA,N,N,N,NA,A,0,0,0.00,0,0,0.00,4.545455,1413.1000,1156.3000,67662,
NSE,E,2031,INE101A01026,EQUITY,,M&M,MAHINDRA & MAHINDRA LTD,Mahindra & Mahindra,ES,EQ,1.0,,,,10.0000,NA,N,N,N,NA,A,0,0,0.00,0,0,0.00,4.347826,3828.0000,3132.0000,28601,
NSE,I,13,NA,INDEX,13,NIFTY,NIFTY,Nifty 50,INDEX,NA,1.0,0001-01-01,,XX,0.0500,N,N,N,N,NA,A,0,0,0,0,0,0,0,0.0000,0.0000,0,
NSE,I,21,NA,INDEX,21,INDIA VIX,INDIA VIX,India VIX,INDEX,NA,1.0,0001-01-01,,XX,0.0500,N,N,N,N,NA,A,0,0,0,0,0,0,0,0.0000,0.0000,0,
```

**Indices.** Segment `IDX_I`, instrument `INDEX`. Identify them by `SEM_TRADING_SYMBOL`, **not** by the human name:

| Human name | `SEM_TRADING_SYMBOL` | `SEM_CUSTOM_SYMBOL` | Security ID |
|---|---|---|---|
| NIFTY 50 | `NIFTY` | `Nifty 50` | **13** |
| NIFTY BANK | `BANKNIFTY` | `Nifty Bank` | **25** |
| NIFTY SMALLCAP 100 | `NIFTY SMALLCAP 100` | `NIFTY Smallcap 100` | **5** |
| INDIA VIX | `INDIA VIX` | `India VIX` | **21** |
| NIFTY FIN SERVICE | `FINNIFTY` | `Finnifty` | 27 |
| NIFTY MIDCAP SELECT | `MIDCPNIFTY` | | 442 |
| SENSEX (BSE) | `SENSEX` | `Sensex` | 51 |

**Index futures (`FUTIDX`)** [Verified 2026-12-15, rows read from the lists]. Compact: `NSE,D,58875,FUTIDX,0,NIFTY-Dec2026-FUT,65.0,NIFTY DEC FUT,2026-12-29 14:30:00,-0.01000,XX,10.0000,M,FUT,,` (BSE's: `BSE,D,1145756,FUTIDX,0,SENSEX-Dec2026-FUT,20.0,SENSEX DEC  FUT,2026-12-31 15:30:00,…,FUTIDX,,BSXFUT`). Detailed: `UNDERLYING_SYMBOL` is `NIFTY`/`BANKNIFTY`/`SENSEX`/`BANKEX`, `SM_EXPIRY_DATE` a bare date (`2026-12-29`), `SYMBOL_NAME` `NIFTY-Dec2026-FUT` on NSE but `BSXFUT` on BSE, and the futures carry price bands and a freeze quantity. The expiry time in the compact file (14:30 NSE, 15:30 BSE) means nothing: the date is used. Three monthly contracts are listed per underlying (no weekly futures); NIFTY's Jan 2027 expires Monday the 25th (holiday shift), so expiries are read, never computed. Ticks are paise (`10.0000` = ₹0.10 NIFTY, `20.0000` = ₹0.20 BANKNIFTY, `5.0000` = ₹0.05 SENSEX/BANKEX). Lots change between contracts (SENSEX Dec 20, Jan 25). BSE's SENSEX is `IDX_I` 51 and BANKEX `IDX_I` 69. The terminal's continuous markets and their roll (15:30 IST on the expiry date) are in `dhan/instruments.rs`; daily history for them asks `instrument: FUTIDX, expiryCode: 0` on the front contract's id (unverified live: whether that answer is Dhan's continuous series or the contract's own); intraday takes no `expiryCode`, so it is the contract's own bars.

There are 120 NSE and 71 BSE index rows. Note that `NIFTY SMALLCAP 250` (3), `NIFTY SMALLCAP 50` (22) and `NIFTY MIDSMALLCAP 400` (7) also exist, so match exact strings. No row has the literal symbol `NIFTY 50`. I recommend hard-coding the IDs of the core indices and asserting them against the CSV at load.

---

## 3. Historical data: [Verified]

Docs:
- https://docs.dhanhq.co/api/v2/historical-data/get-daily-historical
- https://docs.dhanhq.co/api/v2/historical-data/get-intraday-historical

### 3.1 Endpoints and request body

| | Daily | Intraday |
|---|---|---|
| Method / URL | `POST https://api.dhan.co/v2/charts/historical` | `POST https://api.dhan.co/v2/charts/intraday` |
| `securityId` | string (int also accepted) | string (int accepted) |
| `exchangeSegment` | `NSE_EQ`,`NSE_FNO`,`BSE_EQ`,`BSE_FNO`,`MCX_COMM`,`IDX_I` | same |
| `instrument` | `EQUITY`, `INDEX`, `FUTIDX`, `OPTIDX`, `FUTSTK`, `OPTSTK`, `FUTCOM`, `OPTFUT` | same |
| `expiryCode` | int 0/1/2/3 (derivatives; optional) | n/a |
| `interval` | n/a | `"1"`,`"5"`,`"15"`,`"25"`,`"60"` (string per docs; JSON int `5` also accepted) |
| `oi` | bool (`false`) or string `"false"`. Both accepted. | same |
| `fromDate` | `YYYY-MM-DD` | `YYYY-MM-DD` or `YYYY-MM-DD HH:MM:SS` (IST) |
| `toDate` | `YYYY-MM-DD`, **exclusive** | `YYYY-MM-DD`, **inclusive of that day** (see 3.3) |
| `client-id` header | not required | not required |

Example (verified):
```json
POST /v2/charts/intraday
{"securityId":"2885","exchangeSegment":"NSE_EQ","instrument":"EQUITY","interval":"5","oi":false,"fromDate":"2026-12-08","toDate":"2026-12-15"}
```

### 3.2 Response format (both endpoints)

The response is column-oriented: an object of parallel arrays.
```json
{"open":[1329.9,...],"high":[...],"low":[...],"close":[...],"volume":[529170.0,...],"timestamp":[1.7967015E9,...]}
```
- Arrays are equal length, sorted ascending by time.
- `open_interest` is present **only when `oi: true`** (then `[0.0, ...]` for equity). It is absent otherwise.
- **All values are JSON floats.** `timestamp` is serialised like a Java double, so `1.7967015E9` is exact: 1796701500. `volume` looks like `529170.0` or `2.3141171E7`. Parse as `f64`, then round to `i64`/`u64`.
- `timestamp` is **Unix epoch seconds (UTC-based, true epoch)**. Converted to IST it gives the **candle open time**: the first 5-min candle is `1796701500` = 2026-12-08 **09:15:00 IST**.
- **Daily** timestamps are **00:00 IST** of the trading day, i.e. 18:30 UTC of the previous calendar date. Example: `1796668200` = 2026-12-08 00:00 IST.
- Empty result (weekend, holiday, bad securityId, too far back): HTTP 200 with `{"open":[],"high":[],"low":[],"close":[],"volume":[],"timestamp":[]}`.

### 3.3 Range semantics (verified)

| Request | Result |
|---|---|
| intraday `2026-12-10` → `2026-12-11` | candles for **both** 12-10 and 12-11 (`toDate` inclusive) |
| intraday `2026-12-10` → `2026-12-10` | 75 candles of 12-10 |
| intraday 90-day span (`2026-09-15`→`2026-12-14`, `2026-09-14`→`2026-12-13`, `2026-09-16`→`2026-12-15`) | OK |
| intraday 91+ days (`2026-09-15`→`2026-12-15`) | **HTTP 400** `{"errorType":"Input_Exception","errorCode":"DH-905","errorMessage":"Data for Intraday Charts can be fetched for 90 days at a time"}` |
| daily `2026-12-08` → `2026-12-11` | 12-08, 12-09, 12-10 (`toDate` **exclusive**) |
| daily `1990-01-01` → `2026-12-15` (RELIANCE) | 6202 candles, 2002-01-01 … 2026-12-11. There is no span limit on daily. NIFTY (IDX_I 13) goes from 2006-01-02. |
| daily `fromDate:"14-12-2026"` | HTTP 400 DH-905 "Missing required fields, bad values for parameters etc." |

Datetime `fromDate`/`toDate` behaviour is **inconsistent**:
- `2026-12-11 13:00:00` → `2026-12-11 14:00:00` returned candles 13:05 … 13:55 (both ends exclusive).
- `2026-12-14 09:30:00` → `2026-12-14 09:45:00` returned 09:30 … 15:25 (from inclusive, **toDate ignored**).

**Recommendation:** send date-only ranges and filter client-side.

**How far back (intraday):** the docs say "last 5 years". In practice RELIANCE 60-min had data from **2018-01-01**, while 2017, 2015 and 2012 ranges came back empty. Daily goes back to inception (RELIANCE 2002, NIFTY 2006).
Re-checked 2026-12-15 with 5-min: RELIANCE and NIFTY (IDX_I 13) **5-min bars begin on 2017-04-03 09:15 IST**: `2017-03-01`→`2017-05-29` returned bars from 04-03 on, `2017-01-01`→`2017-03-31`, 2016 and 2015 windows came back empty (HTTP 200, empty arrays). TCS daily begins at its listing, 2004-08-25. The backfill walks back window by window and stops at the first empty window, or the first whose bars start more than ten days after its `fromDate`.

**Adjustment (verified 2026-12-15):** both daily and intraday history are **back-adjusted in price, as of the day they are fetched**, for splits, bonuses and demergers, rounded to the paisa; **volumes are not adjusted**.
- RELIANCE 1:1 bonus, ex 2024-10-28: daily 2024-10-25 C=1327.85 (NSE's bhavcopy close 2655.70, halved); the next day 1334.35, no step. 5-min bars of 2024-10-25 are at ~1330 too. Volumes 7.9–12 M before, 19.8 M on 11-04: raw.
- RELIANCE 1:1 bonus, ex 2017-09-07: daily 367.87 → 367.33 → 367.78 through it (prices also scaled for the 2023 Jio Financial demerger: ~0.9 of the bonus-adjusted close).
- TATASTEEL (3499) 1:10 split, ex 2022-07-28: 95.94 → 100.35, but volume 5,255,902 → 137,156,107. HDFCBANK (1333) 1:2 split, ex 2019-09-19: 550.53 → 599.80, volume not doubled.
- So the daily bars before the bhavcopy's (server `dhan_daily.rs`) are scaled at the join to the bhavcopy's adjusted series by the overlap days' median close ratio, and the volumes by the inverse of the splits and bonuses known after the join.

### 3.4 Candle grid (NSE equity, verified 2026-12-14)

| Interval | Candles/day | First | Last |
|---|---|---|---|
| 1 | 375 | 09:15 | 15:29 |
| 5 | 75 | 09:15 | 15:25 |
| 15 | 25 | 09:15 | 15:15 |
| 25 | 15 | 09:15 | 15:05 |
| 60 | 7 | 09:15 | 15:15 (last one covers 15:15–15:30) |

Older notes:
- Older data (Dec 2021) sometimes includes a **15:30** candle (608 instead of 600 5-min candles over 8 days).
- Undocumented `interval:"3"` returned 3-min candles (125/day). `"7"` was accepted silently with HTTP 200. Validate the interval client-side and do not rely on undocumented values.

### 3.5 Real results asked for

**RELIANCE (NSE_EQ 2885), 5-min, last 5 trading days** (`fromDate 2026-12-08`, `toDate 2026-12-15`):
- HTTP 200 in **0.35 s**, 18,323 bytes, 375 candles = 5 days × 75 (12-08, 12-09, 12-10, 12-11, 12-14), each day 09:15–15:25 IST.
- First rows: `1796701500 → 2026-12-08 09:15 IST O 1329.9 H 1337.8 L 1329.9 C 1332.8 V 529170`, then 09:20 `1332.8/1333.5/1331.5/1331.9 V 220360`.
- Last row: `1797242100 → 2026-12-14 15:25 IST O 1281.2 H 1283.0 L 1280.5 C 1281.9 V 403521`.

**90-day max:** 1-min, `2026-09-15` → `2026-12-14`. HTTP 200 in **0.74 s**, **1,077,473 bytes**, 22,105 candles over 62 trading days, last candle 2026-12-14 15:29.

**Forming/current-day candle:**
- The calls were made after the close, so a live forming equity candle could not be observed. Today's (12-14) equity intraday candles **were** fully available at 19:45 IST, and the last candle was the 15:25 one with no partial bucket.
- For **indices**, the series ended with an extra candle at **19:45 IST** (O=H=L=C=25931.5 for NIFTY, V=0) whose bucket matches the latest index tick time (quote `last_trade_time` 19:45:23). This strongly suggests the API **does include the current, still-forming bucket** built from the latest tick. Treat the last candle of today as possibly partial during market hours. Unverified during live hours.
- **Daily** data for today (12-14) was **not** yet available at 19:45 IST, even with `toDate=2026-12-15`. The last daily candle was 12-11. Build today's daily bar from intraday or quotes.

**Daily vs aggregated intraday differ:**
- Daily close is the official exchange close, and daily volume includes the post-close session. Example for 12-08: daily C=1327.1, V=23,141,171, while the 5-min aggregate gives C=1322.1, V=21,563,352.
- Do not expect daily candles to equal resampled intraday.

### 3.6 Limits

Data APIs: **5 req/s, 100,000 req/day** (doc table). Release notes v2.2 say "No rate limits on minute/hourly timeframes", which is ambiguous. No 429 was hit at ~2-3 req/s with chart calls.

---

## 4. Market quote REST (LTP / OHLC / Quote): [Verified]

Doc: https://docs.dhanhq.co/api/v2/market-quote

| Endpoint | Method | Returns |
|---|---|---|
| `https://api.dhan.co/v2/marketfeed/ltp` | POST | `last_price` |
| `https://api.dhan.co/v2/marketfeed/ohlc` | POST | `last_price`, `ohlc{open,close,high,low}` |
| `https://api.dhan.co/v2/marketfeed/quote` | POST | full quote + 5-level depth |

Headers: `access-token`, **`client-id` (required)**, `Content-Type: application/json`.

Body: a map from segment to an **array of integer** security IDs, e.g. `{"NSE_EQ":[2885,2031],"BSE_EQ":[500325],"IDX_I":[13,25,5,21]}`.
- `IDX_I` works even though the docs only list NSE_EQ/NSE_FNO/BSE_EQ.
- **String IDs** (`["2885"]`) get HTTP 400 `{"data":{"814":"Invalid Request"},"status":"failed"}`.

Limits:
- **≤ 1000 instruments per request.** 1001 gets HTTP 400 `{"data":{"804":"Requested Number of SecurityId Limit exceeded,should be less than or equal to 1000"},"status":"failed"}`. 1000 got 200 (27.5 KB).
- **1 request/second across all three endpoints.** The 2nd call within ~0.3 s got **HTTP 429** `{"data":{"805":"Too many requests. Further requests may result in the user being blocked."},"status":"failed"}`. Pace at ≥ 1.1 s.

Response envelope: `{"data":{"<SEGMENT>":{"<secId as string>":{...}}},"status":"success"}`. Missing or invalid IDs are just absent. Latency is ~0.3 s.

LTP live: `{"data":{"NSE_EQ":{"2885":{"last_price":1283.7}},"IDX_I":{"13":{"last_price":25931.5},"21":{"last_price":14.97}, ...}},"status":"success"}`. Numbers may be integer-valued JSON (`1284`, not `1284.0`), so deserialize as `f64`.

Quote fields (live, NSE_EQ 2885):

| Field | Type | Notes |
|---|---|---|
| `last_price` | number | |
| `last_quantity` | int | |
| `last_trade_time` | string | `"14/12/2026 15:59:46"`, i.e. `dd/MM/yyyy HH:mm:ss` IST |
| `average_price` | number | VWAP; 0 for indices |
| `volume` | int | |
| `buy_quantity`, `sell_quantity` | int | total pending |
| `oi`, `oi_day_high`, `oi_day_low` | int | |
| `net_change` | number | `last_price - ohlc.close` |
| `upper_circuit_limit`, `lower_circuit_limit` | number | 0 for indices |
| `52_week_high`, `52_week_low` | number | key starts with a digit, so in Rust use `#[serde(rename="52_week_high")]`. BSE RELIANCE showed `52_week_low: 0` (data quirk) and indices show 0. |
| `ohlc` | `{open, close, high, low}` | see note |
| `depth` | `{buy:[{quantity,orders,price}×5], sell:[...×5]}` | zeros after market |

`ohlc.close` semantics: the docs imply previous close. After the close (19:45 IST), NSE_EQ and IDX_I showed `close == last_price` and `net_change: 0`, i.e. today's close, while BSE_EQ still showed the previous close (`net_change 1.8`). Prefer the WebSocket PrevClose packet (code 6) or the daily candle for previous close.

---

## 5. Live market feed WebSocket: [Docs only, unverified against live]

Docs:
- https://docs.dhanhq.co/api/v2/live-market-feed
- Annexure https://docs.dhanhq.co/api/v2/annexure#feed-request-code

SDK: `marketfeed.py`.

### 5.1 Connection

```
wss://api-feed.dhan.co?version=2&token=<ACCESS_TOKEN>&clientId=<CLIENT_ID>&authType=2
```
- Auth is query-string only, with no headers or login message. The SDK builds this URL exactly (`marketfeed.py:155`).
- Never log the URL, because it contains the token.

Limits:
- **5 connections per user.** A 6th connection disconnects the **oldest** one with code `805`.
- **5000 instruments per connection** (so 25,000 per user).
- **≤ 100 instruments per subscribe message.** Send multiple messages if you need more.
- Global-stocks docs add that more than 10 repeated invalid connection attempts may temporarily block the IP. Assume the same applies here and back off on auth failures.

Keepalive:
- The server sends a WS **ping every 10 s**. The client must answer with pong; tokio-tungstenite does this automatically if you keep reading the stream.
- If there is no response for **> 40 s**, the server closes the socket.
- The SDK additionally sends client pings (`marketfeed.py:171`).

### 5.2 Requests (JSON text frames)

```json
{"RequestCode":15,"InstrumentCount":2,"InstrumentList":[{"ExchangeSegment":"NSE_EQ","SecurityId":"1333"},{"ExchangeSegment":"BSE_EQ","SecurityId":"532540"}]}
```

| RequestCode | Action |
|---|---|
| 11 | Connect feed (Annexure; not needed with v2 query auth) |
| 12 | Disconnect feed: `{"RequestCode":12}` |
| 15 / 16 | Subscribe / Unsubscribe **Ticker** |
| 17 / 18 | Subscribe / Unsubscribe **Quote** |
| 19 / 20 | Depth (legacy, SDK constant `Depth = 19`; deprecated in v2.0, "replaced with FULL") |
| 21 / 22 | Subscribe / Unsubscribe **Full** |
| 23 / 25 | Subscribe / Unsubscribe full market depth (20/200-depth sockets only) |

- `SecurityId` is a **string**. `ExchangeSegment` is the **string** enum (`IDX_I`, `NSE_EQ`, ...).
- Unsubscribe = subscribe code + 1, with the same body (SDK `marketfeed.py:610`).

### 5.3 Binary responses: little-endian, packed (no padding)

The header (8 bytes) is the same on all packets:

| Offset | Type | Field |
|---|---|---|
| 0 | u8 | Feed response code |
| 1–2 | i16 LE (SDK reads `u16`) | message length. The docs say "of the entire payload packet"; it is unverified whether this includes the header, so use the fixed sizes below. |
| 3 | u8 | exchange segment numeric (0 IDX_I, 1 NSE_EQ, 2 NSE_FNO, 3 NSE_CURRENCY, 4 BSE_EQ, 5 MCX_COMM, 7 BSE_CURRENCY, 8 BSE_FNO) |
| 4–7 | i32 LE (SDK `u32`) | security ID |

SDK struct format: `'<BHBI'`.

Response codes and fixed packet sizes:

| Code | Packet | Total bytes | SDK unpack |
|---|---|---|---|
| 1 | Index packet | **undocumented layout**. The SDK ignores code 1 (`process_data` has no branch). Treat it as ticker-like if the length is 16; log and skip otherwise. | n/a |
| 2 | Ticker | 16 | `<BHBIfI` |
| 3 | Market depth (legacy) | 112 | `<BHBIf100s` |
| 4 | Quote | 50 | `<BHBIfHIfIIIffff` |
| 5 | OI | 12 | `<BHBII` |
| 6 | Prev close | 16 | `<BHBIfI` |
| 7 | Market status | 8 (header only per SDK) | `<BHBI` |
| 8 | Full | 162 | `<BHBIfHIfIIIIIIffff100s` |
| 50 | Feed disconnect | 10 | `<BHBIH` |

**Ticker (2)**:

| Off | Type | Field |
|---|---|---|
| 8 | f32 | LTP |
| 12 | i32 | LTT (epoch s) |

**Prev close (6)**: sent once on subscribe, in any mode.

| Off | Type | Field |
|---|---|---|
| 8 | f32 | previous day close |
| 12 | i32 | previous day OI |

**Quote (4)**:

| Off | Type | Field |
|---|---|---|
| 8 | f32 | LTP |
| 12 | i16 (SDK `u16`) | last traded qty |
| 14 | i32 | LTT epoch |
| 18 | f32 | ATP (avg trade price) |
| 22 | i32 | volume |
| 26 | i32 | total sell qty |
| 30 | i32 | total buy qty |
| 34 | f32 | day open |
| 38 | f32 | day close (only post market close) |
| 42 | f32 | day high |
| 46 | f32 | day low |

**OI (5)**: sent alongside Quote subscriptions.

| Off | Type | Field |
|---|---|---|
| 8 | i32 | open interest |

**Full (8)**:

| Off | Type | Field |
|---|---|---|
| 8 | f32 | LTP |
| 12 | i16 (u16) | LTQ |
| 14 | i32 | LTT |
| 18 | f32 | ATP |
| 22 | i32 | volume |
| 26 | i32 | total sell qty |
| 30 | i32 | total buy qty |
| 34 | i32 | OI |
| 38 | i32 | OI day high (NSE_FNO only) |
| 42 | i32 | OI day low (NSE_FNO only) |
| 46 | f32 | day open |
| 50 | f32 | day close (post-close only) |
| 54 | f32 | day high |
| 58 | f32 | day low |
| 62–161 | 5 × 20 B | depth |

Each depth level is 20 bytes:

| Off | Type | Field |
|---|---|---|
| 0 | i32 | bid qty |
| 4 | i32 | ask qty |
| 8 | i16 | bid orders |
| 10 | i16 | ask orders |
| 12 | f32 | bid price |
| 16 | f32 | ask price |

The SDK reads this as `<IIHHff>` (unsigned).

**Market status (7)**: the docs give no payload. The SDK unpacks only the 8-byte header and returns the string "Markets Open" (`marketfeed.py:440-444`). Treat the payload as unknown and log the raw bytes.

**Disconnect (50)**:

| Off | Type | Field |
|---|---|---|
| 8 | i16 (u16) | reason code |

Reason codes (Annexure "Data API Error"):

| Code | Meaning |
|---|---|
| 800 | internal |
| 804 | instruments over limit |
| 805 | too many connections/requests |
| 806 | Data APIs not subscribed |
| 807 | token expired |
| 808 | auth failed |
| 809 | token invalid |
| 810 | client ID invalid |
| 811 | invalid expiry date |
| 812 | invalid date format |
| 813 | invalid securityId |
| 814 | invalid request |

Implementation notes and unverified points:
- **Prices are `f32`.** Round to the instrument tick: (CSV tick ÷ 100) for tradables, the tick as-is for indices. For example, RELIANCE 1283.7 as f32 is 1283.69995...
- **LTT epoch base is unverified.** The SDK formats LTT with `datetime.fromtimestamp(x, timezone.utc).strftime('%H:%M:%S')` (`marketfeed.py:521-523`) and presents that as the trade time. That only makes sense if Dhan's feed LTT is an **"IST-wall-clock epoch"** (seconds since 1970-01-01 00:00 *IST*, i.e. 19,800 s ahead of true UTC epoch). This is widely reported for Dhan's feed. REST chart timestamps, by contrast, are **true** epoch (verified). Before trusting LTT, compare it with the wall clock on the first live tick: if `ltt - now_utc ≈ +19800`, subtract 19800.
- **Frame batching is unverified.** The SDK assumes one packet per WS frame. The 20/200-depth docs say packets are **stacked** in one message. Write a loop parser: read code at `buf[off]`, take the size from the fixed table (fallback: the length field), advance, and stop on unknown code or size 0.
- When subscribing an instrument you also get Prev Close (6). Quote subscriptions also produce OI (5).

### 5.4 20-level depth: [Docs only]

- Connect: `wss://depth-api-feed.dhan.co/twentydepth?token=..&clientId=..&authType=2`.
- Scope: NSE_EQ and NSE_FNO only. Up to **50 instruments per connection**, all of which may go in one message.
- Subscribe: `{"RequestCode":23,"InstrumentCount":n,"InstrumentList":[{"ExchangeSegment":"NSE_EQ","SecurityId":"1333"}]}`.
- Unsubscribe: `25` with the same body.
- **The header is 12 bytes and ordered differently** from the main feed:

  | Off | Type | Field |
  |---|---|---|
  | 0–1 | i16 | message length |
  | 2 | u8 | response code: **41 = Bid (buy)**, **51 = Ask (sell)**, 50 = disconnect |
  | 3 | u8 | exchange segment |
  | 4–7 | i32 | security ID |
  | 8–11 | u32 | sequence (ignore) |

  SDK format: `'<hBBiI'` (`fulldepth.py:217`).
- Body: 20 × 16-byte levels, total packet 332 bytes. Each level:

  | Off | Type | Field |
  |---|---|---|
  | 0 | **f64** | price |
  | 8 | u32 | qty |
  | 12 | u32 | orders |

- Packets for several instruments are stacked in one WS message: bid then ask per instrument.
- Disconnect: the docs say header + i16 code at offset 12. The SDK instead reads the u32 at offset 8 (`fulldepth.py:363`). Ambiguous.
- 200-level variant: `wss://full-depth-api.dhan.co/twohundreddepth?...`, **1 instrument per connection**. Subscribe with `{"RequestCode":23,"ExchangeSegment":"NSE_EQ","SecurityId":"1333"}`. Header bytes 8–11 hold the **number of rows** to read.
- The doc page shows disconnect as `{"RequestCode":11}`, while the SDK sends 12. Use 12 and expect the close.
- Implemented in `crates/brokers/src/dhan/depth.rs` (both disconnect layouts read; 200-level rows from bytes 8–11, else the length field); the heatmap built on it is docs/phase-a/heatmap.md.

---

## 6. Account (read-only): [Verified] (field names; amounts not recorded)

Doc: https://docs.dhanhq.co/api/v2/funds , https://docs.dhanhq.co/api/v2/portfolio , https://docs.dhanhq.co/api/v2/orders

### 6.1 Fund limits: `GET /v2/fundlimit`

Verified: HTTP 200, ~0.33 s. Returns an object:

| Field | Type |
|---|---|
| `dhanClientId` | string |
| `availabelBalance` | f64. **The typo is on the wire** (verified). |
| `sodLimit` | f64 |
| `collateralAmount` | f64 |
| `receiveableAmount` | f64 (typo on the wire) |
| `utilizedAmount` | f64 |
| `blockedPayoutAmount` | f64 |
| `withdrawableBalance` | f64 |

### 6.2 Positions: `GET /v2/positions`

Verified: HTTP 200, `[]` when flat (an empty array, not an error). Element fields (docs):

| Field | Type |
|---|---|
| `dhanClientId` | string |
| `tradingSymbol` | string |
| `securityId` | string |
| `positionType` | `LONG` / `SHORT` / `CLOSED` |
| `exchangeSegment` | string enum |
| `productType` | `CNC` / `INTRADAY` / `MARGIN` / `MTF` |
| `buyAvg` | f64 |
| `buyQty` | int |
| `costPrice` | f64 |
| `sellAvg` | f64 |
| `sellQty` | int |
| `netQty` | int |
| `realizedProfit` | f64 |
| `unrealizedProfit` | f64 |
| `rbiReferenceRate` | f64 |
| `multiplier` | int |
| `carryForwardBuyQty`, `carryForwardSellQty` | int |
| `carryForwardBuyValue`, `carryForwardSellValue` | f64 |
| `dayBuyQty`, `daySellQty` | int |
| `dayBuyValue`, `daySellValue` | f64 |
| `drvExpiryDate` | string |
| `drvOptionType` | `CALL` / `PUT` |
| `drvStrikePrice` | f64 |
| `crossCurrency` | bool |

### 6.3 Holdings: `GET /v2/holdings`

Verified: HTTP 200, array. Live element keys:

| Field | Type / note |
|---|---|
| `exchange` | string. Observed **`"ALL"`** (enum `NSE`/`BSE`/`MCX`/`ALL`). |
| `tradingSymbol` | string |
| `securityId` | string. The **NSE** id for an `ALL` holding (verified: 11006 = NSE LIQUIDBEES). |
| `isin` | string |
| `totalQty` | int |
| `dpQty` | int |
| `t1Qty` | int |
| `mtf_t1_qty` | int (**snake_case**) |
| `mtf_qty` | int (**snake_case**) |
| `availableQty` | int |
| `collateralQty` | int |
| `avgCostPrice` | f64 |
| `lastTradedPrice` | f64 |

With no holdings, some Dhan versions return an error (`DH-907`) rather than `[]`. Unverified; handle both.

### 6.4 Trade book: `GET /v2/trades`

Verified: `[]`. Element fields (docs):

| Field | Type |
|---|---|
| `dhanClientId` | string |
| `orderId` | string |
| `exchangeOrderId` | string |
| `exchangeTradeId` | string |
| `transactionType` | `BUY` / `SELL` |
| `exchangeSegment` | string enum |
| `productType` | string enum |
| `orderType` | `LIMIT` / `MARKET` / `STOP_LOSS` / `STOP_LOSS_MARKET` |
| `tradingSymbol` | string |
| `customSymbol` | string |
| `securityId` | string |
| `tradedQuantity` | int |
| `tradedPrice` | f64 |
| `createTime`, `updateTime`, `exchangeTime` | string `YYYY-MM-DD HH:MM:SS` IST |
| `drvExpiryDate` | string |
| `drvOptionType` | string |
| `drvStrikePrice` | f64 |

Related endpoints:
- `GET /v2/trades/{order-id}`: trades for one order.
- `GET /v2/trades/{from-date}/{to-date}/{page}`: Trade History (docs "Trade History" section; not called).

### 6.5 Order book: `GET /v2/orders`

Verified: `[]`. Fields:

| Field | Type / note |
|---|---|
| `dhanClientId` | string |
| `orderId` | string |
| `exchangeOrderId` | string |
| `correlationId` | string |
| `orderStatus` | string enum |
| `transactionType` | `BUY` / `SELL` |
| `exchangeSegment` | string enum |
| `productType` | string enum |
| `orderType` | string enum |
| `validity` | string enum |
| `tradingSymbol` | string |
| `securityId` | string |
| `quantity` | int |
| `disclosedQuantity` | int |
| `price` | f64 |
| `triggerPrice` | f64 |
| `afterMarketOrder` | bool |
| `boProfitValue`, `boStopLossValue` | f64 |
| `legName` | string |
| `createTime`, `updateTime`, `exchangeTime` | string, IST `YYYY-MM-DD HH:MM:SS` |
| `drvExpiryDate`, `drvOptionType`, `drvStrikePrice` | |
| `omsErrorCode`, `omsErrorDescription` | string |
| `algoId` | string |
| `remainingQuantity` | int |
| `averageTradedPrice` | number. The docs say "integer"; treat as f64. |
| `filledQty` | int |

Related endpoints:
- `GET /v2/orders/{order-id}`
- `GET /v2/orders/external/{correlation-id}`

### 6.6 Other read-only calls observed

| Call | Result |
|---|---|
| `GET /v2/killswitch` (status) | `{"dhanClientId":"<CLIENT_ID>","killSwitchStatus":""}`. Empty string when never set; the docs list `ACTIVE`/`INACTIVE`. |
| `GET /v2/ip/getIP` | HTTP **200** with a JSON **array** `[{"message":"Something went wrong","status":"ERROR"}]` when no static IP is configured. The docs promise `{primaryIP, secondaryIP, modifyDatePrimary, modifyDateSecondary}`. Handle both shapes. |

---

## 7. Orders (later phases): [Docs only, NOT called]

Doc: https://docs.dhanhq.co/api/v2/orders , https://docs.dhanhq.co/api/v2/super-order , https://docs.dhanhq.co/api/v2/conditional-triggers , https://docs.dhanhq.co/api/v2/traders-control , https://docs.dhanhq.co/api/v2/order-update , https://docs.dhanhq.co/api/v2/postback

### 7.1 Static IP

All order placement, modification and cancellation APIs require a whitelisted static IP, per SEBI since v2.4. This covers:
- `/orders` (POST, PUT, DELETE)
- `/orders/slicing`
- `/super/orders*`
- `/forever/orders*`
- `/alerts/orders*`
- `/positions/convert`
- `DELETE /positions` (exit all)
- `POST /killswitch`

Reads (order book, trades, portfolio, data) do **not** need it.

How to set it up:
- Use the web.dhan.co DhanHQ APIs section, or the APIs below.
- One unique IP per individual, with a primary and a secondary.
- An IP **cannot be changed for 7 days** after it is set.
- IPv4 and IPv6 are accepted.

| Method | URL | Body |
|---|---|---|
| POST | `/v2/ip/setIP` | `{"dhanClientId","ip","ipFlag":"PRIMARY"\|"SECONDARY"}` returns `{message,status}` |
| PUT | `/v2/ip/modifyIP` | same body; only within the modification window |
| GET | `/v2/ip/getIP` | `{modifyDateSecondary, secondaryIP, modifyDatePrimary, primaryIP}` (see 6.6 for the live quirk) |

### 7.2 Place order: `POST /v2/orders`

Response: `{"orderId": "...", "orderStatus": "TRANSIT|PENDING|..."}`. A `correlationId` is echoed in the book and order updates.

| Field | Type | Req | Values |
|---|---|---|---|
| `dhanClientId` | string | Y* | |
| `correlationId` | string | N | ≤30 chars `[a-zA-Z0-9 _-]` |
| `transactionType` | enum | Y | `BUY`, `SELL` |
| `exchangeSegment` | enum | Y | `NSE_EQ`, `NSE_FNO`, `NSE_COMM`, `BSE_EQ`, `BSE_FNO`, `MCX_COMM` |
| `productType` | enum | Y | `CNC`, `INTRADAY`, `MARGIN`, `MTF` (also `CO`, `BO` legacy in SDK) |
| `orderType` | enum | Y | `LIMIT`, `MARKET`, `STOP_LOSS`, `STOP_LOSS_MARKET` |
| `validity` | enum | Y | `DAY`, `IOC` |
| `securityId` | string | Y | |
| `quantity` | int | Y | shares, or units for F&O (lot multiples) |
| `disclosedQuantity` | int | N | ≥30% of qty |
| `price` | f64 | N (Y for LIMIT/SL) | |
| `triggerPrice` | f64 | N (Y for SL/SL-M) | |
| `afterMarketOrder` | bool | N | |
| `amoTime` | enum | N | `PRE_OPEN`, `OPEN`, `OPEN_30`, `OPEN_60` |
| `algoId` | string | N | exchange algo ID |
| `boProfitValue`, `boStopLossValue` | f64 | N | SDK only (`_order.py:125-126`); BO legacy |

\* The docs mark `dhanClientId` optional on place order but required on modify and slice. Always send it.

Annexure product types:

| Product | Meaning |
|---|---|
| `CNC` | delivery |
| `INTRADAY` | intraday for EQ / F&O |
| `MARGIN` | F&O carry forward |
| `MTF` | margin trading facility; the account must have MTF active, profile `mtf` |

Order status enum (Annexure):

| Status | Meaning |
|---|---|
| `TRANSIT` | did not reach the exchange |
| `PENDING` | awaiting execution |
| `CLOSED` | super order: both entry and exit placed |
| `TRIGGERED` | super order: target or SL leg triggered |
| `REJECTED` | |
| `CANCELLED` | |
| `PART_TRADED` | |
| `TRADED` | |

Endpoint response tables also list `EXPIRED`, `MODIFIED`.

Other order endpoints:

| Endpoint | Notes |
|---|---|
| `PUT /v2/orders/{orderId}` (modify) | Body: `dhanClientId`(Y), `orderId`(Y), `orderType`(Y), `legName` (`ENTRY_LEG`/`STOP_LOSS_LEG`/`TARGET_LEG`/`NA`), `quantity` (**total placed qty, not pending**, since v2.0), `price`, `disclosedQuantity`, `triggerPrice`, `validity`(Y). Returns `{orderId, orderStatus}`. |
| `DELETE /v2/orders/{orderId}` (cancel) | No body. Returns 202 with `{orderId, orderStatus}`. |
| `POST /v2/orders/slicing` | Same body as place; splits F&O qty above the freeze limit. Returns an array of `{orderId, orderStatus}`. |

### 7.3 Super order (entry + target + SL + trailing)

`POST /v2/super/orders` takes:

| Field | Type / values |
|---|---|
| `dhanClientId` | string |
| `correlationId` | string |
| `transactionType` | string enum |
| `exchangeSegment` | string enum |
| `productType` | `CNC`/`INTRADAY`/`MARGIN`/`MTF` |
| `orderType` | **`LIMIT`/`MARKET` only** |
| `securityId` | string |
| `quantity` | int |
| `price` | f64 |
| `targetPrice` | f64 |
| `stopLossPrice` | f64 |
| `trailingJump` | f64; 0 = no trailing |

It returns `{orderId, orderStatus}`. The SDK validates the price ordering for BUY/SELL (`_super_order.py:150-160`).

`PUT /v2/super/orders/{orderId}` modifies one leg:
- Body: `dhanClientId`, `orderId`, `legName`, plus leg-specific fields.
- `ENTRY_LEG`: `orderType`, `quantity`, `price`, `targetPrice`, `stopLossPrice`, `trailingJump`. Allowed only while the status is `PENDING`/`PART_TRADED`.
- `TARGET_LEG`: `targetPrice`.
- `STOP_LOSS_LEG`: `stopLossPrice`, `trailingJump` (0 cancels trailing). Allowed after the entry is `TRADED`.

`DELETE /v2/super/orders/{orderId}/{ENTRY_LEG|TARGET_LEG|STOP_LOSS_LEG}`: cancelling `ENTRY_LEG` cancels the whole super order.

`GET /v2/super/orders` returns order-book-like fields plus `ltp`, `trailingJump`, and `legDetails: [{legName, orderStatus, orderType, quantity, remainingQuantity, price, triggerPrice, exchangeOrderId}]`. The SL leg is `STOP_LOSS_MARKET`.

### 7.4 Forever order (GTT): docs dropped it, SDK still has it

The current docs export has **no Forever Order page**. It survives only as `GoodTillDaysDate` in order updates and in mentions such as "Static IP ... (Orders, Super Order, Forever Order)". The v2.5 replacement is **Conditional orders** (`/alerts/orders`). SDK (`_forever_order.py`):

| Method | URL | Body / notes |
|---|---|---|
| `POST` | `/forever/orders` | `orderFlag` (`SINGLE`\|`OCO`), `transactionType`, `exchangeSegment`, `productType`, `orderType`, `validity`, `securityId`, `quantity`, `disclosedQuantity`, `price`, `triggerPrice`, `price1`, `triggerPrice1`, `quantity1` (the OCO second leg), `correlationId` (lines 34-56) |
| `PUT` | `/forever/orders/{orderId}` | `orderId`, `orderFlag`, `orderType`, `legName`, `quantity`, `disclosedQuantity`, `price`, `triggerPrice`, `validity` |
| `GET` | `/forever/orders` | list |
| `DELETE` | `/forever/orders/{orderId}` | cancel |

Treat this as unverified. Prefer conditional orders for new work.

### 7.5 Conditional / multi order (v2.5)

Endpoints:

| Method | URL |
|---|---|
| POST | `/v2/alerts/orders` |
| POST | `/v2/alerts/multi/orders` |
| PUT | `/v2/alerts/orders/{alertId}` |
| DELETE | `/v2/alerts/orders/{alertId}` |
| GET | `/v2/alerts/orders/{alertId}` |
| GET | `/v2/alerts/orders` |

`condition` object:

| Field | Values |
|---|---|
| `comparisonType` | `TECHNICAL_WITH_VALUE`, `TECHNICAL_WITH_INDICATOR`, `TECHNICAL_WITH_CLOSE`, `PRICE_WITH_VALUE` |
| `exchangeSegment` | `NSE_EQ`, `BSE_EQ`, `IDX_I` |
| `securityId` | string |
| `indicatorName` | e.g. `SMA_20`, `EMA_50`, `RSI_14`, `MACD_HIST` |
| `timeFrame` | `DAY`, `ONE_MIN`, `FIVE_MIN`, `FIFTEEN_MIN` |
| `operator` | `CROSSING_UP`, `CROSSING_DOWN`, `CROSSING_ANY_SIDE`, `GREATER_THAN`, `LESS_THAN`, `GREATER_THAN_EQUAL`, `LESS_THAN_EQUAL`, `EQUAL`, `NOT_EQUAL` |
| `comparingValue` | f64 |
| `comparingIndicatorName` | string |
| `expDate` | `YYYY-MM-DD` |
| `frequency` | `ONCE` |
| `userNote` | string |

`orders[]` holds up to **15** entries, each `{transactionType, exchangeSegment, productType, orderType, securityId, quantity, validity, price, discQuantity, triggerPrice}`. **`price`, `discQuantity` and `triggerPrice` are strings** here, e.g. `"250.5"`.

Conditional orders are supported only for equities and indices.

### 7.6 Convert position: `POST /v2/positions/convert`

Body:

| Field | Values |
|---|---|
| `dhanClientId` | string |
| `fromProductType` | `CNC`, `INTRADAY`, `MARGIN` |
| `exchangeSegment` | `NSE_EQ`, `NSE_FNO`, `BSE_EQ`, `BSE_FNO`, `MCX_COMM` |
| `positionType` | `LONG`, `SHORT`, `CLOSED` |
| `securityId` | string |
| `convertQty` | int |
| `toProductType` | `CNC`, `INTRADAY`, `MARGIN` |

It returns **202 Accepted with no body**.

**MTF is not a valid `fromProductType` or `toProductType`** per the docs. Conversion into or out of MTF is not supported via the API; place the order as MTF directly.

### 7.7 Exit all and kill switch

**Exit all:** `DELETE /v2/positions` squares off all positions and cancels open orders. It returns 202 with no body.

**Kill switch:**
- Set it with `POST /v2/killswitch?killSwitchStatus=ACTIVATE|DEACTIVATE`. This is a **query parameter** with an empty body. The docs prose says "header parameter", but the sample and the SDK (`_trader_control.py:37`) use the query. The response is `{dhanClientId, killSwitchStatus}`.
- To activate it, all positions must be closed and there must be no pending orders.
- It disables trading for the rest of the day.
- Check it with `GET /v2/killswitch`, which returns `ACTIVE`/`INACTIVE` (live: `""`).

**P&L-based exit** (v2.5):
- `POST /v2/pnlExit` with `{profitValue, lossValue, productType, enableKillSwitch}` (SDK `_trader_control.py:64-67`).
- `GET /v2/pnlExit` reads the current setting and `DELETE /v2/pnlExit` stops it. All three paths are confirmed in the docs export.

### 7.8 Order update stream (WebSocket, JSON)

Connect to `wss://api-order-update.dhan.co`. Immediately after connecting, send:
```json
{"LoginReq":{"MsgCode":42,"ClientId":"<CLIENT_ID>","Token":"<ACCESS_TOKEN>"},"UserType":"SELF"}
```
Partners send `{"LoginReq":{"MsgCode":42,"ClientId":"<partner_id>"},"UserType":"PARTNER","Secret":"<partner_secret>"}`.

Messages arrive as `{"Data":{...},"Type":"order_alert"}`. Updates are delivered for orders from **any** platform, including the web and mobile apps.

`Data` fields (PascalCase):

| Field | Type / values |
|---|---|
| `Exchange` | `NSE`... |
| `Segment` | `E`/`D`... |
| `Source` | `P` = API, `N` = ... |
| `SecurityId` | string |
| `ClientId` | string |
| `ExchOrderNo` | string |
| `OrderNo` | string |
| `Product` | `C`=CNC, `I`=INTRADAY, `M`=MARGIN, `F`=MTF, `V`=CO, `B`=BO |
| `TxnType` | `B`/`S` |
| `OrderType` | `LMT`/`MKT`/`SL`/`SLM` |
| `Validity` | |
| `DiscQuantity`, `DiscQtyRem`, `RemainingQuantity`, `Quantity`, `TradedQty` | int |
| `Price`, `TriggerPrice`, `TradedPrice`, `AvgTradedPrice` | number |
| `AlgoOrdNo` | |
| `OffMktFlag` | `"1"` AMO / `"0"` |
| `OrderDateTime`, `ExchOrderTime`, `LastUpdatedTime` | `YYYY-MM-DD HH:MM:SS` IST |
| `Remarks` | |
| `MktType` | `NL`/`AU`/`A1`/`A2` |
| `ReasonDescription` | |
| `LegNo` | 1 entry, 2 SL, 3 target |
| `Instrument`, `Symbol`, `ProductName`, `DisplayName`, `Isin`, `Series` | string |
| `Status` | **Title case** in the sample (`"Cancelled"`) vs upper-case in the table, so compare case-insensitively |
| `LotSize` | int |
| `StrikePrice` | number |
| `ExpiryDate` | string |
| `OptType` | `CE`/`PE`/`XX` |
| `GoodTillDaysDate` | string |
| `RefLtp`, `TickSize` | number |
| `AlgoId` | string |
| `Multiplier` | int |
| `CorrelationId` | string |

The sample also contains camelCase duplicates (`series`, `goodTillDaysDate`, `instrumentType`, `refLtp`, `tickSize`, `algoId`, `multiplier`) and **`Remarks` appears twice**. Parse leniently (see TL;DR #11).

**Postback (webhook):** an alternative to the order-update stream.
- Set a URL when generating the token on the web (not localhost).
- The JSON body mirrors the order-book fields but uses `filled_qty` (snake_case).

---

## 8. Rate limits and error codes

### 8.1 Rate limits: [Mixed]

Doc: https://docs.dhanhq.co/api/v2/rate-limits

| Family | Per second | Other | Verified |
|---|---|---|---|
| Order APIs (place/modify/cancel) | 10 req/s | 7,000/day; v2.3: "10 orders per second" | docs |
| Data APIs (charts etc.) | 5 req/s | 100,000/day | partly (no 429 at ~3 req/s) |
| Market Quote (ltp/ohlc/quote combined) | **1 req/s** | 1000 instruments/request | **yes**: 2nd call in <1 s gets 429 / 805 |
| Option Chain | 1 req / 3 s per underlying+expiry | 10 unique scrips / 8 s | docs |
| Non-trading (profile, funds, positions, orders read…) | 20 req/s | unlimited/day | docs |
| Live feed WS | 5 connections/user | 5000 instruments/conn, 100 per subscribe msg | docs |
| 20-depth WS | | 50 instruments/conn | docs |
| 200-depth WS | | 1 instrument/conn | docs |
| Token generation (TOTP) | once per 2 min | | docs |
| Static IP change | once per 7 days | | docs |

Observed 429 body: `{"data":{"805":"Too many requests. Further requests may result in the user being blocked."},"status":"failed"}`. The docs' `{"status":"failure","errorType":"RATE_LIMIT_ERROR","errorCode":"RL001",...}` was not observed. Trading APIs may instead use `DH-904`. Accept all three shapes.

### 8.2 Error shapes

Three shapes have been seen. The Rust client should try them in this order:

1. **Trading / data-input style.** Observed on `/charts/*` with HTTP 400:
   ```json
   {"errorType":"Input_Exception","errorCode":"DH-905","errorMessage":"..."}
   ```
   The live body had spaces after colons: `{"errorType": "Input_Exception", ...}`.
2. **Data style.** Observed on `/marketfeed/*` with HTTP 400, 401 and 429:
   ```json
   {"data":{"<code>":"<message>"},"status":"failed"}
   ```
   On 401 the key is **`"Data"`** (capital D). Read the key case-insensitively.
3. **Docs rate-limit style** (not observed): `{"status":"failure","errorType":"RATE_LIMIT_ERROR","errorCode":"RL001","errorMessage":"..."}`.

### 8.3 Error codes (Annexure, https://docs.dhanhq.co/api/v2/annexure)

| Code | errorType | Meaning | Action |
|---|---|---|---|
| DH-901 | Invalid_Authentication | token/client invalid or expired | re-auth |
| DH-902 | Invalid_Access | no Data API subscription / no trading access | fatal config |
| DH-903 | User_Account | segment not activated etc. | fatal config |
| DH-904 | Rate_Limit | too many requests | backoff |
| DH-905 | Input_Exception | bad/missing params, incl. intraday >90 days (verified) | fix request |
| DH-906 | Order_Error | order rejected pre-exchange (e.g. "Market is Closed!") | surface |
| DH-907 | Data_Error | bad params / no data | surface |
| DH-908 | Internal_Server_Error | rare | retry w/ backoff |
| DH-909 | Network_Error | backend comms | retry |
| DH-910 | Others | | surface |
| 800 | | internal server error | retry |
| 804 | | instruments over limit (verified on quote) | split |
| 805 | | too many requests/connections (verified 429) | backoff; on WS the oldest socket is dropped |
| 806 | | Data APIs not subscribed | fatal |
| 807 | | access token expired | re-auth |
| 808 | | authentication failed | re-auth |
| 809 | | access token invalid | re-auth |
| 810 | | client ID invalid (verified: missing `client-id` header, HTTP 401) | fix header |
| 811 | | invalid expiry date | |
| 812 | | invalid date format | |
| 813 | | invalid SecurityId | |
| 814 | | invalid request (verified: string IDs in quote body) | |

---

## 9. SDK details worth copying (DhanHQ-py 2.3.0, `src/dhanhq/`)

| Topic | File:line | Detail |
|---|---|---|
| Default headers | `dhan_http.py:36-41` | `access-token`, `client-id`, `Content-type: application/json`, `Accept: application/json` on every call |
| Client ID in body | `dhan_http.py:52-54` | adds `dhanClientId` to every POST/PUT payload |
| Error parse | `dhan_http.py:~75-88` | reads only `errorCode/errorType/errorMessage`, so it **misses** the data-style `{"data":{code:msg}}` errors |
| HTTP timeout | `dhan_http.py` `HTTP_DEFAULT_TIME_OUT = 60` | |
| Feed URL | `marketfeed.py:155` | `wss://api-feed.dhan.co?version=2&token=..&clientId=..&authType=2` |
| Segment codes | `marketfeed.py:20-28, 311-323` | 0 IDX_I, 1 NSE_EQ, 2 NSE_FNO, 3 NSE_CURRENCY, 4 BSE_EQ, 5 MCX_COMM, 7 BSE_CURRENCY, 8 BSE_FNO |
| Request codes | `marketfeed.py:31-35` | Ticker 15, Quote 17, Depth 19, Full 21; unsubscribe = +1 (`:610`) |
| Batch size | `marketfeed.py:297-298` | 100 instruments per subscribe message |
| Packet parsing | `marketfeed.py:325-343, 345-491` | struct formats in §5.3. **No handler for code 1 (index)**; code 7 returns a constant string |
| Disconnect reasons | `marketfeed.py:493-508` | reads u16 at offset 8 |
| LTT conversion | `marketfeed.py:521-523` | `fromtimestamp(ltt, timezone.utc)`, which implies LTT is IST-wall-clock epoch (see §5.3) |
| Depth header | `fulldepth.py:217` | `'<hBBiI'`: len i16, code u8, seg u8, secId i32, seq/rows u32 |
| Depth batch | `fulldepth.py:161` | 50 per message (20-depth), 1 (200-depth) |
| Order-update login | `orderupdate.py:37-55` | `wss://api-order-update.dhan.co`, `LoginReq.MsgCode 42` |
| Historical args | `_historical_data.py:29-39, 65-75` | `interval` sent as **int**, `oi` as **bool**; daily `expiryCode` ∈ {0,1,2,3} |
| Forever order | `_forever_order.py:34-100` | see §7.4 |
| Kill switch | `_trader_control.py:37` | query param `killSwitchStatus` |
| Convert position | `_portfolio.py:50-59` | keys in §7.6 |

---

## 10. Rust implementation checklist

1. **Instruments**
   - Download the compact CSV daily, conditionally via ETag.
   - Parse with a plain split on `,`.
   - Build `HashMap<(Segment, String /*symbol*/), u32>` filtered by `EQUITY` + `ES`/`ETF`, plus a fixed index table: 13, 25, 5, 21, 27, 442, 51.
   - Store tick size as paise for tradables.
2. **Charts**
   - Use `#[derive(Deserialize)] struct Candles { open: Vec<f64>, high: Vec<f64>, low: Vec<f64>, close: Vec<f64>, volume: Vec<f64>, timestamp: Vec<f64>, #[serde(default)] open_interest: Vec<f64> }`.
   - Convert with `ts as i64` after `round()`.
   - Drop candles outside 09:15 ≤ t < 15:30 IST for equities and indices.
   - Chunk intraday requests into ≤ 90-day windows, with inclusive `toDate`.
3. **Quotes**
   - Use a global 1 req/s token bucket across `/marketfeed/*` and batch up to 1000 IDs.
   - Deserialize numbers as `f64`.
   - The map key is the security ID as a string.
4. **Errors**
   - Implement a unified `DhanError` that parses all three shapes (§8.2), matching the `data`/`Data` key case-insensitively.
   - Map 401, DH-901 and 807/808/809 to `AuthExpired`.
   - Map 429, 805 and DH-904 to `RateLimited`.
5. **WebSocket**
   - Use tokio-tungstenite and redact the URL in logs.
   - Write a loop parser over packed little-endian packets using the fixed sizes table.
   - Validate the LTT epoch base on the first tick.
   - Reconnect with backoff, and never open more than 5 sockets.
6. **Secrets**
   - Never log the access token, the client ID, or the WS URL.
