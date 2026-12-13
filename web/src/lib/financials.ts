/**
 * A company's financials as the server keeps them (bins/server financials.rs,
 * read from screener.in), and the figures worked out of them.
 */
import type { Fact } from './stock-info';

export interface FinRow {
  label: string;
  values: (number | null)[];
}
export interface FinTable {
  columns: string[];
  rows: FinRow[];
}
export interface Company {
  ticker: string;
  fetched_at: number;
  consolidated: boolean;
  ratios: [string, string][];
  tables: Record<string, FinTable>;
}

const held = new Map<string, Promise<Company>>();

/** A stock's financials (`index:SAILIFE_NS`): asked for once a page load, or again after a failure. */
export function financialsOf(market: string): Promise<Company> {
  let got = held.get(market);
  if (!got) {
    got = fetch(`/api/financials?market=${encodeURIComponent(market)}`).then(async (res) => {
      const body = (await res.json()) as Company & { error?: string };
      if (!res.ok || !body.tables) throw new Error(body.error || `the server answered ${res.status}`);
      return body;
    });
    held.set(market, got);
    got.catch(() => held.delete(market));
  }
  return got;
}

/** A line of a table, by its name (case and a trailing `%` aside). */
export function line(t: FinTable | undefined, name: string): (number | null)[] | null {
  const want = name.toLowerCase().replace(/\s*%$/, '');
  return t?.rows.find((r) => r.label.toLowerCase().replace(/\s*%$/, '') === want)?.values ?? null;
}

const last = (xs: (number | null)[] | null, back = 0): number | null => (xs && xs.length > back ? (xs[xs.length - 1 - back] ?? null) : null);
const growth = (now: number | null, then: number | null): number | null => (now !== null && then !== null && then > 0 ? (now / then - 1) * 100 : null);
const ratio = (c: Company, name: string): string | null => c.ratios.find(([n]) => n.toLowerCase() === name.toLowerCase())?.[1] ?? null;
const pct = (v: number) => `${v >= 0 ? '+' : ''}${v.toFixed(0)}%`;

/** The figures worth a glance, for the chart's info box and the panel's head. */
export function keyFigures(c: Company): Fact[] {
  const out: Fact[] = [];
  const q = c.tables.quarters;
  const pe = ratio(c, 'Stock P/E');
  if (pe) out.push({ label: 'P/E', value: pe, tip: 'Price over the last four quarters’ earnings per share (screener.in)' });
  const roe = ratio(c, 'ROE');
  const roce = ratio(c, 'ROCE');
  if (roe || roce) out.push({ label: 'ROE · ROCE', value: `${roe ?? '–'} · ${roce ?? '–'}`, tip: 'Return on equity and on capital employed, last year: above 15% is a good business' });
  // The latest quarter against the same quarter a year before.
  const sales = growth(last(line(q, 'Sales') ?? line(q, 'Revenue')), last(line(q, 'Sales') ?? line(q, 'Revenue'), 4));
  const profit = growth(last(line(q, 'Net Profit')), last(line(q, 'Net Profit'), 4));
  if (sales !== null || profit !== null)
    out.push({ label: 'Qtr YoY', value: `Sales ${sales === null ? '–' : pct(sales)} · Profit ${profit === null ? '–' : pct(profit)}`, tip: `${q?.columns[q.columns.length - 1] ?? 'The latest quarter'} against the same quarter a year before`, tone: (profit ?? 0) >= 20 && (sales ?? 0) >= 10 ? 'up' : (profit ?? 0) < 0 ? 'down' : undefined });
  const bs = c.tables['balance-sheet'];
  const debt = last(line(bs, 'Borrowings'));
  const equity = (last(line(bs, 'Equity Capital')) ?? 0) + (last(line(bs, 'Reserves')) ?? 0);
  if (debt !== null && equity > 0) out.push({ label: 'Debt/Equity', value: (debt / equity).toFixed(2), tip: 'Borrowings over shareholders’ equity, latest balance sheet: under 0.5 is light', tone: debt / equity > 1 ? 'down' : undefined });
  const promoters = line(c.tables.shareholding, 'Promoters');
  const p = last(promoters);
  if (p !== null) {
    const change = p - (last(promoters, 1) ?? p);
    out.push({ label: 'Promoters', value: `${p.toFixed(1)}%${Math.abs(change) >= 0.01 ? ` (${change > 0 ? '+' : ''}${change.toFixed(2)})` : ''}`, tip: 'Promoters’ holding, and its change since the quarter before', tone: change > 0.1 ? 'up' : change < -0.5 ? 'down' : undefined });
  }
  return out;
}
