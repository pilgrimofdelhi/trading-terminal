#!/usr/bin/env python3
"""Fetches a replay fixture from Dhan's chart API (read only) for
scripts/replay/run.sh (docs/phase-c/replay.md).

    DHAN_ACCESS_TOKEN=… scripts/replay/fetch.py OUT_DIR DAY[,DAY…] SYMBOL[,SYMBOL…]

For each NSE stock and NIFTY 50: the days' 1-minute bars (POST
/v2/charts/intraday, interval 1), the 5-minute bars of the 45 days before
the first (RVol's baselines, the trail's warm-up) and some 400 days of daily
bars (PDH, ATR, NIFTY's 50-day average). Security ids, tick sizes and MTF
leverages come from Dhan's public scrip master (NSE_EQ). Writes
OUT_DIR/manifest.json and OUT_DIR/bars/{SYMBOL}.json. The token is read from
the environment and sent only to api.dhan.co; it is never printed or saved.
The bars are the account's market data: keep them out of the repository.
"""
import csv
import datetime as dt
import io
import json
import os
import sys
import time
import urllib.request

API = "https://api.dhan.co/v2"
MASTER = "https://api.dhan.co/v2/instrument/NSE_EQ"


def post(path, body, token):
    for attempt in range(4):
        req = urllib.request.Request(API + path, data=json.dumps(body).encode(), headers={"access-token": token, "content-type": "application/json", "accept": "application/json"})
        try:
            with urllib.request.urlopen(req, timeout=30) as r:
                return json.load(r)
        except Exception as e:  # noqa: BLE001 - retried, then fatal
            print(f"retry {path} {body.get('securityId')}: {type(e).__name__}", file=sys.stderr)
            time.sleep(1.5 * (attempt + 1))
    raise SystemExit(f"{path} failed for {body.get('securityId')}")


def rows(d):
    return [[int(round(t)), o, h, l, c, int(round(v))] for t, o, h, l, c, v in zip(d["timestamp"], d["open"], d["high"], d["low"], d["close"], d["volume"])]


def main():
    if len(sys.argv) != 4:
        raise SystemExit(__doc__)
    out, days, symbols = sys.argv[1], sorted(sys.argv[2].split(",")), [s.strip().upper() for s in sys.argv[3].split(",") if s.strip()]
    token = os.environ.get("DHAN_ACCESS_TOKEN", "")
    if not token:
        raise SystemExit("DHAN_ACCESS_TOKEN is not set")
    first, last = dt.date.fromisoformat(days[0]), dt.date.fromisoformat(days[-1])
    with urllib.request.urlopen(MASTER, timeout=60) as r:
        master = {row["UNDERLYING_SYMBOL"]: row for row in csv.DictReader(io.StringIO(r.read().decode())) if row.get("SERIES") == "EQ"}
    os.makedirs(os.path.join(out, "bars"), exist_ok=True)
    markets = []
    wanted = [(s, master[s]["SECURITY_ID"], "NSE_EQ", "EQUITY") for s in symbols if s in master] + [("NIFTY_50", "13", "IDX_I", "INDEX")]
    for s in symbols:
        if s not in master:
            print(f"{s}: not in the scrip master, left out", file=sys.stderr)
    for sym, sid, seg, inst in wanted:
        base = {"securityId": sid, "exchangeSegment": seg, "instrument": inst, "oi": False}
        m1 = rows(post("/charts/intraday", dict(base, interval="1", fromDate=str(first), toDate=str(last)), token))
        time.sleep(0.3)
        m5 = rows(post("/charts/intraday", dict(base, interval="5", fromDate=str(first - dt.timedelta(days=45)), toDate=str(first - dt.timedelta(days=1))), token))
        time.sleep(0.3)
        daily = rows(post("/charts/historical", dict(base, expiryCode=0, fromDate=str(first - dt.timedelta(days=400)), toDate=str(last + dt.timedelta(days=1))), token))
        time.sleep(0.3)
        with open(os.path.join(out, "bars", sym + ".json"), "w") as f:
            json.dump({"m1": m1, "m5": m5, "daily": daily}, f)
        if seg == "IDX_I":
            markets.append({"symbol": sym, "market": "index:NIFTY_50_NSEI", "tick": 0.05, "mtfLeverage": None, "segment": "IDX_I"})
        else:
            row = master[sym]
            lev = float(row.get("MTF_LEVERAGE") or 0) or None
            markets.append({"symbol": sym, "market": f"index:{sym}_NS", "tick": float(row["TICK_SIZE"]) / 100, "mtfLeverage": lev, "segment": "NSE_EQ"})
        print(f"{sym}: {len(m1)} 1m, {len(m5)} 5m, {len(daily)} daily", file=sys.stderr)
    with open(os.path.join(out, "manifest.json"), "w") as f:
        json.dump({"days": days, "speed": 300, "markets": markets, "events": {}}, f, indent=1)


if __name__ == "__main__":
    main()
