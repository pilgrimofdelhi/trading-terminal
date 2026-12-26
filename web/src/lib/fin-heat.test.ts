/// <reference lib="deno.ns" />
/** The financial tables' heatmap: which way is good for each line, and how a move is read. */
import { assert, assertEquals } from 'jsr:@std/assert@1';
import { basisOf, heatLine, heatTable, isBank, ruleOf, type Good } from './fin-heat.ts';

Deno.test('every line Screener shows has the good direction an analyst gives it', () => {
  const want: [string, Good][] = [
    // Quarterly results, profit and loss.
    ['Sales', 'up'], ['Revenue', 'up'], ['Expenses', 'vs-sales'], ['Operating Profit', 'up'], ['OPM %', 'up'],
    ['Other Income', 'neutral'], ['Interest', 'down'], ['Depreciation', 'neutral'], ['Profit before tax', 'up'], ['Tax %', 'neutral'],
    ['Net Profit', 'up'], ['EPS in Rs', 'up'], ['Dividend Payout %', 'neutral'], ['Exceptional items', 'neutral'],
    ['Sales growth', 'value'], ['YoY Sales growth', 'value'], ['QoQ Profit growth', 'value'],
    // Banks and NBFCs.
    ['Financing Profit', 'up'], ['Financing Margin %', 'up'], ['Gross NPA %', 'down'], ['Net NPA %', 'down'], ['Deposits', 'up'],
    // Balance sheet.
    ['Equity Capital', 'down'], ['Reserves', 'up'], ['Borrowings', 'down'], ['Other Liabilities', 'neutral'], ['Total Liabilities', 'neutral'],
    ['Fixed Assets', 'neutral'], ['CWIP', 'neutral'], ['Investments', 'neutral'], ['Other Assets', 'neutral'], ['Total Assets', 'neutral'],
    // Cash flow.
    ['Cash from Operating Activity', 'up'], ['Cash from Investing Activity', 'neutral'], ['Cash from Financing Activity', 'neutral'],
    ['Net Cash Flow', 'neutral'], ['Free Cash Flow', 'up'], ['CFO/OP', 'up'], ['CFO/EBITDA', 'up'],
    // Ratios.
    ['Debtor Days', 'down'], ['Inventory Days', 'down'], ['Days Payable', 'neutral'], ['Cash Conversion Cycle', 'down'], ['Working Capital Days', 'down'],
    ['ROCE %', 'up'], ['ROE %', 'up'], ['Interest Coverage', 'up'], ['Debt to equity', 'down'],
    // Shareholding.
    ['Promoters', 'up'], ['Pledged %', 'down'], ['FIIs', 'up'], ['DIIs', 'up'], ['Public', 'neutral'], ['Government', 'neutral'], ['No. of Shareholders', 'neutral'],
    ['No. of Equity Shares', 'down'],
    ['Something new', 'neutral'],
  ];
  assertEquals(want.map(([l]) => [l, ruleOf(l).good]), want);
  // A bank's interest and borrowings are its raw material, not a burden.
  assertEquals(ruleOf('Interest', true).good, 'neutral');
  assertEquals(ruleOf('Borrowing', true).good, 'neutral');
  assert(isBank(['Revenue', 'Interest', 'Financing Profit']) && !isBank(['Sales', 'Interest']));
});

const Q = ['Sep 2024', 'Dec 2024', 'Mar 2025', 'Jun 2025', 'Sep 2025'];

Deno.test('a quarter is set against the same quarter a year before, found by its date', () => {
  // Mar 2024 is missing: Mar 2025 has no quarter a year before it, rather than one four columns back; Sep 2025 goes against Sep 2024.
  const cols = ['Dec 2023', 'Jun 2024', ...Q];
  const sales = [90, 95, 100, 102, 104, 106, 118];
  const cells = heatLine('quarters', cols, 'Sales', sales);
  assertEquals([cells[0], cells[1], cells[2], cells[4]], [null, null, null, null]);
  assert(cells[3]!.tip.includes('vs Dec 2023') && cells[5]!.tip.includes('vs Jun 2024'));
  const last = cells[6]!;
  assert(last.t > 0, 'sales up 18% is good');
  assertEquals(last.tip, 'Sales +18% YoY vs Sep 2024: slightly better (sales growing)');
  assertEquals(basisOf('quarters').label, 'YoY');
  assertEquals(basisOf('shareholding').months, 3);
});

Deno.test('the colour grows with the move and stops at full; a small move is flat', () => {
  const t = (v: number) => heatLine('profit-loss', ['Mar 2024', 'Mar 2025'], 'Sales', [100, v])[1]!.t;
  assertEquals(t(101), 0, '1% is about flat');
  assert(t(110) > 0 && t(120) > t(110) && t(140) === 1 && t(300) === 1);
  assert(t(80) < 0 && t(60) === -1);
});

Deno.test('down is good for debt and interest; dilution reads as usually a negative', () => {
  const y = ['Mar 2024', 'Mar 2025'];
  assert(heatLine('balance-sheet', y, 'Borrowings', [100, 140])[1]!.t === -1);
  assert(heatLine('balance-sheet', y, 'Borrowings', [100, 70])[1]!.t > 0);
  assert(heatLine('balance-sheet', y, 'Borrowings', [0, 50])[1]!.t < 0, 'debt from none is worse');
  const eq = heatLine('balance-sheet', y, 'Equity Capital', [100, 110])[1]!;
  assert(eq.t < 0 && eq.t >= -0.6, 'soft: at most 0.6');
  assert(eq.tip.includes('usually a negative') && eq.tip.includes('bonus'), eq.tip);
  assertEquals(heatLine('balance-sheet', y, 'Equity Capital', [100, 100])[1]!.t, 0);
});

