/**
 * "My position" on a stock's chart, beside its lines (lib/my-position-live): a
 * strip under the symbol with how long it has been held, the stop planned for it
 * and what adding would do. The stop is a plan and, if asked for, a price alert:
 * no order is sent from here. Loaded with the first chart of a stock held.
 */
import { createEffect, createMemo, createSignal, For, on, onMount, Show } from 'solid-js';
import { useDismiss } from '../lib/dismiss';
import { tl, tlf } from '../lib/i18n';
import { Icon } from '../lib/icons';
import { useFeed } from '../lib/live-market';
import { healthFeed } from '../lib/market-feeds';
import { stockExchange } from '../lib/markets';
import { dayWords, gainOf, ifAdded, MINE, mineOn, pc, rs, shareCount, stopFacts } from '../lib/my-position';
import { clearStop, mineOf, planStop } from '../lib/my-position-live';
import './my-position.css';

export interface MyPositionProps {
  market: string;
  last: number | null;
  look: Record<string, string | undefined>;
  /** To its settings: which lines, amounts, pictures. */
  settings(): void;
}

/** Stops offered under the average, in percent. */
const UNDER = [8, 10, 15, 20];

export default function MyPosition(props: MyPositionProps) {
  const mine = createMemo(() => mineOf(props.market));
  const hide = () => mineOn(props.look, MINE.hide);
  const [open, setOpen] = createSignal<'stop' | 'add' | null>(null);
  useDismiss(open, () => setOpen(null));
  createEffect(on(() => props.market, () => setOpen(null), { defer: true }));
  const days = () => {
    const since = mine().position?.since;
    return since ? Math.max(0, Math.round((Date.parse(new Date(Date.now() + 19_800_000).toISOString().slice(0, 10)) - Date.parse(since)) / 86_400_000)) : null;
  };
  /** Each broker's part, in words. */
  const parts = () => mine().position!.parts.map((p) => `${p.broker}: ${hide() ? '' : `${shareCount(p.qty)} shares `}at ₹${(p.cost / p.qty).toFixed(2)}`).join(' · ');
  const about = () => {
    const p = mine().position!;
    const g = props.last === null ? null : gainOf(p, props.last);
    return [parts(), ...(g ? [`Open ${hide() ? pc(g.pct) : `${rs(g.rs)} (${pc(g.pct)})`}, before charges`] : []), ...(p.since ? [`First bought ${dayWords(p.since)}`] : []), ...(mine().why ? [`Your tradebook’s shares are left out: ${mine().why}`] : []), ...mine().notes].join('\n');
  };
  const flip = (what: 'stop' | 'add') => setOpen((o) => (o === what ? null : what));
  return (
    <Show when={mine().settled && (mine().position || mine().why || mine().stop)}>
      <div class="mypos" data-noshot={mineOn(props.look, MINE.pics) ? undefined : ''} onPointerDown={(e) => e.stopPropagation()} onDblClick={(e) => e.stopPropagation()} onContextMenu={(e) => e.stopPropagation()}>
        <Show
          when={mine().position}
          fallback={
            <span class="mypos-say">
              <Show when={mine().why} fallback={tl('You no longer hold this, and a stop is still planned for it.')}>
                {(w) => tlf('Your position is not shown: {0}.', tl(w()))}
              </Show>
              <Show when={mine().stop && !mine().why}>
                <button class="mypos-b" onClick={() => void clearStop(props.market)}>
                  {mine().alert ? tl('Clear it and its alert') : tl('Clear it')}
                </button>
              </Show>
            </span>
          }
        >
          {(p) => (
            <>
              <span class="mypos-say" data-tip={about()} tabIndex={0} aria-label={about()}>
                <b>{hide() ? tl('My position') : tlf('I hold {0}', shareCount(p().qty))}</b>
                <Show when={p().parts.length > 1}>
                  <span class="dim">{p().parts.map((x) => x.broker).join(' + ')}</span>
                </Show>
                <Show when={days() !== null}>
                  <span class="dim">{tlf(days() === 1 ? '{0} day' : '{0} days', days())}</span>
                </Show>
                <Show when={mine().notes.length || mine().why}>
                  <i class="mypos-flag" role="img" aria-label={tl('There is something to know: point here')}>
                    !
                  </i>
                </Show>
              </span>
              <button class="mypos-b" aria-expanded={open() === 'stop'} data-tip="The price you plan to sell at if it goes wrong: a line here and, if you like, an alert. Never an order" onClick={() => flip('stop')}>
                {mine().stop ? tlf('My stop {0}', mine().stop!.now.toFixed(2)) : tl('Set a stop')}
                <Show when={mine().alert === 'on'}>
                  <span class="dim">{tl('alert on')}</span>
                </Show>
              </button>
              <button class="mypos-b" aria-expanded={open() === 'add'} data-tip="What buying more would do to your average, your size and the loss at your stop. Nothing is saved or sent" onClick={() => flip('add')}>
                {tl('If I add…')}
              </button>
              <button class="mypos-b mypos-gear" data-tip="My position’s settings: which lines are drawn, hide amounts, pictures" aria-label={tl('My position’s settings')} onClick={() => props.settings()}>
                <Icon name="settings" size={11} />
              </button>
              <Show when={open() === 'stop'}>
                <StopBox {...props} hide={hide()} onClose={() => setOpen(null)} />
              </Show>
              <Show when={open() === 'add'}>
                <AddBox {...props} hide={hide()} onClose={() => setOpen(null)} />
              </Show>
            </>
          )}
        </Show>
      </div>
    </Show>
  );
}

