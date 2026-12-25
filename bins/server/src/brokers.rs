//! Brokers: their adapters and tokens, NSE's calendar, and `/api/broker/*`,
//! `/api/nse/session`.
//!
//! A broker is set up by its environment (`TRADOOR_DHAN_CLIENT_ID`, and a
//! token in `TRADOOR_DHAN_ACCESS_TOKEN` or pasted in the UI); without it the
//! server runs as it always has. Neither the token nor the client id is ever
//! logged or answered. See docs/phase-a/design.md.
//!
//! The adapter's feed is read by the LiveHub (live.rs), which writes what it
//! sees of it here (`set_feed`) for the status answer.
//!
//! The token is renewed before it runs out (`RenewToken`, while it is still
//! valid): from `RENEW_BEFORE_MS` before, then every `RENEW_RETRY_MS` after a
//! failure, never once it has run out; `TRADOOR_DHAN_AUTO_RENEW=false` turns
//! this off. A token Dhan refuses (401, DH-901/807-809, or 400 DH-906 "Invalid
//! Token", as Dhan answers a token superseded by a newer one) is not asked for
//! again; a request Dhan turns away (any other 4xx, e.g. DH-905) is
//! asked once more, then not again for that token: the same request gets the
//! same answer. Dhan renews only an active token generated on Dhan Web
//! (docs/brokers/dhan-api.md §1.3). A renewal that works is logged and told to nobody; one that has
//! not worked an hour before the end turns the hour's warning into "renewal
//! failed, paste a new token" (`expiry_warning`). The server must be running
//! (the Mac awake) to renew: one asleep past the end needs a pasted token.
//!
//! Only the server's owner (`Caller::Owner`: local mode's account, or the
//! account `TRADOOR_OWNER` names) may set the token or upload the MTF list.
//!
//! `GET /api/broker/status` answers anyone but the owner
//! `{id, name, configured, owner: false, caps: {liveTicks}, feed: {state}, live}`
//! and the owner, per broker:
//!
//! ```json
//! { "brokers": [{
//!   "id": "dhan", "name": "Dhan", "configured": true, "owner": true,
//!   "token": { "valid": true, "expiresAt": 1797300000000 }, "tokenSource": "saved",
//!   "caps": { "liveTicks": true, "maxLive": 5000, ... },
//!   "feed": { "state": "live", "subscribed": 812 },   // or connecting, down, authExpired, idle; null before the hub starts
//!   "live": true,                                     // ticks are flowing now
//!   "subscribed": 812, "wanted": 812, "max": 1000,
//!   "backfill": { … },                                // intraday_backfill::progress(), or null
//!   "eod": { "day", "stage", "at", "stocks", "indices", "state", "error" }, // dhan_eod::status(), or null
//!   "renew": { "enabled": true, "lastAttempt": 1797289200000, "lastOk": 1797289200000,
//!              "lastError": null, "nextAttempt": 1797364800000 }, // epoch ms or null; lastError in plain words
//!   "account": { "lastSync": 1797289200000, "ok": true, "error": null }  // broker_account's reads; null before the first
//! }] }
//! ```

use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::Json;
use serde_json::{json, Value};
use tradoor_brokers::{dhan, Adapter, BrokerError, DhanConfig, FeedStatus, MarketData, NseClock, Secret, TokenInfo, TokenSource};

use crate::api::{ApiError, ApiResult, AppState};

/// The most a token's body may be: a JWT is well under 2 KB.
pub const MAX_TOKEN: usize = 8 * 1024;
/// How long before a token runs out the account is told.
pub const WARN_BEFORE_MS: i64 = 60 * 60_000;
/// How long before a token runs out it is renewed.
pub const RENEW_BEFORE_MS: i64 = 3 * 60 * 60_000;
/// After a failed renewal, the wait before the next (longer when Dhan asks).
pub const RENEW_RETRY_MS: i64 = 15 * 60_000;
/// How often the renewal task looks at the token.
const RENEW_CHECK: Duration = Duration::from_secs(60);

/// Every broker the server knows, set up or not, and NSE's calendar.
pub struct Brokers {
    /// Absent when no Dhan client id was given.
    pub dhan: Option<Dhan>,
    /// NSE's sessions and holidays, `{data}/nse/sessions.json` included.
    pub clock: NseClock,
    feed: Mutex<FeedView>,
    /// The account told of the token running out: the last to paste one.
    notify_owner: RwLock<Option<String>>,
    /// The server owner's account (`TRADOOR_OWNER`), who alone may set the
    /// token and the MTF list on a server that is not in local mode.
    owner: Option<String>,
    owner_file: Option<PathBuf>,
    told: Mutex<Told>,
    renew: Mutex<Renew>,
    /// The account sync's last word (`broker_account`): `{lastSync, ok, error}`.
    account: Mutex<Option<Value>>,
    /// What Dhan last answered of the token in use (`check_token`).
    check: Mutex<TokenCheck>,
    /// Told when a token is pasted or renewed: checked at once.
    check_now: tokio::sync::Notify,
}

/// Whether Dhan takes the token in use, from a real answer of its own (`GET
/// /fundlimit`, read-only): asked once a token is set or renewed, and every
/// `CHECK_EVERY_MS` after.
#[derive(Clone, Debug, Default, PartialEq)]
struct TokenCheck {
    /// The expiry of the token checked: a new token has not been.
    for_exp: Option<i64>,
    /// Dhan took it (`Some(true)`), refused it (`Some(false)`), or could not be asked (`None`).
    ok: Option<bool>,
    at: Option<i64>,
    /// Why not, in plain words.
    error: Option<String>,
}

/// How often the token in use is checked with Dhan.
pub const CHECK_EVERY_MS: i64 = 10 * 60_000;

impl TokenCheck {
    /// `{state, at, error}` for the token `info`: `ok` (Dhan took it), `rejected`, `checking`
    /// (not asked yet, or Dhan could not be asked: `error` says why), or `none` (no token).
    fn json(&self, info: TokenInfo) -> Value {
        if !info.valid {
            return json!({ "state": if info.expires_at.is_none() { "none" } else { "expired" }, "at": null, "error": null });
        }
        let mine = self.for_exp == info.expires_at && self.at.is_some();
        let state = match (mine, self.ok) {
            (true, Some(true)) => "ok",
            (true, Some(false)) => "rejected",
            _ => "checking",
        };
        json!({ "state": state, "at": if mine { self.at } else { None }, "error": if mine { self.error.clone() } else { None } })
    }
}

/// The token's renewal: what was tried and when to try next.
#[derive(Clone, Debug, Default, PartialEq)]
struct Renew {
    enabled: bool,
    last_attempt: Option<i64>,
    last_ok: Option<i64>,
    /// Why the last try failed, in plain words; cleared by a success or a pasted token.
    last_error: Option<String>,
    /// No try before this: after a failure, `RENEW_RETRY_MS` or what Dhan asked.
    not_before: Option<i64>,
    /// The expiry of the token a try failed for.
    failed_for: Option<i64>,
    /// The expiry of a token Dhan refused to renew: not asked again for it.
    stop_for: Option<i64>,
    /// The expiry of a token whose renewal Dhan turned away once (a 4xx that
    /// is not the token or a rate limit): a second such answer stops it.
    turned_away: Option<i64>,
}

impl Renew {
    /// When the token running out at `info` is to be renewed: `RENEW_BEFORE_MS`
    /// before it does, or after the wait a failure set; never once it has run
    /// out, nor for a token Dhan refused. `None`: not at all.
    fn next(&self, info: TokenInfo, now: i64) -> Option<i64> {
        let exp = info.expires_at.filter(|&at| self.enabled && info.valid && at > now)?;
        if self.stop_for == Some(exp) {
            return None;
        }
        let at = (exp - RENEW_BEFORE_MS).max(self.not_before.unwrap_or(i64::MIN));
        (at < exp).then_some(at)
    }

