/**
 * "My position" on a stock's chart, beside its lines (lib/my-position-live): a
 * strip under the symbol with how long it has been held, the stop planned for it
 * and what adding would do. The stop is a plan and, if asked for, a price alert:
 * no order is sent from here. Loaded with the first chart of a stock held.
 */
import { leaving } from '../lib/leave';
import { createEffect, createMemo, createResource, createSignal, For, on, onMount, Show } from 'solid-js';
import { useDismiss } from '../lib/dismiss';
import { tl, tlf } from '../lib/i18n';
import { Icon } from '../lib/icons';
import { useFeed } from '../lib/live-market';
import { healthFeed } from '../lib/market-feeds';
import { stockExchange } from '../lib/markets';
import { dayWords, gainOf, ifAdded, MINE, mineOn, pc, rs, shareCount, stopFacts } from '../lib/my-position';
import { clearStop, mineOf, planStop, planTrail, trailOf, trailWith } from '../lib/my-position-live';
import { type PlannedStop, settleStop, stopKey, stopsKept } from '../lib/my-stops';
import { isins } from '../lib/tradebook-store';
import { toast } from '../lib/toasts';
import { percentOk, TRAIL_FIRST, TRAIL_UNDER } from '../lib/trail';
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
    return [parts(), ...(g ? [`Open ${hide() ? pc(g.pct) : `${rs(g.rs)} (${pc(g.pct)})`}, before charges`] : []), ...(p.since ? [`First bought ${dayWords(p.since)}`] : []), ...(mine().why ? [`Your tradebook’s shares are not included: ${mine().why}`] : []), ...mine().notes, ...standing(mine().stop ?? mine().asleep)].join('\n');
  };
  const flip = (what: 'stop' | 'add') => setOpen((o) => (o === what ? null : what));
  return (
    <Show when={mine().settled && (mine().position || mine().why || mine().stop)}>
      <div class="mypos" data-noshot="" onPointerDown={(e) => e.stopPropagation()} onDblClick={(e) => e.stopPropagation()} onContextMenu={(e) => e.stopPropagation()}>
        <Show
          when={mine().position}
          fallback={
            <span class="mypos-say">
              <Show when={mine().stop?.trail?.odd}>
                <OddPrice market={props.market} stop={mine().stop!} />
              </Show>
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
                <Show when={mine().notes.length || mine().why || mine().asleep || mine().stop?.trail?.odd || mine().stop?.trail?.late}>
                  <i class="mypos-flag" role="img" aria-label={tl('There is something to know: point here')}>
                    !
                  </i>
                </Show>
              </span>
              <button class="mypos-b" aria-expanded={open() === 'stop'} data-tip="Set the price where you plan to sell if the trade goes wrong. It draws a line and can alert you, but never places an order." onClick={() => flip('stop')}>
                {mine().stop?.trail?.odd ? tl('My stop: on hold') : mine().stop ? tlf('My stop {0}', mine().stop!.now.toFixed(2)) : mine().asleep ? tl('My stop: asleep') : tl('Set a stop')}
                <Show when={mine().alert === 'on'}>
                  <span class="dim">{tl('alert on')}</span>
                </Show>
                <Show when={mine().stop?.trail && !mine().stop!.trail!.odd}>
                  <span class="dim">{tl('trailing')}</span>
                </Show>
              </button>
              <button class="mypos-b" aria-expanded={open() === 'add'} data-tip="See how buying more would change your average, position size and loss at your stop. Nothing is saved or sent." onClick={() => flip('add')}>
                {tl('If I add…')}
              </button>
              <button class="mypos-b mypos-gear" data-tip="Choose which position lines to draw, hide amounts, and set what appears in pictures" aria-label={tl('My position’s settings')} onClick={() => props.settings()}>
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

/** How a kept trailing stop stands, where that is not simply well, in sentences. */
function standing(s: PlannedStop | null): string[] {
  const t = s?.trail;
  if (!t) return [];
  if (t.gone) return [`Your trailing stop has been asleep since ${dayWords(t.goneOn)} because you sold the shares it covered. You will get no alerts until you set it again.`];
  return [
    ...(t.odd ? [`Your trailing stop is on hold because the price was adjusted or moved unusually on ${dayWords(t.odd.day)} (${t.odd.words}).`] : []),
    ...(t.late ? [`Your trailing stop is not being checked: ${t.late}.`] : []),
  ];
}

/** A price adjusted or unusual: what it was is his to say, and until then the stop is on hold. */
function OddPrice(props: { market: string; stop: PlannedStop; onDone?(): void }) {
  const [busy, setBusy] = createSignal(false);
  const odd = () => props.stop.trail!.odd!;
  const say = async (real: boolean) => {
    setBusy(true);
    const wrong = await settleStop(stopKey(props.market, isins()), real);
    setBusy(false);
    if (wrong) toast({ tone: 'warn', title: 'Stop not kept', body: wrong }, 8_000);
    else props.onDone?.();
  };
  return (
    <div class="mypos-warn mypos-odd" role="alert">
      <p>
        <b>{tl('Price adjusted or unusual: check this stop.')}</b> {tlf('On {0}: {1}. It is on hold until you keep it again, and you are reminded each week. Meanwhile only a close under the lower level is told: the one you would have were it an adjustment.', dayWords(odd().day), odd().words)}
      </p>
      <div class="mypos-picks">
        <Show
          when={odd().asks}
          fallback={
            <button class="mypos-b" disabled={busy()} data-tip="Lower your average by the same adjustment the chart made to its earlier prices" onClick={() => void say(false)}>
              {tl('Keep it, adjusted as the chart is')}
            </button>
          }
        >
          <button class="mypos-b" disabled={busy()} data-tip="Lower your average and the earlier closes by the same proportion as the price drop" onClick={() => void say(false)}>
            {tl('It was a split or demerger')}
          </button>
          <button class="mypos-b" disabled={busy()} data-tip="Keep the stop where it is, with no adjustment" onClick={() => void say(true)}>
            {tl('It was a real fall')}
          </button>
        </Show>
      </div>
    </div>
  );
}

/** A small box under the strip that keeps the keyboard, and gives it back with Escape. */
function Pop(props: { label: string; onClose(): void; children: import('solid-js').JSX.Element }) {
  let box!: HTMLDivElement;
  onMount(() => {
    // No taller than the chart leaves room for: the rest is scrolled to.
    const foot = box.closest('.canvasbox')?.getBoundingClientRect().bottom;
    if (foot) box.style.maxHeight = `${Math.max(180, foot - box.getBoundingClientRect().top - 8)}px`;
    box.querySelector<HTMLElement>('input')?.focus({ preventScroll: true });
  });
  return (
    <div
      ref={(el) => leaving((box = el), 90)}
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

/** My stop: a price that stays, or one that trails; one clear choice between them. */
function StopBox(props: MyPositionProps & { hide: boolean; onClose(): void }) {
  const [trails, setTrails] = createSignal((mineOf(props.market).stop ?? mineOf(props.market).asleep)?.trail !== undefined);
  return (
    <Pop label={tl('My stop')} onClose={props.onClose}>
      <div class="mypos-kind" role="radiogroup" aria-label={tl('Kind of stop')}>
        <button role="radio" aria-checked={!trails()} classList={{ on: !trails() }} onClick={() => setTrails(false)}>
          <b>{tl('Fixed')}</b>
          <span>{tl('one price that stays')}</span>
        </button>
        <button role="radio" aria-checked={trails()} classList={{ on: trails() }} onClick={() => setTrails(true)}>
          <b>{tl('Trailing')}</b>
          <span>{tlf('{0}% first, then {1}% under the highest close', mineOf(props.market).stop?.trail?.first ?? TRAIL_FIRST, mineOf(props.market).stop?.trail?.trail ?? TRAIL_UNDER)}</span>
        </button>
      </div>
      <Show when={trails()} fallback={<FixedStop {...props} />}>
        <TrailingStop {...props} />
      </Show>
    </Pop>
  );
}

function TrailingStop(props: MyPositionProps & { hide: boolean; onClose(): void }) {
  const mine = () => mineOf(props.market);
  const p = () => mine().position!;
  const kept = (mine().stop ?? mine().asleep)?.trail;
  const [first, setFirst] = createSignal(String(kept?.first ?? TRAIL_FIRST));
  const [under, setUnder] = createSignal(String(kept?.trail ?? TRAIL_UNDER));
  const [since, setSince] = createSignal(kept?.gone ? '' : (kept?.since ?? ''));
  const [busy, setBusy] = createSignal(false);
  const ok = () => percentOk(num(first())) && percentOk(num(under()));
  const [got] = createResource(
    () => ok() && { first: num(first()), trail: num(under()), since: since() },
    // What it says is what it would do: worked out from the stock's own closes before anything is kept.
    (x) => trailOf(props.market, x.first, x.trail, x.since || undefined).then((v) => v ?? null),
  );
  const seen = () => (got.error || !ok() ? null : (got.latest ?? null));
  const facts = () => (seen() ? stopFacts(p(), seen()!.walk.level, props.last) : null);
  const today = () => new Date(Date.now() + 19_800_000).toISOString().slice(0, 10);
  const byFirst = () => seen()!.walk.level > (seen()!.walk.high?.price ?? 0) * (1 - seen()!.rule.trail / 100) + 0.006;
  const keep = async () => {
    const v = seen();
    if (!v) return;
    setBusy(true);
    const wrong = await planTrail({ market: props.market, rule: v.rule, level: v.walk.level });
    setBusy(false);
    if (wrong) toast({ tone: 'warn', title: 'Stop not saved', body: wrong }, 8_000);
    else props.onClose();
  };
  const now = () => mine().stop?.trail;
  return (
    <>
      <Show when={now()?.odd}>
        <OddPrice market={props.market} stop={mine().stop!} onDone={props.onClose} />
      </Show>
      <Show when={mine().asleep}>
        {(s) => <p class="mypos-warn" role="alert">{tlf('Asleep since {0}: the shares it was for were sold, and it says nothing. Keep it to set it on what you hold now.', dayWords(s().trail!.goneOn))}</p>}
      </Show>
      <Show when={now() && !now()!.odd}>
        <p class={now()!.late ? 'mypos-warn' : 'mypos-note'} role={now()!.late ? 'alert' : undefined}>
          {now()!.checked ? tlf('Checked up to {0}.', dayWords(now()!.checked)) : tl('Not checked yet.')} {now()!.late ? tlf('Not since: {0}.', now()!.late) : ''} {now()!.note ? `${now()!.note[0]!.toUpperCase()}${now()!.note.slice(1)}.` : ''} {now()!.waits ? tl('A message about it is waiting: nothing has taken it yet, and it is tried again.') : ''}
        </p>
      </Show>
      <div class="mypos-row">
        <label>
          {tl('First, % under my average')}
          <input class="box num" inputmode="decimal" value={first()} onInput={(e) => setFirst(e.currentTarget.value)} onKeyDown={(e) => e.key === 'Enter' && void keep()} />
        </label>
        <label>
          {tl('Then, % under highest close')}
          <input class="box num" inputmode="decimal" value={under()} onInput={(e) => setUnder(e.currentTarget.value)} onKeyDown={(e) => e.key === 'Enter' && void keep()} />
        </label>
      </div>
      <Show when={!p().lots.length}>
        <label class="mypos-date">
          {tl('First bought on')}
          <input class="box" type="date" max={today()} value={since() || today()} onChange={(e) => setSince(e.currentTarget.value)} />
          <span class="mypos-note">{tl('Dhan does not say when. The highest close is counted from this day.')}</span>
        </label>
      </Show>
      <Show when={ok()} fallback={<p class="mypos-out">{tl('Each from 1 to 90 percent.')}</p>}>
        <Show when={seen()} fallback={<p class="mypos-out" role="status">{got.error ? tl('Its daily closes could not be read: try again.') : tl('Reading its closes…')}</p>}>
          {(v) => (
            <>
              <p class="mypos-out">
                <b>{tlf('₹{0} for the next close', v().walk.level.toFixed(2))}</b>
                {': '}
                {byFirst() ? tlf('{0}% under your average.', v().rule.first) : tlf('{0}% under the highest close, ₹{1} on {2}.', v().rule.trail, v().walk.high!.price.toFixed(2), dayWords(v().walk.high!.day))}{' '}
                <Show when={!props.hide} fallback={tlf('{0} from your average.', pc(facts()!.fromAvg))}>
                  {facts()!.locks ? tlf('Locks in {0} there ({1}).', rs(facts()!.rs), pc(facts()!.fromAvg)) : tlf('{0} against what you paid ({1}).', rs(facts()!.rs), pc(facts()!.fromAvg))}
                </Show>
              </p>
              <Show when={!now() && v().note}>
                {(n) => <p class="mypos-note">{`${n()[0]!.toUpperCase()}${n().slice(1)}.`}</p>}
              </Show>
              <Show when={v().odd && !now()?.odd && v().odd}>
                {(o) => <p class="mypos-warn">{tlf('On {0} it closed {1}% lower in a day. If that was a split, a demerger or a dividend, the average and the highest close here may be of before it: look at them.', dayWords(o().day), Math.round((1 - o().factor) * 100))}</p>}
              </Show>
              <Show when={v().walk.sold}>
                {(s) => (
                  <p class="mypos-warn" role="alert">
                    {tlf('Already hit: it would have sold on {0} at ₹{1}.', dayWords(s().day), s().price.toFixed(2))}{' '}
                    {v().walk.close?.under ? tl('The last close is under it still.') : tl('The price is back over it: kept now, it waits for the next close under it.')}
                  </p>
                )}
              </Show>
            </>
          )}
        </Show>
      </Show>
      <p class="mypos-note">
        {tl('Decided once a day, on the close. It rises with the highest close and never falls, but for a split or bonus. If you buy more, or sell a part, the first stop follows your new average; past it, only the highest close since your first buy counts.')}{' '}
        <Show when={stopsKept().where === 'server'}>{tl('A dividend of 5% of the price or more takes it down by as much, as that money was paid to you; a smaller one leaves it where it is.')}</Show>
      </p>
      <p class="mypos-note">
        {stopsKept().where === 'browser'
          ? tl('Kept in this browser only: nobody looks at the close for you, and there is no message. Signed in as this server’s owner, there is.')
          : stopsKept().tells === false
            ? tl('When a day closes at or under it, one message comes the ways your alerts do. You have none on: connect one in Settings → Notifications.')
            : tl('When a day closes at or under it, one message comes the ways your alerts do, after 16:30.')}{' '}
        {tl('This is a plan and an alert, not an order: nothing is sent to your broker and nothing is sold.')}
      </p>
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
        <button class="mypos-b primary" disabled={busy() || got.loading || !seen()} onClick={() => void keep()}>
          {tl('Keep')}
        </button>
      </div>
    </>
  );
}

function FixedStop(props: MyPositionProps & { hide: boolean; onClose(): void }) {
  const mine = () => mineOf(props.market);
  const p = () => mine().position!;
  const health = useFeed(() => healthFeed(stockExchange(props.market) === 'BSE' ? 'bse' : 'nse'));
  const fifty = () => health.value()?.get(props.market)?.sma50 ?? null;
  const [typed, setTyped] = createSignal(mine().stop ? mine().stop!.now.toFixed(2) : '');
  /** The stop the box was opened on: what is typed over it is in its terms. */
  const was = mine().stop?.now;
  const [how, setHow] = createSignal(mine().stop?.trail ? 'price' : (mine().stop?.how ?? 'price'));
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
    <>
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
        <button class="mypos-b" classList={{ on: how() === '50-day' }} aria-pressed={how() === '50-day'} disabled={fifty() === null} data-tip="Set the stop at today's 50-day average. It stays at that price and does not follow the average." onClick={() => at(fifty()!, '50-day')}>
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
      <p class="mypos-note">{tl('This is a plan and an alert, not an order. Nothing is sent to your broker, and nothing is sold if the price gets there, which can also open far below it. On the chart: drag its line up or down.')}</p>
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
    </>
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
    return v > 0 ? ifAdded(p(), by() === 'shares' ? { shares: v } : { rupees: v }, num(price()), mine().stop?.trail ? (avg, qty) => trailWith(mine().stop!, p(), avg, qty) : (mine().stop?.now ?? null)) : null;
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
            <dt>{mine().stop?.trail ? tlf('At my trail, ₹{0}', trailWith(mine().stop!, p(), a().avg, a().qty).toFixed(2)) : tl('At my stop')}</dt>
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
