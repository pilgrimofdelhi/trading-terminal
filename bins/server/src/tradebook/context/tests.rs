//! What an entry was, its split and its charges, on days made by hand. Invented trades only.

use super::*;

const DAY0: i64 = 20_000;

/// Days from `DAY0` on, one a calendar day, each closing at `closes[i]`, its high 1% over and its low 1% under, 1,000 shares.
fn bars(closes: &[f64]) -> Vec<Bar> {
    closes.iter().enumerate().map(|(i, &c)| Bar { day: DAY0 + i as i64, open: c, high: c * 1.01, low: c * 0.99, close: c, volume: 1_000.0 }).collect()
}

fn t(symbol: &str, isin: &str, day: i64, buy: bool, qty: f64, price: f64, order: &str) -> Trade {
    Trade { symbol: symbol.into(), isin: isin.into(), date: day_str(day), time: String::new(), exchange: "NSE".into(), buy, qty, price, id: format!("{order}{day}{buy}"), order: order.into(), was: Vec::new() }
}

struct Made {
    bars: Vec<Bar>,
    events: Vec<Event>,
    generation: std::sync::atomic::AtomicU64,
    asked: std::sync::atomic::AtomicU64,
}

impl Made {
    fn new(bars: Vec<Bar>, events: Vec<Event>) -> Self {
        Self { bars, events, generation: 1.into(), asked: 0.into() }
    }
}

impl Prices for Made {
    fn find(&self, names: &[(String, String)]) -> Option<Found> {
        self.asked.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        names.iter().any(|(s, _)| s == "AAA").then(|| Found { symbol: "AAA_NS".into(), sector: Some("Power".into()), events: self.events.clone() })
    }
    fn bars(&self, _: &str) -> Vec<Bar> {
        self.bars.clone()
    }
    fn nifty(&self) -> HashMap<i64, f64> {
        (0..400).map(|i| (DAY0 + i, 100.0)).collect()
    }
    fn regime(&self) -> BTreeMap<i64, u8> {
        // Up to day 99, down from day 100 on.
        (0..400).map(|i| (DAY0 + i, if i < 100 { 2 } else { 0 })).collect()
    }
    fn charges(&self) -> ChargesModel {
        ChargesModel::default()
    }
    fn generation(&self) -> u64 {
        self.generation.load(std::sync::atomic::Ordering::SeqCst)
    }
}

#[test]
fn each_setup_by_hand() {
    // 250 days at 100: every average 100, the highest price 101.
    let flat = bars(&[100.0; 250]);
    assert_eq!(setup_of(&flat, 99.9), "below200");
    assert_eq!(setup_of(&flat, 100.5), "other", "within the range, and under no high");
    assert_eq!(setup_of(&flat, 101.0), "other", "at the high is not over it");
    assert_eq!(setup_of(&flat, 101.1), "breakout");
    assert_eq!(setup_of(&flat, 119.9), "breakout");
    assert_eq!(setup_of(&flat, 120.0), "extended", "20% over the 50-day average, breakout or not");
    // Under 50 days of prices: not said. From 50 to 199, the 200-day average is not asked for.
    assert_eq!(setup_of(&flat[..49], 101.1), "short");
    assert_eq!(setup_of(&flat[..50], 99.0), "other");
    assert_eq!(setup_of(&flat[..50], 101.1), "breakout");
}

#[test]
fn a_pullback_is_to_the_nearest_average_after_a_fall_in_a_rising_stock() {
    // Up 0.5 a day from 100 to 199.5 over 200 days: the 50-day average is 187.25, the 20-day 194.75, the 10-day 197.25,
    // the 20-day high 201.495; 5% under it is 191.42.
    let up = bars(&(0..200).map(|i| 100.0 + 0.5 * i as f64).collect::<Vec<_>>());
    // 191: 1.9% under the 20-day average, 2.0% over the 50-day.
    assert_eq!(setup_of(&up, 191.0), "pullback20");
    assert_eq!(setup_of(&up, 188.0), "pullback50");
    assert_eq!(setup_of(&up, 192.0), "other", "4.7% under the high is no pullback");
    assert_eq!(setup_of(&up, 180.0), "other", "3.9% under the 50-day, and near nothing");
    // The same fall in a stock whose 50-day average is not rising.
    let mut down = bars(&(0..60).map(|i| 200.0 - 0.5 * i as f64).collect::<Vec<_>>());
    down.iter_mut().for_each(|b| b.volume = 1.0);
    // The last close 170.5, the 10-day average 172.75, the 20-day high 181.8.
    assert_eq!(setup_of(&down, 172.0), "other");
}

