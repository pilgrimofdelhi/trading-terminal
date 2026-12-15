/// <reference lib="deno.ns" />
import { assert, assertEquals } from 'jsr:@std/assert@1';
import { defaultWorkspace, indiaWorkspace, INDIA_WATCHLIST, newPanel, validate, type WatchlistPanelState, type WorkspaceDoc } from '../workspace/model.ts';
import { merge3 } from '../workspace/desktops.ts';
import { freshListName } from './watch-ops.ts';
import { mergeWatch } from './watch-merge.ts';
import { ensureWatch, readWatch, WATCH_MIGRATION, type WatchStore } from './watch-store.ts';

const stored = (doc: unknown): WorkspaceDoc => validate(JSON.parse(JSON.stringify(doc)))!;
const watchlists = (panels: Record<string, unknown>) => Object.values(panels as Record<string, WatchlistPanelState>).filter((p) => p.type === 'watchlist');

/**
 * A layout saved before lists were shared, as the owner's looks: two desktops,
 * the first with two watchlist panels (sections, folds, flags), the second with
 * one whose flags disagree on a symbol; the second desktop changed last.
 */
function oldDoc(): Record<string, unknown> {
  const main = {
    id: 'watchlist-a1',
    type: 'watchlist',
    link: 'green',
    market: 'index:RELIANCE_NS',
    timeframe: '1d',
    markets: ['#Indices', 'index:NIFTY_50_NSEI', 'index:SENSEX', '#Breakouts', 'index:RELIANCE_NS', 'index:M_M_NS', 'index:KAYNES_NS'],
    collapsed: ['Indices'],
    flags: { 'index:RELIANCE_NS': 'red', 'index:KAYNES_NS': 'green' },
    rows: 15,
    hide: ['spark'],
  };
  const second = { id: 'watchlist-b2', type: 'watchlist', link: null, market: 'index:RELIANCE_NS', timeframe: '1d', markets: ['binance-perp:BTCUSDT', 'index:M_M_NS'], collapsed: [], flags: { 'index:M_M_NS': 'blue' } };
  const third = { id: 'watchlist-c3', type: 'watchlist', link: null, market: 'index:RELIANCE_NS', timeframe: '1d', markets: ['index:RELIANCE_NS', 'index:SAILIFE_NS'], collapsed: [], flags: { 'index:RELIANCE_NS': 'purple', 'index:SAILIFE_NS': 'orange' } };
  const chart = { id: 'chart-x', type: 'chart', link: 'green', market: 'index:RELIANCE_NS', timeframe: '1d' };
  const root1 = { kind: 'split', id: 's1', dir: 'row', sizes: [0.7, 0.3], children: [{ kind: 'tabs', id: 't1', panels: ['chart-x'], active: 'chart-x' }, { kind: 'tabs', id: 't2', panels: ['watchlist-a1', 'watchlist-b2'], active: 'watchlist-a1' }] };
  const root2 = { kind: 'tabs', id: 't3', panels: ['watchlist-c3'], active: 'watchlist-c3' };
  const panels1 = { 'chart-x': chart, 'watchlist-a1': main, 'watchlist-b2': second };
  return {
    v: 1,
    name: 'Mine',
    savedAt: 300,
    root: root1,
    panels: panels1,
    links: {},
    theme: {},
    ownTimeframes: true,
    desktops: [
      { id: 'desk-1', name: '', savedAt: 100, root: root1, panels: panels1 },
      { id: 'desk-2', name: 'Swing', savedAt: 300, root: root2, panels: { 'watchlist-c3': third } },
    ],
    desktopsAt: 50,
    migrations: ['india-index-futures-1'],
  };
}

