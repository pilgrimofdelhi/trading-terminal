/**
 * Holdings' stops, over its table: how many stocks have none, closed under
 * theirs, or have too much of the account at risk to it, each a filter; and the
 * trailing stop set on every stock without one, shown first and undone after.
 * Plans and alerts alone: no order is sent from here. Loaded with the holdings.
 */
import { createEffect, createMemo, createSignal, For, onCleanup, Show } from 'solid-js';
import { tl, tlf } from '../lib/i18n';
import type { Position } from '../lib/holdings';
import { symbolOf } from '../lib/markets';
import { dayWords, pc } from '../lib/my-position';
import { mineOf, planTrails, trailOf, unplan, watchPosition } from '../lib/my-position-live';
import { stopKey, stopsKept } from '../lib/my-stops';
import { readPref, writePref } from '../lib/prefs';
import { type CheckId, checksOf, RISK_USUAL } from '../lib/stop-checks';
import { isins } from '../lib/tradebook-store';
import { toast } from '../lib/toasts';
import { percentOk, TRAIL_FIRST, TRAIL_UNDER, type TrailRule, type TrailWalk } from '../lib/trail';
import './stop-checks.css';

const PREF = 'stop-risk-pct';
const inr = new Intl.NumberFormat('en-IN', { maximumFractionDigits: 0 });

interface Planned {
  market: string;
  rule: TrailRule;
  walk: TrailWalk;
  known: boolean;
}

