import { assert, assertEquals } from 'jsr:@std/assert@1';
import { SHOT_MAX_PIXELS, SHOT_MAX_SIDE, SHOT_WIDE, shotScale, workspaceBand } from './workspace-band.ts';

Deno.test('workspace picture: the top bar and the status bar left out', () => {
  assertEquals(workspaceBand(1000, 28, 980), { top: 28, bottom: 980 });
});

Deno.test('workspace picture: without the bars, or with nonsense, the whole page', () => {
  assertEquals(workspaceBand(800), { top: 0, bottom: 800 });
  assertEquals(workspaceBand(800, 900), { top: 0, bottom: 800 });
  assertEquals(workspaceBand(800, 20, 900), { top: 0, bottom: 800 });
});

Deno.test('workspace picture: 4K across, between twice and four times the page', () => {
  // A 14-inch MacBook's window: 1512 across makes 3840.
  assertEquals(Math.round(1512 * shotScale(1512, 830)), SHOT_WIDE);
  // A wide window: never under twice.
  assertEquals(shotScale(2560, 1300), 2);
  // A narrow one: never over four.
  assertEquals(shotScale(600, 700), 4);
});

Deno.test('workspace picture: the pixel and side limits win over twice', () => {
  const s = shotScale(5120, 2700);
  assert(s < 2 && s >= 1);
  assert(5120 * 2700 * s * s <= SHOT_MAX_PIXELS + 1);
  assert(shotScale(9000, 300) * 9000 <= SHOT_MAX_SIDE + 1e-6);
  // Never smaller than the page itself.
  assertEquals(shotScale(20000, 20000), 1);
  // No size yet: twice.
  assertEquals(shotScale(0, 0), 2);
});
