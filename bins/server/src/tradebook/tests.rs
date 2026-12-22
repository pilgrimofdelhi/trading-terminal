//! The tradebook kept: what an import adds, what it knows again, and a file that breaks. Invented trades only.

use super::*;

fn temp_dir(name: &str) -> PathBuf {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let d = std::env::temp_dir().join(format!("stonky-tb-{name}-{}-{}-{}", std::process::id(), tradoor_store::now_ms(), N.fetch_add(1, std::sync::atomic::Ordering::SeqCst)));
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A buy of 10 at 100 on NSE at 10:00:00, trade `id` of `order`.
fn t(symbol: &str, date: &str, id: &str, order: &str) -> Trade {
    Trade { symbol: symbol.into(), isin: "INE000A01011".into(), date: date.into(), time: format!("{date}T10:00:00"), exchange: "NSE".into(), buy: true, qty: 10.0, price: 100.0, id: id.into(), order: order.into(), was: Vec::new() }
}

fn merged(read: usize, added: usize, already: usize, changed: usize) -> Merged {
    Merged { read, added, already, changed, rejected: 0 }
}

#[test]
fn the_same_file_twice_a_file_that_grew_and_two_that_overlap() {
    let year = |from: u32, to: u32| (from..=to).map(|k| t("AAA", &format!("2026-{:02}-{:02}", 4 + k / 28, 1 + k % 28), &format!("T{k}"), &format!("O{}", k / 3))).collect::<Vec<_>>();
    let mut b = Book::default();
    assert_eq!(b.merge(year(1, 50)), merged(50, 50, 0, 0));
    let kept = b.clone();
    assert_eq!(b.merge(year(1, 50)), merged(50, 0, 50, 0));
    assert_eq!(b, kept, "nothing moved");
    assert_eq!(b.merge(year(1, 80)), merged(80, 30, 50, 0), "the current year's file, longer");
    assert_eq!(b.merge(year(60, 100)), merged(41, 20, 21, 0), "two files over the same weeks");
    assert_eq!(b.merge(year(1, 10)), merged(10, 0, 10, 0), "a shorter file takes nothing away");
    assert_eq!(b.trades.len(), 100);
    // An older year after the current one.
    assert_eq!(b.merge(vec![t("AAA", "2024-05-02", "T1", "O1")]), merged(1, 1, 0, 0), "the same ids on another day");
    assert_eq!(b.trades[0].date, "2024-05-02", "oldest first");
    let s = b.summary();
    assert_eq!((s["first"].as_str(), s["years"][0]["fy"].as_str(), s["years"][1]["fy"].as_str(), s["years"][1]["trades"].as_u64()), (Some("2024-05-02"), Some("FY2026-27"), Some("FY2024-25"), Some(1)));
}

#[test]
fn rows_kept_before_order_ids_were_are_the_same_trades_with_them() {
    let day = "2026-05-04";
    let mut b = Book::default();
    let old: Vec<Trade> = ["1", "2", "3"].map(|id| t("AAA", day, id, "")).to_vec();
    b.merge(old.clone());
    let new: Vec<Trade> = ["1", "2", "3", "4"].map(|id| t("AAA", day, id, "O9")).to_vec();
    assert_eq!(b.merge(new), merged(4, 1, 3, 0));
    assert!(b.trades.iter().all(|t| t.order == "O9"), "the order ids filled in");
    assert_eq!(b.merge(old), merged(3, 0, 3, 0), "and the old rows again, after");
    assert!(b.trades.iter().all(|t| t.order == "O9"), "kept");
    // The same trade id on another stock (its own numbering), side or exchange is another trade.
    let other = Trade { isin: "INE111B01011".into(), qty: 7.0, ..t("BBB", day, "1", "") };
    assert_eq!(b.merge(vec![other, Trade { buy: false, ..t("AAA", day, "1", "O9") }, Trade { exchange: "BSE".into(), ..t("AAA", day, "1", "O9") }]), merged(3, 3, 0, 0));
}

#[test]
fn fills_alike_in_all_but_their_id_are_each_kept() {
    let mut b = Book::default();
    let two = vec![t("AAA", "2026-05-04", "1", "O1"), t("AAA", "2026-05-04", "2", "O1")];
    assert_eq!(b.merge(two.clone()), merged(2, 2, 0, 0));
    assert_eq!(b.merge(two), merged(2, 0, 2, 0));
    // A file with no ids: two rows alike in it are two fills, and read again still two.
    let mut c = Book::default();
    let bare = vec![t("AAA", "2026-05-04", "", ""), t("AAA", "2026-05-04", "", "")];
    assert_eq!(c.merge(bare.clone()), merged(2, 2, 0, 0));
    assert_eq!(c.merge(bare.clone()), merged(2, 0, 2, 0));
    assert_eq!(c.merge([bare.clone(), vec![bare[0].clone()]].concat()), merged(3, 1, 2, 0));
    // Exported again with ids: the same ones, which take them.
    assert_eq!(c.merge(vec![t("AAA", "2026-05-04", "1", "O1"), t("AAA", "2026-05-04", "2", "O1")]), merged(2, 0, 2, 0));
    assert_eq!(c.trades.iter().filter(|t| t.order == "O1").count(), 2);
    assert_eq!(b.merge(bare), merged(2, 0, 2, 0), "and rows without ids know the ones with");
}

#[test]
fn a_renamed_stock_or_a_new_isin_is_not_a_second_trade() {
    let mut b = Book::default();
    b.merge(vec![t("OLDNAME", "2026-05-04", "1", "O1"), t("OLDNAME", "2026-05-04", "2", "")]);
    let now = |id: &str| Trade { isin: "INE000A01029".into(), ..t("NEWNAME", "2026-05-04", id, "O1") };
    assert_eq!(b.merge(vec![now("1"), now("2")]), merged(2, 0, 2, 0));
    assert!(b.trades.iter().all(|t| t.symbol == "NEWNAME" && t.isin == "INE000A01029"));
}

#[test]
fn a_corrected_trade_takes_the_newest_file_s_figures_and_keeps_the_old() {
    let mut b = Book::default();
    b.merge(vec![t("AAA", "2026-05-04", "1", "O1")]);
    assert_eq!(b.merge(vec![Trade { price: 100.5, ..t("AAA", "2026-05-04", "1", "O1") }]), merged(1, 0, 0, 1));
    assert_eq!((b.trades.len(), b.trades[0].price, b.trades[0].was.clone()), (1, 100.5, vec![(10.0, 100.0)]));
    assert_eq!(b.merge(vec![Trade { price: 100.5, ..t("AAA", "2026-05-04", "1", "O1") }]), merged(1, 0, 1, 0));
}

#[test]
fn the_same_trade_under_a_rounded_order_id_is_not_doubled() {
    let day = "2026-05-04";
    let mut b = Book::default();
    let good: Vec<Trade> = ["1", "2", "3"].map(|id| t("AAA", day, id, "1300000012345678")).to_vec();
    b.merge(good.clone());
    let other = |order: &str| good.iter().map(|x| Trade { order: order.into(), ..x.clone() }).collect::<Vec<_>>();
    assert_eq!(b.merge(other("1300000012345600")), merged(3, 0, 3, 0));
    assert!(b.trades.iter().all(|t| t.order == "1300000012345678"), "the good order id stays");
    // As a spreadsheet writes them, ids and all: read as rows without ids, and still nobody new.
    let excel: Vec<Trade> = (0..3).map(|_| serde_json::from_value(json!(["AAA", "INE000A01011", day, format!("{day}T10:00:00"), "NSE", true, 10, 100, "5.01E+08", "1.3E+15"])).unwrap()).collect();
    assert!(excel.iter().all(|t| t.id.is_empty() && t.order.is_empty()));
    assert_eq!(b.merge(excel.clone()), merged(3, 0, 3, 0));
    assert!(b.trades.iter().all(|t| !t.id.is_empty() && t.order == "1300000012345678"));
    // The other way about: the good file completes them.
    let mut c = Book::default();
    c.merge(excel);
    assert_eq!(c.merge(good), merged(3, 0, 3, 0));
    assert!(c.trades.iter().all(|t| t.order == "1300000012345678"));
    // Another order, and other figures: another trade.
    assert_eq!(b.merge(vec![Trade { qty: 4.0, ..t("AAA", day, "1", "77") }]), merged(1, 1, 0, 0));
}

#[test]
fn two_rows_of_a_file_under_the_same_ids_are_two_trades() {
    let day = "2026-05-04";
    let row = |qty: f64, sec: &str| Trade { qty, time: format!("{day}T10:00:{sec}"), ..t("AAA", day, "1", "O1") };
    let file = vec![row(10.0, "00"), row(4.0, "00"), row(4.0, "07")];
    let mut b = Book::default();
    assert_eq!(b.merge(file.clone()), merged(3, 3, 0, 0));
    let kept = b.clone();
    assert_eq!(b.merge(file.clone()), merged(3, 0, 3, 0));
    assert_eq!(b.merge(file.iter().rev().cloned().collect()), merged(3, 0, 3, 0));
    assert_eq!(b, kept);
    // One of them corrected, first in the file: it alone changes.
    assert_eq!(b.merge(vec![row(9.0, "00"), row(4.0, "00"), row(4.0, "07")]), merged(3, 0, 2, 1));
    let mut qty: Vec<f64> = b.trades.iter().map(|t| t.qty).collect();
    qty.sort_by(f64::total_cmp);
    assert_eq!(qty, [4.0, 4.0, 9.0]);
    // Two rows the same in everything are one, as ever.
    assert_eq!(Book::default().merge(vec![row(1.0, "00"), row(1.0, "00")]), merged(2, 1, 1, 0));
    // The same ids on another stock with other figures: another trade.
    let other = Trade { isin: "INE111B01011".into(), symbol: "BBB".into(), ..row(55.0, "00") };
    assert_eq!(b.merge(vec![other]), merged(1, 1, 0, 0));
}

#[test]
fn rows_are_read_strictly() {
    let ok = |v: Value| serde_json::from_value::<Trade>(v).ok();
    let a = ok(json!([" aaa ", "ine000a01011", "2026-05-04", "2026-05-04 09:15:00", "nse", true, 10, 100, "1"])).unwrap();
    assert_eq!((a.symbol.as_str(), a.isin.as_str(), a.time.as_str(), a.exchange.as_str(), a.order.as_str()), ("AAA", "INE000A01011", "2026-05-04T09:15:00", "NSE", ""));
    let time = |s: &str| ok(json!(["A", "", "2026-05-04", s, "NSE", true, 10, 100, "1"])).unwrap().time;
    assert_eq!([time("2026-05-05T09:15:00"), time("09:15"), time("2026-05-04T25:15:00"), time("2026-05-04")], ["", "", "", ""].map(String::from), "a time not to be trusted is none");
    for bad in [json!(["", "", "2026-05-04", "", "NSE", true, 10, 100, "1"]), json!(["A", "", "04-05-2026", "", "NSE", true, 10, 100, "1"]), json!(["A", "", "2026-02-31", "", "NSE", true, 10, 100, "1"]), json!(["A", "", "2026-05-04", "", "NSE", true, 0, 100, "1"]), json!(["A", "", "2026-05-04", "", "NSE", true, 5, -1, "1"]), json!(["A\n", "", "2026-05-04", "", "NSE", "buy", 5, 1, "1"]), json!({}), json!(null)] {
        assert!(ok(bad.clone()).is_none(), "{bad}");
    }
}

#[test]
fn it_is_kept_across_restarts_private_and_with_the_one_before() {
    let d = temp_dir("keep");
    let b = Tradebook::new(&d);
    assert_eq!(b.all().unwrap().0.trades.len(), 0);
    b.add(vec![t("AAA", "2026-05-04", "1", "O1")]).unwrap();
    b.add(vec![t("AAA", "2026-05-04", "2", "O1")]).unwrap();
    let again = Tradebook::new(&d);
    assert_eq!(again.all().unwrap().0.trades.len(), 2);
    let j = d.join("journal");
    let backup: Kept = serde_json::from_slice(&std::fs::read(j.join(BACKUP)).unwrap()).unwrap();
    assert_eq!(backup.trades.len(), 1, "the file before the last change");
    // Nothing new: neither file touched, so the backup is still of use.
    let sig = b.sig();
    b.add(vec![t("AAA", "2026-05-04", "2", "O1")]).unwrap();
    assert_eq!(b.sig(), sig);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(j.join(FILE)).unwrap().permissions().mode() & 0o777, 0o600);
    }
    // A backup restored under a running server is read, not written over.
    std::fs::copy(j.join(BACKUP), j.join(FILE)).unwrap();
    assert_eq!(b.all().unwrap().0.trades.len(), 1);
    b.forget().unwrap();
    assert_eq!((b.all().unwrap().0.trades.len(), std::fs::read_dir(&j).unwrap().count()), (0, 0), "nothing left of it");
    assert_eq!(b.all().unwrap().1, None);
}

