//! PaperBroker: fills market, limit and stop orders against a `PriceSource`.
//! Nothing it does reaches an exchange.
//!
//! Prices come from two places: [`PriceSource::last`] when an order is placed
//! or modified (a market order fills there and then), and [`PaperBroker::on_price`],
//! which the LiveHub calls on every tick, for resting orders. Times are the
//! price's own (epoch ms UTC), so a run is deterministic.
//!
//! **Fills.** All or nothing (there is no order book): `PartiallyFilled` and
//! `Pending` never appear.
//! - Market: at the last price, worse by `slippage_bps` (a buy pays more).
//! - Limit: a buy fills once a price is at or below its limit, a sell at or
//!   above. Marketable when placed, it fills at the last price; resting, at its
//!   limit.
//! - SL: once a price reaches `trigger` (a buy at or above, a sell at or below)
//!   it becomes the limit order at `price`, and fills as one.
//! - SL-M: once triggered it fills as a market order, at that price.
//! - An SL or SL-M whose trigger the last price has already crossed is
//!   rejected, as Indian brokers do.
//!
//! **Margin model** (simple on purpose; no brokerage, taxes or MTM top-ups):
//! - A position blocks `|qty| × avg_price / leverage`; leverage is 1 for CNC,
//!   `mis_leverage` for Intraday (default 5) and, for MTF, the stock's entry in
//!   `mtf_leverage` or else `mtf_default_leverage` (default 4).
//! - An open order blocks the margin of the part of it that would open or add
//!   to a position (not the part that closes one), at its limit price, its
//!   trigger, or the last price with slippage for a market order.
//! - Cash is capital + realised P&L − MTF interest; available is cash − used.
//!   Unrealised P&L is not counted as available.
//! - An order whose new margin is more than available is rejected.
//! - Margin is checked again at the fill, at the fill price: an SL-M that
//!   triggers on a gap fills further from its trigger than its blocked margin
//!   allowed for, and is rejected then (status `Rejected`, the reason in
//!   `message`) if available cash does not cover it, rather than overdrawing.
//! - CNC and MTF cannot sell short: a sell beyond the long quantity (less sells
//!   already resting) is rejected. Intraday may go short.
//! - Each (market, product) is its own position, so MIS, CNC and MTF in one
//!   stock are tracked apart.
//!
//! **MTF.** The broker finances `|qty| × avg_price − margin` of a position, and
//! charges `mtf_interest_pa` (default 15.49% a year) on it per IST calendar day
//! held, as `financed × rate / 365` a day. [`PaperBroker::accrue_mtf_interest`]
//! charges the days since the last charge; a fill in an MTF position charges
//! them first, so changing its size changes the financed amount from then on.
//!
//! The state saves to JSON with [`PaperBroker::snapshot`] and comes back with
//! [`PaperBroker::restore`].

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};

use serde::{Deserialize, Serialize};

use crate::caps::Capabilities;
use crate::error::{BrokerError, Result};
use crate::traits::{Account, BoxFuture, Broker, Orders, PriceSource};
use crate::types::{BookOrder, Fill, Funds, Holding, OrderId, OrderKind, OrderModify, OrderRequest, OrderState, OrderStatus, Position, Product, Secret, Side, TokenInfo, Trade};

/// IST is UTC+05:30, in milliseconds.
const IST_OFFSET_MS: i64 = 19_800_000;
const DAY_MS: i64 = 86_400_000;

/// How the paper broker fills and what margin it asks.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PaperConfig {
    /// Starting cash, in rupees.
    pub capital: f64,
    /// Market and SL-M fills are this much worse than the last price, in basis points.
    pub slippage_bps: f64,
    /// Intraday (MIS) leverage: margin is value / this.
    pub mis_leverage: f64,
    /// MTF leverage of a stock not in `mtf_leverage`.
    pub mtf_default_leverage: f64,
    /// MTF leverage by market, e.g. from the broker's MTF list.
    pub mtf_leverage: BTreeMap<String, f64>,
    /// MTF interest a year on the financed amount, as a fraction (0.1549 = 15.49%).
    pub mtf_interest_pa: f64,
}

impl Default for PaperConfig {
    fn default() -> Self {
        Self { capital: 1_000_000.0, slippage_bps: 0.0, mis_leverage: 5.0, mtf_default_leverage: 4.0, mtf_leverage: BTreeMap::new(), mtf_interest_pa: 0.1549 }
    }
}

impl PaperConfig {
    /// The leverage of `product` in `market`; never below 1.
    pub fn leverage(&self, product: Product, market: &str) -> f64 {
        let lev = match product {
            Product::Cnc => 1.0,
            Product::Intraday | Product::Margin => self.mis_leverage,
            Product::Mtf => self.mtf_leverage.get(market).copied().unwrap_or(self.mtf_default_leverage),
        };
        lev.max(1.0)
    }
}

/// An order as the paper broker keeps it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PaperOrder {
    state: OrderState,
    /// An SL or SL-M whose trigger has traded.
    triggered: bool,
    /// Margin blocked while it rests.
    blocked: f64,
}

/// A position as the paper broker keeps it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Book {
    market: String,
    product: Product,
    qty: i64,
    avg_price: f64,
    /// Realised today, in rupees.
    realised: f64,
    /// MTF interest charged on it so far.
    interest: f64,
    /// The IST day (days since 1970-01-01 IST) interest is charged up to.
    accrued_day: i64,
}

/// Everything that changes, as saved by [`PaperBroker::snapshot`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PaperState {
    next_id: u64,
    /// Realised P&L since the start, all products.
    realised: f64,
    /// MTF interest charged since the start.
    interest: f64,
    /// The latest price time seen, for orders placed with no price.
    last_ts: i64,
    orders: Vec<PaperOrder>,
    fills: Vec<Fill>,
    positions: Vec<Book>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Snapshot {
    config: PaperConfig,
    state: PaperState,
}

/// The account in full: more than [`Funds`] carries.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaperFunds {
    pub capital: f64,
    /// Capital + realised − interest.
    pub cash: f64,
    /// Margin blocked by positions and open orders.
    pub used: f64,
    /// Cash − used.
    pub available: f64,
    pub realised: f64,
    /// Over positions with a price; the rest count nothing.
    pub unrealised: f64,
    /// MTF interest charged so far.
    pub interest: f64,
}

/// A position in full, with its unrealised P&L at the last price.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaperPosition {
    pub market: String,
    pub product: Product,
    /// Negative when short.
    pub qty: i64,
    pub avg_price: f64,
    pub realised: f64,
    pub ltp: Option<f64>,
    pub unrealised: Option<f64>,
    /// Margin it blocks.
    pub margin: f64,
    /// For MTF: what the broker finances.
    pub financed: f64,
    /// For MTF: interest charged on it so far.
    pub interest: f64,
}

/// A paper account: market, limit, SL and SL-M orders in MIS, CNC and MTF,
/// filled against a [`PriceSource`].
pub struct PaperBroker {
    caps: Capabilities,
    config: PaperConfig,
    prices: Arc<dyn PriceSource>,
    state: Mutex<PaperState>,
}

impl PaperBroker {
    pub fn new(config: PaperConfig, prices: Arc<dyn PriceSource>) -> Self {
        Self { caps: paper_caps(), config, prices, state: Mutex::new(PaperState { next_id: 1, ..Default::default() }) }
    }

    /// A broker from a [`snapshot`](Self::snapshot), config included.
    pub fn restore(json: &str, prices: Arc<dyn PriceSource>) -> Result<Self> {
        let snap: Snapshot = serde_json::from_str(json).map_err(|e| BrokerError::Decode(format!("paper snapshot: {e}")))?;
        Ok(Self { caps: paper_caps(), config: snap.config, prices, state: Mutex::new(snap.state) })
    }

