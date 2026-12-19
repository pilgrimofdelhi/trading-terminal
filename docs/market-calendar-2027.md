# NSE trading holidays 2027: the brokers' common dates

**Status (19 Dec 2026): NSE has not published its 2027 circular yet.** The
app's built-in 2027 list (`NSE_HOLIDAYS` in `crates/brokers/src/clock.rs` and
`web/src/lib/market-clock.ts`) holds the dates that at least three independent
broker or market sites agree on. **Replace it with NSE's circular once it is
out.** Until then, `{data}/nse/sessions.json` can add or remove a day without a
release (see the top of `clock.rs`).

How to spot NSE's circular: NSE's circulars RSS feed,
<https://nsearchives.nseindia.com/content/RSS/Circulars.xml>, lists every new
circular. The 2026 list came as NSE/CMTR/71775 (Capital Market) and
NSE/FAOP/71777 (F&O), both dated 12 Dec 2025. On 19 Dec 2026 the feed's latest
30 items (all dated 18 Dec 2026, up to CMTR/78072) held no holiday circular.

## Method

- A date goes in when at least three of the sources below list it as an NSE
  equity trading holiday on a weekday.
- A date that only one or two sources give, or where a source's alternative
  is not shared by three others, is listed as unconfirmed and left out.
- Lunar dates that some calendars put a day apart are added on the majority
  date with "(tentative)" in their name.

The sources were read through web search (the sandbox cannot open the pages),
on 19 Dec 2026. Each says its list is tentative.

| Source | Kind | URL | 2027 weekday holidays it gives |
|---|---|---|---|
| Choice Broking | broker | <https://choiceindia.com/news/stock-market-holidays-2027-tentative-holiday-list> | 26 Jan, 10 Mar, 22 Mar, 26 Mar, 15 Apr, 19 Apr, 17 May, 16 Jun, 29 Oct (14 Apr not listed) |
| Pocketful (Pace Stock Broking), checked 1 Dec 2026 | broker | <https://www.pocketful.in/blog/personal-finance/stock-market-holidays-2027/> | 26 Jan, 10 Mar, 22 Mar (central list: 23 Mar), 26 Mar, 14 Apr, 15 Apr, 19 Apr, 17 May, 16 Jun, 29 Oct (Muhurat expected); about 251 sessions |
| Alice Blue, dated 24 Nov 2026 | broker | <https://aliceblueonline.com/stock-market-holidays-2027> | 26 Jan, 10 Mar, 22 Mar (some lists 23), 26 Mar, 14/15/19 Apr, 17 May, 16 Jun (may move to 15), 29 Oct (Muhurat expected) |
| aoccalculator.in | market site | <https://aoccalculator.in/stock-market-holidays> | the same ten, incl. 14 Apr and 16 Jun |
| beinoptions.com | market site | <https://www.beinoptions.com/in/stock-market-holidays-2027> | 14 Apr (fixed), 22 Mar (Mumbai date; central list 23 Mar), 16 Jun (some 15 Jun), and the rest of the ten |
| wellstrack.com | market site | <https://wellstrack.com/stock-market-holidays-2027> | 14 Apr, 22 Mar, 16 Jun and the rest; lunar dates flagged |
| Quantsapp | market site | <https://www.quantsapp.com/stock-market-holidays/2027> | 26 Jan, Diwali 29 Oct (Muhurat) |
| CalendarLabs | calendar | <https://www.calendarlabs.com/nse-market-holidays-2027/> | 26 Jan, 22 Mar, 26 Mar, Muharram 15 Jun; Diwali listed twice on 29 Oct |
| InstaPDF | calendar | <https://instapdf.in/nse-holiday-list-2027/> | Holi 23 Mar, Muharram 15 Jun, Balipratipada 1 Nov |
| CGEWCC Mumbai (central govt offices in Maharashtra) | govt list, not NSE | <https://www.staffnews.in/2026/12/maharashtra-central-government-holidays-2027.html> | Holi 23 Mar, Bakri Id 17 May, Muharram 16 Jun |

