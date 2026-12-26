/**
 * Chart settings → My trades: the reader's own buys and sells on the candles
 * (lib/trade-marks), their position's lines (lib/my-position), and, last, the
 * Zerodha tradebooks both come from (lib/tradebook-store): files chosen or
 * dropped here, any number at once, each with its own line of what it brought.
 */
import { ask } from '../lib/ask';
import { createSignal, For, type JSX, onMount, Show } from 'solid-js';
import { ColorField } from './ColorField';
import { tradesOn, tradesWhere } from '../lib/apply-charts';
import { tl, tlf } from '../lib/i18n';
import { stockExchange } from '../lib/markets';
import { MINE } from '../lib/my-position';
import { TRADES } from '../lib/trade-marks';
import { type FileResult, forgetTradebook, importTradebooks, loadTradebook, tradebookFacts, tradebookImporting, tradebookKept } from '../lib/tradebook-store';
import { doc, update } from '../workspace/store';

const day = (d: string) => new Date(`${d}T00:00:00Z`).toLocaleDateString('en-IN', { day: 'numeric', month: 'short', year: 'numeric', timeZone: 'UTC' });
const n = (v: number) => v.toLocaleString('en-IN');

export interface TradesSettingsProps {
  /** The chart's panel. */
  id: string;
  market: string;
  get(k: string): string;
  set(k: string, v: string | null): void;
  Row(p: { label: string; tip?: string; children: JSX.Element }): JSX.Element;
  /** A group of rows under its switch, dimmed while that is off. */
  Group(p: { label: string; tip?: string; on: boolean; flip(): void; children: JSX.Element }): JSX.Element;
  /** What stands between the position and the tradebooks: the paper buttons. */
  children: JSX.Element;
}

export default function TradesSettings(props: TradesSettingsProps) {
  const Row = props.Row;
  const Group = props.Group;
  const [results, setResults] = createSignal<FileResult[]>([]);
  const [over, setOver] = createSignal(false);
  let file!: HTMLInputElement;
  onMount(() => void loadTradebook());
  const on = (k: string) => props.get(k) === '1';
  const facts = tradebookFacts;
  const take = async (files: FileList | null | undefined) => {
    const list = [...(files ?? [])];
    if (!list.length) return;
    setResults([]);
    setResults(await importTradebooks(list));
    file.value = '';
  };
  const forget = async () => {
    if (!(await ask(tlf('Forget all {0} trades of your tradebook? You would have to import every file again. Files on your computer are not touched.', n(facts().trades)), tl('Forget them'), true))) return;
    const wrong = await forgetTradebook();
    setResults(wrong ? [{ name: tl('Not forgotten'), ok: false, text: wrong }] : []);
  };
  const Tick = (p: { k: string; label: string }) => (
    <label class="set-check">
      <input type="checkbox" checked={on(p.k)} onChange={() => props.set(p.k, on(p.k) ? '0' : '1')} />
      <span>{tl(p.label)}</span>
    </label>
  );
  const Colour = (p: { k: string; from: string; label: string }) => (
    <>
      <span class="dim">{tl(p.label)}</span>
      <ColorField alpha={false} title={tlf('{0} colour', tl(p.label))} value={(props.get(p.k) || props.get(p.from)).slice(0, 7)} onChange={(v) => props.set(p.k, v)} />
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
      <Show when={!stockExchange(props.market)}>
        <p class="trs-note dim">{tl('Your trades and position are drawn on NSE and BSE stocks’ charts.')}</p>
      </Show>
      <Row label="Show on" tip="Choose where your position lines and buy and sell labels appear. With this chart only, other charts in the layout stay clear, including any you add.">
        <div class="seg-mini" role="group" aria-label={tl('Show on')}>
          <For each={[['this', 'Only this chart'], ['all', 'All charts']] as const}>
            {([v, label]) => (
              <button classList={{ on: tradesWhere(doc, props.id) === v }} aria-pressed={tradesWhere(doc, props.id) === v} onClick={() => update((d) => tradesOn(d, props.id, v))}>
                {tl(label)}
              </button>
            )}
          </For>
        </div>
      </Row>
      <Group label="Buy and sell labels" tip="Show a round B below the candle where you bought and a round S above the one where you sold. They also appear in pictures of the chart." on={on(TRADES.on)} flip={() => props.set(TRADES.on, on(TRADES.on) ? '0' : '1')}>
      <Row label="Which" tip="Real trades come from your tradebook and Dhan. Paper trades are shown as outlines so you can tell them apart.">
        <Tick k={TRADES.real} label="Real trades" />
        <Tick k={TRADES.paper} label="Paper trades" />
      </Row>
      <Row label="Mark style" tip="Use round tags with B and S, or small arrows">
        <div class="seg-mini" role="group" aria-label={tl('Mark style')}>
          <For each={[['label', 'B and S'], ['arrow', 'Arrows']]}>
            {([v, label]) => (
              <button classList={{ on: (props.get(TRADES.style) || 'label') === v }} aria-pressed={(props.get(TRADES.style) || 'label') === v} onClick={() => props.set(TRADES.style, v!)}>
                {tl(label!)}
              </button>
            )}
          </For>
        </div>
      </Row>
      <Row label="Beside the tag" tip="Choose the details shown next to each tag: result in rupees, number of shares and price. Anyone who sees your chart can read them. A detail is left out where it would touch the next trade. If amount or quantity is off, it does not show on hover either.">
        <Tick k={TRADES.amount} label="Show amount in ₹" />
        <Tick k={TRADES.qty} label="Show quantity" />
        <Tick k={TRADES.price} label="Show price" />
      </Row>
      <Row label="Colours" tip="Labels use the candle colours until you pick your own">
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
      </Group>

      <Group label="My position" tip="For stocks you hold, show your average cost, planned stop and what adding would do. This only reads your holdings and never sends an order." on={on(MINE.on)} flip={() => props.set(MINE.on, on(MINE.on) ? '0' : '1')}>
        <Row label="Lines" tip="Average is your cost per share. Stop is your planned exit, which you can drag to move. Buys are faint lines at each purchase you still hold.">
          <Tick k={MINE.avg} label="My average" />
          <Tick k={MINE.stop} label="My stop" />
          <Tick k={MINE.buys} label="Buys still held" />
        </Row>
        <Row label="Under the symbol" tip="Show how many shares you hold and for how long, with the Set a stop and If I add… buttons">
          <Tick k={MINE.bar} label="My position and its buttons" />
        </Row>
        <Row label="Amounts" tip="Show only percentages on the chart, with no rupee amounts or share counts. Useful when someone can see your screen.">
          <Tick k={MINE.hide} label="Hide amounts, show percent only" />
        </Row>
        <Row label="In pictures" tip="Include your position in chart pictures. When off, pictures you save or copy leave it out, even if it is on screen.">
          <Tick k={MINE.pics} label="Draw my lines in pictures of the chart" />
        </Row>
      </Group>

      {props.children}

      <h3 class="set-sub" data-row="Zerodha tradebook">{tl('Zerodha tradebook')}</h3>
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
        <button class="btn" disabled={tradebookImporting()} data-tip="Import the CSV from Zerodha Console → Reports → Tradebook → Equity, one file per year. You can add as many as you like. Each trade is counted once, and importing never removes any." onClick={() => file.click()}>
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
              <li classList={{ none: !y.trades }} data-tip={y.trades ? undefined : 'No trades for this year. If you traded then, import that year\'s tradebook.'}>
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
