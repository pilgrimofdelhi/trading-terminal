# What was tried

Tests that were in Edge Lab and were taken out on 25 December 2026: the owner judged them as not
working or failed. They read the same history as the tests that stayed, so it has been looked at
this many times more.

The figures here are the main ones. The rest is in the files the owner saved, and in the old runs
still on the server's disk (`{data}/edgelab/runs`, the newest 40 of their time). The code is in git
before the commit that took it out.

- **Whole universe** (PDH breakout, the rulebook's S1): its intraday entry on every liquid stock
  with 5-minute bars, also with sales and profit growth, market and relative-strength filters. It
  lost money after costs. The rule itself stays in the Trade Plan and the paper engine, which are
  not Edge Lab's.
- **Shortlists**: every screen's daily list crossed with entry models (S1, opening-range breakout,
  a dip in a strong stock) and their exits, hundreds of pairs, corrected for so many looks; also
  whether the strongest 30 of a list do better than the rest. The opening-range breakout
  looked good and failed the stress tests: about 0R with twice the slippage, and about -0.8R when
  the stop is taken as touched first in a bar. S1 lost on almost every list.
- **Swing plans**: four entries (a new uptrend, a pullback, already up 100%, a breakout from a
  base), fourteen exits, buying back, five ways to put the money in, on every NSE company. Nothing
  held up as clearly better than NIFTY 50 and random stocks. In the new uptrend entry an 8% stop with
  winners left to run did about as well as 15%, with about 72% stopped out. A close under the
  200-day average is far too late a way out for the owner: hence the next one.
- **My exit plan**: stops of 3 to 6% touched in the day, a quarter sold at +40% and at +50%, the
  rest under the 50-day average, from random days in strong stocks. +0.3 to +1.4% a trade; 63%
  (3% stop) to 32% (6%) stopped within five sessions, and about half of the stopped were over
  +40% within a year. Of all the exits only the 200-day average and the 20% trailing stop clearly
  beat NIFTY 50 and random stocks.

What came of them: My entry and exit, which stayed. The setups did not clearly beat a random day
of the same strong stocks, tight stops lost again, and the 20% trailing stop with a 15% first one
did best in the later part (+18% a year in the middle order, worst fall 18%). Tracking follows
that one forward, and Buying in parts asks whether a larger position can stand behind a tighter
stop.
