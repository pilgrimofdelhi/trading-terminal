use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering};

use tradoor_brokers::BoxFuture;
use tradoor_brokers::dhan::rest::Quote;

use super::*;
use crate::bhavcopy::tests::{put_actions, put_day};
use crate::dhan_eod::{Eod, Stage};

type Quotes = HashMap<InstrumentId, Quote>;

/// Dhan's part, played: what it answers, the token, how often and how much it was asked.
struct Fake {
    answer: Mutex<Result<Quotes, BrokerError>>,
    token: Mutex<TokenInfo>,
    asked: AtomicUsize,
    most: AtomicUsize,
    busy: AtomicBool,
}

impl QuoteSource for Fake {
    fn resolve(&self, symbol: &str) -> Option<InstrumentId> {
        Some(id(symbol))
    }
    fn quotes<'a>(&'a self, ids: &'a [InstrumentId]) -> BoxFuture<'a, Result<Quotes, BrokerError>> {
        self.asked.fetch_add(1, Ordering::Relaxed);
        self.most.fetch_max(ids.len(), Ordering::Relaxed);
        assert!(!self.busy.swap(true, Ordering::Relaxed), "one request at a time");
        let a = self.answer.lock().unwrap().clone().map(|q| q.into_iter().filter(|(k, _)| ids.contains(k)).collect());
        Box::pin(async move {
            tokio::task::yield_now().await;
            self.busy.store(false, Ordering::Relaxed);
            a
        })
    }
    fn token(&self) -> Option<TokenInfo> {
        Some(*self.token.lock().unwrap())
    }
}

fn id(symbol: &str) -> InstrumentId {
    InstrumentId::new(format!("X:{symbol}"))
}

fn date(m: u32, d: u32) -> IstDate {
    IstDate::from_ymd(2026, m, d).unwrap()
}

fn at(d: IstDate, h: u32, min: u32) -> i64 {
    d.at_minute(h * 60 + min)
}

/// Monday 14 December 2026, the day traded in most tests.
fn monday() -> IstDate {
    date(12, 14)
}

