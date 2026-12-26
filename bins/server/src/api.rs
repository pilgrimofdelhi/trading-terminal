use std::path::PathBuf;
use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get};
use axum::{Json, Router};
use serde_json::json;
use tower_http::compression::CompressionLayer;
use tower_http::services::{ServeDir, ServeFile};
use tower_http::trace::TraceLayer;
use tradoor_store::DataDir;

use crate::{account, alerts, catalog::Catalog, discord, drawings, econ, favourites, flow, footprint, footprint_history, heatmap, seconds, indices, limits, liquidations, open_interest, relay, notify, push, session, signals, telegram, training, workspaces};

#[derive(Clone)]
pub struct AppState {
    /// Connections for readers' requests.
    pub pool: deadpool_postgres::Pool,
    /// Connections for the work in the background, read here only for the status page.
    pub work: deadpool_postgres::Pool,
    /// Who has the site on screen, for the owner's status page.
    pub presence: Arc<crate::presence::Presence>,
    /// What the owner tells every reader, from the status page.
    pub announcements: Arc<crate::announce::Board>,
    pub promos: Arc<crate::promos::Promos>,
    /// Stonky messenger's room.
    pub messenger: Arc<crate::messenger::Messenger>,
    pub data: DataDir,
    pub catalog: Arc<Catalog>,
    /// Absent when no ticker's liquidations are being kept.
    pub liquidations: Option<Arc<liquidations::Collector>>,
    /// Absent when no coin's open interest is being recorded.
    pub open_interest: Option<Arc<open_interest::Recorder>>,
    /// Where open positions would be liquidated; with open interest only.
    pub liq_map: Option<Arc<crate::liq_map::LiqMap>>,
    /// Absent when open interest is not recorded: funding is weighed by it.
    pub funding: Option<Arc<crate::funding::Recorder>>,
    /// Recorded metrics kept for good in files.
    pub archive: Arc<crate::archive::Archive>,
    pub long_short: Option<Arc<crate::long_short::Recorder>>,
    /// The net taker flow of the markets followed.
    pub flow: Option<Arc<flow::Flow>>,
    /// Absent when no Telegram bot token was given.
    pub telegram: Option<Arc<telegram::Telegram>>,
    /// Absent unless all four Discord keys were given.
    pub discord: Option<Arc<discord::Discord>>,
    /// Absent only when its key could not be read or made.
    pub push: Option<Arc<push::Push>>,
    /// Every place an alert goes; absent when neither bot is set up.
    pub notify: Option<Arc<notify::Notifier>>,
    /// The exchanges' market data, for browsers on networks that block them.
    pub relay: Arc<relay::Relay>,
    /// What one visitor may ask of the server; see `limits`.
    pub limits: Arc<limits::Limits>,
    /// The series this server works out itself.
    pub indices: Arc<indices::Indices>,
    /// Training's live prices, and its engine's nudge.
    pub training: Arc<training::Live>,
    /// Signed-in browsers' sessions, and which ids are accounts'.
    pub sessions: Arc<session::Sessions>,
    /// The US economic calendar, read in the background.
    pub econ: Arc<econ::Calendar>,
    /// Local mode's account and password; absent on a public server.
    pub local: Option<Arc<crate::local::Local>>,
    /// Brokers and their tokens; each absent one is not set up.
    pub brokers: Arc<crate::brokers::Brokers>,
    /// The broker's live feed made into bars; absent with no broker feed.
    pub live: Option<Arc<crate::live::LiveHub>>,
    /// Stored intraday bars of NSE's stocks.
    #[allow(dead_code)] // read from WP7 on
    pub intraday: Arc<crate::intraday::Intraday>,
    /// Time-of-day relative volume of NSE's stocks.
    pub rvol: Arc<crate::rvol::Rvol>,
    /// The broker account, read only; absent when no broker's account is read.
    pub account: Option<Arc<crate::broker_account::AccountSync>>,
    /// Which stocks take margin trading.
    #[allow(dead_code)] // read from WP13 on
    pub mtf: Arc<crate::mtf::Mtf>,
    /// Phase C's paper trading service (`/api/trade/*`, the owner's alone).
    pub trade: Arc<crate::trade::Trade>,
    /// NSE's order book heatmap: Dhan's depth, streamed and recorded (the owner's alone).
    pub depth: Arc<crate::depth::DepthBook>,
    /// Stonky's automatic trade journal (`/api/journal/{trades,stats,export.csv}`, the owner's alone).
    pub auto_journal: Arc<crate::journal::auto::AutoJournal>,
    /// The owner's trades from other brokers' files (`/api/tradebook`).
    pub tradebook: Arc<crate::tradebook::Tradebook>,
    /// The stops the owner plans for what he holds (`/api/stops`): never orders.
    pub stops: Arc<crate::tradebook::stops::Stops>,
    /// Edge Lab's backtests (`/api/edgelab/*`, the owner's alone).
    pub edgelab: Arc<crate::edgelab::EdgeLab>,
    /// The Winner Study module (`/api/winner-study/*`, the owner's alone).
    pub winner_study: Arc<crate::winner_study::WinnerStudy>,
    /// Replay mode's feed and clock (`/api/replay`, the owner's alone); absent unless `TRADOOR_REPLAY` is set.
    pub replay: Option<Arc<crate::replay::Replay>>,
    /// NSE stocks' volatility forecasts (`/api/vol*`, the owner's alone).
    pub vol: Arc<crate::vol::Vol>,
    /// The setup-quality score of the screener's hits (`/api/quality*`, the owner's alone).
    pub quality: Arc<crate::quality::Quality>,
}

