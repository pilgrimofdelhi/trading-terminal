/**
 * Trading from the chart, TradingView's way (docs/brokers/order-fields.md):
 *
 * - `QuickTrade`: SELL and BUY at the chart's top left, under the symbol, with
 *   the bid and ask (the spread between) where the server streams NSE's book,
 *   else the last price. Either opens the order ticket. Shift+S / Shift+B too.
 * - `TicketDock`: the order ticket docked over the chart's right side: side,
 *   broker (Paper now; Dhan and Zerodha shown with their own fields, placing
 *   disabled until Phase E), type, price and trigger with tick steppers,
 *   quantity with size-by-risk, product (MTF with its leverage), validity,
 *   stop-loss and target with their distance and R:R, margin and charges, and
 *   a confirmation. Its entry, stop-loss and target are lines on the chart,
 *   dragged to set them (trade/paper-lines).
 * - `PaperLineX`: the × on a working paper order's line, to cancel it.
 *
 * PAPER only: every order goes to `/api/trade/orders`, the paper broker.
 * Loaded with the first NSE stock chart that shows the buttons.
 */
import { createEffect, createMemo, createSignal, For, type JSX, on, onCleanup, Show, untrack } from 'solid-js';
import './chart-trade.css';
import { Confirm } from '../components/OrderTicket';
import { fetchBook } from '../lib/nse-depth';
import { authHeaders, session } from '../lib/owner';
import { circuitOf, type CircuitAnswer } from '../lib/stock-info';
import { loadMtf, mtfOf } from '../lib/mtf';
import { sessionAt } from '../lib/market-clock';
import { toast } from '../lib/toasts';
import {
  BROKER_WORDS,
  BROKERS,
  CAPS,
  chargesOf,
  distance,
  entryOf,
  freshTicket,
  instrumentOf,
  levelAt,
  marginOf,
  needsPrice,
  needsTrigger,
  onTick,
  orderOf,
  orderProblems,
  type OrderType,
  type Product,
  qtyForRisk,
  riskReward,
  type Side,
  summary,
  symbolOfMarket,
  ticketLines,
  type TicketSeed,
  type TicketState,
  toPaper,
  withLine,
  withType,
} from '../lib/order-model';
import { api, type InstrumentFacts, type Risk, type TradeSettings } from '../lib/trade';
import { cancelLine, refreshBook, setTicketDraft, watchBook } from './paper-lines';

const inr = (v: number | null | undefined, digits = 2): string => (v == null || !Number.isFinite(v) ? '–' : v.toLocaleString('en-IN', { minimumFractionDigits: digits, maximumFractionDigits: digits }));
const num = (s: string): number | null => {
  const n = Number(s);
  return s.trim() !== '' && Number.isFinite(n) ? n : null;
};

// ---------------------------------------------------------------- the quick buttons

/** The best bid and ask of an NSE stock, from the server's book (the owner's), every 3 s while shown; null without one. */
function useQuote(market: () => string): () => { bid: number; ask: number } | null {
  const [quote, setQuote] = createSignal<{ market: string; bid: number; ask: number } | null>(null);
  createEffect(() => {
    const m = market();
    setQuote(null);
    if (!session()) return;
    let stop = false;
    let misses = 0;
    const ask = async () => {
      const b = await fetchBook(m, authHeaders());
      if (stop) return;
      if (typeof b === 'string') {
        misses++;
        return;
      }
      const bid = b.ladder.bids[0]?.price;
      const offer = b.ladder.asks[0]?.price;
      if (bid && offer && offer >= bid) setQuote({ market: m, bid, ask: offer });
    };
    void ask();
    const t = setInterval(() => {
      // No book on the server (signed out, not the owner, no Dhan): stop asking after a few.
      if (misses < 3 && !document.hidden && sessionAt(Date.now()).state === 'open') void ask();
    }, 3_000);
    onCleanup(() => {
      stop = true;
      clearInterval(t);
    });
  });
  return () => {
    const q = quote();
    return q && q.market === market() ? { bid: q.bid, ask: q.ask } : null;
  };
}

