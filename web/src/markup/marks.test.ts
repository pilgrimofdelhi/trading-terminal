import { assert, assertEquals } from 'jsr:@std/assert@1';
import { pieces } from '../lib/text-runs.ts';
import { headOf, type Pt, smooth, thin } from './freehand.ts';
import { boundsOf, edit, fit, fresh, handlesOf, headPath, inkOn, keep, keptFor, keyOf, linesOf, type Mark, type Measure, moved, nothing, pick, readKept, redo, resized, rowAt, rowsOf, settled, snap45, spin, square, steadied, strokePath, touches, turnTo, undo } from './marks.ts';

/** Ten pixels a letter at size 20. */
const measure: Measure = (line, size) => line.length * size * 0.5;
const mark = (kind: Mark['kind'], pts: Pt[], more: Partial<Mark> = {}): Mark => ({ id: 1, kind, pts, color: '#ff0000', width: 4, fill: 'none', dash: false, ...more });
const text = (words: string, more: Partial<Mark> = {}) => mark('text', [[100, 100]], { text: words, size: 20, wrap: 0, ...more });

const jitter = (() => {
  let seed = 7;
  return () => {
    seed = (Math.imul(seed, 1_103_515_245) + 12_345) >>> 0;
    return ((seed >>> 16) & 0x7fff) / 32_768 - 0.5;
  };
})();

Deno.test('markup freehand: thinning keeps the ends and the corner', () => {
  const pts: Pt[] = [];
  for (let i = 0; i <= 50; i += 1) pts.push([i, 0]);
  for (let i = 1; i <= 50; i += 1) pts.push([50, i]);
  assertEquals(thin(pts, 0.5), [[0, 0], [50, 0], [50, 50]]);
});

Deno.test('markup freehand: a zig-zag keeps its corners', () => {
  const at: Pt[] = [[0, 0], [25, 55], [50, 0], [75, 55], [100, 0]];
  const pts: Pt[] = [];
  for (let i = 1; i < at.length; i += 1) for (let k = 0; k < 15; k += 1) pts.push([at[i - 1]![0] + 25 * (k / 15), at[i - 1]![1] + (at[i]![1] - at[i - 1]![1]) * (k / 15)]);
  pts.push([100, 0]);
  const out = smooth(pts);
  for (const c of at) assert(Math.min(...out.map((p) => Math.hypot(p[0] - c[0], p[1] - c[1]))) < 0.01, `corner ${c}`);
});

Deno.test('markup freehand: a shaky curve is evened and keeps its ends', () => {
  const pts: Pt[] = [];
  for (let i = 0; i <= 31; i += 1) {
    const [a, r] = [(Math.PI * i) / 31, 40 + jitter() * 3];
    pts.push([100 + r * Math.cos(a), 100 + r * Math.sin(a)]);
  }
  const out = smooth(pts);
  assertEquals([out[0], out.at(-1)], [pts[0], pts.at(-1)]);
  for (let i = 2; i < out.length; i += 1) {
    const [a, b, c] = [out[i - 2]!, out[i - 1]!, out[i]!];
    const [ux, uy, vx, vy] = [b[0] - a[0], b[1] - a[1], c[0] - b[0], c[1] - b[1]];
    assert((ux * vx + uy * vy) / (Math.hypot(ux, uy) * Math.hypot(vx, vy)) > 0.9, 'a kink');
  }
});

Deno.test('markup freehand: a dot, two points, and an arrow head', () => {
  assertEquals(smooth([[1, 2]]), [[1, 2]]);
  assertEquals(smooth([]), []);
  assertEquals(strokePath(mark('pen', [[5, 5]])), 'M5 5l.01 0');
  const [a, tip, b] = headOf([0, 0], [100, 0], 4) as [Pt, Pt, Pt];
  assertEquals(tip, [100, 0]);
  assert(a[0] < 100 && a[0] === b[0] && Math.abs(a[1] + b[1]) < 1e-9 && a[1] !== b[1], 'two even wings');
  // Never longer than a short arrow.
  assert(Math.abs(headOf([0, 0], [6, 0], 12)[0]![0]) <= 6);
});

Deno.test('markup: Shift keeps a line to 45° and a box square', () => {
  const p = snap45([0, 0], [100, 8]);
  assert(Math.abs(p[1]) < 1e-9 && Math.abs(p[0] - 100) < 1e-9);
  const q = snap45([0, 0], [50, -60]);
  assert(Math.abs(q[0] + q[1]) < 1e-9);
  assertEquals(square([10, 10], [-30, 25]), [-30, 50]);
});

