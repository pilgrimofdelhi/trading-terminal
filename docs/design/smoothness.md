# Smoothness: does it grind, or whip up and down?

Two stocks can both double in a year, one in a steady climb, the other through
three falls of a third. **Smoothness** tells them apart: one number for every
stock, 0 (whips up and down) to 100 (a clean grind), and a word:

| Number | Word |
|---|---|
| 75 to 100 | Very smooth |
| 60 to 74 | Smooth |
| 40 to 59 | Average |
| 20 to 39 | Choppy |
| under 20 | Very choppy |

**Hard to trade** in place of the word: on more than 10% of its days it could
not be traded (locked at a circuit, or no trade). No number: **Too new** (under
about six months of days) or **Rarely traded**.

It says nothing of how far a stock goes, how wide its days are (that is ADR) or
where it goes next. A smooth fall reads "Smooth, falling". The market regime's
"choppy" is another thing: the whole market's state.

## Where it shows

| Place | What |
|---|---|
| Chart's info box, Stock 360 | "Smoothness: Smooth · 67" after ATR; its parts and the last six months on hover. On by default, switched and moved in the box's settings as every row is. |
| Screener | A sortable **Smooth** column (↓ after a stock that fell), and **Hide choppy** in the toolbar. |
| Market Pulse (Top Picks), Sectors (a group's stocks) | The figure a row, and the same **Hide choppy**. |
| Screener export | The picture gains "Smooth"; the CSV "Smoothness", its word and the six months. |

**Hide choppy** is off until asked for. On, it keeps stocks that are Average or
better *and rising*, and those too new to judge; it says how many it hides. Its
menu also takes a least number for the year and for six months (a stock without
the figure goes), and shows the six months as a column. One choice for all
three lists, kept in the browser. No screen, score or automatic order reads it.

## How it is worked out (crates/screens/src/smooth.rs)

From the log of the adjusted daily closes of the last 365 days, at least 120 of
them traded:

| Part | Share | What | Full marks |
|---|---|---|---|
| Straightness | 35% | R² of the price against its own steady line | 0.9 |
| Pullbacks | 40% | How far under its last high it stood, root mean square over every day, so deep and long ones count most: e^(−(d − 3%) / 12%) | 3% |
| Progress | 25% | Ground made over ground walked, in 5-day steps | 0.4 |

- Its **best week is set aside** for straightness and progress: one jump in a
  flat year is no steady climb.
- **Days it could not be traded** (one price all day, no trade, no bar) take 2
  points for each percent of the days over the first 2%. A stock locked at its
  circuit day after day draws the smoothest line of all.
- A **falling** stock is measured upside down. Rising: both its line and its
  ends go up; falling: both down; else sideways.
- A gap of 30% or more between a close and the next open is a split or a
  demerger not adjusted for, never a move, and is taken out. A smaller demerger
  the server has no factor for still reads as a fall.
- Six months, and a stock with less than a year, are held to the same
  yardstick: pullbacks and progress scaled by the root of the time.
- Absolute, not a rank: a stock's number does not move because others did.

Why not the textbook Choppiness Index: over 14 days it tells a trend from a
range, so every tight base reads as choppy, which is what a swing trader waits for.

## How the marks were set

By eye on NSE's own daily files, December 2024 to 24 December 2026: 1,900
liquid stocks (₹20 and ₹50 lakh a day), with sheets of 40 charts at a time
sorted by the number. As the server then works them out:

| | Very smooth | Smooth | Average | Choppy | Very choppy | Hard to trade | Too new |
|---|---|---|---|---|---|---|---|
| All liquid | 5% | 7% | 15% | 30% | 34% | 2% | 7% |
| Up 30% or more in the year (389) | 14% | 17% | 29% | 25% | 10% | 5% | – |

Most stocks went nowhere in that year, and a stock going nowhere is choppy; the
words are spread for the ones that rose. From one day to the next the number
moves by half a point on average. The year and the six months agree only loosely
(correlation 0.34): a smooth year can end in a rough half.