#[test]
fn a_file_that_cannot_be_read_is_set_aside_and_said() {
    let d = temp_dir("bad");
    let j = d.join("journal");
    let b = Tradebook::new(&d);
    b.add(vec![t("AAA", "2026-05-04", "1", "O1")]).unwrap();
    b.add(vec![t("AAA", "2026-05-04", "2", "O1")]).unwrap();
    std::fs::write(j.join(FILE), b"{\"version\":1,\"trades\":[[\"AAA\",").unwrap();
    let (book, trouble) = b.all().unwrap();
    assert_eq!(book.trades.len(), 1, "the backup's");
    assert!(trouble.unwrap().contains("set aside"));
    let aside = || std::fs::read_dir(&j).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with(ASIDE)).map(|e| std::fs::read(e.path()).unwrap().len()).collect::<Vec<_>>();
    assert_eq!(aside(), [30], "all of it kept");
    assert!(Tradebook::new(&d).all().unwrap().1.is_some(), "still said after a restart");
    // An import of nothing is no repair; one of trades is, on the backup's.
    b.add(Vec::new()).unwrap();
    std::fs::remove_file(j.join(FILE)).ok();
    std::fs::remove_file(j.join(BACKUP)).unwrap();
    let c = Tradebook::new(&d);
    assert!(c.all().unwrap().1.unwrap().contains("no older copy"), "not passed off as empty");
    assert_eq!(c.add(Vec::new()).unwrap().1.trades.len(), 0);
    assert!(c.all().unwrap().1.is_some());
    c.add(vec![t("AAA", "2026-05-04", "2", "O1")]).unwrap();
    assert_eq!((c.all().unwrap().1, aside().len()), (None, 1));
}

