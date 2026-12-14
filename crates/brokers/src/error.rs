//! What can go wrong with a broker. Messages never carry a token or client id.

/// An error from a broker or an adapter.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum BrokerError {
    /// The token was refused; `expired` when it ran out rather than being wrong.
    #[error("broker refused the token{}", if *.expired { " (expired)" } else { "" })]
    Auth { expired: bool },
    /// Asked too often: try again in `retry_ms`.
    #[error("rate limited; retry in {retry_ms} ms")]
    RateLimited { retry_ms: u64 },
    /// The broker, or this adapter, does not do this.
    #[error("{0} is not supported by this broker")]
    Unsupported(&'static str),
    #[error("not found: {0}")]
    NotFound(String),
    /// The broker answered with an error of its own.
    #[error("broker error {status} {code}: {msg}")]
    Upstream { status: u16, code: String, msg: String },
    /// The broker could not be reached.
    #[error("network: {0}")]
    Network(String),
    /// The broker's answer could not be read.
    #[error("decode: {0}")]
    Decode(String),
    /// Local setup: a token that is not one, a file that could not be written.
    #[error("config: {0}")]
    Config(String),
}

impl BrokerError {
    /// Worth asking again later, as it is.
    pub fn is_transient(&self) -> bool {
        matches!(self, Self::RateLimited { .. } | Self::Network(_)) || matches!(self, Self::Upstream { status, .. } if *status >= 500)
    }
}

pub type Result<T, E = BrokerError> = std::result::Result<T, E>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_read_plainly() {
        assert_eq!(BrokerError::Auth { expired: true }.to_string(), "broker refused the token (expired)");
        assert_eq!(BrokerError::Unsupported("orders").to_string(), "orders is not supported by this broker");
        assert!(BrokerError::Upstream { status: 503, code: "DH-0".into(), msg: "down".into() }.is_transient());
        assert!(!BrokerError::Auth { expired: false }.is_transient());
    }
}
