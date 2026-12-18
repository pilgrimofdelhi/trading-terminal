//! The charges model lives in `tradoor_engine::charges` (pure, shared with
//! Edge Lab's backtests); the server reads the owner's overrides from
//! `{data}/journal/charges.json` here.

pub use tradoor_engine::charges::{orders_of, Charges, ChargesModel, OrderFill};

/// The model with `{data}/journal/charges.json`'s fields over the defaults.
pub fn read(path: &std::path::Path) -> ChargesModel {
    std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_model_reads_partial_overrides() {
        let dir = std::env::temp_dir().join(format!("stonky-charges-{}-{}", std::process::id(), tradoor_store::now_ms()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("charges.json");
        std::fs::write(&p, r#"{"brokerageCap": 0, "dpPerSell": 15.93}"#).unwrap();
        let m = read(&p);
        assert_eq!((m.brokerage_cap, m.dp_per_sell, m.stt_delivery_pct), (0.0, 15.93, 0.1));
        assert_eq!(read(&dir.join("none.json")), ChargesModel::default());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