    fn json(&self, info: TokenInfo, now: i64) -> Value {
        json!({
            "enabled": self.enabled,
            "lastAttempt": self.last_attempt,
            "lastOk": self.last_ok,
            "lastError": self.last_error,
            "nextAttempt": self.next(info, now).map(|at| at.max(now)),
        })
    }
}

/// Whether Dhan turned the renewal request away: a 4xx that is neither the
/// token (`Auth`) nor a rate limit, e.g. 400 DH-905/DH-906.
fn turned_away(e: &BrokerError) -> bool {
    matches!(e, BrokerError::Upstream { status, .. } if (400..500).contains(status) && *status != 429)
}

/// Dhan's own error message, fit to show: one line, at most 120 characters,
/// and nothing that looks like a token (`eyJ…`) or a client id (8+ digits).
fn dhan_message(msg: &str) -> String {
    let line: String = msg.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let words: Vec<&str> = line
        .split_whitespace()
        .map(|w| if w.contains("eyJ") || w.chars().filter(char::is_ascii_digit).count() >= 8 { "…" } else { w })
        .collect();
    let text = words.join(" ");
    match text.char_indices().nth(120) {
        Some((i, _)) => format!("{}…", &text[..i]),
        None => text,
    }
}

/// `400, DH-906: Invalid Token`: the status, Dhan's code and (with a code
/// only, so never a page of HTML) its message.
fn upstream_detail(status: u16, code: &str, msg: &str) -> String {
    let msg = dhan_message(msg);
    match (code.is_empty(), msg.is_empty()) {
        (true, _) => format!("{status}"),
        (false, true) => format!("{status}, {code}"),
        (false, false) => format!("{status}, {code}: {msg}"),
    }
}

/// Why a renewal failed, in plain words: no token, and nothing of Dhan's
/// answer beyond its status, code and error message (`dhan_message`).
fn renew_reason(e: &BrokerError) -> String {
    match e {
        BrokerError::Auth { expired: true } => "Dhan says the token has expired".into(),
        BrokerError::Auth { expired: false } => "Dhan refused to renew this token".into(),
        BrokerError::RateLimited { .. } => "Dhan asked to wait (too many requests)".into(),
        BrokerError::Network(_) => "Dhan could not be reached".into(),
        // DH-906 is "Order Error" in Dhan's table, but its answers say more ("Invalid Token"): shown as Dhan words it.
        BrokerError::Upstream { status, code, msg } if turned_away(e) => {
            format!("Dhan refused the renewal request ({}); it renews only a still-valid token generated on web.dhan.co", upstream_detail(*status, code, msg))
        }
        BrokerError::Upstream { status, code, msg } => format!("Dhan answered with an error ({})", upstream_detail(*status, code, msg)),
        BrokerError::Decode(_) => "Dhan's answer could not be read".into(),
        // Our own checks of the new token: plain already, and free of it.
        BrokerError::Config(msg) => msg.clone(),
        BrokerError::Unsupported(_) => "this broker cannot renew its token".into(),
        BrokerError::NotFound(_) => "Dhan has no renewal for this account".into(),
    }
}

/// `15 Dec 18:40 IST`.
fn ist_text(ms: i64) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let ist = ms + 330 * 60_000;
    let (_, m, d) = tradoor_core::time::civil_from_days(ist.div_euclid(86_400_000));
    let mins = ist.rem_euclid(86_400_000) / 60_000;
    format!("{d} {} {:02}:{:02} IST", MONTHS[(m as usize).saturating_sub(1) % 12], mins / 60, mins % 60)
}

/// The broker that streams NSE (Dhan, or a fake one in tests).
pub struct Dhan {
    pub adapter: Arc<dyn Adapter>,
    /// The settings it was made with; absent for a fake one.
    #[allow(dead_code)]
    pub config: Option<DhanConfig>,
    real: Option<Arc<tradoor_brokers::Dhan>>,
}

impl Dhan {
    pub fn market_data(&self) -> Arc<dyn MarketData> {
        self.adapter.clone()
    }

    fn token_source(&self) -> Option<TokenSource> {
        self.real.as_ref().map(|d| d.token_source())
    }
}

/// What the LiveHub last saw of the feed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FeedView {
    /// The adapter's last word; `None` before it said any.
    pub status: Option<FeedStatus>,
    /// The hub let the feed go: outside market hours.
    pub idle: bool,
    pub subscribed: usize,
    /// Markets the planner chose.
    pub wanted: usize,
    /// `min(TRADOOR_LIVE_MAX, caps.max_live)`.
    pub max: usize,
}

impl FeedView {
    /// Ticks are flowing.
    pub fn live(&self) -> bool {
        !self.idle && matches!(self.status, Some(FeedStatus::Live { .. }))
    }

    fn json(&self) -> Value {
        if self.idle {
            return json!({ "state": "idle" });
        }
        self.status.as_ref().map_or(Value::Null, |s| serde_json::to_value(s).unwrap_or(Value::Null))
    }
}

/// Which warnings have gone out, so each goes once.
#[derive(Default)]
struct Told {
    /// The expiry warned of.
    expiry: Option<i64>,
    auth: bool,
}

impl Brokers {
    /// The brokers given, Dhan's adapter made from its settings. A Dhan that
    /// cannot be made is logged and left out.
    pub fn new(dhan: Option<DhanConfig>, data_dir: &std::path::Path, owner: Option<String>) -> Arc<Self> {
        let clock = NseClock::load(data_dir).unwrap_or_else(|e| {
            tracing::error!(error = %e, "NSE calendar overrides unreadable; the built-in calendar is used");
            NseClock::new()
        });
        let dhan = dhan.and_then(|config| match tradoor_brokers::Dhan::new(config.clone()) {
            Ok(adapter) => {
                let adapter = Arc::new(adapter);
                let info = tradoor_brokers::Broker::token(&*adapter);
                tracing::info!(source = ?adapter.token_source(), valid = info.valid, expires_at = info.expires_at, "dhan configured");
                Some(Dhan { adapter: adapter.clone(), config: Some(config), real: Some(adapter) })
            }
            Err(e) => {
                tracing::error!(error = %e, "Dhan could not be set up; running without it");
                None
            }
        });
        // An account id opens that account's things: kept with the secrets, not the data.
        let owner_file = dhan.as_ref().and_then(|d| d.config.as_ref()).map(|c| {
            let file = c.secrets.join("notify-owner");
            if let Err(e) = tradoor_brokers::config::move_private(&c.dir.join("notify-owner"), &file) {
                tracing::warn!(error = %e, "who to tell of the token could not be moved to the secrets folder");
            }
            file
        });
        let told = owner_file.as_ref().and_then(|p| std::fs::read_to_string(p).ok()).map(|s| s.trim().to_string()).filter(|s| crate::api::valid_owner(s));
        let owner = owner.map(|o| o.trim().to_string()).filter(|o| !o.is_empty());
        if owner.as_deref().is_some_and(|o| !crate::api::valid_owner(o)) {
            tracing::error!("TRADOOR_OWNER is not an account id (16 to 64 letters, digits and dashes): nobody may set the broker token");
        }
        let auto_renew = dhan.as_ref().and_then(|d| d.config.as_ref()).is_some_and(|c| c.auto_renew);
        if dhan.is_some() && !auto_renew {
            tracing::info!("Dhan token renewal is off (TRADOOR_DHAN_AUTO_RENEW=false): paste a new token daily");
        }
        let renew = Mutex::new(Renew { enabled: auto_renew, ..Renew::default() });
        Arc::new(Self { dhan, clock, feed: Mutex::default(), notify_owner: RwLock::new(told), owner, owner_file, told: Mutex::default(), renew, account: Mutex::default(), check: Mutex::default(), check_now: tokio::sync::Notify::new() })
    }