/** SELL · spread · BUY, at the top left of a stock's chart. */
export function QuickTrade(props: { market: string; last: number | null; onOpen(side: Side): void }) {
  onCleanup(watchBook());
  const quote = useQuote(() => props.market);
  const bid = () => quote()?.bid ?? props.last;
  const ask = () => quote()?.ask ?? props.last;
  const spread = () => {
    const q = quote();
    return q ? q.ask - q.bid : null;
  };
  return (
    <div class="ct-quick" onPointerDown={(e) => e.stopPropagation()} onDblClick={(e) => e.stopPropagation()}>
      <button class="ct-q ct-q-sell" data-tip={`Sell ${symbolOfMarket(props.market)} on paper (Shift+S): opens the order ticket`} aria-label="Sell" onClick={() => props.onOpen('sell')}>
        <span class="ct-q-word">SELL</span>
        <span class="num">{inr(bid())}</span>
      </button>
      <Show when={spread() !== null}>
        <span class="ct-q-spread num" data-tip="The spread: best ask less best bid, from NSE’s book">
          {inr(spread())}
        </span>
      </Show>
      <button class="ct-q ct-q-buy" data-tip={`Buy ${symbolOfMarket(props.market)} on paper (Shift+B): opens the order ticket`} aria-label="Buy" onClick={() => props.onOpen('buy')}>
        <span class="ct-q-word">BUY</span>
        <span class="num">{inr(ask())}</span>
      </button>
    </div>
  );
}

// ---------------------------------------------------------------- the chart's menu

/** The chart's right-click menu on a stock: a paper order at that price. */
export function TradeMenu(props: { at: number; pick(side: Side, type: 'limit' | 'stop'): void }) {
  const items: [Side, 'limit' | 'stop', string][] = [
    ['buy', 'limit', 'Buy limit at'],
    ['sell', 'limit', 'Sell limit at'],
    ['buy', 'stop', 'Buy stop at'],
  ];
  return (
    <>
      <For each={items}>
        {([side, type, words]) => (
          <button onClick={() => props.pick(side, type)}>
            {`${words} ${inr(onTick(props.at))}`}
            <span class="dim">paper</span>
          </button>
        )}
      </For>
      <hr />
    </>
  );
}

// ---------------------------------------------------------------- the × on an order line

/** A working paper order's ×, beside its line's label at the right. */
export function PaperLineX(props: { style: Record<string, string | number | boolean>; label: string | null; y: number; right: number; onEnter(): void; onLeave(): void }) {
  return (
    <div class="ct-x" style={{ top: `${props.y + 3}px`, right: `${props.right}px` }} onPointerEnter={props.onEnter} onPointerLeave={props.onLeave} onPointerDown={(e) => e.stopPropagation()}>
      <button aria-label="Cancel this paper order" data-tip="Cancel this paper order (drag its line to move it)" onClick={() => void cancelLine(props.style, props.label)}>
        ×
      </button>
    </div>
  );
}

// ---------------------------------------------------------------- the ticket

const TYPES: { id: OrderType; label: string; tip: string }[] = [
  { id: 'market', label: 'Market', tip: 'At the best price now' },
  { id: 'limit', label: 'Limit', tip: 'At this price or better' },
  { id: 'stop', label: 'Stop', tip: 'A market order once the trigger trades (SL-M)' },
  { id: 'stopLimit', label: 'Stop-limit', tip: 'A limit order once the trigger trades (SL)' },
];
const PRODUCTS: { id: Product; label: string; tip: string }[] = [
  { id: 'intraday', label: 'Intraday', tip: 'Squared off by the day’s square-off (Dhan INTRADAY, Kite MIS)' },
  { id: 'delivery', label: 'Delivery', tip: 'Kept as shares, paid in full (CNC)' },
  { id: 'mtf', label: 'MTF', tip: 'Kept overnight with the broker funding part of it (margin trading facility)' },
];

