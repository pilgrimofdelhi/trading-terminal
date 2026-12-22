/// <reference lib="deno.ns" />
/** Moving panels: onto a group, beside it, and among a strip's tabs. */
import { assertEquals } from 'jsr:@std/assert@1';
import { addPanel, defaultWorkspace, movePanel, newPanel, stock360For, panelTimeframe, tabsOf, validate, withDelivery, type ChartPanelState, type FlowPanelState, type LayoutNode, type WatchlistPanelState, type WorkspaceDoc } from './model.ts';

const types = (doc: WorkspaceDoc, n: LayoutNode): string => (n.kind === 'tabs' ? `[${n.panels.map((p) => doc.panels[p]!.type).join(',')}]` : `${n.dir}(${n.children.map((c) => types(doc, c)).join(' ')})`);
const idOf = (doc: WorkspaceDoc, type: string) => Object.values(doc.panels).find((p) => p.type === type)!.id;

Deno.test('a tab dropped among a strip\'s tabs takes that place, in its own group or another', () => {
  const doc = defaultWorkspace();
  const group = tabsOf(doc.root, idOf(doc, 'watchlist'))!;
  movePanel(doc, idOf(doc, 'alerts'), group.id, 'center', 0);
  assertEquals(group.panels.map((p) => doc.panels[p]!.type), ['alerts', 'watchlist', 'flow', 'signals']);
  movePanel(doc, idOf(doc, 'alerts'), group.id, 'center', 4);
  assertEquals(group.panels.map((p) => doc.panels[p]!.type), ['watchlist', 'flow', 'signals', 'alerts'], 'to the end');
  movePanel(doc, idOf(doc, 'values'), group.id, 'center', 1);
  assertEquals(group.panels.map((p) => doc.panels[p]!.type), ['watchlist', 'values', 'flow', 'signals', 'alerts'], 'from another group, between two');
  assertEquals(group.active, idOf(doc, 'values'));
});

Deno.test('two tabs of one group set side by side, either way round', () => {
  const doc = defaultWorkspace();
  const liq = () => tabsOf(doc.root, idOf(doc, 'liquidations'))!.id;
  movePanel(doc, idOf(doc, 'values'), liq(), 'center');
  movePanel(doc, idOf(doc, 'values'), liq(), 'left');
  assertEquals(types(doc, doc.root).endsWith('row([values] [liquidations])))'), true, types(doc, doc.root));
  movePanel(doc, idOf(doc, 'values'), liq(), 'right');
  assertEquals(types(doc, doc.root).endsWith('row([liquidations] [values])))'), true, types(doc, doc.root));
});

Deno.test('the height dragged on a footprint table comes back with the layout, if it is one the chart can draw', () => {
  const row = (saved: unknown) => {
    const doc = defaultWorkspace();
    const chart = Object.values(doc.panels).find((p) => p.type === 'chart')!;
    const back = validate(JSON.parse(JSON.stringify({ ...doc, panels: { ...doc.panels, [chart.id]: { ...chart, footprintStatsRow: saved } } })))!;
    return (back.panels[chart.id] as ChartPanelState).footprintStatsRow;
  };
  assertEquals(row(34), 34);
  assertEquals(row(undefined), undefined, 'a chart saved before there was one has none');
  assertEquals(row(500), undefined);
  assertEquals(row('tall'), undefined);
});

Deno.test('linked charts share a market and keep their own timeframes; a linked side panel goes by the group', () => {
  const d = defaultWorkspace();
  const chart = newPanel('chart', { link: 'green', market: 'binance-perp:BTCUSDT', timeframe: '5m' });
  const values = newPanel('values', { link: 'green', market: 'binance-perp:BTCUSDT', timeframe: '5m' });
  d.links.green.timeframe = '1h';
  assertEquals(panelTimeframe(d.links, chart), '5m');
  assertEquals(panelTimeframe(d.links, values), '1h');
  assertEquals(panelTimeframe(d.links, { ...chart, link: null }), '5m');
});

Deno.test('a layout stored before charts kept their own timeframes stays as it showed, then each is its own', () => {
  const d = defaultWorkspace();
  const linked = Object.values(d.panels).find((p) => p.type === 'chart' && p.link)!;
  linked.timeframe = '5m';
  d.links.green.timeframe = '30m';
  const { ownTimeframes: _, ...before } = d;
  assertEquals(validate(before)?.panels[linked.id]?.timeframe, '30m', 'it was showing its group\'s');
  assertEquals(validate(d)?.panels[linked.id]?.timeframe, '5m', 'once its own, the group does not touch it');
  assertEquals(validate(validate(before))?.panels[linked.id]?.timeframe, '30m');
});

Deno.test('a chart keeps how its studies draw, and nothing that cannot be a style', () => {
  const doc = defaultWorkspace();
  const chart = Object.values(doc.panels).find((p) => p.type === 'chart')! as ChartPanelState;
  chart.studyStyles = { 'bb:20:2.5/upper': '#ff0000,2,', 'ribbon/fast': '9' };
  (chart.studyStyles as Record<string, unknown>)['bad key'] = '1';
  const back = validate(JSON.parse(JSON.stringify(doc)))!;
  assertEquals((back.panels[chart.id] as ChartPanelState).studyStyles, { 'bb:20:2.5/upper': '#ff0000,2,', 'ribbon/fast': '9' });
  // From before a chart had any.
  delete (chart as Partial<ChartPanelState>).studyStyles;
  assertEquals((validate(JSON.parse(JSON.stringify(doc)))!.panels[chart.id] as ChartPanelState).studyStyles, {});
});