#[test]
fn a_stop_halfway_leaves_the_trades_before() {
    let d = temp_dir("crash");
    let j = d.join("journal");
    let b = Tradebook::new(&d);
    b.add(vec![t("AAA", "2026-05-04", "1", "O1")]).unwrap();
    // Stopped after the new file was written under its other name, before the rename; the backup already in.
    std::fs::copy(j.join(FILE), j.join(BACKUP)).unwrap();
    std::fs::write(j.join("tradebook.json.tmp-1-1"), b"[half").unwrap();
    let c = Tradebook::new(&d);
    let (book, trouble) = c.all().unwrap();
    assert_eq!((book.trades.len(), trouble), (1, None));
    assert_eq!(c.add(vec![t("AAA", "2026-05-04", "2", "O1")]).unwrap().1.trades.len(), 2);
    // The main file gone altogether: the backup, and said.
    std::fs::remove_file(j.join(FILE)).unwrap();
    let (book, trouble) = c.all().unwrap();
    assert_eq!(book.trades.len(), 1);
    assert!(trouble.unwrap().contains("missing"));
}

#[test]
fn a_failed_write_says_so_and_adds_nothing() {
    let d = temp_dir("full");
    // A file where the folder should be: nothing can be written.
    std::fs::write(d.join("journal"), b"").unwrap();
    let b = Tradebook::new(&d);
    assert!(b.add(vec![t("AAA", "2026-05-04", "1", "O1")]).is_err());
    std::fs::remove_file(d.join("journal")).unwrap();
    assert_eq!(b.all().unwrap().0.trades.len(), 0);
}

