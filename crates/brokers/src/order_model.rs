//! One order ticket for every broker (docs/brokers/order-fields.md).
//!
//! The chart's order ticket fills in a [`TicketOrder`]: the fields Dhan and
//! Zerodha Kite share, named for what they mean (an intraday product, a stop
//! order) rather than in either broker's words, plus an optional bracket (a
//! stop-loss and a target) and a bag of broker-only extras. Each broker is
//! then a pure mapping from it:
//!
//! - [`to_dhan`]: Dhan v2 `POST /v2/orders` (or `/v2/super/orders` for a
//!   bracket on a limit or market entry) — docs/brokers/dhan-api.md §7;
//! - [`to_kite`]: Kite Connect v3 `POST /orders/{variety}` (form fields), with
//!   a bracket placed after the fill as exit orders (a GTT two-leg for
//!   delivery) — pykiteconnect `connect.py` and the Kite docs;
//! - the paper broker takes the same model through `/api/trade/orders`.
//!
//! Nothing here sends anything: these are payloads, tested against golden
//! JSON. Real orders arrive in Phase E with a static-IP server (Dhan's order
//! APIs need a whitelisted IP); enabling a broker is writing its adapter's
//! `Orders` with these payloads.

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

/// Which broker a ticket is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TicketBroker {
    /// Stonky's paper broker (Trade Plan's paper trading service).
    Paper,
    Dhan,
    Zerodha,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TicketSide {
    Buy,
    Sell,
}

/// What the position is: squared off the same day, kept as shares, or kept
/// with the broker funding part of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TicketProduct {
    /// Dhan `INTRADAY`, Kite `MIS`.
    Intraday,
    /// Dhan `CNC`, Kite `CNC`.
    Delivery,
    /// Margin trading facility: Dhan `MTF`, Kite `MTF`.
    Mtf,
}

/// How the order is priced.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TicketType {
    Market,
    Limit,
    /// A market order once the trigger trades: Dhan `STOP_LOSS_MARKET`, Kite `SL-M`.
    Stop,
    /// A limit order once the trigger trades: Dhan `STOP_LOSS`, Kite `SL`.
    StopLimit,
}

impl TicketType {
    pub fn needs_price(self) -> bool {
        matches!(self, TicketType::Limit | TicketType::StopLimit)
    }

    pub fn needs_trigger(self) -> bool {
        matches!(self, TicketType::Stop | TicketType::StopLimit)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TicketValidity {
    #[default]
    Day,
    /// Immediate or cancel.
    Ioc,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Exchange {
    #[serde(rename = "NSE")]
    Nse,
    #[serde(rename = "BSE")]
    Bse,
}

/// The instrument as each broker names it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TicketInstrument {
    /// Stonky's market id, `index:RELIANCE_NS`.
    pub market: String,
    pub exchange: Exchange,
    /// The exchange's trading symbol, `RELIANCE` (Kite's `tradingsymbol`).
    pub symbol: String,
    /// Dhan's `securityId` (`2885` for RELIANCE), from its instrument list.
    #[serde(default)]
    pub security_id: Option<String>,
    /// Price step, rupees (0.05 for most NSE stocks; 0.01 under ₹1 or for some).
    pub tick: f64,
    /// Shares a lot (1 for cash equity).
    pub lot: u32,
}

/// A stop-loss and a target for the position the order opens, in prices.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Bracket {
    #[serde(default)]
    pub stop_loss: Option<f64>,
    #[serde(default)]
    pub target: Option<f64>,
}

/// After-market order timing, Dhan's `amoTime`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DhanAmoTime {
    PreOpen,
    Open,
    #[serde(rename = "OPEN_30")]
    Open30,
    #[serde(rename = "OPEN_60")]
    Open60,
}

/// Dhan-only fields.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DhanExtras {
    /// For an AMO: when it goes to the exchange (default `OPEN`).
    pub amo_time: Option<DhanAmoTime>,
    /// A super order's trailing stop step, rupees (0: no trailing).
    pub trailing_jump: Option<f64>,
}

/// Kite-only fields (from memory where docs/brokers/order-fields.md says so).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct KiteExtras {
    /// An iceberg order: split into this many legs (variety `iceberg`).
    pub iceberg_legs: Option<u32>,
    /// `validity=TTL`: minutes the order lives (overrides Day/IOC).
    pub validity_ttl: Option<u32>,
    /// `market_protection`: -1 automatic, or a percent 1–100, for market and SL-M orders.
    pub market_protection: Option<i32>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BrokerExtras {
    pub dhan: DhanExtras,
    pub kite: KiteExtras,
}

