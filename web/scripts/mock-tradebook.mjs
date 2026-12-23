/**
 * An invented tradebook and what the server would say of its charts, for Holdings → Analytics: every stock, price and
 * trade here is made up. Three years of swing trades whose breakouts do better than the rest and whose extended buys do
 * worse, a few intraday ones, and one of each thing the figures leave out or adjust: a split, a bonus, a demerger, a sale never
 * bought, money parked in a liquid fund, positions still open, one of them old and far under its cost. The last close here is 22
 * December 2026's; what sold stocks did next is made up too, winners sold mostly rising on.
 */

const DAY = 86_400_000;
const dayOf = (t) => new Date(t).toISOString().slice(0, 10);
/** `YYYY-MM-DD`, a weekend's moved to the Monday. */
const weekday = (t) => dayOf(t + ({ 6: 2, 0: 1 }[new Date(t).getUTCDay()] ?? 0) * DAY);

const STOCKS = [
  ['ZENFORGE', 'Capital Goods'], ['KAVERITEK', 'Information Technology'], ['ARUNDIA', 'Healthcare'], ['NILGIRIPOW', 'Power'],
  ['MALABARFIN', 'Financial Services'], ['TEESTACHEM', 'Chemicals'], ['GODAWIRE', 'Capital Goods'], ['SARASRAIL', 'Construction'],
].map(([symbol, sector], i) => ({ symbol, sector, isin: `INE9${String(10 + i)}Z01019` }));
const SPLIT = { symbol: 'HALFWAY', sector: 'Chemicals', isin: 'INE970Z01017', after: 'INE970Z01025' };
const BONUS = { symbol: 'BONUSCO', sector: 'Healthcare', isin: 'INE974Z01019' };
const PARTED = { symbol: 'PARTEDCO', sector: 'Power', isin: 'INE971Z01015' };

// How often an entry of each kind wins, and how many of ten entries are of it.
const SETUPS = [['breakout', 0.68, 4], ['extended', 0.22, 2], ['pullback20', 0.5, 2], ['below200', 0.3, 1], ['other', 0.45, 1]];

