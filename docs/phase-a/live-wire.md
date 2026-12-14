# Live stream wire format (`GET /api/live/ws`)

NSE stocks' and indices' live klines and trades, from the broker feed the server holds (bins/server `live.rs`, `live_ws.rs`). The browser side is `web/src/venues/stonky/live.ts`.

Every message is one JSON text frame.

## Who may connect
Live data is served to a signed-in account only (Dhan's data must not be redistributed).
- A browser cannot set headers on a WebSocket, so it sends its session token as the first message: `{"op":"auth","session":"<x-tradoor-session token>"}`. The token travels in a frame, never in the URL, so it does not end up in access logs.
- A client that can set headers (`x-tradoor-session`) is signed in from the start.
- Until the socket is signed in, every topic is refused. A socket not signed in within 10 s is closed.
- A signed-in socket's session is checked again every minute. Once it has ended (signed out here or elsewhere) the server sends `{"e":"…","code":"auth"}` and a state frame with `"auth":false`, then closes the socket.
- One address may hold 8 sockets at once: the address the proxy names (`cf-connecting-ip`, `x-real-ip`), else the connection's own. The server holds 256 at most. One socket may hold 600 topics.

## Client to server
| Message | Meaning |
|---|---|
| `{"op":"auth","session":"…"}` | Sign the socket in. A bad token gets `{"e":"…","code":"auth"}`, then a state frame. |
| `{"op":"sub","topics":["k:RELIANCE_NS:5m","t:RELIANCE_NS"]}` | Subscribe. The browser sends at most 100 topics per message. |
| `{"op":"unsub","topics":[…]}` | Unsubscribe. |
| `{"op":"ping"}` | Answered with `{"op":"pong"}`. The browser sends one every 15 s. The server closes a socket that has sent nothing for 60 s. |

## Topics
- `k:{SYM}:{iv}`: the bar of length `iv` that is forming now. `SYM` is the terminal's index symbol, for example `RELIANCE_NS`, `M_M_NS` or `NIFTY_50_NSEI` (the market `index:{SYM}`).
  - `iv` is any whole number of minutes from `1m` to `1d`: `1m`, `5m`, `15m`, `30m`, `1h`, `4h`, `1d` and so on.
  - Bars shorter than a day are folded from the 1m bars on NSE's 09:15 IST anchor, so `1h` bars open at 09:15, 10:15 and so on.
  - The `1d` bar takes its open, high and low from the feed's day OHLC. Its `t` is UTC midnight of the IST date, the same as the bhavcopy's daily bars. Its volume is the feed's cumulative day volume.
- `t:{SYM}`: the last trade.

A topic is refused with `{"e":"<why>","topic":"<topic>"}` in these cases:
- The market is not an NSE stock or index (`_NS` or `_NSEI`).
- The length is outside 1m to 1d.
- The broker does not list the market.
- The socket is not signed in.

A refused topic is not retried on that socket.

Subscribing also tells the planner that a browser wants the market. The market is then streamed while anyone is subscribed to it, and for 10 minutes after the last subscriber leaves, within the live cap.

## Server to client
**Kline:**
```json
{"k":{"s":"RELIANCE_NS","i":"5m","t":1797224400000,"o":1284.5,"h":1290.1,"l":1283.0,"c":1289.4,"v":152340,"n":1884503650304001,"x":false}}
```
| Field | Meaning |
|---|---|
| `s`, `i` | Symbol and length. The topic is `k:{s}:{i}`. |
| `t` | Bar open time, epoch ms UTC. |
| `o`, `h`, `l`, `c`, `v` | Open, high, low, close and volume (shares). |
| `n` | Change id: the browser's `KlineMsg.lastTradeId`. |
| `x` | True when the bar is final. |

When a topic's bar has closed since its last frame, that bar is sent once more with `"x":true`, followed by the new bar.

**Trade:**
```json
{"t":{"s":"RELIANCE_NS","T":1797224523000,"p":1289.4,"q":120,"n":1884503650304001}}
```
| Field | Meaning |
|---|---|
| `T` | Trade time, epoch ms UTC (the feed's LTT, corrected to UTC by the adapter). |
| `p` | Last price. |
| `q` | Volume since this socket's previous trade frame for the topic (0 on the first). |
| `n` | The same change id as the market's klines. |

**State:**
```json
{"s":{"feed":"live","live":true,"auth":true}}
```
- The server sends one on connect, after `auth`, and whenever the state changes.
- `feed` is one of: `connecting`, `live`, `down`, `authExpired`, `idle` (outside market hours, the feed is let go).

**Pong:** `{"op":"pong"}`.

## Pacing
- Each topic gets at most two frames a second. Changes in between are coalesced into the latest state, and nothing is sent for a topic that has not changed.
- On subscribing, the bar or trade the hub holds is sent at the next push (within 0.5 s). This includes after the close, so an evening chart gets the day's last bar.

## Change ids (`n`)
- The id rises with every change to a market's bars.
- It is the server clock's seconds × 2^20, or the previous id + 1 when that is larger. It therefore keeps rising across server restarts.
- The chart's `LiveFeed` and `watchDay` compare it as `lastTradeId`, so the bar never goes backwards.
- The web's poller fallback stamps polled bars with the browser clock on the same scale (`pollId`).

## Fallback
`StreamHub` routes `index` klines and trades for `_NS`/`_NSEI` symbols to this stream when all of the following hold:
- The page is signed in.
- `/api/broker/status` lists a configured broker with `caps.liveTicks` (told to anyone; the token and the rest only to the server's owner).
- The length is 1m to 1d.

Otherwise klines go to the old poller (`/api/index/latest` every 15 s).

While the socket is retrying or stalled, or a topic has received nothing within 10 s of subscribing, the poller fills in for klines. The first live frame stops it.
