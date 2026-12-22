/// <reference lib="deno.ns" />
import { assert, assertEquals } from 'jsr:@std/assert@1';
import { addList, closeThen, deleteList, duplicateList, groupsOf, nextSort, passes, rangeOf, renameList, shownOrder, slotPicks, slotPress, sortMarkets, stepFrom, watchKey, without } from './watch-ops.ts';
import { emptyWatch } from './watch-store.ts';

const A = 'index:AAA_NS';
const B = 'index:BBB_NS';
const C = 'index:CCC_NS';
const D = 'index:DDD_NS';
const E = 'index:EEE_NS';
const items = [A, '#Base', B, C, '#Breakout', D, E];
const flags = { [B]: 'red', [D]: 'red', [E]: 'blue' };
const chg: Record<string, number | null> = { [A]: 1, [B]: -2, [C]: null, [D]: 5, [E]: 0.5 };
const value = (m: string, col: string) => (col === 'sym' ? m : chg[m]);

Deno.test('a column head sorts largest first, then smallest, then the list’s own order; the symbol A to Z first', () => {
  assertEquals(nextSort(undefined, 'chg'), { col: 'chg', dir: -1 });
  assertEquals(nextSort({ col: 'chg', dir: -1 }, 'chg'), { col: 'chg', dir: 1 });
  assertEquals(nextSort({ col: 'chg', dir: 1 }, 'chg'), undefined);
  assertEquals(nextSort({ col: 'chg', dir: 1 }, 'last'), { col: 'last', dir: -1 }, 'another column starts afresh');
  assertEquals(nextSort(undefined, 'sym'), { col: 'sym', dir: 1 });
  assertEquals(nextSort({ col: 'sym', dir: 1 }, 'sym'), { col: 'sym', dir: -1 });
  assertEquals(nextSort({ col: 'sym', dir: -1 }, 'sym'), undefined);
});

Deno.test('sorting puts markets with no figure last, either way, and keeps ties in the list’s order', () => {
  const ms = [A, B, C, D, E];
  assertEquals(sortMarkets(ms, { col: 'chg', dir: -1 }, value), [D, A, E, B, C]);
  assertEquals(sortMarkets(ms, { col: 'chg', dir: 1 }, value), [B, E, A, D, C]);
  assertEquals(sortMarkets(ms, undefined, value), ms);
  assertEquals(sortMarkets([E, C, A], { col: 'sym', dir: 1 }, value), [A, C, E]);
  assertEquals(sortMarkets([A, B], { col: 'chg', dir: -1 }, () => 3), [A, B], 'a tie stays put');
});

Deno.test('the flag filter: colours picked, and the unflagged', () => {
  assert(passes(A, flags, undefined));
  assert(passes(B, flags, ['red']));
  assert(!passes(E, flags, ['red']));
  assert(passes(A, flags, ['none']));
  assert(!passes(B, flags, ['none']));
  assert(passes(E, flags, ['blue', 'none']));
});

Deno.test('sections view: each section sorted and filtered on its own, a folded one empty, its header kept', () => {
  const g = groupsOf('sections', items, flags, { sort: { col: 'chg', dir: -1 }, value });
  assertEquals(g.map((x) => [x.key, x.markets]), [['', [A]], ['#Base', [B, C]], ['#Breakout', [D, E]]]);
  const f = groupsOf('sections', items, flags, { filter: ['red'], collapsed: ['Breakout'] });
  assertEquals(f.map((x) => [x.key, x.markets, x.total]), [['', [], 1], ['#Base', [B], 2], ['#Breakout', [], 2]]);
  assertEquals(groupsOf('sections', ['#Empty'], {}).map((x) => x.key), ['#Empty'], 'an empty section still shows');
});