/// An error with the status it answers with. The message goes to the client,
/// so it names the field or the rule — never a connection string.
#[derive(Debug)]
pub struct ApiError(pub StatusCode, pub String);

impl ApiError {
    pub fn bad_request(msg: impl Into<String>) -> Self {
        Self(StatusCode::BAD_REQUEST, msg.into())
    }

    pub fn not_found(msg: impl Into<String>) -> Self {
        Self(StatusCode::NOT_FOUND, msg.into())
    }

    pub fn forbidden(msg: impl Into<String>) -> Self {
        Self(StatusCode::FORBIDDEN, msg.into())
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({ "error": self.1 }))).into_response()
    }
}

impl From<tokio_postgres::Error> for ApiError {
    fn from(e: tokio_postgres::Error) -> Self {
        tracing::error!(error = %e, "database");
        Self(StatusCode::INTERNAL_SERVER_ERROR, "database error".into())
    }
}

impl From<anyhow::Error> for ApiError {
    fn from(e: anyhow::Error) -> Self {
        tracing::error!(error = %e, "request");
        Self(StatusCode::SERVICE_UNAVAILABLE, "the server could not do that just now".into())
    }
}

impl From<deadpool_postgres::PoolError> for ApiError {
    fn from(e: deadpool_postgres::PoolError) -> Self {
        tracing::error!(error = %e, "pool");
        Self(StatusCode::SERVICE_UNAVAILABLE, "database unavailable".into())
    }
}

pub type ApiResult<T> = Result<T, ApiError>;

/// The header a browser names itself in: a random id it made and keeps.
pub const OWNER_HEADER: &str = "x-tradoor-owner";

/// Whose drawings and workspace a request is about. Long and random enough to
/// be unguessable: knowing it is what makes them yours.
pub fn owner(headers: &axum::http::HeaderMap) -> ApiResult<String> {
    let id = headers.get(OWNER_HEADER).and_then(|v| v.to_str().ok()).unwrap_or_default();
    if valid_owner(id) {
        Ok(id.to_string())
    } else {
        Err(ApiError::bad_request(format!("{OWNER_HEADER} must be this browser's id: 16 to 64 letters, digits and dashes")))
    }
}

