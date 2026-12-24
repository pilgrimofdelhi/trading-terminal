//! NSE's sessions and holidays: the server's copy of web/src/lib/market-clock.ts,
//! with `{data}/nse/sessions.json` overrides.
//!
//! Mumbai time is UTC+5:30 all year (India keeps no summer time), so an IST
//! date and an IST minute are plain arithmetic on epoch milliseconds.
//!
//! A regular day, Monday to Friday but on NSE's trading holidays:
//!
//! | IST | Phase | Coarse state (as the web's) |
//! |---|---|---|
//! | 09:00–09:08 | pre-open order entry | pre-open |
//! | 09:08–09:15 | pre-open matching and buffer | pre-open |
//! | 09:15–15:30 | the normal market | open |
//! | 15:30–15:40 | closing price worked out | closed |
//! | 15:40–16:00 | post-close session, at the closing price | closed |
//!
//! `sessions.json` adds what the built-in list does not know:
//!
//! ```json
//! {
//!   "holidays": { "2027-02-17": "Mahashivratri" },
//!   "open": ["2027-02-01"],
//!   "special": [{ "date": "2026-11-08", "label": "Muhurat trading", "preOpen": "17:45", "open": "18:00", "close": "19:00" }]
//! }
//! ```
//!
//! `holidays` closes more days, `open` trades regular hours on a day the list
//! (or the weekend) would close, e.g. a Budget Saturday, and `special` is a
//! session of its own hours on that date, whatever the day, e.g. Muhurat
//! trading. A special session is a trading day; RVol's baseline should leave
//! it out (see [`NseClock::is_special`]).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::Path;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use tradoor_core::time::{DAY, MINUTE, civil_from_days, days_from_civil};

use crate::error::{BrokerError, Result};

/// IST is this far ahead of UTC.
pub const IST_OFFSET_MS: i64 = 19_800_000;
/// NSE's 09:15 IST as milliseconds after UTC midnight (03:45 UTC): the anchor
/// for `ChartTimeframe::align_at` and `fold_at`.
pub const NSE_ANCHOR_MS: i64 = 13_500_000;

/// Minutes after IST midnight.
pub const PRE_OPEN_MIN: u32 = 9 * 60;
pub const PRE_OPEN_MATCH_MIN: u32 = 9 * 60 + 8;
pub const OPEN_MIN: u32 = 9 * 60 + 15;
pub const CLOSE_MIN: u32 = 15 * 60 + 30;
pub const POST_CLOSE_MIN: u32 = 15 * 60 + 40;
pub const POST_CLOSE_END_MIN: u32 = 16 * 60;

/// How far `next_open` and friends look before giving up (a year of holidays
/// in an override file would be a mistake, not a calendar).
const SEARCH_DAYS: i64 = 400;

/// NSE's weekday trading holidays (equities), `YYYY-MM-DD` and the occasion:
/// the same list as `NSE_HOLIDAYS` in web/src/lib/market-clock.ts, kept in
/// step by hand (a test checks). 2027 is the brokers' common dates until NSE's
/// circular (due December 2026); `sessions.json` corrects it without a release.
pub const NSE_HOLIDAYS: &[(&str, &str)] = &[
    ("2026-01-15", "Municipal elections (Maharashtra)"),
    ("2026-01-26", "Republic Day"),
    ("2026-03-03", "Holi"),
    ("2026-03-26", "Shri Ram Navami"),
    ("2026-03-31", "Shri Mahavir Jayanti"),
    ("2026-04-03", "Good Friday"),
    ("2026-04-14", "Dr. Baba Saheb Ambedkar Jayanti"),
    ("2026-05-01", "Maharashtra Day"),
    ("2026-05-28", "Bakri Id"),
    ("2026-06-26", "Muharram"),
    ("2026-09-14", "Ganesh Chaturthi"),
    ("2026-10-02", "Mahatma Gandhi Jayanti"),
    ("2026-10-20", "Dussehra"),
    ("2026-11-10", "Diwali Balipratipada"),
    ("2026-11-24", "Prakash Gurpurb Sri Guru Nanak Dev"),
    ("2026-12-25", "Christmas"),
    // 2027: until NSE's circular (not out as of 19 Dec 2026), the weekday
    // closures that at least three broker/market sites agree on: Choice
    // Broking, Pocketful, Alice Blue, aoccalculator.in, beinoptions.com and
    // wellstrack.com (URLs and dissents in docs/market-calendar-2027.md).
    // "(tentative)": a lunar date some calendars put a day apart.
    ("2027-01-26", "Republic Day"),
    ("2027-03-10", "Id-ul-Fitr (tentative)"),
    ("2027-03-22", "Holi (tentative)"),
    ("2027-03-26", "Good Friday"),
    ("2027-04-14", "Dr. Baba Saheb Ambedkar Jayanti"),
    ("2027-04-15", "Shri Ram Navami"),
    ("2027-04-19", "Shri Mahavir Jayanti"),
    ("2027-05-17", "Bakri Id (tentative)"),
    ("2027-06-16", "Muharram (tentative)"),
    ("2027-10-29", "Diwali Laxmi Pujan"),
];

