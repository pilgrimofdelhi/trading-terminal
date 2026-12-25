/**
 * Mock server answers for the responsive audit (scripts/responsive-audit.mjs):
 * realistic Indian market data with the long names, big rupee figures and
 * negative values that stretch a layout. Every `/api/*` request the panels
 * make is answered here; anything not listed gets a 404 `{error}`, which shows
 * the panel's own error or empty state (worth auditing too).
 */
import { MOCK_MY_ENTRY, MOCK_MY_EXIT, MOCK_PARTS, MOCK_PLANS, MOCK_TRACK, MOCK_TRACKS } from './mock-plans.mjs';
import { MOCK_EXITS, MOCK_TRENDS, MOCK_WEEKLY_RSI } from './mock-exits.mjs';
import { MOCK_TRADEBOOK } from './mock-tradebook.mjs';

const DAY = 86_400_000;
const NOW = Date.UTC(2026, 11, 15, 6, 0);

/** A repeatable pseudo-random walk per symbol. */
function seeded(s) {
  let h = 7;
  for (const ch of s) h = (h * 31 + ch.charCodeAt(0)) % 100_000;
  return () => (h = (h * 9301 + 49_297) % 233_280) / 233_280;
}

/**
 * Markets drawn to a range of their own, for the price scale's labels (Chart settings scenes): RELIANCE swings
 * between about ₹1,150 and ₹1,420 as on the owner's chart, MRF near ₹1,20,000, IDEA at ₹3-4.
 */
const SHAPES = { RELIANCE: [1_285, 0.11], MRF: [120_000, 0.08], IDEA: [3.4, 0.12] };
const shapeOf = (symbol) => Object.entries(SHAPES).find(([k]) => symbol.startsWith(k))?.[1];

/** A shaped market's bars on these days: a slow swing about its middle, the same day for day whichever request asks. */
function shaped(symbol, days) {
  const [mid, swing] = shapeOf(symbol);
  const at = (t) => {
    const d = t / DAY;
    return mid * (1 + swing * Math.sin(d / 30) + 0.012 * Math.sin(d * 1.7) + 0.008 * Math.sin(d * 4.1));
  };
  return days.map((t) => {
    const o = at(t - DAY);
    const c = at(t);
    const hi = Math.max(o, c) * (1 + 0.004 + 0.004 * Math.abs(Math.sin(t / DAY * 2.3)));
    const lo = Math.min(o, c) * (1 - 0.004 - 0.004 * Math.abs(Math.cos(t / DAY * 1.9)));
    // Now and then a day of three to four times the volume, as results or a breakout bring (Volume candles scenes).
    const spike = Math.sin((t / DAY) * 0.37) > 0.9 ? 3 + Math.abs(Math.sin(t / DAY * 5.3)) : 1;
    return [t, +o.toFixed(2), +hi.toFixed(2), +lo.toFixed(2), +c.toFixed(2), Math.round((1e5 + 4e6 * Math.abs(Math.sin(t / DAY))) * spike)];
  });
}

function candles(symbol, limit = 260) {
  const r = seeded(symbol);
  const days = [];
  for (let t = NOW - 400 * DAY; days.length < limit; t += DAY) if (new Date(t).getUTCDay() % 6) days.push(t);
  if (shapeOf(symbol)) return shaped(symbol, days.slice(-limit));
  let c = symbol.startsWith('NIFTY') ? 24_000 : 400 + r() * 2400;
  return days.slice(-limit).map((t) => {
    const o = c;
    c *= 1 + (r() - 0.48) * 0.035;
    const hi = Math.max(o, c) * (1 + r() * 0.01);
    const lo = Math.min(o, c) * (1 - r() * 0.01);
    return [t, +o.toFixed(2), +hi.toFixed(2), +lo.toFixed(2), +c.toFixed(2), Math.round(1e5 + r() * 9e6)];
  });
}

/**
 * An NSE session's intraday bars, 09:15 to 15:30 IST (03:45 to 10:00 UTC), each
 * `interval` long from the open, on weekdays up to NOW: the day's swing plus a
 * slow trend, the same whichever request asks. Those opening before `end`.
 */
function intraday(symbol, interval, end, limit) {
  const ms = Number(interval.slice(0, -1)) * (interval.endsWith('h') ? 3_600_000 : 60_000);
  // The same prices whatever the bar's length: an hour's candle is its twelve five-minute bars'.
  const base = symbol.startsWith('NIFTY') ? 24_000 : 400 + seeded(symbol)() * 2400;
  const r = seeded(`${symbol}:${interval}`);
  const at = (t) => base * (1 + 0.06 * Math.sin(t / DAY / 9) + 0.012 * Math.sin(t / 3_600_000 / 1.3) + 0.006 * Math.sin(t / 600_000 / 2.1));
  const rows = [];
  for (let day = Math.floor(NOW / DAY) * DAY; rows.length < limit && day > NOW - 400 * DAY; day -= DAY) {
    if (!(new Date(day).getUTCDay() % 6)) continue;
    const bars = [];
    for (let t = day + 13_500_000; t < day + 36_000_000 && t <= NOW; t += ms) {
      if (t >= end) continue;
      const o = at(t - ms / 2);
      const c = at(t + ms / 2);
      bars.push([t, +o.toFixed(2), +(Math.max(o, c) * (1 + 0.0015 * r())).toFixed(2), +(Math.min(o, c) * (1 - 0.0015 * r())).toFixed(2), +c.toFixed(2), Math.round(2e4 + r() * 3e5)]);
    }
    rows.unshift(...bars);
  }
  return rows.slice(-limit);
}

/**
 * Years of weekday closes, for what pages back through a whole history (Seasonality):
 * answered when a request asks for more than a chart's first page, or for bars before a time.
 */
const HISTORY_FROM = Date.UTC(2009, 0, 1, 6, 0);
const histories = new Map();
function history(symbol, end, limit) {
  if (!histories.has(symbol) && shapeOf(symbol)) {
    const days = [];
    for (let t = HISTORY_FROM; t <= NOW; t += DAY) if (new Date(t).getUTCDay() % 6) days.push(t);
    histories.set(symbol, shaped(symbol, days));
  }
  if (!histories.has(symbol)) {
    const r = seeded(`${symbol}:history`);
    const rows = [];
    let c = symbol.startsWith('NIFTY') ? 2_900 : 40 + r() * 200;
    for (let t = HISTORY_FROM; t <= NOW; t += DAY) {
      if (!(new Date(t).getUTCDay() % 6)) continue;
      const o = c;
      c *= 1 + (r() - 0.485) * 0.03;
      rows.push([t, +o.toFixed(2), +(Math.max(o, c) * 1.005).toFixed(2), +(Math.min(o, c) * 0.995).toFixed(2), +c.toFixed(2), Math.round(1e5 + r() * 9e6)]);
    }
    // The chart's stock: one day of some 30 × its usual volume, 40 sessions back, as a block deal brings
    // (Pocket Pivot Volume's "Tall spikes": the other bars kept tall, trade-flows --only pocket).
    if (symbol.startsWith('MACPOWER') && rows.length > 40) rows[rows.length - 40][5] = 30 * 4_600_000;
    histories.set(symbol, rows);
  }
  const rows = histories.get(symbol).filter((row) => end === null || row[0] <= end);
  return rows.slice(-limit);
}

const STOCKS = [
  ['MACPOWER', 'Industrial Machinery & Heavy Electrical Equipment Manufacturers', 'Capital Goods', ['Capital Goods & Engineering', 'Make in India Manufacturing']],
  ['RELIANCE', 'Refineries & Marketing', 'Oil, Gas & Consumable Fuels', ['Conglomerates', 'Nifty Heavyweights']],
  ['HDFCBANK', 'Private Sector Bank', 'Financial Services', ['Banking']],
  ['BAJAJ_AUTO', 'Two & Three Wheelers', 'Automobile and Auto Components', ['EV Transition']],
  ['M_M', 'Passenger Cars & Utility Vehicles', 'Automobile and Auto Components', ['EV Transition']],
  ['TCS', 'Computers - Software & Consulting', 'Information Technology', ['IT Services Exporters']],
  ['SAILIFE', 'Pharmaceuticals - Contract Research & Manufacturing Services', 'Healthcare', ['CRDMO']],
  ['BEL', 'Aerospace & Defense', 'Capital Goods', ['Defence', 'PSU']],
  ['HAL', 'Aerospace & Defense', 'Capital Goods', ['Defence', 'PSU']],
  ['RVNL', 'Civil Construction', 'Construction', ['Railways', 'PSU']],
  ['KAYNES', 'Industrial Machinery & Heavy Electrical Equipment Manufacturers', 'Capital Goods', ['Electronics Manufacturing Services']],
  ['TEXRAIL', 'Industrial Machinery & Heavy Electrical Equipment Manufacturers', 'Capital Goods', ['Railways']],
  ['JYOTICNC', 'Industrial Machinery & Heavy Electrical Equipment Manufacturers', 'Capital Goods', ['Capital Goods & Engineering']],
  ['GRSE', 'Ship Building & Allied Services', 'Capital Goods', ['Defence', 'PSU']],
];

function health([sym, industry, sector, themes], i) {
  const r = seeded(sym);
  const close = sym === 'MACPOWER' ? 2480.4 : +(200 + r() * 9800).toFixed(2);
  return {
    market: `index:${sym}_NS`,
    close,
    change: sym === 'MACPOWER' ? -0.95 : +((r() - 0.5) * 9).toFixed(2),
    ret1m: +((r() - 0.4) * 30).toFixed(1),
    ret3m: +((r() - 0.4) * 60).toFixed(1),
    ret6m: +((r() - 0.4) * 90).toFixed(1),
    ret1y: i % 4 === 3 ? -38.4 : +((r() - 0.2) * 220).toFixed(1),
    sma20: close * 0.97,
    sma50: close * 0.93,
    sma200: close * 0.82,
    rising200: true,
    high52: close * 1.12,
    low52: close * 0.32,
    atr: close * 0.034,
    rs: Math.round(40 + r() * 59),
    template: i % 2 === 0,
    vol_ratio: +(0.4 + r() * 4).toFixed(2),
    delivery: +(20 + r() * 60).toFixed(1),
    delivery_avg: +(20 + r() * 60).toFixed(1),
    adr: +(1 + r() * 5).toFixed(2),
    band: i % 3 ? '20' : 'No Band',
    mcap: sym === 'RELIANCE' ? 18_45_678.9 : sym === 'MACPOWER' ? 2481 : Math.round(500 + r() * 1_50_000),
    industry,
    sector,
    themes,
  };
}

const quarterCols = ['Sep 2023', 'Dec 2023', 'Mar 2024', 'Jun 2024', 'Sep 2024', 'Dec 2024', 'Mar 2025', 'Jun 2025', 'Sep 2025', 'Dec 2025', 'Mar 2026', 'Sep 2026'];
const yearCols = ['Mar 2015', 'Mar 2016', 'Mar 2017', 'Mar 2018', 'Mar 2019', 'Mar 2020', 'Mar 2021', 'Mar 2022', 'Mar 2023', 'Mar 2024', 'Mar 2025', 'TTM'];
/** A line's figures: a steady trend, with a wobble of its own a period (the heatmap's shades, better and worse, each have a cell). */
const wobble = (label, i) => 1 + 0.09 * Math.sin(i * 1.9 + label.length);
const tbl = (cols, rows) => ({ columns: cols, rows: rows.map(([label, base, step, neg]) => ({ label, values: cols.map((_, i) => +((neg ? -1 : 1) * (base + step * i) * (step ? wobble(label, i) : 1)).toFixed(2)) })) });