Deno.test('a layout from before shared lists: each panel becomes a list named after it, the flags merged', () => {
  const doc = stored(oldDoc());
  const w = doc.watch;
  assertEquals(w.lists.map((l) => l.name), ['Watchlist', 'Watchlist 2', 'Watchlist 3']);
  assertEquals(w.lists[0]!.items, ['#Indices', 'index:NIFTY_50_NSEI', 'index:SENSEX', '#Breakouts', 'index:RELIANCE_NS', 'index:M_M_NS', 'index:KAYNES_NS'], 'sections and order kept');
  assertEquals(w.lists[0]!.collapsed, ['Indices'], 'folds kept');
  assertEquals(w.lists[2]!.items, ['index:RELIANCE_NS', 'index:SAILIFE_NS']);
  const [a, b] = watchlists(doc.panels);
  assertEquals([a!.listId, b!.listId], [w.lists[0]!.id, w.lists[1]!.id], 'each panel shows its own');
  assertEquals(a!.rows, 15, 'the panel keeps its rows and columns');
  assertEquals(a!.hide, ['spark']);
  const c = watchlists(doc.desktops[1]!.panels!)[0]!;
  assertEquals(c.listId, w.lists[2]!.id, 'a panel on another desktop too');
  // RELIANCE: red on desktop 1, purple on desktop 2, changed last: purple.
  assertEquals(w.flags, { 'index:RELIANCE_NS': 'purple', 'index:SAILIFE_NS': 'orange', 'index:KAYNES_NS': 'green', 'index:M_M_NS': 'blue' });
  for (const p of [a!, b!, c]) assertEquals(p.flags, {}, 'the panel holds no flags of its own any more');
  assert(doc.migrations!.includes(WATCH_MIGRATION));
});

Deno.test('the move is made once: reading it back changes nothing, whatever is done after', () => {
  const once = stored(oldDoc());
  const twice = stored(once);
  assertEquals(twice.watch, once.watch);
  assertEquals(watchlists(twice.panels).map((p) => p.listId), watchlists(once.panels).map((p) => p.listId));
  // The reader deletes a list's symbol and renames it: the old markets the panel held do not come back.
  const edited = JSON.parse(JSON.stringify(once));
  edited.watch.lists[0].items = ['index:RELIANCE_NS'];
  edited.watch.lists[0].name = 'Core';
  const again = stored(edited);
  assertEquals(again.watch.lists[0]!.items, ['index:RELIANCE_NS']);
  assertEquals(again.watch.lists[0]!.name, 'Core');
  assertEquals(again.watch.lists.length, 3, 'no list made twice');
});

Deno.test('a copy that lost its lists (saved by an older page) makes them again from what the panels hold', () => {
  const once = JSON.parse(JSON.stringify(stored(oldDoc())));
  delete once.watch;
  const back = stored(once);
  assertEquals(back.watch.lists.length, 3, 'one per panel again, not all on the first');
  assertEquals(back.watch.lists[0]!.items.length, 7);
});

Deno.test('a panel added later shows the first list; one showing a deleted list does too', () => {
  const doc = stored(oldDoc());
  const fresh = newPanel('watchlist') as WatchlistPanelState;
  doc.panels[fresh.id] = fresh;
  ensureWatch(doc, false);
  assertEquals(fresh.listId, doc.watch.lists[0]!.id);
  assertEquals(doc.watch.lists.length, 3, 'no list made for it');
  const gone = watchlists(doc.panels)[1]!;
  gone.listId = 'wl-deleted';
  ensureWatch(doc, false);
  assertEquals(gone.listId, doc.watch.lists[0]!.id);
  // A flag colour's list is a list.
  gone.listId = 'flag:red';
  ensureWatch(doc, false);
  assertEquals(gone.listId, 'flag:red');
  assertEquals(stored(doc).panels[gone.id]!.type === 'watchlist' && (stored(doc).panels[gone.id] as WatchlistPanelState).listId, 'flag:red');
});

Deno.test('a first visit has one list, the India one; the classic layout its own', () => {
  const india = indiaWorkspace();
  assertEquals(india.watch.lists.length, 1);
  assertEquals(india.watch.lists[0]!.items, INDIA_WATCHLIST);
  assertEquals(watchlists(india.panels)[0]!.listId, india.watch.lists[0]!.id);
  const back = stored(india);
  assertEquals(back.watch, india.watch, 'read back as it was');
  assertEquals(defaultWorkspace().watch.lists.length, 1);
});

