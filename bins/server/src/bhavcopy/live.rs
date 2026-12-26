//! A day still being traded, read on top of the kept ones (live_market.rs): the
//! broker's quotes so far taken as the day's bars and put through the very code a
//! build runs (`quoted_rows`, `Chains`, `Tracker::add_day`, `work_out`), so a live
//! reading and the end of day agree by construction.
//!
//! In memory only: nothing here writes a file, and nothing it makes is put where
//! `Bhavcopy::screens`, `breadth`, `health`, `sectors` or `regime` read. Those stay
//! the last close's, for the trades, the picks, the exports and Edge Lab.
//!
//! A reading starts from a [`Base`]: the stocks as they stood after the newest day
//! kept before the one being traded. A rebuild leaves one behind where live readings
//! are on (NSE's); else it is read from the day files, once, on the first ask (every
//! day is read, as a build reads them: some tens of seconds on years of history). It
//! is never changed: each reading adds its day to a copy, so no day is counted twice.
//!
//! One difference from the evening's build is left: on a split's or bonus's ex-date
//! the stock's own bars are adjusted (once, here as there), but the *earlier* days'
//! breadth counts stay the last build's, where a halved price can move a stock over
//! or under the ₹20 floor of the liquid ones. Today's count is exact.

use std::borrow::Cow;
use std::collections::VecDeque;

use axum::body::Bytes;

use super::*;
use crate::screens::{Bar, Counted, KEPT};

/// The stocks as they stood after the newest kept day before the one being traded.
pub struct Base {
    /// That day, days since the epoch.
    pub newest: i64,
    exch: Exch,
    /// Its rows, one a symbol: who is quoted, and their last closes.
    rows: Vec<Row>,
    chains: Chains,
    counted: Counted,
    /// Those stocks' last `KEPT` bars, adjusted, by key.
    bars: HashMap<usize, Vec<Bar>>,
    inputs: Inputs,
    fits: Vec<tradoor_regime::Fit>,
    /// Those stocks' health as of that day: what stands for one with no trade yet today.
    healths: Vec<screens::Health>,
}

impl Base {
    /// The symbols to quote (`RELIANCE_NS`).
    pub fn symbols(&self) -> Vec<String> {
        self.rows.iter().filter_map(|r| symbol_of(&r.symbol, self.exch.suffix())).collect()
    }

    /// How many there are.
    pub fn stocks(&self) -> usize {
        self.rows.len()
    }

    /// Whether the quotes' previous closes are this base's day's, for most of them: told
    /// from the quotes of an open session, where the calendar has a day between that no
    /// file is kept of (a holiday it does not know, or a file still to come).
    pub fn is_the_day_before(&self, quotes: &HashMap<String, EodQuote>) -> bool {
        let (mut same, mut all) = (0, 0);
        for r in &self.rows {
            let Some(q) = symbol_of(&r.symbol, self.exch.suffix()).and_then(|s| quotes.get(&s)) else { continue };
            all += 1;
            same += usize::from(quoted_paise(q.close) == Some(r.close));
        }
        same * 2 > all
    }
}

/// A live reading: each answer as the end of day's, JSON already, `provisional` null.
pub struct LiveDay {
    /// Stocks read.
    pub stocks: usize,
    pub screens: Bytes,
    pub breadth: Bytes,
    pub health: Bytes,
    pub sectors: Bytes,
    /// NSE's, where the regime has a reading.
    pub regime: Option<Bytes>,
}

impl Bhavcopy {
    /// Rebuilds from now on leave a base behind for the next session's live readings.
    pub fn keep_live_base(&self) {
        self.keep_live_base.store(true, Ordering::Relaxed);
    }

    /// The base let go, when no one asks any more: read again on the next ask.
    pub fn drop_live_base(&self) {
        *self.live_base.write().unwrap_or_else(|e| e.into_inner()) = None;
    }

    /// The newest day the served screens and breadth are built on, days since the epoch.
    pub fn built_through(&self) -> i64 {
        self.listing.read().unwrap_or_else(|e| e.into_inner()).newest
    }