export function financials(ticker) {
  return {
    ticker,
    fetched_at: NOW - 2 * DAY,
    consolidated: true,
    ratios: [
      ['Market Cap', '₹ 1,23,45,678 Cr.'],
      ['Current Price', '₹ 2,480'],
      ['High / Low', '₹ 2,766 / 790'],
      ['Stock P/E', '112'],
      ['Book Value', '₹ 127'],
      ['Dividend Yield', '0.00 %'],
      ['ROCE', '19.6 %'],
      ['ROE', '15.4 %'],
      ['Face Value', '₹ 10.00'],
    ],
    tables: {
      quarters: tbl(quarterCols, [['Sales', 12_345.6, 812.4], ['YoY Sales growth', 12, 1.5], ['Expenses', 10_234.5, 700], ['Operating Profit', 2111, 112], ['OPM %', 17, 0.3], ['Other Income', -45.2, 3], ['Interest', 122, 4], ['Depreciation', 345, 12], ['Profit before tax', 1600, 90], ['Tax %', 25, 0], ['Net Profit', -1_234.5, 310], ['EPS in Rs', 12.3, 1.1]]),
      'profit-loss': tbl(yearCols, [['Sales', 1_23_456.7, 9876.5], ['Sales growth', 8, 1], ['Expenses', 1_00_234.5, 8000], ['Operating Profit', 23_222.2, 1876], ['OPM %', 18, 0.2], ['Other Income', 1200, 40], ['Interest', 900, 30], ['Depreciation', 4500, 200], ['Profit before tax', 19_000, 1600], ['Tax %', 25, 0], ['Net Profit', 14_250, 1200], ['EPS in Rs', 45.5, 3.2], ['Dividend Payout %', 20, 0.5]]),
      'balance-sheet': tbl(yearCols, [['Equity Capital', 1600, 0], ['Reserves', 70_300, 5000], ['Borrowings', 12_000, -300], ['Other Liabilities', 33_000, 2000], ['Total Liabilities', 1_16_900, 6700], ['Fixed Assets', 50_000, 3000], ['CWIP', 4000, 100], ['Investments', 20_000, 1500], ['Other Assets', 42_900, 2100], ['Total Assets', 1_16_900, 6700]]),
      'cash-flow': tbl(yearCols, [['Cash from Operating Activity', 15_000, 1200], ['Cash from Investing Activity', 9000, 400, true], ['Cash from Financing Activity', 4000, 200, true], ['Net Cash Flow', 2000, 600], ['Free Cash Flow', 6000, 800], ['CFO/EBITDA', 80, 1]]),
      ratios: tbl(yearCols, [['Debtor Days', 60, -1], ['Inventory Days', 90, 2], ['Days Payable', 70, 1], ['Cash Conversion Cycle', 80, 0], ['Working Capital Days', 45, 1], ['ROCE %', 18, 0.4]]),
      shareholding: tbl(quarterCols.slice(-8), [['Promoters', 55.2, -0.1], ['FIIs', 12.3, 0.4], ['DIIs', 9.8, 0.3], ['Public', 22.7, -0.6], ['No. of Shareholders', 1_23_456, 4567]]),
    },
  };
}

const SECTOR_NAMES = ['Capital Goods', 'Financial Services', 'Information Technology', 'Healthcare', 'Metals & Mining', 'Realty', 'Power', 'Fast Moving Consumer Goods', 'Automobile and Auto Components', 'Chemicals', 'Construction', 'Construction Materials', 'Consumer Durables', 'Consumer Services', 'Diversified', 'Forest Materials', 'Media, Entertainment & Publication', 'Oil, Gas & Consumable Fuels', 'Services', 'Telecommunication', 'Textiles', 'Utilities'];
const INDUSTRY_NAMES = [...new Set(STOCKS.map((s) => s[1]))];
const THEME_NAMES = [...new Set(STOCKS.flatMap((s) => s[3]))];
const group = (kind, name, k) => ({ kind, name, sector: kind === 'industry' ? 'Capital Goods' : null, markets: STOCKS.slice(0, 3 + (k % 6)).map((s) => `index:${s[0]}_NS`), advancing: 12 + k, declining: 30 - k, change: +((k % 7) - 3.2).toFixed(2), above50: 20 + ((k * 7) % 70), ret1m: +((k % 9) - 4.5).toFixed(1), ret3m: +((k % 13) - 5).toFixed(1), vs_nifty3m: +((k % 11) - 5).toFixed(1), rs: 30 + ((k * 13) % 69) });

/**
 * Sector seasonality's closes as the server sends them (bins/server sector_season.rs) to the owner: the first close
 * and each month's last, to NOW, a walk per name. NSE's own files from 2018 (`nseFrom`); before, Dhan's daily bars
 * (`older: 'some'`): Stonky's groups from 2012 (worked back from their members), NSE's indices from 2016, NIFTY 50 from 2006.
 */
function monthCloses(name, fromYear = 2012, startMonth = 0) {
  const r = seeded(`ssn:${name}`);
  const drift = (r() - 0.45) * 0.03;
  const out = [];
  let c = 1_000 + r() * 9_000;
  let t = Date.UTC(fromYear, startMonth, 2);
  out.push([t, +c.toFixed(2)]);
  for (let y = fromYear, m = startMonth; Date.UTC(y, m, 1) <= NOW; m === 11 ? ((m = 0), y++) : m++) {
    const last = Math.min(Date.UTC(y, m + 1, 0), Math.floor(NOW / DAY) * DAY);
    c *= 1 + drift + (r() - 0.5) * 0.16 + (m === 2 ? -0.02 : m === 10 ? 0.025 : 0);
    out.push([last, +c.toFixed(2)]);
  }
  return out;
}
const NSE_SECTOR_NAMES = [['Nifty Auto', 'sector', 'Automobile and Auto Components'], ['Nifty Bank', 'theme', 'Banking'], ['Nifty Consumer Durables', 'sector', 'Consumer Durables'], ['Nifty Financial Services', 'sector', 'Financial Services'], ['Nifty FMCG', 'sector', 'Fast Moving Consumer Goods'], ['Nifty Healthcare', 'sector', 'Healthcare'], ['Nifty IT', 'sector', 'Information Technology'], ['Nifty Media', 'sector', 'Media, Entertainment & Publication'], ['Nifty Metal', 'sector', 'Metals & Mining'], ['Nifty Oil & Gas', 'sector', 'Oil, Gas & Consumable Fuels'], ['Nifty Pharma', 'industry', 'Pharmaceuticals - Contract Research & Manufacturing Services'], ['Nifty Private Bank', 'industry', 'Private Sector Bank'], ['Nifty PSU Bank', 'theme', 'PSU Banks'], ['Nifty Realty', 'sector', 'Realty'], ['Nifty India Defence', 'theme', 'Defence'], ['Nifty Commodities']];
const groupSymbol = (kind, name) => `${kind === 'sector' ? 'SEC' : kind === 'industry' ? 'IND' : 'TH'}_${name.toUpperCase().replace(/[^A-Z0-9]+/g, '_').replace(/^_|_$/g, '')}_SX`;
export function sectorSeason(source) {
  const nifty = { name: 'Nifty 50', market: 'index:NIFTY_50_NSEI', closes: monthCloses('NIFTY 50', 2006) };
  const series =
    source === 'nse'
      ? NSE_SECTOR_NAMES.map(([name, kind, group]) => ({ name, market: `index:${name.toUpperCase().replace(/[^A-Z0-9]/g, '_')}_NSEI`, closes: monthCloses(name, name === 'Nifty India Defence' ? 2024 : 2016, name === 'Nifty India Defence' ? 5 : 0), groups: kind ? [[kind, group]] : [] }))
      : (source === 'sector' ? SECTOR_NAMES : source === 'industry' ? INDUSTRY_NAMES : THEME_NAMES).map((name) => ({ name, market: `index:${groupSymbol(source, name)}`, closes: monthCloses(name), groups: [[source, name]] }));
  return { source, asOf: Math.floor(NOW / DAY) * DAY, nseFrom: Date.UTC(2018, 0, 1), older: 'some', nifty, series };
}
export function sectorSeasonStocks(market) {
  const all = ['nse', 'sector', 'industry', 'theme'].flatMap((s) => sectorSeason(s).series);
  const hit = all.find((s) => s.market === market);
  if (!hit) return undefined;
  const groups = hit.groups ?? [];
  const inGroup = ([, industry, sector, themes]) => groups.some(([k, n]) => (k === 'sector' ? sector === n : k === 'industry' ? industry === n : themes.includes(n)));
  // A list to read in every case: the group's own stocks, else the first eight.
  const members = groups.length ? (STOCKS.filter(inGroup).length ? STOCKS.filter(inGroup) : STOCKS.slice(0, 8)) : [];
  return { market, name: hit.name, groups, nseFrom: Date.UTC(2018, 0, 1), stocks: members.map(([t]) => ({ market: `index:${t}_NS`, ticker: t, name: t === 'MACPOWER' ? 'Macpower CNC Machines Limited' : t, closes: monthCloses(t, t === 'SAILIFE' ? 2023 : 2014, t === 'SAILIFE' ? 3 : 0) })) };
}

const pick = (t, score, tags, k) => ({ market: `index:${t}_NS`, ticker: t, name: t === 'MACPOWER' ? 'Macpower CNC Machines Limited' : t, close: 1_234.5 + k * 321, change: k % 2 ? -2.35 : 4.2, volume: 12_34_567 * (k + 1), vol_ratio: 2.1, rs: 92 - k, note: `Score ${score} · VCP tightening near the 52-week high`, sector: 'Industrial Machinery & Heavy Electrical Equipment Manufacturers', pick: { score, parts: [['RS', 22, 25], ['Earnings', 19, 25], ['Setup', 14, 20], ['Demand', 11, 15], ['Sector', 8, 10], ['Screens', 4, 5]], tags, stop: 1_180.25, risk: 4.4, why: 'Profit +62% · Sales +28% (Sep 2026) · ROCE 24% · Order book ₹1,23,456 Cr' } });

const BREADTH_DAY = (i) => ({ day: Math.floor((NOW - (29 - i) * DAY) / DAY), stocks: 2_000, advancing: 900 + i * 13, declining: 1_000 - i * 11, up4: 120 + i, down4: 80, up25q: 300, down25q: 120, up13x34: 400, down13x34: 220, above50: 1_000 + i * 5, of50: 1_900, above200: 950, of200: 1_800, highs: 64, lows: 21, above20: 1_100, of20: 1_950, near_high: 230 });

const TRADE = {
  id: 'paper-20261214-MACPOWER-1', source: 'paper', market: 'index:MACPOWER_NS', symbol: 'MACPOWER', template: 'PDH breakout with a very long template name', origin: 'ticket', side: 'long', product: 'mis', productPath: 'MIS', status: 'closed',
  entryTime: Date.UTC(2026, 11, 14, 4, 36), entryDay: '2026-12-14', entryPrice: 2_401.6, plannedEntry: 2_401.75, slippageRs: -272.7, slippageBps: -14.7, initialStop: 2_350, stopBasis: 'dayLow', qty: 1_818, riskRs: 94_726.8, riskPct: 0.47,
  partials: [{ ts: Date.UTC(2026, 11, 14, 4, 51), qty: 909, price: 2_455.7, expected: 2_455.6, reason: '+4%', gap: false }],
  exits: [{ ts: Date.UTC(2026, 11, 14, 6, 40), qty: 909, price: 2_485.95, expected: 2_486, reason: 'trail', gap: false }],
  exitTime: Date.UTC(2026, 11, 14, 6, 40), exitDay: '2026-12-14', exitPrice: 2_475.825, exitReason: 'trail', holdingMs: 124 * 60_000, pnlGross: 1_34_681.05,
  charges: { brokerage: 60, stt: 48.1, exchange: 11.2, sebi: 0.38, gst: 12.87, stamp: 5.54, dp: 0, total: 138.09 }, interest: 0, pnlNet: 1_34_542.96, rMultiple: 1.63, maeR: 0.2, mfeR: 2.1, maeRs: 945.36, mfeRs: 9_926.28, rvol: 2.5, pdh: 2_400, abovePdhPct: 1.6, entryNo: 1, review: null, carried: false,
  autoTags: ['partial', 'trailed-out'], tags: ['A+', 'Momentum ignition'], notes: 'Clean breakout above PDH on 2.5× RVol; partial at +4%, trailed the rest.', rating: 4, linked: null,
};
const trades = Array.from({ length: 14 }, (_, i) => ({ ...TRADE, id: `${TRADE.id}-${i}`, symbol: STOCKS[i % STOCKS.length][0], market: `index:${STOCKS[i % STOCKS.length][0]}_NS`, pnlNet: i % 3 ? -23_456.78 : 1_23_456.9, rMultiple: i % 3 ? -1 : 2.4, entryDay: `2026-12-${String(1 + i).padStart(2, '0')}`, exitDay: `2026-12-${String(1 + i).padStart(2, '0')}`, status: i === 0 ? 'open' : 'closed', ...(i % 4 === 1 ? { regime: { state: i % 8 === 1 ? 'choppy' : 'down', probability: 0.7, multiplier: i % 8 === 1 ? 0.6 : 0.3, fullQty: 2_000 } } : {}) }));
const GROUP = (key) => ({ key, trades: 12, wins: 7, losses: 5, winRate: 58.3, grossPnl: 1_23_456.7, netPnl: -1_12_345.6, totalR: 3.5, avgR: 0.29, profitFactor: 1.8 });