struct Rig {
    live: Arc<LiveMarket>,
    nse: Arc<Bhavcopy>,
    indices: Arc<Bhavcopy>,
    fake: Arc<Fake>,
    now: Arc<AtomicI64>,
    root: PathBuf,
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// A stock's close on the `i`th day: a walk of its own, no two alike.
fn close(stock: usize, i: usize) -> f64 {
    let (s, x) = (stock as f64, i as f64);
    let trend = 1.0 + 0.0009 * x * ((s * 0.7).sin() + 0.3) / 1.3;
    let wave = 1.0 + 0.09 * (x / (17.0 + s) + s).sin() + 0.012 * (x * (1.3 + s * 0.11)).sin();
    ((150.0 + 11.0 * s) * trend.max(0.4) * wave * 100.0).round() / 100.0
}

fn volume(stock: usize, i: usize) -> f64 {
    (200_000.0 * (1.5 + (i as f64 * (0.9 + stock as f64 * 0.07)).sin())).round()
}

fn nifty(i: usize) -> f64 {
    ((20_000.0 + 6.0 * i as f64) * (1.0 + 0.06 * (i as f64 / 45.0).sin() + 0.006 * (i as f64 * 1.7).sin()) * 100.0).round() / 100.0
}

/// Weekdays up to `last`, oldest first.
fn weekdays(last: IstDate, n: usize) -> Vec<i64> {
    let mut days: Vec<i64> = (0..).map(|i| last.add_days(-i)).filter(|d| !d.is_weekend()).take(n).map(|d| d.0).collect();
    days.reverse();
    days
}

const TICKERS: [&str; 6] = ["HAL", "BEL", "TITAGARH", "RVNL", "TCS", "INFY"];

fn ticker(stock: usize) -> String {
    TICKERS.get(stock).map_or_else(|| format!("ACME{stock}"), |t| t.to_string())
}

const HEAD: &str = "TckrSymb,SctySrs,ISIN,FinInstrmNm,OpnPric,HghPric,LwPric,ClsPric,PrvsClsgPric,TtlTradgVol\n";

fn day_text(stocks: usize, i: usize) -> String {
    let rows: String = (0..stocks)
        .map(|s| {
            let (c, p) = (close(s, i), if i > 0 { close(s, i - 1) } else { close(s, i) });
            format!("{},EQ,INE{s:06},{} LTD,{p:.2},{:.2},{:.2},{c:.2},{p:.2},{}\n", ticker(s), ticker(s), c.max(p) * 1.004, c.min(p) * 0.996, volume(s, i))
        })
        .collect();
    format!("{HEAD}{rows}")
}

/// `days` weekdays of `stocks` stocks and NIFTY 50 kept up to `last`, and built.
fn rig(name: &str, stocks: usize, days: usize, last: IstDate) -> Rig {
    static N: AtomicUsize = AtomicUsize::new(0);
    let root = std::env::temp_dir().join(format!("tradoor-live-{name}-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    let _ = std::fs::remove_dir_all(&root);
    let nse = Arc::new(Bhavcopy::open(&root, Exch::Nse, "2018-01-01").unwrap());
    let indices = Arc::new(Bhavcopy::open(&root, Exch::NseIndex, "2018-01-01").unwrap());
    for (i, day) in weekdays(last, days).into_iter().enumerate() {
        put_day(&nse, day, &day_text(stocks, i));
        let n = nifty(i);
        put_day(&indices, day, &format!("Index Name,Open Index Value,High Index Value,Low Index Value,Closing Index Value,Volume\nNIFTY 50,{n:.2},{n:.2},{n:.2},{n:.2},0\n"));
    }
    let fake = Arc::new(Fake {
        answer: Mutex::new(Ok(HashMap::new())),
        token: Mutex::new(TokenInfo { valid: true, expires_at: Some(1) }),
        asked: AtomicUsize::new(0),
        most: AtomicUsize::new(0),
        busy: AtomicBool::new(false),
    });
    let now = Arc::new(AtomicI64::new(at(monday(), 11, 0)));
    let clock = now.clone();
    let live = Arc::new(LiveMarket::new(NseClock::new(), vec![nse.clone()], Some(indices.clone()), fake.clone(), Box::new(move || clock.load(Ordering::Relaxed))));
    Rig { live, nse, indices, fake, now, root }
}

impl Rig {
    async fn build(&self) {
        self.indices.rebuild_now().await.unwrap();
        self.nse.rebuild_now().await.unwrap();
    }

    fn set(&self, now: i64) {
        self.now.store(now, Ordering::Relaxed);
    }

    /// Dhan's quotes of the day after `days` of them, last traded at `traded`; `part` of the
    /// day gone. Before the close `close` is the day before's, after it the day's.
    fn quote(&self, stocks: usize, days: usize, traded: i64, part: f64) {
        let of = |s: usize| {
            let (p, c) = (close(s, days - 1), close(s, days));
            let ltp = ((p + (c - p) * part) * 100.0).round() / 100.0;
            Quote { ltp, open: p, high: ltp.max(p) * 1.002, low: ltp.min(p) * 0.998, close: if part < 1.0 { p } else { c }, volume: (volume(s, days) * part).round(), average: ltp, last_trade: Some(traded) }
        };
        let mut q: Quotes = (0..stocks).map(|s| (id(&format!("{}_NS", ticker(s))), of(s))).collect();
        let (p, c) = (nifty(days - 1), nifty(days));
        let ltp = ((p + (c - p) * part) * 100.0).round() / 100.0;
        q.insert(id(NIFTY), Quote { ltp, open: p, high: ltp.max(p), low: ltp.min(p), close: if part < 1.0 { p } else { c }, volume: 0.0, average: 0.0, last_trade: Some(traded) });
        *self.fake.answer.lock().unwrap() = Ok(q);
    }

    fn market(&self) -> &Market {
        self.live.market(Exch::Nse).unwrap()
    }

    fn plan(&self) -> Plan {
        self.live.plan(self.market(), self.now.load(Ordering::Relaxed))
    }

    async fn take(&self) {
        let Plan::Take(day) = self.plan() else { panic!("none due: {:?}", self.plan()) };
        self.live.take(self.market(), day).await;
    }

    fn body(&self, what: What) -> Option<Value> {
        answer_of(Some(&self.live), Caller::Owner, Exch::Nse, what).map(|b| serde_json::from_slice(&b).unwrap())
    }

    fn status(&self) -> Value {
        self.live.status(Exch::Nse).unwrap()
    }

    /// The end of day's answers, as everything but the page's live view reads them.
    fn eod(&self) -> [Option<Bytes>; 5] {
        [self.nse.screens(), self.nse.breadth(), self.nse.health(), self.nse.sectors(), self.nse.regime()]
    }

    fn files(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        fn walk(dir: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
            for f in std::fs::read_dir(dir).unwrap().map(|f| f.unwrap().path()) {
                if f.is_dir() { walk(&f, out) } else { drop(out.insert(f.clone(), std::fs::read(&f).unwrap())) }
            }
        }
        let mut out = BTreeMap::new();
        walk(&self.root, &mut out);
        out
    }
}

fn json_of(b: Option<Bytes>) -> Value {
    serde_json::from_slice(&b.unwrap()).unwrap()
}

/// Enough history for the regime to read (200 days behind the first, 375 to learn from, a month on).
const YEARS: usize = 640;

#[tokio::test]
async fn a_live_reading_at_the_day_s_end_is_the_provisional_build_and_touches_nothing() {
    const STOCKS: usize = 26;
    let friday = date(12, 11);
    let r = rig("end", STOCKS, YEARS, friday);
    // ACME7 splits 1:2, going ex on Monday, as NSE's files listed it on Friday.
    put_actions(&r.nse, friday.0, &[("ACME7", "2026-12-14", "FV SPLT FRM RS 10 TO RS 5")]);
    r.build().await;
    let (before, files) = (r.eod(), r.files());
    assert_eq!(json_of(before[4].clone())["status"], "ready", "a regime to compare");

    // The middle of the session: a partial day.
    r.set(at(monday(), 11, 0));
    r.quote(STOCKS, YEARS, at(monday(), 10, 59), 0.4);
    let halved = |r: &Rig, dhans_previous_close: Option<f64>| {
        if let Ok(q) = r.fake.answer.lock().unwrap().as_mut() {
            let q = q.get_mut(&id("ACME7_NS")).unwrap();
            for v in [&mut q.ltp, &mut q.open, &mut q.high, &mut q.low, &mut q.close] {
                *v = (*v * 50.0).round() / 100.0;
            }
            q.volume *= 2.0;
            if let Some(p) = dhans_previous_close {
                q.close = p;
            }
        }
    };
    // Dhan's previous close may hold the split already: it is no close of today's.
    halved(&r, Some((close(7, YEARS - 1) * 50.0).round() / 100.0));
    r.take().await;
    let breadth = r.body(What::Breadth).unwrap();
    assert_eq!((breadth["live"]["source"].as_str(), breadth["live"]["day"].as_i64(), breadth["live"]["at"].as_i64()), (Some("dhan"), Some(monday().0 * DAY), Some(at(monday(), 11, 0))));
    assert_eq!((breadth["live"]["open"].as_bool(), breadth["live"]["stocks"].as_u64()), (Some(true), Some(STOCKS as u64)));
    assert_eq!(breadth["live"]["early"], json!(tradoor_screens::EARLY));
    assert!(breadth["provisional"].is_null() && breadth.as_object().unwrap().contains_key("provisional"));
    let rows = breadth["days"].as_array().unwrap().clone();
    let eod_rows = json_of(before[1].clone())["days"].as_array().unwrap().clone();
    assert_eq!(rows.len(), eod_rows.len() + 1);
    assert_eq!(rows[..eod_rows.len()], eod_rows[..], "the days before as they were");
    assert_eq!((rows.last().unwrap()["day"].as_i64(), rows.last().unwrap()["stocks"].as_u64()), (Some(monday().0), Some(STOCKS as u64)));
    let health = r.body(What::Health).unwrap();
    let split = health["stocks"].as_array().unwrap().iter().find(|h| h["market"] == "index:ACME7_NS").unwrap().clone();
    let expected = {
        let (p, c) = (close(7, YEARS - 1), close(7, YEARS));
        let ltp = (((p + (c - p) * 0.4) * 100.0).round() / 100.0 * 50.0).round() / 100.0;
        (ltp / (p * 0.5) - 1.0) * 100.0
    };
    assert!((split["change"].as_f64().unwrap() - expected).abs() < 0.02, "the split applied once: {} for {expected}", split["change"]);
    // Smoothness is of whole days: Friday's still, in the health and in every screen's hits.
    let smooth = |body: &Value| -> BTreeMap<String, Value> { body["stocks"].as_array().unwrap().iter().map(|h| (h["market"].as_str().unwrap().into(), h["smooth"].clone())).collect() };
    let friday_s = smooth(&json_of(before[2].clone()));
    assert!(friday_s.values().all(|s| s["score"].is_u64()) && smooth(&health) == friday_s);
    let screened = r.body(What::Screens).unwrap();
    let hits: Vec<&Value> = screened["screens"].as_array().unwrap().iter().flat_map(|s| s["hits"].as_array().unwrap()).collect();
    assert!(!hits.is_empty() && hits.iter().all(|h| h["smooth"] == friday_s[h["market"].as_str().unwrap()]), "the Screener and the info box say the same");

    // A minute on, the same quotes: the same day, counted once, not twice.
    r.set(at(monday(), 11, 1));
    let (first, first_screens) = (breadth["days"].clone(), r.body(What::Screens).unwrap()["screens"].clone());
    r.take().await;
    assert_eq!(r.body(What::Breadth).unwrap()["days"], first, "nothing left over from the last reading");
    assert_eq!(r.body(What::Screens).unwrap()["screens"], first_screens);
    assert_eq!(r.body(What::Breadth).unwrap()["live"]["at"].as_i64(), Some(at(monday(), 11, 1)));

    // Restarted: the days read from the files again give the same reading.
    r.nse.drop_live_base();
    r.set(at(monday(), 11, 2));
    r.take().await;
    assert_eq!(r.body(What::Breadth).unwrap()["days"], first);
    assert_eq!(r.body(What::Screens).unwrap()["screens"], first_screens);
    assert_eq!(r.body(What::Regime).unwrap()["asOf"].as_i64(), Some(monday().0 * DAY));

    // After the close, on the closing quotes.
    r.set(at(monday(), 15, 31));
    r.quote(STOCKS, YEARS, at(monday(), 15, 29), 1.0);
    halved(&r, None);
    r.take().await;
    let live: Vec<Value> = [What::Screens, What::Breadth, What::Health, What::Sectors, What::Regime].into_iter().map(|w| r.body(w).unwrap()).collect();
    assert_eq!((live[0]["live"]["open"].as_bool(), &live[0]["live"]["early"]), (Some(false), &json!([])), "a finished day: nothing drops out of it");

    // Through all of it: the end of day's answers, and every file, byte for byte.
    assert_eq!(r.eod(), before, "what the trades, the picks, the exports and Edge Lab read");
    assert!(r.files() == files, "nothing written");

    // The end of day taken on the same quotes: the same figures, to the last digit.
    let now = at(monday(), 16, 10);
    r.set(now);
    let eod = Eod::for_test(NseClock::new(), vec![r.indices.clone(), r.nse.clone()], r.fake.clone(), Box::new(move || now));
    eod.take(monday().0, Stage::Final).await;
    assert_eq!(eod.status().state, Some("written"));
    let built = r.eod().map(json_of);
    assert_ne!(built[1]["days"], json_of(before[1].clone())["days"]);
    assert_eq!(live[1]["days"], built[1]["days"], "breadth");
    assert_eq!(live[0]["screens"], built[0]["screens"], "screens");
    assert!(built[0]["screens"].as_array().unwrap().iter().filter(|s| !s["hits"].as_array().unwrap().is_empty()).count() > 10, "screens with hits in them");
    assert_eq!(live[2]["stocks"], built[2]["stocks"], "health");
    assert_eq!((&live[3]["groups"], &live[3]["nifty3m"]), (&built[3]["groups"], &built[3]["nifty3m"]), "sectors");
    assert_eq!(live[4]["today"], built[4]["today"], "regime");
    assert_eq!(live[4]["history"], built[4]["history"]);
    for (l, b) in live.iter().zip(&built) {
        let keys = |v: &Value| v.as_object().unwrap().keys().filter(|k| *k != "live").cloned().collect::<Vec<_>>();
        assert_eq!(keys(l), keys(b), "the same shape");
    }

    // The build is in: the live reading steps aside, and none of the day is taken again.
    assert!(r.body(What::Breadth).is_none());
    assert!(matches!(r.plan(), Plan::At(t) if t == at(date(12, 15), 9, 18)));
    // And were one read all the same (a provisional day of today kept): today is not in its own base.
    let base = r.nse.live_base(monday().0).await.unwrap().unwrap();
    assert_eq!(base.newest, friday.0);
    // The build left the next day's base behind, today in it.
    r.nse.rebuild_now().await.unwrap();
    assert_eq!(r.nse.live_base(date(12, 15).0).await.unwrap().unwrap().newest, monday().0);
}

#[tokio::test]
async fn readings_come_all_session_quicker_while_asked_and_once_after_it() {
    let r = rig("plan", 4, 30, date(12, 11));
    r.build().await;
    let first = at(monday(), 9, 18);
    r.set(at(monday(), 8, 0));
    assert_eq!(r.plan(), Plan::At(first));
    r.set(at(monday(), 9, 16));
    assert_eq!(r.plan(), Plan::At(first), "not in the first three minutes");
    assert_eq!((r.status()["state"].as_str(), r.status()["next"].as_i64()), (Some("starting"), Some(first)), "it comes with no page asking, and the status is no ask");
    assert!(r.market().lock().asked.is_none());
    r.quote(4, 30, at(monday(), 9, 17), 0.1);
    assert!(r.body(What::Breadth).is_none());
    assert_eq!(r.status()["next"].as_i64(), Some(first));
    r.set(first);
    r.take().await;
    assert_eq!((r.status()["state"].as_str(), r.status()["at"].as_i64(), r.status()["message"].is_null()), (Some("live"), Some(first), true));
    assert_eq!(r.plan(), Plan::At(first + MINUTE), "a minute between");
    // No page any more: slower, and never too old for the next one opened.
    r.market().lock().asked = None;
    assert_eq!(r.plan(), Plan::At(first + NSE_IDLE_EVERY_MS));
    const { assert!(NSE_IDLE_EVERY_MS < FRESH_MS) };
    // Three minutes without a newer one: the end of day's again.
    r.set(first + 3 * MINUTE);
    assert!(r.body(What::Breadth).is_some());
    r.set(first + 3 * MINUTE + 1);
    assert!(r.body(What::Breadth).is_none());
    assert_eq!(r.status()["state"], "starting");
    // The close: one more a minute after it, none then.
    r.set(at(monday(), 15, 29));
    r.take().await;
    r.set(at(monday(), 15, 30));
    assert_eq!(r.body(What::Breadth).unwrap()["live"]["open"], false);
    assert_eq!(r.plan(), Plan::At(at(monday(), 15, 31)));
    r.set(at(monday(), 15, 31));
    r.quote(4, 30, at(monday(), 15, 29), 1.0);
    r.take().await;
    assert_eq!(r.plan(), Plan::At(at(date(12, 15), 9, 18)));
    assert_eq!((r.status()["state"].as_str(), r.status()["at"].as_i64()), (Some("closed"), Some(at(monday(), 15, 31))));
    // It stands overnight while the day's build is not in, until the next open.
    r.set(at(date(12, 15), 9, 14));
    assert_eq!(r.body(What::Breadth).unwrap()["live"]["day"].as_i64(), Some(monday().0 * DAY));
    r.set(at(date(12, 15), 9, 15));
    assert!(r.body(What::Breadth).is_none(), "another day's session: yesterday's reading is over");
    // A weekend and a holiday have no session.
    r.set(at(date(12, 25), 11, 0));
    assert_eq!(r.plan(), Plan::At(at(date(12, 28), 9, 18)));
    assert_eq!(r.status()["state"], "closed");
}

#[tokio::test]
async fn the_next_day_starts_from_the_new_close() {
    let r = rig("roll", 4, 30, date(12, 11));
    r.build().await;
    r.set(at(monday(), 11, 0));
    r.quote(4, 30, at(monday(), 10, 59), 0.5);
    r.body(What::Breadth);
    r.take().await;
    let tuesday = date(12, 15);
    r.set(at(tuesday, 10, 0));
    // Monday's prices still quoted (nothing traded today): no session, not a live Monday.
    r.take().await;
    assert_eq!(r.status()["state"], "no-session");
    // Monday's file is not in: today would be compared with Friday, two days' moves as one.
    r.quote(4, 31, at(tuesday, 9, 59), 0.5);
    r.set(at(tuesday, 10, 5));
    r.take().await;
    assert_eq!(r.status()["state"], "failed");
    assert!(r.status()["message"].as_str().unwrap().contains("last trading day"), "{}", r.status());
    assert!(r.body(What::Breadth).is_none());
    // The quotes' own previous closes are Friday's: Monday was a holiday no calendar here knew.
    r.quote(4, 30, at(tuesday, 9, 59), 0.5);
    r.set(at(tuesday, 10, 10));
    r.take().await;
    assert_eq!(r.status()["state"], "live");
    // Monday's file in, built: the base is Monday's.
    put_day(&r.nse, monday().0, &day_text(4, 30));
    r.nse.rebuild_now().await.unwrap();
    r.quote(4, 31, at(tuesday, 10, 11), 0.5);
    r.set(at(tuesday, 10, 13));
    r.take().await;
    let days = r.body(What::Breadth).unwrap()["days"].as_array().unwrap().iter().map(|d| d["day"].as_i64().unwrap()).collect::<Vec<_>>();
    assert_eq!(days[days.len() - 3..], [date(12, 11).0, monday().0, tuesday.0], "each day once");
}

#[tokio::test]
async fn a_refused_token_is_said_and_asked_again_only_when_new() {
    let r = rig("token", 4, 30, date(12, 11));
    r.build().await;
    *r.fake.answer.lock().unwrap() = Err(BrokerError::Auth { expired: false });
    assert!(r.body(What::Screens).is_none());
    r.take().await;
    let s = r.status();
    assert_eq!((s["state"].as_str(), s["at"].is_null()), (Some("token-refused"), true));
    assert!(s["message"].as_str().unwrap().contains("Settings"));
    let now = at(monday(), 11, 0);
    assert_eq!(r.plan(), Plan::At(now + MINUTE));
    // Again and again: further and further apart, fifteen minutes at the most.
    for wait in [2, 4, 8, 15, 15] {
        let Plan::At(next) = r.plan() else { panic!() };
        r.set(next);
        r.take().await;
        assert_eq!(r.plan(), Plan::At(next + wait * MINUTE));
    }
    // A new token: at once.
    *r.fake.token.lock().unwrap() = TokenInfo { valid: true, expires_at: Some(2) };
    r.quote(4, 30, at(monday(), 11, 30), 0.5);
    r.take().await;
    assert_eq!(r.status()["state"], "live");
    // One that has run out is not sent at all; the last reading stands its three minutes.
    *r.fake.token.lock().unwrap() = TokenInfo { valid: false, expires_at: Some(2) };
    let asked = r.fake.asked.load(Ordering::Relaxed);
    r.set(r.now.load(Ordering::Relaxed) + MINUTE);
    r.body(What::Screens);
    r.take().await;
    assert_eq!(r.fake.asked.load(Ordering::Relaxed), asked);
    assert_eq!(r.status()["state"], "live");
    r.set(r.now.load(Ordering::Relaxed) + 3 * MINUTE);
    assert_eq!(r.status()["state"], "token-refused");
}

#[tokio::test]
async fn failures_and_thin_sessions_are_no_reading() {
    let r = rig("fail", 4, 30, date(12, 11));
    r.build().await;
    let now = at(monday(), 11, 0);
    // Too many requests: no sooner than Dhan says.
    *r.fake.answer.lock().unwrap() = Err(BrokerError::RateLimited { retry_ms: 5 * MINUTE as u64 });
    r.take().await;
    assert_eq!((r.status()["state"].as_str(), r.plan()), (Some("failed"), Plan::At(now + 5 * MINUTE)));
    // Quotes of Friday's (nothing traded today).
    r.set(now + 5 * MINUTE);
    r.quote(4, 30, at(date(12, 11), 15, 29), 1.0);
    r.take().await;
    assert_eq!(r.status()["state"], "no-session");
    // One stock of four traded today: under half.
    let part = |n: usize, volume: f64| {
        r.quote(4, 30, now, 0.5);
        if let Ok(q) = r.fake.answer.lock().unwrap().as_mut() {
            for s in n..4 {
                q.get_mut(&id(&format!("{}_NS", ticker(s)))).unwrap().volume = volume;
            }
        }
    };
    part(1, 0.0);
    r.set(now + 10 * MINUTE);
    r.take().await;
    assert_eq!(r.status()["state"], "no-session");
    // Three: the fourth is left out of the day, as the end of day leaves it out.
    part(3, 0.0);
    r.set(now + 15 * MINUTE);
    r.take().await;
    assert_eq!(r.body(What::Breadth).unwrap()["live"]["stocks"], 3);
    assert_eq!(r.body(What::Health).unwrap()["stocks"].as_array().unwrap().len(), 4, "but its health stands, at its last close");
    // No NIFTY 50: half the relative-strength screens would be blank, so none at all.
    if let Ok(q) = r.fake.answer.lock().unwrap().as_mut() {
        q.remove(&id(NIFTY));
    }
    r.set(now + 20 * MINUTE);
    r.take().await;
    assert_eq!(r.status()["state"], "failed");
}

#[tokio::test]
async fn dhan_s_figures_are_the_owner_s_alone() {
    let r = rig("who", 4, 30, date(12, 11));
    r.build().await;
    r.quote(4, 30, at(monday(), 10, 59), 0.5);
    r.take().await;
    for what in [What::Screens, What::Breadth, What::Health, What::Sectors, What::Regime] {
        assert!(answer_of(Some(&r.live), Caller::Anonymous, Exch::Nse, what).is_none());
        assert!(answer_of(Some(&r.live), Caller::Account, Exch::Nse, what).is_none());
    }
    assert!(r.market().lock().asked.is_none(), "and their asking starts nothing");
    assert!(answer_of(None, Caller::Owner, Exch::Nse, What::Screens).is_none(), "no Dhan: the end of day's");
    let eod = || ([(header::CACHE_CONTROL, "public, max-age=300")], "eod").into_response();
    let r2 = shown(None, eod());
    assert_eq!(r2.headers()[header::CACHE_CONTROL], "private, no-store");
    assert_eq!(axum::body::to_bytes(r2.into_body(), 99).await.unwrap(), "eod", "the body itself, no `live` in it");
    let live = shown(answer_of(Some(&r.live), Caller::Owner, Exch::Nse, What::Breadth), eod());
    assert_eq!((&live.headers()[header::CACHE_CONTROL], &live.headers()[header::CONTENT_TYPE]), (&HeaderValue::from_static("private, no-store"), &HeaderValue::from_static("application/json")));
    // The status: signed out 401, another account 403, without Dhan `off`.
    assert_eq!(status_answer(Some(&r.live), Caller::Anonymous, None, None).unwrap_err().0, 401);
    assert_eq!(status_answer(Some(&r.live), Caller::Account, Some("b"), None).unwrap_err().0, 403);
    assert_eq!(status_answer(Some(&r.live), Caller::Owner, Some("a"), Some("nyse")).unwrap_err().0, 400);
    let body = |x: Response| async { serde_json::from_slice::<Value>(&axum::body::to_bytes(x.into_body(), 9999).await.unwrap()).unwrap() };
    assert_eq!(body(status_answer(Some(&r.live), Caller::Owner, Some("a"), Some("nse")).unwrap()).await["state"], "live");
    assert_eq!(body(status_answer(None, Caller::Owner, Some("a"), None).unwrap()).await["state"], "off");
}

#[tokio::test]
async fn bse_is_read_at_its_own_pace_by_the_same_task() {
    let r = rig("bse", 4, 30, date(12, 11));
    r.build().await;
    let bse = Arc::new(Bhavcopy::open(&r.root, Exch::Bse, "2018-01-01").unwrap());
    for (i, day) in weekdays(date(12, 11), 30).into_iter().enumerate() {
        put_day(&bse, day, &day_text(3, i).replace(",EQ,", ",A,").replacen("TckrSymb", "FinInstrmId,TckrSymb", 1).lines().enumerate().map(|(n, l)| if n == 0 { format!("{l}\n") } else { format!("50000{n},{l}\n") }).collect::<String>());
    }
    bse.rebuild_now().await.unwrap();
    r.quote(4, 30, at(monday(), 10, 59), 0.5);
    if let Ok(q) = r.fake.answer.lock().unwrap().as_mut() {
        for s in 0..3 {
            let nse = q[&id(&format!("{}_NS", ticker(s)))];
            q.insert(id(&format!("{}_BO", ticker(s))), nse);
        }
    }
    let now = r.now.clone();
    let live = Arc::new(LiveMarket::new(NseClock::new(), vec![r.nse.clone(), bse.clone()], Some(r.indices.clone()), r.fake.clone(), Box::new(move || now.load(Ordering::Relaxed))));
    let task = tokio::spawn(live.clone().run());
    // NSE's comes with no page asking; BSE's does not.
    for _ in 0..500 {
        tokio::time::sleep(Duration::from_millis(20)).await;
        if live.market(Exch::Nse).unwrap().lock().reading.is_some() {
            break;
        }
    }
    assert!(live.ask(Exch::Nse, What::Breadth).is_some(), "there on the first ask");
    assert!(live.market(Exch::Bse).unwrap().lock().reading.is_none());
    assert!(live.ask(Exch::Bse, What::Breadth).is_none());
    let mut body = None;
    for _ in 0..500 {
        tokio::time::sleep(Duration::from_millis(20)).await;
        body = live.ask(Exch::Bse, What::Breadth);
        if body.is_some() {
            break;
        }
    }
    let v: Value = serde_json::from_slice(&body.expect("read within seconds")).unwrap();
    assert_eq!((v["exchange"].as_str(), v["live"]["stocks"].as_u64()), (Some("BSE"), Some(3)));
    let asked = r.fake.asked.load(Ordering::Relaxed);
    assert_eq!(asked, 2, "one reading each");
    assert!(live.ask(Exch::Bse, What::Regime).is_none(), "the regime is NSE's");
    assert_eq!(live.plan(live.market(Exch::Bse).unwrap(), at(monday(), 11, 0)), Plan::At(at(monday(), 11, 0) + BSE_EVERY_MS));
    task.abort();
}

/// How long a reading takes: `cargo test --release -p tradoor-server -- --ignored --nocapture a_reading_of_the_whole_market`.
#[tokio::test]
#[ignore = "a measurement"]
async fn a_reading_of_the_whole_market() {
    const STOCKS: usize = 2_500;
    let r = rig("time", STOCKS, 640, date(12, 11));
    let t = std::time::Instant::now();
    r.build().await;
    println!("a build of 640 days: {:?}", t.elapsed());
    r.quote(STOCKS, 640, at(monday(), 10, 59), 0.5);
    for i in 0..4 {
        if i == 3 {
            r.nse.drop_live_base();
        }
        r.set(at(monday(), 11, i));
        let t = std::time::Instant::now();
        r.take().await;
        println!("reading {i}{}: {:?}, {:?} requests of up to {}", if i == 3 { " (the days read from the files)" } else { "" }, t.elapsed(), r.fake.asked.swap(0, Ordering::Relaxed), r.fake.most.load(Ordering::Relaxed));
    }
    println!("status {}; screens {} kB", r.status(), answer_of(Some(&r.live), Caller::Owner, Exch::Nse, What::Screens).unwrap().len() / 1024);
}

/// A BSE book of the same stocks and closes as NSE's, `stocks` of them, built.
async fn bse_of(r: &Rig, stocks: usize, days: usize) -> Arc<Bhavcopy> {
    let bse = Arc::new(Bhavcopy::open(&r.root, Exch::Bse, "2018-01-01").unwrap());
    bse.set_newer(&r.nse);
    for (i, day) in weekdays(date(12, 11), days).into_iter().enumerate() {
        put_day(&bse, day, &day_text(stocks, i).replace(",EQ,", ",A,").replacen("TckrSymb", "FinInstrmId,TckrSymb", 1).lines().enumerate().map(|(n, l)| if n == 0 { format!("{l}\n") } else { format!("50000{n},{l}\n") }).collect::<String>());
    }
    bse.rebuild_now().await.unwrap();
    bse
}

fn stock<'a>(health: &'a Value, market: &str) -> &'a Value {
    health["stocks"].as_array().unwrap().iter().find(|h| h["market"] == market).unwrap_or_else(|| panic!("{market} is not in the health"))
}

#[tokio::test]
async fn a_split_going_ex_today_is_no_crash_on_bse_either() {
    let r = rig("bse-split", 4, 30, date(12, 11));
    put_actions(&r.nse, date(12, 11).0, &[("BEL", "2026-12-14", "FV SPLT FRM RS 10 TO RS 5")]);
    r.build().await;
    let bse = bse_of(&r, 3, 30).await;
    r.quote(4, 30, at(monday(), 10, 59), 0.5);
    if let Ok(q) = r.fake.answer.lock().unwrap().as_mut() {
        for s in 0..3 {
            let mut of = q[&id(&format!("{}_NS", ticker(s)))];
            if ticker(s) == "BEL" {
                for v in [&mut of.ltp, &mut of.open, &mut of.high, &mut of.low] {
                    *v /= 2.0;
                }
            }
            q.insert(id(&format!("{}_BO", ticker(s))), of);
        }
    }
    let now = r.now.clone();
    let live = LiveMarket::new(NseClock::new(), vec![r.nse.clone(), bse], Some(r.indices.clone()), r.fake.clone(), Box::new(move || now.load(Ordering::Relaxed)));
    live.take(live.market(Exch::Bse).unwrap(), monday().0).await;
    let health: Value = serde_json::from_slice(&live.ask(Exch::Bse, What::Health).unwrap()).unwrap();
    let change = stock(&health, "index:BEL_BO")["change"].as_f64().unwrap();
    assert!(change.abs() < 10.0, "a 1:2 split read as a fall of {change:.1}%");
}

#[tokio::test]
async fn a_stock_not_traded_yet_today_keeps_its_last_close() {
    let r = rig("untraded", 4, 30, date(12, 11));
    r.build().await;
    r.quote(4, 30, at(monday(), 10, 59), 0.5);
    if let Ok(q) = r.fake.answer.lock().unwrap().as_mut() {
        q.get_mut(&id(&format!("{}_NS", ticker(3)))).unwrap().volume = 0.0;
    }
    r.take().await;
    let health = r.body(What::Health).unwrap();
    let h = stock(&health, &format!("index:{}_NS", ticker(3)));
    assert_eq!((h["close"].as_f64(), h["change"].as_f64()), (Some(close(3, 29)), Some(0.0)), "a holding of it is worth its last close, not nothing; today it has not moved");
    assert_eq!(h["vol_ratio"].as_f64(), Some(0.0), "nothing traded today");
    // It is in no count of today's.
    assert_eq!(r.body(What::Breadth).unwrap()["days"].as_array().unwrap().last().unwrap()["stocks"], 3);
}

#[tokio::test]
async fn yesterday_s_close_is_never_taken_for_today_s_after_the_close() {
    let r = rig("rolled", 4, 30, date(12, 11));
    r.build().await;
    // Dhan has not rolled its `close` over at 15:31, and it is not the last close kept: that one was the
    // broker's own last price (a provisional day), or the exchange set a new base (a demerger, a rights issue).
    r.quote(4, 30, at(monday(), 15, 29), 1.0);
    let q = r.fake.answer.lock().unwrap().as_ref().unwrap()[&id("HAL_NS")];
    r.fake.answer.lock().unwrap().as_mut().unwrap().get_mut(&id("HAL_NS")).unwrap().close = close(0, 29) + 0.35;
    r.set(at(monday(), 15, 31));
    r.take().await;
    assert_eq!(stock(&r.body(What::Health).unwrap(), "index:HAL_NS")["close"].as_f64(), Some(q.ltp));
}

#[tokio::test]
async fn after_the_close_a_page_is_told_whether_the_reading_is_the_whole_day_s() {
    let r = rig("whole", 4, 30, date(12, 11));
    r.build().await;
    // First opened after the close: one is on its way.
    r.set(at(monday(), 15, 40));
    assert!(r.body(What::Breadth).is_none());
    assert_eq!(r.status()["state"], "starting");
    // Read at 11:00, then no page until the evening: the morning's, and said to be.
    r.set(at(monday(), 11, 0));
    r.quote(4, 30, at(monday(), 10, 59), 0.5);
    r.take().await;
    r.set(at(monday(), 15, 40));
    let live = r.body(What::Breadth).unwrap()["live"].clone();
    assert_eq!((live["open"].as_bool(), live["whole"].as_bool()), (Some(false), Some(false)));
    r.quote(4, 30, at(monday(), 15, 29), 1.0);
    r.take().await;
    assert_eq!(r.body(What::Breadth).unwrap()["live"]["whole"], true);
    assert_eq!(r.status()["state"], "closed");
}