pub fn valid_owner(id: &str) -> bool {
    (16..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// Enough of a browser id to tell two apart in a log, and not enough to be one:
/// the whole of it is the only key to that browser's drawings, alerts and
/// Telegram chats, and a log is read by more eyes than a database is.
pub fn short_owner(id: &str) -> &str {
    id.get(..8).unwrap_or(id)
}

pub fn router(state: AppState, data_dir: PathBuf, web_dir: Option<PathBuf>) -> Router {
    let who = state.clone();
    let auth: crate::trade::api::Auth = Arc::new(move |headers: HeaderMap| {
        let state = who.clone();
        Box::pin(async move { crate::brokers::caller_of(&state, &headers).await })
    });
    let trade = crate::trade::api::router(crate::trade::api::TradeApi { trade: state.trade.clone(), auth: auth.clone() });
    let replay = state.replay.clone().map(|r| crate::replay::router(crate::replay::ReplayApi { replay: r, auth: auth.clone() }));
    let edgelab = crate::edgelab::router(crate::edgelab::EdgeLabApi { lab: state.edgelab.clone(), auth: auth.clone() });
    let winner_study = crate::winner_study::router(crate::winner_study::WinnerStudyApi { study: state.winner_study.clone(), auth: auth.clone() });
    let vol = crate::vol::router(crate::vol::VolApi { vol: state.vol.clone(), auth: auth.clone() });
    let quality = crate::quality::router(crate::quality::QualityApi { quality: state.quality.clone(), auth: auth.clone() });
    let indices = state.indices.clone();
    let screen_export = crate::screen_export::router(crate::screen_export::ExportApi { source: Arc::new(move |exchange, screen| indices.screen_export(exchange, screen)), auth: auth.clone() });
    let tradebook = crate::tradebook::router(crate::tradebook::TradebookApi { book: state.tradebook.clone(), auth: auth.clone() });
    let journal = state.auto_journal.clone();
    let prices: Arc<dyn crate::tradebook::context::Prices> = Arc::new(crate::tradebook::context::Stores::new(state.indices.clone(), move || journal.model()));
    // A stop is carried over a split as its alert is: by the same actions, seen in the same trades.
    let (splits_of, live, intraday) = (state.indices.clone(), state.live.clone(), state.intraday.clone());
    let today: crate::tradebook::stops::Today = Arc::new(move |symbol| Some((splits_of.actions_of(symbol)?, crate::splits::own_of(live.as_ref(), &intraday, &format!("index:{symbol}"), tradoor_store::now_ms()))));
    let notify = state.notify.clone();
    let linked: crate::tradebook::stops::Linked = Arc::new(move |owner| {
        let n = notify.clone();
        Box::pin(async move { match n { Some(n) => n.linked(&owner).await.unwrap_or(false), None => false } })
    });
    // What he holds, for his trailing stops: his tradebook, Dhan's last answer, and the exchange's days.
    let (book, account, clock) = (state.tradebook.clone(), state.account.clone(), state.brokers.clone());
    let sources = crate::tradebook::holding::Sources {
        book: Arc::new(move || match book.all()? {
            // Set aside as unreadable: nothing in it says what he does not hold.
            (b, Some(why)) if b.trades.is_empty() => Err(why),
            (b, _) => Ok(b),
        }),
        dhan: Arc::new(move || {
            let (rows, at) = account.as_ref()?.holdings()?;
            Some(crate::tradebook::holding::Dhan { day: tradoor_brokers::IstDate::of_ms(at).0, rows: rows.into_iter().map(|h| (h.market, h.isin.unwrap_or_default(), h.qty as f64, h.avg_price)).collect() })
        }),
        trading: Arc::new(move |day| clock.clock.is_trading_day(tradoor_brokers::IstDate(day))),
    };
    let stops = crate::tradebook::stops::router(crate::tradebook::stops::StopsApi { stops: state.stops.clone(), prices: prices.clone(), today: today.clone(), auth: auth.clone(), linked, sources: sources.clone() });
    // Each day's closes, held against the trailing stops: told the ways an alert is, never an order.
    let asks = state.clone();
    let sender: crate::tradebook::trail::Sender = Arc::new(move |text| {
        let s = asks.clone();
        Box::pin(async move {
            let owner = if s.local.is_some() { crate::local::owner_id(&s.pool).await.ok() } else { s.brokers.owner() };
            match (&s.notify, owner) {
                (Some(n), Some(owner)) => n.deliver(&owner, &text).await,
                _ => false,
            }
        })
    });
    tokio::spawn(crate::tradebook::trail::watch(state.stops.clone(), prices.clone(), today, sources, sender));
    let tradebook_context = crate::tradebook::context::router(crate::tradebook::context::ContextApi { book: state.tradebook.clone(), prices: prices.clone(), auth: auth.clone(), kept: Default::default() });
    let tradebook_exits = crate::tradebook::exits::router(crate::tradebook::exits::ExitsApi { book: state.tradebook.clone(), prices, auth: auth.clone(), kept: Default::default(), weekly: Default::default(), trends: Default::default() });
    let auto_journal = crate::journal::auto::api::router(crate::journal::auto::api::JournalApi { journal: state.auto_journal.clone(), auth });
    let mut api = Router::new();
    if let Some(r) = replay {
        api = api.nest("/replay", r);
    }
    let api = api
        .nest("/trade", trade)
        .nest("/edgelab", edgelab)
        .nest("/winner-study", winner_study)
        .nest("/vol", vol)
        .nest("/quality", quality)
        .merge(auto_journal)
        .merge(tradebook)
        .merge(tradebook_context)
        .merge(stops)
        .merge(tradebook_exits)
        .merge(screen_export)
        .route("/health", get(health))
        .route("/presence", axum::routing::post(crate::presence::ping))
        // A message is far less than 4 KB: a body past that is refused before it is read.
        .route("/messenger", get(crate::messenger::read).post(crate::messenger::send).layer(axum::extract::DefaultBodyLimit::max(crate::messenger::MAX_BODY)))
        .route("/messenger/{id}/report", axum::routing::post(crate::messenger::report))
        .route("/admin/messenger", get(crate::messenger::moderate_list))
        .route("/admin/messenger/{id}", axum::routing::post(crate::messenger::moderate).layer(axum::extract::DefaultBodyLimit::max(crate::messenger::MAX_BODY)))
        .route("/admin/messenger-mode", axum::routing::post(crate::messenger::moderate_mode))
        .route("/admin/status", get(crate::presence::status))
        .route("/admin/gate", get(crate::presence::gate))
        .route("/announcement", get(crate::announce::current))
        .route("/admin/announcement", get(crate::announce::read).put(crate::announce::publish).delete(crate::announce::take_down))
        .route("/promos", get(crate::promos::list))
        .route("/promos/{id}/image", get(crate::promos::image))
        .route("/promos/{id}/seen", axum::routing::post(crate::promos::seen))
        .route("/promos/{id}/click", axum::routing::post(crate::promos::click))
        .route("/admin/promos", get(crate::promos::admin_list).post(crate::promos::create))
        .route("/admin/promos/order", axum::routing::put(crate::promos::reorder))
        .route("/admin/promos/{id}", axum::routing::put(crate::promos::update).delete(crate::promos::delete))
        .route("/admin/promos/{id}/image", axum::routing::put(crate::promos::upload).layer(axum::extract::DefaultBodyLimit::max(crate::promos::MAX_IMAGE + 1024)))
        .route("/admin/scripts", get(crate::scripts::moderate_list))
        .route("/admin/script-alerts", get(crate::alerts::admin_scripts))
        .route("/admin/rule-alerts", get(crate::alerts::admin_rules))
        .route("/admin/scripts/{id}", get(crate::scripts::moderate_read).post(crate::scripts::moderate))
        .route("/scripts", get(crate::scripts::list).post(crate::scripts::create))
        .route("/scripts/{id}", axum::routing::put(crate::scripts::update).delete(crate::scripts::delete))
        .route("/community", get(crate::scripts::community))
        .route("/community/{id}", get(crate::scripts::community_script))
        .route("/markets", get(markets))
        .route("/catalog", get(catalog_wire))
        .route("/history", get(history))
        .route("/drawings", get(drawings::list).post(drawings::create).delete(drawings::clear))
        .route("/drawings/{id}", delete(drawings::delete_one).patch(drawings::update))
        .route("/workspaces", get(workspaces::list))
        .route("/workspaces/{id}", get(workspaces::get).put(workspaces::put).delete(workspaces::delete))
        .route("/alerts", get(alerts::list).post(alerts::create).delete(alerts::clear))
        .route("/alerts/restart", axum::routing::post(alerts::restart_all))
        .route("/alerts/log", delete(alerts::clear_log))
        .route("/alerts/{id}", delete(alerts::delete_one).patch(alerts::update))
        .route("/econ", get(econ::calendar))
        .route("/flow", get(flow::state))
        .route("/flow/minutes", get(flow::minutes))
        .route("/signals", get(signals::list))
        .route("/signals/notify", axum::routing::put(signals::set_notify))
        .route("/signals/stats", get(signals::stats))
        .route("/flow/coins/{coin}", axum::routing::put(flow::follow_coin).delete(flow::unfollow_coin))
        .route("/flow/{market}", axum::routing::put(flow::watch))
        .route("/footprint", get(footprint::bars))
        .route("/footprint/markets", get(footprint::recorded))
        .route("/footprint/history", get(footprint_history::history))
        .route("/seconds", get(seconds::bars))
        .route("/heatmap", get(heatmap::columns))
        .route("/heatmap/markets", get(heatmap::recorded))
        .route("/account", get(account::status))
        .route("/account/signin", axum::routing::post(account::sign_in))
        .route("/account/local", axum::routing::post(crate::local::sign_in))
        .route("/account/signin/{code}", get(account::collected))
        .route("/account/session", delete(account::sign_out))
        .route("/account/sessions", delete(account::sign_out_everywhere))
        .route("/account/username", axum::routing::put(crate::username::claim))
        .route("/account/favourites", get(favourites::list))
        .route("/account/favourites/{kind}", axum::routing::put(favourites::add).delete(favourites::remove))
        .route("/telegram", get(telegram::status).patch(telegram::set_clock))
        .route("/telegram/link", axum::routing::post(telegram::link))
        .route("/telegram/test", axum::routing::post(telegram::test))
        .route("/telegram/{chat_id}", delete(telegram::unlink).patch(telegram::set_muted))
        .route("/discord", get(discord::status).patch(discord::set_clock))
        .route("/discord/link", axum::routing::post(discord::link))
        .route("/discord/collect/{state}", get(discord::collect))
        .route("/account/merge/{offer}", get(account::merge_offer).post(account::merge))
        .route("/account/key/{provider}", delete(account::unlink))
        .route("/discord/test", axum::routing::post(discord::test))
        .route("/discord/callback", get(discord::callback))
        .route("/discord/{user_id}", delete(discord::unlink).patch(discord::set_muted))
        .route("/push", get(push::status).post(push::subscribe).patch(push::set_clock))
        .route("/push/test", axum::routing::post(push::test))
        .route("/push/{id}", delete(push::unlink).patch(push::set_muted))
        .route("/liquidations/{ticker}", get(liquidations::stats))
        .route("/liquidations/{ticker}/live", get(liquidations::live))
        .route("/open-interest", get(open_interest::candles))
        .route("/liq-map", get(crate::liq_map::ladder))
        .route("/funding", get(crate::funding::candles))
        .route("/liquidation-history", get(liquidations::history))
        .route("/long-short", get(crate::long_short::history))
        .route("/index/candles", get(indices::candles))
        .route("/index/latest", get(indices::latest))
        .route("/screens", get(indices::screens))
        .route("/breadth", get(indices::breadth))
        .route("/regime", get(crate::regime::get))
        .route("/market-live", get(crate::live_market::get))
        .route("/stock-health", get(indices::stock_health))
        .route("/circuit", get(crate::circuit::limits))
        .route("/delivery", get(indices::delivery))
        .route("/financials", get(indices::financials))
        .route("/calendar", get(indices::calendar))
        .route("/deals", get(indices::deals))
        .route("/sectors", get(indices::sectors))
        .route("/isins", get(indices::isins))
        .route("/sector-seasonality", get(crate::sector_season::series))
        .route("/sector-seasonality/stocks", get(crate::sector_season::stocks))
        .route("/filings", get(indices::filings))
        .route("/chart-events", get(indices::chart_events))
        .route("/training", get(training::state))
        .route("/training/orders", axum::routing::post(training::order))
        .route("/training/orders/{id}", axum::routing::delete(training::cancel))
        .route("/training/positions/{symbol}", axum::routing::patch(training::exits))
        .route("/training/positions/{symbol}/close", axum::routing::post(training::close))
        .route("/training/positions/{symbol}/reverse", axum::routing::post(training::reverse))
        .route("/training/leverage/{symbol}", axum::routing::put(training::leverage))
        .route("/training/reset", axum::routing::post(training::reset))
        .route("/training/trades", get(training::history))
        .route("/broker/status", get(crate::brokers::status))
        .route("/broker/account", get(crate::broker_account::get))
        .route("/broker/account/refresh", axum::routing::post(crate::broker_account::refresh))
        .route("/broker/{id}/token", axum::routing::put(crate::brokers::set_token).layer(axum::extract::DefaultBodyLimit::max(crate::brokers::MAX_TOKEN)))
        .route("/live/ws", get(crate::live_ws::ws))
        .route("/depth/history", get(crate::depth::history))
        .route("/depth/book", get(crate::depth::book))
        .route("/depth/recordings", get(crate::depth::recordings).put(crate::depth::set_recordings).delete(crate::depth::delete_recordings))
        .route("/rvol", get(crate::rvol::rows))
        .route("/nse/session", get(crate::brokers::nse_session))
        .route("/nse/calendar", get(crate::brokers::nse_calendar))
        .route("/mtf", get(crate::mtf::current))
        .route("/mtf/upload", axum::routing::post(crate::mtf::upload).layer(axum::extract::DefaultBodyLimit::max(crate::mtf::MAX_UPLOAD)))
        .route("/relay/rest", get(relay::rest).post(relay::rest_post))
        .route("/relay/ws", get(relay::ws))
        .layer(middleware::from_fn_with_state(state.clone(), session::middleware))
        .layer(middleware::from_fn_with_state(state.clone(), limits::middleware))
        .layer(CompressionLayer::new())
        .layer(middleware::from_fn(server_timing))
        .with_state(state);

    let mut app = Router::new().nest("/api", api).nest("/data", data_router(data_dir));
    if let Some(web) = web_dir {
        // The build's own `.br` and `.gz` beside each file, sent as they are.
        let index = ServeFile::new(web.join("index.html")).precompressed_br().precompressed_gzip();
        app = app.fallback_service(ServeDir::new(&web).precompressed_br().precompressed_gzip().fallback(index));
    }
    app.layer(middleware::from_fn(security_headers)).layer(TraceLayer::new_for_http())
}

/// `/data`: the public files of the data folder (`public_data_path`), nothing else.
fn data_router(data_dir: PathBuf) -> Router {
    Router::new().fallback_service(ServeDir::new(data_dir)).layer(middleware::from_fn(cache_partitions)).layer(middleware::from_fn(public_data_only))
}

/// The server's own time on each API answer, as `Server-Timing: app;dur=…`, so
/// a browser can tell it from the network's; one slower than SLOW_MS is logged.
async fn server_timing(req: Request, next: Next) -> Response {
    const SLOW_MS: f64 = 300.0;
    let path = route_name(req.uri().path());
    let started = std::time::Instant::now();
    let mut res = next.run(req).await;
    let ms = started.elapsed().as_secs_f64() * 1000.0;
    if let Ok(value) = HeaderValue::from_str(&format!("app;dur={ms:.1}")) {
        res.headers_mut().insert("server-timing", value);
    }
    if ms > SLOW_MS {
        tracing::warn!(path, ms = ms as u64, status = res.status().as_u16(), "slow answer");
    }
    res
}

/// A path as safe to log: its first two lowercase words, never what follows.
/// Paths carry sign-in codes, Discord states, merge offers and chat ids.
fn route_name(path: &str) -> String {
    let words: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).take_while(|s| s.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')).take(2).collect();
    format!("/{}", words.join("/"))
}

/// Headers every answer carries, whoever serves the page: nginx sets the same
/// (deploy/nginx/tradoor.conf), this covers the server serving it alone.
async fn security_headers(req: Request, next: Next) -> Response {
    let mut res = next.run(req).await;
    let h = res.headers_mut();
    h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    h.insert(header::REFERRER_POLICY, HeaderValue::from_static("strict-origin-when-cross-origin"));
    h.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    // As nginx says it: a trading page has no use for the camera, microphone, location or payments.
    h.insert("permissions-policy", HeaderValue::from_static("camera=(), microphone=(), geolocation=(), payment=()"));
    res
}

/// What `/data` serves: the recorded markets' manifests and partitions, the
/// files the browser's history reads (web/src/engine/history.ts), and nothing
/// else. The data folder also holds the broker's instrument lists, the
/// intraday store, MTF and NSE files and, by default, the secrets folder:
/// none of them is anyone's to download. A path is served only when it is
///
/// - `/{venue}/{SYMBOL}/manifest.json`, or
/// - `/{venue}/{SYMBOL}/{base}/{period}.tdc.gz`,
///
/// with a venue this server knows, a symbol as `MarketRef` spells one, a base
/// in `BASES`, and a period of digits and dashes. An NSE market's 1m and 5m
/// bars (`index/*_NS`, `index/*_NSEI`) are the broker's intraday data, served
/// to signed-in accounts through `/api/index/candles` alone: never here.
pub fn public_data_path(path: &str) -> bool {
    let parts: Vec<&str> = path.strip_prefix('/').unwrap_or(path).split('/').collect();
    let (venue, symbol, rest) = match parts.as_slice() {
        [venue, symbol, rest @ ..] => (*venue, *symbol, rest),
        _ => return false,
    };
    let Some(venue) = tradoor_venues::Venue::parse(venue) else { return false };
    if tradoor_venues::MarketRef::new(venue, symbol).is_none() {
        return false;
    }
    match rest {
        ["manifest.json"] => true,
        [base, file] => {
            let Some(base) = tradoor_store::BASES.into_iter().find(|b| b.as_str() == *base) else { return false };
            let nse = venue == tradoor_venues::Venue::Index && (symbol.ends_with("_NS") || symbol.ends_with("_NSEI"));
            if nse && matches!(base, tradoor_core::Interval::M1 | tradoor_core::Interval::M5) {
                return false;
            }
            file.strip_suffix(".tdc.gz").is_some_and(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit() || b == b'-'))
        }
        _ => false,
    }
}

/// `404` for every path under `/data` but the public ones (`public_data_path`).
async fn public_data_only(req: Request, next: Next) -> Response {
    if public_data_path(req.uri().path()) {
        return next.run(req).await;
    }
    (StatusCode::NOT_FOUND, [(header::CACHE_CONTROL, "no-store")]).into_response()
}

/// Partition files never change once written, so they are cached for a year;
/// a manifest changes whenever the recorder runs and is always revalidated.
/// An answer that is not a file served (a 404, a range) is never cached for long.
async fn cache_partitions(req: Request, next: Next) -> Response {
    let partition = req.uri().path().ends_with(".tdc.gz");
    let mut res = next.run(req).await;
    let immutable = partition && (res.status().is_success() || res.status() == StatusCode::NOT_MODIFIED);
    let value = if immutable { "public, max-age=31536000, immutable" } else { "no-cache" };
    res.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static(value));
    res
}

