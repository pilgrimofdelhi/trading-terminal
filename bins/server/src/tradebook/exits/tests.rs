//! Positions read off a tradebook, against the page's own way, and the two answers. Invented trades only.

use std::collections::HashMap;
use std::sync::atomic::AtomicU64;

use super::super::context::Found as Stock;
use super::*;

const DAY0: i64 = 20_000;

fn t(symbol: &str, isin: &str, day: i64, buy: bool, qty: f64, price: f64) -> Trade {
    Trade { symbol: symbol.into(), isin: isin.into(), date: day_str(DAY0 + day), time: String::new(), exchange: "NSE".into(), buy, qty, price, id: format!("{symbol}{day}{buy}{qty}"), order: String::new(), was: Vec::new() }
}

fn bars(closes: impl IntoIterator<Item = f64>) -> Vec<Bar> {
    closes.into_iter().enumerate().map(|(i, c)| Bar { day: DAY0 - 100 + i as i64, open: c, high: c * 1.01, low: c * 0.99, close: c, volume: 1e7 }).collect()
}

#[derive(Default)]
struct Made {
    stocks: HashMap<&'static str, (Vec<Bar>, Vec<Event>)>,
    generation: AtomicU64,
    asked: AtomicU64,
}

impl Prices for Made {
    fn find(&self, names: &[(String, String)]) -> Option<Stock> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        names.iter().find_map(|(s, _)| self.stocks.get(s.as_str()).map(|(_, events)| Stock { symbol: format!("{s}_NS"), sector: None, events: events.clone() }))
    }
    fn bars(&self, symbol: &str) -> Vec<Bar> {
        self.stocks.get(symbol.trim_end_matches("_NS")).map(|s| s.0.clone()).unwrap_or_default()
    }
    fn nifty(&self) -> HashMap<i64, f64> {
        self.index().into_iter().map(|b| (b.day, b.close)).collect()
    }
    fn index(&self) -> Vec<Bar> {
        bars([1000.0; 300])
    }
    fn universe(&self) -> Vec<String> {
        let mut all: Vec<String> = self.stocks.keys().map(|s| format!("{s}_NS")).collect();
        all.sort();
        all
    }
    fn regime(&self) -> BTreeMap<i64, u8> {
        BTreeMap::new()
    }
    fn charges(&self) -> ChargesModel {
        ChargesModel::default()
    }
    fn generation(&self) -> u64 {
        self.generation.load(Ordering::SeqCst)
    }
}

