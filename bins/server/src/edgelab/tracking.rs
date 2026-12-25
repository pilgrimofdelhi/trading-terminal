//! Paper tracking's files and its evenings (docs/edgelab/tracking.md): the
//! rules and every sum are [`tradoor_edgelab::plans::track`]'s.
//!
//! - **Files** (`{data}/edgelab/tracks/{id}/`, private): `rules.json`, written
//!   once when the owner presses Start; `days/{YYYY-MM-DD}.json`, one a session,
//!   written whole or not at all and never written again; `ended.json`, once it
//!   is ended. A track is what its days add up to: there is no other state, so a
//!   restart, or a stop in the middle of a write, loses at most a day not yet
//!   written, which is then caught up.
//! - **When**: some minutes after NSE's own files of a day are built (not the
//!   broker's provisional ones), after and not beside the other heavy jobs of the
//!   evening ([`crate::vol::heavy_turn`]), at the lowest priority.
//! - One track at a time. No broker, no order, no alert, and nothing of the
//!   paper account's.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tradoor_brokers::clock::{IstDate, NseClock};
use tradoor_edgelab::data::{day_str, parse_day};
use tradoor_edgelab::plans::track::{self, DayRecord, Desk, Need, Rules, State};
use tradoor_edgelab::{Day, RunError};

use super::{Defaults, Sources, lower_priority, new_id, valid_id};
use crate::api::ApiError;

/// The builds the prices are of, and the newest day they hold from NSE's own files.
pub type Settled = Arc<dyn Fn() -> Option<([u64; 2], Day)> + Send + Sync>;

/// A new day's prices are left alone this long: another build may follow.
const REST_MS: i64 = 5 * 60_000;

#[derive(Clone, Serialize, Deserialize)]
struct Ended {
    at: i64,
}

struct Kept {
    rules: Rules,
    state: State,
    view: Option<Value>,
}

pub struct Tracking {
    dir: PathBuf,
    source: Sources,
    defaults: Defaults,
    prices: OnceLock<(Settled, NseClock)>,
    /// The track last read, by id.
    kept: Mutex<Option<Kept>>,
    /// Held while a track is begun, ended or written.
    turn: Mutex<()>,
    stop: AtomicBool,
    working: AtomicBool,
    trouble: Mutex<Option<String>>,
}

fn locked<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn read<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, String> {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("a file").to_string();
    let bytes = std::fs::read(path).map_err(|e| format!("{name} could not be read: {e}"))?;
    serde_json::from_slice(&bytes).map_err(|e| format!("{name} is not what was written: {e}"))
}

impl Tracking {
    pub fn open(edgelab: &Path, source: Sources, defaults: Defaults) -> Self {
        Self {
            dir: edgelab.join("tracks"),
            source,
            defaults,
            prices: OnceLock::new(),
            kept: Mutex::new(None),
            turn: Mutex::new(()),
            stop: AtomicBool::new(false),
            working: AtomicBool::new(false),
            trouble: Mutex::new(None),
        }
    }

