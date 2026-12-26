/**
 * Paper order tickets (lib/trade). Mounted once by the app (lazily): when the
 * rules propose a trade in one-tap confirm mode, its ticket pops up wherever
 * Stonky is open, with a countdown to its expiry, the quantity editable down
 * only, and big Confirm / Reject buttons (Enter / Esc). The manual "New order"
 * ticket, opened from the Trade Plan panel, is shown here too.
 *
 * PAPER only: every order goes to the server's paper broker.
 */
import { createEffect, createMemo, createSignal, For, type JSX, on, onCleanup, Show } from 'solid-js';
import { Dialog } from './Dialog';
import { NAME, regimeReport, scaleOn, sizingRegime } from '../lib/regime';
import { catalog } from '../lib/api';
import { readPref, writePref } from '../lib/prefs';
import { toast } from '../lib/toasts';
import {
  answered,
  api,
  clampQty,
  countdownText,
  liveTickets,
  loadAll,
  loadTickets,
  type ManualOrder,
  manualOrderOf,
  manualTag,
  manualTagNew,
  manualTicket,
  markAnswered,
  mayHavePlaced,
  nseFinder,
  type NseStock,
  orderProblem,
  type OrderKind,
  plan,
  price,
  regimeWords,
  ruleStop,
  rupees,
  secondsLeft,
  setManualTicket,
  settings,
  sizeByRisk,
  symbolFromMarket,
  type Ticket,
  ticketAt,
  tickets,
  valueOf,
  watchTickets,
} from '../lib/trade';

const SOUND_KEY = 'tradeTicketSound';

/** The badge on every trading surface: nothing here reaches a real broker. */
export function PaperBadge() {
  return (
    <span class="tp-paper" data-tip="All trading here is on paper. Orders go to Stonky’s paper broker, never to Dhan.">
      PAPER · no real orders
    </span>
  );
}

/** A yes/no question in plain words before anything that cannot be undone. */
export function Confirm(props: { title: string; body: JSX.Element; yes: string; danger?: boolean; busy?: boolean; error?: string | null; onYes(): void; onClose(): void }) {
  return (
    <Dialog class="narrow tk-confirm" title={props.title} onClose={props.onClose} focus={false}>
      <div class="tk-confirm-body">
        <div class="tk-confirm-text">{props.body}</div>
        <Show when={props.error}>{(e) => <p class="tk-error">{e()}</p>}</Show>
        <div class="tk-actions">
          <button class="tk-btn" onClick={() => props.onClose()}>
            Cancel
          </button>
          <button class="tk-btn" classList={{ 'tk-yes': !props.danger, 'tk-danger': props.danger }} disabled={props.busy} ref={(el) => queueMicrotask(() => el.focus())} onClick={() => props.onYes()}>
            {props.busy ? 'Working…' : props.yes}
          </button>
        </div>
      </div>
    </Dialog>
  );
}

/** What the app mounts: the pop-up for the rules' tickets and the manual ticket. */
export default function TicketHost() {
  onCleanup(watchTickets());
  const [now, setNow] = createSignal(Date.now());
  const tick = setInterval(() => setNow(Date.now()), 500);
  onCleanup(() => clearInterval(tick));
  const live = createMemo(() => liveTickets(tickets(), answered(), now()));
  const current = createMemo(() => live()[0]?.id);
  const [sound, setSound] = createSignal(readPref(SOUND_KEY) === '1');
  const heard = new Set<string>();
  createEffect(
    on(live, (list) => {
      const fresh = list.filter((t) => !heard.has(t.id));
      for (const t of fresh) heard.add(t.id);
      if (fresh.length && sound()) void import('../lib/sounds').then((m) => m.playSound('chime', 0.25));
    }),
  );
  return (
    <>
      {/* Keyed by the ticket's id: a poll brings the same ticket as a new object, and its card must not start over. */}
      <Show when={current()} keyed>
        {(id) => (
          <TicketCard
            ticket={live().find((t) => t.id === id)!}
            queued={live().length - 1}
            now={now()}
            sound={sound()}
            onSound={(on) => {
              setSound(on);
              writePref(SOUND_KEY, on ? '1' : '');
            }}
          />
        )}
      </Show>
      <Show when={manualTicket()} keyed>
        {(m) => <ManualTicket market={m.market} onClose={() => setManualTicket(null)} />}
      </Show>
    </>
  );
}