/// The broker-agnostic order: what the ticket asks for.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TicketOrder {
    pub broker: TicketBroker,
    pub instrument: TicketInstrument,
    pub side: TicketSide,
    pub qty: u32,
    pub product: TicketProduct,
    #[serde(rename = "type")]
    pub kind: TicketType,
    #[serde(default)]
    pub price: Option<f64>,
    #[serde(default)]
    pub trigger: Option<f64>,
    #[serde(default)]
    pub validity: TicketValidity,
    #[serde(default)]
    pub disclosed_qty: Option<u32>,
    /// An after-market order: queued now, sent at the next open.
    #[serde(default)]
    pub amo: bool,
    /// The caller's key: the same tag twice is one order (Dhan `correlationId`, Kite `tag`).
    #[serde(default)]
    pub tag: Option<String>,
    #[serde(default)]
    pub bracket: Option<Bracket>,
    #[serde(default)]
    pub extras: BrokerExtras,
}

/// What a broker can take, for the ticket's checks and its broker-only fields.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TicketCaps {
    pub broker: TicketBroker,
    /// Live orders are possible through this broker now.
    pub enabled: bool,
    pub products: &'static [TicketProduct],
    pub types: &'static [TicketType],
    pub validities: &'static [TicketValidity],
    pub amo: bool,
    /// The smallest disclosed quantity, percent of the order's.
    pub min_disclosed_pct: f64,
    /// The longest tag, and the characters it may have.
    pub tag_max: usize,
    pub tag_spaces: bool,
    /// Sells only of what is held (no short selling).
    pub long_only: bool,
    /// A bracket's stop is required for an intraday or MTF buy (the paper rules).
    pub stop_required: bool,
    /// Brackets the broker holds itself (Dhan's super order) on these entry types.
    pub native_bracket: &'static [TicketType],
}

const ALL_PRODUCTS: &[TicketProduct] = &[TicketProduct::Intraday, TicketProduct::Delivery, TicketProduct::Mtf];
const ALL_TYPES: &[TicketType] = &[TicketType::Market, TicketType::Limit, TicketType::Stop, TicketType::StopLimit];

pub fn caps(broker: TicketBroker) -> TicketCaps {
    match broker {
        TicketBroker::Paper => TicketCaps {
            broker,
            enabled: true,
            products: ALL_PRODUCTS,
            types: ALL_TYPES,
            validities: &[TicketValidity::Day, TicketValidity::Ioc],
            amo: false,
            min_disclosed_pct: 0.0,
            tag_max: 40,
            tag_spaces: false,
            long_only: true,
            stop_required: true,
            native_bracket: ALL_TYPES,
        },
        TicketBroker::Dhan => TicketCaps {
            broker,
            enabled: false,
            products: ALL_PRODUCTS,
            types: ALL_TYPES,
            validities: &[TicketValidity::Day, TicketValidity::Ioc],
            amo: true,
            min_disclosed_pct: 30.0,
            tag_max: 30,
            tag_spaces: true,
            long_only: false,
            stop_required: false,
            native_bracket: &[TicketType::Market, TicketType::Limit],
        },
        TicketBroker::Zerodha => TicketCaps {
            broker,
            enabled: false,
            products: ALL_PRODUCTS,
            types: ALL_TYPES,
            validities: &[TicketValidity::Day, TicketValidity::Ioc],
            amo: true,
            min_disclosed_pct: 10.0,
            tag_max: 20,
            tag_spaces: false,
            long_only: false,
            stop_required: false,
            native_bracket: &[],
        },
    }
}

/// What the ticket knows of the market now, for the checks.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MarketNow {
    pub last: Option<f64>,
    /// Today's circuit limits (`/api/circuit`).
    pub lower: Option<f64>,
    pub upper: Option<f64>,
    /// On the MTF list.
    pub mtf: bool,
    /// NSE trades now (AMO only outside it).
    pub open: bool,
}

const EPS: f64 = 1e-6;

fn on_tick(v: f64, tick: f64) -> bool {
    let steps = v / tick;
    (steps - steps.round()).abs() < 1e-6
}

