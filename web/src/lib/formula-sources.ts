/**
 * The built-in indicators written as formulas (crates/frost-script/sources, which
 * the formula crate's tests hold to the indicators' own numbers), and the new
 * formula's first text. Loaded with the editor and the settings dialog alone.
 */
import type { CommunityScript } from './api';
import type { Group } from './input-groups';
import type { Category } from './study-schema';
import atr from '../../../crates/frost-script/sources/atr.frost?raw';
import avwap from '../../../crates/frost-script/sources/avwap.frost?raw';
import bb from '../../../crates/frost-script/sources/bb.frost?raw';
import cvd from '../../../crates/frost-script/sources/cvd.frost?raw';
import ema from '../../../crates/frost-script/sources/ema.frost?raw';
import emacross from '../../../crates/frost-script/sources/emacross.frost?raw';
import flowmarks from '../../../crates/frost-script/sources/flowmarks.frost?raw';
import fvg from '../../../crates/frost-script/sources/fvg.frost?raw';
import aggregatedfunding from '../../../crates/frost-script/sources/aggregatedfunding.frost?raw';
import longshortratio from '../../../crates/frost-script/sources/longshortratio.frost?raw';
import aggregatedliquidations from '../../../crates/frost-script/sources/aggregatedliquidations.frost?raw';
import aggregatedvolume from '../../../crates/frost-script/sources/aggregatedvolume.frost?raw';
import coinbasepremium from '../../../crates/frost-script/sources/coinbasepremium.frost?raw';
import cvdaggregated from '../../../crates/frost-script/sources/cvdaggregated.frost?raw';
import delivery from '../../../crates/frost-script/sources/delivery.frost?raw';
import expmove from '../../../crates/frost-script/sources/expmove.frost?raw';
import rsindex from '../../../crates/frost-script/sources/rsindex.frost?raw';
import emaribbon from '../../../crates/frost-script/sources/emaribbon.frost?raw';
import dpz from '../../../crates/frost-script/sources/dpz.frost?raw';
import rsiribbon from '../../../crates/frost-script/sources/rsiribbon.frost?raw';
import trendstrength from '../../../crates/frost-script/sources/trendstrength.frost?raw';
import ichimoku from '../../../crates/frost-script/sources/ichimoku.frost?raw';
import keltner from '../../../crates/frost-script/sources/keltner.frost?raw';
import keylevels from '../../../crates/frost-script/sources/keylevels.frost?raw';
import macd from '../../../crates/frost-script/sources/macd.frost?raw';
import moon from '../../../crates/frost-script/sources/moon.frost?raw';
import obv from '../../../crates/frost-script/sources/obv.frost?raw';
import ppv from '../../../crates/frost-script/sources/ppv.frost?raw';
import ribbon from '../../../crates/frost-script/sources/ribbon.frost?raw';
import rsi from '../../../crates/frost-script/sources/rsi.frost?raw';
import sessions from '../../../crates/frost-script/sources/sessions.frost?raw';
import sma from '../../../crates/frost-script/sources/sma.frost?raw';
import smacross from '../../../crates/frost-script/sources/smacross.frost?raw';
import stochrsi from '../../../crates/frost-script/sources/stochrsi.frost?raw';
import supertrend from '../../../crates/frost-script/sources/supertrend.frost?raw';
import swingmap from '../../../crates/frost-script/sources/swingmap.frost?raw';
import volume from '../../../crates/frost-script/sources/volume.frost?raw';
import volumedelta from '../../../crates/frost-script/sources/volumedelta.frost?raw';
import vwap from '../../../crates/frost-script/sources/vwap.frost?raw';

