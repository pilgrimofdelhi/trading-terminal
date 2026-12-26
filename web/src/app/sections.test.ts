/// <reference lib="deno.ns" />
/** The top bar's trading group: what is on it, its keys, and where each section opens. */
import { assert, assertEquals } from 'jsr:@std/assert@1';
import { addPanel, defaultWorkspace, indiaWorkspace, newPanel, PANEL_TITLE, PANEL_TYPES, removePanel, tabsOf, type WorkspaceDoc } from '../workspace/model.ts';
import { defaultDrawerWidth, drawerId, drawerWidth, keyText, MORE, routeOf, SECTIONS, sectionOfKey } from './sections.ts';

const key = (code: string, mods: Partial<Record<'altKey' | 'shiftKey' | 'ctrlKey' | 'metaKey', boolean>> = { altKey: true, shiftKey: true }) => ({ altKey: false, shiftKey: false, ctrlKey: false, metaKey: false, key: '', code, ...mods });

Deno.test('the bar holds the trader\'s sections in a day\'s order, and More the rest of the India ones', () => {
  assertEquals(SECTIONS.map((s) => s.label), ['NSE Paper', 'Account', 'Journal', 'Screener', 'Pulse']);
  assertEquals(SECTIONS.map((s) => s.type), ['tradeplan', 'account', 'journal', 'screener', 'pulse']);
  assertEquals([...MORE], ['breadth', 'regime', 'sectors', 'holdings', 'stock360', 'financials', 'seasonality', 'filings', 'edgelab', 'winnerstudy']);
  // Every one is a panel the add-panel menu offers too, and none is in both places.
  for (const t of [...SECTIONS.map((s) => s.type), ...MORE]) assert(PANEL_TYPES.includes(t), t);
  assertEquals(new Set([...SECTIONS.map((s) => s.type), ...MORE]).size, SECTIONS.length + MORE.length);
  for (const s of SECTIONS) assert(s.tip.startsWith(PANEL_TITLE[s.type]), `${s.type}: the tip names the panel it opens`);
});

Deno.test('the Journal button is the automatic Trade Journal: the chart-drawn journal has no button', () => {
  const journal = SECTIONS.filter((s) => s.label === 'Journal');
  assertEquals(journal.length, 1);
  assertEquals(journal[0]!.type, 'journal');
  assertEquals(PANEL_TITLE.journal, 'Trade Journal');
});

Deno.test('Alt+Shift and a letter opens its section; the letter alone, other modifiers or other letters do not', () => {
  assertEquals(sectionOfKey(key('KeyJ'))?.type, 'journal');
  assertEquals(sectionOfKey(key('KeyP'))?.type, 'tradeplan');
  assertEquals(sectionOfKey(key('KeyA'))?.type, 'account');
  assertEquals(sectionOfKey(key('KeyS'))?.type, 'screener');
  assertEquals(sectionOfKey(key('KeyM'))?.type, 'pulse');
  assertEquals(sectionOfKey(key('KeyJ', { altKey: true })), null, 'Alt+J is the ray tool');
  assertEquals(sectionOfKey(key('KeyJ', { shiftKey: true })), null, 'Shift+J is a letter for the symbol search');
  assertEquals(sectionOfKey(key('KeyJ', { altKey: true, shiftKey: true, ctrlKey: true })), null);
  assertEquals(sectionOfKey(key('KeyK')), null, 'Alt+Shift+K saves a picture of the chart');
  assertEquals(sectionOfKey({ ...key(''), key: 'j' })?.type, 'journal', 'an input source that reports only the letter');
  assertEquals(new Set(SECTIONS.map((s) => s.code)).size, SECTIONS.length, 'one key a section');
  assertEquals(keyText(SECTIONS[2]!), 'Alt+Shift+J');
});

Deno.test('a section already in the layout is shown where it is; one that is not opens in the drawer', () => {
  const doc = defaultWorkspace();
  assertEquals(routeOf('journal', doc.panels, doc.root), { kind: 'drawer' });
  const journal = newPanel('journal');
  const chart = Object.values(doc.panels).find((p) => p.type === 'chart')!;
  addPanel(doc, journal, tabsOf(doc.root, chart.id)!.id, 'center');
  assertEquals(routeOf('journal', doc.panels, doc.root), { kind: 'reveal', panelId: journal.id });
  removePanel(doc, journal.id);
  assertEquals(routeOf('journal', doc.panels, doc.root), { kind: 'drawer' });
});

Deno.test('of two, the one in a group\'s open tab is shown; a stored panel no group places does not count', () => {
  const doc: WorkspaceDoc = indiaWorkspace();
  const chart = Object.values(doc.panels).find((p) => p.type === 'chart')!;
  const group = tabsOf(doc.root, chart.id)!;
  const behind = newPanel('screener');
  const front = newPanel('screener');
  for (const p of Object.values(doc.panels).filter((p) => p.type === 'screener')) removePanel(doc, p.id);
  addPanel(doc, behind, group.id, 'center');
  addPanel(doc, front, group.id, 'right');
  group.active = chart.id;
  assertEquals(routeOf('screener', doc.panels, doc.root), { kind: 'reveal', panelId: front.id }, 'the one on screen');
  const stray = { ...newPanel('pulse'), id: 'stray' };
  for (const p of Object.values(doc.panels).filter((p) => p.type === 'pulse')) removePanel(doc, p.id);
  doc.panels[stray.id] = stray;
  assertEquals(routeOf('pulse', doc.panels, doc.root), { kind: 'drawer' });
});

Deno.test('the drawer keeps one panel a section, and a width that leaves the charts room', () => {
  assertEquals(drawerId('journal'), 'drawer-journal');
  assertEquals(drawerWidth(720, 1600), 720);
  assertEquals(drawerWidth(5000, 1600), 1360, 'never over the whole window');
  assertEquals(drawerWidth(100, 1600), 360);
  assertEquals(drawerWidth(Number.NaN, 1600), 720);
  assertEquals(drawerWidth(720, 500), 360, 'a narrow window: the least it can be');
  assertEquals(defaultDrawerWidth(1600), 720);
  assertEquals(defaultDrawerWidth(1280), 704, 'a narrower window: 55% of it');
  assertEquals(drawerWidth(Number.NaN, 1280), 704);
});
