//! Series this server works out itself, under the `index` venue: the crypto
//! market's capitalisation and its parts, under the names traders know them
//! by (TOTAL, TOTAL2, BTC.D…), and the VIX.
//!
//! CoinGecko's free `/global` gives what every coin it follows is worth
//! together and the share each of the ten largest holds, but moves only about
//! every ten minutes, and in steps of a percent or two as it recounts the
//! coins it follows. Its `/coins/markets` moves every minute: the 250 largest
//! coins' worth, each part scaled by the median of what CoinGecko's figures
//! were to it over the last day (`Scale`), so a recount moves no bar. Kept a row a minute
//! (`market_cap`), it is drawn as candles of any length, from when the
//! recording began, CoinGecko keeping its own history for paying subscribers;
//! the year before it is read once from CoinMarketCap's and DefiLlama's free
//! daily figures (`read_cap_history`).
//! The stablecoins' worth, for TOTALES, is read every ten minutes. The VIX is
//! Cboe's: its daily bars since 1990 from the CSV it publishes, read every
//! hour, and its delayed quote every minute — the day's own bar until the
//! history carries it (`index_bar`), and each new value as a point
//! (`index_tick`), from which its bars shorter than a day are drawn. IHSG is
//! kept apart, in files (`ihsg`).
//!
//! Made to answer fast however long the recording grows: the caps are rolled
//! up by the hour each minute (`index_hour`), so an hour's bars and longer
//! read those rather than every minute; and the bars a request asks for are
//! kept in memory until the next read moves anything, so the many watchlists
//! polling the same latest bars cost the database one query a minute, not one
//! each — and `latest` answers a whole watchlist's indices in one request.

use tradoor_limits::Limited;
use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{anyhow, bail};
use axum::body::Bytes;
use axum::extract::{Query, State};
use axum::http::{header, HeaderMap};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::Value;
use tokio::sync::Mutex;
use tradoor_core::time::{iso_date, parse_iso};
use tradoor_core::Interval;
use tradoor_store::now_ms;
use tradoor_venues::{Product, Venue};

use crate::api::{ApiError, ApiResult, AppState};
use crate::dns::Doh;
use crate::bhavcopy::Bhavcopy;
use crate::ihsg::{self, Ihsg};
use crate::live_market::{What, or_eod};

const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;
/// The epoch began on a Thursday; weeks here begin on Monday, as the exchanges' do.
const MONDAY: i64 = 4 * DAY;

const GLOBAL: &str = "https://api.coingecko.com/api/v3/global";
const COINS: &str = "https://api.coingecko.com/api/v3/coins/markets?vs_currency=usd&order=market_cap_desc&per_page=250&page=1";
const STABLECOINS: &str = "https://api.coingecko.com/api/v3/coins/markets?vs_currency=usd&category=stablecoins&per_page=250&page=1";
const VIX_HISTORY: &str = "https://cdn.cboe.com/api/global/us_indices/daily_prices/VIX_History.csv";
const VIX_QUOTE: &str = "https://cdn.cboe.com/api/global/delayed_quotes/quotes/_VIX.json";
/// The year before the recording, read once: CoinMarketCap's keyless daily
/// figures (twelve months back at most) and DefiLlama's stablecoins.
const CAP_HISTORY: &str = "https://pro-api.coinmarketcap.com/public-api/v1/global-metrics/quotes/historical?interval=daily&count=400&time_start=";
const STABLE_HISTORY: &str = "https://stablecoins.llama.fi/stablecoincharts/all";
const USDT_HISTORY: &str = "https://stablecoins.llama.fi/stablecoincharts/all?stablecoin=1";
/// Days back CoinMarketCap's keyless history is asked from, inside its year.
const HISTORY_DAYS: i64 = 362;

const READ_EVERY: Duration = Duration::from_secs(60);
/// Reads between two of the stablecoins' worth, and of the VIX's history.
const STABLE_EVERY: u32 = 10;
const HISTORY_EVERY: u32 = 60;
/// Bars one request returns at most.
const MAX_BARS: i64 = 2000;
/// Minutes of the coins' worth kept, to pair CoinGecko's next figures with the minute they are of.
const RECENT: usize = 30;
/// A pairing further from CoinGecko's time than this is no pairing.
const PAIRED_WITHIN: i64 = 5 * MINUTE;
/// A part moved more than this in a minute is a bad read, not the market.
const STEP_AT_MOST: f64 = 0.05;
/// Minutes in a row held back before a move that large is taken as real.
const HELD_AT_MOST: u32 = 5;
/// Answers kept in memory at most; past it they all go, to be asked again.
const CACHED: usize = 512;
/// Indices one `latest` request may name.
const LATEST_AT_MOST: usize = 24;

/// One series: its symbol, what it is, and where its numbers come from.
struct Series {
    symbol: &'static str,
    name: &'static str,
    /// What it is counted in, for the search's `base/quote`.
    quote: &'static str,
    decimals: u8,
    source: Source,
}

enum Source {
    /// Worked out from each `market_cap` row: an expression of its columns.
    Cap(&'static str),
    /// Daily bars kept in `index_bar`, and the value through the day in `index_tick`.
    Quoted,
    /// Daily bars kept in files (`ihsg`).
    Filed,
}

/// Capitalisations in billions of dollars, so a chart's scale reads `2,756.79`
/// rather than thirteen digits; shares in percent.
const SERIES: [Series; 12] = [
    Series { symbol: "TOTAL", name: "Crypto total market cap, $B", quote: "USD", decimals: 2, source: Source::Cap("total / 1e9") },
    Series { symbol: "TOTAL2", name: "Crypto market cap less Bitcoin, $B", quote: "USD", decimals: 2, source: Source::Cap("(total - btc) / 1e9") },
    Series { symbol: "TOTAL3", name: "Crypto market cap less Bitcoin and Ether, $B", quote: "USD", decimals: 2, source: Source::Cap("(total - btc - eth) / 1e9") },
    Series { symbol: "TOTALES", name: "Crypto market cap less stablecoins, $B", quote: "USD", decimals: 2, source: Source::Cap("(total - stable) / 1e9") },
    Series { symbol: "OTHERS", name: "Crypto market cap less the ten largest, $B", quote: "USD", decimals: 2, source: Source::Cap("(total - top10) / 1e9") },
    Series { symbol: "OTHERS_D", name: "Share outside the ten largest, %", quote: "%", decimals: 2, source: Source::Cap("(total - top10) / total * 100") },
    Series { symbol: "BTC_D", name: "Bitcoin dominance, %", quote: "%", decimals: 2, source: Source::Cap("btc / total * 100") },
    Series { symbol: "ETH_D", name: "Ether dominance, %", quote: "%", decimals: 2, source: Source::Cap("eth / total * 100") },
    Series { symbol: "USDT_D", name: "Tether dominance, %", quote: "%", decimals: 2, source: Source::Cap("usdt / total * 100") },
    Series { symbol: "VIX", name: "Cboe Volatility Index, delayed", quote: "", decimals: 2, source: Source::Quoted },
    Series { symbol: ihsg::SYMBOL, name: "IDX Composite, Indonesia, daily", quote: "IDR", decimals: 2, source: Source::Filed },
    Series { symbol: ihsg::SENSEX, name: "BSE Sensex, India, daily", quote: "INR", decimals: 2, source: Source::Filed },
];

fn series(symbol: &str) -> Option<&'static Series> {
    SERIES.iter().find(|s| s.symbol == symbol)
}

impl Series {
    /// A value at the series' own decimals: a chart reads its precision off the prices it is given.
    fn round(&self, v: f64) -> f64 {
        let scale = 10f64.powi(i32::from(self.decimals));
        (v * scale).round() / scale
    }
}

pub struct Indices {
    pool: deadpool_postgres::Pool,
    http: reqwest::Client,
    /// The stablecoins' worth as last read, carried into each row until the next.
    stable: Mutex<Option<f64>>,
    caps: Mutex<Caps>,
    /// Daily series read from Yahoo and kept in files: IHSG and the Sensex.
    filed: Vec<Ihsg>,
    /// NSE's and BSE's stocks, those the server reads.
    stocks: Vec<Arc<Bhavcopy>>,
    /// NSE's company announcements, read with its stocks.
    filings: Option<Arc<crate::filings::Filings>>,
    financials: Option<Arc<crate::financials::Financials>>,
    /// Moves with every write: an answer worked out before it is stale.
    generation: AtomicU64,
    /// Answers by request, each with the generation it was worked out in.
    answers: std::sync::Mutex<HashMap<String, (u64, Bytes)>>,
}

/// The last minutes' worth to pair CoinGecko's next figures with, what its
/// figures were to the coins' worth over the last day, and the last minute
/// written, to hold back one out of line with it.
#[derive(Default)]
struct Caps {
    recent: VecDeque<(i64, Coins)>,
    scale: Scale,
    last: Option<(i64, Cap)>,
    held: u32,
}

impl Indices {
    pub fn start(pool: deadpool_postgres::Pool, doh: &Arc<Doh>, data_dir: &Path, stocks: Vec<Arc<Bhavcopy>>, filings: Option<Arc<crate::filings::Filings>>, financials: Option<Arc<crate::financials::Financials>>) -> anyhow::Result<Arc<Self>> {
        let http = reqwest::Client::builder().dns_resolver(doh.resolver()).user_agent(concat!("Stonky/", env!("CARGO_PKG_VERSION"))).timeout(Duration::from_secs(30)).build()?;
        let indices = Arc::new(Self {
            pool,
            http,
            stable: Mutex::new(None),
            caps: Mutex::new(Caps::default()),
            filed: vec![Ihsg::open(data_dir)?, Ihsg::open_as(data_dir, ihsg::SENSEX)?],
            stocks,
            filings,
            financials,
            generation: AtomicU64::new(0),
            answers: std::sync::Mutex::new(HashMap::new()),
        });
        tokio::spawn(indices.clone().run());
        for i in 0..indices.filed.len() {
            tokio::spawn(indices.clone().run_filed(i));
        }
        Ok(indices)
    }

    async fn run(self: Arc<Self>) {
        // The hours recorded before the rollup was kept, or while the server was down.
        if let Err(e) = self.roll_up(None).await {
            tracing::warn!(error = %e, "rolling the market cap up by the hour");
        }
        for read in 0u32.. {
            if read % STABLE_EVERY == 0 {
                if let Err(e) = self.read_stablecoins().await {
                    tracing::warn!(error = %e, "reading the stablecoins' worth");
                }
            }
            if let Err(e) = self.read_market_cap().await {
                tracing::warn!(error = %e, "reading the market cap");
            }
            if read % HISTORY_EVERY == 0 {
                if let Err(e) = self.read_vix_history().await {
                    tracing::warn!(error = %e, "reading the VIX's history");
                }
                if let Err(e) = self.read_cap_history().await {
                    tracing::warn!(error = %e, "reading the market cap's year before the recording");
                }
            }
            if let Err(e) = self.read_vix_quote().await {
                tracing::warn!(error = %e, "reading the VIX");
            }
            self.generation.fetch_add(1, Ordering::Relaxed);
            tokio::time::sleep(READ_EVERY).await;
        }
    }

    /// Apart from the rest, so a slow answer of Yahoo's holds up no other
    /// series: after Jakarta's close, and again a quarter hour after a read
    /// that failed.
    async fn run_filed(self: Arc<Self>, i: usize) {
        let filed = &self.filed[i];
        loop {
            let mut wait = READ_EVERY;
            if filed.due(now_ms()) {
                match filed.refresh(&self.http).await {
                    Ok(()) => {
                        self.generation.fetch_add(1, Ordering::Relaxed);
                    }
                    Err(e) => {
                        tracing::warn!(error = format!("{e:#}"), series = filed.symbol(), "reading a daily series from Yahoo");
                        wait = 15 * READ_EVERY;
                    }
                }
            }
            tokio::time::sleep(wait).await;
        }
    }

    async fn text(&self, url: &str) -> anyhow::Result<String> {
        let resp = self.http.get(url).send_limited().await?;
        let status = resp.status();
        let body = resp.text().await?;
        if !status.is_success() {
            bail!("{status} from {url}");
        }
        Ok(body)
    }

    async fn read_stablecoins(&self) -> anyhow::Result<()> {
        let list: Value = serde_json::from_str(&self.text(STABLECOINS).await?)?;
        let worth: f64 = list.as_array().ok_or_else(|| anyhow!("no stablecoin list"))?.iter().filter_map(|c| c["market_cap"].as_f64()).sum();
        if worth > 0.0 {
            *self.stable.lock().await = Some(worth);
        }
        Ok(())
    }

    /// This minute's market cap: the coins' worth at the scale of CoinGecko's
    /// figures — or its figures as they are, until they have been paired with the coins.
    async fn read_market_cap(&self) -> anyhow::Result<()> {
        let (global, list) = tokio::join!(self.text(GLOBAL), self.text(COINS));
        let global = global.ok().and_then(|b| serde_json::from_str::<Value>(&b).ok()).and_then(|v| market_cap(&v["data"]));
        let coins = list.ok().and_then(|b| serde_json::from_str::<Value>(&b).ok()).and_then(|v| coins_of(&v));
        let minute = now_ms().div_euclid(MINUTE) * MINUTE;
        let (at, cap) = {
            let mut caps = self.caps.lock().await;
            if let Some(c) = coins {
                caps.recent.push_back((minute, c));
                while caps.recent.len() > RECENT {
                    caps.recent.pop_front();
                }
            }
            if let Some((at, cap)) = global {
                // New figures, paired with the coins' worth nearest their time.
                if let Some(&(m, then)) = caps.recent.iter().min_by_key(|(m, _)| (m - at).abs()) {
                    if (m - at).abs() <= PAIRED_WITHIN {
                        caps.scale.add(at, &cap, &then);
                    }
                }
            }
            let (at, cap) = match (caps.scale.median(), coins) {
                (Some(scale), Some(c)) => (minute, scale.of(&c)),
                // Its figures as they are would step from the scaled ones: no minute rather than a step.
                (Some(_), None) => bail!("CoinGecko's coins did not answer"),
                (None, _) => global.ok_or_else(|| anyhow!("neither of CoinGecko's answers came"))?,
            };
            match caps.last {
                Some((t, last)) if at - t <= 10 * MINUTE && caps.held < HELD_AT_MOST && out_of_line(&last, &cap) => {
                    caps.held += 1;
                    tracing::warn!(?last, ?cap, "a market cap minute out of line with the last: held back");
                    return Ok(());
                }
                _ => {
                    caps.held = 0;
                    caps.last = Some((at, cap));
                }
            }
            (at, cap)
        };
        let stable = *self.stable.lock().await;
        let client = self.pool.get().await?;
        client
            .execute(
                "INSERT INTO market_cap (at, total, btc, eth, usdt, top10, stable) VALUES ($1, $2, $3, $4, $5, $6, $7)
                 ON CONFLICT (at) DO UPDATE SET total = EXCLUDED.total, btc = EXCLUDED.btc, eth = EXCLUDED.eth, usdt = EXCLUDED.usdt, top10 = EXCLUDED.top10, stable = EXCLUDED.stable",
                &[&at, &cap.total, &cap.btc, &cap.eth, &cap.usdt, &cap.top10, &stable],
            )
            .await?;
        drop(client);
        self.roll_up(Some(at.div_euclid(HOUR) * HOUR)).await
    }