#[test]
fn two_imports_at_once_both_count() {
    let b = Tradebook::new(&temp_dir("race"));
    std::thread::scope(|s| {
        for k in 0..8 {
            let b = &b;
            s.spawn(move || b.add((0..20).map(|i| t("AAA", "2026-05-04", &format!("{}", k * 10 + i), "O1")).collect()).unwrap());
        }
    });
    assert_eq!(b.all().unwrap().0.trades.len(), 90, "each overlaps the next by ten");
}

/// `cargo test --release -p tradoor-server fifty_thousand -- --nocapture` for the figures.
#[test]
fn fifty_thousand_trades() {
    let many = |n: usize| (0..n).map(|k| Trade { qty: (k % 7 + 1) as f64, ..t(&format!("S{}", k % 300), &format!("20{:02}-{:02}-{:02}", 20 + k % 6, 1 + k % 12, 1 + k % 28), &format!("{k}"), &format!("O{}", k / 3)) }).collect::<Vec<_>>();
    let d = temp_dir("many");
    let b = Tradebook::new(&d);
    let time = |what: &str, f: &mut dyn FnMut() -> usize| {
        let at = std::time::Instant::now();
        let n = f();
        println!("{what}: {n} trades, {} ms", at.elapsed().as_millis());
        n
    };
    assert_eq!(time("first import", &mut || b.add(many(50_000)).unwrap().1.trades.len()), 50_000);
    assert_eq!(time("the same again and 100 more", &mut || b.add(many(50_100)).unwrap().0.added), 100);
    let c = Tradebook::new(&d);
    assert_eq!(time("read after a restart", &mut || c.all().unwrap().0.trades.len()), 50_100);
    println!("file: {} kB", std::fs::metadata(d.join("journal").join(FILE)).unwrap().len() / 1024);
    std::fs::remove_dir_all(d).unwrap();
}