const account = {
  broker: 'dhan', asOf: NOW, stale: false, error: null,
  funds: { available: 12_34_567.89, used: 4_56_789.1, collateral: 98_76_543.21, withdrawable: 11_11_111.11, sodLimit: 17_00_000, receivable: -12_345.6, blockedPayout: 0 },
  positions: STOCKS.slice(0, 6).map(([s], i) => ({ market: `index:${s}_NS`, symbol: s, exchange: 'NSE_EQ', product: ['intraday', 'cnc', 'margin', 'mtf'][i % 4], side: i % 3 === 2 ? 'short' : 'long', netQty: 1_250 * (i + 1), buyQty: 1_250, sellQty: 0, buyAvg: 2_401.55, sellAvg: 0, avgPrice: 2_401.55, ltp: 2_480.4, realised: -12_345.67, unrealised: i % 2 ? -98_765.43 : 1_23_456.78, dayPnl: 45_678.9, carryForward: i % 2 === 0 })),
  holdings: STOCKS.map(([s], i) => ({ market: `index:${s}_NS`, symbol: s, isin: `INE${String(100000 + i)}A01011`, qty: 12_345, t1Qty: 10, mtfQty: i % 3 ? 0 : 500, mtfT1Qty: 0, availableQty: 12_335, collateralQty: 0, avgCost: 1_234.56, ltp: 2_480.4, value: 3_06_20_538, invested: 1_52_41_123, pnl: i % 4 === 1 ? -12_34_567.89 : 1_53_79_415, pnlPct: i % 4 === 1 ? -18.7 : 100.9, dayChange: -45_678.9 })),
  orders: STOCKS.slice(0, 8).map(([s], i) => ({ id: `ORD${1_000_000 + i}`, market: `index:${s}_NS`, symbol: s, side: i % 2 ? 'sell' : 'buy', qty: 1_250, filledQty: i % 3 ? 1_250 : 0, remainingQty: i % 3 ? 0 : 1_250, price: 2_480.4, triggerPrice: i % 4 === 0 ? 2_350.05 : 0, avgPrice: 2_480.15, type: ['limit', 'market', 'sl', 'slm'][i % 4], product: 'CNC', validity: 'DAY', status: ['TRADED', 'PENDING', 'REJECTED', 'CANCELLED'][i % 4], time: NOW - i * 600_000, updated: NOW - i * 500_000, error: i % 4 === 2 ? 'RMS:Margin Exceeds, Required:1,23,45,678.90 Available:12,34,567.89 for order' : null, tag: i % 2 ? 'stonky-auto-pdh' : null })),
  trades: STOCKS.slice(0, 8).map(([s], i) => ({ id: `TRD${2_000_000 + i}`, orderId: `ORD${1_000_000 + i}`, market: `index:${s}_NS`, symbol: s, side: i % 2 ? 'sell' : 'buy', qty: 1_250, price: 2_480.15, product: 'CNC', time: NOW - i * 600_000 })),
  totals: { invested: 1_52_41_12_345, current: 3_06_20_53_812, holdingsPnl: 1_53_79_41_467, dayPnl: -12_34_567.89, positionsRealised: -12_345.67, positionsUnrealised: 1_23_456.78 },
};

const ALERT = (i) => ({ id: i, market: `index:${STOCKS[i % STOCKS.length][0]}_NS`, condition: 'crossing', price: 2_480.4 + i, message: i % 2 ? 'Breakout above the weekly pivot with volume — check the delivery % before adding' : null, active: i % 3 !== 0, createdAt: NOW - i * DAY, triggeredAt: i % 3 === 0 ? NOW - i * 3_600_000 : null, triggerPrice: i % 3 === 0 ? 2_481 : null, startPrice: 2_400 });

/** The mock stock's last close, and prices on its tick: the chart's paper lines sit about it. */
const LAST = () => history('MACPOWER_NS', null, 500).at(-1)[4];
const tick = (v) => Math.round(v * 20) / 20;
/** The paper position of the mock stock, about its price: its average under it, its stop and target either side. */
const CHART_POSITION = () => ({ entry: tick(LAST() * 0.98), initialStop: tick(LAST() * 0.96), stop: tick(LAST() * 0.965), slLimit: tick(LAST() * 0.96), ltp: LAST(), target: tick(LAST() * 1.045) });

/** Company names for the Screener's export (the pictures show them). */
const COMPANY = { MACPOWER: 'Macpower CNC Machines', RELIANCE: 'Reliance Industries', HDFCBANK: 'HDFC Bank', BAJAJ_AUTO: 'Bajaj Auto', M_M: 'Mahindra & Mahindra', TCS: 'Tata Consultancy Services', SAILIFE: 'Sai Life Sciences', BEL: 'Bharat Electronics', HAL: 'Hindustan Aeronautics', RVNL: 'Rail Vikas Nigam', KAYNES: 'Kaynes Technology India', TEXRAIL: 'Texmaco Rail & Engineering', JYOTICNC: 'Jyoti CNC Automation', GRSE: 'Garden Reach Shipbuilders & Engineers' };

/**
 * A screen's export rows as the server answers them (bins/server screen_export.rs): the hits' own
 * figures, a month of closes for the sparkline, the extremes (every third stock made its all-time high
 * on the newest day) and the latest quarter's growth (one stock with none read yet).
 */
export function exportAnswer(screens, id) {
  const screen = screens.screens.find((s) => s.id === id);
  if (!screen) return undefined;
  const rows = screen.hits.map((h, k) => {
    const sym = h.ticker;
    const r = seeded(`${sym}:export:${k}`);
    const bars = candles(`${sym}_NS:${k}`, 70);
    const scale = h.close / bars.at(-1)[4];
    const closes = bars.slice(-22).map((b) => +(b[4] * scale).toFixed(2));
    const highs = bars.map((b) => b[2] * scale);
    const last = bars.at(-1);
    const dayHigh = +(last[2] * scale).toFixed(2);
    const top = k % 3 === 0;
    // At the high: the newest day's high the highest of all, the close a little under it.
    const high52 = top ? h.close * 1.006 : Math.max(...highs, h.close * 1.01);
    const ath = top ? high52 : high52 * (1 + r() * 0.25);
    return {
      market: h.market, ticker: sym, name: COMPANY[sym] ?? h.name ?? sym, close: h.close, change: h.change,
      mcap: sym === 'RELIANCE' ? 18_45_678.9 : Math.round(500 + r() * 1_50_000), rs: h.rs, rvol: h.vol_ratio, delivery: +(20 + r() * 60).toFixed(1),
      dayHigh: top ? +ath.toFixed(2) : dayHigh, dayLow: +(last[3] * scale).toFixed(2), ath: +ath.toFixed(2), high52: +high52.toFixed(2), low52: +(Math.min(...bars.map((b) => b[3])) * scale * 0.8).toFixed(2),
      ret1m: +((closes.at(-1) / closes[0] - 1) * 100).toFixed(2), ret3m: +((h.close / (bars.at(-64)[4] * scale) - 1) * 100).toFixed(2), closes,
      quarter: k === 4 ? null : 'Sep 2026', salesYoy: k === 4 ? null : +((r() - 0.2) * 80).toFixed(1), profitYoy: k === 4 ? null : +((r() - 0.3) * 140).toFixed(1), pe: +(12 + r() * 80).toFixed(1), roe: +(5 + r() * 30).toFixed(1),
    };
  });
  return { exchange: screens.exchange, asOf: Math.floor(screens.asOf / DAY) * DAY, builtAt: screens.asOf, provisional: null, screen: { id: screen.id, name: screen.name, group: screen.group }, rows };
}

/** The JSON answer for an `/api` path and query, or undefined for a 404. */
/**
 * The owner's market regime (bins/server regime.rs), as the server answers it: two and a half
 * years of out-of-sample days moving through uptrends, choppy spells and a downtrend, today choppy.
 */
export function regimeReport(state = 'choppy') {
  const r = seeded('regime');
  const history = [];
  let close = 17_800;
  const plan = [['up', 120], ['choppy', 60], ['down', 45], ['choppy', 40], ['up', 160], ['choppy', 35], ['up', 110], ['down', 30], ['choppy', 30]];
  let t = NOW - 884 * DAY;
  for (const [s, n] of plan)
    for (let i = 0; i < n; i++) {
      do t += DAY;
      while (!(new Date(t).getUTCDay() % 6));
      close *= 1 + (s === 'up' ? 0.0009 : s === 'down' ? -0.0016 : 0) + (r() - 0.5) * (s === 'down' ? 0.03 : 0.014);
      const lead = 0.55 + r() * 0.4;
      const rest = 1 - lead;
      const p = s === 'up' ? [lead, rest * 0.7, rest * 0.3] : s === 'down' ? [rest * 0.3, rest * 0.7, lead] : [rest * 0.5, lead, rest * 0.5];
      history.push([Math.floor(t / DAY) * DAY, +close.toFixed(2), ...p.map((x) => +x.toFixed(3))]);
    }
  const probs = state === 'up' ? { up: 0.78, choppy: 0.17, down: 0.05 } : state === 'down' ? { up: 0.04, choppy: 0.21, down: 0.75 } : { up: 0.19, choppy: 0.66, down: 0.15 };
  const names = { up: 'Uptrend', choppy: 'Choppy', down: 'Downtrend' };
  const mult = { up: 1, choppy: 0.6, down: 0.3 };
  const row = (st, days, niftyAvg, niftyUpShare, hitsAvg, hitsCount) => ({ state: st, days, niftyAvg, niftyUpShare, hitsAvg, hitsCount });
  return {
    status: 'ready',
    // The regime the trade service sizes by now (regime.rs `in_force`).
    sizing: { regime: { state, probability: probs[state], multiplier: mult[state] }, note: null },
    note: null,
    asOf: history[history.length - 1][0],
    today: { state, label: { up: 'Uptrend (risk-on)', choppy: 'Choppy', down: 'Downtrend (risk-off)' }[state], probs, days: 12, typicalDays: state === 'up' ? 31.4 : 18.2, switchWeek: 0.214, score: Math.round(50 + 50 * (probs.up - probs.down)), multiplier: mult[state], headline: `${names[state]}: ${Math.round(probs[state] * 100)}% likely. Usually lasts ${state === 'up' ? '~6 weeks' : '~4 weeks'}. Breakouts have done about as well as usual in this regime.` },
    history,
    validation: {
      rows: [row('up', 812, 2.14, 71.3, 3.87, 41_235), row('choppy', 498, 0.42, 54.8, 1.12, 12_870), row('down', 233, -1.86, 38.2, -2.45, 2_104), row('all', 1_543, 1.08, 61.4, 3.02, 56_209)],
      verdict: 'some',
      note: 'Out of sample, NIFTY did somewhat better after uptrend readings than after downtrend ones, but the gap is not large next to the noise. (Gap +4.0 points; about 77 independent 20-day stretches.)',
      from: Date.UTC(2020, 6, 1),
      to: history[history.length - 21][0],
    },
    model: {
      features: ["NIFTY 50's 5-day return", "NIFTY 50's 20-day volatility (log)", 'Share of stocks above their 50-day average', 'Share of stocks above their 200-day average', 'New 52-week highs less lows, 10-day average', 'Advancers less decliners, 10-day average', 'NIFTY 50 against its 200-day average'],
      states: [
        { state: 'up', label: 'Uptrend (risk-on)', ret5Pct: 0.84, volPct: 11.2, above200Pct: 71, typicalDays: 31.4 },
        { state: 'choppy', label: 'Choppy', ret5Pct: 0.05, volPct: 14.8, above200Pct: 52, typicalDays: 18.2 },
        { state: 'down', label: 'Downtrend (risk-off)', ret5Pct: -1.12, volPct: 24.6, above200Pct: 28, typicalDays: 12.5 },
      ],
      transition: [[0.968, 0.027, 0.005], [0.031, 0.945, 0.024], [0.012, 0.068, 0.92]],
      refits: 71,
      trainedFrom: Date.UTC(2018, 10, 1),
      trainedThrough: Date.UTC(2026, 10, 30),
      outOfSampleFrom: Date.UTC(2020, 6, 1),
      logLik: -12_345.6,
    },
    multipliers: mult,
  };
}

