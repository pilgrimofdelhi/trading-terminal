import { assertEquals } from 'jsr:@std/assert@1';
import { workspaceBand } from './workspace-band.ts';

Deno.test('workspace picture: the top bar and the status bar left out', () => {
  assertEquals(workspaceBand(1000, 28, 980), { top: 28, bottom: 980 });
});

Deno.test('workspace picture: without the bars, or with nonsense, the whole page', () => {
  assertEquals(workspaceBand(800), { top: 0, bottom: 800 });
  assertEquals(workspaceBand(800, 900), { top: 0, bottom: 800 });
  assertEquals(workspaceBand(800, 20, 900), { top: 0, bottom: 800 });
});