Deno.test('by flag: a group per colour in use, in the colours’ order, then the unflagged; flat: one group', () => {
  const g = groupsOf('flag', items, flags);
  assertEquals(g.map((x) => [x.key, x.markets]), [['flag:red', [B, D]], ['flag:blue', [E]], ['flag:none', [A, C]]]);
  assertEquals(groupsOf('flag', items, flags, { filter: ['blue'] }).map((x) => x.key), ['flag:blue']);
  const flat = groupsOf('flat', items, flags, { sort: { col: 'chg', dir: 1 }, value });
  assertEquals(shownOrder(flat), [B, E, A, D, C]);
  assertEquals(groupsOf('flat', [], {}), []);
});

Deno.test('Shift picks a range as shown; the arrows stop at the ends', () => {
  const order = [D, A, E, B];
  assertEquals(rangeOf(order, A, B), [A, E, B]);
  assertEquals(rangeOf(order, B, A), [A, E, B]);
  assertEquals(rangeOf(order, null, E), [E]);
  assertEquals(rangeOf(order, C, E), [E], 'an anchor not shown: the row alone');
  assertEquals(stepFrom(order, A, 1), E);
  assertEquals(stepFrom(order, B, 1), B);
  assertEquals(stepFrom(order, D, -1), D);
  assertEquals(stepFrom(order, null, 1), D);
  assertEquals(stepFrom(order, C, -1), B);
  assertEquals(stepFrom([], A, 1), null);
});

const key = (k: string, more: Partial<{ code: string; altKey: boolean; ctrlKey: boolean; metaKey: boolean; shiftKey: boolean }> = {}) => watchKey({ key: k, altKey: false, ctrlKey: false, metaKey: false, shiftKey: false, ...more });

Deno.test('the watchlist’s keys', () => {
  assertEquals(key('Enter', { altKey: true }), { kind: 'last-flag' });
  assertEquals(key('1', { code: 'Digit1' }), { kind: 'flag', color: 'red' });
  assertEquals(key('7', { code: 'Digit7' }), { kind: 'flag', color: 'pink' });
  assertEquals(key('0', { code: 'Digit0' }), { kind: 'flag', color: null });
  assertEquals(key('3', { code: 'Numpad3' }), { kind: 'flag', color: 'green' });
  assertEquals(key('8', { code: 'Digit8' }), null, 'eight colours there are not');
  assertEquals(key('Delete'), { kind: 'remove' });
  assertEquals(key('Backspace'), { kind: 'remove' });
  assertEquals(key('n'), { kind: 'note' });
  assertEquals(key('Insert'), { kind: 'add' });
  assertEquals(key('a'), { kind: 'add' });
  assertEquals(key('ArrowDown', { shiftKey: true }), { kind: 'step', step: 1, extend: true });
  assertEquals(key('ArrowUp'), { kind: 'step', step: -1, extend: false });
  assertEquals(key('Enter'), { kind: 'open' });
  assertEquals(key('a', { ctrlKey: true }), { kind: 'all' });
  assertEquals(key('Escape'), { kind: 'clear' });
  // Left to the page: other letters (a symbol search), Alt with a letter (drawing tools), Ctrl+C.
  assertEquals(key('r'), null);
  assertEquals(key('t', { altKey: true }), null);
  assertEquals(key('c', { ctrlKey: true }), null);
  assertEquals(key('1', { code: 'Digit1', altKey: true }), null, 'Alt+1 is desktop 1');
  assertEquals(key('!', { code: 'Digit1', shiftKey: true }), null);
});

const press = (more: Partial<{ button: number; altKey: boolean; ctrlKey: boolean; metaKey: boolean; shiftKey: boolean }> = {}) => ({ button: 0, altKey: false, ctrlKey: false, metaKey: false, shiftKey: false, ...more });

