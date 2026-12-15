//! Dhan's account, read only: the answers of `GET /fundlimit`, `/positions`,
//! `/holdings`, `/orders` and `/trades` as `Funds`, `Position`s, `Holding`s,
//! `BookOrder`s and `Trade`s. docs/brokers/dhan-api.md §6.
//!
//! Read leniently: every answer is parsed as JSON values, not structs, so a
//! missing field reads as zero or nothing, a number sent as a string still
//! reads, and an unknown enum value keeps going. The wire's spellings are
//! Dhan's own: `availabelBalance` and `receiveableAmount` (typos on the wire,
//! verified), holdings' `mtf_qty`/`mtf_t1_qty` (snake case among camel case).
//! Times are IST wall-clock strings (`2026-12-14 09:20:31`), read to epoch ms.
//!
//! A security id becomes the terminal's market through the instrument list
//! (`market`, a lookup the adapter gives): `NSE_EQ:2885` → `index:RELIANCE_NS`,
//! a BSE equity → `index:…_BO`. Holdings say `exchange: "ALL"` with the NSE
//! security id. An id the list does not know keeps its symbol, market `None`.
//!
//! Nothing here sends anything; nothing anywhere in this module changes the
//! account. Neither amounts nor ids are logged.

use serde_json::Value;

use super::rest::ist_datetime_ms;
use crate::error::{BrokerError, Result};
use crate::types::{BookOrder, Funds, Holding, OrderKind, Position, PositionSide, Product, Side, Trade};

/// The terminal's market of a row: its segment (`NSE_EQ`), security id and
/// trading symbol, to the market (`index:RELIANCE_NS`) when known.
pub type Lookup<'a> = &'a dyn Fn(&str, &str, &str) -> Option<String>;

fn get<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
    v.get(key).filter(|x| !x.is_null())
}

/// A number, sent as one or as a string; `None` when absent or not a finite number.
fn opt_num(v: &Value, key: &str) -> Option<f64> {
    let x = get(v, key)?;
    let n = match x {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse::<f64>().ok(),
        Value::Bool(b) => Some(f64::from(u8::from(*b))),
        _ => None,
    }?;
    n.is_finite().then_some(n)
}

fn num(v: &Value, key: &str) -> f64 {
    opt_num(v, key).unwrap_or(0.0)
}

/// The first of `keys` present as a number.
fn num_of(v: &Value, keys: &[&str]) -> f64 {
    keys.iter().find_map(|k| opt_num(v, k)).unwrap_or(0.0)
}

fn int(v: &Value, key: &str) -> i64 {
    opt_num(v, key).map_or(0, |n| n.round() as i64)
}

/// A text field, a number given where text was meant read as text; `None`
/// when absent, empty or `NA`.
fn opt_text(v: &Value, key: &str) -> Option<String> {
    let s = match get(v, key)? {
        Value::String(s) => s.trim().to_string(),
        Value::Number(n) => n.to_string(),
        _ => return None,
    };
    (!s.is_empty() && !s.eq_ignore_ascii_case("NA") && !s.eq_ignore_ascii_case("null")).then_some(s)
}

fn text(v: &Value, key: &str) -> String {
    opt_text(v, key).unwrap_or_default()
}

/// A time: an IST `YYYY-MM-DD HH:MM:SS` string, or epoch seconds or ms as a
/// number. Placeholder dates before 2000 (`0001-01-01`) read as none.
pub fn time_of(v: &Value, key: &str) -> Option<i64> {
    let ms = match get(v, key)? {
        Value::Number(n) => {
            let n = n.as_f64()?;
            if n > 1e12 { n as i64 } else { (n * 1000.0) as i64 }
        }
        Value::String(s) => ist_datetime_ms(s)?,
        _ => return None,
    };
    // 2000-01-01.
    (ms >= 946_684_800_000).then_some(ms)
}

fn first_time(v: &Value, keys: &[&str]) -> Option<i64> {
    keys.iter().find_map(|k| time_of(v, k))
}

/// The rows of a list answer: an array, or one under `data`. An object that
/// is neither is an error.
pub fn rows(body: &str) -> Result<Vec<Value>> {
    let v: Value = serde_json::from_str(body).map_err(|e| BrokerError::Decode(format!("account answer: {e}")))?;
    let list = match v {
        Value::Array(a) => a,
        Value::Object(mut o) => match o.remove("data") {
            Some(Value::Array(a)) => a,
            Some(Value::Null) | None if o.is_empty() => Vec::new(),
            _ => return Err(BrokerError::Decode("account answer: not a list".into())),
        },
        Value::Null => Vec::new(),
        _ => return Err(BrokerError::Decode("account answer: not a list".into())),
    };
    Ok(list.into_iter().filter(Value::is_object).collect())
}

