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

const MONTHS = ['jan', 'feb', 'mar', 'apr', 'may', 'jun', 'jul', 'aug', 'sep', 'oct', 'nov', 'dec'];
/** A column's period as months since year 0 (`Sep 2025`), or null for one that is not a date (`TTM`). */
function monthOf(label: string | undefined): number | null {
  const m = /^([a-z]{3})[a-z]*\.?\s+(\d{4})$/i.exec((label ?? '').trim());
  const at = m ? MONTHS.indexOf(m[1]!.toLowerCase()) : -1;
  return m && at >= 0 ? Number(m[2]) * 12 + at : null;
}

/**
 * The column `months` before column `i`, found by its date, so a quarter missing from the page
 * does not set a quarter against the wrong one; none when that period is not there. A column that
 * is not a date (`TTM`), or a table whose columns are not dates, goes `back` columns instead.
 */
export function periodBefore(columns: readonly string[], i: number, months: number, back: number): number | null {
  const at = monthOf(columns[i]);
  if (at === null || !columns.some((c, j) => j !== i && monthOf(c) !== null)) return i >= back ? i - back : null;
  const j = columns.findIndex((c) => monthOf(c) === at - months);
  return j >= 0 ? j : null;
}
const growth = (now: number | null, then: number | null): number | null => (now !== null && then !== null && then > 0 ? (now / then - 1) * 100 : null);
const ratio = (c: Company, name: string): string | null => c.ratios.find(([n]) => n.toLowerCase() === name.toLowerCase())?.[1] ?? null;
const pct = (v: number) => `${v >= 0 ? '+' : ''}${v.toFixed(0)}%`;

/** The figures worth a glance, for the chart's info box and the panel's head. */
export function keyFigures(c: Company): Fact[] {
  const out: Fact[] = [];
  const q = c.tables.quarters;
  const pe = ratio(c, 'Stock P/E');
  if (pe) out.push({ label: 'P/E', value: pe, tip: 'Price divided by earnings per share over the last 4 quarters (screener.in)' });
  const roe = ratio(c, 'ROE');
  const roce = ratio(c, 'ROCE');
  if (roe || roce) out.push({ label: 'ROE · ROCE', value: `${roe ?? '–'} · ${roce ?? '–'}`, tip: 'Return on equity and return on capital employed for the last year. Above 15% suggests a good business.' });
  // The latest quarter against the same quarter a year before.
  // How many columns back that quarter is, found by its date (a quarter missing from the page shifts no figure).
  const n = q?.columns.length ?? 0;
  const yearAgo = n ? periodBefore(q!.columns, n - 1, 12, 4) : null;
  const then = (xs: (number | null)[] | null) => (yearAgo === null ? null : last(xs, n - 1 - yearAgo));
  const salesLine = line(q, 'Sales') ?? line(q, 'Revenue');
  const sales = growth(last(salesLine), then(salesLine));
  const profit = growth(last(line(q, 'Net Profit')), then(line(q, 'Net Profit')));
  if (sales !== null || profit !== null)
    out.push({ label: 'Qtr YoY', value: `Sales ${sales === null ? '–' : pct(sales)} · Profit ${profit === null ? '–' : pct(profit)}`, tip: `Growth in ${q?.columns[q.columns.length - 1] ?? 'the latest quarter'} compared with the same quarter a year earlier`, tone: (profit ?? 0) >= 20 && (sales ?? 0) >= 10 ? 'up' : (profit ?? 0) < 0 ? 'down' : undefined });
  const bs = c.tables['balance-sheet'];
  const debt = last(line(bs, 'Borrowings'));
  const equity = (last(line(bs, 'Equity Capital')) ?? 0) + (last(line(bs, 'Reserves')) ?? 0);
  if (debt !== null && equity > 0) out.push({ label: 'Debt/Equity', value: (debt / equity).toFixed(2), tip: 'Borrowings divided by shareholders’ equity, from the latest balance sheet. Below 0.5 means light debt.', tone: debt / equity > 1 ? 'down' : undefined });
  const promoters = line(c.tables.shareholding, 'Promoters');
  const p = last(promoters);
  if (p !== null) {
    const change = p - (last(promoters, 1) ?? p);
    out.push({ label: 'Promoters', value: `${p.toFixed(1)}%${Math.abs(change) >= 0.01 ? ` (${change > 0 ? '+' : ''}${change.toFixed(2)})` : ''}`, tip: 'How much of the company the promoters own, and the change since the previous quarter', tone: change > 0.1 ? 'up' : change < -0.5 ? 'down' : undefined });
  }
  return out;
}

/** What a line is, for its colour and how its figures read. */
export type RowKind = 'income' | 'cost' | 'profit' | 'growth' | 'margin' | 'equity' | 'debt' | 'liability' | 'asset' | 'operating' | 'investing' | 'financing' | 'cash' | 'days' | 'return' | 'promoter' | 'fii' | 'dii' | 'public' | 'count' | 'plain';

