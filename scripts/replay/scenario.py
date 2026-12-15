#!/usr/bin/env python3
"""A replayed paper-trading day, end to end (docs/phase-c/replay.md).

Drives a server started by scripts/replay/run.sh through its HTTP API, as the
web would: settings, the paper account, the day's plan, tickets confirmed,
rejected and let expire, a manual order and a stop raised, the 15:00 review
(one carry, the rest squared off at 15:15), the next session's open (the MTF
overnight stop), the kill switch and a paper reset, then the trade journal.
Pauses the replay's clock where it acts, so nothing races the market. Writes
what it saw and every check to OUT (timeline.jsonl, checks.json, api/*.json)
and screenshots with shots.mjs.

    scripts/replay/scenario.py BASE_URL FIXTURE_DIR DATA_DIR OUT_DIR [full|rules]

`full` (the default) relaxes the rules so that trades happen whatever the day
(RVol 0, 20% above PDH, a 1.5% partial, 4% open risk and daily loss) and walks
every feature; `rules` keeps the rulebook's settings (only the mode set) and
lets the rules alone enter, review and carry. Plan (the fixture's stocks; edit
PLAN for other days): each item's mode and product, and the manual order's
stock. Paper only: no order reaches a broker.
"""
import json
import os
import subprocess
import sys
import time
import urllib.error
import urllib.request

BASE, FIXTURE, DATA, OUT = sys.argv[1].rstrip("/"), sys.argv[2], sys.argv[3], sys.argv[4]
PROFILE = sys.argv[5] if len(sys.argv) > 5 else "full"
FULL = PROFILE == "full"
HERE = os.path.dirname(os.path.abspath(__file__))
DAY1, DAY2 = "2026-12-14", "2026-12-15"
# market → (mode, product, what the test does with its tickets)
PLAN = {
    "index:LODHA_NS": ("auto", "auto", None),
    "index:SUNPHARMA_NS": ("confirm", "auto", "confirm"),
    "index:CIPLA_NS": ("auto", "swing", None),
    "index:ETERNAL_NS": ("auto", "auto", None),
    "index:RELIANCE_NS": ("confirm", "auto", "reject"),
    "index:BAJFINANCE_NS": ("confirm", "auto", "expire"),
}
MANUAL = "index:INFY_NS"
# The full run's owner-carried stock (the rules would not carry it); the rules run's is LODHA.
CARRY = "index:SUNPHARMA_NS" if FULL else "index:LODHA_NS"
# A manual MTF buy late on day 1, its stop under the day's low: the next morning moves it up to that low.
MANUAL_MTF = "index:HDFCBANK_NS"
SETTINGS = {
    "capital": 1000000, "mode": "confirm", "rvolMin": 0, "maxAbovePdhPct": 20, "entryStart": "09:15", "entryEnd": "14:30",
    "partialAtPct": 1.5, "ticketTtlSec": 600, "openRiskPct": 4, "dailyLossPct": 4,
} if FULL else {"capital": 1000000, "mode": "confirm", "ticketTtlSec": 600}

os.makedirs(os.path.join(OUT, "api"), exist_ok=True)
os.makedirs(os.path.join(OUT, "shots"), exist_ok=True)
opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
session = None
checks = []
timeline = open(os.path.join(OUT, "timeline.jsonl"), "w")


def call(method, path, body=None, ok=(200,)):
    data = None if body is None else json.dumps(body).encode()
    req = urllib.request.Request(BASE + path, data=data, method=method)
    req.add_header("content-type", "application/json")
    req.add_header("origin", "http://127.0.0.1")
    if session:
        req.add_header("x-tradoor-session", session)
    try:
        with opener.open(req, timeout=30) as r:
            raw = r.read()
            status = r.status
    except urllib.error.HTTPError as e:
        raw, status = e.read(), e.code
    text = raw.decode()
    try:
        v = json.loads(text) if text else None
    except ValueError:
        v = text
    if status not in ok:
        raise RuntimeError(f"{method} {path} → {status}: {text[:300]}")
    return status, v


def get(path):
    return call("GET", path)[1]