export function TicketDock(props: { chartId: string; market: string; last: number | null; seed: TicketSeed & { n: number }; right: number; narrow: boolean; onClose(): void }) {
  onCleanup(watchBook());
  const symbol = () => symbolOfMarket(props.market);
  const [facts, setFacts] = createSignal<InstrumentFacts | null>(null);
  const [rules, setRules] = createSignal<TradeSettings | null>(null);
  const [risk, setRisk] = createSignal<Risk | null>(null);
  const [circuit, setCircuit] = createSignal<CircuitAnswer | null>(null);
  const [mtfList, setMtfList] = createSignal<{ on: boolean; leverage: number | null } | null>(null);
  const [problem, setProblem] = createSignal<string | null>(null);
  void api.instrument(props.market).then((r) => (r.ok ? setFacts(r.value) : setProblem(r.trouble.text)));
  void api.settings().then((r) => r.ok && setRules(r.value));
  void api.risk().then((r) => r.ok && setRisk(r.value));
  void circuitOf(props.market, authHeaders()).then(setCircuit);
  void loadMtf()
    .then((l) => setMtfList(mtfOf(l, props.market)))
    .catch(() => null);

  const tick = () => facts()?.tick ?? 0.05;
  const last = () => props.last ?? facts()?.last ?? null;
  const [t, setT] = createSignal<TicketState>(freshTicket(props.seed, untrack(last), 0.05, 1));
  const set = (patch: Partial<TicketState>) => setT((x) => ({ ...x, ...patch }));
  // Another BUY/SELL click, or a menu's "Buy limit at", while open: its side, type and price.
  createEffect(
    on(
      () => props.seed.n,
      () => {
        const s = props.seed;
        const fresh = freshTicket(s, untrack(last), untrack(tick), untrack(rules)?.minStopPct ?? 1);
        setT((x) => ({ ...fresh, qty: x.qty, tag: x.tag, broker: x.broker, product: s.side === x.side ? x.product : fresh.product }));
      },
      { defer: true },
    ),
  );
  // The rules' stop distance once they load, while the stop is the one filled in.
  createEffect(
    on(rules, (r) => {
      if (!r) return;
      const x = untrack(t);
      const e = entryOf(x, untrack(last));
      if (x.side === 'buy' && e !== null) set({ stopLoss: levelAt(e, r.minStopPct, true, untrack(tick)), target: levelAt(e, r.minStopPct * 2, false, untrack(tick)) });
    }),
  );
  // The stock's own tick once known: the prices filled in are put on it.
  createEffect(
    on(facts, (f) => {
      if (!f) return;
      const r = (v: number | null) => (v === null ? null : onTick(v, f.tick));
      setT((x) => ({ ...x, price: r(x.price), trigger: r(x.trigger), stopLoss: x.stopLoss === null ? null : onTick(x.stopLoss, f.tick, 'down'), target: x.target === null ? null : onTick(x.target, f.tick, 'up') }));
    }),
  );
  // A sell closes what is held: its product the one with shares.
  createEffect(
    on(facts, (f) => {
      if (!f || untrack(t).side !== 'sell') return;
      const p: Product = f.sellable.intraday > 0 ? 'intraday' : f.sellable.mtf > 0 ? 'mtf' : 'delivery';
      set({ product: p, qty: untrack(t).qty ?? (f.sellable[p === 'delivery' ? 'cnc' : p] || null) });
    }),
  );

  const instrument = () => instrumentOf(props.market, tick());
  const order = () => orderOf(t(), instrument());
  const mtf = () => (facts() ? facts()!.mtf : mtfList() ? { eligible: mtfList()!.on, leverage: mtfList()!.leverage } : { eligible: false, leverage: null });
  const now = () => ({ last: last(), lower: circuit()?.lower ?? null, upper: circuit()?.upper ?? null, mtf: mtf().eligible, open: facts()?.open ?? sessionAt(Date.now()).state === 'open' });
  const problems = createMemo(() => orderProblems(order(), now()));
  const entry = () => entryOf(t(), last());
  const rr = () => riskReward(t().side, entry(), t().stopOn ? t().stopLoss : null, t().targetOn ? t().target : null);
  const notional = () => (entry() ?? 0) * (t().qty ?? 0);
  const margin = () => marginOf(t().product, notional(), mtf().leverage, facts()?.misLeverage ?? 5);
  const charges = () => chargesOf(t().side, t().product, t().qty ?? 0, entry() ?? 0);
  const caps = () => CAPS[t().broker];

  // The ticket's lines on the chart, and a drag on them back into the fields.
  createEffect(() => {
    const lines = ticketLines(t(), last());
    setTicketDraft(props.chartId, { market: props.market, lines, move: (field, price) => setT((x) => withLine(x, field, price, untrack(tick))) });
  });
  onCleanup(() => setTicketDraft(props.chartId, null));

  // Size by risk: Trade Plan's risk per trade, or rupees typed here.
  const [riskMode, setRiskMode] = createSignal<'pct' | 'rs'>('pct');
  const [riskText, setRiskText] = createSignal('');
  const riskRs = () => {
    const r = rules();
    const typed = num(riskText());
    if (riskMode() === 'rs') return typed ?? 0;
    const pct = typed ?? r?.riskPct ?? 0.5;
    return ((r?.capital ?? risk()?.capital ?? 0) * pct) / 100;
  };
  const sizeNote = () => {
    if (!t().stopOn || t().stopLoss === null) return 'Set a stop-loss to size by risk';
    const q = qtyForRisk({ side: t().side, entry: entry(), stop: t().stopLoss, capital: rules()?.capital ?? 0, riskRs: riskRs(), maxNotionalPct: rules()?.maxNotionalPct });
    return q.qty > 0 ? `${q.qty} shares risk ₹${inr(riskRs(), 0)}${q.capped ? ' (capped by the largest position)' : ''}` : 'The stop-loss must be on the losing side of the entry';
  };
  // A buy's quantity sized by risk to its stop-loss once the rules are in, until one is typed.
  createEffect(() => {
    const x = t();
    if (x.qty !== null || x.side !== 'buy' || !rules() || !x.stopOn || x.stopLoss === null) return;
    const q = qtyForRisk({ side: 'buy', entry: untrack(entry), stop: x.stopLoss, capital: rules()!.capital, riskRs: untrack(riskRs), maxNotionalPct: rules()!.maxNotionalPct });
    if (q.qty > 0) set({ qty: q.qty });
  });
  const applySize = () => {
    const q = qtyForRisk({ side: t().side, entry: entry(), stop: t().stopLoss, capital: rules()?.capital ?? 0, riskRs: riskRs(), maxNotionalPct: rules()?.maxNotionalPct });
    if (q.qty > 0) set({ qty: q.qty });
  };

  const [asking, setAsking] = createSignal(false);
  const [busy, setBusy] = createSignal(false);
  const [sendError, setSendError] = createSignal<string | null>(null);
  const ready = () => problems().length === 0;
  const place = async () => {
    setBusy(true);
    setSendError(null);
    const o = toPaper(order());
    const got = await api.place(o);
    setBusy(false);
    if (!got.ok) return setSendError(got.trouble.text);
    setAsking(false);
    const st = got.value.status;
    toast({ tone: st === 'cancelled' ? 'warn' : 'info', title: `Paper ${t().side} ${st === 'filled' ? 'filled' : st === 'cancelled' ? 'cancelled' : 'placed'}: ${t().qty} ${symbol()}`, body: got.value.message ?? summary(t(), symbol(), last()) }, 6_000);
    void refreshBook();
    props.onClose();
  };

  const onKey = (e: KeyboardEvent) => {
    if (e.key === 'Escape' && !asking()) {
      e.stopPropagation();
      props.onClose();
    }
    if (e.key === 'Enter' && !(e.target instanceof HTMLButtonElement) && ready() && caps().enabled) {
      e.preventDefault();
      setAsking(true);
    }
  };

  const side = () => t().side;
  return (
    <aside class="ct-dock" style={{ right: `${Math.max(0, props.right)}px` }} classList={{ narrow: props.narrow, sell: side() === 'sell' }} aria-label={`Order ticket: ${symbol()}`} onPointerDown={(e) => e.stopPropagation()} onWheel={(e) => e.stopPropagation()} onKeyDown={onKey} onContextMenu={(e) => e.stopPropagation()}>
      <header class="ct-head">
        <b>{symbol()}</b>
        <span class="dim">Order ticket</span>
        <button class="ct-close" aria-label="Close the order ticket" data-tip="Close (Esc)" onClick={() => props.onClose()}>
          ×
        </button>
      </header>
      <div class="ct-body">
        <div class="ct-banner" role="note">
          <b>PAPER</b> — no real order. {caps().enabled ? 'Placed on Stonky’s paper broker.' : caps().why}
        </div>
        <Show when={problem()}>{(p) => <p class="ct-error">{p()}</p>}</Show>

        <div class="ct-sides" role="radiogroup" aria-label="Side">
          <button role="radio" aria-checked={side() === 'sell'} class="ct-side ct-side-sell" classList={{ on: side() === 'sell' }} onClick={() => side() !== 'sell' && setT(freshTicket({ side: 'sell', type: t().type, price: entry() ?? undefined }, last(), tick(), rules()?.minStopPct ?? 1))}>
            <span>Sell</span>
            <span class="num">{inr(last())}</span>
          </button>
          <button role="radio" aria-checked={side() === 'buy'} class="ct-side ct-side-buy" classList={{ on: side() === 'buy' }} onClick={() => side() !== 'buy' && setT(freshTicket({ side: 'buy', type: t().type, price: entry() ?? undefined }, last(), tick(), rules()?.minStopPct ?? 1))}>
            <span>Buy</span>
            <span class="num">{inr(last())}</span>
          </button>
        </div>

        <Field label="Broker">
          <div class="ct-seg" role="radiogroup" aria-label="Broker">
            <For each={BROKERS}>
              {(b) => (
                <button role="radio" aria-checked={t().broker === b.id} classList={{ on: t().broker === b.id, later: !b.enabled }} data-tip={b.enabled ? 'Stonky’s paper broker: no money moves' : `${b.why} Pick it to see its own fields.`} onClick={() => set({ broker: b.id })}>
                  {b.label}
                  <Show when={!b.enabled}>
                    <small> · later</small>
                  </Show>
                </button>
              )}
            </For>
          </div>
        </Field>

        <div class="ct-seg ct-types" role="tablist" aria-label="Order type">
          <For each={TYPES}>
            {(k) => (
              <button role="tab" aria-selected={t().type === k.id} classList={{ on: t().type === k.id }} data-tip={`${k.tip}${t().broker !== 'paper' ? ` · ${BROKER_WORDS[t().broker as 'dhan' | 'zerodha'].type[k.id]}` : ''}`} onClick={() => setT((x) => withType(x, k.id, last(), tick()))}>
                {k.label}
              </button>
            )}
          </For>
        </div>

        <Show when={needsTrigger(t().type)}>
          <Stepper label="Trigger" value={t().trigger} tick={tick()} onChange={(v) => set({ trigger: v })} />
        </Show>
        <Show when={needsPrice(t().type)}>
          <Stepper label={t().type === 'limit' ? 'Limit price' : 'Limit price after the trigger'} value={t().price} tick={tick()} onChange={(v) => set({ price: v })} />
        </Show>
        <Show when={t().type === 'market'}>
          <p class="ct-hint">At the best price now{last() !== null ? ` (last ₹${inr(last())})` : ''}.</p>
        </Show>

        <Stepper label="Quantity" value={t().qty} tick={1} whole onChange={(v) => set({ qty: v === null ? null : Math.max(0, Math.round(v)) })} />
        <Show when={side() === 'sell' && facts()}>
          {(f) => (
            <p class="ct-hint">
              Paper sells close what is held: {f().sellable.intraday} intraday · {f().sellable.cnc} delivery · {f().sellable.mtf} MTF can be sold{f().managed ? '; the managed position is exited from Positions' : ''}.
            </p>
          )}
        </Show>
        <Show when={side() === 'buy'}>
          <div class="ct-risk">
            <span class="ct-label">Size by risk</span>
            <div class="ct-risk-row">
              <input class="box num" inputMode="decimal" aria-label={riskMode() === 'pct' ? 'Risk, percent of capital' : 'Risk, rupees'} placeholder={riskMode() === 'pct' ? String(rules()?.riskPct ?? 0.5) : String(Math.round(riskRs()))} value={riskText()} onInput={(e) => setRiskText(e.currentTarget.value)} />
              <div class="ct-seg ct-mini" role="radiogroup" aria-label="Risk in">
                <button role="radio" aria-checked={riskMode() === 'pct'} classList={{ on: riskMode() === 'pct' }} onClick={() => setRiskMode('pct')}>
                  %
                </button>
                <button role="radio" aria-checked={riskMode() === 'rs'} classList={{ on: riskMode() === 'rs' }} onClick={() => setRiskMode('rs')}>
                  ₹
                </button>
              </div>
              <button class="ct-btn" data-tip="Shares so the stop-loss loses this much (Trade Plan's risk per trade by default), capped by the largest position" onClick={applySize}>
                Use
              </button>
            </div>
            <span class="ct-hint">{sizeNote()}</span>
          </div>
        </Show>

        <Field label="Product">
          <div class="ct-seg" role="radiogroup" aria-label="Product">
            <For each={PRODUCTS}>
              {(p) => (
                <button
                  role="radio"
                  aria-checked={t().product === p.id}
                  classList={{ on: t().product === p.id }}
                  disabled={p.id === 'mtf' && !mtf().eligible}
                  data-tip={p.id === 'mtf' && !mtf().eligible ? 'Not on the MTF list' : `${p.tip}${t().broker !== 'paper' ? ` · ${BROKER_WORDS[t().broker as 'dhan' | 'zerodha'].product[p.id]}` : ''}`}
                  onClick={() => set({ product: p.id, ...(p.id === 'delivery' && side() === 'buy' && t().broker === 'paper' ? { stopOn: false, targetOn: false } : side() === 'buy' && t().product === 'delivery' ? { stopOn: true, targetOn: true } : {}) })}
                >
                  {p.label}
                  <Show when={p.id === 'mtf' && mtf().eligible && mtf().leverage}>
                    <small class="ct-badge">{`${Math.round(mtf().leverage! * 10) / 10}×`}</small>
                  </Show>
                </button>
              )}
            </For>
          </div>
        </Field>

        <Field label="Validity">
          <div class="ct-seg" role="radiogroup" aria-label="Validity">
            <button role="radio" aria-checked={t().validity === 'day'} classList={{ on: t().validity === 'day' }} data-tip="Works until the day’s close" onClick={() => set({ validity: 'day' })}>
              Day
            </button>
            <button role="radio" aria-checked={t().validity === 'ioc'} classList={{ on: t().validity === 'ioc' }} disabled={needsTrigger(t().type)} data-tip="Immediate or cancel: what does not fill at once is cancelled (market and limit orders)" onClick={() => set({ validity: 'ioc' })}>
              IOC
            </button>
          </div>
        </Field>

        <Show when={side() === 'buy' || t().broker !== 'paper'}>
          <Bracket
            label="Stop-loss"
            tone="sl"
            on={t().stopOn}
            value={t().stopLoss}
            entry={entry()}
            qty={t().qty}
            tick={tick()}
            below={side() === 'buy'}
            required={caps().stopRequired && side() === 'buy' && t().product !== 'delivery'}
            onToggle={(v) => set({ stopOn: v })}
            onChange={(v) => set({ stopLoss: v })}
          />
          <Bracket label="Take-profit" tone="tp" on={t().targetOn} value={t().target} entry={entry()} qty={t().qty} tick={tick()} below={side() !== 'buy'} onToggle={(v) => set({ targetOn: v })} onChange={(v) => set({ target: v })} />
          <Show when={rr().rr !== null}>
            <p class="ct-rr">
              Risk : reward <b class="num">1 : {rr().rr!.toFixed(2)}</b>
            </p>
          </Show>
        </Show>

        <details class="ct-more">
          <summary>More: disclosed qty, AMO, tag{t().broker !== 'paper' ? `, ${CAPS[t().broker].label}’s own` : ''}</summary>
          <Stepper label="Disclosed qty" value={t().disclosedQty} tick={1} whole onChange={(v) => set({ disclosedQty: v })} tip={`Shown in the book; at least ${caps().minDisclosedPct}% of the qty${t().broker === 'paper' ? ' (the paper broker has no book: checked only)' : ''}`} />
          <label class="ct-check" data-tip={caps().amo ? 'After-market order: sent at the next open' : 'The paper broker takes orders in the session only'}>
            <input type="checkbox" checked={t().amo} disabled={!caps().amo} onChange={(e) => set({ amo: e.currentTarget.checked })} />
            <span>After-market order (AMO)</span>
          </label>
          <p class="ct-hint">
            Tag <code>{t().tag}</code>: one per ticket, so a double click places one order.
          </p>
          <Show when={t().broker === 'dhan'}>
            <div class="ct-extras">
              <span class="ct-label">Dhan only</span>
              <label class="ct-field">
                <span>AMO time</span>
                <select class="box" value={t().extras.dhan.amoTime ?? 'OPEN'} disabled={!t().amo} onChange={(e) => set({ extras: { ...t().extras, dhan: { ...t().extras.dhan, amoTime: e.currentTarget.value as 'OPEN' } } })}>
                  <option value="PRE_OPEN">Pre-open</option>
                  <option value="OPEN">At the open</option>
                  <option value="OPEN_30">30 min after</option>
                  <option value="OPEN_60">60 min after</option>
                </select>
              </label>
              <Stepper label="Trailing jump ₹ (super order)" value={t().extras.dhan.trailingJump ?? null} tick={tick()} onChange={(v) => set({ extras: { ...t().extras, dhan: { ...t().extras.dhan, trailingJump: v ?? undefined } } })} />
            </div>
          </Show>
          <Show when={t().broker === 'zerodha'}>
            <div class="ct-extras">
              <span class="ct-label">Zerodha only</span>
              <Stepper label="Iceberg legs" value={t().extras.kite.icebergLegs ?? null} tick={1} whole onChange={(v) => set({ extras: { ...t().extras, kite: { ...t().extras.kite, icebergLegs: v ?? undefined } } })} />
              <Stepper label="TTL minutes" value={t().extras.kite.validityTtl ?? null} tick={1} whole onChange={(v) => set({ extras: { ...t().extras, kite: { ...t().extras.kite, validityTtl: v ?? undefined } } })} />
              <Stepper label="Market protection %" value={t().extras.kite.marketProtection ?? null} tick={1} whole onChange={(v) => set({ extras: { ...t().extras, kite: { ...t().extras.kite, marketProtection: v ?? undefined } } })} tip="-1: automatic" />
            </div>
          </Show>
        </details>

        <dl class="ct-figs">
          <Fig label="Value" value={`₹${inr(notional())}`} />
          <Fig label="Margin" value={`₹${inr(margin())}`} tip={t().product === 'intraday' ? `Intraday at ${facts()?.misLeverage ?? 5}×` : t().product === 'mtf' ? `MTF at ${mtf().leverage ?? 4}×` : 'Delivery: paid in full'} />
          <Fig label="Available" value={risk()?.paper ? `₹${inr(risk()!.paper!.available)}` : '–'} tip="The paper account’s money free for new orders" />
          <Show when={rr().risk !== null && t().qty}>
            <Fig label="Risk" value={`₹${inr((rr().risk ?? 0) * (t().qty ?? 0))}${rules()?.capital ? ` · ${(((rr().risk ?? 0) * (t().qty ?? 0)) / rules()!.capital * 100).toFixed(2)}%` : ''}`} tone="bear" />
          </Show>
          <Show when={rr().reward !== null && t().qty}>
            <Fig label="Reward" value={`₹${inr((rr().reward ?? 0) * (t().qty ?? 0))}`} tone="bull" />
          </Show>
          <Fig label="Charges" value={`≈ ₹${inr(charges().total)}`} tip={`This order: brokerage ₹${inr(charges().brokerage)}, STT ₹${inr(charges().stt)}, exchange ₹${inr(charges().exchange)}, GST ₹${inr(charges().gst)}, stamp ₹${inr(charges().stamp)} (the journal's estimate)`} />
        </dl>

      </div>
      <footer class="ct-foot">
        <Show when={problems()[0]}>{(p) => <p class="ct-error">{p()}</p>}</Show>
        <button class="ct-go" classList={{ sell: side() === 'sell' }} disabled={!ready()} onClick={() => setAsking(true)}>
          {caps().enabled ? `${side() === 'buy' ? 'Buy' : 'Sell'} ${t().qty ?? 0} ${symbol()}${t().type === 'market' ? ' at market' : t().type === 'limit' ? ` @ ${inr(t().price)}` : ''}` : `${CAPS[t().broker].label}: not yet (Phase E)`}
        </button>
      </footer>
      <Show when={asking()}>
        <Confirm
          title={`Paper ${side()} — no real order`}
          body={
            <>
              <p>
                <b>{summary(t(), symbol(), last())}</b>
              </p>
              <p class="dim">
                Value ₹{inr(notional())} · margin ₹{inr(margin())} · charges ≈ ₹{inr(charges().total)}
                {rr().rr !== null ? ` · R:R 1:${rr().rr!.toFixed(2)}` : ''}. It goes to Stonky’s paper broker, never to Dhan or Zerodha.
              </p>
            </>
          }
          yes={`Place paper ${side()}`}
          danger={side() === 'sell'}
          busy={busy()}
          error={sendError()}
          onYes={() => void place()}
          onClose={() => {
            setAsking(false);
            setSendError(null);
          }}
        />
      </Show>
    </aside>
  );
}