/** The built-in indicators' workings, by study kind or layer, as scripts: what their Source tab shows. */
export const SOURCES: Record<string, { name: string; source: string }> = {
  ribbon: { name: 'EMA 12/25 Ribbon', source: ribbon },
  volume: { name: 'Volume', source: volume },
  sma: { name: 'Simple Moving Average', source: sma },
  ema: { name: 'Exponential Moving Average', source: ema },
  bb: { name: 'Bollinger Bands', source: bb },
  keltner: { name: 'Keltner Channels', source: keltner },
  supertrend: { name: 'SuperTrend', source: supertrend },
  ichimoku: { name: 'Ichimoku Cloud', source: ichimoku },
  rsi: { name: 'Relative Strength Index', source: rsi },
  stochrsi: { name: 'Stochastic RSI', source: stochrsi },
  macd: { name: 'MACD', source: macd },
  atr: { name: 'Average True Range', source: atr },
  volumedelta: { name: 'Volume Delta', source: volumedelta },
  cvd: { name: 'Cumulative Volume Delta', source: cvd },
  vwap: { name: 'VWAP', source: vwap },
  avwap: { name: 'Anchored VWAP', source: avwap },
  keylevels: { name: 'Historical Key Levels', source: keylevels },
  swingmap: { name: 'Swing Structure Map', source: swingmap },
  sessions: { name: 'Trading Sessions', source: sessions },
  moon: { name: 'Moon Phases', source: moon },
  flow: { name: 'Net Taker Flow Marks', source: flowmarks },
};

/**
 * Stonky's own scripts the picker offers beside the built-in indicators, by id
 * (an id with a dot is never one the server gives): what the picker lists, and their text.
 */
