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
//!   "backfill": { … }                                 // intraday_backfill::progress(), or null
//! }] }
//! ```

use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};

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
        Arc::new(Self { dhan, clock, feed: Mutex::default(), notify_owner: RwLock::new(told), owner, owner_file, told: Mutex::default() })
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
        })
    }

    /// No broker at all.
    #[cfg(test)]
    pub fn none() -> Arc<Self> {
        Arc::new(Self { dhan: None, clock: NseClock::new(), feed: Mutex::default(), notify_owner: RwLock::new(None), owner: None, owner_file: None, told: Mutex::default() })
    }

    /// The broker streaming NSE, if any is set up: the LiveHub's and the backfill's.
    pub fn market_data(&self) -> Option<Arc<dyn MarketData>> {
        self.dhan.as_ref().map(Dhan::market_data)
    }

    /// What the LiveHub sees of the feed now.
    pub fn feed(&self) -> FeedView {
        self.feed.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// The LiveHub's update of the feed's state.
    pub fn set_feed(&self, change: impl FnOnce(&mut FeedView)) {
        change(&mut self.feed.lock().unwrap_or_else(|e| e.into_inner()));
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
                    "caps": d.adapter.caps(),
                    "feed": feed.json(),
                    "live": feed.live(),
                    "subscribed": feed.subscribed,
                    "wanted": feed.wanted,
                    "max": feed.max,
                    "backfill": crate::intraday_backfill::progress(),
                })
            }
            None => json!({ "id": dhan::ID, "name": "Dhan", "configured": false }),
        };
        let _ = now_ms;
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
        *self.told.lock().unwrap_or_else(|e| e.into_inner()) = Told::default();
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
        told.expiry = Some(at);
        let mins = ((at - now_ms).max(0) + 59_999) / 60_000;
        Some(format!("Your Dhan access token runs out in {mins} min. Paste a new one in Settings → Broker to keep NSE's live prices flowing."))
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
    /// The server's owner: local mode's account, or `TRADOOR_OWNER`.
    Owner,
}

/// `account` when the caller is the owner; 401 signed out, 403 for anyone else.
pub fn owner_only<'a>(caller: Caller, account: Option<&'a str>, what: &str) -> ApiResult<&'a str> {
    match (caller, account) {
        (Caller::Owner, Some(a)) => Ok(a),
        (Caller::Anonymous, _) | (_, None) => Err(ApiError(StatusCode::UNAUTHORIZED, format!("sign in to {what}"))),
        _ => Err(ApiError::forbidden(format!("only this server's owner may {what} (TRADOOR_OWNER, or local mode's account)"))),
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
                return (Caller::Account, account);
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
    Json(state.brokers.status(tradoor_brokers::now_ms(), caller == Caller::Owner))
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