    /// The account `TRADOOR_OWNER` names, where the server is not in local mode.
    pub fn owner(&self) -> Option<String> {
        self.owner.clone()
    }

    /// One broker, `adapter`, as Dhan's slot: for tests.
    #[cfg(test)]
    pub fn with_adapter(adapter: Arc<dyn Adapter>) -> Arc<Self> {
        Arc::new(Self {
            dhan: Some(Dhan { adapter, config: None, real: None }),
            clock: NseClock::new(),
            feed: Mutex::default(),
            notify_owner: RwLock::new(None),
            owner: None,
            owner_file: None,
            told: Mutex::default(),
            renew: Mutex::new(Renew { enabled: true, ..Renew::default() }),
            account: Mutex::default(),
            check: Mutex::default(),
            check_now: tokio::sync::Notify::new(),
        })
    }

    /// Turns renewal on or off (tests; the server reads `TRADOOR_DHAN_AUTO_RENEW`).
    #[cfg(test)]
    pub fn set_auto_renew(&self, on: bool) {
        self.renew.lock().unwrap_or_else(|e| e.into_inner()).enabled = on;
    }

    /// No broker at all.
    #[cfg(test)]
    pub fn none() -> Arc<Self> {
        Arc::new(Self { dhan: None, clock: NseClock::new(), feed: Mutex::default(), notify_owner: RwLock::new(None), owner: None, owner_file: None, told: Mutex::default(), renew: Mutex::default(), account: Mutex::default(), check: Mutex::default(), check_now: tokio::sync::Notify::new() })
    }

    /// The broker streaming NSE, if any is set up: the LiveHub's and the backfill's.
    pub fn market_data(&self) -> Option<Arc<dyn MarketData>> {
        self.dhan.as_ref().map(Dhan::market_data)
    }

    /// Dhan's own adapter (not a fake): its depth feeds.
    pub fn dhan_adapter(&self) -> Option<Arc<tradoor_brokers::Dhan>> {
        self.dhan.as_ref().and_then(|d| d.real.clone())
    }