Deno.test('markup: what a press is on', () => {
  const box = mark('rect', [[0, 0], [100, 60]]);
  assert(touches(box, [100, 30], 5, measure) && touches(box, [-5, 30], 5, measure), 'its line');
  assert(!touches(box, [50, 30], 5, measure), 'not the middle of an outline');
  assert(touches({ ...box, fill: 'tint' }, [50, 30], 5, measure), 'the middle of a filled one');
  assert(!touches(box, [120, 30], 5, measure));
  const round = mark('ellipse', [[0, 0], [100, 60]]);
  assert(touches(round, [50, 0], 5, measure) && !touches(round, [2, 2], 3, measure) && !touches(round, [50, 30], 5, measure));
  const line = mark('line', [[0, 0], [100, 100]]);
  assert(touches(line, [52, 48], 5, measure) && !touches(line, [80, 20], 5, measure));
  assert(touches(mark('pen', [[10, 10]]), [13, 10], 5, measure), 'a dot');
  assert(touches(text('hello'), [140, 112], 0, measure) && !touches(text('hello'), [170, 112], 5, measure));
});

Deno.test('markup: the frontmost picked, a spotlight last, the inside of an outline when nothing else', () => {
  const big = mark('rect', [[0, 0], [200, 200]], { id: 1 });
  const small = mark('rect', [[50, 50], [150, 150]], { id: 2 });
  const over = mark('line', [[0, 100], [200, 100]], { id: 3 });
  const spot = mark('spot', [[0, 90], [200, 110]], { id: 4 });
  const all = [big, small, over, spot];
  assertEquals(pick(all, [100, 100], 5, measure)?.id, 3);
  assertEquals(pick(all, [100, 70], 5, measure)?.id, 2, 'inside both: the smaller');
  assertEquals(pick(all, [20, 20], 5, measure)?.id, 1);
  assertEquals(pick(all, [300, 20], 5, measure), null);
  assertEquals(pick([big, spot], [200, 100], 5, measure)?.id, 1, 'over the spotlight drawn later');
});

Deno.test('markup: moved and resized', () => {
  const box = mark('rect', [[10, 10], [110, 60]]);
  assertEquals(moved(box, 5, -5).pts, [[15, 5], [115, 55]]);
  assertEquals(boundsOf(resized(box, 'se', 50, 25, false, measure), measure), { x: 10, y: 10, w: 150, h: 75 });
  assertEquals(boundsOf(resized(box, 'nw', 20, 10, false, measure), measure), { x: 30, y: 20, w: 80, h: 40 });
  assertEquals(boundsOf(resized(box, 'e', 50, 99, false, measure), measure), { x: 10, y: 10, w: 150, h: 50 });
  // Its proportions kept, by the side pulled farther.
  assertEquals(boundsOf(resized(box, 'se', 100, 0, true, measure), measure), { x: 10, y: 10, w: 200, h: 100 });
  // Pulled past the other side it turns over.
  assertEquals(boundsOf(resized(box, 'e', -150, 0, false, measure), measure), { x: -40, y: 10, w: 50, h: 50 });
  // A level stroke has no height to size: nothing divides by it.
  const level = mark('pen', [[0, 5], [50, 5]]);
  assertEquals(resized(level, 'se', 50, 40, false, measure).pts, [[0, 5], [100, 5]]);
  assertEquals(resized(mark('arrow', [[0, 0], [50, 0]]), 'b', 0, 50, false, measure).pts, [[0, 0], [50, 50]]);
  assertEquals(handlesOf(mark('line', [[0, 0], [9, 9]]), measure).map((h) => h.at), ['a', 'b']);
  assertEquals(handlesOf(box, measure).length, 9);
});