#[test]
fn an_entry_reads_only_the_days_before_it() {
    let (nifty, regime) = { let m = Made::new(Vec::new(), Vec::new()); (m.nifty(), m.regime()) };
    let mut b = bars(&[100.0; 250]);
    let day = DAY0 + 249;
    let was = entry(&b, day, 101.5, 1.0, &nifty, &regime);
    assert_eq!((was.setup, was.from50, was.from200, was.from_high, was.rs, was.regime), ("breakout", Some(1.5), Some(1.5), Some(0.5), Some(0.0), Some(0)));
    assert_eq!((was.day_volume, was.day_pivot), (Some(1.0), Some(false)));
    // The entry day's own candle and every day after it changed out of all knowing: the setup, RS and regime stay.
    b[249] = Bar { day, open: 100.0, high: 160.0, low: 60.0, close: 150.0, volume: 9_000.0 };
    b.push(Bar { day: day + 1, open: 500.0, high: 500.0, low: 1.0, close: 2.0, volume: 1.0 });
    let now = entry(&b, day, 101.5, 1.0, &nifty, &regime);
    assert_eq!((now.setup, now.from50, now.from200, now.from_high, now.rs, now.regime), (was.setup, was.from50, was.from200, was.from_high, was.rs, was.regime));
    assert_eq!((now.day_volume, now.day_pivot), (Some(9.0), Some(true)), "what is of the day itself moves");
    // The regime is the day before's: day 100 is the first down day, so an entry on it was made in an uptrend.
    assert_eq!(entry(&b, DAY0 + 100, 100.0, 1.0, &nifty, &regime).regime, Some(2));
    assert_eq!(entry(&b, DAY0 + 101, 100.0, 1.0, &nifty, &regime).regime, Some(0));
}

#[test]
fn an_entry_that_cannot_be_placed_says_why() {
    let (nifty, regime) = { let m = Made::new(Vec::new(), Vec::new()); (m.nifty(), m.regime()) };
    let b = bars(&[100.0; 100]);
    assert_eq!(entry(&b, DAY0 + 20, 100.0, 1.0, &nifty, &regime).setup, "short");
    assert_eq!(entry(&b, DAY0, 100.0, 1.0, &nifty, &regime).setup, "short", "its first day");
    assert_eq!(entry(&b, DAY0 + 200, 100.0, 1.0, &nifty, &regime).setup, "none", "its days ended long before");
    assert_eq!(entry(&b, DAY0 - 5, 100.0, 1.0, &nifty, &regime).setup, "none", "nor begun");
    assert_eq!(entry(&b, DAY0 + 90, 500.0, 1.0, &nifty, &regime).setup, "scale", "five times the chart's price");
    assert_eq!(entry(&b, DAY0 + 90, 500.0, 0.2, &nifty, &regime).setup, "other", "a 1-for-5 split since: the same price");
    // Today's day not in yet: the setup stands, the day's own figures wait.
    let today = entry(&b, DAY0 + 101, 102.0, 1.0, &nifty, &regime);
    assert_eq!((today.setup, today.day_volume, today.day_pivot), ("breakout", None, None));
}