export interface ShownRow {
  label: string;
  kind: RowKind;
  /** Percent figures (margins, growth, holdings, returns) read with a `%`; days with `d`. */
  unit: '' | '%' | 'd';
  values: (number | null)[];
  /** Worked out here, not on the company's page. */
  derived?: boolean;
}

const KINDS: [RegExp, RowKind, ShownRow['unit']][] = [
  [/growth/i, 'growth', '%'],
  [/^(sales|revenue|total income|other income)/i, 'income', ''],
  [/^(expenses|interest|depreciation|tax)\b(?!.*%)/i, 'cost', ''],
  [/(opm|margin|tax %|payout|%$)/i, 'margin', '%'],
  [/^(operating profit|financing profit|profit before tax|net profit|eps)/i, 'profit', ''],
  [/^(equity capital|reserves)/i, 'equity', ''],
  [/^borrowings/i, 'debt', ''],
  [/^(other liabilities|total liabilities|deposits)/i, 'liability', ''],
  [/^(fixed assets|cwip|investments|other assets|total assets)/i, 'asset', ''],
  [/operating activity/i, 'operating', ''],
  [/investing activity/i, 'investing', ''],
  [/financing activity/i, 'financing', ''],
  [/(net cash flow|free cash flow|cfo)/i, 'cash', ''],
  [/days|cycle/i, 'days', 'd'],
  [/^(roce|roe)/i, 'return', '%'],
  [/^promoters/i, 'promoter', '%'],
  [/^fiis/i, 'fii', '%'],
  [/^diis/i, 'dii', '%'],
  [/^(public|government|others)/i, 'public', '%'],
  [/no\. of shareholders/i, 'count', ''],
];

export function kindOf(label: string): { kind: RowKind; unit: ShownRow['unit'] } {
  for (const [re, kind, unit] of KINDS) if (re.test(label)) return { kind, unit: unit === '' && /%/.test(label) ? '%' : unit };
  return { kind: 'plain', unit: /%/.test(label) ? '%' : '' };
}

/** Growth of a line against the period `months` before (else `back` columns before), in percent; none where the base is not above 0. */
function growthRow(columns: readonly string[], values: (number | null)[], months: number, back: number): (number | null)[] {
  return values.map((v, i) => {
    const j = periodBefore(columns, i, months, back);
    const then = j === null ? null : values[j];
    return v !== null && then != null && then > 0 ? Math.round((v / then - 1) * 1000) / 10 : null;
  });
}

/**
 * A table's lines as the panel shows them: each with its kind and unit, and the
 * growth Screener leaves out worked in under its line (quarterly against the
 * same quarter a year before, yearly against the year before).
 */
export function shownRows(section: string, t: FinTable): ShownRow[] {
  const out: ShownRow[] = [];
  const back = section === 'quarters' ? 4 : section === 'profit-loss' ? 1 : 0;
  const has = (re: RegExp) => t.rows.some((r) => re.test(r.label));
  for (const r of t.rows) {
    out.push({ label: r.label, values: r.values, ...kindOf(r.label) });
    if (!back) continue;
    // Yearly figures end with TTM: its growth is against the last full year, so left as Screener has it.
    const sales = /^(sales|revenue)$/i.test(r.label);
    const profit = /^net profit$/i.test(r.label);
    if (sales && !has(/^(yoy )?(sales|revenue) growth/i)) out.push({ label: back === 4 ? 'YoY Sales growth' : 'Sales growth', kind: 'growth', unit: '%', values: growthRow(t.columns, r.values, 12, back), derived: true });
    if (profit && !has(/^(yoy )?profit growth/i)) out.push({ label: back === 4 ? 'YoY Profit growth' : 'Profit growth', kind: 'growth', unit: '%', values: growthRow(t.columns, r.values, 12, back), derived: true });
    // Quarterly: also against the quarter just before.
    if (back === 4 && sales) out.push({ label: 'QoQ Sales growth', kind: 'growth', unit: '%', values: growthRow(t.columns, r.values, 3, 1), derived: true });
    if (back === 4 && profit) out.push({ label: 'QoQ Profit growth', kind: 'growth', unit: '%', values: growthRow(t.columns, r.values, 3, 1), derived: true });
  }
  return out;
}

/** A figure as the panel writes it: crores in Indian grouping, percent signed where it is growth. */
export function shownValue(v: number | null, row: Pick<ShownRow, 'kind' | 'unit'>): string {
  if (v === null || !Number.isFinite(v)) return '';
  if (row.kind === 'growth') return `${v > 0 ? '+' : ''}${v.toLocaleString('en-IN', { maximumFractionDigits: 1 })}%`;
  if (row.unit === '%') return `${v.toLocaleString('en-IN', { maximumFractionDigits: 2 })}%`;
  if (row.unit === 'd') return `${Math.round(v).toLocaleString('en-IN')}d`;
  return Math.abs(v) < 100 ? v.toLocaleString('en-IN', { maximumFractionDigits: 2 }) : Math.round(v).toLocaleString('en-IN');
}