Deno.test('the store as saved is made safe', () => {
  const w = readWatch({
    lists: [
      { id: 'wl-a', name: '  Swing core  ', items: ['index:RELIANCE_NS', 'nonsense', 'index:RELIANCE_NS', '#Base', 42], collapsed: ['Base', 'Gone'] },
      { id: 'wl-a', name: 'duplicate id', items: [] },
      { id: 'bad id!', name: 'x', items: [] },
      { id: 'wl-b', name: '', items: Array.from({ length: 300 }, (_, i) => `binance-perp:C${i}USDT`) },
    ],
    flags: { 'index:RELIANCE_NS': 'red', 'index:INFY_NS': 'mauve', junk: 'red' },
    names: { red: 'PDH tomorrow', blue: '', green: 'x'.repeat(40), mauve: 'no' },
    notes: { 'index:RELIANCE_NS': 'Break of 1450 on volume', 'index:INFY_NS': 'y'.repeat(400) },
  });
  assertEquals(w.lists.map((l) => [l.id, l.name]), [['wl-a', 'Swing core'], ['wl-b', 'Watchlist']]);
  assertEquals(w.lists[0]!.items, ['index:RELIANCE_NS', '#Base']);
  assertEquals(w.lists[0]!.collapsed, ['Base']);
  assertEquals(w.lists[1]!.items.length, 200);
  assertEquals(w.flags, { 'index:RELIANCE_NS': 'red' });
  assertEquals(w.names, { red: 'PDH tomorrow' });
  assertEquals(w.notes, { 'index:RELIANCE_NS': 'Break of 1450 on volume' });
  assertEquals(readWatch('nope'), { lists: [], flags: {}, names: {}, notes: {} });
});

Deno.test('list names are made unique', () => {
  assertEquals(freshListName([]), 'Watchlist');
  assertEquals(freshListName([{ name: 'Watchlist' }, { name: 'watchlist 2' }]), 'Watchlist 3');
  assertEquals(freshListName([{ name: 'Swing' }], 'Swing'), 'Swing 2');
});

Deno.test('two PCs: a flag on one and a new list on the other both survive the merge', () => {
  const base: WatchStore = { lists: [{ id: 'wl-1', name: 'A', items: ['index:RELIANCE_NS'], collapsed: [] }], flags: { 'index:RELIANCE_NS': 'red' }, names: {}, notes: {} };
  const ours = structuredClone(base);
  ours.flags['index:INFY_NS'] = 'blue';
  delete ours.flags['index:RELIANCE_NS'];
  const theirs = structuredClone(base);
  theirs.lists.push({ id: 'wl-2', name: 'B', items: ['index:TCS_NS'], collapsed: [] });
  theirs.notes['index:TCS_NS'] = 'Earnings Friday';
  const m = mergeWatch(ours, theirs, base, false)!;
  assertEquals(m.lists.map((l) => l.id), ['wl-1', 'wl-2']);
  assertEquals(m.flags, { 'index:INFY_NS': 'blue' }, 'our unflag and our flag kept');
  assertEquals(m.notes, { 'index:TCS_NS': 'Earnings Friday' });
  // A list deleted on one side and untouched on the other is gone.
  const del = structuredClone(base);
  del.lists = [];
  assertEquals(mergeWatch(del, structuredClone(base), base, false)!.lists, []);
  // Both changed one list: the newer side's.
  const o2 = structuredClone(base);
  o2.lists[0]!.name = 'Ours';
  const t2 = structuredClone(base);
  t2.lists[0]!.name = 'Theirs';
  assertEquals(mergeWatch(o2, t2, base, true)!.lists[0]!.name, 'Ours');
  assertEquals(mergeWatch(o2, t2, undefined, false), t2, 'no base: the newer whole');
});

Deno.test('the workspace merge takes the store apart from the rest', () => {
  const base = stored(oldDoc());
  const a = structuredClone(base);
  a.watch.flags['index:TCS_NS'] = 'cyan';
  a.savedAt = 400;
  const b = structuredClone(base);
  b.watch.lists[1]!.items = [...b.watch.lists[1]!.items, 'index:INFY_NS'];
  b.savedAt = 500;
  const m = merge3(a, b, base, mergeWatch);
  assertEquals(m.watch.flags['index:TCS_NS'], 'cyan');
  assert(m.watch.lists[1]!.items.includes('index:INFY_NS'));
  assert(validate(JSON.parse(JSON.stringify(m))), 'a document that opens');
});
