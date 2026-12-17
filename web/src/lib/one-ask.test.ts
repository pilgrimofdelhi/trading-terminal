/// <reference lib="deno.ns" />
import { assertEquals } from 'jsr:@std/assert@1';
import { oneAsk } from './one-ask.ts';

const later = () => {
  let done!: () => void;
  const p = new Promise<void>((r) => (done = r));
  return { p, done };
};

Deno.test('a poll shares the question on its way', async () => {
  let n = 0;
  const gates: (() => void)[] = [];
  const ask = oneAsk(async () => {
    n++;
    const g = later();
    gates.push(g.done);
    await g.p;
  });
  const a = ask(false);
  const b = ask(false);
  assertEquals(n, 1);
  gates[0]!();
  await Promise.all([a, b]);
  assertEquals(n, 1);
});

Deno.test('after a change, a question asked before it is followed by a fresh one', async () => {
  // The answer of the first question is the book before the change; the second is after it.
  let n = 0;
  const seen: number[] = [];
  const gates: (() => void)[] = [];
  const ask = oneAsk(async () => {
    const mine = ++n;
    const g = later();
    gates.push(g.done);
    await g.p;
    seen.push(mine);
  });
  const poll = ask(false);
  const afterChange = ask();
  const alsoAfter = ask();
  assertEquals(afterChange, alsoAfter);
  gates[0]!();
  await poll;
  // The second question starts once the first is answered.
  await new Promise((r) => setTimeout(r, 0));
  assertEquals(n, 2);
  gates[1]!();
  await afterChange;
  assertEquals(seen, [1, 2]);
});

Deno.test('a failed question does not stop the next', async () => {
  let n = 0;
  const ask = oneAsk(async () => {
    n++;
    if (n === 1) throw new Error('offline');
  });
  await ask().catch(() => undefined);
  await ask();
  assertEquals(n, 2);
});
