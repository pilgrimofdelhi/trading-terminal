# Winners study

Edge Lab → Run. The owner's question: what do stocks that make big moves have in common, in price,
volume, results and the market, before, during and at the top? The fifth look at the same years. Pure
part `crates/edgelab/src/plans/winners/` (`find` the cases, `traits` the figures, `judge` the
statistics); page `web/src/panels/Winners.tsx` and `WinnerStory.tsx`, words `web/src/lib/winners.ts`,
file `winners-export.ts`. Companies and prices are design.md's. Not a trading result: no costs, no
stop, and nobody sells at a top.

All of this was fixed before a result on real prices was seen. "Like for like", "built in", the blocks
of a year and the nine months were added after trying it on prices made by chance.

## A case

- **Weeks** are made from the days; one counts once it is over (from the market's last session of it).
- **Start**: the first weekly close over the average of 30 weekly closes, after one under it.
- **Setup**: the first day from the start's close on, before the trend ends, that the Screener's own
  Trend template, Flat base or VCP rule hits, the close at most 30% under the 52-week high, ₹10 crore
  traded a day. One a trend; every rule that hit on the day is kept. The Screener's floor of ₹20 a
  share is not asked for: prices are adjusted for later splits, and it would drop those that rose most.
- **End**: the first weekly close under the average after that; or the last day of a company that left.
- **Top**: the highest close from the setup to the end.
- **Winner**: +50% or more from the next open after the setup, at some close before the end. **Failure**:
  ended without +15%. Those between are counted, not compared. A trend still going can be a winner,
  never a failure; without +50% it counts in every share as not there yet, and has no top and no end.
- **Left out**, each counted: no setup, only far under the high, only too little traded, not to be
  bought before the end, a price that tore apart (my-entry-and-exit.md) anywhere it was read.

## Traits, stages, signs

31 traits on the day of the setup, by the screens' own functions where there is one (pocket pivot,
Bull Snort, ADR, RS rating). Breadth is counted as the Breadth panel's; a test holds the two together.

**Results.** A figure counts from the day after its results day (`results_days.rs`). Where that day is
an estimate, which is made with later volumes, not before the law's last day; where none is known, 60
days after a quarter, 120 after a year (2020's deadlines were moved to July). screener.in's pages have
about 13 quarters, so growth by the quarter exists for about two years; the profit and loss table's
full years stand in before, in rows of their own. The two are never in one figure. Restated as today's
pages have them. Nothing for companies that left, many of them failures: growth compares survivors. No
growth from a loss or nought. By the quarter it spans too few years to be judged: Too few, always.

**Stages**: the middle of the winners whose trend is over, at the start, setup, halfway, top and end.

**Signs**: the eight weeks to a winner's top against the ordinary weeks of its own rise (at least eight
weeks from the setup and from the top). A top is the highest close there was, so strength before it is
found on prices of chance too, a wider daily range with it: that is called built in. Only weakness can be a sign.

## Judged

Of 100 pairs of a winner and a failure, in how many is the winner higher (ties half).

- **Like for like.** A trend ends at the average, so a stock far over it has more room before it ends,
  and one that swings more gets to +50% more easily. On random walks these two, and through them base
  depth, pocket pivots and up/down volume, came out "Strong". Pairs are therefore of the same tenth of
  distance over the average and quarter of 20-day range, and those two themselves are "Built in".
- **Crowds.** Setups are drawn in blocks of twelve months, 3,000 times; the spread widened by
  √(n/(n−1)) for n blocks; Student's t with n − 1. For a market's trait, no more blocks than there were
  up and down markets: one turns when the share over the 50-day, having been over 60%, falls under
  40%, or the other way.
- **The newest nine months** are in no comparison, share by market or setup, or checklist: failures end
  sooner than winners get to +50%. They are in the list, the scoreboard and the years.
- **Strong**: passes Holm over all traits; 60 pairs or more; the same way in both halves; for a stock's
  trait also 55 or more within the same week. **Some**: p under 0.05 alone, 55 or more, both halves.
  **Too few**: under 30 of either, or under 5 blocks. **No real gap**: the rest.

**Checklist.** Chosen on every setup up to the end of 2022 by what was known of it at the end of 2023:
+50% by then or not, ended by then or not. (Taking the trends over by then dropped the winners still
running.) p under 0.10 with at least four blocks, 55 pairs, both halves; the surest first, at most
five, none ranking setups like one before it (Spearman over 0.6); the cut-off the round figure that
parts them best with 15 to 85% on a side, if setups with it won 1.2 times as often. *Held up*: setups
from 2024 on with it won at least 1.2 times as often as those without, and 55 pairs the same way; under
30 on a side, too few. The rates before flatter it: it was picked for them. The setups of 2023 are in
neither part. The later years were read by four studies before: a clue, no proof.

## What chance alone gives

Markets where nothing tells what comes next, 320 stocks over 2,200 sessions: one drift, months calm and
wild for all at once, stocks calm and wild, holidays (`clustered` in `plans/tests/winners.rs`;
`how_often_chance_is_called_something` counts, run by hand). Percent of markets:

| | blocks of 3 months, as first written | now |
|---|---|---|
| markets tried | 200 | 300 |
| any trait Strong | 16.5 | 4.3 |
| Some, traits a market of 20 judged | 2.0 | 1.3 |
| RS rating: Strong, Some | 8, 23 | 2.7, 18 |
| above the 200-day | 7, 14 | 1.7, 16 |
| new highs | 4, 13 | 0.3, 13 |
| base length | 2, 22 | 0, 10 |
| base depth | 3, 18 | 0.3, 9 |
| daily range before a top: Strong, Some | 6, 15 | 0, 1 |
| checklist points that held up, of 100 | 28 | 30 |
| a trait 61 to 62 pairs of 100 apart: found Strong | 73 | 59 |

So a Strong is worth something, a Some of the RS rating, the 200-day breadth, new highs or base length
little, and a checklist point that held up is no proof. Matching on the year's daily range in place of
20 days' was tried: with it there was no less Strong and more Some (1.75 a market against 1.3).

## Files

The run holds every case and its traits, and the market by week. The cases drawn (weekly bars, pocket
pivots, results) are lines of `{data}/edgelab/stories/{id}.jsonl`, removed with the run and kept
for the newest eight studies, read one at a time by `GET /api/edgelab/runs/{id}/stories/{n}` (the owner's alone, `Cache-Control: private`).