    /// What the LiveHub sees of the feed now.
    pub fn feed(&self) -> FeedView {
        self.feed.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// The LiveHub's update of the feed's state.
    pub fn set_feed(&self, change: impl FnOnce(&mut FeedView)) {
        change(&mut self.feed.lock().unwrap_or_else(|e| e.into_inner()));
    }

    /// The account sync's state, for the owner's status answer.
    pub fn set_account(&self, status: Value) {
        *self.account.lock().unwrap_or_else(|e| e.into_inner()) = Some(status);
    }

    /// The status answer. `full` (the server's owner) adds the token's
    /// validity and source, the subscription counts and the backfill; anyone
    /// else is told whether a broker is set up, whether it streams, and the
    /// feed's state alone.
    pub fn status(&self, now_ms: i64, full: bool) -> Value {
        let dhan = match &self.dhan {
            Some(d) if !full => {
                let feed = self.feed();
                json!({
                    "id": d.adapter.id(),
                    "name": "Dhan",
                    "configured": true,
                    "owner": false,
                    "caps": { "liveTicks": d.adapter.caps().live_ticks },
                    "feed": feed.json().get("state").map_or(Value::Null, |s| json!({ "state": s })),
                    "live": feed.live(),
                })
            }
            Some(d) => {
                let feed = self.feed();
                json!({
                    "id": d.adapter.id(),
                    "name": "Dhan",
                    "configured": true,
                    "owner": true,
                    "token": d.adapter.token(),
                    "tokenSource": d.token_source(),
                    "tokenCheck": self.check.lock().unwrap_or_else(|e| e.into_inner()).json(d.adapter.token()),
                    "caps": d.adapter.caps(),
                    "feed": feed.json(),
                    "live": feed.live(),
                    "subscribed": feed.subscribed,
                    "wanted": feed.wanted,
                    "max": feed.max,
                    "backfill": crate::intraday_backfill::progress(),
                    "eod": crate::dhan_eod::status(),
                    "renew": self.renew.lock().unwrap_or_else(|e| e.into_inner()).json(d.adapter.token(), now_ms),
                    "account": self.account.lock().unwrap_or_else(|e| e.into_inner()).clone(),
                })
            }
            None => json!({ "id": dhan::ID, "name": "Dhan", "configured": false }),
        };
        json!({ "brokers": [dhan] })
    }

    /// Who `account` is to this server: the owner, another account, or nobody
    /// signed in. In local mode the owner is the local account
    /// (`local_owner`, read by the caller); otherwise `TRADOOR_OWNER`.
    pub fn caller(&self, account: Option<&str>, local_owner: Option<&str>) -> Caller {
        let Some(account) = account else { return Caller::Anonymous };
        let owner = local_owner.or(self.owner.as_deref());
        if owner == Some(account) { Caller::Owner } else { Caller::Account }
    }

    /// A pasted token for broker `id`, from `account` (who must be the server's
    /// owner, `caller`). Saved and used at once; the answer says only whether
    /// it is valid and when it runs out.
    pub fn put_token(&self, id: &str, caller: Caller, account: Option<&str>, body: &[u8]) -> ApiResult<TokenInfo> {
        let owner = owner_only(caller, account, "set a broker's token")?;
        let d = self.dhan.as_ref().filter(|d| d.adapter.id() == id).ok_or_else(|| ApiError::not_found("no such broker is set up"))?;
        let token = token_of(body).ok_or_else(|| ApiError::bad_request("send the access token as the body"))?;
        let info = d.adapter.set_token(token).map_err(|e| match e {
            BrokerError::Config(msg) => ApiError::bad_request(msg),
            _ => ApiError(StatusCode::SERVICE_UNAVAILABLE, "the token could not be saved".into()),
        })?;
        tracing::info!(broker = id, expires_at = info.expires_at, by = crate::api::short_owner(owner), "broker token set");
        // The history download, waiting for a token or resting markets a dead one was refused: on at once.
        crate::intraday_backfill::token_changed();
        // Asked of Dhan at once (`spawn_token_check`): the status says within seconds whether it works.
        self.check_now.notify_one();
        *self.told.lock().unwrap_or_else(|e| e.into_inner()) = Told::default();
        {
            let mut r = self.renew.lock().unwrap_or_else(|e| e.into_inner());
            *r = Renew { enabled: r.enabled, last_attempt: r.last_attempt, last_ok: r.last_ok, ..Renew::default() };
        }
        *self.notify_owner.write().unwrap_or_else(|e| e.into_inner()) = Some(owner.to_string());
        if let Some(path) = &self.owner_file
            && let Err(e) = tradoor_brokers::config::write_private(path, owner.as_bytes())
        {
            tracing::warn!(error = %e, "who to tell of the token was not saved");
        }
        Ok(info)
    }

    /// The account told when the token runs out.
    pub fn notify_owner(&self) -> Option<String> {
        self.notify_owner.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// The warning to send now, once per token: it runs out within the hour.
    pub fn expiry_warning(&self, now_ms: i64) -> Option<String> {
        let d = self.dhan.as_ref()?;
        let info = d.adapter.token();
        let at = info.expires_at.filter(|_| info.valid)?;
        if at - now_ms > WARN_BEFORE_MS {
            return None;
        }
        let mut told = self.told.lock().unwrap_or_else(|e| e.into_inner());
        if told.expiry == Some(at) {
            return None;
        }
        let mins = ((at - now_ms).max(0) + 59_999) / 60_000;
        let renew = self.renew.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if !renew.enabled {
            told.expiry = Some(at);
            return Some(format!("Your Dhan access token runs out in {mins} min. Paste a new one in Settings → Broker to keep NSE's live prices flowing."));
        }
        // Renewing: told once a try for this token failed, or with 45 minutes left whatever the reason.
        if renew.failed_for != Some(at) && at - now_ms > WARN_BEFORE_MS - RENEW_RETRY_MS {
            return None;
        }
        told.expiry = Some(at);
        let why = renew.last_error.filter(|_| renew.failed_for == Some(at)).map(|e| format!(" ({e})")).unwrap_or_default();
        Some(format!("Your Dhan access token could not be renewed automatically{why} and runs out in {mins} min. Paste a new one in Settings → Broker to keep NSE's live prices flowing."))
    }

    /// When the token is to be renewed next; `None`: not at all (off, no
    /// token, run out, or refused by Dhan).
    pub fn next_renewal(&self, now_ms: i64) -> Option<i64> {
        let d = self.dhan.as_ref()?;
        self.renew.lock().unwrap_or_else(|e| e.into_inner()).next(d.adapter.token(), now_ms)
    }

    /// Renews the token when it is due (`next_renewal`), and records how it
    /// went. `None` when nothing was due; else whether it worked. Never asks
    /// with a token that has run out.
    pub async fn renew_if_due(&self, now_ms: i64) -> Option<bool> {
        let d = self.dhan.as_ref()?;
        let before = d.adapter.token();
        if self.next_renewal(now_ms).is_none_or(|at| at > now_ms) {
            return None;
        }
        self.renew.lock().unwrap_or_else(|e| e.into_inner()).last_attempt = Some(now_ms);
        let result = d.adapter.renew_token().await;
        let mut r = self.renew.lock().unwrap_or_else(|e| e.into_inner());
        match result {
            Ok(info) => {
                tracing::info!(expires_at = info.expires_at, "Dhan token renewed, valid until {}", info.expires_at.map_or_else(|| "an unknown time".into(), ist_text));
                *r = Renew { enabled: r.enabled, last_attempt: r.last_attempt, last_ok: Some(now_ms), ..Renew::default() };
                drop(r);
                *self.told.lock().unwrap_or_else(|e| e.into_inner()) = Told::default();
                self.check_now.notify_one();
                Some(true)
            }
            // A token pasted meanwhile reset the record: this try was for the old one.
            Err(_) if d.adapter.token() != before => Some(false),
            Err(e) => {
                let wait = match &e {
                    BrokerError::RateLimited { retry_ms } => (*retry_ms as i64).max(RENEW_RETRY_MS),
                    _ => RENEW_RETRY_MS,
                };
                r.last_error = Some(renew_reason(&e));
                r.not_before = Some(now_ms + wait);
                r.failed_for = before.expires_at;
                // A token Dhan refuses will not renew by asking again (and bad tries count against the address).
                if matches!(e, BrokerError::Auth { .. } | BrokerError::Unsupported(_)) {
                    r.stop_for = before.expires_at;
                }
                // A request Dhan turned away: asked once more (in case it was passing), then not again for this token.
                if turned_away(&e) && before.expires_at.is_some() {
                    if r.turned_away == before.expires_at {
                        r.stop_for = before.expires_at;
                    }
                    r.turned_away = before.expires_at;
                }
                tracing::warn!(error = %e, retry_at = r.next(before, now_ms), "Dhan token renewal failed");
                Some(false)
            }
        }
    }

    /// Renews the token whenever due, checking every minute from now (at
    /// start too). Off when `TRADOOR_DHAN_AUTO_RENEW=false` or no broker is set up.
    pub fn spawn_renewal(self: &Arc<Self>) {
        let enabled = self.dhan.is_some() && self.renew.lock().unwrap_or_else(|e| e.into_inner()).enabled;
        if !enabled {
            return;
        }
        let brokers = self.clone();
        tokio::spawn(async move {
            let mut every = tokio::time::interval(RENEW_CHECK);
            every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                every.tick().await;
                brokers.renew_if_due(tradoor_brokers::now_ms()).await;
            }
        });
    }

    /// Asks Dhan whether it takes the token in use (`GET /fundlimit`, read-only) and
    /// records the answer: `Some(true)` taken, `Some(false)` refused, `None` not asked
    /// (no token) or no answer (Dhan unreachable, a broker with no account reads).
    pub async fn check_token(&self, now_ms: i64) -> Option<bool> {
        let d = self.dhan.as_ref()?;
        let info = d.adapter.token();
        if !info.valid {
            return None;
        }
        let answer = d.adapter.funds().await;
        let (ok, error) = match answer {
            Ok(_) => (Some(true), None),
            Err(BrokerError::Auth { expired: true }) => (Some(false), Some("Dhan says this token has expired".to_string())),
            Err(BrokerError::Auth { expired: false }) => (Some(false), Some("Dhan rejected this token (Invalid Token)".to_string())),
            Err(BrokerError::Unsupported(_)) => return None,
            Err(e) => (None, Some(renew_reason(&e).replace("the renewal request", "the check"))),
        };
        if ok == Some(false) {
            tracing::warn!(expires_at = info.expires_at, "Dhan rejected the token in use");
        }
        *self.check.lock().unwrap_or_else(|e| e.into_inner()) = TokenCheck { for_exp: info.expires_at, ok, at: Some(now_ms), error };
        ok
    }

    /// Whether the token in use is due a check at `now_ms`: never checked, a new one, or `CHECK_EVERY_MS` on.
    fn check_due(&self, now_ms: i64) -> bool {
        let Some(d) = self.dhan.as_ref() else { return false };
        let info = d.adapter.token();
        let c = self.check.lock().unwrap_or_else(|e| e.into_inner());
        info.valid && (c.for_exp != info.expires_at || c.at.is_none_or(|at| now_ms - at >= CHECK_EVERY_MS))
    }

    /// Checks the token with Dhan whenever due, and at once when one is pasted or renewed.
    pub fn spawn_token_check(self: &Arc<Self>) {
        if self.dhan.is_none() {
            return;
        }
        let brokers = self.clone();
        tokio::spawn(async move {
            loop {
                if brokers.check_due(tradoor_brokers::now_ms()) {
                    brokers.check_token(tradoor_brokers::now_ms()).await;
                }
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_secs(30)) => {}
                    _ = brokers.check_now.notified() => {}
                }
            }
        });
    }

    /// The warning to send when the feed refused the token, once until a new one is set.
    pub fn auth_warning(&self) -> Option<String> {
        let mut told = self.told.lock().unwrap_or_else(|e| e.into_inner());
        if told.auth {
            return None;
        }
        told.auth = true;
        Some("Dhan refused the access token: NSE's live prices have stopped. Paste a new token in Settings → Broker.".into())
    }
}

/// Who a request is from, for what only the server's owner may change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Caller {
    /// Not signed in.
    Anonymous,
    /// Signed in, not the owner.
    Account,
    /// Signed in, and whether as the owner could not be read just now.
    Unknown,
    /// The server's owner: local mode's account, or `TRADOOR_OWNER`.
    Owner,
}

/// `account` when the caller is the owner; 401 signed out, 403 for anyone else, 503 when it could not be told (ask again).
pub fn owner_only<'a>(caller: Caller, account: Option<&'a str>, what: &str) -> ApiResult<&'a str> {
    match (caller, account) {
        (Caller::Owner, Some(a)) => Ok(a),
        (Caller::Unknown, _) => Err(ApiError(StatusCode::SERVICE_UNAVAILABLE, "the server could not check who you are just now: try again in a moment".into())),
        (Caller::Anonymous, _) | (_, None) => Err(ApiError(StatusCode::UNAUTHORIZED, format!("sign in to {what}"))),
        (Caller::Account, _) => Err(ApiError::forbidden(format!("only this server's owner may {what} (TRADOOR_OWNER, or local mode's account)"))),
    }
}

