# Deep Dive (once Winner Study)

More → Deep Dive. Any NSE or BSE stock's trends over its 30-week average, on the app's own chart, over all the years kept.

## What the words mean

The same as in the [Winners study](winners-study.md), from the same code (`crates/edgelab/src/plans/winners`); a test holds the two to the same cases.

- **Start**: a weekly close over the average of 30 weekly closes, after one under it. **End**: the next weekly close under it. A week counts once it is over; the present one is not drawn as an end.
- **Setup**: the first day in the trend that the Trend template, Flat base or VCP list had the stock, at most 30% under its 52-week high, with ₹10 crore a day traded.
- **Rise**: in the table and the ribbon, from the start's close to the top. In the list, and in what Train my eye tells, from the open after the setup, as the Winners study counts it: the two are not the same figure.
- **Top**: the highest close from the start to the end. Known only afterwards; one still going has none.
- **Pocket pivot**: on the chart, its own bars by the rule and in the colour of the Pocket Pivot Volume indicator: a bar that closed up on more volume than any down bar of the ten before, so a weekly chart marks weeks. In the table, the days, by the same rule. A setup's figure (Facts) is the Winners study's, by the Screener's rule, which also asks for a close over the 50-day average: it can be lower.

- **Bull Snort**: the indicator's: three times the 50-bar average volume or more, closed up and in the top 35% of the bar's range. Where that indicator is on the chart and marks them itself, they are not marked twice.
- **Above-average volume**: the chart's own volume bars in the indicator's colours: pocket pivots, then up and down bars on more than the 50-bar average, the rest grey. A spike far over the others in view is cut, as in the indicator.

Two limits are the owner's (Chart settings → Trends), so the page applies them, not the server:

- **A trend is a rise of** 20% from the start's close to the top. One that ended with less is a **false start**. One still over the average with less is **too early to tell**, never a false start.
- **A rest is** 7 weeks or more from one weekly closing high to the next. The fall after the top of a trend that ended is no rest.

Sales and profit are drawn from the day they count, as in the figures of a setup: the day after the results came out; where that day is only estimated, the last day the law allows; where none is known, 60 days after a quarter and 120 after a year. As the companies restate them today: just after a demerger or a restatement a growth may set unlike figures against each other. Quarters where they are kept; before them, full years, marked "yr". A bar stands on nought and stops at 150%; its figure is written as it is.

The breadth is drawn in one of four styles (`trBreadthV`), the movers in one of three (`trMoversV`), picked in Show → Drawn as, or Chart settings → Trends:

- **One score** (usual): the average of the three shares of stocks above their 20, 50 and 200-day averages, in columns from 50. **Heat rows**: a row for each, no colour at half of the stocks, all of it at 15% or 85%. **Market phase**: Strong, over half above both their 200 and 20-day averages; Pullback, above the 200-day alone; Recovering, above the 20-day alone; Weak, neither. **Three lines**: each share. Nothing is said before the 200-day share is known. They describe the market; whether buying in one phase pays more has not been tested.
- **Up and down** (usual): two sets of columns. **Heat rows, daily**, **smooth delta** (the difference over ten days) and **all smooth** (all three over ten days): those up, those down and the difference, all of the colour at the heaviest day in twenty. **Delta, columns**: up less down. **Delta, line**: its average over ten days, whatever the chart's bars.

Growth is drawn as **Heat rows** (usual), a cell a report with its figure in it, or as **Columns**, pairs four weeks wide from the day the report counts (`trGrowthV`). A cell is as long as its report was the latest: about a quarter, or a year where only full years are kept.

Breadth and 4% movers are drawn by the day, the very figures a setup's day is read with, so a card and its strip agree; on a weekly chart the breadth is the week's last day's, and the movers its average. Words that do not fit their stretch are left out: the table has every rest, and a closer look every figure.

## In a link group

Its panel shares the group's stock as any other: one picked in the Screener or a watchlist of the group is studied, one picked in the study goes to the group's chart. A group on an index or a coin leaves the study on its last stock. Unlinked, it keeps its own.

## On any chart

Chart settings → Show → Trends (off until switched on). Every part has its own switch, colour, width and line, kept as the chart's other settings are: with the chart, over the theme. In a bar replay the server is asked for the stock as it stood on the last day that was over (`until=`): in the middle of a day or a week, the day before. In the module the facts and the table are put away meanwhile, for they know what came after.

## Train my eye

The set is 50 winners and failures of the newest Winners study in an order of chance, as they come: the share of winners is the study's, and the page says it. The server gives each under a false name, moved back 20 to 40 years by whole weeks, the setup's close as 100 and its volume as a million. No bar, result, breadth or figure after the day is sent until he answers. The stock's sector is not sent either. One whose prices are no longer kept is passed over. An answer goes with the false name of the chart it is to, so that a second tab cannot answer another. What cannot be hidden: the shape of the chart itself, to one who remembers it.

## On the server

`bins/server/src/winner_study.rs`, `/api/winner-study/*`: the owner's alone, never in a shared cache.

- `stock?market=[&until=]`, `market`, `cases`, `notes` (GET, PUT), `train`, `train/more`, `train/answer`, `train/new`.
- The RS ratings and the breadth need every company. They are worked out once a day's prices, in the background, and kept in `{data}/winner-study/market.json`; until then the day before's are used, and the very first time the page waits.
- Tags and notes: `{data}/winner-study/notes.json`. The set and score of Train my eye: `training.json`. Both are in the data folder, and so in its backup.

## For the page's checks

`web/scripts/mock-winner-study.json` is the server's own answer on an invented market:

    WSTUDY_JSON=$PWD/web/scripts/mock-winner-study.json cargo test -p tradoor-server write_the_page_s_answers -- --ignored

## Its chart

An ordinary chart in all but this: no order from it, and nothing of the reader's in its pictures. Indicators, their settings and custom timeframes, its own timeframe, scale and panes are kept with the panel; a flow (`study indicators`) holds its figures to the ordinary chart's.