/** A small box under the strip that keeps the keyboard, and gives it back with Escape. */
function Pop(props: { label: string; onClose(): void; children: import('solid-js').JSX.Element }) {
  let box!: HTMLDivElement;
  onMount(() => box.querySelector<HTMLElement>('input')?.focus({ preventScroll: true }));
  return (
    <div
      ref={box}
      class="mypos-box"
      role="dialog"
      aria-label={props.label}
      tabIndex={-1}
      onWheel={(e) => e.stopPropagation()}
      onKeyDown={(e) => {
        e.stopPropagation();
        if (e.key === 'Escape') props.onClose();
      }}
    >
      {props.children}
    </div>
  );
}

const num = (s: string) => (s.trim() === '' ? Number.NaN : Number(s.replace(/,/g, '')));

function StopBox(props: MyPositionProps & { hide: boolean; onClose(): void }) {
  const mine = () => mineOf(props.market);
  const p = () => mine().position!;
  const health = useFeed(() => healthFeed(stockExchange(props.market) === 'BSE' ? 'bse' : 'nse'));
  const fifty = () => health.value()?.get(props.market)?.sma50 ?? null;
  const [typed, setTyped] = createSignal(mine().stop ? mine().stop!.now.toFixed(2) : '');
  /** The stop the box was opened on: what is typed over it is in its terms. */
  const was = mine().stop?.now;
  const [how, setHow] = createSignal(mine().stop?.how ?? 'price');
  const [alert, setAlert] = createSignal(mine().stop?.alert != null);
  const [busy, setBusy] = createSignal(false);
  const price = () => num(typed());
  const facts = () => (price() > 0 ? stopFacts(p(), price(), props.last) : null);
  const at = (v: number, h: string) => {
    setTyped(v.toFixed(2));
    setHow(h);
  };
  const keep = async () => {
    setBusy(true);
    const ok = await planStop(props.market, price(), how(), props.last, alert(), was);
    setBusy(false);
    if (ok) props.onClose();
  };
  return (
    <Pop label={tl('My stop')} onClose={props.onClose}>
      <div class="mypos-row">
        <label>
          {tl('Price')}
          <input class="box num" inputmode="decimal" value={typed()} placeholder={p().avg.toFixed(2)} onInput={(e) => (setTyped(e.currentTarget.value), setHow('price'))} onKeyDown={(e) => e.key === 'Enter' && price() > 0 && void keep()} />
        </label>
        <label>
          {tl('% from my average')}
          <input class="box num" inputmode="decimal" value={facts() ? facts()!.fromAvg.toFixed(1) : ''} placeholder="-10" onChange={(e) => { const v = num(e.currentTarget.value.replace('−', '-')); if (Number.isFinite(v) && v > -100) at(p().avg * (1 + v / 100), 'price'); }} />
        </label>
      </div>
      <div class="mypos-picks" role="group" aria-label={tl('Under my average')}>
        <span class="dim">{tl('Under my average')}</span>
        <For each={UNDER}>
          {(u) => (
            <button class="mypos-b" classList={{ on: how() === `${u}%` }} aria-pressed={how() === `${u}%`} onClick={() => at(p().avg * (1 - u / 100), `${u}%`)}>
              {u}%
            </button>
          )}
        </For>
        <button class="mypos-b" classList={{ on: how() === '50-day' }} aria-pressed={how() === '50-day'} disabled={fifty() === null} data-tip="Where the 50-day average stands now. The stop stays at that price: it does not move with the average by itself" onClick={() => at(fifty()!, '50-day')}>
          {tl('50-day average')}
        </button>
      </div>
      <Show when={facts()}>
        {(f) => (
          <p class="mypos-out">
            <Show when={!props.hide} fallback={f().locks ? tl('Above your average: it locks in a gain.') : tlf('{0} of what you paid, if hit.', pc(f().fromAvg))}>
              {f().locks ? tlf('Locks in {0} if hit.', rs(f().rs)) : tlf('{0} against what you paid, if hit.', rs(f().rs))}
            </Show>{' '}
            {tlf('{0} from your average', pc(f().fromAvg))}
            {f().fromNow === null ? '.' : f().hit ? `. ${tl('The price is under it already.')}` : tlf(', {0} from the price now.', pc(f().fromNow!))}
          </p>
        )}
      </Show>
      <label class="set-check">
        <input type="checkbox" checked={alert()} onChange={(e) => setAlert(e.currentTarget.checked)} />
        <span>{tl('Alert me at this stop')}</span>
      </label>
      <Show when={mine().alert === 'rang'}>
        <p class="mypos-out">{tl('Its alert has rung. Setting the stop again makes it wait again.')}</p>
      </Show>
      <p class="mypos-note">{tl('This is a plan and an alert, not an order. Nothing is sent to your broker, and nothing is sold if the price gets there, which can also open far below it. On the chart: click the line, then drag it.')}</p>
      <div class="mypos-go">
        <Show when={mine().stop}>
          <button class="mypos-b" disabled={busy()} onClick={() => void clearStop(props.market).then(props.onClose)}>
            {tl('Clear stop')}
          </button>
        </Show>
        <span class="spacer" />
        <button class="mypos-b" onClick={props.onClose}>
          {tl('Cancel')}
        </button>
        <button class="mypos-b primary" disabled={busy() || !(price() > 0)} onClick={() => void keep()}>
          {tl('Keep')}
        </button>
      </div>
    </Pop>
  );
}