export const BUILT_IN: Record<string, { name: string; about: string; keywords: string; where: string; category?: Category; hints?: Record<string, string>; groups?: readonly Group[] }> = {
  'tradoor.ppv': {
    groups: [
      ['Volume bars', 'showOn spikes upBy maLen showMa lookback dryFrac hvColour hvDown'],
      ['Highest-volume marks', 'hvMode hvVolume hvPct ipoFirst'],
      ['Bull Snort', 'snortMult snortLen snortBg'],
      ['Power volume', 'showPower powerShares powerMove powerDown'],
      ['Candles and numbers', 'paint numbers'],
      ['Table', 'tablePos tableAcross'],
      ['Relative volume', 'showRvol rvolAs rvolNow rvolHigh'],
      ['Turnover', 'showTurnover turnLen turnBy thinCr'],
      ['Volume ratio and projection', 'showUd udLen showProj'],
    ],
    name: 'Pocket Pivot Volume',
    where: 'under candles',
    category: 'Flow and positioning',
    about: 'Volume bars where only the days that matter stand out, the rest grey: blue for a pocket pivot (an up day on more volume than any down day of the last 10 trading days), green and red for up and down days above the 50-day average volume, orange for dried-up volume (a fifth of the average or less, the quarter’s and year’s lowest marked). Marks under the candles on the price chart, the details when the pointer is on one (each shape and colour listed in its settings’ Style tab, where it is turned off or given a colour of your own): ◆ amber HVE, the highest volume ever (● amber IPO, the listing day), ▲ blue HVY in a year, ▲ teal HVQ in a quarter (daily charts), ■ purple Bull Snort (3× average volume, closing high and up), ▼ orange the quarter’s lowest volume, ■ orange the year’s; a faint band a 5% move on over 5 lakh shares. A table gives relative volume, turnover in ₹ crore, the up/down volume ratio and, while NSE is open, the projected day’s volume. In a pane of its own (or along the foot of the price chart, in place of its own volume bars); a day of many times the usual volume is cut at the top so the other bars stay tall. Colours follow the theme. A Frost Script.',
    keywords: 'pocket pivot volume ppv minervini o neil kell bull snort dry up dryup low volume hve hvy hvq highest volume ever ipo relative volume rvol buzz turnover crore up down ratio projected volume power volume nse frost script',
    hints: {
      upBy: 'What makes a day an up day: a close above the day before’s close (usual), or above its own open',
      maLen: 'Days in the average volume that green, red and orange are measured against',
      showMa: 'Draw the average as a line. Off, its value still shows in the legend',
      lookback: 'A pocket pivot is an up day on more volume than every down day of this many days before it',
      dryFrac: 'Orange when the day’s volume is at or under this share of the average: 0.2 is a fifth of it',
      lowQInk: 'Under the candle on the price chart: the lowest volume of the last quarter (63 days), once the day has closed; the pointer on it gives the volume',
      hvMode: 'The highest-volume marks under the candles (daily and longer charts): the latest of each kind, or every one. Each kind is turned on or off, and coloured, in Style',
      hvVolume: 'Give the day’s volume when the pointer is on the mark',
      hvPct: 'Give the day’s volume as a percent of the average when the pointer is on the mark',
      ipoFirst: 'Call the first day on the chart IPO rather than HVE. Turn off where the chart’s history starts after the listing',
      hvColour: 'Give the highest-volume days colours of their own (the theme’s climax and line colours)',
      hvDown: 'Colour highest-volume down days too, not up days alone',
      snortInk: 'Under the candle on the price chart: Oliver Kell’s Bull Snort, volume at several times its average (3× to start with), a close in the top 35% of the day’s range and above the day before; the pointer on it gives how many times',
      snortMult: 'How many times its average volume a Bull Snort needs',
      snortLen: 'Days in the average a Bull Snort is measured against',
      snortBg: 'Shade the pane faintly behind a Bull Snort',
      showPower: 'Shade a day of big volume and a big move: up in the up colour, down in the down colour',
      powerShares: 'The shares a day must trade over to count as power volume',
      powerMove: 'How far the close must move from the day before’s, in percent',
      powerDown: 'Shade falling days too, not rising days alone',
      paint: 'Colour the price candles as their volume bars: pocket pivots alone, or every coloured bar',
      numbers: 'Volumes as lakh and crore (12.5 L, 2.5 Cr) or thousands, millions and billions',
      tablePos: 'Where the table sits: on the price chart, or in its own pane when shown there',
      tableAcross: 'Lay the table out across the pane instead of down it',
      showRvol: 'Today’s volume against the average',
      rvolAs: '× times the average, % of it, or volume buzz: how far above (+) or below (−) it, in percent',
      rvolNow: 'Count today in the average. Off, today is measured against the days before it',
      rvolHigh: 'Relative volume at or above this shows in the signal colour',
      showTurnover: 'Today’s traded value, close × volume, and its average, in ₹ crore',
      turnLen: 'Days in the average turnover',
      turnBy: 'SMA: the average of close × volume. VWAP: of the day’s typical price (high + low + close ÷ 3) × volume',
      thinCr: 'An average turnover under this, in ₹ crore a day, shows in the down colour: hard to trade in size',
      showUd: 'Volume on up days over volume on down days: above 1 more is bought on up days',
      udLen: 'Days the up/down volume ratio adds up',
      showProj: 'On the daily chart while NSE is open: today’s volume so far ÷ the share of the 09:15–15:30 session gone, and that against the average. Early in the day it runs high',
      showOn: 'Price chart (bottom): the bars along the foot of the price chart, where its own volume bars stand (they give way), the table in its corner. Own pane: a pane of its own under the chart',
      spikes: 'Clip: the scale tops out at what most bars in view reach, so one day of many times the usual volume no longer squeezes the rest to slivers; a taller bar simply reaches the top (no mark), its real volume still in the legend and on hover. Show whole: every bar whole, the tallest at the top',
      hveInk: 'Under the candle on the price chart (daily and longer): the highest volume of all the history loaded',
      ipoInk: 'Under the first day on the chart when it is the listing (IPO) and its volume the highest',
      hvyInk: 'Under the candle (daily and longer): the highest volume in over a year (252 days)',
      hvqInk: 'Under the candle (daily and longer): the highest volume in over a quarter (63 days)',
      lowYInk: 'Under the candle: the lowest volume of the last year (252 days), once the day has closed. Off, the quarter’s mark stands there instead',
      pivotInk: 'A pocket pivot’s bar: an up day on more volume than any down day of the days before it (10 to start with)',
      upInk: 'An up day’s bar on volume above its average',
      downInk: 'A down day’s bar on volume above its average',
      dryInk: 'Dried-up volume: at or under a fifth of the average, or the quarter’s or year’s lowest',
      otherInk: 'Every bar no other colour fits. Off, those bars are not drawn',
    },
  },
  'tradoor.emaribbon': {
    groups: [
      ['Timeframe', 'useCustomTF customTF'],
      ['EMA lengths', 'ema1_len ema2_len ema3_len ema4_len ema5_len'],
      ['Smoothing', 'smooth_factor'],
      ['Visibility', 'show_ema1 show_ema2 show_ema3 show_ema4 show_ema5 enable_ribbon'],
      ['Colours', 'ema1_color ema2_color ema3_color ema4_color ema5_color ribbonTransparency'],
    ],
    name: 'EMA Ribbon',
    where: 'on candles',
    category: 'Trend and averages',
    about: 'Five EMAs of the close (10, 21, 30, 50 and 100), each smoothed by a 4-bar EMA, the space between the first four shaded blue while they stand fastest on top, red while they stand the other way up, grey while mixed. Optionally of a day’s, week’s or month’s closes on a shorter chart. A port of the TW - EMA Ribbon Pine script, as a Frost Script.',
    keywords: 'ema ribbon moving averages exponential 10 21 30 50 100 smoothed trend stack alignment fan tw pine tradingview frost script',
  },
  'tradoor.dpz': {
    groups: [
      ['Timeframe and table', 'customTF tablePos'],
      ['Table rows', 'showRsi rsiColor showVwap vwapColor showChange showHigh highColor showLow lowColor'],
    ],
    name: 'Dynamic Price Zones (DPZ)',
    where: 'on candles',
    category: 'Levels and structure',
    about: 'The zone of the last bearish turn (the close first under its 20 EMA with RSI(9) under 50): that bar’s high (DPZ High, red) and low (DPZ Low, blue), held until the next turn, shaded blue while the close is above it and red otherwise. Candles blue on RSI(14) over 50 above the 21 EMA, red under 50 below it. A table of RSI, VWAP, % change and the zone. A port of the JTW - DPZ Pine script, as a Frost Script.',
    keywords: 'dpz dynamic price zones zone bearish turn high low rsi ema vwap candles bar colour table support resistance jtw pine tradingview frost script',
  },
  'tradoor.rsiribbon': {
    groups: [
      ['Timeframe', 'resolution'],
      ['Lengths', 'rsi1_len rsi2_len rsi3_len ema_len'],
      ['Smoothing', 'rsi_smooth_type rsi_smooth_len ema_smooth_type ema_smooth_len source_smooth_type source_smooth_len'],
      ['Levels', 'neutralUpper neutralLower overbought oversold'],
      ['52-week dots', 'showClimaxDots dot_high dot_low'],
      ['Colours', 'rsi1_bull rsi1_bear rsi2_bull rsi2_bear rsi3_bull rsi3_bear neutral area_bull area_bear ema_color'],
    ],
    name: 'RSI Ribbon',
    where: 'own pane',
    category: 'Momentum',
    about: 'RSI 9, 14 and 20 of a lightly smoothed close and a 50 EMA of RSI 14, each less 50 so 0 is the midpoint: RSI 14 shaded blue above 0 and red below, the space between the RSIs in the faster one’s colour, a grey neutral band at ±5, and a dot at each 52-week high or low of RSI 14. A port of the TW - RSI Ribbon (Normalized) Pine script, as a Frost Script.',
    keywords: 'rsi ribbon normalized normalised relative strength index 9 14 20 ema 52 week climax dots momentum oscillator tw pine tradingview frost script',
  },
  'tradoor.trendstrength': {
    groups: [
      ['Timeframe', 'resolution'],
      ['EMA lengths', 'ema1_len ema2_len ema3_len ema4_len slope_smooth_len'],
      ['EMA of the average slope', 'show_ema ema_len ema_smooth_type ema_smooth_len ema_color'],
      ['52-week dots', 'show_slope_dots dot_high_color dot_low_color'],
    ],
    name: 'Trend Strength',
    where: 'own pane',
    category: 'Momentum',
    about: 'How steeply the 21, 30, 50 and 100 EMAs climb or fall, each its change from the bar before in percent, smoothed: four areas from 0, in the theme’s up shades above and its down shades below. Their average gives the state in the corner (bullish momentum accelerating or fading, bearish momentum weakening or strengthening), a dot at its 52-week high and low, each an alert(…), and a 50 EMA of it drawn as a line, as RSI Ribbon’s. Optionally of another timeframe’s candles (any of TradingView’s), as Pine’s request.security with lookahead off. A port of the TW - Trend Strength Pine script, as a Frost Script.',
    keywords: 'trend strength slope ema 21 30 50 100 ema line average timeframe weekly security momentum accelerating fading weakening strengthening area 52 week dots alert tw pine tradingview frost script',
  },
  'tradoor.expmove': {
    name: 'Expected move (volatility forecast)',
    where: 'on candles',
    category: 'Volatility',
    about: 'How far this stock normally moves in a session: a shaded band one forecast σ either side of the close before it. About two sessions in three close inside it; a close well outside is an unusual day. The last band is the session ahead. From the Stonky server’s volatility forecast (each stock’s own day-to-day volatility, worked out after every close), for its owner, on NSE stocks at a day or shorter. A Frost Script: close("expmove").',
    keywords: 'expected move volatility forecast sigma σ normal day range band har realised realized stop noise nse frost script',
  },
  'tradoor.rsindex': {
    name: 'Relative strength vs index',
    where: 'own pane',
    category: 'Momentum',
    about: 'The stock against NIFTY 50, Smallcap 100, Midcap 150, NIFTY 500 or its own sector, in a pane under the candles: its RS line (its price over the index’s, a dot on each new 52-week high), ratio candles, or both as % performance from the first bar in view with the gap shaded. Rising means it beats that index. Index and chart type on its legend row. A Frost Script: close("index:NIFTY_50_NSEI").',
    keywords: 'relative strength rs line ratio comparative compare vs versus nifty 50 smallcap midcap 500 sector index benchmark outperform underperform marketsmith ibd leader performance % frost script',
  },
  'tradoor.cvdaggregated': {
    groups: [
      ['Data', 'kind coin unit show reset'],
      ['Place on the chart', 'place height gap'],
      ['Exchanges', 'binance bybit okx bitget coinbase hyperliquid kraken gate htx bitfinex bitstamp bingx blofin aster deribit lighter bitunix kucoin mexc cryptocom hashkey woofi nado upbit bithumb'],
    ],
    name: 'CVD Aggregated',
    where: 'under candles',
    about: 'One coin’s cumulative volume delta on each exchange you tick, a line each, and their total, under the candles or in its own pane: perpetuals, spot or both, in coins or dollars. A Frost Script: its source shows how to read any market with cvd("bybit-perp").',
    keywords: 'cvd cumulative volume delta exchanges aggregate aggregated combined multi exchange screener perp spot binance bybit okx coinbase frost script',
  },
  'tradoor.aggregatedvolume': {
    groups: [
      ['Data', 'kind coin unit colour'],
      ['Exchanges', 'binance bybit okx bitget coinbase hyperliquid kraken gate htx bitfinex bitstamp bingx blofin aster deribit lighter'],
    ],
    name: 'Aggregated Volume',
    where: 'own pane',
    about: 'One coin’s volume on each exchange you tick, added up into one bar: perpetuals, spot or both, in coins or dollars, green where buyers took more across them and red where sellers did. A Frost Script: each exchange is volume("bybit-perp").',
    keywords: 'aggregated volume exchanges combined total multi exchange perp spot coins dollars binance bybit okx coinbase frost script',
  },
  'tradoor.aggregatedliquidations': {
    name: 'Aggregated Liquidations',
    where: 'own pane',
    about: 'Positions closed out on every perpetual exchange, added up each bar: shorts above the line, longs below, in dollars or coins, or netted. Kept by the Stonky server for the coins it follows, from the day it began. A Frost Script: volume("liquidations-usd").',
    keywords: 'aggregated liquidations liqs rekt long short squeeze forced exchanges combined dollars coins frost script',
  },
  'tradoor.aggregatedfunding': {
    name: 'Aggregated Funding',
    where: 'own pane',
    about: 'One coin’s funding rate on Binance, Bybit, OKX, Deribit and Hyperliquid, each weighted by its open interest, in percent per eight hours or any hours you set: each bar’s average or its close. Recorded by the Stonky server. A Frost Script: close("funding").',
    keywords: 'aggregated funding rate perpetual open interest weighted oi 8h hours average longs shorts pay exchanges frost script',
  },
  'tradoor.longshortratio': {
    name: 'Long/Short Ratio',
    where: 'own pane',
    about: 'Accounts long over accounts short on Binance, Bybit and OKX perpetuals, averaged or one exchange, or the share long in percent. Recorded by the Stonky server every five minutes and kept from the day it began. A Frost Script: close("longshort").',
    keywords: 'long short ratio accounts positioning sentiment crowd longs shorts binance bybit okx frost script',
  },
  'tradoor.coinbasepremium': {
    name: 'Coinbase Premium',
    where: 'own pane',
    about: 'How far Coinbase’s dollar price sits above or below Binance’s tether price, in percent, each bar: buyers in the United States paying up, or selling harder. A Frost Script: close("coinbase-spot@USD") against close("binance-spot").',
    keywords: 'coinbase premium index gap spread usd usdt us demand binance frost script',
  },
  'tradoor.delivery': {
    name: 'Delivery %',
    where: 'own pane',
    about: 'An NSE stock’s delivery each day: the share of its traded shares taken into demat rather than squared off, from NSE’s daily file, with its average over the last days. Teal above a level (60%) or well above that average (1.3×). Nothing on other markets. A Frost Script: delivery, and delivered, the shares.',
    keywords: 'delivery deliverable delivered percent % nse india stock demat holding accumulation volume bhavcopy frost script',
  },
  'tradoor.flowmarks': {
    name: 'Net Taker Flow Marks',
    where: 'on candles',
    about: 'Bars whose net taker flow in dollars ran past a size, marked where they closed, the dot larger each time the flow doubles it: from each bar’s own buyers, so as far back as the chart goes, on any market. A Frost Script to copy and change: add another exchange’s flow with delta("bybit-perp").',
    keywords: 'flow net taker marks delta buyers sellers orderflow aggressor big minute dots frost script',
  },
  'tradoor.fvg': {
    name: 'FVG Order Blocks',
    where: 'on candles',
    about: 'Fair value gaps, three bars whose first and third never traded at the same price, shaded with their size in percent, and the block each starts: one ATR deep on its far side, carried right until a close goes through it, the latest few each way. A Frost Script: each new gap is an alert(…).',
    keywords: 'fvg fair value gap imbalance order block ob smart money smc ict zone supply demand liquidity void frost script',
  },
  'tradoor.emacross': {
    name: 'EMA Cross',
    where: 'on candles',
    about: 'A fast and a slow EMA, 9 and 21 to start with, an Up mark where the fast one goes above and Down where it goes below. Each cross is an alert(…), so it can be an alert of its own: Alerts, Script. A Frost Script, its whole source in the editor.',
    keywords: 'ema cross crossover crossunder exponential moving average fast slow 9 21 golden death signal alert frost script',
  },
  'tradoor.smacross': {
    name: 'SMA Cross',
    where: 'on candles',
    about: 'A fast and a slow SMA, 50 and 200 to start with, Golden where the fast one goes above and Death where it goes below. Each cross is an alert(…), so it can be an alert of its own: Alerts, Script. A Frost Script, its whole source in the editor.',
    keywords: 'sma cross crossover crossunder simple moving average fast slow 50 200 golden cross death cross signal alert frost script',
  },
  'tradoor.obv': {
    name: 'On-Balance Volume',
    where: 'own pane',
    about: 'A bar’s volume added when it closes up and taken away when it closes down, kept as a running total, with an SMA or EMA of it: in coins or dollars. A Frost Script.',
    keywords: 'obv on balance volume flow accumulation distribution frost script',
  },
};

