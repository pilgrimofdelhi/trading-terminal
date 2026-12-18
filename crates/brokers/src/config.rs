//! A broker's settings and its access token.
//!
//! Dhan's token lasts a day and is pasted in the UI. One pasted is saved to
//! `{secrets}/dhan/token.json`, readable by this user alone (0600, in a 0700
//! folder). Of it and `TRADOOR_DHAN_ACCESS_TOKEN`, the valid one that runs
//! out later is used: a fresh token put in the environment and a restart
//! win over yesterday's pasted one. `{secrets}` is
//! `TRADOOR_SECRETS_DIR`, by default `{data}/secrets`: kept with the data (so
//! a container's data volume keeps it across restarts) but never served, as
//! `/data` serves the candle partitions alone (bins/server `api.rs`). A token
//! saved by an older version at `{data}/brokers/dhan/token.json` is moved there
//! at start and the old file deleted. When it runs out is read from the
//! JWT's `exp` claim, decoded and **not verified**: only Dhan can verify it,
//! and it refuses a bad one anyway.
//!
//! Nothing here logs a token or the client id.

use std::path::{Path, PathBuf};
use std::sync::RwLock;

use base64::Engine;
use serde::{Deserialize, Serialize};

use crate::error::{BrokerError, Result};
use crate::types::{Secret, TokenInfo};

pub const ENV_CLIENT_ID: &str = "TRADOOR_DHAN_CLIENT_ID";
pub const ENV_ACCESS_TOKEN: &str = "TRADOOR_DHAN_ACCESS_TOKEN";
pub const ENV_REST_URL: &str = "TRADOOR_DHAN_REST_URL";
pub const ENV_FEED_URL: &str = "TRADOOR_DHAN_FEED_URL";
pub const ENV_INSTRUMENTS_URL: &str = "TRADOOR_DHAN_INSTRUMENTS_URL";
/// `false` stops the token being renewed before it runs out (on by default).
pub const ENV_AUTO_RENEW: &str = "TRADOOR_DHAN_AUTO_RENEW";
/// The folder secrets are kept in, outside what `/data` serves.
pub const ENV_SECRETS_DIR: &str = "TRADOOR_SECRETS_DIR";
/// `{data}/secrets`: where secrets are kept when `TRADOOR_SECRETS_DIR` is not set.
pub const DEFAULT_SECRETS: &str = "secrets";

/// Where Dhan is reached. Tests point these at local mocks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DhanUrls {
    /// REST base, no trailing slash.
    pub rest: String,
    /// The live market feed's WebSocket.
    pub feed: String,
    /// The instrument list (CSV).
    pub instruments: String,
}

impl Default for DhanUrls {
    fn default() -> Self {
        Self {
            rest: "https://api.dhan.co/v2".into(),
            feed: "wss://api-feed.dhan.co".into(),
            instruments: "https://images.dhan.co/api-data/api-scrip-master-detailed.csv".into(),
        }
    }
}

impl DhanUrls {
    /// The defaults, each overridden by its environment variable when set.
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Self {
        let d = Self::default();
        let pick = |key: &str, default: String| lookup(key).map(|v| v.trim().trim_end_matches('/').to_string()).filter(|v| !v.is_empty()).unwrap_or(default);
        Self { rest: pick(ENV_REST_URL, d.rest), feed: pick(ENV_FEED_URL, d.feed), instruments: pick(ENV_INSTRUMENTS_URL, d.instruments) }
    }

    pub fn from_env() -> Self {
        Self::from_lookup(|k| std::env::var(k).ok())
    }
}

/// Dhan's settings. Present only when a client id was given.
#[derive(Clone, Debug)]
pub struct DhanConfig {
    pub client_id: Secret,
    /// The token from the environment, which a saved one overrides.
    pub env_token: Option<Secret>,
    pub urls: DhanUrls,
    /// `{data}/brokers/dhan`: the instrument lists.
    pub dir: PathBuf,
    /// `{secrets}/dhan`: the saved token, and whom to tell of it.
    pub secrets: PathBuf,
    /// Renew the token before it runs out (`TRADOOR_DHAN_AUTO_RENEW`, on by default).
    pub auto_renew: bool,
}