    /// The days before the recording began, once: while the oldest row is
    /// younger than the year CoinMarketCap gives, each of its days before the
    /// first recorded minute, Bitcoin's and Ether's worth from their shares,
    /// Tether's and the stablecoins' from DefiLlama — each scaled to meet the
    /// recording where it begins, as these count a few coins otherwise than
    /// CoinGecko does.
    async fn read_cap_history(&self) -> anyhow::Result<()> {
        let client = self.pool.get().await?;
        let oldest: Option<i64> = client.query_one("SELECT min(at) FROM market_cap", &[]).await?.get(0);
        if oldest.is_none_or(|at| at < now_ms() - HISTORY_DAYS / 2 * DAY) {
            return Ok(());
        }
        let Some(first) = client.query_opt("SELECT at, total, btc, eth, usdt, stable FROM market_cap WHERE top10 IS NOT NULL ORDER BY at LIMIT 1", &[]).await? else { return Ok(()) };
        let recorded: i64 = first.get(0);
        let joint = (Cap { total: first.get(1), btc: first.get(2), eth: first.get(3), usdt: first.get(4), top10: 0.0 }, first.get::<_, Option<f64>>(5));
        drop(client);
        let from = (now_ms().div_euclid(DAY) - HISTORY_DAYS) * DAY;
        let url = format!("{CAP_HISTORY}{}T00:00:00Z", iso_date(from));
        let (caps, stable, usdt) = tokio::join!(
            self.text(&url),
            self.text(STABLE_HISTORY),
            self.text(USDT_HISTORY)
        );
        let days = cap_days(&serde_json::from_str(&caps?)?);
        let stable = pegged_days(&serde_json::from_str(&stable?)?);
        let usdt = pegged_days(&serde_json::from_str(&usdt?)?);
        let days: Vec<(i64, Cap, f64)> =
            days.into_iter().filter_map(|(at, cap)| Some((at, Cap { usdt: *usdt.get(&at.div_euclid(DAY))?, ..cap }, *stable.get(&at.div_euclid(DAY))?))).collect();
        let rows = met(days, recorded, joint);
        let Some(first) = rows.first().map(|r| r.0) else { bail!("no days before the recording in CoinMarketCap's answer") };
        let col = |f: fn(&(i64, Cap, f64)) -> f64| rows.iter().map(f).collect::<Vec<f64>>();
        let client = self.pool.get().await?;
        client
            .execute(
                "INSERT INTO market_cap (at, total, btc, eth, usdt, stable)
                 SELECT * FROM UNNEST($1::bigint[], $2::float8[], $3::float8[], $4::float8[], $5::float8[], $6::float8[]) ON CONFLICT (at) DO NOTHING",
                &[&rows.iter().map(|r| r.0).collect::<Vec<i64>>(), &col(|r| r.1.total), &col(|r| r.1.btc), &col(|r| r.1.eth), &col(|r| r.1.usdt), &col(|r| r.2)],
            )
            .await?;
        drop(client);
        self.roll_up_between(first, recorded.div_euclid(HOUR) * HOUR).await?;
        tracing::info!(days = rows.len(), from = iso_date(first), "read the market cap's year before the recording");
        Ok(())
    }

    /// Each cap series' hourly bar from the minutes: the hour opening at
    /// `hour`, or every hour since the last rolled up.
    async fn roll_up(&self, hour: Option<i64>) -> anyhow::Result<()> {
        let from = match hour {
            Some(h) => h,
            None => self.pool.get().await?.query_one("SELECT coalesce(max(open_time), 0) FROM index_hour", &[]).await?.get(0),
        };
        self.roll_up_between(from, hour.map_or(i64::MAX, |h| h + HOUR)).await
    }

    /// Each cap series' hourly bars from the moments from `from` to before `to`.
    async fn roll_up_between(&self, from: i64, to: i64) -> anyhow::Result<()> {
        let client = self.pool.get().await?;
        let values = SERIES
            .iter()
            .filter_map(|s| match s.source {
                Source::Cap(expr) => Some(format!("SELECT '{}' AS symbol, at, {expr} AS v FROM market_cap WHERE at >= $1 AND at < $2", s.symbol)),
                Source::Quoted | Source::Filed => None,
            })
            .collect::<Vec<_>>()
            .join(" UNION ALL ");
        let sql = format!(
            "INSERT INTO index_hour (symbol, open_time, open, high, low, close)
             SELECT symbol, (at / {HOUR}) * {HOUR}, (array_agg(v ORDER BY at))[1], max(v), min(v), (array_agg(v ORDER BY at DESC))[1]
             FROM ({values}) s WHERE v IS NOT NULL GROUP BY symbol, (at / {HOUR}) * {HOUR}
             ON CONFLICT (symbol, open_time) DO UPDATE SET open = EXCLUDED.open, high = EXCLUDED.high, low = EXCLUDED.low, close = EXCLUDED.close"
        );
        client.execute(&sql, &[&from, &to]).await?;
        Ok(())
    }

    async fn read_vix_history(&self) -> anyhow::Result<()> {
        let bars = cboe_history(&self.text(VIX_HISTORY).await?);
        if bars.is_empty() {
            bail!("no bars in Cboe's VIX history");
        }
        let client = self.pool.get().await?;
        // The whole history the first time; after that the last week, which a correction may touch.
        let latest: Option<i64> = client.query_one("SELECT max(open_time) FROM index_bar WHERE symbol = 'VIX' AND final", &[]).await?.get(0);
        let from = latest.map_or(i64::MIN, |t| t - 7 * DAY);
        let fresh: Vec<&Bar> = bars.iter().filter(|b| b.open_time >= from).collect();
        let col = |f: fn(&Bar) -> f64| fresh.iter().map(|b| f(b)).collect::<Vec<f64>>();
        client
            .execute(
                "INSERT INTO index_bar (symbol, open_time, open, high, low, close, final)
                 SELECT 'VIX', *, true FROM UNNEST($1::bigint[], $2::float8[], $3::float8[], $4::float8[], $5::float8[])
                 ON CONFLICT (symbol, open_time) DO UPDATE SET open = EXCLUDED.open, high = EXCLUDED.high, low = EXCLUDED.low, close = EXCLUDED.close, final = true",
                &[&fresh.iter().map(|b| b.open_time).collect::<Vec<i64>>(), &col(|b| b.open), &col(|b| b.high), &col(|b| b.low), &col(|b| b.close)],
            )
            .await?;
        Ok(())
    }

    /// The delayed quote: a point at its own time, and the day's bar until
    /// Cboe's history carries the day.
    async fn read_vix_quote(&self) -> anyhow::Result<()> {
        let v: Value = serde_json::from_str(&self.text(VIX_QUOTE).await?)?;
        let bar = cboe_quote(&v["data"]).ok_or_else(|| anyhow!("no VIX quote in Cboe's answer"))?;
        let client = self.pool.get().await?;
        // A quote unchanged since — a weekend's, a night's — is the same point again.
        if let Some(at) = v["data"]["last_trade_time"].as_str().and_then(eastern_time) {
            client.execute("INSERT INTO index_tick (symbol, at, value) VALUES ('VIX', $1, $2) ON CONFLICT DO NOTHING", &[&at, &bar.close]).await?;
        }
        client
            .execute(
                "INSERT INTO index_bar (symbol, open_time, open, high, low, close, final) VALUES ('VIX', $1, $2, $3, $4, $5, false)
                 ON CONFLICT (symbol, open_time) DO UPDATE SET open = EXCLUDED.open, high = EXCLUDED.high, low = EXCLUDED.low, close = EXCLUDED.close
                 WHERE NOT index_bar.final",
                &[&bar.open_time, &bar.open, &bar.high, &bar.low, &bar.close],
            )
            .await?;
        Ok(())
    }

    /// The series as the symbol search lists them, each with its latest value
    /// and its change over a day.
    pub async fn products(&self) -> Vec<Product> {
        let Ok(client) = self.pool.get().await else { return Vec::new() };
        let mut out = Vec::new();
        for s in &SERIES {
            let quote = match s.source {
                Source::Cap(expr) => {
                    let sql = format!(
                        "SELECT (SELECT {expr} FROM market_cap ORDER BY at DESC LIMIT 1), (SELECT {expr} FROM market_cap WHERE at <= $1 ORDER BY at DESC LIMIT 1)"
                    );
                    client.query_one(&sql, &[&(now_ms() - DAY)]).await.ok().map(|r| (r.get::<_, Option<f64>>(0), r.get::<_, Option<f64>>(1)))
                }
                Source::Quoted => client
                    .query_one(
                        "SELECT (array_agg(close ORDER BY open_time DESC))[1], (array_agg(close ORDER BY open_time DESC))[2] FROM index_bar WHERE symbol = $1",
                        &[&s.symbol],
                    )
                    .await
                    .ok()
                    .map(|r| (r.get::<_, Option<f64>>(0), r.get::<_, Option<f64>>(1))),
                Source::Filed => {
                    let mut days = self.filed(s.symbol).map(|f| f.bars(Interval::D1, None, None, 2)).unwrap_or_default().into_iter().rev().map(|c| c.close);
                    Some((days.next(), days.next()))
                }
            };
            let (last, before) = quote.unwrap_or((None, None));
            let last = last.map(|v| s.round(v));
            out.push(Product {
                market: format!("{}:{}", Venue::Index.id(), s.symbol),
                venue: Venue::Index.id(),
                symbol: s.symbol.to_string(),
                base: s.symbol.to_string(),
                quote: s.quote.to_string(),
                kind: "index",
                native: None,
                name: Some(s.name.to_string()),
                price_decimals: Some(s.decimals),
                quote_volume_24h: None,
                last_price: last,
                change_pct: last.zip(before).filter(|(_, b)| *b != 0.0).map(|(l, b)| (l / b - 1.0) * 100.0),
                class: Some("index"),
            });
        }
        // A company listed on both exchanges is searched for as NSE's: BSE's own listing of
        // it would show twice under one name. BSE's are the companies NSE does not list.
        let on_nse: std::collections::HashSet<String> = self.exchange(crate::bhavcopy::Exch::Nse).map(|b| b.maps().0.into_keys().collect()).unwrap_or_default();
        for stocks in &self.stocks {
            let bse = stocks.exchange() == crate::bhavcopy::Exch::Bse;
            out.extend(stocks.products().into_iter().filter(|p| !bse || !stocks.stock_of(&p.symbol).is_some_and(|s| on_nse.contains(&s.isin))));
        }
        // The index futures and BANKEX, from the broker (index_futures.rs).
        out.extend(crate::index_futures::products());
        out
    }

    /// An Indian stock's bars, as an index's are answered and kept. With
    /// `older` (a signed-in account's ask), an NSE stock's or index's broker
    /// days before the bhavcopy's go first (dhan_daily.rs).
    #[allow(clippy::too_many_arguments)]
    fn stock_bars(&self, stocks: &Bhavcopy, symbol: &str, interval: &str, start: Option<i64>, end: Option<i64>, limit: i64, older: Option<&crate::dhan_daily::DhanDaily>) -> Result<Bytes, ApiError> {
        let length = Interval::parse(interval).ok_or_else(|| ApiError::bad_request("no such bar length"))?;
        let limit = limit.clamp(1, MAX_BARS);
        let older = older.filter(|_| Self::joins_older(stocks));
        let key = format!("{symbol}|{interval}|{start:?}|{end:?}|{limit}|{}", older.is_some());
        // The stocks' own rebuilds move the answers on too.
        // BSE's too, for an NSE stock's history before it listed there (`stitched_bars`).
        let bse_gen = self.exchange(crate::bhavcopy::Exch::Bse).map_or(0, |b| b.generation.load(Ordering::Relaxed));
        let generation = self.generation.load(Ordering::Relaxed).wrapping_add(stocks.generation.load(Ordering::Relaxed) << 32).wrapping_add(bse_gen << 48);
        // The broker's older days kept since move an account's answers on too.
        let generation = generation.wrapping_add(older.map_or(0, |o| o.generation()).wrapping_mul(0x9E37_79B9_7F4A_7C15));
        if let Some((g, body)) = self.answers.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
            if *g == generation {
                return Ok(body.clone());
            }
        }
        let round = |v: f64| (v * 100.0).round() / 100.0;
        let bars = self.stitched_bars(stocks, symbol, length, start, end, limit as usize, older);
        let bars = bars.iter().map(|c| Value::from(vec![c.open_time as f64, round(c.open), round(c.high), round(c.low), round(c.close), c.volume])).collect();
        Ok(self.answer(key, generation, bars))
    }

    /// An NSE stock's bars, and before its first on NSE, its company's on BSE where it
    /// traded there first (listed on BSE, moved to NSE later): one chart of its whole
    /// history. Prices are alike across the two; BSE's volumes are smaller.
    #[allow(clippy::too_many_arguments)]
    fn stitched_bars(&self, stocks: &Bhavcopy, symbol: &str, length: Interval, start: Option<i64>, end: Option<i64>, limit: usize, older: Option<&crate::dhan_daily::DhanDaily>) -> Vec<tradoor_core::Candle> {
        let read = |start: Option<i64>, end: Option<i64>, limit: usize| match older {
            Some(o) => stocks.bars_joined(symbol, length, start, end, limit, o),
            None => stocks.bars(symbol, length, start, end, limit),
        };
        let bars = read(start, end, limit);
        if stocks.exchange() != crate::bhavcopy::Exch::Nse {
            return bars;
        }
        let Some(first) = read(Some(i64::MIN), None, 1).first().map(|c| c.open_time) else { return bars };
        // Only where the bars asked for reach back past NSE's first.
        // Without a start, NSE's run short of the limit: it has no more going back.
        let reaches = match start {
            Some(s) => s < first,
            None => bars.len() < limit,
        };
        if !reaches {
            return bars;
        }
        let Some(bse) = self.exchange(crate::bhavcopy::Exch::Bse) else { return bars };
        let Some(own) = stocks.stock_of(symbol) else { return bars };
        let Some(bo) = bse.symbol_of_isin(&own.isin) else { return bars };
        let before = end.map_or(first - 1, |e| e.min(first - 1));
        let older = bse.bars(&bo, length, start, Some(before), limit.saturating_sub(if start.is_some() { 0 } else { bars.len() }));
        join_older(older, bars, first, start.is_some(), limit)
    }

    /// Whether the broker's older days are joined before these stocks': NSE's and its indices'.
    fn joins_older(stocks: &Bhavcopy) -> bool {
        matches!(stocks.exchange(), crate::bhavcopy::Exch::Nse | crate::bhavcopy::Exch::NseIndex)
    }

    /// The daily series kept in files under `symbol`.
    fn filed(&self, symbol: &str) -> Option<&Ihsg> {
        self.filed.iter().find(|f| f.symbol() == symbol)
    }

    /// The stocks, where `symbol` is one.
    pub(crate) fn stock(&self, symbol: &str) -> Option<&Arc<Bhavcopy>> {
        self.stocks.iter().find(|s| s.has(symbol))
    }

    /// What an NSE stock's daily bars say for adjusting its intraday ones:
    /// its corporate actions, and where it has any, its adjusted closes.
    pub fn daily_of(&self, symbol: &str) -> crate::intraday::Daily {
        let Some(stocks) = self.stock(symbol) else { return crate::intraday::Daily::default() };
        let actions = stocks.stock_of(symbol).map(|s| s.actions).unwrap_or_default();
        if actions.is_empty() {
            return crate::intraday::Daily::default();
        }
        // The broker's older days too, for the intraday bars before the bhavcopy's first.
        let closes = self.days_of(symbol).into_iter().map(|c| (c.open_time.div_euclid(DAY), c.close)).collect();
        crate::intraday::Daily { actions, closes }
    }
}

