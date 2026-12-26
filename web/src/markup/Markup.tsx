/**
 * Markup: a layer over the workspace (what the top bar's camera pictures) to
 * draw and write on, as macOS's Markup does on a saved picture, with a toolbar
 * that is never in one. The marks lie in `main`, so the picture has them, drawn
 * again at its own size; what is only for working on them is `data-noshot`.
 *
 * The marks are the screen's, not the chart's: they do not follow prices.
 * They are kept in this browser for each stock on each desktop (the stock of
 * the chart used last), hidden once Done and back when Markup is opened again on
 * it; an area of another size moves them along.
 *
 * Meanwhile the panels are inert (no pointer, no focus) and the page's keys
 * stop here; prices go on beneath.
 */
import { createEffect, createMemo, createSignal, For, type JSX, on, onCleanup, onMount, Show } from 'solid-js';
import { Portal } from 'solid-js/web';
import { isTypingTarget, MAC, markupDone, overlay, trainingOpen } from '../app/ui';
import { ColorField } from '../components/ColorField';
import { ColouredText, Swatches, themeInks, token } from '../components/ColouredText';
import { pointerDrag } from '../lib/drag';
import { tl, tlf } from '../lib/i18n';
import { Icon } from '../lib/icons';
import { symbolOf } from '../lib/markets';
import { readJson, readPref, writePref } from '../lib/prefs';
import { colorIn, painted, pieces, retyped } from '../lib/text-runs';
import { toast } from '../lib/toasts';
import { FIRST_FONT, WORD_FONTS, wordFont } from '../lib/word-fonts';
import { copyWorkspace, frameWorkspace, shootWorkspace } from '../lib/workspace-shot';
import { activeDesktop, doc, marketOf, targetChart } from '../workspace/store';
import type { Pt } from './freehand';
import {
  type Align, ALIGNS, boundsOf, centreOf, edit, fit, fresh, type Fill, type Handle, handlesOf, headPath, inFont, inkOn, isBox, isLine, isStroke, keep, keptFor, keyOf, type Kind, LABEL_PAD, LEADING, type Mark,
  moved, nothing, pick, readKept, redo, resized, type Row, rowAt, rowsOf, seenBox, settled, type Sheet, snap45, spin, square, steadied, strokePath, touches, turnTo, undo,
} from './marks';
import './markup.css';

type Tool = 'select' | Kind;

const ICONS = {
  round: 'M8 5h8a4 4 0 0 1 4 4v6a4 4 0 0 1-4 4H8a4 4 0 0 1-4-4V9a4 4 0 0 1 4-4z',
  spot: 'M3 3h18v18H3zM8 9h8v6H8zM3 3l5 6M21 3l-5 6M3 21l5-6M21 21l-5-6',
  front: 'M8 8h12v12H8zM4 14V4h10M12 16l2-3 2 3',
} as const;

const TOOLS: { kind: Tool; key: string; tip: string; icon: JSX.Element }[] = [
  { kind: 'select', key: 'V', tip: 'Select, move, resize and turn marks (V)', icon: <Icon name="pointer" size={16} /> },
  { kind: 'pen', key: 'P', tip: 'Pen: draw freehand (P)', icon: <Icon name="pencil" size={16} /> },
  { kind: 'hl', key: 'H', tip: 'Highlighter (H)', icon: <Icon name="highlighter" size={16} /> },
  { kind: 'line', key: 'L', tip: 'Line (L). Hold Shift to keep it horizontal, vertical or at 45°.', icon: <Icon name="trendline" size={16} /> },
  { kind: 'arrow', key: 'A', tip: 'Arrow (A). Hold Shift to keep it horizontal, vertical or at 45°.', icon: <Icon name="arrowline" size={16} /> },
  { kind: 'rect', key: 'R', tip: 'Rectangle (R). Hold Shift to draw a square.', icon: <Icon name="rect" size={16} /> },
  { kind: 'round', key: 'U', tip: 'Rounded rectangle (U). Hold Shift to draw a square.', icon: <Glyph d={ICONS.round} /> },
  { kind: 'ellipse', key: 'O', tip: 'Ellipse (O). Hold Shift to draw a circle.', icon: <Icon name="ellipse" size={16} /> },
  { kind: 'text', key: 'T', tip: 'Text (T). Click where you want it, then type.', icon: <Icon name="text" size={16} /> },
  { kind: 'spot', key: 'S', tip: 'Spotlight (S). Dims everything outside the box you draw.', icon: <Glyph d={ICONS.spot} /> },
];

function Glyph(props: { d: string }) {
  return (
    <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
      <path d={props.d} />
    </svg>
  );
}

const WIDTHS = [1, 2, 3, 5, 8, 12];
const HL_WIDTHS = [10, 16, 24, 36];
const SIZES: [string, number][] = [['XS', 12], ['S', 14], ['M', 20], ['L', 30], ['XL', 46]];
const FILLS: [Fill, string][] = [['none', 'Outline only'], ['tint', 'Tinted inside'], ['solid', 'Filled in: hides whatever is underneath']];

const ALIGN: Record<Align, [string, string]> = {
  left: ['Align left', 'M4 6h16M4 12h10M4 18h13'],
  center: ['Align to the middle', 'M4 6h16M7 12h10M5.5 18h13'],
  right: ['Align right', 'M4 6h16M10 12h10M7 18h13'],
  justify: ['Justify: spreads wrapped lines to both edges. Drag a side of the text inward to wrap it.', 'M4 6h16M4 12h16M4 18h16'],
};

