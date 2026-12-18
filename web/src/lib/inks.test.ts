import { assertEquals } from 'jsr:@std/assert';
import { contrastOf, deriveInks, drawnAs, INKS, inkLabel, inkOf, themeInks, themeReader } from './inks.ts';
import { THEMES } from './themes.ts';
import { studyTones } from './theme.ts';

const STONKY = ['#7fb2ff', '#c58fff', '#ffd166', '#4ecdc4', '#ff8fab', '#9ae66e'];
const CLASSIC = ['#2962ff', '#9c27b0', '#ff9800', '#00bcd4', '#e91e63', '#4caf50'];

Deno.test('the page works the indicator colours out as the chart does (crates/render theme.rs)', () => {
  assertEquals(deriveInks('#0f0f0f', '#a4c588', '#d97161', STONKY).join(' '), '#dae8cf #bbd4a6 #96bc76 #689046 #f1cbc5 #e59f94 #d76b5b #ad3b2a #7b7b7b #ffd166 #9ae66e #4ecdc4 #7fb2ff #dbdbdb #dbdbdb #ffb406 #da1ee7 #7b7b7b #7b7b7b');
  assertEquals(deriveInks('#4a4a4a', '#808080', '#010101', CLASSIC).join(' '), '#b8cbff #7a9eff #3369ff #0044ff #fbbcc1 #f7828c #f33f4e #c90d1c #9b9b9b #ff9800 #4caf50 #00bcd4 #7096ff #e9e9e9 #e9e9e9 #ffb406 #e55fee #9b9b9b #9b9b9b');
  assertEquals(deriveInks('#000000', '#ffffff', '#4f86f7', CLASSIC).join(' '), '#cde9ce #a3d7a5 #71c174 #419544 #bbd0fc #80a8f9 #3c79f6 #0949cd #737373 #ff9800 #4caf50 #00bcd4 #2962ff #d9d9d9 #d9d9d9 #ffb406 #da1ee7 #737373 #737373');
  assertEquals(deriveInks('#ffffff', '#089981', '#f23645', CLASSIC).join(' '), '#08917b #0ab89b #0cdfbc #6ef7e1 #900914 #c90d1c #f23645 #f88c95 #8c8c8c #d68000 #49a84d #00a1b5 #2962ff #262626 #262626 #be8400 #da1ee7 #8c8c8c #8c8c8c');
});

Deno.test('every theme’s indicator colours stand out from its chart', () => {
  const least: Record<string, number> = { bull2: 2.4, bear2: 2.4, bull3: 1.7, bear3: 1.7, bull4: 1.3, bear4: 1.3, neutral: 2.5, zone: 2.5, level: 2.5, fore: 7, line5: 7 };
  for (const t of THEMES) {
    const get = themeReader(t.colors);
    const inks = themeInks(get);
    const bg = get('background');
    INKS.forEach((ink, i) => {
      const c = contrastOf(inks[i]!, bg);
      if (c < (least[ink.name] ?? 3)) throw new Error(`${t.name}: ${ink.name} ${inks[i]} on ${bg} is ${c.toFixed(2)}:1`);
    });
    // The two ramps are told apart, step by step.
    for (let k = 0; k < 4; k += 1) if (inks[k] === inks[4 + k]) throw new Error(`${t.name}: up ${k + 1} is down ${k + 1}`);
    if (new Set(inks.slice(0, 4)).size < 3) throw new Error(`${t.name}: up ramp ${inks.slice(0, 4)}`);
  }
});

Deno.test('a script’s theme colour reads as the theme has it, with its opacity', () => {
  const get = themeReader({});
  assertEquals(inkOf(0x0001_0aff), { id: 10, alpha: 255 });
  assertEquals(inkOf(3), { id: 3, alpha: 255 });
  assertEquals(inkOf(0xff98_00ff), null);
  assertEquals(drawnAs(0xff98_00ff, get), '#ff9800ff');
  assertEquals(drawnAs(0x0001_0a4d, get), `${themeInks(get)[0]}4d`);
  assertEquals(drawnAs(1, get), `${studyTones(get)[0]}ff`);
  assertEquals(inkLabel(0x0001_0bff), 'Up 2');
  // A theme's own colour for one is taken over the worked-out one.
  assertEquals(themeInks(themeReader({ inkBull1: '#123456' }))[0], '#123456');
});
