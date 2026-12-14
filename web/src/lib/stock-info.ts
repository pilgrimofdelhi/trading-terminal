/**
 * An Indian stock's facts for the chart's info box, from the server's daily
 * health (bins/server screens.rs `Health`), and its delivery % lined up with
 * the chart's bars for the Delivery pane.
 */
import type { Health } from './holdings';

const FRESH_MS = 10 * 60_000;
const held = new Map<string, { at: number; answer: Promise<Map<string, Health>> }>();

/** Every stock's health on one exchange, by market (`index:RELIANCE_NS`), read at most every ten minutes. */
export function healthOf(exchange: 'nse' | 'bse' = 'nse'): Promise<Map<string, Health>> {
  const got = held.get(exchange);
  if (got && Date.now() - got.at < FRESH_MS) return got.answer;
  const answer = fetch(`/api/stock-health?exchange=${exchange}`).then(async (res) => {
    const body = (await res.json()) as { stocks?: Health[]; error?: string };
    if (!res.ok || !body.stocks) throw new Error(body.error || `the server answered ${res.status}`);
    return new Map(body.stocks.map((h) => [h.market, h]));
  });
  held.set(exchange, { at: Date.now(), answer });
  answer.catch(() => held.delete(exchange));
  return answer;
}

/** The next read asks the server again. */
export const forgetHealth = () => held.clear();