/// What CoinGecko's `/global` says, in dollars, and when it says it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Cap {
    total: f64,
    btc: f64,
    eth: f64,
    usdt: f64,
    top10: f64,
}

fn market_cap(data: &Value) -> Option<(i64, Cap)> {
    let counted = data["total_market_cap"]["usd"].as_f64().filter(|t| *t > 0.0)?;
    let shares = data["market_cap_percentage"].as_object()?;
    // What CoinGecko counts some hours of the day and not others, taken out whenever it is in.
    let left_out: f64 = NO_COINS.iter().filter_map(|(_, key)| shares.get(*key).and_then(Value::as_f64)).sum::<f64>() * counted / 100.0;
    let total = counted - left_out;
    let part = |coin: &str| shares.get(coin).and_then(Value::as_f64).unwrap_or(0.0) * counted / 100.0;
    let mut largest: Vec<f64> = shares.iter().filter(|(k, _)| NO_COINS.iter().all(|(_, key)| key != k)).filter_map(|(_, v)| v.as_f64()).collect();
    largest.sort_by(|a, b| b.total_cmp(a));
    let top10 = largest.iter().take(10).sum::<f64>() * counted / 100.0;
    let at = data["updated_at"].as_i64().map_or_else(now_ms, |s| s * 1000);
    Some((at, Cap { total, btc: part("btc"), eth: part("eth"), usdt: part("usdt"), top10 }))
}

/// Listed by CoinGecko but no crypto market's: tokenised loans and the like,
/// by their id in `/coins/markets` and their key in `/global`'s shares.
/// Figure's HELOC pool (29 billion) comes and goes from CoinGecko's total
/// through the day: counted, it stepped TOTAL 2% and BTC.D a point.
const NO_COINS: [(&str, &str); 1] = [("figure-heloc", "figr_heloc")];

/// What `/coins/markets` says the 250 largest coins are worth, by the parts
/// CoinGecko's figures are made of.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Coins {
    all: f64,
    btc: f64,
    eth: f64,
    usdt: f64,
    top10: f64,
}

/// The list without Bitcoin, Ether or Tether is no list; a coin listed above
/// Bitcoin's worth is a bad figure of CoinGecko's (one was, at hundreds of
/// trillions, for four minutes) and is left out.
fn coins_of(list: &Value) -> Option<Coins> {
    let list = list.as_array()?;
    let cap = |c: &Value| c["market_cap"].as_f64().filter(|v| *v > 0.0);
    let of = |id: &str| list.iter().find(|c| c["id"] == id).and_then(cap);
    let (btc, eth, usdt) = (of("bitcoin")?, of("ethereum")?, of("tether")?);
    let mut caps: Vec<f64> = list
        .iter()
        .filter(|c| NO_COINS.iter().all(|(id, _)| c["id"] != *id))
        .filter(|c| c["id"] == "bitcoin" || cap(c).is_some_and(|v| v < btc))
        .filter_map(cap)
        .collect();
    caps.sort_by(|a, b| b.total_cmp(a));
    Some(Coins { all: caps.iter().sum(), btc, eth, usdt, top10: caps.iter().take(10).sum() })
}

/// What CoinGecko's figures were to the coins' worth at each of its updates
/// of the last day. Each part of a minute is its coins' worth times the
/// median of these: CoinGecko's level, without its steps — a recount it
/// keeps for a few hours of the day moves no bar.
#[derive(Default)]
struct Scale {
    ratios: VecDeque<(i64, Cap)>,
}

impl Scale {
    fn add(&mut self, at: i64, cap: &Cap, coins: &Coins) {
        if self.ratios.back().is_some_and(|(t, _)| *t >= at) {
            return;
        }
        let r = |figure: f64, worth: f64| if figure > 0.0 && worth > 0.0 { Some(figure / worth) } else { None };
        let (Some(total), Some(btc), Some(eth), Some(usdt), Some(top10)) =
            (r(cap.total, coins.all), r(cap.btc, coins.btc), r(cap.eth, coins.eth), r(cap.usdt, coins.usdt), r(cap.top10, coins.top10))
        else {
            return;
        };
        self.ratios.push_back((at, Cap { total, btc, eth, usdt, top10 }));
        while self.ratios.front().is_some_and(|(t, _)| *t < at - DAY) {
            self.ratios.pop_front();
        }
    }

    fn median(&self) -> Option<Ratios> {
        if self.ratios.is_empty() {
            return None;
        }
        let of = |f: fn(&Cap) -> f64| {
            let mut v: Vec<f64> = self.ratios.iter().map(|(_, c)| f(c)).collect();
            v.sort_by(f64::total_cmp);
            let n = v.len();
            if n % 2 == 1 { v[n / 2] } else { (v[n / 2 - 1] + v[n / 2]) / 2.0 }
        };
        Some(Ratios(Cap { total: of(|c| c.total), btc: of(|c| c.btc), eth: of(|c| c.eth), usdt: of(|c| c.usdt), top10: of(|c| c.top10) }))
    }
}

/// The median ratios: CoinGecko's figure for each part over its coins' worth.
#[derive(Clone, Copy, Debug)]
struct Ratios(Cap);

impl Ratios {
    fn of(&self, c: &Coins) -> Cap {
        let r = self.0;
        Cap { total: c.all * r.total, btc: c.btc * r.btc, eth: c.eth * r.eth, usdt: c.usdt * r.usdt, top10: c.top10 * r.top10 }
    }
}

/// Whether a part moved further than a minute moves it.
fn out_of_line(last: &Cap, now: &Cap) -> bool {
    let far = |a: f64, b: f64| a > 0.0 && (b / a - 1.0).abs() > STEP_AT_MOST;
    far(last.total, now.total) || far(last.btc, now.btc) || far(last.eth, now.eth) || far(last.usdt, now.usdt) || far(last.top10, now.top10)
}

/// A worth has no session to open: each bar opens where the one before
/// closed, so the days before the recording, one figure each, are bars that
/// move rather than dashes.
fn from_last_close(bars: &mut [(i64, f64, f64, f64, f64)]) {
    for i in 1..bars.len() {
        let close = bars[i - 1].4;
        let b = &mut bars[i];
        b.1 = close;
        b.2 = b.2.max(close);
        b.3 = b.3.min(close);
    }
}

/// The days before `recorded`, each part scaled by what the recording's first
/// figures are to the day they fall in (the last before them, if it is not
/// there): the history meets the recording rather than stepping to it.
fn met(days: Vec<(i64, Cap, f64)>, recorded: i64, (cap, stable): (Cap, Option<f64>)) -> Vec<(i64, Cap, f64)> {
    let Some(&(_, then, then_stable)) = days.iter().filter(|d| d.0 <= recorded).next_back() else { return Vec::new() };
    let ratio = |now: f64, then: f64| if now > 0.0 && then > 0.0 { now / then } else { 1.0 };
    let r = Cap {
        total: ratio(cap.total, then.total),
        btc: ratio(cap.btc, then.btc),
        eth: ratio(cap.eth, then.eth),
        usdt: ratio(cap.usdt, then.usdt),
        top10: 1.0,
    };
    let rs = stable.map_or(1.0, |s| ratio(s, then_stable));
    days.into_iter()
        .filter(|d| d.0 < recorded)
        .map(|(at, c, s)| (at, Cap { total: c.total * r.total, btc: c.btc * r.btc, eth: c.eth * r.eth, usdt: c.usdt * r.usdt, top10: 0.0 }, s * rs))
        .collect()
}

/// CoinMarketCap's daily figures: each day's total worth, and Bitcoin's and
/// Ether's from their shares (Tether's is filled in from DefiLlama).
fn cap_days(v: &Value) -> Vec<(i64, Cap)> {
    let Some(quotes) = v["data"]["quotes"].as_array() else { return Vec::new() };
    quotes
        .iter()
        .filter_map(|q| {
            let at = parse_iso(q["timestamp"].as_str()?.get(..19)?)?;
            let total = q["quote"]["USD"]["total_market_cap"].as_f64().filter(|t| *t > 0.0)?;
            let share = |key: &str| q[key].as_f64().map(|p| p * total / 100.0);
            Some((at, Cap { total, btc: share("btc_dominance")?, eth: share("eth_dominance")?, usdt: 0.0, top10: 0.0 }))
        })
        .collect()
}

/// DefiLlama's stablecoin history: dollars in circulation by day since the epoch.
fn pegged_days(v: &Value) -> HashMap<i64, f64> {
    let Some(days) = v.as_array() else { return HashMap::new() };
    days.iter()
        .filter_map(|d| {
            let at = d["date"].as_str().and_then(|t| t.parse::<i64>().ok()).or_else(|| d["date"].as_i64())?;
            let worth = d["totalCirculatingUSD"]["peggedUSD"].as_f64().filter(|w| *w > 0.0)?;
            Some((at.div_euclid(86_400), worth))
        })
        .collect()
}

#[derive(Debug, PartialEq)]
struct Bar {
    open_time: i64,
    open: f64,
    high: f64,
    low: f64,
    close: f64,
}

/// Days since the epoch of a date in the proleptic Gregorian calendar.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

/// New York's wall-clock `YYYY-MM-DDTHH:MM:SS` as a moment: Eastern Daylight
/// Time from 2 a.m. on the second Sunday of March to 2 a.m. on the first
/// Sunday of November, Eastern Standard Time otherwise.
fn eastern_time(text: &str) -> Option<i64> {
    let (date, time) = text.get(..19)?.split_once('T')?;
    let mut d = date.split('-').map(|p| p.parse::<i64>().ok());
    let (year, month, day) = (d.next()??, d.next()??, d.next()??);
    let mut t = time.split(':').map(|p| p.parse::<i64>().ok());
    let local = days_from_civil(year, month, day) * DAY + t.next()?? * HOUR + t.next()?? * MINUTE + t.next()?? * 1000;
    let sunday_from = |day: i64| day + (7 - (day + 4).rem_euclid(7)) % 7;
    let summer = (sunday_from(days_from_civil(year, 3, 1)) + 7) * DAY + 2 * HOUR..sunday_from(days_from_civil(year, 11, 1)) * DAY + 2 * HOUR;
    Some(local + if summer.contains(&local) { 4 * HOUR } else { 5 * HOUR })
}

/// `DATE,OPEN,HIGH,LOW,CLOSE` with dates as `MM/DD/YYYY`, oldest first.
fn cboe_history(text: &str) -> Vec<Bar> {
    text.lines()
        .filter_map(|line| {
            let mut cols = line.trim().split(',');
            let mut date = cols.next()?.split('/').map(|p| p.parse::<i64>().ok());
            let (month, day, year) = (date.next()??, date.next()??, date.next()??);
            let mut num = || cols.next()?.parse::<f64>().ok().filter(|v| *v > 0.0);
            Some(Bar { open_time: days_from_civil(year, month, day) * DAY, open: num()?, high: num()?, low: num()?, close: num()? })
        })
        .collect()
}

/// The day's bar from Cboe's delayed quote: its day is the last trade's, as
/// Chicago and New York date it.
fn cboe_quote(data: &Value) -> Option<Bar> {
    let price = data["current_price"].as_f64().filter(|p| *p > 0.0)?;
    let day = data["last_trade_time"].as_str()?.get(..10)?;
    let mut parts = day.split('-').map(|p| p.parse::<i64>().ok());
    let (year, month, date) = (parts.next()??, parts.next()??, parts.next()??);
    let at = |key: &str| data[key].as_f64().filter(|v| *v > 0.0);
    let open = at("open").unwrap_or(price);
    Some(Bar {
        open_time: days_from_civil(year, month, date) * DAY,
        open,
        high: at("high").unwrap_or(price).max(price).max(open),
        low: at("low").unwrap_or(price).min(price).min(open),
        close: price,
    })
}

/// A bar length: so many milliseconds, from an offset; or the calendar month.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    Fixed(i64, i64),
    Month,
}

fn step_of(interval: &str) -> Option<Step> {
    let ms = match interval {
        "1m" => MINUTE,
        "5m" => 5 * MINUTE,
        "15m" => 15 * MINUTE,
        "30m" => 30 * MINUTE,
        "1h" => 60 * MINUTE,
        "2h" => 120 * MINUTE,
        "4h" => 240 * MINUTE,
        "6h" => 360 * MINUTE,
        "12h" => 720 * MINUTE,
        "1d" => DAY,
        "1w" => return Some(Step::Fixed(7 * DAY, MONDAY)),
        "1M" => return Some(Step::Month),
        _ => return None,
    };
    Some(Step::Fixed(ms, 0))
}

impl Step {
    /// Roughly how long a bar is, for the span a number of them takes.
    fn span(self) -> i64 {
        match self {
            Step::Fixed(ms, _) => ms,
            Step::Month => 31 * DAY,
        }
    }

    /// SQL for the opening of the bar a moment `at` (in milliseconds) falls in.
    fn opening(self, at: &str) -> String {
        match self {
            Step::Fixed(ms, offset) => format!("(({at} - {offset}) / {ms}) * {ms} + {offset}"),
            Step::Month => format!("(extract(epoch FROM date_trunc('month', to_timestamp({at} / 1000.0) AT TIME ZONE 'UTC')) * 1000)::bigint"),
        }
    }
}