/// A yes/no setting: off for `false`, `0`, `no` and `off` (any case), on for
/// anything else, unset or blank included.
pub fn flag_on(value: Option<&str>) -> bool {
    !value.map(|v| v.trim().to_ascii_lowercase()).is_some_and(|v| matches!(v.as_str(), "false" | "0" | "no" | "off"))
}

impl DhanConfig {
    /// `None` when `client_id` is blank: the broker is not set up.
    pub fn new(client_id: &str, access_token: &str, data_dir: &Path) -> Option<Self> {
        let client_id = client_id.trim();
        if client_id.is_empty() {
            return None;
        }
        let token = access_token.trim();
        Some(Self {
            client_id: Secret::new(client_id),
            env_token: (!token.is_empty()).then(|| Secret::new(token)),
            urls: DhanUrls::default(),
            dir: data_dir.join("brokers").join("dhan"),
            secrets: data_dir.join(DEFAULT_SECRETS).join("dhan"),
            auto_renew: true,
        })
    }

    /// Whether the token is renewed before it runs out.
    pub fn with_auto_renew(mut self, on: bool) -> Self {
        self.auto_renew = on;
        self
    }

    /// Secrets kept under `dir` (`TRADOOR_SECRETS_DIR`) rather than `{data}/secrets`.
    pub fn with_secrets_dir(mut self, dir: &Path) -> Self {
        self.secrets = dir.join("dhan");
        self
    }

    /// From `TRADOOR_DHAN_*`, read through `lookup` (tests pass a map).
    pub fn from_lookup(data_dir: &Path, lookup: impl Fn(&str) -> Option<String>) -> Option<Self> {
        let id = lookup(ENV_CLIENT_ID).unwrap_or_default();
        let token = lookup(ENV_ACCESS_TOKEN).unwrap_or_default();
        let mut config = Self::new(&id, &token, data_dir)?.with_urls(DhanUrls::from_lookup(&lookup)).with_auto_renew(flag_on(lookup(ENV_AUTO_RENEW).as_deref()));
        if let Some(dir) = lookup(ENV_SECRETS_DIR).map(|d| d.trim().to_string()).filter(|d| !d.is_empty()) {
            config = config.with_secrets_dir(Path::new(&dir));
        }
        Some(config)
    }

    /// From the process's environment.
    pub fn from_env(data_dir: &Path) -> Option<Self> {
        Self::from_lookup(data_dir, |k| std::env::var(k).ok())
    }

    pub fn with_urls(mut self, urls: DhanUrls) -> Self {
        self.urls = urls;
        self
    }

    pub fn token_path(&self) -> PathBuf {
        self.secrets.join("token.json")
    }

    /// Where versions before the secrets folder saved the token: under the
    /// served data folder. Moved from at start (`tokens`).
    pub fn legacy_token_path(&self) -> PathBuf {
        self.dir.join("token.json")
    }

    /// The token store: the saved token if there is one, else the
    /// environment's. A token saved where older versions kept it is moved
    /// into the secrets folder first.
    pub fn tokens(&self) -> TokenStore {
        if let Err(e) = move_private(&self.legacy_token_path(), &self.token_path()) {
            tracing::error!(error = %e, "the saved broker token could not be moved to the secrets folder");
        }
        TokenStore::load(self.token_path(), self.env_token.clone()).for_client(self.client_id.clone())
    }
}

/// Where the token in use came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum TokenSource {
    None,
    Env,
    /// Pasted in the UI and saved.
    Saved,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TokenFile {
    token: String,
    saved_at: i64,
}

/// The token in use, kept in memory and in its file.
#[derive(Debug)]
pub struct TokenStore {
    path: PathBuf,
    env: Option<Secret>,
    saved: RwLock<Option<Secret>>,
    /// The client id a pasted token's `dhanClientId` must name, when it names one.
    client_id: Option<Secret>,
}

