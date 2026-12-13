import { assertEquals } from 'jsr:@std/assert';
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