export interface Fact {
  label: string;
  value: string;
  tip: string;
  tone?: 'up' | 'down';
  /** A class of its own for the value, e.g. live RVol's `rv-hot` (lib/rvol). */
  cls?: string;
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

/** The box's rows, in reading order; a row with nothing known is left out. */
export function facts(h: Health): Fact[] {
  const out: Fact[] = [];
  if (h.mcap != null && h.mcap > 0) out.push({ label: 'M.Cap', value: `${crores(h.mcap)} · ${capSize(h.mcap)}`, tip: 'Market capitalisation: NSE’s count of shares × the last close. Large ≈ ₹1 lakh Cr and up, Mid ≈ ₹30,000 Cr and up, Small ≈ ₹5,000 Cr and up, else Micro (rough guides; SEBI’s own lists go by rank)' });
  const band = h.band ?? null;
  const limits = circuit(h.close, band);
  if (limits) out.push({ label: 'Circuit', value: `${limits.band}% · ${price(limits.lower)} – ${price(limits.upper)}`, tip: `NSE price band for the next session: it cannot trade below ${price(limits.lower)} or above ${price(limits.upper)} (last close ${price(h.close)} ± ${limits.band}%)` });
  else if (band) out.push({ label: 'Circuit', value: /no band/i.test(band) ? 'No band (F&O)' : band, tip: 'NSE price band: stocks in futures & options have no fixed circuit, only a dynamic one' });
  if (h.rs != null) out.push({ label: 'RS', value: String(h.rs), tip: 'Relative strength rating, 1–99: how this stock moved over a year (recent months weigh more) against every other stock. 80+ is a leader', tone: h.rs >= 80 ? 'up' : h.rs < 30 ? 'down' : undefined });
  if (h.vol_ratio != null) out.push({ label: 'RVol', value: `${h.vol_ratio.toFixed(1)}×`, tip: 'Relative volume: the last day’s volume against its 50-day average. Above 1.5× is unusual interest', tone: h.vol_ratio >= 1.5 ? 'up' : undefined });
  if (h.delivery != null) out.push({ label: 'Delivery', value: `${h.delivery.toFixed(0)}%${h.delivery_avg != null ? ` · avg ${h.delivery_avg.toFixed(0)}%` : ''}`, tip: 'Share of the last day’s volume taken into demat (not intraday), and its 20-day average (NSE)', tone: h.delivery_avg != null && h.delivery > h.delivery_avg * 1.3 ? 'up' : undefined });
  if (h.adr != null) out.push({ label: 'ADR', value: `${h.adr.toFixed(1)}%`, tip: 'Average daily range over 20 days: how far it usually swings in a day, high to low' });
  if (h.atr != null) out.push({ label: 'ATR', value: `${price(h.atr)} (${((h.atr / h.close) * 100).toFixed(1)}%)`, tip: '14-day average true range, in rupees and as a share of the price: a common stop distance is 1.5–2× this' });
  if (h.high52 > 0) out.push({ label: '52w high', value: pct((h.close / h.high52 - 1) * 100), tip: `Below the year’s high of ${price(h.high52)}`, tone: h.close >= h.high52 * 0.95 ? 'up' : undefined });
  if (h.low52 > 0) out.push({ label: '52w low', value: pct((h.close / h.low52 - 1) * 100, 0), tip: `Above the year’s low of ${price(h.low52)}` });
  const trend = h.template ? 'Stage 2 ✓' : h.sma200 != null ? (h.close > h.sma200 ? (h.rising200 ? 'Above rising 200D' : 'Above 200D') : 'Below 200D') : null;
  if (trend) out.push({ label: 'Trend', value: trend, tip: 'Stage 2 ✓: Minervini’s trend template passes (price over the 50, 150 and 200-day averages, all stacked and rising, near its high). Otherwise where it sits against its 200-day average', tone: h.template || (h.sma200 != null && h.close > h.sma200) ? 'up' : 'down' });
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
  const freeze = c.freezeQty && c.freezeQty > 0 ? ` Freeze quantity: ${c.freezeQty.toLocaleString('en-IN')} shares an order.` : '';
  const when = c.asOf ? ` (${shortDay(c.asOf)})` : '';
  const out: Fact[] = [
    {
      label: 'Circuit',
      value: `${rupees(upper)} – ${rupees(lower)} (±${band}%) · Dhan`,
      tip: `Today’s price band${when}, from Dhan’s daily instrument list: it cannot trade above ₹${rupees(upper)} or below ₹${rupees(lower)}${on}.${freeze} NSE can revise a band during the session; the list is read before the open and does not follow that.`,
    },
  ];
  if (last != null && last > 0 && last <= upper && last >= lower) {
    const up = (upper / last - 1) * 100;
    const down = (1 - lower / last) * 100;
    out.push({
      label: 'To circuit',
      value: `▲ ${up.toFixed(1)}% · ▼ ${down.toFixed(1)}%`,
      tip: `From the last price ₹${rupees(last)}: ${up.toFixed(1)}% up to the upper circuit (₹${rupees(upper)}), ${down.toFixed(1)}% down to the lower (₹${rupees(lower)})`,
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

const DAY_MS = 86_400_000;

/**
 * Delivery % for each bar from its opening time to the next bar's (the last
 * for `barMs`): the average of the days in it, NaN where none. `avg` is the
 * 20-bar average of those known.
 */
export function deliveryBars(times: ArrayLike<number>, rows: readonly (readonly [number, number])[], barMs = DAY_MS): { pct: Float64Array; avg: Float64Array } {
  const n = times.length;
  const pct = new Float64Array(n).fill(NaN);
  const avg = new Float64Array(n).fill(NaN);
  let r = 0;
  for (let i = 0; i < n; i++) {
    const from = times[i]!;
    const to = i + 1 < n ? times[i + 1]! : from + barMs;
    while (r < rows.length && rows[r]![0] < from) r++;
    let [sum, count] = [0, 0];
    for (let k = r; k < rows.length && rows[k]![0] < to; k++) {
      sum += rows[k]![1];
      count++;
    }
    if (count > 0) pct[i] = sum / count;
  }
  const window: number[] = [];
  for (let i = 0; i < n; i++) {
    if (Number.isNaN(pct[i]!)) continue;
    window.push(pct[i]!);
    if (window.length > 20) window.shift();
    avg[i] = window.reduce((a, b) => a + b, 0) / window.length;
  }
  return { pct, avg };
}

/** 0xRRGGBBAA, as a formula's colours reach the engine. */
const word = (r: number, g: number, b: number, a = 255) => ((r << 24) | (g << 16) | (b << 8) | a) >>> 0;
const HIGH = word(38, 166, 154, 200);
const USUAL = word(120, 123, 134, 150);
const AVG = word(255, 167, 38);

/** The Delivery pane as a formula drawing: its meta and values (crates/render `set_formula`). */
export function deliveryDrawing(times: ArrayLike<number>, rows: readonly (readonly [number, number])[], barMs = DAY_MS): { meta: string; values: Float64Array } {
  const { pct, avg } = deliveryBars(times, rows, barMs);
  const n = times.length;
  const values = new Float64Array(n * 3);
  values.set(pct, 0);
  // Above 1.3× its average: teal, else grey.
  for (let i = 0; i < n; i++) values[n + i] = !Number.isNaN(pct[i]!) && !Number.isNaN(avg[i]!) && pct[i]! > avg[i]! * 1.3 ? HIGH : USUAL;
  values.set(avg, 2 * n);
  const meta = ['pane\t1', 'plot\thistogram\t-\t10\t0\t0\t1\tDelivery %', `plot\tline\t${AVG}\t12\t0\t0\t0\t20-bar avg`].join('\n');
  return { meta, values };
}

/** The info box's line on how the price took its results: the last reaction and the average size of the last eight. */
export function resultsFact(events: readonly { kind: string; at: number; reaction?: number }[]): Fact | null {
  const r = events.filter((e) => e.kind === 'results' && typeof e.reaction === 'number').sort((a, b) => a.at - b.at);
  if (!r.length) return null;
  const last = r[r.length - 1]!;
  const recent = r.slice(-8);
  const avg = recent.reduce((a, e) => a + Math.abs(e.reaction!), 0) / recent.length;
  const ups = recent.filter((e) => e.reaction! > 0).length;
  const day = new Date(last.at).toLocaleDateString('en-IN', { month: 'short', year: '2-digit', timeZone: 'UTC' });
  return {
    label: 'Results move',
    value: `${last.reaction! > 0 ? '+' : ''}${last.reaction!.toFixed(1)}% (${day}) · avg ±${avg.toFixed(1)}%`,
    tip: `How the price took its results: the close before to the close the day after. The last (${day}), and the average size over the last ${recent.length}, ${ups} of them up. A big average means results days move it a lot: size down into them.`,
    tone: last.reaction! > 0 ? 'up' : 'down',
  };
}