    /// The config and the whole state, as JSON.
    pub fn snapshot(&self) -> Result<String> {
        let snap = Snapshot { config: self.config.clone(), state: self.lock().clone() };
        serde_json::to_string(&snap).map_err(|e| BrokerError::Decode(format!("paper snapshot: {e}")))
    }

    pub fn config(&self) -> &PaperConfig {
        &self.config
    }

    /// A stock's MTF leverage (as the broker's MTF list gives it), for its
    /// orders and position from now on; one under 1 or not finite is ignored.
    pub fn set_mtf_leverage(&mut self, market: &str, leverage: f64) {
        if leverage.is_finite() && leverage >= 1.0 {
            self.config.mtf_leverage.insert(market.to_string(), leverage);
        }
    }

    fn lock(&self) -> MutexGuard<'_, PaperState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Places an order. The same non-empty `tag` again answers the first
    /// order, unchanged. A bad or unaffordable order comes back `Rejected`
    /// with the reason in `message`.
    pub fn place_order(&self, req: OrderRequest) -> OrderState {
        let mut st = self.lock();
        if !req.tag.is_empty()
            && let Some(o) = st.orders.iter().find(|o| o.state.request.tag == req.tag)
        {
            return o.state.clone();
        }
        let last = self.prices.last(&req.market);
        let ts = last.map_or(st.last_ts, |(_, t)| t.max(st.last_ts));
        st.last_ts = ts;
        let id = OrderId(format!("PAPER-{}", st.next_id));
        st.next_id += 1;
        let mut order = PaperOrder {
            state: OrderState { id, request: req, status: OrderStatus::Open, filled_qty: 0, avg_price: None, message: None, updated_ms: ts },
            triggered: false,
            blocked: 0.0,
        };
        match self.admit(&st, &order.state.request, last.map(|(p, _)| p), None) {
            Ok(blocked) => order.blocked = blocked,
            Err(why) => {
                order.state.status = OrderStatus::Rejected;
                order.state.message = Some(why);
                st.orders.push(order.clone());
                return order.state;
            }
        }
        st.orders.push(order);
        let at = st.orders.len() - 1;
        if let Some((ltp, _)) = last {
            self.step(&mut st, at, ltp, ts, true);
        }
        st.orders[at].state.clone()
    }

    /// Changes an open order. A change that would be rejected leaves the order
    /// as it was and answers the reason as an error.
    pub fn modify_order(&self, id: &OrderId, change: OrderModify) -> Result<OrderState> {
        let mut st = self.lock();
        let at = find(&st, id)?;
        let order = &st.orders[at];
        if !is_open(order.state.status) {
            return Err(refused(format!("order {} is {:?}, not open", id.0, order.state.status)));
        }
        let mut req = order.state.request.clone();
        req.qty = change.qty.unwrap_or(req.qty);
        req.kind = change.kind.unwrap_or(req.kind);
        req.price = change.price.or(req.price);
        req.trigger = change.trigger.or(req.trigger);
        let last = self.prices.last(&req.market);
        let triggered = order.triggered && is_stop(req.kind) && req.trigger == order.state.request.trigger;
        let blocked = self.admit(&st, &req, last.map(|(p, _)| p), Some((at, triggered))).map_err(refused)?;
        let ts = last.map_or(st.last_ts, |(_, t)| t.max(st.last_ts));
        st.last_ts = ts;
        let order = &mut st.orders[at];
        order.state.request = req;
        order.state.updated_ms = ts;
        order.triggered = triggered;
        order.blocked = blocked;
        if let Some((ltp, _)) = last {
            self.step(&mut st, at, ltp, ts, true);
        }
        Ok(st.orders[at].state.clone())
    }

    /// Cancels an open order and frees its margin.
    pub fn cancel_order(&self, id: &OrderId) -> Result<OrderState> {
        let mut st = self.lock();
        let at = find(&st, id)?;
        let ts = st.last_ts;
        let order = &mut st.orders[at];
        if !is_open(order.state.status) {
            return Err(refused(format!("order {} is {:?}, not open", id.0, order.state.status)));
        }
        order.state.status = OrderStatus::Cancelled;
        order.state.updated_ms = ts;
        order.blocked = 0.0;
        Ok(order.state.clone())
    }

    pub fn order(&self, id: &OrderId) -> Result<OrderState> {
        let st = self.lock();
        let at = find(&st, id)?;
        Ok(st.orders[at].state.clone())
    }

    /// Today's orders, every status, oldest first (the day's are dropped by [`Self::roll_day`]).
    pub fn orders(&self) -> Vec<OrderState> {
        self.lock().orders.iter().map(|o| o.state.clone()).collect()
    }

    /// The orders still working (open, pending or part-filled), oldest first.
    pub fn open_orders(&self) -> Vec<OrderState> {
        self.lock().orders.iter().filter(|o| is_open(o.state.status)).map(|o| o.state.clone()).collect()
    }

    /// A trade at `ltp` in `market` at `ts`: fills the open orders there that
    /// it reaches, oldest first. Answers the fills it made.
    pub fn on_price(&self, market: &str, ltp: f64, ts: i64) -> Vec<Fill> {
        let mut st = self.lock();
        st.last_ts = st.last_ts.max(ts);
        let before = st.fills.len();
        for at in 0..st.orders.len() {
            let o = &st.orders[at];
            if o.state.request.market == market && is_open(o.state.status) {
                self.step(&mut st, at, ltp, ts, false);
            }
        }
        st.fills[before..].to_vec()
    }

    /// The intraday square-off (15:15 IST): cancels every open Intraday order,
    /// then closes every Intraday position with a market order at the last
    /// price. A position with no price stays open. Answers the closing orders.
    pub fn square_off_intraday(&self, ts: i64) -> Vec<OrderState> {
        let open: Vec<(String, i64)> = {
            let mut st = self.lock();
            st.last_ts = st.last_ts.max(ts);
            for o in st.orders.iter_mut().filter(|o| o.state.request.product == Product::Intraday && is_open(o.state.status)) {
                o.state.status = OrderStatus::Cancelled;
                o.state.message = Some("intraday square-off".into());
                o.state.updated_ms = ts;
                o.blocked = 0.0;
            }
            st.positions.iter().filter(|b| b.product == Product::Intraday && b.qty != 0).map(|b| (b.market.clone(), b.qty)).collect()
        };
        open.into_iter()
            .filter(|(market, _)| self.prices.last(market).is_some())
            .map(|(market, qty)| {
                let side = if qty > 0 { Side::Sell } else { Side::Buy };
                let tag = format!("sqoff:{market}:{ts}");
                self.place_order(OrderRequest { market, side, qty: qty.unsigned_abs() as u32, kind: OrderKind::Market, product: Product::Intraday, price: None, trigger: None, tag })
            })
            .collect()
    }

    /// Charges MTF interest for each IST day since the last charge, up to the
    /// day of `ts`. Answers what it charged now.
    pub fn accrue_mtf_interest(&self, ts: i64) -> f64 {
        let mut st = self.lock();
        let day = ist_day(ts);
        let mut charged = 0.0;
        for b in st.positions.iter_mut().filter(|b| b.product == Product::Mtf) {
            charged += accrue(&self.config, b, day);
        }
        st.interest += charged;
        charged
    }

    /// Starts a new day: open orders expire (cancelled), the day's orders and
    /// fills are dropped, flat positions go and the rest start the day with no
    /// realised P&L. Totals in [`PaperFunds`] are kept.
    pub fn roll_day(&self) {
        let mut st = self.lock();
        st.orders.clear();
        st.fills.clear();
        st.positions.retain(|b| b.qty != 0);
        for b in &mut st.positions {
            b.realised = 0.0;
        }
    }

