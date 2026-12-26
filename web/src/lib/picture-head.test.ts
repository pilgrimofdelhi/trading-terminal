import { assertEquals } from 'jsr:@std/assert@1';
import { likest } from './picture-head.ts';

Deno.test('a picture’s head has the chart’s ground, not what is drawn in its corner', () => {
  const [white, ribbon] = [[255, 255, 255], [41, 98, 255]];
  assertEquals([likest(ribbon, white, white), likest(white, ribbon, white), likest(white, white, white)], [white, white, white]);
  // A ground that fades to its foot: the top's own colour still.
  assertEquals(likest([20, 20, 20], [20, 20, 20], [60, 60, 60]), [20, 20, 20]);
});