Zerodha, Upstox, Groww, Angel One, 5paisa, Dhan, ICICI Direct, Kotak, Fyers,
Rupeezy and Samco had no 2027 list in the search results (Rupeezy, checked 26
Nov 2026, says NSE has not published one). Moneycontrol, Economic Times and
Livemint could not be searched from here.

## Confirmed (in the app)

| Date | Day | Holiday | Agreeing sources |
|---|---|---|---|
| 2027-01-26 | Tue | Republic Day | all |
| 2027-03-10 | Wed | Id-ul-Fitr (tentative: moon) | Choice, Pocketful, Alice Blue, aoccalculator |
| 2027-03-22 | Mon | Holi (tentative) | Choice, Pocketful, Alice Blue, aoccalculator, beinoptions, wellstrack, CalendarLabs |
| 2027-03-26 | Fri | Good Friday (Easter is 28 Mar 2027) | Choice, Pocketful, Alice Blue, aoccalculator, CalendarLabs |
| 2027-04-14 | Wed | Dr. Baba Saheb Ambedkar Jayanti | Pocketful, Alice Blue, aoccalculator, beinoptions, wellstrack |
| 2027-04-15 | Thu | Shri Ram Navami | Choice, Pocketful, Alice Blue, aoccalculator |
| 2027-04-19 | Mon | Shri Mahavir Jayanti | Choice, Pocketful, Alice Blue, aoccalculator |
| 2027-05-17 | Mon | Bakri Id (tentative: moon) | Choice, Pocketful, Alice Blue, aoccalculator, CalendarLabs, InstaPDF, CGEWCC |
| 2027-06-16 | Wed | Muharram (tentative: moon) | Choice, Pocketful, Alice Blue, aoccalculator, beinoptions, wellstrack, CGEWCC |
| 2027-10-29 | Fri | Diwali Laxmi Pujan | Choice, Pocketful, Alice Blue, aoccalculator, Quantsapp, CalendarLabs |

Ten weekday closures, 251 sessions in 2027.

Holidays that fall on a weekend in 2027 (no effect on trading): Mahashivratri
6 Mar (Sat), Maharashtra Day 1 May (Sat), Independence Day 15 Aug (Sun),
Ganesh Chaturthi 4 Sep (Sat), Gandhi Jayanti 2 Oct (Sat), Dussehra 9 Oct
(Sat), Diwali Balipratipada 30 Oct (Sat, per Pocketful), Guru Nanak Jayanti
14 Nov (Sun), Christmas 25 Dec (Sat).

## Unconfirmed (not in the app)

| Date | Claim | Sources | Why left out |
|---|---|---|---|
| 2027-03-23 (Tue) | Holi | central govt list, InstaPDF; mentioned as an alternative by Pocketful, Alice Blue, beinoptions | NSE follows Maharashtra's (Mumbai) date; the majority says 22 Mar |
| 2027-06-15 (Tue) | Muharram | CalendarLabs, InstaPDF; Alice Blue as an alternative | the majority says 16 Jun |
| 2027-03-11 (Thu) | Id-ul-Fitr | one Maharashtra calendar | one source |
| 2027-05-18 (Tue) | Bakri Id | one Maharashtra calendar | one source |
| 2027-11-01 (Mon) | Diwali Balipratipada | InstaPDF, signalz.in | two sources; Pocketful puts it on Sat 30 Oct |
| 2027-04-16 | Good Friday | one source (as reported in search) | one source, and wrong: Easter 2027 is 28 Mar |

## Muhurat trading 2027 (noted only, no special session built)

Pocketful, Alice Blue, aoccalculator, Quantsapp and beinoptions all expect the
Muhurat session on the evening of **Friday 29 Oct 2027** (Diwali Laxmi Pujan).
No source gives the timings yet; NSE announces them by circular a few weeks
before. When it does, add it to `sessions.json`:

```json
{ "special": [{ "date": "2027-10-29", "label": "Muhurat trading", "preOpen": "…", "open": "…", "close": "…" }] }
```