    /// The base for a live reading of `day`: the kept one where it is of the newest day
    /// kept before `day`, else read from the files (off the async threads, taking turns
    /// with the builds). `None` with no day kept before it.
    pub async fn live_base(self: &Arc<Self>, day: i64) -> anyhow::Result<Option<Arc<Base>>> {
        let _turn = self.building.lock().await;
        let me = self.clone();
        tokio::task::spawn_blocking(move || me.live_base_now(day)).await?
    }

    pub(super) fn live_base_now(&self, day: i64) -> anyhow::Result<Option<Arc<Base>>> {
        // `day` itself may be kept already (the broker's provisional day): never in its own base.
        let days: Vec<i64> = self.kept_days().into_iter().filter(|d| *d < day).collect();
        let Some(&newest) = days.last() else { return Ok(None) };
        if let Some(b) = self.live_base.read().unwrap_or_else(|e| e.into_inner()).clone().filter(|b| b.newest == newest) {
            return Ok(Some(b));
        }
        let started = std::time::Instant::now();
        let chains = self.chains_of(&days);
        let mut tracker = Tracker::default();
        for &d in &days {
            if let Ok(rows) = self.read_day(d) {
                tracker.add_day(d, &chains.adjusted(d, &rows));
            }
        }
        let listed = chains.listed(newest, self.exch.suffix());
        let held: Vec<(usize, i64, usize)> = listed.keys().filter_map(|&k| tracker.bars_on(k, newest).map(|b| (k, b[0].day, b.len()))).collect();
        let inputs = self.inputs(&listed, &held);
        let base = self.base_of(&chains, &mut tracker, &listed, newest, inputs).map(Arc::new);
        tracing::info!(exchange = self.exch.label(), days = days.len(), ms = started.elapsed().as_millis() as u64, "live readings: the kept days read");
        *self.live_base.write().unwrap_or_else(|e| e.into_inner()) = base.clone();
        Ok(base)
    }

    /// The base after `newest`, from a build's own workings.
    pub(super) fn base_of(&self, chains: &Chains, tracker: &mut Tracker, listed: &HashMap<usize, Stock>, newest: i64, inputs: Inputs) -> Option<Base> {
        let rows = self.read_day(newest).ok()?;
        let bars = chains.adjusted(newest, &rows).into_iter().filter(|(k, _)| listed.contains_key(k)).filter_map(|(k, _)| tracker.bars_of(k).map(|b| (k, b.to_vec()))).collect();
        let healths = work_out(self.exch, tracker, listed, newest, &inputs, &inputs.older, self.bench().as_ref()).healths;
        let mut chains = chains.clone();
        chains.report = Adjustments::default();
        let fits = if self.exch == Exch::Nse { crate::regime::kept_fits(&self.raw) } else { Vec::new() };
        Some(Base { newest, exch: self.exch, rows: pick(&rows).into_iter().cloned().collect(), chains, counted: tracker.counted(), bars, inputs, fits, healths })
    }

    /// The splits and bonuses a reading of `day` applies on top of `base`: those its build
    /// knew, and for BSE, whose build learns them from NSE's once applied there, NSE's
    /// going ex since, which NSE's own files list ahead.
    fn known_live(&self, base: &Base, day: i64) -> HashMap<String, Vec<(i64, f64)>> {
        let mut known = base.chains.known.clone();
        let nse = self.newer.read().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(std::sync::Weak::upgrade);
        if let Some(nse) = nse.filter(|_| self.exch == Exch::Bse) {
            let ahead = nse.known_actions();
            let listing = nse.listing.read().unwrap_or_else(|e| e.into_inner());
            for s in &listing.stocks {
                // A day this base knows of already is not known twice.
                let had = |ex: i64| base.chains.known.get(&s.isin).is_some_and(|l| l.iter().any(|(d, _)| *d == ex));
                let due = ahead.get(&s.ticker).into_iter().flatten().filter(|(ex, _)| *ex > base.newest && *ex <= day && !had(*ex));
                for &action in due {
                    known.entry(s.isin.clone()).or_default().push(action);
                }
            }
        }
        known
    }