Deno.test('markup: text broken where it was, wrapped between words, sized by its corners', () => {
  assertEquals(linesOf('one two three', 20, 80, measure), ['one two', 'three']);
  assertEquals(linesOf('a\n\nb', 20, 0, measure), ['a', '', 'b']);
  assertEquals(linesOf('abcdefghij', 20, 40, measure), ['abcd', 'efgh', 'ij']);
  assertEquals(boundsOf(text('hello\nyou'), measure), { x: 100, y: 100, w: 50, h: 52 });
  const wrapped = resized(text('one two three'), 'e', -50, 0, false, measure);
  assertEquals([wrapped.wrap, boundsOf(wrapped, measure).h], [80, 52]);
  const twice = resized(text('hello'), 'se', 50, 26, false, measure);
  assertEquals([twice.size, twice.pts[0]], [40, [100, 100]]);
  const up = boundsOf(resized(text('hello'), 'nw', -50, -26, false, measure), measure);
  assertEquals([up.x + up.w, up.y + up.h], [150, 126], 'the far corner stays');
});

Deno.test('markup: too small to be meant', () => {
  assert(nothing(mark('rect', [[5, 5], [7, 6]])) && nothing(text('  \n')) && !nothing(mark('pen', [[5, 5]])) && !nothing(mark('line', [[0, 0], [0, 9]])));
  assertEquals(settled(mark('pen', [[0, 0], [1, 0], [2, 0], [9, 0]])).pts, [[0, 0], [9, 0]]);
});

Deno.test('markup: undo and redo, on an area resized since', () => {
  const a = mark('rect', [[10, 10], [20, 20]]);
  let h = edit(fresh({ w: 100, h: 100, marks: [] }), [a]);
  h = edit(h, [moved(a, 10, 0)], 'nudge');
  h = edit(h, [moved(a, 11, 0)], 'nudge');
  assertEquals(h.past.length, 2, 'nudges join into one step');
  h = { ...h, now: fit(h.now, 200, 100) };
  h = undo(h);
  assertEquals([h.now.w, h.now.marks[0]!.pts], [200, [[20, 10], [40, 20]]]);
  h = undo(h);
  assertEquals(h.now.marks, []);
  assertEquals(undo(h), h);
  h = redo(redo(h));
  assertEquals(h.now.marks[0]!.pts, [[42, 10], [62, 20]]);
  assertEquals(redo(h), h);
  // Drawn after an undo: what was undone is gone.
  assertEquals(redo(edit(undo(h), [])).now.marks, []);
});

Deno.test('markup: kept by desktop, read back as they were, nonsense left out', () => {
  const now = 1_800_000_000_000;
  const marks = [mark('pen', [[1.234, 2], [3, 4.56]]), text('Results\nbeat', { id: 2, bg: true, wrap: 90 })];
  const kept = keep({}, 'd1', { w: 800, h: 600, marks }, now, ['d1']);
  const back = readKept(JSON.parse(JSON.stringify(kept)));
  assertEquals(back.d1!.marks[0]!.pts, [[1.2, 2], [3, 4.6]]);
  assertEquals(back.d1!.marks[1], { ...marks[1]! });
  assertEquals([back.d1!.w, back.d1!.at], [800, now]);
  // Cleared: nothing kept. A desktop gone a month: dropped; gone a day: waits.
  assertEquals(keep(kept, 'd1', { w: 800, h: 600, marks: [] }, now, ['d1']), {});
  assertEquals(Object.keys(keep(kept, 'd2', { w: 1, h: 1, marks }, now + 86_400_000, ['d2'])), ['d1', 'd2']);
  assertEquals(Object.keys(keep(kept, 'd2', { w: 1, h: 1, marks }, now + 40 * 86_400_000, ['d2'])), ['d2']);
  for (const bad of [null, 7, 'x', { d: null }, { d: { w: 0, h: 5, marks } }, { d: { w: 5, h: 5, marks: [{ kind: 'bomb', pts: [[1, 1]] }, { kind: 'rect', pts: [[1, 1]] }, { kind: 'pen', pts: [[1, null]] }, { kind: 'text', pts: [[1, 1]] }] } }]) assertEquals(readKept(bad), {});
  assertEquals(readKept({ d: { w: 5, h: 5, marks: [{ kind: 'rect', pts: [[1, 1], [2, 2]], color: 'url(x)', width: 1e9 }] } }).d!.marks[0], { id: 1, kind: 'rect', pts: [[1, 1], [2, 2]], color: '#ff4d5f', width: 80, fill: 'none', dash: false });
});

Deno.test('markup: a label’s words read on its colour', () => {
  assertEquals([inkOn('#ffc247'), inkOn('#2962ff'), inkOn('#ffffff'), inkOn('#080808')], ['#000000', '#ffffff', '#000000', '#ffffff']);
});