    /// Funds in full.
    pub fn account(&self) -> PaperFunds {
        let st = self.lock();
        let used = self.used(&st);
        let cash = self.config.capital + st.realised - st.interest;
        let unrealised = self.positions_detail_of(&st).iter().filter_map(|p| p.unrealised).sum();
        PaperFunds { capital: self.config.capital, cash, used, available: cash - used, realised: st.realised, unrealised, interest: st.interest }
    }

    /// Positions in full, with unrealised P&L at the price source's last price.
    pub fn positions_detail(&self) -> Vec<PaperPosition> {
        let st = self.lock();
        self.positions_detail_of(&st)
    }

    fn positions_detail_of(&self, st: &PaperState) -> Vec<PaperPosition> {
        st.positions
            .iter()
            .map(|b| {
                let ltp = self.prices.last(&b.market).map(|(p, _)| p);
                let margin = self.margin_of(b);
                let financed = if b.product == Product::Mtf { b.qty.unsigned_abs() as f64 * b.avg_price - margin } else { 0.0 };
                PaperPosition {
                    market: b.market.clone(),
                    product: b.product,
                    qty: b.qty,
                    avg_price: b.avg_price,
                    realised: b.realised,
                    ltp,
                    unrealised: ltp.map(|p| (p - b.avg_price) * b.qty as f64),
                    margin,
                    financed,
                    interest: b.interest,
                }
            })
            .collect()
    }

    fn margin_of(&self, b: &Book) -> f64 {
        b.qty.unsigned_abs() as f64 * b.avg_price / self.config.leverage(b.product, &b.market)
    }

    /// Margin used by positions and open orders, skipping the order at `except`.
    fn used_except(&self, st: &PaperState, except: Option<usize>) -> f64 {
        let positions: f64 = st.positions.iter().map(|b| self.margin_of(b)).sum();
        let orders: f64 = st.orders.iter().enumerate().filter(|(i, o)| Some(*i) != except && is_open(o.state.status)).map(|(_, o)| o.blocked).sum();
        positions + orders
    }

    fn used(&self, st: &PaperState) -> f64 {
        self.used_except(st, None)
    }

    /// Checks an order (new, or the one at `existing.0` changed) and answers
    /// the margin it blocks, or why it cannot be taken.
    fn admit(&self, st: &PaperState, req: &OrderRequest, ltp: Option<f64>, existing: Option<(usize, bool)>) -> std::result::Result<f64, String> {
        validate(req)?;
        let triggered = existing.is_some_and(|(_, t)| t);
        if is_stop(req.kind) && !triggered {
            let trigger = req.trigger.unwrap_or_default();
            if let Some(ltp) = ltp
                && crossed(req.side, trigger, ltp)
            {
                return Err(format!("trigger {trigger} already crossed: last price {ltp}"));
            }
        }
        if req.kind == OrderKind::Market && ltp.is_none() {
            return Err(format!("no price for {}", req.market));
        }
        let except = existing.map(|(i, _)| i);
        let held = st.positions.iter().find(|b| b.market == req.market && b.product == req.product).map_or(0, |b| b.qty);
        if req.product != Product::Intraday && req.side == Side::Sell {
            let selling: i64 = st
                .orders
                .iter()
                .enumerate()
                .filter(|(i, o)| Some(*i) != except && is_open(o.state.status))
                .filter(|(_, o)| o.state.request.market == req.market && o.state.request.product == req.product && o.state.request.side == Side::Sell)
                .map(|(_, o)| o.state.request.qty as i64)
                .sum();
            if req.qty as i64 > held - selling {
                return Err(format!("cannot sell {} {:?}: {} held, {} already on sell orders", req.qty, req.product, held.max(0), selling));
            }
        }
        let reference = match req.kind {
            OrderKind::Market => ltp.map_or(0.0, |p| self.slipped(req.side, p)),
            OrderKind::Limit | OrderKind::Sl => req.price.unwrap_or_default(),
            OrderKind::SlM => self.slipped(req.side, req.trigger.unwrap_or_default()),
        };
        let opening = opening_qty(held, req.side, req.qty);
        let blocked = opening as f64 * reference / self.config.leverage(req.product, &req.market);
        let available = self.config.capital + st.realised - st.interest - self.used_except(st, except);
        if blocked > available + 1e-9 {
            return Err(format!("insufficient funds: margin {blocked:.2} needed, {available:.2} available"));
        }
        Ok(blocked)
    }

    fn slipped(&self, side: Side, price: f64) -> f64 {
        let k = self.config.slippage_bps / 10_000.0;
        paise(match side {
            Side::Buy => price * (1.0 + k),
            Side::Sell => price * (1.0 - k),
        })
    }

    /// Moves the open order at `at` on a price of `ltp`: triggers it, and fills
    /// it if the price reaches it. `fresh` when the order was just placed or
    /// changed, so a marketable limit fills at the last price.
    fn step(&self, st: &mut PaperState, at: usize, ltp: f64, ts: i64, fresh: bool) {
        let order = &mut st.orders[at];
        let req = &order.state.request;
        let mut just_triggered = false;
        if is_stop(req.kind) && !order.triggered {
            if !crossed(req.side, req.trigger.unwrap_or_default(), ltp) {
                return;
            }
            order.triggered = true;
            order.state.updated_ms = ts;
            just_triggered = true;
        }
        let price = match req.kind {
            OrderKind::Market | OrderKind::SlM => Some(self.slipped(req.side, ltp)),
            OrderKind::Limit | OrderKind::Sl => {
                let limit = req.price.unwrap_or_default();
                let reached = match req.side {
                    Side::Buy => ltp <= limit,
                    Side::Sell => ltp >= limit,
                };
                // Just triggered, a stop-limit is as fresh as a new order.
                reached.then_some(if fresh || just_triggered { ltp } else { limit })
            }
        };
        let Some(price) = price else { return };
        let req = order.state.request.clone();
        // Margin again at the fill price, the order's own blocked margin freed for it.
        let held = st.positions.iter().find(|b| b.market == req.market && b.product == req.product).map_or(0, |b| b.qty);
        let need = opening_qty(held, req.side, req.qty) as f64 * price / self.config.leverage(req.product, &req.market);
        let available = self.config.capital + st.realised - st.interest - self.used_except(st, Some(at));
        let order = &mut st.orders[at];
        if need > available + 1e-9 {
            order.state.status = OrderStatus::Rejected;
            order.state.message = Some(format!("insufficient funds at the fill: margin {need:.2} needed at {price}, {available:.2} available"));
            order.state.updated_ms = ts;
            order.blocked = 0.0;
            return;
        }
        order.state.status = OrderStatus::Filled;
        order.state.filled_qty = req.qty;
        order.state.avg_price = Some(price);
        order.state.updated_ms = ts;
        order.blocked = 0.0;
        let fill = Fill { order_id: order.state.id.clone(), market: req.market.clone(), side: req.side, qty: req.qty, price, time_ms: ts };
        st.fills.push(fill);
        self.apply(st, &req, price, ts);
    }

