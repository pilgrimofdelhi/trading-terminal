/// <reference lib="deno.ns" />
import { assertEquals } from 'jsr:@std/assert@1';
import { eodNote } from './eod-note.ts';

Deno.test('whose close the day is', () => {
  assertEquals(eodNote(null), 'NSE close');
  assertEquals(eodNote(undefined), 'NSE close');
  // 15:45 IST = 10:15 UTC.
  assertEquals(eodNote({ source: 'dhan', day: Date.UTC(2026, 11, 14), at: Date.UTC(2026, 11, 14, 10, 15) }), 'Dhan close 15:45 (provisional) · NSE file pending');
  assertEquals(eodNote({ source: 'dhan', day: 0, at: 0 }), 'Dhan close (provisional) · NSE file pending');
});