def note(kind, **kw):
    st = get("/api/replay")
    rec = {"ist": st["ist"], "kind": kind, **kw}
    timeline.write(json.dumps(rec) + "\n")
    timeline.flush()
    print(f"[{st['ist']}] {kind} {json.dumps(kw)[:220]}", flush=True)


def check(name, ok, detail=""):
    checks.append({"check": name, "ok": bool(ok), "detail": detail})
    print(f"  {'✓' if ok else '✗'} {name} {detail}", flush=True)


def dump(name, value):
    with open(os.path.join(OUT, "api", name + ".json"), "w") as f:
        json.dump(value, f, indent=1)


def replay(action, **kw):
    return call("POST", "/api/replay", {"action": action, **kw})[1]


def shot(name, what):
    st = get("/api/replay")
    try:
        r = subprocess.run(["node", os.path.join(HERE, "shots.mjs"), BASE + "/", os.path.join(OUT, "shots"), name, str(st["now"]), what], capture_output=True, text=True, timeout=180, env={**os.environ, "NO_PROXY": "*"})
        print(f"  shot {name}: {r.stdout.strip() or r.stderr.strip()[-300:]}", flush=True)
    except Exception as e:  # noqa: BLE001 - a missing shot is reported, the run goes on
        print(f"  shot {name} failed: {e}", flush=True)


def hm(st):
    return st["ist"][11:16]


def day(st):
    return st["ist"][:10]


def journal_lines(d):
    path = os.path.join(DATA, "trade", "journal", d.replace("-", "") + ".jsonl")
    if not os.path.exists(path):
        return []
    return [json.loads(l) for l in open(path) if l.strip()]


def bar_close(symbol, d, hhmm):
    """The fixture's 1m close of `symbol` at IST `d hh:mm` (for the manual order's price)."""
    j = json.load(open(os.path.join(FIXTURE, "bars", symbol + ".json")))
    import datetime as dt
    ist = dt.timezone(dt.timedelta(hours=5, minutes=30))
    t = dt.datetime.strptime(f"{d} {hhmm}", "%Y-%m-%d %H:%M").replace(tzinfo=ist).timestamp()
    best = None
    for r in j["m1"]:
        if r[0] <= t:
            best = r[4]
    return best


# ---------------------------------------------------------------- setup (the clock paused at 09:07)
_, v = call("POST", "/api/account/local", {})
session = v["session"]
st = get("/api/replay")
check("replay starts paused before the open", st["paused"] and st["ist"].startswith(DAY1), st["ist"])
call("PUT", "/api/trade/settings", SETTINGS)
_, r = call("POST", "/api/trade/paper/reset", {"capital": 1000000, "force": True, "slippageBps": 5})
check("paper account reset to ₹10,00,000 with 5 bps market slippage", r.get("ok") and r.get("capital") == 1000000, json.dumps(r))
items = [{"market": m, "mode": mode, "product": prod} for m, (mode, prod, _) in PLAN.items()]
_, plan = call("PUT", "/api/trade/plan", {"date": DAY1, "items": items})
note("plan", items=[(i["market"], i["mode"], i["product"]) for i in items])
v = get(f"/api/trade/plan?date={DAY1}")
dump("plan-0907", v)
check("the plan has its six stocks", len(v["items"]) == 6)
check("PDH from the previous day's bar for every stock", all(i["state"]["pdh"] for i in v["items"]), str([(i["symbol"], i["state"]["pdh"]) for i in v["items"]]))
check("CIPLA is MTF-eligible (swing → MTF)", next(i for i in v["items"] if i["market"] == "index:CIPLA_NS")["mtf"]["eligible"])
replay("resume")

# ---------------------------------------------------------------- the day
handled_tickets = set()
statuses = {}
did = set()
manual_pos = None
first_ticket_shot = False
reviewed = False
day2_open_checked = False
last_status_minute = None