/** The mock's trading day, UTC midnight: its newest breadth day and its live figures' day. */
export const MOCK_DAY = Math.floor(NOW / DAY) * DAY;
export const MOCK_NOW = NOW;

/**
 * `body` of `path` as the server works it out live (`live=1`): the same shape with today so far
 * in it, and `live`. `step`: how many minutes on, each moving the figures a little, and from the first one a new stock
 * at the top of every screen.
 */
export function withLive(path, body, { at = Date.now() - 20_000, open = true, step = 0 } = {}) {
  const move = (v, k) => +(v + step * (k % 2 ? -0.11 : 0.13)).toFixed(2);
  const live = { source: 'dhan', day: MOCK_DAY, at, open, stocks: 2_105, early: ['empty', 'minervini'] };
  switch (path) {
    case '/api/breadth':
      return { ...body, days: body.days.map((d) => (d.day * DAY === MOCK_DAY ? { ...d, stocks: 1_620 + step * 11, advancing: 1_011 + step * 7, up4: 61 + step } : d)), provisional: null, live };
    case '/api/screens':
      return { ...body, asOf: MOCK_DAY, provisional: null, live, screens: body.screens.map((s) => (s.hits.length ? { ...s, hits: [...(step ? [{ ...pick('NEWCOMER', 60, [], 1), change: 6.6 }] : []), ...s.hits.map((h, k) => ({ ...h, change: move(h.change, k) }))] } : s)) };
    case '/api/sectors':
      return { ...body, live, groups: body.groups.map((g, k) => ({ ...g, change: move(g.change, k) })) };
    case '/api/stock-health':
      return { ...body, live, stocks: body.stocks.map((h, k) => ({ ...h, change: move(h.change, k) })) };
    case '/api/regime':
      return { ...regimeReport('up'), live };
    default:
      return body;
  }
}

