# Smoothness: does it grind, or whip up and down?

Two stocks can both double in a year, one in a steady climb, the other through
three falls of a third. **Smoothness** tells them apart: one number, 0 (whips up
and down) to 100 (a clean grind), and a word:

| Number | Word |
|---|---|
| 75 to 100 | Very smooth |
| 60 to 74 | Smooth |
| 45 to 59 | Average |
| 25 to 44 | Choppy |
| under 25 | Very choppy |

**Hard to trade** in place of the word: on more than 10% of its days it could
not be traded (locked at a circuit, or no trade). No number: **Too new**,
**Rarely traded**, or **Too few bars** on a timeframe other than the day.

It judges the move under way, **bottom to top**: from the low to now. What came
before the low counts a little. It says nothing of how far a stock goes, how
wide its days are (that is ADR) or where it goes next. A smooth fall reads
"Smooth, falling". The market regime's "choppy" is another thing: the whole
market's state.

## Where it shows

| Place | What |
|---|---|
| Chart's info box | "Smoothness: Smooth · 70 · W" after ATR: of **the chart's own timeframe**, the tag last. On hover the move, its swings, the three parts and how far back it read. On by default, switched and moved in the box's settings as every row is. On an index's or a coin's chart the box is off until turned on (Indicators, or Chart settings → Labels), and has this row alone. |
| Stock 360 | The daily figure. |
| Screener | A sortable **Smooth** column, daily (↓ after a stock that fell), and **Hide choppy** in the toolbar. |
| Market Pulse (Top Picks), Sectors (a group's stocks) | The daily figure a row, and the same **Hide choppy**. |
| Screener export | The picture gains "Smooth"; the CSV "Smoothness", its word, the swings and how deep. |

**Hide choppy** is off until asked for. On, it keeps stocks that are Average or
better *and rising*, and those too new to judge; it says how many it hides. Its
menu also takes a least number (a stock without one goes). One choice for all
three lists, kept in the browser. No screen, score or automatic order reads it.

## How it is worked out (crates/screens/src/smooth.rs)

On the log of the closes. The unit of size is the stock's **typical bar** (the
median true range over the window), so the measure means the same for a calm
stock and a fast one, on 5-minute bars and on weekly ones.

| Part | Share | What |
|---|---|---|
| Straightness | 40% | R² against its own steady line, the mean of the whole and of the whole without its best week (a 50th of the window): one jump is no steady climb. 0.9 is full marks. |
| Swings | 30% | Every pullback of 2.5 typical bars or more, their depths added up, against all the ground covered upward. How many and how deep in one figure; 90% given back is nothing. |
| Depth | 30% | How far under its last high it stood, root mean square over every bar, in typical bars, for the time taken. |

- **The move** starts at the last close within one typical bar of the window's
  lowest. It weighs 85% and the whole window 15% once it is 30% of the window
  long (75 days). Shorter, it weighs less in proportion: three weeks' bounce is
  judged mostly on the year around it.
- **A recovery is no advance**: the move weighs in full once it is half as far
  again as the fall before it, and nothing under three quarters of that fall.
  A stock that goes 75, 18, 65, 25, 72 is Very choppy however clean its last leg.
- A **falling** stock is the same upside down, from its high. Rising: both the
  window's line and its ends go up; falling: both down; else sideways.
- **Days it could not be traded** (one price all day, no trade, no bar) take 2
  points for each percent past the first 5%; past 10% the word says so.
- A gap of 30% or more between a close and the next open is a split or a
  demerger not adjusted for, never a move. A smaller demerger the server has no
  factor for still reads as a fall.
- Absolute, not a rank: a stock's number does not move because others did.

### Timeframes

| Bars of | Reads the last | Needs |
|---|---|---|
| up to 5 minutes | 750 (ten NSE sessions of 5m) | 300 |
| up to 30 minutes | 500 (twenty sessions of 15m) | 200 |
| up to a day | 400 (about three months of 1h) | 160 |
| a day | 250 (a year) | 100 |
| 2 and 3 days | 200 | 80 |
| a week | 156 (three years) | 60 |
| two weeks | 104 | 40 |
| a month and longer | 60 (five years) | 24 |

- The size of a swing goes by the root of the window (2.5 typical bars over 250,
  4.3 over 750): a path of four times the bars wanders twice as far.
- **Overnight** on a chart shorter than a day, the gap from one session to the
  next counts as one typical bar's move at most: no one could trade through it,
  and one 2% gap is thirty bars' worth of 5 minutes. Where the stock went is
  still read with the gaps in. A market open round the clock has none.
- One price all through a bar is ordinary in a small stock's quiet minutes, so
  there it counts only past 20% of the bars, and the word says so past 40%.

One implementation: the server measures daily bars for the screens and every
stock's health; the page measures a chart's own with the same Rust
(`crates/smooth-wasm`, a module of its own loaded with the first box that needs
it, so neither the engine nor the page's script grows). It reads closed bars
only, again when one closes, and in a bar replay those before its cursor. On a
stock's daily chart the box shows the server's figure itself, so it is the
Screener's always: the whole days' while the market is open, today in it once
closed. In a replay the page works the daily one out too.

Why not the textbook Choppiness Index: over 14 days it tells a trend from a
range, so every tight base reads as choppy, which is what a swing trader waits for.

## How the marks were set

First by eye on NSE's own daily files, then by the owner's (26 December 2026):
ETERNAL, judged from its low, is smooth; KPL is above ZYDUSLIFE, whose climb has
more swings; CUBEXTUB's climb is cleaner than its fall and is no zero. The
shares, the size of a swing and the weights can each be moved a good way without
changing the order much. Checked on fifteen stocks not used, one drawn from each
fifteenth of the risers.

| Year to 24 December 2026 | Very smooth | Smooth | Average | Choppy | Very choppy | Hard to trade | Too new |
|---|---|---|---|---|---|---|---|
| All liquid (1,900) | 7% | 10% | 15% | 23% | 39% | 2% | 6% |
| Rising, up 30% or more (392) | 20% | 21% | 23% | 23% | 9% | 4% | – |

Most stocks went nowhere in that year, and a stock going nowhere is choppy; the
words are spread for the ones that rose. From one day to the next the number
moves by a point on average, and by more than 20 for one stock in 500: when a
fall turns to a rise, or a new low starts the count again.

On shorter bars it was looked at on eight large stocks and NIFTY 50 (5, 15 and
60 minutes, 28 sessions), not on small ones.
