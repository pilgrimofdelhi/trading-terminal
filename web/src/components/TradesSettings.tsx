/**
 * Chart settings → Trades: the reader's own buys and sells on the candles
 * (lib/trade-marks), which kinds, how they look, and the Zerodha tradebooks
 * they come from (lib/tradebook-store): files chosen or dropped here, any
 * number at once, each with its own line of what it brought.
 */
import { createSignal, For, type JSX, onMount, Show } from 'solid-js';
import { ColorField } from './ColorField';
import { tl, tlf } from '../lib/i18n';
import { stockExchange } from '../lib/markets';
import { TRADES } from '../lib/trade-marks';
import { type FileResult, forgetTradebook, importTradebooks, loadTradebook, tradebookFacts, tradebookImporting, tradebookKept } from '../lib/tradebook-store';

const day = (d: string) => new Date(`${d}T00:00:00Z`).toLocaleDateString('en-IN', { day: 'numeric', month: 'short', year: 'numeric', timeZone: 'UTC' });
const n = (v: number) => v.toLocaleString('en-IN');

export interface TradesSettingsProps {
  market: string;
  get(k: string): string;
  set(k: string, v: string | null): void;
  Row(p: { label: string; tip?: string; children: JSX.Element }): JSX.Element;
}

export default function TradesSettings(props: TradesSettingsProps) {
  const Row = props.Row;
  const [results, setResults] = createSignal<FileResult[]>([]);
  const [over, setOver] = createSignal(false);
  let file!: HTMLInputElement;
  onMount(() => void loadTradebook());
  const on = (k: string) => props.get(k) === '1';
  const off = () => !on(TRADES.on);
  const facts = tradebookFacts;
  const take = async (files: FileList | null | undefined) => {
    const list = [...(files ?? [])];
    if (!list.length) return;
    setResults([]);
    setResults(await importTradebooks(list));
    file.value = '';
  };
  const forget = async () => {
    if (!confirm(tlf('Forget all {0} trades of your tradebook? You would have to import every file again. Files on your computer are not touched.', n(facts().trades)))) return;
    const wrong = await forgetTradebook();
    setResults(wrong ? [{ name: tl('Not forgotten'), ok: false, text: wrong }] : []);
  };
  const Tick = (p: { k: string; label: string; master?: boolean }) => (
    <label class="set-check">
      <input type="checkbox" checked={on(p.k)} disabled={!p.master && off()} onChange={() => props.set(p.k, on(p.k) ? '0' : '1')} />
      <span>{tl(p.label)}</span>
    </label>
  );
  const Colour = (p: { k: string; from: string; label: string }) => (
    <>
      <span class="dim">{tl(p.label)}</span>
      <ColorField alpha={false} title={tlf('{0} colour', tl(p.label))} disabled={off()} value={(props.get(p.k) || props.get(p.from)).slice(0, 7)} onChange={(v) => props.set(p.k, v)} />
    </>
  );

  return (
    <div
      class="trs"
      classList={{ over: over() }}
      onDragOver={(e) => {
        if (![...(e.dataTransfer?.types ?? [])].includes('Files')) return;
        e.preventDefault();
        setOver(true);
      }}
      onDragLeave={(e) => !e.currentTarget.contains(e.relatedTarget as Node | null) && setOver(false)}
      onDrop={(e) => {
        e.preventDefault();
        setOver(false);
        void take(e.dataTransfer?.files);
      }}
    >
      <h3 class="set-sub">{tl('Your trades')}</h3>
      <Show when={!stockExchange(props.market)}>
        <p class="trs-note dim">{tl('Trades are marked on NSE and BSE stocks’ charts.')}</p>
      </Show>
      <Row label="Show my trades" tip="A round B under the candle you bought on, a round S over the one you sold on. They are in pictures of the chart too">
        <Tick k={TRADES.on} label="Buy and Sell on the candles" master />
      </Row>
      <Row label="Which" tip="Real: your tradebook’s and those done through Dhan. Paper trades are only outlined, never filled in, so they are not taken for real ones">
        <Tick k={TRADES.real} label="Real trades" />
        <Tick k={TRADES.paper} label="Paper trades" />
      </Row>
      <Row label="Mark style" tip="Round tags with B and S, or small arrows">
        <div class="seg-mini" role="group" aria-label={tl('Mark style')}>
          <For each={[['label', 'B and S'], ['arrow', 'Arrows']]}>
            {([v, label]) => (
              <button classList={{ on: (props.get(TRADES.style) || 'label') === v }} aria-pressed={(props.get(TRADES.style) || 'label') === v} disabled={off()} onClick={() => props.set(TRADES.style, v!)}>
                {tl(label!)}
              </button>
            )}
          </For>
        </div>
      </Row>
      <Row label="Beside the tag" tip="Left out where the next trade’s would touch it. The price you paid or got, and how many shares: anyone you show the chart to sees them. With quantity off, it is not shown on hover either">
        <Tick k={TRADES.price} label="Show price" />
        <Tick k={TRADES.qty} label="Show quantity" />
      </Row>
      <Row label="Colours" tip="The candles’ colours until you pick your own">
        <Colour k={TRADES.buy} from="bull" label="Buy" />
        <Colour k={TRADES.sell} from="bear" label="Sell" />
        <Show when={props.get(TRADES.buy) || props.get(TRADES.sell)}>
          <button
            class="btn"
            onClick={() => {
              props.set(TRADES.buy, null);
              props.set(TRADES.sell, null);
            }}
          >
            {tl('Theme’s')}
          </button>
        </Show>
      </Row>

      <h3 class="set-sub">{tl('Zerodha tradebook')}</h3>
      <input ref={file} type="file" accept=".csv,text/csv" multiple hidden aria-label={tl('Zerodha tradebook files')} onChange={(e) => void take(e.currentTarget.files)} />
      <div class="trs-kept">
        <Show when={tradebookKept().where !== 'loading'} fallback={<span class="dim">{tl('Reading your trades…')}</span>}>
          <Show when={facts().trades} fallback={<span>{tl('No trades yet.')}</span>}>
            <span>
              <b class="num">{n(facts().trades)}</b> {tl(facts().trades === 1 ? 'trade' : 'trades')}, {day(facts().first)} – <b>{day(facts().last)}</b>
            </span>
          </Show>
        </Show>
        <span class="spacer" />
        <button class="btn" disabled={tradebookImporting()} data-tip="Zerodha Console → Reports → Tradebook → Equity, as CSV, a file a year. Choose as many as you like, any time: each trade is kept once and none is ever removed" onClick={() => file.click()}>
          {tradebookImporting() ? tl('Importing…') : tl('Import…')}
        </button>
        <Show when={facts().trades}>
          <button class="btn" disabled={tradebookImporting()} onClick={() => void forget()}>
            {tl('Forget')}
          </button>
        </Show>
      </div>
      <Show when={facts().years.length}>
        <ul class="trs-years" aria-label={tl('Trades by financial year')}>
          <For each={facts().years}>
            {(y) => (
              <li classList={{ none: !y.trades }} data-tip={y.trades ? undefined : 'No trades of this year: import its tradebook if you traded in it'}>
                {y.fy} <b class="num">{y.trades ? n(y.trades) : tl('none')}</b>
              </li>
            )}
          </For>
        </ul>
      </Show>
      <Show when={tradebookKept().trouble}>
        <p class="trs-note warn" role="alert">{tradebookKept().trouble}</p>
      </Show>
      <Show when={results().length}>
        <ul class="trs-files" role="status">
          <For each={results()}>
            {(r) => (
              <li classList={{ bad: !r.ok }}>
                <b>{r.name}</b> {r.text}
              </li>
            )}
          </For>
        </ul>
      </Show>
      <p class="trs-note dim">
        {tradebookKept().where === 'browser'
          ? tl('In Console: Reports → Tradebook → Equity, one CSV a financial year. Drop files here too. Kept in this browser only; signed in as this server’s owner, on your server.')
          : tl('In Console: Reports → Tradebook → Equity, one CSV a financial year. Drop files here too. Kept on your own server, for you alone: an old year once, this year’s again whenever you like.')}
      </p>
    </div>
  );
}
