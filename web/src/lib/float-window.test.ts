/// <reference lib="deno.ns" />
import { assertEquals } from 'jsr:@std/assert@1';
import { inReach, inView, windowSize } from './float-window.ts';

const wide = { width: 1500, height: 900 };
const narrow = { width: 700, height: 500 };

Deno.test('a settings window is as tall wherever it stands, and fits the screen', () => {
  assertEquals(windowSize(440, wide), { width: 440, height: 640 });
  assertEquals(windowSize(440, narrow), { width: 440, height: 484 });
  assertEquals(windowSize(440, { width: 390, height: 800 }, true), { width: 374, height: 528 }, 'a phone: the chart in sight over it');
});

Deno.test('it opens whole on the screen, and its header stays in reach when dragged', () => {
  const size = windowSize(440, wide);
  assertEquals(inView({ left: 5000, top: 5000 }, size, wide), { left: 1052, top: 252 });
  assertEquals(inView({ left: -50, top: -50 }, size, wide), { left: 8, top: 8 });
  assertEquals(inReach({ left: 300, top: 700 }, size, wide), { left: 300, top: 700 }, 'free in both directions, past the foot');
  assertEquals(inReach({ left: 5000, top: 5000 }, size, wide), { left: 1420, top: 860 });
  assertEquals(inReach({ left: -5000, top: -5000 }, size, wide), { left: -360, top: 0 });
});