    /// A fill of `req` at `price` moves its position and realises P&L.
    fn apply(&self, st: &mut PaperState, req: &OrderRequest, price: f64, ts: i64) {
        let at = match st.positions.iter().position(|b| b.market == req.market && b.product == req.product) {
            Some(at) => at,
            None => {
                st.positions.push(Book { market: req.market.clone(), product: req.product, qty: 0, avg_price: 0.0, realised: 0.0, interest: 0.0, accrued_day: ist_day(ts) });
                st.positions.len() - 1
            }
        };
        let b = &mut st.positions[at];
        let mut interest = 0.0;
        if b.product == Product::Mtf {
            interest = accrue(&self.config, b, ist_day(ts));
        }
        if b.qty == 0 {
            b.accrued_day = ist_day(ts);
        }
        let signed = match req.side {
            Side::Buy => req.qty as i64,
            Side::Sell => -(req.qty as i64),
        };
        let mut realised = 0.0;
        if b.qty == 0 || b.qty.signum() == signed.signum() {
            let total = b.qty + signed;
            b.avg_price = (b.avg_price * b.qty.abs() as f64 + price * signed.abs() as f64) / total.abs() as f64;
            b.qty = total;
        } else {
            let closing = b.qty.abs().min(signed.abs());
            realised = (price - b.avg_price) * closing as f64 * b.qty.signum() as f64;
            let total = b.qty + signed;
            if total == 0 {
                b.avg_price = 0.0;
            } else if total.signum() != b.qty.signum() {
                b.avg_price = price;
            }
            b.qty = total;
        }
        b.realised += realised;
        st.realised += realised;
        st.interest += interest;
    }
}

/// Charges `b` interest from its last charge to `day`; answers the charge.
fn accrue(config: &PaperConfig, b: &mut Book, day: i64) -> f64 {
    let days = day - b.accrued_day;
    if days <= 0 {
        return 0.0;
    }
    b.accrued_day = day;
    let value = b.qty.unsigned_abs() as f64 * b.avg_price;
    let financed = value - value / config.leverage(Product::Mtf, &b.market);
    let charge = financed * config.mtf_interest_pa / 365.0 * days as f64;
    b.interest += charge;
    charge
}

fn paper_caps() -> Capabilities {
    Capabilities { account_read: true, orders: true, order_kinds: vec![OrderKind::Market, OrderKind::Limit, OrderKind::Sl, OrderKind::SlM], mtf: true, paper: true, ..Default::default() }
}

fn find(st: &PaperState, id: &OrderId) -> Result<usize> {
    st.orders.iter().position(|o| &o.state.id == id).ok_or_else(|| BrokerError::NotFound(format!("order {}", id.0)))
}

fn refused(msg: String) -> BrokerError {
    BrokerError::Upstream { status: 400, code: "PAPER".into(), msg }
}

fn is_open(status: OrderStatus) -> bool {
    matches!(status, OrderStatus::Open | OrderStatus::Pending | OrderStatus::PartiallyFilled)
}

fn is_stop(kind: OrderKind) -> bool {
    matches!(kind, OrderKind::Sl | OrderKind::SlM)
}

/// Whether a price of `ltp` sets off a stop at `trigger` on `side`.
fn crossed(side: Side, trigger: f64, ltp: f64) -> bool {
    match side {
        Side::Buy => ltp >= trigger,
        Side::Sell => ltp <= trigger,
    }
}

/// How much of `qty` on `side` opens or adds to a position of `held`.
fn opening_qty(held: i64, side: Side, qty: u32) -> u32 {
    let against = match side {
        Side::Buy => (-held).max(0),
        Side::Sell => held.max(0),
    };
    (qty as i64 - against).max(0) as u32
}

fn validate(req: &OrderRequest) -> std::result::Result<(), String> {
    let positive = |v: Option<f64>| v.is_some_and(|p| p.is_finite() && p > 0.0);
    if req.market.is_empty() {
        return Err("no market".into());
    }
    if req.qty == 0 {
        return Err("quantity must be at least 1".into());
    }
    match req.kind {
        OrderKind::Market => {}
        OrderKind::Limit if !positive(req.price) => return Err("a limit order needs a price".into()),
        OrderKind::Limit => {}
        OrderKind::Sl if !positive(req.price) || !positive(req.trigger) => return Err("an SL order needs a price and a trigger".into()),
        OrderKind::Sl => {
            let (price, trigger) = (req.price.unwrap_or_default(), req.trigger.unwrap_or_default());
            let ok = match req.side {
                Side::Buy => price >= trigger,
                Side::Sell => price <= trigger,
            };
            if !ok {
                return Err(format!("an SL {:?} needs its price {price} on the far side of its trigger {trigger}", req.side));
            }
        }
        OrderKind::SlM if !positive(req.trigger) => return Err("an SL-M order needs a trigger".into()),
        OrderKind::SlM => {}
    }
    Ok(())
}

/// Rounds to the paisa.
fn paise(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

/// Days since 1970-01-01 in IST.
fn ist_day(ts_ms: i64) -> i64 {
    (ts_ms + IST_OFFSET_MS).div_euclid(DAY_MS)
}

impl Broker for PaperBroker {
    fn id(&self) -> &'static str {
        "paper"
    }

    fn caps(&self) -> &Capabilities {
        &self.caps
    }

    /// The paper broker needs no token.
    fn token(&self) -> TokenInfo {
        TokenInfo { valid: true, expires_at: None }
    }

    fn set_token(&self, _token: Secret) -> Result<TokenInfo> {
        Err(BrokerError::Unsupported("tokens"))
    }
}

impl Account for PaperBroker {
    fn funds(&self) -> BoxFuture<'_, Result<Funds>> {
        Box::pin(async move {
            let a = self.account();
            Ok(Funds { available: a.available, used: a.used, ..Funds::default() })
        })
    }

    /// CNC longs.
    fn holdings(&self) -> BoxFuture<'_, Result<Vec<Holding>>> {
        Box::pin(async move {
            let st = self.lock();
            Ok(st.positions.iter().filter(|b| b.product == Product::Cnc && b.qty > 0).map(|b| paper_holding(&b.market, b.qty, b.avg_price)).collect())
        })
    }

    /// Every position of the day, flat ones included.
    fn positions(&self) -> BoxFuture<'_, Result<Vec<Position>>> {
        Box::pin(async move {
            let st = self.lock();
            Ok(st.positions.iter().map(|b| Position::simple(b.market.clone(), b.product, b.qty, b.avg_price, b.realised)).collect())
        })
    }

    fn orders_today(&self) -> BoxFuture<'_, Result<Vec<BookOrder>>> {
        Box::pin(async move { Ok(self.lock().orders.iter().map(|o| book_order(&o.state)).collect()) })
    }

    fn trades_today(&self) -> BoxFuture<'_, Result<Vec<Trade>>> {
        Box::pin(async move {
            let st = self.lock();
            let product = |id: &OrderId| st.orders.iter().find(|o| &o.state.id == id).map_or(Product::Intraday, |o| o.state.request.product);
            Ok(st
                .fills
                .iter()
                .enumerate()
                .map(|(n, f)| Trade {
                    id: format!("{}-{n}", f.order_id.0),
                    order_id: f.order_id.0.clone(),
                    market: Some(f.market.clone()),
                    symbol: f.market.trim_start_matches("index:").to_string(),
                    exchange: "NSE".into(),
                    side: f.side,
                    qty: i64::from(f.qty),
                    price: f.price,
                    product: product(&f.order_id),
                    time_ms: Some(f.time_ms),
                })
                .collect())
        })
    }
}

/// A paper CNC position as a holding.
fn paper_holding(market: &str, qty: i64, avg_price: f64) -> Holding {
    Holding {
        market: Some(market.to_string()),
        symbol: market.trim_start_matches("index:").to_string(),
        exchange: "NSE".into(),
        qty,
        dp_qty: qty,
        available_qty: qty,
        avg_price,
        ..Holding::default()
    }
}

