import { assert, assertEquals } from 'jsr:@std/assert';
import { keyFigures, line, type Company } from './financials.ts';

const c: Company = {
  ticker: 'SAILIFE',
  fetched_at: 0,
  consolidated: true,
  ratios: [['Stock P/E', '112'], ['ROE', '15.4 %'], ['ROCE', '19.6 %']],
  tables: {
    quarters: { columns: ['Q1', 'Q2', 'Q3', 'Q4', 'Q5'], rows: [{ label: 'Sales', values: [100, 110, 120, 130, 125] }, { label: 'Net Profit', values: [10, 11, 12, 13, 15] }, { label: 'OPM %', values: [20, 21, 22, 23, 24] }] },
    'balance-sheet': { columns: ['Mar 2026'], rows: [{ label: 'Equity Capital', values: [20] }, { label: 'Reserves', values: [180] }, { label: 'Borrowings', values: [50] }] },
    shareholding: { columns: ['Jun', 'Sep'], rows: [{ label: 'Promoters', values: [34.6, 34.5] }] },
  },
};

Deno.test('lines are found by name', () => {
  assertEquals(line(c.tables.quarters, 'opm'), [20, 21, 22, 23, 24]);
  assertEquals(line(c.tables.quarters, 'Nope'), null);
});

Deno.test('key figures are worked out', () => {
  const got = Object.fromEntries(keyFigures(c).map((f) => [f.label, f.value]));
  assertEquals(got['P/E'], '112');
  assertEquals(got['ROE · ROCE'], '15.4 % · 19.6 %');
  assertEquals(got['Qtr YoY'], 'Sales +25% · Profit +50%');
  assertEquals(got['Debt/Equity'], '0.25');
  assertEquals(got.Promoters, '34.5% (-0.10)');
});

Deno.test('lines are given kinds, units and the growth left out', async () => {
  const { kindOf, shownRows, shownValue } = await import('./financials.ts');
  assertEquals(kindOf('Sales'), { kind: 'income', unit: '' });
  assertEquals(kindOf('OPM %'), { kind: 'margin', unit: '%' });
  assertEquals(kindOf('YoY Sales growth'), { kind: 'growth', unit: '%' });
  assertEquals(kindOf('Net Profit'), { kind: 'profit', unit: '' });
  assertEquals(kindOf('Borrowings'), { kind: 'debt', unit: '' });
  assertEquals(kindOf('Debtor Days'), { kind: 'days', unit: 'd' });
  assertEquals(kindOf('Promoters'), { kind: 'promoter', unit: '%' });
  assertEquals(kindOf('Cash from Operating Activity'), { kind: 'operating', unit: '' });
  const rows = shownRows('quarters', c.tables.quarters!);
  const profitGrowth = rows.find((r) => r.label === 'YoY Profit growth')!;
  assertEquals(profitGrowth.values, [null, null, null, null, 50]);
  assertEquals(rows.find((r) => r.label === 'QoQ Sales growth')!.values, [null, 10, 9.1, 8.3, -3.8]);
  assertEquals(rows.find((r) => r.label === 'QoQ Profit growth')!.values, [null, 10, 9.1, 8.3, 15.4]);
  assert(rows.find((r) => r.label === 'YoY Sales growth')!.derived);
  assertEquals(shownValue(50, profitGrowth), '+50%');
  assertEquals(shownValue(-12.5, profitGrowth), '-12.5%');
  assertEquals(shownValue(24, { kind: 'margin', unit: '%' }), '24%');
  assertEquals(shownValue(123456, { kind: 'income', unit: '' }), '1,23,456');
});

Deno.test('growth is against the same quarter a year before by its date, a missing quarter not shifting it', async () => {
  const { shownRows } = await import('./financials.ts');
  // Jun 2026 is missing: Sep 2026 is set against Sep 2025, not Jun 2025; QoQ against Jun 2026 is not known.
  const t = { columns: ['Jun 2025', 'Sep 2025', 'Dec 2025', 'Mar 2026', 'Sep 2026'], rows: [{ label: 'Sales', values: [100, 200, 300, 400, 300] }, { label: 'Net Profit', values: [10, 20, 30, 40, 30] }] };
  const rows = Object.fromEntries(shownRows('quarters', t).map((r) => [r.label, r.values]));
  assertEquals(rows['YoY Sales growth'], [null, null, null, null, 50]);
  assertEquals(rows['QoQ Sales growth'], [null, 100, 50, 33.3, null]);
  const got = Object.fromEntries(keyFigures({ ...c, tables: { ...c.tables, quarters: t } }).map((f) => [f.label, f.value]));
  assertEquals(got['Qtr YoY'], 'Sales +50% · Profit +50%');
  // Years: TTM against the last full year, as before.
  const y = { columns: ['Mar 2024', 'Mar 2025', 'TTM'], rows: [{ label: 'Sales', values: [100, 150, 180] }] };
  assertEquals(shownRows('profit-loss', y).find((r) => r.label === 'Sales growth')!.values, [null, 50, 20]);
  // A year-end moved (Dec to Mar): no year a year before.
  const moved = { columns: ['Dec 2023', 'Mar 2025'], rows: [{ label: 'Sales', values: [100, 150] }] };
  assertEquals(shownRows('profit-loss', moved).find((r) => r.label === 'Sales growth')!.values, [null, null]);
});
