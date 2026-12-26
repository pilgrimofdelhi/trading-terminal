//! tradoor-server — the small API next to the static files.
//!
//! It serves the market catalogue, drawings and workspaces, and (in development)
//! the candle partitions and the built web app. Market data does not normally
//! pass through it: the browser streams from the exchanges directly and reads
//! history as static files, which nginx and the CDN serve in production. The one
//! exception is the relay (`relay.rs`), which a browser falls back to only when
//! its network blocks the exchanges' names.

mod account;
mod alert_watch;
mod alerts;
mod announce;
mod promos;
mod api;
mod catalog;
mod circuit;
mod discord;
mod dns;
mod drives;
mod drawings;
mod econ;
mod edgelab;
mod favourites;
mod flow;
mod footprint;
mod heatmap;
mod heatmap_history;
mod footprint_history;
mod footprint_lighter;
mod seconds;
mod settled;
mod ihsg;
mod bhavcopy;
mod broker_account;
mod brokers;
mod screens;
mod screen_export;
mod screener_news;
mod sector_season;
mod sectors;
mod filings;
mod filing_feeds;
mod financials;
mod import;
mod hl_liquidations;
mod inflate;
mod indices;
mod index_futures;
mod intraday;
mod intraday_backfill;
mod dhan_daily;
mod dhan_eod;
mod journal;
mod limits;
mod liq_map;
mod depth;
mod live;
mod live_market;
mod live_ws;
mod local;
mod messenger;
mod mtf;
mod notify;
mod liquidations;
mod long_short;
mod open_interest;
mod archive;
mod funding;
mod history_import;
mod presence;
mod push;
mod quality;
mod scripts;
mod username;
mod regime;
mod results_days;
mod relay;
mod replay;
mod rule_watch;
mod rvol;
mod trade;
mod research;
mod session;
mod signals;
mod splits;
mod telegram;
mod trades;
mod tradebook;
mod training;
mod vol;
mod winner_study;
mod workspaces;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Context;
use clap::{Parser, Subcommand};
use tradoor_store::{DataDir, Db};
use tradoor_venues::binance;