/// A paper order as an order book's row.
fn book_order(o: &OrderState) -> BookOrder {
    let r = &o.request;
    let filled = i64::from(o.filled_qty);
    let status = match o.status {
        OrderStatus::Pending => "pending",
        OrderStatus::Open => "open",
        OrderStatus::PartiallyFilled => "partial",
        OrderStatus::Filled => "traded",
        OrderStatus::Cancelled => "cancelled",
        OrderStatus::Rejected => "rejected",
    };
    BookOrder {
        id: o.id.0.clone(),
        market: Some(r.market.clone()),
        symbol: r.market.trim_start_matches("index:").to_string(),
        exchange: "NSE".into(),
        side: r.side,
        qty: i64::from(r.qty),
        filled_qty: filled,
        remaining_qty: (i64::from(r.qty) - filled).max(0),
        price: r.price.unwrap_or(0.0),
        trigger_price: r.trigger.unwrap_or(0.0),
        avg_price: o.avg_price.unwrap_or(0.0),
        kind: Some(r.kind),
        product: r.product,
        validity: "DAY".into(),
        status: status.into(),
        time_ms: Some(o.updated_ms),
        updated_ms: Some(o.updated_ms),
        error: o.message.clone(),
        tag: Some(r.tag.clone()),
    }
}