export function answer(path, q) {
  // Asked live, as a signed-in owner's page does.
  if (q.get('live') === '1') {
    const plain = new URLSearchParams(q);
    plain.delete('live');
    return withLive(path, answer(path, plain));
  }
  const health1 = STOCKS.map(health);
  switch (path) {
    case '/api/index/candles':
      if (/^\d+[mh]$/.test(q.get('interval') ?? '')) return intraday(q.get('symbol') || 'X', q.get('interval'), q.get('end') ? Number(q.get('end')) : NOW + 1, Math.min(Number(q.get('limit')) || 500, 5_000));
      if (q.get('end') || Number(q.get('limit')) > 400) return history(q.get('symbol') || 'X', q.get('end') ? Number(q.get('end')) : null, Math.min(Number(q.get('limit')) || 500, 2_000));
      return candles(q.get('symbol') || 'X', Math.min(Number(q.get('limit')) || 260, 400));
    // The owner's own trades (Chart settings → My trades, Holdings → Realised and Analytics): invented (mock-tradebook.mjs),
    // on stocks no scene's chart shows, so no chart here has marks on it; trade-flows' "trade marks" answers with its own.
    case '/api/tradebook':
      return { trades: MOCK_TRADEBOOK.trades, total: MOCK_TRADEBOOK.trades.length, first: MOCK_TRADEBOOK.trades[0][2], last: MOCK_TRADEBOOK.trades.at(-1)[2], years: [], trouble: null };
    case '/api/tradebook/context':
      return MOCK_TRADEBOOK.context;
    // The same positions with other exits, and weekly RSI on every stock (Analytics → Exit test): invented too (mock-exits.mjs).
    case '/api/tradebook/exits':
      return MOCK_EXITS;
    case '/api/tradebook/exits/rsi':
      return MOCK_WEEKLY_RSI;
    case '/api/tradebook/exits/trends':
      return MOCK_TRENDS;
    case '/api/isins':
      return { nse: Object.fromEntries(STOCKS.map(([s], i) => [s === 'KAYNES' ? 'INE000K01010' : `INE${String(100000 + i)}A01011`, `${s}_NS`])), bse: {} };
    case '/api/journal/fills':
      return { fills: [] };
    // No drawings yet, the server up: the drawing tools on, as with a server.
    case '/api/drawings':
      return { count: 0, drawings: [] };
    case '/api/stock-health':
      return { stocks: health1 };
    case '/api/financials':
      return financials('MACPOWER');
    case '/api/chart-events':
      // As the server answers (indices.rs `results_marks`): a results day a quarter, NSE's board meeting where one is
      // kept, else an estimate from a volume spike (`estimated`, its title saying est.).
      return {
        events: Array.from({ length: 10 }, (_, i) => {
          const estimated = i % 3 === 2;
          return { at: NOW - (i + 1) * 91 * DAY, kind: 'results', title: estimated ? 'Results day (est.): quarter' : 'Results: quarter', reaction: i % 2 ? -7.8 : 12.4, estimated, source: estimated ? 'volume-spike' : 'nse-board-meeting' };
        }),
      };
    // As the server answers (indices.rs `delivery`): [the day's UTC midnight, percent, shares] for the
    // last year of the stock's days, oldest first; the newest day none yet (NSE's file comes after the close).
    case '/api/delivery': {
      const symbol = (q.get('market') || '').replace(/^index:/, '');
      const r = seeded(`${symbol}:delivery`);
      return history(symbol, null, 261).slice(0, -1).map((row) => [Math.floor(row[0] / DAY) * DAY, +(25 + r() * 50).toFixed(2), Math.round(row[5] * (0.25 + r() * 0.5))]);
    }
    // The volatility forecast (bins/server vol.rs, the owner's): a normal day of about ±2.1%, its σ, the close it is
    // around; the bands (`/days`) as the server gives them, [the day's UTC midnight, σ %, the close before], the
    // next session's last; and its out-of-sample check.
    case '/api/vol': {
      const m = q.get('market') || MOCK_STOCK;
      const rows = history(m.replace(/^index:/, ''), null, 2);
      const close = rows.at(-1)[4];
      return { market: m, day: Math.floor(NOW / DAY) * DAY, next: Math.floor(NOW / DAY) * DAY + DAY, close, sigma1: 2.14, sigma5: 4.87, band: +((close * 2.14) / 100).toFixed(2), lastReturn: 1.26, lastMove: 0.6, percentile: 58, level: 'normal', source: '5-min', own: 0.67, days: 500 };
    }
    case '/api/vol/days': {
      const rows = history((q.get('market') || '').replace(/^index:/, ''), null, 261);
      const out = rows.slice(1).map((row, i) => [Math.floor(row[0] / DAY) * DAY, +(1.6 + 0.9 * Math.abs(Math.sin(i / 17))).toFixed(3), rows[i][4]]);
      return [...out, [Math.floor(rows.at(-1)[0] / DAY) * DAY + DAY, 2.14, rows.at(-1)[4]]];
    }
    case '/api/vol/validation':
      return { stocks: 200, stockDays: 49_800, measured: 0.97, harWins: true, scores: [{ name: 'HAR (this forecast)', qlike: 0.214, mse: 9.5, harBeats: null }, { name: 'ATR(14), scaled', qlike: 0.241, mse: 10.8, harBeats: 0.78 }, { name: '20-day σ', qlike: 0.276, mse: 12, harBeats: 0.86 }, { name: '20-day σ, scaled', qlike: 0.27, mse: 13.1, harBeats: 0.88 }] };
    case '/api/filings':
      return { filings: Array.from({ length: 14 }, (_, i) => ({ symbol: STOCKS[i % STOCKS.length][0], exchange: i % 2 ? 'BSE' : 'NSE', market: `index:${STOCKS[i % STOCKS.length][0]}_NS`, company: i % 2 ? 'Macpower CNC Machines Limited' : 'Rail Vikas Nigam Limited', at: NOW - i * 3_600_000, subject: i % 3 ? 'Bagging/Receiving of orders/contracts worth ₹1,23,45,678.90 from Ministry of Railways for the supply of CNC machines' : 'Financial Results', text: 'Intimation under Regulation 30 of SEBI (LODR) Regulations, 2015 — receipt of a large order', link: 'https://example.com/f.pdf', category: ['order', 'results', 'board', 'other'][i % 4] })) };
    case '/api/sectors':
      return { groups: [...SECTOR_NAMES.map((n, k) => group('sector', n, k)), ...INDUSTRY_NAMES.map((n, k) => group('industry', n, k + 3)), ...THEME_NAMES.map((n, k) => group('theme', n, k + 5))] };
    case '/api/market-live':
      return { state: 'live', at: Date.now() - 20_000, next: Date.now() + 40_000, message: null };
    case '/api/sector-seasonality':
      return sectorSeason(q.get('source') || 'nse');
    case '/api/sector-seasonality/stocks':
      return sectorSeasonStocks(q.get('market') || '');
    case '/api/regime':
      return regimeReport();
    case '/api/quality':
      return qualityAnswer(q);
    case '/api/quality/report':
      return QUALITY_REPORT;
    case '/api/breadth':
      return { exchange: (q.get('exchange') || 'nse').toUpperCase(), days: Array.from({ length: 30 }, (_, i) => BREADTH_DAY(i)) };
    case '/api/screens':
      return { exchange: 'NSE', asOf: NOW, screens: [
        { id: 'top-picks', group: 'Best', name: 'Top Picks', about: 'The best 15 of the day by relative strength, earnings, setup, demand and sector', market: 'NIFTY above its 50 and 200-day averages: a market for buying breakouts.', hits: STOCKS.slice(0, 8).map(([s], k) => pick(s, 81 - k * 3, k % 2 ? ['Burst', 'Breakout-ready', 'Pullback'] : ['VCP'], k)) },
        { id: 'minervini', group: 'Trend', name: 'Minervini Trend Template with a long screen name', about: 'Stage 2 uptrends', hits: STOCKS.map(([s], k) => pick(s, 60, [], k)) },
        { id: 'empty', group: 'Trend', name: 'Empty screen', about: 'Nothing today', hits: [] },
      ] };
    case '/api/screens/export':
      return exportAnswer(answer('/api/screens', q), q.get('screen'));
    case '/api/calendar':
      return { meetings: STOCKS.slice(0, 5).map(([s], k) => ({ market: `index:${s}_NS`, ticker: s, at: NOW + k * DAY, purpose: 'Financial Results and to consider the recommendation of the final dividend', results: true })) };
    case '/api/deals':
      return { deals: Array.from({ length: 6 }, (_, k) => ({ market: 'index:MACPOWER_NS', ticker: 'MACPOWER', at: NOW - k * DAY, client: k % 2 ? 'ARIHANT CAPITAL MARKETS LIMITED PROPRIETARY ACCOUNT' : 'SMALLCAP WORLD FUND INC', buy: k % 2 === 0, qty: 69_28_762, price: 2_480.4, kind: k % 3 ? 'bulk' : 'block' })) };
    case '/api/mtf':
      return { asOf: '2026-12-15', source: 'dhan', stocks: Object.fromEntries(STOCKS.slice(0, 6).map(([s], i) => [s, { leverage: i % 2 ? 4.5 : 5 }])) };
    case '/api/broker/status':
      return { brokers: [{ id: 'dhan', name: 'Dhan', configured: true, owner: true, token: { valid: true, expiresAt: NOW + 20 * 3_600_000 }, tokenSource: 'saved', live: true, subscribed: 187, wanted: 212, max: 1_000 }] };
    case '/api/nse/calendar':
      // Christmas 2026 and Republic Day 2027; Muhurat trading, a Sunday evening's hour.
      return { closed: [20_812, 20_844], special: [[20_765, 1_080, 1_140]] };
    case '/api/nse/session':
      return { state: 'open', phase: 'Normal market', date: '2026-12-15', ist: '11:30', tradingDay: true };
    case '/api/broker/account':
      return account;
    case '/api/trade/settings':
      return { capital: 10_00_000, mode: 'confirm', paper: true };
    case '/api/trade/plan':
      return { date: q.get('date') ?? '2026-12-15', items: STOCKS.slice(0, 8).map(([s], i) => ({ market: `index:${s}_NS`, mode: ['inherit', 'off', 'confirm', 'auto'][i % 4], product: ['auto', 'mis', 'swing'][i % 3], benched: i > 4, mtf: { eligible: i % 2 === 0, leverage: 4.5 }, state: { pdh: 2_400.55, ltp: 2_480.4, distPct: i % 2 ? -0.42 : 1.3, rvol: 2.4, dayLow: 2_350, atrDaily: 84.3, status: ['waiting', 'armed', 'ticket', 'in-trade', 'done', 'skipped', 'blocked', 'waiting'][i], reason: i === 6 ? 'daily loss limit hit — no new entries until tomorrow' : 'waiting for a 5-min close above PDH', entries: i % 2 } })) };
    // The list ranked against itself (lib/plan-strength): one stretched, one with too little history.
    case '/api/trade/strength':
      return { date: q.get('date') ?? '2026-12-15', asOf: '2026-12-14', expected: '2026-12-15', ranked: 7, rows: STOCKS.slice(0, 8).map(([s], i) => ({ market: `index:${s}_NS`, order: i + 1, ...(i === 7 ? { unranked: 'Too little history: traded on 30 of the last 64 trading days' } : { score: 100 - i * 15.2, ranks: [100 - i * 12, 95 - i * 14, 90 - i * 10], returns: [4.2 - i, 12.5 - i * 3, 31.8 - i * 9], atrs: 8.3 - i, stretched: i === 0 }) })) };
    case '/api/trade/tickets':
      return [{ id: 't1', market: 'index:MACPOWER_NS', side: 'buy', qty: 1_240, entryLimit: 2_480.4, stop: 2_401.55, slLimit: 2_395, riskRs: 97_774.0, riskPct: 0.98, notional: 30_75_696, rvol: 2.3, reason: 'PDH break on 2.3× relative volume', created: NOW, expires: NOW + 120_000, regime: { state: 'choppy', probability: 0.66, multiplier: 0.6, fullQty: 2_066 } }];
    case '/api/trade/positions':
      return STOCKS.slice(0, 5).map(([s], i) => ({ id: `p${i}`, market: `index:${s}_NS`, product: i % 2 ? 'mtf' : 'intraday', qty: 1_250, entry: 2_401.55, initialStop: 2_350, stop: 2_380.05, slLimit: 2_375, ltp: 2_480.4, pnl: i % 2 ? -98_765.43 : 1_23_456.78, r: 1.2, rMultiple: i % 2 ? -0.8 : 1.53, partialDone: i % 2 === 0, trailing: true, carried: i === 1, mae: -0.2, mfe: 2.1, opened: NOW - 3_600_000, status: i === 4 ? 'closed' : 'open', exitReason: i === 4 ? 'stop' : null, target: null, ...(i === 0 ? CHART_POSITION() : {}), ...(i === 2 ? { regime: { state: 'choppy', probability: 0.66, multiplier: 0.6, fullQty: 2_083 } } : {}) }));
    // The chart's paper order ticket (trade/ChartTrade): the stock's facts, its working orders, its circuit.
    case '/api/trade/instrument':
      return { market: q.get('market'), symbol: 'MACPOWER', tick: 0.05, last: LAST(), mtf: { eligible: true, leverage: 4.5 }, misLeverage: 5, open: true, sellable: { intraday: 0, cnc: 1_250, mtf: 0 }, managed: true };
    case '/api/trade/orders':
      return [
        { id: 'PAPER-41', market: MOCK_STOCK, symbol: 'MACPOWER', side: 'buy', qty: 1_250, filledQty: 0, kind: 'limit', price: tick(LAST() * 0.97), trigger: null, product: 'intraday', status: 'open', positionId: 'p9', role: 'entry', stop: tick(LAST() * 0.955), target: tick(LAST() * 1.035), updated: NOW },
        { id: 'PAPER-42', market: MOCK_STOCK, symbol: 'MACPOWER', side: 'sell', qty: 500, filledQty: 0, kind: 'slm', price: null, trigger: tick(LAST() * 0.945), product: 'cnc', status: 'open', positionId: null, role: null, stop: null, target: null, updated: NOW },
      ];
    // Breakouts and ladders (docs/design/entries.md): none working on the audit's stock.
    case '/api/trade/entries':
      return { breakouts: [], ladders: [] };
    case '/api/trade/exit-presets': {
      const trail = { kind: 'emaAtr', value: 1, ema: 24, afterFirstTarget: true };
      return [
        { id: 'allAtTarget', name: 'All at target', about: 'Everything held sold at the ticket’s target; until then only the stop', default: true, spec: { preset: 'allAtTarget' } },
        { id: 'rulebook', name: 'Rulebook', about: '50% at +4%, the stop to breakeven, the rest trails the 5-min 24 EMA − 1×ATR', default: false, spec: { preset: 'rulebook', targets: [{ movePct: 4, pct: 50 }], breakevenAfterTp1: true, trail } },
        { id: 'thirds', name: 'Thirds', about: '⅓ at 1.5R, ⅓ at 3R, the stop to breakeven after the first, ⅓ trails the 5-min 24 EMA − 1×ATR', default: false, spec: { preset: 'thirds', targets: [{ r: 1.5, pct: 100 / 3 }, { r: 3, pct: 100 / 3 }], breakevenAfterTp1: true, trail } },
        { id: 'custom', name: 'Custom', about: 'Your own targets, trail and time exit', default: false, spec: { preset: 'custom' } },
      ];
    }
    case '/api/circuit':
      return { source: 'dhan', upper: tick(LAST() * 1.2), lower: tick(LAST() * 0.8), freezeQty: 1_23_456, asOf: '2026-12-15', close: LAST() };
    case '/api/trade/risk':
      return { capital: 10_00_000, openRisk: 15_000, openRiskPct: 1.5, dailyRealised: -4_000, dailyWorst: -9_000, dailyLossPct: 0.9, locked: false, lockReason: null, mtfValue: 20_00_000, mtfCapitalX: 2, gapLoss: { pct: 5, rs: 1_00_000 }, paper: { capital: 10_00_000, cash: 10_12_345.4, equity: 10_15_000, available: 9_00_000, flat: false } };
    case '/api/trade/review':
      return [{ positionId: 'p1', market: 'index:MACPOWER_NS', carry: true, checks: { mtf: true, rMultiple: false }, reasons: ['up 0.6R', 'closed in the top quarter of its range'], decidedBy: 'rules' }];
    case '/api/journal/trades':
      return { total: trades.length, page: 1, limit: 50, trades, options: { tags: [{ tag: 'A+', count: 6 }, { tag: 'Momentum ignition', count: 3 }], templates: ['PDH breakout with a very long template name', 'Manual'], products: [{ key: 'mis', label: 'MIS' }, { key: 'mtf', label: 'MTF' }], symbols: STOCKS.map((s) => s[0]) } };
    case '/api/journal/stats':
      return {
        summary: { trades: 14, wins: 8, losses: 6, winRate: 57.1, expectancyR: 0.25, profitFactor: 2.5, netPnl: -1_23_45_678.9, maxDrawdownRs: 12_34_567.8, best: { id: trades[0].id, symbol: 'MACPOWER', day: '2026-12-14', pnlNet: 1_23_456.9, rMultiple: 2.4 }, worst: { id: trades[1].id, symbol: 'BAJAJ_AUTO', day: '2026-12-02', pnlNet: -23_456.78, rMultiple: -1 }, carried: GROUP('carried') },
        equity: trades.map((t, i) => ({ ts: NOW - (14 - i) * DAY, id: t.id, symbol: t.symbol, r: t.rMultiple, net: t.pnlNet, cumR: i * 0.3, cumNet: i * 12_345 - 50_000 })),
        daily: trades.map((t) => GROUP(t.entryDay)),
        weekly: [GROUP('2026-W50'), GROUP('2026-W51')],
        byTag: [GROUP('A+'), GROUP('Momentum ignition')],
        byTemplate: [GROUP('PDH breakout with a very long template name')],
        adherence: { blocked: 3, blockedBy: [{ key: 'openRisk', label: 'Open risk limit', count: 2 }], killDays: 1, ticketsExpired: 2 },
      };
    case '/api/alerts':
      return { alerts: Array.from({ length: 8 }, (_, i) => ALERT(i + 1)), log: Array.from({ length: 6 }, (_, i) => ({ id: i + 1, alertId: i + 1, market: `index:${STOCKS[i][0]}_NS`, condition: 'crossing', price: 2_480.4, message: 'Breakout above the weekly pivot with volume — check delivery', time: NOW - i * 3_600_000, value: 2_481.25, startPrice: 2_400 })), account: true };
    case '/api/econ':
      return { pending: 0, events: Array.from({ length: 10 }, (_, i) => ({ at: NOW + i * 6 * 3_600_000, day: '2026-12-15', title: i % 2 ? 'Core Personal Consumption Expenditures Price Index (MoM)' : 'CPI', allDay: false, core: i % 2 === 0, actual: i < 3 ? '0.3%' : null, forecast: '0.2%', previous: '-0.1%' })) };
    case '/api/edgelab/setups':
      return EDGE_LAB.setups;
    case '/api/edgelab/runs':
      return EDGE_LAB.runs;
    case '/api/edgelab/today':
      return EDGE_LAB.today;
    case '/api/edgelab/today/pairs':
      return EDGE_LAB.todayPairs;
    case '/api/edgelab/tracks':
      return MOCK_TRACKS;
    case '/api/edgelab/coverage':
      return EDGE_LAB.coverage;
    case '/api/workspaces/default':
      return undefined;
    default:
      if (path.includes('/pairs/')) return EDGE_LAB.pair;
      if (path === `/api/edgelab/runs/${EL_SL_RUN.id}`) return EDGE_LAB.slRun;
      if (path === `/api/edgelab/runs/${EL_MOM_RUN.id}`) return EDGE_LAB.momRun;
      if (path === `/api/edgelab/runs/${MOCK_PLANS.id}`) return MOCK_PLANS;
      if (path === `/api/edgelab/runs/${MOCK_MY_EXIT.id}`) return MOCK_MY_EXIT;
      if (path === `/api/edgelab/runs/${MOCK_MY_ENTRY.id}`) return MOCK_MY_ENTRY;
      if (path === `/api/edgelab/runs/${MOCK_PARTS.id}`) return MOCK_PARTS;
      if (path.startsWith('/api/edgelab/tracks/')) return MOCK_TRACK;
      if (path.startsWith('/api/edgelab/runs/')) return EDGE_LAB.run;
      if (path.startsWith('/api/journal/trades/')) return { ...TRADE, bars: candles('MACPOWER', 60).map((r) => [r[0], r[1], r[2], r[3], r[4], r[5]]), stopMoves: [{ ts: NOW, why: 'initial', from: null, to: 2_350 }], timeline: [{ ts: NOW, kind: 'fill', text: 'Bought 1,818 at ₹2,401.60' }] };
      return undefined;
  }
}


