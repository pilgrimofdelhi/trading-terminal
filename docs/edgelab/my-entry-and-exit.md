# My entry and exit

Edge Lab → Run, the third study on the same years, after swing-plans.md and my-exit-plan.md:
does waiting for the owner's setups beat a random day of the same strong stocks, sold the same
way? Its trades, tables and tests are its own. Pure part `crates/edgelab/src/plans/setups.rs`;
page `web/src/panels/MyEntry.tsx`, words `web/src/lib/my-entry.ts`, file `my-entry-export.ts`.

## Setups

On the Screener's Trend template, an RS rating of 80 or more and ₹10 crore traded a day. Read at
a close; none of it was tuned.

- **Near the 20-day**: the average over what it was five sessions ago; the close within half an
  ADR(20) of it; one of the 15 closes before over a whole ADR above it.
- **Tight**: Tight range, and ADR(10) at most 0.8 of ADR(50 before).
- **Flag or base**: Bull flag, High tight flag or Flat base. **VCP**: the Screener's.
- **Main**, named before any result: tight, flag or VCP, while near the 20-day.

A signal is a setup's first close, once in 20 sessions a stock. All are taken. The setup's high
and low: ten days of a tight range; a flag's pole high and own low; a flat base's days; a VCP's
45-day high and last 15 days' low; near the 20-day, the last ten days'. Of several, the narrowest.

## Ways in

*Inside*: the next open. *Breakout*: a buy stop over the high for ten sessions, gone after a close
under the low; filled at the high, or the open if over it, with slippage.

Of a breakout's day the bars tell that the high was passed, the open and the close. They do not
tell whether the low came before the buy. It counts for the stop (told, and used in the accounts);
beside it stands the same trade had it come before. A verdict needs both readings: better only if
the harder one is, worse only if the kinder one is. Without that a tight stop looks clearly worse
on prices made by chance. NIFTY is taken from that day's open.

## Exits, comparison, judging

His plan with 3, 4, 5, 6%, and with a stop 0.1% under the setup's low (over 10% away: left out and
counted); a 15% stop on the close with the 20% trailing one; the 200-day average.

Beside them ten stocks a session drawn by chance from the same pool, bought at the next open. A
trade is set against those of its own week. For the setup's low they have the nearest of seven
stops (2 to 10%), as a random day's own low would be another distance away.

One Holm family of 92: 70 rows against the random days; the main setup's 14 against NIFTY 50 as
well, and its 8 with a tight stop by the stop-outs of five sessions. Months in blocks and the
halves rule are as in the studies before. Accounts: the main setup alone, 50 random orders.

## Prices that tore apart

A trade in the owner's file lost 98.84% whatever the stop. The daily files' builder
(`bins/server/src/bhavcopy.rs`) adjusts for what NSE's own previous close or its list of splits and
bonuses tells; a jump of over 40% that neither explains it reports in `adjustments.json` and keeps
as it is. So a demerger, a split missing from the list, another company under a joined symbol, a
wrong price, or a previous close outside the accepted 0.01 to 100 times reach the studies as real.

Here a day that opened over 40% under the close before, or two thirds over it, takes out every
trade held across it, or whose setup was read in the year before with it inside. They are counted
and the days listed. My exit plan does the same since its version 2, which changes its figures: its
page and file tell each row's average with and without them. Swing plans is as it was.