impl Indices {
    /// An index's bars as JSON, `[open time, open, high, low, close, volume]`,
    /// oldest first, the forming one with them — from `start` on when it is
    /// given, else the newest up to `end` — kept until the next write.
    async fn bars(&self, s: &'static Series, interval: &str, start: Option<i64>, end: Option<i64>, limit: i64) -> Result<Bytes, ApiError> {
        let step = step_of(interval).ok_or_else(|| ApiError::bad_request("no such bar length"))?;
        let limit = limit.clamp(1, MAX_BARS);
        // An end at or past the forming bar's opening asks for the latest bars:
        // asked as one, a chart's `end=now` is answered from memory with the rest.
        let end = end.filter(|&e| match step {
            Step::Fixed(ms, offset) => e < (now_ms() - offset).div_euclid(ms) * ms + offset,
            Step::Month => true,
        });
        let key = format!("{}|{interval}|{start:?}|{end:?}|{limit}", s.symbol);
        let generation = self.generation.load(Ordering::Relaxed);
        if let Some((g, body)) = self.answers.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
            if *g == generation {
                return Ok(body.clone());
            }
        }
        // The moments the bars asked for can hold: a bar more either side, cut to `limit` below.
        let (from, to) = match (start, end) {
            (Some(start), end) => (start, end.unwrap_or(i64::MAX / 2).min(start + (limit + 1) * step.span())),
            (None, end) => {
                let end = end.unwrap_or_else(now_ms);
                (end - (limit + 1) * step.span(), end + step.span())
            }
        };
        let hourly = match step {
            Step::Fixed(ms, _) => ms >= HOUR && ms % HOUR == 0,
            Step::Month => true,
        };
        let intraday = matches!(step, Step::Fixed(ms, _) if ms < DAY);
        // Bars of points in time — each its first and last value and its
        // extremes — or of shorter bars, which carry their own.
        let points = |table: &str, value: &str, symbol: &str| {
            format!(
                "SELECT b, (array_agg(v ORDER BY at))[1], max(v), min(v), (array_agg(v ORDER BY at DESC))[1]
                 FROM (SELECT {} AS b, at, {value} AS v FROM {table} WHERE at >= $1 AND at < $2 {symbol}) s
                 WHERE v IS NOT NULL GROUP BY b ORDER BY b",
                step.opening("at")
            )
        };
        let rolled = |table: &str| {
            format!(
                "SELECT {} AS b, (array_agg(open ORDER BY open_time))[1], max(high), min(low), (array_agg(close ORDER BY open_time DESC))[1]
                 FROM {table} WHERE symbol = $3 AND open_time >= $1 AND open_time < $2 GROUP BY b ORDER BY b",
                step.opening("open_time")
            )
        };
        if let Source::Filed = s.source {
            let length = Interval::parse(interval).ok_or_else(|| ApiError::bad_request("no such bar length"))?;
            let bars = self.filed(s.symbol).map(|f| f.bars(length, start, end, limit as usize)).unwrap_or_default();
            let bars = bars.iter().map(|c| Value::from(vec![c.open_time as f64, s.round(c.open), s.round(c.high), s.round(c.low), s.round(c.close), c.volume])).collect();
            return Ok(self.answer(key, generation, bars));
        }
        let client = self.pool.get().await?;
        let rows = match s.source {
            Source::Cap(_) if hourly => client.query(&rolled("index_hour"), &[&from, &to, &s.symbol]).await?,
            Source::Cap(expr) => client.query(&points("market_cap", expr, ""), &[&from, &to]).await?,
            Source::Quoted if intraday => client.query(&points("index_tick", "value", "AND symbol = $3"), &[&from, &to, &s.symbol]).await?,
            Source::Quoted => client.query(&rolled("index_bar"), &[&from, &to, &s.symbol]).await?,
            Source::Filed => unreachable!("answered from memory above"),
        };
        let mut ohlc: Vec<(i64, f64, f64, f64, f64)> = rows.iter().map(|r| (r.get(0), r.get(1), r.get(2), r.get(3), r.get(4))).collect();
        if let Source::Cap(_) = s.source {
            from_last_close(&mut ohlc);
        }
        let mut bars: Vec<Value> = ohlc
            .iter()
            .filter(|b| start.is_none_or(|start| b.0 >= start) && end.is_none_or(|end| b.0 <= end))
            .map(|b| Value::from(vec![b.0 as f64, s.round(b.1), s.round(b.2), s.round(b.3), s.round(b.4), 0.0]))
            .collect();
        let keep = limit as usize;
        if start.is_some() {
            bars.truncate(keep);
        } else if bars.len() > keep {
            bars.drain(..bars.len() - keep);
        }
        Ok(self.answer(key, generation, bars))
    }

    /// `bars` as JSON, kept for the next to ask the same.
    fn answer(&self, key: String, generation: u64, bars: Vec<Value>) -> Bytes {
        // A tree of numbers always serialises.
        let body = Bytes::from(serde_json::to_vec(&Value::Array(bars)).unwrap_or_default());
        let mut answers = self.answers.lock().unwrap_or_else(|e| e.into_inner());
        if answers.len() >= CACHED {
            answers.clear();
        }
        answers.insert(key, (generation, body.clone()));
        body
    }
}

/// An index's bars may be kept a little: they move once a minute at most, so
/// fifteen seconds at Cloudflare's edge (a Cache Rule makes `/api/index/`
/// cacheable there) answers the visitors near it without the trip here, and a
/// browser polling every fifteen asks afresh each time.
fn json(body: Bytes) -> Response {
    ([(header::CONTENT_TYPE, "application/json"), (header::CACHE_CONTROL, "public, max-age=10, s-maxage=15")], body).into_response()
}

#[derive(Deserialize)]
pub struct Ask {
    symbol: String,
    interval: String,
    start: Option<i64>,
    end: Option<i64>,
    limit: Option<i64>,
}

/// `GET /api/index/candles?symbol=TOTAL2&interval=1h&end=&limit=`: an index's
/// bars, as the exchanges answer theirs (see `Indices::bars`).
pub async fn candles(State(state): State<AppState>, headers: HeaderMap, Query(ask): Query<Ask>) -> ApiResult<Response> {
    // A chart of Train my eye, by its false name: to the owner alone (winner_study.rs).
    if ask.symbol.starts_with(crate::winner_study::EYE) {
        let (caller, who) = crate::brokers::caller_of(&state, &headers).await;
        crate::brokers::owner_only(caller, who.as_deref(), "use the Winner Study")?;
        let study = state.winner_study.clone();
        let (symbol, interval, start, end, limit) = (ask.symbol.clone(), ask.interval.clone(), ask.start, ask.end, ask.limit.unwrap_or(500));
        let bars = tokio::task::spawn_blocking(move || study.eye_bars(&symbol, &interval, start, end, limit as usize)).await.map_err(|e| ApiError(axum::http::StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        return Ok(private_json(bars.ok_or_else(|| ApiError::not_found("no such chart"))?.to_string().into()));
    }
    // NSE's bars shorter than a day, from the intraday store, to an account only.
    let account = signed_in(&state, &headers);
    // A stock or index the backfill has not reached (or a range it has not):
    // fetched now, ahead of the night's run, waited for ~8 s at most; what is
    // kept is answered after, and the chart's next request gets the rest.
    if account && crate::intraday::serves(&ask.symbol) && let Some(b) = crate::intraday_backfill::handle() {
        let fill = b.fill(&ask.symbol, &ask.interval, ask.start, ask.end, crate::intraday_backfill::ON_DEMAND_WAIT).await;
        if fill != crate::intraday_backfill::Fill::Kept {
            tracing::debug!(symbol = ask.symbol, interval = ask.interval, ?fill, "intraday bars fetched on demand");
        }
    }
    if let Some(body) = intraday_blocking(&state, account, &ask.symbol, &ask.interval, ask.start, ask.end, ask.limit.unwrap_or(500)).await? {
        return Ok(private_json(body));
    }
    if let Some(stocks) = state.indices.stock(&ask.symbol) {
        if !matches!(ask.interval.as_str(), "1d" | "1w" | "1M") {
            return Err(ApiError::bad_request("Indian stocks have daily bars only: choose 1D or longer"));
        }
        // An account's NSE days reach back past the bhavcopy's with the broker's (dhan_daily.rs): kept private.
        let older = crate::dhan_daily::handle().filter(|_| account && Indices::joins_older(stocks));
        let body = state.indices.stock_bars(stocks, &ask.symbol, &ask.interval, ask.start, ask.end, ask.limit.unwrap_or(500), older.as_deref())?;
        return Ok(if older.is_some() { private_json(body) } else { json(body) });
    }
    // The index futures' and BANKEX's days: the broker's, to an account only (index_futures.rs).
    if let Some(h) = crate::index_futures::handle().filter(|_| crate::index_futures::handles(&ask.symbol)) {
        if !account {
            return Err(ApiError(axum::http::StatusCode::UNAUTHORIZED, "sign in to see the broker's index futures and BANKEX".into()));
        }
        return Ok(private_json(h.bars(&ask.symbol, &ask.interval, ask.start, ask.end, ask.limit.unwrap_or(500)).await?));
    }
    let s = series(&ask.symbol).ok_or_else(|| ApiError::bad_request("no such index"))?;
    // Told to a chart; `latest` answers a watchlist's other indices instead, with none of its bars.
    if matches!(s.source, Source::Filed) && !matches!(ask.interval.as_str(), "1d" | "1w" | "1M") {
        return Err(ApiError::bad_request(format!("{} has daily bars only: choose 1D or longer", s.symbol)));
    }
    Ok(json(state.indices.bars(s, &ask.interval, ask.start, ask.end, ask.limit.unwrap_or(500)).await?))
}

#[derive(Deserialize)]
pub struct Latest {
    symbols: String,
    interval: String,
}

/// `GET /api/index/latest?symbols=TOTAL,VIX&interval=1d`: each index's last
/// two bars, the forming one last, by symbol — every index a watchlist shows,
/// in one request. A symbol that is no index is left out.
pub async fn latest(State(state): State<AppState>, headers: HeaderMap, Query(ask): Query<Latest>) -> ApiResult<Response> {
    let mut body = b"{".to_vec();
    let mut first = true;
    // A signed-out reader's NSE stocks are their days, as before intraday bars were kept.
    let account = signed_in(&state, &headers);
    let mut private = false;
    for symbol in ask.symbols.split(',').take(LATEST_AT_MOST) {
        let bars = if let Some(s) = series(symbol) {
            state.indices.bars(s, &ask.interval, None, None, 2).await?
        } else if let Some(bars) = intraday_blocking(&state, account, symbol, &ask.interval, None, None, 2).await.ok().flatten() {
            private = true;
            bars
        } else if let Some(h) = crate::index_futures::handle().filter(|_| account && crate::index_futures::handles(symbol)) {
            // An index future's or BANKEX's days, the broker's: a watchlist's other lengths are its days.
            private = true;
            let interval = if matches!(ask.interval.as_str(), "1w" | "1M") { ask.interval.as_str() } else { "1d" };
            h.bars(symbol, interval, None, None, 2).await?
        } else if let Some(stocks) = state.indices.stock(symbol) {
            // A stock has no bar shorter than a day: a watchlist's other lengths are its days.
            let interval = if matches!(ask.interval.as_str(), "1w" | "1M") { ask.interval.as_str() } else { "1d" };
            let bars = state.indices.stock_bars(stocks, symbol, interval, None, None, 2, None)?;
            // An account's NSE day, live: the forming daily bar from the broker's feed over the bhavcopy's.
            match live_day(&state, account, symbol).filter(|_| interval == "1d") {
                Some(day) => {
                    private = true;
                    splice_day(&bars, &day)
                }
                None => bars,
            }
        } else {
            continue;
        };
        if !first {
            body.push(b',');
        }
        first = false;
        // The key as JSON writes it: a symbol the reader typed is never raw in the answer.
        body.extend_from_slice(serde_json::to_string(symbol).unwrap_or_default().as_bytes());
        body.push(b':');
        body.extend_from_slice(&bars);
    }
    body.push(b'}');
    Ok(if private { private_json(Bytes::from(body)) } else { json(Bytes::from(body)) })
}

/// Today's daily bar of an NSE market from the live feed, for an account only.
fn live_day(state: &AppState, account: bool, symbol: &str) -> Option<tradoor_core::Candle> {
    if !account || !crate::intraday::serves(symbol) {
        return None;
    }
    let snap = state.live.as_ref()?.snapshot(&format!("index:{symbol}"))?;
    let today = tradoor_brokers::IstDate::of_ms(tradoor_store::now_ms());
    snap.day.filter(|_| snap.date == Some(today))
}

/// Daily rows (`[t, o, h, l, c, v]`, oldest first) with `day` after them,
/// the two last kept, while the bhavcopy lacks its day. Once the bhavcopy has
/// it, its official row stands (NSE's close is a VWAP, not the last trade)
/// and the rows are left as they are.
fn splice_day(rows: &Bytes, day: &tradoor_core::Candle) -> Bytes {
    let Ok(Value::Array(mut rows)) = serde_json::from_slice::<Value>(rows) else { return rows.clone() };
    let round = |v: f64| (v * 100.0).round() / 100.0;
    let row = Value::from(vec![day.open_time as f64, round(day.open), round(day.high), round(day.low), round(day.close), day.volume.round()]);
    let last_t = rows.last().and_then(|r| r.get(0)).and_then(Value::as_f64).map(|t| t as i64);
    match last_t {
        Some(t) if t >= day.open_time => return rows_bytes(&rows),
        _ => rows.push(row),
    }
    if rows.len() > 2 {
        rows.drain(..rows.len() - 2);
    }
    rows_bytes(&rows)
}

fn rows_bytes(rows: &[Value]) -> Bytes {
    Bytes::from(serde_json::to_vec(rows).unwrap_or_default())
}

/// Whether the request is a signed-in account's (`session::middleware` wrote it over the browser's id).
fn signed_in(state: &AppState, headers: &HeaderMap) -> bool {
    crate::api::owner(headers).is_ok_and(|owner| state.sessions.is_account(&owner))
}

/// As `json`, kept by the reader's browser alone: the broker's data is not
/// for anyone else, nor for a cache between.
fn private_json(body: Bytes) -> Response {
    ([(header::CONTENT_TYPE, "application/json"), (header::CACHE_CONTROL, "private, max-age=10"), (header::VARY, "x-tradoor-session")], body).into_response()
}

/// `intraday_answer` off the async threads: it reads the store's files and the bhavcopy's.
async fn intraday_blocking(state: &AppState, account: bool, symbol: &str, interval: &str, start: Option<i64>, end: Option<i64>, limit: i64) -> Result<Option<Bytes>, ApiError> {
    // Nothing to read for what is not an NSE market's intraday length, or refused.
    if !crate::intraday::serves(symbol) || crate::intraday::timeframe(interval).is_none() || matches!(interval, "1d" | "1w" | "1M") || !account {
        return intraday_answer(&state.intraday, account, symbol, interval, start, end, limit, crate::intraday::Daily::default);
    }
    let (intraday, indices, symbol, interval) = (state.intraday.clone(), state.indices.clone(), symbol.to_string(), interval.to_string());
    tokio::task::spawn_blocking(move || intraday_answer(&intraday, account, &symbol, &interval, start, end, limit, || indices.daily_of(&symbol)))
        .await
        .map_err(|e| ApiError::from(anyhow::anyhow!("intraday bars: {e}")))?
}

/// An NSE stock's or index's bars shorter than a day (`intraday::serves`,
/// `intraday::timeframe`), as JSON rows like `stock_bars`', from the
/// intraday store, adjusted with what `daily` gives; `[]` where none are kept.
/// `None` for any other request, left to the daily path as it was. Refused
/// unless `account`: the broker's data is served to a signed-in account only.
#[allow(clippy::too_many_arguments)]
fn intraday_answer(intraday: &crate::intraday::Intraday, account: bool, symbol: &str, interval: &str, start: Option<i64>, end: Option<i64>, limit: i64, daily: impl FnOnce() -> crate::intraday::Daily) -> Result<Option<Bytes>, ApiError> {
    if !crate::intraday::serves(symbol) || matches!(interval, "1d" | "1w" | "1M") {
        return Ok(None);
    }
    let Some(tf) = crate::intraday::timeframe(interval) else { return Ok(None) };
    if !account {
        return Err(ApiError(axum::http::StatusCode::UNAUTHORIZED, "sign in to see Indian stocks' bars shorter than a day".into()));
    }
    let round = |v: f64| (v * 100.0).round() / 100.0;
    let bars = intraday.bars(symbol, tf, start, end, limit.clamp(1, MAX_BARS) as usize, &daily());
    let rows: Vec<Value> = bars.iter().map(|c| Value::from(vec![c.open_time as f64, round(c.open), round(c.high), round(c.low), round(c.close), c.volume.round()])).collect();
    Ok(Some(Bytes::from(serde_json::to_vec(&Value::Array(rows)).unwrap_or_default())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_year_before_reads_coinmarketcap_and_defillama() {
        let caps: Value = serde_json::from_str(
            r#"{"data": {"quotes": [{"timestamp": "2025-12-10T00:00:00.000Z", "btc_dominance": 60.0, "eth_dominance": 10.0,
                "quote": {"USD": {"total_market_cap": 2000.0}}}, {"timestamp": "2025-12-11T00:00:00.000Z", "quote": {"USD": {}}}]}}"#,
        )
        .unwrap();
        let days = cap_days(&caps);
        assert_eq!(days.len(), 1);
        assert_eq!(days[0].0, parse_iso("2025-12-10").unwrap());
        assert_eq!((days[0].1.total, days[0].1.btc, days[0].1.eth), (2000.0, 1200.0, 200.0));
        let pegged: Value = serde_json::from_str(r#"[{"date": "1765324800", "totalCirculatingUSD": {"peggedUSD": 180.5}}, {"date": "1765411200", "totalCirculatingUSD": {}}]"#).unwrap();
        let pegged = pegged_days(&pegged);
        assert_eq!(pegged.get(&(parse_iso("2025-12-10").unwrap() / DAY)), Some(&180.5));
        assert_eq!(pegged.len(), 1);
    }

    #[test]
    fn the_year_before_meets_the_recording() {
        let cap = |total: f64| Cap { total, btc: total / 2.0, eth: total / 10.0, usdt: total / 20.0, top10: 0.0 };
        let days = vec![(0, cap(100.0), 10.0), (DAY, cap(200.0), 20.0), (2 * DAY, cap(400.0), 40.0)];
        let joint = (Cap { total: 300.0, btc: 150.0, eth: 30.0, usdt: 15.0, top10: 1.0 }, Some(30.0));
        let rows = met(days, DAY + HOUR, joint);
        assert_eq!(rows.len(), 2);
        let (at, c, s) = rows[1];
        assert_eq!((at, c.total, c.btc, c.eth, c.usdt, s), (DAY, 300.0, 150.0, 30.0, 15.0, 30.0));
        assert_eq!((rows[0].1.total, rows[0].1.btc, rows[0].2), (150.0, 75.0, 15.0));
    }

    #[test]
    fn a_worth_opens_where_it_last_closed() {
        let mut bars = vec![(0, 5.0, 5.0, 5.0, 5.0), (1, 7.0, 7.0, 7.0, 7.0), (2, 6.0, 6.5, 5.5, 6.0)];
        from_last_close(&mut bars);
        assert_eq!(bars, vec![(0, 5.0, 5.0, 5.0, 5.0), (1, 5.0, 7.0, 5.0, 7.0), (2, 7.0, 7.0, 5.5, 6.0)]);
    }

    #[test]
    fn dates_count_from_the_epoch() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(2000, 3, 1), 11_017);
        assert_eq!(days_from_civil(2026, 10, 16) * DAY, 1_792_108_800_000);
        assert_eq!((days_from_civil(2026, 10, 12) * DAY - MONDAY) % (7 * DAY), 0, "a Monday opens a week");
    }

    #[test]
    fn cboe_s_history_reads_as_daily_bars() {
        let text = "DATE,OPEN,HIGH,LOW,CLOSE\n01/02/1990,17.240000,17.240000,17.240000,17.240000\n10/16/2026,16.020000,22.310000,15.720000,19.990000\n";
        let bars = cboe_history(text);
        assert_eq!(bars.len(), 2, "the header is no bar");
        assert_eq!(bars[1], Bar { open_time: 1_792_108_800_000, open: 16.02, high: 22.31, low: 15.72, close: 19.99 });
    }

    #[test]
    fn the_quote_is_the_day_of_its_last_trade() {
        let data: Value = serde_json::from_str(r#"{"current_price": 19.99, "open": 15.81, "high": 22.31, "low": 15.72, "last_trade_time": "2026-10-16T16:15:01"}"#).unwrap();
        assert_eq!(cboe_quote(&data), Some(Bar { open_time: 1_792_108_800_000, open: 15.81, high: 22.31, low: 15.72, close: 19.99 }));
        let early: Value = serde_json::from_str(r#"{"current_price": 18.5, "open": 0, "high": 0, "low": 0, "last_trade_time": "2026-10-19T03:20:00"}"#).unwrap();
        let bar = cboe_quote(&early).unwrap();
        assert_eq!((bar.open, bar.high, bar.low), (18.5, 18.5, 18.5), "before the open, the price is all of the bar");
    }

    #[test]
    fn coingecko_s_shares_become_dollars() {
        let data: Value = serde_json::from_str(
            r#"{"total_market_cap": {"usd": 2000.0}, "updated_at": 1792235000,
                "market_cap_percentage": {"btc": 60.0, "eth": 10.0, "usdt": 5.0, "bnb": 3.0, "xrp": 2.0, "usdc": 2.0, "sol": 2.0, "trx": 1.0, "doge": 1.0, "steth": 1.0}}"#,
        )
        .unwrap();
        let (at, cap) = market_cap(&data).unwrap();
        assert_eq!(at, 1_792_235_000_000);
        assert_eq!(cap, Cap { total: 2000.0, btc: 1200.0, eth: 200.0, usdt: 100.0, top10: 1740.0 });
        // The hours CoinGecko counts the loan pool in: out of the total and the ten largest.
        let counted: Value = serde_json::from_str(
            r#"{"total_market_cap": {"usd": 2000.0}, "updated_at": 1792235000,
                "market_cap_percentage": {"btc": 60.0, "eth": 10.0, "usdt": 5.0, "figr_heloc": 4.0, "bnb": 3.0, "xrp": 2.0, "usdc": 2.0, "sol": 2.0, "trx": 1.0, "doge": 1.0}}"#,
        )
        .unwrap();
        assert_eq!(market_cap(&counted).unwrap().1, Cap { total: 1920.0, btc: 1200.0, eth: 200.0, usdt: 100.0, top10: 1720.0 });
    }

    #[test]
    fn a_coin_listed_above_bitcoin_is_left_out() {
        let list: Value = serde_json::from_str(
            r#"[{"id": "bitcoin", "market_cap": 1600.0}, {"id": "ethereum", "market_cap": 300.0}, {"id": "tether", "market_cap": 100.0},
                {"id": "dust", "market_cap": null}, {"id": "glitch", "market_cap": 235000000.0}, {"id": "figure-heloc", "market_cap": 29.0}]"#,
        )
        .unwrap();
        assert_eq!(coins_of(&list), Some(Coins { all: 2000.0, btc: 1600.0, eth: 300.0, usdt: 100.0, top10: 2000.0 }));
        let no_tether: Value = serde_json::from_str(r#"[{"id": "bitcoin", "market_cap": 1600.0}, {"id": "ethereum", "market_cap": 300.0}]"#).unwrap();
        assert_eq!(coins_of(&no_tether), None, "a list missing a part is no list");
    }

    #[test]
    fn coingecko_s_recounts_move_no_bar() {
        let coins = Coins { all: 2000.0, btc: 1000.0, eth: 200.0, usdt: 100.0, top10: 1600.0 };
        let figures = |total: f64, btc: f64| Cap { total, btc, eth: 200.0, usdt: 100.0, top10: 1600.0 };
        let mut scale = Scale::default();
        // Most of the day CoinGecko counts the whole at 0.97 of the coins; for a few hours at 0.99.
        for (i, total) in [1940.0, 1940.0, 1980.0, 1940.0, 1980.0, 1940.0, 1940.0].into_iter().enumerate() {
            scale.add(i as i64 * 10 * MINUTE, &figures(total, 1000.0), &coins);
        }
        let cap = scale.median().unwrap().of(&Coins { all: 2200.0, btc: 1100.0, ..coins });
        assert!((cap.total - 2134.0).abs() < 1e-9 && (cap.btc - 1100.0).abs() < 1e-9, "{cap:?}");
        // The same figures again are no new update; a day on, the first are let go.
        scale.add(6 * 10 * MINUTE, &figures(2000.0, 1000.0), &coins);
        assert_eq!(scale.ratios.len(), 7);
        scale.add(DAY + 25 * MINUTE, &figures(1980.0, 1000.0), &coins);
        assert_eq!(scale.ratios.len(), 5);
    }

    #[test]
    fn a_minute_far_from_the_last_is_out_of_line() {
        let last = Cap { total: 1750.0, btc: 968.0, eth: 180.0, usdt: 171.0, top10: 1500.0 };
        assert!(!out_of_line(&last, &Cap { total: 1760.0, btc: 975.0, ..last }));
        assert!(out_of_line(&last, &Cap { total: 237_553.0, ..last }));
        assert!(out_of_line(&last, &Cap { btc: 11.0, ..last }));
    }

    #[test]
    fn new_york_s_clock_reads_as_utc() {
        assert_eq!(eastern_time("2026-10-16T16:15:01"), Some(days_from_civil(2026, 10, 16) * DAY + 20 * HOUR + 15 * MINUTE + 1000), "October: daylight time, four hours behind");
        assert_eq!(eastern_time("2026-12-01T09:30:00"), Some(days_from_civil(2026, 12, 1) * DAY + 14 * HOUR + 30 * MINUTE), "December: standard time, five behind");
        assert_eq!(eastern_time("2026-03-08T01:59:00"), Some(days_from_civil(2026, 3, 8) * DAY + 6 * HOUR + 59 * MINUTE), "just before the clocks go forward");
        assert_eq!(eastern_time("2026-03-08T03:00:00"), Some(days_from_civil(2026, 3, 8) * DAY + 7 * HOUR), "and after");
        assert_eq!(eastern_time("2026-11-01T02:30:00"), Some(days_from_civil(2026, 11, 1) * DAY + 7 * HOUR + 30 * MINUTE), "back on standard time");
        assert_eq!(eastern_time("yesterday"), None);
    }

    #[test]
    fn bars_open_on_their_boundaries() {
        assert_eq!(step_of("4h"), Some(Step::Fixed(4 * 3_600_000, 0)));
        assert_eq!(step_of("1w"), Some(Step::Fixed(7 * DAY, MONDAY)));
        assert_eq!(step_of("3d"), None, "folded by the page from days");
        assert_eq!(Step::Fixed(7 * DAY, MONDAY).opening("at"), format!("((at - {MONDAY}) / {}) * {} + {MONDAY}", 7 * DAY, 7 * DAY));
        assert!(SERIES.iter().all(|s| tradoor_venues::MarketRef::new(Venue::Index, s.symbol).is_some()), "every symbol is a market's");
        assert_eq!(series("BTC_D").unwrap().round(59.30406459), 59.3);
    }
}