/// A calendar date in Mumbai: days since 1970-01-01. Written `YYYY-MM-DD`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct IstDate(pub i64);

impl IstDate {
    /// `month` 1–12. `None` for a date that does not exist.
    pub fn from_ymd(year: i64, month: u32, day: u32) -> Option<Self> {
        if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
            return None;
        }
        let d = Self(days_from_civil(year, month, day));
        (d.ymd() == (year, month, day)).then_some(d)
    }

    /// The IST date `ms` (epoch UTC) falls on.
    pub fn of_ms(ms: i64) -> Self {
        Self((ms + IST_OFFSET_MS).div_euclid(DAY))
    }

    pub fn ymd(self) -> (i64, u32, u32) {
        civil_from_days(self.0)
    }

    /// 0 = Sunday, like `getUTCDay`.
    pub fn weekday(self) -> u32 {
        (self.0 + 4).rem_euclid(7) as u32
    }

    pub fn is_weekend(self) -> bool {
        matches!(self.weekday(), 0 | 6)
    }

    pub fn add_days(self, n: i64) -> Self {
        Self(self.0 + n)
    }

    /// UTC midnight of this date: the `open_time` of its daily bar, as the
    /// bhavcopy's (an NSE session, 03:45–10:00 UTC, sits inside it).
    pub fn utc_midnight_ms(self) -> i64 {
        self.0 * DAY
    }

    /// The instant `minute` minutes after this date's IST midnight.
    pub fn at_minute(self, minute: u32) -> i64 {
        self.0 * DAY + i64::from(minute) * MINUTE - IST_OFFSET_MS
    }

    /// `Mon`, `Tue`… as the web's `toLocaleDateString('en-IN', { weekday: 'short' })`.
    pub fn short_weekday(self) -> &'static str {
        ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"][self.weekday() as usize]
    }
}

impl fmt::Display for IstDate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (y, m, d) = self.ymd();
        write!(f, "{y:04}-{m:02}-{d:02}")
    }
}

impl FromStr for IstDate {
    type Err = String;

    fn from_str(s: &str) -> std::result::Result<Self, String> {
        let bad = || format!("not a YYYY-MM-DD date: {s:?}");
        let mut parts = s.trim().splitn(3, '-');
        let mut next = || parts.next().and_then(|p| p.parse::<i64>().ok());
        let (y, m, d) = (next().ok_or_else(bad)?, next().ok_or_else(bad)?, next().ok_or_else(bad)?);
        let (m, d) = (u32::try_from(m).map_err(|_| bad())?, u32::try_from(d).map_err(|_| bad())?);
        Self::from_ymd(y, m, d).ok_or_else(bad)
    }
}

impl Serialize for IstDate {
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for IstDate {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        String::deserialize(d)?.parse().map_err(serde::de::Error::custom)
    }
}

/// A time of day in IST, minutes after midnight. Written `HH:MM`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct IstTime(pub u32);

impl fmt::Display for IstTime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:02}:{:02}", self.0 / 60, self.0 % 60)
    }
}

impl FromStr for IstTime {
    type Err = String;

    fn from_str(s: &str) -> std::result::Result<Self, String> {
        let bad = || format!("not an HH:MM time: {s:?}");
        let (h, m) = s.trim().split_once(':').ok_or_else(bad)?;
        let (h, m) = (h.parse::<u32>().map_err(|_| bad())?, m.parse::<u32>().map_err(|_| bad())?);
        if h > 23 || m > 59 {
            return Err(bad());
        }
        Ok(Self(h * 60 + m))
    }
}

impl Serialize for IstTime {
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for IstTime {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        String::deserialize(d)?.parse().map_err(serde::de::Error::custom)
    }
}