export const SCRIPTS: Record<string, string> = { 'tradoor.cvdaggregated': cvdaggregated, 'tradoor.aggregatedvolume': aggregatedvolume, 'tradoor.aggregatedliquidations': aggregatedliquidations, 'tradoor.aggregatedfunding': aggregatedfunding, 'tradoor.longshortratio': longshortratio, 'tradoor.coinbasepremium': coinbasepremium, 'tradoor.delivery': delivery, 'tradoor.expmove': expmove, 'tradoor.rsindex': rsindex, 'tradoor.emaribbon': emaribbon, 'tradoor.dpz': dpz, 'tradoor.rsiribbon': rsiribbon, 'tradoor.trendstrength': trendstrength, 'tradoor.flowmarks': flowmarks, 'tradoor.fvg': fvg, 'tradoor.obv': obv, 'tradoor.ppv': ppv, 'tradoor.emacross': emacross, 'tradoor.smacross': smacross };

/** One of them, as the Community gives a script; not found, as it says so. */
export function builtIn(id: string): CommunityScript & { source: string } {
  const b = BUILT_IN[id];
  if (!b) throw Object.assign(new Error('no such script'), { status: 404 });
  return { id, name: b.name, source: SCRIPTS[id]!, about: b.about, preview: null, username: 'stonky', updated: 0, created: 0 };
}