/// `NSE` of `NSE_EQ`, `BSE` of `BSE_FNO`, `MCX` of `MCX_COMM`.
pub fn exchange_of(segment: &str) -> String {
    let s = segment.trim();
    if s.eq_ignore_ascii_case("IDX_I") {
        return "IDX".into();
    }
    s.split('_').next().unwrap_or(s).to_ascii_uppercase()
}

/// Dhan's product type. Cover and bracket orders are intraday; an unknown one reads as intraday.
pub fn product_of(raw: &str) -> Product {
    match raw.trim().to_ascii_uppercase().as_str() {
        "CNC" | "C" => Product::Cnc,
        "MARGIN" | "NRML" | "M" => Product::Margin,
        "MTF" | "F" => Product::Mtf,
        _ => Product::Intraday,
    }
}

pub fn side_of(raw: &str) -> Option<Side> {
    match raw.trim().to_ascii_uppercase().as_str() {
        "BUY" | "B" => Some(Side::Buy),
        "SELL" | "S" => Some(Side::Sell),
        _ => None,
    }
}

pub fn kind_of(raw: &str) -> Option<OrderKind> {
    match raw.trim().to_ascii_uppercase().replace('-', "_").as_str() {
        "LIMIT" | "LMT" => Some(OrderKind::Limit),
        "MARKET" | "MKT" => Some(OrderKind::Market),
        "STOP_LOSS" | "SL" => Some(OrderKind::Sl),
        "STOP_LOSS_MARKET" | "SLM" | "SL_M" => Some(OrderKind::SlM),
        _ => None,
    }
}

/// Dhan's order status in the terminal's words: `TRANSIT` is `pending` (on its
/// way to the exchange), `PENDING` is `open` (resting there), `PART_TRADED`
/// is `partial`; others lower-cased. Case is ignored (the order stream sends
/// `Cancelled`).
pub fn status_of(raw: &str) -> String {
    let up = raw.trim().to_ascii_uppercase().replace([' ', '-'], "_");
    match up.as_str() {
        "TRANSIT" => "pending".into(),
        "PENDING" | "CONFIRM" | "OPEN" => "open".into(),
        "PART_TRADED" | "PARTIALLY_TRADED" | "PARTIAL" => "partial".into(),
        "TRADED" | "COMPLETE" | "FILLED" => "traded".into(),
        "CANCELLED" | "CANCELED" => "cancelled".into(),
        "REJECTED" => "rejected".into(),
        "EXPIRED" => "expired".into(),
        "TRIGGERED" => "triggered".into(),
        "CLOSED" => "closed".into(),
        "" => "unknown".into(),
        other => other.to_ascii_lowercase(),
    }
}

/// `GET /fundlimit`.
pub fn funds(body: &str) -> Result<Funds> {
    let v: Value = serde_json::from_str(body).map_err(|e| BrokerError::Decode(format!("fund limits: {e}")))?;
    if !v.is_object() {
        return Err(BrokerError::Decode("fund limits: not an object".into()));
    }
    Ok(Funds {
        // The typo is Dhan's, on the wire; the right spelling read too, should they fix it.
        available: num_of(&v, &["availabelBalance", "availableBalance"]),
        used: num(&v, "utilizedAmount"),
        collateral: num(&v, "collateralAmount"),
        withdrawable: num(&v, "withdrawableBalance"),
        sod_limit: num(&v, "sodLimit"),
        receivable: num_of(&v, &["receiveableAmount", "receivableAmount"]),
        blocked_payout: num(&v, "blockedPayoutAmount"),
    })
}

/// A row's market: by its segment and security id, else (an equity) by its symbol.
fn market_of(row: &Value, segment: &str, market: Lookup<'_>) -> Option<String> {
    market(segment, &text(row, "securityId"), &text(row, "tradingSymbol"))
}