Deno.test("a chart keeps its own look and percentage scale, and nothing that cannot be a theme value; one saved before them has none", () => {
  const doc = defaultWorkspace();
  const chart = Object.values(doc.panels).find((p) => p.type === 'chart')! as ChartPanelState;
  const before = validate(JSON.parse(JSON.stringify(doc)))!.panels[chart.id] as ChartPanelState;
  assertEquals([before.chartTheme, before.pct, before.buySell], [undefined, undefined, undefined]);
  chart.pct = true;
  chart.buySell = true;
  chart.chartTheme = { background: '#ffffff', bull: '#089981', 'ui.legendBar': '0', tickGap: '36' };
  const look = chart.chartTheme as Record<string, unknown>;
  look['bad key'] = '#000000';
  look.grid = 1;
  look.text = 'x'.repeat(41);
  const back = validate(JSON.parse(JSON.stringify(doc)))!.panels[chart.id] as ChartPanelState;
  assertEquals(back.pct, true);
  assertEquals(back.chartTheme, { background: '#ffffff', bull: '#089981', 'ui.legendBar': '0', tickGap: '36' });
  assertEquals(back.buySell, true, 'the BUY and SELL buttons asked for stay after a reload');
  // Junk alone: no look at all.
  chart.chartTheme = 'white' as unknown as Record<string, string>;
  assertEquals((validate(JSON.parse(JSON.stringify(doc)))!.panels[chart.id] as ChartPanelState).chartTheme, undefined);
});

Deno.test('a chart keeps its heatmap settings, every exchange of Aggregate with them', async () => {
  const { HEAT_DEFAULTS, writeHeat } = await import('../lib/heatmap.ts');
  const exchanges = ['bybit', 'okx', 'bitget', 'kraken', 'gate', 'aster', 'htx', 'bitfinex', 'bitstamp', 'bingx'].flatMap((e) => [`${e}-perp`, `${e}-spot`]).join(',');
  const settings = writeHeat({ ...HEAT_DEFAULTS, exchanges: `${exchanges},coinbase-spot`, askColor: '#00ff88' });
  const doc = defaultWorkspace();
  const chart = Object.values(doc.panels).find((p) => p.type === 'chart')! as ChartPanelState;
  chart.heat = true;
  chart.heatSettings = settings;
  const back = validate(JSON.parse(JSON.stringify(doc)))!;
  const kept = back.panels[chart.id] as ChartPanelState;
  assertEquals([kept.heat, kept.heatSettings], [true, settings]);
});

Deno.test("a Flow panel's sort is kept, and only a column it has", () => {
  const doc = defaultWorkspace();
  const flow = Object.values(doc.panels).find((p) => p.type === 'flow')!;
  const sort = (saved: unknown) => {
    const back = validate(JSON.parse(JSON.stringify({ ...doc, panels: { ...doc.panels, [flow.id]: { ...flow, sort: saved } } })))!;
    return (back.panels[flow.id] as FlowPanelState | undefined)?.sort;
  };
  assertEquals(sort({ by: 'h4', dir: -1 }), { by: 'h4', dir: -1 });
  assertEquals(sort({ by: 'market', dir: 1 }), { by: 'market', dir: 1 });
  assertEquals(sort(undefined), undefined, 'none: the server\'s order');
  assertEquals(sort({ by: 'price', dir: 1 }), undefined);
  assertEquals(sort({ by: 'h1', dir: 2 }), undefined);
});

Deno.test('a chart that had the info box’s Delivery pane ticked gets the Delivery % indicator in its place, once', () => {
  const read = (saved: Record<string, unknown>) => {
    const doc = defaultWorkspace();
    const chart = Object.values(doc.panels).find((p) => p.type === 'chart')!;
    const back = validate(JSON.parse(JSON.stringify({ ...doc, panels: { ...doc.panels, [chart.id]: { ...chart, ...saved } } })))!;
    return back.panels[chart.id] as ChartPanelState & { deliveryPane?: unknown };
  };
  const ticked = read({ studies: 'ema:50', deliveryPane: true });
  assertEquals(ticked.studies, 'ema:50,fx-tradoor.delivery');
  assertEquals('deliveryPane' in ticked, false, 'the old field is dropped, so a layout saved again does not add it twice');
  assertEquals(read({ studies: ticked.studies }).studies, 'ema:50,fx-tradoor.delivery', 'read again: still once');
  assertEquals(read({ studies: 'fx-tradoor.delivery:30,ema:50', deliveryPane: true }).studies, 'fx-tradoor.delivery:30,ema:50', 'already there, with its own settings');
  assertEquals(read({ studies: '', deliveryPane: true }).studies, 'fx-tradoor.delivery');
  assertEquals(read({ studies: 'ema:50', deliveryPane: false }).studies, 'ema:50');
  assertEquals(withDelivery('rsi:14'), 'rsi:14,fx-tradoor.delivery');
});

