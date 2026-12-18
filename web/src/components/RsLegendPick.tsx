/**
 * The Relative strength vs index indicator's index and chart type, on its legend
 * row (lib/rs-index): each a list that sets the same as its settings do, the
 * indicator's colours and the rest kept. Loaded with the first such row.
 */
import { For } from 'solid-js';
import { formulaDefinition } from '../lib/formulas';
import { tl } from '../lib/i18n';
import { RS_INDICES, RS_TYPES, rsChoice } from '../lib/rs-index';
import { studyId } from '../lib/study-schema';
import { replaceStudy, splitList } from '../lib/study-style';
import type { ChartPanelState } from '../workspace/model';
import { patchPanel } from '../workspace/store';

export function RsLegendPick(props: { panel: ChartPanelState; id: string }) {
  const choice = () => rsChoice(props.id);
  /** The indicator with one of its first two settings changed: its id moves as its settings do. */
  const set = async (place: 0 | 1, value: number) => {
    const from = props.id;
    const [kind, ...given] = from.split(':');
    const def = await formulaDefinition(kind!);
    if (!def) return;
    const values = def.params.map((p, i) => (Number.isFinite(Number(given[i])) && given[i] !== undefined ? Number(given[i]) : p.default));
    values[place] = value;
    const to = studyId(def, values);
    // The same one already on the chart, or this one moved meanwhile: left as it is.
    if (to === from || splitList(props.panel.studies).includes(to) || !splitList(props.panel.studies).includes(from)) return;
    patchPanel(props.panel.id, replaceStudy(props.panel, from, to));
  };
  const pick = (place: 0 | 1, label: string, options: readonly string[], value: () => number) => (
    <select class="rs-pick" aria-label={tl(label)} data-tip={label} value={value()} onChange={(e) => void set(place, Number(e.currentTarget.value))}>
      <For each={options}>{(o, i) => <option value={i()}>{tl(o)}</option>}</For>
    </select>
  );
  return (
    <span class="rs-picks" onPointerDown={(e) => e.stopPropagation()} onDblClick={(e) => e.stopPropagation()}>
      {pick(0, 'Compare with this index', RS_INDICES, () => choice().index)}
      {pick(1, 'Chart type', RS_TYPES, () => choice().type)}
    </span>
  );
}