async fn health(State(state): State<AppState>) -> impl IntoResponse {
    let db = match state.pool.get().await {
        Ok(client) => client.query_one("SELECT 1", &[]).await.is_ok(),
        Err(_) => false,
    };
    let status = if db { StatusCode::OK } else { StatusCode::SERVICE_UNAVAILABLE };
    // `crypto`: whether the crypto exchanges are followed here (`TRADOOR_CRYPTO`), as the net flow always is when they are.
    (status, Json(json!({ "ok": db, "db": db, "local": state.local.is_some(), "crypto": state.flow.is_some() })))
}

async fn markets(State(state): State<AppState>) -> Response {
    let body = state.catalog.get().await;
    ([(header::CONTENT_TYPE, "application/json"), (header::CACHE_CONTROL, "public, max-age=300")], body.as_ref().clone()).into_response()
}

/// The compact catalogue (see `catalog`): compressed once per refresh, sent so
/// to a browser that takes brotli — every current one — and plain otherwise,
/// for the compression layer to gzip.
async fn catalog_wire(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let wire = state.catalog.wire().await;
    let takes_brotli = headers.get(header::ACCEPT_ENCODING).and_then(|v| v.to_str().ok()).is_some_and(|v| v.split(',').any(|e| e.trim().starts_with("br")));
    let kept = [(header::CONTENT_TYPE, "application/json"), (header::VARY, "accept-encoding"), (header::CACHE_CONTROL, "public, max-age=120")];
    if takes_brotli && !wire.brotli.is_empty() {
        (kept, [(header::CONTENT_ENCODING, "br")], wire.brotli).into_response()
    } else {
        (kept, wire.json).into_response()
    }
}