// ---------------------------------------------------------------- Edge Lab (panels/EdgeLabPanel)

const EL_SUMMARY = (k) => ({
  trades: 214 + k * 37, wins: 91 + k * 9, losses: 123 + k * 28, winRate: 42.5 - k * 3.1, avgWinR: 2.31, avgLossR: -1.04, expectancyR: 0.31 - k * 0.27, expectancyRs: 1_23_456.78 - k * 98_765.4,
  profitFactor: k === 2 ? null : 1.62 - k * 0.5, gross: 12_34_56_789.1, charges: 12_34_567.8, interest: 1_23_456.7, slippage: 2_34_567.8, costR: 0.37 + k * 0.21, net: k === 1 ? -98_76_543.21 : 1_23_45_678.9, totalR: 66.3 - k * 40,
  maxDdRs: 12_34_567.89, maxDdPct: 12.3 + k, maxDdR: 14.7, longestLosingStreak: 9 + k, avgHoldMin: 212 + k * 900, exposurePct: 63.4, returnPct: k === 1 ? -98.8 : 123.5, cagrPct: k === 1 ? -45.6 : 1_234.5,
  ci90: k === 2 ? null : [0.12 - k * 0.3, 0.49 - k * 0.2], enough: k !== 2, days: 512, from: '2024-05-20', to: '2026-12-15',
});
const EL_ROW = (key, k) => ({ key, trades: 12 + k, winRate: 41.7, avgR: (k % 5) * 0.21 - 0.4, totalR: (k % 7) * 3.1 - 9, net: (k % 2 ? -1 : 1) * 12_34_567.89, profitFactor: k % 4 ? 1.4 : null });
const EL_TRADE = (i) => ({
  id: `a-${i}`, symbol: `${STOCKS[i % STOCKS.length][0]}_NS`, sector: SECTOR_NAMES[i % SECTOR_NAMES.length], day: `2026-${String(1 + (i % 12)).padStart(2, '0')}-${String(1 + (i % 27)).padStart(2, '0')}`,
  entryTs: NOW - (60 - i) * DAY, entryPrice: 12_345.65, qty: 1_23_456, initialStop: 12_222.2, stopBasis: 'dayLow', riskRs: 4_999.5, exitTs: NOW - (60 - i) * DAY + (i % 3 ? 3 : 900) * 60_000,
  exitDay: '2026-12-15', exitPrice: 12_876.95, exitReason: ['stop', 'trail', 'squareOff', 'breakeven', 'stopGap', 'mtfTrail'][i % 6], partial: i % 2 === 0, carried: i % 6 === 5, holdMin: (i % 3 ? 45 : 2_000) + i,
  gross: 1_23_456.78, charges: 1_234.56, interest: i % 6 === 5 ? 543.21 : 0, net: (i % 3 ? -1 : 1) * 12_34_567.89, r: (i % 3 ? -1.06 : 2.47), rGross: 2.5, maeR: 0.3, mfeR: 3.1,
  legs: [{ ts: NOW - (60 - i) * DAY + 60 * 60_000, qty: 61_728, price: 12_839.5, kind: 'partial' }, { ts: NOW - (60 - i) * DAY + 3 * 60_000, qty: 61_728, price: 12_876.95, kind: 'exit' }],
  rvol: 12.34, abovePdhPct: 0.6, entryNo: 1 + (i % 4 === 3), niftyAboveSma: i % 2 === 0, breadth: 61.2, rs3m: 4.2, salesYoy: 31.4, profitYoy: 123.4,
});
const EL_VARIANT = (k) => {
  const id = ['a', 'b', 'c'][k];
  return {
    id, label: ['S1 (no growth filter)', 'S1 + sales YoY > 25%', 'S1 + growth (sales and profit YoY > 25%) + market + RS'][k], filters: [[], ['Sales YoY > 25%'], ['Sales YoY > 25%', 'Net profit YoY > 25%', 'NIFTY above its average', 'RS > NIFTY, sector leading']][k],
    from: '2024-05-20', to: '2026-12-15', split: '2026-04-02', summary: EL_SUMMARY(k), inSample: EL_SUMMARY(k), outSample: EL_SUMMARY(Math.min(2, k + 1)),
    verdict: [{ kind: 'edge', text: 'Positive expectancy in both halves; 214 trades; +0.31R/trade (90% CI +0.12R…+0.49R); in-sample +0.33R over 150, out-of-sample +0.27R over 64.' }, { kind: 'noEdge', text: 'No edge: 251 trades; −0.04R/trade (90% CI −0.21R…+0.13R) after costs; in-sample +0.05R over 170, out-of-sample −0.22R over 81.' }, { kind: 'insufficient', text: 'Not enough trades to judge: 12 trades (at least 30 needed); +0.85R/trade so far.' }][k],
    curve: Array.from({ length: 300 }, (_, i) => ({ day: `2026-${String(1 + Math.floor(i / 25)).padStart(2, '0')}-${String(1 + (i % 25)).padStart(2, '0')}`, equity: 10_00_000 + i * 1_234 * (k === 1 ? -1 : 1) + 40_000 * Math.sin(i / 17), ddPct: -Math.abs(4 * Math.sin(i / 23)) })),
    histogram: [{ lo: null, hi: -2, count: 3 }, ...Array.from({ length: 14 }, (_, i) => ({ lo: -2 + i * 0.5, hi: -1.5 + i * 0.5, count: i === 2 ? 123 : (i * 7) % 23 })), { lo: 5, hi: null, count: 4 }],
    breakdowns: Object.fromEntries(['year', 'month', 'sector', 'regime', 'breadth', 'rvol', 'entryTime', 'exit', 'partial', 'entryNo', 'stopBasis'].map((b) => [b, (b === 'sector' ? SECTOR_NAMES : b === 'exit' ? ['stop', 'trail', 'carried, then mtfTrail', 'squareOff'] : ['2024', '2025', '2026']).map((key, i) => EL_ROW(key, i))])),
    counters: { days: 512, daysWithCandidates: 498, signals: 12_345, entries: 1_234, unfilled: 56, blocked: { openRisk: 1_234, dailyLoss: 12, locked: 3 }, maxTrades: 4_567, filteredIntraday: 89, carried: 45, reviewDailyNifty: 0 },
    watched: 23_456, noFundamentals: k ? 1_234 : 0, trades: Array.from({ length: 40 }, (_, i) => EL_TRADE(i)),
  };
};
const EL_CONFIG = { setup: 'pdh-breakout', variants: [], from: null, to: null, settings: { capital: 1_00_00_000, riskPct: 0.5, maxNotionalPct: 50, openRiskPct: 2, dailyLossPct: 2, rvolMin: 2, marketSma: 50 }, maxTradesPerDay: 4, slippagePct: 0.05, minAvgValueCr: 10, minPrice: 50, tick: 0.05, carry: true, assumeMtfEligible: true, misLeverage: 5, mtfLeverage: 4, mtfInterestPa: 15.49, fundamentalsLagDays: 60, oosFraction: 0.3, bootstrap: 2000, nearPdhPct: 2 };
const EL_RUN = {
  id: '20261216-231500-a1b2c3', status: 'done', createdAt: NOW - DAY, finishedAt: NOW - DAY + 600_000, from: '2024-05-20', to: '2026-12-15', carry: true, error: null,
  variants: [0, 1, 2].map((k) => ({ id: ['a', 'b', 'c'][k], label: EL_VARIANT(k).label, trades: EL_SUMMARY(k).trades, expectancyR: EL_SUMMARY(k).expectancyR, verdict: EL_VARIANT(k).verdict.kind })),
};
const EL_RESULT = {
  setup: 'pdh-breakout', setupName: 'S1 · PDH breakout', from: '2024-05-20', to: '2026-12-15', days: 512,
  data: { stocks: 2_345, stocksWithDaily: 2_345, candidates: 1_23_456, stocksWithFundamentals: 1_987, stocksWithIntraday: 812, cases: 98_765, noIntraday: 12_345, noBaseline: 1_234, intradayFrom: '2024-04-01', intradayTo: '2026-12-15', fundamentalsFrom: '2023-08-29', niftyIntradayDays: 512 },
  variants: [0, 1, 2].map(EL_VARIANT),
  notes: ['Rules are the live engine’s (tradoor-engine): entry evaluate_bar, sizing and the risk book’s checks, the position manager’s stop, +4% partial, breakeven, 5-min trail and 15:15 square-off.', 'Universe: stocks with daily bars on the day (delisted ones the data lacks are missing: survivorship bias), 20-day average traded value ≥ ₹10 cr, previous close ≥ ₹50.'],
};
const EL_PICK = (i) => ({ symbol: `${STOCKS[i % STOCKS.length][0]}_NS`, ticker: STOCKS[i % STOCKS.length][0], sector: SECTOR_NAMES[(i * 5) % SECTOR_NAMES.length], close: 12_345.65 - i * 321, trigger: 12_456.7, distPct: 0.12 + i * 0.13, atr: 234.5, avgValueCr: 1_234.5, rs3m: i % 3 ? 12.3 : -4.5, salesYoy: 31.2 + i, profitYoy: i % 4 ? 123.4 : null, score: 87 - i * 4, near: 36.2, strength: 30, growth: 21 });
// The shortlist mode's matrix and the momentum portfolio (panels/edgelab-modes): long screen and model names, every verdict.
const EL_SCREENS = [['top-picks', 'Top Picks', 'Best'], ['trend-template', 'Trend template', 'Minervini'], ['vcp', 'VCP (volatility contraction)', 'Minervini'], ['htf', 'High tight flag', 'Minervini'], ['pocket-pivot', 'Pocket pivot', 'Minervini'], ['ti65', 'TI65 strong trend', 'Stockbee'], ['episodic-pivot', 'Episodic pivot', 'Stockbee'], ['strongest-vs-nifty', 'Strongest vs NIFTY', 'Relative strength'], ['rs-leads-price', 'RS line leads price', 'Relative strength'], ['high-delivery-up', 'High delivery, price up', 'Delivery'], ['breakout50', '50-day breakout', 'Classic'], ['gainers', 'Top gainers', 'Classic'], ['growth-leaders', 'Growth leaders (CAN SLIM)', 'Growth'], ['vol25-above-50', 'Volume 2.5× · above 50-day', 'Yours']];
const EL_COLS = [['pdh.rb', 'S1 · PDH breakout', 'rulebook exits'], ['pdh.close', 'S1 · PDH breakout', 'hold to close'], ['pdh.trail', 'S1 · PDH breakout', 'trail only'], ['pdh.wide20', 'S1 · PDH breakout', 'wide trail 2×ATR'], ['orb5.close', 'ORB 5m · in play', 'hold to close'], ['orb5.rb', 'ORB 5m · in play', 'rulebook exits'], ['orb5sfx2.close', 'ORB 5m · in play · stop first, 2× slippage', 'hold to close', 'stop first · 2× slippage'], ['dip', 'Dip in a strong stock', null]];
const EL_KINDS = ['noEdge', 'inconclusive', 'insufficient', 'decays', 'edge'];
const EL_CELL = (row, col) => {
  const k = (row * 7 + col * 3) % 11;
  const kind = k === 4 ? 'edge' : k < 4 ? EL_KINDS[k] : 'noEdge';
  const e = kind === 'noEdge' ? -0.31 + k * 0.01 : kind === 'insufficient' ? 1.23 : kind === 'decays' ? 0.18 : kind === 'edge' ? 0.42 : 0.09;
  const trades = kind === 'insufficient' ? 12 : 1_234 - row * 37 - col * 11;
  return { pair: `${EL_SCREENS[row][0]}~${EL_COLS[col][0]}`, row, col, trades, winRate: 38.4, expectancyR: e, net: e * 1_23_45_678, costR: col === 6 ? 0.92 : 0.31, ci90: kind === 'insufficient' ? null : [e - 0.12, e + 0.12], ciAdj: kind === 'insufficient' ? null : [e - 0.25, e + 0.25], pValue: kind === 'insufficient' ? null : 0.0123, holm: kind === 'edge', inExpectancyR: e + 0.05, oosTrades: kind === 'insufficient' ? 3 : 345, oosExpectancyR: kind === 'decays' ? -0.12 : e - 0.04, verdict: { kind, text: `${kind}: ${trades} trades, a long sentence that explains the corrected interval and the out-of-sample check in plain words.` } };
};
const EL_MATRIX = {
  rows: EL_SCREENS.map(([id, name, group], i) => ({ id, name, group, daysWithNames: 1_234 - i * 50, avgNames: i % 3 ? 12.3 : 123.4 })),
  cols: EL_COLS.map(([id, model, exit, stress]) => ({ id, model, exit, label: exit ? `${model} · ${exit}` : model, ...(stress ? { stress } : {}) })),
  cells: EL_SCREENS.flatMap((_, r) => EL_COLS.map((__, c) => EL_CELL(r, c))),
  pairs: 98, judged: 87, minTrades: 50, familyAlpha: 0.05, expectedFalse: 4.35, naiveEdges: 11, edges: 3,
  method: 'Each pair with at least 50 trades is tested one-sided (expectancy over its day-clustered bootstrap standard error); Holm’s step-down over the 87 judged pairs keeps the chance of any false edge at 5%; the corrected interval is Bonferroni’s (±3.25 standard errors); an edge also needs at least 15 out-of-sample trades with a positive expectancy.',
};
// The strongest of each list against the whole of it and its weakest: every verdict.
const EL_SIDE = (e, trades) => ({ trades, entryDays: 512, expectancyR: e, winRate: 41.7, profitFactor: e > 0 ? 1.42 : 0.81, net: e * 12_34_567, maxDdPct: 12.3, maxDdR: 14.7 });
EL_MATRIX.strength = {
  keep: 30,
  verdict: { kind: 'orders', text: 'Strength put the trades in order, but keeping only the strongest is not shown to beat the whole list: the strongest 30 made +0.12R a trade, the whole list +0.10R, the weakest 30 -0.07R; their lead of +0.02R (90% interval -0.05R…+0.09R) over it is not enough after testing 87 pairs and 12 strength comparisons together. In total the strongest made less: ₹14.81L against ₹24.69L for the whole list, on 1234 trades against 2345.' },
  pairs: ['edge', 'orders', 'noEdge', 'decays', 'inconclusive', 'insufficient'].map((kind, i) => {
    const gap = (d) => ({ diffR: d, ci90: [d - 0.21, d + 0.21], oosDiffR: kind === 'decays' ? -0.08 : d - 0.03, pValue: 0.002, holm: kind === 'edge' });
    return { row: i, col: 0, days: 612 - i * 100, listDays: 1_234, block: 1, strongest: EL_SIDE(0.21 - i * 0.1, 1_234), whole: EL_SIDE(0.05, 2_345), weakest: EL_SIDE(-0.12, 987), vsWeakest: gap(0.33 - i * 0.1), vsWhole: gap(0.16 - i * 0.1), verdict: { kind, text: `${kind}: a sentence that says what the three made and whether it stands.` } };
  }),
};
const EL_SL_CONFIG = { ...EL_CONFIG, stress: { fill: 'stopFirst', slippageMult: 2 }, mode: 'shortlists', shortlist: { screens: EL_SCREENS.map((s) => s[0]), models: [], minTrades: 50, familyAlpha: 0.05 } };
const EL_SL_RUN = { ...EL_RUN, id: '20261217-061500-b2c3d4', mode: 'shortlists', pairs: 98, judged: 87, edges: 3, variants: [] };
const EL_MCURVE = (k) => Array.from({ length: 400 }, (_, i) => [`2019-${String(1 + Math.floor(i / 34) % 12).padStart(2, '0')}-${String(1 + (i % 28)).padStart(2, '0')}`, Math.round(1_00_00_000 * Math.exp(i * (0.0009 - k * 0.0002) + 0.06 * Math.sin(i / (19 + k)))) ]);
const EL_METRICS = (k) => ({ start: 1_00_00_000, end: 3_45_67_890 - k * 50_00_000, totalReturnPct: 245.7 - k * 50, cagrPct: 18.9 - k * 3.1, volPct: 21.3, sharpe: 0.74 - k * 0.1, sortino: 1.02, maxDdPct: 34.5 + k, worstMonthPct: -18.7, bestMonthPct: 14.2, monthsUpPct: 58.3, monthsBeatPct: k === 4 ? null : 54.2, turnoverPct: k === 4 ? null : 123.4, costs: k === 4 ? null : 12_34_567.8 });
const EL_MOMENTUM = {
  portfolios: ['Top 25 by 12-1 month return', 'Top 25 by 12-1 month return, cash under NIFTY’s 200-day', 'Top 25 by Volatility-adjusted 6 & 12 months', 'Top 25 by Volatility-adjusted 6 & 12 months, cash under NIFTY’s 200-day'].map((label, k) => ({
    id: ['m12-1', 'm12-1-regime', 'mvol', 'mvol-regime'][k], label, score: k < 2 ? 'twelveOne' : 'volAdjusted', regime: k % 2 === 1, metrics: EL_METRICS(k), curve: EL_MCURVE(k),
    years: Array.from({ length: 8 }, (_, y) => ({ year: 2019 + y, retPct: (y % 3 ? 1 : -1) * (12.3 + y * 4.1), benchPct: y === 7 ? null : 9.8 - y })), rebalances: 95, inCash: k % 2 ? 17 : 0, avgNames: 24.6,
    holdings: STOCKS.slice(0, 12).map(([t]) => ({ symbol: `${t}_NS`, qty: 1_234, entry: 2_345.6, last: 2_567.8 })),
  })),
  benchmarks: [{ id: 'nifty50', label: 'NIFTY 50 bought and held', metrics: EL_METRICS(4), curve: EL_MCURVE(2) }],
  avgUniverse: 300, rebalances: 95,
  survivorship: 'Survivorship: the universe is the stocks the store has bars for today. Companies delisted, merged away or suspended before the store began are missing, and those are disproportionately past losers, so a momentum portfolio’s history leans optimistic, maybe by a few percent a year. Prices are back-adjusted for splits and bonuses but carry no dividends (NIFTY’s price index neither).',
};
const EL_MOM_RUN = { ...EL_RUN, id: '20261217-071500-c3d4e5', mode: 'momentum', variants: [] };
const EL_PAIR = { ...EL_VARIANT(0), id: 'trend-template~orb5sfx2.close', label: 'Trend template · S1 · PDH breakout · rulebook exits', tradesTotal: 4_321, breakdowns: { ...EL_VARIANT(0).breakdowns, rank: ['1–5', '6–15', '16–50', '51+'].map((key, i) => EL_ROW(key, i)) } };
const EL_TODAY_PAIRS = {
  run: { id: EL_SL_RUN.id, finishedAt: NOW - DAY, from: '2020-01-31', to: '2026-12-15', pairs: 98, judged: 87, edges: 2, expectedFalse: 4.35 }, asOf: '2026-12-15',
  pairs: [0, 1].map((k) => ({ pair: `vcp~${k ? 'dip' : 'pdh.close'}`, screen: 'vcp', screenName: 'VCP (volatility contraction)', column: k ? 'dip' : 'pdh.close', label: k ? 'Dip in a strong stock' : 'S1 · PDH breakout · hold to close', intraday: !k, trades: 1_234, expectancyR: 0.42, winRate: 41.2, ci90: [0.3, 0.54], ciAdj: [0.17, 0.67], oosTrades: 345, oosExpectancyR: 0.38, verdict: { kind: 'edge', text: 'Edge after the correction.' }, names: STOCKS.map(([t], i) => ({ symbol: `${t}_NS`, ticker: t, rank: i + 1, close: 1_234.5, signal: k ? i % 3 === 0 : null })) })),
};