function Field(props: { label: string; children: JSX.Element }) {
  return (
    <div class="ct-row">
      <span class="ct-label">{props.label}</span>
      {props.children}
    </div>
  );
}

function Fig(props: { label: string; value: string; tip?: string; tone?: 'bull' | 'bear' }) {
  return (
    <div class="ct-fig" data-tip={props.tip}>
      <dt>{props.label}</dt>
      <dd class="num" classList={{ [`ct-${props.tone}`]: !!props.tone }}>
        {props.value}
      </dd>
    </div>
  );
}

/** A number with − and + a tick either side. */
function Stepper(props: { label: string; value: number | null; tick: number; whole?: boolean; tip?: string; onChange(v: number | null): void }) {
  const step = (d: number) => {
    const v = props.value ?? 0;
    const next = props.whole ? Math.max(0, Math.round(v + d)) : onTick(v + d * props.tick, props.tick);
    props.onChange(next > 0 || props.whole ? next : null);
  };
  const shown = () => (props.value === null ? '' : props.whole ? String(props.value) : props.value.toFixed(2));
  return (
    <label class="ct-field" data-tip={props.tip}>
      <span>{props.label}</span>
      <div class="ct-stepper">
        <button type="button" aria-label={`${props.label}: less`} onClick={(e) => (e.preventDefault(), step(-1))}>
          −
        </button>
        <input class="box num" inputMode="decimal" value={shown()} onChange={(e) => props.onChange(num(e.currentTarget.value))} />
        <button type="button" aria-label={`${props.label}: more`} onClick={(e) => (e.preventDefault(), step(1))}>
          +
        </button>
      </div>
    </label>
  );
}