/// `GET /positions`.
pub fn positions(body: &str, market: Lookup<'_>) -> Result<Vec<Position>> {
    Ok(rows(body)?
        .iter()
        .map(|p| {
            let segment = text(p, "exchangeSegment");
            let qty = int(p, "netQty");
            let side = match text(p, "positionType").to_ascii_uppercase().as_str() {
                "LONG" => PositionSide::Long,
                "SHORT" => PositionSide::Short,
                "CLOSED" => PositionSide::Closed,
                _ if qty > 0 => PositionSide::Long,
                _ if qty < 0 => PositionSide::Short,
                _ => PositionSide::Closed,
            };
            let (buy_avg, sell_avg) = (num(p, "buyAvg"), num(p, "sellAvg"));
            let cost = num(p, "costPrice");
            let avg_price = if cost > 0.0 {
                cost
            } else if qty > 0 {
                buy_avg
            } else if qty < 0 {
                sell_avg
            } else {
                0.0
            };
            let (cf_buy, cf_sell) = (int(p, "carryForwardBuyQty"), int(p, "carryForwardSellQty"));
            Position {
                market: market_of(p, &segment, market),
                symbol: text(p, "tradingSymbol"),
                exchange: exchange_of(&segment),
                product: product_of(&text(p, "productType")),
                side,
                qty,
                buy_qty: int(p, "buyQty"),
                sell_qty: int(p, "sellQty"),
                buy_avg,
                sell_avg,
                avg_price,
                realised: num(p, "realizedProfit"),
                unrealised: num(p, "unrealizedProfit"),
                carry_forward: cf_buy != 0 || cf_sell != 0,
                carry_qty: cf_buy - cf_sell,
                day_buy_qty: int(p, "dayBuyQty"),
                day_sell_qty: int(p, "daySellQty"),
                day_buy_value: num(p, "dayBuyValue"),
                day_sell_value: num(p, "daySellValue"),
            }
        })
        .collect())
}

/// `GET /holdings`. `exchange` is `ALL` for a holding tradable on both, with
/// the NSE security id. Dhan may answer an empty list with `DH-907` instead
/// of `[]`: the caller reads that error as no holdings.
pub fn holdings(body: &str, market: Lookup<'_>) -> Result<Vec<Holding>> {
    Ok(rows(body)?
        .iter()
        .map(|h| {
            let exchange = text(h, "exchange").to_ascii_uppercase();
            let segment = if exchange == "BSE" { "BSE_EQ" } else { "NSE_EQ" };
            let dp = int(h, "dpQty");
            let t1 = int(h, "t1Qty");
            let qty = opt_num(h, "totalQty").map_or(dp + t1, |q| q.round() as i64);
            Holding {
                market: market_of(h, segment, market),
                symbol: text(h, "tradingSymbol"),
                exchange: if exchange.is_empty() { "NSE".into() } else { exchange },
                isin: opt_text(h, "isin"),
                qty,
                dp_qty: dp,
                t1_qty: t1,
                mtf_qty: int(h, "mtf_qty"),
                mtf_t1_qty: int(h, "mtf_t1_qty"),
                available_qty: int(h, "availableQty"),
                collateral_qty: int(h, "collateralQty"),
                avg_price: num(h, "avgCostPrice"),
                ltp: opt_num(h, "lastTradedPrice").filter(|p| *p > 0.0),
            }
        })
        .collect())
}

/// `GET /orders`. A row with no side it can read is left out.
pub fn orders(body: &str, market: Lookup<'_>) -> Result<Vec<BookOrder>> {
    Ok(rows(body)?
        .iter()
        .filter_map(|o| {
            let segment = text(o, "exchangeSegment");
            let side = side_of(&text(o, "transactionType"))?;
            let qty = int(o, "quantity");
            let filled = opt_num(o, "filledQty").map_or(0, |n| n.round() as i64);
            let remaining = opt_num(o, "remainingQuantity").map_or((qty - filled).max(0), |n| n.round() as i64);
            let created = first_time(o, &["createTime", "exchangeTime", "updateTime"]);
            let error = opt_text(o, "omsErrorDescription").or_else(|| opt_text(o, "omsErrorCode")).filter(|e| !e.eq_ignore_ascii_case("null"));
            Some(BookOrder {
                id: text(o, "orderId"),
                market: market_of(o, &segment, market),
                symbol: text(o, "tradingSymbol"),
                exchange: exchange_of(&segment),
                side,
                qty,
                filled_qty: filled,
                remaining_qty: remaining,
                price: num(o, "price"),
                trigger_price: num(o, "triggerPrice"),
                avg_price: num(o, "averageTradedPrice"),
                kind: kind_of(&text(o, "orderType")),
                product: product_of(&text(o, "productType")),
                validity: text(o, "validity"),
                status: status_of(&text(o, "orderStatus")),
                time_ms: created,
                updated_ms: first_time(o, &["updateTime", "exchangeTime"]).or(created),
                error,
                tag: opt_text(o, "correlationId"),
            })
        })
        .collect())
}