/** What the next mark is drawn with, remembered by this browser. An empty colour is the theme's own. */
interface Style {
  ink: string;
  width: number;
  fill: Fill;
  dash: boolean;
  arrow: boolean;
  hl: string;
  hlWidth: number;
  size: number;
  bg: boolean;
  align: Align;
  face: string;
}
const PLAIN: Style = { ink: '', width: 3, fill: 'none', dash: false, arrow: false, hl: '', hlWidth: 16, size: 20, bg: false, align: 'left', face: FIRST_FONT };
function storedStyle(): Style {
  const v = readJson('markupStyle') as Partial<Style> | null;
  const out = { ...PLAIN };
  if (!v || typeof v !== 'object') return out;
  for (const k of Object.keys(PLAIN) as (keyof Style)[]) if (typeof v[k] === typeof PLAIN[k]) (out as Record<string, unknown>)[k] = v[k];
  for (const k of ['ink', 'hl'] as const) if (!/^#[0-9a-f]{6}$/i.test(out[k])) out[k] = '';
  if (!FILLS.some(([f]) => f === out.fill)) out.fill = 'none';
  if (!ALIGNS.includes(out.align)) out.align = 'left';
  if (!WORD_FONTS.some((f) => f.id === out.face)) out.face = FIRST_FONT;
  return out;
}

const stackOf = (font?: string): string => wordFont(font).stack || 'var(--font)';
const pen = document.createElement('canvas').getContext('2d')!;
const KEPT = 'markup';
/** A highlighter's own yellow, first: a light theme's amber is a brown, made to be read as text. */
const YELLOW = '#ffd60a';
const CURSORS: Record<Handle, string> = { a: 'move', b: 'move', nw: 'nwse-resize', se: 'nwse-resize', ne: 'nesw-resize', sw: 'nesw-resize', n: 'ns-resize', s: 'ns-resize', e: 'ew-resize', w: 'ew-resize', turn: 'grab' };
const ROUND: Handle[] = ['n', 'ne', 'e', 'se', 's', 'sw', 'w', 'nw'];
/** A handle's cursor, along the side it pulls as the mark is turned. */
const cursorOf = (at: Handle, turn = 0): string => CURSORS[ROUND.includes(at) ? ROUND[(ROUND.indexOf(at) + Math.round(turn / 45) + 8) % 8]! : at];

export default function Markup(props: { onClose(): void }) {
  let layer!: HTMLDivElement;
  let bar!: HTMLDivElement;
  let box: HTMLTextAreaElement | undefined;

  const [history, setHistory] = createSignal(fresh({ w: 1, h: 1, marks: [] }));
  const sheet = (): Sheet => history().now;
  const [tool, setToolSignal] = createSignal<Tool>('pen');
  const [selId, setSelId] = createSignal<number | null>(null);
  /** A mark being drawn, moved or resized: shown in its place, and written down when let go. */
  const [draft, setDraft] = createSignal<Mark | null>(null);
  /** The text being typed: a new one, or one already there. */
  const [typing, setTyping] = createSignal<{ mark: Mark; isNew: boolean } | null>(null);
  /** The letters selected in it; and whether the keys have gone to the toolbar or its colour picker meanwhile. */
  const [part, setPart] = createSignal({ from: 0, to: 0 });
  const [away, setAway] = createSignal(false);
  const [cursor, setCursor] = createSignal('');
  const [busy, setBusy] = createSignal(false);
  /** The list of fonts, open. */
  const [faces, setFaces] = createSignal(false);
  /** Marks found here from before: how many, and from when. */
  const [found, setFound] = createSignal('');

  const selected = () => sheet().marks.find((m) => m.id === selId()) ?? null;
  /** What the second row is about: the selected mark, or the next one drawn. */
  const about = (): Tool => (typing() ? 'text' : selected()?.kind ?? tool());
  const [style, setStyleSignal] = createSignal(storedStyle());
  const swatches = createMemo(() => (about() === 'hl' ? themeInks([YELLOW], false) : themeInks()));
  const ink = () => style().ink || token('--bear', '#ff4d5f');
  const hlInk = () => style().hl || YELLOW;

  // ---------------------------------------------------------------- letters

  /** The page's font as the marks are drawn in it, and how high its letters stand in a line. */
  const family = (font?: string) => (font ? wordFont(font).stack : getComputedStyle(layer).fontFamily);
  /** Fonts asked for; and how many have come: what is measured by one is measured again. */
  const asked = new Set<string>();
  const [come, setCome] = createSignal(1);
  const measure = (line: string, size: number, font?: string): number => {
    if (font) {
      come();
      if (!asked.has(font)) {
        asked.add(font);
        document.fonts.load(`600 20px ${family(font)}`, 'a₹').then(() => setCome((n) => n + 1), () => {});
      }
    }
    pen.font = `600 100px ${family(font)}`;
    return (pen.measureText(line).width * size) / 100;
  };
  const baseline = (size: number, font?: string): number => {
    pen.font = `600 100px ${family(font)}`;
    const m = pen.measureText('x');
    const [up, down] = [m.fontBoundingBoxAscent / 100 || 0.9, m.fontBoundingBoxDescent / 100 || 0.25];
    return size * ((LEADING - up - down) / 2 + up);
  };

  // ---------------------------------------------------------------- kept

  /** The stock marked: the one on the chart used last; none on a desktop without a chart. */
  const market = createMemo(() => {
    const chart = trainingOpen() ? null : targetChart();
    return chart ? marketOf(chart) : '';
  });
  const stock = () => (market() ? symbolOf(market()) : '');
  /** Which marks these are: the stock's on this desktop, or the training view's over it. */
  const place = createMemo(() => (trainingOpen() ? 'training' : keyOf(activeDesktop(), market())));
  let at = '';
  /** Marks of before they were kept by stock, taken over by this one: the key they leave. */
  let taken = '';
  let dirty = false;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const flush = () => {
    clearTimeout(timer);
    if (!dirty || !at) return;
    dirty = false;
    const others = readKept(readJson(KEPT));
    if (taken) delete others[taken];
    taken = '';
    const text = JSON.stringify(keep(others, at, sheet(), Date.now(), ['training', ...doc.desktops.map((d) => d.id)]));
    writePref(KEPT, text);
    if (readPref(KEPT) !== text) toast({ tone: 'warn', title: tl('Marks not kept'), body: tl('This browser has no room to keep them: save the picture before you leave.') });
  };
  const change = (marks: Mark[], tag?: string) => step(edit(history(), marks, tag));
  const step = (h: ReturnType<typeof history>) => {
    if (h === history()) return;
    setHistory(h);
    setFound('');
    dirty = true;
    clearTimeout(timer);
    timer = setTimeout(flush, 400);
  };

  const area = () => ({ w: layer.clientWidth, h: layer.clientHeight });
  const refit = () => {
    const { w, h } = area();
    // Not while a text is typed (a phone's keyboard shortens the page), nor for a page folded away.
    if (w < 40 || h < 40 || typing() || drag || begun) return;
    setHistory((v) => (v.now.w === w && v.now.h === h ? v : { ...v, now: fit(v.now, w, h) }));
  };

  const open = (key: string) => {
    at = key;
    const { w, h } = area();
    const all = readKept(readJson(KEPT));
    const from = keptFor(all, key);
    const kept = from === null ? undefined : all[from];
    setSelId(null);
    // Marks already here are more likely to be changed than drawn over.
    setToolSignal(kept ? 'select' : 'pen');
    setHistory(fresh(kept ? fit({ w: kept.w, h: kept.h, marks: kept.marks }, w, h) : { w, h, marks: [] }));
    const when = kept && new Date(kept.at).toLocaleString(undefined, { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' });
    setFound(!kept ? '' : kept.marks.length === 1 ? tlf('1 mark kept from {0}', when) : tlf('{0} marks kept from {1}', kept.marks.length, when));
    if (from === null || from === key) return;
    taken = from;
    dirty = true;
    flush();
  };

  // ---------------------------------------------------------------- marks

  const shown = createMemo(() => {
    const d = draft();
    const t = typing();
    const list = sheet().marks.filter((m) => m.id !== t?.mark.id).map((m) => (m.id === d?.id ? d : m));
    return d && !list.includes(d) ? [...list, d] : list;
  });
  const front = createMemo(() => shown().filter((m) => m.kind !== 'spot'));
  const spots = createMemo(() => shown().filter((m) => m.kind === 'spot'));
  /** The selected mark as it is this moment, mid-drag too. */
  const held = () => (draft()?.id === selId() ? draft() : typing() ? null : selected());

  const newId = () => Math.max(0, ...sheet().marks.map((m) => m.id)) + 1;
  const newMark = (kind: Kind, p: Pt): Mark => {
    const s = style();
    const m: Mark = { id: newId(), kind, pts: isStroke(kind) || kind === 'text' ? [p] : [p, p], color: kind === 'hl' ? hlInk() : ink(), width: kind === 'hl' ? s.hlWidth : s.width, fill: isBox(kind) && kind !== 'spot' ? s.fill : 'none', dash: kind !== 'hl' && kind !== 'spot' && kind !== 'text' && s.dash, ...(kind === 'pen' && s.arrow ? { arrow: true } : {}) };
    return kind === 'text' ? { ...m, text: '', size: s.size, wrap: 0, bg: s.bg, align: s.align, ...(s.face && { font: s.face }) } : m;
  };
  const replace = (m: Mark, tag?: string) => change(sheet().marks.map((o) => (o.id === m.id ? m : o)), tag);

  const setTool = (t: Tool) => {
    cancel();
    commit();
    setToolSignal(t);
    if (t !== 'select') setSelId(null);
  };

  const remove = () => {
    const id = selId();
    if (id === null) return;
    setSelId(null);
    change(sheet().marks.filter((m) => m.id !== id));
  };
  const duplicate = () => {
    const m = selected();
    if (!m) return;
    const copy = { ...moved(m, 14, 14), id: newId() };
    change([...sheet().marks, copy]);
    setSelId(copy.id);
  };
  const toFront = () => {
    const m = selected();
    if (m && sheet().marks.at(-1) !== m) change([...sheet().marks.filter((o) => o !== m), m]);
  };
  const clear = () => {
    cancel();
    if (sheet().marks.length === 0) return;
    setSelId(null);
    change([]);
  };
  const back = (go: typeof undo) => {
    if (cancel()) return;
    commit();
    step(go(history()));
    if (!selected()) setSelId(null);
  };

  // ---------------------------------------------------------------- typing

  const type = (mark: Mark, isNew: boolean) => {
    setSelId(null);
    setPart({ from: 0, to: 0 });
    setAway(false);
    setTyping({ mark, isNew });
    box?.focus({ preventScroll: true });
    box?.setSelectionRange(box.value.length, box.value.length);
  };
  /** A text past the right edge would be cut off the picture: wrapped there, or moved in where there is no room to. */
  const within = (m: Mark): Mark => {
    // A turned one is where it was put.
    if (m.turn) return m;
    const b = boundsOf(m, measure);
    const edge = 4 + (m.bg ? m.size! * LABEL_PAD : 0);
    const right = sheet().w - edge;
    if (b.x + b.w <= right) return m;
    const x = right - b.x >= Math.min(160, b.w) ? b.x : Math.max(edge, right - b.w);
    return { ...m, wrap: Math.min(b.w, right - x), pts: [[x, b.y]] };
  };
  /** The text being typed, written down as it stands: emptied, it goes. */
  const commit = () => {
    const t = typing();
    if (!t) return;
    const words = (t.mark.text ?? '').replace(/\s+$/, '');
    const m = within({ ...steadied(t.mark, { ...t.mark, text: words }, measure), runs: retyped(t.mark.runs, t.mark.text ?? '', words, words.length) });
    if (nothing(m)) {
      setTyping(null);
      if (!t.isNew) change(sheet().marks.filter((o) => o.id !== m.id));
      return refit();
    }
    setTyping(null);
    if (t.isNew) change([...sheet().marks, m]);
    else if (looks(sheet().marks.find((o) => o.id === m.id)) !== looks(m)) replace(m);
    setToolSignal('select');
    setSelId(m.id);
    refit();
  };
  const looks = (m?: Mark) => m && JSON.stringify([m.text, m.color, m.size, m.bg, m.align ?? 'left', m.font ?? '', m.runs]);
  /** The colour a text's words are in, where they have none of their own. */
  const wordInk = (m: Mark) => (m.bg ? inkOn(m.color) : m.color);
  /** The toolbar, or the colour picker opened from it: what is typed goes on through a visit to either. */
  const atTools = (el: EventTarget | null) => el instanceof Element && (bar.contains(el) || !!el.closest('.cpop'));
  let pressed: EventTarget | null = null;
  const press = (e: Event) => (pressed = e.target);

  // ---------------------------------------------------------------- the pointer

  type Drag = { id: number; type: string; from: Pt } & ({ do: 'draw' | 'move' | 'text' | 'copy'; mark: Mark; raw: Pt[] } | { do: 'size' | 'turn'; mark: Mark; at: Handle } | { do: 'none' });
  let drag: Drag | null = null;
  /** A line or a box begun with a click, as with the chart's own tools: its end follows the pointer until the next one. */
  let begun: Mark | null = null;
  let tapped = { id: -1, at: 0 };

  const spot = (e: MouseEvent): Pt => {
    const r = layer.getBoundingClientRect();
    return [e.clientX - r.left, e.clientY - r.top];
  };
  const slack = (type: string) => (type === 'mouse' ? 5 : type === 'pen' ? 8 : 14);
  /** What a press at `p` takes hold of: a handle of the selected mark, or a mark. A tool in hand takes only the mark just made. */
  const grip = (p: Pt, tol: number): { handle: Handle } | { mark: Mark } | null => {
    const t = tool();
    if (isStroke(t as Kind)) return null;
    const sel = selected();
    if (sel) {
      let best: { at: Handle; d: number } | null = null;
      for (const h of handlesOf(sel, measure, pad(sel))) {
        const d = Math.hypot(h.p[0] - p[0], h.p[1] - p[1]);
        if (d <= tol + 5 && (!best || d < best.d)) best = { at: h.at, d };
      }
      if (best) return { handle: best.at };
      if (t !== 'select' && t !== 'text' && touches({ ...sel, fill: 'none' }, p, tol, measure)) return { mark: sel };
    }
    if (t === 'select') {
      const m = pick(sheet().marks, p, tol, measure);
      return m && { mark: m };
    }
    if (t === 'text') {
      const m = sheet().marks.findLast((o) => o.kind === 'text' && touches(o, p, tol, measure));
      return m ? { mark: m } : null;
    }
    return null;
  };

  /** A line's or a box's other end at `p`; Shift keeps a line to 45°, a box square. */
  const reaching = (m: Mark, p: Pt, keep: boolean): Mark => {
    const from = m.pts[0]!;
    return { ...m, pts: [from, !keep ? p : isLine(m.kind) ? snap45(from, p) : square(from, p)] };
  };

  const down = (e: PointerEvent) => {
    // A press in the text being typed is its own.
    if (e.button !== 0 || e.target === box) return;
    // One pointer at a time; a Pencil put down takes over from the palm beside it.
    if (drag && !(drag.type === 'touch' && e.pointerType === 'pen')) return;
    setDraft(null);
    drag = null;
    if (typing()) return commit();
    layer.setPointerCapture(e.pointerId);
    const p = spot(e);
    const hold = { id: e.pointerId, type: e.pointerType, from: p };
    if (begun) {
      drag = { ...hold, do: 'draw', mark: begun, raw: [] };
      setDraft(reaching(begun, p, e.shiftKey));
      return;
    }
    const got = grip(p, slack(e.pointerType));
    const t = tool();
    // Cmd or Ctrl: a copy comes off the mark, whatever the tool; pressed and let go, the mark is picked.
    const under = (e.metaKey || (e.ctrlKey && !MAC)) && sheet().marks.findLast((o) => touches(o, p, slack(e.pointerType), measure));
    if (under) {
      setSelId(under.id);
      drag = { ...hold, do: 'copy', mark: under, raw: [] };
    } else if (got && 'handle' in got) drag = { ...hold, do: got.handle === 'turn' ? 'turn' : 'size', mark: selected()!, at: got.handle };
    else if (got) {
      if (t === 'text') drag = { ...hold, do: 'text', mark: got.mark, raw: [] };
      else {
        setSelId(got.mark.id);
        drag = { ...hold, do: 'move', mark: got.mark, raw: [] };
      }
    } else {
      setSelId(null);
      if (t === 'select') drag = { ...hold, do: 'none' };
      else {
        const mark = newMark(t, p);
        drag = { ...hold, do: t === 'text' ? 'text' : 'draw', mark, raw: [p] };
        if (isStroke(t)) setDraft(mark);
      }
    }
  };

  const move = (e: PointerEvent) => {
    const p = spot(e);
    if (!drag && begun) {
      setCursor('');
      return void setDraft(reaching(begun, p, e.shiftKey));
    }
    if (!drag) {
      if (e.pointerType === 'mouse' && !typing()) {
        const got = grip(p, slack('mouse'));
        setCursor(!got ? '' : 'handle' in got ? cursorOf(got.handle, selected()?.turn) : tool() === 'text' ? 'text' : 'move');
      }
      return;
    }
    if (e.pointerId !== drag.id) return;
    const [dx, dy] = [p[0] - drag.from[0], p[1] - drag.from[1]];
    if (drag.do === 'size') return void setDraft(resized(drag.mark, drag.at, dx, dy, e.shiftKey, measure));
    if (drag.do === 'turn') {
      if (!draft() && Math.hypot(dx, dy) < 3) return;
      setCursor('grabbing');
      const c = centreOf(drag.mark, measure);
      const by = Math.atan2(p[1] - c[1], p[0] - c[0]) - Math.atan2(drag.from[1] - c[1], drag.from[0] - c[0]);
      return void setDraft({ ...drag.mark, turn: turnTo((drag.mark.turn ?? 0) + (by * 180) / Math.PI, e.shiftKey ? 15 : 0) });
    }
    if (drag.do === 'move' || drag.do === 'copy') {
      // A press that wavers is a click.
      if (draft() || Math.hypot(dx, dy) >= (drag.type === 'mouse' ? 3 : 8)) {
        const [mx, my] = e.shiftKey ? (Math.abs(dx) > Math.abs(dy) ? [dx, 0] : [0, dy]) : [dx, dy];
        // A copy is a mark of its own from the first move: the one it came off stays drawn.
        const to = moved(drag.mark, mx, my);
        setDraft(drag.do === 'copy' ? { ...to, id: draft()?.id ?? newId() } : to);
      }
      return;
    }
    if (drag.do !== 'draw') return;
    const m = drag.mark;
    if (isStroke(m.kind)) {
      const each = e.getCoalescedEvents?.() ?? [];
      for (const c of each.length > 0 ? each : [e]) drag.raw.push(spot(c));
      setDraft({ ...m, pts: e.shiftKey ? [drag.from, snap45(drag.from, p)] : [...drag.raw] });
    } else setDraft(reaching(m, p, e.shiftKey));
  };

  const up = (e: PointerEvent) => {
    if (!drag || e.pointerId !== drag.id) return;
    const d = drag;
    const m = draft();
    drag = null;
    // Clicked and not dragged: that was its start, and the next click is its end.
    if (d.do === 'draw' && !isStroke(d.mark.kind) && nothing(m ?? d.mark)) {
      begun = d.mark;
      setDraft(m ?? d.mark);
      return;
    }
    begun = null;
    setDraft(null);
    if (d.do === 'text') return type(d.mark, d.raw.length > 0);
    if (d.do === 'draw' && m && !nothing(m)) {
      change([...sheet().marks, settled(m)]);
      if (!isStroke(m.kind)) setSelId(m.id);
    } else if (d.do === 'copy') {
      if (m) {
        change([...sheet().marks, m]);
        setSelId(m.id);
      }
    } else if ((d.do === 'move' || d.do === 'size' || d.do === 'turn') && m) replace(m);
    else if (d.do === 'turn') {
      // Pressed twice, it stands straight again.
      const again = tapped.id === d.mark.id && e.timeStamp - tapped.at < 450;
      tapped = { id: d.mark.id, at: e.timeStamp };
      if (again && d.mark.turn) replace({ ...d.mark, turn: 0 });
    }
    else if (d.do === 'move') {
      // Pressed twice, a text is typed in.
      const again = tapped.id === d.mark.id && e.timeStamp - tapped.at < 450;
      tapped = { id: d.mark.id, at: e.timeStamp };
      if (again && d.mark.kind === 'text') type(d.mark, false);
    }
    refit();
  };
  /** The drag, or a mark only begun, dropped, nothing changed; false when there was none. */
  const cancel = (): boolean => {
    if (!drag && !begun) return false;
    drag = null;
    begun = null;
    setDraft(null);
    return true;
  };

  /**
   * The wheel scrolls the list or table under the pointer, to bring what is to
   * be marked into view — never a chart, and nothing with a mark already on
   * it, which would be left pointing at another row.
   */
  let scroller: { el: Element | null; p: Pt; at: number } | null = null;
  const wheel = (e: WheelEvent) => {
    e.preventDefault();
    e.stopPropagation();
    if (drag || begun || typing() || e.ctrlKey) return;
    const p = spot(e);
    if (!scroller || e.timeStamp - scroller.at > 250 || Math.hypot(p[0] - scroller.p[0], p[1] - scroller.p[1]) > 8) scroller = { el: scrollable(e, p), p, at: 0 };
    scroller.at = e.timeStamp;
    const k = e.deltaMode === 1 ? 16 : 1;
    scroller.el?.scrollBy(e.deltaX * k, e.deltaY * k);
  };
  const scrollable = (e: WheelEvent, p: Pt): Element | null => {
    const main = layer.parentElement!;
    for (const el of shut) el.inert = false;
    const under = document.elementsFromPoint(e.clientX, e.clientY).find((el) => main.contains(el) && !layer.contains(el));
    for (const el of shut) el.inert = true;
    for (let el: Element | null | undefined = under; el && el !== main; el = el.parentElement) {
      const cs = getComputedStyle(el);
      const free = (o: string) => o === 'auto' || o === 'scroll';
      if (!(free(cs.overflowY) && el.scrollHeight > el.clientHeight + 1) && !(free(cs.overflowX) && el.scrollWidth > el.clientWidth + 1)) continue;
      const r = el.getBoundingClientRect();
      const [x, y] = [p[0] + r.left - e.clientX, p[1] + r.top - e.clientY];
      const marked = sheet().marks.some((m) => {
        const b = seenBox(m, measure);
        return b.x < x + r.width && b.x + b.w > x && b.y < y + r.height && b.y + b.h > y;
      });
      return marked ? null : el;
    }
    return null;
  };

  // ---------------------------------------------------------------- the keys

  const key = (e: KeyboardEvent) => {
    const to = e.target instanceof HTMLElement ? e.target : document.body;
    const ours = layer.contains(to) || bar.contains(to);
    // Another window's in front — a dialog, an order ticket, the messenger, a colour picker — or a field in one: its keys are its own.
    if (!ours && !layer.parentElement!.contains(to) && (overlay() || isTypingTarget(to) || to.closest('[role="dialog"], .dialog, .tk-pop, .cpop, .msgr, .menu'))) return;
    // A menu of the top bar, or a colour picker, takes the Esc that closes it.
    if (e.key === 'Escape' && document.querySelector(':is(.cpop, .topbar .menu, .bk-pop):not([data-leaving])')) return;
    // Nothing past here: a letter is not the symbol search, nor a trading key an order.
    e.stopPropagation();
    if (e.isComposing) return;
    const mod = e.metaKey || e.ctrlKey;
    const code = /^Key([A-Z])$/.exec(e.code)?.[1] ?? (/^[a-z]$/i.test(e.key) ? e.key.toUpperCase() : '');
    const take = (run: () => unknown) => {
      e.preventDefault();
      run();
    };
    if (e.altKey && e.shiftKey && !mod && code === 'D') return take(done);
    if (mod && !e.altKey && code === 'S') return take(() => void picture(false));
    if (typing()) {
      if (e.key === 'Escape' || (mod && e.key === 'Enter')) take(commit);
      return;
    }
    if (e.key === 'Escape') {
      return take(() => {
        if (cancel()) return;
        if (selId() !== null) setSelId(null);
        else if (tool() !== 'select') setTool('select');
        else done();
      });
    }
    if (mod && !e.altKey && code === 'Z') return take(() => !drag && back(e.shiftKey ? redo : undo));
    if (mod && !e.altKey && code === 'Y') return take(() => !drag && back(redo));
    if (mod && !e.altKey && code === 'D') return take(duplicate);
    if (mod || e.altKey) return;
    if (e.key === 'Delete' || e.key === 'Backspace') return take(remove);
    const m = selected();
    if (m && !drag && e.key.startsWith('Arrow')) {
      const by = e.shiftKey ? 10 : 1;
      const [dx, dy] = { ArrowLeft: [-by, 0], ArrowRight: [by, 0], ArrowUp: [0, -by], ArrowDown: [0, by] }[e.key] ?? [0, 0];
      return take(() => replace(moved(m, dx!, dy!), `nudge ${m.id}`));
    }
    if (m?.kind === 'text' && e.key === 'Enter' && !bar.contains(to)) return take(() => type(m, false));
    const t = !e.shiftKey && !drag && TOOLS.find((x) => x.key === code);
    if (t) take(() => setTool(t.kind));
  };

  // ---------------------------------------------------------------- the picture

  const picture = async (copy: boolean) => {
    cancel();
    commit();
    if (busy()) return;
    setBusy(true);
    await (copy ? copyWorkspace() : shootWorkspace()).finally(() => setBusy(false));
  };
  const done = () => {
    cancel();
    commit();
    flush();
    if (sheet().marks.length > 0) toast({ tone: 'info', title: tl('Marks put away'), body: stock() ? tlf('Kept with {0}: Mark up brings them back on its chart.', stock()) : tl('Kept with this desktop: Mark up brings them back.') }, 4_000);
    props.onClose();
  };

  // ---------------------------------------------------------------- the panels beneath

  /** What was made inert, to be let go again. */
  const shut = new Set<HTMLElement>();
  onMount(() => {
    const main = layer.parentElement!;
    const hold = () => {
      for (const el of main.children) {
        if (el === layer || !(el instanceof HTMLElement) || el.inert) continue;
        el.inert = true;
        shut.add(el);
      }
    };
    hold();
    // The keys go nowhere beneath: a field left focused would take what is typed.
    if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
    // A section's drawer opened from the top bar meanwhile.
    const added = new MutationObserver(hold);
    added.observe(main, { childList: true });
    main.classList.add('marking');
    const sized = new ResizeObserver(() => {
      refit();
      setBarAt(clamp(barAt()));
    });
    sized.observe(layer);
    addEventListener('keydown', key, true);
    addEventListener('pagehide', flush);
    addEventListener('pointerdown', press, true);
    layer.addEventListener('wheel', wheel, { passive: false });
    createEffect(on(place, (now) => {
      if (at) {
        cancel();
        commit();
        flush();
      }
      open(now);
    }));
    setBarAt(clamp(barAt()));
    markupDone.run = done;
    onCleanup(() => {
      markupDone.run = null;
      flush();
      added.disconnect();
      sized.disconnect();
      removeEventListener('keydown', key, true);
      removeEventListener('pagehide', flush);
      removeEventListener('pointerdown', press, true);
      for (const el of shut) el.inert = false;
      main.classList.remove('marking');
    });
  });

  // ---------------------------------------------------------------- the toolbar

  const storedAt = readJson('markupBarAt') as { x: number; y: number } | null;
  /** Where the bar is; none yet, at the top in the middle. */
  const [barAt, setBarAt] = createSignal<{ x: number; y: number } | null>(storedAt && Number.isFinite(storedAt.x) && Number.isFinite(storedAt.y) ? storedAt : null);
  const clamp = (p: { x: number; y: number } | null) => {
    if (!p) return p;
    return { x: Math.max(0, Math.min(p.x, innerWidth - bar.offsetWidth)), y: Math.max(0, Math.min(p.y, innerHeight - bar.offsetHeight)) };
  };
  const grab = (e: PointerEvent) => {
    if (e.button !== 0) return;
    e.preventDefault();
    const r = bar.getBoundingClientRect();
    const from = { x: e.clientX - r.left, y: e.clientY - r.top };
    pointerDrag((m) => setBarAt(clamp({ x: m.clientX - from.x, y: m.clientY - from.y })), () => writePref('markupBarAt', JSON.stringify(barAt())));
  };

  const now = () => {
    const m = typing()?.mark ?? selected();
    const s = style();
    const hl = about() === 'hl';
    const { from, to } = part();
    const color = m && (typing() && to > from ? colorIn(m.runs, from, to, wordInk(m)) : m.color);
    return m ? { color: color!, width: m.width, fill: m.fill, dash: m.dash, arrow: !!m.arrow, size: m.size ?? s.size, bg: !!m.bg, align: m.align ?? 'left', font: m.font ?? '' } : { color: hl ? hlInk() : ink(), width: hl ? s.hlWidth : s.width, fill: s.fill, dash: s.dash, arrow: s.arrow, size: s.size, bg: s.bg, align: s.align, font: s.face };
  };
  const restyle = (patch: Partial<ReturnType<typeof now>>) => {
    const t = typing();
    const hl = about() === 'hl';
    const { color, width, font, ...rest } = patch;
    // Of a text being typed, the selected words alone take the colour.
    const { from, to } = part();
    if (t && color && to > from) return void setTyping({ ...t, mark: { ...t.mark, runs: painted(t.mark.runs, from, to, color) } });
    setStyleSignal((s) => ({ ...s, ...rest, ...(font === undefined ? {} : { face: font }), ...(color ? { [hl ? 'hl' : 'ink']: color } : {}), ...(width ? { [hl ? 'hlWidth' : 'width']: width } : {}) }));
    writePref('markupStyle', JSON.stringify(style()));
    // A text coloured as a whole is one colour again; on a label, the colour is the label's.
    const whole = (m: Mark): Mark => steadied(m, { ...m, ...patch, ...(color && !m.bg ? { runs: undefined } : {}) }, measure);
    if (t) return void setTyping({ ...t, mark: whole(t.mark) });
    if (begun) {
      begun = whole(begun);
      setDraft((d) => d && whole(d));
      return;
    }
    const m = selected();
    // A colour dragged on the wheel is one step to undo, not a hundred.
    if (m) replace(whole(m), color ? `colour ${m.id}` : undefined);
  };
  const has = (what: 'color' | 'width' | 'fill' | 'text') => {
    const k = about();
    if (k === 'select' || k === 'spot') return false;
    return what === 'color' || (what === 'width' ? k !== 'text' : what === 'fill' ? isBox(k) : k === 'text');
  };

  const Act = (p: { tip: string; off?: boolean; on?: boolean; run(): void; children: JSX.Element }) => (
    <button type="button" class="mk-b" classList={{ on: p.on }} data-tip={p.tip} aria-pressed={p.on} disabled={p.off} onClick={() => p.run()}>
      {p.children}
    </button>
  );

  return (
    <>
      <div
        ref={layer}
        class="mk-layer"
        role="application"
        aria-label={tl('Markup: draw and write over the workspace')}
        style={{ cursor: cursor() || (tool() === 'select' ? 'default' : tool() === 'text' ? 'text' : 'crosshair') }}
        // The browser's own reaction to a press would take the focus from a text just begun.
        onMouseDown={(e) => e.target !== box && e.preventDefault()}
        // No fling, double-tap or callout of the browser's: after one, the next tap on the toolbar was not heard.
        on:touchstart={(e: TouchEvent) => e.target !== box && e.preventDefault()}
        on:pointerdown={down}
        on:pointermove={move}
        on:pointerup={up}
        on:pointercancel={(e: PointerEvent) => drag?.id === e.pointerId && cancel()}
      >
        <svg class="mk-art" aria-hidden="true">
          <Show when={spots().length > 0}>
            <mask id="mk-spots" maskUnits="userSpaceOnUse" x="0" y="0" width={sheet().w} height={sheet().h}>
              <rect width={sheet().w} height={sheet().h} fill="#fff" />
              <For each={spots()}>{(m) => <rect {...rectOf(m)} rx="4" fill="#000" transform={turned(m)} />}</For>
            </mask>
            <rect class="mk-dim" width={sheet().w} height={sheet().h} mask="url(#mk-spots)" />
          </Show>
          <Show when={come()} keyed>
            <For each={front()}>{(m) => (m.turn ? <g transform={turned(m)}>{draw(m)}</g> : draw(m))}</For>
          </Show>
        </svg>
        <svg class="mk-ui" data-noshot aria-hidden="true">
          <Show when={held()}>
            {(m) => (
              <>
                <Show when={!isLine(m().kind)}>
                  <rect class="mk-frame" {...rectOf(m(), pad(m()))} transform={turned(m())} />
                  <Show when={stem(m())}>{(s) => <path class="mk-frame" d={`M${s().from.join(' ')}L${s().to.join(' ')}`} />}</Show>
                  <Show when={drag?.do === 'turn' && draft()}>
                    <text class="mk-deg" x={centreOf(m(), measure)[0]} y={centreOf(m(), measure)[1]}>{`${m().turn ?? 0}°`}</text>
                  </Show>
                </Show>
                <For each={handlesOf(m(), measure, pad(m()))}>{(h) => <circle class="mk-handle" data-h={h.at} cx={h.p[0]} cy={h.p[1]} r={h.at === 'turn' ? 5.5 : 4.5} />}</For>
              </>
            )}
          </Show>
        </svg>
        <Show when={typing()}>
          {(t) => {
            const m = createMemo(() => within(t().mark));
            const size = () => m().size!;
            const b = () => boundsOf(m(), measure);
            const frame = (): JSX.CSSProperties => ({
              // Room for the caret on a text not wrapped: past the end of its lines, wherever they stand.
              left: `${m().pts[0]![0] - (m().wrap ? 0 : m().align === 'right' ? size() : m().align === 'center' ? size() / 2 : 0)}px`,
              top: `${m().pts[0]![1]}px`,
              width: `${m().wrap || b().w + size()}px`,
              height: `${b().h}px`,
              'font-size': `${size()}px`,
              'line-height': LEADING,
              'font-family': stackOf(m().font),
              'text-align': m().align ?? 'left',
              'white-space': m().wrap ? 'pre-wrap' : 'pre',
              ...(m().turn ? { transform: `rotate(${m().turn}deg)`, 'transform-origin': `${b().w / 2}px ${b().h / 2}px` } : {}),
            });
            return (
              <ColouredText
                class="mk-type"
                label={tl('Text of the mark')}
                text={m().text!}
                runs={m().runs}
                ink={wordInk(m())}
                back={m().bg ? m().color : undefined}
                frame={frame()}
                part={part()}
                away={away()}
                spellcheck={false}
                ref={(el) => (box = el)}
                onEdit={(text, runs) => setTyping({ ...t(), mark: steadied(t().mark, { ...t().mark, text, runs }, measure) })}
                onPart={setPart}
                onFocus={() => setAway(false)}
                onBlur={(e) => {
                  if (!typing()) return;
                  if (atTools(e.relatedTarget) || (!e.relatedTarget && atTools(pressed))) setAway(true);
                  else commit();
                }}
              />
            );
          }}
        </Show>
      </div>
      <Portal>
        <div ref={bar} class="mk-bar" classList={{ placed: !!barAt() }} role="toolbar" aria-label={tl('Markup')} style={barAt() ? { left: `${barAt()!.x}px`, top: `${barAt()!.y}px` } : undefined} onPointerDown={(e) => e.stopPropagation()}
          // A press on the toolbar leaves the words selected in a text being typed; the colour picker, closed, gives the keys back to it.
          onMouseDown={(e) => typing() && bar.contains(e.target) && e.preventDefault()}
          onClick={() => typing() && away() && setTimeout(() => document.activeElement === document.body && box?.focus({ preventScroll: true }))}
          onFocusIn={(e) => typing() && away() && (!e.relatedTarget || (e.relatedTarget as Element).closest('.cpop')) && bar.contains(e.target) && box?.focus({ preventScroll: true })}
        >
          <div class="mk-head" onPointerDown={grab}>
            <span class="mk-grip" aria-hidden="true" />
            <span class="mk-name">{tl('Markup')}</span>
            <Show when={stock()}>
              <span class="mk-stock" data-tip={tlf('These marks belong to {0}. Each stock keeps its own.', stock())}>
                {stock()}
              </span>
            </Show>
          </div>
          <div class="mk-set mk-tools">
              <For each={TOOLS}>
                {(t) => (
                  <Act tip={t.tip} on={tool() === t.kind} run={() => setTool(t.kind)}>
                    {t.icon}
                  </Act>
                )}
              </For>
          </div>
          <div class="mk-row mk-style">
            <Show when={has('color')} fallback={<span class="mk-hint">{about() === 'spot' ? tl('Draw a box: all outside it is dimmed.') : tl('Click a mark to move, resize, turn or restyle it.')}</span>}>
              <div class="mk-set" role="group" aria-label={tl('Colour')}>
                <Swatches colours={swatches()} value={now().color} onPick={(color) => restyle({ color })} />
                <ColorField class="mk-any" value={now().color} alpha={false} title={tl('Any colour')} onChange={(color) => restyle({ color })} />
              </div>
            </Show>
            <Show when={has('width')}>
              <div class="mk-set" role="group" aria-label={tl('Thickness')}>
                <For each={about() === 'hl' ? HL_WIDTHS : WIDTHS}>
                  {(w, i) => (
                    <Act tip={tlf('{0} px thick', w)} on={now().width === w} run={() => restyle({ width: w })}>
                      <span class="mk-dot" style={{ width: `${3 + i() * 3}px`, height: `${3 + i() * 3}px` }} />
                    </Act>
                  )}
                </For>
              </div>
            </Show>
            <Show when={has('fill')}>
              <div class="mk-set" role="group" aria-label={tl('Inside')}>
                <For each={FILLS}>
                  {([f, tip]) => (
                    <Act tip={tip} on={now().fill === f} run={() => restyle({ fill: f })}>
                      <span class={`mk-fill ${f}`} />
                    </Act>
                  )}
                </For>
              </div>
            </Show>
            <Show when={has('width') && about() !== 'hl'}>
              <div class="mk-set">
                <Act tip="Dashed" on={now().dash} run={() => restyle({ dash: !now().dash })}>
                  <svg viewBox="0 0 24 24" width="16" height="16" aria-hidden="true">
                    <path d="M2 12h20" stroke="currentColor" stroke-width="2.4" stroke-dasharray="5 3" />
                  </svg>
                </Act>
                <Show when={about() === 'pen'}>
                  <Act tip="Arrow at the end of the line" on={now().arrow} run={() => restyle({ arrow: !now().arrow })}>
                    <Glyph d="M3 17c4-9 8 3 17-9M13 7l7 1-1 7" />
                  </Act>
                </Show>
              </div>
            </Show>
            <Show when={has('text')}>
              <button type="button" class="mk-w mk-face" aria-expanded={faces()} data-tip="Choose the font for this text" onClick={() => setFaces(!faces())}>
                <span style={{ 'font-family': stackOf(now().font) }}>{wordFont(now().font).label}</span>
                <Icon name="chevron" size={12} />
              </button>
              <Show when={faces()}>
                <div class="mk-faces" role="group" aria-label={tl('Font')}>
                  <For each={WORD_FONTS}>
                    {(f) => (
                      <button type="button" class="mk-w" classList={{ on: now().font === f.id }} aria-pressed={now().font === f.id} data-tip={f.tip} style={{ 'font-family': stackOf(f.id) }} onClick={() => restyle({ font: f.id })}>
                        {f.label}
                      </button>
                    )}
                  </For>
                </div>
              </Show>
              <div class="mk-set" role="group" aria-label={tl('Text size')}>
                <For each={SIZES}>
                  {([name, size]) => (
                    <button type="button" class="mk-w" classList={{ on: now().size === size }} aria-pressed={now().size === size} data-tip={tlf('Text {0} px high', size)} onClick={() => restyle({ size })}>
                      {name}
                    </button>
                  )}
                </For>
              </div>
              <div class="mk-set">
                <button type="button" class="mk-w" classList={{ on: now().bg }} aria-pressed={now().bg} data-tip="On a label of its colour" onClick={() => restyle({ bg: !now().bg })}>
                  {tl('Label')}
                </button>
              </div>
              <div class="mk-set" role="group" aria-label={tl('Alignment')}>
                <For each={ALIGNS}>
                  {(a) => (
                    <Act tip={ALIGN[a][0]} on={now().align === a} run={() => restyle({ align: a })}>
                      <Glyph d={ALIGN[a][1]} />
                    </Act>
                  )}
                </For>
              </div>
            </Show>
            <Show when={!typing() && selected() && !isLine(selected()!.kind)}>
              <div class="mk-set">
                <button type="button" class="mk-w" data-tip="Shows how far the mark is turned. Drag the round handle above it to turn it (hold Shift for 15° steps), or click here to straighten it." disabled={!selected()!.turn} onClick={() => replace({ ...selected()!, turn: 0 })}>
                  {tlf('Turn {0}°', held()?.turn ?? 0)}
                </button>
              </div>
            </Show>
            <Show when={typing() || (selected()?.kind === 'text' && tool() === 'select')}>
              <span class="mk-hint">{!typing() ? tl('Double-click the text to colour single words.') : part().to > part().from ? tl('The colour goes on the selected words.') : tl('Select words to colour only those.')}</span>
            </Show>
            <Show when={found()}>
              <span class="mk-found">
                {found()}
                <button type="button" class="mk-w" data-tip="Clear these marks and start again. Undo brings them back." onClick={clear}>
                  {tl('Start fresh')}
                </button>
              </span>
            </Show>
          </div>
          <div class="mk-set mk-acts">
              <Act tip="Undo (Ctrl or Cmd Z)" off={history().past.length === 0} run={() => back(undo)}>
                <Icon name="undo" size={16} />
              </Act>
              <Act tip="Redo (Shift Ctrl or Cmd Z)" off={history().next.length === 0} run={() => back(redo)}>
                <Icon name="redo" size={16} />
              </Act>
              <Act tip="Duplicate the selected mark (Ctrl or Cmd D)" off={!selected()} run={duplicate}>
                <Icon name="copy" size={16} />
              </Act>
              <Act tip="Bring the selected mark to the front" off={!selected()} run={toFront}>
                <Glyph d={ICONS.front} />
              </Act>
              <Act tip="Delete the selected mark (Delete)" off={!selected()} run={remove}>
                <Icon name="trash" size={16} />
              </Act>
              <button type="button" class="mk-w" data-tip={stock() ? tlf('Clear every mark on {0}. Undo brings them back.', stock()) : 'Clear every mark on this desktop. Undo brings them back.'} disabled={sheet().marks.length === 0} onClick={() => (commit(), clear())}>
                {tl('Clear all')}
              </button>
          </div>
          <div class="mk-end">
              <button type="button" class="mk-w" disabled={busy()} data-tip="Copy the workspace and its marks as a 4K picture, ready to paste anywhere" onClick={() => void picture(true)}>
                {tl('Copy picture')}
              </button>
              <button type="button" class="mk-w" disabled={busy()} data-tip="Add a frame around the workspace and its marks, then copy or save it" onClick={() => (commit(), frameWorkspace())}>
                {tl('Frame…')}
              </button>
              <button type="button" class="mk-w" disabled={busy()} data-tip="Save the workspace and its marks as a 4K picture (PNG)" onClick={() => void picture(false)}>
                {tl('Save picture')}
              </button>
              <button type="button" class="mk-w mk-done" data-tip={stock() ? tlf('Close Mark up and go back to the workspace. Your marks are saved with {0}.', stock()) : 'Close Mark up and go back to the workspace. Your marks are saved with this desktop.'} onClick={done}>
                {tl('Done')}
              </button>
          </div>
        </div>
      </Portal>
    </>
  );

  /** How far outside a mark its frame is drawn. */
  function pad(m: Mark): number {
    return m.kind === 'text' ? (m.bg ? m.size! * LABEL_PAD : 3) : m.kind === 'spot' ? 0 : m.width / 2 + 3;
  }

  /** What draws a turned mark's box as it stands. */
  function turned(m: Mark): string | undefined {
    if (!m.turn) return undefined;
    const c = centreOf(m, measure);
    return `rotate(${m.turn} ${c[0]} ${c[1]})`;
  }

  /** The line from the frame to the handle that turns it. */
  function stem(m: Mark): { from: Pt; to: Pt } | null {
    const to = handlesOf(m, measure, pad(m)).find((h) => h.at === 'turn')?.p;
    if (!to) return null;
    const [c, b] = [centreOf(m, measure), boundsOf(m, measure)];
    const over = spin(to, c, -(m.turn ?? 0))[1] < c[1];
    return { from: spin([c[0], over ? b.y - pad(m) : b.y + b.h + pad(m)], c, m.turn ?? 0), to };
  }

  function rectOf(m: Mark, by = 0) {
    const b = boundsOf(m, measure);
    return { x: b.x - by, y: b.y - by, width: b.w + by * 2, height: b.h + by * 2 };
  }

  function draw(m: Mark): JSX.Element {
    const b = rectOf(m);
    const line = {
      stroke: m.color,
      'stroke-width': m.width,
      'stroke-linecap': 'round',
      'stroke-linejoin': 'round',
      // Round ends add their own thickness to each dash.
      'stroke-dasharray': m.dash ? `${m.width + 5} ${m.width * 2 + 4}` : undefined,
    } as const;
    const inner = { fill: m.fill === 'none' ? 'none' : m.color, 'fill-opacity': m.fill === 'tint' ? 0.16 : 1 };
    switch (m.kind) {
      case 'text': {
        const size = m.size!;
        const p = size * LABEL_PAD;
        const rows = rowsOf(m.text!, size, m.wrap ?? 0, inFont(m, measure));
        const placed = (r: Row, i: number) => {
          const at = rowAt(r, m.align, b.width, size, inFont(m, measure));
          return { x: b.x + at.x, y: b.y + i * size * LEADING + baseline(size, m.font), 'text-anchor': at.anchor, 'word-spacing': at.space ? `${at.space}px` : undefined };
        };
        return (
          <g data-mark="text">
            <Show when={m.bg}>
              <rect x={b.x - p} y={b.y - p * 0.5} width={b.width + p * 2} height={b.height + p} rx={p} fill={m.color} />
            </Show>
            <text class="mk-text" style={m.font ? { 'font-family': wordFont(m.font).stack } : undefined} font-size={`${size}px`} fill={wordInk(m)}>
              <For each={rows}>
                {(l, i) => (
                  <tspan {...placed(l, i())}>
                    <For each={pieces(l.text, m.runs, l.from)}>{(w) => <tspan fill={w.color}>{w.text}</tspan>}</For>
                  </tspan>
                )}
              </For>
            </text>
          </g>
        );
      }
      case 'ellipse':
        return <ellipse data-mark={m.kind} cx={b.x + b.width / 2} cy={b.y + b.height / 2} rx={b.width / 2} ry={b.height / 2} {...line} {...inner} />;
      case 'rect':
      case 'round':
        return <rect data-mark={m.kind} {...b} rx={m.kind === 'round' ? Math.min(14, b.width / 3, b.height / 3) : 0} {...line} {...inner} />;
      default:
        return (
          <g data-mark={m.kind} fill="none" opacity={m.kind === 'hl' ? 0.4 : 1}>
            <path d={strokePath(m)} {...line} />
            <Show when={m.kind === 'arrow' || (m.kind === 'pen' && m.arrow)}>
              <path d={headPath(m)} {...line} stroke-dasharray={undefined} />
            </Show>
          </g>
        );
    }
  }
}
