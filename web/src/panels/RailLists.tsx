/** The lists the drawing rail's buttons open (panels/DrawingRail): a group's tools, what to lock or hide, what to delete. Loaded as the first opens. */
import { For, type JSX, Show } from 'solid-js';
import { armedTool, chartView, setArmedTool, setChartView, toolKey, type ChartController, type ChartView } from '../app/ui';
import { tl, tlf } from '../lib/i18n';
import { Icon } from '../lib/icons';
import type { ToolGroup } from '../lib/drawing-tools';
import { drawFavs, favsOnChart, showFavsOnChart, showIn, toggleDrawFav, toolName, TOOLS, type ViewMenu } from './DrawingRail';

export interface RailListProps {
  at: { x: number; y: number };
  group?: ToolGroup;
  view?: ViewMenu;
  /** The bin's: the chart it acts on. */
  bin?: ChartController;
  offline?: boolean;
  onClose(): void;
}

export default function RailList(props: RailListProps) {
  const Box = (p: { children: JSX.Element }) => (
    <div class="menu rflyout" style={{ left: `${props.at.x}px`, top: `${props.at.y}px` }} onPointerDown={(e) => e.stopPropagation()} onContextMenu={(e) => e.preventDefault()}>
      {p.children}
    </div>
  );
  return (
    <>
      <Show when={props.group}>{(g) => <Box><Tools group={g()} offline={!!props.offline} onClose={props.onClose} /></Box>}</Show>
      <Show when={props.view}>{(v) => <Box><View menu={v()} onClose={props.onClose} /></Box>}</Show>
      <Show when={props.bin}>{(c) => <Box><Bin chart={c()} onClose={props.onClose} /></Box>}</Show>
    </>
  );
}

function Tools(props: { group: ToolGroup; offline: boolean; onClose(): void }) {
  const pick = (k: string) => {
    showIn(props.group.name, k);
    setArmedTool(k);
    props.onClose();
  };
  return (
    <>
      <Show when={!props.group.heads}>
        <div class="cap">{tl(props.group.name)}</div>
      </Show>
      <For each={props.group.kinds}>
        {(k) => (
          <>
            <Show when={props.group.heads?.[k]}>{(head) => <div class="cap">{tl(head())}</div>}</Show>
            <div class="rrow">
              <button classList={{ cur: armedTool() === k }} disabled={props.offline} onClick={() => pick(k)}>
                <Icon name={TOOLS.find((t) => t.kind === k)!.icon} />
                <span class="grow">{tl(toolName(k))}</span>
                <Show when={toolKey(k)}>{(key) => <kbd>{key()}</kbd>}</Show>
              </button>
              <button class="rstar" classList={{ on: drawFavs().includes(k) }} aria-pressed={drawFavs().includes(k)} aria-label={tlf('Favourite: {0}', tl(toolName(k)))} onClick={() => toggleDrawFav(k)}>
                <Icon name="star" size={12} stroke={2} fill={drawFavs().includes(k)} />
              </button>
            </div>
          </>
        )}
      </For>
      <label class="rfavs">
        <input type="checkbox" checked={favsOnChart()} onChange={(e) => showFavsOnChart(e.currentTarget.checked)} />
        {tl('Favourites bar over the chart')}
      </label>
    </>
  );
}

function View(props: { menu: ViewMenu; onClose(): void }) {
  const all = (keys: (keyof ChartView)[]) => keys.every((k) => chartView()[k]);
  const turn = (keys: (keyof ChartView)[]) => {
    const to = !all(keys);
    setChartView(Object.fromEntries(keys.map((k) => [k, to])));
    props.onClose();
  };
  return (
    <For each={props.menu.rows}>
      {(row) => (
        <button classList={{ cur: all(row.keys) }} onClick={() => turn(row.keys)}>
          <Icon name={props.menu.icon(all(row.keys))} />
          <span class="grow">{tl(all(row.keys) ? row.on : row.off)}</span>
        </button>
      )}
    </For>
  );
}

function Bin(props: { chart: ChartController; onClose(): void }) {
  const run = (act: () => void) => {
    props.onClose();
    act();
  };
  return (
    <>
      <button disabled={props.chart.selected() == null} onClick={() => run(() => props.chart.deleteSelected())}>
        <Icon name="trash" />
        <span class="grow">{tl('Delete the selected one')}</span>
        <kbd>Del</kbd>
      </button>
      <Show
        when={props.chart.drawingCount()}
        fallback={
          <Show when={props.chart.clearedCount()}>
            <button onClick={() => run(() => props.chart.restoreCleared())}>
              <Icon name="undo" />
              <span class="grow">{tlf('Bring back the {0} drawings cleared here today', props.chart.clearedCount())}</span>
            </button>
          </Show>
        }
      >
        <button class="del" onClick={() => run(() => props.chart.clearDrawings())}>
          <Icon name="eraser" />
          <span class="grow">{tlf('Remove all {0} on this market, every timeframe', props.chart.drawingCount())}</span>
        </button>
      </Show>
    </>
  );
}