function AddBox(props: MyPositionProps & { hide: boolean; onClose(): void }) {
  const mine = () => mineOf(props.market);
  const p = () => mine().position!;
  const [by, setBy] = createSignal<'shares' | 'rupees'>('shares');
  const [amount, setAmount] = createSignal('');
  const [price, setPrice] = createSignal(props.last === null ? '' : props.last.toFixed(2));
  const after = () => {
    const v = num(amount());
    return v > 0 ? ifAdded(p(), by() === 'shares' ? { shares: v } : { rupees: v }, num(price()), mine().stop?.now ?? null) : null;
  };
  return (
    <Pop label={tl('If I add…')} onClose={props.onClose}>
      <div class="mypos-row">
        <label>
          <span class="mypos-by">
            <button classList={{ on: by() === 'shares' }} aria-pressed={by() === 'shares'} onClick={() => setBy('shares')}>
              {tl('Shares')}
            </button>
            <button classList={{ on: by() === 'rupees' }} aria-pressed={by() === 'rupees'} onClick={() => setBy('rupees')}>
              {tl('Rupees')}
            </button>
          </span>
          <input class="box num" inputmode="decimal" aria-label={by() === 'shares' ? tl('Shares to add') : tl('Rupees to add')} value={amount()} onInput={(e) => setAmount(e.currentTarget.value)} />
        </label>
        <label>
          {tl('At price')}
          <input class="box num" inputmode="decimal" value={price()} onInput={(e) => setPrice(e.currentTarget.value)} />
        </label>
      </div>
      <Show when={after()} fallback={<p class="mypos-out dim">{tl('How many more, and at what price?')}</p>}>
        {(a) => (
          <dl class="mypos-after">
            <dt>{tl('New average')}</dt>
            <dd>
              ₹{a().avg.toFixed(2)} <span class="dim">({pc((a().avg / p().avg - 1) * 100)})</span>
            </dd>
            <dt>{tl('New size')}</dt>
            <dd>
              <Show when={!props.hide} fallback={tlf('{0} times what you hold', (a().qty / p().qty).toFixed(2))}>
                {tlf('{0} shares', shareCount(a().qty))} <span class="dim">{tlf('+{0} for {1}', shareCount(a().shares), rs(a().spent).slice(1))}</span>
              </Show>
            </dd>
            <dt>{tl('At my stop')}</dt>
            <dd>
              <Show when={a().stop} fallback={<span class="dim">{tl('no stop set')}</span>}>
                {(s) => (
                  <>
                    {props.hide ? pc(s().fromAvg) : `${rs(s().rs)} (${pc(s().fromAvg)})`} <Show when={!props.hide}><span class="dim">{tlf('now {0}', rs(stopFacts(p(), mine().stop!.now, null).rs))}</span></Show>
                  </>
                )}
              </Show>
            </dd>
          </dl>
        )}
      </Show>
      <p class="mypos-note">{tl('Only sums, before charges: nothing is saved, and no order is sent.')}</p>
    </Pop>
  );
}