#[test]
fn one_stock_by_one_name() {
    // As web/src/lib/trade-analytics.test.ts.
    let rows = [("AAA", "INE111A01017"), ("AAA", "INE111A01025"), ("NEWAAA", "INE111A01025"), ("AAA", ""), ("AAA", "INE222B01011"), ("BEES", "INF732E01011"), ("BEES", "INF204KB14I2"), ("BEES2", "INF204KB14I2"), ("GOLDX", "INF204KB17I5"), ("PLAIN", "")];
    let list: Vec<Trade> = rows.iter().enumerate().map(|(i, (s, isin))| t(s, isin, DAY0 + i as i64, true, 1.0, 1.0, "o")).collect();
    assert_eq!(stock_keys(&list), ["INE111A01", "INE111A01", "INE111A01", "INE111A01", "INE222B01", "INF732E01011", "INF732E01011", "INF732E01011", "INF204KB17I5", "PLAIN"]);
}

#[test]
fn a_split_a_bonus_and_a_demerger_are_told_apart() {
    assert_eq!([0.5, 0.2, 2.0 / 3.0, 10.0].map(clean_ratio), [Some(0.5), Some(0.2), Some(2.0 / 3.0), Some(10.0)]);
    assert_eq!([0.97, 0.72, 0.853].map(clean_ratio), [None, None, None]);
    let of = |f: f64, p: &[&str]| action_of(f, p.iter().copied());
    assert_eq!(of(0.2, &["FVSPLT FRM RS 10 TO RS 2"]), (Kind::Split, 0.2));
    assert_eq!(of(0.5, &["BONUS 1:1"]), (Kind::Bonus, 0.5));
    assert_eq!(of(0.5, &["BONUS 1:1", "INTDIV - RS 2 PER SHARE"]), (Kind::Bonus, 0.5), "a dividend beside it is no matter");
    assert_eq!(of(0.1, &["BONUS 1:1", "FV SPLT FRM RS 5 TO RE 1"]), (Kind::Split, 0.1), "both on one day");
    assert_eq!(of(0.1, &["BONUS 1:1/FV SPLT FRM RS 5 TO RE 1"]), (Kind::Split, 0.1), "in one line");
    assert_eq!(of(0.5, &["BONUS 1:1", "BONUS 1:1"]), (Kind::Bonus, 0.5), "listed on two dates, once");
    assert_eq!((of(0.5, &[]), of(0.5, &["INTDIV - RS 2 PER SHARE"])), ((Kind::Split, 0.5), (Kind::Split, 0.5)), "nothing said: a split");
    // Exact, as shares are: 200.65 over 1,003.35 is a 1-for-5 split.
    assert_eq!(of(200.65 / 1003.35, &[]), (Kind::Split, 0.2));
    assert_eq!(of(66.7 / 100.0, &["BONUS 1:2"]), (Kind::Bonus, 2.0 / 3.0));
    assert_eq!([of(0.5, &["DEMERGER"]).0, of(0.5, &["RIGHTS 1:1 @ PREMIUM RS 10"]).0, of(0.72, &[]).0], [Kind::Other; 3]);
}

#[test]
fn charges_by_part_of_a_day_by_hand() {
    // 100 bought at 100 and 40 sold at 110: 40 intraday, 60 to delivery.
    let (buy, sell) = (t("AAA", "INE111A01017", DAY0, true, 100.0, 100.0, "1"), t("AAA", "INE111A01017", DAY0, false, 40.0, 110.0, "2"));
    let model = zerodha(ChargesModel::default());
    let got = charges_of(&[&buy, &sell], &model);
    // Intraday: brokerage 1.2 + 1.32 = 2.52; STT 0.025% of 4,400 = 1.1; exchange 0.00297% of 8,400 = 0.25; SEBI 0.01;
    // GST 18% of 2.77788 = 0.5; stamp 0.003% of 4,000 = 0.12.
    assert_eq!(got[0], 4.5);
    // Delivery, 6,000 bought: no brokerage; STT 6; exchange 0.18; SEBI 0.01; GST 0.03; stamp 0.9.
    assert_eq!(got[1], 7.12);
    assert_eq!(got[2], 0.0);
    // Sold from holdings, 6,600: STT 6.6; exchange 0.2; SEBI 0.01; ₹13 for the depository; GST 18% of 13.20262 = 2.38.
    let out = t("AAA", "INE111A01017", DAY0 + 1, false, 60.0, 110.0, "3");
    assert_eq!(charges_of(&[&out], &model), [0.0, 0.0, 22.19]);
    // A fund pays no STT.
    let fund = Trade { isin: "INF111A01017".into(), ..out };
    assert_eq!(charges_of(&[&fund], &model), [0.0, 0.0, 15.59]);
}