/** The built-ins a script cannot be written for, and why: each reads what a script is not given. */
export const UNWRITTEN: Record<string, string> = {
  liquidations: 'It reads the liquidations the exchanges report as they happen. A script is given the chart’s candles alone.',
  vpvr: 'It reads the bars on screen, which change as you scroll and zoom. A script works out each bar from the bars before it.',
  oi: 'It is drawn by the chart itself, from the open interest the Stonky server records. A script reads the same with close("oi"), or open, high and low of it; "oi:ETH" another coin’s.',
  vwaplevels: 'It reads hourly and daily bars the chart loads beside its own, back to the start of last year, so a minute chart has the year’s levels. A script is given the chart’s own bars alone.',
  liqmap: 'It reads the server’s estimate of where open positions would be liquidated, worked out from every exchange’s open interest. A script is given the candles alone.',
};

/** To start from in the editor: the built-ins, and Stonky's own scripts. */
export const EXAMPLES: { name: string; source: string }[] = [...Object.values(SOURCES), { name: 'CVD Aggregated', source: cvdaggregated }, { name: 'Aggregated Volume', source: aggregatedvolume }, { name: 'Aggregated Liquidations', source: aggregatedliquidations }, { name: 'Aggregated Funding', source: aggregatedfunding }, { name: 'Long/Short Ratio', source: longshortratio }, { name: 'Coinbase Premium', source: coinbasepremium }, { name: 'Delivery %', source: delivery }, { name: 'Relative strength vs index', source: rsindex }, { name: 'EMA Ribbon', source: emaribbon }, { name: 'Dynamic Price Zones (DPZ)', source: dpz }, { name: 'RSI Ribbon', source: rsiribbon }, { name: 'Trend Strength', source: trendstrength }, { name: 'On-Balance Volume', source: obv }, { name: 'Pocket Pivot Volume', source: ppv }, { name: 'FVG Order Blocks', source: fvg }, { name: 'EMA Cross', source: emacross }, { name: 'SMA Cross', source: smacross }];

export const NEW_FORMULA = `// My indicator
// Lines that start with // are notes. Each line below is worked out on every bar.
input length = 20 min 2 max 500 "Length"
average = ema(close, length)
plot(average, "Average", blue)
mark(crossover(close, average), "Up", below, green)
`;

