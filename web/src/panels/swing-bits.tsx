/** Pieces of Edge Lab's two whole-market answers (./SwingPlans, ./MyExit). */
import type { JSX } from 'solid-js';
import { tl, tlf } from '../lib/i18n';
import { type Gap, points, WORDS } from '../lib/swing-plans';

export const whole = (v: number | null | undefined) => (v === null || v === undefined ? '–' : `${Math.round(v)}%`);
export const one = (v: number | null | undefined) => (v === null || v === undefined ? '–' : `${v.toFixed(1)}%`);
export const tone = (v: number | null | undefined) => (v === null || v === undefined || Math.abs(v) < 0.05 ? '' : v > 0 ? 'pos' : 'neg');

export function Th(props: { tip: string; children: JSX.Element }) {
  return (
    <th scope="col" data-tip={props.tip}>
      {props.children}
    </th>
  );
}
export function Fold(props: { title: string; open?: boolean; children: JSX.Element }) {
  return (
    <details class="el-box el-fold" open={props.open}>
      <summary>{tl(props.title)}</summary>
      {props.children}
    </details>
  );
}
/** A difference and whether it is clear. */
export function Against(props: { g: Gap | null | undefined; words?: typeof WORDS; good?: 'up' | 'down' }) {
  const good = () => props.good ?? 'up';
  return (
    <td
      class={props.g?.verdict === 'up' || props.g?.verdict === 'down' ? (props.g.verdict === good() ? 'pos' : 'neg') : ''}
      data-tip={props.g?.ci90 ? tlf('In keeping with anything from {0} to {1} points (90 times in 100)', points(props.g.ci90[0]), points(props.g.ci90[1])) : undefined}
    >
      {props.g ? `${props.g.verdict === 'few' && !props.g.ci90 ? '' : `${points(props.g.gap)} · `}${tl((props.words ?? WORDS)[props.g.verdict])}` : '–'}
    </td>
  );
}

/** A text made now, in India's time, saved to the owner's computer. */
export function saveText(name: string, text: (made: string, version: string) => string): void {
  const made = new Date(Date.now() + 19_800_000).toISOString().slice(0, 16).replace('T', ' ');
  const url = URL.createObjectURL(new Blob([text(made, import.meta.env.VERSION ?? '')], { type: 'text/markdown;charset=utf-8' }));
  const a = document.createElement('a');
  a.href = url;
  a.download = name;
  a.click();
  setTimeout(() => URL.revokeObjectURL(url), 30_000);
}