function build() {
  let h = 4_321;
  const r = () => (h = (h * 9301 + 49_297) % 233_280) / 233_280;
  const trades = [];
  const stocks = {};
  let id = 0;
  const add = (s, isin, date, time, buy, qty, price) => trades.push([s, isin, date, `${date}T${time}`, 'NSE', buy, qty, +price.toFixed(2), String((id += 1)), `O${id}`]);
  const stock = (s, more = {}) => (stocks[s.isin.startsWith('INE') ? s.isin.slice(0, 9) : s.isin] ??= { ...(s.sector ? { sector: s.sector } : {}), events: [], days: {}, ...more });
  /** The day's charges as the server splits them, and on a buy day its chart. */
  const day = (s, date, charges, entry) => {
    const d = (stock(s).days[date] ??= { charges: [0, 0, 0] });
    d.charges = d.charges.map((c, i) => +(c + charges[i]).toFixed(2));
    if (entry) d.entry = entry;
  };
  const pick = () => {
    let at = r() * 10;
    return SETUPS.find(([, , n]) => (at -= n) < 0) ?? SETUPS.at(-1);
  };
  const chart = (setup, i) => ({ setup, from50: 4.2, from200: 11.8, fromHigh: 0.6, rs: +((r() - 0.35) * 60).toFixed(1), regime: [2, 2, 1, 0][Math.floor(r() * 4)], ...(i % 17 === 5 ? {} : { dayVolume: +(0.5 + r() * 2.4).toFixed(2), dayPivot: r() < 0.4 }) });
  // One stock after another in its own stretch of time, so none is bought again before it is sold.
  STOCKS.forEach((s, k) => {
    let at = Date.UTC(2023, 3, 10 + k * 3);
    for (let i = 0; at < Date.UTC(2026, 10, 1); i += 1) {
      const [setup, chance] = pick();
      const win = r() < chance;
      const [entry, held] = [weekday(at), 3 + Math.floor(r() * (win ? 45 : 12))];
      const [mid, exit] = [weekday(at + Math.ceil(held / 2) * DAY), weekday(at + (held + 3) * DAY)];
      const price = 150 + r() * 1200;
      const qty = Math.max(4, Math.round((25_000 + r() * 90_000) / price / 4) * 4);
      const out = price * (win ? 1.02 + r() * r() * 0.45 : 0.99 - r() * 0.09);
      add(s.symbol, s.isin, entry, '10:15:00', true, qty, price);
      day(s, entry, [0, +(qty * price * 0.0012).toFixed(2), 0], i % 23 === 7 ? { setup: 'short', regime: 2 } : chart(setup, i));
      if (i % 3 === 0 && mid > entry && mid < exit) {
        // Half sold on the way.
        add(s.symbol, s.isin, mid, '13:40:00', false, qty / 2, (price + out) / 2);
        day(s, mid, [0, 0, +(qty * price * 0.0006 + 15).toFixed(2)]);
        add(s.symbol, s.isin, exit, '14:50:00', false, qty / 2, out);
      } else add(s.symbol, s.isin, exit, '14:50:00', false, qty, out);
      day(s, exit, [0, 0, +(qty * price * 0.0011 + 15).toFixed(2)]);
      at += (held + 12 + Math.floor(r() * 40)) * DAY;
      if (i % 6 === 2) {
        // A day's trade in the gap after it.
        const d = weekday(at - 5 * DAY);
        add(s.symbol, s.isin, d, '09:31:00', true, 100, price);
        add(s.symbol, s.isin, d, '11:05:00', false, 100, price * (r() < 0.45 ? 1.008 : 0.993));
        day(s, d, [48.5, 0, 0], chart('other', i));
      }
    }
  });
  // 20 at 2,000, a 1-for-5 split, 100 sold at 440 under the new ISIN.
  add(SPLIT.symbol, SPLIT.isin, '2025-01-06', '10:00:00', true, 20, 2_000);
  add(SPLIT.symbol, SPLIT.after, '2025-02-12', '10:00:00', false, 100, 440);
  stock(SPLIT, { events: [['2025-01-22', 0.2, 'split']] });
  day(SPLIT, '2025-01-06', [0, 48, 0], chart('breakout', 1));
  day(SPLIT, '2025-02-12', [0, 0, 59.9]);
  // 100 at 200 in two buys, a 1:1 bonus, 100 of the 200 sold at 130.
  add(BONUS.symbol, BONUS.isin, '2025-09-01', '10:00:00', true, 60, 200);
  add(BONUS.symbol, BONUS.isin, '2025-09-02', '10:00:00', true, 40, 200);
  add(BONUS.symbol, BONUS.isin, '2025-11-03', '10:00:00', false, 100, 130);
  stock(BONUS, { events: [['2025-10-06', 0.5, 'bonus']] });
  day(BONUS, '2025-09-01', [0, 14.4, 0], chart('breakout', 1));
  day(BONUS, '2025-09-02', [0, 9.6, 0], chart('breakout', 1));
  day(BONUS, '2025-11-03', [0, 0, 30]);
  // Parted from half its business while held.
  add(PARTED.symbol, PARTED.isin, '2025-06-02', '10:00:00', true, 50, 800);
  add(PARTED.symbol, PARTED.isin, '2025-07-21', '10:00:00', false, 50, 470);
  stock(PARTED, { events: [['2025-06-24', 0.58, 'other']] });
  day(PARTED, '2025-06-02', [0, 48, 0], chart('other', 1));
  day(PARTED, '2025-07-21', [0, 0, 41]);
  // Sold, never bought here; money parked; a stock with no chart here still held.
  const [gift, liquid, held] = [{ symbol: 'OLDGIFT', isin: 'INE972Z01013' }, { symbol: 'LIQUIDBEES', isin: 'INF732E01037' }, { symbol: 'STILLHELD', isin: 'INE973Z01011' }];
  add(gift.symbol, gift.isin, '2024-05-06', '10:00:00', false, 40, 310);
  day(gift, '2024-05-06', [0, 0, 28]);
  add(liquid.symbol, liquid.isin, '2024-08-01', '10:00:00', true, 100, 1_000);
  add(liquid.symbol, liquid.isin, '2024-09-02', '10:00:00', false, 100, 1_000);
  day(liquid, '2024-08-01', [0, 18, 0]);
  day(liquid, '2024-09-02', [0, 0, 18.4]);
  add(held.symbol, held.isin, '2026-11-10', '10:00:00', true, 60, 512.5);
  day(held, '2026-11-10', [0, 37, 0]);
  // Bought two years ago, added to lately, far under its cost; and one bought lately and up.
  const [sinking, fresh] = [{ symbol: 'SINKWELL', isin: 'INE975Z01016', sector: 'Power' }, { symbol: 'NEWLEAF', isin: 'INE976Z01014', sector: 'Healthcare' }];
  for (const [s, date, qty, price] of [[sinking, '2024-12-10', 100, 400], [sinking, '2026-11-20', 20, 260], [fresh, '2026-11-16', 50, 600]]) {
    add(s.symbol, s.isin, date, '10:00:00', true, qty, price);
    day(s, date, [0, 48, 0], chart('other', 1));
  }
  // KAYNES has a chart in the mocks: one trade over, one still held (Holdings → Realised reads these too).
  const kaynes = { symbol: 'KAYNES', isin: 'INE000K01010', sector: 'Capital Goods' };
  stock(kaynes, { market: 'index:KAYNES_NS' });
  for (const [date, buy, qty, price] of [['2023-06-05', true, 100, 1_500], ['2024-02-12', false, 100, 2_900.5], ['2026-05-04', true, 30, 5_800], ['2026-12-08', false, 5, 6_100.25]]) {
    add(kaynes.symbol, kaynes.isin, date, '10:01:00', buy, qty, price);
    day(kaynes, date, buy ? [0, 180, 0] : [0, 0, 345], buy ? chart('breakout', 1) : undefined);
  }
  // Every weekday to the last close, NIFTY's rising from 17,500, and each sale's stock 21 to 252 of them on and at the last.
  const sessions = [];
  for (let d = Date.UTC(2023, 3, 3); dayOf(d) <= '2026-12-22'; d += DAY) if (![0, 6].includes(new Date(d).getUTCDay())) sessions.push(dayOf(d));
  const nifty = sessions.map((d, i) => [d, +(17_500 + i * 9 + Math.sin(i / 25) * 600).toFixed(2)]);
  const net = new Map();
  for (const [s, isin, date, , , buy, qty, price] of trades) {
    const key = `${isin.startsWith('INE') ? isin.slice(0, 9) : isin}|${date}`;
    const at = net.get(key) ?? { s, qty: 0, got: 0, sold: 0 };
    net.set(key, buy ? { ...at, qty: at.qty - qty } : { ...at, qty: at.qty + qty, got: at.got + qty * price, sold: at.sold + qty });
  }
  for (const [k, { s, qty, got, sold }] of net) {
    if (qty <= 0) continue;
    const [key, date] = k.split('|');
    const price = got / sold;
    const from = sessions.findIndex((d) => d > date);
    const gone = s === 'TEESTACHEM' && date < '2024-04-01';
    const later = (on, drift) => (on && on > date ? [on, gone ? null : +(price * (1 + (r() - 0.4) * drift)).toFixed(2)] : undefined);
    const spans = { d21: later(sessions[from + 20], 0.2), d63: later(sessions[from + 62], 0.5), d126: later(sessions[from + 125], 0.8), d252: later(sessions[from + 251], 1.2), now: later(from >= 0 ? sessions.at(-1) : undefined, 1.5) };
    // Each span's highest close is no less than the last one's.
    let high = price;
    stocks[key].days[date].after = Object.fromEntries(Object.entries(spans).flatMap(([h, l]) => (l ? [[h, [...l, l[1] === null ? null : +(high = Math.max(high, l[1] * 1.03)).toFixed(2)]]] : [])));
    const at = stocks[key].days[date].after;
    if (at.now?.[1]) {
      // What it fell on the way: at least to where it stands, some from a high made since.
      const down = Math.max(0, 100 - (at.now[1] / price) * 100);
      const under = +Math.min(90, down + r() * 15).toFixed(2);
      const worst = +Math.min(92, under + (r() < 0.5 ? 0 : r() * 20)).toFixed(2);
      const day = (part) => sessions[Math.min(sessions.length - 1, from + Math.floor((sessions.length - from) * part))];
      at.fall = { worst, from: worst > under ? day(0.2) : date, to: day(0.5), ...(at.now[1] > price * 1.1 ? { back: day(0.8) } : {}), under, ...(under ? { underOn: day(worst > under ? 0.1 : 0.5) } : {}) };
    }
  }
  const last = (key, close) => (stocks[key].last = ['2026-12-22', close]);
  last('INE000K01', 6_400);
  last('INE974Z01', 118);
  last('INE975Z01', 250);
  last('INE976Z01', 690);
  trades.sort((a, b) => (a[3] < b[3] ? -1 : 1));
  return { trades, context: { left: 0, nifty, stocks } };
}

export const MOCK_TRADEBOOK = build();