impl TokenStore {
    /// Reads the saved token at `path`, if any. A file that cannot be read is
    /// logged (by path, never content) and left for the next save to replace.
    pub fn load(path: PathBuf, env: Option<Secret>) -> Self {
        let saved = match std::fs::read(&path) {
            Ok(bytes) => match serde_json::from_slice::<TokenFile>(&bytes) {
                Ok(f) if !f.token.trim().is_empty() => Some(Secret::new(f.token.trim())),
                Ok(_) => None,
                Err(_) => {
                    tracing::warn!(path = %path.display(), "saved broker token unreadable; ignored");
                    None
                }
            },
            Err(_) => None,
        };
        Self { path, env, saved: RwLock::new(saved), client_id: None }
    }

    /// A store that refuses a token issued to another client id than `client_id`.
    pub fn for_client(mut self, client_id: Secret) -> Self {
        self.client_id = Some(client_id);
        self
    }

    /// The token to use and where it came from: of the saved one and the
    /// environment's, the valid one that runs out later; the saved one when
    /// neither is valid (or only it is set).
    fn pick(&self, now_ms: i64) -> Option<(Secret, TokenSource)> {
        let saved = self.saved.read().ok().and_then(|s| s.clone());
        match (saved, self.env.clone()) {
            (Some(saved), Some(env)) => {
                let (s, e) = (token_info(&saved, now_ms), token_info(&env, now_ms));
                if e.valid && (!s.valid || e.expires_at > s.expires_at) { Some((env, TokenSource::Env)) } else { Some((saved, TokenSource::Saved)) }
            }
            (Some(saved), None) => Some((saved, TokenSource::Saved)),
            (None, Some(env)) => Some((env, TokenSource::Env)),
            (None, None) => None,
        }
    }

    /// The token to use (`pick`).
    pub fn current(&self) -> Option<Secret> {
        self.pick(crate::now_ms()).map(|(t, _)| t)
    }

    pub fn source(&self) -> TokenSource {
        self.pick(crate::now_ms()).map_or(TokenSource::None, |(_, s)| s)
    }

    pub fn info(&self, now_ms: i64) -> TokenInfo {
        self.current().map_or(TokenInfo::NONE, |t| token_info(&t, now_ms))
    }

    /// Saves a new token (mode 0600) and uses it from now on. Refused unless
    /// it is a JWT with an `exp` claim that has not passed.
    pub fn save(&self, token: Secret, now_ms: i64) -> Result<TokenInfo> {
        let token = Secret::new(token.expose().trim());
        if !token.expose().bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'=')) {
            return Err(BrokerError::Config("that is not an access token: it holds characters a token never has".into()));
        }
        if let (Some(want), Some(got)) = (&self.client_id, jwt_claim(token.expose(), "dhanClientId")) {
            let got = got.as_str().map(str::to_string).or_else(|| got.as_i64().map(|n| n.to_string())).unwrap_or_default();
            if got.trim() != want.expose() {
                return Err(BrokerError::Config("that access token was issued to another Dhan client id than the one this server is set up with".into()));
            }
        }
        let info = token_info(&token, now_ms);
        if info.expires_at.is_none() {
            return Err(BrokerError::Config("that is not an access token: no expiry could be read from it".into()));
        }
        if !info.valid {
            return Err(BrokerError::Config("that access token has already expired".into()));
        }
        let body = serde_json::to_vec(&TokenFile { token: token.expose().to_string(), saved_at: now_ms }).map_err(|e| BrokerError::Config(e.to_string()))?;
        write_private(&self.path, &body).map_err(|e| BrokerError::Config(format!("saving the token: {e}")))?;
        if let Ok(mut s) = self.saved.write() {
            *s = Some(token);
        }
        Ok(info)
    }
}

/// Moves a private file from where an older version kept it (`from`) to
/// `to`, mode 0600, and deletes the old one. When both are there the newer
/// place wins and the old file is deleted all the same. Nothing at `from`:
/// nothing done.
pub fn move_private(from: &Path, to: &Path) -> std::io::Result<()> {
    let bytes = match std::fs::read(from) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    if !to.exists() {
        write_private(to, &bytes)?;
        tracing::info!(to = %to.display(), "a saved secret moved out of the data folder");
    }
    std::fs::remove_file(from)
}

