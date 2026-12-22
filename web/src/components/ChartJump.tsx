/**
 * Two small boxes over a chart, as on TradingView: a timeframe typed on the
 * keyboard (`15`, `4h`, `1D`), and a date for the chart to go to (Alt+G).
 */
import { createMemo, createSignal } from 'solid-js';
import { tl, tlf } from '../lib/i18n';
import { timeframeError } from '../lib/timeframe-input';
import { readInterval } from '../lib/interval-input';
import { allTimeframes, tfName } from '../lib/timeframes';
import { customTimeframesOf, MAX_CUSTOM_TIMEFRAMES } from '../workspace/model';
import { doc, setPanelTimeframe, update } from '../workspace/store';
import { Dialog } from './Dialog';

export function IntervalInput(props: { panelId: string; initial: string; onClose(): void }) {
  const [text, setText] = createSignal(props.initial === ',' ? '' : props.initial);
  let input!: HTMLInputElement;
  const read = createMemo(() => readInterval(text()));
  const listed = () => allTimeframes(doc.customTimeframes).includes(read()?.timeframe ?? '');
  const error = (): string | null => {
    const r = read();
    if (!r) return text().trim() === '' ? null : 'A number, then m, h, D, W or M: 15, 4h, 1D';
    if (listed()) return null;
    return timeframeError(r.count, r.unit) ?? (doc.customTimeframes.length >= MAX_CUSTOM_TIMEFRAMES ? tlf('Up to {0} custom timeframes', MAX_CUSTOM_TIMEFRAMES) : null);
  };
  const save = () => {
    const r = read();
    if (!r || error()) return;
    // One not in the menu joins it, as if made there.
    if (!listed()) update((d) => void (d.customTimeframes = customTimeframesOf([...d.customTimeframes, r.timeframe])));
    setPanelTimeframe(props.panelId, r.timeframe);
    props.onClose();
  };
  return (
    <Dialog class="narrow jump" title={tl('Change timeframe')} focus={() => input} onKey={(e) => e.key === 'Enter' && (e.preventDefault(), save())} onClose={props.onClose}>
      <div class="jump-body">
        <input ref={input} class="q num" value={text()} maxLength={8} autocomplete="off" aria-label={tl('Timeframe')} placeholder="15" onInput={(e) => setText(e.currentTarget.value)} />
        <span class="dim" classList={{ err: !!error() }}>
          {error() ? tl(error()!) : read() ? tl(tfName(read()!.timeframe)) : tl('15 is minutes; 4h, 1D, 1W and 1M are hours, days, weeks and months')}
        </span>
      </div>
      <footer>
        <span>{tl('↵ apply · esc cancel')}</span>
        <button class="btn" disabled={!read() || !!error()} onClick={save}>
          {tl('Apply')}
        </button>
      </footer>
    </Dialog>
  );
}

export function GoToDate(props: { onGo(at: number): void; onClose(): void }) {
  const today = new Date().toISOString().slice(0, 10);
  const [day, setDay] = createSignal(today);
  let input!: HTMLInputElement;
  const at = () => Date.parse(`${day()}T00:00:00Z`);
  const go = () => {
    if (!Number.isFinite(at())) return;
    props.onGo(at());
    props.onClose();
  };
  return (
    <Dialog class="narrow jump" title={tl('Go to date')} focus={() => input} onKey={(e) => e.key === 'Enter' && (e.preventDefault(), go())} onClose={props.onClose}>
      <div class="jump-body">
        <input ref={input} class="q num" type="date" min="1970-01-01" max={today} value={day()} aria-label={tl('Date')} onInput={(e) => setDay(e.currentTarget.value)} />
        <span class="dim">{tl('The chart shows the bars around that day')}</span>
      </div>
      <footer>
        <span>{tl('↵ go · esc cancel')}</span>
        <button class="btn" disabled={!Number.isFinite(at())} onClick={go}>
          {tl('Go')}
        </button>
      </footer>
    </Dialog>
  );
}
