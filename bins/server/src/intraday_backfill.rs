//! The overnight intraday history download: NSE's stocks' and indices' 5m
//! bars, resumable, within the broker's allowance (docs/phase-a/design.md, (c)
//! History, (d), WP11).
//!
//! What is fetched:
//! - first, the broker's daily bars before the bhavcopy's history
//!   (`TRADOOR_BHAVCOPY_FROM`) of every NSE stock and index the bhavcopy has
//!   from its first days: one request a market, once, from 1990 to a few
//!   weeks past that day, kept and joined before the bhavcopy's days by
//!   dhan_daily.rs (Dhan: RELIANCE from 2002, NIFTY 50 from 2006);
//! - 5m bars, as far back as the broker has them (Dhan: from 3 April 2017;
//!   `TRADOOR_INTRADAY_DEPTH_DAYS` caps it, empty or 0 for all), of every NSE
//!   stock the bhavcopy lists (all its series, the SME board's included),
//!   busiest by their last 20 sessions' turnover first, of NSE's indices the
//!   adapter can resolve, and of the index futures, SENSEX and BANKEX.
//!   `TRADOOR_INTRADAY_UNIVERSE` caps the stocks (empty or 0: all of them, the
//!   default). A stock listed since the last run joins the next one, its
//!   history fetched; the others are only topped up. Walking back, a window
//!   with no bars, or whose bars start more than ten days after it does, is
//!   the market's first: the cursor keeps that day (`earliest`) and nothing
//!   older is asked again (a stock suspended for a whole window stops there
//!   too). A stock the bhavcopy shows listed since it began is not walked back
//!   past a week before its listing at all;
//! - 1m bars, 90 days back, of the focus set (`set_focus`: the shortlist and
//!   positions), nightly;
//! - on demand (`request_1m`, `request_5m`; a chart asking `/api/index/candles`
//!   for bars not fetched yet, `fill`): a market's 1m bars 90 days back or its
//!   5m bars a year back, at once, market hours or not: a small queue
//!   (`QUEUE_CAP`), each market and base in it once, served before the run's
//!   next request.
//!
//! Today's hole (`want_today`, `fill`): the live feed knows only the minutes
//! it saw, so a server started at 09:40, a feed that reconnected, or a laptop
//! that slept leaves a hole in today's bars until the night's run. Each such
//! market's 1m bars of today so far are fetched (one request: whole minutes,
//! the forming one left out), written to the store (1m and 5m) and given to
//! LiveHub (`Intraday::fill_live`, `TickAggregator::fill`): they fill the
//! minutes before and between the feed's, whose bars keep their own prices
//! and give back the volume they had counted for the hole. In this order: a
//! chart a signed-in browser opens now (`fill`, waited for like the on-demand
//! queue, ~8 s at most), then open positions, holdings and the trade plan's
//! markets, then the shortlist and watchlists, then the rest of what the feed
//! streams (`Tier`), one at a time, served by this same task between its other
//! requests (with the market-hours gap). A hole's own last minute is whole a
//! minute later: the streamed markets are asked from then (`not_before`), so
//! one request settles each. Nothing is fetched for today once the nightly
//! run's time has come: that run replaces the day with REST's whole day.
//!
//! What it costs, all of NSE's ~3,500 stocks: the whole history once, ~2,000
//! daily requests and ~85,000 5m windows (up to 40 90-day windows a market
//! since 2017, fewer for those listed since), ~6 hours of asking at 4 requests
//! a second (Dhan allows 5), longer while the market is open (a request every ~1.5 s), and
//! no more than `REQUESTS_A_DAY` (80,000) an IST day, Dhan allowing 100,000:
//! about two days. Each night's top-up ~3,500, ~15 minutes. On disk, ~5 bytes
//! a 5m bar (~350 MB a year of all of them, ~2.5 GB since 2017) and ~12 a
//! daily one (~100 MB before 2018).
//!
//! When: nightly from 16:30 IST on a trading day, and at start when the last
//! completed day is not in yet. While the market is open (09:00 to 15:35 IST on
//! a trading day) runs go on at a gentler pace, unless
//! TRADOOR_BACKFILL_IN_MARKET_HOURS is off: then only the on-demand queue does. Only completed days are
//! asked for; today's bars are LiveHub's until the night's run replaces them
//! (`Intraday::write`: a bar written again replaces the kept one).
//!
//! How: each market and base keeps a cursor, the span of days fetched (and
//! where the broker's bars begin, once found), in
//! `{data}/intraday/backfill.json` (written whole to a file of its own, flushed,
//! then renamed into place, one save at a time), with the requests made today.
//! The cursors never vanish without a word: `backfill.json.bak` is the same
//! file at most ten minutes old (and at each run's end), never written over
//! with fewer cursors than it holds; an unreadable file is kept aside
//! (`backfill.json.unreadable`) and the backup read; cursors the file lacks and
//! the backup has are taken from it. A market with no cursor whose bars are on
//! disk (the file lost, or an older server's) has its cursor rebuilt from them
//! before the run counts what is left (`Backfill::rebuild`): its kept days, the
//! last ten asked again (the live feed may have written them, perhaps half),
//! and its older daily bars when their file is kept. So what is downloaded is
//! never downloaded again. A run goes in rounds, one request a market
//! a round: the daily requests all come first (each market's one), then the
//! 5m windows newest first: a known market tops up from its last stored day
//! (a window at a time from it when it is more than one behind), a new one
//! walks back from the last completed day in windows of the broker's widest
//! request (90 days for Dhan) to its depth. So the recent days of every
//! market are in before anyone's older ones, and nothing kept is asked
//! again. One request at a time: the adapter's own limiter (`tradoor-limits`,
//! 4 a second for Dhan, shared with charts' on-demand fetches and today's holes; half
//! that for a while after Dhan says "too many") sets the pace. The status shows the stage (`daily`,
//! `5m`, `1m`), the year of the window asked for, done/total and the time left.
//!
//! When it goes wrong: a market the adapter cannot resolve is skipped (the
//! run logs up to 30 of them, and the status shows them: `skippedSample`); a
//! refused request is recorded on its cursor and not asked again for a while
//! (an hour, doubling to a week); a rate limit is waited out as the broker
//! says; a network error is retried thrice. A refused token (401, DH-901,
//! 807-809, or DH-906 "Invalid Token") stops everything until the token changes
//! (or half an hour has passed), so a dead token is not hammered. A new token
//! (pasted: `token_changed`, or renewed) wakes the backfill at once, lifts every
//! market's rest after a refusal and runs again whatever is missing: what a dead
//! token was refused is asked again. `FAIL_STREAK` refusals in a row that are
//! not the market's own (the broker turning everything away) stop the run as
//! `Phase::Failing`, the markets not rested for it and the day not counted
//! covered, so the status never says "up to date" over a run that fetched
//! nothing; it is tried again in `FAILING_RETRY_MS`. A change of what is kept
//! (the 5m depth, the older daily bars) runs again at once too, not at the next
//! night's time. A window reaching the newest completed day that holds no bar
//! of it does not record that day (the broker may not have finished it at
//! 16:30, or answer DH-907): the days before are recorded, the newest asked
//! again at the next run, while the market's walk back goes on in this one (a
//! stock without a trade that day, suspended or illiquid, still gets its older
//! history, and its empty windows end the walk as `earliest`); when most markets lack it the run is not counted covered and is tried
//! again in an hour (`Phase::WaitingForDay`, three runs at most, then the
//! markets still without it ask again at the next night's run). The day's allowance spent, the run waits for IST midnight
//! (`Phase::DailyLimit`); the on-demand queue and today's holes are still served.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tokio::sync::Notify;
use tradoor_brokers::{BrokerError, Candle, Instrument, Interval, IstDate, MarketData, NseClock, TokenInfo};
use tradoor_core::ChartTimeframe;
use tradoor_core::time::{DAY, HOUR, MINUTE};

use crate::brokers::Brokers;
use crate::indices::Indices;
use crate::intraday::{self, Intraday};

/// NSE stocks kept in intraday history by default (`TRADOOR_INTRADAY_UNIVERSE`):
/// 0, every one the bhavcopy lists. ~3,500 stocks: ~3,500 requests a night
/// (~15 min) once their history is in, and ~350 MB a year of 5m bars on disk.
pub const DEFAULT_UNIVERSE: usize = 0;
/// Markets the on-demand queue holds at most: more are refused until it drains.
pub const QUEUE_CAP: usize = 50;
/// How long `/api/index/candles` waits for an on-demand fetch (a year of 5m
/// bars is five requests) before it answers what is kept.
pub const ON_DEMAND_WAIT: Duration = Duration::from_secs(8);
/// Markets the broker does not list, named in a run's log and its status.
const SKIPPED_SAMPLE: usize = 30;
/// Sessions the universe's turnover is averaged over.
const TURNOVER_DAYS: usize = 20;
/// How far back 5m bars are kept (`TRADOOR_INTRADAY_DEPTH_DAYS`), in calendar
/// days: 0, all the broker has (Dhan's 5m bars begin on 3 April 2017).
pub const DEFAULT_DEPTH_5M: i64 = 0;
/// How far back a chart's on-demand 5m fetch goes: the rest is the night's.
const DEPTH_5M_ON_DEMAND: i64 = 365;
/// No 5m or 1m window starts before this, whatever the depth: Dhan's 5m bars begin on
/// 3 April 2017 (docs/brokers/dhan-api.md), so nothing older is asked or counted as left.
const HISTORY_FLOOR: (i64, u32, u32) = (2017, 1, 1);
/// A walk-back window whose first bar comes this many days after its start
/// (or that has none) reached the market's first: nothing older is asked.
const START_SLACK_DAYS: i64 = 10;
/// A stock whose first bhavcopy day is this many days after the bhavcopy's
/// first listed since: its 5m walk stops a week before, and it has no older daily bars.
const LISTED_SLACK_DAYS: i64 = 10;
/// Requests the backfill's runs make in an IST day at most: Dhan's data APIs
/// allow 100,000 a day; the rest is left to charts, today's holes and the index futures.
const REQUESTS_A_DAY: usize = 80_000;
/// How far back 1m bars are kept for the focus set and on demand.
const DEPTH_1M: i64 = 90;
/// The nightly run starts at 16:30 IST, minutes after midnight.
const NIGHTLY_MIN: u32 = 16 * 60 + 30;
/// No run from the pre-open (09:00), or this long before the open, on a trading day…
const GATE_BEFORE_OPEN_MIN: u32 = 15;
/// …through five minutes past the close.
const GATE_AFTER_CLOSE_MIN: u32 = 5;
/// Extra wait before each request of a run while the market is open: with the limiter's
/// quarter second, a request every ~1.5 s, as before the off-hours pace went up to 4 a second.
const MARKET_HOURS_GAP_MS: u64 = 1_250;
/// The cursors are written at most this often while a run goes, and at its end.
const SAVE_EVERY_MS: i64 = 15_000;
/// Their backup (`backfill.json.bak`) is written again at most this often.
const BACKUP_EVERY_MS: i64 = 10 * MINUTE;
/// A cursor rebuilt from the bars on disk: kept days further apart than this many
/// sessions are a hole to fetch, not a quiet stock's days without a trade…
const REBUILD_GAP_SESSIONS: usize = 15;
/// …and its last calendar days are asked again: the top-up that replaces a day the
/// live feed wrote, perhaps half.
const REBUILD_TOP_UP_DAYS: i64 = 10;
/// A token refused is tried again after this long even if it did not change.
const AUTH_RETRY_MS: i64 = 30 * MINUTE;
/// Seconds a request takes, for an estimate before any was timed (4 a second).
const SECS_PER_REQUEST: f64 = 0.25;
/// A minute's REST bar is taken as whole this long after the minute ends.
const WHOLE_AFTER_MS: i64 = 15_000;
/// A market streamed from within this long after the open has no hole before it.
const OPEN_SLACK_MS: i64 = MINUTE;
/// A market not streamed: its today asked again for a chart once this old.
const TODAY_STALE_MS: i64 = 5 * MINUTE;
/// A today fetch refused: asked again after this long (doubling), three times at most.
const TODAY_RETRY_MS: i64 = 5 * MINUTE;
const TODAY_TRIES: u32 = 3;
/// Refusals in a row, none of them the token, that are the broker turning everything away
/// rather than one market's trouble: the run stops (`Phase::Failing`).
const FAIL_STREAK: usize = 25;
/// After a run stopped so: tried again this much later.
const FAILING_RETRY_MS: i64 = 15 * MINUTE;
/// Rate limits waited out in a row before a request counts as failed.
const MAX_RATE_WAITS: u32 = 10;
/// Network errors retried before a request counts as failed.
const MAX_NETWORK_RETRIES: u32 = 3;
/// A run that found most markets without a bar on the newest completed day is tried
/// again after this long, this many times for that day; then the day is counted covered
/// (the markets without it still ask for it again at the next night's run).
const DAY_NOT_IN_RETRY_MS: i64 = HOUR;
const DAY_NOT_IN_TRIES: u32 = 3;
/// While waiting for the newest day: every this long a few markets that lacked it are asked
/// for it alone (one request each), and once most have it the retry run starts at once…
const DAY_PROBE_MS: i64 = 5 * MINUTE;
/// …these many markets (the busiest stocks lacking it, and an index if one did)…
const DAY_PROBE_MARKETS: usize = 3;
/// …this many times a wait at most: then the retry waits out `DAY_NOT_IN_RETRY_MS`.
const DAY_PROBES: u32 = 12;
/// The fewest markets reaching the newest day for a run to judge it not in.
const DAY_NOT_IN_MIN: usize = 10;

/// How the backfill is getting on: `/api/broker/status`'s `backfill`.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackfillProgress {
    /// A run is going (the on-demand queue aside).
    pub running: bool,
    pub phase: Phase,
    /// Requests made in this run, and those it needs in all.
    pub done: usize,
    pub total: usize,
    /// The market and base asked for now: `RELIANCE_NS 5m`.
    pub current: Option<String>,
    /// Requests refused in this run.
    pub errors: usize,
    /// Markets left out of this run: the broker does not list them.
    pub skipped: usize,
    /// Up to 30 of them, by symbol (`NIFTY_ALPHA_50_NSEI`).
    pub skipped_sample: Vec<String>,
    /// Markets waiting in the on-demand queue.
    pub queued: usize,
    /// Markets whose today's hole waits to be filled.
    pub today_queued: usize,
    /// When the last run finished, epoch ms.
    pub last_run: Option<i64>,
    /// When the next is due, epoch ms.
    pub next_run: Option<i64>,
    /// Seconds this run has left, as it goes.
    pub eta_sec: Option<u64>,
    /// What the run is on: `daily` (the broker's days before the bhavcopy's),
    /// `5m` or `1m`.
    pub stage: Option<&'static str>,
    /// The year of the window asked for now (5m, 1m).
    pub year: Option<i64>,
    /// Requests made today (IST) against the day's allowance.
    pub requests_today: usize,
    /// Markets resting after a refusal of their own, asked again later: while any
    /// are, the history is not "up to date".
    #[serde(skip_serializing_if = "is_zero_usize")]
    pub resting: usize,
    /// Why the last run stopped as `failing`: the broker's last refusal, in its words.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
    /// While waiting for the newest day (`waiting-for-day`): when the broker is next asked
    /// whether it has it, epoch ms (`next_run` is when the retry run starts at the latest)…
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_check: Option<i64>,
    /// …and every how many minutes it is asked.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub check_every_min: Option<i64>,
}

/// A wait for the newest completed day (`Outcome::DayNotIn`): a few markets that lacked it
/// are asked for it every `DAY_PROBE_MS`, and the retry run starts once most have it, or
/// at `until` at the latest.
#[derive(Clone, Debug, PartialEq)]
struct DayWait {
    /// The run's end the day was found not in for.
    end: i64,
    /// The retry run starts by then whatever the checks found.
    until: i64,
    /// The markets asked, busiest first.
    probes: Vec<String>,
    /// Checks made in this wait.
    checks: u32,
    /// The next check, while any are left.
    next_check: Option<i64>,
}

/// What the run loop does about a wait for the newest day.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DayStep {
    /// No wait (or it is over: the broker has the day, or the hour is out): run as due.
    Go,
    /// Waiting: rest until this at most.
    Rest(i64),
    /// A check's request refused the token.
    Auth,
}

/// What the backfill is doing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Phase {
    /// Up to date; the next run waits for its time.
    #[default]
    Idle,
    /// No broker serving history is up.
    NoBroker,
    /// The universe or the broker's instrument list is not in yet.
    WaitingForInstruments,
    /// Behind, but the market is open: from its close on.
    MarketHours,
    Running,
    /// The token was refused: waiting for a new one.
    WaitingForToken,
    /// The day's request allowance is spent: on from IST midnight.
    DailyLimit,
    /// The broker refused request after request (not the token): tried again in `FAILING_RETRY_MS`.
    Failing,
    /// Most markets had no bar on the newest completed day (the broker's day is not
    /// in yet): a few of them are asked for it every 5 minutes and the run tried again once
    /// most have it, or after an hour at the latest; `DAY_NOT_IN_TRIES` runs.
    WaitingForDay,
}

/// The span of days fetched of one market and base, and its last failure.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Cursor {
    /// `[from, to)`, epoch ms at IST midnights: every completed day in it is stored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    span: Option<(i64, i64)>,
    #[serde(default, skip_serializing_if = "is_zero")]
    errors: u32,
    /// Not asked again before this, after a failure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    retry_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_error: Option<String>,
    /// The IST midnight before which the broker has nothing for this market:
    /// found walking back (an empty window, or one whose bars start late), never asked again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    earliest: Option<i64>,
}

/// Whether a refusal recorded on a cursor was the token's, as an older server recorded
/// Dhan's 400 DH-906 "Invalid Token" (then not read as the token) or a 401.
fn token_refusal(error: &str) -> bool {
    let e = error.to_ascii_lowercase();
    (e.contains("dh-906") && e.contains("token")) || e.contains("broker error 401") || e.contains("refused the token")
}

/// The rests a refused token left on the cursors (`token_refusal`), lifted, and the days
/// covered forgotten when there were any, so the run that was refused runs again: how many.
fn clear_token_rests(state: &mut State) -> usize {
    let mut n = 0;
    for c in state.cursors.values_mut() {
        if c.last_error.as_deref().is_some_and(token_refusal) {
            c.errors = 0;
            c.retry_at = None;
            c.last_error = None;
            n += 1;
        }
    }
    if n > 0 {
        state.covered_to = None;
        state.dirty = true;
    }
    n
}

fn is_zero_usize(n: &usize) -> bool {
    *n == 0
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// `backfill.json`.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct State {
    /// When the last run finished.
    #[serde(default)]
    last_run: Option<i64>,
    /// The end of the days that run covered: IST midnight after its last completed day.
    #[serde(default)]
    covered_to: Option<i64>,
    /// By `SYMBOL/5m` (`SYMBOL/1d`: the broker's days before the bhavcopy's).
    #[serde(default)]
    cursors: BTreeMap<String, Cursor>,
    /// Requests made on an IST day (its midnight, epoch ms), for the day's allowance.
    #[serde(default)]
    requests: (i64, usize),
    /// What the runs keep (`Backfill::plan`): when it changes, the days covered are run again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    plan: Option<String>,
    /// The cursors were checked against the bars on disk (`Backfill::rebuild`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    disk_checked: bool,
    #[serde(skip)]
    dirty: bool,
    #[serde(skip)]
    saved_at: i64,
}

/// `backfill.json.bak`: the cursors as they were at most `BACKUP_EVERY_MS` ago.
fn backup_path(path: &Path) -> PathBuf {
    path.with_extension("json.bak")
}

/// A cursors file read: its state, none, or why it could not be.
enum Read {
    Ok(State),
    Missing,
    Bad(String),
}

fn read_state(path: &Path) -> Read {
    match std::fs::read(path) {
        Ok(bytes) => match serde_json::from_slice::<State>(&bytes) {
            Ok(s) => Read::Ok(s),
            Err(e) => Read::Bad(e.to_string()),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Read::Missing,
        Err(e) => Read::Bad(e.to_string()),
    }
}

/// The cursors at start, never lost without a word: `backfill.json`; when it is
/// missing or unreadable, its backup (the unreadable file kept aside as
/// `backfill.json.unreadable`, not written over); and the backup's cursors the file
/// lacks added to it (cursors are only ever added, so a file holding fewer lost
/// some). Nothing of either: an empty state, said loudly when bars are kept on
/// disk (`series`), whose cursors the first run rebuilds from them
/// (`Backfill::rebuild`). Also the backup's cursor count, which no backup written
/// later goes below (`Backfill::save`).
fn load_state(path: &Path, series: &Path) -> (State, usize) {
    let backup = read_state(&backup_path(path));
    let backup_cursors = match &backup {
        Read::Ok(b) => b.cursors.len(),
        _ => 0,
    };
    let state = match (read_state(path), backup) {
        (Read::Ok(mut s), Read::Ok(b)) => {
            let mut added = 0;
            for (key, c) in b.cursors {
                if let std::collections::btree_map::Entry::Vacant(e) = s.cursors.entry(key) {
                    e.insert(c);
                    added += 1;
                }
            }
            if added > 0 {
                tracing::warn!(added, cursors = s.cursors.len(), "intraday backfill: cursors missing from backfill.json taken from its backup");
                s.covered_to = None;
                s.disk_checked = false;
                s.dirty = true;
            }
            s
        }
        (Read::Ok(s), _) => s,
        (main, backup) => {
            if let Read::Bad(e) = &main {
                let aside = path.with_extension("json.unreadable");
                let kept = std::fs::rename(path, &aside).is_ok();
                tracing::error!(error = %e, path = %path.display(), kept_aside = kept, "intraday backfill cursors unreadable");
            }
            match backup {
                Read::Ok(mut b) => {
                    tracing::warn!(cursors = b.cursors.len(), "intraday backfill: cursors taken from backfill.json.bak");
                    b.covered_to = None;
                    b.disk_checked = false;
                    b.dirty = true;
                    b
                }
                Read::Bad(e) => {
                    tracing::error!(error = %e, "intraday backfill: the cursors' backup unreadable too; rebuilding them from the bars kept");
                    State::default()
                }
                Read::Missing => {
                    let bars = std::fs::read_dir(series).is_ok_and(|mut d| d.next().is_some());
                    if bars {
                        tracing::warn!(path = %path.display(), "intraday backfill: no cursors file (nor its backup) although bars are kept; rebuilding the cursors from the bars on disk");
                    }
                    State::default()
                }
            }
        }
    };
    (state, backup_cursors)
}

/// The span to record for kept days (`days`: IST day numbers, oldest first) when a
/// market's cursor was lost: the run of days with no hole of more than
/// `REBUILD_GAP_SESSIONS` sessions that holds the most of them, short of its last
/// `REBUILD_TOP_UP_DAYS` before `end` (asked again by the top-up: the live feed
/// may have written them, perhaps half). `None` when too little is kept.
fn span_from_days(days: &[i64], clock: &NseClock, end: i64) -> Option<(i64, i64)> {
    let gap = |a: i64, b: i64| ((a + 1)..b).filter(|&d| clock.is_trading_day(IstDate(d))).take(REBUILD_GAP_SESSIONS + 1).count() > REBUILD_GAP_SESSIONS;
    let mut best: Option<(usize, usize)> = None;
    let mut start = 0;
    for i in 0..days.len() {
        let last = i + 1 == days.len() || gap(days[i], days[i + 1]);
        if last {
            if best.is_none_or(|(a, b)| i + 1 - start >= b + 1 - a) {
                best = Some((start, i));
            }
            start = i + 1;
        }
    }
    let (a, b) = best?;
    let lo = IstDate(days[a]).at_minute(0);
    let hi = IstDate(days[b] + 1).at_minute(0).min(end - REBUILD_TOP_UP_DAYS * DAY);
    (hi > lo).then_some((lo, hi))
}

/// A run's requests by kind: markets never fetched (`new_markets`, their `new`
/// requests), the days since each market's last stored one (`top_up`), older history
/// (`older`, walking back to where the broker's bars begin) and the older daily bars.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Work {
    new_markets: usize,
    new: usize,
    top_up: usize,
    older: usize,
    daily: usize,
}