export const EDGE_LAB = {
  setups: { setups: [{ id: 'pdh-breakout', name: 'S1 · PDH breakout', description: 'The rulebook’s entry: price crosses the previous day’s high, a 5-min candle closes above it with time-of-day RVol ≥ 2, 09:15–14:00, not more than 3% above PDH. Stop, size, partial at +4%, breakeven, 5-min trail and the 15:15 square-off are the live engine’s.', presets: [] }], filters: [], defaults: EL_CONFIG },
  runs: { runs: [EL_RUN, EL_SL_RUN, EL_MOM_RUN, { ...MOCK_PLANS, config: undefined, result: undefined }, { ...MOCK_MY_EXIT, config: undefined, result: undefined }, { ...MOCK_MY_ENTRY, config: undefined, result: undefined }, { ...MOCK_PARTS, config: undefined, result: undefined }, { ...EL_RUN, id: '20261215-101500-d4e5f6', status: 'failed', error: 'no 5-min bars kept for any stock: the entry rule needs them', variants: EL_RUN.variants.slice(0, 1) }] },
  run: { ...EL_RUN, config: EL_CONFIG, result: EL_RESULT },
  slRun: { ...EL_SL_RUN, config: EL_SL_CONFIG, result: { ...EL_RESULT, mode: 'shortlists', setup: 'shortlists', setupName: 'Shortlists × entry models', variants: [], matrix: EL_MATRIX, warnings: ['98 pairs tested (87 with at least 50 trades): at the usual 90% interval about 4 of them would look like an edge by luck alone. Verdicts here use Holm’s correction across the judged pairs and need the out-of-sample part to agree.'] } },
  momRun: { ...EL_MOM_RUN, config: { ...EL_CONFIG, mode: 'momentum' }, result: { ...EL_RESULT, mode: 'momentum', setup: 'momentum', setupName: 'Cross-sectional momentum', variants: [], momentum: EL_MOMENTUM, warnings: [EL_MOMENTUM.survivorship] } },
  pair: EL_PAIR,
  todayPairs: EL_TODAY_PAIRS,
  today: {
    list: { asOf: '2026-12-15', variant: 'c', label: 'S1 + growth (sales and profit YoY > 25%)', filters: ['Sales YoY > 25%', 'Net profit YoY > 25%'], nearPdhPct: 2, niftyAboveSma: true, breadth: 61.2, picks: Array.from({ length: 12 }, (_, i) => EL_PICK(i)), stocks: 2_345, liquid: 812, noFundamentals: 123 },
    tested: { runId: EL_RUN.id, finishedAt: NOW - DAY, from: '2024-05-20', to: '2026-12-15', summary: EL_SUMMARY(0), outSample: EL_SUMMARY(1), verdict: { kind: 'edge', text: 'Positive expectancy in both halves.' } },
  },
  coverage: {
    stocks: 2_345, daily: { stocks: 2_345, from: '2018-01-01', to: '2026-12-15' }, intraday: { stocks: 812, from: '2024-04-01', to: '2026-12-15' }, financials: { stocks: 1_987, from: '2023-09-30', to: '2026-09-30' }, liquid: 812,
    nifty: { from: '2018-01-01', to: '2026-12-15', intraday: true }, years: Array.from({ length: 9 }, (_, i) => ({ year: 2018 + i, daily: 1_800 + i * 60, intraday: i > 5 ? 812 : 0, financials: i > 4 ? 1_987 : 0 })),
    rows: STOCKS.map(([t], i) => ({ symbol: `${t}_NS`, ticker: t, sector: SECTOR_NAMES[i % SECTOR_NAMES.length], dailyFrom: '2018-01-01', dailyTo: '2026-12-15', intradayFrom: i % 3 ? '2024-04-01' : null, intradayTo: i % 3 ? '2026-12-15' : null, quarters: i % 4 ? 13 : 0, quartersTo: '2026-09-30', avgValueCr: 1_234.5 / (i + 1), liquid: i < 8 })),
    notes: ['Delisted stocks are missing where the store never kept them: results lean optimistic (survivorship).', 'Growth filters need quarterly results; screener.in’s pages hold about 13 quarters.'],
  },
};