Deno.test('markup: each stock has its own marks; those of before go to the first one opened', () => {
  const sheet = { w: 800, h: 600, marks: [mark('pen', [[1, 2], [3, 4]])] };
  const [a, b] = [keyOf('d1', 'index:AAA_NS'), keyOf('d1', 'index:BBB_NS')];
  const kept = keep(keep({}, a, sheet, 1, ['d1']), b, sheet, 2, ['d1']);
  assertEquals(Object.keys(kept), [a, b]);
  assertEquals([keptFor(kept, a), keptFor(kept, keyOf('d1', 'index:CCC_NS')), keptFor(kept, 'd1')], [a, null, null]);
  // Of a desktop still there, however long ago; of one gone a month, dropped.
  assertEquals(Object.keys(keep(kept, 'd2', sheet, 400 * 86_400_000, ['d1', 'd2'])), [a, b, 'd2']);
  assertEquals(Object.keys(keep(kept, 'd2', sheet, 400 * 86_400_000, ['d2'])), ['d2']);
  // Kept by desktop alone, as before: the first stock's.
  const old = keep({}, 'd1', sheet, 1, ['d1']);
  assertEquals([keptFor(old, a), keptFor(old, 'd1'), keptFor(old, keyOf('d2', 'index:AAA_NS'))], ['d1', 'd1', null]);
});

const [RED, BLUE] = ['#ff0000', '#0000ff'];
const cut = (text: string, runs: Mark['runs'], from = 0) => pieces(text, runs, from).map((p) => `${p.text}${p.color === RED ? '/r' : p.color === BLUE ? '/b' : ''}`);

Deno.test('markup words: wrapped lines know where they begin, and the colours come back from the store', () => {
  const words = 'aaaa bbbb  cccccccccccc\ndd';
  const rows = rowsOf(words, 20, 60, measure);
  assertEquals(rows.map((r) => r.text), linesOf(words, 20, 60, measure));
  assert(rows.every((r) => words.startsWith(r.text, r.from)), JSON.stringify(rows));
  assertEquals(rows.flatMap((r) => cut(r.text, [{ from: 5, to: 13, color: RED }], r.from)), ['aaaa', 'bbbb/r', 'cc/r', 'cccc', 'cccccc', 'dd']);
  const kept = (runs: unknown) => readKept({ d: { w: 10, h: 10, at: 1, marks: [{ ...text('one two'), runs }] } }).d!.marks[0]!.runs;
  assertEquals(kept([{ from: 4, to: 99, color: RED }, { from: 0, to: 2, color: 'red' }, null, { from: 3, to: 1, color: RED }]), [{ from: 4, to: 7, color: RED }]);
  assertEquals([kept('x'), kept([])], [undefined, undefined]);
});

Deno.test('markup: a turned box is picked where it is seen, and sized along its own sides', () => {
  const near = (a: readonly number[], b: readonly number[]) => a.every((v, i) => Math.abs(v - b[i]!) < 1e-6);
  // 100 × 40 about (150, 120), on its end: 40 × 100.
  const box = mark('rect', [[100, 100], [200, 140]], { fill: 'solid', turn: 90 });
  assert(touches(box, [150, 165], 2, measure) && !touches(box, [190, 120], 2, measure));
  assertEquals(pick([{ ...box, fill: 'none' }], [150, 160], 2, measure)?.id, 1);
  const at = (m: Mark, h: string) => handlesOf(m, measure).find((x) => x.at === h)!.p;
  assert(near(at(box, 'nw'), [170, 70]) && near(at(box, 'turn'), [194, 120]), JSON.stringify(handlesOf(box, measure)));
  // Its east side, seen at the foot, pulled 20 down: 20 longer, the side across still.
  for (const turn of [90, 35, -140]) {
    const m = { ...box, pts: [[100, 100], [200, 160]] as Pt[], turn };
    const pull = spin([20, 0], [0, 0], turn);
    const now = resized(m, 'e', pull[0], pull[1], false, measure);
    const b = boundsOf(now, measure);
    assert(near([b.w, b.h], [120, 60]) && near(at(now, 'w'), at(m, 'w')) && near(at(now, 'e'), [at(m, 'e')[0] + pull[0], at(m, 'e')[1] + pull[1]]), `${turn}`);
  }
  // Words added to a turned text: its first letter stays.
  const words = text('abc', { turn: 30 });
  const longer = steadied(words, { ...words, text: 'abcdef' }, measure);
  assert(near(at(longer, 'nw'), at(words, 'nw')));
  assertEquals([turnTo(88), turnTo(86), turnTo(200), turnTo(-185), turnTo(52, 15), turnTo(361)], [90, 86, -160, 175, 45, 0]);
  // Kept with it; a line's is in its ends.
  const back = (m: Mark) => readKept({ d: { w: 10, h: 10, at: 1, marks: [m] } }).d!.marks[0]!.turn;
  assertEquals([back(box), back(mark('line', [[0, 0], [9, 9]], { turn: 40 })), back({ ...box, turn: NaN })], [90, undefined, undefined]);
  // By the top edge, the handle that turns it is under it.
  assert(at(mark('rect', [[100, 5], [200, 60]]), 'turn')[1] > 60);
});