/// What history is on disk, per market and base — read from the manifests the
/// browser also reads, so the two can never disagree.
async fn history(State(state): State<AppState>) -> ApiResult<Json<serde_json::Value>> {
    let data = state.data.clone();
    let markets = tokio::task::spawn_blocking(move || -> Result<Vec<serde_json::Value>, String> {
        let mut out = Vec::new();
        for market in data.markets().map_err(|e| e.to_string())? {
            let Ok(bytes) = std::fs::read(data.manifest_path(&market)) else { continue };
            let Ok(manifest) = serde_json::from_slice::<tradoor_codec::manifest::Manifest>(&bytes) else { continue };
            let bases: serde_json::Map<String, serde_json::Value> = manifest
                .bases
                .iter()
                .map(|(base, list)| {
                    let rows: u64 = list.iter().map(|p| u64::from(p.rows)).sum();
                    let bytes: u64 = list.iter().map(|p| p.bytes).sum();
                    (base.clone(), json!({ "from": list.first().map(|p| p.first_open), "to": list.last().map(|p| p.last_open), "rows": rows, "bytes": bytes, "files": list.len() }))
                })
                .collect();
            out.push(json!({ "market": manifest.market, "updatedAt": manifest.updated_at, "bases": bases }));
        }
        Ok(out)
    })
    .await
    .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
    .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(json!({ "markets": markets })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logged_paths_keep_no_codes_or_ids() {
        assert_eq!(route_name("/account/signin/abcdefgh"), "/account/signin");
        assert_eq!(route_name("/discord/collect/secretstate"), "/discord/collect");
        assert_eq!(route_name("/account/merge/offer-xyz"), "/account/merge");
        assert_eq!(route_name("/telegram/123456789"), "/telegram");
        assert_eq!(route_name("/liquidations/BTCUSDT/live"), "/liquidations");
        assert_eq!(route_name("/footprint/history"), "/footprint/history");
        assert_eq!(route_name("/"), "/");
    }

    #[test]
    fn only_market_files_are_public_under_data() {
        for ok in ["/binance-perp/BTCUSDT/manifest.json", "/binance-perp/BTCUSDT/1m/2026-12-14.tdc.gz", "/okx-spot/BTC_USDT/1h/2026.tdc.gz", "/index/RELIANCE_NS/1d/2026.tdc.gz", "/index/TOTAL/5m/2026-12.tdc.gz"] {
            assert!(public_data_path(ok), "{ok}");
        }
        for no in [
            "/brokers/dhan/token.json",
            "/secrets/dhan/token.json",
            "/secrets/dhan/notify-owner",
            "/brokers/dhan/instruments/20261214.csv.gz",
            "/intraday/backfill.json",
            "/intraday/rvol/20261214.json",
            "/mtf/current.json",
            "/nse/sessions.json",
            "/account/snapshot.json",
            "/account/trades/20261214.jsonl",
            "/series/index/RELIANCE_NS/5m/2026-12-14.tdc.gz",
            "/index/RELIANCE_NS/5m/2026-12-14.tdc.gz",
            "/index/RELIANCE_NS/1m/2026-12.tdc.gz",
            "/index/NIFTY_50_NSEI/1m/2026-12-14.tdc.gz",
            "/binance-perp/BTCUSDT/1m/2026-12-14.tdc.gz.tmp",
            "/binance-perp/BTCUSDT/2m/2026.tdc.gz",
            "/binance-perp/BTCUSDT/1m/../../../secrets/dhan/token.json",
            "/binance-perp/%2e%2e/secrets/dhan/token.json",
            "/binance-perp/BTCUSDT",
            "/binance-perp/btcusdt/manifest.json",
            "/footprint-archive/x/y/manifest.json",
            "/",
            "",
        ] {
            assert!(!public_data_path(no), "{no}");
        }
    }

    /// The auditor's proof, kept: `/data` once served the saved Dhan token.
    #[tokio::test]
    async fn data_serves_no_secret_and_no_intraday_file() {
        use std::sync::atomic::{AtomicU64, Ordering};
        static N: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!("tradoor-api-data-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
        let _ = std::fs::remove_dir_all(&dir);
        let e = base64::Engine::encode(&base64::engine::general_purpose::URL_SAFE_NO_PAD, r#"{"exp":4102444800}"#);
        let secret = format!("eyJhbGciOiJIUzUxMiJ9.{e}.SECRETSIG");
        let cfg = tradoor_brokers::DhanConfig::new("1100000001", "", &dir).unwrap();
        cfg.tokens().save(tradoor_brokers::Secret::new(secret), 0).unwrap();
        // A token an older version left under the served tree, too.
        std::fs::create_dir_all(dir.join("brokers/dhan")).unwrap();
        std::fs::write(dir.join("brokers/dhan/token.json"), "SECRETSIG").unwrap();
        for (path, body) in [("index/RELIANCE_NS/5m/2026-12-14.tdc.gz", "INTRADAY"), ("binance-perp/BTCUSDT/1m/2026-12-14.tdc.gz", "PUBLIC"), ("binance-perp/BTCUSDT/manifest.json", "{}")] {
            std::fs::create_dir_all(dir.join(path).parent().unwrap()).unwrap();
            std::fs::write(dir.join(path), body).unwrap();
        }
        let app: Router = Router::new().nest("/data", data_router(dir.clone()));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let get = |p: &'static str| async move { reqwest::get(format!("http://{addr}/data/{p}")).await.unwrap() };
        for p in ["brokers/dhan/token.json", "secrets/dhan/token.json", "index/RELIANCE_NS/5m/2026-12-14.tdc.gz", "binance-perp/BTCUSDT/1m/../../../secrets/dhan/token.json"] {
            let res = get(p).await;
            assert_eq!(res.status(), reqwest::StatusCode::NOT_FOUND, "{p}");
            assert_ne!(res.headers().get("cache-control").and_then(|v| v.to_str().ok()), Some("public, max-age=31536000, immutable"), "{p}");
            let text = res.text().await.unwrap();
            assert!(!text.contains("SECRETSIG") && !text.contains("INTRADAY"), "{p}: {text}");
        }
        let res = get("binance-perp/BTCUSDT/1m/2026-12-14.tdc.gz").await;
        assert_eq!(res.status(), reqwest::StatusCode::OK);
        assert_eq!(res.headers()["cache-control"], "public, max-age=31536000, immutable");
        let res = get("binance-perp/BTCUSDT/manifest.json").await;
        assert_eq!((res.status(), res.headers()["cache-control"].to_str().unwrap()), (reqwest::StatusCode::OK, "no-cache"));
        let missing = get("binance-perp/BTCUSDT/1m/2020-01-01.tdc.gz").await;
        assert_eq!(missing.status(), reqwest::StatusCode::NOT_FOUND);
        assert_eq!(missing.headers()["cache-control"], "no-cache", "a missing partition is not cached for a year");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Local mode serves the page itself, with no nginx in front: the headers nginx adds come from here.
    #[tokio::test]
    async fn the_server_alone_sends_the_security_headers() {
        let app: Router = Router::new().route("/x", get(|| async { "ok" })).layer(middleware::from_fn(security_headers));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let res = reqwest::get(format!("http://{addr}/x")).await.unwrap();
        let h = res.headers();
        assert_eq!(h["x-content-type-options"], "nosniff");
        assert_eq!(h["x-frame-options"], "DENY");
        assert_eq!(h["referrer-policy"], "strict-origin-when-cross-origin");
        assert_eq!(h["permissions-policy"], "camera=(), microphone=(), geolocation=(), payment=()");
    }

    #[test]
    fn a_log_carries_the_head_of_a_browser_id_and_no_more() {
        assert!(valid_owner("e6a9ab8350808f3e8e1d6ae47f423b31") && !valid_owner("short") && !valid_owner("has spaces in it"));
        assert_eq!(short_owner("e6a9ab8350808f3e8e1d6ae47f423b31"), "e6a9ab83", "eight characters name it without handing it over");
        assert_eq!(short_owner("abc"), "abc", "and a malformed one is not cut mid-character");
    }
}