/// A session with hours of its own, e.g. Muhurat trading.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpecialSession {
    pub date: IstDate,
    pub label: String,
    #[serde(default)]
    pub pre_open: Option<IstTime>,
    pub open: IstTime,
    pub close: IstTime,
}

/// The contents of `{data}/nse/sessions.json`. Every field may be left out.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionOverrides {
    /// More holidays, date to occasion.
    #[serde(default)]
    pub holidays: BTreeMap<IstDate, String>,
    /// Days that trade regular hours although the list or the weekend says not.
    #[serde(default)]
    pub open: Vec<IstDate>,
    #[serde(default)]
    pub special: Vec<SpecialSession>,
}

/// A day's trading hours, IST minutes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Hours {
    pub pre_open: Option<IstTime>,
    pub open: IstTime,
    pub close: IstTime,
    /// Regular days only: NSE's post-close session ends at 16:00.
    pub post_close_end: Option<IstTime>,
}

impl Hours {
    pub const REGULAR: Hours = Hours { pre_open: Some(IstTime(PRE_OPEN_MIN)), open: IstTime(OPEN_MIN), close: IstTime(CLOSE_MIN), post_close_end: Some(IstTime(POST_CLOSE_END_MIN)) };
}

/// What kind of day a date is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum DayKind {
    Regular,
    Special { label: String },
    Holiday { name: String },
    Weekend,
}

/// The web's three states.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Session {
    PreOpen,
    Open,
    Closed,
}

/// Where in the day, finer than [`Session`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Phase {
    /// 09:00–09:08: orders collected.
    PreOpen,
    /// 09:08–09:15: the auction matched, then a buffer.
    PreOpenMatch,
    Open,
    /// 15:30–15:40: the closing price is worked out.
    Closing,
    /// 15:40–16:00: trades at the closing price.
    PostClose,
    Closed,
}

impl Phase {
    pub fn session(self) -> Session {
        match self {
            Phase::PreOpen | Phase::PreOpenMatch => Session::PreOpen,
            Phase::Open => Session::Open,
            Phase::Closing | Phase::PostClose | Phase::Closed => Session::Closed,
        }
    }
}

/// The answer of `/api/nse/session`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionState {
    pub state: Session,
    pub phase: Phase,
    /// The IST date and `HH:MM` now.
    pub date: IstDate,
    pub ist: String,
    pub trading_day: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub holiday: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub special: Option<String>,
    /// Today's normal market, epoch ms, on a trading day.
    pub open_ms: Option<i64>,
    pub close_ms: Option<i64>,
    /// The next opening and closing strictly after now.
    pub next_open_ms: Option<i64>,
    pub next_close_ms: Option<i64>,
    /// As the web's: `Tue 09:15 · in 17h 45m` while closed, else empty.
    pub next: String,
}

/// NSE's calendar: the built-in holidays plus overrides.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NseClock {
    holidays: BTreeMap<IstDate, String>,
    open: BTreeSet<IstDate>,
    special: BTreeMap<IstDate, SpecialSession>,
}

impl Default for NseClock {
    fn default() -> Self {
        Self::new()
    }
}

impl NseClock {
    /// The built-in calendar, no overrides.
    pub fn new() -> Self {
        let holidays = NSE_HOLIDAYS.iter().map(|(d, name)| (d.parse::<IstDate>().expect("built-in holiday date"), name.to_string())).collect();
        Self { holidays, open: BTreeSet::new(), special: BTreeMap::new() }
    }

    /// The built-in calendar with `o` on top.
    pub fn with_overrides(o: SessionOverrides) -> Self {
        let mut clock = Self::new();
        clock.holidays.extend(o.holidays);
        clock.open.extend(o.open);
        clock.special.extend(o.special.into_iter().map(|s| (s.date, s)));
        clock
    }

    /// The built-in calendar with overrides from a `sessions.json` body.
    pub fn from_json(json: &str) -> Result<Self> {
        let o: SessionOverrides = serde_json::from_str(json).map_err(|e| BrokerError::Config(format!("nse/sessions.json: {e}")))?;
        for s in &o.special {
            if s.open >= s.close || s.pre_open.is_some_and(|p| p > s.open) {
                return Err(BrokerError::Config(format!("nse/sessions.json: {} {}: opens after it closes", s.date, s.label)));
            }
        }
        Ok(Self::with_overrides(o))
    }

