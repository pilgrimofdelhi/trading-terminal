/**
 * What an indicator's legend row says after its name: its settings (EMA 12/25)
 * and its figures. Off for one indicator in its Style tab, kept with its styles;
 * or for a whole chart, both at once, kept with the chart's own look.
 */
import { LEGEND } from './theme';

/** The keys an indicator's own choice is kept under, beside its plots' styles (lib/study-style). */
export const ROW = { inputs: 'legendInputs', values: 'legendValues' } as const;

/** A name without the settings after it: `Stochastics 80 20 …` is `Stochastics`. */
export const bareName = (label: string): string => label.replace(/(\s+[-+]?[\d.,/]+%?)+$/, '').replace(/ [\d/]+ ribbon$/, ' ribbon') || label;

type Look = Record<string, string | undefined>;

/** Whether a chart's legend says its indicators' names alone. */
export const namesOnly = (theme: Look, own: Look | undefined): boolean => [LEGEND.inputs, LEGEND.values].every((k) => (own?.[k] ?? theme[k]) === '0');

/** A chart's own look with names alone on or off; only what differs from the workspace's is kept. */
export function withNamesOnly(theme: Look, own: Record<string, string> | undefined, on: boolean): Record<string, string> | undefined {
  const next = { ...own };
  const v = on ? '0' : '1';
  for (const k of [LEGEND.inputs, LEGEND.values]) {
    if ((theme[k] ?? '1') === v) delete next[k];
    else next[k] = v;
  }
  return Object.keys(next).length ? next : undefined;
}
