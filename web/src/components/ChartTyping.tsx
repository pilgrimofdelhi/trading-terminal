/**
 * A written note (a text, a callout, a comment, a signpost) typed where it stands on the chart.
 *
 * The chart itself draws the words as they are typed, as it will once they are finished: the field over
 * them has clear letters, and gives only the caret, the selection and the keys. So nothing is drawn twice
 * and nothing moves when the field goes. For the caret to stand by the drawn letters the field is laid out
 * as the engine lays the words out: from the spot it gives after each frame (`NoteSpot`), in the chart's own
 * font, broken into the same lines.
 */
import { createEffect, createMemo, createSignal, type JSX, onCleanup, onMount, Show } from 'solid-js';
import { MAC } from '../app/ui';
import type { NoteSpot } from '../engine/protocol';
import { wordsLook } from '../lib/drawing-options';
import type { Style } from '../lib/drawing-style';
import { luminance, parseColour, readable } from '../lib/contrast';
import { fontLoads, fontOf, setFontLoads } from '../lib/fonts';
import { tl } from '../lib/i18n';
import { LINE_GAP, lineWidth, MONO, WRAP_PX } from '../lib/note-lines';
import { colorIn, painted, type Run } from '../lib/text-runs';
import { CHART_THEME } from '../lib/theme';
import { wordFont } from '../lib/word-fonts';
import { ColorField } from './ColorField';
import { ColouredText, type Part, Swatches, themeInks } from './ColouredText';
import './chart-typing.css';

export { begun, finished, typed } from '../lib/typed-note';

/** As many letters as the server keeps of one. */
const MOST = 4000;
/** Smaller letters in a field make a phone zoom in: laid out at this and scaled down. */
const TOUCH_PX = 16;

const pen = document.createElement('canvas').getContext('2d')!;

/** From the top of a line of a field to the line its letters stand on. */
function baselineOf(font: string, line: number): number {
  const probe = document.createElement('div');
  probe.style.cssText = `position:fixed;top:0;left:0;visibility:hidden;white-space:pre;font:${font};line-height:${line}px`;
  const foot = document.createElement('span');
  foot.style.cssText = 'display:inline-block;width:0;height:0';
  probe.append('x', foot);
  document.body.append(probe);
  const at = foot.getBoundingClientRect().bottom - probe.getBoundingClientRect().top;
  probe.remove();
  return at;
}

/** How far over a canvas text's own anchor the line its letters stand on is. */
function risenOf(font: string, middle: boolean): number {
  pen.font = font;
  const ascent = (baseline: CanvasTextBaseline) => ((pen.textBaseline = baseline), pen.measureText('x').fontBoundingBoxAscent);
  return ascent(middle ? 'middle' : 'bottom') - ascent('alphabetic');
}

