/**
 * A text field whose words can each have a colour (lib/text-runs), as the
 * Markup tool and the chart's text drawings type them. A text field is one
 * colour, so its own letters are clear, over the same ones in theirs.
 *
 * ColouredText is the field alone, for Markup to lay on the workspace;
 * WordsField is the one in a dialog, with the colours over it.
 */
import { createMemo, createSignal, For, type JSX, onCleanup, onMount, Show } from 'solid-js';
import { tl } from '../lib/i18n';
import { colorIn, painted, pieces, retyped, type Run } from '../lib/text-runs';
import { CHART_THEME } from '../lib/theme';
import { doc } from '../workspace/store';
import { ColorField } from './ColorField';
import './coloured-text.css';

/** The letters selected in a field, from the first up to the last. */
export interface Part {
  from: number;
  to: number;
}

const pen = document.createElement('canvas').getContext('2d')!;
/** A theme colour as `#rrggbb`. */
export function token(name: string, or: string): string {
  pen.fillStyle = or;
  pen.fillStyle = getComputedStyle(document.documentElement).getPropertyValue(name).trim() || or;
  return /^#[0-9a-f]{6}$/i.test(pen.fillStyle) ? pen.fillStyle : or;
}
/** The theme's colours to write in, read again when it changes; `first` before them. */
export function themeInks(first: string[] = [], amber = true): string[] {
  void [doc.theme['ui.bear'], doc.theme['ui.text']];
  return [...new Set([...first, token('--bear', '#ff4d5f'), ...(amber ? [token('--warn', '#ffc247')] : []), token('--bull', '#aafd35'), token('--info', '#5ab6ff'), token('--text', '#e6e6e6'), token('--bg', '#080808')])];
}

export function Swatches(props: { colours: string[]; value: string; onPick(colour: string): void }) {
  const on = (c: string) => props.value.toLowerCase() === c.toLowerCase();
  return <For each={props.colours}>{(c) => <button type="button" class="mk-sw" classList={{ on: on(c) }} style={{ '--c': c }} aria-label={c} aria-pressed={on(c)} onClick={() => props.onPick(c)} />}</For>;
}

export function ColouredText(props: {
  /** The class of the field, and of the layers under it. */
  class: string;
  /** One of the field's own. */
  field?: string;
  label: string;
  text: string;
  runs?: Run[];
  /** The colour of the words that have none of their own, and what is behind them. */
  ink: string;
  back?: string;
  /** Where the field stands and how its lines are laid out, the layers with it. */
  frame?: JSX.CSSProperties;
  part: Part;
  /** The keys are elsewhere: what is selected is shown in the field's place. */
  away: boolean;
  spellcheck?: boolean;
  maxLength?: number;
  placeholder?: string;
  ref(el: HTMLTextAreaElement): void;
  onEdit(text: string, runs: Run[] | undefined): void;
  onPart(part: Part): void;
  onFocus?(): void;
  onBlur?(e: FocusEvent): void;
}) {
  let box!: HTMLTextAreaElement;
  const reselect = () => document.activeElement === box && props.onPart({ from: box.selectionStart, to: box.selectionEnd });
  onMount(() => document.addEventListener('selectionchange', reselect));
  onCleanup(() => document.removeEventListener('selectionchange', reselect));
  return (
    <>
      <div data-noshot class={`${props.class} mk-words`} aria-hidden="true" style={{ ...props.frame, color: props.ink, background: props.back }}>
        <For each={pieces(props.text, props.runs)}>{(p) => <span style={{ color: p.color }}>{p.text}</span>}</For>
      </div>
      <Show when={props.away && props.part.to > props.part.from}>
        <div data-noshot class={`${props.class} mk-words mk-held`} aria-hidden="true" style={props.frame}>
          {props.text.slice(0, props.part.from)}
          <mark>{props.text.slice(props.part.from, props.part.to)}</mark>
          {props.text.slice(props.part.to)}
        </div>
      </Show>
      <textarea
        ref={(el) => {
          box = el;
          props.ref(el);
        }}
        data-noshot
        class={props.class + (props.field ? ` ${props.field}` : '')}
        aria-label={props.label}
        spellcheck={props.spellcheck}
        maxLength={props.maxLength}
        placeholder={props.placeholder}
        value={props.text}
        style={{ ...props.frame, color: 'transparent', 'caret-color': props.ink }}
        onInput={(e) => {
          const [text, caret] = [e.currentTarget.value, e.currentTarget.selectionEnd];
          props.onEdit(text, retyped(props.runs, props.text, text, caret));
          reselect();
        }}
        onFocus={() => props.onFocus?.()}
        onBlur={(e) => props.onBlur?.(e)}
      />
    </>
  );
}