#[derive(Parser)]
#[command(about = "Stonky API server")]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
    #[arg(long, env = "DATABASE_URL", global = true, hide_env_values = true)]
    database_url: Option<String>,
    #[arg(long, env = "TRADOOR_DATA_DIR", default_value = "./data", global = true)]
    data_dir: PathBuf,
    #[arg(long, env = "TRADOOR_BIND", default_value = "127.0.0.1:8080")]
    bind: SocketAddr,
    /// Serve the built web app from here as well (development and single-box setups).
    #[arg(long, env = "TRADOOR_WEB_DIR")]
    web_dir: Option<PathBuf>,
    #[arg(long, env = "BINANCE_SPOT_REST", default_value = binance::SPOT_REST)]
    binance_spot_rest: String,
    /// Tickers whose liquidations are kept for 24 hours, gathered from every
    /// perpetual exchange. An empty list turns the collection off.
    #[arg(long, env = "TRADOOR_LIQUIDATIONS", default_value = "BTCUSDT,ETHUSDT,SOLUSDT,XAUUSDT", value_delimiter = ',')]
    liquidations: Vec<String>,
    /// Coins whose open interest is recorded from the start; a chart asking for
    /// another adds it. An empty list turns the recording off.
    #[arg(long, env = "TRADOOR_OPEN_INTEREST", default_value = "BTC,ETH,SOL,XAU", value_delimiter = ',')]
    open_interest: Vec<String>,
    /// The crypto exchanges' background work Stonky inherited from Tradoor:
    /// liquidations, open interest, funding, long/short, flow, footprint, the
    /// order book heatmap and its archive, the Signal screener, training, and
    /// the server-side watchers of crypto price, rule and script alerts. On by
    /// default; `false` starts none of it, for a server that follows Indian
    /// stocks only (no sockets to Binance and the rest, no disk spent on their
    /// recordings). Their pages then show what was recorded before, or nothing.
    /// NSE/BSE work (bhavcopy, Dhan, alerts on an index, which the page
    /// watches) is not touched by it.
    #[arg(long, env = "TRADOOR_CRYPTO", action = clap::ArgAction::Set, default_value_t = true, value_parser = clap::builder::BoolishValueParser::new(), num_args = 0..=1, default_missing_value = "true")]
    crypto: bool,
    /// A Telegram bot's token (from @BotFather), for alerts sent to a chat.
    /// Without it the Telegram section of Settings says it is not set up.
    #[arg(long, env = "TRADOOR_TELEGRAM_TOKEN", default_value = "", hide_env_values = true)]
    telegram_token: String,
    /// A Discord bot (discord.com/developers): its token, the application's
    /// client id and secret, and the server readers are added to so the bot may
    /// write to them. Without all four the Discord section says it is not set up.
    #[arg(long, env = "TRADOOR_DISCORD_TOKEN", default_value = "", hide_env_values = true)]
    discord_token: String,
    #[arg(long, env = "TRADOOR_DISCORD_CLIENT_ID", default_value = "")]
    discord_client_id: String,
    #[arg(long, env = "TRADOOR_DISCORD_CLIENT_SECRET", default_value = "", hide_env_values = true)]
    discord_client_secret: String,
    #[arg(long, env = "TRADOOR_DISCORD_GUILD_ID", default_value = "")]
    discord_guild_id: String,
    /// The site's address (https://your-domain), for the link in a Telegram
    /// message that opens its chart. Without it the messages carry none.
    #[arg(long, env = "TRADOOR_SITE_URL", default_value = "")]
    site_url: String,
    /// Footprint history to read from Binance's archive of every trade, as
    /// market@first-day — binance-perp:BTCUSDT@2026-01-01 — a month at a time.
    /// Empty reads none: the history is then what the server recorded itself.
    #[arg(long, env = "TRADOOR_FOOTPRINT_HISTORY", default_value = "", value_delimiter = ',')]
    footprint_history: Vec<String>,
    /// A key of 32 characters or more opens the owner's status page
    /// (/online.html): readers on screen, Telegram accounts, the server's state.
    /// Without one the page has nothing to read.
    #[arg(long, env = "TRADOOR_ADMIN_KEY", default_value = "", hide_env_values = true)]
    admin_key: String,
    /// Local mode: a server of one's own, with no Telegram or Discord bot to
    /// sign in through. It keeps one account, its owner's, and answers nobody
    /// else: browsers on this machine sign in to it at once (see local.rs).
    #[arg(long, env = "TRADOOR_LOCAL_MODE", action = clap::ArgAction::Set, default_value_t = false, value_parser = clap::builder::BoolishValueParser::new(), num_args = 0..=1, default_missing_value = "true")]
    local_mode: bool,
    /// In local mode, the password other devices sign in with: 12 characters
    /// or more. Without it only the machine the server runs on gets in.
    #[arg(long, env = "TRADOOR_LOCAL_PASSWORD", default_value = "", hide_env_values = true)]
    local_password: String,
    /// Indian stocks from the exchanges' end-of-day files: `nse`, `bse` or
    /// `nse,bse`. Empty reads none. For personal use: see bhavcopy.rs.
    #[arg(long, env = "TRADOOR_BHAVCOPY", default_value = "")]
    bhavcopy: String,
    /// The first day of the bhavcopy history fetched, YYYY-MM-DD.
    #[arg(long, env = "TRADOOR_BHAVCOPY_FROM", default_value = "2018-01-01")]
    bhavcopy_from: String,
    /// A Dhan account's client id, for NSE's live ticks and intraday history.
    /// Without it no broker is set up and NSE's stocks stay end-of-day.
    #[arg(long, env = "TRADOOR_DHAN_CLIENT_ID", default_value = "", hide_env_values = true)]
    dhan_client_id: String,
    /// Dhan's access token (it lasts a day). One pasted in Settings is saved
    /// in the secrets folder and used while it runs out later than this one.
    #[arg(long, env = "TRADOOR_DHAN_ACCESS_TOKEN", default_value = "", hide_env_values = true)]
    dhan_access_token: String,
    /// Where secrets (the broker's saved token) are kept: never served. By
    /// default `{data-dir}/secrets`, inside the data volume so they outlive a
    /// container, outside every folder `/data` serves.
    #[arg(long, env = "TRADOOR_SECRETS_DIR")]
    secrets_dir: Option<PathBuf>,
    /// Renew Dhan's access token automatically before it runs out (while the
    /// server runs); `false` turns it off.
    #[arg(long, env = "TRADOOR_DHAN_AUTO_RENEW", default_value = "true")]
    dhan_auto_renew: String,
    /// The server owner's account id (Settings → Account), who alone may set
    /// the broker's token and upload the MTF list. Not needed in local mode,
    /// whose one account is the owner; without it elsewhere nobody may.
    #[arg(long, env = "TRADOOR_OWNER", default_value = "")]
    owner: String,
    /// Markets streamed live from the broker at once, at most.
    #[arg(long, env = "TRADOOR_LIVE_MAX", default_value_t = live::DEFAULT_MAX)]
    live_max: usize,
    /// NSE stocks, by turnover, whose intraday history is downloaded
    /// overnight: empty or 0 (the default) for every stock the bhavcopy lists.
    #[arg(long, env = "TRADOOR_INTRADAY_UNIVERSE", default_value = "", value_parser = intraday_backfill::parse_universe)]
    intraday_universe: usize,
    /// Calendar days of NSE's 5m bars downloaded: empty or 0 (the default) for
    /// all the broker has (Dhan's begin in April 2017).
    #[arg(long, env = "TRADOOR_INTRADAY_DEPTH_DAYS", default_value = "", value_parser = intraday_backfill::parse_depth)]
    intraday_depth_days: i64,
}