/// Who a request is from (`Brokers::caller`), the local account read from the database in local mode.
pub async fn caller_of(state: &AppState, headers: &HeaderMap) -> (Caller, Option<String>) {
    let account = account_of(state, headers);
    if account.is_none() {
        return (Caller::Anonymous, None);
    }
    let local_owner = match &state.local {
        Some(_) => match crate::local::owner_id(&state.pool).await {
            Ok(id) => Some(id),
            Err(e) => {
                tracing::warn!(error = %e, "the local account could not be read");
                return (Caller::Unknown, account);
            }
        },
        None => None,
    };
    (state.brokers.caller(account.as_deref(), local_owner.as_deref()), account)
}

/// The token in a body: the text itself, or `{"token": "…"}`.
fn token_of(body: &[u8]) -> Option<Secret> {
    let text = std::str::from_utf8(body).ok()?.trim();
    let token = if text.starts_with('{') { serde_json::from_str::<Value>(text).ok()?.get("token")?.as_str()?.trim().to_string() } else { text.trim_matches('"').to_string() };
    (!token.is_empty()).then(|| Secret::new(token))
}

/// An answer for what a later work package fills in.
#[allow(dead_code)] // for the stubs of work packages still to come
pub fn not_implemented(what: &str) -> ApiError {
    ApiError(StatusCode::NOT_IMPLEMENTED, format!("{what} is not implemented yet"))
}

/// `GET /api/broker/status`: each broker, whether it is set up and its feed's
/// state; to the server's owner also its token's validity and expiry, what it
/// can do, the subscriptions and the backfill. Never the token or client id.
pub async fn status(State(state): State<AppState>, headers: HeaderMap) -> Json<Value> {
    let (caller, _) = caller_of(&state, &headers).await;
    let owner = caller == Caller::Owner;
    let mut v = state.brokers.status(tradoor_brokers::now_ms(), owner);
    if owner {
        // Phase C: the paper trading service's state, `{mode, paper: true, openPositions, locked}`.
        v["trade"] = state.trade.status();
    }
    Json(v)
}

/// The account a request is from, if it is a signed-in one.
pub fn account_of(state: &AppState, headers: &HeaderMap) -> Option<String> {
    crate::api::owner(headers).ok().filter(|o| state.sessions.is_account(o))
}

/// `PUT /api/broker/{id}/token`: the day's token, pasted (the body is the
/// token). The server's owner only (`caller_of`). Answers `{valid, expiresAt}`, never the token.
pub async fn set_token(State(state): State<AppState>, Path(id): Path<String>, headers: HeaderMap, body: Bytes) -> ApiResult<Json<TokenInfo>> {
    let (caller, account) = caller_of(&state, &headers).await;
    state.brokers.put_token(&id, caller, account.as_deref(), &body).map(Json)
}

/// `GET /api/nse/session`: NSE's state now, its next open and close,
/// holidays (`tradoor_brokers::clock::SessionState`).
pub async fn nse_session(State(state): State<AppState>) -> Json<tradoor_brokers::SessionState> {
    Json(state.brokers.clock.state_at(tradoor_brokers::now_ms()))
}

