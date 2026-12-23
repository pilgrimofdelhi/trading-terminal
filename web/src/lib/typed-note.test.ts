/// <reference lib="deno.ns" />
import { assertEquals } from 'jsr:@std/assert@1';
import type { Drawing } from './api.ts';
import { begun, finished, typed } from './typed-note.ts';

const note = (label: string | null, style: Drawing['style'] = {}): Drawing => ({ id: 7, market: 'index:TCS_NS', timeframe: '1d', kind: 'text', points: [{ time: 1, price: 2 }], label, style, createdAt: 3 });

Deno.test('a new note is made with its words, no blanks around them, and none without', () => {
  const t = begun(note(null, { textSize: 14 }), 'candles', true);
  assertEquals([t.text, t.runs], ['', undefined]);
  assertEquals(finished(t.drawing, t), null);
  assertEquals(finished(t.drawing, { ...t, text: ' \n ' }), null);
  assertEquals(finished(t.drawing, { ...t, text: '\n Up\nfrom here \n' }), note('Up\nfrom here', { textSize: 14 }));
});

Deno.test('an old one keeps its words when emptied or left as they were, and takes what was typed', () => {
  const was = note('Up from here', { textColor: '#111111', textRuns: '0-2:#ff0000' });
  const t = begun(was, 'candles', false);
  assertEquals(t.runs, [{ from: 0, to: 2, color: '#ff0000' }]);
  assertEquals(finished(was, t), null);
  assertEquals(finished(was, { ...t, text: ' ' }), null);
  assertEquals(finished(was, { ...t, text: 'Go up', runs: [{ from: 3, to: 5, color: '#ff0000' }] })?.style, { textColor: '#111111', textRuns: '3-5:#ff0000' });
  // Moved on another chart meanwhile: only its words change.
  const moved = { ...was, points: [{ time: 5, price: 6 }] };
  assertEquals(finished(moved, { ...t, text: 'Up', runs: undefined }), { ...moved, label: 'Up', style: { textColor: '#111111' } });
});

Deno.test('a colour for the whole of it is the note’s own', () => {
  const was = note('Up from here', { textColor: '#111111', textRuns: '0-2:#ff0000' });
  const t = { ...begun(was, 'candles', false), runs: undefined, ink: '#00ff00' };
  assertEquals(typed(was, t).style, { textColor: '#00ff00' });
  assertEquals(finished(was, t)?.style, { textColor: '#00ff00' });
});