#[derive(Subcommand)]
enum Command {
    /// Run the HTTP server (the default).
    Serve,
    /// Import drawings exported from rsalianto (JSON lines; see scripts/export-rsalianto-drawings.sh).
    ImportDrawings {
        file: PathBuf,
        /// The browser id they go to (Settings → Browser id); without it they are nobody's until adopted.
        #[arg(long, default_value = "")]
        owner: String,
    },
    /// Give the drawings and workspace that have no owner — everything from
    /// before browsers had ids — to one browser id (Settings → Browser id).
    Adopt { owner: String },
    /// Replay the screener's four-hour rules over a long history of the coins
    /// it screens and write each pattern, with what was known at its entry and
    /// the bars after, as JSON lines (see research.rs). Needs no database.
    SignalResearch {
        out: PathBuf,
        #[arg(long, default_value_t = signals::COINS)]
        coins: usize,
        /// Four-hour bars read per coin: 3000 is some five hundred days.
        #[arg(long, default_value_t = 3000)]
        bars: usize,
    },
    /// History from before the recording, once (see history_import.rs). Needs no database.
    #[command(subcommand)]
    ImportHistory(ImportStep),
}

#[derive(Subcommand)]
enum ImportStep {
    /// Fetch the coins' history into a folder; the API key in TRADOOR_HISTORY_KEY.
    Fetch {
        #[arg(long, value_delimiter = ',', default_value = "BTC,ETH,SOL,XAU")]
        coins: Vec<String>,
        #[arg(long)]
        out: PathBuf,
    },
    /// Add a fetched folder under the history this server keeps in --data-dir.
    Merge { from: PathBuf },
}

/// Connections for the requests readers make, and how long one of their queries may run.
const REQUEST_CONNECTIONS: usize = 24;
const REQUEST_STATEMENT_MS: u64 = 20_000;
/// Connections for the recorders and watchers working in the background.
const WORK_CONNECTIONS: usize = 12;

