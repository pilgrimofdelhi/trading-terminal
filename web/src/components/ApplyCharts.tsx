/** "Apply to all charts" in Chart settings: what of this chart is given, to which charts, and a way back (lib/apply-charts). */
import { createSignal, For, type JSX, Show } from 'solid-js';
import { applyCharts, type Parts } from '../lib/apply-charts';
import { tl, tlf } from '../lib/i18n';
import { toast } from '../lib/toasts';
import { doc, update } from '../workspace/store';

/** Kept while the page is open: the same choice comes up next time. */
const [parts, setParts] = createSignal<Parts>({ look: true, type: true, studies: 'same', trades: false });
const [everywhere, setEverywhere] = createSignal(false);

export default function ApplyCharts(props: { id: string; onClose(): void }) {
  const Tick = (p: { k: 'look' | 'type' | 'trades'; label: string; tip: string }) => (
    <label class="set-check" data-tip={tl(p.tip)}>
      <input type="checkbox" checked={parts()[p.k]} onChange={(e) => setParts({ ...parts(), [p.k]: e.currentTarget.checked })} />
      <span>{tl(p.label)}</span>
    </label>
  );
  const Line = (p: { label: string; children: JSX.Element }) => (
    <div class="set-row cs-row">
      <span class="label">{tl(p.label)}</span>
      <div class="grow set-inline">{p.children}</div>
    </div>
  );
  const nothing = () => !parts().look && !parts().type && !parts().trades && parts().studies === 'no';
  const go = () => {
    let done: ReturnType<typeof applyCharts> | undefined;
    update((d) => void (done = applyCharts(d, props.id, parts(), everywhere())));
    const { charts, undo } = done!;
    props.onClose();
    if (!charts) return toast({ tone: 'info', title: tl('No other chart here'), body: tl('This layout has this one chart alone.') }, 5_000);
    toast({ tone: 'info', title: tlf(charts === 1 ? 'Applied to {0} other chart' : 'Applied to {0} other charts', charts), body: tl('Click here to undo it.'), action: () => update(undo) }, 20_000);
  };
  return (
    <section class="cs-apply" role="group" aria-label={tl('Apply to all charts')}>
      <Line label="Give to">
        <div class="seg-mini" role="group" aria-label={tl('Give to')}>
          <For each={[{ v: false, l: 'Charts in this layout' }, { v: true, l: 'Every layout' }]}>
            {(o) => (
              <button classList={{ on: everywhere() === o.v }} aria-pressed={everywhere() === o.v} disabled={o.v && doc.desktops.length < 2} onClick={() => setEverywhere(o.v)}>
                {tl(o.l)}
              </button>
            )}
          </For>
        </div>
      </Line>
      <Line label="What">
        <Tick k="look" label="Colours and look" tip="Copy the candle colours, labels, margins, grid, crosshair and event marks" />
        <Tick k="type" label="Candle type and scale" tip="Copy the candle type (candles, bars, line or volume candles) and scale (regular, log or percent)" />
        <Tick k="trades" label="My trades and position" tip="Copy whether your trades and position are shown. When off, each chart keeps its own setting." />
      </Line>
      <Line label="Indicators">
        <select class="box" aria-label={tl('Indicators')} onChange={(e) => setParts({ ...parts(), studies: e.currentTarget.value as Parts['studies'] })}>
          <For each={[['same', 'The same indicators, settings and colours'], ['design', 'Only colours and lines, for those both have'], ['no', 'Leave each chart’s own']] as const}>
            {([v, l]) => (
              <option value={v} selected={parts().studies === v}>
                {tl(l)}
              </option>
            )}
          </For>
        </select>
      </Line>
      <Show when={parts().studies === 'same'}>
        <p class="dnote">{tl('The other charts’ indicators are replaced by this chart’s. Their stocks, timeframes and drawings stay.')}</p>
      </Show>
      <div class="cs-apply-go">
        <button class="btn" onClick={() => props.onClose()}>
          {tl('Cancel')}
        </button>
        <button class="btn primary" disabled={nothing()} onClick={go}>
          {tl('Apply')}
        </button>
      </div>
    </section>
  );
}