/// `GET /trades`. The id is the exchange's trade id; a row without one gets
/// one made of its order id, time and size, so it is still kept once.
pub fn trades(body: &str, market: Lookup<'_>) -> Result<Vec<Trade>> {
    Ok(rows(body)?
        .iter()
        .filter_map(|t| {
            let segment = text(t, "exchangeSegment");
            let side = side_of(&text(t, "transactionType"))?;
            let order_id = text(t, "orderId");
            let time_ms = first_time(t, &["exchangeTime", "updateTime", "createTime"]);
            let qty = int(t, "tradedQuantity");
            let price = num(t, "tradedPrice");
            let id = opt_text(t, "exchangeTradeId").unwrap_or_else(|| format!("{order_id}:{}:{qty}:{price}", time_ms.unwrap_or(0)));
            Some(Trade {
                id,
                order_id,
                market: market_of(t, &segment, market),
                symbol: text(t, "tradingSymbol"),
                exchange: exchange_of(&segment),
                side,
                qty,
                price,
                product: product_of(&text(t, "productType")),
                time_ms,
            })
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(segment: &str, id: &str, _symbol: &str) -> Option<String> {
        match (segment, id) {
            ("NSE_EQ", "2885") => Some("index:RELIANCE_NS".into()),
            ("BSE_EQ", "500325") => Some("index:RELIANCE_BO".into()),
            _ => None,
        }
    }

    #[test]
    fn numbers_read_as_numbers_or_strings() {
        let v: Value = serde_json::from_str(r#"{"a":1.5,"b":"2.25","c":"x","d":null,"e":"NA","f":7}"#).unwrap();
        assert_eq!((num(&v, "a"), num(&v, "b"), num(&v, "c"), num(&v, "d"), num(&v, "zz")), (1.5, 2.25, 0.0, 0.0, 0.0));
        assert_eq!(int(&v, "b"), 2);
        assert_eq!(opt_text(&v, "e"), None);
        assert_eq!(opt_text(&v, "f").as_deref(), Some("7"));
    }

    #[test]
    fn statuses_products_sides_and_kinds() {
        for (raw, want) in [("TRANSIT", "pending"), ("PENDING", "open"), ("PART_TRADED", "partial"), ("TRADED", "traded"), ("Cancelled", "cancelled"), ("REJECTED", "rejected"), ("EXPIRED", "expired"), ("TRIGGERED", "triggered"), ("SOMETHING_NEW", "something_new")] {
            assert_eq!(status_of(raw), want, "{raw}");
        }
        assert_eq!(product_of("CNC"), Product::Cnc);
        assert_eq!(product_of("INTRADAY"), Product::Intraday);
        assert_eq!(product_of("MARGIN"), Product::Margin);
        assert_eq!(product_of("mtf"), Product::Mtf);
        assert_eq!(product_of("BO"), Product::Intraday);
        assert_eq!(side_of("SELL"), Some(Side::Sell));
        assert_eq!(side_of("?"), None);
        assert_eq!(kind_of("STOP_LOSS_MARKET"), Some(OrderKind::SlM));
        assert_eq!(kind_of("STOP_LOSS"), Some(OrderKind::Sl));
        assert_eq!(kind_of("MARKET"), Some(OrderKind::Market));
        assert_eq!(exchange_of("BSE_EQ"), "BSE");
        assert_eq!(exchange_of("MCX_COMM"), "MCX");
    }

    #[test]
    fn times_are_ist_and_placeholders_are_none() {
        let v: Value = serde_json::from_str(r#"{"a":"2026-12-14 09:20:31","b":"0001-01-01 00:00:00","c":"NA","d":1797300000}"#).unwrap();
        // 09:20:31 IST = 03:50:31 UTC.
        let day = tradoor_core::time::days_from_civil(2026, 12, 14) * 86_400_000;
        assert_eq!(time_of(&v, "a"), Some(day + (3 * 3600 + 50 * 60 + 31) * 1000));
        assert_eq!((time_of(&v, "b"), time_of(&v, "c")), (None, None));
        assert_eq!(time_of(&v, "d"), Some(1_797_300_000_000));
    }

    #[test]
    fn list_answers_in_any_wrapper() {
        assert!(rows("[]").unwrap().is_empty());
        assert_eq!(rows(r#"{"data":[{"a":1},2]}"#).unwrap().len(), 1);
        assert!(rows(r#"{"errorCode":"DH-907"}"#).is_err());
        assert!(rows("nope").is_err());
    }

    #[test]
    fn unknown_ids_keep_their_symbol() {
        let body = r#"[{"tradingSymbol":"NEWCO","securityId":"999999","exchangeSegment":"NSE_EQ","productType":"CNC","positionType":"LONG","netQty":"3","buyQty":3,"buyAvg":"10.5","costPrice":10.5}]"#;
        let p = &positions(body, &known).unwrap()[0];
        assert_eq!((p.market.as_deref(), p.symbol.as_str(), p.qty, p.avg_price), (None, "NEWCO", 3, 10.5));
    }
}
