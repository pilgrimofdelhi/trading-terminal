/**
 * An Indian stock's facts for the chart's info box, from the server's daily
 * health (bins/server screens.rs `Health`). Its delivery by day is the Delivery %
 * indicator (crates/frost-script sources/delivery.frost).
 */
import type { Health } from './holdings';
import { defaultInfoPrefs, type InfoPrefs, isShown } from './info-fields';
import { type Smoothness, smoothText, smoothTip, smoothTone } from './smoothness';

export interface Fact {
  label: string;
  value: string;
  tip: string;
  tone?: 'up' | 'down';
  /** A class of its own for the value, e.g. live RVol's `rv-hot` (lib/rvol). */
  cls?: string;
}

/** An order chosen before the box had Smoothness: the row after ATR, its neighbour, not at the foot. */
export function orderOf(p: InfoPrefs): string[] {
  const at = p.order.indexOf('ATR') + 1;
  return at && !p.order.includes('Smoothness') ? [...p.order.slice(0, at), 'Smoothness', ...p.order.slice(at)] : p.order;
}

/** The box's rows, the hidden ones left out (no gap: the box shrinks) and the rest in the order chosen; a row not in it keeps its place after them. */
export function shownFacts<T extends Pick<Fact, 'label'>>(rows: readonly T[], p: InfoPrefs = defaultInfoPrefs()): T[] {
  const order = orderOf(p);
  const place = (r: T) => (order.indexOf(r.label) + 99) % 99;
  return rows.filter((r) => isShown(p, r.label)).sort((a, b) => place(a) - place(b));
}

/** ₹ crores, as Indian markets write it: `₹1.23 L Cr` from a lakh crore, else `₹12,345 Cr`. */
export const crores = (cr: number): string => (cr >= 100_000 ? `₹${(cr / 100_000).toFixed(2)} L Cr` : `₹${Math.round(cr).toLocaleString('en-IN')} Cr`);
export const capSize = (cr: number): string => (cr >= 100_000 ? 'Large' : cr >= 30_000 ? 'Mid' : cr >= 5_000 ? 'Small' : 'Micro');

const pct = (v: number, digits = 1) => `${v >= 0 ? '+' : ''}${v.toFixed(digits)}%`;
const price = (v: number) => (v >= 100 ? v.toFixed(1) : v.toFixed(2));

/** Tomorrow's circuit limits from the band: `null` without a percent band. */
export function circuit(close: number, band: string | null | undefined): { upper: number; lower: number; band: number } | null {
  const b = Number(band);
  if (!band || !Number.isFinite(b) || b <= 0 || !(close > 0)) return null;
  return { upper: close * (1 + b / 100), lower: close * (1 - b / 100), band: b };
}

/**
 * The close the exchange's price band is worked from: the health's own, or,
 * while the session is open (live figures: `close` is the price now), the one
 * before it.
 */
export const bandClose = (h: Pick<Health, 'close' | 'change'>, open: boolean): number => (open && h.change > -100 ? h.close / (1 + h.change / 100) : h.close);

/** Smoothness as a row: of a stock's days unless said otherwise (lib/smoothness). */
export const smoothFact = (s: Smoothness, ...how: [tf?: string, at?: (ms: number) => string, nights?: boolean]): Fact => ({ label: 'Smoothness', value: smoothText(s, how[0]), tip: smoothTip(s, ...how), tone: smoothTone(s) });

