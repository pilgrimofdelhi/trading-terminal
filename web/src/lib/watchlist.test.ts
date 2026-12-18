/// <reference lib="deno.ns" />
import { assertEquals } from 'jsr:@std/assert@1';
import { blockOf, DEFAULT_ROWS, freshName, insertMarket, move, readHidden, readRows, sectionEnd, sectionStops, visible, withoutSection } from './watchlist.ts';
import { gridOf, headsOf, marketsUnder, rowsInView, shownColumns } from './watchlist-view.ts';

const list = ['A', '#Main', 'B', 'C', '#Watch', 'D'];

Deno.test('a section moves with its markets', () => {
  assertEquals(blockOf(list, 1), [1, 4]);
  assertEquals(blockOf(list, 2), [2, 3]);
  assertEquals(move(list, 4, 1), ['A', '#Watch', 'D', '#Main', 'B', 'C']);
  assertEquals(move(list, 1, 6), ['A', '#Watch', 'D', '#Main', 'B', 'C']);
});

Deno.test('a market moves anywhere, a section only between sections', () => {
  assertEquals(move(list, 5, 2), ['A', '#Main', 'D', 'B', 'C', '#Watch']);
  assertEquals(move(list, 0, 6), ['#Main', 'B', 'C', '#Watch', 'D', 'A']);
  assertEquals(move(list, 4, 3), ['A', '#Main', 'B', 'C', '#Watch', 'D'], 'dropped inside Main, it lands after it');
  assertEquals(move(list, 2, 3), list, 'onto its own place: nothing moves');
});

Deno.test('a section can land at the top, before another section, or at the end', () => {
  assertEquals(sectionStops(list), [0, 1, 4, 6]);
  assertEquals(sectionStops(['A', 'B']), [0, 2], 'with no section of its own, the top and the end');
  assertEquals(sectionStops([]), [0]);
  assertEquals(move(list, 4, 0), ['#Watch', 'D', 'A', '#Main', 'B', 'C'], 'dropped at the top it takes the markets above');
});

Deno.test('names, inserts and what shows', () => {
  assertEquals(freshName(list), 'Section');
  assertEquals(freshName(['#Section', '#Section 2']), 'Section 3');
  assertEquals(insertMarket(list, 'E', sectionEnd(list, 1)), ['A', '#Main', 'B', 'C', 'E', '#Watch', 'D']);
  assertEquals(insertMarket(list, 'D', 1), ['A', 'D', '#Main', 'B', 'C', '#Watch']);
  assertEquals(visible(list, ['Main']), [0, 1, 4, 5]);
});

Deno.test('columns: switched off by the owner, then squeezed out by a narrow panel', () => {
  assertEquals(shownColumns([]), ['spark', 'last', 'chg', 'vol'], 'all of them by default');
  assertEquals(shownColumns(['chg', 'vol']), ['spark', 'last'], 'hidden columns leave no gap');
  assertEquals(gridOf(shownColumns(['chg', 'vol'])), 'minmax(0, 1fr) 46px 72px', 'the grid has only the columns shown');
  assertEquals(gridOf([]), 'minmax(0, 1fr)');
  assertEquals(shownColumns([], 330), ['last', 'chg', 'vol'], 'the 1M chart goes first');
  assertEquals(shownColumns([], 280), ['last', 'chg'], 'then Vol/RS');
  assertEquals(shownColumns([], 170), ['last'], 'then Chg%');
  assertEquals(shownColumns(['spark', 'vol'], 280), ['last', 'chg'], 'nothing more goes while there is room');
  assertEquals(shownColumns(['chg', 'vol'], 330), ['spark', 'last'], 'space saved keeps the 1M chart on a narrower panel');
});

Deno.test('hidden parts as stored: known names only, each once', () => {
  assertEquals(readHidden(['vol', 'chg', 'vol', 'nope', 3]), ['chg', 'vol']);
  assertEquals(readHidden(['kind', 'tags']), ['kind', 'tags']);
  assertEquals(readHidden('vol'), []);
  assertEquals(readHidden(undefined), []);
});

Deno.test('rows per section: 5, 10, 15, 20 or all; 10 unless chosen', () => {
  assertEquals(readRows(undefined), DEFAULT_ROWS);
  assertEquals(DEFAULT_ROWS, 10);
  assertEquals(readRows(5), 5);
  assertEquals(readRows(0), 0);
  assertEquals(readRows(7), 10, 'an unknown count is the default');
  assertEquals(readRows('20'), 10);
  assertEquals(rowsInView(30, 10), 10);
  assertEquals(rowsInView(4, 10), 4, 'a short section is only as tall as its rows');
  assertEquals(rowsInView(30, 0), 30, 'all');
});

Deno.test('the list in parts: markets above any section, then each section with its markets', () => {
  assertEquals(headsOf(list), ['', '#Main', '#Watch']);
  assertEquals(headsOf(['#Main', 'B']), ['#Main']);
  assertEquals(headsOf([]), []);
  assertEquals(marketsUnder(list, '', []), ['A']);
  assertEquals(marketsUnder(list, '#Main', []), ['B', 'C']);
  assertEquals(marketsUnder(list, '#Watch', []), ['D']);
  assertEquals(marketsUnder(list, '#Main', ['Main']), [], 'folded');
  assertEquals(marketsUnder(list, '#Gone', []), []);
  assertEquals(marketsUnder(['#Main', 'B'], '', []), []);
});

Deno.test('removing a section removes its symbols, not the others', () => {
  const list = ['A', '#Main', 'B', 'C', '#Watch', 'D'];
  assertEquals(withoutSection(list, 1), ['A', '#Watch', 'D']);
  assertEquals(withoutSection(list, 4), ['A', '#Main', 'B', 'C']);
  assertEquals(withoutSection(['#Empty', '#Next', 'X'], 0), ['#Next', 'X']);
});