while True:
    st = get("/api/replay")
    now_hm, now_day = hm(st), day(st)
    # Plan statuses as they change.
    if now_day == DAY1 and now_hm != last_status_minute:
        last_status_minute = now_hm
        pv = get(f"/api/trade/plan?date={DAY1}")
        for it in pv["items"]:
            s_ = it["state"]["status"]
            if statuses.get(it["market"]) != s_ or (s_ in ("blocked", "skipped", "done") and statuses.get(it["market"] + "!") != it["state"]["reason"]):
                statuses[it["market"]] = s_
                statuses[it["market"] + "!"] = it["state"]["reason"]
                note("status", symbol=it["symbol"], status=s_, reason=it["state"]["reason"], ltp=it["state"]["ltp"], rvol=it["state"]["rvol"])
    # Tickets.
    tickets = get("/api/trade/tickets")
    for tk in tickets:
        if tk["id"] in handled_tickets:
            continue
        handled_tickets.add(tk["id"])
        what = PLAN.get(tk["market"], (None, None, "confirm"))[2] or "confirm"
        note("ticket", symbol=tk["symbol"], qty=tk["qty"], entryLimit=tk["entryLimit"], stop=tk["stop"], riskRs=tk["riskRs"], product=tk.get("product"), rvol=tk["rvol"], plan=what)
        if what == "expire":
            continue
        replay("pause")
        if not first_ticket_shot:
            first_ticket_shot = True
            shot(("" if FULL else "rules-") + "01-plan-ticket-popup", "ticket")
        if what == "confirm":
            code, r = call("POST", f"/api/trade/tickets/{tk['id']}/confirm", {}, ok=(200, 409))
            note("confirm", symbol=tk["symbol"], status=code, answer=r)
        else:
            code, r = call("POST", f"/api/trade/tickets/{tk['id']}/reject", {}, ok=(200,))
            note("reject", symbol=tk["symbol"], status=code)
        replay("resume")
    # The manual order at 10:30: INFY intraday with a stop 1.5% under.
    if FULL and now_day == DAY1 and now_hm >= "10:30" and "manual" not in did:
        did.add("manual")
        replay("pause")
        px = bar_close("INFY", DAY1, now_hm)
        stop = round(px * 0.985, 1)
        code, r = call("POST", "/api/trade/orders", {"market": MANUAL, "side": "buy", "qty": 200, "kind": "market", "product": "intraday", "stop": stop}, ok=(200, 409))
        manual_pos = r.get("positionId") if isinstance(r, dict) else None
        note("manual-order", symbol="INFY", qty=200, stop=stop, status=code, answer=r)
        check("a manual intraday buy with a stop is a managed position", code == 200 and manual_pos, json.dumps(r))
        # And one without a stop is refused.
        code2, r2 = call("POST", "/api/trade/orders", {"market": MANUAL, "side": "buy", "qty": 10, "kind": "market", "product": "intraday"}, ok=(409,))
        check("an intraday buy without a stop is refused (409)", code2 == 409, r2.get("error", "") if isinstance(r2, dict) else "")
        replay("resume")
    # Raise its stop at 11:00.
    if now_day == DAY1 and now_hm >= "11:00" and "raise" not in did and manual_pos:
        did.add("raise")
        replay("pause")
        p = next((p for p in get("/api/trade/positions") if p["id"] == manual_pos), None)
        if p and p["status"] == "open":
            to = round(max(p["stop"] + 1.0, p["stop"] * 1.004), 1)
            to = min(to, round(p["ltp"] - 0.5, 1))
            code, r = call("POST", f"/api/trade/positions/{manual_pos}/stop", {"stop": to}, ok=(200, 409))
            p2 = next(p for p in get("/api/trade/positions") if p["id"] == manual_pos)
            note("stop-raised", symbol="INFY", frm=p["stop"], to=to, status=code, now=p2["stop"])
            check("the owner raises a stop (one stop order, changed in place)", code == 200 and p2["stop"] == to, f"{p['stop']} → {p2['stop']}")
            down = call("POST", f"/api/trade/positions/{manual_pos}/stop", {"stop": p["stop"]}, ok=(409,))
            check("a stop never moves down without force (409)", down[0] == 409)
        else:
            note("stop-raise-skipped", reason="INFY position not open", position=p)
        replay("resume")
    # 15:05: a manual MTF buy with a stop under the day's low.
    if FULL and now_day == DAY1 and now_hm >= "15:05" and "manual-mtf" not in did:
        did.add("manual-mtf")
        replay("pause")
        px = bar_close("HDFCBANK", DAY1, now_hm)
        stop = 860.0
        code, r = call("POST", "/api/trade/orders", {"market": MANUAL_MTF, "side": "buy", "qty": 400, "kind": "market", "product": "mtf", "stop": stop}, ok=(200, 409))
        note("manual-mtf-order", symbol="HDFCBANK", price=px, qty=400, stop=stop, status=code, answer=r)
        check("a manual MTF buy with a stop is a managed MTF position", code == 200 and any(p["market"] == MANUAL_MTF and p["product"] == "mtf" and p["status"] == "open" for p in get("/api/trade/positions")), json.dumps(r))
        replay("resume")
    # Mid-session: positions on screen.
    if now_day == DAY1 and now_hm >= "11:30" and "shot-mid" not in did:
        did.add("shot-mid")
        replay("pause")
        dump("positions-1130", get("/api/trade/positions"))
        dump("risk-1130", get("/api/trade/risk"))
        shot(("" if FULL else "rules-") + "02-plan-positions-1130", "plan")
        replay("resume")
    # The 15:00 review.
    if now_day == DAY1 and now_hm >= "15:01" and not reviewed:
        reviewed = True
        replay("pause")
        rows = get("/api/trade/review")
        dump("review-1501", rows)
        for row in rows:
            note("review", market=row["market"], carry=row["carry"], checks=row["checks"], reasons=row["reasons"])
        carry_row = next((r for r in rows if r["market"] == CARRY), None)
        if not FULL:
            check(f"rules: {CARRY} reviewed and carried by the rules alone", carry_row and carry_row["carry"] and carry_row["decidedBy"] == "rules", json.dumps(carry_row)[:400])
        elif carry_row and not carry_row["carry"] and carry_row["checks"]["mtf"] and carry_row["checks"]["margin"]:
            code, r = call("POST", f"/api/trade/review/{carry_row['positionId']}", {"carry": True}, ok=(200, 409))
            note("owner-carry", market=CARRY, status=code, answer=r)
        elif carry_row is None:
            # LODHA not open: carry whatever MIS position the rules or the owner can.
            for row in rows:
                if row["checks"]["mtf"] and row["checks"]["margin"]:
                    if not row["carry"]:
                        code, r = call("POST", f"/api/trade/review/{row['positionId']}", {"carry": True}, ok=(200, 409))
                        note("owner-carry", market=row["market"], status=code, answer=r)
                    CARRY = row["market"]
                    break
        # One more decided by the owner the other way, if there are several to carry.
        dump("review-1501-after", get("/api/trade/review"))
        dump("positions-1501", get("/api/trade/positions"))
        dump("risk-1501", get("/api/trade/risk"))
        shot(("" if FULL else "rules-") + "03-plan-review-1501", "plan")
        replay("resume")
    if now_day == DAY1 and now_hm >= "15:17" and "after-square" not in did:
        did.add("after-square")
        replay("pause")
        pos = get("/api/trade/positions")
        dump("positions-1517", pos)
        open_mis = [p for p in pos if p["status"] == "open" and p["product"] == "intraday"]
        check("no intraday position open after the 15:15 square-off", not open_mis, str([p["symbol"] for p in open_mis]))
        carried = [p for p in pos if p["status"] == "open" and p["market"] == CARRY]
        check(f"{CARRY} carried: open as MTF", carried and carried[0]["product"] == "mtf" and carried[0]["carried"], json.dumps(carried)[:300])
        lines = journal_lines(DAY1)
        carry = [l for l in lines if l["type"] == "carry" and l["market"] == CARRY]
        check("the carry was a sale and an MTF buy back (both legs journalled)", carry and carry[-1].get("sold") and carry[-1].get("buyPrice") and carry[-1].get("sellPrice"), json.dumps(carry[-1:]))
        squared = [p for p in pos if p.get("exitReason") == "squareOff"]
        note("square-off", squared=[p["symbol"] for p in squared], open=[(p["symbol"], p["product"]) for p in pos if p["status"] == "open"])
        replay("resume")
    if now_day == DAY1 and now_hm >= "15:39" and "close" not in did:
        did.add("close")
        note("day1-closed", risk=get("/api/trade/risk"), positions=[(p["symbol"], p["product"], p["status"], p["stop"]) for p in get("/api/trade/positions")])
    # Day 2: the MTF overnight stop at the first price.
    if now_day == DAY2 and now_hm >= "09:20" and not day2_open_checked:
        day2_open_checked = True
        replay("pause")
        lines = journal_lines(DAY2)
        over = [l for l in lines if l["type"] == "stopMove" and l["why"] == "overnight"]
        pos = get("/api/trade/positions")
        dump("positions-d2-0920", pos)
        note("day2-open", overnight=over, mtf=[(p["symbol"], p["stop"], p["status"]) for p in pos if p["product"] == "mtf"])
        mtf_open = [p for p in pos if p["product"] == "mtf" and p["status"] == "open"]
        gap_exits = [l for l in lines if l["type"] == "exit" and l.get("reason") == "gapOpen"]
        def day1_low(market):
            j = json.load(open(os.path.join(FIXTURE, "bars", market.split(":")[1].rsplit("_", 1)[0] + ".json")))
            import datetime as dt
            ist = dt.timezone(dt.timedelta(hours=5, minutes=30))
            return min(r[3] for r in j["m1"] if str(dt.datetime.fromtimestamp(r[0], ist).date()) == DAY1)
        ok = bool(mtf_open or gap_exits) and all(p["stop"] >= day1_low(p["market"]) - 0.05 for p in mtf_open)
        check("day 2: every MTF position's stop at least the previous day's low (overnight), or out on a gap", ok, json.dumps([(p["symbol"], p["stop"], day1_low(p["market"])) for p in mtf_open]) + " " + json.dumps(over)[:300])
        replay("resume")
    if now_day == DAY2 and now_hm >= "10:00" and "kill" not in did:
        did.add("kill")
        replay("pause")
        before = get("/api/trade/positions")
        _, k = call("POST", "/api/trade/kill", {})
        after = get("/api/trade/positions")
        dump("positions-d2-kill", after)
        note("kill", answer=k)
        check("kill switch: no intraday position left", not [p for p in after if p["status"] == "open" and p["product"] == "intraday"])
        kept = [p for p in after if p["status"] == "open" and p["product"] == "mtf"]
        check("kill switch: MTF positions kept", len(kept) == len([p for p in before if p["status"] == "open" and p["product"] == "mtf"]), str([p["symbol"] for p in kept]))
        code, r = call("POST", "/api/trade/orders", {"market": MANUAL, "side": "buy", "qty": 10, "kind": "market", "product": "intraday", "stop": 1.0}, ok=(409,))
        check("kill switch: a new buy is refused", code == 409, r.get("error", "") if isinstance(r, dict) else "")
        st_ = get("/api/trade/status") if False else None
        risk = get("/api/trade/risk")
        dump("risk-d2-kill", risk)
        # The journal before the reset.
        before_trades = get("/api/journal/trades?limit=200")
        dump("journal-trades-before-reset", before_trades)
        if kept:
            code, r = call("POST", "/api/trade/paper/reset", {}, ok=(409,))
            check("a reset with positions open is refused without force (409)", code == 409, r.get("error", "") if isinstance(r, dict) else "")
        _, r = call("POST", "/api/trade/paper/reset", {"force": True})
        note("reset", answer=r)
        after_reset = get("/api/trade/positions")
        risk = get("/api/trade/risk")
        check("forced reset: flat paper account", risk["paper"]["flat"] and not [p for p in after_reset if p["status"] == "open"], json.dumps(risk["paper"]))
        time.sleep(1.5)  # the journal rebuilds on a file change (checked before each answer)
        after_trades = get("/api/journal/trades?limit=200")
        dump("journal-trades-after-reset", after_trades)
        ids_before = {t["id"] for t in before_trades["trades"]}
        ids_after = {t["id"] for t in after_trades["trades"]}
        check("journal continuity: every trade from before the reset is still there", ids_before <= ids_after, f"{len(ids_before)} before, {len(ids_after)} after")
        check("journal: nothing left open after the reset", all(t["status"] == "closed" for t in after_trades["trades"] if t["source"] == "paper"), str([t["id"] for t in after_trades["trades"] if t["status"] == "open"]))
        break
    if st["done"]:
        break
    time.sleep(0.04)