    /// A live reading of `day` from the broker's quotes (by symbol, of that day alone),
    /// `nifty` NIFTY 50's price with them, taken `at`, the day `whole` by then or still trading. A stock's price is its last traded one, after the
    /// close too: the quote's `close` may still be the previous day's then, and one that
    /// differs from the close kept here (a base the broker took provisionally, a demerger's
    /// or a rights issue's new base) would pass for today's. `None` when fewer than
    /// `min_share` of the base's stocks were quoted. A stock not traded today is in no
    /// count, but its health stands at its last close, unmoved: a holding of it is not
    /// worth nothing. Reads the kept NIFTY days and nothing else; writes nothing.
    pub fn live_day(&self, base: &Base, day: i64, quotes: &HashMap<String, EodQuote>, nifty: Option<f64>, (at, whole): (i64, bool), min_share: f64) -> anyhow::Result<Option<LiveDay>> {
        let picked: Vec<&Row> = base.rows.iter().collect();
        let known = self.known_live(base, day);
        let due = |r: &Row| due_actions(&known, if base.chains.known_by_isin { &r.isin } else { &r.symbol }, base.newest, day);
        let rows = quoted_rows(&picked, quotes, self.exch, false, due);
        if picked.is_empty() || day <= base.newest || (rows.len() as f64) < min_share * picked.len() as f64 {
            return Ok(None);
        }
        // Not traded yet. One going ex today is left out: its last close is of the old shares.
        let traded: HashSet<&str> = rows.iter().map(|r| r.symbol.as_str()).collect();
        let still: HashSet<String> = picked.iter().filter(|r| !traded.contains(r.symbol.as_str()) && due(r).is_empty()).filter_map(|r| Some(format!("{}:{}", Venue::Index.id(), symbol_of(&r.symbol, self.exch.suffix())?))).collect();
        let mut chains = base.chains.clone();
        chains.known.clone_from(&known);
        chains.add_day(day, &rows);
        let listed = chains.listed(day, self.exch.suffix());
        let today = chains.adjusted(day, &rows);
        // What went ex today, applied to the base's bars here and nowhere else.
        let scaled = |b: &Bar, f: f64| Bar { day: b.day, open: b.open * f, high: b.high * f, low: b.low * f, close: b.close * f, volume: b.volume / f };
        let bars = today.iter().map(|&(k, _)| {
            let f = chains.factor_after(k, base.newest);
            let mut kept = VecDeque::with_capacity(KEPT + 1);
            kept.extend(base.bars.get(&k).into_iter().flatten().map(|b| scaled(b, f)));
            (k, kept)
        });
        let mut tracker = Tracker::resumed(&base.counted, bars);
        tracker.add_day(day, &today);
        let moved: Vec<(usize, f64)> = base.inputs.older.keys().map(|&k| (k, chains.factor_after(k, base.newest))).filter(|(_, f)| *f != 1.0).collect();
        let mut older = Cow::Borrowed(&base.inputs.older);
        for (k, f) in moved {
            if let Some(list) = older.to_mut().get_mut(&k) {
                list.iter_mut().for_each(|b| *b = scaled(b, f));
            }
        }
        let bench = self.bench().map(|mut b| {
            b.retain(|d, _| *d < day);
            b.extend(nifty.map(|n| (day, n)));
            b
        });
        let mut worked = work_out(self.exch, &mut tracker, &listed, day, &base.inputs, &older, bench.as_ref());
        worked.healths.extend(base.healths.iter().filter(|h| still.contains(&h.market)).cloned().map(|h| screens::Health { change: 0.0, vol_ratio: h.vol_ratio.map(|_| 0.0), ..h }));
        // Smoothness is of whole days, as the daily chart measures it: the last close's while this one trades.
        let smooth: HashMap<&str, _> = base.healths.iter().map(|h| (h.market.as_str(), &h.smooth)).collect();
        let hits = worked.screens.iter_mut().flat_map(|s| &mut s.hits).map(|h| (&h.market, &mut h.smooth));
        for (market, now) in worked.healths.iter_mut().map(|h| (&h.market, &mut h.smooth)).chain(hits).filter(|_| !whole) {
            if let Some(&closed) = smooth.get(market.as_str()) {
                now.clone_from(closed);
            }
        }
        let [screens, breadth, health, sectors] = worked.bodies(self.exch, day, at, None, &tracker.breadth)?;
        let regime = if self.exch == Exch::Nse && nifty.is_some() { crate::regime::reading(&tracker.breadth, &tracker.hits, bench.as_ref(), &base.fits) } else { None };
        Ok(Some(LiveDay { stocks: rows.len(), screens, breadth, health, sectors, regime }))
    }
}