/** The box's rows, in reading order; a row with nothing known is left out. `open`: live figures of a session still on, today so far in them. `smooth`: a chart's own, in place of the days'. */
export function facts(h: Health, open = false, smooth: Fact | null = h.smooth ? smoothFact(h.smooth) : null): Fact[] {
  const out: Fact[] = [];
  if (h.mcap != null && h.mcap > 0) out.push({ label: 'M.Cap', value: `${crores(h.mcap)} · ${capSize(h.mcap)}`, tip: `Market cap, based on NSE’s share count and the ${open ? 'current price' : 'last close'}. Rough guide: Large is about ₹1 lakh Cr and up, Mid ₹30,000 Cr, Small ₹5,000 Cr, and Micro is below that. SEBI’s own lists go by rank.` });
  const band = h.band ?? null;
  const base = bandClose(h, open);
  const limits = circuit(base, band);
  if (limits) out.push({ label: 'Circuit', value: `${limits.band}% · ${price(limits.lower)} – ${price(limits.upper)}`, tip: `NSE price band for ${open ? 'today' : 'the next session'}. The stock cannot trade below ${price(limits.lower)} or above ${price(limits.upper)} (last close ${price(base)} ± ${limits.band}%).` });
  else if (band) out.push({ label: 'Circuit', value: /no band/i.test(band) ? 'No band (F&O)' : band, tip: 'Stocks in futures and options have no fixed circuit, only a price band that NSE adjusts during the day' });
  if (h.rs != null) out.push({ label: 'RS', value: String(h.rs), tip: 'Relative strength rating from 1 to 99. It compares the stock’s one-year price move with every other stock and gives recent months more weight. 80 and above are leaders.', tone: h.rs >= 80 ? 'up' : h.rs < 30 ? 'down' : undefined });
  if (h.vol_ratio != null) out.push({ label: 'RVol', value: `${h.vol_ratio.toFixed(1)}×`, tip: `Relative volume: ${open ? 'today’s volume so far' : 'the last day’s volume'} divided by the 50-day average. Above 1.5× shows unusual interest.`, tone: h.vol_ratio >= 1.5 ? 'up' : undefined });
  if (h.delivery != null) out.push({ label: 'Delivery', value: `${h.delivery.toFixed(0)}%${h.delivery_avg != null ? ` · avg ${h.delivery_avg.toFixed(0)}%` : ''}`, tip: 'Share of the last day’s volume taken into demat rather than traded intraday, with the 20-day average (NSE)', tone: h.delivery_avg != null && h.delivery > h.delivery_avg * 1.3 ? 'up' : undefined });
  if (h.adr != null) out.push({ label: 'ADR', value: `${h.adr.toFixed(1)}%`, tip: 'Average daily range: how far the stock usually moves from high to low in a day, over 20 days' });
  if (h.atr != null) out.push({ label: 'ATR', value: `${price(h.atr)} (${((h.atr / h.close) * 100).toFixed(1)}%)`, tip: 'The 14-day average true range, in rupees and as a percent of the price. A common stop distance is 1.5–2× this.' });
  if (smooth) out.push(smooth);
  if (h.high52 > 0) out.push({ label: '52w high', value: pct((h.close / h.high52 - 1) * 100), tip: `How far price is below the 52-week high of ${price(h.high52)}`, tone: h.close >= h.high52 * 0.95 ? 'up' : undefined });
  if (h.low52 > 0) out.push({ label: '52w low', value: pct((h.close / h.low52 - 1) * 100, 0), tip: `How far price is above the 52-week low of ${price(h.low52)}` });
  const trend = h.template ? 'Stage 2 ✓' : h.sma200 != null ? (h.close > h.sma200 ? (h.rising200 ? 'Above rising 200D' : 'Above 200D') : 'Below 200D') : null;
  if (trend) out.push({ label: 'Trend', value: trend, tip: 'Stage 2 ✓ means the stock passes Minervini’s trend template: price is above rising 50, 150 and 200-day averages in the right order, and near its high. Otherwise this shows its position against the 200-day average.', tone: h.template || (h.sma200 != null && h.close > h.sma200) ? 'up' : 'down' });
  return out;
}

/**
 * The server's circuit limits for a stock (bins/server circuit.rs): Dhan's
 * exact limits for today's session where its daily instrument list has them,
 * else NSE's band on the bhavcopy's last close (`source: 'bhavcopy'`).
 */
export interface CircuitAnswer {
  source: 'dhan' | 'bhavcopy';
  upper: number | null;
  lower: number | null;
  /** The largest quantity one order may ask (Dhan's; none on BSE). */
  freezeQty?: number | null;
  /** `YYYY-MM-DD`: the session Dhan's limits are for, or the close the band is on. */
  asOf: string | null;
  /** The close the limits are worked from, where the server knows it. */
  close?: number | null;
  band?: string | null;
  why?: string;
}

const circuits = new Map<string, { at: number; answer: Promise<CircuitAnswer | null> }>();

/** A signed-in account's circuit answer for one market, read at most every five minutes; `null` when there is none. */
export function circuitOf(market: string, headers: Record<string, string>): Promise<CircuitAnswer | null> {
  const got = circuits.get(market);
  if (got && Date.now() - got.at < 5 * 60_000) return got.answer;
  const answer = fetch(`/api/circuit?market=${encodeURIComponent(market)}`, { headers })
    .then(async (res) => (res.ok ? ((await res.json()) as CircuitAnswer) : null))
    .catch(() => null);
  circuits.set(market, { at: Date.now(), answer });
  return answer;
}

/** Rupees as Indian markets write them, two decimals: `1,413.10`, `1,23,456.00`. */
export const rupees = (v: number): string => v.toLocaleString('en-IN', { minimumFractionDigits: 2, maximumFractionDigits: 2 });

/** The band of a pair of limits, in percent: on the close where known, else on their middle. A whole number when near one (ticks round the limits inward). */
export function bandOf(upper: number, lower: number, close?: number | null): number {
  const raw = close && close > 0 ? ((upper - lower) / 2 / close) * 100 : ((upper - lower) / (upper + lower)) * 100;
  const whole = Math.round(raw);
  return whole >= 1 && Math.abs(raw - whole) < 0.3 ? whole : Math.round(raw * 10) / 10;
}