export default function ChartTyping(props: {
  spot: NoteSpot;
  kind: string;
  text: string;
  runs?: Run[];
  /** As the chart draws it now. */
  style: Style;
  /** The chart's theme: its font and colours. */
  theme: Record<string, string | undefined>;
  onEdit(text: string, runs: Run[] | undefined): void;
  /** The whole of it in one colour. */
  onInk(colour: string): void;
  /** The pointer came over the words or their colours: the chart's crosshair is to go. */
  onOver(): void;
  /** By Esc or Ctrl + Enter, a press elsewhere, or the keys gone elsewhere. */
  onDone(): void;
}) {
  let root!: HTMLDivElement;
  let bar!: HTMLDivElement;
  let box!: HTMLTextAreaElement;
  const [part, setPart] = createSignal<Part>({ from: 0, to: 0 });
  const [away, setAway] = createSignal(false);

  // ---------------------------------------------------------------- where the words are

  const small = matchMedia('(pointer: coarse)').matches;
  const px = () => (small ? Math.max(TOUCH_PX, props.spot.size) : props.spot.size);
  const scale = () => props.spot.size / px();
  const line = () => (props.spot.size + LINE_GAP) / scale();
  const font = createMemo(() => {
    const bold = props.style.bold === true || props.theme.fontBold === '1';
    return `${props.style.italic === true ? 'italic ' : ''}${bold ? 'bold ' : ''}${px()}px ${wordFont(props.style.textFont).stack || fontOf(props.theme).stack || MONO}`;
  });
  // Its file asked for, and what was measured before it came measured again.
  createEffect(() => {
    if (wordFont(props.style.textFont).stack) document.fonts.load(font(), 'a₹').then(() => setFontLoads((n) => n + 1), () => {});
  });
  const wide = (text: string) => ((pen.font = font()), pen.measureText(text).width);
  // Again once the font's own file has come.
  const lift = createMemo(() => (fontLoads(), risenOf(font(), props.spot.middle) + baselineOf(font(), line())));
  const wrapped = () => props.style.wrap === true;
  const wrapAt = () => (Number(props.style.wrapW) || WRAP_PX) / scale();
  const look = createMemo(() => wordsLook(props.kind, props.style));
  /** The chart's own colours, which a page of the other shade does not have: its writing's, and a picked drawing's. */
  const own = (name: string) => props.theme[name] ?? CHART_THEME.find((t) => t.name === name)!.value;
  /** Its writing's, brought to where it reads on its background. */
  const dim = createMemo(() => {
    const back = parseColour(own('background'));
    return back ? readable(own('text'), [back], luminance(back) > 0.18 ? [0, 0, 0] : [255, 255, 255]) : own('text');
  });
  const empty = () => props.text === '';
  const lines = () => props.text.split('\n');
  const width = createMemo(() => {
    fontLoads();
    // As the engine broke them last: a text it has not had yet leaves the width as it was.
    if (wrapped()) return lineWidth(props.text, props.spot.lines, wrapAt(), wide) ?? wrapAt();
    return Math.max(...lines().map(wide), empty() ? wide(tl('Add text')) : 0) + px();
  });
  const tall = () => Math.max(props.spot.lines.split('\n').length, lines().length) * line();
  /** On the page, over the chart. */
  const at = () => ({
    x: props.spot.x - (props.spot.centred ? (width() * scale()) / 2 : 0),
    y: props.spot.y - lift() * scale(),
    w: width() * scale(),
    h: tall() * scale(),
  });
  const frame = (): JSX.CSSProperties => ({
    font: font(),
    'line-height': `${line()}px`,
    'white-space': wrapped() ? 'pre-wrap' : 'pre',
    'text-align': props.spot.centred ? 'center' : 'left',
  });

  // The colours under the words, over them where there is no room; never off the chart.
  const [size, setSize] = createSignal({ w: 0, h: 0, cw: 0, ch: 0 });
  const barAt = () => {
    const { x, y, w, h } = at();
    const { w: bw, h: bh, cw, ch } = size();
    const top = y + h + 12 + bh <= ch - 4 ? y + h + 12 : y - 12 - bh;
    return { left: `${Math.max(4, Math.min(props.spot.centred ? x + (w - bw) / 2 : x, cw - bw - 4))}px`, top: `${Math.max(4, Math.min(top, ch - bh - 4))}px` };
  };

  // ---------------------------------------------------------------- the keys

  const some = () => part().to > part().from;
  const colour = () => (some() ? colorIn(props.runs, part().from, part().to, look().ink) : look().ink);
  const paint = (c: string) => (some() ? props.onEdit(props.text, painted(props.runs, part().from, part().to, c)) : props.onInk(c));
  const inks = createMemo(() => themeInks());
  /** The field, its colours, or the colour picker opened from them: the typing goes on through a visit to any. */
  const mine = (t: EventTarget | null) => t instanceof Element && (box === t || bar.contains(t) || !!t.closest('.cpop'));
  const typeOn = () => box.focus({ preventScroll: true });

  const key = (e: KeyboardEvent) => {
    if (!mine(e.target) || (e.target as Element).closest('.cpop') || document.querySelector('.cpop:not([data-leaving])')) return;
    // Nothing past here: a letter is not a timeframe, Delete not the drawing's, Ctrl+Z not the chart's, nor a trading key an order.
    e.stopPropagation();
    if (e.isComposing || e.keyCode === 229) return;
    if (e.key !== 'Escape' && !(e.key === 'Enter' && (MAC ? e.metaKey : e.ctrlKey || e.metaKey))) return;
    e.preventDefault();
    props.onDone();
  };
  const press = (e: PointerEvent) => void (mine(e.target) || props.onDone());

  onMount(() => {
    addEventListener('keydown', key, true);
    addEventListener('pointerdown', press, true);
    // A lazy part is put on the page after it mounts.
    const begin = () => {
      if (!root.isConnected) return void (frameId = requestAnimationFrame(begin));
      typeOn();
      box.setSelectionRange(box.value.length, box.value.length);
      measured.observe(bar);
      measured.observe(root.offsetParent ?? root);
    };
    const measured = new ResizeObserver(() => {
      const over = root.offsetParent;
      if (over) setSize({ w: bar.offsetWidth, h: bar.offsetHeight, cw: over.clientWidth, ch: over.clientHeight });
    });
    let frameId = 0;
    begin();
    // The field is as large as its words a frame after they are typed: what it scrolled meanwhile is put back.
    const still = () => (box.scrollTop || box.scrollLeft) && box.scrollTo(0, 0);
    box.addEventListener('scroll', still);
    createEffect(() => (width(), tall(), still()));
    onCleanup(() => {
      cancelAnimationFrame(frameId);
      measured.disconnect();
      removeEventListener('keydown', key, true);
      removeEventListener('pointerdown', press, true);
    });
  });

  // Presses here are the words', not the chart's under them; the wheel still zooms it.
  const keep = (e: Event) => e.stopPropagation();
  return (
    <div ref={root} class="ct" style={{ '--held': own('drawingSelected') }} onPointerDown={keep} onPointerMove={keep} onPointerUp={keep} onDblClick={keep} onContextMenu={keep} onMouseDown={keep} on:auxclick={keep}>
      <div class="ct-plot" style={{ left: `${props.spot.left}px`, top: `${props.spot.top}px`, width: `${props.spot.width}px`, height: `${props.spot.height}px` }}>
        <div class="ct-words" onPointerEnter={() => props.onOver()} style={{ left: `${at().x - props.spot.left}px`, top: `${at().y - props.spot.top}px`, width: `${width()}px`, height: `${tall()}px`, transform: scale() === 1 ? undefined : `scale(${scale()})`, '--dim': look().back ? look().ink : dim(), background: empty() ? look().back || undefined : undefined }}>
          <ColouredText
            class="ct-type"
            label={tl('Text on the chart')}
            text={props.text}
            runs={props.runs}
            ink={look().ink}
            frame={frame()}
            part={part()}
            away={away()}
            spellcheck={false}
            maxLength={MOST}
            placeholder={tl('Add text')}
            ref={(el) => {
              box = el;
              // As the canvas writes: from the left, whatever the letters.
              el.dir = 'ltr';
            }}
            onEdit={props.onEdit}
            onPart={setPart}
            onFocus={() => setAway(false)}
            onBlur={(e) => {
              // The window left, not the field: it has the keys again when the window is back.
              if (document.activeElement === box) return;
              if (mine(e.relatedTarget)) setAway(true);
              else props.onDone();
            }}
          />
        </div>
      </div>
      {/* A press on a colour leaves the words selected; the picker, closed, gives the keys back to them. */}
      <div
        ref={bar}
        class="ct-bar"
        onPointerEnter={() => props.onOver()}
        role="toolbar"
        aria-label={tl('Text colour')}
        style={barAt()}
        onMouseDown={(e) => bar.contains(e.target) && e.preventDefault()}
        onClick={() => setTimeout(() => document.activeElement === document.body && box.isConnected && typeOn())}
        onFocusIn={(e) => away() && (!e.relatedTarget || (e.relatedTarget as Element).closest('.cpop')) && bar.contains(e.target) && typeOn()}
      >
        <Swatches colours={inks()} value={colour()} onPick={paint} />
        <ColorField value={colour()} title={some() ? tl('Colour of the selected words') : tl('Text colour')} onChange={paint} />
      </div>
    </div>
  );
}
