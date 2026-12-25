import { assert, assertEquals } from 'jsr:@std/assert@1';
import { applyCharts, type Parts, tradesOn, tradesWhere, withDesign } from './apply-charts.ts';

// deno-lint-ignore no-explicit-any
type Any = any;
const chart = (id: string, o: object = {}) => ({ id, type: 'chart', market: `index:${id}`, link: null, studies: '', hidden: '', removed: '', studyStyles: {}, log: false, paneWeights: '', view: `${id},2`, ...o });
const make = (): Any => ({
  theme: { bull: '#111111', surface: '#000001' },
  panels: {
    A: chart('A', { studies: 'ema:50,rsi:14', studyStyles: { 'ema:50/line': '#ff0000,2,', 'ribbon/fast': '9' }, chartTheme: { bull: '#00ff00', grid: '1', mine: '1', studyUp: '#222222' }, line: true, log: true, buySell: true, infoShut: true }),
    B: chart('B', { studies: 'ema:20,macd:12:26:9', studyStyles: { 'ema:20/line': '#0000ff,1,', 'macd:12:26:9/hist': '#123456,,' }, chartTheme: { bear: '#aa0000', mine: '0', trades: '0' } }),
    W: { id: 'W', type: 'watchlist' },
  },
  desktops: [{ id: 'd1', name: '', savedAt: 1 }, { id: 'd2', name: '', savedAt: 1, root: {}, theme: { bull: '#333333', grid: '0', surface: '#eeeeee' }, panels: { C: chart('C', { studies: 'ema:20', chartTheme: { bull: '#444444', mineHide: '1' } }) } }],
});
const ALL: Parts = { look: true, type: true, studies: 'same', trades: false };

Deno.test('apply to all charts: the look, the type and the indicators; what is each chart’s own stays', () => {
  const d = make();
  assertEquals(applyCharts(d, 'A', ALL, false).charts, 1);
  const { A, B } = d.panels;
  assertEquals([B.studies, B.studyStyles, B.line, B.log, B.infoShut], [A.studies, A.studyStyles, true, true, true]);
  assertEquals([d.theme.bull, d.theme.grid, B.chartTheme], ['#00ff00', '1', { mine: '0', trades: '0' }], 'its own colours gone, its trades still hidden');
  assertEquals([A.chartTheme, B.buySell], [{ mine: '1' }, undefined]);
  assertEquals([B.market, B.view], ['index:B', 'B,2'], 'its stock and zoom stay');
  assertEquals(d.desktops[1], make().desktops[1], 'the other layout untouched');
  B.studyStyles['x/y'] = '1';
  assert(!('x/y' in A.studyStyles), 'copies, not shared');
});

Deno.test('apply to all charts: every layout, the page’s colours there its own', () => {
  const d = make();
  assertEquals(applyCharts(d, 'A', { ...ALL, trades: true }, true, 99).charts, 2);
  const x = d.desktops[1];
  assertEquals(x.theme, { bull: '#00ff00', grid: '1', surface: '#eeeeee', mine: '1' });
  assertEquals([x.panels.C.studies, x.panels.C.chartTheme, x.panels.C.buySell, x.savedAt], ['ema:50,rsi:14', undefined, true, 99]);
  assertEquals(d.panels.B.chartTheme, undefined, 'the trades too, asked for');
});

Deno.test('apply to all charts: undone, everything is as it was, but what was done since elsewhere', () => {
  const [d, was] = [make(), make()];
  const { undo } = applyCharts(d, 'A', { ...ALL, trades: true }, true, 1);
  d.panels.B.market = 'index:NEW';
  delete d.panels.W;
  undo(d);
  was.panels.B.market = 'index:NEW';
  delete was.panels.W;
  was.desktops[1].savedAt = d.desktops[1].savedAt;
  // A field that was not there is there with nothing in it.
  const plain = (v: unknown) => JSON.parse(JSON.stringify(v));
  assertEquals(plain(d), plain(was));
  // The layout switched before the undo.
  const e = make();
  const back = applyCharts(e, 'A', ALL, true, 1).undo;
  const [first, second] = e.desktops;
  Object.assign(first, { root: {}, panels: e.panels, theme: e.theme });
  Object.assign(e, { panels: second.panels, theme: second.theme });
  delete second.panels;
  delete second.theme;
  back(e);
  assertEquals([first.theme, e.theme], [make().theme, make().desktops[1].theme]);
  assertEquals([first.panels.B.studies, e.panels.C.studies], ['ema:20,macd:12:26:9', 'ema:20']);
});

Deno.test('apply to all charts: nothing ticked, nothing done; design alone keeps the indicators', () => {
  const d = make();
  applyCharts(d, 'A', { look: false, type: false, studies: 'no', trades: false }, true, 1);
  assertEquals(JSON.stringify(d.panels), JSON.stringify(make().panels));
  assertEquals(d.theme, make().theme);
  applyCharts(d, 'A', { look: false, type: false, studies: 'design', trades: false }, false);
  assertEquals(d.panels.B.studies, 'ema:20,macd:12:26:9');
  assertEquals(d.panels.B.studyStyles, { 'ema:20/line': '#ff0000,2,', 'macd:12:26:9/hist': '#123456,,', 'ribbon/fast': '9' });
  assertEquals(withDesign({ studies: 'ema:20,ema:50', studyStyles: { 'ema:50/line': 'x' } }, { studies: 'ema:20,ema:50', studyStyles: { 'ema:20/line': 'old' } }), { 'ema:50/line': 'x' }, 'each its own twin');
});

Deno.test('my trades on one chart: the others clear, one added later too; and back on all', () => {
  const d = make();
  d.panels = { A: chart('A', { chartTheme: { grid: '1' } }), B: chart('B') };
  assertEquals(tradesWhere(d, 'A'), 'all');
  tradesOn(d, 'A', 'this');
  assertEquals([tradesWhere(d, 'A'), tradesWhere(d, 'B')], ['this', null]);
  d.panels.N = chart('N');
  assertEquals([tradesWhere(d, 'A'), d.panels.A.chartTheme.grid], ['this', '1']);
  // Given to all charts with the trades left out, it stays so.
  applyCharts(d, 'A', ALL, false);
  assertEquals(tradesWhere(d, 'A'), 'this');
  tradesOn(d, 'B', 'all');
  assertEquals([tradesWhere(d, 'B'), d.panels.B.chartTheme, 'mine' in d.theme], ['all', undefined, false]);
});