#[test]
fn a_book_s_context_with_a_split_a_jump_and_a_stock_not_here() {
    let mut closes = vec![100.0; 120];
    closes.extend([40.0; 30]);
    let made = Made::new(bars(&closes), vec![Event { day: DAY0 + 90, factor: 0.2, kind: Kind::Split }, Event { day: DAY0 + 10, factor: 0.5, kind: Kind::Split }, Event { day: DAY0 + 92, factor: 0.5, kind: Kind::Bonus }]);
    let book = Book {
        trades: vec![
            t("AAA", "INE111A01017", DAY0 + 80, true, 10.0, 1020.0, "1"),
            t("ZZZ", "INE999Z01017", DAY0 + 81, true, 10.0, 50.0, "2"),
            t("AAA", "INE111A01025", DAY0 + 95, false, 50.0, 100.0, "3"),
        ],
    };
    let c = work_out(&book, &made);
    let a = &c.stocks["INE111A01"];
    assert_eq!((a.market.as_deref(), a.sector.as_deref()), (Some("index:AAA_NS"), Some("Power")));
    // The split before the first buy is no matter; the fall past any split is told.
    assert_eq!(a.events, vec![(day_str(DAY0 + 90), 0.2, "split"), (day_str(DAY0 + 92), 0.5, "bonus"), (day_str(DAY0 + 120), 0.4, "jump")]);
    // 1,020 before a 1-for-5 split and a 1:1 bonus is 102 on the chart: over the 101 high.
    assert_eq!(a.days[&day_str(DAY0 + 80)].entry.as_ref().map(|e| (e.setup, e.from50)), Some(("breakout", Some(2.0))));
    assert!(a.days[&day_str(DAY0 + 95)].entry.is_none(), "a day with nothing bought has no entry");
    let z = &c.stocks["INE999Z01"];
    assert!(z.market.is_none() && z.days[&day_str(DAY0 + 81)].entry.is_none() && z.days[&day_str(DAY0 + 81)].charges[1] > 0.0);
    assert_eq!(c.left, 0);
    // What came after the sale of day 95, split and bonus over: NIFTY's days run on past the stock's last, day 149.
    assert_eq!(a.last, Some((day_str(DAY0 + 149), 40.0)));
    let sold = a.days[&day_str(DAY0 + 95)].after.clone().unwrap();
    assert_eq!(sold, After { d21: Some((day_str(DAY0 + 116), Some(100.0), Some(100.0))), d63: Some((day_str(DAY0 + 158), Some(40.0), Some(100.0))), d126: Some((day_str(DAY0 + 221), None, None)), d252: Some((day_str(DAY0 + 347), None, None)), now: Some((day_str(DAY0 + 399), None, None)), fall: None });
    assert!(a.days[&day_str(DAY0 + 80)].after.is_none(), "nothing sold");
    assert!(z.last.is_none());
    assert_eq!((c.nifty[0].clone(), c.nifty.len()), ((day_str(DAY0 + 70), 100.0), 330));
}