Deno.test('markup: a stroke’s arrowhead stands at its end and points the way it goes', () => {
  const nums = (d: string) => [...d.matchAll(/-?[\d.]+/g)].map((v) => Number(v[0]));
  // Level to the right, the hand slipping back a pixel or two as it lets go.
  const pts: Pt[] = [...Array.from({ length: 21 }, (_, i): Pt => [i * 10, 50]), [199, 52]];
  const [ax, ay, tx, ty, bx, by] = nums(headPath(mark('pen', pts, { arrow: true }))) as [number, number, number, number, number, number];
  assertEquals([tx, ty], [199, 52]);
  assert(ax < 193 && bx < 193 && Math.sign(ay - ty) !== Math.sign(by - ty), JSON.stringify([ax, ay, bx, by]));
  assertEquals(headPath(mark('pen', [[5, 5]], { arrow: true })), '');
  const back = (m: Mark) => readKept({ d: { w: 10, h: 10, at: 1, marks: [m] } }).d!.marks[0]!;
  assertEquals([back(mark('pen', pts, { arrow: true })).arrow, back(mark('hl', pts, { arrow: true })).arrow, back(mark('pen', pts, { width: 1 })).width], [true, undefined, 1]);
});

Deno.test('a text’s lines stand left, in the middle or right; justified, only the wrapped ones are spread', () => {
  const letters: Measure = (line, size) => (line.length * size) / 2;
  const rows = rowsOf('aa bb cc dd\nee ff', 20, 90, letters);
  assertEquals(rows.map((r) => [r.text, !!r.on]), [['aa bb cc', true], ['dd', false], ['ee ff', false]]);
  const at = (align: 'left' | 'center' | 'right' | 'justify') => rows.map((r) => rowAt(r, align, 90, 20, letters)).map((r) => [r.x, r.anchor, r.space]);
  assertEquals(at('left'), [[0, 'start', 0], [0, 'start', 0], [0, 'start', 0]]);
  assertEquals(at('center')[0], [45, 'middle', 0]);
  assertEquals(at('right')[1], [90, 'end', 0]);
  // Ten over, at two spaces; the ends of paragraphs as they are.
  assertEquals(at('justify'), [[0, 'start', 5], [0, 'start', 0], [0, 'start', 0]]);
});

Deno.test('how a text is aligned is kept, and nonsense is left', () => {
  const of = (align: unknown) => readKept({ a: { w: 100, h: 100, at: 1, marks: [{ kind: 'text', pts: [[1, 2]], color: '#ff0000', width: 2, text: 'a', size: 20, align }] } }).a!.marks[0]!.align;
  assertEquals(['center', 'right', 'justify', 'left', 'odd', undefined].map(of), ['center', 'right', 'justify', undefined, undefined, undefined]);
});

Deno.test('a text is as wide as its own font makes it, and keeps it', () => {
  const by: Measure = (line, size, font) => line.length * size * (font === 'oswald' ? 0.25 : 0.5);
  const m: Mark = { id: 1, kind: 'text', pts: [[0, 0]], color: '#ff0000', width: 2, fill: 'none', dash: false, text: 'abcd', size: 20 };
  assertEquals([boundsOf(m, by).w, boundsOf({ ...m, font: 'oswald' }, by).w], [40, 20]);
  const of = (font: unknown) => readKept({ a: { w: 9, h: 9, at: 1, marks: [{ ...m, font }] } }).a!.marks[0]!.font;
  assertEquals(['oswald', 'montserrat', '', undefined].map(of), ['oswald', 'jost', undefined, undefined]);
});