/// A pool of `size` connections to Postgres. Whoever asks for one waits ten
/// seconds at most and then fails, as a statement does past `statement_ms`: the
/// defaults were two connections a core and no limit on either, and with three
/// hundred readers at once every request waited behind the one before it until
/// none was answered at all.
fn pool(url: &str, size: usize, statement_ms: Option<u64>) -> anyhow::Result<deadpool_postgres::Pool> {
    let secs = |s| Some(std::time::Duration::from_secs(s));
    deadpool_postgres::Config {
        url: Some(url.to_string()),
        // A transaction left open cannot hold its connection either.
        options: statement_ms.map(|ms| format!("-c statement_timeout={ms} -c idle_in_transaction_session_timeout={}", 3 * ms)),
        pool: Some(deadpool_postgres::PoolConfig { max_size: size, timeouts: deadpool_postgres::Timeouts { wait: secs(10), create: secs(10), recycle: secs(5) }, ..Default::default() }),
        ..Default::default()
    }
    .create_pool(Some(deadpool_postgres::Runtime::Tokio1), tokio_postgres::NoTls)
    .context("creating the connection pool")
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // Huge pages off for this process: with the host's THP "always", every malloc
    // arena ends up wholly resident in 2 MB pages (~950 MB held for far less in use).
    #[cfg(target_os = "linux")]
    unsafe {
        libc::prctl(libc::PR_SET_THP_DISABLE, 1, 0, 0, 0);
    }
    {
        use tracing_subscriber::layer::SubscriberExt;
        use tracing_subscriber::util::SubscriberInitExt;
        tracing_subscriber::fmt().with_target(false).finish().with(log_filter()).init();
    }
    // This process's share of every exchange's allowance: see tradoor_limits.
    tradoor_limits::init(tradoor_limits::Role::Server);
    let cli = Cli::parse();
    match &cli.command {
        Some(Command::ImportHistory(ImportStep::Fetch { coins, out })) => return history_import::fetch(coins, out).await,
        Some(Command::ImportHistory(ImportStep::Merge { from })) => return history_import::merge(from, &cli.data_dir),
        _ => {}
    }
    if let Some(Command::SignalResearch { out, coins, bars }) = &cli.command {
        return research::run(cli.binance_spot_rest.clone(), out, *coins, *bars).await;
    }
    let database_url = cli.database_url.clone().context("DATABASE_URL is required")?;

    // Migrations run on a dedicated connection before the pool opens, so every
    // pooled connection starts on the current schema.
    let mut db = Db::connect(&database_url).await.context("connecting to Postgres")?;
    db.migrate().await?;

    let pool = pool(&database_url, REQUEST_CONNECTIONS, Some(REQUEST_STATEMENT_MS))?;

    match cli.command.unwrap_or(Command::Serve) {
        Command::ImportDrawings { file, owner } => {
            if !owner.is_empty() && !api::valid_owner(&owner) {
                anyhow::bail!("--owner must be a browser id: 16 to 64 letters, digits and dashes");
            }
            import::run(&pool, &file, &owner).await
        }
        Command::SignalResearch { .. } | Command::ImportHistory(_) => unreachable!("run before the database"),
        Command::Adopt { owner } => {
            if !api::valid_owner(&owner) {
                anyhow::bail!("a browser id is 16 to 64 letters, digits and dashes — copy it from Settings");
            }
            let client = pool.get().await?;
            let drawings = client.execute("UPDATE drawing SET owner = $1 WHERE owner = ''", &[&owner]).await?;
            // The browser's own workspace, if it saved one, stays; the old shared one is dropped then.
            let workspaces = client.execute("UPDATE workspace w SET owner = $1 WHERE owner = '' AND NOT EXISTS (SELECT 1 FROM workspace o WHERE o.owner = $1 AND o.id = w.id)", &[&owner]).await?;
            tracing::info!(drawings, workspaces, owner = api::short_owner(&owner), "adopted");
            Ok(())
        }
        Command::Serve => {
            if !cli.crypto {
                tracing::info!("TRADOOR_CRYPTO=false: the crypto exchanges' recorders, screener and alert watchers are not started");
            }
            let tickers: Vec<String> = crypto_list(cli.crypto, &cli.liquidations);
            if let Some(bad) = tickers.iter().find(|t| !liquidations::is_ticker(t)) {
                anyhow::bail!("TRADOOR_LIQUIDATIONS: {bad:?} is not a ticker — write them like BTCUSDT,ETHUSDT");
            }
            let doh = dns::Doh::new()?;
            let coins: Vec<String> = crypto_list(cli.crypto, &cli.open_interest);
            if let Some(bad) = coins.iter().find(|c| open_interest::Coin::parse(c).is_none()) {
                anyhow::bail!("TRADOOR_OPEN_INTEREST: {bad:?} is not a coin — write them like BTC,ETH,1000PEPE");
            }
            // Background work has connections of its own, so a burst of readers and a
            // recorder's writes never wait on each other; its queries may run long.
            let work = self::pool(&database_url, WORK_CONNECTIONS, None)?;
            let open_interest = if coins.is_empty() { None } else { Some(open_interest::Recorder::start(work.clone(), coins, &doh).await?) };
            let funding = match &open_interest {
                Some(oi) => Some(funding::Recorder::start(work.clone(), oi.clone(), &doh)?),
                None => None,
            };
            let archive = Arc::new(archive::Archive::new(&cli.data_dir));
            archive::start(work.clone(), archive.clone());
            let long_short = match &open_interest {
                Some(oi) => Some(long_short::Recorder::start(work.clone(), oi.clone(), archive.clone(), &doh)?),
                None => None,
            };
            let token = cli.telegram_token.trim().to_string();
            let sessions = session::Sessions::load(pool.clone()).await?;
            let announcements = announce::Board::load(pool.clone()).await?;
            let promos = promos::Promos::load(pool.clone()).await?;
            let messenger = messenger::Messenger::load(pool.clone()).await?;
            let local = if cli.local_mode {
                let local = local::Local::start(&pool, &sessions, cli.local_password.trim(), &cli.secrets_dir.clone().unwrap_or_else(|| cli.data_dir.join(tradoor_brokers::config::DEFAULT_SECRETS))).await.context("starting local mode")?;
                if local.has_password() {
                    tracing::info!("local mode: browsers here and elsewhere sign in with the password");
                } else if cli.bind.ip().is_loopback() {
                    tracing::info!(addr = %cli.bind, "local mode: browsers on this machine sign in at once");
                } else {
                    tracing::warn!(addr = %cli.bind, "local mode with no TRADOOR_LOCAL_PASSWORD: only browsers on this machine can sign in, other devices are refused");
                }
                Some(Arc::new(local))
            } else {
                None
            };
            let telegram = if token.is_empty() { None } else { Some(telegram::Telegram::start(pool.clone(), token, &doh, sessions.clone())?) };
            let discord_keys = [&cli.discord_token, &cli.discord_client_id, &cli.discord_client_secret, &cli.discord_guild_id].map(|k| k.trim().to_string());
            let discord = if discord_keys.iter().any(|k| k.is_empty()) {
                None
            } else {
                let [token, client_id, secret, guild] = discord_keys;
                Some(discord::Discord::start(pool.clone(), token, client_id, secret, guild, &doh)?)
            };
            // Web push needs no keys of anyone's: a server that cannot start it still serves.
            let push = match push::Push::start(pool.clone(), &doh, Some(cli.site_url.trim()).filter(|s| !s.is_empty())).await {
                Ok(push) => Some(push),
                Err(e) => {
                    tracing::warn!(error = %e, "web push not started");
                    None
                }
            };
            let notify = notify::Notifier::new(telegram.clone(), discord.clone(), push.clone());
            let catalog = Arc::new(catalog::Catalog::new(cli.binance_spot_rest.clone(), &doh)?);
            let mut bhavcopy = Vec::new();
            let mut wanted: Vec<bhavcopy::Exch> = Vec::new();
            for name in cli.bhavcopy.split(',').map(str::trim).filter(|n| !n.is_empty()) {
                let exch = bhavcopy::Exch::parse(name).ok_or_else(|| anyhow::anyhow!("TRADOOR_BHAVCOPY: {name} is not read; nse and bse are"))?;
                wanted.push(exch);
                // NSE's indices come with its stocks.
                if exch == bhavcopy::Exch::Nse {
                    wanted.push(bhavcopy::Exch::NseIndex);
                }
            }
            wanted.dedup();
            for exch in wanted {
                let b = Arc::new(bhavcopy::Bhavcopy::open(&cli.data_dir, exch, &cli.bhavcopy_from)?);
                b.start(&doh)?;
                bhavcopy.push(b);
            }
            // NSE's screens and RS read a company's BSE days before it listed on NSE.
            if let (Some(nse), Some(bse)) = (bhavcopy.iter().find(|b| b.exchange() == bhavcopy::Exch::Nse), bhavcopy.iter().find(|b| b.exchange() == bhavcopy::Exch::Bse)) {
                nse.set_older(bse.clone());
                bse.set_newer(nse);
            }
            // Company announcements come with NSE's stocks.
            let filings = if bhavcopy.iter().any(|b| b.exchange() == bhavcopy::Exch::Nse) { Some(filings::Filings::start(&cli.data_dir, &doh, bhavcopy.iter().find(|b| b.exchange() == bhavcopy::Exch::Nse).cloned(), bhavcopy.iter().find(|b| b.exchange() == bhavcopy::Exch::Bse).cloned())?) } else { None };
            // Each NSE company's financials, read slowly from screener.in (financials.rs).
            let financials = match bhavcopy.iter().find(|b| b.exchange() == bhavcopy::Exch::Nse) {
                Some(nse) => Some(financials::Financials::start(&cli.data_dir, &doh, nse.clone(), filings.as_ref().map(|f| f.screener()))?),
                None => None,
            };
            // The announcements read from screener.in go through its queue (screener_news.rs).
            if let (Some(f), Some(q)) = (&filings, &financials) {
                f.attach_screener_queue(q.clone());
            }
            let screener_news = filings.clone();
            let indices = indices::Indices::start(pool.clone(), &doh, &cli.data_dir, bhavcopy, filings, financials)?;
            catalog.list_indices(indices.clone());
            catalog.keep_fresh();
            let econ = econ::Calendar::start(&doh)?;
            if cli.crypto {
                alert_watch::start(work.clone(), doh.clone(), catalog.clone(), notify.clone());
                rule_watch::start(work.clone(), &doh, catalog.clone(), notify.clone());
            }
            let flow = cli.crypto.then(|| flow::Flow::start(work.clone(), doh.clone(), catalog.clone(), notify.clone()));
            if cli.crypto {
                footprint::Footprint::start(work.clone(), doh.clone(), catalog.clone());
            }
            // The files of what was recorded stay readable either way.
            settled::start(work.clone(), &cli.data_dir);
            if cli.crypto {
                heatmap::Heatmap::start(work.clone(), doh.clone());
                heatmap_history::start(work.clone(), doh.clone());
            }
            // Its hours are rolled up from minutes already recorded either way; the archive is read only with crypto on.
            let history: Vec<String> = crypto_list(cli.crypto, &cli.footprint_history);
            footprint_history::start(work.clone(), &doh, cli.data_dir.join("footprint-archive"), history)?;
            let site = Some(cli.site_url.trim().to_string()).filter(|s| !s.is_empty());
            if cli.crypto {
                signals::start(work.clone(), &doh, catalog.clone(), notify.clone(), site);
            }
            let training = training::Live::new();
            if cli.crypto {
                training::start(work.clone(), doh.clone(), training.clone());
            }
            let presence = presence::Presence::start(&cli.admin_key, work.clone());
            let liq_map = if open_interest.is_some() { Some(liq_map::LiqMap::new(&doh, DataDir::new(&cli.data_dir))?) } else { None };
            // A broker only when its client id was given: without one the server runs as before.
            let secrets = cli.secrets_dir.clone().unwrap_or_else(|| cli.data_dir.join(tradoor_brokers::config::DEFAULT_SECRETS));
            if let Err(e) = tradoor_brokers::config::private_dir(&secrets) {
                tracing::warn!(error = %e, dir = %secrets.display(), "the secrets folder could not be made");
            }
            let dhan = tradoor_brokers::DhanConfig::new(&cli.dhan_client_id, &cli.dhan_access_token, &cli.data_dir).map(|c| c.with_urls(tradoor_brokers::DhanUrls::from_env()).with_secrets_dir(&secrets).with_auto_renew(tradoor_brokers::config::flag_on(Some(&cli.dhan_auto_renew))));
            let brokers = brokers::Brokers::new(dhan, &cli.data_dir, Some(cli.owner.clone()));
            brokers.spawn_renewal();
            brokers.spawn_token_check();
            let intraday = intraday::Intraday::open(&cli.data_dir);
            // Replay mode (development only, `TRADOOR_REPLAY`): past bars as the feed, on a clock of their own.
            let replay = replay::Replay::from_env()?;
            if let Some(r) = &replay {
                r.seed_store(&intraday);
            }
            let live = match &replay {
                Some(r) => live::LiveHub::start_with(r.broker.clone(), &brokers, &intraday, &indices, work.clone(), notify.clone(), cli.live_max, r.now_fn()),
                None => live::LiveHub::start(&brokers, &intraday, &indices, work.clone(), notify.clone(), cli.live_max),
            };
            intraday_backfill::start(&brokers, &intraday, &indices, &cli.data_dir, cli.intraday_universe, cli.intraday_depth_days);
            // The followed companies' announcements from screener.in, kept fresh (screener_news.rs).
            if let Some(f) = screener_news.clone() {
                screener_news::start(f, indices.clone(), work.clone(), live.clone());
            }
            // Today's NSE bars from Dhan's quotes after the close, ahead of NSE's evening file (provisional).
            dhan_eod::start(&brokers, &indices);
            // The day so far, read live from Dhan while the owner's page asks (in memory only).
            live_market::start(&brokers, &indices);
            // NIFTY/BANKNIFTY/SENSEX/BANKEX futures and BANKEX: their daily bars and search entries, from the broker.
            index_futures::start(&brokers, live.clone());
            let rvol = match &replay {
                Some(r) => rvol::Rvol::start_with(live.clone(), &intraday, &brokers.clock, &cli.data_dir, r.now_fn()),
                None => rvol::Rvol::start(live.clone(), &intraday, &brokers.clock, &cli.data_dir),
            };
            {
                let indices = indices.clone();
                rvol.set_actions(Arc::new(move |symbol: &str| indices.daily_of(symbol)));
            }
            let account = broker_account::AccountSync::start(&brokers, live.clone(), &cli.data_dir);
            let mtf = mtf::Mtf::open(&cli.data_dir, &doh);
            // Phase C: paper trading only; its orders go to its own PaperBroker.
            let server_info = trade::ServerInfo { indices: indices.clone(), intraday: intraday.clone(), mtf: mtf.clone(), rvol: rvol.clone() };
            let trade = match &replay {
                // A timer of 50 ms: a market minute is 0.2 s at the default speed.
                Some(r) => trade::start_with(&cli.data_dir, live.clone(), Arc::new(replay::ReplayInfo { replay: r.clone(), server: server_info }), &brokers.clock, r.now_fn(), std::time::Duration::from_millis(50)),
                None => trade::start(&cli.data_dir, live.clone(), server_info, &brokers.clock),
            };
            if let Some(r) = &replay {
                r.start(live.clone());
            }
            // NSE's order book heatmap: Dhan's depth feeds, recorded under {data}/depth (private).
            let depth = depth::DepthBook::start(&brokers, live.clone(), &cli.data_dir);
            // The automatic trade journal: built from the paper journal and Dhan's trade book, under {data}/journal (private).
            let auto_journal = journal::auto::AutoJournal::start(&cli.data_dir, intraday.clone());
            // Edge Lab: backtests over the stores, its runs under {data}/edgelab (private).
            let (edgelab, winner_study) = {
                let (data, intraday, indices_for_listing, indices_for_actions) = (cli.data_dir.clone(), intraday.clone(), indices.clone(), indices.clone());
                let listing: edgelab::Listing = Arc::new(move || {
                    indices_for_listing.nse_stocks().map(|b| b.maps().2.into_iter().map(|(ticker, symbol)| (symbol, ticker)).collect()).unwrap_or_default()
                });
                let actions: edgelab::Actions = Arc::new(move |symbol: &str| indices_for_actions.daily_of(symbol));
                let (of_listed, of_gone) = (indices.clone(), indices.clone());
                let companies = Arc::new(edgelab::Companies {
                    listed: Box::new(move || of_listed.nse_stocks().map(|b| b.symbols().into_iter().filter(|s| s.2.starts_with("INE")).map(|s| s.0).collect()).unwrap_or_default()),
                    gone: Box::new(move |cancel| {
                        let gone = of_gone.nse_stocks().map(|b| b.gone(cancel)).unwrap_or_default();
                        gone.into_iter().map(|(t, b)| (t, b.into_iter().map(|b| tradoor_edgelab::DayBar { day: b.day, open: b.open, high: b.high, low: b.low, close: b.close, volume: b.volume }).collect())).collect()
                    }),
                });
                // For the Winners study: a year of delivery, and the days results came out.
                let (of_delivery, of_results) = (indices.clone(), indices.clone());
                let delivery: edgelab::Delivery = Arc::new(move || of_delivery.nse_stocks().map(|b| b.delivery_history()).unwrap_or_default());
                let of_one = indices.clone();
                let one: edgelab::DeliveryOf = Arc::new(move |ticker: &str| of_one.nse_stocks().and_then(|b| b.delivery_of(ticker)).unwrap_or_default());
                let came: edgelab::Came = Arc::new(move |ticker: &str| {
                    let Some(b) = of_results.nse_stocks() else { return Default::default() };
                    results_days::candidates(&b.results_meetings_of(ticker), &b.announcements_of(ticker))
                });
                let sources: edgelab::Sources = Arc::new(move || Arc::new(edgelab::ServerSource::new(&data, intraday.clone(), &listing, actions.clone()).with_companies(companies.clone()).with_delivery(delivery.clone()).with_delivery_of(one.clone()).with_results(came.clone())) as Arc<dyn tradoor_edgelab::DataSource>);
                let (trade_settings, charges_path) = (trade.clone(), cli.data_dir.join("journal").join("charges.json"));
                let defaults: edgelab::Defaults = Arc::new(move || tradoor_edgelab::RunConfig { settings: trade_settings.settings(), charges: journal::auto::charges::read(&charges_path), ..tradoor_edgelab::RunConfig::default() });
                let lab = edgelab::EdgeLab::open(&cli.data_dir, sources.clone(), defaults);
                let study = winner_study::WinnerStudy::open(&cli.data_dir, sources, lab.clone());
                // Paper tracking goes on when a day's own files, the stocks' and the indices', are built.
                let of_settled = indices.clone();
                let settled: edgelab::tracking::Settled = Arc::new(move || {
                    let of = |e| of_settled.exchange(e).and_then(|b| b.settled());
                    let (stocks, index) = (of(bhavcopy::Exch::Nse)?, of(bhavcopy::Exch::NseIndex)?);
                    Some(([stocks.0, index.0], stocks.1.min(index.1)))
                });
                lab.tracks.follow(settled, brokers.clock.clone());
                (lab, study)
            };
            // Volatility forecasts after each daily build, under {data}/vol (private).
            let vol = {
                let (data, intraday, indices_for_listing, indices_for_actions, indices_for_newest) = (cli.data_dir.clone(), intraday.clone(), indices.clone(), indices.clone(), indices.clone());
                let listing: edgelab::Listing = Arc::new(move || {
                    indices_for_listing.nse_stocks().map(|b| b.maps().2.into_iter().map(|(ticker, symbol)| (symbol, ticker)).collect()).unwrap_or_default()
                });
                let actions: edgelab::Actions = Arc::new(move |symbol: &str| indices_for_actions.daily_of(symbol));
                let sources: edgelab::Sources = Arc::new(move || Arc::new(edgelab::ServerSource::new(&data, intraday.clone(), &listing, actions.clone())) as Arc<dyn tradoor_edgelab::DataSource>);
                let newest: vol::Newest = Arc::new(move || indices_for_newest.nse_stocks().and_then(|b| b.newest_day()));
                vol::Vol::start(&cli.data_dir, sources, newest, brokers.clock.clone())
            };
            // Setup quality: trained weekly on every screen's lists since 2020, today's hits scored after each build, under {data}/quality (private).
            let quality = {
                let (data, intraday, indices_for_listing, indices_for_actions, indices_for_delivery, indices_for_newest, indices_for_regime) = (cli.data_dir.clone(), intraday.clone(), indices.clone(), indices.clone(), indices.clone(), indices.clone(), indices.clone());
                let listing: edgelab::Listing = Arc::new(move || {
                    indices_for_listing.nse_stocks().map(|b| b.maps().2.into_iter().map(|(ticker, symbol)| (symbol, ticker)).collect()).unwrap_or_default()
                });
                let actions: edgelab::Actions = Arc::new(move |symbol: &str| indices_for_actions.daily_of(symbol));
                let delivery: edgelab::Delivery = Arc::new(move || indices_for_delivery.nse_stocks().map(|b| b.delivery_history()).unwrap_or_default());
                let sources: edgelab::Sources = Arc::new(move || Arc::new(edgelab::ServerSource::new(&data, intraday.clone(), &listing, actions.clone()).with_delivery(delivery.clone())) as Arc<dyn tradoor_edgelab::DataSource>);
                let (trade_settings, charges_path) = (trade.clone(), cli.data_dir.join("journal").join("charges.json"));
                let defaults: edgelab::Defaults = Arc::new(move || tradoor_edgelab::RunConfig { settings: trade_settings.settings(), charges: journal::auto::charges::read(&charges_path), ..tradoor_edgelab::RunConfig::default() });
                let newest: vol::Newest = Arc::new(move || indices_for_newest.nse_stocks().and_then(|b| b.newest_day()));
                let regime: quality::RegimeSource = Arc::new(move || indices_for_regime.nse_stocks().and_then(|b| b.regime()));
                quality::Quality::start(&cli.data_dir, sources, defaults, newest, regime)
            };
            let state = api::AppState {
                vol,
                quality,
                edgelab,
                winner_study,
                depth,
                auto_journal,
                tradebook: tradebook::Tradebook::new(&cli.data_dir),
                stops: tradebook::stops::Stops::new(&cli.data_dir),
                liq_map,
                econ,
                open_interest,
                funding,
                archive,
                long_short,
                flow,
                telegram,
                discord,
                push,
                notify,
                liquidations: (!tickers.is_empty()).then(|| liquidations::Collector::start(work.clone(), tickers, doh.clone())),
                pool,
                work,
                presence,
                data: DataDir::new(&cli.data_dir),
                catalog,
                relay: relay::Relay::new(doh)?,
                limits: Arc::new(limits::Limits::default()),
                indices,
                training,
                sessions,
                announcements,
                promos,
                messenger,
                local,
                brokers,
                live,
                intraday,
                rvol,
                mtf,
                account,
                trade,
                replay,
            };
            let trade_at_exit = state.trade.clone();
            let depth_at_exit = state.depth.clone();
            let app = api::router(state, cli.data_dir.clone(), cli.web_dir.clone());
            let listener = tokio::net::TcpListener::bind(cli.bind).await.with_context(|| format!("binding {}", cli.bind))?;
            tracing::info!(addr = %cli.bind, "listening");
            // Docker stops the container with SIGTERM and kills it ten seconds later;
            // answering at once keeps a deploy's gap to the new server's start-up.
            // Requests in flight get three seconds to finish.
            let (stop, stopped) = tokio::sync::watch::channel(false);
            tokio::spawn(async move {
                shutdown().await;
                tracing::info!("shutting down");
                let _ = stop.send(true);
                // The paper positions and account, written before the process ends.
                trade_at_exit.flush().await;
                // The depth columns not yet written.
                depth_at_exit.flush().await;
            });
            let mut grace = stopped.clone();
            // Local mode tells this machine's browsers by the connection's own address.
            let serve = axum::serve(listener, app.into_make_service_with_connect_info::<SocketAddr>()).with_graceful_shutdown(async move {
                let mut stopped = stopped;
                let _ = stopped.wait_for(|s| *s).await;
            });
            tokio::select! {
                r = serve => r?,
                _ = async {
                    let _ = grace.wait_for(|s| *s).await;
                    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                } => {}
            }
            Ok(())
        }
    }
}

