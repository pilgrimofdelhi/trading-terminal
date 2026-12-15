//! An estimate of what an Indian equity trade costs besides its price:
//! brokerage, STT, the exchange's transaction charge, SEBI's fee, GST,
//! stamp duty and the depository's charge on a delivery sale. The figures
//! are a **documented, configurable estimate** (docs/phase-d/design.md), not
//! a contract note: `{data}/journal/charges.json` may set any of them (the
//! rest keep these defaults), as percent of turnover unless named otherwise.
//!
//! | Charge | Intraday (MIS) | Delivery (CNC, MTF, a carried MIS) |
//! |---|---|---|
//! | Brokerage, per executed order | 0.03%, at most ₹20 | 0.03%, at most ₹20 |
//! | STT | 0.025% on the sell | 0.1% on the buy and the sell |
//! | Exchange transaction (NSE) | 0.00297% both sides | 0.00297% both sides |
//! | SEBI fee | ₹10 a crore (0.0001%) both sides | same |
//! | GST | 18% of brokerage + exchange + SEBI | same |
//! | Stamp duty | 0.003% on the buy | 0.015% on the buy |
//! | DP charge | – | ₹12.50 + GST per stock per day sold |
//!
//! A position carried MIS→MTF is delivery throughout: once converted, its
//! buy settles as delivery (STT and stamp at delivery rates).

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

/// The rates; percents are of turnover.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ChargesModel {
    pub brokerage_pct: f64,
    /// The most brokerage one executed order pays (₹).
    pub brokerage_cap: f64,
    pub delivery_brokerage_pct: f64,
    pub delivery_brokerage_cap: f64,
    pub stt_intraday_sell_pct: f64,
    pub stt_delivery_pct: f64,
    pub exchange_pct: f64,
    /// ₹ per crore of turnover.
    pub sebi_per_crore: f64,
    pub gst_pct: f64,
    pub stamp_intraday_pct: f64,
    pub stamp_delivery_pct: f64,
    /// ₹ per stock per day a delivery sale happens, before GST.
    pub dp_per_sell: f64,
}

impl Default for ChargesModel {
    fn default() -> Self {
        Self {
            brokerage_pct: 0.03,
            brokerage_cap: 20.0,
            delivery_brokerage_pct: 0.03,
            delivery_brokerage_cap: 20.0,
            stt_intraday_sell_pct: 0.025,
            stt_delivery_pct: 0.1,
            exchange_pct: 0.00297,
            sebi_per_crore: 10.0,
            gst_pct: 18.0,
            stamp_intraday_pct: 0.003,
            stamp_delivery_pct: 0.015,
            dp_per_sell: 12.5,
        }
    }
}

/// One executed order of a trade: its fills summed.
#[derive(Clone, Debug, PartialEq)]
pub struct OrderFill {
    pub buy: bool,
    pub qty: f64,
    pub price: f64,
    /// The IST day it executed (`YYYYMMDD` or any key of a day): one DP charge per day sold.
    pub day: String,
}

/// What one trade paid, ₹, each rounded to the paisa.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Charges {
    pub brokerage: f64,
    pub stt: f64,
    pub exchange: f64,
    pub sebi: f64,
    pub gst: f64,
    pub stamp: f64,
    pub dp: f64,
    pub total: f64,
}