#[tokio::test]
async fn the_api_is_the_owner_s_alone_and_adds_and_forgets() {
    use crate::brokers::Caller;
    let d = temp_dir("http");
    let auth: Auth = Arc::new(|h: HeaderMap| -> tradoor_brokers::BoxFuture<'static, (Caller, Option<String>)> {
        let who = h.get("x-who").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
        Box::pin(async move {
            match who.as_str() {
                "owner" => (Caller::Owner, Some("owner-account-0000".to_string())),
                "unsure" => (Caller::Unknown, Some("owner-account-0000".to_string())),
                "other" => (Caller::Account, Some("other-account-0000".to_string())),
                _ => (Caller::Anonymous, None),
            }
        })
    });
    let app: Router = Router::new().nest("/api", router(TradebookApi { book: Tradebook::new(&d), auth }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = listener.local_addr().unwrap();
    let url = format!("http://{at}/api/tradebook");
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let http = reqwest::Client::new();
    let body = json!({ "trades": [["AAA", "INE000A01011", "2026-05-04", "2026-05-04T09:15:00", "NSE", true, 10, 100.5, "1", "O1"], ["AAA", "", "2025-03-31", "", "NSE", false, 4, 90, "2", "O2"], ["", "", "x", "", "", true, 0, 0, ""]] }).to_string();
    for (who, status) in [("", 401), ("other", 403), ("unsure", 503)] {
        assert_eq!(http.get(&url).header("x-who", who).send().await.unwrap().status().as_u16(), status);
        assert_eq!(http.post(&url).header("x-who", who).body(body.clone()).send().await.unwrap().status().as_u16(), status);
        assert_eq!(http.delete(&url).header("x-who", who).send().await.unwrap().status().as_u16(), status);
    }
    assert!(!d.join("journal").exists(), "nothing written for anyone else");
    // Refused on the headers alone: the body promised is never sent, nor waited for.
    {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut s = tokio::net::TcpStream::connect(at).await.unwrap();
        s.write_all(b"POST /api/tradebook HTTP/1.1\r\nhost: x\r\nx-who: other\r\ncontent-length: 20000000\r\n\r\n").await.unwrap();
        let mut got = [0u8; 12];
        tokio::time::timeout(std::time::Duration::from_secs(5), s.read_exact(&mut got)).await.expect("answered without the body").unwrap();
        assert_eq!(&got, b"HTTP/1.1 403");
    }
    let big = http.post(&url).header("x-who", "owner").body(vec![b' '; MAX_BODY + 1]).send().await;
    assert!(big.is_err() || big.unwrap().status().as_u16() == 413);
    let send = |b: String| http.post(&url).header("x-who", "owner").body(b).send();
    let res = send(body.clone()).await.unwrap();
    assert_eq!(res.headers()["cache-control"], "private, no-store");
    let v: Value = res.text().await.unwrap().parse().unwrap();
    assert_eq!((v["read"].clone(), v["added"].clone(), v["rejected"].clone(), v["total"].clone(), v["first"].clone(), v["last"].clone()), (json!(3), json!(2), json!(1), json!(2), json!("2025-03-31"), json!("2026-05-04")));
    assert_eq!(v["years"], json!([{ "fy": "FY2026-27", "trades": 1 }, { "fy": "FY2024-25", "trades": 1 }]));
    let v: Value = send(body).await.unwrap().text().await.unwrap().parse().unwrap();
    assert_eq!((v["added"].clone(), v["already"].clone()), (json!(0), json!(2)));
    let bad = send("[\"AAA secret\"".into()).await.unwrap();
    assert_eq!(bad.status().as_u16(), 400);
    assert!(!bad.text().await.unwrap().contains("secret"));
    let res = http.get(&url).header("x-who", "owner").send().await.unwrap();
    assert_eq!(res.headers()["cache-control"], "private, no-store");
    let v: Value = res.text().await.unwrap().parse().unwrap();
    assert_eq!(v["trades"][1], json!(["AAA", "INE000A01011", "2026-05-04", "2026-05-04T09:15:00", "NSE", true, 10.0, 100.5, "1", "O1"]));
    assert_eq!(v["trouble"], Value::Null);
    let v: Value = http.delete(&url).header("x-who", "owner").send().await.unwrap().text().await.unwrap().parse().unwrap();
    assert_eq!(v["total"], json!(0));
}