    /// From now on each new day is written once its prices are in.
    pub fn follow(self: &Arc<Self>, settled: Settled, clock: NseClock) {
        if self.prices.set((settled, clock)).is_err() {
            return;
        }
        let me = self.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(90)).await;
            let mut every = tokio::time::interval(Duration::from_secs(60));
            every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            // The prices last seen, since when, and those already worked through.
            let (mut seen, mut done) = (None, None);
            loop {
                every.tick().await;
                let now = tradoor_brokers::now_ms();
                let prices = me.settled();
                if seen.as_ref().is_none_or(|(p, _)| *p != prices) {
                    seen = Some((prices, now));
                }
                let rested = seen.as_ref().is_some_and(|(_, at)| now - at >= REST_MS);
                let active = me.active();
                let at = (prices, active.clone());
                if prices.is_none() || active.is_none() || !rested || done.as_ref() == Some(&at) {
                    continue;
                }
                let work = me.clone();
                let ran = tokio::task::spawn_blocking(move || {
                    std::thread::Builder::new().name("tracking".into()).spawn(move || {
                        lower_priority();
                        let _heavy = crate::vol::heavy_turn();
                        work.write_due(tradoor_brokers::now_ms())
                    })
                    .ok()
                    .and_then(|t| t.join().ok())
                })
                .await;
                match ran.ok().flatten() {
                    Some(Ok(days)) => {
                        done = Some(at);
                        if days > 0 {
                            tracing::info!(days, "paper tracking: written");
                        }
                    }
                    // Tried again once the prices are other ones, or a quarter of an hour on.
                    other => {
                        tracing::warn!(why = ?other, "paper tracking: a day could not be written");
                        seen = Some((prices, now + 10 * 60_000));
                    }
                }
            }
        });
    }

    fn settled(&self) -> Option<([u64; 2], Day)> {
        self.prices.get().and_then(|(s, _)| s())
    }

    fn ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = std::fs::read_dir(&self.dir).into_iter().flatten().filter_map(Result::ok).filter_map(|e| e.file_name().into_string().ok()).filter(|id| valid_id(id) && self.dir.join(id).join("rules.json").is_file()).collect();
        // The newest first: an id begins with its day and time.
        ids.sort_unstable_by(|a, b| b.cmp(a));
        ids
    }

    fn ended(&self, id: &str) -> Option<i64> {
        let path = self.dir.join(id).join("ended.json");
        // One that cannot be read ended all the same.
        path.is_file().then(|| read::<Ended>(&path).map_or(0, |e| e.at))
    }

    fn active(&self) -> Option<String> {
        self.ids().into_iter().find(|id| self.ended(id).is_none())
    }

    fn load(&self, id: &str) -> Result<Kept, String> {
        let dir = self.dir.join(id);
        let rules: Rules = read(&dir.join("rules.json"))?;
        let mut days: Vec<String> = std::fs::read_dir(dir.join("days")).into_iter().flatten().filter_map(Result::ok).filter_map(|e| e.file_name().to_str()?.strip_suffix(".json").map(str::to_string)).filter(|d| parse_day(d).is_some()).collect();
        days.sort_unstable();
        let mut state = State::new(&rules);
        for d in days {
            state.apply(&read::<DayRecord>(&dir.join("days").join(format!("{d}.json")))?);
        }
        Ok(Kept { rules, state, view: None })
    }

    /// Runs `f` on a track, read from its files if it is not at hand.
    fn with<T>(&self, id: &str, f: impl FnOnce(&mut Kept) -> T) -> Result<T, String> {
        let mut kept = locked(&self.kept);
        if kept.as_ref().is_none_or(|k| k.rules.id != id) {
            *kept = Some(self.load(id)?);
        }
        Ok(f(kept.as_mut().expect("just read")))
    }

    /// Writes every session closed since the last one written. How many.
    pub fn write_due(&self, now: i64) -> Result<usize, String> {
        let _turn = locked(&self.turn);
        let (Some(id), Some((settled, clock))) = (self.active(), self.prices.get()) else { return Ok(0) };
        let Some((build, until)) = settled() else { return Ok(0) };
        self.stop.store(false, Ordering::Relaxed);
        self.working.store(true, Ordering::Relaxed);
        let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.write(&id, now, build, until, settled, clock)));
        self.working.store(false, Ordering::Relaxed);
        let out = ran.unwrap_or_else(|_| Err("the day's sums stopped on an internal error".into()));
        if out.is_err() {
            // What is on disk is what counts.
            *locked(&self.kept) = None;
        }
        *locked(&self.trouble) = out.as_ref().err().cloned();
        out
    }

    fn write(&self, id: &str, now: i64, build: [u64; 2], until: Day, settled: &Settled, clock: &NseClock) -> Result<usize, String> {
        let (rules, mut state) = self.with(id, |k| (k.rules.clone(), k.state.clone()))?;
        if state.day.is_some_and(|d| d >= until) || parse_day(&rules.from).is_none_or(|f| f > until) {
            return Ok(0);
        }
        let src = (self.source)();
        let days = self.dir.join(id).join("days");
        let when = |day: Day, next: Option<Day>| {
            let next = next.map(IstDate).or_else(|| clock.next_trading_day(IstDate(day)));
            // 09:15 where the calendar does not have it for a session.
            (now, next.is_some_and(|n| now >= clock.session_open_ms(n).unwrap_or_else(|| n.at_minute(9 * 60 + 15))))
        };
        let mut keep = |d: &DayRecord| {
            if settled().map(|s| s.0) != Some(build) {
                return Err("the prices were built again meanwhile: tried again shortly".to_string());
            }
            let path = days.join(format!("{}.json", d.day));
            if path.exists() {
                return Err(format!("{} is written already", d.day));
            }
            let bytes = serde_json::to_vec(d).map_err(|e| e.to_string())?;
            tradoor_brokers::config::write_private(&path, &bytes).map_err(|e| format!("{} could not be written: {e}", d.day))
        };
        let n = track::catch_up(src.as_ref(), &rules, &mut state, until, &self.stop, Desk { clock: &when, keep: &mut keep }).map_err(|e| match e {
            RunError::Cancelled => "it was ended".to_string(),
            e => e.to_string(),
        })?;
        *locked(&self.kept) = Some(Kept { rules, state, view: None });
        Ok(n)
    }

    /// Begins a track on the day it is in India: its first signals are of that day's close. `replace` ends the one going on.
    pub fn start(&self, now: i64, replace: bool, need: Need) -> Result<String, ApiError> {
        if let Some(id) = self.active() {
            if !replace {
                return Err(ApiError(StatusCode::CONFLICT, "a track is going on already: end it to begin a new one".into()));
            }
            self.end(&id, now)?;
        }
        let _turn = locked(&self.turn);
        if self.active().is_some() {
            return Err(ApiError(StatusCode::CONFLICT, "a track has just been begun".into()));
        }
        let id = new_id(now);
        let rules = Rules { version: track::VERSION, id: id.clone(), started_at: now, from: day_str(NseClock::ist_date(now).0), capital: track::CAPITAL, charges: (self.defaults)().charges, need };
        let bytes = serde_json::to_vec_pretty(&rules).map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        if let Some(edgelab) = self.dir.parent() {
            let _ = tradoor_brokers::config::private_dir(edgelab);
        }
        let _ = tradoor_brokers::config::private_dir(&self.dir);
        tradoor_brokers::config::write_private(&self.dir.join(&id).join("rules.json"), &bytes).map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, format!("the track could not be written: {e}")))?;
        *locked(&self.trouble) = None;
        Ok(id)
    }

    /// Ends a track for good; it can still be read.
    pub fn end(&self, id: &str, now: i64) -> Result<(), ApiError> {
        if !valid_id(id) || !self.dir.join(id).join("rules.json").is_file() {
            return Err(ApiError::not_found("no such track"));
        }
        self.stop.store(true, Ordering::Relaxed);
        let _turn = locked(&self.turn);
        if self.ended(id).is_none() {
            let bytes = serde_json::to_vec(&Ended { at: now }).unwrap_or_default();
            tradoor_brokers::config::write_private(&self.dir.join(id).join("ended.json"), &bytes).map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, format!("it could not be ended: {e}")))?;
        }
        Ok(())
    }

    /// The tracks there are, the newest first, and how one begun now would be.
    pub fn list(&self, now: i64, need: Need) -> Value {
        let tracks: Vec<Value> = self
            .ids()
            .into_iter()
            .map(|id| {
                let rules = read::<Rules>(&self.dir.join(&id).join("rules.json"));
                let r = rules.as_ref().ok();
                json!({ "id": id, "from": r.map(|r| &r.from), "startedAt": r.map(|r| r.started_at), "endedAt": self.ended(&id), "current": r.is_some_and(|r| r.version == track::VERSION) })
            })
            .collect();
        json!({
            "tracks": tracks, "need": need, "today": day_str(NseClock::ist_date(now).0),
            "prices": self.settled().map(|s| day_str(s.1)), "working": self.working.load(Ordering::Relaxed), "trouble": *locked(&self.trouble),
        })
    }

    /// A track as the page shows it; none of that name.
    pub fn view(&self, id: &str) -> Result<Option<Value>, String> {
        if !valid_id(id) || !self.dir.join(id).join("rules.json").is_file() {
            return Ok(None);
        }
        let ended = self.ended(id);
        let source = self.source.clone();
        self.with(id, |k| {
            let v = k.view.get_or_insert_with(|| serde_json::to_value(track::view(&k.rules, &k.state, &source().index_daily())).unwrap_or(Value::Null));
            let mut v = v.clone();
            v["endedAt"] = json!(ended);
            Some(v)
        })
    }
}