const typing = (target: EventTarget | null): boolean => target instanceof HTMLElement && (target.tagName === 'INPUT' || target.tagName === 'TEXTAREA' || target.tagName === 'SELECT' || target.isContentEditable);

function TicketCard(props: { ticket: Ticket; queued: number; now: number; sound: boolean; onSound(on: boolean): void }) {
  const t = props.ticket;
  const shownAt = Date.now();
  // "Scale risk by market regime" on: the server sized the ticket by the regime already (its `regime` says so).
  const [qty, setQty] = createSignal(t.qty);
  const [busy, setBusy] = createSignal(false);
  const [error, setError] = createSignal<string | null>(null);
  let qtyBox!: HTMLInputElement;
  const capital = () => valueOf(settings())?.capital ?? (t.riskPct > 0 ? t.riskRs / (t.riskPct / 100) : 0);
  const at = () => ticketAt(t, qty(), capital());
  const left = () => secondsLeft(t.expires, props.now);
  const total = Math.max(1, Math.round((t.expires - t.created) / 1000));

  const answer = async (yes: boolean) => {
    if (busy()) return;
    setBusy(true);
    setError(null);
    const q = clampQty(qtyBox?.value ?? qty(), t.qty);
    const got = yes ? await api.confirm(t.id, q < t.qty ? q : undefined) : await api.reject(t.id);
    setBusy(false);
    if (got.ok || got.trouble.kind === 'not-found') {
      markAnswered(t.id);
      toast(
        got.ok
          ? { tone: 'info', title: yes ? `Paper order sent: ${t.side.toUpperCase()} ${q} ${t.symbol}` : `Ticket rejected: ${t.symbol}`, body: yes ? `Limit ${price(t.entryLimit)}, stop ${price(t.stop)}` : undefined }
          : { tone: 'warn', title: got.trouble.text },
        6_000,
      );
      void loadTickets();
      if (yes) void loadAll();
    } else setError(got.trouble.text);
  };

  // Enter confirms, Esc rejects: only with the ticket focused (or nothing else), never while typing
  // elsewhere, and not in its first moment, so a key meant for something else cannot answer it.
  let card!: HTMLDivElement;
  const key = (e: KeyboardEvent) => {
    const target = e.target as Node | null;
    const ours = !!target && (target === document.body || card.contains(target));
    if (Date.now() - shownAt < 700 || !ours || (typing(e.target) && e.target !== qtyBox)) return;
    if (e.key === 'Enter') {
      e.preventDefault();
      // As the Confirm button: not once the ticket has run out.
      if (left() > 0) void answer(true);
    } else if (e.key === 'Escape') {
      e.preventDefault();
      void answer(false);
    }
  };
  addEventListener('keydown', key);
  onCleanup(() => removeEventListener('keydown', key));

  return (
    <div
      class="tk-pop"
      role="alertdialog"
      tabIndex={-1}
      aria-label={`Order ticket: ${t.side} ${t.symbol}`}
      ref={(el) => {
        card = el;
        // Focused only when nothing else is: a ticket never takes the keys from someone typing.
        queueMicrotask(() => (!document.activeElement || document.activeElement === document.body) && el.focus({ preventScroll: true }));
      }}
    >
      <header class="tk-head">
        <span class="tk-side">{t.side.toUpperCase()}</span>
        <b class="tk-sym">{t.symbol}</b>
        <PaperBadge />
        <span class="spacer" />
        <span class="tk-count" classList={{ warn: left() <= 30, bear: left() <= 10 }} data-tip="Time left to confirm before this ticket expires">
          {countdownText(left())}
        </span>
      </header>
      <div class="tk-timebar">
        <i style={{ width: `${Math.min(100, (left() / total) * 100)}%` }} />
      </div>
      <div class="tk-grid">
        <label class="tk-cell tk-qty" data-tip="You can lower the quantity but not raise it">
          <span>Qty (max {t.qty})</span>
          <input
            ref={qtyBox}
            class="box"
            type="number"
            inputMode="numeric"
            min={1}
            max={t.qty}
            step={1}
            value={qty()}
            onInput={(e) => setQty(clampQty(e.currentTarget.value, t.qty))}
            onBlur={(e) => (e.currentTarget.value = String(qty()))}
          />
        </label>
        <Cell label="Entry limit" value={price(t.entryLimit)} />
        <Cell label="Stop" value={price(t.stop)} tone="bear" />
        <Cell label="SL-limit" value={price(t.slLimit)} tip="The limit price on your stop order. If price gaps past it, an aggressive limit order exits the position." />
        <Cell label="Risk if stopped" value={`${rupees(at().riskRs)} · ${at().riskPct.toFixed(2)}% of capital`} tip="What you lose if the stop is hit" wide />
        <Show when={t.regime}>
          {(r) => (
            <Cell
              label="Market regime"
              value={`${regimeWords(r())}${r().fullQty !== null && r().fullQty !== t.qty ? ` (${t.qty} of ${r().fullQty})` : ''}`}
              tone={r().state === 'up' ? 'bull' : r().state === 'down' ? 'bear' : undefined}
              tip={`Scale risk by market regime is on. In a ${NAME[r().state].toLowerCase()} market, the rules sized this ticket at ${Math.round(r().multiplier * 100)}% of its usual size, as Auto mode does for its own orders. You can still lower it.`}
              wide
            />
          )}
        </Show>
        <Cell label="Notional" value={rupees(at().notional)} tip="Total cost of the shares at the entry limit" />
        <Cell label="RVol" value={t.rvol === null ? '–' : `${t.rvol.toFixed(1)}×`} tone={t.rvol !== null && t.rvol >= 2 ? 'bull' : undefined} />
        <Cell
          label="Product"
          value={t.product === 'mtf' ? 'MTF' : 'MIS'}
          tip={t.product === 'mtf' ? 'This swing stock is on the MTF list, so it is bought with MTF and held overnight' : 'Intraday trade. It is reviewed at 15:00, then moved to MTF or squared off (by 15:15 unless you changed the time).'}
        />
      </div>
      <Show when={t.reason}>
        <p class="tk-reason">{t.reason}</p>
      </Show>
      <Show when={error()}>{(e) => <p class="tk-error">{e()}</p>}</Show>
      <div class="tk-actions">
        <button class="tk-btn tk-reject" disabled={busy()} onClick={() => void answer(false)}>
          Reject <kbd>Esc</kbd>
        </button>
        <button class="tk-btn tk-yes" disabled={busy() || left() === 0} onClick={() => void answer(true)}>
          {busy() ? 'Sending…' : `Confirm ${t.side.toUpperCase()} ${qty()}`} <kbd>Enter</kbd>
        </button>
      </div>
      <footer class="tk-foot">
        <label>
          <input type="checkbox" checked={props.sound} onChange={(e) => props.onSound(e.currentTarget.checked)} /> Sound for new tickets
        </label>
        <Show when={props.queued > 0}>
          <span class="dim">{props.queued} more waiting</span>
        </Show>
      </footer>
    </div>
  );
}