    /// The built-in calendar with `{data}/nse/sessions.json` on top, when that
    /// file is there. A file that cannot be read is an error, not ignored: a
    /// wrong calendar would gate the feed wrongly all day.
    pub fn load(data_dir: &Path) -> Result<Self> {
        let path = data_dir.join("nse").join("sessions.json");
        match std::fs::read_to_string(&path) {
            Ok(json) => Self::from_json(&json),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::new()),
            Err(e) => Err(BrokerError::Config(format!("{}: {e}", path.display()))),
        }
    }

    /// The calendar as a chart reads it: the holidays, and the days with hours
    /// of their own (day, open, close: IST minutes), a weekend's day opened included.
    pub fn calendar(&self) -> (Vec<i64>, Vec<(i64, u32, u32)>) {
        let closed = self.holidays.keys().filter(|d| self.holiday(**d).is_some()).map(|d| d.0).collect();
        let opened = self.open.iter().filter(|d| d.is_weekend() && !self.special.contains_key(d)).map(|d| (d.0, OPEN_MIN, CLOSE_MIN));
        (closed, self.special.values().map(|s| (s.date.0, s.open.0, s.close.0)).chain(opened).collect())
    }

    /// The IST date `ms` falls on.
    pub fn ist_date(ms: i64) -> IstDate {
        IstDate::of_ms(ms)
    }

    /// Minutes after IST midnight, `ms`'s.
    pub fn ist_minute(ms: i64) -> u32 {
        ((ms + IST_OFFSET_MS).rem_euclid(DAY) / MINUTE) as u32
    }

    pub fn day_kind(&self, date: IstDate) -> DayKind {
        if let Some(s) = self.special.get(&date) {
            return DayKind::Special { label: s.label.clone() };
        }
        if self.open.contains(&date) {
            return DayKind::Regular;
        }
        if let Some(name) = self.holidays.get(&date) {
            return DayKind::Holiday { name: name.clone() };
        }
        if date.is_weekend() { DayKind::Weekend } else { DayKind::Regular }
    }

    /// The holiday `date` is, if it is one (and no override opens it).
    pub fn holiday(&self, date: IstDate) -> Option<&str> {
        if self.special.contains_key(&date) || self.open.contains(&date) {
            return None;
        }
        self.holidays.get(&date).map(String::as_str)
    }

    /// Whether `date` has a session, regular or special.
    pub fn is_trading_day(&self, date: IstDate) -> bool {
        matches!(self.day_kind(date), DayKind::Regular | DayKind::Special { .. })
    }

    /// Whether `date`'s session is a special one (Muhurat and the like).
    pub fn is_special(&self, date: IstDate) -> bool {
        self.special.contains_key(&date)
    }

    /// `date`'s hours, when it trades.
    pub fn hours(&self, date: IstDate) -> Option<Hours> {
        match self.day_kind(date) {
            DayKind::Regular => Some(Hours::REGULAR),
            DayKind::Special { .. } => self.special.get(&date).map(|s| Hours { pre_open: s.pre_open, open: s.open, close: s.close, post_close_end: None }),
            DayKind::Holiday { .. } | DayKind::Weekend => None,
        }
    }

    /// When `date`'s market opens (09:15 IST on a regular day), epoch ms.
    pub fn session_open_ms(&self, date: IstDate) -> Option<i64> {
        self.hours(date).map(|h| date.at_minute(h.open.0))
    }

    /// When `date`'s market closes (15:30 IST on a regular day), epoch ms.
    pub fn session_close_ms(&self, date: IstDate) -> Option<i64> {
        self.hours(date).map(|h| date.at_minute(h.close.0))
    }

    /// The first market opening strictly after `ms`.
    pub fn next_open(&self, ms: i64) -> Option<i64> {
        let today = IstDate::of_ms(ms);
        (0..SEARCH_DAYS).filter_map(|i| self.session_open_ms(today.add_days(i))).find(|&t| t > ms)
    }

    /// The first market close strictly after `ms`.
    pub fn next_close(&self, ms: i64) -> Option<i64> {
        let today = IstDate::of_ms(ms);
        (0..SEARCH_DAYS).filter_map(|i| self.session_close_ms(today.add_days(i))).find(|&t| t > ms)
    }

    /// The trading day before `date`.
    pub fn prev_trading_day(&self, date: IstDate) -> Option<IstDate> {
        (1..=SEARCH_DAYS).map(|i| date.add_days(-i)).find(|&d| self.is_trading_day(d))
    }

    /// The trading day after `date`.
    pub fn next_trading_day(&self, date: IstDate) -> Option<IstDate> {
        (1..=SEARCH_DAYS).map(|i| date.add_days(i)).find(|&d| self.is_trading_day(d))
    }

    /// The `n` trading days before `date` (not `date` itself), oldest first.
    /// Special sessions count; leave them out with [`Self::is_special`] where a
    /// full day is wanted.
    pub fn trading_days_back(&self, date: IstDate, n: usize) -> Vec<IstDate> {
        let mut out = Vec::with_capacity(n);
        let mut d = date;
        while out.len() < n {
            match self.prev_trading_day(d) {
                Some(p) => {
                    out.push(p);
                    d = p;
                }
                None => break,
            }
        }
        out.reverse();
        out
    }

    /// Where in the day `ms` is.
    pub fn phase_at(&self, ms: i64) -> Phase {
        let date = IstDate::of_ms(ms);
        let Some(h) = self.hours(date) else { return Phase::Closed };
        let m = Self::ist_minute(ms);
        if m >= h.open.0 && m < h.close.0 {
            return Phase::Open;
        }
        if let Some(pre) = h.pre_open
            && m >= pre.0
            && m < h.open.0
        {
            let regular = h == Hours::REGULAR;
            return if regular && m >= PRE_OPEN_MATCH_MIN { Phase::PreOpenMatch } else { Phase::PreOpen };
        }
        if let Some(end) = h.post_close_end
            && m >= h.close.0
            && m < end.0
        {
            return if m < POST_CLOSE_MIN { Phase::Closing } else { Phase::PostClose };
        }
        Phase::Closed
    }

    /// Everything `/api/nse/session` says, as of `ms`.
    pub fn state_at(&self, ms: i64) -> SessionState {
        let date = IstDate::of_ms(ms);
        let phase = self.phase_at(ms);
        let state = phase.session();
        let m = Self::ist_minute(ms);
        let next_open_ms = self.next_open(ms);
        let next = match (state, next_open_ms) {
            (Session::Closed, Some(opens)) => {
                let day = IstDate::of_ms(opens);
                let left = (opens - ms).max(0);
                let (h, mins) = (left / 3_600_000, left % 3_600_000 / 60_000);
                format!("{} {} · in {h}h {mins:02}m", day.short_weekday(), IstTime(Self::ist_minute(opens)))
            }
            _ => String::new(),
        };
        SessionState {
            state,
            phase,
            date,
            ist: IstTime(m).to_string(),
            trading_day: self.is_trading_day(date),
            holiday: self.holiday(date).map(str::to_string),
            special: self.special.get(&date).map(|s| s.label.clone()),
            open_ms: self.session_open_ms(date),
            close_ms: self.session_close_ms(date),
            next_open_ms,
            next_close_ms: self.next_close(ms),
            next,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As the web test's: 14 Dec 2026 is a Monday.
    fn ist(h: u32, m: u32, day: u32) -> i64 {
        IstDate::from_ymd(2026, 12, day).unwrap().at_minute(h * 60 + m)
    }

    fn date(s: &str) -> IstDate {
        s.parse().unwrap()
    }

    #[test]
    fn nse_session_by_the_mumbai_clock() {
        let clock = NseClock::new();
        assert_eq!(clock.state_at(ist(9, 5, 14)).state, Session::PreOpen);
        assert_eq!(clock.state_at(ist(11, 42, 14)).state, Session::Open);
        assert_eq!(clock.state_at(ist(11, 42, 14)).ist, "11:42");
        assert_eq!(clock.state_at(ist(15, 30, 14)).state, Session::Closed);
        assert_eq!(clock.state_at(ist(15, 30, 14)).next, "Tue 09:15 · in 17h 45m");
        // Saturday evening: Monday morning.
        assert_eq!(clock.state_at(ist(20, 0, 19)).next, "Mon 09:15 · in 37h 15m");
    }

    #[test]
    fn a_holiday_is_closed_and_the_next_opening_skips_it() {
        let clock = NseClock::new();
        // Christmas 2026 is a Friday: closed, opening on Monday 28 December.
        let xmas = clock.state_at(ist(11, 0, 25));
        assert_eq!(xmas.state, Session::Closed);
        assert_eq!(xmas.holiday.as_deref(), Some("Christmas"));
        assert!(!xmas.trading_day);
        assert_eq!(&clock.state_at(ist(16, 0, 24)).next[..9], "Mon 09:15");
        assert_eq!(clock.next_open(ist(16, 0, 24)), Some(ist(9, 15, 28)));
    }

    #[test]
    fn phases_through_a_regular_day() {
        let clock = NseClock::new();
        let at = |h: u32, m: u32| clock.phase_at(ist(h, m, 14));
        assert_eq!(at(8, 59), Phase::Closed);
        assert_eq!(at(9, 0), Phase::PreOpen);
        assert_eq!(at(9, 8), Phase::PreOpenMatch);
        assert_eq!(at(9, 14), Phase::PreOpenMatch);
        assert_eq!(at(9, 15), Phase::Open);
        assert_eq!(at(15, 29), Phase::Open);
        assert_eq!(at(15, 30), Phase::Closing);
        assert_eq!(at(15, 40), Phase::PostClose);
        assert_eq!(at(16, 0), Phase::Closed);
        // Before the pre-open the next opening is today's, and the label says so.
        assert_eq!(clock.state_at(ist(8, 0, 14)).next, "Mon 09:15 · in 1h 15m");
        assert_eq!(clock.state_at(ist(9, 5, 14)).next, "");
    }

    #[test]
    fn dates_and_times_in_ist() {
        // 18:30 UTC on the 13th is midnight IST on the 14th.
        let midnight = ist(0, 0, 14);
        assert_eq!(midnight, tradoor_core::time::utc(2026, 11, 13) + 18 * 3_600_000 + 30 * 60_000);
        assert_eq!(NseClock::ist_date(midnight), date("2026-12-14"));
        assert_eq!(NseClock::ist_date(midnight - 1), date("2026-12-13"));
        assert_eq!(date("2026-12-14").weekday(), 1);
        assert_eq!(date("2026-12-14").to_string(), "2026-12-14");
        assert_eq!(date("2026-12-14").utc_midnight_ms(), tradoor_core::time::utc(2026, 11, 14));
        // The session anchor is 09:15 IST after UTC midnight.
        assert_eq!(ist(9, 15, 14) - date("2026-12-14").utc_midnight_ms(), NSE_ANCHOR_MS);
        assert!("2026-02-30".parse::<IstDate>().is_err());
        assert!("2026-13-01".parse::<IstDate>().is_err());
        assert!("25:00".parse::<IstTime>().is_err());
        assert_eq!(serde_json::to_value(date("2027-01-04")).unwrap(), "2027-01-04");
    }

    #[test]
    fn opens_and_closes() {
        let clock = NseClock::new();
        let mon = date("2026-12-14");
        assert_eq!(clock.session_open_ms(mon), Some(ist(9, 15, 14)));
        assert_eq!(clock.session_close_ms(mon), Some(ist(15, 30, 14)));
        assert_eq!(clock.session_open_ms(date("2026-12-19")), None);
        // Open now: the next opening is tomorrow, the next close today.
        assert_eq!(clock.next_open(ist(10, 0, 14)), Some(ist(9, 15, 15)));
        assert_eq!(clock.next_close(ist(10, 0, 14)), Some(ist(15, 30, 14)));
        // Thursday 24 Dec after the close: Christmas and the weekend skipped.
        assert_eq!(clock.next_close(ist(15, 30, 24)), Some(ist(15, 30, 28)));
    }

    #[test]
    fn trading_days_back_skip_weekends_and_holidays() {
        let clock = NseClock::new();
        assert_eq!(clock.prev_trading_day(date("2026-12-28")), Some(date("2026-12-24")));
        assert_eq!(clock.next_trading_day(date("2026-12-24")), Some(date("2026-12-28")));
        assert_eq!(clock.prev_trading_day(date("2026-12-14")), Some(date("2026-12-11")));
        let back = clock.trading_days_back(date("2026-12-29"), 4);
        assert_eq!(back, ["2026-12-22", "2026-12-23", "2026-12-24", "2026-12-28"].map(date));
        // 20 sessions back from 2026-12-14 reach across Prakash Gurpurb (24 Nov).
        let back = clock.trading_days_back(date("2026-12-14"), 20);
        assert_eq!(back.len(), 20);
        assert_eq!(back[0], date("2026-11-13"));
        assert!(!back.contains(&date("2026-11-24")));
        assert!(back.iter().all(|d| !d.is_weekend()));
    }

    #[test]
    fn a_chart_s_calendar_holds_the_holidays_and_the_special_days() {
        let clock = NseClock::from_json(r#"{ "holidays": { "2027-02-17": "Mahashivratri" }, "open": ["2027-02-06", "2027-01-26"], "special": [{ "date": "2026-11-08", "label": "Muhurat trading", "open": "18:00", "close": "19:00" }] }"#).unwrap();
        let (closed, special) = clock.calendar();
        assert_eq!(closed.len(), NSE_HOLIDAYS.len(), "one more, and one opened");
        assert!(closed.contains(&date("2027-02-17").0) && !closed.contains(&date("2027-01-26").0));
        assert_eq!(special, [(date("2026-11-08").0, 18 * 60, 19 * 60), (date("2027-02-06").0, OPEN_MIN, CLOSE_MIN)]);
    }

    #[test]
    fn every_built_in_holiday_is_a_weekday() {
        let clock = NseClock::new();
        for (d, name) in NSE_HOLIDAYS {
            let d = date(d);
            assert!(!d.is_weekend(), "{d} {name}");
            assert_eq!(clock.day_kind(d), DayKind::Holiday { name: name.to_string() });
        }
    }

    #[test]
    fn the_2027_calendar_is_the_brokers_common_dates() {
        let clock = NseClock::new();
        let year: Vec<_> = NSE_HOLIDAYS.iter().filter(|(d, _)| d.starts_with("2027-")).map(|(d, _)| *d).collect();
        assert_eq!(
            year,
            ["2027-01-26", "2027-03-10", "2027-03-22", "2027-03-26", "2027-04-14", "2027-04-15", "2027-04-19", "2027-05-17", "2027-06-16", "2027-10-29"]
        );
        // Ten weekday closures leave 251 sessions, the brokers' count.
        let (first, last) = (date("2027-01-01"), date("2027-12-31"));
        let sessions = (first.0..=last.0).filter(|&d| clock.is_trading_day(IstDate(d))).count();
        assert_eq!(sessions, 251);
        // Diwali Laxmi Pujan (Friday) closes; the weekend after it too.
        assert_eq!(clock.holiday(date("2027-10-29")), Some("Diwali Laxmi Pujan"));
        assert_eq!(clock.next_trading_day(date("2027-10-28")), Some(date("2027-11-01")));
        // Ambedkar Jayanti and Ram Navami back to back, then Mahavir Jayanti.
        assert_eq!(clock.next_trading_day(date("2027-04-13")), Some(date("2027-04-16")));
        assert_eq!(clock.next_trading_day(date("2027-04-16")), Some(date("2027-04-20")));
        // Across the year's end: 31 Dec 2026 (Thursday) to New Year's Day (NSE trades), then
        // the weekend; and back over Christmas.
        assert_eq!(clock.next_trading_day(date("2026-12-31")), Some(date("2027-01-01")));
        assert_eq!(clock.next_trading_day(date("2027-01-01")), Some(date("2027-01-04")));
        assert_eq!(clock.prev_trading_day(date("2027-01-04")), Some(date("2027-01-01")));
        assert_eq!(clock.trading_days_back(date("2027-01-04"), 5), ["2026-12-28", "2026-12-29", "2026-12-30", "2026-12-31", "2027-01-01"].map(date));
        let thu_close = date("2026-12-31").at_minute(15 * 60 + 30);
        assert_eq!(clock.next_open(thu_close), Some(date("2027-01-01").at_minute(9 * 60 + 15)));
        // No session on Diwali 2027 unless sessions.json adds its Muhurat: unconfirmed.
        assert_eq!(clock.hours(date("2027-10-29")), None);
        assert!(!clock.is_special(date("2027-10-29")));
        // Unconfirmed dates stay trading days: Holi's other date, Muharram's
        // other date, Balipratipada on 1 November.
        for d in ["2027-03-23", "2027-06-15", "2027-11-01"] {
            assert!(clock.is_trading_day(date(d)), "{d}");
        }
    }

    #[test]
    fn the_holiday_list_matches_the_web_copy() {
        let web = include_str!("../../../web/src/lib/market-clock.ts");
        let body = &web[web.find("export const NSE_HOLIDAYS").expect("web list")..];
        let body = &body[..body.find("};").expect("end of the web list")];
        let entries: Vec<(&str, &str)> = body
            .lines()
            .filter_map(|l| {
                let l = l.trim().strip_prefix('\'')?;
                let (d, rest) = l.split_once("': '")?;
                Some((d, rest.strip_suffix("',")?))
            })
            .collect();
        assert_eq!(entries, NSE_HOLIDAYS, "web/src/lib/market-clock.ts and NSE_HOLIDAYS differ");
    }

    #[test]
    fn overrides_add_holidays_open_days_and_special_sessions() {
        let json = r#"{
            "holidays": { "2027-02-17": "Mahashivratri" },
            "open": ["2027-01-30", "2027-03-22"],
            "special": [{ "date": "2026-11-08", "label": "Muhurat trading", "preOpen": "17:45", "open": "18:00", "close": "19:00" }]
        }"#;
        let clock = NseClock::from_json(json).unwrap();
        assert_eq!(clock.holiday(date("2027-02-17")), Some("Mahashivratri"));
        assert!(!clock.is_trading_day(date("2027-02-17")));
        // A Saturday that trades, and a tentative holiday NSE did not keep.
        assert!(clock.is_trading_day(date("2027-01-30")));
        assert!(clock.is_trading_day(date("2027-03-22")));
        assert_eq!(clock.holiday(date("2027-03-22")), None);
        // Muhurat on a Sunday evening.
        let muhurat = date("2026-11-08");
        assert!(muhurat.is_weekend());
        assert!(clock.is_trading_day(muhurat) && clock.is_special(muhurat));
        let at = |h: u32, m: u32| muhurat.at_minute(h * 60 + m);
        assert_eq!(clock.phase_at(at(17, 50)), Phase::PreOpen);
        assert_eq!(clock.phase_at(at(18, 30)), Phase::Open);
        assert_eq!(clock.phase_at(at(19, 0)), Phase::Closed);
        let s = clock.state_at(at(18, 30));
        assert_eq!(s.special.as_deref(), Some("Muhurat trading"));
        assert_eq!((s.open_ms, s.close_ms), (Some(at(18, 0)), Some(at(19, 0))));
        // Friday 6 Nov after the close: the next opening is Muhurat's.
        let fri = date("2026-11-06").at_minute(16 * 60);
        assert_eq!(clock.next_open(fri), Some(at(18, 0)));
        assert_eq!(clock.state_at(fri).next, "Sun 18:00 · in 50h 00m");
        // The built-in calendar knows none of it.
        assert!(!NseClock::new().is_trading_day(muhurat));
    }

    #[test]
    fn bad_overrides_are_refused_and_a_missing_file_is_not_an_error() {
        assert!(NseClock::from_json(r#"{ "holidays": { "2027-02-30": "x" } }"#).is_err());
        assert!(NseClock::from_json(r#"{ "special": [{ "date": "2026-11-08", "label": "x", "open": "19:00", "close": "18:00" }] }"#).is_err());
        assert_eq!(NseClock::from_json("{}").unwrap(), NseClock::new());

        let dir = std::env::temp_dir().join(format!("tradoor-clock-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(NseClock::load(&dir).unwrap(), NseClock::new());
        std::fs::create_dir_all(dir.join("nse")).unwrap();
        std::fs::write(dir.join("nse/sessions.json"), r#"{ "holidays": { "2027-02-17": "Mahashivratri" } }"#).unwrap();
        assert!(!NseClock::load(&dir).unwrap().is_trading_day(date("2027-02-17")));
        std::fs::write(dir.join("nse/sessions.json"), "not json").unwrap();
        assert!(NseClock::load(&dir).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn state_serializes_for_the_api() {
        let v = serde_json::to_value(NseClock::new().state_at(ist(11, 0, 25))).unwrap();
        assert_eq!(v["state"], "closed");
        assert_eq!(v["phase"], "closed");
        assert_eq!(v["date"], "2026-12-25");
        assert_eq!(v["holiday"], "Christmas");
        assert_eq!(v["tradingDay"], false);
        assert_eq!(v["nextOpenMs"], ist(9, 15, 28));
        assert!(v.get("special").is_none());
        let v = serde_json::to_value(NseClock::new().state_at(ist(9, 10, 14))).unwrap();
        assert_eq!((v["state"].as_str(), v["phase"].as_str()), (Some("pre-open"), Some("pre-open-match")));
    }
}