#[derive(Deserialize)]
pub struct ExchangeAsk {
    exchange: Option<String>,
    /// `1`: the day so far, where the server's owner asks and it is read (live_market.rs).
    live: Option<String>,
}

impl ExchangeAsk {
    fn live(&self) -> bool {
        self.live.as_deref() == Some("1")
    }
}

/// The stocks of the exchange asked for (`nse` when none is named), as the server reads them.
fn stocks_of(state: &AppState, ask: &ExchangeAsk) -> Result<Arc<Bhavcopy>, ApiError> {
    let exch = crate::bhavcopy::Exch::parse(ask.exchange.as_deref().unwrap_or("nse")).ok_or_else(|| ApiError::bad_request("no such exchange: nse or bse"))?;
    state.indices.stocks.iter().find(|s| s.exchange() == exch).cloned().ok_or_else(|| ApiError::bad_request("this server does not read that exchange's Bhavcopy (TRADOOR_BHAVCOPY)"))
}

/// What changes once a day may be kept a few minutes.
fn daily_json(body: Bytes) -> Response {
    ([(header::CONTENT_TYPE, "application/json"), (header::CACHE_CONTROL, "public, max-age=300")], body).into_response()
}

/// `GET /api/screens?exchange=nse`: every premade screen run over the newest day's stocks (screens.rs).
pub async fn screens(State(state): State<AppState>, Query(ask): Query<ExchangeAsk>, headers: HeaderMap) -> ApiResult<Response> {
    let stocks = stocks_of(&state, &ask)?;
    let body = stocks.screens().ok_or_else(|| ApiError::bad_request("the screens are not built yet: the history is still being read"))?;
    // Asked again each time, not kept by the browser: a new day's (or Dhan's provisional) screens show at once.
    let eod = ([(header::CONTENT_TYPE, "application/json"), (header::CACHE_CONTROL, "no-cache")], body).into_response();
    Ok(or_eod(&state, &headers, ask.live(), stocks.exchange(), What::Screens, eod).await)
}

/// `GET /api/breadth?exchange=nse`: the market's breadth, a row a trading day (screens.rs).
pub async fn breadth(State(state): State<AppState>, Query(ask): Query<ExchangeAsk>, headers: HeaderMap) -> ApiResult<Response> {
    let stocks = stocks_of(&state, &ask)?;
    let body = stocks.breadth().ok_or_else(|| ApiError::bad_request("the breadth is not built yet: the history is still being read"))?;
    Ok(or_eod(&state, &headers, ask.live(), stocks.exchange(), What::Breadth, daily_json(body)).await)
}

/// `GET /api/stock-health?exchange=nse`: every stock's health (screens.rs `Health`),
/// whole: a holdings view picks its own stocks from it, so they are never sent here.
pub async fn stock_health(State(state): State<AppState>, Query(ask): Query<ExchangeAsk>, headers: HeaderMap) -> ApiResult<Response> {
    let stocks = stocks_of(&state, &ask)?;
    let body = stocks.health().ok_or_else(|| ApiError::bad_request("the stocks' health is not built yet: the history is still being read"))?;
    Ok(or_eod(&state, &headers, ask.live(), stocks.exchange(), What::Health, daily_json(body)).await)
}

/// `GET /api/calendar`: the board meetings NSE lists from today on, soonest first —
/// results among them — each with the stock as the page names it.
pub async fn calendar(State(state): State<AppState>) -> ApiResult<Response> {
    let nse = state.indices.exchange(crate::bhavcopy::Exch::Nse).ok_or_else(|| ApiError::bad_request("NSE's stocks are not read here"))?;
    let today = (tradoor_store::now_ms() + crate::filings::IST).div_euclid(DAY);
    let (_, _, by_ticker) = nse.maps();
    let rows: Vec<Value> = nse
        .meetings_from(today)
        .into_iter()
        .map(|(ticker, day, purpose)| {
            let results = purpose.to_ascii_lowercase().contains("financial result");
            serde_json::json!({ "market": by_ticker.get(&ticker).map(|s| format!("index:{s}")), "ticker": ticker, "at": day * DAY, "purpose": purpose, "results": results })
        })
        .collect();
    let body = serde_json::to_vec(&serde_json::json!({ "meetings": rows })).map_err(|e| ApiError::bad_request(e.to_string()))?;
    Ok(([(header::CONTENT_TYPE, "application/json"), (header::CACHE_CONTROL, "public, max-age=600")], Bytes::from(body)).into_response())
}

/// `GET /api/deals?market=index:AFIL_NS` (one stock's, all kept) or `?days=1` (every
/// stock's, the last days'): NSE's bulk and block deals, newest first.
pub async fn deals(State(state): State<AppState>, Query(ask): Query<DealsAsk>) -> ApiResult<Response> {
    let nse = state.indices.exchange(crate::bhavcopy::Exch::Nse).ok_or_else(|| ApiError::bad_request("NSE's stocks are not read here"))?;
    let (_, _, by_ticker) = nse.maps();
    let ticker = match &ask.market {
        Some(m) => Some(nse.stock_of(m.strip_prefix("index:").unwrap_or(m)).map(|s| s.ticker).ok_or_else(|| ApiError::bad_request("deals are kept for NSE's stocks"))?),
        None => None,
    };
    let today = (tradoor_store::now_ms() + crate::filings::IST).div_euclid(DAY);
    let from = if ticker.is_some() { 0 } else { today - ask.days.unwrap_or(3).clamp(1, 60) };
    let rows: Vec<Value> = nse
        .deals(ticker.as_deref(), from)
        .into_iter()
        .take(500)
        .map(|d| serde_json::json!({ "market": by_ticker.get(&d.symbol).map(|s| format!("index:{s}")), "ticker": d.symbol, "at": d.day * DAY, "client": d.client, "buy": d.buy, "qty": d.qty, "price": d.price, "kind": d.kind }))
        .collect();
    let body = serde_json::to_vec(&serde_json::json!({ "deals": rows })).map_err(|e| ApiError::bad_request(e.to_string()))?;
    Ok(([(header::CONTENT_TYPE, "application/json"), (header::CACHE_CONTROL, "public, max-age=600")], Bytes::from(body)).into_response())
}