/// What is wrong with the order for its broker, in plain words; empty when it can go.
pub fn problems(o: &TicketOrder, now: &MarketNow) -> Vec<String> {
    let c = caps(o.broker);
    let mut out = Vec::new();
    let i = &o.instrument;
    if o.qty == 0 {
        out.push("Quantity must be at least 1".to_string());
    } else if i.lot > 1 && !o.qty.is_multiple_of(i.lot) {
        out.push(format!("Quantity must be a multiple of the lot ({})", i.lot));
    }
    if !c.products.contains(&o.product) {
        out.push("This broker does not take that product".into());
    }
    if o.product == TicketProduct::Mtf && !now.mtf {
        out.push("Not on the MTF list: buy it as Delivery or Intraday".into());
    }
    let price_ok = |v: Option<f64>| v.filter(|p| p.is_finite() && *p > 0.0);
    if o.kind.needs_price() && price_ok(o.price).is_none() {
        out.push("Enter a limit price".into());
    }
    if o.kind.needs_trigger() && price_ok(o.trigger).is_none() {
        out.push("Enter a trigger price".into());
    }
    let tick = if i.tick > 0.0 { i.tick } else { 0.05 };
    for (name, v) in [("Price", o.price.filter(|_| o.kind.needs_price())), ("Trigger", o.trigger.filter(|_| o.kind.needs_trigger()))] {
        if let Some(v) = price_ok(v) {
            if !on_tick(v, tick) {
                out.push(format!("{name} must be a multiple of the tick ({tick})"));
            }
            if now.lower.is_some_and(|l| v < l - EPS) || now.upper.is_some_and(|u| v > u + EPS) {
                out.push(format!("{name} is outside today's circuit ({} – {})", now.lower.unwrap_or(0.0), now.upper.unwrap_or(0.0)));
            }
        }
    }
    if let (Some(p), Some(t)) = (price_ok(o.price), price_ok(o.trigger))
        && o.kind == TicketType::StopLimit
    {
        let bad = match o.side {
            TicketSide::Buy => p < t - EPS,
            TicketSide::Sell => p > t + EPS,
        };
        if bad {
            out.push(match o.side {
                TicketSide::Buy => "A buy stop-limit's price must be at or above its trigger".into(),
                TicketSide::Sell => "A sell stop-limit's price must be at or below its trigger".into(),
            });
        }
    }
    if let (Some(t), Some(last)) = (price_ok(o.trigger).filter(|_| o.kind.needs_trigger()), now.last) {
        let wrong = match o.side {
            TicketSide::Buy => t <= last,
            TicketSide::Sell => t >= last,
        };
        if wrong {
            out.push(match o.side {
                TicketSide::Buy => "A buy stop triggers above the last price: use a limit below it".into(),
                TicketSide::Sell => "A sell stop triggers below the last price: use a limit above it".into(),
            });
        }
    }
    if !c.validities.contains(&o.validity) || (o.validity == TicketValidity::Ioc && o.kind.needs_trigger()) {
        out.push("IOC is for market and limit orders".into());
    }
    if let Some(d) = o.disclosed_qty.filter(|d| *d > 0) {
        if d > o.qty {
            out.push("Disclosed quantity is more than the order's".into());
        } else if (d as f64) < o.qty as f64 * c.min_disclosed_pct / 100.0 - EPS {
            out.push(format!("Disclosed quantity must be at least {}% of the order's", c.min_disclosed_pct));
        }
    }
    if o.amo {
        if !c.amo {
            out.push("This broker takes no after-market orders".into());
        } else if now.open {
            out.push("After-market orders are placed outside market hours".into());
        }
    }
    if let Some(tag) = o.tag.as_deref() {
        let ok_char = |ch: char| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' || (c.tag_spaces && ch == ' ') || (o.broker == TicketBroker::Paper && ch == ':');
        if tag.len() > c.tag_max || !tag.chars().all(ok_char) {
            out.push(format!("The tag must be at most {} letters, digits, - or _", c.tag_max));
        }
    }
    let entry = match o.kind {
        TicketType::Market => now.last,
        TicketType::Limit | TicketType::StopLimit => o.price,
        TicketType::Stop => o.trigger,
    };
    if let Some(b) = o.bracket {
        let buy = o.side == TicketSide::Buy;
        if let (Some(sl), Some(e)) = (b.stop_loss, entry)
            && (if buy { sl >= e } else { sl <= e })
        {
            out.push(if buy { "The stop-loss must be below the entry".into() } else { "The stop-loss must be above the entry".into() });
        }
        if let (Some(tp), Some(e)) = (b.target, entry)
            && (if buy { tp <= e } else { tp >= e })
        {
            out.push(if buy { "The target must be above the entry".into() } else { "The target must be below the entry".into() });
        }
    }
    if c.long_only && o.side == TicketSide::Sell && o.bracket.is_some_and(|b| b.stop_loss.is_some() || b.target.is_some()) {
        out.push("Paper sells close what is held: no stop-loss or target on a sell".into());
    }
    if c.stop_required && o.side == TicketSide::Buy && o.product != TicketProduct::Delivery && o.bracket.and_then(|b| b.stop_loss).is_none() {
        out.push("A stop-loss is required for an intraday or MTF buy".into());
    }
    if o.broker == TicketBroker::Paper && o.product == TicketProduct::Delivery && o.bracket.is_some_and(|b| b.stop_loss.is_some() || b.target.is_some()) {
        out.push("A delivery buy is unmanaged on paper: a stop-loss or target needs Intraday or MTF".into());
    }
    out
}

// ---------------------------------------------------------------- Dhan

/// A request a broker would be sent: its method, path and body, and the
/// orders to place once the entry fills (a bracket the broker cannot hold).
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BrokerRequest {
    pub method: &'static str,
    pub path: String,
    /// JSON for Dhan; for Kite the form fields as a JSON object of strings.
    pub body: Value,
    pub after_fill: Vec<BrokerRequest>,
}