/// Makes `dir` and its parents, the last readable by this user only (0700).
pub fn private_dir(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

/// Writes `bytes` to `path` readable by this user only, replacing it whole.
pub fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(dir) = path.parent() {
        private_dir(dir)?;
    }
    let tmp = unique_tmp(path);
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts.open(&tmp)?;
    // A file left from before may have been made with wider permissions.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        f.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    }
    let written = f.write_all(bytes).and_then(|_| f.sync_all());
    drop(f);
    match written.and_then(|_| std::fs::rename(&tmp, path)) {
        Ok(()) => {
            // The rename itself on disk too: a power cut just after it must not bring back
            // the old file (the trade book is money state). Best effort: not every
            // filesystem lets a folder be synced.
            #[cfg(unix)]
            if let Some(dir) = path.parent() {
                let _ = std::fs::File::open(dir).and_then(|d| d.sync_all());
            }
            Ok(())
        }
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            Err(e)
        }
    }
}

/// A temporary name beside `path` no other writer uses: this process's id and
/// a counter, so two saves at once never write the same file.
pub fn unique_tmp(path: &Path) -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    path.with_file_name(format!(".{name}.{}.{}.tmp", std::process::id(), N.fetch_add(1, Ordering::Relaxed)))
}

/// The `exp` claim of a JWT, as epoch milliseconds, read without verifying
/// the signature. `None` when it is not a JWT or carries no `exp`.
pub fn jwt_expiry_ms(token: &str) -> Option<i64> {
    let exp = jwt_claim(token, "exp")?;
    let secs = exp.as_i64().or_else(|| exp.as_f64().map(|f| f as i64))?;
    secs.checked_mul(1000)
}

/// A claim of a JWT's payload, read without verifying the signature.
pub fn jwt_claim(token: &str, name: &str) -> Option<serde_json::Value> {
    let mut parts = token.trim().split('.');
    let (_header, payload, _sig) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() {
        return None;
    }
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(payload.trim_end_matches('=')).ok()?;
    let mut claims: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    claims.get_mut(name).map(serde_json::Value::take)
}