Deno.test('a loss narrowing is better; a profit turning to a loss is worst, and back the best', () => {
  const y = ['Mar 2024', 'Mar 2025'];
  const narrowed = heatLine('profit-loss', y, 'Net Profit', [-100, -60])[1]!;
  assert(narrowed.t > 0);
  assertEquals(narrowed.tip, 'Loss narrowed YoY vs Mar 2024 (−100 → −60): good');
  assert(heatLine('profit-loss', y, 'Net Profit', [-100, -150])[1]!.t < 0, 'a loss widening is worse');
  const loss = heatLine('profit-loss', y, 'Net Profit', [120, -45])[1]!;
  assertEquals(loss.t, -1);
  assert(loss.tip.includes('turned to a loss'));
  assertEquals(heatLine('profit-loss', y, 'Net Profit', [-45, 10])[1]!.t, 1);
  assert(heatLine('cash-flow', y, 'Cash from Operating Activity', [-50, 20])[1]!.t === 1);
});

Deno.test('percentages move in points: margins, returns and holdings', () => {
  const opm = heatLine('quarters', Q, 'OPM %', [15, 16, 16, 17, 17.5])[4]!;
  assert(opm.t > 0 && opm.tip.startsWith('OPM % up 2.5 pts YoY vs Sep 2024'), opm.tip);
  const sh = ['Jun 2025', 'Sep 2025'];
  const p = heatLine('shareholding', sh, 'Promoters', [55.2, 53.1])[1]!;
  assert(p.t < 0);
  assertEquals(p.tip, 'Promoter holding down 2.1 pts QoQ vs Jun 2025 (55.2% → 53.1%): usually a negative (promoters selling)');
  assert(heatLine('shareholding', sh, 'FIIs', [10, 11])[1]!.t > 0);
  assertEquals(heatLine('shareholding', sh, 'Public', [20, 25])[1], null, 'public holding is not coloured');
  assert(heatLine('quarters', Q, 'Gross NPA %', [3, 3, 3, 3, 2.2])[4]!.t > 0, 'bad loans falling');
});

Deno.test('days: fewer debtor days are better; a cycle near zero does not swing wildly', () => {
  const y = ['Mar 2024', 'Mar 2025'];
  assert(heatLine('ratios', y, 'Debtor Days', [60, 50])[1]!.t > 0);
  assert(heatLine('ratios', y, 'Inventory Days', [60, 80])[1]!.t < 0);
  const ccc = heatLine('ratios', y, 'Cash Conversion Cycle', [2, 5])[1]!;
  assert(ccc.t < 0 && ccc.t > -0.5, `3 days on a cycle of 2 is not a full swing: ${ccc.t}`);
});

Deno.test('neutral lines are not coloured; other income warns when it is much of profit', () => {
  const t = heatTable('quarters', Q, [
    { label: 'Sales', values: [100, 100, 100, 100, 100] },
    { label: 'Other Income', values: [1, 1, 1, 1, 30] },
    { label: 'Profit before tax', values: [20, 20, 20, 20, 60] },
    { label: 'Tax %', values: [25, 25, 25, 25, 30] },
  ]);
  assertEquals(t[3], [null, null, null, null, null]);
  assertEquals(t[1]!.slice(0, 4), [null, null, null, null]);
  assert(t[1]![4]!.warn && t[1]![4]!.t === 0 && t[1]![4]!.tip.includes('50% of profit before tax'));
});

Deno.test('expenses read against sales: growing slower than sales is better', () => {
  const rows = [
    { label: 'Sales', values: [100, 100, 100, 100, 130] },
    { label: 'Expenses', values: [80, 80, 80, 80, 96] },
  ];
  const e = heatTable('quarters', Q, rows)[1]![4]!;
  assert(e.t > 0, 'costs +20% on sales +30%: share of sales 80% → 74%');
  assert(e.tip.startsWith('Expenses +20% YoY, sales +30% vs Sep 2024. That is 73.8% of sales, from 80%: '), e.tip);
  const worse = heatTable('quarters', Q, [rows[0]!, { label: 'Expenses', values: [80, 80, 80, 80, 120] }])[1]![4]!;
  assert(worse.t < 0);
});

Deno.test('growth lines read by their own figure; yearly tables go against the year before, TTM the last year', () => {
  const g = heatLine('quarters', Q, 'YoY Sales growth', [null, 5, -12, 0.5, 30]);
  assertEquals(g[0], null);
  assert(g[1]!.t > 0 && g[2]!.t < 0 && g[3]!.t === 0 && g[4]!.t > g[1]!.t);
  assertEquals(g[2]!.tip, 'YoY Sales growth −12%: slightly worse (shrinking)');
  const ttm = heatLine('profit-loss', ['Mar 2024', 'Mar 2025', 'TTM'], 'Net Profit', [100, 120, 150]);
  assertEquals(ttm[0], null, 'no year before the first');
  assert(ttm[2]!.tip.includes('vs Mar 2025'));
});

Deno.test('a bank: interest is not coloured, its margin and NPAs are', () => {
  const t = heatTable('quarters', Q, [
    { label: 'Revenue', values: [100, 100, 100, 100, 120] },
    { label: 'Interest', values: [60, 60, 60, 60, 80] },
    { label: 'Financing Profit', values: [10, 10, 10, 10, 14] },
    { label: 'Financing Margin %', values: [10, 10, 10, 10, 12] },
  ]);
  assertEquals(t[1]![4], null);
  assert(t[2]![4]!.t > 0 && t[3]![4]!.t > 0);
});