fn dhan_product(p: TicketProduct) -> &'static str {
    match p {
        TicketProduct::Intraday => "INTRADAY",
        TicketProduct::Delivery => "CNC",
        TicketProduct::Mtf => "MTF",
    }
}

fn dhan_type(t: TicketType) -> &'static str {
    match t {
        TicketType::Market => "MARKET",
        TicketType::Limit => "LIMIT",
        TicketType::Stop => "STOP_LOSS_MARKET",
        TicketType::StopLimit => "STOP_LOSS",
    }
}

fn side_word(s: TicketSide) -> &'static str {
    match s {
        TicketSide::Buy => "BUY",
        TicketSide::Sell => "SELL",
    }
}

fn opposite(s: TicketSide) -> TicketSide {
    match s {
        TicketSide::Buy => TicketSide::Sell,
        TicketSide::Sell => TicketSide::Buy,
    }
}

fn dhan_segment(e: Exchange) -> &'static str {
    match e {
        Exchange::Nse => "NSE_EQ",
        Exchange::Bse => "BSE_EQ",
    }
}

/// Dhan v2 (docs/brokers/dhan-api.md §7.2–7.3). A bracket with both legs on a
/// market or limit entry is one super order (`/v2/super/orders`, Dhan holds
/// the target and stop); otherwise a regular order, and the bracket's legs as
/// orders to place once it fills (a `STOP_LOSS_MARKET` and a `LIMIT`).
/// `client_id` is the account's `dhanClientId`.
pub fn to_dhan(o: &TicketOrder, client_id: &str) -> Result<BrokerRequest, String> {
    let i = &o.instrument;
    let security_id = i.security_id.clone().ok_or("Dhan needs the instrument's securityId")?;
    let b = o.bracket.unwrap_or_default();
    let super_order = b.stop_loss.is_some() && b.target.is_some() && matches!(o.kind, TicketType::Market | TicketType::Limit) && !o.amo;
    let mut m = Map::new();
    m.insert("dhanClientId".into(), json!(client_id));
    if let Some(tag) = &o.tag {
        m.insert("correlationId".into(), json!(tag));
    }
    m.insert("transactionType".into(), json!(side_word(o.side)));
    m.insert("exchangeSegment".into(), json!(dhan_segment(i.exchange)));
    m.insert("productType".into(), json!(dhan_product(o.product)));
    m.insert("orderType".into(), json!(dhan_type(o.kind)));
    if super_order {
        m.insert("securityId".into(), json!(security_id));
        m.insert("quantity".into(), json!(o.qty));
        m.insert("price".into(), json!(o.price.filter(|_| o.kind == TicketType::Limit).unwrap_or(0.0)));
        m.insert("targetPrice".into(), json!(b.target));
        m.insert("stopLossPrice".into(), json!(b.stop_loss));
        m.insert("trailingJump".into(), json!(o.extras.dhan.trailing_jump.unwrap_or(0.0)));
        return Ok(BrokerRequest { method: "POST", path: "/v2/super/orders".into(), body: Value::Object(m), after_fill: vec![] });
    }
    m.insert("validity".into(), json!(match o.validity {
        TicketValidity::Day => "DAY",
        TicketValidity::Ioc => "IOC",
    }));
    m.insert("securityId".into(), json!(security_id));
    m.insert("quantity".into(), json!(o.qty));
    if let Some(d) = o.disclosed_qty.filter(|d| *d > 0) {
        m.insert("disclosedQuantity".into(), json!(d));
    }
    m.insert("price".into(), json!(o.price.filter(|_| o.kind.needs_price()).unwrap_or(0.0)));
    m.insert("triggerPrice".into(), json!(o.trigger.filter(|_| o.kind.needs_trigger()).unwrap_or(0.0)));
    m.insert("afterMarketOrder".into(), json!(o.amo));
    if o.amo {
        m.insert("amoTime".into(), json!(o.extras.dhan.amo_time.unwrap_or(DhanAmoTime::Open)));
    }
    let exit = |kind: TicketType, price: f64, leg: &str| -> BrokerRequest {
        let mut x = Map::new();
        x.insert("dhanClientId".into(), json!(client_id));
        if let Some(tag) = &o.tag {
            // Dhan's correlationId is at most 30 characters.
            let t = format!("{tag}-{leg}");
            x.insert("correlationId".into(), json!(t.chars().take(30).collect::<String>()));
        }
        x.insert("transactionType".into(), json!(side_word(opposite(o.side))));
        x.insert("exchangeSegment".into(), json!(dhan_segment(i.exchange)));
        x.insert("productType".into(), json!(dhan_product(o.product)));
        x.insert("orderType".into(), json!(dhan_type(kind)));
        x.insert("validity".into(), json!("DAY"));
        x.insert("securityId".into(), json!(security_id));
        x.insert("quantity".into(), json!(o.qty));
        x.insert("price".into(), json!(if kind == TicketType::Limit { price } else { 0.0 }));
        x.insert("triggerPrice".into(), json!(if kind == TicketType::Stop { price } else { 0.0 }));
        x.insert("afterMarketOrder".into(), json!(false));
        BrokerRequest { method: "POST", path: "/v2/orders".into(), body: Value::Object(x), after_fill: vec![] }
    };
    let mut after_fill = Vec::new();
    if let Some(sl) = b.stop_loss {
        after_fill.push(exit(TicketType::Stop, sl, "sl"));
    }
    if let Some(tp) = b.target {
        after_fill.push(exit(TicketType::Limit, tp, "tp"));
    }
    Ok(BrokerRequest { method: "POST", path: "/v2/orders".into(), body: Value::Object(m), after_fill })
}