/// A comma list from the command line, trimmed and without empties: none at
/// all while the crypto exchanges' work is off (`TRADOOR_CRYPTO=false`).
fn crypto_list(crypto: bool, list: &[String]) -> Vec<String> {
    if !crypto {
        return Vec::new();
    }
    list.iter().map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect()
}

/// What is logged: INFO and up; the WebSocket and HTTP clients' own logs
/// never below INFO, whatever else changes, as at DEBUG and TRACE they write
/// the URLs they open, and the broker's feed URL carries its token.
fn log_filter() -> tracing_subscriber::filter::Targets {
    use tracing_subscriber::filter::LevelFilter;
    let capped = ["tungstenite", "tokio_tungstenite", "hyper", "hyper_util", "reqwest", "h2"];
    capped.into_iter().fold(tracing_subscriber::filter::Targets::new().with_default(LevelFilter::INFO), |f, target| f.with_target(target, LevelFilter::INFO))
}

/// SIGTERM (docker stop) or Ctrl+C.
async fn shutdown() {
    #[cfg(unix)]
    {
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).expect("SIGTERM handler");
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = term.recv() => {}
        }
    }
    #[cfg(not(unix))]
    let _ = tokio::signal::ctrl_c().await;
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_feed_url_cannot_reach_the_log() {
        use tracing::Level;
        let f = super::log_filter();
        for target in ["tungstenite::handshake::client", "tokio_tungstenite", "hyper_util::client::legacy::connect::http", "reqwest::connect"] {
            assert!(!f.would_enable(target, &Level::DEBUG) && !f.would_enable(target, &Level::TRACE), "{target}");
            assert!(f.would_enable(target, &Level::INFO), "{target}");
        }
        assert!(f.would_enable("tradoor_server::live", &Level::INFO));
    }

    #[test]
    fn the_crypto_work_is_on_unless_turned_off() {
        use clap::Parser;
        let default = super::Cli::try_parse_from(["tradoor"]).unwrap();
        assert!(default.crypto, "on by default: a server runs as it did");
        assert_eq!(super::crypto_list(default.crypto, &default.liquidations), ["BTCUSDT", "ETHUSDT", "SOLUSDT", "XAUUSDT"]);
        assert_eq!(super::crypto_list(default.crypto, &default.open_interest), ["BTC", "ETH", "SOL", "XAU"]);
        for off in ["false", "0", "no", "off"] {
            let cli = super::Cli::try_parse_from(["tradoor", "--crypto", off]).unwrap();
            assert!(!cli.crypto, "{off}");
            assert!(super::crypto_list(cli.crypto, &cli.liquidations).is_empty() && super::crypto_list(cli.crypto, &cli.open_interest).is_empty(), "{off}: no liquidations or open interest recorded");
        }
        assert!(super::Cli::try_parse_from(["tradoor", "--crypto", "true"]).unwrap().crypto);
        assert_eq!(super::crypto_list(true, &[" BTC ".into(), "".into()]), ["BTC"]);
    }

    #[test]
    fn an_empty_intraday_universe_is_all_of_it() {
        use clap::Parser;
        // `${TRADOOR_INTRADAY_UNIVERSE:-}` in compose: set, but empty.
        let all = super::Cli::try_parse_from(["tradoor", "--intraday-universe", ""]).unwrap();
        assert_eq!(all.intraday_universe, 0);
        assert_eq!(super::Cli::try_parse_from(["tradoor", "--intraday-universe", " 1500 "]).unwrap().intraday_universe, 1500);
        assert!(super::Cli::try_parse_from(["tradoor", "--intraday-universe", "lots"]).is_err());
        assert_eq!(all.intraday_depth_days, 0, "all the broker has");
        assert_eq!(super::Cli::try_parse_from(["tradoor", "--intraday-depth-days", "730"]).unwrap().intraday_depth_days, 730);
        assert!(super::Cli::try_parse_from(["tradoor", "--intraday-depth-days", "-3"]).is_err());
    }
}