export default function StopChecks(props: {
  rows: Position[];
  /** Cash in the Dhan account, where it is among what is shown; null where it is not. */
  cash: number | null;
  /** Chosen: which stocks the table keeps; null, all. */
  onPick(markets: ReadonlySet<string> | null): void;
}) {
  onCleanup(watchPosition());
  const [percent, setPercent] = createSignal(Number(readPref(PREF)) > 0 ? Number(readPref(PREF)) : RISK_USUAL);
  const worth = () => props.rows.reduce((a, r) => a + r.value, 0);
  const account = () => worth() + (props.cash ?? 0);
  const checks = createMemo(() => checksOf(props.rows, (m) => stopsKept().stops[stopKey(m, isins())]?.close?.under ?? null, account(), percent()));
  const [on, setOn] = createSignal<CheckId | null>(null);
  createEffect(() => {
    const id = on();
    props.onPick(id && new Set(checks()[id]));
  });
  onCleanup(() => props.onPick(null));
  const Check = (p: { id: CheckId; label: string; tip: string }) => (
    <button class="st-check" classList={{ on: on() === p.id, some: checks()[p.id].length > 0 }} aria-pressed={on() === p.id} data-check={p.id} data-tip={p.tip} onClick={() => setOn(on() === p.id ? null : p.id)}>
      <b class="num">{checks()[p.id].length}</b> {p.label}
    </button>
  );

  // ---------------------------------------------------------------- all without one
  const [list, setList] = createSignal<Planned[] | null>(null);
  const [left, setLeft] = createSignal<string[]>([]);
  const [off, setOff] = createSignal<ReadonlySet<string>>(new Set());
  const [first, setFirst] = createSignal(String(TRAIL_FIRST));
  const [under, setUnder] = createSignal(String(TRAIL_UNDER));
  const [busy, setBusy] = createSignal(false);
  const [done, setDone] = createSignal<string[]>([]);
  const fine = () => percentOk(Number(first())) && percentOk(Number(under()));
  let turn = 0;
  /** Each one's level by its own closes, six stocks at a time. */
  const work = async () => {
    const mine = ++turn;
    if (!fine()) return;
    setBusy(true);
    // A broker or a tradebook still being read has no averages yet.
    for (let i = 0; i < 40 && props.rows[0] && !mineOf(props.rows[0].market).settled; i++) await new Promise((ok) => setTimeout(ok, 250));
    if (mine !== turn) return;
    const todo = checks().none.filter((m) => props.rows.some((r) => r.market === m));
    const got: Planned[] = [];
    const not: string[] = [];
    const next = async (): Promise<void> => {
      const market = todo.shift();
      if (market === undefined) return;
      const p = await trailOf(market, Number(first()), Number(under())).catch(() => null);
      if (p) got.push({ market, ...p });
      else not.push(market);
      return next();
    };
    const order = [...todo];
    await Promise.all(Array.from({ length: 6 }, next));
    if (mine !== turn) return;
    setList(got.sort((a, b) => order.indexOf(a.market) - order.indexOf(b.market)));
    setLeft(not);
    setBusy(false);
  };
  const begin = () => {
    setOff(new Set<string>());
    setDone([]);
    setList([]);
    void work();
  };
  const chosen = () => (list() ?? []).filter((p) => !off().has(p.market));
  const flip = (m: string) => setOff((o) => { const n = new Set(o); if (!n.delete(m)) n.add(m); return n; });
  const keep = async () => {
    const put = chosen();
    setBusy(true);
    const wrong = await planTrails(put.map((p) => ({ market: p.market, rule: p.rule, level: p.walk.level })));
    setBusy(false);
    if (wrong) return toast({ tone: 'warn', title: 'Stops not saved', body: wrong }, 8_000);
    setDone(put.map((p) => p.market));
    setList(null);
  };
  const undo = async () => {
    setBusy(true);
    const wrong = await unplan(done());
    setBusy(false);
    if (wrong) return toast({ tone: 'warn', title: 'Not undone', body: wrong }, 8_000);
    setDone([]);
  };

  return (
    <section class="st" aria-label={tl('Stops')}>
      <div class="st-bar">
        <Check id="none" label={tl('with no stop set')} tip="Stocks you have planned no stop for. The table shows the rule’s for them" />
        <Check id="under" label={tl('closed under its stop')} tip="Stocks whose last close is at or under the stop you set" />
        <Check id="risk" label={tlf('over {0}% at risk', percent())} tip={`Stocks where falling from today’s price to the stop you set would lose more than ${percent()}% of the account. The account is taken as ₹${inr.format(account())}: what these holdings are worth${props.cash === null ? '' : ', and the cash Dhan says is available'}`} />
        <label class="st-n" data-tip={`The most of the account one stock may lose to its stop. The account: ₹${inr.format(account())}, what these holdings are worth${props.cash === null ? '' : ' and the cash in Dhan'}`}>
          <input class="box num" type="number" min="0.1" max="100" step="0.5" aria-label={tl('Percent of the account at risk')} value={percent()} onChange={(e) => { const v = Number(e.currentTarget.value); if (v > 0 && v <= 100) { setPercent(v); writePref(PREF, String(v)); } else e.currentTarget.value = String(percent()); }} />
          <span>{tlf('% of ₹{0}', inr.format(account()))}</span>
        </label>
        <Show when={on()}>
          <button class="st-link" onClick={() => setOn(null)}>
            {tl('Show all')}
          </button>
        </Show>
        <span class="spacer" />
        <Show when={checks().none.length && !list()}>
          <button class="btn st-all" data-tip="Nothing is saved until you have seen each one’s level" onClick={begin}>
            {tl('Set the trailing stop on all without one…')}
          </button>
        </Show>
      </div>
      <Show when={done().length}>
        <p class="st-done" role="status">
          {tlf(done().length === 1 ? 'Trailing stop set on {0} stock.' : 'Trailing stops set on {0} stocks.', done().length)}{' '}
          <button class="st-link" disabled={busy()} onClick={() => void undo()}>
            {tl('Undo')}
          </button>
        </p>
      </Show>
      <Show when={list()}>
        {(l) => (
          <div class="st-list" role="group" aria-label={tl('Set the trailing stop on all without one…')}>
            <p>
              {tl('First')} <input class="box num" inputmode="decimal" aria-label={tl('First, % under my average')} value={first()} onChange={(e) => (setFirst(e.currentTarget.value), void work())} /> {tl('% under your average, then')}{' '}
              <input class="box num" inputmode="decimal" aria-label={tl('Then, % under highest close')} value={under()} onChange={(e) => (setUnder(e.currentTarget.value), void work())} /> {tl('% under the highest close since you bought. Decided on the close, never an order.')}
            </p>
            <Show when={fine()} fallback={<p class="st-warn" role="alert">{tl('Each from 1 to 90 percent.')}</p>}>
              <div class="st-row st-head" aria-hidden="true">
                <span />
                <span>{tl('Stock')}</span>
                <span>{tl('Average')}</span>
                <span>{tl('Highest close')}</span>
                <span>{tl('Stop')}</span>
                <span>{tl('Last close')}</span>
              </div>
              <For each={l()}>
                {(p) => (
                  <label class="st-row" classList={{ off: off().has(p.market) }}>
                    <input type="checkbox" checked={!off().has(p.market)} onChange={() => flip(p.market)} aria-label={symbolOf(p.market)} />
                    <span class="name">{symbolOf(p.market)}</span>
                    <span class="num">{p.rule.avg.toFixed(2)}</span>
                    <span class="num">{p.walk.high ? p.walk.high.price.toFixed(2) : '–'}</span>
                    <b class="num">{p.walk.level.toFixed(2)}</b>
                    <span class="num">{p.walk.close ? `${p.walk.close.price.toFixed(2)} (${pc((p.walk.level / p.walk.close.price - 1) * 100)})` : '–'}</span>
                    <Show when={p.walk.sold}>{(s) => <i class="st-warn">{tlf('it would have sold on {0} at ₹{1}', dayWords(s().day), s().price.toFixed(2))}{p.walk.close?.under ? `. ${tl('The last close is under it still.')}` : ''}</i>}</Show>
                    <Show when={!p.known}><i>{tl('Dhan does not say when you bought it: counted from today. Its own chart’s box takes the day.')}</i></Show>
                  </label>
                )}
              </For>
              <Show when={left().length}>
                <p class="dim">{tlf('Not here: {0}. Their average is not in your tradebook or Dhan, or their closes could not be read.', left().map(symbolOf).join(', '))}</p>
              </Show>
              <Show when={busy() && !l().length}>
                <p class="dim" role="status">{tl('Reading their closes…')}</p>
              </Show>
            </Show>
            <Show when={stopsKept().where === 'browser'}>
              <p class="dim">{tl('Kept in this browser only: nobody looks at the close for you, and there is no message.')}</p>
            </Show>
            <Show when={stopsKept().tells === false}>
              <p class="dim">{tl('A close under one is told the ways your alerts are, and you have none on: Settings → Notifications.')}</p>
            </Show>
            <div class="st-go">
              <button class="btn" onClick={() => (turn++, setBusy(false), setList(null))}>
                {tl('Cancel')}
              </button>
              <button class="btn primary" disabled={busy() || !fine() || !chosen().length} onClick={() => void keep()}>
                {tlf(chosen().length === 1 ? 'Set {0} stop' : 'Set {0} stops', chosen().length)}
              </button>
            </div>
          </div>
        )}
      </Show>
    </section>
  );
}