/** Route every request: `/api` answered from above, other hosts refused so nothing waits on the network. */
export async function mockRoutes(context, base) {
  const origin = new URL(base).origin;
  await context.route('**/*', (route) => {
    const url = new URL(route.request().url());
    if (url.origin !== origin) return route.abort();
    if (!url.pathname.startsWith('/api/')) return route.fallback();
    // The ticket's exit plan checked: the server's warning when some of it has no target and no trail.
    if (url.pathname === '/api/trade/exit-plan/check') {
      const plan = route.request().postDataJSON()?.exitPlan ?? {};
      const rest = 100 - (plan.targets ?? []).reduce((a, t) => a + t.pct, 0);
      const warnings = plan.preset !== 'allAtTarget' && !plan.trail && rest > 0.01 ? [`${Math.round(rest * 100) / 100}% of the position has no target and no trail: it stays on the stop until the square-off`] : [];
      return route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify({ targets: [], warnings }) });
    }
    if (route.request().method() !== 'GET') return route.fulfill({ status: 200, contentType: 'application/json', body: '{"ok":true}' });
    const body = answer(url.pathname, url.searchParams);
    if (body === undefined) return route.fulfill({ status: 404, contentType: 'application/json', body: '{"error":"not mocked"}' });
    return route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(body) });
  });
}

export const MOCK_STOCK = 'index:MACPOWER_NS';

/**
 * The words of a new Text (Alt+N) being typed, for the audits: two lines, the
 * first selected and coloured. `settings`: saved, and its settings opened.
 * `empty`: nothing typed yet.
 */
export const drawingWords = (settings, empty = false) => async (page) => {
  let kept = null;
  await page.context().route('**/api/drawings**', (route) => {
    const req = route.request();
    if (req.method() !== 'GET') kept = { id: 1, market: MOCK_STOCK, timeframe: '1d', label: null, style: {}, createdAt: NOW, ...kept, ...(req.postDataJSON?.() ?? {}) };
    return route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(req.method() === 'GET' ? { count: kept ? 1 : 0, drawings: kept ? [kept] : [] } : { drawing: kept }) });
  });
  const box = await page.locator('.chartcol .canvasbox').first().boundingBox();
  const [x, y] = [box.x + box.width * 0.2, box.y + box.height * 0.55];
  await page.mouse.click(box.x + 30, box.y + box.height - 60);
  await page.keyboard.press('Alt+KeyN');
  await page.mouse.click(x, y);
  await page.waitForSelector('textarea.ct-type', { timeout: 4000 });
  if (empty) return void (await page.waitForTimeout(300));
  await page.keyboard.insertText('Sales up 40%\nWait for a base');
  await page.keyboard.press('Control+Home');
  await page.keyboard.press('Shift+End');
  await page.waitForTimeout(100);
  await page.locator('.ct .mk-sw').nth(2).click();
  await page.waitForTimeout(200);
  if (!settings) return;
  await page.keyboard.press('Escape');
  await page.waitForTimeout(700);
  await page.locator('.dtoolbar button[data-tip^="Settings"]').click();
  await page.waitForSelector('.dsettings textarea', { timeout: 4000 });
  await page.waitForTimeout(300);
};

/**
 * A drawing's settings on its Text tab, for the audits: a server that keeps
 * the drawings made, a horizontal ray drawn (Alt+J), its settings by a double
 * click, its text "Previous ATH", Right and Bold, wrapped (its width shown).
 */
export async function drawingTextTab(page) {
  const list = [];
  await page.context().route('**/api/drawings**', (route) => {
    const req = route.request();
    if (req.method() === 'GET') return route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify({ count: list.length, drawings: list }) });
    const body = req.postDataJSON?.() ?? {};
    const id = Number(new URL(req.url()).pathname.split('/')[3]);
    let d = list.find((x) => x.id === id);
    if (d) Object.assign(d, body);
    else list.push((d = { id: list.length + 1, market: MOCK_STOCK, timeframe: '1d', label: null, style: {}, createdAt: NOW, ...body }));
    return route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify({ drawing: d }) });
  });
  const box = await page.locator('.chartcol .canvasbox').first().boundingBox();
  const [x, y] = [box.x + box.width * 0.3, box.y + box.height * 0.55];
  await page.mouse.click(box.x + 30, box.y + box.height - 60);
  await page.keyboard.press('Alt+KeyJ');
  await page.mouse.click(x, y);
  await page.waitForTimeout(600);
  await page.mouse.dblclick(x + Math.min(120, box.width * 0.2), y);
  await page.waitForSelector('.dsettings', { timeout: 4000 });
  await page.locator('.dsettings [role="tab"]', { hasText: 'Text' }).first().click();
  await page.locator('.dsettings textarea').fill('Previous ATH');
  await page.locator('.dsettings select[aria-label="Horizontal alignment"]').selectOption('right');
  await page.locator('.dsettings button[aria-label="Bold"]').click();
  await page.locator('.dsettings input[aria-label="Wrap text"]').check();
  await page.waitForTimeout(400);
}


// ---------------------------------------------------------------- Setup quality (bins/server quality.rs, the owner's)

const Q_REASONS = [
  ['Strong RS (94)', '3 pocket pivots in 20 days', 'Tight base', 'Market in uptrend'],
  ['Heavy volume (3.4× normal)', 'At its 52-week high', 'Profit up 148% on a year ago'],
  ['Strong industry', 'Rising 50-day average'],
];
const qualityRow = (k) => {
  const reasons = Q_REASONS[k % 3];
  return { q: +(52.4 - k * 4.7).toFixed(1), reasons, against: k % 2 ? ['Stretched 38% above its 50-day', 'Wild daily swings (6.2%)'] : [], line: k % 3 === 0 ? 'Strong RS (94), 3 pocket pivots in 20 days, tight base; market in uptrend' : reasons.join(', ').replace(/, ([A-Z])/g, (_, c) => `, ${c.toLowerCase()}`), rank: k + 1 };
};
const Q_HEAD = { day: Math.floor(NOW / DAY) * DAY, lift: true, verdict: 'lift', headline: 'It helps: in years it never trained on, the top fifth of setups by Quality reached +2× a normal move first 41% of the time, against 28% for all setups and 17% for the bottom fifth.', baseRate: 27.8, trainedAt: NOW - 2 * DAY };

/** A screen's rows by market (the Empty screen stands for a check that found no lift: Quality hidden, its note shown); one market's screens. */
function qualityAnswer(q) {
  const market = q.get('market');
  if (market) {
    return { ...Q_HEAD, best: qualityRow(0), screens: [{ ...qualityRow(0), screen: 'vcp', name: 'VCP (volatility contraction)' }, { ...qualityRow(2), screen: 'trend-template', name: 'Trend template' }, { ...qualityRow(4), screen: 'top-picks', name: 'Top Picks' }] };
  }
  if (q.get('screen') === 'empty') return { ...Q_HEAD, lift: false, verdict: 'no-lift', headline: 'No reliable edge found: in years it never trained on, high-Quality setups did not do clearly better than the rest, so the Screener does not show Quality.', rows: {} };
  // The last stock left out: too thin to score (the dash).
  return { ...Q_HEAD, rows: Object.fromEntries(STOCKS.slice(0, -1).map(([s], k) => [`index:${s}_NS`, qualityRow(k)])) };
}

const Q_CELL = (n, hit, ret, r) => ({ n, hit, ret, r });
const QUALITY_REPORT = {
  version: 1, verdict: 'lift', headline: Q_HEAD.headline, note: 'Past results, costs included; a guide to which names to look at first, not a promise. Markets change: the check is run again every week.',
  from: Date.UTC(2020, 0, 2) / DAY, to: Date.UTC(2026, 10, 28) / DAY, events: 386_412, seen: 1_912_334, keepRate: 0.25, scored: 318_220, baseRate: 27.8, auc: 0.584,
  folds: [2021, 2022, 2023, 2024, 2025].map((y, k) => ({ from: Date.UTC(y, 0, 3) / DAY, to: Date.UTC(y, 11, 29) / DAY, train: 60_000 * (k + 1), test: 63_644, purged: 1_204, auc: 0.57 + k * 0.006, topHit: 38.4 + k, allHit: 27.1 + k * 0.3 })),
  reliability: Array.from({ length: 10 }, (_, k) => ({ n: 31_822, predicted: 14 + k * 3.6, actual: 13.2 + k * 3.8 })),
  lift: [Q_CELL(63_644, 41.2, 2.84, 0.212), Q_CELL(63_644, 31.5, 1.31, 0.034), Q_CELL(63_644, 27.0, 0.62, -0.051), Q_CELL(63_644, 22.6, -0.1, -0.142), Q_CELL(63_644, 17.1, -1.24, -0.268), Q_CELL(318_220, 27.8, 0.69, -0.043)].map((c, k) => ({ label: ['Top 20%', 'Next 20%', 'Middle 20%', 'Next 20%', 'Bottom 20%', 'All'][k], ...c })),
  thresholds: [25, 30, 35, 40, 50],
  filter: [['all', 'Every screen'], ['top-picks', 'Top Picks'], ['vcp', 'VCP (volatility contraction)'], ['pivot-breakout', 'Pivot breakout'], ['strongest-vs-nifty', 'Strongest vs NIFTY'], ['earnings-acceleration', 'Earnings acceleration with a long name']].map(([screen, name], k) => ({
    screen, name, all: Q_CELL(318_220 / (k + 1) | 0, 27.8 - k, 0.69, -0.043 + k * 0.01), by: [25, 30, 35, 40, 50].map((x, j) => Q_CELL(Math.max(12, (200_000 >> j) / (k + 1)) | 0, 30 + j * 3, 1 + j * 0.4, k === 3 && j > 2 ? -0.12 : 0.01 + j * 0.06)),
    // The server's test over the table's cells: clearly better (+1), clearly worse (−1), could be luck (0).
    sure: [25, 30, 35, 40, 50].map((x, j) => (k === 3 && j > 2 ? -1 : k < 2 && j < 3 ? 1 : 0)),
  })),
  filterZ: 3.19,
  importance: [['RS rating', 21.4], ['Market uptrend odds', 14.2], ['Pocket pivots (20 days)', 11.8], ['From 52-week high', 9.6], ['Base tightness', 8.1], ['Screen’s record', 7.7], ['Profit growth', 6.2], ['Industry strength', 5.4], ['Vs 50-day average', 4.9], ['Relative volume', 3.3], ['Gap', 0.6]],
  barrier: { up: 2, down: 1, horizon: 10 }, trainedAt: NOW - 2 * DAY, trainedOn: Math.floor(NOW / DAY) * DAY - 2 * DAY,
};