/** A text drawing's words in a dialog: the theme's colours and any other, for the words selected in the field or, with none, for all of them. */
export function WordsField(props: {
  text: string;
  runs?: Run[];
  ink: string;
  /** What the words are on, over the chart's own background. */
  back: string;
  /** One of the field's own. */
  field?: string;
  rows: number;
  maxLength?: number;
  placeholder?: string;
  hint?: string;
  ref?(el: HTMLTextAreaElement): void;
  onEdit(text: string, runs: Run[] | undefined): void;
  /** The whole of it in one colour. */
  onInk(colour: string): void;
}) {
  let box!: HTMLTextAreaElement;
  const [part, setPart] = createSignal<Part>({ from: 0, to: 0 });
  const [away, setAway] = createSignal(true);
  const some = () => part().to > part().from;
  const colour = () => (some() ? colorIn(props.runs, part().from, part().to, props.ink) : props.ink);
  const paint = (c: string) => (some() ? props.onEdit(props.text, painted(props.runs, part().from, part().to, c)) : props.onInk(c));
  const inks = createMemo(() => themeInks());
  const back = () => `linear-gradient(${props.back || 'transparent'} 0 0), ${doc.theme.background ?? CHART_THEME[0]!.value}`;
  /** Back to the words from the colour picker, once it closes; what happens in the picker itself comes here too. */
  const typeOn = () => box.focus({ preventScroll: true });
  const keysBack = (e: FocusEvent & { currentTarget: Element; target: Element }) =>
    some() && e.currentTarget.contains(e.target) && (!e.relatedTarget || (e.relatedTarget as Element).closest('.cpop')) && typeOn();
  return (
    <>
      {/* A press on a colour leaves the words selected in the field. */}
      <div class="drow cw-inks" role="group" aria-label={tl('Text colour')} onMouseDown={(e) => e.currentTarget.contains(e.target) && e.preventDefault()} onClick={() => some() && setTimeout(() => document.activeElement === document.body && typeOn())} onFocusIn={keysBack}>
        <span class="dlabel">{tl('Text colour')}</span>
        <div class="dctl">
          <Swatches colours={inks()} value={colour()} onPick={paint} />
          <ColorField value={colour()} title={some() ? tl('Colour of the selected words') : tl('Text colour')} onChange={paint} />
        </div>
      </div>
      <div class="dtext cw-box" style={{ background: back(), '--ink': props.ink, '--rows': props.rows }}>
        <ColouredText
          class="cw-type"
          field={props.field}
          label={tl('Text')}
          text={props.text}
          runs={props.runs}
          ink={props.ink}
          part={part()}
          away={away()}
          maxLength={props.maxLength}
          placeholder={props.placeholder}
          ref={(el) => {
            box = el;
            props.ref?.(el);
          }}
          onEdit={props.onEdit}
          onPart={setPart}
          onFocus={() => setAway(false)}
          onBlur={() => setAway(true)}
        />
      </div>
      <p class="dnote">
        {some() ? tl('The colour goes on the selected words.') : tl('Select words to colour only those.')}
        {props.hint ? ` ${props.hint}` : ''}
      </p>
    </>
  );
}