// ---------------------------------------------------------------- Kite

fn kite_product(p: TicketProduct) -> &'static str {
    match p {
        TicketProduct::Intraday => "MIS",
        TicketProduct::Delivery => "CNC",
        TicketProduct::Mtf => "MTF",
    }
}

fn kite_type(t: TicketType) -> &'static str {
    match t {
        TicketType::Market => "MARKET",
        TicketType::Limit => "LIMIT",
        TicketType::Stop => "SL-M",
        TicketType::StopLimit => "SL",
    }
}

fn exchange_word(e: Exchange) -> &'static str {
    match e {
        Exchange::Nse => "NSE",
        Exchange::Bse => "BSE",
    }
}

/// A price as Kite's form takes it: as few decimals as it needs.
fn num(v: f64) -> String {
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// Kite Connect v3 `POST /orders/{variety}` (form-encoded; the body here is
/// its fields). Variety: `amo` for an after-market order, `iceberg` with
/// iceberg legs, else `regular`. A market or SL-M order carries
/// `market_protection` (-1, automatic, unless set). A bracket is placed once
/// the entry fills: a GTT two-leg (OCO) of the stop and the target for
/// delivery and MTF; for intraday, where GTTs do not apply, an `SL-M` stop and
/// a `LIMIT` target as regular orders.
pub fn to_kite(o: &TicketOrder) -> BrokerRequest {
    let i = &o.instrument;
    let k = &o.extras.kite;
    let variety = if o.amo {
        "amo"
    } else if k.iceberg_legs.is_some_and(|l| l >= 2) {
        "iceberg"
    } else {
        "regular"
    };
    let mut m = Map::new();
    let mut put = |key: &str, v: String| {
        m.insert(key.into(), Value::String(v));
    };
    put("exchange", exchange_word(i.exchange).into());
    put("tradingsymbol", i.symbol.clone());
    put("transaction_type", side_word(o.side).into());
    put("quantity", o.qty.to_string());
    put("product", kite_product(o.product).into());
    put("order_type", kite_type(o.kind).into());
    if let Some(ttl) = k.validity_ttl.filter(|t| *t > 0) {
        put("validity", "TTL".into());
        put("validity_ttl", ttl.to_string());
    } else {
        put(
            "validity",
            match o.validity {
                TicketValidity::Day => "DAY",
                TicketValidity::Ioc => "IOC",
            }
            .into(),
        );
    }
    if let Some(p) = o.price.filter(|_| o.kind.needs_price()) {
        put("price", num(p));
    }
    if let Some(t) = o.trigger.filter(|_| o.kind.needs_trigger()) {
        put("trigger_price", num(t));
    }
    if let Some(d) = o.disclosed_qty.filter(|d| *d > 0) {
        put("disclosed_quantity", d.to_string());
    }
    if variety == "iceberg" {
        let legs = k.iceberg_legs.unwrap_or(2);
        put("iceberg_legs", legs.to_string());
        put("iceberg_quantity", o.qty.div_ceil(legs).to_string());
    }
    if matches!(o.kind, TicketType::Market | TicketType::Stop) {
        put("market_protection", k.market_protection.unwrap_or(-1).to_string());
    }
    if let Some(tag) = &o.tag {
        put("tag", tag.clone());
    }
    let b = o.bracket.unwrap_or_default();
    let back = opposite(o.side);
    let mut after_fill = Vec::new();
    match (b.stop_loss, b.target, o.product) {
        (None, None, _) => {}
        (sl, tp, TicketProduct::Delivery | TicketProduct::Mtf) => {
            // A GTT: two legs (OCO) with both, a single trigger with one. Its orders are LIMITs at the trigger.
            let legs: Vec<f64> = [sl, tp].into_iter().flatten().collect();
            let orders: Vec<Value> = legs
                .iter()
                .map(|p| json!({ "exchange": exchange_word(i.exchange), "tradingsymbol": i.symbol, "transaction_type": side_word(back), "quantity": o.qty, "order_type": "LIMIT", "product": kite_product(o.product), "price": p }))
                .collect();
            after_fill.push(BrokerRequest {
                method: "POST",
                path: "/gtt/triggers".into(),
                body: json!({
                    "type": if legs.len() == 2 { "two-leg" } else { "single" },
                    "condition": { "exchange": exchange_word(i.exchange), "tradingsymbol": i.symbol, "trigger_values": legs },
                    "orders": orders,
                }),
                after_fill: vec![],
            });
        }
        (sl, tp, TicketProduct::Intraday) => {
            let leg = |kind: TicketType, at: f64, name: &str| {
                let mut x = Map::new();
                let mut put = |key: &str, v: String| {
                    x.insert(key.into(), Value::String(v));
                };
                put("exchange", exchange_word(i.exchange).into());
                put("tradingsymbol", i.symbol.clone());
                put("transaction_type", side_word(back).into());
                put("quantity", o.qty.to_string());
                put("product", "MIS".into());
                put("order_type", kite_type(kind).into());
                put("validity", "DAY".into());
                if kind == TicketType::Stop {
                    put("trigger_price", num(at));
                    put("market_protection", k.market_protection.unwrap_or(-1).to_string());
                } else {
                    put("price", num(at));
                }
                if let Some(tag) = &o.tag {
                    let t = format!("{tag}{name}");
                    put("tag", t.chars().take(20).collect());
                }
                BrokerRequest { method: "POST", path: "/orders/regular".into(), body: Value::Object(x), after_fill: vec![] }
            };
            if let Some(sl) = sl {
                after_fill.push(leg(TicketType::Stop, sl, "sl"));
            }
            if let Some(tp) = tp {
                after_fill.push(leg(TicketType::Limit, tp, "tp"));
            }
        }
    }
    BrokerRequest { method: "POST", path: format!("/orders/{variety}"), body: Value::Object(m), after_fill }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reliance() -> TicketInstrument {
        TicketInstrument { market: "index:RELIANCE_NS".into(), exchange: Exchange::Nse, symbol: "RELIANCE".into(), security_id: Some("2885".into()), tick: 0.1, lot: 1 }
    }

    fn order(broker: TicketBroker) -> TicketOrder {
        TicketOrder {
            broker,
            instrument: reliance(),
            side: TicketSide::Buy,
            qty: 10,
            product: TicketProduct::Intraday,
            kind: TicketType::Limit,
            price: Some(1412.5),
            trigger: None,
            validity: TicketValidity::Day,
            disclosed_qty: None,
            amo: false,
            tag: Some("st-abc123".into()),
            bracket: None,
            extras: BrokerExtras::default(),
        }
    }

    fn now() -> MarketNow {
        MarketNow { last: Some(1415.0), lower: Some(1273.5), upper: Some(1556.5), mtf: true, open: true }
    }

    #[test]
    fn the_model_reads_the_web_tickets_json() {
        let o: TicketOrder = serde_json::from_value(json!({
            "broker": "paper", "instrument": { "market": "index:RELIANCE_NS", "exchange": "NSE", "symbol": "RELIANCE", "tick": 0.1, "lot": 1 },
            "side": "buy", "qty": 10, "product": "intraday", "type": "stopLimit", "price": 1420.0, "trigger": 1418.0,
            "validity": "day", "tag": "st-1", "bracket": { "stopLoss": 1400.0, "target": 1460.0 }, "extras": { "kite": { "icebergLegs": 3 } }
        }))
        .unwrap();
        assert_eq!((o.kind, o.extras.kite.iceberg_legs, o.bracket.unwrap().target), (TicketType::StopLimit, Some(3), Some(1460.0)));
    }

    #[test]
    fn dhan_regular_limit_golden() {
        let r = to_dhan(&order(TicketBroker::Dhan), "1000000001").unwrap();
        assert_eq!((r.method, r.path.as_str()), ("POST", "/v2/orders"));
        assert_eq!(
            r.body,
            json!({
                "dhanClientId": "1000000001", "correlationId": "st-abc123", "transactionType": "BUY", "exchangeSegment": "NSE_EQ",
                "productType": "INTRADAY", "orderType": "LIMIT", "validity": "DAY", "securityId": "2885", "quantity": 10,
                "price": 1412.5, "triggerPrice": 0.0, "afterMarketOrder": false
            })
        );
        assert!(r.after_fill.is_empty());
    }

    #[test]
    fn dhan_stop_market_amo_and_disclosed_golden() {
        let mut o = order(TicketBroker::Dhan);
        o.side = TicketSide::Sell;
        o.product = TicketProduct::Delivery;
        o.kind = TicketType::Stop;
        o.price = Some(1.0);
        o.trigger = Some(1390.0);
        o.qty = 100;
        o.disclosed_qty = Some(40);
        o.amo = true;
        o.extras.dhan.amo_time = Some(DhanAmoTime::Open30);
        o.tag = None;
        let r = to_dhan(&o, "1000000001").unwrap();
        assert_eq!(
            r.body,
            json!({
                "dhanClientId": "1000000001", "transactionType": "SELL", "exchangeSegment": "NSE_EQ", "productType": "CNC",
                "orderType": "STOP_LOSS_MARKET", "validity": "DAY", "securityId": "2885", "quantity": 100, "disclosedQuantity": 40,
                "price": 0.0, "triggerPrice": 1390.0, "afterMarketOrder": true, "amoTime": "OPEN_30"
            })
        );
    }

    #[test]
    fn dhan_bracket_on_a_limit_is_a_super_order_golden() {
        let mut o = order(TicketBroker::Dhan);
        o.product = TicketProduct::Mtf;
        o.bracket = Some(Bracket { stop_loss: Some(1390.0), target: Some(1460.0) });
        o.extras.dhan.trailing_jump = Some(2.0);
        let r = to_dhan(&o, "1000000001").unwrap();
        assert_eq!(r.path, "/v2/super/orders");
        assert_eq!(
            r.body,
            json!({
                "dhanClientId": "1000000001", "correlationId": "st-abc123", "transactionType": "BUY", "exchangeSegment": "NSE_EQ",
                "productType": "MTF", "orderType": "LIMIT", "securityId": "2885", "quantity": 10, "price": 1412.5,
                "targetPrice": 1460.0, "stopLossPrice": 1390.0, "trailingJump": 2.0
            })
        );
    }

    #[test]
    fn dhan_bracket_on_a_stop_entry_places_its_legs_after_the_fill() {
        let mut o = order(TicketBroker::Dhan);
        o.kind = TicketType::StopLimit;
        o.trigger = Some(1420.0);
        o.price = Some(1421.0);
        o.bracket = Some(Bracket { stop_loss: Some(1400.0), target: Some(1460.0) });
        let r = to_dhan(&o, "1000000001").unwrap();
        assert_eq!((r.path.as_str(), r.body["orderType"].clone(), r.body["triggerPrice"].clone()), ("/v2/orders", json!("STOP_LOSS"), json!(1420.0)));
        let legs: Vec<Value> = r.after_fill.iter().map(|x| x.body.clone()).collect();
        assert_eq!(
            legs,
            vec![
                json!({ "dhanClientId": "1000000001", "correlationId": "st-abc123-sl", "transactionType": "SELL", "exchangeSegment": "NSE_EQ", "productType": "INTRADAY", "orderType": "STOP_LOSS_MARKET", "validity": "DAY", "securityId": "2885", "quantity": 10, "price": 0.0, "triggerPrice": 1400.0, "afterMarketOrder": false }),
                json!({ "dhanClientId": "1000000001", "correlationId": "st-abc123-tp", "transactionType": "SELL", "exchangeSegment": "NSE_EQ", "productType": "INTRADAY", "orderType": "LIMIT", "validity": "DAY", "securityId": "2885", "quantity": 10, "price": 1460.0, "triggerPrice": 0.0, "afterMarketOrder": false }),
            ]
        );
        assert!(to_dhan(&TicketOrder { instrument: TicketInstrument { security_id: None, ..reliance() }, ..o }, "1").is_err(), "no securityId, no Dhan order");
    }

    #[test]
    fn kite_regular_limit_golden() {
        let r = to_kite(&order(TicketBroker::Zerodha));
        assert_eq!(r.path, "/orders/regular");
        assert_eq!(
            r.body,
            json!({ "exchange": "NSE", "tradingsymbol": "RELIANCE", "transaction_type": "BUY", "quantity": "10", "product": "MIS", "order_type": "LIMIT", "validity": "DAY", "price": "1412.5", "tag": "st-abc123" })
        );
    }

    #[test]
    fn kite_market_amo_iceberg_ttl_golden() {
        let mut o = order(TicketBroker::Zerodha);
        o.kind = TicketType::Market;
        o.product = TicketProduct::Delivery;
        o.amo = true;
        o.tag = None;
        let r = to_kite(&o);
        assert_eq!(r.path, "/orders/amo");
        assert_eq!(r.body, json!({ "exchange": "NSE", "tradingsymbol": "RELIANCE", "transaction_type": "BUY", "quantity": "10", "product": "CNC", "order_type": "MARKET", "validity": "DAY", "market_protection": "-1" }));
        let mut o = order(TicketBroker::Zerodha);
        o.qty = 1000;
        o.extras.kite = KiteExtras { iceberg_legs: Some(3), validity_ttl: Some(5), market_protection: None };
        o.kind = TicketType::StopLimit;
        o.trigger = Some(1410.0);
        o.disclosed_qty = Some(200);
        let r = to_kite(&o);
        assert_eq!(r.path, "/orders/iceberg");
        assert_eq!(
            r.body,
            json!({ "exchange": "NSE", "tradingsymbol": "RELIANCE", "transaction_type": "BUY", "quantity": "1000", "product": "MIS", "order_type": "SL", "validity": "TTL", "validity_ttl": "5", "price": "1412.5", "trigger_price": "1410", "disclosed_quantity": "200", "iceberg_legs": "3", "iceberg_quantity": "334", "tag": "st-abc123" })
        );
    }

    #[test]
    fn kite_brackets_a_gtt_for_delivery_and_exit_orders_for_intraday() {
        let mut o = order(TicketBroker::Zerodha);
        o.product = TicketProduct::Delivery;
        o.bracket = Some(Bracket { stop_loss: Some(1390.0), target: Some(1460.0) });
        let r = to_kite(&o);
        assert_eq!(r.after_fill.len(), 1);
        assert_eq!(
            (r.after_fill[0].path.as_str(), r.after_fill[0].body.clone()),
            (
                "/gtt/triggers",
                json!({
                    "type": "two-leg",
                    "condition": { "exchange": "NSE", "tradingsymbol": "RELIANCE", "trigger_values": [1390.0, 1460.0] },
                    "orders": [
                        { "exchange": "NSE", "tradingsymbol": "RELIANCE", "transaction_type": "SELL", "quantity": 10, "order_type": "LIMIT", "product": "CNC", "price": 1390.0 },
                        { "exchange": "NSE", "tradingsymbol": "RELIANCE", "transaction_type": "SELL", "quantity": 10, "order_type": "LIMIT", "product": "CNC", "price": 1460.0 }
                    ]
                })
            )
        );
        o.product = TicketProduct::Intraday;
        o.bracket = Some(Bracket { stop_loss: Some(1390.0), target: None });
        let r = to_kite(&o);
        assert_eq!(
            r.after_fill.iter().map(|x| x.body.clone()).collect::<Vec<_>>(),
            vec![json!({ "exchange": "NSE", "tradingsymbol": "RELIANCE", "transaction_type": "SELL", "quantity": "10", "product": "MIS", "order_type": "SL-M", "validity": "DAY", "trigger_price": "1390", "market_protection": "-1", "tag": "st-abc123sl" })]
        );
    }

    #[test]
    fn checks_per_broker() {
        let ok = order(TicketBroker::Dhan);
        assert!(problems(&ok, &now()).is_empty(), "{:?}", problems(&ok, &now()));
        // Off the tick, outside the circuit.
        let mut o = ok.clone();
        o.price = Some(1412.55);
        assert!(problems(&o, &now()).iter().any(|p| p.contains("tick")));
        o.price = Some(1600.0);
        assert!(problems(&o, &now()).iter().any(|p| p.contains("circuit")));
        // A buy stop under the price; a stop-limit priced under its trigger.
        let mut o = ok.clone();
        o.kind = TicketType::StopLimit;
        o.trigger = Some(1400.0);
        o.price = Some(1399.0);
        let p = problems(&o, &now());
        assert!(p.iter().any(|x| x.contains("above the last price")) && p.iter().any(|x| x.contains("at or above its trigger")), "{p:?}");
        // Disclosed: Dhan 30%, Kite 10%.
        let mut o = ok.clone();
        o.qty = 100;
        o.disclosed_qty = Some(20);
        assert!(problems(&o, &now()).iter().any(|p| p.contains("30%")));
        o.broker = TicketBroker::Zerodha;
        o.tag = Some("st-abc".into());
        assert!(problems(&o, &now()).is_empty());
        // AMO: in market hours no; on paper never.
        let mut o = ok.clone();
        o.amo = true;
        assert!(problems(&o, &now()).iter().any(|p| p.contains("outside market hours")));
        assert!(problems(&o, &MarketNow { open: false, ..now() }).is_empty());
        o.broker = TicketBroker::Paper;
        assert!(problems(&o, &MarketNow { open: false, ..now() }).iter().any(|p| p.contains("no after-market")));
        // MTF eligibility; Kite's short tag.
        let mut o = ok.clone();
        o.product = TicketProduct::Mtf;
        assert!(problems(&o, &MarketNow { mtf: false, ..now() }).iter().any(|p| p.contains("MTF list")));
        let mut o = ok.clone();
        o.broker = TicketBroker::Zerodha;
        o.tag = Some("a-tag-longer-than-twenty".into());
        assert!(problems(&o, &now()).iter().any(|p| p.contains("at most 20")));
        // Paper: an intraday buy needs its stop; a bracket on the wrong sides.
        let mut o = ok.clone();
        o.broker = TicketBroker::Paper;
        assert!(problems(&o, &now()).iter().any(|p| p.contains("stop-loss is required")));
        o.bracket = Some(Bracket { stop_loss: Some(1420.0), target: Some(1400.0) });
        let p = problems(&o, &now());
        assert!(p.iter().any(|x| x.contains("below the entry")) && p.iter().any(|x| x.contains("target must be above")), "{p:?}");
        o.bracket = Some(Bracket { stop_loss: Some(1400.0), target: Some(1440.0) });
        assert!(problems(&o, &now()).is_empty());
    }
}
