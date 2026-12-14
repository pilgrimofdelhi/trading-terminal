//! A broker's settings and its access token.
//!
//! Dhan's token lasts a day and is pasted in the UI. One pasted is saved to
//! `{data}/brokers/dhan/token.json`, readable by this user alone (0600), and
//! wins over `TRADOOR_DHAN_ACCESS_TOKEN`. When it runs out is read from the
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
    /// `{data}/brokers/dhan`: the token, the instrument lists.
    pub dir: PathBuf,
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
        })
    }

    /// From `TRADOOR_DHAN_*`, read through `lookup` (tests pass a map).
    pub fn from_lookup(data_dir: &Path, lookup: impl Fn(&str) -> Option<String>) -> Option<Self> {
        let id = lookup(ENV_CLIENT_ID).unwrap_or_default();
        let token = lookup(ENV_ACCESS_TOKEN).unwrap_or_default();
        Some(Self::new(&id, &token, data_dir)?.with_urls(DhanUrls::from_lookup(&lookup)))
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
        self.dir.join("token.json")
    }

    /// The token store: the saved token if there is one, else the environment's.
    pub fn tokens(&self) -> TokenStore {
        TokenStore::load(self.token_path(), self.env_token.clone())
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
        Self { path, env, saved: RwLock::new(saved) }
    }

    /// The token to use: the saved one, else the environment's.
    pub fn current(&self) -> Option<Secret> {
        self.saved.read().ok().and_then(|s| s.clone()).or_else(|| self.env.clone())
    }

    pub fn source(&self) -> TokenSource {
        if self.saved.read().is_ok_and(|s| s.is_some()) {
            TokenSource::Saved
        } else if self.env.is_some() {
            TokenSource::Env
        } else {
            TokenSource::None
        }
    }

    pub fn info(&self, now_ms: i64) -> TokenInfo {
        self.current().map_or(TokenInfo::NONE, |t| token_info(&t, now_ms))
    }

    /// Saves a new token (mode 0600) and uses it from now on. Refused unless
    /// it is a JWT with an `exp` claim that has not passed.
    pub fn save(&self, token: Secret, now_ms: i64) -> Result<TokenInfo> {
        let token = Secret::new(token.expose().trim());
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

/// Writes `bytes` to `path` readable by this user only, replacing it whole.
fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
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
    f.write_all(bytes)?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&tmp, path)
}

/// The `exp` claim of a JWT, as epoch milliseconds, read without verifying
/// the signature. `None` when it is not a JWT or carries no `exp`.
pub fn jwt_expiry_ms(token: &str) -> Option<i64> {
    let mut parts = token.trim().split('.');
    let (_header, payload, _sig) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() {
        return None;
    }
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(payload.trim_end_matches('=')).ok()?;
    let claims: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    let exp = claims.get("exp")?;
    let secs = exp.as_i64().or_else(|| exp.as_f64().map(|f| f as i64))?;
    secs.checked_mul(1000)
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
        let dir = std::env::temp_dir().join(format!("tradoor-brokers-{name}-{}-{}", std::process::id(), crate::now_ms()));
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
        assert_eq!(c.token_path(), Path::new("/data/brokers/dhan/token.json"));
        assert!(!format!("{c:?}").contains("1100"), "the client id stays out of Debug");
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
    fn no_token_at_all() {
        let dir = temp_dir("none");
        let store = DhanConfig::new("1100", "  ", &dir).unwrap().tokens();
        assert_eq!(store.source(), TokenSource::None);
        assert_eq!(store.info(0), TokenInfo::NONE);
    }
}