#[test]
fn after_a_sale_by_sessions_reached_missed_and_not_yet() {
    // Closing at 100, 101, … a day, 400 days.
    let up: Vec<Bar> = bars(&(0..400).map(|i| 100.0 + i as f64).collect::<Vec<_>>());
    let days: Vec<i64> = up.iter().map(|b| b.day).collect();
    let at = |i: i64| Some((day_str(DAY0 + i), Some(100.0 + i as f64), Some(100.0 + i as f64)));
    let none = |i: i64| Some((day_str(DAY0 + i), None, None));
    let flat = |i: i64| Some(Fall { worst: 0.0, from: day_str(DAY0 + i), to: day_str(DAY0 + i), ..Fall::default() });
    // Sold on day 10: days 31, 73, 136 and 262, and the last, 399.
    assert_eq!(after(&up, &days, DAY0 + 10, 100.0, 1.0), After { d21: at(31), d63: at(73), d126: at(136), d252: at(262), now: at(399), fall: flat(10) });
    // A 1-for-5 split since: in the shares sold, five times as much, at every span.
    let split = after(&up, &days, DAY0 + 10, 100.0, 0.2);
    let closes = [split.d21, split.d63, split.d126, split.d252, split.now].map(|l| l.unwrap().1.unwrap());
    assert_eq!(closes, [655.0, 865.0, 1180.0, 1810.0, 2495.0]);
    // Exactly as many sessions ago as the span, and one short.
    let on = |i: i64| after(&up, &days, DAY0 + i, 100.0, 1.0);
    assert_eq!((on(378).d21, on(379).d21), (at(399), None));
    assert_eq!((on(336).d63, on(337).d63), (at(399), None));
    assert_eq!((on(273).d126, on(274).d126), (at(399), None));
    assert_eq!((on(147).d252, on(148).d252), (at(399), None));
    assert_eq!((on(398).now, on(399)), (at(399), After::default()), "sold on the last day: nothing after it yet");
    // Its last close days before a session stands; one long before does not, and is no "not yet".
    let gone = after(&up[..25], &days, DAY0 + 10, 100.0, 1.0);
    assert_eq!(gone, After { d21: Some((day_str(DAY0 + 31), Some(124.0), Some(124.0))), d63: none(73), d126: none(136), d252: none(262), now: none(399), fall: None });
    assert_eq!(after(&up[..11], &days, DAY0 + 10, 100.0, 1.0).d21, none(31), "no close since the sale");
    assert_eq!(after(&[], &days, DAY0 + 10, 100.0, 1.0).now, none(399));
    // Today's is the stock's own latest, up to ten days behind the market's.
    assert_eq!((after(&up[..390], &days, DAY0 + 10, 100.0, 1.0).now, after(&up[..389], &days, DAY0 + 10, 100.0, 1.0).now), (at(389), none(399)));
    // The highest close is of closes up to each session.
    let mut peak = up.clone();
    peak[50].close = 500.0;
    let seen = after(&peak, &days, DAY0 + 10, 100.0, 1.0);
    assert_eq!([seen.d21, seen.d63, seen.now].map(|l| l.unwrap().2), [Some(131.0), Some(500.0), Some(500.0)]);
}