# ---------------------------------------------------------------- the journal
trades = get("/api/journal/trades?limit=200")
dump("journal-trades", trades)
stats = get("/api/journal/stats")
dump("journal-stats", stats)
code, csv_text = call("GET", "/api/journal/export.csv")
with open(os.path.join(OUT, "api", "journal-export.csv"), "w") as f:
    f.write(csv_text if isinstance(csv_text, str) else json.dumps(csv_text))
rows = trades["trades"]
note("journal", trades=[(t["symbol"], t["productPath"], t["status"], t["exitReason"], t["pnlGross"], t["rMultiple"], t["autoTags"]) for t in rows])
check("journal: one record per paper position", len(rows) >= (4 if FULL else 2), str(len(rows)))
carried = [t for t in rows if t["productPath"] == "MIS→MTF"]
check("journal: the carry is one MIS→MTF trade with its switch cost", carried and carried[0].get("carry", {}).get("switchCost") is not None, json.dumps([t.get("carry") for t in carried]))
if carried:
    detail = get(f"/api/journal/trades/{carried[0]['id']}")
    dump("journal-carried-detail", detail)
    roles = [f["role"] for f in detail.get("fills", [])]
    check("journal: both carry legs among its fills", "carry-sell" in roles and "carry-buy" in roles, str(roles))