Deno.test('a watchlist keeps its columns and rows per section; one saved before them shows all columns and 10 rows', () => {
  const doc = defaultWorkspace();
  const id = idOf(doc, 'watchlist');
  const stored = (d: WorkspaceDoc) => validate(JSON.parse(JSON.stringify(d)))!;
  const before = stored(doc).panels[id] as WatchlistPanelState;
  assertEquals([before.hide, before.rows, before.fade], [undefined, undefined, undefined], 'an older document: nothing hidden, the default rows');
  Object.assign(doc.panels[id]!, { hide: ['chg', 'vol', 'bogus'], rows: 5, fade: false });
  const after = stored(doc).panels[id] as WatchlistPanelState;
  assertEquals([after.hide, after.rows, after.fade], [['chg', 'vol'], 5, false]);
  Object.assign(doc.panels[id]!, { hide: 'chg', rows: 7 });
  const bad = stored(doc).panels[id] as WatchlistPanelState;
  assertEquals([bad.hide, bad.rows], [undefined, undefined], 'what cannot be read falls back to the default');
  Object.assign(doc.panels[id]!, { hide: [], rows: 0 });
  assertEquals((stored(doc).panels[id] as WatchlistPanelState).rows, 0, 'all rows');
});

Deno.test('a chart drawn as volume candles stays so, with its reference and exaggeration; one saved before them has plain candles', () => {
  const doc = defaultWorkspace();
  const chart = Object.values(doc.panels).find((p) => p.type === 'chart')! as ChartPanelState;
  assertEquals((validate(JSON.parse(JSON.stringify(doc)))!.panels[chart.id] as ChartPanelState).volCandles, undefined);
  chart.volCandles = true;
  chart.chartTheme = { volRef: '50', volExag: '150' };
  const kept = validate(JSON.parse(JSON.stringify(doc)))!.panels[chart.id] as ChartPanelState;
  assertEquals([kept.volCandles, kept.chartTheme], [true, { volRef: '50', volExag: '150' }]);
  // Junk, or a line as well: not volume candles.
  (chart as unknown as Record<string, unknown>).volCandles = 'yes';
  assertEquals((validate(JSON.parse(JSON.stringify(doc)))!.panels[chart.id] as ChartPanelState).volCandles, undefined);
  Object.assign(chart, { volCandles: true, line: true });
  assertEquals((validate(JSON.parse(JSON.stringify(doc)))!.panels[chart.id] as ChartPanelState).volCandles, undefined);
});

Deno.test('the 360 button finds the Stock 360 that follows its chart, else one on no link', () => {
  const doc = defaultWorkspace();
  const chart = idOf(doc, 'chart');
  const at = tabsOf(doc.root, chart)!.id;
  assertEquals(stock360For(doc, 'green', 'index:A_NS'), undefined, 'none yet');
  const blue = newPanel('stock360', { link: 'blue', market: 'index:B_NS' });
  addPanel(doc, blue, at, 'right');
  assertEquals(stock360For(doc, 'green', 'index:A_NS'), undefined, 'another colour is not this chart');
  const loose = newPanel('stock360', { link: null, market: 'index:C_NS' });
  addPanel(doc, loose, at, 'right');
  assertEquals(stock360For(doc, null, 'index:A_NS')?.id, loose.id, 'a chart on no link takes one on no link, to be turned');
  assertEquals(stock360For(doc, 'green', 'index:C_NS')?.id, loose.id, 'one on no link already on this stock');
  assertEquals(stock360For(doc, 'green', 'index:A_NS'), undefined, 'a linked chart leaves one on no link on another stock alone');
  const green = newPanel('stock360', { link: 'green', market: 'index:A_NS' });
  addPanel(doc, green, at, 'right');
  assertEquals(stock360For(doc, 'green', 'index:C_NS')?.id, green.id, 'its own colour first');
  // A panel kept in the store but not in the layout is not shown by bringing it forward.
  const ghost = newPanel('stock360', { link: 'red', market: 'index:A_NS' });
  doc.panels[ghost.id] = ghost;
  assertEquals(stock360For(doc, 'red', 'index:A_NS'), undefined);
});

Deno.test('a chart drawn as bars stays so, its HLC and volume ticks kept while another type is shown', () => {
  const doc = defaultWorkspace();
  const chart = Object.values(doc.panels).find((p) => p.type === 'chart')! as ChartPanelState;
  const back = () => validate(JSON.parse(JSON.stringify(doc)))!.panels[chart.id] as ChartPanelState;
  assertEquals([back().bars, back().barHlc, back().barVol], [undefined, undefined, undefined], 'none saved before them');
  Object.assign(chart, { bars: true, barHlc: true, barVol: true });
  assertEquals([back().bars, back().barHlc, back().barVol], [true, true, true]);
  chart.volCandles = true;
  assertEquals([back().bars, back().barHlc, back().barVol], [undefined, true, true], 'one type at a time');
});