#[tokio::test]
async fn the_answer_is_the_owner_s_alone_private_and_kept() {
    use crate::brokers::Caller;
    let d = std::env::temp_dir().join(format!("stonky-tbc-{}-{}", std::process::id(), tradoor_store::now_ms()));
    std::fs::create_dir_all(&d).unwrap();
    let auth: Auth = Arc::new(|h: HeaderMap| -> tradoor_brokers::BoxFuture<'static, (Caller, Option<String>)> {
        let who = h.get("x-who").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
        Box::pin(async move {
            match who.as_str() {
                "owner" => (Caller::Owner, Some("owner-account-0000".to_string())),
                "other" => (Caller::Account, Some("other-account-0000".to_string())),
                _ => (Caller::Anonymous, None),
            }
        })
    });
    let book = Tradebook::new(&d);
    book.add(vec![t("AAA", "INE111A01017", DAY0 + 80, true, 10.0, 102.0, "1")]).unwrap();
    let made = Arc::new(Made::new(bars(&[100.0; 120]), Vec::new()));
    let app: Router = Router::new().nest("/api", router(ContextApi { book: book.clone(), prices: made.clone(), auth, kept: Default::default() }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/api/tradebook/context", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let http = reqwest::Client::new();
    let ask = |who: &'static str| http.get(&url).header("x-who", who).send();
    let asked = || made.asked.load(std::sync::atomic::Ordering::SeqCst);
    assert_eq!(ask("").await.unwrap().status().as_u16(), 401);
    assert_eq!(ask("other").await.unwrap().status().as_u16(), 403);
    assert_eq!(asked(), 0, "nothing worked out for anyone else");
    let res = ask("owner").await.unwrap();
    assert_eq!((res.status().as_u16(), res.headers()["cache-control"].to_str().unwrap()), (200, "private, no-store"));
    let v: serde_json::Value = serde_json::from_str(&res.text().await.unwrap()).unwrap();
    let entry = &v["stocks"]["INE111A01"]["days"][day_str(DAY0 + 80)]["entry"];
    assert_eq!((entry["setup"].as_str(), entry["dayPivot"].as_bool()), (Some("breakout"), Some(false)));
    ask("owner").await.unwrap();
    assert_eq!(asked(), 1, "the same answer again, not worked out again");
    // New days, then a new trade: each works it out anew.
    made.generation.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    ask("owner").await.unwrap();
    book.add(vec![t("AAA", "INE111A01017", DAY0 + 90, false, 10.0, 110.0, "2")]).unwrap();
    let v: serde_json::Value = serde_json::from_str(&ask("owner").await.unwrap().text().await.unwrap()).unwrap();
    assert_eq!(asked(), 3);
    assert_eq!(v["stocks"]["INE111A01"]["days"].as_object().unwrap().len(), 2);
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn the_falls_after_a_sale_by_hand() {
    let days = |closes: &[f64]| bars(closes);
    let on = |i: i64| day_str(DAY0 + i);
    // Sold at 100 on day 0, whose own close of 70 is no fall; the days after it from day 1.
    let of = |closes: &[f64]| {
        let b = days(closes);
        let sessions: Vec<i64> = b.iter().map(|b| b.day).collect();
        after(&b, &sessions, DAY0, 100.0, 1.0).fall
    };
    // Down 20%, then doubled: the fall is from the sale's price, back on day 4.
    assert_eq!(of(&[70.0, 90.0, 80.0, 95.0, 100.0, 200.0]), Some(Fall { worst: 20.0, from: on(0), to: on(2), back: Some(on(4)), under: 20.0, under_on: Some(on(2)) }));
    // 5% under the price at first; then from 200 to 120, still over it: 40%, not made up yet.
    assert_eq!(of(&[100.0, 95.0, 200.0, 150.0, 120.0, 190.0]), Some(Fall { worst: 40.0, from: on(2), to: on(4), back: None, under: 5.0, under_on: Some(on(1)) }));
    // Never under the price, but down a quarter from a high.
    assert_eq!(of(&[100.0, 120.0, 90.0 + 10.0, 160.0]), Some(Fall { worst: 16.67, from: on(1), to: on(2), back: Some(on(3)), under: 0.0, under_on: None }));
    // Never fell.
    assert_eq!(of(&[100.0, 101.0, 101.0, 130.0]), Some(Fall { worst: 0.0, from: on(0), to: on(0), back: None, under: 0.0, under_on: None }));
    // Sold the day before the latest close; and on it.
    assert_eq!(of(&[100.0, 97.0]), Some(Fall { worst: 3.0, from: on(0), to: on(1), back: None, under: 3.0, under_on: Some(on(1)) }));
    assert_eq!(of(&[100.0]), None);
    // Sold at 500, split 1 for 5 since: 80 on the chart is 400 of the shares sold.
    let b = days(&[100.0, 90.0, 80.0, 150.0]);
    let sessions: Vec<i64> = b.iter().map(|b| b.day).collect();
    assert_eq!(after(&b, &sessions, DAY0, 500.0, 0.2).fall.map(|f| (f.worst, f.under, f.back)), Some((20.0, 20.0, Some(on(3)))));
    // Long without a close: not said.
    let sessions: Vec<i64> = (0..60).map(|i| DAY0 + i).collect();
    assert_eq!(after(&b, &sessions, DAY0, 100.0, 1.0).fall, None);
}
