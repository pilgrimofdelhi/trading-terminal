//! Round trips from fills: Dhan's trade book (`{data}/account/trades/`) and
//! the paper orders no managed position holds. Per stock and product, in
//! time order: a trade opens when the position leaves flat and closes when
//! it is flat again; each sale is matched first-in first-out against the
//! buys (realised P&L), a sale past the position flips it (intraday) or is
//! a sale of shares bought before the files began (delivery: an "orphan",
//! no entry known). An intraday position still open on a later day that a
//! delivery (CNC/MTF) sale meets was converted at the broker: it carries on
//! as that product (MIS→MTF, MIS→CNC).

use std::collections::{HashMap, VecDeque};

use tradoor_brokers::IstDate;

const EPS: f64 = 1e-9;

#[derive(Clone, Debug, PartialEq)]
pub struct RawFill {
    pub ts: i64,
    pub market: String,
    pub symbol: String,
    pub buy: bool,
    pub qty: f64,
    pub price: f64,
    /// `intraday`, `cnc`, `mtf` or `margin`.
    pub product: String,
    pub order: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Episode {
    pub market: String,
    pub symbol: String,
    /// The product it is held in now.
    pub product: String,
    /// Converted at the broker from this product (`intraday`).
    pub converted_from: Option<String>,
    pub long: bool,
    /// Each fill, and whether it opened (true) or reduced the position.
    pub fills: Vec<(RawFill, bool)>,
    lots: VecDeque<(f64, f64)>,
    pub realised: f64,
    pub closed: bool,
    /// A sale with no buy in the files: its entry is not known.
    pub orphan: bool,
}

impl Episode {
    fn start(f: &RawFill, qty: f64) -> Self {
        let mut ep = Episode { market: f.market.clone(), symbol: f.symbol.clone(), product: f.product.clone(), long: f.buy, ..Episode::default() };
        ep.lots.push_back((qty, f.price));
        ep.fills.push((RawFill { qty, ..f.clone() }, true));
        ep
    }