const shortDay = (iso: string): string => new Date(`${iso}T00:00:00Z`).toLocaleDateString('en-IN', { day: 'numeric', month: 'short', timeZone: 'UTC' });

/**
 * The box's Circuit row from Dhan's limits, and how far the last price is
 * from each where the chart has it; `[]` for any other answer, so the box
 * keeps its bhavcopy row.
 */
export function dhanCircuitFacts(c: CircuitAnswer | null | undefined, last?: number | null): Fact[] {
  if (!c || c.source !== 'dhan' || !(c.upper! > 0) || !(c.lower! > 0) || c.upper! <= c.lower!) return [];
  const [upper, lower] = [c.upper!, c.lower!];
  const band = bandOf(upper, lower, c.close);
  const on = c.close && c.close > 0 ? `, ±${band}% on the last close ₹${rupees(c.close)}` : '';
  const freeze = c.freezeQty && c.freezeQty > 0 ? ` One order can be for at most ${c.freezeQty.toLocaleString('en-IN')} shares (freeze quantity).` : '';
  const when = c.asOf ? ` (${shortDay(c.asOf)})` : '';
  const out: Fact[] = [
    {
      label: 'Circuit',
      value: `${rupees(upper)} – ${rupees(lower)} (±${band}%) · Dhan`,
      tip: `Today’s price band${when}, from Dhan’s daily instrument list. The stock cannot trade above ₹${rupees(upper)} or below ₹${rupees(lower)}${on}.${freeze} NSE can revise the band during the session, and this figure will not show that because the list is read before the open.`,
    },
  ];
  if (last != null && last > 0 && last <= upper && last >= lower) {
    const up = (upper / last - 1) * 100;
    const down = (1 - lower / last) * 100;
    out.push({
      label: 'To circuit',
      value: `▲ ${up.toFixed(1)}% · ▼ ${down.toFixed(1)}%`,
      tip: `The last price of ₹${rupees(last)} is ${up.toFixed(1)}% below the upper circuit (₹${rupees(upper)}) and ${down.toFixed(1)}% above the lower circuit (₹${rupees(lower)})`,
      tone: up <= 2 ? 'up' : down <= 2 ? 'down' : undefined,
    });
  }
  return out;
}

/** The box's facts with Dhan's circuit rows in place of the bhavcopy's (or after M.Cap, when it had none). */
export function withCircuit(facts: readonly Fact[], c: CircuitAnswer | null | undefined, last?: number | null): Fact[] {
  const rows = dhanCircuitFacts(c, last);
  if (!rows.length) return [...facts];
  const at = facts.findIndex((f) => f.label === 'Circuit');
  if (at >= 0) return [...facts.slice(0, at), ...rows, ...facts.slice(at + 1)];
  const cap = facts.findIndex((f) => f.label === 'M.Cap');
  return [...facts.slice(0, cap + 1), ...rows, ...facts.slice(cap + 1)];
}

/** Sector · industry · themes, as one line. */
export function classLine(h: Health): string {
  return [h.sector, h.industry && h.industry !== h.sector ? h.industry : null].filter(Boolean).join(' · ');
}

/** The info box's line on how the price took its results: the last reaction and the average size of the last eight. A results day the server estimated from a volume spike (no announced day kept) reads `est.`. */
export function resultsFact(events: readonly { kind: string; at: number; reaction?: number; estimated?: boolean }[]): Fact | null {
  const r = events.filter((e) => e.kind === 'results' && typeof e.reaction === 'number').sort((a, b) => a.at - b.at);
  if (!r.length) return null;
  const last = r[r.length - 1]!;
  const recent = r.slice(-8);
  const avg = recent.reduce((a, e) => a + Math.abs(e.reaction!), 0) / recent.length;
  const ups = recent.filter((e) => e.reaction! > 0).length;
  const est = recent.filter((e) => e.estimated).length;
  const day = new Date(last.at).toLocaleDateString('en-IN', { month: 'short', year: '2-digit', timeZone: 'UTC' });
  const estNote = est ? ` ${est} of these ${est === 1 ? 'dates is an estimate' : 'dates are estimates'} (est.). No results announcement is on record for ${est === 1 ? 'that quarter' : 'those quarters'}, so the day with the largest volume spike in the results window is used.` : '';
  return {
    label: 'Results move',
    value: `${last.reaction! > 0 ? '+' : ''}${last.reaction!.toFixed(1)}% (${day}${last.estimated ? ' est.' : ''}) · avg ±${avg.toFixed(1)}%`,
    tip: `How price reacted to results, from the close before to the close the day after. It shows the last one (${day}) and the average size of the last ${recent.length}, of which ${ups} were up. A large average means results move this stock a lot, so consider a smaller position.${estNote}`,
    tone: last.reaction! > 0 ? 'up' : 'down',
  };
}