/// What can be told of a token without asking the broker: valid while its
/// `exp` is ahead; a token whose expiry cannot be read counts as not valid.
pub fn token_info(token: &Secret, now_ms: i64) -> TokenInfo {
    match jwt_expiry_ms(token.expose()) {
        Some(at) => TokenInfo { valid: at > now_ms, expires_at: Some(at) },
        None => TokenInfo::NONE,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::collections::HashMap;

    /// A JWT whose payload is `claims`; the signature is junk, as it is never checked.
    pub fn jwt(claims: &str) -> String {
        let e = base64::engine::general_purpose::URL_SAFE_NO_PAD;
        format!("{}.{}.c2lnbmF0dXJl", e.encode(r#"{"alg":"HS512","typ":"JWT"}"#), e.encode(claims))
    }

    fn temp_dir(name: &str) -> PathBuf {
        use std::sync::atomic::{AtomicU64, Ordering};
        static N: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!("tradoor-brokers-{name}-{}-{}-{}", std::process::id(), crate::now_ms(), N.fetch_add(1, Ordering::SeqCst)));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn exp_is_read_from_the_payload() {
        assert_eq!(jwt_expiry_ms(&jwt(r#"{"iss":"dhan","exp":1765000000,"dhanClientId":"x"}"#)), Some(1_765_000_000_000));
        assert_eq!(jwt_expiry_ms(&jwt(r#"{"exp":1765000000.5}"#)), Some(1_765_000_000_000), "a fractional exp is cut to the second");
        // Padding some encoders leave on is tolerated.
        let e = base64::engine::general_purpose::URL_SAFE;
        let padded = format!("e30.{}.sig", e.encode(r#"{"exp":12}"#));
        assert!(padded.contains('='));
        assert_eq!(jwt_expiry_ms(&padded), Some(12_000));
    }

    #[test]
    fn a_token_without_exp_is_not_valid() {
        assert_eq!(jwt_expiry_ms(&jwt(r#"{"iss":"dhan"}"#)), None);
        assert_eq!(jwt_expiry_ms("not-a-jwt"), None);
        assert_eq!(jwt_expiry_ms("a.b"), None);
        assert_eq!(jwt_expiry_ms("a.!!!.c"), None);
        assert_eq!(jwt_expiry_ms("a.b.c.d"), None);
        assert_eq!(token_info(&Secret::new("plain"), 0), TokenInfo::NONE);
    }

    #[test]
    fn validity_follows_exp() {
        let t = Secret::new(jwt(r#"{"exp":100}"#));
        assert_eq!(token_info(&t, 99_999), TokenInfo { valid: true, expires_at: Some(100_000) });
        assert_eq!(token_info(&t, 100_000), TokenInfo { valid: false, expires_at: Some(100_000) });
    }

    #[test]
    fn config_needs_a_client_id_and_reads_urls() {
        let dir = Path::new("/data");
        assert!(DhanConfig::from_lookup(dir, |_| None).is_none());
        let env: HashMap<&str, &str> = [(ENV_CLIENT_ID, " 1100 "), (ENV_REST_URL, "http://127.0.0.1:9/v2/")].into();
        let c = DhanConfig::from_lookup(dir, |k| env.get(k).map(|v| v.to_string())).unwrap();
        assert_eq!(c.client_id.expose(), "1100");
        assert!(c.env_token.is_none());
        assert_eq!(c.urls.rest, "http://127.0.0.1:9/v2");
        assert_eq!(c.urls.feed, DhanUrls::default().feed);
        assert_eq!(c.token_path(), Path::new("/data/secrets/dhan/token.json"), "outside every folder /data serves");
        let env: HashMap<&str, &str> = [(ENV_CLIENT_ID, "1100"), (ENV_SECRETS_DIR, "/var/lib/tradoor-secrets")].into();
        let c = DhanConfig::from_lookup(dir, |k| env.get(k).map(|v| v.to_string())).unwrap();
        assert_eq!(c.token_path(), Path::new("/var/lib/tradoor-secrets/dhan/token.json"));
        assert_eq!(c.dir, Path::new("/data/brokers/dhan"), "the instrument lists stay with the data");
        assert!(!format!("{c:?}").contains("1100"), "the client id stays out of Debug");
        assert!(c.auto_renew, "renewal is on unless turned off");
    }

    #[test]
    fn auto_renew_is_turned_off_by_the_environment() {
        for (value, on) in [("false", false), (" FALSE ", false), ("0", false), ("off", false), ("no", false), ("true", true), ("1", true), ("", true)] {
            let env: HashMap<&str, &str> = [(ENV_CLIENT_ID, "1100"), (ENV_AUTO_RENEW, value)].into();
            assert_eq!(DhanConfig::from_lookup(Path::new("/data"), |k| env.get(k).map(|v| v.to_string())).unwrap().auto_renew, on, "{value:?}");
        }
        assert!(flag_on(None));
    }

    #[test]
    fn a_saved_token_overrides_the_environment_and_is_private() {
        let dir = temp_dir("token");
        let env_token = jwt(r#"{"exp":1000}"#);
        let config = DhanConfig::new("1100", &env_token, &dir).unwrap();
        let store = config.tokens();
        assert_eq!(store.source(), TokenSource::Env);
        assert_eq!(store.info(0), TokenInfo { valid: true, expires_at: Some(1_000_000) });

        assert!(matches!(store.save(Secret::new("garbage"), 0), Err(BrokerError::Config(_))));
        assert!(matches!(store.save(Secret::new(jwt(r#"{"exp":1}"#)), 5_000), Err(BrokerError::Config(_))), "expired");
        assert_eq!(store.source(), TokenSource::Env, "a refused token changes nothing");

        let pasted = jwt(r#"{"exp":2000}"#);
        let info = store.save(Secret::new(format!(" {pasted}\n")), 0).unwrap();
        assert_eq!(info, TokenInfo { valid: true, expires_at: Some(2_000_000) });
        assert_eq!(store.current().unwrap().expose(), pasted);
        assert_eq!(store.source(), TokenSource::Saved);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(config.token_path()).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        // A fresh start reads it back, over the environment's.
        let again = config.tokens();
        assert_eq!(again.source(), TokenSource::Saved);
        assert_eq!(again.current().unwrap().expose(), pasted);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_token_saved_under_the_data_folder_is_moved_to_the_secrets_folder() {
        let dir = temp_dir("legacy");
        let config = DhanConfig::new("1100", "", &dir).unwrap();
        let pasted = jwt(r#"{"exp":4102444800}"#);
        let old = dir.join("brokers/dhan/token.json");
        std::fs::create_dir_all(old.parent().unwrap()).unwrap();
        std::fs::write(&old, format!(r#"{{"token":"{pasted}","savedAt":1}}"#)).unwrap();
        let store = config.tokens();
        assert_eq!(store.current().unwrap().expose(), pasted, "read from its new place");
        assert!(!old.exists(), "the copy /data could reach is gone");
        assert!(config.token_path().is_file());
        assert!(config.token_path().starts_with(dir.join("secrets")));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(config.token_path()).unwrap().permissions().mode() & 0o777, 0o600);
            assert_eq!(std::fs::metadata(config.token_path().parent().unwrap()).unwrap().permissions().mode() & 0o777, 0o700);
        }
        // Both there (an old version ran again): the secrets folder's wins, the old one goes.
        std::fs::write(&old, r#"{"token":"stale.stale.stale","savedAt":1}"#).unwrap();
        assert_eq!(config.tokens().current().unwrap().expose(), pasted);
        assert!(!old.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_token_for_another_client_or_with_odd_characters_is_refused() {
        let dir = temp_dir("client");
        let store = DhanConfig::new("1100000001", "", &dir).unwrap().tokens();
        let other = jwt(r#"{"exp":4102444800,"dhanClientId":"1100000002"}"#);
        assert!(matches!(store.save(Secret::new(other), 0), Err(BrokerError::Config(m)) if !m.contains("1100")), "and the reason names no id");
        // The auditor's: a token carrying URL metacharacters.
        let e = base64::engine::general_purpose::URL_SAFE_NO_PAD;
        let odd = format!("x&clientId=OTHER.{}.sig#frag", e.encode(r#"{"exp":4102444800}"#));
        assert!(matches!(store.save(Secret::new(odd), 0), Err(BrokerError::Config(_))));
        assert!(matches!(store.save(Secret::new(format!("{} x", jwt(r#"{"exp":4102444800}"#))), 0), Err(BrokerError::Config(_))), "an inner space");
        assert_eq!(store.source(), TokenSource::None, "nothing was saved");
        // Its own id, as a string or a number, and a token naming none: taken.
        assert!(store.save(Secret::new(jwt(r#"{"exp":4102444800,"dhanClientId":"1100000001"}"#)), 0).is_ok());
        assert!(store.save(Secret::new(jwt(r#"{"exp":4102444800,"dhanClientId":1100000001}"#)), 0).is_ok());
        assert!(store.save(Secret::new(jwt(r#"{"exp":4102444800}"#)), 0).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_token_that_runs_out_later_is_used() {
        let dir = temp_dir("later");
        let far = jwt(r#"{"exp":4102444800}"#);
        // Yesterday's pasted token is saved; today's is put in the environment and the server restarted.
        let store = DhanConfig::new("1100", "", &dir).unwrap().tokens();
        store.save(Secret::new(jwt(r#"{"exp":4000000000}"#)), 0).unwrap();
        let store = DhanConfig::new("1100", &far, &dir).unwrap().tokens();
        assert_eq!((store.current().unwrap().expose(), store.source()), (far.as_str(), TokenSource::Env));
        // A pasted one that runs out later wins again.
        let later = jwt(r#"{"exp":4200000000}"#);
        store.save(Secret::new(later.clone()), 0).unwrap();
        assert_eq!((store.current().unwrap().expose(), store.source()), (later.as_str(), TokenSource::Saved));
        // An expired environment token never wins over a valid saved one, nor junk.
        let store = DhanConfig::new("1100", &jwt(r#"{"exp":1}"#), &dir).unwrap().tokens();
        assert_eq!(store.source(), TokenSource::Saved);
        let store = DhanConfig::new("1100", "junk", &dir).unwrap().tokens();
        assert_eq!(store.source(), TokenSource::Saved);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn no_token_at_all() {
        let dir = temp_dir("none");
        let store = DhanConfig::new("1100", "  ", &dir).unwrap().tokens();
        assert_eq!(store.source(), TokenSource::None);
        assert_eq!(store.info(0), TokenInfo::NONE);
    }
}
