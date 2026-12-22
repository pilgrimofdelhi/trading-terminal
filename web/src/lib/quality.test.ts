/// <reference lib="deno.ns" />
/// <reference lib="dom" />
import { assert, assertEquals } from 'jsr:@std/assert@1';
import { barWidth, csvQuality, forgetQuality, hiddenNote, type MarketQuality, qualityOfMarket, qualityOfScreen, qualityReport, type ScreenQuality, sureOf, tipOf, toneOf, UNPROVEN, wholeTip } from './quality.ts';

const head = { day: Date.UTC(2026, 11, 18), lift: true, verdict: 'lift' as const, headline: 'It helps.', baseRate: 27, trainedAt: 1 };
const screen: ScreenQuality = { ...head, rows: { 'index:ABB_NS': { q: 41.5, line: 'Strong RS (92)', reasons: ['Strong RS (92)'], against: [], rank: 1 } } };

const answer = (status: number, body: unknown) => (async () => new Response(JSON.stringify(body), { status })) as unknown as typeof fetch;

Deno.test('a screen’s rows are read, and refusals read as none', async () => {
  forgetQuality();
  assertEquals((await qualityOfScreen('vcp', answer(200, screen)))?.rows['index:ABB_NS']?.q, 41.5);
  forgetQuality();
  assertEquals(await qualityOfScreen('vcp', answer(401, { error: 'sign in' })), null, 'signed out: no column');
  forgetQuality();
  assertEquals(await qualityOfScreen('vcp', answer(403, { error: 'only the owner' })), null);
  forgetQuality();
  assertEquals(await qualityOfScreen('vcp', answer(200, { nope: 1 })), null, 'an answer of another shape');
  forgetQuality();
  assertEquals(await qualityOfMarket('index:X_NS', answer(404, { error: 'not on a list' })), null);
  forgetQuality();
  const m = await qualityOfMarket('index:ABB_NS', answer(200, { ...head, best: screen.rows['index:ABB_NS'], screens: [] }));
  assertEquals(m?.best.q, 41.5);
  forgetQuality();
  assertEquals(await qualityReport(answer(200, { verdict: 'lift', lift: [] })).then((r) => r?.verdict), 'lift');
  // Read once, then kept for ten minutes.
  let asked = 0;
  const counting = (async () => {
    asked++;
    return new Response(JSON.stringify(screen), { status: 200 });
  }) as unknown as typeof fetch;
  forgetQuality();
  await qualityOfScreen('htf', counting);
  await qualityOfScreen('htf', counting);
  assertEquals(asked, 1);
});

Deno.test('plain words: tone, tooltip, bar, why it is hidden', () => {
  assertEquals(toneOf(40, 27), 'good');
  assertEquals(toneOf(29, 27), 'mid');
  assertEquals(toneOf(20, 27), 'weak');
  assertEquals(tipOf(72.4, 27), 'In the past, setups like this reached +2× a normal move before −1× about 72% of the time. The average setup did so 27% of the time.');
  assert(!tipOf(50, null).includes('average'));
  assertEquals(barWidth(40), 50);
  assertEquals(barWidth(0), 2);
  assertEquals(barWidth(95), 100);
  assertEquals(hiddenNote(head), null);
  assert(hiddenNote({ ...head, lift: false, verdict: 'no-lift' })!.includes('Not proven'));
  assert(hiddenNote({ ...head, lift: false, verdict: 'too-few' })!.includes('not enough history'));
  assert(hiddenNote({ ...head, lift: false, verdict: 'training' })!.includes('worked out'));
  assertEquals(hiddenNote(null), null, 'not the owner: nothing said');
});

Deno.test('the CSV gets Quality only when it is shown', () => {
  assertEquals(csvQuality(screen), { 'index:ABB_NS': 41.5 });
  assertEquals(csvQuality({ ...screen, lift: false, verdict: 'no-lift' }), { 'index:ABB_NS': 41.5 }, 'shown unproven: in the CSV too');
  assertEquals(csvQuality({ ...screen, lift: false, verdict: 'too-few' }), undefined);
  assertEquals(csvQuality(null), undefined);
});

Deno.test('the Quality ≥ X table colours a cell only from the server’s multiple-testing check', () => {
  // A cell above the screen's average but not past the Bonferroni z: plain, not green.
  assertEquals(sureOf({ sure: [1, 0, -1] }, 0), 1);
  assertEquals(sureOf({ sure: [1, 0, -1] }, 1), 0);
  assertEquals(sureOf({ sure: [1, 0, -1] }, 2), -1);
  assertEquals(sureOf({}, 0), 0, 'an older report: plain');
  assertEquals(sureOf({ sure: [7] }, 0), 0, 'anything else: plain');
});

Deno.test('quality: Stock 360 tells it all in one tooltip', () => {
  const row = { q: 41, reasons: [], against: ['Stretched'], line: 'Strong RS', rank: 1 };
  const g = { day: 0, lift: false, verdict: 'no-lift', headline: '', baseRate: 28, trainedAt: null, best: row, screens: Array.from({ length: 6 }, (_, i) => ({ ...row, screen: `s${i}` })) } as unknown as MarketQuality;
  const lines = wholeTip(g).split('\n');
  assertEquals([lines[0], lines[2], lines[3], lines[4]], [UNPROVEN, 'Why: Strong RS.', 'Held back by: Stretched.', 'On 6 screens: s0 41%, s1 41%, s2 41%, s3 41% and 2 more.']);
  assertEquals(wholeTip({ ...g, lift: true, best: { ...row, line: '', against: [] }, screens: g.screens.slice(0, 1) }).split('\n').length, 3);
});