impl Orders for PaperBroker {
    fn place(&self, order: OrderRequest) -> BoxFuture<'_, Result<OrderState>> {
        Box::pin(async move { Ok(self.place_order(order)) })
    }

    fn modify<'a>(&'a self, id: &'a OrderId, change: OrderModify) -> BoxFuture<'a, Result<OrderState>> {
        Box::pin(async move { self.modify_order(id, change) })
    }

    fn cancel<'a>(&'a self, id: &'a OrderId) -> BoxFuture<'a, Result<OrderState>> {
        Box::pin(async move { self.cancel_order(id) })
    }

    fn status<'a>(&'a self, id: &'a OrderId) -> BoxFuture<'a, Result<OrderState>> {
        Box::pin(async move { self.order(id) })
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    const R: &str = "index:RELIANCE_NS";
    const T: &str = "index:TCS_NS";
    /// 2025-12-14 09:30 IST.
    const T0: i64 = 1_765_684_800_000;

    #[derive(Default)]
    struct Prices(Mutex<HashMap<String, (f64, i64)>>);

    impl Prices {
        fn set(&self, market: &str, price: f64, ts: i64) {
            self.0.lock().unwrap().insert(market.into(), (price, ts));
        }
    }

    impl PriceSource for Prices {
        fn last(&self, market: &str) -> Option<(f64, i64)> {
            self.0.lock().unwrap().get(market).copied()
        }
    }

    fn setup(config: PaperConfig) -> (Arc<Prices>, PaperBroker) {
        let prices = Arc::new(Prices::default());
        let broker = PaperBroker::new(config, prices.clone());
        (prices, broker)
    }

    /// Ticks the price source and the broker together, as the LiveHub will.
    fn tick(prices: &Prices, b: &PaperBroker, market: &str, ltp: f64, ts: i64) -> Vec<Fill> {
        prices.set(market, ltp, ts);
        b.on_price(market, ltp, ts)
    }

    fn req(market: &str, side: Side, qty: u32, kind: OrderKind, product: Product, tag: &str) -> OrderRequest {
        OrderRequest { market: market.into(), side, qty, kind, product, price: None, trigger: None, tag: tag.into() }
    }

    fn market(side: Side, qty: u32, product: Product, tag: &str) -> OrderRequest {
        req(R, side, qty, OrderKind::Market, product, tag)
    }

    fn limit(side: Side, qty: u32, price: f64, tag: &str) -> OrderRequest {
        OrderRequest { price: Some(price), ..req(R, side, qty, OrderKind::Limit, Product::Intraday, tag) }
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-6
    }

    fn position(b: &PaperBroker, market: &str, product: Product) -> PaperPosition {
        b.positions_detail().into_iter().find(|p| p.market == market && p.product == product).expect("position")
    }

    #[test]
    fn a_market_order_fills_at_once_with_slippage() {
        let (prices, b) = setup(PaperConfig { slippage_bps: 10.0, ..Default::default() });
        prices.set(R, 1000.0, T0);
        let buy = b.place_order(market(Side::Buy, 10, Product::Intraday, "b1"));
        assert_eq!(buy.status, OrderStatus::Filled);
        assert_eq!(buy.avg_price, Some(1001.0), "a buy pays 10 bps more");
        assert_eq!(buy.filled_qty, 10);
        assert_eq!(buy.updated_ms, T0);
        let sell = b.place_order(market(Side::Sell, 10, Product::Intraday, "s1"));
        assert_eq!(sell.avg_price, Some(999.0), "a sell gets 10 bps less");
        let a = b.account();
        assert!(close(a.realised, -20.0), "{a:?}");
        assert!(close(a.used, 0.0));
    }

    #[test]
    fn orders_lists_the_day_s_orders_until_the_roll() {
        let (prices, b) = setup(PaperConfig::default());
        prices.set(R, 100.0, 1);
        b.place_order(market(Side::Buy, 10, Product::Intraday, "a"));
        b.place_order(limit(Side::Buy, 10, 90.0, "b"));
        let tags: Vec<String> = b.orders().into_iter().map(|o| o.request.tag).collect();
        assert_eq!(tags, ["a", "b"]);
        assert_eq!(b.open_orders().len(), 1);
        b.roll_day();
        assert!(b.orders().is_empty());
    }

    #[test]
    fn open_orders_lists_only_the_working_ones() {
        let (prices, b) = setup(PaperConfig::default());
        prices.set(R, 1000.0, T0);
        let filled = b.place_order(market(Side::Buy, 1, Product::Intraday, "f"));
        let resting = b.place_order(limit(Side::Buy, 1, 900.0, "r"));
        let cancelled = b.place_order(limit(Side::Buy, 1, 890.0, "c"));
        b.cancel_order(&cancelled.id).unwrap();
        assert_eq!(filled.status, OrderStatus::Filled);
        let open: Vec<OrderId> = b.open_orders().into_iter().map(|o| o.id).collect();
        assert_eq!(open, vec![resting.id]);
    }

    /// The auditor's: a CNC SL-M buy blocks its margin at the trigger; a gap
    /// far past it once filled anyway and overdrew the account.
    #[test]
    fn a_gapped_slm_fill_beyond_the_cash_is_rejected_at_the_fill() {
        let (prices, b) = setup(PaperConfig { capital: 10_000.0, ..Default::default() });
        prices.set(R, 100.0, T0);
        let mut slm = req(R, Side::Buy, 99, OrderKind::SlM, Product::Cnc, "a");
        slm.trigger = Some(101.0);
        let o = b.place_order(slm);
        assert_eq!(o.status, OrderStatus::Open, "{o:?}");
        let fills = tick(&prices, &b, R, 150.0, T0 + 1_000);
        assert!(fills.is_empty());
        let o = b.order(&o.id).unwrap();
        assert_eq!(o.status, OrderStatus::Rejected);
        assert!(o.message.as_deref().unwrap_or_default().contains("insufficient funds at the fill"), "{o:?}");
        let a = b.account();
        assert!(a.available >= 0.0 && close(a.used, 0.0), "{a:?}");
        // A smaller gap the cash covers fills.
        let mut slm = req(R, Side::Buy, 60, OrderKind::SlM, Product::Cnc, "b");
        slm.trigger = Some(151.0);
        let o = b.place_order(slm);
        assert_eq!(tick(&prices, &b, R, 160.0, T0 + 2_000).len(), 1);
        assert_eq!(b.order(&o.id).unwrap().status, OrderStatus::Filled);
    }

    #[test]
    fn a_market_order_with_no_price_is_rejected() {
        let (_, b) = setup(PaperConfig::default());
        let o = b.place_order(market(Side::Buy, 1, Product::Cnc, "x"));
        assert_eq!(o.status, OrderStatus::Rejected);
        assert!(o.message.unwrap().contains("no price"));
    }

    #[test]
    fn a_limit_order_rests_until_the_price_reaches_it() {
        let (prices, b) = setup(PaperConfig::default());
        prices.set(R, 1000.0, T0);
        let o = b.place_order(limit(Side::Buy, 5, 990.0, "l1"));
        assert_eq!(o.status, OrderStatus::Open);
        assert!(close(b.account().used, 5.0 * 990.0 / 5.0), "a resting order blocks margin");
        assert!(tick(&prices, &b, R, 995.0, T0 + 1).is_empty());
        assert!(tick(&prices, &b, T, 900.0, T0 + 2).is_empty(), "another market does nothing");
        let fills = tick(&prices, &b, R, 985.0, T0 + 3);
        assert_eq!(fills.len(), 1);
        assert_eq!(fills[0].price, 990.0, "a resting limit fills at its limit");
        assert_eq!(fills[0].time_ms, T0 + 3);
        assert_eq!(b.order(&o.id).unwrap().status, OrderStatus::Filled);
        assert!(tick(&prices, &b, R, 980.0, T0 + 4).is_empty(), "filled once");

        // A sell limit below the market is marketable and fills at the last price.
        let s = b.place_order(limit(Side::Sell, 5, 970.0, "l2"));
        assert_eq!(s.status, OrderStatus::Filled);
        assert_eq!(s.avg_price, Some(980.0));
        assert!(close(b.account().realised, -50.0));
    }

    #[test]
    fn an_sl_order_triggers_then_rests_as_a_limit() {
        let (prices, b) = setup(PaperConfig::default());
        prices.set(R, 1000.0, T0);
        let mut r = req(R, Side::Buy, 2, OrderKind::Sl, Product::Intraday, "sl");
        r.trigger = Some(1010.0);
        r.price = Some(1012.0);
        let o = b.place_order(r);
        assert_eq!(o.status, OrderStatus::Open);
        assert!(tick(&prices, &b, R, 1009.0, T0 + 1).is_empty(), "not triggered");
        // Gaps through trigger and limit: triggered, but not fillable.
        assert!(tick(&prices, &b, R, 1015.0, T0 + 2).is_empty());
        assert_eq!(b.order(&o.id).unwrap().status, OrderStatus::Open);
        // Back down to 1011: fills at its limit price.
        let fills = tick(&prices, &b, R, 1011.0, T0 + 3);
        assert_eq!(fills.len(), 1);
        assert_eq!(fills[0].price, 1012.0);
        let p = position(&b, R, Product::Intraday);
        assert_eq!((p.qty, p.avg_price), (2, 1012.0));
    }

    #[test]
    fn an_sl_order_triggered_inside_its_limit_fills_at_that_price() {
        let (prices, b) = setup(PaperConfig::default());
        prices.set(R, 1000.0, T0);
        let mut r = req(R, Side::Sell, 1, OrderKind::Sl, Product::Intraday, "sl");
        r.trigger = Some(990.0);
        r.price = Some(985.0);
        b.place_order(r);
        let fills = tick(&prices, &b, R, 988.0, T0 + 1);
        assert_eq!(fills[0].price, 988.0);
    }

    #[test]
    fn an_sl_m_order_triggers_then_fills_at_market() {
        let (prices, b) = setup(PaperConfig { slippage_bps: 5.0, ..Default::default() });
        prices.set(R, 1000.0, T0);
        b.place_order(market(Side::Buy, 4, Product::Intraday, "entry"));
        let mut stop = req(R, Side::Sell, 4, OrderKind::SlM, Product::Intraday, "stop");
        stop.trigger = Some(980.0);
        let s = b.place_order(stop);
        assert_eq!(s.status, OrderStatus::Open);
        assert!(close(b.account().used, 4.0 * 1000.5 / 5.0), "a closing stop blocks nothing more");
        assert!(tick(&prices, &b, R, 981.0, T0 + 1).is_empty());
        let fills = tick(&prices, &b, R, 960.0, T0 + 2);
        assert_eq!(fills.len(), 1);
        assert!(close(fills[0].price, 959.52), "gap below the trigger, less slippage: {}", fills[0].price);
        assert_eq!(position(&b, R, Product::Intraday).qty, 0);
    }

    #[test]
    fn a_stop_already_crossed_or_badly_priced_is_rejected() {
        let (prices, b) = setup(PaperConfig::default());
        prices.set(R, 1000.0, T0);
        let mut r = req(R, Side::Buy, 1, OrderKind::SlM, Product::Intraday, "a");
        r.trigger = Some(990.0);
        let o = b.place_order(r);
        assert_eq!(o.status, OrderStatus::Rejected);
        assert!(o.message.unwrap().contains("already crossed"));

        let mut r = req(R, Side::Buy, 1, OrderKind::Sl, Product::Intraday, "b");
        r.trigger = Some(1010.0);
        r.price = Some(1005.0);
        assert_eq!(b.place_order(r).status, OrderStatus::Rejected, "a buy SL's limit sits at or above its trigger");
        assert_eq!(b.place_order(req(R, Side::Buy, 1, OrderKind::Limit, Product::Intraday, "c")).status, OrderStatus::Rejected, "no price");
        assert_eq!(b.place_order(market(Side::Buy, 0, Product::Intraday, "d")).status, OrderStatus::Rejected, "no quantity");
    }

    #[test]
    fn the_same_tag_is_one_order() {
        let (prices, b) = setup(PaperConfig::default());
        prices.set(R, 1000.0, T0);
        let first = b.place_order(market(Side::Buy, 3, Product::Intraday, "once"));
        prices.set(R, 1100.0, T0 + 1);
        let again = b.place_order(market(Side::Buy, 3, Product::Intraday, "once"));
        assert_eq!(first, again);
        assert_eq!(b.positions_detail()[0].qty, 3);
        assert_eq!(b.lock().fills.len(), 1);
        // No tag, no dedupe.
        b.place_order(market(Side::Buy, 1, Product::Intraday, ""));
        b.place_order(market(Side::Buy, 1, Product::Intraday, ""));
        assert_eq!(b.positions_detail()[0].qty, 5);
    }

    #[test]
    fn average_price_and_partial_closes() {
        let (prices, b) = setup(PaperConfig::default());
        prices.set(R, 100.0, T0);
        b.place_order(market(Side::Buy, 10, Product::Cnc, "1"));
        prices.set(R, 110.0, T0 + 1);
        b.place_order(market(Side::Buy, 30, Product::Cnc, "2"));
        let p = position(&b, R, Product::Cnc);
        assert_eq!(p.qty, 40);
        assert!(close(p.avg_price, 107.5));

        prices.set(R, 120.0, T0 + 2);
        b.place_order(market(Side::Sell, 15, Product::Cnc, "3"));
        let p = position(&b, R, Product::Cnc);
        assert_eq!(p.qty, 25);
        assert!(close(p.avg_price, 107.5), "a partial close keeps the average");
        assert!(close(p.realised, 15.0 * 12.5));
        assert!(close(p.unrealised.unwrap(), 25.0 * 12.5));
        let a = b.account();
        assert!(close(a.realised, 187.5));
        assert!(close(a.unrealised, 312.5));
        assert!(close(a.used, 25.0 * 107.5), "CNC blocks the full value");
        assert!(close(a.available, 1_000_000.0 + 187.5 - 25.0 * 107.5));
    }

    #[test]
    fn intraday_may_go_short_and_flip() {
        let (prices, b) = setup(PaperConfig::default());
        prices.set(R, 100.0, T0);
        b.place_order(market(Side::Sell, 10, Product::Intraday, "1"));
        let p = position(&b, R, Product::Intraday);
        assert_eq!((p.qty, p.avg_price), (-10, 100.0));
        prices.set(R, 90.0, T0 + 1);
        assert!(close(position(&b, R, Product::Intraday).unrealised.unwrap(), 100.0));
        b.place_order(market(Side::Buy, 15, Product::Intraday, "2"));
        let p = position(&b, R, Product::Intraday);
        assert_eq!((p.qty, p.avg_price), (5, 90.0), "flipped long at the fill price");
        assert!(close(p.realised, 100.0));
    }

    #[test]
    fn delivery_cannot_sell_what_it_does_not_hold() {
        let (prices, b) = setup(PaperConfig::default());
        prices.set(R, 100.0, T0);
        let o = b.place_order(market(Side::Sell, 1, Product::Cnc, "1"));
        assert_eq!(o.status, OrderStatus::Rejected);
        b.place_order(market(Side::Buy, 10, Product::Mtf, "2"));
        assert_eq!(b.place_order(limit_p(Side::Sell, 6, 120.0, Product::Mtf, "3")).status, OrderStatus::Open);
        let o = b.place_order(limit_p(Side::Sell, 5, 125.0, Product::Mtf, "4"));
        assert_eq!(o.status, OrderStatus::Rejected, "6 already on sell orders");
        assert!(o.message.unwrap().contains("already on sell orders"));
        assert_eq!(b.place_order(market(Side::Sell, 1, Product::Cnc, "5")).status, OrderStatus::Rejected, "MTF is not CNC");
    }

    fn limit_p(side: Side, qty: u32, price: f64, product: Product, tag: &str) -> OrderRequest {
        OrderRequest { product, ..limit(side, qty, price, tag) }
    }

    #[test]
    fn insufficient_funds_are_rejected_per_product_leverage() {
        let (prices, b) = setup(PaperConfig { capital: 100_000.0, ..Default::default() });
        prices.set(R, 1000.0, T0);
        let o = b.place_order(market(Side::Buy, 101, Product::Cnc, "cnc"));
        assert_eq!(o.status, OrderStatus::Rejected);
        assert!(o.message.unwrap().starts_with("insufficient funds"), "CNC is 1x");
        assert_eq!(b.place_order(market(Side::Buy, 400, Product::Mtf, "mtf")).status, OrderStatus::Filled, "MTF 4x: 100,000 margin");
        assert!(close(b.account().available, 0.0));
        assert_eq!(b.place_order(market(Side::Buy, 1, Product::Intraday, "mis")).status, OrderStatus::Rejected);
        // Closing needs no margin.
        assert_eq!(b.place_order(market(Side::Sell, 200, Product::Mtf, "half")).status, OrderStatus::Filled);
        assert!(close(b.account().available, 50_000.0));
        assert_eq!(b.place_order(market(Side::Buy, 250, Product::Intraday, "mis2")).status, OrderStatus::Filled, "MIS 5x");
        assert!(close(b.account().available, 0.0));
    }

    #[test]
    fn mtf_leverage_can_be_set_per_stock() {
        let mut config = PaperConfig { capital: 100_000.0, ..Default::default() };
        config.mtf_leverage.insert(R.into(), 2.0);
        let (prices, b) = setup(config);
        prices.set(R, 1000.0, T0);
        prices.set(T, 1000.0, T0);
        assert_eq!(b.place_order(market(Side::Buy, 201, Product::Mtf, "r")).status, OrderStatus::Rejected);
        assert_eq!(b.place_order(market(Side::Buy, 200, Product::Mtf, "r2")).status, OrderStatus::Filled);
        let p = position(&b, R, Product::Mtf);
        assert!(close(p.margin, 100_000.0) && close(p.financed, 100_000.0));
        assert_eq!(b.config().leverage(Product::Mtf, T), 4.0);
        // Set later (the MTF list read at an entry): from then on.
        let (prices, mut b) = setup(PaperConfig { capital: 100_000.0, ..Default::default() });
        prices.set(T, 1000.0, T0);
        b.set_mtf_leverage(T, 2.0);
        b.set_mtf_leverage(R, 0.5);
        b.set_mtf_leverage(R, f64::NAN);
        assert_eq!((b.config().leverage(Product::Mtf, T), b.config().leverage(Product::Mtf, R)), (2.0, 4.0));
        assert_eq!(b.place_order(market(Side::Buy, 201, Product::Mtf, "t")).status, OrderStatus::Rejected);
        let snap = b.snapshot().unwrap();
        assert_eq!(PaperBroker::restore(&snap, prices.clone()).unwrap().config().leverage(Product::Mtf, T), 2.0);
    }

    #[test]
    fn open_orders_can_be_modified_and_cancelled() {
        let (prices, b) = setup(PaperConfig { capital: 10_000.0, ..Default::default() });
        prices.set(R, 1000.0, T0);
        let o = b.place_order(limit(Side::Buy, 10, 950.0, "l"));
        assert!(close(b.account().used, 1900.0));

        let m = b.modify_order(&o.id, OrderModify { qty: Some(20), price: Some(940.0), ..Default::default() }).unwrap();
        assert_eq!((m.request.qty, m.request.price, m.status), (20, Some(940.0), OrderStatus::Open));
        assert!(close(b.account().used, 3760.0));
        assert!(b.modify_order(&o.id, OrderModify { qty: Some(60), ..Default::default() }).is_err(), "60 × 940 / 5 is more than 10,000");
        assert_eq!(b.order(&o.id).unwrap().request.qty, 20, "a refused change leaves the order as it was");

        // Moved through the market, it fills at once.
        let m = b.modify_order(&o.id, OrderModify { price: Some(1005.0), ..Default::default() }).unwrap();
        assert_eq!((m.status, m.avg_price), (OrderStatus::Filled, Some(1000.0)));
        assert!(b.cancel_order(&o.id).is_err(), "filled");
        assert!(b.modify_order(&o.id, OrderModify::default()).is_err());

        let o = b.place_order(limit(Side::Buy, 1, 900.0, "l2"));
        let c = b.cancel_order(&o.id).unwrap();
        assert_eq!(c.status, OrderStatus::Cancelled);
        assert!(tick(&prices, &b, R, 890.0, T0 + 1).is_empty(), "a cancelled order never fills");
        assert!(close(b.account().used, 20.0 * 1000.0 / 5.0));
        assert_eq!(b.cancel_order(&OrderId("PAPER-99".into())), Err(BrokerError::NotFound("order PAPER-99".into())));
    }

    #[test]
    fn a_stop_can_be_moved_but_not_through_the_price() {
        let (prices, b) = setup(PaperConfig::default());
        prices.set(R, 1000.0, T0);
        b.place_order(market(Side::Buy, 1, Product::Intraday, "e"));
        let mut r = req(R, Side::Sell, 1, OrderKind::SlM, Product::Intraday, "s");
        r.trigger = Some(950.0);
        let s = b.place_order(r);
        assert!(b.modify_order(&s.id, OrderModify { trigger: Some(1001.0), ..Default::default() }).is_err());
        let m = b.modify_order(&s.id, OrderModify { trigger: Some(990.0), ..Default::default() }).unwrap();
        assert_eq!(m.request.trigger, Some(990.0));
        assert_eq!(tick(&prices, &b, R, 989.0, T0 + 1).len(), 1);
    }

    #[test]
    fn square_off_closes_intraday_only() {
        let (prices, b) = setup(PaperConfig::default());
        prices.set(R, 1000.0, T0);
        prices.set(T, 500.0, T0);
        b.place_order(market(Side::Buy, 10, Product::Intraday, "1"));
        b.place_order(req(T, Side::Sell, 4, OrderKind::Market, Product::Intraday, "2"));
        b.place_order(market(Side::Buy, 3, Product::Cnc, "3"));
        let resting = b.place_order(limit(Side::Buy, 1, 900.0, "4"));
        let cnc_resting = b.place_order(limit_p(Side::Buy, 1, 900.0, Product::Cnc, "5"));

        prices.set(R, 1010.0, T0 + 1);
        prices.set(T, 490.0, T0 + 1);
        let at = T0 + 5 * 3_600_000 + 45 * 60_000; // 15:15 IST
        let closed = b.square_off_intraday(at);
        assert_eq!(closed.len(), 2);
        assert!(closed.iter().all(|o| o.status == OrderStatus::Filled && o.request.product == Product::Intraday));
        assert_eq!(b.order(&resting.id).unwrap().status, OrderStatus::Cancelled);
        assert_eq!(b.order(&cnc_resting.id).unwrap().status, OrderStatus::Open);
        assert_eq!(position(&b, R, Product::Intraday).qty, 0);
        assert_eq!(position(&b, T, Product::Intraday).qty, 0);
        assert_eq!(position(&b, R, Product::Cnc).qty, 3);
        assert!(close(b.account().realised, 100.0 + 40.0));
        assert!(b.square_off_intraday(at).is_empty(), "nothing left");
    }

    #[test]
    fn mtf_interest_accrues_by_the_ist_day() {
        let (prices, b) = setup(PaperConfig::default());
        prices.set(R, 1000.0, T0);
        b.place_order(market(Side::Buy, 100, Product::Mtf, "1"));
        // 100,000 value, 25,000 margin, 75,000 financed.
        assert!(close(position(&b, R, Product::Mtf).financed, 75_000.0));
        assert_eq!(b.accrue_mtf_interest(T0 + 3_600_000), 0.0, "same day: nothing");
        let daily = 75_000.0 * 0.1549 / 365.0;
        assert!(close(b.accrue_mtf_interest(T0 + DAY_MS), daily));
        assert_eq!(b.accrue_mtf_interest(T0 + DAY_MS + 60_000), 0.0, "charged once a day");
        assert!(close(b.accrue_mtf_interest(T0 + 3 * DAY_MS), 2.0 * daily), "a weekend is two days");

        // Selling half on day 5 charges day 4 at the full amount, then half.
        prices.set(R, 1000.0, T0 + 4 * DAY_MS);
        b.place_order(market(Side::Sell, 50, Product::Mtf, "2"));
        assert!(close(b.accrue_mtf_interest(T0 + 5 * DAY_MS), daily / 2.0));
        let a = b.account();
        assert!(close(a.interest, 4.5 * daily), "{a:?}");
        assert!(close(a.cash, 1_000_000.0 - 4.5 * daily));
        assert!(close(position(&b, R, Product::Mtf).interest, 4.5 * daily));
        // Intraday and CNC are never charged.
        prices.set(T, 100.0, T0 + 5 * DAY_MS);
        b.place_order(req(T, Side::Buy, 10, OrderKind::Market, Product::Cnc, "3"));
        assert!(close(b.accrue_mtf_interest(T0 + 6 * DAY_MS), daily / 2.0));
    }

    #[test]
    fn ist_days_turn_at_ist_midnight() {
        let utc_midnight = 1_765_670_400_000; // 2025-12-14 00:00 UTC = 05:30 IST
        assert_eq!(ist_day(utc_midnight), ist_day(utc_midnight - IST_OFFSET_MS));
        assert_eq!(ist_day(utc_midnight - IST_OFFSET_MS - 1) + 1, ist_day(utc_midnight - IST_OFFSET_MS));
    }

    #[test]
    fn a_snapshot_round_trips() {
        let (prices, b) = setup(PaperConfig { slippage_bps: 3.0, capital: 500_000.0, ..Default::default() });
        prices.set(R, 1000.0, T0);
        b.place_order(market(Side::Buy, 10, Product::Mtf, "1"));
        let resting = b.place_order(limit(Side::Buy, 5, 900.0, "2"));
        b.place_order(market(Side::Sell, 1, Product::Cnc, "rejected"));
        b.accrue_mtf_interest(T0 + DAY_MS);
        let json = b.snapshot().unwrap();

        let back = PaperBroker::restore(&json, prices.clone()).unwrap();
        assert_eq!(back.snapshot().unwrap(), json);
        assert_eq!(back.account(), b.account());
        assert_eq!(back.positions_detail(), b.positions_detail());
        assert_eq!(back.config(), b.config());
        // It carries on where it left off: ids, tags and resting orders.
        assert_eq!(back.place_order(market(Side::Buy, 10, Product::Mtf, "1")).id, OrderId("PAPER-1".into()));
        assert_eq!(back.place_order(market(Side::Buy, 1, Product::Intraday, "new")).id, OrderId("PAPER-4".into()));
        assert_eq!(tick(&prices, &back, R, 899.0, T0 + 2).len(), 1);
        assert_eq!(back.order(&resting.id).unwrap().status, OrderStatus::Filled);
        assert!(matches!(PaperBroker::restore("{", prices), Err(BrokerError::Decode(_))));
    }

    #[test]
    fn roll_day_starts_a_clean_day() {
        let (prices, b) = setup(PaperConfig::default());
        prices.set(R, 100.0, T0);
        b.place_order(market(Side::Buy, 10, Product::Cnc, "1"));
        b.place_order(market(Side::Buy, 5, Product::Intraday, "2"));
        prices.set(R, 110.0, T0 + 1);
        b.place_order(market(Side::Sell, 5, Product::Intraday, "3"));
        b.place_order(limit(Side::Buy, 1, 50.0, "4"));
        b.roll_day();
        let ps = b.positions_detail();
        assert_eq!(ps.len(), 1);
        assert_eq!((ps[0].product, ps[0].qty, ps[0].realised), (Product::Cnc, 10, 0.0));
        let a = b.account();
        assert!(close(a.realised, 50.0), "the total stays");
        assert!(close(a.used, 1000.0), "the resting order expired");
        // A tag from yesterday is free again.
        assert_eq!(b.place_order(market(Side::Sell, 10, Product::Cnc, "1")).status, OrderStatus::Filled);
    }

    #[tokio::test]
    async fn through_the_traits() {
        let prices = Arc::new(Prices::default());
        let paper = Arc::new(PaperBroker::new(PaperConfig::default(), prices.clone()));
        let orders: Arc<dyn Orders> = paper.clone();
        let account: Arc<dyn Account> = paper.clone();
        prices.set(R, 200.0, T0);
        assert_eq!(orders.id(), "paper");
        let caps = orders.caps();
        assert!(caps.paper && caps.orders && caps.account_read && caps.mtf && caps.order_kinds.len() == 4);
        assert!(orders.token().valid);
        assert!(orders.set_token(Secret::new("x")).is_err());

        let o = orders.place(market(Side::Buy, 10, Product::Cnc, "t")).await.unwrap();
        assert_eq!(orders.status(&o.id).await.unwrap().status, OrderStatus::Filled);
        let l = orders.place(limit(Side::Buy, 10, 150.0, "l")).await.unwrap();
        assert_eq!(orders.modify(&l.id, OrderModify { qty: Some(5), ..Default::default() }).await.unwrap().request.qty, 5);
        assert_eq!(orders.cancel(&l.id).await.unwrap().status, OrderStatus::Cancelled);

        let funds = account.funds().await.unwrap();
        assert!(close(funds.used, 2000.0) && close(funds.available, 998_000.0));
        assert_eq!(account.holdings().await.unwrap(), vec![paper_holding(R, 10, 200.0)]);
        assert_eq!(account.positions().await.unwrap()[0].qty, 10);
        assert_eq!(account.orders_today().await.unwrap().len(), 2);
        assert_eq!(account.trades_today().await.unwrap().len(), 1);
    }
}
