/**
 * The financial tables' heatmap key (lib/fin-heat): the "Colour cells" switch,
 * the shades from worse to better, and the period each cell is set against.
 * Shown over the Financials panel's tables and Stock 360's quarters.
 */
import { For, type JSX } from 'solid-js';
import { tl } from '../lib/i18n';
import { basisOf, heatOn, ruleOf, setHeatOn, type HeatCell } from '../lib/fin-heat';
import { shade } from '../lib/shade';

const STEPS = [-1, -0.5, 0.5, 1];

/** What the cells are set against, in words. */
function against(section: string): string {
  const b = basisOf(section);
  return section === 'quarters' ? 'vs the same quarter a year before' : b.months === 3 ? 'vs the quarter before' : 'vs the year before';
}

/** A line's name's tooltip: which way is better for it, or why it is not coloured. */
export function rowTip(label: string, bank = false): string {
  const r = ruleOf(label, bank);
  const note = r.note ? ` ${r.note}` : '';
  switch (r.good) {
    case 'up':
      return `Higher is better.${note}`;
    case 'down':
      return `Lower is better.${note}`;
    case 'value':
      return 'Growth above 0% is good, and higher is better';
    case 'vs-sales':
      return `Lower is better, measured as a share of sales.${note}`;
    default:
      return `Not coloured. ${r.note ?? ''}`;
  }
}

export function HeatLegend(props: { section: string }) {
  return (
    <div class="fh-legend">
      <label class="fh-switch" data-tip="Colour each figure by its change from the comparable period. Green is good for that line and red is bad, so higher sales are good but higher debt is bad. Hover over a cell for the reason.">
        <input type="checkbox" checked={heatOn()} onChange={(e) => setHeatOn(e.currentTarget.checked)} />
        {tl('Colour cells')}
      </label>
      <span class="fh-scale" classList={{ off: !heatOn() }} aria-hidden={!heatOn()}>
        <span class="dim">{tl('Worse')}</span>
        <For each={STEPS}>{(t) => <i style={shade(t)} />}</For>
        <span class="dim">{tl('Better')}</span>
        <span class="dim">· {tl(against(props.section))} · {tl('hover a cell for why')}</span>
      </span>
    </div>
  );
}

/** A figure's cell, shaded and explained when the switch is on. */
export function HeatTd(props: { c: { heat: HeatCell | null }; bear?: boolean; children: JSX.Element }) {
  const cell = () => (heatOn() ? props.c.heat : null);
  return (
    <td class="num" classList={{ bear: !!props.bear, 'fh-warn': !!cell()?.warn }} style={shade(cell()?.t ?? 0)} data-tip={cell()?.tip}>
      {props.children}
    </td>
  );
}
