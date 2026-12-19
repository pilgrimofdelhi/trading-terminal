# Where company announcements come from

Code: `bins/server/src/filings.rs` (the store and the exchanges' own lists),
`filing_feeds.rs` (the RSS feeds, their schedule and gap checks),
`screener_news.rs` (screener.in). Served by `GET /api/filings`.

## Sources

| Source | What it gives | Limits |
|---|---|---|
| NSE `nsearchives.nseindia.com/content/RSS/Online_announcements.xml` | every NSE filing of the **current day**: company, PDF, summary, `|SUBJECT:` | today only; no symbol (taken from the PDF's name, else the company name) |
| BSE `www.bseindia.com/data/xml/announcements.xml` | every BSE filing of the **current day**: company, `<scripcode>`, PDF on www.bseindia.com, summary | today only; no subject or category (the subject is the summary's first sentence) |
| NSE `Financial_Results.xml` | results filed: period (`RELATING TO`), period ended, audited, consolidated | sometimes lists old filings; items older than 4 days are kept only for a day already on disk |
| NSE `Board_Meetings.xml` | meetings announced: purpose, meeting date | no saved sample yet (empty when written); read by `KEY:value` fields |
| NSE `Corporate_action.xml` | ex-date (in the title), purpose, record date, face value | also feeds the chart's action marks (`Filings::feed_actions`) |
| NSE `Insider_Trading.xml` | company, type of security, link to the XBRL disclosure | no names or quantities in the feed itself |
| NSE www JSON API, BSE `api.bseindia.com` | full history per company and per day | 403 (Akamai / BSE) from many home IPs: tried, then left alone (NSE 6 h, BSE 1 h) |
| screener.in | the 5 newest per company | anonymous reads only; one page each 15 s |

The RSS feeds hold the current day only, so **history is what the server keeps**:
each read's new items are added to the day files
(`{data}/filings/nse/YYYYMMDD.json`, `{data}/filings/bse/YYYYMMDD.json`, 90 days).
A day the server is off is lost unless the exchanges' own lists answer later.

## Schedule (IST)

- 08:00–24:00: both announcements feeds every 5 min; results, board meetings and
  insider feeds every 15 min; corporate actions every 30 min.
- 00:00–08:00: every feed hourly.
- A feed that errs is asked at 2×, 4×, 8× its interval (an hour at most); one that
  answers 403/401/429 is left alone an hour.
- About 38 requests an hour to the two hosts during the day, 6 an hour at night,
  besides the exchanges' own lists (tried every 15 min while they answer).

## Joining

- BSE scrip codes become NSE tickers through BSE's Bhavcopy (code and ISIN of each
  stock), else BSE's list of securities saved when it last answered (ISIN, ticker),
  else the company name. A company listed on BSE only stays BSE's.
- `filings::dedup_with`: a screener.in item goes when either exchange's own list has
  it; a BSE filing goes when NSE's own list has it — by the file a link names, else
  the same subject within 15 minutes. `Indices::place` then drops a BSE filing of
  the same kind within two hours of NSE's.

## Gaps

Each read's item count is logged (`filings feed read`) and each day's total once
the day is over. `/api/filings` `sources` carries `nse_rss_ok`, `bse_rss_ok`,
`nse_rss_at`, `bse_rss_at` (last good read, ms) and every feed under `feeds`. A feed
is not ok when it has erred for over an hour, or (an announcements feed) when it has been
read at or after 10:00 on a trading day and no read that day found an item. The Announcements panel says so.