Deno.test('a row’s flag slot: a click flags with the colour used last, or unflags', () => {
  assertEquals(slotPress(press(), undefined, 'green'), { kind: 'set', color: 'green' });
  assertEquals(slotPress(press(), 'green', 'green'), { kind: 'set', color: null }, 'flagged: unflags');
  assertEquals(slotPress(press(), 'blue', 'green'), { kind: 'set', color: null }, 'flagged another colour: unflags too');
  assertEquals(slotPress(press(), undefined, 'mauve'), { kind: 'set', color: 'red' }, 'a colour there is not: the first');
  assertEquals(slotPress(press({ button: 2 }), undefined, 'red'), { kind: 'pick' });
  assertEquals(slotPress(press({ altKey: true }), 'red', 'red'), { kind: 'pick' });
  // The row's own: Shift widens the selection, Ctrl or Cmd picks one more, the middle button is not a flag.
  assertEquals(slotPress(press({ shiftKey: true }), undefined, 'red'), { kind: 'row' });
  assertEquals(slotPress(press({ ctrlKey: true }), undefined, 'red'), { kind: 'row' });
  assertEquals(slotPress(press({ metaKey: true }), 'red', 'red'), { kind: 'row' });
  assertEquals(slotPress(press({ button: 1 }), undefined, 'red'), { kind: 'row' });
  const k = (key: string, more: Partial<{ altKey: boolean; shiftKey: boolean }> = {}) => slotPicks({ key, altKey: false, shiftKey: false, ...more });
  assert(k('ContextMenu'));
  assert(k('F10', { shiftKey: true }));
  assert(k('ArrowDown', { altKey: true }));
  assert(!k('F10'));
  assert(!k('ArrowDown'), 'a plain arrow steps the list');
  assert(!k('Enter'), 'Enter and Space press the slot: they flag');
  assertEquals(watchKey({ key: 'ArrowDown', altKey: true, ctrlKey: false, metaKey: false, shiftKey: false }), null, 'Alt+Down is left to the slot');
});

Deno.test('lists made, renamed, copied and deleted; the last one stays', () => {
  const w = emptyWatch();
  const a = addList(w, 'Swing core', [A, A, B], 'wl-a')!;
  const b = addList(w, 'swing core', [], 'wl-b')!;
  assertEquals(w.lists.map((l) => l.name), ['Swing core', 'swing core 2']);
  assertEquals(w.lists[0]!.items, [A, B]);
  assert(!renameList(w, b, 'SWING CORE'), 'a name another list has');
  assert(!renameList(w, b, '   '));
  assert(renameList(w, b, '  Intraday   today '));
  assertEquals(w.lists[1]!.name, 'Intraday today');
  const c = duplicateList(w, a, 'wl-c')!;
  assertEquals(w.lists.map((l) => l.id), [a, c, b], 'the copy after its list');
  assertEquals(w.lists[1]!.name, 'Swing core copy');
  assertEquals(deleteList(w, c), b, 'the next list shows in its place');
  assertEquals(deleteList(w, b), a);
  assertEquals(deleteList(w, a), null, 'the last list stays');
  assertEquals(without([A, '#S', B], [B]), [A, '#S']);
});

Deno.test('a menu item acts on the menu as it was, though closing it ends what it drew', () => {
  // The watchlist's menu: closed (its <Show> disposed, a read after it throwing "Stale read") before the action.
  let menu: { x: number; y: number } | null = { x: 40, y: 120 };
  let open = true;
  const read = () => {
    if (!open) throw new Error('Stale read from <Show>.');
    return menu;
  };
  const got: { x: number; y: number }[] = [];
  closeThen(read, () => ((open = false), (menu = null)), (at) => got.push(at))();
  assertEquals(got, [{ x: 40, y: 120 }]);
  assertEquals(menu, null);
  // Nothing open: nothing done.
  const none: unknown[] = [];
  closeThen(() => null, () => {}, (at) => none.push(at))();
  assertEquals(none, []);
});

Deno.test('Space walks the list down, with Shift up, as on TradingView', () => {
  assertEquals(key(' '), { kind: 'step', step: 1, extend: false });
  assertEquals(key(' ', { shiftKey: true }), { kind: 'step', step: -1, extend: false });
});