/// `GET /api/nse/calendar`: the days NSE is shut and those with hours of their
/// own, `sessions.json`'s with the built-in ones, as a chart takes them: days
/// since the epoch, and minutes after Mumbai's midnight.
pub async fn nse_calendar(State(state): State<AppState>) -> Json<Value> {
    let (closed, special) = state.brokers.clock.calendar();
    Json(serde_json::json!({ "closed": closed, "special": special }))
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU64, Ordering};

    use base64::Engine;
    use tradoor_brokers::fake::FakeBroker;

    use super::*;

    static DIRS: AtomicU64 = AtomicU64::new(0);

    fn temp_dir() -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("tradoor-server-brokers-{}-{}-{}", std::process::id(), tradoor_brokers::now_ms(), DIRS.fetch_add(1, Ordering::SeqCst)));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn jwt(exp_s: i64) -> String {
        let e = base64::engine::general_purpose::URL_SAFE_NO_PAD;
        format!("{}.{}.c2ln", e.encode(r#"{"alg":"HS512"}"#), e.encode(format!(r#"{{"exp":{exp_s}}}"#)))
    }

    #[test]
    fn status_without_a_broker_says_so() {
        let v = Brokers::none().status(0, false);
        assert_eq!(v, json!({ "brokers": [{ "id": "dhan", "name": "Dhan", "configured": false }] }));
    }

    #[tokio::test]
    async fn status_shows_no_secrets() {
        let dir = temp_dir();
        let config = DhanConfig::new("CLIENT-1100", "not-a-jwt-SECRET", &dir).unwrap();
        let b = Brokers::new(Some(config), &dir, None);
        let v = b.status(0, true);
        let text = v.to_string();
        assert!(!text.contains("CLIENT-1100") && !text.contains("SECRET"), "{text}");
        let d = &v["brokers"][0];
        assert_eq!(d["configured"], true);
        assert_eq!(d["token"], json!({ "valid": false, "expiresAt": null }));
        assert_eq!(d["tokenSource"], "env");
        assert_eq!(d["caps"]["liveTicks"], true);
        assert_eq!(d["caps"]["orders"], false);
        assert_eq!(d["feed"], Value::Null);
        assert_eq!(d["live"], false);
        // An unreadable token is never renewed.
        assert_eq!(d["renew"], json!({ "enabled": true, "lastAttempt": null, "lastOk": null, "lastError": null, "nextAttempt": null }));
        b.set_feed(|f| {
            f.status = Some(FeedStatus::Live { subscribed: 3 });
            f.subscribed = 3;
            f.max = 1000;
        });
        let d = b.status(0, true)["brokers"][0].clone();
        assert_eq!((d["feed"].clone(), d["live"].clone(), d["subscribed"].clone(), d["max"].clone()), (json!({ "state": "live", "subscribed": 3 }), json!(true), json!(3), json!(1000)));
        b.set_feed(|f| f.idle = true);
        assert_eq!(b.status(0, true)["brokers"][0]["feed"], json!({ "state": "idle" }));
        // Anyone but the owner: set up, streaming or not, the feed's state; nothing else.
        b.set_feed(|f| f.idle = false);
        let public = b.status(0, false)["brokers"][0].clone();
        assert_eq!(public, json!({ "id": "dhan", "name": "Dhan", "configured": true, "owner": false, "caps": { "liveTicks": true }, "feed": { "state": "live" }, "live": true }));
        let _ = std::fs::remove_dir_all(&dir);
    }

    const ME: &str = "account-0000000001";

    #[tokio::test]
    async fn a_token_is_set_by_the_owner_only_and_never_echoed() {
        let dir = temp_dir();
        let config = DhanConfig::new("CLIENT-1100", "", &dir).unwrap();
        let b = Brokers::new(Some(config), &dir, Some(ME.into()));
        let exp = tradoor_brokers::now_ms() / 1000 + 20 * 3600;
        let token = jwt(exp);
        let owner = b.caller(Some(ME), None);
        assert_eq!(owner, Caller::Owner);
        // Signed out: refused, nothing saved.
        assert_eq!(b.put_token("dhan", b.caller(None, None), None, token.as_bytes()).unwrap_err().0, StatusCode::UNAUTHORIZED);
        // Another account on the same server: forbidden.
        let other = "account-0000000002";
        assert_eq!(b.caller(Some(other), None), Caller::Account);
        assert_eq!(b.put_token("dhan", b.caller(Some(other), None), Some(other), token.as_bytes()).unwrap_err().0, StatusCode::FORBIDDEN);
        assert!(!b.dhan.as_ref().unwrap().adapter.token().valid);
        // Another broker's name: not found.
        assert_eq!(b.put_token("kite", owner, Some(ME), token.as_bytes()).unwrap_err().0, StatusCode::NOT_FOUND);
        // Junk: refused with a reason that holds none of it.
        let bad = b.put_token("dhan", owner, Some(ME), b"junk-SECRET").unwrap_err();
        assert_eq!(bad.0, StatusCode::BAD_REQUEST);
        assert!(!bad.1.contains("SECRET"));
        assert_eq!(b.put_token("dhan", owner, Some(ME), b"  ").unwrap_err().0, StatusCode::BAD_REQUEST);
        // The owner's real token, as JSON or bare.
        let info = b.put_token("dhan", owner, Some(ME), format!("{{\"token\":\"{token}\"}}").as_bytes()).unwrap();
        assert_eq!(info, TokenInfo { valid: true, expires_at: Some(exp * 1000) });
        let text = serde_json::to_string(&info).unwrap() + &b.status(0, true).to_string();
        assert!(!text.contains(&token), "{text}");
        assert_eq!(b.status(0, true)["brokers"][0]["tokenSource"], "saved");
        assert_eq!(b.notify_owner().as_deref(), Some(ME));
        // Kept with the secrets, outside the data /data serves.
        assert!(dir.join("secrets/dhan/token.json").is_file() && dir.join("secrets/dhan/notify-owner").is_file());
        assert!(!dir.join("brokers/dhan/token.json").exists());
        // Remembered for the next start.
        let again = Brokers::new(DhanConfig::new("CLIENT-1100", "", &dir), &dir, None);
        assert_eq!(again.notify_owner().as_deref(), Some(ME));
        assert!(again.dhan.as_ref().unwrap().adapter.token().valid);
        // No TRADOOR_OWNER and not local mode: nobody is the owner.
        assert_eq!(again.caller(Some(ME), None), Caller::Account);
        // Local mode: the local account is, whatever TRADOOR_OWNER says.
        assert_eq!(again.caller(Some(ME), Some(ME)), Caller::Owner);
        assert_eq!(b.caller(Some(ME), Some(other)), Caller::Account);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_notify_owner_file_moves_to_the_secrets_folder() {
        let dir = temp_dir();
        std::fs::create_dir_all(dir.join("brokers/dhan")).unwrap();
        std::fs::write(dir.join("brokers/dhan/notify-owner"), ME).unwrap();
        let b = Brokers::new(DhanConfig::new("CLIENT-1100", "", &dir), &dir, None);
        assert_eq!(b.notify_owner().as_deref(), Some(ME));
        assert!(!dir.join("brokers/dhan/notify-owner").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn warnings_go_once_each() {
        let now = tradoor_brokers::now_ms();
        let fake = FakeBroker::new().with_token(TokenInfo { valid: true, expires_at: Some(now + 2 * WARN_BEFORE_MS) });
        let b = Brokers::with_adapter(Arc::new(fake));
        b.set_auto_renew(false);
        assert!(b.expiry_warning(now).is_none(), "two hours left: quiet");
        let soon = now + WARN_BEFORE_MS + 60_000;
        let msg = b.expiry_warning(soon).unwrap();
        assert!(msg.contains("59 min"), "{msg}");
        assert!(b.expiry_warning(soon + 60_000).is_none(), "once");
        assert!(b.auth_warning().is_some());
        assert!(b.auth_warning().is_none(), "once");
        // A new token resets both.
        assert!(b.put_token("fake", Caller::Owner, Some(ME), jwt(now / 1000 + 3600 * 30).as_bytes()).is_ok());
        assert!(b.auth_warning().is_some());
    }

    const H: i64 = 3_600_000;
    const MIN: i64 = 60_000;

    fn renewing(exp: i64, answers: Vec<Result<TokenInfo, BrokerError>>) -> (Arc<Brokers>, Arc<FakeBroker>) {
        let fake = Arc::new(FakeBroker::new().with_token(TokenInfo { valid: true, expires_at: Some(exp) }).with_renewals(answers));
        (Brokers::with_adapter(fake.clone()), fake)
    }

    #[tokio::test]
    async fn the_token_is_checked_with_dhan_and_the_status_says_how_it_went() {
        let now = 1_797_000_000_000;
        let (b, fake) = renewing(now + 20 * H, vec![]);
        let check = |b: &Brokers| b.status(now, true)["brokers"][0]["tokenCheck"].clone();
        assert_eq!(check(&b)["state"], "checking", "not asked yet");
        assert!(b.check_due(now));
        fake.set_account(tradoor_brokers::fake::FakeAccount::default());
        assert_eq!(b.check_token(now).await, Some(true));
        assert_eq!(check(&b), json!({ "state": "ok", "at": now, "error": null }));
        assert!(!b.check_due(now + MIN) && b.check_due(now + CHECK_EVERY_MS));
        // Dhan's DH-906 "Invalid Token" (read as the token) or a 401: rejected, in plain words.
        fake.set_account(tradoor_brokers::fake::FakeAccount { error: Some(BrokerError::Auth { expired: false }), ..Default::default() });
        assert_eq!(b.check_token(now + MIN).await, Some(false));
        assert_eq!(check(&b), json!({ "state": "rejected", "at": now + MIN, "error": "Dhan rejected this token (Invalid Token)" }));
        // Dhan out of reach: not known, the reason said.
        fake.set_account(tradoor_brokers::fake::FakeAccount { error: Some(BrokerError::Network("down".into())), ..Default::default() });
        assert_eq!(b.check_token(now + 2 * MIN).await, None);
        assert_eq!(check(&b)["state"], "checking");
        assert_eq!(check(&b)["error"], "Dhan could not be reached");
        // A new token: checking again, at once.
        fake.set_account(tradoor_brokers::fake::FakeAccount::default());
        b.put_token("fake", Caller::Owner, Some(ME), jwt(tradoor_brokers::now_ms() / 1000 + 30 * 3600).as_bytes()).unwrap();
        let now2 = tradoor_brokers::now_ms();
        assert_eq!(b.status(now2, true)["brokers"][0]["tokenCheck"]["state"], "checking");
        assert!(b.check_due(now2));
        assert_eq!(b.check_token(now2).await, Some(true));
        assert_eq!(b.status(now2, true)["brokers"][0]["tokenCheck"]["state"], "ok");
        // No token at all.
        let none = Brokers::with_adapter(Arc::new(FakeBroker::new().with_token(TokenInfo::NONE)));
        assert_eq!(none.status(now, true)["brokers"][0]["tokenCheck"]["state"], "none");
        assert_eq!(none.check_token(now).await, None);
    }

    #[tokio::test]
    async fn the_token_is_renewed_under_three_hours_and_retried_after_a_failure() {
        let t0 = 1_797_000_000_000;
        let exp = t0 + 4 * H;
        let renewed = TokenInfo { valid: true, expires_at: Some(exp + 24 * H) };
        let (b, fake) = renewing(exp, vec![Err(BrokerError::Network("reset".into())), Ok(renewed)]);
        // Four hours left, and just over three: not yet.
        assert_eq!(b.renew_if_due(t0).await, None);
        assert_eq!(b.renew_if_due(exp - RENEW_BEFORE_MS - 1).await, None);
        assert_eq!(b.next_renewal(t0), Some(exp - RENEW_BEFORE_MS));
        assert_eq!(fake.renew_calls(), 0);
        // Three hours left: tried; it fails.
        let first = exp - RENEW_BEFORE_MS;
        assert_eq!(b.renew_if_due(first).await, Some(false));
        let r = b.status(first, true)["brokers"][0]["renew"].clone();
        assert_eq!(r, json!({ "enabled": true, "lastAttempt": first, "lastOk": null, "lastError": "Dhan could not be reached", "nextAttempt": first + RENEW_RETRY_MS }));
        // Not again for fifteen minutes.
        assert_eq!(b.renew_if_due(first + RENEW_RETRY_MS - 1).await, None);
        assert_eq!(fake.renew_calls(), 1);
        // Then again; it works, and nothing is due until three hours before the new expiry.
        let second = first + RENEW_RETRY_MS;
        assert_eq!(b.renew_if_due(second).await, Some(true));
        assert_eq!(fake.renew_calls(), 2);
        let r = b.status(second, true)["brokers"][0]["renew"].clone();
        assert_eq!(r, json!({ "enabled": true, "lastAttempt": second, "lastOk": second, "lastError": null, "nextAttempt": exp + 24 * H - RENEW_BEFORE_MS }));
        assert_eq!(b.renew_if_due(second + MIN).await, None);
        // Renewed: no warning at the old token's last hour, nor later.
        assert!(b.expiry_warning(exp - 30 * MIN).is_none());
        // Anyone but the owner is not told of renewal.
        assert!(b.status(second, false)["brokers"][0].get("renew").is_none());
    }

    #[tokio::test]
    async fn at_start_a_token_with_little_left_is_renewed_at_once_and_an_expired_one_never() {
        let now = 1_797_000_000_000;
        let (b, fake) = renewing(now + 2 * H, vec![Ok(TokenInfo { valid: true, expires_at: Some(now + 26 * H) })]);
        assert_eq!(b.renew_if_due(now).await, Some(true), "the first check, at start");
        assert_eq!(fake.renew_calls(), 1);

        let (b, fake) = renewing(now - 1, vec![Ok(TokenInfo { valid: true, expires_at: Some(now + 24 * H) })]);
        assert_eq!(b.renew_if_due(now).await, None, "run out: Dhan renews only a valid token");
        assert_eq!(b.next_renewal(now), None);
        // A failure retried right up to the end, never after it.
        let (b, fake2) = renewing(now + 20 * MIN, vec![Err(BrokerError::Network("x".into()))]);
        assert_eq!(b.renew_if_due(now).await, Some(false));
        assert_eq!(b.next_renewal(now), Some(now + RENEW_RETRY_MS));
        assert_eq!(b.renew_if_due(now + RENEW_RETRY_MS).await, Some(false));
        assert_eq!(b.next_renewal(now + RENEW_RETRY_MS), None, "the next try would be past the end");
        assert_eq!(b.renew_if_due(now + 2 * RENEW_RETRY_MS).await, None);
        assert_eq!((fake.renew_calls(), fake2.renew_calls()), (0, 2));
        let fake3 = Arc::new(FakeBroker::new().with_token(TokenInfo { valid: false, expires_at: Some(now + H) }).with_renewals(vec![Ok(TokenInfo::NONE)]));
        let b = Brokers::with_adapter(fake3.clone());
        assert_eq!(b.renew_if_due(now).await, None, "a token known bad");
        assert_eq!(fake3.renew_calls(), 0);
    }

    #[tokio::test]
    async fn rate_limits_and_refusals_are_respected() {
        let now = 1_797_000_000_000;
        let (b, fake) = renewing(now + 2 * H, vec![Err(BrokerError::RateLimited { retry_ms: 40 * MIN as u64 }), Err(BrokerError::RateLimited { retry_ms: 1 })]);
        assert_eq!(b.renew_if_due(now).await, Some(false));
        assert_eq!(b.next_renewal(now), Some(now + 40 * MIN), "Dhan's wait, when longer");
        assert_eq!(b.renew_if_due(now + 40 * MIN).await, Some(false));
        assert_eq!(b.next_renewal(now + 40 * MIN), Some(now + 55 * MIN), "never sooner than fifteen minutes");
        assert_eq!(fake.renew_calls(), 2);

        // Dhan refuses this token: not asked again for it...
        let (b, fake) = renewing(now + 2 * H, vec![Err(BrokerError::Auth { expired: false })]);
        assert_eq!(b.renew_if_due(now).await, Some(false));
        assert_eq!(b.next_renewal(now + H), None);
        assert_eq!(b.renew_if_due(now + H).await, None);
        assert_eq!(fake.renew_calls(), 1);
        let r = b.status(now, true)["brokers"][0]["renew"].clone();
        assert_eq!((r["lastError"].clone(), r["nextAttempt"].clone()), (json!("Dhan refused to renew this token"), Value::Null));
        // ...and the hour's warning says renewal failed.
        let msg = b.expiry_warning(now + H + MIN).unwrap();
        assert!(msg.contains("could not be renewed automatically (Dhan refused to renew this token)") && msg.contains("59 min") && msg.contains("Paste a new one"), "{msg}");
        assert!(b.expiry_warning(now + H + 2 * MIN).is_none(), "once");
        // A pasted token starts afresh.
        let pasted = tradoor_brokers::now_ms() / 1000 + 30 * 3600;
        b.put_token("fake", Caller::Owner, Some(ME), jwt(pasted).as_bytes()).unwrap();
        let r = b.status(now, true)["brokers"][0]["renew"].clone();
        assert_eq!(r["lastError"], Value::Null);
        assert!(r["nextAttempt"].is_i64());
    }

    #[tokio::test]
    async fn a_request_dhan_turns_away_is_asked_once_more_then_not_again_for_that_token() {
        let now = 1_797_000_000_000;
        let dh906 = || BrokerError::Upstream { status: 400, code: "DH-906".into(), msg: "Invalid Token".into() };
        let (b, fake) = renewing(now + 3 * H, vec![Err(dh906()), Err(dh906()), Ok(TokenInfo { valid: true, expires_at: Some(now + 27 * H) })]);
        assert_eq!(b.renew_if_due(now).await, Some(false));
        let r = b.status(now, true)["brokers"][0]["renew"].clone();
        let why = "Dhan refused the renewal request (400, DH-906: Invalid Token); it renews only a still-valid token generated on web.dhan.co";
        assert_eq!((r["lastError"].clone(), r["nextAttempt"].clone()), (json!(why), json!(now + RENEW_RETRY_MS)));
        // Once more, fifteen minutes on; turned away again: not asked again for this token.
        assert_eq!(b.renew_if_due(now + RENEW_RETRY_MS).await, Some(false));
        assert_eq!(b.next_renewal(now + RENEW_RETRY_MS), None);
        assert_eq!(b.renew_if_due(now + H).await, None);
        assert_eq!(fake.renew_calls(), 2);
        let msg = b.expiry_warning(now + 2 * H + MIN).unwrap();
        assert!(msg.contains(why), "{msg}");
        // A pasted token is asked for afresh.
        b.put_token("fake", Caller::Owner, Some(ME), jwt(tradoor_brokers::now_ms() / 1000 + 30 * 3600).as_bytes()).unwrap();
        assert!(b.status(now, true)["brokers"][0]["renew"]["nextAttempt"].is_i64());

        // A 5xx is Dhan's trouble, not the request: retried every fifteen minutes as before.
        let down = || BrokerError::Upstream { status: 503, code: String::new(), msg: "<html>down</html>".into() };
        let (b, fake) = renewing(now + 3 * H, vec![Err(down()), Err(down()), Err(down())]);
        for i in 0..3 {
            assert_eq!(b.renew_if_due(now + i * RENEW_RETRY_MS).await, Some(false));
        }
        assert_eq!(fake.renew_calls(), 3);
        assert_eq!(b.status(now, true)["brokers"][0]["renew"]["lastError"], json!("Dhan answered with an error (503)"));
    }

    #[test]
    fn dhans_message_is_shown_without_tokens_or_ids() {
        assert_eq!(upstream_detail(400, "DH-906", "Invalid Token"), "400, DH-906: Invalid Token");
        assert_eq!(upstream_detail(400, "DH-906", ""), "400, DH-906");
        assert_eq!(upstream_detail(400, "", "<html>a page</html>"), "400", "no code: the body is not shown");
        assert_eq!(dhan_message("Client 1100000001 token eyJhbGciOi.x.y is\nbad"), "Client … token … is bad");
        let long = dhan_message(&"word ".repeat(60));
        assert_eq!(long.chars().count(), 121);
        assert!(long.ends_with('…'));
        assert_eq!(renew_reason(&BrokerError::Upstream { status: 429, code: String::new(), msg: String::new() }), "Dhan answered with an error (429)", "a 429 is not the request");
    }

    #[tokio::test]
    async fn renewal_can_be_turned_off() {
        let now = 1_797_000_000_000;
        let (b, fake) = renewing(now + H, vec![Ok(TokenInfo { valid: true, expires_at: Some(now + 25 * H) })]);
        b.set_auto_renew(false);
        assert_eq!(b.renew_if_due(now).await, None);
        assert_eq!(fake.renew_calls(), 0);
        assert_eq!(b.status(now, true)["brokers"][0]["renew"], json!({ "enabled": false, "lastAttempt": null, "lastOk": null, "lastError": null, "nextAttempt": null }));
        // Off, the hour's warning is the old one.
        let msg = b.expiry_warning(now).unwrap();
        assert!(msg.starts_with("Your Dhan access token runs out in 60 min"), "{msg}");
        // TRADOOR_DHAN_AUTO_RENEW=false reaches the server through the config.
        let dir = temp_dir();
        let config = DhanConfig::new("CLIENT-1100", "", &dir).unwrap().with_auto_renew(false);
        assert_eq!(Brokers::new(Some(config), &dir, None).status(now, true)["brokers"][0]["renew"]["enabled"], false);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn without_a_try_the_warning_waits_for_renewal_then_comes() {
        let now = 1_797_000_000_000;
        let (b, _) = renewing(now + 2 * H, vec![Ok(TokenInfo { valid: true, expires_at: Some(now + 26 * H) })]);
        // An hour left and no try yet (the server just woke): renewal has its chance first.
        assert!(b.expiry_warning(now + H).is_none());
        // With 45 minutes left and still not renewed, the owner is told all the same.
        let msg = b.expiry_warning(now + H + RENEW_RETRY_MS).unwrap();
        assert!(msg.contains("could not be renewed automatically and runs out in 45 min"), "{msg}");
    }

    /// The real adapter against a local RenewToken: the new token is saved and
    /// used, and appears in no answer and no log line.
    #[tokio::test]
    async fn a_renewed_token_is_saved_and_never_shown() {
        use std::io::Write;
        use axum::routing::get;

        #[derive(Clone, Default)]
        struct Logs(Arc<Mutex<Vec<u8>>>);
        impl Write for Logs {
            fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(b);
                Ok(b.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let logs = Logs::default();
        let sink = logs.clone();
        let subscriber = tracing_subscriber::fmt().with_max_level(tracing::Level::TRACE).with_writer(move || sink.clone()).finish();
        let _guard = tracing::subscriber::set_default(subscriber);
        // Other tests' threads may have cached "nobody listens" for these call sites.
        tracing::callsite::rebuild_interest_cache();

        let e = base64::engine::general_purpose::URL_SAFE_NO_PAD;
        let now = tradoor_brokers::now_ms();
        let old = format!("{}.{}.T0xE", e.encode(r#"{"alg":"HS512"}"#), e.encode(format!(r#"{{"exp":{},"dhanClientId":"1100000001"}}"#, now / 1000 + 2 * 3600)));
        let new = format!("{}.{}.TkVX", e.encode(r#"{"alg":"HS512"}"#), e.encode(format!(r#"{{"exp":{},"dhanClientId":"1100000001"}}"#, now / 1000 + 26 * 3600)));
        let answer = json!({ "dhanClientId": "1100000001", "dhanClientName": "X", "dhanClientUcc": "Y", "givenPowerOfAttorney": false, "accessToken": new, "expiryTime": "2030-01-01T09:00:00.000" }).to_string();
        // `access-token` and `dhanClientId` of each request.
        type Heard = Vec<(Option<String>, Option<String>)>;
        let heard: Arc<Mutex<Heard>> = Arc::default();
        let h = heard.clone();
        let app = axum::Router::new().route(
            "/v2/RenewToken",
            get(move |headers: HeaderMap| {
                let (h, answer) = (h.clone(), answer.clone());
                async move {
                    let get = |k: &str| headers.get(k).and_then(|v| v.to_str().ok()).map(str::to_string);
                    h.lock().unwrap().push((get("access-token"), get("dhanClientId")));
                    answer
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let dir = temp_dir();
        let urls = tradoor_brokers::DhanUrls { rest: format!("http://{addr}/v2"), feed: "ws://127.0.0.1:9".into(), instruments: "http://127.0.0.1:9/x".into() };
        let config = DhanConfig::new("1100000001", &old, &dir).unwrap().with_urls(urls);
        let b = Brokers::new(Some(config), &dir, None);
        assert_eq!(b.renew_if_due(now).await, Some(true));
        assert_eq!(heard.lock().unwrap().clone(), vec![(Some(old.clone()), Some("1100000001".to_string()))]);
        let info = b.dhan.as_ref().unwrap().adapter.token();
        assert_eq!(info.expires_at, Some((now / 1000 + 26 * 3600) * 1000));
        assert!(std::fs::read_to_string(dir.join("secrets/dhan/token.json")).unwrap().contains(&new));
        let status = b.status(now, true);
        assert_eq!(status["brokers"][0]["tokenSource"], "saved");
        assert_eq!(status["brokers"][0]["renew"]["lastOk"], now);
        let text = status.to_string();
        let logged = String::from_utf8(logs.0.lock().unwrap().clone()).unwrap();
        // What was logged (other tests' threads can keep a call site's line from this capture, so its presence is not asserted).
        for secret in [&old, &new, &"1100000001".to_string()] {
            assert!(!text.contains(secret.as_str()) && !logged.contains(secret.as_str()), "{text}\n{logged}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn times_are_told_in_ist() {
        // 2026-12-15 13:10 UTC = 18:40 IST.
        let ms = tradoor_brokers::IstDate::from_ymd(2026, 12, 15).unwrap().at_minute(18 * 60 + 40);
        assert_eq!(ist_text(ms), "15 Dec 18:40 IST");
    }

    /// The local account not read (the database away): ask again, not "you are not the owner".
    #[test]
    fn a_caller_not_told_apart_is_asked_to_try_again() {
        for account in [Some("someone"), None] {
            assert_eq!(owner_only(Caller::Unknown, account, "x").unwrap_err().0, StatusCode::SERVICE_UNAVAILABLE);
        }
        assert_eq!(owner_only(Caller::Account, Some("someone"), "x").unwrap_err().0, StatusCode::FORBIDDEN);
        assert_eq!(owner_only(Caller::Anonymous, None, "x").unwrap_err().0, StatusCode::UNAUTHORIZED);
    }

    #[test]
    fn the_nse_session_answer_has_the_states() {
        let b = Brokers::none();
        // Monday 14 Dec 2026, 11:00 IST.
        let ms = tradoor_brokers::IstDate::from_ymd(2026, 12, 14).unwrap().at_minute(11 * 60);
        let v = serde_json::to_value(b.clock.state_at(ms)).unwrap();
        assert_eq!(v["state"], "open");
        assert_eq!(v["tradingDay"], true);
        assert!(v["closeMs"].as_i64().unwrap() > ms);
    }
}
