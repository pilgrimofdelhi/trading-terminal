/// <reference lib="deno.ns" />
import { assertEquals } from 'jsr:@std/assert@1';
import { eodNote, type Live, marketNote, whyNotLive } from './eod-note.ts';

Deno.test('whose close the day is', () => {
  assertEquals(eodNote(null), 'NSE close');
  assertEquals(eodNote(undefined), 'NSE close');
  // 15:45 IST = 10:15 UTC.
  assertEquals(eodNote({ source: 'dhan', day: Date.UTC(2026, 11, 14), at: Date.UTC(2026, 11, 14, 10, 15) }), 'Dhan close 15:45 (provisional) · NSE file pending');
  assertEquals(eodNote({ source: 'dhan', day: 0, at: 0 }), 'Dhan close (provisional) · NSE file pending');
});

const LIVE: Live = { source: 'dhan', day: Date.UTC(2026, 11, 15), at: Date.UTC(2026, 11, 15, 6, 12), open: true, stocks: 2_105, early: [] };

Deno.test('live: the time of the prices, a dot, muted once more than three minutes old', () => {
  const at = (ms: number) => marketNote({ live: LIVE, provisional: null, now: LIVE.at + ms });
  assertEquals([at(60_000).text, at(60_000).dot], ['Live 11:42', 'on']);
  assertEquals([at(181_000).text, at(181_000).dot], ['Live 11:42', 'old']);
  assertEquals(marketNote({ live: { ...LIVE, at: Date.UTC(2026, 11, 15, 10), open: false }, provisional: null, now: LIVE.at }).text, 'Dhan 15:30 · close pending');
});

Deno.test('after the close with only the session’s reading: not called the last prices of the day', () => {
  const tip = (whole: boolean) => marketNote({ live: { ...LIVE, open: false, whole }, provisional: null, now: LIVE.at }).tip;
  assertEquals([tip(true).includes('last prices of the day'), tip(false).includes('before the close')], [true, true]);
});

Deno.test('no live figures: whose close it is, and why in the tip', () => {
  const n = marketNote({ live: null, provisional: null, now: 0, status: { state: 'token-refused', at: null, next: null, message: null } });
  assertEquals([n.text, n.dot], ['NSE close · not live: Dhan token expired', null]);
  const text = (state: 'starting' | 'failed' | 'closed' | 'off') => marketNote({ live: null, provisional: null, now: 0, status: { state, at: null, next: null, message: null } }).text;
  assertEquals([text('starting'), text('failed'), text('closed'), text('off')], ['NSE close · live figures loading…', 'NSE close · not live yet', 'NSE close', 'NSE close']);
  assertEquals(/Renew it in Settings/.test(n.tip), true);
  assertEquals(whyNotLive({ state: 'live', at: 1, next: null, message: null }), null);
  assertEquals(marketNote({ live: null, provisional: null, now: 0 }).tip, "Built from NSE's end-of-day file (Bhavcopy).", 'signed out: as it always was');
});