fn paise(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

impl ChargesModel {
    /// The charges of a trade's orders; `delivery` for CNC, MTF or a carried MIS.
    pub fn estimate(&self, orders: &[OrderFill], delivery: bool) -> Charges {
        let mut c = Charges::default();
        let mut sell_days = BTreeSet::new();
        for o in orders {
            let turnover = o.qty * o.price;
            if !(turnover.is_finite() && turnover > 0.0) {
                continue;
            }
            let (bpct, bcap) = if delivery { (self.delivery_brokerage_pct, self.delivery_brokerage_cap) } else { (self.brokerage_pct, self.brokerage_cap) };
            c.brokerage += (turnover * bpct / 100.0).min(bcap);
            c.exchange += turnover * self.exchange_pct / 100.0;
            c.sebi += turnover * self.sebi_per_crore / 1e7;
            c.stt += match (delivery, o.buy) {
                (true, _) => turnover * self.stt_delivery_pct / 100.0,
                (false, false) => turnover * self.stt_intraday_sell_pct / 100.0,
                (false, true) => 0.0,
            };
            if o.buy {
                c.stamp += turnover * if delivery { self.stamp_delivery_pct } else { self.stamp_intraday_pct } / 100.0;
            } else if delivery {
                sell_days.insert(o.day.clone());
            }
        }
        let dp = self.dp_per_sell * sell_days.len() as f64;
        c.gst = (c.brokerage + c.exchange + c.sebi + dp) * self.gst_pct / 100.0;
        c.dp = dp;
        c.brokerage = paise(c.brokerage);
        c.stt = paise(c.stt);
        c.exchange = paise(c.exchange);
        c.sebi = paise(c.sebi);
        c.gst = paise(c.gst);
        c.stamp = paise(c.stamp);
        c.dp = paise(c.dp);
        c.total = paise(c.brokerage + c.stt + c.exchange + c.sebi + c.gst + c.stamp + c.dp);
        c
    }

    /// The model with `{data}/journal/charges.json`'s fields over the defaults.
    pub fn read(path: &std::path::Path) -> Self {
        std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }
}

/// Fills grouped into orders by `key` (the broker's order id; a paper fill is its own order).
pub fn orders_of<'a>(fills: impl IntoIterator<Item = (&'a str, OrderFill)>) -> Vec<OrderFill> {
    let mut by: BTreeMap<&str, OrderFill> = BTreeMap::new();
    let mut order: Vec<&str> = Vec::new();
    for (key, f) in fills {
        match by.get_mut(key) {
            Some(o) if o.buy == f.buy => {
                let qty = o.qty + f.qty;
                o.price = (o.price * o.qty + f.price * f.qty) / qty;
                o.qty = qty;
            }
            Some(_) => {}
            None => {
                order.push(key);
                by.insert(key, f);
            }
        }
    }
    order.into_iter().filter_map(|k| by.remove(k)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn o(buy: bool, qty: f64, price: f64, day: &str) -> OrderFill {
        OrderFill { buy, qty, price, day: day.into() }
    }

    #[test]
    fn intraday_round_trip_by_hand() {
        // Buy 100 @ 1000, sell 100 @ 1010: turnover 1,00,000 and 1,01,000.
        let c = ChargesModel::default().estimate(&[o(true, 100.0, 1000.0, "d1"), o(false, 100.0, 1010.0, "d1")], false);
        // Brokerage: 0.03% = 30 and 30.3, each capped at 20 → 40.
        assert_eq!(c.brokerage, 40.0);
        // STT: 0.025% of the sell 1,01,000 = 25.25.
        assert_eq!(c.stt, 25.25);
        // Exchange: 0.00297% of 2,01,000 = 5.9697 → 5.97.
        assert_eq!(c.exchange, 5.97);
        // SEBI: 2,01,000 × 10 / 1e7 = 0.201 → 0.2.
        assert_eq!(c.sebi, 0.2);
        // GST: 18% of (40 + 5.9697 + 0.201) = 8.31 (8.3107).
        assert_eq!(c.gst, 8.31);
        // Stamp: 0.003% of the buy 1,00,000 = 3.
        assert_eq!(c.stamp, 3.0);
        assert_eq!(c.dp, 0.0);
        assert_eq!(c.total, 82.73);
    }

    #[test]
    fn delivery_pays_stt_both_sides_stamp_and_one_dp_per_day_sold() {
        let c = ChargesModel::default().estimate(&[o(true, 10.0, 500.0, "d1"), o(false, 5.0, 520.0, "d2"), o(false, 5.0, 540.0, "d2")], true);
        // Brokerage 0.03%: 1.5 + 0.78 + 0.81 = 3.09 (none reaches the cap).
        assert_eq!(c.brokerage, 3.09);
        // STT 0.1% of 5000 + 2600 + 2700 = 10.3.
        assert_eq!(c.stt, 10.3);
        // Stamp 0.015% of the buy 5000 = 0.75.
        assert_eq!(c.stamp, 0.75);
        // One DP charge: both sales on d2.
        assert_eq!(c.dp, 12.5);
        let gst = (3.09 + 10300.0 * 0.00297 / 100.0 + 10300.0 * 10.0 / 1e7 + 12.5) * 0.18;
        assert_eq!(c.gst, paise(gst));
    }

    #[test]
    fn the_model_reads_partial_overrides() {
        let dir = std::env::temp_dir().join(format!("stonky-charges-{}-{}", std::process::id(), tradoor_store::now_ms()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("charges.json");
        std::fs::write(&p, r#"{"brokerageCap": 0, "dpPerSell": 15.93}"#).unwrap();
        let m = ChargesModel::read(&p);
        assert_eq!((m.brokerage_cap, m.dp_per_sell, m.stt_delivery_pct), (0.0, 15.93, 0.1));
        assert_eq!(ChargesModel::read(&dir.join("none.json")), ChargesModel::default());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn fills_of_one_order_are_one_order() {
        let got = orders_of([("a", o(true, 10.0, 100.0, "d")), ("a", o(true, 30.0, 104.0, "d")), ("b", o(false, 40.0, 110.0, "d"))]);
        assert_eq!(got, vec![o(true, 40.0, 103.0, "d"), o(false, 40.0, 110.0, "d")]);
    }
}