impl Work {
    fn total(&self) -> usize {
        self.new + self.top_up + self.older + self.daily
    }
}

/// The universe's markets: NSE stocks, NSE indices and the broker's own (index
/// futures, SENSEX, BANKEX). BSE-only stocks are never in it (`universe_of`).
fn universe_split<'a>(symbols: impl Iterator<Item = &'a str>) -> (usize, usize, usize) {
    let (mut stocks, mut indices, mut other) = (0, 0, 0);
    for s in symbols {
        if crate::index_futures::handles(s) || !(s.ends_with("_NS") || s.ends_with("_NSEI")) {
            other += 1;
        } else if s.ends_with("_NSEI") {
            indices += 1;
        } else {
            stocks += 1;
        }
    }
    (stocks, indices, other)
}

/// How a run ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// Everything due was asked for.
    Done,
    /// The market opened, the day's allowance ran out (or a test's request budget): resumed later.
    Stopped,
    /// The token was refused.
    Auth,
    /// The broker refused `FAIL_STREAK` requests in a row, not for the token.
    Failing,
    /// Nothing to fetch yet: no universe, or the broker resolves none of it.
    NoInstruments,
    /// The broker serves no history.
    NoHistory,
    /// Most markets had no bar on the newest completed day: the broker has not
    /// finished it yet. Not covered; tried again once a check finds it in (`day_step`), or
    /// in `DAY_NOT_IN_RETRY_MS`.
    DayNotIn,
}

/// One market and base to keep.
struct Job {
    key: String,
    symbol: String,
    /// 1m or 5m bars, or `D1`: the broker's days before the bhavcopy's (dhan_daily.rs).
    base: Interval,
    /// How far back, in calendar days; 0 for all the broker has.
    depth_days: i64,
    instrument: Instrument,
    /// The first day the bhavcopy has of a stock listed after it began: no 5m window before its week.
    listed: Option<i64>,
}

/// A symbol's first bhavcopy day, when it has one.
pub(crate) type FirstDay = Arc<dyn Fn(&str) -> Option<i64> + Send + Sync>;

/// The broker's daily bars before the bhavcopy's: where they are kept and
/// the bhavcopy's first day (days since the epoch).
pub(crate) struct DailyStage {
    pub store: Arc<crate::dhan_daily::DhanDaily>,
    pub bhav_first: i64,
    /// A symbol's first bhavcopy day (UTC midnight, epoch ms), when it is an
    /// NSE stock or index the bhavcopy keeps.
    pub first_day: FirstDay,
    /// Run after a run fetched any: checks the joins (`DhanDaily::audit`).
    pub audit: Arc<dyn Fn() + Send + Sync>,
}

type Now = Box<dyn Fn() -> i64 + Send + Sync>;
type AdapterSource = Box<dyn Fn() -> Option<Arc<dyn MarketData>> + Send + Sync>;
type UniverseSource = Box<dyn Fn() -> Vec<String> + Send + Sync>;

pub struct Backfill {
    path: PathBuf,
    series: PathBuf,
    intraday: Arc<Intraday>,
    clock: NseClock,
    now: Now,
    adapter: AdapterSource,
    /// Symbols (`RELIANCE_NS`, `NIFTY_50_NSEI`), stocks busiest first.
    universe: UniverseSource,
    state: Mutex<State>,
    progress: Mutex<BackfillProgress>,
    focus: Mutex<Vec<String>>,
    /// The on-demand queue: symbol and base, the one served first until done.
    queue: Mutex<VecDeque<(String, Interval)>>,
    wake: Notify,
    /// Told whenever a market leaves the queue, for `fill`'s waiters.
    served: Notify,
    /// Today's holes (`want_today`).
    today: Mutex<Today>,
    /// Requests a run may make before it stops (tests).
    limit: Option<usize>,
    /// Whether runs go on while the market is open, at a gentler pace
    /// (`TRADOOR_BACKFILL_IN_MARKET_HOURS`, on unless `false`/`0`/`no`/`off`).
    in_hours: bool,
    /// The run's end the newest day was found not in for, and how many runs found so.
    day_not_in: Mutex<(i64, u32)>,
    /// The wait for that day, while one goes.
    day_wait: Mutex<Option<DayWait>>,
    /// How far back 5m bars go, in calendar days; 0 for all (`TRADOOR_INTRADAY_DEPTH_DAYS`).
    depth_5m: i64,
    /// The broker's daily bars before the bhavcopy's, when the bhavcopy is read.
    daily: Option<DailyStage>,
    /// Requests the runs make in an IST day at most.
    per_day: usize,
    /// Refusals in a row that stop a run as failing (`FAIL_STREAK`; tests fewer).
    fail_streak: usize,
    /// Moves with every token pasted (`token_changed`).
    token_epoch: std::sync::atomic::AtomicU64,
    /// One save at a time: a token pasted saves from the request's thread while a run saves.
    saving: Mutex<()>,
    /// When the backup was last written, and the cursors it holds: never written over
    /// with fewer (a state started over must not wipe the backup that held them).
    backup: Mutex<(i64, usize)>,
}

static HANDLE: OnceLock<Arc<Backfill>> = OnceLock::new();

/// Starts the nightly backfill when a broker is set up; nothing otherwise. It
/// waits for the broker's adapter (`Brokers::market_data`) and the universe.
pub fn start(brokers: &Arc<Brokers>, intraday: &Arc<Intraday>, indices: &Arc<Indices>, data_dir: &Path, universe: usize, depth_5m: i64) -> Option<Arc<Backfill>> {
    brokers.dhan.as_ref()?;
    let clock = NseClock::load(data_dir).unwrap_or_else(|e| {
        tracing::warn!(error = %e, "NSE's session overrides; the built-in calendar it is");
        NseClock::new()
    });
    let (b, ix) = (brokers.clone(), indices.clone());
    let mut backfill = Backfill::new(data_dir, intraday.clone(), clock, Box::new(move || b.market_data()), Box::new(move || universe_of(&ix, universe)), Box::new(tradoor_brokers::now_ms));
    {
        let me = Arc::get_mut(&mut backfill).expect("fresh");
        me.depth_5m = depth_5m.max(0);
        me.daily = daily_stage(indices, data_dir);
    }
    backfill.set_plan();
    if HANDLE.set(backfill.clone()).is_err() {
        tracing::warn!("intraday backfill started twice");
        return None;
    }
    tokio::spawn(backfill.clone().run());
    Some(backfill)
}

/// The daily stage, when NSE's bhavcopy is read: the broker's days before its first.
fn daily_stage(indices: &Arc<Indices>, data_dir: &Path) -> Option<DailyStage> {
    use crate::bhavcopy::Exch;
    let bhav_first = indices.exchange(Exch::Nse)?.first_fetched();
    let store = crate::dhan_daily::open_global(data_dir);
    let ix = indices.clone();
    let first_day = Arc::new(move |symbol: &str| [Exch::Nse, Exch::NseIndex].into_iter().filter_map(|e| ix.exchange(e)).find_map(|b| b.first_day(symbol)));
    let (ix, st) = (indices.clone(), store.clone());
    let audit = Arc::new(move || {
        let a = st.audit(|symbol| {
            let stocks = [Exch::Nse, Exch::NseIndex].into_iter().filter_map(|e| ix.exchange(e)).find(|b| b.has(symbol))?;
            let head = stocks.bars(symbol, tradoor_core::Interval::D1, Some(i64::MIN), None, 2 * crate::dhan_daily::OVERLAP_DAYS as usize);
            let actions = stocks.stock_of(symbol).map(|s| s.actions).unwrap_or_default();
            let vol = head.first().and_then(|c| crate::dhan_daily::volume_known(&actions, c.open_time));
            Some((head, vol))
        });
        let level = !a.no_overlap.is_empty() || !a.disagree.is_empty() || !a.moves.is_empty();
        let sample = |v: Vec<String>| v.into_iter().take(10).collect::<Vec<_>>().join(", ");
        let (no_overlap, disagree, moves) = (sample(a.no_overlap.clone()), sample(a.disagree.iter().map(|r| r.symbol.clone()).collect()), sample(a.moves.iter().map(|(s, m)| format!("{s} {} {:+.0}%", m.day, m.change * 100.0)).collect()));
        if level {
            tracing::warn!(markets = a.markets, joined = a.joined, scaled = a.scaled, no_overlap = a.no_overlap.len(), disagree = a.disagree.len(), big_moves = a.moves.len(), no_overlap_sample = no_overlap, disagree_sample = disagree, moves_sample = moves, "the broker's older daily bars: some joins to look at (dhan-daily/joins.json)");
        } else {
            tracing::info!(markets = a.markets, joined = a.joined, scaled = a.scaled, "the broker's older daily bars joined before the bhavcopy's");
        }
    });
    Some(DailyStage { store, bhav_first, first_day, audit })
}

/// `TRADOOR_INTRADAY_DEPTH_DAYS` as clap reads it: calendar days of 5m bars,
/// empty or 0 for all the broker has.
pub fn parse_depth(s: &str) -> Result<i64, String> {
    let s = s.trim();
    if s.is_empty() {
        return Ok(DEFAULT_DEPTH_5M);
    }
    s.replace('_', "").parse::<i64>().ok().filter(|d| *d >= 0).ok_or_else(|| format!("{s:?} is no number of days (empty or 0: all the broker has)"))
}

/// The backfill started, for the shortlist, positions and charts to feed.
#[allow(dead_code)] // fed from the shortlist and charts on
pub fn handle() -> Option<Arc<Backfill>> {
    HANDLE.get().cloned()
}

/// A token was pasted: the backfill, when one was started, wakes and asks again
/// what the old token was refused (`Backfill::token_changed`).
pub fn token_changed() {
    if let Some(b) = HANDLE.get() {
        b.token_changed();
    }
}

/// The backfill's progress, when one was started: for `/api/broker/status`.
#[allow(dead_code)] // shown by brokers.rs from WP9 on
pub fn progress() -> Option<BackfillProgress> {
    HANDLE.get().map(|b| b.progress())
}

/// Every NSE stock the bhavcopy lists, by 20-session turnover (the first
/// `cap` only when `cap` is not 0), then NSE's indices.
fn universe_of(indices: &Indices, cap: usize) -> Vec<String> {
    use crate::bhavcopy::Exch;
    let (mut tickers, mut by_ticker, mut index_symbols) = (Vec::new(), std::collections::HashMap::new(), Vec::new());
    if let Some(nse) = indices.exchange(Exch::Nse) {
        by_ticker = nse.maps().2;
        tickers = nse.tickers_by_turnover(TURNOVER_DAYS);
    }
    if let Some(ix) = indices.exchange(Exch::NseIndex) {
        index_symbols = ix.products().into_iter().map(|p| p.symbol).collect();
    }
    let mut out = ranked_universe(tickers, &by_ticker, index_symbols, cap);
    // The broker's own: the index futures, SENSEX and BANKEX (index_futures.rs).
    out.extend(crate::index_futures::intraday_symbols());
    out
}

/// The universe from NSE's tickers busiest first (every listed one, traded
/// or not), their symbols by ticker, and the index products: the stocks (the
/// first `cap`, or all when it is 0), then the NSE indices.
fn ranked_universe(tickers: Vec<String>, by_ticker: &std::collections::HashMap<String, String>, index_symbols: Vec<String>, cap: usize) -> Vec<String> {
    let cap = if cap == 0 { usize::MAX } else { cap };
    let mut out: Vec<String> = tickers.into_iter().filter_map(|t| by_ticker.get(&t).cloned()).take(cap).collect();
    out.extend(index_symbols.into_iter().filter(|s| s.ends_with("_NSEI")));
    out
}

/// `TRADOOR_INTRADAY_UNIVERSE` as clap reads it: a number of stocks, empty or
/// 0 for all of them.
pub fn parse_universe(s: &str) -> Result<usize, String> {
    let s = s.trim();
    if s.is_empty() {
        return Ok(DEFAULT_UNIVERSE);
    }
    s.replace('_', "").parse().map_err(|_| format!("{s:?} is no number of stocks (empty or 0: all of them)"))
}

/// How an on-demand fetch (`Backfill::fill`) went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fill {
    /// The bars asked for are fetched already, or none will be (no NSE
    /// market, a length not kept, a market resting after a failure).
    Kept,
    /// Fetched while the caller waited.
    Fetched,
    /// Still queued when the wait ran out: the next request gets the rest.
    TimedOut,
    /// Not queued: the queue is full, or the broker does not list the market.
    Refused,
}

/// Whose today's hole is filled first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Tier {
    /// A chart a signed-in browser has open.
    Chart,
    /// Open positions and holdings, the trade plan's markets.
    Held,
    /// The shortlist and watchlists.
    Watch,
    /// The rest the feed streams.
    Universe,
}

/// A streamed market with a hole in today's bars: unknown up to `hole_to` (epoch ms).
#[derive(Clone, Debug, PartialEq)]
pub struct TodayWant {
    pub market: String,
    pub tier: Tier,
    pub hole_to: i64,
}

#[derive(Clone, Copy, Debug)]
struct TodayItem {
    tier: Tier,
    not_before: i64,
    /// First come, first served within a tier.
    order: u64,
}

/// Today's holes to fill, and what was filled.
#[derive(Default)]
struct Today {
    day: Option<IstDate>,
    queue: HashMap<String, TodayItem>,
    /// By symbol: the cut of the last fetch, REST's whole minutes before it in.
    done: HashMap<String, i64>,
    /// By symbol: refused, not asked again before this.
    resting: HashMap<String, (u32, i64)>,
    order: u64,
}