#[derive(Deserialize)]
pub struct DealsAsk {
    market: Option<String>,
    days: Option<i64>,
}

/// `GET /api/financials?market=index:SAILIFE_NS`: an NSE company's financials
/// (financials.rs `Company`), read from screener.in now if not kept yet.
pub async fn financials(State(state): State<AppState>, Query(ask): Query<EventsAsk>) -> ApiResult<Response> {
    let symbol = ask.market.strip_prefix("index:").unwrap_or(&ask.market);
    let reader = state.indices.financials.clone().ok_or_else(|| ApiError::bad_request("financials are read with NSE's stocks"))?;
    let nse = state.indices.exchange(crate::bhavcopy::Exch::Nse).ok_or_else(|| ApiError::bad_request("NSE's stocks are not read here"))?;
    // A BSE listing of a company NSE lists too reads as NSE's.
    let ticker = nse.stock_of(symbol).map(|s| s.ticker).or_else(|| state.indices.stocks.iter().find_map(|b| b.stock_of(symbol)).and_then(|s| nse.symbol_of_isin(&s.isin)).and_then(|n| nse.stock_of(&n)).map(|s| s.ticker)).ok_or_else(|| ApiError::bad_request("financials are read for NSE's stocks"))?;
    let company = reader.company(&ticker).await.map_err(|e| ApiError::bad_request(format!("screener.in did not answer: {e:#}")))?;
    Ok(([(header::CONTENT_TYPE, "application/json"), (header::CACHE_CONTROL, "private, max-age=60")], serde_json::to_vec(&company).map_err(|e| ApiError::bad_request(e.to_string()))?).into_response())
}

/// `GET /api/delivery?market=index:RELIANCE_NS`: an NSE stock's delivered share of
/// its volume and the shares delivered by day for the last year, `[[ms, percent,
/// shares], ...]` oldest first: Frost Script's `delivery` and `delivered`.
pub async fn delivery(State(state): State<AppState>, Query(ask): Query<EventsAsk>) -> ApiResult<Response> {
    let nse = state.indices.exchange(crate::bhavcopy::Exch::Nse).ok_or_else(|| ApiError::bad_request("NSE's stocks are not read here"))?;
    let rows = delivery_rows(nse, &ask.market);
    Ok(daily_json(serde_json::to_vec(&rows).map_err(|e| ApiError::bad_request(e.to_string()))?.into()))
}

/// A stock's delivery as `/api/delivery` answers it: `[ms of the day's UTC midnight, percent, shares]`,
/// oldest first; none for a market that is no NSE stock, or a day NSE has not given.
pub(crate) fn delivery_rows(nse: &crate::bhavcopy::Bhavcopy, market: &str) -> Vec<[f64; 3]> {
    let symbol = market.strip_prefix("index:").unwrap_or(market);
    let days = nse.stock_of(symbol).and_then(|s| nse.delivery_of(&s.ticker)).unwrap_or_default();
    days.iter().map(|&(day, pct, qty)| [(day * DAY) as f64, pct, qty]).collect()
}

#[derive(Deserialize)]
pub struct FilingsAsk {
    /// A stock as the page names it (`index:M_M_NS`, `index:VEEFIN_BO`).
    market: Option<String>,
    category: Option<String>,
    days: Option<i64>,
    /// Stocks the page follows (the holdings it keeps), comma separated: followed on screener.in a few days.
    follow: Option<String>,
}

/// Stocks a page names to follow, at most.
const FOLLOW_ASKED_MOST: usize = 100;