fn made(list: &[(&'static str, Vec<Bar>, Vec<Event>)]) -> Made {
    Made { stocks: list.iter().map(|(s, b, e)| (*s, (b.clone(), e.clone()))).collect(), ..Made::default() }
}

const AAA: &str = "INE111A01017";

#[test]
fn positions_as_the_page_has_them() {
    // On the chart 100 all along, but bought at 500 and 1,000 before a 1-for-5 split and a 1:1 bonus.
    let split = Event { day: DAY0 + 20, factor: 0.2, kind: Kind::Split };
    let bonus = Event { day: DAY0 + 40, factor: 0.5, kind: Kind::Bonus };
    let m = made(&[("AAA", bars([100.0; 300]), vec![split, bonus])]);
    let book = Book {
        trades: vec![
            // Ten at 1,000, two more bought and sold on day 5 (intraday beside them), five more on day 10.
            t("AAA", AAA, 0, true, 10.0, 1000.0),
            t("AAA", AAA, 5, true, 2.0, 1010.0),
            t("AAA", AAA, 5, false, 2.0, 1020.0),
            t("AAA", AAA, 10, true, 5.0, 1000.0),
            // After the split 75 are held, under a new ISIN; 30 sold, then after the bonus, of 90, all 90 and 10 never bought here.
            t("AAA", "INE111A01025", 30, false, 30.0, 220.0),
            t("AAA", "INE111A01025", 50, false, 100.0, 90.0),
            // A second position, still held.
            t("AAA", "INE111A01025", 60, true, 7.0, 101.0),
        ],
    };
    let f = positions_of(&book, &m);
    assert_eq!((f.positions.len(), f.left.clone(), f.stale), (2, Left::default(), 0));
    let p = &f.positions[0];
    assert_eq!((p.price, p.lots.len(), p.left), (1000.0, 2, 0.0));
    assert!(p.lots.iter().all(|l| (l.price - 100.0).abs() < 1e-9));
    assert_eq!([p.lots[0].paid, p.lots[1].paid], [10_000.0, 5_000.0]);
    // 30 after the split are 60 of today's 150; the 90 are the rest.
    let of = |i: usize| (p.sales[i].day - DAY0, (p.sales[i].price * 100.0).round() / 100.0, (p.sales[i].share * 1000.0).round() / 1000.0, p.sales[i].got);
    assert_eq!([of(0), of(1)], [(30, 110.0, 0.4, 6_600.0), (50, 90.0, 0.6, 8_100.0)]);
    assert!(p.lots[0].charges > 0.0 && p.sales[1].charges > 0.0);
    let q = &f.positions[1];
    assert_eq!((q.lots.len(), q.sales.len(), q.left, q.price), (1, 0, 1.0, 101.0));
}

#[test]
fn what_is_left_out_is_counted_by_why() {
    let flat = || bars([100.0; 300]);
    let mut crash = vec![100.0; 150];
    crash.extend([50.0; 150]);
    let m = made(&[
        ("PARTED", flat(), vec![Event { day: DAY0 + 10, factor: 0.6, kind: Kind::Other }]),
        ("RIGHTS", flat(), vec![Event { day: DAY0 + 10, factor: 0.98, kind: Kind::Other }]),
        ("CRASH", bars(crash), vec![]),
        ("OFF", flat(), vec![]),
        ("GONE", bars([100.0; 120]), vec![]),
        ("LATE", bars([100.0; 90]), vec![]),
    ]);
    let buy = |s: &str, isin: &str, price: f64| t(s, isin, 5, true, 10.0, price);
    let book = Book {
        trades: vec![
            buy("PARTED", "INE001A01011", 100.0),
            buy("RIGHTS", "INE002A01011", 100.0),
            buy("CRASH", "INE003A01011", 100.0),
            buy("OFF", "INE004A01011", 300.0),
            buy("GONE", "INE005A01011", 100.0),
            buy("LATE", "INE006A01011", 100.0),
            buy("NOTHERE", "INE007A01011", 100.0),
            buy("LIQUIDBEES", "INF732E01037", 1000.0),
            buy("726GS2033", "IN0020220060", 100.0),
            // Sold, never bought.
            t("OFF2", "INE008A01011", 5, false, 1.0, 5.0),
        ],
    };
    let f = positions_of(&book, &m);
    assert_eq!(f.left, Left { parked: 2, action: 1, jump: 1, none: 2, scale: 1 });
    // A small rights issue is no matter, and a stock that stopped trading stays, told.
    assert_eq!((f.positions.iter().map(|p| p.symbol.as_str()).collect::<Vec<_>>(), f.stale), (vec!["RIGHTS", "GONE"], 1));
    assert!(parked("INF1", "GILT5Y") && !parked("INE1", "BONDADA") && !parked("X", "12GSX"));
}

#[test]
fn the_answers_whole() {
    // Bought at 100; down 1 a day from day 5 on, to 60: the 10% stop sells at the open after day 15's 90 close.
    let fall = bars((0..300).map(|i| if i < 105 { 100.0 } else { (100.0 - (i - 104) as f64).max(60.0) }));
    let m = made(&[("AAA", fall, vec![])]);
    let book = Book { trades: vec![t("AAA", AAA, 0, true, 10.0, 100.0)] };
    let v = replay(&book, &m);
    assert_eq!((v["open"].as_u64(), v["positions"][0]["entry"].as_str(), v["positions"][0]["price"].as_f64()), (Some(1), Some(day_str(DAY0).as_str()), Some(100.0)));
    assert_eq!(v["rules"].as_array().unwrap().len(), RULES.len());
    let of = |k: &str, rule: usize| v[k]["outcomes"][0][rule].clone();
    assert!((of("gross", 0)["pct"].as_f64().unwrap() + 40.0).abs() < 1e-9 && (of("gross", 1)["rs"].as_f64().unwrap() + 400.0).abs() < 1e-6);
    let stop = of("gross", 3);
    // The bar after opens at its own close, 89.
    assert_eq!((stop["why"].as_str(), stop["sold"].as_str()), (Some("stop"), Some(day_str(DAY0 + 15).as_str())));
    assert!((stop["pct"].as_f64().unwrap() - (89.0 * 0.999 - 100.0)).abs() < 1e-9);
    // Charges only take away: a round trip's 0.2-odd percent and the depository's ₹15.34.
    let less = stop["pct"].as_f64().unwrap() - of("net", 3)["pct"].as_f64().unwrap();
    assert!(less > 1.6 && less < 1.9, "{less}");
    assert_eq!(v["net"]["rules"][2]["verdict"], "few");
    // The same buy built up five ways: 200 sessions on, old enough for six months and not for twelve.
    let build = &v["build"]["readings"];
    let of = |r: usize, k: &str| build[r][k].as_u64();
    assert_eq!([of(0, "n"), of(1, "n"), of(1, "young"), of(2, "young")], [Some(0), Some(1), Some(0), Some(1)]);
    let once = &build[1]["plans"][0];
    assert_eq!((once["id"].as_str(), build[1]["plans"][1]["verdict"].as_str()), (Some("once"), Some("few")));
    // 40% down on all of it, and the charges of one buy.
    let ret = once["ret"].as_f64().unwrap();
    assert!((-40.2..-40.1).contains(&ret), "{ret}");
    // Fewer rupees lost by the plan that skips days under its average.
    assert!(build[1]["plans"][4]["ret"].as_f64().unwrap() > ret);
    let s = weekly(&m);
    assert_eq!((s.stocks, s.short, s.verdict), (1, true, "few"));
    let s = trends(&m);
    assert_eq!((s.stocks, s.starts, s.readings[0].verdict), (1, 0, "few"));
}

#[tokio::test]
async fn both_are_the_owner_s_alone_private_and_kept() {
    use crate::brokers::Caller;
    let d = std::env::temp_dir().join(format!("stonky-exits-{}-{}", std::process::id(), tradoor_store::now_ms()));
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
    book.add(vec![t("AAA", AAA, 0, true, 10.0, 100.0)]).unwrap();
    let m = Arc::new(made(&[("AAA", bars([100.0; 300]), vec![])]));
    let app: Router = Router::new().nest("/api", router(ExitsApi { book: book.clone(), prices: m.clone(), auth, kept: Default::default(), weekly: Default::default(), trends: Default::default() }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/api/tradebook/exits", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let http = reqwest::Client::new();
    let ask = |path: &str, who: &'static str| http.get(format!("{base}{path}")).header("x-who", who).send();
    let asked = || m.asked.load(Ordering::SeqCst);
    for path in ["", "/rsi", "/trends"] {
        assert_eq!(ask(path, "").await.unwrap().status().as_u16(), 401);
        assert_eq!(ask(path, "other").await.unwrap().status().as_u16(), 403);
        assert_eq!(asked(), 0, "nothing worked out for anyone else");
    }
    let res = ask("", "owner").await.unwrap();
    assert_eq!((res.status().as_u16(), res.headers()["cache-control"].to_str().unwrap()), (200, "private, no-store"));
    let first = res.text().await.unwrap();
    assert_eq!((ask("", "owner").await.unwrap().text().await.unwrap() == first, asked()), (true, 1), "the same answer, not worked out again");
    let week = ask("/rsi", "owner").await.unwrap().text().await.unwrap();
    assert!(week.contains("\"stocks\":1") && ask("/rsi", "owner").await.unwrap().text().await.unwrap() == week);
    let trend = ask("/trends", "owner").await.unwrap().text().await.unwrap();
    assert!(trend.contains("\"stocks\":1") && trend.contains("\"build\"") && ask("/trends", "owner").await.unwrap().text().await.unwrap() == trend);
    // A new trade: his own again. New days: again.
    book.add(vec![t("AAA", AAA, 9, false, 10.0, 110.0)]).unwrap();
    assert!(ask("", "owner").await.unwrap().text().await.unwrap().contains("\"open\":0"));
    m.generation.fetch_add(1, Ordering::SeqCst);
    ask("", "owner").await.unwrap();
    assert_eq!(asked(), 3);
    std::fs::remove_dir_all(d).unwrap();
}

/// How long the whole market takes from the store's own files (run by hand: `-- --ignored --nocapture`).
#[test]
#[ignore]
fn time_the_market_from_its_files() {
    use tradoor_core::Interval;
    use tradoor_store::{now_ms, DataDir};
    use tradoor_venues::{MarketRef, Venue};
    struct Files(DataDir, usize);
    impl Prices for Files {
        fn find(&self, _: &[(String, String)]) -> Option<Stock> {
            None
        }
        fn bars(&self, symbol: &str) -> Vec<Bar> {
            let m = MarketRef::new(Venue::Index, symbol).unwrap();
            let c = self.0.read_range(&m, Interval::D1, 0, i64::MAX / 4).unwrap().unwrap().to_candles();
            c.into_iter().map(|c| Bar { day: c.open_time.div_euclid(86_400_000), open: c.open, high: c.high, low: c.low, close: c.close, volume: c.volume }).collect()
        }
        fn nifty(&self) -> HashMap<i64, f64> {
            HashMap::new()
        }
        fn index(&self) -> Vec<Bar> {
            self.bars("S0_NS")
        }
        fn universe(&self) -> Vec<String> {
            (0..self.1).map(|i| format!("S{i}_NS")).collect()
        }
        fn regime(&self) -> BTreeMap<i64, u8> {
            BTreeMap::new()
        }
        fn charges(&self) -> ChargesModel {
            ChargesModel::default()
        }
        fn generation(&self) -> u64 {
            0
        }
    }
    let d = std::env::temp_dir().join(format!("stonky-exits-time-{}", now_ms()));
    let files = Files(DataDir::new(d.join("series")), 2300);
    let days: Vec<i64> = (17_532..).filter(|d: &i64| (d + 3).rem_euclid(7) < 5).take(2000).collect();
    let mut seed = 1u64;
    for i in 0..files.1 {
        let mut px = 200.0;
        let rows: Vec<(i64, [f64; 4], f64)> = days
            .iter()
            .map(|day| {
                seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                let open = px;
                px = ((px * (1.002 + ((seed >> 33) as f64 / (1u64 << 31) as f64 - 0.5) * 0.05)).max(5.0) * 20.0).round() / 20.0;
                (day * 86_400_000, [open, open.max(px) + 1.0, open.min(px) - 1.0, px], 1e6)
            })
            .collect();
        files.0.merge_write(&MarketRef::new(Venue::Index, &format!("S{i}_NS")).unwrap(), Interval::D1, &crate::bhavcopy::ticks_of(&rows).unwrap(), now_ms()).unwrap();
    }
    let started = std::time::Instant::now();
    let s = weekly(&files);
    println!("2,300 stocks x 2,000 days from their files: {:?}; {} second times", started.elapsed(), s.groups["second"][0].n);
    let started = std::time::Instant::now();
    let s = trends(&files);
    println!("uptrends of the same: {:?}; {} starts", started.elapsed(), s.starts);
    std::fs::remove_dir_all(d).unwrap();
}
