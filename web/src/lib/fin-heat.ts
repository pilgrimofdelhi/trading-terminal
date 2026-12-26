/**
 * The financial tables' heatmap (panels/FinancialsPanel, panels/Stock360Panel):
 * each cell shaded by how its line moved against the comparable period, the
 * same quarter a year before for quarterly results, the quarter before for
 * shareholding, else the year before, and whether that move is good for that
 * line. Sales up is good; borrowings up is bad; tax rate is neither. Shaded with
 * the seasonality heatmap's colours (lib/heat `shade`): the theme's up colour
 * for better, its down colour for worse, stronger as the move is bigger.
 */
import { createSignal } from 'solid-js';
import { periodBefore } from './financials';
import { readPref, writePref } from './prefs';

/**
 * Which way is better for a line. `up`/`down`: its own move; `value`: a growth
 * line, read by its own figure (+18% growth is good, −5% is bad); `vs-sales`:
 * a cost, read as a share of sales (costs rising slower than sales is good);
 * `neutral`: not coloured.
 */
export type Good = 'up' | 'down' | 'neutral' | 'vs-sales' | 'value';
/** How a move is measured: per cent of the earlier figure, percentage points, or days (relative). */
export type Measure = 'rel' | 'pts' | 'days';

export interface Rule {
  good: Good;
  measure: Measure;
  /** The move (in the measure's unit) that reaches full colour. */
  full: number;
  /** A move smaller than this is left uncoloured: about flat. */
  dead: number;
  /** What the line is, for the tooltip (`Sales`, `Promoter holding`). */
  what: string;
  /** Why its rise is good or bad, and its fall (`sales growing`, `sales falling`). */
  rising: string;
  falling: string;
  /** Read as a tendency, not a verdict: "usually a positive". Also half the colour. */
  soft?: boolean;
  /** For a neutral line, why it is not coloured; else a caveat to the verdict. */
  note?: string;
}

const r = (good: Good, measure: Measure, full: number, dead: number, what: string, rising = '', falling = '', more: Partial<Rule> = {}): Rule => ({ good, measure, full, dead, what, rising, falling, ...more });
const neutral = (what: string, note: string): Rule => r('neutral', 'rel', 1, 0, what, '', '', { note });

/** A bank's lines that read otherwise than a company's: its interest and borrowings are its raw material. */
const BANK: [RegExp, Rule][] = [
  [/^interest\b/i, neutral('Interest', 'A bank’s interest cost is what it pays on deposits and borrowings, so it grows with the business.')],
  [/^borrowings?\b/i, neutral('Borrowings', 'A bank borrows in order to lend, so its borrowings grow with the business.')],
];

/**
 * The good direction of every line on screener.in's tables, first match wins.
 * Exported for the tests and the legend; the judgement calls carry a note.
 */