function Cell(props: { label: string; value: string; tone?: string; tip?: string; wide?: boolean }) {
  return (
    <div class="tk-cell" classList={{ 'tk-wide': props.wide }} data-tip={props.tip}>
      <span>{props.label}</span>
      <b class={props.tone ?? ''}>{props.value}</b>
    </div>
  );
}

// ---------------------------------------------------------------- the manual ticket

const KINDS: { id: OrderKind; label: string; tip: string }[] = [
  { id: 'limit', label: 'Limit', tip: 'Buy or sell at this price or better' },
  { id: 'market', label: 'Market', tip: 'Buy or sell now at the best available price' },
  { id: 'sl', label: 'SL', tip: 'Stop-limit: places a limit order once price reaches the trigger' },
  { id: 'slm', label: 'SL-M', tip: 'Stop-market: places a market order once price reaches the trigger' },
];

/** NSE stocks from the catalog, read once. */
let stocks: Promise<NseStock[]> | null = null;
const nseStocks = (): Promise<NseStock[]> =>
  (stocks ??= catalog()
    .then((c) => c.products.filter((p) => p.venue === 'index' && p.symbol.endsWith('_NS') && p.class !== 'index').map((p) => ({ market: p.market, ticker: (p.base || symbolFromMarket(p.market)).toUpperCase(), name: p.name, last: p.lastPrice })))
    .catch(() => {
      stocks = null;
      return [];
    }));