check("journal: a swing MTF trade (CIPLA bought as MTF)", any(t["product"] == "mtf" and t["symbol"] == "CIPLA" for t in rows), str([(t["symbol"], t["product"]) for t in rows]))
adh = stats["adherence"]
if FULL:
    check("journal: a re-entry tagged", any("re-entry" in t["autoTags"] for t in rows))
    check("journal: a partial booked", any("partial" in t["autoTags"] for t in rows))
    check("journal: a trail exit", any(t["exitReason"] == "trail" for t in rows))
    check("journal: a manual trade with an owner override", any(t["template"] == "Manual" and "override" in t["autoTags"] for t in rows))
    check("journal: one ticket rejected, one expired", adh["ticketsRejected"] >= 1 and adh["ticketsExpired"] >= 1, json.dumps({k: adh[k] for k in ("ticketsRejected", "ticketsExpired", "ticketsRefused", "entriesCancelled", "killDays")}))
    interest = [t for t in rows if t["interest"] > 0]
    check("journal: the carried trade's MTF interest (charged at the next morning's sale)", interest, str([(t["symbol"], t["interest"]) for t in rows]))
check("journal: the kill day counted", adh["killDays"] >= 1)
check("journal: CSV export has a row per trade", isinstance(csv_text, str) and len(csv_text.strip().splitlines()) == len(rows) + 1, f"{len(csv_text.strip().splitlines()) if isinstance(csv_text, str) else 0} lines")
reasons = sorted({t["exitReason"] for t in rows if t["exitReason"]})
note("exit-reasons", reasons=reasons)
for name, what in [("04-journal-list-calendar", "journal"), ("05-journal-detail-carried", "journal-detail:MIS→MTF"), ("06-journal-detail-reentry", "journal-detail:ETERNAL"), ("07-journal-product", "journal-tab:Product"), ("08-journal-rules", "journal-tab:Rules")]:
    shot(("" if FULL else "rules-") + name, what)
with open(os.path.join(OUT, "checks.json"), "w") as f:
    json.dump(checks, f, indent=1)
bad = [c for c in checks if not c["ok"]]
print(f"\n{len(checks) - len(bad)}/{len(checks)} checks passed")
sys.exit(1 if bad else 0)