/// A market as stored (`RELIANCE_NS`) from either spelling (`index:RELIANCE_NS`),
/// when it is one kept in intraday history.
fn symbol_of(market: &str) -> Option<String> {
    let s = market.strip_prefix("index:").unwrap_or(market).trim();
    intraday::serves(s).then(|| s.to_string())
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The next window `[from, to)` to ask for, given the span fetched, the end of
/// the completed days and the oldest wanted: a top-up from the span's end
/// (a window at a time from it, oldest first, when it ends more than a window
/// ago: what is kept is never asked again), else the window before its start;
/// the newest window when there is no span.
fn next_window(span: Option<(i64, i64)>, end: i64, target: i64, chunk: i64) -> Option<(i64, i64)> {
    if target >= end {
        return None;
    }
    match span {
        Some((_, hi)) if hi < end && hi > target => Some((hi, (hi + chunk).min(end))),
        Some((lo, hi)) if hi >= end => (lo > target).then(|| ((lo - chunk).max(target), lo)),
        _ => Some(((end - chunk).max(target), end)),
    }
}

/// The span after `[from, to)` is fetched.
fn merged(span: Option<(i64, i64)>, from: i64, to: i64) -> (i64, i64) {
    match span {
        Some((lo, hi)) if from <= hi && to >= lo => (lo.min(from), hi.max(to)),
        _ => (from, to),
    }
}

/// Requests a cursor needs.
fn remaining(mut span: Option<(i64, i64)>, end: i64, target: i64, chunk: i64) -> usize {
    let mut n = 0;
    while let Some((from, to)) = next_window(span, end, target, chunk) {
        n += 1;
        span = Some(merged(span, from, to));
        if n > 10_000 {
            break;
        }
    }
    n
}

/// A depth in calendar days (0: all) within the broker's (0: no limit known).
fn depth_within(days: i64, broker: u32) -> i64 {
    match (days, i64::from(broker)) {
        (d, 0) => d,
        (0, b) => b,
        (d, b) => d.min(b),
    }
}

/// How long a cursor rests after `errors` failures: an hour, doubling, a week at most.
fn backoff(errors: u32) -> i64 {
    (HOUR << errors.saturating_sub(1).min(8)).min(7 * DAY)
}

/// Bytes under `dir`, all the way down.
fn dir_size(dir: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(dir) else { return 0 };
    entries
        .flatten()
        .map(|e| match e.file_type() {
            Ok(t) if t.is_dir() => dir_size(&e.path()),
            Ok(_) => e.metadata().map_or(0, |m| m.len()),
            Err(_) => 0,
        })
        .sum()
}

impl Backfill {
    /// A backfill keeping its cursors under `{data_dir}/intraday/`, reading the
    /// adapter, the universe and the time from the closures given.
    fn new(data_dir: &Path, intraday: Arc<Intraday>, clock: NseClock, adapter: AdapterSource, universe: UniverseSource, now: Now) -> Arc<Self> {
        let path = data_dir.join("intraday").join("backfill.json");
        let series = data_dir.join("series").join("index");
        let (mut state, backup_cursors) = load_state(&path, &series);
        let cleared = clear_token_rests(&mut state);
        if cleared > 0 {
            tracing::info!(markets = cleared, "intraday backfill: rests recorded for a refused token lifted; their history is asked again");
        }
        let progress = BackfillProgress { last_run: state.last_run, ..Default::default() };
        Arc::new(Self {
            path,
            series,
            intraday,
            clock,
            now,
            adapter,
            universe,
            state: Mutex::new(state),
            progress: Mutex::new(progress),
            focus: Mutex::new(Vec::new()),
            queue: Mutex::new(VecDeque::new()),
            wake: Notify::new(),
            served: Notify::new(),
            today: Mutex::new(Today::default()),
            limit: None,
            depth_5m: DEFAULT_DEPTH_5M,
            daily: None,
            per_day: REQUESTS_A_DAY,
            fail_streak: FAIL_STREAK,
            token_epoch: std::sync::atomic::AtomicU64::new(0),
            saving: Mutex::new(()),
            backup: Mutex::new((i64::MIN, backup_cursors)),
            day_not_in: Mutex::new((0, 0)),
            day_wait: Mutex::new(None),
            in_hours: !matches!(std::env::var("TRADOOR_BACKFILL_IN_MARKET_HOURS").unwrap_or_default().trim().to_ascii_lowercase().as_str(), "false" | "0" | "no" | "off"),
        })
    }

    /// How the backfill is getting on.
    pub fn progress(&self) -> BackfillProgress {
        let mut p = lock(&self.progress).clone();
        let now = (self.now)();
        p.resting = lock(&self.state).cursors.values().filter(|c| c.retry_at.is_some_and(|t| t > now)).count();
        p.queued = lock(&self.queue).len();
        p.today_queued = lock(&self.today).queue.len();
        p
    }

    /// The markets whose 1m bars are kept 90 days back, from the next run on
    /// (the shortlist and positions): replaces the last set. Either spelling,
    /// `index:RELIANCE_NS` or `RELIANCE_NS`; others are left out.
    #[allow(dead_code)] // fed from the shortlist and positions on
    pub fn set_focus(&self, markets: &[String]) {
        let mut seen = HashSet::new();
        *lock(&self.focus) = markets.iter().filter_map(|m| symbol_of(m)).filter(|s| seen.insert(s.clone())).collect();
    }

    /// Fetches a market's 1m bars, 90 days back, as soon as may be, market
    /// hours or not. False when it is no market kept here, the broker does not
    /// list it, it is queued already or the queue is full.
    pub fn request_1m(&self, market: &str) -> bool {
        self.request(market, Interval::M1)
    }

    /// Fetches a market's 5m bars, a year back (the rest is the night's), as soon as may be, market
    /// hours or not: a chart of a stock the run has not reached (or left
    /// out). False as `request_1m`.
    pub fn request_5m(&self, market: &str) -> bool {
        self.request(market, Interval::M5)
    }

    fn request(&self, market: &str, base: Interval) -> bool {
        let Some(symbol) = symbol_of(market) else { return false };
        let Some(md) = (self.adapter)() else { return false };
        if md.resolve(&format!("index:{symbol}")).is_none() {
            return false;
        }
        {
            let mut q = lock(&self.queue);
            if q.len() >= QUEUE_CAP || q.iter().any(|(s, b)| *s == symbol && *b == base) {
                return false;
            }
            q.push_back((symbol, base));
        }
        self.wake.notify_one();
        true
    }

    fn queued(&self, symbol: &str, base: Interval) -> bool {
        lock(&self.queue).iter().any(|(s, b)| s == symbol && *b == base)
    }

    /// Whether a chart of `symbol`'s `base` bars from `from` on (its latest
    /// when `None`) needs a fetch: none was made, the last completed day is
    /// missing, or `from` is older than what was fetched yet within the depth.
    /// Not while the market rests after a failure.
    fn wants(&self, symbol: &str, base: Interval, from: Option<i64>, depth_days: i64, now: i64) -> bool {
        let cursor = self.cursor(&format!("{symbol}/{}", base.as_str()));
        if cursor.retry_at.is_some_and(|t| t > now) {
            return false;
        }
        let end = self.end_at(now);
        let oldest = (end - depth_days * DAY).max(cursor.earliest.unwrap_or(i64::MIN));
        match cursor.span {
            None => true,
            Some((lo, hi)) => hi < end || from.is_some_and(|f| f.max(oldest) < lo),
        }
    }

    /// Makes sure a chart's bars are fetched before it is answered: when the
    /// market's base for `interval` (5m, or 1m for a length that is no whole
    /// number of five minutes) lacks what `start`/`end` asks, queues it; when
    /// today's bars have a hole (`today_hole`), queues today's 1m bars ahead
    /// of everything; and waits `wait` at most for both to be served. One
    /// market a call.
    pub async fn fill(&self, market: &str, interval: &str, start: Option<i64>, end: Option<i64>, wait: Duration) -> Fill {
        let Some(symbol) = symbol_of(market) else { return Fill::Kept };
        let Some(tf) = intraday::timeframe(interval).filter(|_| !matches!(interval, "1d" | "1w" | "1M")) else { return Fill::Kept };
        let base = if (tf.approx_ms() / MINUTE) % 5 == 0 { Interval::M5 } else { Interval::M1 };
        let Some(md) = (self.adapter)() else { return Fill::Kept };
        let Some(spec) = md.caps().history.clone() else { return Fill::Kept };
        let today = spec.serves(Interval::M1) && self.request_today(&symbol);
        let mut history = false;
        if spec.serves(base) {
            let depth = if base == Interval::M1 { DEPTH_1M } else { DEPTH_5M_ON_DEMAND };
            let depth = depth_within(depth, spec.depth_days);
            history = self.queued(&symbol, base);
            if !history && self.wants(&symbol, base, start.or(end), depth, (self.now)()) {
                let asked = if base == Interval::M5 { self.request_5m(&symbol) } else { self.request_1m(&symbol) };
                if !asked && !self.queued(&symbol, base) {
                    return Fill::Refused;
                }
                history = true;
            }
        }
        if !history && !today {
            return Fill::Kept;
        }
        let asked_at = (self.now)();
        let deadline = tokio::time::Instant::now() + wait;
        loop {
            let told = self.served.notified();
            tokio::pin!(told);
            told.as_mut().enable();
            if !self.queued(&symbol, base) && !self.today_waiting(&symbol, asked_at) {
                return Fill::Fetched;
            }
            if tokio::time::timeout_at(deadline, told).await.is_err() {
                return Fill::TimedOut;
            }
        }
    }

    /// What the runs keep: the 5m depth and whether the broker's older daily bars are.
    fn plan(&self) -> String {
        format!("5m:{};daily:{}", self.depth_5m, self.daily.as_ref().map_or(0, |d| d.bhav_first))
    }

    /// The plan saved with the cursors: a new one (a deeper 5m history, the older daily bars
    /// newly kept) is run at once, not after the next night's time, by forgetting the days covered.
    fn set_plan(&self) {
        let plan = self.plan();
        let changed = {
            let mut s = lock(&self.state);
            let changed = s.plan.as_deref() != Some(plan.as_str());
            if changed {
                if s.plan.is_some() || s.covered_to.is_some() {
                    tracing::info!(plan, "intraday backfill: what is kept changed; running again for what is missing");
                }
                s.plan = Some(plan);
                s.covered_to = None;
                s.dirty = true;
            }
            changed
        };
        if changed {
            self.save();
        }
    }

    /// Which token the backfill last heard of: moves with every token pasted.
    fn token_epoch(&self) -> u64 {
        self.token_epoch.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// A new token: wakes the run at once, lifts every market's rest after a refusal and
    /// forgets the days covered, so what a dead token was refused is asked again (only
    /// what is missing is: the cursors say what is in).
    pub fn token_changed(&self) {
        self.token_epoch.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.fresh_start();
        self.wake.notify_one();
    }

    /// Every market's rest lifted and the days covered forgotten.
    fn fresh_start(&self) {
        {
            let mut s = lock(&self.state);
            for c in s.cursors.values_mut() {
                if c.retry_at.is_some() {
                    c.retry_at = None;
                    c.errors = 0;
                }
            }
            s.covered_to = None;
            s.dirty = true;
        }
        self.save();
        lock(&self.progress).last_error = None;
    }

    /// Whether a run may go at `now`: always when runs go on in market hours,
    /// else not from 09:00 to five past the close on a trading day.
    pub(crate) fn allowed(&self, now: i64) -> bool {
        self.in_hours || !self.market_hours(now)
    }

    /// Whether `now` is from 09:00 to five past the close on a trading day.
    pub(crate) fn market_hours(&self, now: i64) -> bool {
        !self.outside_hours(now)
    }

    fn outside_hours(&self, now: i64) -> bool {
        let date = IstDate::of_ms(now);
        let Some(h) = self.clock.hours(date) else { return true };
        let from = h.pre_open.map_or(h.open.0, |p| p.0).min(h.open.0.saturating_sub(GATE_BEFORE_OPEN_MIN));
        let to = h.close.0 + GATE_AFTER_CLOSE_MIN;
        !(from..to).contains(&NseClock::ist_minute(now))
    }

    /// When a run may start on `date`, minutes after IST midnight: 16:30, or an
    /// hour after a late special session's close.
    fn nightly_min(&self, date: IstDate) -> u32 {
        self.clock.hours(date).map_or(NIGHTLY_MIN, |h| NIGHTLY_MIN.max(h.close.0 + 60))
    }

    /// The IST midnight after the last completed trading day at `now`: today
    /// from its nightly time on, else the trading day before.
    pub(crate) fn end_at(&self, now: i64) -> i64 {
        let today = IstDate::of_ms(now);
        let last = if self.clock.is_trading_day(today) && NseClock::ist_minute(now) >= self.nightly_min(today) { Some(today) } else { self.clock.prev_trading_day(today) };
        last.unwrap_or(today.add_days(-1)).add_days(1).at_minute(0)
    }

    /// Whether the last completed day is not in yet.
    pub(crate) fn behind(&self, now: i64) -> bool {
        lock(&self.state).covered_to.is_none_or(|c| c < self.end_at(now))
    }

    /// When the next run is due: now when behind and allowed, the close when
    /// behind in market hours, else the next trading day's nightly time.
    pub(crate) fn next_run(&self, now: i64) -> i64 {
        let today = IstDate::of_ms(now);
        if self.behind(now) {
            if self.allowed(now) && !self.allowance_left(now) {
                return today.add_days(1).at_minute(0);
            }
            if self.allowed(now) {
                return now;
            }
            return self.clock.hours(today).map_or(now, |h| today.at_minute(h.close.0 + GATE_AFTER_CLOSE_MIN));
        }
        (0..30).map(|i| today.add_days(i)).filter(|&d| self.clock.is_trading_day(d)).map(|d| d.at_minute(self.nightly_min(d))).find(|&t| t > now).unwrap_or(now + DAY)
    }

    fn set_phase(&self, phase: Phase) {
        let next = self.next_run((self.now)());
        let wait = if phase == Phase::WaitingForDay { lock(&self.day_wait).clone() } else { None };
        let mut p = lock(&self.progress);
        p.phase = phase;
        p.next_run = Some(wait.as_ref().map_or(next, |w| w.until));
        p.next_check = wait.as_ref().and_then(|w| w.next_check);
        p.check_every_min = p.next_check.map(|_| DAY_PROBE_MS / MINUTE);
    }

    /// Writes the cursors whole (a file of its own, flushed, then renamed into place),
    /// one save at a time, and every `BACKUP_EVERY_MS` their backup the same way.
    fn save(&self) {
        self.save_backing_up(false);
    }

    /// `save`, the backup written too when `backup` (a run's end) even if it was lately.
    fn save_backing_up(&self, backup: bool) {
        let _one_at_a_time = lock(&self.saving);
        let now = (self.now)();
        let (bytes, cursors) = {
            let mut s = lock(&self.state);
            s.dirty = false;
            s.saved_at = now;
            (serde_json::to_vec(&*s), s.cursors.len())
        };
        let write = |path: &Path, bytes: &[u8]| -> anyhow::Result<()> {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            let tmp = tradoor_brokers::config::unique_tmp(path);
            let wrote = (|| -> std::io::Result<()> {
                use std::io::Write;
                let mut f = std::fs::File::create(&tmp)?;
                f.write_all(bytes)?;
                f.sync_all()?;
                std::fs::rename(&tmp, path)
            })();
            if wrote.is_err() {
                let _ = std::fs::remove_file(&tmp);
            }
            Ok(wrote?)
        };
        let bytes = match bytes {
            Ok(b) => b,
            Err(e) => {
                tracing::warn!(error = %e, "intraday backfill cursors: not serialisable");
                return;
            }
        };
        if let Err(e) = write(&self.path, &bytes) {
            tracing::warn!(error = format!("{e:#}"), path = %self.path.display(), "writing the intraday backfill cursors");
            return;
        }
        let mut held = lock(&self.backup);
        if (backup || now.saturating_sub(held.0) >= BACKUP_EVERY_MS) && cursors >= held.1 {
            match write(&backup_path(&self.path), &bytes) {
                Ok(()) => *held = (now, cursors),
                Err(e) => tracing::warn!(error = format!("{e:#}"), "writing the intraday backfill cursors' backup"),
            }
        }
    }

    fn maybe_save(&self, now: i64) {
        let due = {
            let s = lock(&self.state);
            s.dirty && now - s.saved_at >= SAVE_EVERY_MS
        };
        if due {
            self.save();
        }
    }

    fn cursor(&self, key: &str) -> Cursor {
        lock(&self.state).cursors.get(key).cloned().unwrap_or_default()
    }

    fn record_ok(&self, key: &str, from: i64, to: i64) {
        let mut s = lock(&self.state);
        let c = s.cursors.entry(key.to_string()).or_default();
        c.span = Some(merged(c.span, from, to));
        c.errors = 0;
        c.retry_at = None;
        c.last_error = None;
        s.dirty = true;
    }

    /// Nothing older than `from` for this market: its walk back ends there.
    fn record_earliest(&self, key: &str, from: i64) {
        let mut s = lock(&self.state);
        let c = s.cursors.entry(key.to_string()).or_default();
        c.earliest = Some(c.earliest.map_or(from, |e| e.max(from)));
        s.dirty = true;
    }

    /// The cursors rebuilt from what is kept on disk, so what is downloaded already is
    /// not asked again: those lost (a job without one), and once for every job when
    /// the state was never checked against the disk (`State::disk_checked`: a file from
    /// before this check, or one started over or taken from the backup), a cursor
    /// then reaching further back where the kept days do. A 5m or 1m market's span
    /// comes from its kept days (`span_from_days`), a market's older daily bars count
    /// as fetched when their file is kept. A market with nothing kept is left as it
    /// was. How many cursors were rebuilt or extended.
    async fn rebuild(&self, jobs: &[Job], end: i64) -> usize {
        /// A job to check: its key, symbol, base, oldest wanted and what its cursor had.
        struct Check {
            key: String,
            symbol: String,
            base: Interval,
            target: i64,
            had: Option<(i64, i64)>,
        }
        let todo: Vec<Check> = {
            let s = lock(&self.state);
            jobs.iter()
                .filter_map(|j| match s.cursors.get(&j.key) {
                    None => Some((j, None)),
                    Some(c) if !s.disk_checked => Some((j, c.span)),
                    Some(_) => None,
                })
                .collect::<Vec<_>>()
        }
        .into_iter()
        .map(|(j, had)| Check { key: j.key.clone(), symbol: j.symbol.clone(), base: j.base, target: self.target(j, end), had })
        .collect();
        let check_all = !lock(&self.state).disk_checked;
        if todo.is_empty() && !check_all {
            return 0;
        }
        let (intraday, clock) = (self.intraday.clone(), self.clock.clone());
        let daily = self.daily.as_ref().map(|d| (d.store.clone(), d.bhav_first));
        let started = Instant::now();
        let found: Vec<(String, (i64, i64))> = tokio::task::spawn_blocking(move || {
            todo.into_iter()
                .filter_map(|Check { key, symbol, base, target, had }| {
                    let kept = match base {
                        Interval::D1 => daily.as_ref().filter(|(store, _)| had.is_none() && store.kept(&symbol)).map(|(_, first)| crate::dhan_daily::window(*first)),
                        // Kept from within a few days of the oldest wanted (a weekend, holidays):
                        // from it, so the walk back is not asked for those days again.
                        _ => span_from_days(&intraday.days(&symbol, base), &clock, end).map(|(lo, hi)| (if lo > target && lo - target <= START_SLACK_DAYS * DAY { target } else { lo }, hi)),
                    }?;
                    match had {
                        None => Some((key, kept)),
                        // Fetched already: reaching further back where the kept days, joined
                        // to it, do (its newer end is the top-up's).
                        Some((lo, hi)) => (kept.0 < lo && kept.1 >= lo).then_some((key, (kept.0, hi))),
                    }
                })
                .collect()
        })
        .await
        .unwrap_or_default();
        let n = found.len();
        {
            let mut s = lock(&self.state);
            for (key, span) in found {
                s.cursors.entry(key).or_default().span = Some(span);
            }
            s.disk_checked = true;
            s.dirty = true;
        }
        self.save();
        if n > 0 {
            tracing::warn!(markets = n, secs = started.elapsed().as_secs(), "intraday backfill: cursors rebuilt from the bars on disk; what is kept is not downloaded again");
        }
        n
    }

    /// Requests made today (IST) at `now`.
    fn requests_today(&self, now: i64) -> usize {
        let day = IstDate::of_ms(now).at_minute(0);
        let s = lock(&self.state);
        if s.requests.0 == day { s.requests.1 } else { 0 }
    }

    /// One request more today.
    fn count_request(&self, now: i64) {
        let day = IstDate::of_ms(now).at_minute(0);
        let n = {
            let mut s = lock(&self.state);
            if s.requests.0 != day {
                s.requests = (day, 0);
            }
            s.requests.1 += 1;
            s.dirty = true;
            s.requests.1
        };
        lock(&self.progress).requests_today = n;
    }

    /// Whether the runs may still ask today.
    fn allowance_left(&self, now: i64) -> bool {
        self.requests_today(now) < self.per_day
    }

    /// The oldest a job's windows go at `end`: its depth (all: the floor), not
    /// before a week before its listing nor where the broker's bars were found to begin.
    fn target(&self, job: &Job, end: i64) -> i64 {
        let (y, m, d) = HISTORY_FLOOR;
        let floor = IstDate::from_ymd(y, m, d).map_or(0, |d| d.at_minute(0));
        let mut t = if job.depth_days > 0 { (end - job.depth_days * DAY).max(floor) } else { floor };
        if let Some(listed) = job.listed {
            t = t.max(IstDate::of_ms(listed).add_days(-7).at_minute(0));
        }
        if let Some(e) = self.cursor(&job.key).earliest {
            t = t.max(e);
        }
        t.min(end)
    }

    /// The next window of a job: the broker's days before the bhavcopy's once
    /// (`D1`), else `next_window`'s.
    fn window_of(&self, job: &Job, end: i64, chunk: i64) -> Option<(i64, i64)> {
        let cursor = self.cursor(&job.key);
        if job.base == Interval::D1 {
            let daily = self.daily.as_ref()?;
            return cursor.span.is_none().then(|| crate::dhan_daily::window(daily.bhav_first));
        }
        next_window(cursor.span, end, self.target(job, end), chunk)
    }

    /// A job's next window back from what is fetched, its top-up left aside (its newest
    /// day not in at the broker): `None` once the walk back is done, or with nothing fetched.
    fn back_window(&self, job: &Job, end: i64, chunk: i64) -> Option<(i64, i64)> {
        if job.base == Interval::D1 {
            return None;
        }
        let (lo, _) = self.cursor(&job.key).span?;
        let target = self.target(job, end);
        (lo > target).then(|| ((lo - chunk).max(target), lo))
    }

    /// What a run has to ask, by kind (the status's total and the start's log line).
    fn work<'a>(&self, jobs: impl Iterator<Item = &'a Job>, end: i64, chunk: i64) -> Work {
        let mut w = Work::default();
        for job in jobs {
            let left = self.left(job, end, chunk);
            if left == 0 {
                continue;
            }
            match (job.base, self.cursor(&job.key).span) {
                (Interval::D1, _) => w.daily += left,
                (_, None) => {
                    w.new_markets += 1;
                    w.new += left;
                }
                (_, Some((_, hi))) => {
                    let top = if hi < end { usize::try_from((end - hi + chunk - 1) / chunk).unwrap_or(0).min(left) } else { 0 };
                    w.top_up += top;
                    w.older += left - top;
                }
            }
        }
        w
    }

    /// Requests a job needs yet.
    fn left(&self, job: &Job, end: i64, chunk: i64) -> usize {
        if job.base == Interval::D1 {
            return usize::from(self.window_of(job, end, chunk).is_some());
        }
        remaining(self.cursor(&job.key).span, end, self.target(job, end), chunk)
    }

    fn record_err(&self, key: &str, error: String, now: i64) {
        let mut s = lock(&self.state);
        let c = s.cursors.entry(key.to_string()).or_default();
        c.errors = c.errors.saturating_add(1);
        c.retry_at = Some(now + backoff(c.errors));
        c.last_error = Some(error.chars().take(200).collect());
        s.dirty = true;
    }

    /// Whether any trading day falls in `[from, to)`.
    fn has_session(&self, from: i64, to: i64) -> bool {
        let (first, last) = (IstDate::of_ms(from), IstDate::of_ms(to - 1));
        (first.0..=last.0).any(|d| self.clock.is_trading_day(IstDate(d)))
    }

    fn job(md: &dyn MarketData, symbol: &str, base: Interval, depth_days: i64) -> Option<Job> {
        let instrument = md.resolve(&format!("index:{symbol}"))?;
        Some(Job { key: format!("{symbol}/{}", base.as_str()), symbol: symbol.to_string(), base, depth_days, instrument, listed: None })
    }

    /// A market listed after the bhavcopy began (its first day there `first`): that day.
    fn listed_after_start(&self, first: Option<i64>) -> Option<i64> {
        let d = self.daily.as_ref()?;
        first.filter(|&f| f > (d.bhav_first + LISTED_SLACK_DAYS) * DAY)
    }

    /// Whether `symbol` (its first bhavcopy day `first`) gets the broker's days
    /// before the bhavcopy's: an NSE stock or index the bhavcopy has from its
    /// first days (not an index future).
    fn wants_daily(&self, symbol: &str, first: Option<i64>) -> bool {
        let Some(d) = self.daily.as_ref() else { return false };
        !crate::index_futures::handles(symbol) && first.is_some_and(|f| f <= (d.bhav_first + LISTED_SLACK_DAYS) * DAY)
    }

    /// Each symbol's first bhavcopy day, read off the async threads (a file each).
    async fn first_days(&self, symbols: &[String]) -> HashMap<String, Option<i64>> {
        let Some(f) = self.daily.as_ref().map(|d| d.first_day.clone()) else { return HashMap::new() };
        let symbols = symbols.to_vec();
        tokio::task::spawn_blocking(move || symbols.into_iter().map(|s| (s.clone(), f(&s))).collect()).await.unwrap_or_default()
    }

    /// One request, waited out through rate limits and retried through network errors.
    async fn ask(&self, md: &dyn MarketData, instrument: &Instrument, base: Interval, from: i64, to: i64, symbol: &str) -> Result<Vec<Candle>, BrokerError> {
        let (mut waits, mut retries) = (0, 0);
        loop {
            self.count_request((self.now)());
            match md.history(instrument, base, from, to).await {
                Ok(bars) => return Ok(bars),
                Err(e @ BrokerError::Auth { .. }) => return Err(e),
                Err(BrokerError::RateLimited { retry_ms }) if waits < MAX_RATE_WAITS => {
                    waits += 1;
                    tracing::debug!(retry_ms, symbol, "intraday backfill rate limited");
                    tokio::time::sleep(Duration::from_millis(retry_ms.max(50))).await;
                }
                Err(e) if e.is_transient() && retries < MAX_NETWORK_RETRIES => {
                    retries += 1;
                    tokio::time::sleep(Duration::from_secs(2 << retries)).await;
                }
                Err(e) => return Err(e),
            }
        }
    }

    /// The IST midnight starting the newest completed day, when `[from, to)` reaches it.
    fn newest_day_in(&self, from: i64, to: i64) -> Option<i64> {
        let end = self.end_at((self.now)());
        let newest = IstDate::of_ms(end - 1).at_minute(0);
        (to >= end && from <= newest).then_some(newest)
    }

    /// One window of one job. The bars kept, and whether the window reached the
    /// newest completed day (`Some`) and had none of its bars (`Some(true)`), or why not.
    ///
    /// A window reaching the newest completed day that holds no bar of it is not
    /// recorded as having that day (BL-7): the broker may not have finished the
    /// day yet (an empty answer, or DH-907), and a day recorded is never asked
    /// again. The days before it are recorded; the newest is asked again later.
    /// Nor does such a window end the market's walk back (`earliest`).
    async fn fetch(&self, md: &dyn MarketData, job: &Job, from: i64, to: i64) -> Result<(usize, Option<bool>), BrokerError> {
        match self.ask(md, &job.instrument, job.base, from, to, &job.symbol).await {
            Ok(bars) => {
                let newest = (job.base != Interval::D1).then(|| self.newest_day_in(from, to)).flatten();
                let newest_missing = newest.map(|d| !bars.iter().any(|c| c.open_time >= d && c.open_time < to));
                // Walking back (no span yet, or a window before it): bars that start
                // late, or none, are the market's first: nothing older is asked again.
                let walking_back = job.base != Interval::D1 && self.cursor(&job.key).span.is_none_or(|(lo, _)| to <= lo);
                if walking_back && newest_missing != Some(true) && bars.first().is_none_or(|c| c.open_time >= from + START_SLACK_DAYS * DAY) {
                    self.record_earliest(&job.key, from);
                }
                // Off the async threads: a month's file is read, merged and written.
                let (intraday, symbol, base) = (self.intraday.clone(), job.symbol.clone(), job.base);
                let daily = self.daily.as_ref().map(|d| d.store.clone());
                let kept = tokio::task::spawn_blocking(move || {
                    if base == Interval::D1 {
                        return match daily {
                            Some(store) => store.write(&symbol, &bars),
                            None => Ok(0),
                        };
                    }
                    let n = intraday.write(&symbol, base, &bars)?;
                    // A REST day LiveHub saw open tells whether REST's 09:15 bar holds the pre-open.
                    if base == Interval::M5 {
                        intraday.calibrate(&symbol, &bars);
                    }
                    anyhow::Ok(n)
                })
                .await
                .unwrap_or_else(|e| Err(anyhow::anyhow!("writing task: {e}")));
                match kept {
                    Ok(n) => {
                        match (newest_missing, newest) {
                            (Some(true), Some(d)) if from < d => self.record_ok(&job.key, from, d),
                            (Some(true), _) => {}
                            _ => self.record_ok(&job.key, from, to),
                        }
                        Ok((n, newest_missing))
                    }
                    Err(e) => {
                        tracing::warn!(error = format!("{e:#}"), symbol = job.symbol, base = job.base.as_str(), "keeping backfilled bars");
                        let e = BrokerError::Config(format!("{e:#}"));
                        self.record_err(&job.key, e.to_string(), (self.now)());
                        Err(e)
                    }
                }
            }
            Err(e @ BrokerError::Auth { .. }) => Err(e),
            Err(e) => {
                tracing::debug!(error = %e, symbol = job.symbol, base = job.base.as_str(), "intraday backfill request refused");
                self.record_err(&job.key, e.to_string(), (self.now)());
                Err(e)
            }
        }
    }

    /// The on-demand queue, all of it. Stops at a refused token, leaving
    /// the market it was on queued.
    pub(crate) async fn serve_queue(&self, md: &dyn MarketData) -> Outcome {
        let Some(spec) = md.caps().history.clone() else { return Outcome::NoHistory };
        let chunk = i64::from(spec.max_days_per_request.max(1)) * DAY;
        let depth = |d: i64| depth_within(d, spec.depth_days);
        loop {
            // A chart's today goes first: one request.
            if let Some(symbol) = self.next_today(true, (self.now)()) {
                if self.serve_today(md, &symbol).await == Outcome::Auth {
                    return Outcome::Auth;
                }
                continue;
            }
            let Some((symbol, base)) = lock(&self.queue).front().cloned() else { return Outcome::Done };
            let depth_days = depth(if base == Interval::M1 { DEPTH_1M } else { DEPTH_5M_ON_DEMAND });
            if let Some(job) = spec.serves(base).then(|| Self::job(md, &symbol, base, depth_days)).flatten() {
                let end = self.end_at((self.now)());
                // A year of 5m bars is five windows of Dhan's 90 days; one spare.
                let mut newest_not_in = false;
                for _ in 0..=(job.depth_days * DAY / chunk + 1) {
                    let window = if newest_not_in { self.back_window(&job, end, chunk) } else { next_window(self.cursor(&job.key).span, end, self.target(&job, end), chunk) };
                    let Some((from, to)) = window else { break };
                    if !self.has_session(from, to) {
                        self.record_ok(&job.key, from, to);
                        continue;
                    }
                    match self.fetch(md, &job, from, to).await {
                        // The newest day not in at the broker: asked again later, not now; the
                        // days before it still are.
                        Ok((_, Some(true))) => newest_not_in = true,
                        Ok(_) => {}
                        Err(BrokerError::Auth { .. }) => {
                            self.save();
                            return Outcome::Auth;
                        }
                        Err(_) => break,
                    }
                }
                self.save();
            }
            lock(&self.queue).pop_front();
            self.served.notify_waiters();
        }
    }

    /// A run: every job's due windows, newest first across the universe.
    pub(crate) async fn pass(&self, md: &dyn MarketData) -> Outcome {
        let started_ms = (self.now)();
        if !self.allowed(started_ms) {
            self.set_phase(Phase::MarketHours);
            return Outcome::Stopped;
        }
        let Some(spec) = md.caps().history.clone() else { return Outcome::NoHistory };
        let chunk = i64::from(spec.max_days_per_request.max(1)) * DAY;
        let depth = |d: i64| depth_within(d, spec.depth_days);
        let end = self.end_at(started_ms);

        let mut seen = HashSet::new();
        let symbols: Vec<String> = (self.universe)().into_iter().filter(|s| intraday::serves(s) && seen.insert(s.clone())).collect();
        let focus = lock(&self.focus).clone();
        let mut jobs = Vec::new();
        let mut skipped = 0;
        let mut skipped_sample = Vec::new();
        // First the broker's days before the bhavcopy's (one request a market, once), then
        // the 5m bars, in rounds: every market's newest window before anyone's older ones.
        let firsts = self.first_days(&symbols).await;
        let first = |s: &str| firsts.get(s).copied().flatten();
        if spec.serves(Interval::D1) && self.daily.is_some() {
            let done = |s: &str| self.cursor(&format!("{s}/1d")).span.is_some();
            jobs.extend(symbols.iter().filter(|s| !done(s) && self.wants_daily(s, first(s))).filter_map(|s| Self::job(md, s, Interval::D1, 0)));
        }
        if spec.serves(Interval::M5) {
            for s in &symbols {
                match Self::job(md, s, Interval::M5, depth(self.depth_5m)) {
                    Some(mut j) => {
                        j.listed = self.listed_after_start(first(s));
                        jobs.push(j)
                    }
                    None => {
                        skipped += 1;
                        if skipped_sample.len() < SKIPPED_SAMPLE {
                            skipped_sample.push(s.clone());
                        }
                    }
                }
            }
        }
        if spec.serves(Interval::M1) {
            jobs.extend(focus.iter().filter_map(|s| Self::job(md, s, Interval::M1, depth(DEPTH_1M))));
        }
        if jobs.is_empty() {
            self.set_phase(Phase::WaitingForInstruments);
            tracing::info!(universe = symbols.len(), "intraday backfill: nothing the broker resolves yet");
            return Outcome::NoInstruments;
        }
        if skipped > 0 {
            tracing::info!(skipped, sample = skipped_sample.join(", "), "intraday backfill: markets the broker does not list, left out");
        }

        self.rebuild(&jobs, end).await;

        let held = |key: &str| lock(&self.state).cursors.get(key).and_then(|c| c.retry_at).is_some_and(|t| t > started_ms);
        let work = self.work(jobs.iter().filter(|j| !held(&j.key)), end, chunk);
        let mut total = work.total();
        {
            let mut p = lock(&self.progress);
            *p = BackfillProgress { running: true, phase: Phase::Running, total, skipped, skipped_sample, last_run: p.last_run, next_run: Some(started_ms), eta_sec: Some((total as f64 * SECS_PER_REQUEST) as u64), requests_today: self.requests_today(started_ms), ..Default::default() };
        }
        // All of NSE's ~3,500 stocks back to 2017: ~3,000 daily requests and ~90,000 5m windows the
        // first time (~6 h at 4 a second, over two days with the day's allowance), ~3,500 a night after.
        let daily_jobs = jobs.iter().filter(|j| j.base == Interval::D1).count();
        let (stocks, indices, futures) = universe_split(jobs.iter().filter(|j| j.base == Interval::M5).map(|j| j.symbol.as_str()));
        tracing::info!(
            markets = jobs.len(),
            stocks,
            indices,
            futures,
            daily = daily_jobs,
            requests = total,
            new_markets = work.new_markets,
            new_requests = work.new,
            top_ups = work.top_up,
            older = work.older,
            daily_requests = work.daily,
            eta_min = (total as f64 * SECS_PER_REQUEST / 60.0).round() as u64,
            "intraday backfill starting"
        );

        let clock = Instant::now();
        let (mut done, mut errors, mut bars) = (0usize, 0usize, 0usize);
        let mut daily_fetched = 0usize;
        let mut failed: HashSet<usize> = HashSet::new();
        // Markets whose window reached the newest completed day, and those with no bar of it
        // (not asked again in this run).
        let (mut reached, mut missing): (usize, HashSet<usize>) = (0, HashSet::new());
        // The refusals in a row (not the token's): their markets, and the last one's words.
        let mut streak: Vec<String> = Vec::new();
        let stop = |outcome: Outcome, phase: Phase| {
            self.save_backing_up(true);
            let mut p = lock(&self.progress);
            p.running = false;
            p.current = None;
            drop(p);
            self.set_phase(phase);
            outcome
        };
        loop {
            let mut asked = false;
            for (i, job) in jobs.iter().enumerate() {
                if failed.contains(&i) || held(&job.key) {
                    continue;
                }
                // A market whose newest day the broker had no bar of: not asked for it again in
                // this run, but its walk back goes on (an illiquid or suspended stock would
                // otherwise never get past its top-up).
                let window = if missing.contains(&i) { self.back_window(job, end, chunk) } else { self.window_of(job, end, chunk) };
                let Some((from, to)) = window else { continue };
                if job.base != Interval::D1 && !self.has_session(from, to) {
                    self.record_ok(&job.key, from, to);
                    continue;
                }
                // The on-demand queue goes first, then a hole of today's, if one is due.
                if self.serve_queue(md).await == Outcome::Auth || self.serve_today_due(md).await == Outcome::Auth {
                    return stop(Outcome::Auth, Phase::WaitingForToken);
                }
                let now = (self.now)();
                if !self.allowed(now) {
                    tracing::info!(done, total, "intraday backfill paused for market hours");
                    return stop(Outcome::Stopped, Phase::MarketHours);
                }
                if self.limit.is_some_and(|l| done >= l) {
                    return stop(Outcome::Stopped, Phase::Idle);
                }
                if !self.allowance_left(now) {
                    tracing::info!(done, total, requests_today = self.requests_today(now), "intraday backfill paused: the day's requests are spent");
                    return stop(Outcome::Stopped, Phase::DailyLimit);
                }
                {
                    let mut p = lock(&self.progress);
                    p.current = Some(format!("{} {}", job.symbol, job.base.as_str()));
                    p.stage = Some(match job.base {
                        Interval::D1 => "daily",
                        Interval::M1 => "1m",
                        _ => "5m",
                    });
                    p.year = (job.base != Interval::D1).then(|| tradoor_core::time::civil_from_days(IstDate::of_ms(from).0).0);
                }
                let left_before = self.left(job, end, chunk);
                // While the market is open: a request every ~1.5 s at most, leaving the
                // broker's budget to the live side and the on-demand queue.
                if self.market_hours(now) {
                    tokio::time::sleep(std::time::Duration::from_millis(MARKET_HOURS_GAP_MS)).await;
                }
                match self.fetch(md, job, from, to).await {
                    Ok((n, newest)) => {
                        if job.base == Interval::M5 {
                            reached += usize::from(newest.is_some());
                        }
                        // Its newest day is not asked again in this run: one request less.
                        if newest == Some(true) && missing.insert(i) {
                            total = total.saturating_sub(1);
                        }
                        streak.clear();
                        bars += n;
                        daily_fetched += usize::from(job.base == Interval::D1);
                        // The market's first found: the windows before it are not asked.
                        total = total.saturating_sub(left_before.saturating_sub(1).saturating_sub(self.left(job, end, chunk)));
                    }
                    Err(BrokerError::Auth { expired }) => {
                        tracing::warn!(expired, done, "intraday backfill: the broker refused the token; waiting for a new one");
                        return stop(Outcome::Auth, Phase::WaitingForToken);
                    }
                    Err(e) => {
                        errors += 1;
                        failed.insert(i);
                        streak.push(job.key.clone());
                        if streak.len() >= self.fail_streak {
                            // Not these markets' fault: none is rested for it, and the day is not covered.
                            {
                                let mut s = lock(&self.state);
                                for key in &streak {
                                    if let Some(c) = s.cursors.get_mut(key) {
                                        c.errors = 0;
                                        c.retry_at = None;
                                    }
                                }
                                s.dirty = true;
                            }
                            let why = e.to_string();
                            tracing::warn!(error = why, done, refused = streak.len(), "intraday backfill: the broker refused request after request; trying again in 15 minutes");
                            lock(&self.progress).last_error = Some(why);
                            return stop(Outcome::Failing, Phase::Failing);
                        }
                    }
                }
                done += 1;
                asked = true;
                let secs = clock.elapsed().as_secs_f64();
                let left = total.saturating_sub(done);
                let eta = if secs > 0.0 { left as f64 * secs / done as f64 } else { left as f64 * SECS_PER_REQUEST };
                {
                    let mut p = lock(&self.progress);
                    p.done = done;
                    p.errors = errors;
                    p.total = total.max(done);
                    p.eta_sec = Some(eta.round() as u64);
                }
                if done % 250 == 0 {
                    tracing::info!(done, total, errors, eta_min = (eta / 60.0).round() as u64, "intraday backfill");
                }
                self.maybe_save(now);
            }
            if !asked {
                break;
            }
        }

        let finished = (self.now)();
        // Most markets without a bar of the newest day: the broker has not finished it.
        let missing_5m = missing.iter().filter(|&&i| jobs[i].base == Interval::M5).count();
        if reached >= DAY_NOT_IN_MIN && missing_5m * 2 > reached {
            let tries = {
                let mut t = lock(&self.day_not_in);
                let n = if t.0 == end { t.1 + 1 } else { 1 };
                *t = (end, n);
                n
            };
            if tries < DAY_NOT_IN_TRIES {
                // The busiest stocks without the day (the universe is busiest first), and an index.
                let lacking: Vec<&str> = jobs.iter().enumerate().filter(|(i, j)| j.base == Interval::M5 && missing.contains(i)).map(|(_, j)| j.symbol.as_str()).collect();
                let is_index = |s: &str| s.ends_with("_NSEI") && !crate::index_futures::handles(s);
                let mut probes: Vec<String> = lacking.iter().filter(|s| !is_index(s)).take(DAY_PROBE_MARKETS - 1).map(|s| s.to_string()).collect();
                probes.extend(lacking.iter().find(|s| is_index(s)).map(|s| s.to_string()));
                for s in &lacking {
                    if probes.len() >= DAY_PROBE_MARKETS {
                        break;
                    }
                    if !probes.iter().any(|p| p == s) {
                        probes.push(s.to_string());
                    }
                }
                *lock(&self.day_wait) = Some(DayWait { end, until: finished + DAY_NOT_IN_RETRY_MS, next_check: (!probes.is_empty()).then_some(finished + DAY_PROBE_MS), probes, checks: 0 });
                tracing::info!(reached, missing = missing_5m, tries, "intraday backfill: the broker has no bars of the newest day for most markets yet; checking every 5 minutes, trying again in an hour at the latest");
                lock(&self.state).last_run = Some(finished);
                lock(&self.progress).last_run = Some(finished);
                return stop(Outcome::DayNotIn, Phase::WaitingForDay);
            }
            tracing::warn!(reached, missing = missing_5m, "intraday backfill: the newest day still missing for most markets; they ask for it again at the next night's run");
        }
        *lock(&self.day_wait) = None;
        {
            let mut s = lock(&self.state);
            s.covered_to = Some(end);
            s.last_run = Some(finished);
            s.dirty = true;
        }
        lock(&self.progress).last_run = Some(finished);
        let outcome = stop(Outcome::Done, Phase::Idle);
        let series = self.series.clone();
        let older = self.daily.as_ref().map(|d| d.store.dir().to_path_buf());
        let (bytes, older_bytes) = tokio::task::spawn_blocking(move || (dir_size(&series), older.map_or(0, |d| dir_size(&d)))).await.unwrap_or((0, 0));
        tracing::info!(requests = done, errors, bars, daily = daily_fetched, secs = clock.elapsed().as_secs(), stored_mb = bytes / 1_000_000, older_daily_mb = older_bytes / 1_000_000, "intraday backfill done");
        self.audit_daily(daily_fetched).await;
        outcome
    }

    /// A wait for the newest day (`Outcome::DayNotIn`) at `now`: when a check is due, asks the
    /// markets picked for that day alone (a request each, counted in the day's allowance, gently
    /// in market hours); once most have it, or the wait's hour is out, or the day to fetch moved
    /// on, the wait is over (`Go`) and the run starts as due. Market hours with runs held, and a
    /// spent allowance, check nothing: the run loop's own phases take over (`Go`), the wait kept.
    pub(crate) async fn day_step(&self, md: &dyn MarketData, now: i64) -> DayStep {
        let Some(mut wait) = lock(&self.day_wait).clone() else { return DayStep::Go };
        if wait.end != self.end_at(now) || now >= wait.until {
            *lock(&self.day_wait) = None;
            return DayStep::Go;
        }
        if !self.allowed(now) || !self.allowance_left(now) {
            return DayStep::Go;
        }
        if wait.next_check.is_some_and(|at| at <= now) {
            let newest = IstDate::of_ms(wait.end - 1).at_minute(0);
            let (mut asked, mut have) = (0usize, 0usize);
            for symbol in &wait.probes {
                let Some(instrument) = md.resolve(&format!("index:{symbol}")) else { continue };
                let t = (self.now)();
                if !self.allowance_left(t) {
                    break;
                }
                if self.market_hours(t) {
                    tokio::time::sleep(Duration::from_millis(MARKET_HOURS_GAP_MS)).await;
                }
                asked += 1;
                match self.ask(md, &instrument, Interval::M5, newest, wait.end, symbol).await {
                    Ok(bars) => have += usize::from(bars.iter().any(|c| c.open_time >= newest && c.open_time < wait.end)),
                    Err(BrokerError::Auth { expired }) => {
                        tracing::warn!(expired, "intraday backfill: the broker refused the token checking for the newest day; waiting for a new one");
                        self.set_phase(Phase::WaitingForToken);
                        return DayStep::Auth;
                    }
                    Err(e) => tracing::debug!(error = %e, symbol, "intraday backfill: checking for the newest day refused"),
                }
            }
            wait.checks += 1;
            if asked > 0 && have * 2 > asked {
                tracing::info!(have, asked, checks = wait.checks, "intraday backfill: the broker has the newest day now; running again");
                *lock(&self.day_wait) = None;
                return DayStep::Go;
            }
            wait.next_check = (wait.checks < DAY_PROBES).then(|| (self.now)() + DAY_PROBE_MS).filter(|&t| t < wait.until);
            tracing::debug!(have, asked, checks = wait.checks, "intraday backfill: the newest day not in at the broker yet");
            *lock(&self.day_wait) = Some(wait.clone());
        }
        self.set_phase(Phase::WaitingForDay);
        DayStep::Rest(wait.next_check.unwrap_or(wait.until).min(wait.until))
    }

    /// Checks the broker's older daily bars' joins once a run fetched any (`DhanDaily::audit`).
    async fn audit_daily(&self, fetched: usize) {
        if fetched == 0 || self.daily.is_none() {
            return;
        }
        // The audit reads every kept market's file and the bhavcopy's first bars: off the async threads.
        let Some(audit) = self.daily.as_ref().map(|d| d.audit.clone()) else { return };
        let _ = tokio::task::spawn_blocking(move || audit()).await;
    }

    /// Waits `for_ms` at most, or until a market is asked for on demand.
    async fn rest(&self, for_ms: i64) {
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_millis(for_ms.clamp(1_000, 10 * MINUTE) as u64)) => {}
            _ = self.wake.notified() => {}
        }
    }

    async fn run(self: Arc<Self>) {
        // A token refused, as it was then (and the pasted tokens' count), and when.
        let mut refused: Option<(TokenInfo, u64, i64)> = None;
        // The token last seen: a renewed or pasted one starts afresh.
        let mut seen: Option<TokenInfo> = None;
        // A run stopped as failing: not again before this.
        let mut failing_until: Option<i64> = None;
        loop {
            let now = (self.now)();
            let Some(md) = (self.adapter)() else {
                self.set_phase(Phase::NoBroker);
                self.rest(30_000).await;
                continue;
            };
            if md.caps().history.is_none() {
                self.set_phase(Phase::NoBroker);
                self.rest(10 * MINUTE).await;
                continue;
            }
            let token = md.token();
            if seen.is_some_and(|t| t != token) {
                // Renewed, or pasted (`token_changed` has done this already, and woken us).
                self.fresh_start();
                failing_until = None;
            }
            seen = Some(token);
            if let Some((t, epoch, at)) = refused {
                if token == t && self.token_epoch() == epoch && now - at < AUTH_RETRY_MS {
                    self.set_phase(Phase::WaitingForToken);
                    self.rest(30_000).await;
                    continue;
                }
                refused = None;
                failing_until = None;
            }
            let refusal = |at: i64| Some((token, self.token_epoch(), at));
            if self.serve_queue(&*md).await == Outcome::Auth {
                refused = refusal(now);
                continue;
            }
            if self.next_today(false, now).is_some() {
                if self.serve_today_due(&*md).await == Outcome::Auth {
                    refused = refusal((self.now)());
                }
                continue;
            }
            if let Some(until) = failing_until.filter(|&u| u > now) {
                self.set_phase(Phase::Failing);
                self.rest(until - now).await;
                continue;
            }
            // The newest day not in at the broker: a few markets asked for it now and then.
            match self.day_step(&*md, now).await {
                DayStep::Go => {}
                DayStep::Rest(until) => {
                    self.rest(until - now).await;
                    continue;
                }
                DayStep::Auth => {
                    refused = refusal((self.now)());
                    continue;
                }
            }
            if self.behind(now) && self.allowed(now) && !self.allowance_left(now) {
                // The day's requests are spent: on from IST midnight (the on-demand queue still served).
                self.set_phase(Phase::DailyLimit);
                let midnight = IstDate::of_ms(now).add_days(1).at_minute(0);
                self.rest(midnight - now).await;
                continue;
            }
            if self.behind(now) && self.allowed(now) {
                match self.pass(&*md).await {
                    Outcome::Auth => refused = refusal((self.now)()),
                    Outcome::Failing => failing_until = Some((self.now)() + FAILING_RETRY_MS),
                    Outcome::NoInstruments | Outcome::NoHistory => self.rest(5 * MINUTE).await,
                    Outcome::Done | Outcome::Stopped | Outcome::DayNotIn => {}
                }
                continue;
            }
            self.set_phase(if self.behind(now) { Phase::MarketHours } else { Phase::Idle });
            let today_due = self.today_due(now).map_or(i64::MAX, |t| t - now);
            self.rest((self.next_run(now) - now).min(today_due)).await;
        }
    }
}