/** A stop-loss or a take-profit: on or off, its price, and its distance in rupees and percent (typed either way). */
function Bracket(props: { label: string; tone: 'sl' | 'tp'; on: boolean; value: number | null; entry: number | null; qty: number | null; tick: number; below: boolean; required?: boolean; onToggle(v: boolean): void; onChange(v: number | null): void }) {
  const d = () => (props.value !== null && props.entry !== null ? distance(props.entry, props.value) : null);
  const setPct = (pct: number | null) => {
    if (pct === null || props.entry === null || !(pct > 0)) return;
    props.onChange(levelAt(props.entry, pct, props.below, props.tick));
  };
  return (
    <div class={`ct-bracket ct-${props.tone}`} classList={{ off: !props.on }}>
      <label class="ct-check">
        <input type="checkbox" checked={props.on} disabled={props.required && props.on} onChange={(e) => props.onToggle(e.currentTarget.checked)} />
        <span>
          {props.label}
          {props.required ? ' (required)' : ''}
        </span>
      </label>
      <Show when={props.on}>
        <Stepper label="Price" value={props.value} tick={props.tick} onChange={props.onChange} />
        <div class="ct-dist">
          <label class="ct-field">
            <span>%</span>
            <input class="box num" inputMode="decimal" aria-label={`${props.label}: percent from the entry`} value={d() ? d()!.pct.toFixed(2) : ''} onChange={(e) => setPct(num(e.currentTarget.value))} />
          </label>
          <span class="ct-hint num">
            {d() ? `₹${inr(d()!.rs)} a share${props.qty ? ` · ₹${inr(d()!.rs * props.qty)} in all` : ''}` : ''}
          </span>
        </div>
      </Show>
    </div>
  );
}