/// Which filings stand (true) once BSE's copies of NSE's go: a BSE filing goes for an NSE
/// filing of the same company (`market_of`) and kind within two hours, the nearest, each NSE
/// filing standing for one BSE copy at most: two orders won the same afternoon, one of them
/// missing from NSE's list, are not both taken for the one NSE has.
fn bse_copies(list: &[crate::filings::Filing], market_of: impl Fn(&crate::filings::Filing) -> Option<String>) -> Vec<bool> {
    let markets: Vec<Option<String>> = list.iter().map(&market_of).collect();
    let mut nse: HashMap<(&str, &'static str), Vec<usize>> = HashMap::new();
    for (j, f) in list.iter().enumerate().filter(|(_, f)| f.exchange == "NSE") {
        if let Some(m) = &markets[j] {
            nse.entry((m.as_str(), f.category)).or_default().push(j);
        }
    }
    // Every BSE filing with each NSE filing it may copy, the nearest pairs first.
    let mut pairs: Vec<(i64, usize, usize)> = Vec::new();
    for (i, f) in list.iter().enumerate().filter(|(_, f)| f.exchange != "NSE") {
        let Some(m) = &markets[i] else { continue };
        for &j in nse.get(&(m.as_str(), f.category)).into_iter().flatten() {
            let apart = (list[j].at - f.at).abs();
            if apart <= 2 * 3_600_000 {
                pairs.push((apart, i, j));
            }
        }
    }
    pairs.sort();
    let mut keep = vec![true; list.len()];
    let mut used = std::collections::HashSet::new();
    for (_, i, j) in pairs {
        if keep[i] && used.insert(j) {
            keep[i] = false;
        }
    }
    keep
}

impl Indices {
    /// A listed stock's splits, bonuses and consolidations (splits.rs).
    pub(crate) fn actions_of(&self, symbol: &str) -> Option<crate::splits::Actions> {
        self.stocks.iter().find_map(|s| s.splits_of(symbol))
    }

    /// A listed stock's daily closes, `index:` and all before its symbol or not: none for any other market.
    pub(crate) fn closes_of(&self, market: &str) -> Vec<(i64, f64)> {
        let symbol = market.strip_prefix("index:").unwrap_or(market);
        self.stocks.iter().find(|s| s.stock_of(symbol).is_some()).map(|s| s.daily_closes(symbol)).unwrap_or_default()
    }

    pub(crate) fn exchange(&self, e: crate::bhavcopy::Exch) -> Option<&Arc<Bhavcopy>> {
        self.stocks.iter().find(|s| s.exchange() == e)
    }

    /// NSE's stocks, when the server reads them: the live planner's shortlist and turnover.
    pub fn nse_stocks(&self) -> Option<Arc<Bhavcopy>> {
        self.exchange(crate::bhavcopy::Exch::Nse).cloned()
    }

    /// A listed stock's or NSE index's days, oldest first, the broker's older ones joined before
    /// NSE's: for the owner's own figures.
    pub(crate) fn days_of(&self, symbol: &str) -> Vec<tradoor_core::Candle> {
        let Some(stocks) = self.stock(symbol) else { return Vec::new() };
        match crate::dhan_daily::handle().filter(|_| Self::joins_older(stocks)) {
            Some(o) => stocks.bars_joined(symbol, Interval::D1, None, None, usize::MAX, &o),
            None => stocks.bars(symbol, Interval::D1, None, None, usize::MAX),
        }
    }

    /// A screen's export rows (screen_export.rs), for the owner: an NSE stock's
    /// days joined with the broker's older ones, its figures as kept (never read now).
    pub(crate) fn screen_export(&self, exchange: &str, screen: &str) -> Result<Value, ApiError> {
        let exch = crate::bhavcopy::Exch::parse(exchange).ok_or_else(|| ApiError::bad_request("no such exchange: nse or bse"))?;
        let stocks = self.exchange(exch).cloned().ok_or_else(|| ApiError::bad_request("this server does not read that exchange's Bhavcopy (TRADOOR_BHAVCOPY)"))?;
        let screens = stocks.screens().ok_or_else(|| ApiError::bad_request("the screens are not built yet: the history is still being read"))?;
        let health = stocks.health().unwrap_or_default();
        let older = crate::dhan_daily::handle().filter(|_| Self::joins_older(&stocks));
        let nse = self.exchange(crate::bhavcopy::Exch::Nse).cloned();
        let days_of = |symbol: &str| match &older {
            Some(o) => stocks.bars_joined(symbol, Interval::D1, None, None, usize::MAX, o),
            None => stocks.bars(symbol, Interval::D1, None, None, usize::MAX),
        };
        // NSE's ticker for a stock (a BSE listing by its ISIN): the financials are kept by it.
        let fin_of = |symbol: &str, ticker: &str| {
            let reader = self.financials.as_ref()?;
            let nse = nse.as_ref()?;
            let ticker = if Arc::ptr_eq(nse, &stocks) { ticker.to_string() } else { nse.stock_of(&nse.symbol_of_isin(&stocks.stock_of(symbol)?.isin)?)?.ticker };
            crate::financials::fundamentals_of(&reader.kept(&ticker)?)
        };
        crate::screen_export::assemble(&screens, &health, screen, days_of, fin_of)
    }

    /// Each filing's stock as the page names it: NSE's where the company is
    /// listed there, else BSE's. A filing the company made on both exchanges
    /// within two hours, of one kind, is kept once, as NSE's.
    fn place(&self, mut list: Vec<crate::filings::Filing>) -> Vec<crate::filings::Filing> {
        use crate::bhavcopy::Exch;
        let empty = (HashMap::new(), HashMap::new(), HashMap::new());
        let (nse_isin, _, nse_ticker) = self.exchange(Exch::Nse).map(|b| b.maps()).unwrap_or_else(|| empty.clone());
        let (_, bse_code, _) = self.exchange(Exch::Bse).map(|b| b.maps()).unwrap_or_else(|| empty.clone());
        let bse = self.exchange(Exch::Bse);
        for f in &mut list {
            f.market = match f.exchange {
                "NSE" => nse_ticker.get(&f.symbol).map(|s| format!("index:{s}")),
                _ => bse_code.get(&f.symbol).map(|bo| {
                    let isin = bse.and_then(|b| b.stock_of(bo)).map(|s| s.isin).unwrap_or_default();
                    nse_isin.get(&isin).map_or_else(|| format!("index:{bo}"), |ns| format!("index:{ns}"))
                }),
            };
        }
        list.sort_by(|a, b| b.at.cmp(&a.at));
        let keep = bse_copies(&list, |f| f.market.clone());
        let mut keep = keep.into_iter();
        list.retain(|_| keep.next().unwrap_or(true));
        list
    }

    /// The BSE scrip code of a company, by its ISIN.
    fn bse_code_of(&self, isin: &str) -> Option<String> {
        let bse = self.exchange(crate::bhavcopy::Exch::Bse)?;
        bse.stock_of(&bse.symbol_of_isin(isin)?)?.code
    }

    /// One company's filings on both exchanges, newest first, and what an
    /// exchange that did not answer said: one exchange's filings stand alone.
    async fn company_filings(&self, market: &str) -> anyhow::Result<(Vec<crate::filings::Filing>, Vec<String>)> {
        use crate::bhavcopy::Exch;
        let filings = self.filings.clone().ok_or_else(|| anyhow!("announcements are read with NSE's stocks (TRADOOR_BHAVCOPY=nse)"))?;
        let symbol = market.strip_prefix("index:").unwrap_or(market);
        let (nse, bse) = (self.exchange(Exch::Nse), self.exchange(Exch::Bse));
        // The company's NSE ticker and BSE scrip code, whichever exchange's stock it is, by its ISIN.
        let own = nse.and_then(|b| b.stock_of(symbol)).or_else(|| bse.and_then(|b| b.stock_of(symbol))).ok_or_else(|| anyhow!("{symbol} is no stock listed here"))?;
        let nse_stock = nse.and_then(|b| b.symbol_of_isin(&own.isin)).and_then(|s| nse.and_then(|b| b.stock_of(&s)));
        let bse_stock = bse.and_then(|b| b.symbol_of_isin(&own.isin)).and_then(|s| bse.and_then(|b| b.stock_of(&s)));
        // BSE first, always: every NSE stock is listed there too. Its scrip code from the BSE
        // stocks built here, else BSE's own list of securities, by ISIN or ticker.
        let ticker = nse_stock.as_ref().map_or(own.ticker.clone(), |n| n.ticker.clone());
        let code = bse_stock.as_ref().and_then(|b| b.code.clone()).or_else(|| filings.bse_code(&own.isin, &ticker));
        let mut list = Vec::new();
        let mut notes = Vec::new();
        let mut answered = false;
        if let Some(code) = code {
            match filings.company_bse(&code).await {
                Ok(l) => {
                    answered = true;
                    list.extend(l);
                }
                Err(e) => notes.push(format!("BSE did not answer: {e:#}")),
            }
        } else {
            notes.push("no BSE scrip code is known for it yet".to_string());
        }
        // NSE besides, while it answers the server; it is left alone for hours once it turns it away.
        let mut nse_answered = false;
        if nse_stock.is_some() && filings.nse_open() {
            match filings.company(&ticker).await {
                Ok(l) => {
                    answered = true;
                    nse_answered = true;
                    list.extend(l);
                }
                Err(e) => tracing::info!(error = format!("{e:#}"), "NSE's announcements: BSE's stand alone"),
            }
        }
        // Neither exchange's list of it: screener.in's (its latest few, kept as they are read).
        if !nse_answered {
            match (&nse_stock, &bse_stock) {
                (Some(n), _) => filings.screener_fresh(market, &n.ticker, "NSE", n.name.clone()).await,
                (None, Some(b)) => {
                    if let Some(code) = b.code.clone() {
                        filings.screener_fresh(market, &code, "BSE", b.name.clone()).await;
                        let mut kept = filings.screener_bse(&code);
                        // BSE's own, from its feed, kept day by day.
                        kept.extend(filings.saved_bse(&code));
                        answered |= !kept.is_empty() || filings.bse_feed_live();
                        list.extend(kept);
                    }
                }
                _ => {}
            }
        }
        // What was kept of it: NSE's days and its RSS feed's items, saved as they came.
        if let Some(n) = &nse_stock {
            let saved = filings.saved(&n.ticker);
            if !saved.is_empty() || filings.feed_live() {
                answered = true;
            }
            // Older ones from NSE's daily announcements files (its PR zips, kept from 2018):
            // their day only, no hour or PDF; one the feed has for that day stands instead.
            let had: std::collections::HashSet<(i64, String)> = saved.iter().map(|f| ((f.at + crate::filings::IST).div_euclid(DAY), f.subject.to_ascii_lowercase())).collect();
            let archived = nse.map(|b| b.announcements_of(&n.ticker)).unwrap_or_default();
            if !archived.is_empty() {
                answered = true;
            }
            let company = n.name.clone().unwrap_or_else(|| n.ticker.clone());
            for (day, subject, text) in archived {
                if had.contains(&(day, subject.to_ascii_lowercase())) {
                    continue;
                }
                list.push(crate::filings::Filing {
                    symbol: n.ticker.clone(),
                    exchange: "NSE",
                    market: None,
                    company: company.clone(),
                    // Noon in Mumbai: the files give the day only.
                    at: day * DAY + 12 * HOUR - crate::filings::IST,
                    category: crate::filings::category_of(&subject, &text),
                    subject,
                    text,
                    link: None,
                    source: None,
                });
            }
            list.extend(saved);
        }
        if !answered && !notes.is_empty() {
            return Err(anyhow!(notes.join("; ")));
        }
        let notes = if answered { Vec::new() } else { notes };
        Ok((self.place(crate::filings::dedup(list)), notes))
    }
}

/// `GET /api/filings?market=index:RVNL_NS`: one company's announcements on NSE
/// and BSE, newest first; with no market, every company's of the last `days`
/// (7 by default), of one `category` (`order`, `results`…) where named. See filings.rs.
pub async fn filings(State(state): State<AppState>, headers: HeaderMap, Query(ask): Query<FilingsAsk>) -> ApiResult<Response> {
    let filings = state.indices.filings.clone().ok_or_else(|| ApiError::bad_request("announcements are read with NSE's stocks (TRADOOR_BHAVCOPY=nse)"))?;
    // The filings are public; which companies screener.in is read for is not: that set is the
    // owner's holdings, positions, plan and watchlists. So the market-wide list carries
    // screener.in's items, and `follow` names companies to it, for the owner only.
    let owner = matches!(crate::brokers::caller_of(&state, &headers).await.0, crate::brokers::Caller::Owner);
    let (list, notes) = match ask.market.as_deref() {
        Some(m) => state.indices.company_filings(m).await.map_err(|e| ApiError::bad_request(format!("{e:#}")))?,
        None => {
            // The page's holdings, followed on screener.in for a few days: listed stocks only.
            if let (true, Some(follow)) = (owner, ask.follow.as_deref()) {
                let store = filings.screener();
                for m in follow.split(',').map(str::trim).filter(|m| m.starts_with("index:") && m.len() <= 40).take(FOLLOW_ASKED_MOST) {
                    if state.indices.stocks.iter().any(|b| b.stock_of(&m["index:".len()..]).is_some()) {
                        store.pin(m, tradoor_store::now_ms());
                    }
                }
            }
            let category = ask.category.as_deref().filter(|c| !c.is_empty() && *c != "all");
            let days = ask.days.unwrap_or(7).clamp(1, 90);
            let mut list = filings.recent(category, days, 5000, owner);
            // The days NSE's daily announcements files hold that the feed did not: the feed
            // began today, the files go back years. One the feed has for that day stands instead.
            if let Some(nse) = state.indices.exchange(crate::bhavcopy::Exch::Nse) {
                let had: std::collections::HashSet<(String, i64, String)> = list.iter().filter(|f| f.exchange == "NSE").map(|f| (f.symbol.clone(), (f.at + crate::filings::IST).div_euclid(DAY), f.subject.to_ascii_lowercase())).collect();
                let from = (tradoor_store::now_ms() + crate::filings::IST).div_euclid(DAY) - days;
                for (ticker, name, day, subject, text) in nse.announcements_since(from) {
                    if had.contains(&(ticker.clone(), day, subject.to_ascii_lowercase())) {
                        continue;
                    }
                    let kind = crate::filings::category_of(&subject, &text);
                    if category.is_some_and(|c| c != kind) {
                        continue;
                    }
                    list.push(crate::filings::Filing { company: name.unwrap_or_else(|| ticker.clone()), symbol: ticker, exchange: "NSE", market: None, at: day * DAY + 12 * HOUR - crate::filings::IST, category: kind, subject, text, link: None, source: None });
                }
                list.sort_by(|a, b| b.at.cmp(&a.at));
                list.truncate(5000);
            }
            (state.indices.place(list), Vec::new())
        }
    };
    // Where the announcements come from now: the exchanges, or (while they turn the server away) screener.in.
    let (nse_refusing, bse_refusing) = filings.refusing();
    // And how the exchanges' RSS feeds fare (filing_feeds.rs): `bse_rss_ok`, `nse_rss_ok`, when each last answered.
    let mut sources = serde_json::json!({ "nse_refusing": nse_refusing, "bse_refusing": bse_refusing, "screener_followed": filings.screener().followed_len(), "screener_open": filings.screener_open() });
    if let Some(o) = sources.as_object_mut() {
        o.extend(filings.feed_sources());
    }
    let body = serde_json::to_vec(&serde_json::json!({ "filings": list, "notes": notes, "sources": sources })).map_err(|e| ApiError::bad_request(e.to_string()))?;
    // Private: the owner's answer differs from anyone else's (screener.in's items, see above).
    Ok(([(header::CONTENT_TYPE, "application/json"), (header::CACHE_CONTROL, "private, max-age=120")], Bytes::from(body)).into_response())
}

#[derive(Deserialize)]
pub struct EventsAsk {
    market: String,
}

/// Older bars (BSE's) before newer (NSE's from `first`), `limit` of them: the first
/// `limit` where the ask had a start, else the last.
fn join_older(mut older: Vec<tradoor_core::Candle>, newer: Vec<tradoor_core::Candle>, first: i64, from_start: bool, limit: usize) -> Vec<tradoor_core::Candle> {
    older.retain(|c| c.open_time < first);
    older.extend(newer);
    if from_start {
        older.truncate(limit);
    } else {
        let cut = older.len().saturating_sub(limit);
        older.drain(..cut);
    }
    older
}

/// A split, bonus or rights issue in words, from the factor older prices were scaled by.
fn action_words(f: f64) -> (String, String) {
    let n = 1.0 / f;
    let near = |v: f64| (v - v.round()).abs() < 0.03;
    if f < 1.0 && near(n) && n.round() >= 2.0 {
        let k = n.round() as i64;
        (format!("1:{} bonus or 1-for-{k} split", k - 1), format!("Prices before it are scaled by {f:.4}: the same holding is now {k} shares for each one."))
    } else if f < 1.0 && near(n * 2.0) {
        let (a, b) = ((n * 2.0).round() as i64, 2);
        (format!("{}:{b} bonus or split", a - b), format!("Prices before it are scaled by {f:.4}."))
    } else if f < 1.0 && f > 0.85 {
        ("Rights issue or other adjustment".into(), format!("NSE adjusted the previous close; prices before it are scaled by {f:.4}."))
    } else if f > 1.0 && near(f) {
        (format!("{}-for-1 consolidation", f.round() as i64), format!("Prices before it are scaled by {f:.2}."))
    } else {
        ("Corporate action".into(), format!("Prices before it are scaled by {f:.4}."))
    }
}

/// `GET /api/chart-events?market=index:RVNL_NS`: what a stock's chart marks,
/// oldest first: its splits, bonuses and rights from the Bhavcopy, and its
/// orders, results, board meetings and dividends from the announcements, each
/// on the day it fell (in Mumbai), with what it was.
pub async fn chart_events(State(state): State<AppState>, Query(ask): Query<EventsAsk>) -> ApiResult<Response> {
    let symbol = ask.market.strip_prefix("index:").unwrap_or(&ask.market);
    let stock = state.indices.stocks.iter().find_map(|s| s.stock_of(symbol)).ok_or_else(|| ApiError::bad_request("no such stock"))?;
    // Corporate actions by ex-date: NSE's, from its daily PR files kept here; else BSE's.
    let nse = state.indices.exchange(crate::bhavcopy::Exch::Nse);
    let nse_ticker = nse.and_then(|b| b.symbol_of_isin(&stock.isin)).and_then(|s| nse.and_then(|b| b.stock_of(&s))).map(|s| s.ticker);
    let mut listed: Vec<crate::filings::Action> = nse_ticker.as_deref().and_then(|t| nse.map(|b| b.actions_of(t))).unwrap_or_default().into_iter().map(|(day, purpose)| crate::filings::Action { day, kind: crate::filings::action_kind(&purpose), purpose }).collect();
    let filings_reader = state.indices.filings.clone();
    let code = state.indices.bse_code_of(&stock.isin).or_else(|| filings_reader.as_ref().and_then(|f| f.bse_code(&stock.isin, &stock.ticker)));
    if let (true, Some(filings), Some(code)) = (listed.is_empty(), filings_reader, code) {
        match filings.actions_bse(&code).await {
            Ok(a) => listed = a,
            Err(e) => tracing::warn!(error = format!("{e:#}"), "reading BSE's corporate actions"),
        }
    }
    // Those NSE's feed of corporate actions gave lately, where the files have none of that kind within a few days.
    if let (Some(f), Some(t)) = (state.indices.filings.as_ref(), nse_ticker.as_deref()) {
        for a in f.feed_actions(t) {
            if !listed.iter().any(|l| l.kind == a.kind && (l.day - a.day).abs() <= 3) {
                listed.push(a);
            }
        }
    }
    let mut events: Vec<Value> = listed
        .iter()
        .filter(|a| matches!(a.kind, "dividend" | "bonus" | "split" | "rights"))
        .map(|a| serde_json::json!({ "at": a.day * DAY, "kind": match a.kind { "dividend" => "dividend", "bonus" => "bonus", _ => "split" }, "title": format!("Ex-date: {}", a.purpose), "text": "", "link": Value::Null }))
        .collect();
    // A split or bonus read from the prices, where BSE lists none within a few days of it: BSE's words say more.
    for &(day, f) in &stock.actions {
        if listed.iter().any(|a| matches!(a.kind, "bonus" | "split" | "rights") && (a.day - day).abs() <= 5) {
            continue;
        }
        let (title, text) = action_words(f);
        events.push(serde_json::json!({ "at": day * DAY, "kind": "split", "title": title, "text": text, "link": Value::Null }));
    }
    // Announcements as well where they can be read; the actions stand without them. A dividend is
    // marked on its ex-date above, so its announcement is left to the Announcements panel.
    // One mark a kind a day: the same filing comes from NSE's feed, its daily file and BSE, and
    // a company often files an order twice (its PDF and its XBRL); the mark lists each once.
    let company = state.indices.company_filings(&ask.market).await.map(|(list, _)| list).unwrap_or_default();
    events.extend(day_marks(company.iter().filter(|f| matches!(f.category, "order" | "results" | "board") || (f.category == "dividend" && listed.is_empty()))));
    // Bulk and block deals, a mark a day: who bought and sold, the largest first.
    if let Some(nse) = state.indices.exchange(crate::bhavcopy::Exch::Nse) {
        if let Some(t) = nse.stock_of(symbol).map(|s| s.ticker) {
            let mut by_day: std::collections::BTreeMap<i64, Vec<crate::bhavcopy::Deal>> = std::collections::BTreeMap::new();
            for d in nse.deals(Some(&t), 0) {
                by_day.entry(d.day).or_default().push(d);
            }
            for (day, list) in by_day {
                let crore = |d: &crate::bhavcopy::Deal| d.qty * d.price / 1e7;
                let (bought, sold): (f64, f64) = list.iter().fold((0.0, 0.0), |(b, s), d| if d.buy { (b + crore(d), s) } else { (b, s + crore(d)) });
                let text = list.iter().map(|d| format!("• {} {} {:.0} shares at {:.2} ({} deal, ₹{:.1} Cr)", if d.buy { "BUY" } else { "SELL" }, d.client, d.qty, d.price, d.kind, crore(d))).collect::<Vec<_>>().join("\n");
                events.push(serde_json::json!({ "at": day * DAY, "kind": "deal", "title": format!("Bulk/block deals: bought ₹{bought:.1} Cr, sold ₹{sold:.1} Cr"), "text": text, "link": Value::Null, "exchange": "NSE" }));
            }
        }
    }
    // A results day a quarter (results_days.rs): NSE's board meetings, else the results filings, else
    // a clear volume spike marked as an estimate; each with its price reaction, the close before
    // it to the close the day after. A results filing on another day is a mark without one.
    let store = state.indices.stocks.iter().find(|b| b.stock_of(symbol).is_some());
    let closes = store.map(|b| b.daily_closes(symbol)).unwrap_or_default();
    let volumes: Vec<(i64, f64)> = store.map(|b| b.bars(symbol, Interval::D1, None, None, 1500)).unwrap_or_default().iter().map(|c| (c.open_time.div_euclid(DAY), c.volume)).collect();
    // Read off the runtime's threads: the first read after new files goes through every kept one.
    let meetings = match (nse, nse_ticker.clone()) {
        (Some(b), Some(t)) => {
            let b = b.clone();
            tokio::task::spawn_blocking(move || b.results_meetings_of(&t)).await.unwrap_or_default()
        }
        _ => Vec::new(),
    };
    let today = (tradoor_store::now_ms() + crate::filings::IST).div_euclid(DAY);
    results_marks(&mut events, &meetings, &company, &volumes, &closes, today);
    events.sort_by_key(|e| e["at"].as_i64().unwrap_or(0));
    let body = serde_json::to_vec(&serde_json::json!({ "events": events })).map_err(|e| ApiError::bad_request(e.to_string()))?;
    Ok(([(header::CONTENT_TYPE, "application/json"), (header::CACHE_CONTROL, "public, max-age=600")], Bytes::from(body)).into_response())
}

/// Each quarter's results day (results_days.rs) on the chart's marks: its reaction, and
/// whether it is an estimate, on the results mark of its day, or a mark of its own.
fn results_marks(events: &mut Vec<Value>, meetings: &[crate::bhavcopy::ResultsMeeting], company: &[crate::filings::Filing], volumes: &[(i64, f64)], closes: &[(i64, f64)], today: i64) {
    use crate::results_days as rd;
    let meetings: Vec<rd::Candidate> = meetings.iter().map(|m| rd::Candidate { day: m.day, listed: Some(m.listed), text: m.purpose.clone() }).collect();
    let filings: Vec<rd::Candidate> = company
        .iter()
        .filter(|f| rd::is_results_filing(f.category, &f.subject, &f.text))
        .map(|f| rd::Candidate { day: (f.at + crate::filings::IST).div_euclid(DAY), listed: None, text: format!("{} {}", f.subject, f.text) })
        .collect();
    for r in rd::merged(rd::real_days(&meetings, &filings, today), volumes, today) {
        let at = r.day * DAY;
        let i = match events.iter().position(|e| e["kind"] == "results" && e["at"].as_i64() == Some(at)) {
            Some(i) => i,
            None => {
                let title = if r.estimated { format!("Results day (est.): {} quarter", rd::quarter_name(r.quarter)) } else { format!("Results: {} quarter", rd::quarter_name(r.quarter)) };
                let exchange = if r.source == "nse-board-meeting" { Value::from("NSE") } else { Value::Null };
                events.push(serde_json::json!({ "at": at, "kind": "results", "title": title, "text": r.note, "link": Value::Null, "exchange": exchange }));
                events.len() - 1
            }
        };
        let e = &mut events[i];
        e["quarter"] = Value::from(rd::quarter_name(r.quarter));
        e["estimated"] = Value::from(r.estimated);
        e["source"] = Value::from(r.source);
        if let Some(x) = reaction(closes, r.day) {
            e["reaction"] = serde_json::json!((x * 10.0).round() / 10.0);
        }
    }
}

/// The move around a day, in percent: the last close before it to the close of the
/// first trading day after it (results come out in the evening as often as not).
fn reaction(closes: &[(i64, f64)], day: i64) -> Option<f64> {
    let i = closes.partition_point(|c| c.0 < day);
    let before = closes.get(i.checked_sub(1)?)?.1;
    let after = closes.iter().skip(i).find(|c| c.0 > day)?.1;
    (before > 0.0).then(|| (after / before - 1.0) * 100.0)
}

/// Filings as chart marks, one a kind a day (Mumbai's): the first's subject, then
/// each distinct filing of the day once, under the first's link.
fn day_marks<'a>(list: impl Iterator<Item = &'a crate::filings::Filing>) -> Vec<Value> {
    let mut order: Vec<(i64, &'static str)> = Vec::new();
    let mut by: HashMap<(i64, &'static str), (Vec<&'a crate::filings::Filing>, std::collections::HashSet<String>)> = HashMap::new();
    for f in list {
        let key = ((f.at + crate::filings::IST).div_euclid(DAY), f.category);
        let entry = by.entry(key).or_insert_with(|| {
            order.push(key);
            (Vec::new(), std::collections::HashSet::new())
        });
        // The same filing again, whichever source: its words without case, spaces or `-XBRL`.
        let words: String = format!("{} {}", f.subject.replace("-XBRL", ""), f.text).to_ascii_lowercase().chars().filter(|c| c.is_ascii_alphanumeric()).collect();
        if entry.1.insert(words) {
            entry.0.push(f);
        }
    }
    order
        .into_iter()
        .map(|key| {
            let (fs, _) = &by[&key];
            let first = fs[0];
            let text = if fs.len() == 1 { first.text.clone() } else { fs.iter().map(|f| if f.text.is_empty() { format!("• {}", f.subject) } else { format!("• {}: {}", f.subject, f.text) }).collect::<Vec<_>>().join("\n") };
            let title = if fs.len() == 1 { first.subject.clone() } else { format!("{} (+{} more)", first.subject, fs.len() - 1) };
            let link = fs.iter().find_map(|f| f.link.clone());
            serde_json::json!({ "at": key.0 * DAY, "kind": key.1, "title": title, "text": text, "link": link, "exchange": first.exchange })
        })
        .collect()
}

#[cfg(test)]
mod event_tests {
    #[test]
    fn one_nse_filing_stands_for_one_bse_copy() {
        let f = |exchange: &'static str, at: i64, category: &'static str| crate::filings::Filing { symbol: "X".into(), exchange, market: Some("index:X_NS".into()), company: "X Ltd".into(), at, subject: "s".into(), text: String::new(), link: None, category, source: None };
        let h = 3_600_000;
        // NSE has one order; BSE has it (30 minutes on) and a second (90 minutes on), and a result.
        let list = vec![f("BSE", 90 * h / 60, "order"), f("BSE", h / 2, "order"), f("BSE", h / 2, "results"), f("NSE", 0, "order")];
        assert_eq!(super::bse_copies(&list, |f| f.market.clone()), [true, false, true, true], "the nearer copy goes; the second order and the result stand");
        // None within two hours: BSE's stands.
        let list = vec![f("BSE", 3 * h, "order"), f("NSE", 0, "order")];
        assert_eq!(super::bse_copies(&list, |f| f.market.clone()), [true, true]);
    }

    #[test]
    fn bse_history_runs_on_into_nse() {
        let c = |t: i64| tradoor_core::Candle { open_time: t, open: 1.0, high: 1.0, low: 1.0, close: t as f64, volume: 1.0, quote_volume: None, taker_buy: None };
        let bse = vec![c(1), c(2), c(3), c(4)];
        let nse = vec![c(4), c(5), c(6)];
        let times = |v: Vec<tradoor_core::Candle>| v.iter().map(|x| x.open_time).collect::<Vec<_>>();
        assert_eq!(times(super::join_older(bse.clone(), nse.clone(), 4, false, 10)), [1, 2, 3, 4, 5, 6], "BSE's day 4 left to NSE");
        assert_eq!(times(super::join_older(bse.clone(), nse.clone(), 4, false, 4)), [3, 4, 5, 6], "the latest four");
        assert_eq!(times(super::join_older(bse, nse, 4, true, 4)), [1, 2, 3, 4], "from the start, the first four");
    }

    #[test]
    fn results_reaction_spans_the_day() {
        let closes = [(10, 100.0), (11, 102.0), (12, 110.0), (14, 108.0)];
        assert_eq!(super::reaction(&closes, 11).map(|r| r.round()), Some(10.0), "100 before, 110 the day after");
        assert_eq!(super::reaction(&closes, 13).map(|r| (r * 10.0).round()), Some(-18.0), "a holiday: 110 before, 108 after");
        assert_eq!(super::reaction(&closes, 14), None, "no day after yet");
    }

    #[test]
    fn a_day_s_filings_are_one_mark() {
        let f = |at: i64, cat: &'static str, subject: &str, text: &str, ex: &'static str| crate::filings::Filing { symbol: "X".into(), exchange: ex, market: None, company: "X".into(), at, subject: subject.into(), text: text.into(), link: None, category: cat, source: None };
        let day = 20_000 * super::DAY;
        let list = [
            f(day + 3_600_000, "order", "Bagging/Receiving of orders/contracts", "Order from NTPC", "NSE"),
            f(day + 3_700_000, "order", "Bagging/Receiving of orders/contracts-XBRL", "Order from NTPC", "NSE"),
            f(day + 4_000_000, "order", "Bagging/Receiving of Orders/Contracts", "order from ntpc", "BSE"),
            f(day + 5_000_000, "order", "Bagging/Receiving of orders/contracts", "Second order from Railways", "NSE"),
            f(day + 5_000_000, "board", "Board Meeting Intimation", "Results on Friday", "NSE"),
        ];
        let marks = super::day_marks(list.iter());
        assert_eq!(marks.len(), 2, "one order mark, one board mark");
        assert_eq!(marks[0]["title"], "Bagging/Receiving of orders/contracts (+1 more)");
        assert!(marks[0]["text"].as_str().unwrap().contains("Railways"));
    }

    #[test]
    fn results_marks_a_quarter_each_real_before_estimated() {
        use tradoor_core::time::days_from_civil as d;
        let day = super::DAY;
        // MARINE as the server holds it: no results filings (NSE's API refused, screener.in's newest five
        // are orders), NSE's board meeting of 12 Nov 2024 from the 31 Oct file, and a volume spike on 9 Aug 2024.
        let meetings = [crate::bhavcopy::ResultsMeeting { listed: d(2024, 10, 31), day: d(2024, 11, 12), purpose: "Financial Results To consider and approve the Unaudited financial results for the period ended September 30, 2024".into() }];
        let order = crate::filings::Filing { symbol: "MARINE".into(), exchange: "NSE", market: None, company: "Marine".into(), at: d(2024, 12, 10) * day, subject: "Bagging/Receiving of orders/contracts".into(), text: String::new(), link: None, category: "order", source: Some("screener") };
        let weekdays: Vec<i64> = (d(2024, 5, 1)..=d(2024, 12, 31)).filter(|x| (x + 3).rem_euclid(7) < 5).collect();
        let volumes: Vec<(i64, f64)> = weekdays.iter().map(|&x| (x, if x == d(2024, 8, 9) { 600.0 } else { 100.0 })).collect();
        let closes: Vec<(i64, f64)> = weekdays.iter().map(|&x| (x, if x < d(2024, 8, 9) { 200.0 } else if x <= d(2024, 11, 12) { 220.0 } else { 198.0 })).collect();
        let mut events = super::day_marks([order].iter());
        super::results_marks(&mut events, &meetings, &[], &volumes, &closes, d(2025, 1, 1));
        let results: Vec<&serde_json::Value> = events.iter().filter(|e| e["kind"] == "results").collect();
        assert_eq!(results.len(), 2, "{results:?}");
        let aug = results.iter().find(|e| e["at"] == d(2024, 8, 9) * day).unwrap();
        assert_eq!((aug["estimated"].as_bool(), aug["quarter"].as_str(), aug["reaction"].as_f64()), (Some(true), Some("Jun 2024"), Some(10.0)));
        assert!(aug["title"].as_str().unwrap().contains("(est.)"));
        let nov = results.iter().find(|e| e["at"] == d(2024, 11, 12) * day).unwrap();
        assert_eq!((nov["estimated"].as_bool(), nov["source"].as_str(), nov["reaction"].as_f64()), (Some(false), Some("nse-board-meeting"), Some(-10.0)));
        assert_eq!(nov["title"], "Results: Sep 2024 quarter");
        // A results filing on the day takes the reaction; one on another day stays a mark without one.
        let filed = |at: i64, subject: &str| crate::filings::Filing { symbol: "MARINE".into(), exchange: "NSE", market: None, company: "Marine".into(), at, subject: subject.into(), text: String::new(), link: None, category: "results", source: None };
        let list = [filed(d(2024, 11, 12) * day + 10 * 3_600_000, "Financial Result Updates"), filed(d(2024, 11, 20) * day, "Financial results: period ended 30-Sep-2024")];
        let mut events = super::day_marks(list.iter());
        super::results_marks(&mut events, &meetings, &list, &volumes, &closes, d(2025, 1, 1));
        let with: Vec<i64> = events.iter().filter(|e| e.get("reaction").is_some()).map(|e| e["at"].as_i64().unwrap() / day).collect();
        assert_eq!(with, [d(2024, 11, 12), d(2024, 8, 9)]);
        assert_eq!(events.iter().filter(|e| e["kind"] == "results").count(), 3);
    }

    #[test]
    fn actions_read_as_words() {
        assert_eq!(super::action_words(0.5).0, "1:1 bonus or 1-for-2 split");
        assert_eq!(super::action_words(0.1).0, "1:9 bonus or 1-for-10 split");
        assert_eq!(super::action_words(0.4).0, "3:2 bonus or split");
        assert_eq!(super::action_words(0.97).0, "Rights issue or other adjustment");
        assert_eq!(super::action_words(10.0).0, "10-for-1 consolidation");
    }
}

/// `GET /api/isins`: each listed stock's symbol here by its ISIN, NSE's and BSE's: for a
/// broker's file read in the browser, whose old names (a company renamed since) are only
/// found by ISIN. Public, and the whole list, so the server is not told which are asked for.
pub async fn isins(State(state): State<AppState>) -> Response {
    let of = |exch| state.indices.exchange(exch).map(|b| b.maps().0).unwrap_or_default();
    let body = serde_json::json!({ "nse": of(crate::bhavcopy::Exch::Nse), "bse": of(crate::bhavcopy::Exch::Bse) });
    ([(header::CONTENT_TYPE, "application/json"), (header::CACHE_CONTROL, "public, max-age=3600")], body.to_string()).into_response()
}

/// `GET /api/sectors?exchange=nse`: every sector's, industry's and theme's day (sectors.rs).
pub async fn sectors(State(state): State<AppState>, Query(ask): Query<ExchangeAsk>, headers: HeaderMap) -> ApiResult<Response> {
    let stocks = stocks_of(&state, &ask)?;
    let body = stocks.sectors().ok_or_else(|| ApiError::bad_request("the sectors are not built yet: the history is still being read"))?;
    Ok(or_eod(&state, &headers, ask.live(), stocks.exchange(), What::Sectors, daily_json(body)).await)
}

#[cfg(test)]
mod intraday_tests {
    use super::*;
    use crate::intraday::{Adjust, Daily, Intraday};
    use tradoor_core::Candle;

    struct Temp(std::path::PathBuf);

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// A store holding RELIANCE's 5m session of 2026-12-09 at 200 and 2026-12-10 at 100, a two-for-one split between.
    fn fixture() -> (Temp, Arc<Intraday>) {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("tradoor-indices-intraday-{}-{}-{n}", std::process::id(), now_ms()));
        let store = Intraday::with_adjust(&root, Adjust::Auto);
        for (day, close) in [("2026-12-09", 200.0), ("2026-12-10", 100.0)] {
            let open = parse_iso(day).unwrap() + crate::intraday::NSE_ANCHOR;
            let bars: Vec<Candle> = (0..75).map(|i| Candle { open_time: open + i * 5 * MINUTE, open: close, high: close, low: close, close, volume: 10.0, quote_volume: None, taker_buy: None }).collect();
            store.write("RELIANCE_NS", Interval::M5, &bars).unwrap();
        }
        (Temp(root), store)
    }

    fn split() -> Daily {
        let day = parse_iso("2026-12-10").unwrap().div_euclid(DAY);
        Daily { actions: vec![(day, 0.5)], closes: HashMap::from([(day - 1, 100.0), (day, 100.0)]) }
    }

    fn rows(body: Bytes) -> Vec<Vec<f64>> {
        serde_json::from_slice(&body).unwrap()
    }

    #[test]
    fn an_account_gets_hours_from_09_15_split_adjusted() {
        let (_tmp, store) = fixture();
        let body = intraday_answer(&store, true, "RELIANCE_NS", "1h", None, None, 500, split).unwrap().unwrap();
        let bars = rows(body);
        assert_eq!(bars.len(), 14);
        assert_eq!(bars[0][0] as i64, parse_iso("2026-12-09T03:45Z").unwrap(), "09:15 IST");
        assert_eq!(bars[1][0] as i64, parse_iso("2026-12-09T04:45Z").unwrap());
        assert_eq!(bars[0][4], 100.0, "the day before the split is halved");
        assert_eq!(bars[0][5], 240.0, "and its volume doubled");
        assert_eq!(bars[7][4], 100.0);
        let fifteen = rows(intraday_answer(&store, true, "RELIANCE_NS", "15m", Some(parse_iso("2026-12-10T00:00Z").unwrap()), None, 2, split).unwrap().unwrap());
        assert_eq!(fifteen.iter().map(|r| r[0] as i64).collect::<Vec<_>>(), [parse_iso("2026-12-10T03:45Z").unwrap(), parse_iso("2026-12-10T04:00Z").unwrap()]);
    }

    #[test]
    fn the_live_day_replaces_or_follows_the_bhavcopy_days() {
        let day = |t: i64, c: f64| tradoor_core::Candle { open_time: t, open: 10.0, high: 12.0, low: 9.0, close: c, volume: 1234.4, quote_volume: None, taker_buy: None };
        let rows = Bytes::from(serde_json::to_vec(&serde_json::json!([[0.0, 1, 2, 0.5, 1.5, 10], [86_400_000.0, 1.5, 2, 1, 1.8, 20]])).unwrap());
        let read = |b: Bytes| serde_json::from_slice::<Value>(&b).unwrap();
        // Today's bhavcopy is not in yet: the live day after yesterday's.
        assert_eq!(read(splice_day(&rows, &day(2 * 86_400_000, 11.111))), serde_json::json!([[86_400_000.0, 1.5, 2, 1, 1.8, 20], [172_800_000.0, 10.0, 12.0, 9.0, 11.11, 1234.0]]));
        // It is: its official row stands, the live day never replaces it.
        assert_eq!(read(splice_day(&rows, &day(86_400_000, 11.0))), read(rows.clone()));
        // A live day older than the bhavcopy's last: left as it was.
        assert_eq!(read(splice_day(&rows, &day(0, 11.0))), read(rows.clone()));
    }

    #[test]
    fn intraday_is_for_accounts_only() {
        let (_tmp, store) = fixture();
        let refused = intraday_answer(&store, false, "RELIANCE_NS", "5m", None, None, 500, Daily::default).unwrap_err();
        assert_eq!(refused.0, axum::http::StatusCode::UNAUTHORIZED);
        assert_eq!(intraday_answer(&store, false, "NIFTY_50_NSEI", "1m", None, None, 500, Daily::default).unwrap_err().0, axum::http::StatusCode::UNAUTHORIZED);
    }

    #[test]
    fn none_kept_is_empty() {
        let (_tmp, store) = fixture();
        assert_eq!(intraday_answer(&store, true, "TCS_NS", "5m", None, None, 500, Daily::default).unwrap().unwrap().as_ref(), b"[]");
    }

    #[test]
    fn days_and_other_markets_keep_the_daily_path() {
        let (_tmp, store) = fixture();
        let never = || -> Daily { panic!("the daily path reads no actions here") };
        for interval in ["1d", "1w", "1M", "2d", "30s"] {
            assert!(intraday_answer(&store, false, "RELIANCE_NS", interval, None, None, 500, never).unwrap().is_none(), "{interval}");
        }
        for symbol in ["RELIANCE_BO", "SEC_BANKS_SX", "TOTAL2", "VIX"] {
            assert!(intraday_answer(&store, false, symbol, "5m", None, None, 500, never).unwrap().is_none(), "{symbol}");
        }
    }
}