    /// Reduces the position by up to `qty` at `f`'s price; answers what was matched.
    fn reduce(&mut self, f: &RawFill, qty: f64) -> f64 {
        let mut left = qty;
        let dir = if self.long { 1.0 } else { -1.0 };
        while left > EPS {
            let Some((lq, lp)) = self.lots.front_mut() else { break };
            let q = left.min(*lq);
            self.realised += (f.price - *lp) * q * dir;
            *lq -= q;
            left -= q;
            if *lq <= EPS {
                self.lots.pop_front();
            }
        }
        let matched = qty - left;
        if matched > EPS {
            self.fills.push((RawFill { qty: matched, ..f.clone() }, false));
        }
        if self.lots.is_empty() {
            self.closed = true;
        }
        matched
    }
}

fn delivery(product: &str) -> bool {
    product != "intraday"
}

/// The round trips of `fills`, in the order each began.
pub fn episodes(mut fills: Vec<RawFill>) -> Vec<Episode> {
    // Stable: fills of one moment keep the order they were written in.
    fills.sort_by_key(|f| f.ts);
    let mut eps: Vec<Episode> = Vec::new();
    let mut open: HashMap<(String, String), usize> = HashMap::new();
    for f in fills {
        if !(f.qty > EPS && f.price.is_finite() && f.price > 0.0) {
            continue;
        }
        let key = (f.market.clone(), f.product.clone());
        let mut left = f.qty;
        while left > EPS {
            match open.get(&key).copied() {
                Some(i) if eps[i].long == f.buy => {
                    eps[i].lots.push_back((left, f.price));
                    eps[i].fills.push((RawFill { qty: left, ..f.clone() }, true));
                    left = 0.0;
                }
                Some(i) => {
                    left -= eps[i].reduce(&f, left);
                    if eps[i].closed {
                        open.remove(&key);
                    }
                    if left > EPS && delivery(&f.product) && !f.buy {
                        eps.push(orphan(&f, left));
                        left = 0.0;
                    }
                }
                None => {
                    if !f.buy && delivery(&f.product) {
                        // A delivery sale with nothing held in it: an intraday position of an
                        // earlier day was converted, or the shares predate the files.
                        let ikey = (f.market.clone(), "intraday".to_string());
                        let day = IstDate::of_ms(f.ts);
                        if let Some(i) = open.get(&ikey).copied().filter(|&i| eps[i].long && eps[i].fills.first().is_some_and(|(x, _)| IstDate::of_ms(x.ts) <= day)) {
                            open.remove(&ikey);
                            eps[i].converted_from = Some("intraday".into());
                            eps[i].product = f.product.clone();
                            open.insert(key.clone(), i);
                            continue;
                        }
                        eps.push(orphan(&f, left));
                        left = 0.0;
                    } else {
                        open.insert(key.clone(), eps.len());
                        eps.push(Episode::start(&f, left));
                        left = 0.0;
                    }
                }
            }
        }
    }
    eps
}

fn orphan(f: &RawFill, qty: f64) -> Episode {
    Episode { market: f.market.clone(), symbol: f.symbol.clone(), product: f.product.clone(), long: true, fills: vec![(RawFill { qty, ..f.clone() }, false)], closed: true, orphan: true, ..Episode::default() }
}

/// Stable ids: `{prefix}-{YYYYMMDD}-{SYMBOL}-{n}`, `n` counting the stock's trades begun that day.
pub fn ids(eps: &[Episode], prefix: &str) -> Vec<String> {
    let mut n: HashMap<(String, String), u32> = HashMap::new();
    eps.iter()
        .map(|ep| {
            let ts = ep.fills.first().map(|(f, _)| f.ts).unwrap_or(0);
            let (y, m, d) = IstDate::of_ms(ts).ymd();
            let day = format!("{y:04}{m:02}{d:02}");
            let sym: String = ep.symbol.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
            let c = n.entry((day.clone(), sym.clone())).or_default();
            *c += 1;
            format!("{prefix}-{day}-{sym}-{c}")
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: i64 = 86_400_000;
    /// 2026-12-14 10:00 IST.
    const T0: i64 = 1_797_222_600_000;

    fn fill(ts: i64, buy: bool, qty: f64, price: f64, product: &str, order: &str) -> RawFill {
        RawFill { ts, market: "index:AAA_NS".into(), symbol: "AAA".into(), buy, qty, price, product: product.into(), order: order.into() }
    }

    #[test]
    fn fifo_round_trips_by_hand() {
        // Buy 10 @ 100 and 10 @ 110, sell 15 @ 120, then 5 @ 90.
        let eps = episodes(vec![
            fill(T0, true, 10.0, 100.0, "intraday", "o1"),
            fill(T0 + 60_000, true, 10.0, 110.0, "intraday", "o2"),
            fill(T0 + 120_000, false, 15.0, 120.0, "intraday", "o3"),
            fill(T0 + 180_000, false, 5.0, 90.0, "intraday", "o4"),
        ]);
        assert_eq!(eps.len(), 1);
        let e = &eps[0];
        assert!(e.closed && e.long && !e.orphan);
        // FIFO: 10×(120−100) + 5×(120−110) + 5×(90−110) = 200 + 50 − 100 = 150.
        assert!((e.realised - 150.0).abs() < 1e-9, "{}", e.realised);
        assert_eq!(e.fills.iter().filter(|(_, o)| !o).count(), 2);
    }

    #[test]
    fn a_sale_past_flat_flips_intraday_and_shorts_book_the_other_way() {
        let eps = episodes(vec![fill(T0, true, 10.0, 100.0, "intraday", "a"), fill(T0 + 1, false, 15.0, 105.0, "intraday", "b"), fill(T0 + 2, true, 5.0, 101.0, "intraday", "c")]);
        assert_eq!(eps.len(), 2);
        assert!((eps[0].realised - 50.0).abs() < 1e-9);
        assert!(!eps[1].long && eps[1].closed);
        // Short 5 @ 105, covered @ 101: +20.
        assert!((eps[1].realised - 20.0).abs() < 1e-9);
    }

    #[test]
    fn products_are_kept_apart_and_a_later_delivery_sale_converts_an_open_intraday_buy() {
        let eps = episodes(vec![
            fill(T0, true, 10.0, 100.0, "intraday", "a"),
            fill(T0 + 1000, true, 4.0, 50.0, "cnc", "b"),
            // The next day: an MTF sale with no MTF bought: the intraday buy was converted.
            fill(T0 + DAY, false, 10.0, 104.0, "mtf", "c"),
        ]);
        assert_eq!(eps.len(), 2);
        let mis = &eps[0];
        assert_eq!((mis.product.as_str(), mis.converted_from.as_deref(), mis.closed), ("mtf", Some("intraday"), true));
        assert!((mis.realised - 40.0).abs() < 1e-9);
        assert!(!eps[1].closed, "the CNC buy is still held");
    }

    #[test]
    fn a_delivery_sale_of_older_shares_is_an_orphan() {
        let eps = episodes(vec![fill(T0, false, 3.0, 200.0, "cnc", "a")]);
        assert_eq!(eps.len(), 1);
        assert!(eps[0].orphan && eps[0].closed);
    }

    #[test]
    fn ids_count_per_stock_and_day() {
        let eps = episodes(vec![fill(T0, true, 1.0, 100.0, "intraday", "a"), fill(T0 + 1, false, 1.0, 101.0, "intraday", "b"), fill(T0 + 2, true, 1.0, 100.0, "intraday", "c")]);
        assert_eq!(ids(&eps, "dhan"), ["dhan-20261214-AAA-1", "dhan-20261214-AAA-2"]);
    }
}