export const RULES: [RegExp, Rule][] = [
  // Growth lines (Screener's and the ones worked out here): read by their own figure.
  [/growth/i, r('value', 'rel', 40, 2, 'Growth', 'growing', 'shrinking')],
  // Quarterly results and profit & loss.
  [/^(sales|revenue)\b/i, r('up', 'rel', 40, 2, 'Sales', 'sales growing', 'sales falling')],
  [/^expenses\b/i, r('vs-sales', 'pts', 5, 0.3, 'Expenses', 'costs rising faster than sales', 'costs rising slower than sales', { note: 'Costs can grow as long as sales grow faster.' })],
  [/^(operating profit|financing profit|ebitda)\b/i, r('up', 'rel', 60, 2, 'Operating profit', 'operating profit growing', 'operating profit falling')],
  [/^(opm|financing margin|operating margin|ebitda margin)/i, r('up', 'pts', 5, 0.3, 'Margin', 'margin widening', 'margin narrowing')],
  [/^other income/i, neutral('Other income', 'This income comes from outside the business, such as treasury gains or one-offs. It can flatter profit, and you will see a warning when it is a large part of profit before tax.')],
  [/^interest coverage/i, r('up', 'rel', 30, 3, 'Interest coverage', 'more profit per rupee of interest', 'less profit per rupee of interest')],
  [/^interest\b/i, r('down', 'rel', 40, 3, 'Interest', 'more interest to pay', 'less interest to pay')],
  [/^depreciation/i, neutral('Depreciation', 'This rises with new plant and machinery, which is neither good nor bad by itself.')],
  [/^profit before tax/i, r('up', 'rel', 60, 2, 'Profit before tax', 'profit growing', 'profit falling')],
  [/^tax\b/i, neutral('Tax rate', 'A change in the tax rate is rarely good or bad by itself.')],
  [/^(net profit|profit after tax|pat)\b/i, r('up', 'rel', 60, 2, 'Net profit', 'profit growing', 'profit falling')],
  [/^eps/i, r('up', 'rel', 60, 2, 'EPS', 'earnings per share growing', 'earnings per share falling')],
  [/^dividend payout/i, neutral('Dividend payout', 'How much profit to pay out is a company’s choice, and is neither good nor bad by itself.')],
  [/^(exceptional|extraordinary|profit from assoc|minority)/i, neutral('One-off line', 'This is a one-off item or comes from outside the company’s main business.')],
  [/npa/i, r('down', 'pts', 1, 0.05, 'NPA', 'bad loans rising', 'bad loans falling')],
  // Balance sheet.
  [/^(equity( share)? capital|share capital)/i, r('down', 'rel', 10, 0.5, 'Equity capital', 'new shares issued (dilution)', 'shares bought back', { soft: true, note: 'A rise usually means new shares, which dilute existing holders. A bonus issue or split also raises it, but without dilution.' })],
  [/^(no\.? of (equity )?shares|number of shares|shares outstanding)/i, r('down', 'rel', 10, 0.5, 'Number of shares', 'more shares (dilution)', 'fewer shares (buyback)', { soft: true, note: 'A split or bonus multiplies the share count without diluting anyone.' })],
  [/^reserves/i, r('up', 'rel', 30, 2, 'Reserves', 'retained profit building up', 'reserves shrinking')],
  [/^borrowings?\b|^(total )?debt\b/i, r('down', 'rel', 40, 3, 'Borrowings', 'more debt', 'debt paid down')],
  [/^deposits/i, r('up', 'rel', 30, 2, 'Deposits', 'the bank’s deposits growing', 'deposits shrinking')],
  [/^(other liabilities|total liabilities|fixed assets|net block|gross block|cwip|capital work|investments|other assets|total assets)/i, neutral('Balance-sheet line', 'This grows with the business and is neither good nor bad by itself.')],
  // Cash flow.
  [/operating activit/i, r('up', 'rel', 60, 2, 'Cash from operations', 'more cash from the business', 'less cash from the business')],
  [/investing activit/i, neutral('Cash from investing', 'This is usually negative because the company is investing in plant and other assets. It is neither good nor bad by itself.')],
  [/financing activit/i, neutral('Cash from financing', 'A negative figure can mean debt was repaid or dividends were paid. A positive figure can mean new debt or new shares.')],
  [/^free cash flow/i, r('up', 'rel', 60, 2, 'Free cash flow', 'more cash left after capex', 'less cash left after capex')],
  [/^net cash flow/i, neutral('Net cash flow', 'This is the year’s change in cash after all spending.')],
  [/^cfo\s*\/|^cash from operations?\s*\//i, r('up', 'pts', 20, 2, 'Cash conversion', 'more of profit turning into cash', 'less of profit turning into cash')],
  // Ratios.
  [/cash conversion cycle/i, r('down', 'days', 30, 3, 'Cash conversion cycle', 'cash tied up longer', 'cash tied up for less time')],
  [/debtor days|receivable days/i, r('down', 'days', 30, 3, 'Debtor days', 'customers paying slower', 'customers paying faster')],
  [/inventory days/i, r('down', 'days', 30, 3, 'Inventory days', 'stock sitting longer', 'stock moving faster')],
  [/days payable|payable days/i, neutral('Days payable', 'Paying suppliers later frees up cash, but it can also be a sign of strain.')],
  [/working capital days/i, r('down', 'days', 30, 3, 'Working capital days', 'more cash tied up in working capital', 'less cash tied up in working capital')],
  [/^(roce|roe|roa|return on)/i, r('up', 'pts', 5, 0.3, 'Return ratio', 'returns improving', 'returns falling')],
  [/^(debt\s*\/\s*equity|debt to equity)/i, r('down', 'rel', 40, 3, 'Debt to equity', 'more leverage', 'less leverage')],
  // Shareholding.
  [/pledg/i, r('down', 'pts', 3, 0.05, 'Pledged shares', 'more of the promoters’ shares pledged', 'fewer pledged')],
  [/^promoters?/i, r('up', 'pts', 3, 0.05, 'Promoter holding', 'promoters buying', 'promoters selling', { soft: true })],
  [/^fiis?\b|^foreign/i, r('up', 'pts', 3, 0.05, 'FII holding', 'foreign institutions buying', 'foreign institutions selling', { soft: true, note: 'Buying by institutions is usually seen as support for the stock, though it is a weaker signal than buying by promoters.' })],
  [/^diis?\b|^domestic/i, r('up', 'pts', 3, 0.05, 'DII holding', 'mutual funds and insurers buying', 'mutual funds and insurers selling', { soft: true, note: 'Buying by institutions is usually seen as support for the stock, though it is a weaker signal than buying by promoters.' })],
  [/^(public|retail|government|others)/i, neutral('Holding', 'This moves as promoters and institutions buy or sell.')],
  [/no\.? of shareholders/i, neutral('Shareholders', 'More shareholders can mean real interest or just retail froth.')],
];

/** A line's rule, a bank's where it reads otherwise; an unknown line is neutral. */
export function ruleOf(label: string, bank = false): Rule {
  const name = label.trim();
  if (bank) for (const [re, rule] of BANK) if (re.test(name)) return rule;
  for (const [re, rule] of RULES) if (re.test(name)) return rule;
  return neutral(name, 'This line has no clear good or bad direction.');
}

/** A bank's or NBFC's table: Screener shows them with revenue, financing profit and margin, deposits, NPAs. */
export const isBank = (labels: readonly string[]): boolean => labels.some((l) => /^(financing (profit|margin)|deposits|gross npa|net npa)/i.test(l.trim()));

/** The period each column is set against: quarterly results against the same quarter a year before, shareholding the quarter before, else the year before. */
export function basisOf(section: string): { months: number; back: number; label: string } {
  if (section === 'quarters') return { months: 12, back: 4, label: 'YoY' };
  if (section === 'shareholding') return { months: 3, back: 1, label: 'QoQ' };
  return { months: 12, back: 1, label: 'YoY' };
}

export interface HeatCell {
  /** In [-1, 1]: above 0 better, below 0 worse; 0 uncoloured. */
  t: number;
  tip: string;
  /** Uncoloured, but worth a look (other income a large part of profit). */
  warn?: boolean;
}

const num = (v: number, d = 0) => Math.abs(v).toLocaleString('en-IN', { maximumFractionDigits: d });
const signed = (v: number, d = 0, unit = '%') => `${v > 0 ? '+' : v < 0 ? '−' : ''}${num(v, d)}${unit}`;
const fig = (v: number) => `${v < 0 ? '−' : ''}${num(v, Math.abs(v) < 100 ? 2 : 0)}`;
const clamp = (x: number) => Math.max(-1, Math.min(1, x));

/** A move's strength, signed by good (+) or bad (−), or 0 inside the dead zone. */
function strength(move: number, rule: Rule, sign: 1 | -1): number {
  if (!Number.isFinite(move) || Math.abs(move) < rule.dead) return 0;
  return clamp((move / rule.full) * sign) * (rule.soft ? 0.6 : 1);
}

function verdict(t: number, rule: Rule): string {
  if (t === 0) return 'about flat';
  if (rule.soft) return t > 0 ? 'usually a positive' : 'usually a negative';
  return Math.abs(t) >= 0.5 ? (t > 0 ? 'good' : 'bad') : t > 0 ? 'slightly better' : 'slightly worse';
}

/**
 * One line's cells, oldest first as the table keeps them. `sales`: the table's
 * sales line, for a cost read against it. `other`: what else the tooltip needs
 * (profit before tax, for other income's share of it).
 */
export function heatLine(section: string, columns: readonly string[], label: string, values: readonly (number | null)[], ctx: { bank?: boolean; sales?: readonly (number | null)[] | null; pbt?: readonly (number | null)[] | null } = {}): (HeatCell | null)[] {
  const rule = ruleOf(label, ctx.bank);
  const basis = basisOf(section);
  return values.map((v, i) => {
    if (v === null || !Number.isFinite(v)) return null;
    const what = rule.what === 'Growth' || rule.what === 'Return ratio' || rule.what === 'Margin' || rule.what === 'Holding' || rule.what === 'Balance-sheet line' || rule.what === 'One-off line' ? label.trim() : rule.what;
    if (rule.good === 'value') {
      // A growth line: its own figure is the move.
      const t = strength(v, rule, 1);
      return { t, tip: `${what} ${signed(v, 1)}: ${verdict(t, rule)}${t ? ` (${v > 0 ? rule.rising : rule.falling})` : ''}` };
    }
    const j = periodBefore(columns, i, basis.months, basis.back);
    const then = j === null ? null : values[j];
    const vs = j === null ? '' : ` vs ${columns[j]}`;
    if (rule.good === 'neutral') {
      // Other income: no colour, but a caution where it is a large part of profit.
      const pbt = ctx.pbt?.[i];
      if (/^other income/i.test(label.trim()) && pbt != null && pbt > 0 && v > 0 && v / pbt >= 0.25) {
        return { t: 0, warn: true, tip: `Other income is ${num((v / pbt) * 100)}% of profit before tax, so much of the profit is not from the main business. Check whether it is a one-off.` };
      }
      return null;
    }
    if (then == null || !Number.isFinite(then)) return null;
    if (rule.good === 'vs-sales') {
      const s = ctx.sales?.[i];
      const s0 = j === null ? null : ctx.sales?.[j];
      if (s == null || s0 == null || !(s > 0) || !(s0 > 0)) return null;
      const share = (v / s) * 100;
      const before = (then / s0) * 100;
      const t = strength(share - before, rule, -1);
      const grew = then > 0 ? `${signed((v / then - 1) * 100)} ${basis.label}, sales ${signed((s / s0 - 1) * 100)}` : `${basis.label}`;
      return { t, tip: `${what} ${grew}${vs}. That is ${num(share, 1)}% of sales, from ${num(before, 1)}%: ${verdict(t, rule)}${t ? ` (${t > 0 ? rule.falling : rule.rising})` : ''}` };
    }
    const sign = rule.good === 'up' ? 1 : -1;
    if (rule.measure === 'pts') {
      const move = v - then;
      const t = strength(move, rule, sign);
      return { t, tip: `${what} ${move >= 0 ? 'up' : 'down'} ${num(move, 2)} pts ${basis.label}${vs} (${num(then, 2)}% → ${num(v, 2)}%): ${verdict(t, rule)}${t ? ` (${move > 0 ? rule.rising : rule.falling})` : ''}` };
    }
    if (rule.measure === 'days') {
      // Against the earlier figure, at least 30 days, so a cycle near zero or below it does not swing wildly.
      const move = ((v - then) / Math.max(Math.abs(then), 30)) * 100;
      const t = strength(move, rule, sign);
      return { t, tip: `${what} ${v - then >= 0 ? 'up' : 'down'} ${num(v - then)} days ${basis.label}${vs} (${num(then)} → ${num(v)}): ${verdict(t, rule)}${t ? ` (${v > then ? rule.rising : rule.falling})` : ''}` };
    }
    // Relative: per cent of the earlier figure, signed by better or worse; a loss narrowing is a rise.
    if (then === 0) {
      if (v === 0) return null;
      const t = clamp(Math.sign(v) * sign) * (rule.soft ? 0.6 : 1);
      return { t, tip: `${what} ${fig(v)} from 0 ${basis.label}${vs}: ${verdict(t, rule)}${t ? ` (${v > 0 ? rule.rising : rule.falling})` : ''}` };
    }
    const move = ((v - then) / Math.abs(then)) * 100;
    if (sign === 1 && then > 0 && v <= 0) return { t: -1, tip: `${what} turned to a loss ${basis.label}${vs} (${fig(then)} → ${fig(v)}): bad` };
    if (sign === 1 && then < 0 && v >= 0) return { t: 1, tip: `${what} turned to a profit ${basis.label}${vs} (${fig(then)} → ${fig(v)}): good` };
    const t = strength(move, rule, sign);
    if (sign === 1 && then < 0) return { t, tip: `Loss ${v > then ? 'narrowed' : 'widened'} ${basis.label}${vs} (${fig(then)} → ${fig(v)}): ${verdict(t, rule)}` };
    return { t, tip: `${what} ${signed(move)} ${basis.label}${vs}: ${verdict(t, rule)}${t ? ` (${move > 0 ? rule.rising : rule.falling})` : ''}${rule.note && t ? `. ${rule.note}` : ''}` };
  });
}

/** Every line of a table, as heatLine reads each, with the table's sales and profit before tax at hand. */
export function heatTable(section: string, columns: readonly string[], rows: readonly { label: string; values: readonly (number | null)[] }[]): (HeatCell | null)[][] {
  const find = (re: RegExp) => rows.find((r) => re.test(r.label.trim()))?.values ?? null;
  const ctx = { bank: isBank(rows.map((r) => r.label)), sales: find(/^(sales|revenue)\b(?!.*growth)/i), pbt: find(/^profit before tax/i) };
  return rows.map((r) => heatLine(section, columns, r.label, r.values, ctx));
}

/** The "Colour cells" switch, shared by the Financials panel and Stock 360, kept in this browser. */
const [heatOn, setHeat] = createSignal(readPref('finHeat') !== '0');
export { heatOn };
export function setHeatOn(on: boolean): void {
  setHeat(on);
  writePref('finHeat', on ? '1' : '0');
}