export { nseStocks };

const numOr = (v: string): number | undefined => {
  const n = Number(v);
  return v.trim() !== '' && Number.isFinite(n) ? n : undefined;
};

function ManualTicket(props: { market?: string; onClose(): void }) {
  const [list, setList] = createSignal<(NseStock & { last?: number | null })[]>([]);
  void nseStocks().then(setList);
  const [market, setMarket] = createSignal(props.market ?? '');
  const [query, setQuery] = createSignal(props.market ? symbolFromMarket(props.market) : '');
  const [side, setSide] = createSignal<'buy' | 'sell'>('buy');
  const [kind, setKind] = createSignal<OrderKind>('limit');
  const [product, setProduct] = createSignal<'intraday' | 'mtf'>('intraday');
  const [qty, setQty] = createSignal('');
  const [px, setPx] = createSignal('');
  const [trigger, setTrigger] = createSignal('');
  const [stop, setStop] = createSignal('');
  // The rule stop is filled in for a buy until the owner types one.
  const [stopTyped, setStopTyped] = createSignal(false);
  const [busy, setBusy] = createSignal(false);
  const [error, setError] = createSignal<string | null>(null);
  const [note, setNote] = createSignal<string | null>(null);

  const matches = createMemo(() => {
    const q = query().trim().toUpperCase();
    if (!q || (market() && symbolFromMarket(market()) === q)) return [];
    const starts = list().filter((s) => s.ticker.startsWith(q));
    const named = list().filter((s) => !s.ticker.startsWith(q) && s.name?.toUpperCase().includes(q));
    return [...starts.sort((a, b) => a.ticker.length - b.ticker.length), ...named].slice(0, 8);
  });
  const ltp = () => {
    const m = market();
    const fromPlan = valueOf(plan())?.items.find((i) => i.market === m)?.state.ltp;
    return fromPlan ?? list().find((s) => s.market === m)?.last ?? null;
  };
  const entry = () => (kind() === 'market' ? ltp() ?? undefined : kind() === 'slm' ? numOr(trigger()) : numOr(px()));
  const suggested = () => {
    const s = valueOf(settings());
    const e = entry();
    if (!s || !e || side() !== 'buy') return null;
    const st = valueOf(plan())?.items.find((i) => i.market === market())?.state;
    return ruleStop(s, e, st?.dayLow ?? null, st?.atrDaily ?? null);
  };
  createEffect(() => {
    const v = suggested();
    if (!stopTyped() && v !== null) setStop(String(v));
  });
  const order = (): ManualOrder => manualOrderOf({ market: market(), side: side(), qty: qty(), kind: kind(), product: product(), price: px(), trigger: trigger(), stop: stop() });
  /** The tag of the order last sent: sent again unchanged (no answer came), it keeps it and is placed once. */
  let sentTag: { key: string; tag: string } | null = null;
  /** The last send had no answer (it may have been placed): the next keeps its tag, changed or not. */
  let unsure = false;
  /** The shares Size by risk gave, when the market regime scaled them: sent as such while unchanged. */
  let regimeSized: string | null = null;
  const sized = (mult: number | null) => {
    const s = valueOf(settings());
    const e = entry();
    const st = numOr(stop());
    return s && e && st ? sizeByRisk(s, e, st, side(), mult) : null;
  };
  const useSize = async () => {
    // "Scale risk by market regime" on: the server's regime in force sizes it, as it sizes Auto mode's and the tickets.
    const got = scaleOn() && side() === 'buy' ? await regimeReport() : null;
    const g = got?.kind === 'ok' ? sizingRegime(got.report) : null;
    const mult = g && g.multiplier < 1 ? g.multiplier : null;
    regimeSized = null;
    const z = sized(mult);
    if (!z) return setNote(valueOf(settings()) ? 'Enter a price (or pick a stock with a last price) and a stop first.' : 'The trading rules have not loaded yet.');
    if (z.qty === 0) return setNote(side() === 'buy' ? 'The stop must be below the entry to size a buy.' : 'The stop must be above the entry to size a sell.');
    setQty(String(z.qty));
    const s = valueOf(settings())!;
    const cap = z.capped ? ` — capped at ${s.maxNotionalPct}% of capital` : '';
    if (g && mult !== null) {
      // Sized down by the regime: said so, and sent so (the server keeps the regime with the position).
      regimeSized = String(z.qty);
      setNote(`${regimeWords({ ...g, fullQty: null })}: ${z.qty} shares instead of ${z.full}, risking ${rupees(z.riskRs)}, worth ${rupees(z.notional)}${cap}.`);
    } else {
      setNote(`${z.qty} shares risk ${rupees(z.riskRs)} (${s.riskPct}% of ${rupees(s.capital)}), worth ${rupees(z.notional)}${cap}.`);
    }
  };
  const send = async () => {
    if (busy()) return;
    // A ticker typed in full but not picked from the list counts as picked.
    if (!market() && query().trim()) {
      const m = nseFinder(list())(query().trim());
      if (m) setMarket(m);
    }
    const o = order();
    if (regimeSized !== null && qty() === regimeSized && o.side === 'buy') o.regimeSized = true;
    const problem = orderProblem(o);
    if (problem) return setError(problem);
    sentTag = manualTag(sentTag, o, manualTagNew, unsure);
    o.tag = sentTag.tag;
    setBusy(true);
    setError(null);
    const got = await api.place(o);
    setBusy(false);
    if (!got.ok) {
      // A refusal is an answer (nothing placed); no answer may have been placed.
      unsure = mayHavePlaced(got.trouble);
      return setError(got.trouble.text);
    }
    unsure = false;
    if (got.value.repeat) toast({ tone: 'warn', title: 'Already placed: the earlier paper order was returned', body: `Nothing new was placed. Earlier: ${got.value.message ?? got.value.status}` }, 8_000);
    else toast({ tone: 'info', title: `Paper order sent: ${o.side.toUpperCase()} ${o.qty} ${symbolFromMarket(o.market)}`, body: `${KINDS.find((k) => k.id === o.kind)!.label}${o.price ? ` ${price(o.price)}` : ''}${o.stop ? ` · stop ${price(o.stop)}` : ''}` }, 6_000);
    void loadAll();
    props.onClose();
  };

  return (
    <Dialog class="narrow tk-manual" title="New paper order" onClose={props.onClose} focus={false}>
      <div class="tk-form">
        <PaperBadge />
        <label class="tk-field tk-search">
          <span>Stock (NSE)</span>
          <input
            class="box wide"
            placeholder="Type a symbol, e.g. RELIANCE"
            value={query()}
            ref={(el) => queueMicrotask(() => !props.market && el.focus())}
            onInput={(e) => {
              setQuery(e.currentTarget.value);
              setMarket('');
            }}
            onKeyDown={(e) => {
              // The first match read once: picking its market empties the matches.
              const first = matches()[0];
              if (e.key === 'Enter' && first) {
                setMarket(first.market);
                setQuery(first.ticker);
              }
            }}
          />
          <Show when={matches().length}>
            <div class="tk-matches">
              <For each={matches()}>
                {(s) => (
                  <button
                    onClick={() => {
                      setMarket(s.market);
                      setQuery(s.ticker);
                    }}
                  >
                    <b>{s.ticker}</b> <span class="dim">{s.name ?? ''}</span>
                  </button>
                )}
              </For>
            </div>
          </Show>
          <Show when={market()}>
            <span class="dim tk-hint">
              {symbolFromMarket(market())} · last {price(ltp())}
            </span>
          </Show>
        </label>
        <div class="tk-row">
          <Seg items={[['buy', 'Buy'], ['sell', 'Sell']]} value={side()} onChange={setSide} tone />
          <Seg items={KINDS.map((k) => [k.id, k.label, k.tip])} value={kind()} onChange={setKind} />
          <Seg items={[['intraday', 'MIS', 'Intraday: squared off by your square-off time (15:15 by default) unless moved to MTF'], ['mtf', 'MTF', 'Margin trading facility: held overnight, partly funded by the broker']]} value={product()} onChange={setProduct} />
        </div>
        <div class="tk-row">
          <Show when={kind() === 'limit' || kind() === 'sl'}>
            <Num label="Limit price" value={px()} onInput={setPx} />
          </Show>
          <Show when={kind() === 'sl' || kind() === 'slm'}>
            <Num label="Trigger" value={trigger()} onInput={setTrigger} />
          </Show>
          {/* A paper sell closes what is held: no stop on it. */}
          <Show when={side() === 'buy'}>
          <Num
            label="Stop"
            value={stop()}
            onInput={(v) => {
              setStopTyped(true);
              setStop(v);
            }}
            tip="Required for a buy. A stop order is placed here once the buy fills. It starts at the stop from your trading rules: by default, the lowest of today’s low, 1% below entry and 0.5 × daily ATR below entry. You can change it."
          />
          </Show>
        </div>
        <div class="tk-row">
          <Num label="Quantity" value={qty()} onInput={setQty} step={1} />
          <button class="tk-btn tk-size" onClick={useSize} data-tip="Set the quantity so that a stop-out loses your risk per trade (Settings → Trading rules). It is capped by your largest position size.">
            Size by risk
          </button>
        </div>
        <Show when={note()}>{(n) => <p class="tk-hint">{n()}</p>}</Show>
        <Show when={error()}>{(e) => <p class="tk-error">{e()}</p>}</Show>
        <div class="tk-actions">
          <button class="tk-btn" onClick={() => props.onClose()}>
            Cancel
          </button>
          <button class="tk-btn" classList={{ 'tk-yes': side() === 'buy', 'tk-danger': side() === 'sell' }} disabled={busy()} onClick={() => void send()}>
            {busy() ? 'Sending…' : `Place paper ${side()} order`}
          </button>
        </div>
      </div>
    </Dialog>
  );
}

function Seg<T extends string>(props: { items: [T, string, string?][]; value: T; onChange(v: T): void; tone?: boolean }) {
  return (
    <div class="tk-seg" role="radiogroup">
      <For each={props.items}>
        {([id, label, tip]) => (
          <button role="radio" aria-checked={props.value === id} classList={{ on: props.value === id, [`tk-${id}`]: !!props.tone }} data-tip={tip} onClick={() => props.onChange(id)}>
            {label}
          </button>
        )}
      </For>
    </div>
  );
}

function Num(props: { label: string; value: string; onInput(v: string): void; step?: number; tip?: string }) {
  return (
    <label class="tk-field" data-tip={props.tip}>
      <span>{props.label}</span>
      <input class="box" type="number" inputMode="decimal" min={0} step={props.step ?? 0.05} value={props.value} onInput={(e) => props.onInput(e.currentTarget.value)} />
    </label>
  );
}
