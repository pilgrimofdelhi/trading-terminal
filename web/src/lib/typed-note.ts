/** A written note (a text, a callout, a comment, a signpost) while its words are typed on the chart (components/ChartTyping), and what is kept of them. Pure. */
import type { ChartKind, Drawing } from './api';
import { type Run, runsOf, trimmed, withRuns } from './text-runs';

export interface TypedNote {
  /** As it was when the typing began: of the market and timeframe it goes to, however its chart moves on. */
  drawing: Drawing;
  chart: ChartKind;
  isNew: boolean;
  text: string;
  runs?: Run[];
  /** The colour picked meanwhile for the whole of it. */
  ink?: string;
}

export const begun = (drawing: Drawing, chart: ChartKind, isNew: boolean): TypedNote => {
  const text = drawing.label ?? '';
  return { drawing, chart, isNew, text, runs: runsOf(drawing.style, text) };
};

/** `d` with the words typed. */
export const typed = (d: Drawing, t: TypedNote): Drawing => ({ ...d, label: t.text, style: withRuns(t.ink ? { ...d.style, textColor: t.ink } : d.style, t.runs) });

/** `d` with the words as they are kept; none where they are gone, or as they were: a new note is not made, an old one keeps those it had. */
export function finished(d: Drawing, t: TypedNote): Drawing | null {
  const now = typed(d, { ...t, ...trimmed(t.text, t.runs) });
  const same = !t.isNew && now.label === d.label && now.style.textColor === d.style.textColor && now.style.textRuns === d.style.textRuns;
  return now.label && !same ? now : null;
}