/// Today's holes.
impl Backfill {
    /// Today's session open, when today's bars may be fetched at `now`: a
    /// trading day, a minute after its open, before the nightly run's time
    /// (which fetches the whole day).
    fn today_open(&self, now: i64) -> Option<(IstDate, i64)> {
        let today = IstDate::of_ms(now);
        let open = self.clock.session_open_ms(today)?;
        (now >= open + MINUTE && NseClock::ist_minute(now) < self.nightly_min(today)).then_some((today, open))
    }

    /// The queue of today's holes, started over on a new day.
    fn today_lock(&self, day: IstDate) -> MutexGuard<'_, Today> {
        let mut t = lock(&self.today);
        if t.day != Some(day) {
            *t = Today { day: Some(day), ..Today::default() };
        }
        t
    }

    /// Whether `symbol`'s today is queued as a chart's, due by `now`.
    fn today_waiting(&self, symbol: &str, now: i64) -> bool {
        lock(&self.today).queue.get(symbol).is_some_and(|i| i.tier == Tier::Chart && i.not_before <= now)
    }

    /// Queues `symbol`'s today unless queued already at `tier` or better; the earlier `not_before` kept.
    fn queue_today(t: &mut Today, symbol: &str, tier: Tier, not_before: i64) {
        t.order += 1;
        let order = t.order;
        let item = t.queue.entry(symbol.to_string()).or_insert(TodayItem { tier, not_before, order });
        if tier < item.tier {
            item.tier = tier;
            item.order = order;
        }
        item.not_before = item.not_before.min(not_before);
    }

    /// The streamed markets with a hole in today's bars, from LiveHub's
    /// plan: queued by tier, from when the hole's last minute is whole. A
    /// market fetched past its hole already, or resting after a refusal, is
    /// left out.
    pub fn want_today(&self, wants: &[TodayWant]) {
        let now = (self.now)();
        let Some((day, _)) = self.today_open(now) else { return };
        let mut due = false;
        {
            let mut t = self.today_lock(day);
            for w in wants {
                let Some(symbol) = symbol_of(&w.market) else { continue };
                let needs = w.hole_to - w.hole_to.rem_euclid(MINUTE) + MINUTE;
                if t.done.get(&symbol).is_some_and(|c| *c >= needs) || t.resting.get(&symbol).is_some_and(|(_, at)| *at > now) {
                    continue;
                }
                let not_before = (needs + WHOLE_AFTER_MS).max(now);
                Self::queue_today(&mut t, &symbol, w.tier, not_before);
                due |= not_before <= now;
            }
        }
        if due {
            self.wake.notify_one();
        }
    }

    /// Whether `symbol`'s today has a hole a chart should not wait for the
    /// background to fill: nothing fetched yet and the feed has not watched it
    /// since the open, the hole's last minute now whole but not fetched, or
    /// (not streamed) its last fetch is old.
    fn today_hole(&self, symbol: &str, now: i64) -> bool {
        let Some((day, open)) = self.today_open(now) else { return false };
        let watched = self.intraday.watched_since(symbol);
        if watched.is_some_and(|t| t <= open + OPEN_SLACK_MS) {
            return false;
        }
        let t = self.today_lock(day);
        if t.resting.get(symbol).is_some_and(|(_, at)| *at > now) {
            return false;
        }
        let Some(&cut) = t.done.get(symbol) else { return true };
        match watched {
            Some(since) => {
                let needs = since - since.rem_euclid(MINUTE) + MINUTE;
                cut < needs && now >= needs + WHOLE_AFTER_MS
            }
            None => now - cut >= TODAY_STALE_MS,
        }
    }

    /// A chart's today, fetched ahead of everything else when it has a hole
    /// (not waited for). True when it was queued (or is already, as a chart's).
    pub fn request_today(&self, market: &str) -> bool {
        let Some(symbol) = symbol_of(market) else { return false };
        let now = (self.now)();
        if self.today_waiting(&symbol, now) {
            return true;
        }
        if !self.today_hole(&symbol, now) {
            return false;
        }
        let Some(md) = (self.adapter)() else { return false };
        if md.resolve(&format!("index:{symbol}")).is_none() || !md.caps().history.as_ref().is_some_and(|h| h.serves(Interval::M1)) {
            return false;
        }
        let Some((day, _)) = self.today_open(now) else { return false };
        Self::queue_today(&mut self.today_lock(day), &symbol, Tier::Chart, now);
        self.wake.notify_one();
        true
    }

    /// The next of today's holes to fetch at `now`: a chart's only when `urgent`, else the best tier's first.
    fn next_today(&self, urgent: bool, now: i64) -> Option<String> {
        let t = lock(&self.today);
        if t.day != Some(IstDate::of_ms(now)) {
            return None;
        }
        t.queue.iter().filter(|(_, i)| i.not_before <= now && (!urgent || i.tier == Tier::Chart)).min_by_key(|(_, i)| (i.tier, i.order)).map(|(s, _)| s.clone())
    }

    /// When the next of today's holes is due, if any is queued.
    fn today_due(&self, now: i64) -> Option<i64> {
        let t = lock(&self.today);
        if t.day != Some(IstDate::of_ms(now)) {
            return None;
        }
        t.queue.values().map(|i| i.not_before).min()
    }

    /// One of today's holes, if one is due: after the market-hours gap.
    async fn serve_today_due(&self, md: &dyn MarketData) -> Outcome {
        let now = (self.now)();
        let Some(symbol) = self.next_today(false, now) else { return Outcome::Done };
        if self.market_hours(now) {
            tokio::time::sleep(Duration::from_millis(MARKET_HOURS_GAP_MS)).await;
        }
        self.serve_today(md, &symbol).await
    }

    /// Fetches `symbol`'s 1m bars of today so far (whole minutes), keeps
    /// them, gives them to the live feed's bars, and takes it off the queue.
    async fn serve_today(&self, md: &dyn MarketData, symbol: &str) -> Outcome {
        let now = (self.now)();
        let Some((day, _)) = self.today_open(now) else {
            lock(&self.today).queue.remove(symbol);
            self.served.notify_waiters();
            return Outcome::Done;
        };
        let instrument = md.resolve(&format!("index:{symbol}")).filter(|_| md.caps().history.as_ref().is_some_and(|h| h.serves(Interval::M1)));
        let Some(instrument) = instrument else {
            self.today_lock(day).queue.remove(symbol);
            self.served.notify_waiters();
            return Outcome::Done;
        };
        let cut = (now - WHOLE_AFTER_MS).div_euclid(MINUTE) * MINUTE;
        let asked = self.ask(md, &instrument, Interval::M1, day.at_minute(0), cut, symbol).await;
        let outcome = match asked {
            Ok(bars) => {
                let (intraday, sym) = (self.intraday.clone(), symbol.to_string());
                let kept = tokio::task::spawn_blocking(move || {
                    let bars: Vec<Candle> = bars.into_iter().filter(|c| c.open_time + MINUTE <= cut).collect();
                    if bars.is_empty() {
                        return anyhow::Ok(0);
                    }
                    let fives = tradoor_core::timeframe::fold_at(&bars, ChartTimeframe::M5, i64::MAX, intraday::NSE_ANCHOR);
                    intraday.write(&sym, Interval::M1, &bars)?;
                    intraday.write(&sym, Interval::M5, &fives)?;
                    intraday.fill_live(&sym, day, &bars, cut);
                    anyhow::Ok(bars.len())
                })
                .await
                .unwrap_or_else(|e| Err(anyhow::anyhow!("writing task: {e}")));
                match kept {
                    Ok(n) => {
                        tracing::debug!(symbol, bars = n, "today's hole filled");
                        let mut t = self.today_lock(day);
                        t.queue.remove(symbol);
                        t.resting.remove(symbol);
                        t.done.insert(symbol.to_string(), cut);
                        Outcome::Done
                    }
                    Err(e) => {
                        tracing::warn!(error = format!("{e:#}"), symbol, "keeping today's bars");
                        self.today_failed(day, symbol, now);
                        Outcome::Done
                    }
                }
            }
            Err(BrokerError::Auth { .. }) => return Outcome::Auth,
            Err(e) => {
                tracing::debug!(error = %e, symbol, "today's bars refused");
                self.today_failed(day, symbol, now);
                Outcome::Done
            }
        };
        self.served.notify_waiters();
        outcome
    }

    /// A fetch of today's refused: off the queue, resting a while (doubling); after three, for the day.
    fn today_failed(&self, day: IstDate, symbol: &str, now: i64) {
        let mut t = self.today_lock(day);
        t.queue.remove(symbol);
        let tries = t.resting.get(symbol).map_or(0, |(n, _)| *n) + 1;
        let at = if tries >= TODAY_TRIES { i64::MAX } else { now + (TODAY_RETRY_MS << (tries - 1)) };
        t.resting.insert(symbol.to_string(), (tries, at));
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};

    use tradoor_brokers::fake::FakeBroker;
    use tradoor_brokers::{BoxFuture, Broker, Candle, Capabilities, InstrumentId, Secret, Segment};

    use super::*;

    static DIRS: AtomicUsize = AtomicUsize::new(0);

    struct Temp(PathBuf);

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn temp(name: &str) -> Temp {
        let n = DIRS.fetch_add(1, Ordering::Relaxed);
        Temp(std::env::temp_dir().join(format!("tradoor-backfill-{name}-{}-{n}-{}", std::process::id(), tradoor_brokers::now_ms())))
    }

    /// `y-m-d h:m` IST, epoch ms.
    fn ist(y: i64, m: u32, d: u32, h: u32, min: u32) -> i64 {
        IstDate::from_ymd(y, m, d).unwrap().at_minute(h * 60 + min)
    }

    fn midnight(y: i64, m: u32, d: u32) -> i64 {
        ist(y, m, d, 0, 0)
    }

    fn instrument(symbol: &str, id: &str) -> Instrument {
        Instrument { id: InstrumentId::new(id), market: format!("index:{symbol}"), segment: Segment::NseEq, ticker: symbol.trim_end_matches("_NS").into(), isin: None, tick: 0.05, lot: 1, limits: None }
    }

    /// A bar at 09:15 IST of every weekday from 2025-11-01 to 2026-12-31.
    fn year_of_days() -> Vec<Candle> {
        let (first, last) = (IstDate::from_ymd(2025, 11, 1).unwrap(), IstDate::from_ymd(2026, 12, 31).unwrap());
        (first.0..=last.0).map(IstDate).filter(|d| !d.is_weekend()).map(|d| Candle { open_time: d.at_minute(9 * 60 + 15), open: 1.0, high: 2.0, low: 0.5, close: 1.5, volume: 10.0, ..Default::default() }).collect()
    }

    fn fake() -> FakeBroker {
        let rel = instrument("RELIANCE_NS", "NSE_EQ:2885");
        let tcs = instrument("TCS_NS", "NSE_EQ:11536");
        FakeBroker::new()
            .with_instruments(vec![rel.clone(), tcs.clone()])
            .with_history(rel.id.clone(), Interval::M5, year_of_days())
            .with_history(rel.id.clone(), Interval::M1, year_of_days())
            .with_history(tcs.id.clone(), Interval::M5, year_of_days())
    }

    /// FakeBroker with scripted failures before its answers, and every request recorded.
    struct Scripted {
        inner: FakeBroker,
        fail: Mutex<VecDeque<Option<BrokerError>>>,
        calls: Mutex<Vec<(String, Interval, i64, i64)>>,
    }

    impl Scripted {
        fn new(inner: FakeBroker) -> Arc<Self> {
            Arc::new(Self { inner, fail: Mutex::new(VecDeque::new()), calls: Mutex::new(Vec::new()) })
        }

        /// The next requests' answers: an error, or `None` for the fake's own.
        fn failing(self: &Arc<Self>, errors: Vec<Option<BrokerError>>) {
            lock(&self.fail).extend(errors);
        }

        fn calls(&self) -> Vec<(String, Interval, i64, i64)> {
            lock(&self.calls).clone()
        }
    }

    impl Broker for Scripted {
        fn id(&self) -> &'static str {
            self.inner.id()
        }
        fn caps(&self) -> &Capabilities {
            self.inner.caps()
        }
        fn token(&self) -> TokenInfo {
            self.inner.token()
        }
        fn set_token(&self, token: Secret) -> tradoor_brokers::Result<TokenInfo> {
            self.inner.set_token(token)
        }
    }

    impl MarketData for Scripted {
        fn instruments(&self) -> BoxFuture<'_, tradoor_brokers::Result<Vec<Instrument>>> {
            self.inner.instruments()
        }
        fn resolve(&self, market: &str) -> Option<Instrument> {
            self.inner.resolve(market)
        }
        fn set_wanted(&self, ids: &[InstrumentId]) {
            self.inner.set_wanted(ids)
        }
        fn events(&self) -> Option<tokio::sync::mpsc::Receiver<tradoor_brokers::FeedEvent>> {
            self.inner.events()
        }
        fn history<'a>(&'a self, instrument: &'a Instrument, interval: Interval, from_ms: i64, to_ms: i64) -> BoxFuture<'a, tradoor_brokers::Result<Vec<Candle>>> {
            lock(&self.calls).push((instrument.market.trim_start_matches("index:").to_string(), interval, from_ms, to_ms));
            let fail = lock(&self.fail).pop_front().flatten();
            match fail {
                Some(e) => Box::pin(async move { Err(e) }),
                None => self.inner.history(instrument, interval, from_ms, to_ms),
            }
        }
    }

    type Slot = Arc<Mutex<Option<Arc<dyn MarketData>>>>;

    struct Rig {
        backfill: Arc<Backfill>,
        now: Arc<AtomicI64>,
        intraday: Arc<Intraday>,
        /// What the backfill reads as the broker's adapter: none until `attach`.
        adapter: Slot,
        /// What it reads as the universe: changed between runs as a listing would.
        universe: Arc<Mutex<Vec<String>>>,
    }

    impl Rig {
        fn attach(&self, md: &Arc<Scripted>) {
            *lock(&self.adapter) = Some(md.clone() as Arc<dyn MarketData>);
        }
    }

    fn rig(dir: &Path, universe: &[&str], now: i64) -> Rig {
        rig_with(dir, universe, now, |_| {})
    }

    fn rig_with(dir: &Path, universe: &[&str], now: i64, set: impl FnOnce(&mut Backfill)) -> Rig {
        let clock = Arc::new(AtomicI64::new(now));
        let c = clock.clone();
        let universe = Arc::new(Mutex::new(universe.iter().map(|s| s.to_string()).collect::<Vec<_>>()));
        let u = universe.clone();
        let adapter: Slot = Arc::new(Mutex::new(None));
        let a = adapter.clone();
        let intraday = Intraday::open(dir);
        let mut backfill = Backfill::new(dir, intraday.clone(), NseClock::new(), Box::new(move || lock(&a).clone()), Box::new(move || lock(&u).clone()), Box::new(move || c.load(Ordering::Relaxed)));
        let me = Arc::get_mut(&mut backfill).expect("fresh");
        me.in_hours = false;
        set(me);
        Rig { backfill, now: clock, intraday, adapter, universe }
    }

    fn froms(calls: &[(String, Interval, i64, i64)]) -> Vec<(i64, i64)> {
        calls.iter().map(|c| (c.2, c.3)).collect()
    }

    #[test]
    fn windows_go_newest_first_then_top_up() {
        let (chunk, end) = (90 * DAY, 1000 * DAY);
        let target = end - 365 * DAY;
        assert_eq!(next_window(None, end, target, chunk), Some((end - chunk, end)));
        assert_eq!(next_window(Some((end - chunk, end)), end, target, chunk), Some((end - 2 * chunk, end - chunk)));
        assert_eq!(next_window(Some((end - 4 * chunk, end)), end, target, chunk), Some((target, end - 4 * chunk)));
        assert_eq!(next_window(Some((target, end)), end, target, chunk), None);
        assert_eq!(next_window(Some((target, end - 3 * DAY)), end, target, chunk), Some((end - 3 * DAY, end)), "a top-up asks only the days missing");
        assert_eq!(next_window(Some((target, end - 200 * DAY)), end, target, chunk), Some((end - 200 * DAY, end - 110 * DAY)), "far behind: on from what is kept, a window at a time");
        assert_eq!(next_window(Some((target, end - 110 * DAY)), end, target, chunk), Some((end - 110 * DAY, end - 20 * DAY)));
        assert_eq!(merged(Some((target, end - 200 * DAY)), end - 200 * DAY, end - 110 * DAY), (target, end - 110 * DAY), "what was kept stays kept");
        assert_eq!(depth_within(0, 0), 0);
        assert_eq!(depth_within(0, 365), 365);
        assert_eq!(depth_within(90, 365), 90);
        assert_eq!(depth_within(400, 0), 400);
        assert_eq!(remaining(None, end, target, chunk), 5);
        assert_eq!(remaining(Some((target, end - DAY)), end, target, chunk), 1);
        assert_eq!(backoff(1), HOUR);
        assert_eq!(backoff(3), 4 * HOUR);
        assert_eq!(backoff(40), 7 * DAY);
    }

    #[tokio::test]
    async fn a_first_run_walks_back_a_year_newest_first() {
        let tmp = temp("first");
        // Monday evening, after the nightly time.
        let r = rig(&tmp.0, &["RELIANCE_NS", "TCS_NS", "NOPE_NS"], ist(2026, 12, 14, 20, 0));
        let md = Scripted::new(fake());
        assert!(r.backfill.behind(r.now.load(Ordering::Relaxed)));
        assert_eq!(r.backfill.pass(&*md).await, Outcome::Done);

        let end = midnight(2026, 12, 15);
        let calls = md.calls();
        assert_eq!(calls.len(), 10, "five windows each of two stocks");
        // Rounds: both stocks' newest window before either's older ones.
        assert_eq!(calls[0].0, "RELIANCE_NS");
        assert_eq!(calls[1].0, "TCS_NS");
        let rel: Vec<(i64, i64)> = froms(&calls.iter().filter(|c| c.0 == "RELIANCE_NS").cloned().collect::<Vec<_>>());
        assert_eq!(rel[0], (end - 90 * DAY, end));
        assert!(rel.windows(2).all(|w| w[1].1 == w[0].0), "each window ends where the last began: {rel:?}");
        assert_eq!(rel.last().unwrap().0, end - 365 * DAY);
        assert!(calls.iter().all(|c| c.1 == Interval::M5));

        let kept = r.intraday.read("RELIANCE_NS", Interval::M5, 0, i64::MAX).unwrap();
        assert!(kept.len() > 250, "a year of sessions: {}", kept.len());
        assert_eq!(kept.last().unwrap().open_time, ist(2026, 12, 14, 9, 15));
        let p = r.backfill.progress();
        assert_eq!((p.running, p.phase, p.done, p.total, p.errors, p.skipped), (false, Phase::Idle, 10, 10, 0, 1));
        assert_eq!(p.skipped_sample, vec!["NOPE_NS".to_string()], "named, for the owner's status");
        assert!(p.last_run.is_some());
        assert!(!r.backfill.behind(r.now.load(Ordering::Relaxed)));
        assert!(tmp.0.join("intraday/backfill.json").exists());
    }

    #[tokio::test]
    async fn a_run_resumes_from_its_cursors_after_a_restart() {
        let tmp = temp("resume");
        let now = ist(2026, 12, 14, 20, 0);
        let end = midnight(2026, 12, 15);
        {
            let mut r = rig(&tmp.0, &["RELIANCE_NS"], now);
            Arc::get_mut(&mut r.backfill).unwrap().limit = Some(2);
            let md = Scripted::new(fake());
            assert_eq!(r.backfill.pass(&*md).await, Outcome::Stopped);
            assert_eq!(froms(&md.calls()), vec![(end - 90 * DAY, end), (end - 180 * DAY, end - 90 * DAY)]);
            assert!(r.backfill.behind(now), "not done");
        }
        // A new process: the cursors come from the file.
        let r = rig(&tmp.0, &["RELIANCE_NS"], now);
        let md = Scripted::new(fake());
        assert_eq!(r.backfill.pass(&*md).await, Outcome::Done);
        let calls = froms(&md.calls());
        assert_eq!(calls.len(), 3);
        assert_eq!(calls[0], (end - 270 * DAY, end - 180 * DAY), "on from where it stopped");
        assert_eq!(calls[2].0, end - 365 * DAY);
    }

    #[tokio::test]
    async fn later_runs_top_up_only_the_days_missing() {
        let tmp = temp("topup");
        // Friday evening: a full first run.
        let r = rig(&tmp.0, &["RELIANCE_NS"], ist(2026, 12, 11, 18, 0));
        let md = Scripted::new(fake());
        assert_eq!(r.backfill.pass(&*md).await, Outcome::Done);
        let first = md.calls().len();

        // Saturday: nothing completed since.
        r.now.store(ist(2026, 12, 12, 20, 0), Ordering::Relaxed);
        assert!(!r.backfill.behind(r.now.load(Ordering::Relaxed)));
        assert_eq!(r.backfill.pass(&*md).await, Outcome::Done);
        assert_eq!(md.calls().len(), first, "no request");

        // Monday, before the nightly time: still not behind; after it, Monday alone.
        r.now.store(ist(2026, 12, 14, 16, 0), Ordering::Relaxed);
        assert!(!r.backfill.behind(r.now.load(Ordering::Relaxed)));
        r.now.store(ist(2026, 12, 14, 16, 30), Ordering::Relaxed);
        assert!(r.backfill.behind(r.now.load(Ordering::Relaxed)));
        assert_eq!(r.backfill.pass(&*md).await, Outcome::Done);
        let calls = md.calls();
        assert_eq!(froms(&calls[first..]), vec![(midnight(2026, 12, 12), midnight(2026, 12, 15))], "from the last stored day on");
        assert_eq!(r.intraday.read("RELIANCE_NS", Interval::M5, midnight(2026, 12, 14), i64::MAX).unwrap().len(), 1);
    }

    /// `n` markets whose 5m bars stop before `until` (epoch ms).
    fn fake_until(n: usize, until: i64) -> (FakeBroker, Vec<String>) {
        let symbols: Vec<String> = (0..n).map(|i| format!("S{i}_NS")).collect();
        let instruments: Vec<Instrument> = symbols.iter().enumerate().map(|(i, s)| instrument(s, &format!("NSE_EQ:{}", 100 + i))).collect();
        let bars: Vec<Candle> = year_of_days().into_iter().filter(|c| c.open_time < until).collect();
        let mut fb = FakeBroker::new().with_instruments(instruments.clone());
        for i in &instruments {
            fb = fb.with_history(i.id.clone(), Interval::M5, bars.clone());
        }
        (fb, symbols)
    }

    /// BL-7: a top-up answered with no bar of the newest completed day (the broker not done
    /// with it yet, or DH-907) does not mark that day fetched: the next run asks for it again.
    #[tokio::test]
    async fn a_newest_day_with_no_bars_is_asked_again_not_recorded() {
        let tmp = temp("newest");
        let r = rig(&tmp.0, &["S0_NS"], ist(2026, 12, 11, 18, 0));
        let (full, _) = fake_until(1, i64::MAX);
        assert_eq!(r.backfill.pass(&*Scripted::new(full)).await, Outcome::Done);
        // Monday 16:30: the broker has nothing of Monday yet.
        r.now.store(ist(2026, 12, 14, 16, 30), Ordering::Relaxed);
        let (early, _) = fake_until(1, midnight(2026, 12, 14));
        let md = Scripted::new(early);
        assert_eq!(r.backfill.pass(&*md).await, Outcome::Done);
        assert_eq!(md.calls().len(), 1, "asked once in the run, not again and again");
        assert_eq!(r.backfill.cursor("S0_NS/5m").span.map(|s| s.1), Some(midnight(2026, 12, 14)), "Monday not recorded");
        assert_eq!(r.backfill.cursor("S0_NS/5m").earliest, None);
        // Tuesday night: Monday is asked for again and kept.
        r.now.store(ist(2026, 12, 15, 16, 30), Ordering::Relaxed);
        let (full, _) = fake_until(1, i64::MAX);
        let md = Scripted::new(full);
        assert_eq!(r.backfill.pass(&*md).await, Outcome::Done);
        assert_eq!(froms(&md.calls()), vec![(midnight(2026, 12, 14), midnight(2026, 12, 16))]);
        assert_eq!(r.intraday.read("S0_NS", Interval::M5, midnight(2026, 12, 14), midnight(2026, 12, 15)).unwrap().len(), 1, "Monday's bars in");
    }

    /// BL-7: most markets without a bar of the newest day: the broker's day is not in. The
    /// run is not counted covered and tries again later, a few times, then gives the day up
    /// to the next night's run.
    #[tokio::test]
    async fn a_day_the_broker_has_not_finished_is_tried_again_later() {
        let tmp = temp("notin");
        let (full, symbols) = fake_until(DAY_NOT_IN_MIN, i64::MAX);
        let names: Vec<&str> = symbols.iter().map(String::as_str).collect();
        let r = rig(&tmp.0, &names, ist(2026, 12, 11, 18, 0));
        assert_eq!(r.backfill.pass(&*Scripted::new(full)).await, Outcome::Done);
        let monday = ist(2026, 12, 14, 16, 30);
        r.now.store(monday, Ordering::Relaxed);
        for _ in 1..DAY_NOT_IN_TRIES {
            let (early, _) = fake_until(DAY_NOT_IN_MIN, midnight(2026, 12, 14));
            assert_eq!(r.backfill.pass(&*Scripted::new(early)).await, Outcome::DayNotIn);
            assert!(r.backfill.behind(monday), "not up to date");
            assert_eq!(r.backfill.progress().phase, Phase::WaitingForDay);
        }
        // Later that evening the broker has the day: it is fetched.
        let (full, _) = fake_until(DAY_NOT_IN_MIN, i64::MAX);
        assert_eq!(r.backfill.pass(&*Scripted::new(full)).await, Outcome::Done);
        assert!(!r.backfill.behind(monday));
        assert_eq!(r.intraday.read("S3_NS", Interval::M5, midnight(2026, 12, 14), midnight(2026, 12, 15)).unwrap().len(), 1);
        // A day that never comes in: given up after the tries (covered), not retried all night.
        r.now.store(ist(2026, 12, 15, 16, 30), Ordering::Relaxed);
        let mut outcomes = Vec::new();
        for _ in 0..DAY_NOT_IN_TRIES {
            let (early, _) = fake_until(DAY_NOT_IN_MIN, midnight(2026, 12, 15));
            outcomes.push(r.backfill.pass(&*Scripted::new(early)).await);
        }
        assert_eq!(outcomes.last(), Some(&Outcome::Done));
        assert_eq!(r.backfill.cursor("S3_NS/5m").span.map(|s| s.1), Some(midnight(2026, 12, 15)), "Tuesday still not recorded: asked again the next night");
    }

    /// A rig run up to Friday, then a Monday run at `at` that finds most markets without Monday:
    /// the wait for the day begins.
    async fn waiting_for_monday(name: &str, at: i64, set: impl FnOnce(&mut Backfill)) -> (Temp, Rig) {
        let tmp = temp(name);
        let (full, symbols) = fake_until(DAY_NOT_IN_MIN, i64::MAX);
        let names: Vec<&str> = symbols.iter().map(String::as_str).collect();
        let r = rig_with(&tmp.0, &names, ist(2026, 12, 11, 18, 0), set);
        assert_eq!(r.backfill.pass(&*Scripted::new(full)).await, Outcome::Done);
        r.now.store(at, Ordering::Relaxed);
        assert_eq!(r.backfill.pass(&*Scripted::new(fake_until(DAY_NOT_IN_MIN, midnight(2026, 12, 14)).0)).await, Outcome::DayNotIn);
        (tmp, r)
    }

    fn early() -> Arc<Scripted> {
        Scripted::new(fake_until(DAY_NOT_IN_MIN, midnight(2026, 12, 14)).0)
    }

    /// The day not in: a few markets are asked for it every 5 minutes, and the retry run
    /// starts as soon as most of them have it, not after the hour.
    #[tokio::test]
    async fn a_check_that_finds_the_day_starts_the_retry_at_once() {
        let at = ist(2026, 12, 14, 16, 30);
        let (_tmp, r) = waiting_for_monday("probe-found", at, |_| {}).await;
        let b = &r.backfill;
        let p = b.progress();
        assert_eq!((p.phase, p.next_check, p.next_run, p.check_every_min), (Phase::WaitingForDay, Some(at + 5 * MINUTE), Some(at + HOUR), Some(5)));
        // Before the first check is due: nothing asked.
        let md = early();
        r.now.store(at + MINUTE, Ordering::Relaxed);
        assert_eq!(b.day_step(&*md, at + MINUTE).await, DayStep::Rest(at + 5 * MINUTE));
        assert!(md.calls().is_empty());
        // The first check: the busiest three lacking it, Monday alone; not in yet.
        r.now.store(at + 5 * MINUTE, Ordering::Relaxed);
        let before = b.requests_today(at + 5 * MINUTE);
        assert_eq!(b.day_step(&*md, at + 5 * MINUTE).await, DayStep::Rest(at + 10 * MINUTE));
        let calls = md.calls();
        assert_eq!(calls.iter().map(|c| c.0.as_str()).collect::<Vec<_>>(), vec!["S0_NS", "S1_NS", "S2_NS"]);
        assert!(calls.iter().all(|c| (c.1, c.2, c.3) == (Interval::M5, midnight(2026, 12, 14), midnight(2026, 12, 15))));
        assert_eq!(b.requests_today(at + 5 * MINUTE), before + 3, "checks count in the day's allowance");
        assert_eq!(b.progress().next_check, Some(at + 10 * MINUTE));
        // The second: Dhan has it now: the wait is over at once.
        r.now.store(at + 10 * MINUTE, Ordering::Relaxed);
        let full = Scripted::new(fake_until(DAY_NOT_IN_MIN, i64::MAX).0);
        assert_eq!(b.day_step(&*full, at + 10 * MINUTE).await, DayStep::Go);
        assert_eq!(full.calls().len(), 3);
        assert_eq!(b.day_step(&*full, at + 10 * MINUTE).await, DayStep::Go, "no wait left");
        assert_eq!(b.pass(&*full).await, Outcome::Done);
        assert!(!b.behind(at + 10 * MINUTE));
        assert_eq!(lock(&b.day_not_in).1, 1, "checks are not retry runs");
    }

    /// Checks that never find the day: the retry run still starts at the hour, after 11
    /// checks (12 at most), and the runs are still counted as before.
    #[tokio::test]
    async fn checks_that_never_find_the_day_leave_the_retry_at_the_hour() {
        let at = ist(2026, 12, 14, 16, 30);
        let (_tmp, r) = waiting_for_monday("probe-never", at, |_| {}).await;
        let b = &r.backfill;
        let md = early();
        let mut t = at + 5 * MINUTE;
        while t < at + HOUR {
            r.now.store(t, Ordering::Relaxed);
            let step = b.day_step(&*md, t).await;
            let next = if t + 5 * MINUTE < at + HOUR { t + 5 * MINUTE } else { at + HOUR };
            assert_eq!(step, DayStep::Rest(next), "at +{} min", (t - at) / MINUTE);
            t += 5 * MINUTE;
        }
        assert_eq!(md.calls().len(), 11 * 3);
        assert!(11 <= DAY_PROBES);
        r.now.store(at + HOUR, Ordering::Relaxed);
        assert_eq!(b.day_step(&*md, at + HOUR).await, DayStep::Go);
        assert_eq!(b.pass(&*early()).await, Outcome::DayNotIn, "the second retry run of three");
        assert_eq!(lock(&b.day_not_in).1, 2);
        assert_eq!(b.progress().next_check, Some(at + HOUR + 5 * MINUTE), "a fresh wait, checks anew");
    }

    #[tokio::test]
    async fn a_check_refused_for_the_token_waits_for_a_new_one() {
        let at = ist(2026, 12, 14, 16, 30);
        let (_tmp, r) = waiting_for_monday("probe-auth", at, |_| {}).await;
        let md = early();
        md.failing(vec![Some(BrokerError::Auth { expired: true })]);
        r.now.store(at + 5 * MINUTE, Ordering::Relaxed);
        assert_eq!(r.backfill.day_step(&*md, at + 5 * MINUTE).await, DayStep::Auth);
        assert_eq!(md.calls().len(), 1, "no more asked with a refused token");
        assert_eq!(r.backfill.progress().phase, Phase::WaitingForToken);
        assert!(lock(&r.backfill.day_wait).is_some(), "still waiting for the day once a token is in");
    }

    /// A spent allowance stops the checks too (they count in it); market hours with runs held
    /// check nothing, and with runs allowed a check goes at the market hours' pace.
    #[tokio::test]
    async fn checks_keep_to_the_allowance_and_the_market_hours() {
        // Tuesday 08:30, Monday not in: the hour's wait runs into the market's hours.
        let at = ist(2026, 12, 15, 8, 30);
        let (_tmp, r) = waiting_for_monday("probe-limits", at, |_| {}).await;
        let b = &r.backfill;
        let md = early();
        r.now.store(at + 35 * MINUTE, Ordering::Relaxed);
        assert!(!b.allowed(at + 35 * MINUTE));
        assert_eq!(b.day_step(&*md, at + 35 * MINUTE).await, DayStep::Go, "the run loop's market hours take over");
        assert!(md.calls().is_empty());
        assert!(lock(&b.day_wait).is_some());

        let (_tmp, r) = waiting_for_monday("probe-hours", at, |b| b.in_hours = true).await;
        let b = &r.backfill;
        r.now.store(at + 35 * MINUTE, Ordering::Relaxed);
        let started = std::time::Instant::now();
        assert_eq!(b.day_step(&*md, at + 35 * MINUTE).await, DayStep::Rest(at + 40 * MINUTE));
        assert!(started.elapsed() >= Duration::from_millis(3 * MARKET_HOURS_GAP_MS), "at the market hours' pace");
        assert_eq!(md.calls().len(), 3);

        let (_tmp, r) = waiting_for_monday("probe-budget", ist(2026, 12, 14, 16, 30), |b| b.per_day = 1_000).await;
        let b = &r.backfill;
        let t = ist(2026, 12, 14, 16, 35);
        r.now.store(t, Ordering::Relaxed);
        lock(&b.state).requests = (IstDate::of_ms(t).at_minute(0), 999);
        let md = early();
        assert_eq!(b.day_step(&*md, t).await, DayStep::Rest(t + 5 * MINUTE));
        assert_eq!(md.calls().len(), 1, "one request left today");
        assert_eq!(b.requests_today(t), 1_000);
        r.now.store(t + 5 * MINUTE, Ordering::Relaxed);
        assert_eq!(b.day_step(&*md, t + 5 * MINUTE).await, DayStep::Go, "spent: the run loop's daily limit takes over");
        assert_eq!(md.calls().len(), 1);
    }

    #[tokio::test]
    async fn a_refused_token_stops_the_run_at_once() {
        let tmp = temp("auth");
        let r = rig(&tmp.0, &["RELIANCE_NS", "TCS_NS"], ist(2026, 12, 14, 20, 0));
        let md = Scripted::new(fake());
        md.failing(vec![Some(BrokerError::Auth { expired: true })]);
        assert_eq!(r.backfill.pass(&*md).await, Outcome::Auth);
        assert_eq!(md.calls().len(), 1, "no request after the refusal");
        let p = r.backfill.progress();
        assert_eq!((p.phase, p.running), (Phase::WaitingForToken, false));
        assert!(r.backfill.cursor("RELIANCE_NS/5m").span.is_none(), "nothing recorded as fetched");
        assert_eq!(r.backfill.cursor("RELIANCE_NS/5m").errors, 0, "a token is no fault of the market's");
        assert!(r.backfill.behind(r.now.load(Ordering::Relaxed)));
        // A new token: on it goes, from the same window.
        assert_eq!(r.backfill.pass(&*md).await, Outcome::Done);
        assert_eq!(md.calls()[1].2, md.calls()[0].2);
    }

    #[tokio::test]
    async fn a_new_token_lifts_the_rests_and_runs_again_what_is_missing() {
        let tmp = temp("new-token");
        let r = rig(&tmp.0, &["RELIANCE_NS", "TCS_NS"], ist(2026, 12, 14, 20, 0));
        let md = Scripted::new(fake());
        md.failing(vec![None, Some(BrokerError::Upstream { status: 400, code: "DH-905".into(), msg: "bad".into() })]);
        assert_eq!(r.backfill.pass(&*md).await, Outcome::Done);
        let now = r.now.load(Ordering::Relaxed);
        assert_eq!(r.backfill.progress().resting, 1, "TCS rests: the history is not up to date");
        assert!(!r.backfill.behind(now));
        r.backfill.token_changed();
        assert_eq!(r.backfill.progress().resting, 0);
        assert!(r.backfill.behind(now), "run again at once");
        let before = md.calls().len();
        assert_eq!(r.backfill.pass(&*md).await, Outcome::Done);
        let again = &md.calls()[before..];
        assert!(again.iter().all(|c| c.0 == "TCS_NS") && !again.is_empty(), "only what is missing: {again:?}");
        assert!(r.backfill.cursor("TCS_NS/5m").last_error.is_none());
    }

    #[tokio::test]
    async fn the_broker_refusing_everything_stops_the_run_as_failing_and_rests_nobody() {
        let tmp = temp("failing");
        // Two in a row for the test (25 for the server).
        let r = rig_with(&tmp.0, &["RELIANCE_NS", "TCS_NS"], ist(2026, 12, 14, 20, 0), |b| b.fail_streak = 2);
        let b = &r.backfill;
        let md = Scripted::new(fake());
        let bad = || Some(BrokerError::Upstream { status: 400, code: "DH-910".into(), msg: "Something went wrong".into() });
        md.failing(vec![bad(), bad()]);
        assert_eq!(b.pass(&*md).await, Outcome::Failing);
        let p = b.progress();
        assert_eq!((p.phase, p.running, p.resting), (Phase::Failing, false, 0));
        assert!(p.last_error.unwrap().contains("DH-910"));
        let now = r.now.load(Ordering::Relaxed);
        assert!(b.behind(now), "the day is not covered");
        assert_eq!(serde_json::to_value(Phase::Failing).unwrap(), "failing");
        // Dhan answers again: the run goes on, both markets asked.
        assert_eq!(b.pass(&*md).await, Outcome::Done);
        assert!(!b.behind(now));
    }

    #[test]
    fn rests_a_refused_token_left_are_lifted_at_start() {
        let tmp = temp("migrate");
        let now = ist(2026, 12, 15, 18, 0);
        let mut st = State { covered_to: Some(midnight(2026, 12, 15)), ..Default::default() };
        let rested = |e: &str| Cursor { span: None, errors: 3, retry_at: Some(now + 7 * DAY), last_error: Some(e.into()), earliest: None };
        st.cursors.insert("A_NS/1d".into(), rested("broker error 400 DH-906: Invalid Token"));
        st.cursors.insert("B_NS/5m".into(), rested("broker error 400 DH-905: bad"));
        std::fs::create_dir_all(tmp.0.join("intraday")).unwrap();
        std::fs::write(tmp.0.join("intraday").join("backfill.json"), serde_json::to_vec(&st).unwrap()).unwrap();
        let r = rig(&tmp.0, &["A_NS", "B_NS"], now);
        assert_eq!(r.backfill.cursor("A_NS/1d").retry_at, None, "the token's refusal: asked again");
        assert!(r.backfill.cursor("B_NS/5m").retry_at.is_some(), "the market's own: still resting");
        assert!(r.backfill.behind(now), "the run that was refused runs again");
        assert!(token_refusal("broker refused the token") && !token_refusal("broker error 400 DH-906: Market is Closed!"));
    }

    #[test]
    fn a_new_plan_runs_again_at_once() {
        let tmp = temp("plan");
        let now = ist(2026, 12, 15, 18, 0);
        let r = rig(&tmp.0, &["A_NS"], now);
        r.backfill.set_plan();
        lock(&r.backfill.state).covered_to = Some(r.backfill.end_at(now));
        assert!(!r.backfill.behind(now));
        r.backfill.set_plan();
        assert!(!r.backfill.behind(now), "the same plan: nothing to run again");
        lock(&r.backfill.state).plan = Some("5m:365;daily:0".into());
        r.backfill.set_plan();
        assert!(r.backfill.behind(now), "a deeper history: run at once");
    }

    #[tokio::test]
    async fn rate_limits_are_waited_out_and_refusals_rest_the_market() {
        let tmp = temp("errors");
        let r = rig(&tmp.0, &["RELIANCE_NS", "TCS_NS"], ist(2026, 12, 14, 20, 0));
        let md = Scripted::new(fake());
        md.failing(vec![Some(BrokerError::RateLimited { retry_ms: 5 }), None, Some(BrokerError::Upstream { status: 400, code: "DH-905".into(), msg: "bad".into() })]);
        assert_eq!(r.backfill.pass(&*md).await, Outcome::Done);
        let calls = md.calls();
        // RELIANCE: limited, then asked again and fine; TCS: refused, left for this run.
        assert_eq!(calls.iter().filter(|c| c.0 == "TCS_NS").count(), 1);
        assert_eq!(calls.iter().filter(|c| c.0 == "RELIANCE_NS").count(), 6);
        let tcs = r.backfill.cursor("TCS_NS/5m");
        assert_eq!(tcs.errors, 1);
        assert!(tcs.retry_at.unwrap() > r.now.load(Ordering::Relaxed));
        assert!(tcs.last_error.unwrap().contains("DH-905"));
        assert_eq!(r.backfill.progress().errors, 1);
        // The next night, after its rest, TCS is asked again.
        r.now.store(ist(2026, 12, 15, 20, 0), Ordering::Relaxed);
        assert_eq!(r.backfill.pass(&*md).await, Outcome::Done);
        assert_eq!(md.calls().iter().filter(|c| c.0 == "TCS_NS").count(), 6);
    }

    #[test]
    fn runs_go_on_in_market_hours_when_allowed() {
        let tmp = temp("in-hours");
        let monday = |h, m| ist(2026, 12, 14, h, m);
        let mut r = rig(&tmp.0, &["RELIANCE_NS"], monday(10, 0));
        Arc::get_mut(&mut r.backfill).expect("fresh").in_hours = true;
        assert!(r.backfill.market_hours(monday(10, 0)));
        assert!(r.backfill.allowed(monday(10, 0)), "market hours, but runs may go on");
        assert!(!r.backfill.market_hours(monday(16, 0)));
    }

    #[tokio::test]
    async fn market_hours_hold_the_run_but_not_the_on_demand_queue() {
        let tmp = temp("gate");
        let monday = |h, m| ist(2026, 12, 14, h, m);
        let r = rig(&tmp.0, &["RELIANCE_NS"], monday(10, 0));
        let b = &r.backfill;
        assert!(b.allowed(monday(8, 59)));
        assert!(!b.allowed(monday(9, 0)));
        assert!(!b.allowed(monday(15, 34)));
        assert!(b.allowed(monday(15, 35)));
        assert!(b.allowed(ist(2026, 12, 12, 10, 0)), "a Saturday");
        assert!(b.allowed(ist(2026, 12, 25, 10, 0)), "Christmas");
        assert_eq!(b.next_run(monday(10, 0)), monday(15, 35), "behind: from the close");

        let md = Scripted::new(fake());
        r.attach(&md);
        assert_eq!(b.pass(&*md).await, Outcome::Stopped);
        assert!(md.calls().is_empty());
        assert_eq!(b.progress().phase, Phase::MarketHours);

        // On demand: at once, completed days only (to Friday's).
        assert!(b.request_1m("index:RELIANCE_NS"));
        assert_eq!(b.progress().queued, 1);
        assert_eq!(b.serve_queue(&*md).await, Outcome::Done);
        assert_eq!(md.calls().iter().map(|c| (c.1, c.2, c.3)).collect::<Vec<_>>(), vec![(Interval::M1, midnight(2026, 12, 12) - 90 * DAY, midnight(2026, 12, 12))]);
        assert_eq!(b.progress().queued, 0);

        // Up to date after a run: the next nightly time.
        r.now.store(monday(20, 0), Ordering::Relaxed);
        assert_eq!(b.pass(&*md).await, Outcome::Done);
        assert_eq!(b.next_run(monday(20, 0)), ist(2026, 12, 15, 16, 30));
        assert_eq!(b.next_run(ist(2026, 12, 24, 20, 0)), ist(2026, 12, 24, 20, 0), "behind again later");
    }

    #[tokio::test]
    async fn on_demand_minutes_are_queued_once_and_focus_joins_the_night() {
        let tmp = temp("focus");
        let r = rig(&tmp.0, &["TCS_NS"], ist(2026, 12, 14, 20, 0));
        let b = &r.backfill;
        let md = Scripted::new(fake());
        assert!(!b.request_1m("index:RELIANCE_NS"), "no broker yet");
        r.attach(&md);
        assert!(b.request_1m("index:RELIANCE_NS"));
        assert!(!b.request_1m("index:RELIANCE_NS"), "queued already");
        assert!(!b.request_1m("RELIANCE_NS"), "either spelling");
        assert!(!b.request_1m("binance:BTCUSDT"), "not kept here");
        assert!(!b.request_1m("index:NOPE_NS"), "the broker does not list it");
        assert_eq!(b.progress().queued, 1);
        assert_eq!(b.serve_queue(&*md).await, Outcome::Done);
        assert_eq!(md.calls().len(), 1);
        // Asked again when up to date: queued, but no request.
        assert!(b.request_1m("RELIANCE_NS"));
        assert_eq!(b.serve_queue(&*md).await, Outcome::Done);
        assert_eq!(md.calls().len(), 1);
        assert_eq!(r.intraday.read("RELIANCE_NS", Interval::M1, 0, i64::MAX).unwrap().len(), 64, "a bar a weekday of the 90 days, holidays included");

        // The focus set's 1m bars join the nightly run; RELIANCE's are in already.
        b.set_focus(&["index:RELIANCE_NS".into(), "RELIANCE_NS".into(), "index:TCS_NS".into()]);
        assert_eq!(*lock(&b.focus), vec!["RELIANCE_NS".to_string(), "TCS_NS".to_string()]);
        assert_eq!(b.pass(&*md).await, Outcome::Done);
        let calls = md.calls();
        assert_eq!(calls.iter().filter(|c| c.1 == Interval::M1).count(), 2, "TCS's minutes asked once (none served), RELIANCE's not again");
        assert!(calls.iter().any(|c| c.0 == "TCS_NS" && c.1 == Interval::M1));
    }

    #[test]
    fn the_universe_is_every_listed_stock_busiest_first_then_the_indices() {
        let by_ticker: std::collections::HashMap<String, String> =
            [("RELIANCE", "RELIANCE_NS"), ("PANACHE", "PANACHE_NS"), ("SHUKRAMED", "SHUKRAMED_NS"), ("M&M", "M_M_NS")].into_iter().map(|(t, s)| (t.to_string(), s.to_string())).collect();
        // Busiest first, as `tickers_by_turnover` gives them: the untraded SME stock last, a ticker no longer listed left out.
        let tickers = || ["RELIANCE", "M&M", "GONE", "PANACHE", "SHUKRAMED"].map(String::from).to_vec();
        let indices = || ["NIFTY_50_NSEI", "NIFTY_BANK_NSEI", "IT_SECTOR"].map(String::from).to_vec();
        assert_eq!(ranked_universe(tickers(), &by_ticker, indices(), 0), ["RELIANCE_NS", "M_M_NS", "PANACHE_NS", "SHUKRAMED_NS", "NIFTY_50_NSEI", "NIFTY_BANK_NSEI"]);
        assert_eq!(ranked_universe(tickers(), &by_ticker, indices(), 2), ["RELIANCE_NS", "M_M_NS", "NIFTY_50_NSEI", "NIFTY_BANK_NSEI"], "a cap keeps the busiest, and every index");
        assert_eq!(ranked_universe(tickers(), &by_ticker, indices(), 100).len(), 6);
        assert_eq!(DEFAULT_UNIVERSE, 0, "all of them unless capped");
        assert_eq!(parse_universe(""), Ok(0));
        assert_eq!(parse_universe("  "), Ok(0));
        assert_eq!(parse_universe("1_500"), Ok(1500));
        assert!(parse_universe("all").is_err());
    }

    #[tokio::test]
    async fn a_stock_listed_since_is_fetched_next_run_without_the_others_again() {
        let tmp = temp("listed");
        let r = rig(&tmp.0, &["RELIANCE_NS"], ist(2026, 12, 11, 20, 0));
        let md = Scripted::new(fake());
        assert_eq!(r.backfill.pass(&*md).await, Outcome::Done);
        let first = md.calls().len();
        assert_eq!(first, 5);

        // Monday: TCS is listed (the bhavcopy's universe has it now).
        r.universe.lock().unwrap().push("TCS_NS".into());
        r.now.store(ist(2026, 12, 14, 20, 0), Ordering::Relaxed);
        assert!(r.backfill.behind(r.now.load(Ordering::Relaxed)));
        assert_eq!(r.backfill.pass(&*md).await, Outcome::Done);
        let calls = &md.calls()[first..];
        let end = midnight(2026, 12, 15);
        let rel: Vec<_> = calls.iter().filter(|c| c.0 == "RELIANCE_NS").map(|c| (c.2, c.3)).collect();
        assert_eq!(rel, vec![(midnight(2026, 12, 12), end)], "RELIANCE topped up only");
        let tcs: Vec<_> = calls.iter().filter(|c| c.0 == "TCS_NS").map(|c| (c.2, c.3)).collect();
        assert_eq!(tcs.len(), 5, "TCS's year");
        assert_eq!((tcs[0], tcs[4].0), ((end - 90 * DAY, end), end - 365 * DAY));
        assert!(r.intraday.read("TCS_NS", Interval::M5, 0, i64::MAX).unwrap().len() > 250);
    }

    #[tokio::test]
    async fn on_demand_5m_is_queued_once_and_served_in_market_hours() {
        let tmp = temp("on-demand-5m");
        let monday = |h, m| ist(2026, 12, 14, h, m);
        let r = rig(&tmp.0, &[], monday(10, 0));
        let b = &r.backfill;
        let md = Scripted::new(fake());
        r.attach(&md);
        assert!(b.request_5m("RELIANCE_NS"));
        assert!(!b.request_5m("index:RELIANCE_NS"), "queued already");
        assert!(b.request_1m("RELIANCE_NS"), "its minutes are another job");
        assert!(!b.request_5m("index:NOPE_NS"), "the broker does not list it");
        assert!(!b.request_5m("binance:BTCUSDT"), "not kept here");
        assert_eq!(b.progress().queued, 2);
        assert!(!b.allowed(monday(10, 0)), "the run itself waits for the close");
        assert_eq!(b.serve_queue(&*md).await, Outcome::Done);
        let fri = midnight(2026, 12, 12);
        let fives: Vec<_> = md.calls().iter().filter(|c| c.1 == Interval::M5).map(|c| (c.2, c.3)).collect();
        assert_eq!(fives.len(), 5, "a year, five windows: {fives:?}");
        assert_eq!((fives[0], fives[4].0), ((fri - 90 * DAY, fri), fri - 365 * DAY));
        assert_eq!(md.calls().iter().filter(|c| c.1 == Interval::M1).count(), 1);
        assert_eq!(b.progress().queued, 0);
        assert!(b.cursor("RELIANCE_NS/5m").span == Some((fri - 365 * DAY, fri)));
    }

    #[test]
    fn the_on_demand_queue_is_capped() {
        let tmp = temp("cap");
        let r = rig(&tmp.0, &[], ist(2026, 12, 14, 10, 0));
        let many: Vec<Instrument> = (0..QUEUE_CAP + 5).map(|i| instrument(&format!("S{i}_NS"), &format!("NSE_EQ:{i}"))).collect();
        r.attach(&Scripted::new(FakeBroker::new().with_instruments(many)));
        for i in 0..QUEUE_CAP {
            assert!(r.backfill.request_5m(&format!("S{i}_NS")), "{i}");
        }
        assert!(!r.backfill.request_5m(&format!("S{QUEUE_CAP}_NS")), "full");
        assert!(!r.backfill.request_1m("S0_NS"), "full for minutes too");
        assert_eq!(r.backfill.progress().queued, QUEUE_CAP);
    }

    #[tokio::test]
    async fn a_chart_waits_for_its_bars_and_gets_them() {
        let tmp = temp("fill");
        let monday = |h, m| ist(2026, 12, 14, h, m);
        let r = rig(&tmp.0, &[], monday(11, 0));
        let md = Scripted::new(fake());
        r.attach(&md);
        tokio::spawn(r.backfill.clone().run());
        let wait = Duration::from_secs(5);
        let daily = intraday::Daily::default();

        // 15m: the year of 5m bars, fetched while the chart waits, in market hours.
        assert_eq!(r.backfill.fill("RELIANCE_NS", "15m", None, None, wait).await, Fill::Fetched);
        assert_eq!(md.calls().iter().filter(|c| c.1 == Interval::M5).count(), 5);
        let bars = r.intraday.bars("RELIANCE_NS", intraday::timeframe("15m").unwrap(), None, None, 500, &daily);
        assert!(bars.len() > 250, "{}", bars.len());
        // Today's minutes too, the market not streamed: once, ahead of the year.
        let today: Vec<_> = md.calls().into_iter().filter(|c| c.1 == Interval::M1).collect();
        assert_eq!(today.len(), 1);
        assert_eq!((today[0].2, today[0].3), (midnight(2026, 12, 14), monday(10, 59)), "today so far, whole minutes");
        assert_eq!(md.calls()[0].1, Interval::M1, "first");
        // Asked again, or for an hour's bars: kept, nothing asked.
        assert_eq!(r.backfill.fill("RELIANCE_NS", "1h", None, None, wait).await, Fill::Kept);
        assert_eq!(r.backfill.fill("RELIANCE_NS", "5m", Some(midnight(2025, 1, 1)), None, wait).await, Fill::Kept, "older than the depth");
        assert_eq!(md.calls().len(), 6);
        // 1m: the minutes' queue, the same way.
        assert_eq!(r.backfill.fill("RELIANCE_NS", "1m", None, None, wait).await, Fill::Fetched);
        assert_eq!(md.calls().iter().filter(|c| c.1 == Interval::M1).count(), 2);
        assert!(!r.intraday.bars("RELIANCE_NS", intraday::timeframe("1m").unwrap(), None, None, 500, &daily).is_empty());
        // Not an NSE market, a daily length, a market the broker does not list.
        assert_eq!(r.backfill.fill("BTCUSDT", "5m", None, None, wait).await, Fill::Kept);
        assert_eq!(r.backfill.fill("TCS_NS", "1d", None, None, wait).await, Fill::Kept);
        assert_eq!(r.backfill.fill("NOPE_NS", "5m", None, None, wait).await, Fill::Refused);
    }

    #[tokio::test]
    async fn a_chart_waits_no_longer_than_it_may() {
        let tmp = temp("fill-timeout");
        let r = rig(&tmp.0, &[], ist(2026, 12, 14, 11, 0));
        let md = Scripted::new(fake());
        r.attach(&md);
        // No run serving the queue: the wait runs out, the market stays queued.
        let started = Instant::now();
        assert_eq!(r.backfill.fill("TCS_NS", "5m", None, None, Duration::from_millis(100)).await, Fill::TimedOut);
        assert!(started.elapsed() < Duration::from_secs(2));
        assert_eq!(r.backfill.progress().queued, 1);
        // The next request waits on the same job, not a second one.
        assert_eq!(r.backfill.fill("TCS_NS", "15m", None, None, Duration::from_millis(10)).await, Fill::TimedOut);
        assert_eq!(r.backfill.progress().queued, 1);
        // Once served, the chart's re-poll is answered from the store at once.
        assert_eq!(r.backfill.serve_queue(&*md).await, Outcome::Done);
        assert_eq!(r.backfill.fill("TCS_NS", "5m", None, None, Duration::from_millis(10)).await, Fill::Kept);
        // A range older than the first window fetched, within the year: asked again.
        let fri = midnight(2026, 12, 12);
        assert_eq!(r.backfill.cursor("TCS_NS/5m").span, Some((fri - 365 * DAY, fri)));
        lock(&r.backfill.state).cursors.get_mut("TCS_NS/5m").unwrap().span = Some((fri - 90 * DAY, fri));
        assert_eq!(r.backfill.fill("TCS_NS", "5m", None, Some(fri - 100 * DAY), Duration::from_millis(10)).await, Fill::TimedOut);
        assert_eq!(r.backfill.fill("TCS_NS", "5m", None, Some(fri - 10 * DAY), Duration::from_millis(10)).await, Fill::TimedOut, "still queued: waits on it");
    }

    mod today {
        use super::*;
        use crate::live::tests::{tick, Lists};
        use crate::intraday::LiveBars;
        use crate::live::LiveHub;
        use tradoor_brokers::FeedEvent;

        /// Monday's 1m bar at `h:m`, `v` shares.
        fn minute(h: u32, m: u32, v: f64) -> Candle {
            Candle { open_time: ist(2026, 12, 14, h, m), open: 10.0, high: 11.0, low: 9.0, close: 10.5, volume: v, ..Default::default() }
        }

        /// REST's Monday: 09:15 to 11:59, 100 a minute.
        fn monday() -> Vec<Candle> {
            (9 * 60 + 15..12 * 60).map(|m| minute(m / 60, m % 60, 100.0)).collect()
        }

        fn broker() -> Arc<Scripted> {
            let (rel, tcs, infy, sbin) = (instrument("RELIANCE_NS", "NSE_EQ:2885"), instrument("TCS_NS", "NSE_EQ:11536"), instrument("INFY_NS", "NSE_EQ:1594"), instrument("SBIN_NS", "NSE_EQ:3045"));
            let five = vec![Candle { volume: 9_999.0, ..minute(9, 15, 0.0) }];
            Scripted::new(
                FakeBroker::new()
                    .with_instruments(vec![rel.clone(), tcs.clone(), infy.clone(), sbin.clone()])
                    .with_history(rel.id.clone(), Interval::M1, monday())
                    .with_history(rel.id.clone(), Interval::M5, five)
                    .with_history(tcs.id.clone(), Interval::M1, monday())
                    .with_history(infy.id.clone(), Interval::M1, monday())
                    .with_history(sbin.id.clone(), Interval::M1, monday()),
            )
        }

        /// The backfill and a LiveHub on one clock and store, the broker attached.
        fn live(dir: &Path, now: i64) -> (Rig, Arc<Scripted>, Arc<LiveHub>) {
            let r = rig(dir, &[], now);
            let md = broker();
            r.attach(&md);
            let c = r.now.clone();
            let brokers = crate::brokers::Brokers::with_adapter(Arc::new(FakeBroker::new()));
            let hub = LiveHub::new(md.clone(), brokers, r.intraday.clone(), Arc::new(Lists::default()), 10, Arc::new(move || c.load(Ordering::SeqCst)));
            (r, md, hub)
        }

        fn feed(hub: &LiveHub, market: &str, ms: i64, cum: u64) {
            hub.on_event(FeedEvent::Tick(tick(market, ms, 10.6, cum)));
        }

        fn today_calls(md: &Scripted) -> Vec<String> {
            md.calls().into_iter().filter(|c| c.1 == Interval::M1).map(|c| c.0).collect()
        }

        #[tokio::test]
        async fn a_start_at_0940_is_filled_from_0915_and_live_from_0940() {
            let tmp = temp("today-0940");
            let at = |h, m, s: i64| ist(2026, 12, 14, h, m) + s * 1000;
            let (r, md, hub) = live(&tmp.0, at(9, 40, 10));
            // The feed's count holds the pre-open (700) and 09:15–09:39 (2,500).
            feed(&hub, "index:RELIANCE_NS", at(9, 40, 10), 3_230);
            feed(&hub, "index:RELIANCE_NS", at(9, 40, 50), 3_300);
            r.now.store(at(9, 41, 5), Ordering::SeqCst);
            feed(&hub, "index:RELIANCE_NS", at(9, 41, 5), 3_340);
            assert_eq!(hub.watched_since("index:RELIANCE_NS"), Some(at(9, 40, 10)));

            // A hole up to 09:40: wanted from when 09:40 is whole.
            r.now.store(at(9, 41, 10), Ordering::SeqCst);
            let wants = hub.today_wants(&[], &[], &[], &["index:RELIANCE_NS".into()]);
            assert_eq!(wants, vec![TodayWant { market: "index:RELIANCE_NS".into(), tier: Tier::Universe, hole_to: at(9, 40, 10) }]);
            r.backfill.want_today(&wants);
            assert_eq!(r.backfill.progress().today_queued, 1);
            assert_eq!(r.backfill.serve_today_due(&*md).await, Outcome::Done);
            assert!(md.calls().is_empty(), "not before 09:41:15");
            r.now.store(at(9, 41, 20), Ordering::SeqCst);
            assert_eq!(r.backfill.serve_today_due(&*md).await, Outcome::Done);
            let calls = md.calls();
            assert_eq!(calls.iter().map(|c| (c.1, c.2, c.3)).collect::<Vec<_>>(), [(Interval::M1, midnight(2026, 12, 14), at(9, 41, 0))], "one request: today to the last whole minute");

            // The day from 09:15: REST's to 09:39, the feed's from 09:40 (its prices, REST's volume for the lump).
            let bars = hub.today("RELIANCE_NS");
            assert_eq!(bars.len(), 27);
            assert_eq!(bars[0].open_time, at(9, 15, 0));
            assert_eq!((bars[25].open_time, bars[25].high, bars[25].volume), (at(9, 40, 0), 10.6, 100.0));
            assert_eq!(bars[26].volume, 40.0, "09:41, forming");
            assert_eq!(hub.snapshot("index:RELIANCE_NS").unwrap().pre_open, Some(700), "the pre-open, as estimated");
            let daily = intraday::Daily::default();
            let fives = r.intraday.bars("RELIANCE_NS", ChartTimeframe::M5, None, None, 50, &daily);
            assert_eq!(fives.first().map(|c| (c.open_time, c.volume)), Some((at(9, 15, 0), 500.0)), "a 5m chart from 09:15");
            assert_eq!(r.intraday.read("RELIANCE_NS", Interval::M1, 0, i64::MAX).unwrap().len(), 26, "kept: 09:15–09:40");
            // Settled: not wanted again.
            r.backfill.want_today(&hub.today_wants(&[], &[], &[], &["index:RELIANCE_NS".into()]));
            assert_eq!(r.backfill.progress().today_queued, 0);

            // RVol counts the filled minutes, each once.
            let rvol = crate::rvol::Rvol::new(Some(hub.clone()), r.intraday.clone(), NseClock::new(), &tmp.0, { let c = r.now.clone(); Arc::new(move || c.load(Ordering::SeqCst)) });
            let mon = IstDate::of_ms(at(9, 0, 0));
            for d in NseClock::new().trading_days_back(mon, 40) {
                let day: Vec<Candle> = (0..75).map(|i| Candle { open_time: d.at_minute(9 * 60 + 15 + 5 * i), open: 1.0, high: 1.0, low: 1.0, close: 1.0, volume: 500.0, ..Default::default() }).collect();
                r.intraday.write("RELIANCE_NS", Interval::M5, &day).unwrap();
            }
            let row = rvol.readings(&["index:RELIANCE_NS".to_string()])["rows"]["index:RELIANCE_NS"].clone();
            assert_eq!(row["cumVol"], 2_640.0, "09:15–09:39's 2,500, 09:40's 100, 09:41's 40");
            r.intraday.set_rest_0915_includes_preopen(true);
            let row = rvol.readings(&["index:RELIANCE_NS".to_string()])["rows"]["index:RELIANCE_NS"].clone();
            assert_eq!(row["cumVol"], 3_340.0, "with the pre-open: the feed's count, nothing twice");

            // The night's run replaces the day with REST's whole day.
            r.now.store(ist(2026, 12, 14, 16, 30), Ordering::SeqCst);
            r.backfill.want_today(&[TodayWant { market: "index:TCS_NS".into(), tier: Tier::Held, hole_to: at(10, 0, 0) }]);
            assert_eq!(r.backfill.progress().today_queued, 0, "today is the night's run's now");
            *lock(&r.universe) = vec!["RELIANCE_NS".into()];
            assert_eq!(r.backfill.pass(&*md).await, Outcome::Done);
            let kept = r.intraday.read("RELIANCE_NS", Interval::M5, midnight(2026, 12, 14), midnight(2026, 12, 15)).unwrap();
            assert_eq!(kept.iter().find(|c| c.open_time == at(9, 15, 0)).map(|c| c.volume), Some(9_999.0));
        }

        #[tokio::test]
        async fn a_break_mid_session_is_filled_and_counted_once() {
            let tmp = temp("today-gap");
            let at = |h, m, s: i64| ist(2026, 12, 14, h, m) + s * 1000;
            let (r, md, hub) = live(&tmp.0, at(9, 8, 0));
            hub.on_event(FeedEvent::Status(tradoor_brokers::FeedStatus::Live { subscribed: 1 }));
            feed(&hub, "index:RELIANCE_NS", at(9, 8, 0), 500);
            for m in 15..21 {
                r.now.store(at(9, m, 5), Ordering::SeqCst);
                feed(&hub, "index:RELIANCE_NS", at(9, m, 5), 500 + 100 * u64::from(m - 14));
            }
            assert!(hub.today_wants(&[], &[], &[], &["index:RELIANCE_NS".into()]).is_empty(), "watched from the pre-open: no hole");
            // The feed drops at 09:21 and is back at 10:00 (a laptop asleep would do the same through `beat`).
            r.now.store(at(9, 21, 0), Ordering::SeqCst);
            hub.on_event(FeedEvent::Status(tradoor_brokers::FeedStatus::Down { reason: "lid".into(), retry_in_ms: 1_000 }));
            r.now.store(at(10, 0, 0), Ordering::SeqCst);
            hub.on_event(FeedEvent::Status(tradoor_brokers::FeedStatus::Live { subscribed: 1 }));
            feed(&hub, "index:RELIANCE_NS", at(10, 0, 5), 1_100 + 39 * 100 + 30);
            assert_eq!(hub.today("RELIANCE_NS").last().unwrap().volume, 3_930.0, "the break's volume in the first bar after it");
            r.now.store(at(10, 1, 20), Ordering::SeqCst);
            r.backfill.want_today(&hub.today_wants(&["index:RELIANCE_NS".into()], &[], &[], &["index:RELIANCE_NS".into()]));
            assert_eq!(r.backfill.serve_today_due(&*md).await, Outcome::Done);
            assert_eq!(today_calls(&md).len(), 1);
            let bars = hub.today("RELIANCE_NS");
            assert_eq!(bars.len(), 46, "09:15 to 10:00");
            assert_eq!(bars.last().unwrap().volume, 30.0, "10:00 gave the break back");
            assert_eq!(bars.iter().map(|c| c.volume).sum::<f64>(), (1_100 + 39 * 100 + 30 - 500) as f64, "the feed's count, the pre-open out, nothing twice");
            assert_eq!(hub.snapshot("index:RELIANCE_NS").unwrap().pre_open, Some(500), "seen, not estimated");
            // A short drop is no hole.
            r.now.store(at(10, 5, 0), Ordering::SeqCst);
            hub.on_event(FeedEvent::Status(tradoor_brokers::FeedStatus::Down { reason: "blip".into(), retry_in_ms: 1_000 }));
            r.now.store(at(10, 5, 10), Ordering::SeqCst);
            hub.on_event(FeedEvent::Status(tradoor_brokers::FeedStatus::Live { subscribed: 1 }));
            assert_eq!(hub.watched_since("index:RELIANCE_NS"), Some(at(10, 0, 0)));
            // The clock jumping (asleep) is one.
            hub.beat(at(10, 5, 10));
            hub.beat(at(10, 30, 0));
            assert_eq!(hub.watched_since("index:RELIANCE_NS"), Some(at(10, 30, 0)));
        }

        #[tokio::test]
        async fn holes_are_filled_charts_first_then_positions_lists_and_the_rest() {
            let tmp = temp("today-order");
            let at = |h, m, s: i64| ist(2026, 12, 14, h, m) + s * 1000;
            let (r, md, hub) = live(&tmp.0, at(10, 0, 0));
            for m in ["index:SBIN_NS", "index:INFY_NS", "index:TCS_NS", "index:RELIANCE_NS"] {
                feed(&hub, m, at(10, 0, 0), 5_000);
            }
            r.now.store(at(10, 2, 0), Ordering::SeqCst);
            let planned: Vec<String> = ["index:SBIN_NS", "index:INFY_NS", "index:TCS_NS", "index:RELIANCE_NS"].map(String::from).to_vec();
            let wants = hub.today_wants(&["index:TCS_NS".into()], &["index:INFY_NS".into()], &["index:RELIANCE_NS".into()], &planned);
            assert_eq!(wants.iter().map(|w| (w.market.as_str(), w.tier)).collect::<Vec<_>>(), [("index:RELIANCE_NS", Tier::Chart), ("index:TCS_NS", Tier::Held), ("index:INFY_NS", Tier::Watch), ("index:SBIN_NS", Tier::Universe)]);
            // Given in any order, served by tier.
            let mut shuffled = wants.clone();
            shuffled.reverse();
            r.backfill.want_today(&shuffled);
            assert_eq!(r.backfill.progress().today_queued, 4);
            // The on-demand queue takes only the chart's.
            assert_eq!(r.backfill.serve_queue(&*md).await, Outcome::Done);
            assert_eq!(today_calls(&md), ["RELIANCE_NS"]);
            for _ in 0..3 {
                assert_eq!(r.backfill.serve_today_due(&*md).await, Outcome::Done);
            }
            assert_eq!(today_calls(&md), ["RELIANCE_NS", "TCS_NS", "INFY_NS", "SBIN_NS"]);
            assert_eq!(r.backfill.progress().today_queued, 0);
            // A refusal rests the market; a refused token leaves it queued.
            r.now.store(at(10, 30, 0), Ordering::SeqCst);
            hub.beat(at(10, 29, 0));
            hub.beat(at(10, 30, 0));
            r.now.store(at(10, 31, 20), Ordering::SeqCst);
            md.failing(vec![Some(BrokerError::Auth { expired: true }), Some(BrokerError::Upstream { status: 400, code: "DH-905".into(), msg: "bad".into() })]);
            r.backfill.want_today(&hub.today_wants(&[], &[], &[], &["index:TCS_NS".into()]));
            assert_eq!(r.backfill.serve_today_due(&*md).await, Outcome::Auth);
            assert_eq!(r.backfill.progress().today_queued, 1);
            assert_eq!(r.backfill.serve_today_due(&*md).await, Outcome::Done);
            assert_eq!(r.backfill.progress().today_queued, 0);
            r.backfill.want_today(&hub.today_wants(&[], &[], &[], &["index:TCS_NS".into()]));
            assert_eq!(r.backfill.progress().today_queued, 0, "resting");
        }

        #[tokio::test]
        async fn a_chart_waits_for_todays_hole() {
            let tmp = temp("today-wait");
            let at = |h, m, s: i64| ist(2026, 12, 14, h, m) + s * 1000;
            let (r, md, hub) = live(&tmp.0, at(11, 0, 30));
            // The year is in already: only today is wanted.
            let fri = midnight(2026, 12, 12);
            lock(&r.backfill.state).cursors.insert("RELIANCE_NS/5m".into(), Cursor { span: Some((fri - 365 * DAY, fri)), ..Cursor::default() });
            tokio::spawn(r.backfill.clone().run());
            // Not streamed: today so far, fetched while the chart waits.
            let wait = Duration::from_secs(5);
            assert_eq!(r.backfill.fill("index:RELIANCE_NS", "5m", None, None, wait).await, Fill::Fetched);
            assert_eq!(today_calls(&md), ["RELIANCE_NS"]);
            let daily = intraday::Daily::default();
            let fives = r.intraday.bars("RELIANCE_NS", ChartTimeframe::M5, Some(midnight(2026, 12, 14)), None, 100, &daily);
            assert_eq!((fives.len(), fives[0].open_time), (21, at(9, 15, 0)), "09:15 to 10:55");
            // Asked again at once: kept.
            assert_eq!(r.backfill.fill("index:RELIANCE_NS", "5m", None, None, wait).await, Fill::Kept);
            // Streamed from 11:01 (seeded from what was kept): the first tick's minute is fetched once whole.
            r.now.store(at(11, 1, 0), Ordering::SeqCst);
            hub.plan_once().await;
            feed(&hub, "index:RELIANCE_NS", at(11, 1, 5), 1_000_000);
            assert!(hub.watched_since("index:RELIANCE_NS").is_some());
            assert_eq!(r.backfill.fill("index:RELIANCE_NS", "1h", None, None, Duration::from_millis(10)).await, Fill::Kept, "11:01 not whole yet");
            r.now.store(at(11, 2, 20), Ordering::SeqCst);
            assert_eq!(r.backfill.fill("index:RELIANCE_NS", "1h", None, None, wait).await, Fill::Fetched);
            assert_eq!(today_calls(&md).len(), 2);
            let bars = hub.today("RELIANCE_NS");
            assert_eq!((bars.len(), bars.last().unwrap().open_time, bars.last().unwrap().volume), (107, at(11, 1, 0), 100.0));
            // Not an NSE market, or a market the broker does not list: nothing.
            assert!(!r.backfill.request_today("binance:BTCUSDT"));
            assert!(!r.backfill.request_today("index:NOPE_NS"));
        }
    }

    /// The whole history: Dhan's caps (no depth limit, daily bars too).
    mod deep {
        use super::*;
        use std::sync::atomic::AtomicUsize;
        use tradoor_brokers::HistorySpec;

        /// A bar at 09:15 IST of every weekday from `first` to 2026-12-31.
        fn days_from(first: IstDate) -> Vec<Candle> {
            let last = IstDate::from_ymd(2026, 12, 31).unwrap();
            (first.0..=last.0).map(IstDate).filter(|d| !d.is_weekend()).map(|d| Candle { open_time: d.at_minute(9 * 60 + 15), open: 1.0, high: 2.0, low: 0.5, close: 1.5, volume: 10.0, ..Default::default() }).collect()
        }

        /// Daily bars (UTC midnights) of every weekday from 2015 to 2018-03-01.
        fn old_days() -> Vec<Candle> {
            let (first, last) = (IstDate::from_ymd(2015, 1, 1).unwrap(), IstDate::from_ymd(2018, 3, 1).unwrap());
            (first.0..=last.0).map(IstDate).filter(|d| !d.is_weekend()).map(|d| Candle { open_time: d.0 * DAY, open: 10.0, high: 11.0, low: 9.0, close: 10.0, volume: 100.0, ..Default::default() }).collect()
        }

        fn broker() -> Arc<Scripted> {
            let rel = instrument("RELIANCE_NS", "NSE_EQ:2885");
            let new = instrument("NEW_NS", "NSE_EQ:1");
            let mut caps = FakeBroker::new().caps().clone();
            caps.history = Some(HistorySpec { intervals: vec![Interval::M1, Interval::M5, Interval::D1], max_days_per_request: 90, depth_days: 0, per_sec: 100.0 });
            Scripted::new(
                FakeBroker::new()
                    .with_caps(caps)
                    .with_instruments(vec![rel.clone(), new.clone()])
                    // RELIANCE's 5m bars begin 2024-03-04 (Dhan's 3 April 2017, nearer), its days in 2015.
                    .with_history(rel.id.clone(), Interval::M5, days_from(IstDate::from_ymd(2024, 3, 4).unwrap()))
                    .with_history(rel.id.clone(), Interval::D1, old_days())
                    // NEW listed on 2 June 2025.
                    .with_history(new.id.clone(), Interval::M5, days_from(IstDate::from_ymd(2025, 6, 2).unwrap()))
                    .with_history(new.id.clone(), Interval::D1, Vec::new()),
            )
        }

        fn bhav_first() -> i64 {
            IstDate::from_ymd(2018, 1, 1).unwrap().0
        }

        /// A rig keeping all the 5m bars the broker has and its days before the bhavcopy's.
        fn deep_rig(dir: &Path, now: i64, audits: &Arc<AtomicUsize>) -> Rig {
            let mut r = rig(dir, &["RELIANCE_NS", "NEW_NS"], now);
            let me = Arc::get_mut(&mut r.backfill).unwrap();
            me.depth_5m = 0;
            let a = audits.clone();
            me.daily = Some(DailyStage {
                store: crate::dhan_daily::DhanDaily::open(dir),
                bhav_first: bhav_first(),
                first_day: Arc::new(|s: &str| match s {
                    "RELIANCE_NS" => Some(bhav_first() * DAY),
                    "NEW_NS" => Some(IstDate::from_ymd(2025, 6, 2).unwrap().0 * DAY),
                    _ => None,
                }),
                audit: Arc::new(move || {
                    a.fetch_add(1, Ordering::Relaxed);
                }),
            });
            r
        }

        fn of(calls: &[(String, Interval, i64, i64)], symbol: &str, base: Interval) -> Vec<(i64, i64)> {
            calls.iter().filter(|c| c.0 == symbol && c.1 == base).map(|c| (c.2, c.3)).collect()
        }

        #[tokio::test]
        async fn days_first_then_every_market_s_newest_window_then_back_to_each_one_s_first() {
            let tmp = temp("deep");
            let audits = Arc::new(AtomicUsize::new(0));
            let r = deep_rig(&tmp.0, ist(2026, 12, 14, 20, 0), &audits);
            let md = broker();
            assert_eq!(r.backfill.pass(&*md).await, Outcome::Done);
            let calls = md.calls();
            let end = midnight(2026, 12, 15);

            // The days before the bhavcopy's first: RELIANCE's alone (NEW listed since), first of all.
            assert_eq!((calls[0].0.as_str(), calls[0].1), ("RELIANCE_NS", Interval::D1));
            assert_eq!((calls[0].2, calls[0].3), crate::dhan_daily::window(bhav_first()));
            assert!(of(&calls, "NEW_NS", Interval::D1).is_empty());
            // Then every market's newest window before anyone's older ones.
            assert_eq!(&calls[1..3].iter().map(|c| (c.0.as_str(), c.1, c.3)).collect::<Vec<_>>(), &[("RELIANCE_NS", Interval::M5, end), ("NEW_NS", Interval::M5, end)]);

            // RELIANCE walks back until a window's bars start late: twelve windows, none before.
            let rel = of(&calls, "RELIANCE_NS", Interval::M5);
            assert_eq!(rel.len(), 12, "{rel:?}");
            assert!(rel.windows(2).all(|w| w[1].1 == w[0].0));
            assert_eq!(rel.last().unwrap().0, end - 12 * 90 * DAY);
            assert_eq!(r.backfill.cursor("RELIANCE_NS/5m").earliest, Some(end - 12 * 90 * DAY), "remembered: never asked again");
            // NEW stops a week before its listing, with no request to find it.
            let new = of(&calls, "NEW_NS", Interval::M5);
            assert_eq!(new.len(), 7);
            assert_eq!(new.last().unwrap().0, IstDate::from_ymd(2025, 5, 26).unwrap().at_minute(0));
            assert_eq!(r.backfill.cursor("NEW_NS/5m").earliest, None);

            let kept = r.intraday.read("RELIANCE_NS", Interval::M5, 0, i64::MAX).unwrap();
            assert_eq!(kept.first().unwrap().open_time, ist(2024, 3, 4, 9, 15), "all of it");
            let days = r.backfill.daily.as_ref().unwrap().store.read("RELIANCE_NS");
            assert_eq!(days.first().unwrap().open_time, IstDate::from_ymd(2015, 1, 1).unwrap().0 * DAY);
            assert!(days.last().unwrap().open_time < (bhav_first() + crate::dhan_daily::OVERLAP_DAYS) * DAY);
            assert_eq!(audits.load(Ordering::Relaxed), 1, "the joins checked once the days are in");

            let p = r.backfill.progress();
            assert_eq!((p.done, p.total, p.errors), (calls.len(), calls.len(), 0), "the total came down to what was asked");
            assert_eq!(p.requests_today, calls.len());

            // The next night: one top-up a market, nothing older, no days again.
            r.now.store(ist(2026, 12, 15, 20, 0), Ordering::Relaxed);
            assert!(r.backfill.behind(r.now.load(Ordering::Relaxed)));
            assert_eq!(r.backfill.pass(&*md).await, Outcome::Done);
            let more = md.calls()[calls.len()..].to_vec();
            assert_eq!(more.iter().map(|c| (c.0.as_str(), c.1, c.2, c.3)).collect::<Vec<_>>(), vec![("RELIANCE_NS", Interval::M5, end, end + DAY), ("NEW_NS", Interval::M5, end, end + DAY)]);
            assert_eq!(audits.load(Ordering::Relaxed), 1, "no days fetched: no check");
        }

        #[tokio::test]
        async fn the_day_s_allowance_stops_a_run_and_the_next_day_goes_on_where_it_was() {
            let tmp = temp("allowance");
            let audits = Arc::new(AtomicUsize::new(0));
            let now = ist(2026, 12, 14, 20, 0);
            {
                let mut r = deep_rig(&tmp.0, now, &audits);
                Arc::get_mut(&mut r.backfill).unwrap().per_day = 5;
                let md = broker();
                assert_eq!(r.backfill.pass(&*md).await, Outcome::Stopped);
                assert_eq!(md.calls().len(), 5);
                let p = r.backfill.progress();
                assert_eq!((p.phase, p.requests_today, p.running), (Phase::DailyLimit, 5, false));
                assert_eq!(p.next_run, Some(midnight(2026, 12, 15)), "on from IST midnight");
                assert!(r.backfill.behind(now) && !r.backfill.allowance_left(now));
            }
            // A restart, the next day (a Tuesday evening): the count and the cursors come from the file.
            let mut r = deep_rig(&tmp.0, ist(2026, 12, 14, 23, 0), &audits);
            Arc::get_mut(&mut r.backfill).unwrap().per_day = 5;
            assert!(!r.backfill.allowance_left(ist(2026, 12, 14, 23, 0)), "still spent that day");
            assert!(r.backfill.allowance_left(ist(2026, 12, 15, 0, 1)), "spent no more at IST midnight");
            r.now.store(ist(2026, 12, 15, 0, 1), Ordering::Relaxed);
            let md = broker();
            assert_eq!(r.backfill.pass(&*md).await, Outcome::Stopped);
            let calls = md.calls();
            assert_eq!(calls.len(), 5);
            assert!(calls.iter().all(|c| c.1 == Interval::M5), "the days are in already: {calls:?}");
            // On from where it stopped: RELIANCE's and NEW's third windows, none asked twice.
            let end = midnight(2026, 12, 15);
            assert_eq!((calls[0].0.as_str(), calls[0].2, calls[0].3), ("RELIANCE_NS", end - 3 * 90 * DAY, end - 2 * 90 * DAY));
        }

        #[test]
        fn a_walk_back_that_finds_nothing_or_a_late_start_is_the_market_s_first() {
            let tmp = temp("earliest-rule");
            let r = rig(&tmp.0, &["RELIANCE_NS"], ist(2026, 12, 14, 20, 0));
            let job = Job { key: "RELIANCE_NS/5m".into(), symbol: "RELIANCE_NS".into(), base: Interval::M5, depth_days: 0, instrument: instrument("RELIANCE_NS", "NSE_EQ:2885"), listed: None };
            let end = midnight(2026, 12, 15);
            let (y, m, d) = HISTORY_FLOOR;
            assert_eq!(r.backfill.target(&job, end), IstDate::from_ymd(y, m, d).unwrap().at_minute(0), "all: down to the floor");
            r.backfill.record_ok(&job.key, end - 90 * DAY, end);
            r.backfill.record_earliest(&job.key, end - 90 * DAY);
            assert_eq!(r.backfill.target(&job, end), end - 90 * DAY);
            assert_eq!(r.backfill.window_of(&job, end, 90 * DAY), None, "not asked again");
            assert_eq!(r.backfill.window_of(&job, end + DAY, 90 * DAY), Some((end, end + DAY)), "topped up still");
            let year = Job { depth_days: 365, key: "TCS_NS/5m".into(), ..job };
            assert_eq!(r.backfill.target(&year, end), end - 365 * DAY);
        }
    }

    /// The cursors never vanish without a word, and when they do the bars on disk say what is in.
    mod cursors_kept {
        use super::*;

        fn spans(r: &Rig) -> BTreeMap<String, Option<(i64, i64)>> {
            lock(&r.backfill.state).cursors.iter().map(|(k, c)| (k.clone(), c.span)).collect()
        }

        fn file(tmp: &Temp, name: &str) -> PathBuf {
            tmp.0.join("intraday").join(name)
        }

        #[test]
        fn an_older_servers_file_still_loads() {
            let tmp = temp("old-format");
            std::fs::create_dir_all(tmp.0.join("intraday")).unwrap();
            // WP11's file (14 December): no requests, plan or earliest; and a field no longer read.
            let old = r#"{"lastRun":1765720800000,"coveredTo":1765737000000,"cursors":{"RELIANCE_NS/5m":{"span":[1734546600000,1765737000000]},"TCS_NS/5m":{"span":[1734546600000,1765650600000],"errors":2,"retryAt":1765740000000,"lastError":"broker error 500"}},"retired":true}"#;
            std::fs::write(file(&tmp, "backfill.json"), old).unwrap();
            let r = rig(&tmp.0, &["RELIANCE_NS"], ist(2026, 12, 14, 20, 0));
            assert_eq!(r.backfill.cursor("RELIANCE_NS/5m").span, Some((1_734_546_600_000, 1_765_737_000_000)));
            assert_eq!(r.backfill.cursor("TCS_NS/5m").errors, 2);
            assert!(!file(&tmp, "backfill.json.unreadable").exists());
        }

        #[test]
        fn kept_days_make_a_span_short_of_its_last_days_and_holes() {
            let clock = NseClock::new();
            let day = |y, m, d| IstDate::from_ymd(y, m, d).unwrap().0;
            let sessions = |a: i64, b: i64| (a..=b).filter(|&d| clock.is_trading_day(IstDate(d))).collect::<Vec<_>>();
            let end = midnight(2026, 12, 15);
            // Every session of a year: all of it but the last ten days.
            let year = sessions(day(2025, 12, 15), day(2026, 12, 14));
            assert_eq!(span_from_days(&year, &clock, end), Some((midnight(2025, 12, 15), end - REBUILD_TOP_UP_DAYS * DAY)));
            // A quiet stock trading once a week is one run…
            let weekly: Vec<i64> = year.iter().copied().step_by(5).collect();
            assert_eq!(span_from_days(&weekly, &clock, end).map(|s| s.0), Some(IstDate(weekly[0]).at_minute(0)));
            // …but a month without a bar is a hole: the bigger side is kept, the rest asked again.
            let mut holed = sessions(day(2025, 12, 15), day(2026, 6, 30));
            holed.extend(sessions(day(2026, 9, 1), day(2026, 12, 14)));
            assert_eq!(span_from_days(&holed, &clock, end), Some((midnight(2025, 12, 15), midnight(2026, 7, 1))));
            // Only the last days kept (the live feed's): nothing.
            assert_eq!(span_from_days(&sessions(day(2026, 12, 10), day(2026, 12, 14)), &clock, end), None);
            assert_eq!(span_from_days(&[], &clock, end), None);
        }

        /// The owner's case: the cursors file gone, the bars on disk. They are not downloaded again.
        #[tokio::test]
        async fn a_missing_file_with_bars_on_disk_rebuilds_the_cursors_and_asks_nothing_kept() {
            let tmp = temp("rebuild");
            let now = ist(2026, 12, 14, 20, 0);
            let end = midnight(2026, 12, 15);
            {
                let r = rig(&tmp.0, &["RELIANCE_NS", "TCS_NS"], now);
                assert_eq!(r.backfill.pass(&*Scripted::new(fake())).await, Outcome::Done);
            }
            std::fs::remove_file(file(&tmp, "backfill.json")).unwrap();
            std::fs::remove_file(file(&tmp, "backfill.json.bak")).unwrap();
            let r = rig(&tmp.0, &["RELIANCE_NS", "TCS_NS"], now);
            assert!(lock(&r.backfill.state).cursors.is_empty());
            let md = Scripted::new(fake());
            assert_eq!(r.backfill.pass(&*md).await, Outcome::Done);
            let calls = md.calls();
            assert_eq!(froms(&calls), vec![(end - REBUILD_TOP_UP_DAYS * DAY, end); 2], "the last days alone, once a market: {calls:?}");
            assert_eq!(r.backfill.progress().total, 2, "the count says so from the start");
            assert_eq!(r.backfill.cursor("RELIANCE_NS/5m").span, Some((end - 365 * DAY, end)));
            // Kept on: the file is back, and the next start asks nothing.
            let r = rig(&tmp.0, &["RELIANCE_NS", "TCS_NS"], now);
            assert_eq!(r.backfill.cursor("TCS_NS/5m").span, Some((end - 365 * DAY, end)));
        }

        /// The owner's file after the loss: today's run gave every market its newest window
        /// again, the older years still on disk. They are not downloaded a second time.
        #[tokio::test]
        async fn cursors_started_over_reach_back_over_the_days_kept() {
            let tmp = temp("extend");
            let now = ist(2026, 12, 14, 20, 0);
            let end = midnight(2026, 12, 15);
            {
                let r = rig(&tmp.0, &["RELIANCE_NS", "TCS_NS"], now);
                assert_eq!(r.backfill.pass(&*Scripted::new(fake())).await, Outcome::Done);
            }
            let restarted = format!(r#"{{"cursors":{{"RELIANCE_NS/5m":{{"span":[{a},{end}]}},"TCS_NS/5m":{{"span":[{a},{end}]}}}}}}"#, a = end - 90 * DAY);
            std::fs::write(file(&tmp, "backfill.json"), restarted).unwrap();
            std::fs::remove_file(file(&tmp, "backfill.json.bak")).unwrap();
            let r = rig(&tmp.0, &["RELIANCE_NS", "TCS_NS"], now);
            let md = Scripted::new(fake());
            assert_eq!(r.backfill.pass(&*md).await, Outcome::Done);
            assert!(md.calls().is_empty(), "the older windows are on disk: {:?}", md.calls());
            assert_eq!(r.backfill.cursor("TCS_NS/5m").span, Some((end - 365 * DAY, end)));
            assert!(lock(&r.backfill.state).disk_checked, "checked once, not at every run");
        }

        #[tokio::test]
        async fn the_daily_stage_is_not_asked_again_for_days_kept() {
            let tmp = temp("rebuild-daily");
            let audits = Arc::new(AtomicUsize::new(0));
            let now = ist(2026, 12, 14, 20, 0);
            {
                let r = daily_rig(&tmp.0, now, &audits);
                let md = daily_broker(true);
                assert_eq!(r.backfill.pass(&*md).await, Outcome::Done);
                assert_eq!(md.calls().iter().filter(|c| c.1 == Interval::D1).count(), 1);
            }
            std::fs::remove_file(file(&tmp, "backfill.json")).unwrap();
            std::fs::remove_file(file(&tmp, "backfill.json.bak")).unwrap();
            let r = daily_rig(&tmp.0, now, &audits);
            let md = daily_broker(true);
            assert_eq!(r.backfill.pass(&*md).await, Outcome::Done);
            assert!(md.calls().iter().all(|c| c.1 != Interval::D1), "the older days are kept: {:?}", md.calls());
            assert!(r.backfill.cursor("RELIANCE_NS/1d").span.is_some());
        }

        fn daily_broker(days: bool) -> Arc<Scripted> {
            let rel = instrument("RELIANCE_NS", "NSE_EQ:2885");
            let old: Vec<Candle> = (IstDate::from_ymd(2015, 1, 1).unwrap().0..IstDate::from_ymd(2018, 1, 20).unwrap().0).map(|d| Candle { open_time: d * DAY, open: 1.0, high: 2.0, low: 0.5, close: 1.5, volume: 10.0, ..Default::default() }).collect();
            let mut caps = FakeBroker::new().caps().clone();
            caps.history = Some(tradoor_brokers::HistorySpec { intervals: vec![Interval::M1, Interval::M5, Interval::D1], max_days_per_request: 90, depth_days: 365, per_sec: 100.0 });
            Scripted::new(FakeBroker::new().with_caps(caps).with_instruments(vec![rel.clone()]).with_history(rel.id.clone(), Interval::M5, year_of_days()).with_history(rel.id.clone(), Interval::D1, if days { old } else { Vec::new() }))
        }

        fn daily_rig(dir: &Path, now: i64, audits: &Arc<AtomicUsize>) -> Rig {
            let mut r = rig(dir, &["RELIANCE_NS"], now);
            let me = Arc::get_mut(&mut r.backfill).unwrap();
            let a = audits.clone();
            let first = IstDate::from_ymd(2018, 1, 1).unwrap().0;
            me.daily = Some(DailyStage {
                store: crate::dhan_daily::DhanDaily::open(dir),
                bhav_first: first,
                first_day: Arc::new(move |_: &str| Some(first * DAY)),
                audit: Arc::new(move || {
                    a.fetch_add(1, Ordering::Relaxed);
                }),
            });
            r
        }

        /// A market the broker has no older days of: asked once, recorded, never again.
        #[tokio::test]
        async fn a_daily_job_with_no_data_is_asked_once() {
            let tmp = temp("daily-empty");
            let audits = Arc::new(AtomicUsize::new(0));
            let r = daily_rig(&tmp.0, ist(2026, 12, 14, 20, 0), &audits);
            let md = daily_broker(false);
            assert_eq!(r.backfill.pass(&*md).await, Outcome::Done);
            assert_eq!(md.calls().iter().filter(|c| c.1 == Interval::D1).count(), 1);
            assert!(r.backfill.cursor("RELIANCE_NS/1d").span.is_some());
            r.now.store(ist(2026, 12, 15, 20, 0), Ordering::Relaxed);
            let before = md.calls().len();
            assert_eq!(r.backfill.pass(&*md).await, Outcome::Done);
            assert!(md.calls()[before..].iter().all(|c| c.1 != Interval::D1));
        }

        #[tokio::test]
        async fn an_unreadable_file_falls_back_to_its_backup_and_is_kept_aside() {
            let tmp = temp("bak");
            let now = ist(2026, 12, 14, 20, 0);
            let first = {
                let r = rig(&tmp.0, &["RELIANCE_NS", "TCS_NS"], now);
                assert_eq!(r.backfill.pass(&*Scripted::new(fake())).await, Outcome::Done);
                spans(&r)
            };
            assert!(file(&tmp, "backfill.json.bak").exists(), "a backup from the first save on");
            // Half written, as a machine stopped mid-write might leave it.
            let bytes = std::fs::read(file(&tmp, "backfill.json")).unwrap();
            std::fs::write(file(&tmp, "backfill.json"), &bytes[..bytes.len() / 2]).unwrap();
            let r = rig(&tmp.0, &["RELIANCE_NS", "TCS_NS"], now);
            assert_eq!(spans(&r), first, "every cursor back");
            assert!(file(&tmp, "backfill.json.unreadable").exists(), "the bad file kept aside, not written over");
            let md = Scripted::new(fake());
            assert_eq!(r.backfill.pass(&*md).await, Outcome::Done);
            assert!(md.calls().is_empty(), "nothing kept asked again: {:?}", md.calls());
        }

        #[tokio::test]
        async fn cursors_the_file_lost_come_back_from_the_backup() {
            let tmp = temp("bak-merge");
            let now = ist(2026, 12, 14, 20, 0);
            {
                let r = rig(&tmp.0, &["RELIANCE_NS", "TCS_NS"], now);
                assert_eq!(r.backfill.pass(&*Scripted::new(fake())).await, Outcome::Done);
            }
            // A file holding fewer cursors than its backup (started over by an older server).
            std::fs::write(file(&tmp, "backfill.json"), r#"{"cursors":{"RELIANCE_NS/5m":{"span":[1,2]}}}"#).unwrap();
            let r = rig(&tmp.0, &["RELIANCE_NS", "TCS_NS"], now);
            assert_eq!(r.backfill.cursor("RELIANCE_NS/5m").span, Some((1, 2)), "the file's own kept");
            assert!(r.backfill.cursor("TCS_NS/5m").span.is_some(), "the lost one from the backup");
            // A backup is never written over with fewer cursors than it holds.
            let (_, held) = *lock(&r.backfill.backup);
            assert_eq!(held, 2);
        }

        #[test]
        fn saves_from_two_threads_never_leave_a_broken_file() {
            let tmp = temp("race");
            let r = rig(&tmp.0, &["RELIANCE_NS"], ist(2026, 12, 14, 20, 0));
            for i in 0..2_000 {
                r.backfill.record_ok(&format!("S{i}_NS/5m"), 0, DAY);
            }
            std::thread::scope(|s| {
                for _ in 0..4 {
                    s.spawn(|| {
                        for _ in 0..25 {
                            r.backfill.token_changed();
                            r.backfill.save();
                        }
                    });
                }
            });
            let st: State = serde_json::from_slice(&std::fs::read(file(&tmp, "backfill.json")).unwrap()).unwrap();
            assert_eq!(st.cursors.len(), 2_000);
            let left: Vec<_> = std::fs::read_dir(tmp.0.join("intraday")).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.ends_with(".tmp")).collect();
            assert!(left.is_empty(), "no stray files: {left:?}");
        }

        #[tokio::test]
        async fn a_new_token_keeps_every_span() {
            let tmp = temp("token-spans");
            let r = rig(&tmp.0, &["RELIANCE_NS", "TCS_NS"], ist(2026, 12, 14, 20, 0));
            let md = Scripted::new(fake());
            assert_eq!(r.backfill.pass(&*md).await, Outcome::Done);
            let before = spans(&r);
            r.backfill.token_changed();
            assert_eq!(spans(&r), before);
            let r = rig(&tmp.0, &["RELIANCE_NS", "TCS_NS"], ist(2026, 12, 14, 20, 0));
            assert_eq!(spans(&r), before, "and in the file");
            let n = md.calls().len();
            assert_eq!(r.backfill.pass(&*md).await, Outcome::Done);
            assert_eq!(md.calls().len(), n, "nothing asked again");
        }

        /// An illiquid or suspended stock with no bar on the newest day: its walk back still goes
        /// on (it used to stop at the top-up for good, its older windows counted as left forever).
        #[tokio::test]
        async fn a_stock_without_a_bar_on_the_newest_day_still_walks_back() {
            let tmp = temp("quiet");
            let r = rig(&tmp.0, &["S0_NS"], ist(2026, 12, 14, 20, 0));
            let end = midnight(2026, 12, 15);
            // Its last trade on Thursday 10 December.
            let (quiet, _) = fake_until(1, midnight(2026, 12, 11));
            let md = Scripted::new(quiet);
            assert_eq!(r.backfill.pass(&*md).await, Outcome::Done);
            let calls = froms(&md.calls());
            assert_eq!(calls.len(), 5, "the year, newest first: {calls:?}");
            assert_eq!(calls[0], (end - 90 * DAY, end));
            assert_eq!(calls.last().unwrap().0, end - 365 * DAY);
            assert_eq!(r.backfill.cursor("S0_NS/5m").span, Some((end - 365 * DAY, midnight(2026, 12, 14))), "the newest day not recorded");
            let p = r.backfill.progress();
            assert_eq!((p.done, p.total), (5, 5), "the count came down to what was asked");
            // The next night: the top-up alone.
            r.now.store(ist(2026, 12, 15, 20, 0), Ordering::Relaxed);
            let n = md.calls().len();
            assert_eq!(r.backfill.pass(&*md).await, Outcome::Done);
            assert_eq!(froms(&md.calls()[n..]), vec![(midnight(2026, 12, 14), end + DAY)]);
        }

        /// A market with no bar in its newest window at all: two requests, then its first is known.
        #[tokio::test]
        async fn an_empty_market_is_asked_twice_then_only_topped_up() {
            let tmp = temp("empty");
            let mut r = rig(&tmp.0, &["S0_NS"], ist(2026, 12, 14, 20, 0));
            Arc::get_mut(&mut r.backfill).unwrap().depth_5m = 0;
            let end = midnight(2026, 12, 15);
            let (none, _) = fake_until(1, 0);
            let md = Scripted::new(none);
            assert_eq!(r.backfill.pass(&*md).await, Outcome::Done);
            assert_eq!(froms(&md.calls()), vec![(end - 90 * DAY, end), (end - 180 * DAY, end - 90 * DAY)]);
            assert_eq!(r.backfill.cursor("S0_NS/5m").earliest, Some(end - 180 * DAY), "never asked further back");
            r.now.store(ist(2026, 12, 15, 20, 0), Ordering::Relaxed);
            assert_eq!(r.backfill.pass(&*md).await, Outcome::Done);
            assert_eq!(md.calls().len(), 3, "the top-up alone");
        }

        #[test]
        fn what_is_left_is_told_by_kind_and_stops_at_dhan_s_first_bars() {
            let tmp = temp("work");
            let r = rig(&tmp.0, &["RELIANCE_NS"], ist(2026, 12, 14, 20, 0));
            let end = midnight(2026, 12, 15);
            let job = |sym: &str| Job { key: format!("{sym}/5m"), symbol: sym.into(), base: Interval::M5, depth_days: 0, instrument: instrument(sym, "NSE_EQ:1"), listed: None };
            let (fresh, behind, old) = (job("A_NS"), job("B_NS"), job("C_NS"));
            r.backfill.record_ok(&behind.key, end - 365 * DAY, end - 3 * DAY);
            r.backfill.record_ok(&old.key, end - 90 * DAY, end);
            let w = r.backfill.work([&fresh, &behind, &old].into_iter(), end, 90 * DAY);
            // Back to 1 January 2017 at most: Dhan's 5m bars begin on 3 April 2017.
            let deep = remaining(None, end, midnight(2017, 1, 1), 90 * DAY);
            assert_eq!(deep, 41);
            assert_eq!((w.new_markets, w.new, w.top_up), (1, deep, 1));
            assert_eq!(w.older, remaining(Some((end - 365 * DAY, end)), end, midnight(2017, 1, 1), 90 * DAY) + remaining(Some((end - 90 * DAY, end)), end, midnight(2017, 1, 1), 90 * DAY));
            assert_eq!(w.total(), w.new + w.top_up + w.older);
            assert_eq!(universe_split(["RELIANCE_NS", "NIFTY_50_NSEI", "NIFTY_FUT_NSEI", "SENSEX"].into_iter()), (1, 1, 2));
        }
    }

    #[test]
    fn progress_reads_as_the_status_shows_it() {
        let p = BackfillProgress { running: true, phase: Phase::WaitingForToken, done: 3, total: 10, eta_sec: Some(4), ..Default::default() };
        let v = serde_json::to_value(&p).unwrap();
        assert_eq!(v["phase"], "waiting-for-token");
        assert_eq!(v["etaSec"], 4);
        assert!(v.get("lastRun").is_some() && v.get("nextRun").is_some());
        assert_eq!(v["skippedSample"], serde_json::json!([]));
        let p = BackfillProgress { running: true, phase: Phase::Running, done: 45_210, total: 110_000, stage: Some("5m"), year: Some(2019), requests_today: 61_000, ..Default::default() };
        let v = serde_json::to_value(&p).unwrap();
        assert_eq!((v["stage"].as_str(), v["year"].as_i64(), v["requestsToday"].as_u64()), (Some("5m"), Some(2019), Some(61_000)));
        assert_eq!(serde_json::to_value(Phase::DailyLimit).unwrap(), "daily-limit");
        assert!(v.get("nextCheck").is_none());
        let p = BackfillProgress { phase: Phase::WaitingForDay, next_check: Some(7), check_every_min: Some(5), ..Default::default() };
        let v = serde_json::to_value(&p).unwrap();
        assert_eq!((v["phase"].as_str(), v["nextCheck"].as_i64(), v["checkEveryMin"].as_i64()), (Some("waiting-for-day"), Some(7), Some(5)));
    }
}
