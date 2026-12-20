# Where company announcements come from

Code: `bins/server/src/filings.rs` (the store and the exchanges' own lists),
`filing_feeds.rs` (the RSS feeds, their schedule and gap checks),
`screener_news.rs` (screener.in). Served by `GET /api/filings`.

## Sources

| Source | What it gives | Limits |
|---|---|---|
| NSE `nsearchives.nseindia.com/content/RSS/Online_announcements.xml` | every NSE filing of the **current day**: company, PDF, summary, `|SUBJECT:` | today only; no symbol (taken from the PDF's name, else the company name) |
| BSE `www.bseindia.com/data/xml/announcements.xml` | every BSE filing of the **current day**: company, `<scripcode>`, PDF on www.bseindia.com, summary | today only; no subject or category (the subject is the summary's first sentence) |
| NSE `Financial_Results.xml` | results filed: period (`RELATING TO`), period ended, audited, consolidated | sometimes lists old filings; kept in their day (90 days at most). Standalone and consolidated results share a subject and link no file: told apart by time and summary |
| NSE `Board_Meetings.xml` | meetings announced: purpose, meeting date | no saved sample yet (empty when written); read by `KEY:value` fields |
| NSE `Corporate_action.xml` | ex-date (in the title), purpose, record date, face value | also feeds the chart's action marks (`Filings::feed_actions`) |
| NSE `Insider_Trading.xml` | company, type of security, link to the XBRL disclosure | no names or quantities in the feed itself |
| NSE www JSON API, BSE `api.bseindia.com` | full history per company and per day | 403 (Akamai / BSE) from many home IPs: tried, then left alone (NSE 6 h, BSE 1 h) |
| screener.in | the 5 newest per company | anonymous reads only; one page each 15 s |

The RSS feeds hold the current day only, so **history is what the server keeps**:
each read's new items are added to the day files
(`{data}/filings/nse/YYYYMMDD.json`, `{data}/filings/bse/YYYYMMDD.json`, 90 days;
older files are removed once a day).
A day the server is off is lost unless the exchanges' own lists answer later.

A day file the feeds made holds only what they gave. When an exchange's own list
of a whole day is read, it is written over the file with the feeds' rows it lacks
(structured feeds' items, corporate actions) and marked whole by `YYYYMMDD.full`.
Only a marked day stops the backfill or counts as settled (read after the day
ended); a file from before the marks counts when it holds the exchange's own rows.

Every answer is read to a cap (feeds and BSE's answers 8 MB, NSE's JSON 32 MB,
screener.in's pages 8 MB); a longer one is an error. The XML is read as text by tag
(no DTD or entity expansion); links pass `filings::safe_link` (https, NSE's or
BSE's hosts only, the host alone: no user name or port; no quotes or angle brackets).

## Schedule (IST)

- 08:00–24:00: both announcements feeds every 5 min; results, board meetings and
  insider feeds every 15 min; corporate actions every 30 min.
- 00:00–08:00: every feed hourly.
- A feed that errs is asked at 2×, 4×, 8× its interval (an hour at most); one that
  answers 403/401/429 is left alone an hour.
- From 23:57 each announcements feed is read once more, before it starts the new day.
- About 38 requests an hour to the two hosts during the day, 6 an hour at night,
  besides the exchanges' own lists (tried every 15 min while they answer).

## Joining

- BSE scrip codes become NSE tickers through BSE's Bhavcopy (code and ISIN of each
  stock), else BSE's list of securities saved when it last answered (ISIN, ticker),
  else the company name. A company listed on BSE only stays BSE's.
- `filings::dedup_with`: a screener.in item goes when either exchange's own list has
  it; a BSE filing goes when NSE's own list has it — by the file a link names, else
  the same subject within 15 minutes. A match by subject pairs each filing with one
  copy of each kind (BSE's, screener.in's), the nearest in time first, and never two
  different files on one exchange's site: two orders won minutes apart under one
  subject stay two. `Indices::place` then drops a BSE filing of the same kind within
  two hours of NSE's, again one BSE copy per NSE filing, the nearest.

## Who sees what

The filings are public. Which companies screener.in is read for is not: that set
is built from the owner's holdings, positions, trade plan and the accounts'
watchlists. So `/api/filings` without `market` carries screener.in's items for the
owner only (the answer is `Cache-Control: private`), and its `follow` list (the
holdings the browser keeps) is taken from the owner only, kept apart from other
readers' asks so they cannot push it out. A company's own list (`market=`) carries
its screener.in items for anyone: the reader asked for that company.

## Gaps

Each read's item count is logged (`filings feed read`) and each day's total once
the day is over. `/api/filings` `sources` carries `nse_rss_ok`, `bse_rss_ok`,
`nse_rss_at`, `bse_rss_at` (last good read, ms) and every feed under `feeds`. A feed
is not ok when it has erred for over an hour, or (an announcements feed) when it has been
read at or after 10:00 on a trading day and no read that day found an item. A special
session (Muhurat) is not such a day. The Announcements panel says so.
