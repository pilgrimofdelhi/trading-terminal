/**
 * Trading from the chart, TradingView's way (docs/brokers/order-fields.md):
 *
 * - `QuickTrade`: SELL and BUY at the chart's top left, under the symbol, with
 *   the bid and ask (the spread between) where the server streams NSE's book,
 *   else the last price. Either opens the quick order popover (its price the ask or the bid), or the
 *   full ticket once "Expand" was chosen. Shift+S / Shift+B open the full ticket.
 * - `TicketDock`: the order ticket (docs/design/order-ticket.md), docked over
 *   the chart's right side or dragged anywhere by its header. One screen, in
 *   the order a trader decides: broker and product chips, side, type, entry,
 *   the rulebook's stop, size by risk (% / ₹ / shares), an optional target in
 *   R, Advanced (validity, disclosed, AMO, tag, the broker's own); the figures
 *   and a Buy/Sell button that says the whole order; Enter reviews it in
 *   place, Enter again places. Its behaviour is lib/ticket-flow. Its entry,
 *   stop-loss and target are lines on the chart, dragged to set them
 *   (trade/paper-lines). From the BUY/SELL buttons it opens small, as a quick
 *   order popover, until expanded.
 * - `PaperLineX`: the × on a working paper order's line, to cancel it.
 *
 * PAPER only: every order goes to `/api/trade/orders`, the paper broker.
 * Loaded with the first NSE stock chart that shows the buttons.
 */
import { createEffect, createMemo, createSignal, For, type JSX, on, onCleanup, onMount, Show, untrack } from 'solid-js';
import './chart-trade.css';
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
  instrumentOf,
  marginOf,
  needsPrice,
  needsTrigger,
  onTick,
  orderOf,
  orderProblems,
  type OrderType,
  type Product,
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
import { api, type InstrumentFacts, istDate, type Risk, type TradeSettings } from '../lib/trade';
import { clampToWindow, type Field, goLabel, keyAction, openTicket, parseLevel, PRODUCT_CHIPS, problemsByField, R_PRESETS, rewardOf, rTarget, ruleStopOf, SIZE_STEP, sizeOf, type SizeUnit, type Stage, stepValue, type StopBy } from '../lib/ticket-flow';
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
export function QuickTrade(props: { market: string; last: number | null; onOpen(side: Side, at: number | null): void }) {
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
      <button class="ct-q ct-q-sell" data-tip={`Sell ${symbolOfMarket(props.market)} on paper (Shift+S): opens the order ticket`} aria-label="Sell" onClick={() => props.onOpen('sell', bid())}>
        <span class="ct-q-word">SELL</span>
        <span class="num">{inr(bid())}</span>
      </button>
      <Show when={spread() !== null}>
        <span class="ct-q-spread num" data-tip="The spread: best ask less best bid, from NSE’s book">
          {inr(spread())}
        </span>
      </Show>
      <button class="ct-q ct-q-buy" data-tip={`Buy ${symbolOfMarket(props.market)} on paper (Shift+B): opens the order ticket`} aria-label="Buy" onClick={() => props.onOpen('buy', ask())}>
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
    <div class="ct-x" style={{ top: `${props.y + 3}px`, right: `${props.right}px` }} onPointerEnter={props.onEnter} onPointerLeave={props.onLeave} onPointerDown={(e) => e.stopPropagation()} onDblClick={(e) => e.stopPropagation()}>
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
const UNITS: { id: SizeUnit; label: string; name: string; tip: string }[] = [
  { id: 'pct', label: '%', name: 'Risk %', tip: 'Size by risk: percent of capital lost at the stop' },
  { id: 'rs', label: '₹', name: 'Risk ₹', tip: 'Size by risk: rupees lost at the stop' },
  { id: 'qty', label: 'Qty', name: 'Qty', tip: 'Shares, typed' },
];
/** The ticket opens as the quick popover from the BUY/SELL buttons until "Expand" is chosen; then as the panel. */
const FULL_KEY = 'tradoor:ticket-full';
const wantsFull = (): boolean => {
  try {
    return localStorage.getItem(FULL_KEY) === '1';
  } catch {
    return false;
  }
};
const rememberFull = (full: boolean) => {
  try {
    if (full) localStorage.setItem(FULL_KEY, '1');
    else localStorage.removeItem(FULL_KEY);
  } catch {
    /* private mode */
  }
};

export type DockSeed = TicketSeed & { n: number; quick?: boolean };

export function TicketDock(props: { chartId: string; market: string; last: number | null; seed: DockSeed; right: number; narrow: boolean; onClose(): void }) {
  onCleanup(watchBook());
  const symbol = () => symbolOfMarket(props.market);
  const [facts, setFacts] = createSignal<InstrumentFacts | null>(null);
  const [rules, setRules] = createSignal<TradeSettings | null>(null);
  const [rulesTried, setRulesTried] = createSignal(false);
  const [day, setDay] = createSignal<{ dayLow: number | null; atrDaily: number | null } | null>(null);
  const [risk, setRisk] = createSignal<Risk | null>(null);
  const [circuit, setCircuit] = createSignal<CircuitAnswer | null>(null);
  const [mtfList, setMtfList] = createSignal<{ on: boolean; leverage: number | null } | null>(null);
  const [problem, setProblem] = createSignal<string | null>(null);
  void api.instrument(props.market).then((r) => (r.ok ? setFacts(r.value) : setProblem(r.trouble.text)));
  void api.settings().then((r) => {
    if (r.ok) setRules(r.value);
    setRulesTried(true);
  });
  // Today's low and the daily ATR, where the stock is on today's Trade Plan: the rulebook's stop needs them.
  void api.plan(istDate(Date.now())).then((r) => {
    const item = r.ok ? r.value.items.find((i) => i.market === props.market) : undefined;
    if (item) setDay({ dayLow: item.state.dayLow, atrDaily: item.state.atrDaily });
  });
  void api.risk().then((r) => r.ok && setRisk(r.value));
  void circuitOf(props.market, authHeaders()).then(setCircuit);
  void loadMtf()
    .then((l) => setMtfList(mtfOf(l, props.market)))
    .catch(() => null);

  const tick = () => facts()?.tick ?? 0.05;
  const last = () => props.last ?? facts()?.last ?? null;
  const stopRules = () => rules() ?? { minStopPct: 1, atrStopMult: 0.5 };

  const first = openTicket(props.seed, untrack(last), 0.05, null, null);
  const [t, setT] = createSignal<TicketState>(first.t);
  const set = (patch: Partial<TicketState>) => setT((x) => ({ ...x, ...patch }));
  /** What set the stop: the rulebook's (which of its three), or null once moved by hand. */
  const [stopBy, setStopBy] = createSignal<StopBy | null>(first.stopBy);
  /** The target's R multiple while it follows the stop; null once moved by hand. */
  const [targetR, setTargetR] = createSignal<number | null>(2);
  const [unit, setUnit] = createSignal<SizeUnit>(first.t.side === 'buy' ? 'pct' : 'qty');
  const [sizeText, setSizeText] = createSignal<Record<'pct' | 'rs', number | null>>({ pct: null, rs: null });
  const [stage, setStage] = createSignal<Stage>('edit');
  const [tried, setTried] = createSignal(false);
  const [busy, setBusy] = createSignal(false);
  const [sendError, setSendError] = createSignal<string | null>(null);
  const [advanced, setAdvanced] = createSignal(false);
  const [compact, setCompact] = createSignal(!!props.seed.quick && !wantsFull());
  let root!: HTMLElement;

  // Dragged by its header anywhere over the page; where it was left is kept for this browser. Docked (null) by default.
  const [pos, setPos] = createSignal<{ x: number; y: number } | null>(readPos());
  const floating = () => pos() !== null && !(props.narrow && !compact());
  const clampPos = (p: { x: number; y: number }) => {
    const head = root?.querySelector('.ct-head')?.clientHeight ?? 32;
    return clampToWindow(p, root?.offsetWidth ?? 300, head + 120, { width: innerWidth, height: innerHeight });
  };
  const moveTo = (p: { x: number; y: number } | null) => {
    const next = p && clampPos(p);
    setPos(next);
    writePos(next);
  };
  const onResize = () => pos() && setPos(clampPos(pos()!));
  addEventListener('resize', onResize);
  onCleanup(() => removeEventListener('resize', onResize));
  const startDrag = (e: PointerEvent) => {
    if (e.button !== 0 || (e.target as HTMLElement).closest('button:not(.ct-grip)')) return;
    e.preventDefault();
    const box = root.getBoundingClientRect();
    const dx = e.clientX - box.left;
    const dy = e.clientY - box.top;
    const head = e.currentTarget as HTMLElement;
    head.setPointerCapture(e.pointerId);
    const move = (m: PointerEvent) => setPos(clampPos({ x: m.clientX - dx, y: m.clientY - dy }));
    const up = () => {
      head.removeEventListener('pointermove', move);
      head.removeEventListener('pointerup', up);
      head.removeEventListener('pointercancel', up);
      if (pos()) writePos(pos());
    };
    head.addEventListener('pointermove', move);
    head.addEventListener('pointerup', up);
    head.addEventListener('pointercancel', up);
  };
  /** The move handle from the keyboard: arrows move it (Shift: farther), Home docks it back. */
  const keyMove = (e: KeyboardEvent) => {
    const d = e.shiftKey ? 50 : 10;
    const v = ({ ArrowLeft: [-d, 0], ArrowRight: [d, 0], ArrowUp: [0, -d], ArrowDown: [0, d] } as Record<string, [number, number]>)[e.key];
    if (e.key === 'Home') {
      e.preventDefault();
      return moveTo(null);
    }
    if (!v) return;
    e.preventDefault();
    e.stopPropagation();
    const box = root.getBoundingClientRect();
    moveTo({ x: box.left + v[0], y: box.top + v[1] });
  };

  const sellDefaults = (f: InstrumentFacts | null) => {
    if (!f) return;
    const p: Product = f.sellable.intraday > 0 ? 'intraday' : f.sellable.mtf > 0 ? 'mtf' : 'delivery';
    set({ product: p, qty: untrack(t).qty ?? (f.sellable[p === 'delivery' ? 'cnc' : p] || null) });
  };
  /** A new side or seed: the ticket filled in again, keeping the broker and the tag. */
  const reopen = (seed: TicketSeed, keepQty: boolean) => {
    const prev = untrack(t);
    const o = openTicket(seed, untrack(last), untrack(tick), untrack(rules), untrack(day));
    setT({ ...o.t, broker: prev.broker, tag: prev.tag, qty: keepQty && seed.side === prev.side ? prev.qty : null, product: seed.side === prev.side ? prev.product : o.t.product });
    setStopBy(o.stopBy);
    setTargetR(2);
    if (seed.side === 'sell') {
      setUnit('qty');
      sellDefaults(untrack(facts));
    } else if (prev.side === 'sell' || untrack(unit) === 'qty') setUnit(untrack(rules) ? 'pct' : 'qty');
    setStage('edit');
    setTried(false);
    queueMicrotask(focusEntry);
  };
  // Another BUY/SELL click, or a menu's "Buy limit at", while open: its side, type and price.
  createEffect(
    on(
      () => props.seed.n,
      () => {
        reopen(props.seed, true);
        setCompact(!!props.seed.quick && !wantsFull());
      },
      { defer: true },
    ),
  );
  // The stock's own tick once known: the prices filled in are put on it.
  createEffect(
    on(facts, (f) => {
      if (!f) return;
      const r = (v: number | null) => (v === null ? null : onTick(v, f.tick));
      setT((x) => ({ ...x, price: r(x.price), trigger: r(x.trigger), stopLoss: x.stopLoss === null ? null : onTick(x.stopLoss, f.tick, 'down'), target: x.target === null ? null : onTick(x.target, f.tick, 'up') }));
      if (untrack(t).side === 'sell') sellDefaults(f);
    }),
  );
  // No Trade Plan settings (signed out, an older server): shares typed, not sized by risk.
  createEffect(() => {
    if (rulesTried() && !rules() && untrack(unit) !== 'qty') setUnit('qty');
  });

  const instrument = () => instrumentOf(props.market, tick());
  const order = () => orderOf(t(), instrument());
  const mtf = () => (facts() ? facts()!.mtf : mtfList() ? { eligible: mtfList()!.on, leverage: mtfList()!.leverage } : { eligible: false, leverage: null });
  const now = () => ({ last: last(), lower: circuit()?.lower ?? null, upper: circuit()?.upper ?? null, mtf: mtf().eligible, open: facts()?.open ?? sessionAt(Date.now()).state === 'open' });
  const entry = () => entryOf(t(), last());
  const side = () => t().side;
  const caps = () => CAPS[t().broker];
  /** A stop-loss and a target can be set: a buy, or any order at a broker that takes them on a sell. */
  const bracketable = () => side() === 'buy' || t().broker !== 'paper';
  const stopRequired = () => caps().stopRequired && side() === 'buy' && t().product !== 'delivery';
  const capital = () => rules()?.capital ?? risk()?.capital ?? 0;

  // The rulebook's stop follows the entry until the stop is moved by hand.
  createEffect(() => {
    const x = t();
    if (x.side !== 'buy' || !x.stopOn || stopBy() === null) return;
    const rs = ruleStopOf('buy', entry(), stopRules(), day()?.dayLow ?? null, day()?.atrDaily ?? null, tick());
    if (!rs) return;
    if (rs.price !== x.stopLoss) set({ stopLoss: rs.price });
    if (rs.by !== untrack(stopBy)) setStopBy(rs.by);
  });
  // A target picked as R follows the entry and the stop until moved by hand.
  createEffect(() => {
    const x = t();
    const r = targetR();
    if (!x.targetOn || r === null) return;
    const at = rTarget(x.side, entry(), x.stopOn ? x.stopLoss : null, r, tick());
    if (at !== null && at !== x.target) set({ target: at });
  });
  // Sized by risk: the shares follow the entry, the stop and the risk typed.
  const sizeValue = (u: 'pct' | 'rs') => sizeText()[u] ?? (u === 'pct' ? (rules()?.riskPct ?? 0.5) : Math.round((capital() * (rules()?.riskPct ?? 0.5)) / 100));
  const sizing = createMemo(() => {
    const u = unit();
    const x = t();
    return sizeOf(u, u === 'qty' ? x.qty : sizeValue(u), { side: x.side, entry: entry(), stop: x.stopOn ? x.stopLoss : null, capital: capital(), maxNotionalPct: rules()?.maxNotionalPct });
  });
  createEffect(() => {
    if (unit() === 'qty') return;
    const q = sizing().qty || null;
    if (q !== untrack(t).qty) set({ qty: q });
  });

  // The ticket's lines on the chart, and a drag on them back into the fields.
  createEffect(() => {
    const lines = ticketLines(t(), last());
    setTicketDraft(props.chartId, {
      market: props.market,
      lines,
      move: (field, price) => {
        if (field === 'stopLoss') setStopBy(null);
        if (field === 'target') setTargetR(null);
        setT((x) => withLine(x, field, price, untrack(tick)));
      },
    });
  });
  onCleanup(() => setTicketDraft(props.chartId, null));

  const problems = createMemo(() => orderProblems(order(), now()));
  const shown = createMemo(() => {
    const { by } = problemsByField(problems());
    // A problem whose field is not on the ticket now is shown with the general ones.
    const visible = new Set<Field>(['side', 'product', 'type', 'qty', 'general']);
    if (needsTrigger(t().type)) visible.add('trigger');
    if (needsPrice(t().type)) visible.add('price');
    if (bracketable()) visible.add('stopLoss').add('target');
    if (!compact() && advanced()) visible.add('advanced').add('validity');
    const out: Partial<Record<Field, string[]>> = {};
    for (const [f, list] of Object.entries(by) as [Field, string[]][]) {
      // Before a first try, an empty quantity waits for the size (rules, a stop) quietly.
      const keep = tried() || !(f === 'qty' && !(t().qty ?? 0));
      if (!keep) continue;
      const to = visible.has(f) ? f : 'general';
      (out[to] ??= []).push(...list);
    }
    return out;
  });
  const err = (f: Field) => shown()[f]?.[0] ?? null;

  const rr = () => riskReward(side(), entry(), t().stopOn ? t().stopLoss : null, t().targetOn ? t().target : null);
  const notional = () => (entry() ?? 0) * (t().qty ?? 0);
  const margin = () => marginOf(t().product, notional(), mtf().leverage, facts()?.misLeverage ?? 5);
  const charges = () => chargesOf(side(), t().product, t().qty ?? 0, entry() ?? 0);
  const riskRs = () => (rr().risk !== null && rr().risk! > 0 && t().qty ? rr().risk! * t().qty! : null);
  const riskPct = () => (riskRs() !== null && capital() > 0 ? (riskRs()! / capital()) * 100 : null);

  const focusField = (f: Field) => {
    const at = `[data-field="${f}"]`;
    const el = root?.querySelector<HTMLElement>(`${at} input, ${at} select`) ?? root?.querySelector<HTMLElement>(`${at} button[aria-checked="true"], ${at} button:not([tabindex="-1"])`);
    el?.focus();
    if (el instanceof HTMLInputElement) el.select();
  };
  const focusEntry = () => {
    const ty = untrack(t).type;
    focusField(ty === 'market' ? 'qty' : needsTrigger(ty) ? 'trigger' : 'price');
  };
  onMount(() => queueMicrotask(focusEntry));

  const review = () => {
    if (!caps().enabled || busy()) return;
    setTried(true);
    const { first: bad } = problemsByField(problems());
    if (bad) {
      if (bad === 'advanced' || bad === 'validity') setAdvanced(true);
      if (compact() && !['type', 'trigger', 'price', 'stopLoss', 'qty'].includes(bad)) expand();
      queueMicrotask(() => focusField(bad));
      return;
    }
    setSendError(null);
    setStage('review');
    queueMicrotask(() => root?.querySelector<HTMLElement>('.ct-place')?.focus());
  };
  const back = () => {
    setStage('edit');
    setSendError(null);
    queueMicrotask(focusEntry);
  };
  const place = async () => {
    if (busy() || problems().length) return;
    setBusy(true);
    setSendError(null);
    const got = await api.place(toPaper(order()));
    setBusy(false);
    if (!got.ok) return setSendError(got.trouble.text);
    const st = got.value.status;
    toast({ tone: st === 'cancelled' ? 'warn' : 'info', title: `Paper ${t().side} ${st === 'filled' ? 'filled' : st === 'cancelled' ? 'cancelled' : 'placed'}: ${t().qty} ${symbol()}`, body: got.value.message ?? summary(t(), symbol(), last()) }, 6_000);
    void refreshBook();
    props.onClose();
  };
  const expand = () => {
    setCompact(false);
    rememberFull(true);
  };
  const shrink = () => {
    setCompact(true);
    rememberFull(false);
  };

  const onKey = (e: KeyboardEvent) => {
    const act = keyAction({ key: e.key, shift: e.shiftKey, alt: e.altKey, ctrl: e.ctrlKey || e.metaKey, inButton: e.target instanceof HTMLButtonElement || e.target instanceof HTMLSelectElement || (e.target instanceof HTMLElement && e.target.tagName === 'SUMMARY') }, stage());
    if (!act || act.do === 'step') return;
    e.preventDefault();
    e.stopPropagation();
    if (act.do === 'close') props.onClose();
    else if (act.do === 'back') back();
    else if (act.do === 'review') review();
    else if (act.do === 'place') void place();
  };

  const pickSide = (s: Side) => s !== side() && reopen({ side: s, type: t().type, price: entry() ?? undefined }, false);
  const pickProduct = (p: Product) =>
    set({ product: p, ...(p === 'delivery' && side() === 'buy' && t().broker === 'paper' ? { stopOn: false, targetOn: false } : side() === 'buy' && t().product === 'delivery' ? { stopOn: true } : {}) });
  const typed = (field: 'stopLoss' | 'target', v: number | null) => {
    if (field === 'stopLoss') setStopBy(null);
    else setTargetR(null);
    set({ [field]: v } as Partial<TicketState>);
  };
  const stopRuleTip = () => {
    const by = stopBy();
    const r = stopRules();
    const words = by === 'dayLow' ? 'today’s low' : by === 'atr' ? `${r.atrStopMult} × daily ATR` : `${r.minStopPct}% below the entry`;
    const sl = t().stopLoss !== null ? ` At the broker it is a stop-limit, its limit ${rules()?.slLimitGapPct ?? 0.5}% lower (₹${inr(onTick(t().stopLoss! * (1 - (rules()?.slLimitGapPct ?? 0.5) / 100), tick(), 'down'))}).` : '';
    return `The rulebook’s stop: the farthest of today’s low, ${r.minStopPct}% and ${r.atrStopMult} × daily ATR — here ${words}${day() ? '' : ' (today’s low and ATR come from Trade Plan; this stock is not on it)'}. It follows the entry until you move it.${sl}`;
  };

  const reward = () => rewardOf(side(), entry(), t().stopOn ? t().stopLoss : null, t().targetOn ? t().target : null, t().qty);
  /** The entry's distance from the last price, under the entry. */
  const vsLast = (v: number | null): string => {
    const l = last();
    if (l === null || v === null || !(l > 0)) return '';
    const p = ((v - l) / l) * 100;
    return Math.abs(p) < 0.005 ? 'at the last price' : `${pctText(p)} vs last`;
  };
  const paperCnc = () => side() === 'buy' && t().product === 'delivery' && t().broker === 'paper';
  const RChips = (p: { on: boolean }) => (
    <span class="ct-rs" role="group" aria-label="Target in R">
      <For each={R_PRESETS}>
        {(r) => (
          <button class="ct-r" classList={{ on: p.on && targetR() === r }} aria-pressed={p.on && targetR() === r} data-tip={`A target ${r} × the stop’s distance past the entry`} onClick={() => (setTargetR(r), set({ targetOn: true }))}>
            {r}R
          </button>
        )}
      </For>
    </span>
  );

  return (
    <aside
      ref={root}
      class="ct-dock"
      style={floating() ? { left: `${pos()!.x}px`, top: `${pos()!.y}px`, 'max-height': `${innerHeight - pos()!.y - 8}px` } : compact() ? {} : { right: `${Math.max(0, props.right)}px` }}
      classList={{ narrow: props.narrow && !compact(), quick: compact(), floating: floating(), sell: side() === 'sell', buy: side() === 'buy', review: stage() === 'review' }}
      aria-label={`Order ticket: ${symbol()}`}
      onPointerDown={(e) => e.stopPropagation()}
      // Two quick clicks on the ticket (a stepper, the header) are not the chart's double-click, which fills the workspace.
      onDblClick={(e) => e.stopPropagation()}
      onWheel={(e) => e.stopPropagation()}
      onKeyDown={onKey}
      onContextMenu={(e) => e.stopPropagation()}
    >
      <header class="ct-head" onPointerDown={startDrag} onDblClick={(e) => !(e.target as HTMLElement).closest('button') && moveTo(null)}>
        <Show when={!(props.narrow && !compact())}>
          <button class="ct-icon ct-grip" aria-label="Move the ticket: arrow keys, Home docks it back" data-tip="Drag the header to move it · double-click it to dock it back" onKeyDown={keyMove}>
            ⠿
          </button>
        </Show>
        <b class="ct-sym">
          <Show when={compact()}>
            <span class="ct-sideword">{side() === 'buy' ? 'Buy' : 'Sell'}</span>{' '}
          </Show>
          {symbol()}
        </b>
        <span class="ct-last num" data-tip="Last price">
          {inr(last())}
        </span>
        <Show when={compact()} fallback={
          <button class="ct-icon" aria-label="Quick order: the small ticket" data-tip="Quick order: the small ticket, by the BUY/SELL buttons" onClick={shrink}>
            ⤡
          </button>
        }>
          <button class="ct-icon" aria-label="Expand to the full ticket" data-tip="The full ticket: product, target, advanced (opens so from then on)" onClick={expand}>
            ⤢
          </button>
        </Show>
        <Show when={floating()}>
          <button class="ct-icon" aria-label="Dock the ticket back" data-tip="Dock it back (or double-click the header)" onClick={() => moveTo(null)}>
            ⇲
          </button>
        </Show>
        <button class="ct-icon ct-close" aria-label="Close the order ticket" data-tip="Close (Esc)" onClick={() => props.onClose()}>
          ×
        </button>
      </header>

      <fieldset class="ct-body" inert={stage() === 'review'}>
        <div class="ct-bar">
          <Show when={!compact()}>
            <div class="ct-sides" role="radiogroup" aria-label="Side" data-field="side">
              <For each={['buy', 'sell'] as Side[]}>
                {(s) => (
                  <button role="radio" aria-checked={side() === s} tabIndex={side() === s ? 0 : -1} class={`ct-side ct-side-${s}`} classList={{ on: side() === s }} onClick={() => pickSide(s)} onKeyDown={(e) => (e.key === 'ArrowLeft' || e.key === 'ArrowRight') && (e.preventDefault(), pickSide(e.key === 'ArrowLeft' ? 'buy' : 'sell'), (e.currentTarget.parentElement?.querySelector(`.ct-side-${e.key === 'ArrowLeft' ? 'buy' : 'sell'}`) as HTMLElement | null)?.focus())}>
                    {s === 'buy' ? 'Buy' : 'Sell'}
                  </button>
                )}
              </For>
            </div>
          </Show>
          <div class="ct-picks">
            <Show when={!compact()}>
              <Pick
                label="Broker"
                class="ct-broker"
                warn={t().broker === 'paper'}
                items={BROKERS.map((b) => ({ id: b.id, label: b.label, tip: b.enabled ? 'Broker: Stonky’s paper broker — no real order, no money moves' : `Broker: ${b.why} Picked, it shows its own fields.` }))}
                value={t().broker}
                onPick={(b) => set({ broker: b })}
              />
              <Pick
                label="Product"
                field="product"
                items={PRODUCT_CHIPS.map((p) => ({
                  id: p.id,
                  label: p.id === 'mtf' && mtf().eligible && mtf().leverage ? `MTF ${Math.round(mtf().leverage! * 10) / 10}×` : p.label,
                  disabled: p.id === 'mtf' && !mtf().eligible,
                  tip: p.id === 'mtf' && !mtf().eligible ? 'Not on the MTF list' : `${p.tip}${t().broker !== 'paper' ? ` · ${BROKER_WORDS[t().broker as 'dhan' | 'zerodha'].product[p.id]}` : ''}`,
                }))}
                value={t().product}
                onPick={pickProduct}
              />
            </Show>
            <Pick
              label="Order type"
              field="type"
              class="ct-types"
              items={TYPES.map((k) => ({ id: k.id, label: k.label, tip: `${k.label}: ${k.tip}${t().broker !== 'paper' ? ` · ${BROKER_WORDS[t().broker as 'dhan' | 'zerodha'].type[k.id]}` : ''}` }))}
              value={t().type}
              onPick={(ty) => setT((x) => withType(x, ty, last(), tick()))}
            />
          </div>
        </div>
        <Err text={err('product')} />

        <div class="ct-grid">
          <Show when={t().type === 'market'}>
            <Row label="Price" field="price" sub={`≈ ₹${inr(last())}`}>
              <span class="ct-market" data-tip="A market order fills at the best price now">
                Market
              </span>
            </Row>
          </Show>
          <Show when={needsTrigger(t().type)}>
            <Row label="Trigger" field="trigger" error={err('trigger')} sub={vsLast(t().trigger)}>
              <Stepper label="Trigger" value={t().trigger} step={tick()} onChange={(v) => set({ trigger: v })} />
            </Row>
          </Show>
          <Show when={needsPrice(t().type)}>
            <Row label={t().type === 'limit' ? 'Limit price' : 'Then limit at'} field="price" error={err('price')} sub={vsLast(t().price)}>
              <Stepper label={t().type === 'limit' ? 'Limit price' : 'Limit price after the trigger'} value={t().price} step={tick()} onChange={(v) => set({ price: v })} />
            </Row>
          </Show>

          <Show when={bracketable()}>
            <Show
              when={t().stopOn}
              fallback={
                <Row label="Stop loss" field="stopLoss" sub={paperCnc() ? 'CNC on paper is unmanaged: pick MIS or MTF for a stop' : undefined}>
                  <Show when={!paperCnc()} fallback={<span class="ct-market">None</span>}>
                    <button class="ct-add" onClick={() => set({ stopOn: true, stopLoss: t().stopLoss ?? ruleStopOf(side(), entry(), stopRules(), null, null, tick())?.price ?? null })}>
                      + Add stop
                    </button>
                  </Show>
                </Row>
              }
            >
              <Row
                label="Stop loss"
                field="stopLoss"
                error={err('stopLoss')}
                tag={
                  <Show when={stopBy()} fallback={!stopRequired() ? <button class="ct-x-mini" aria-label="Remove the stop-loss" data-tip="No stop-loss" onClick={() => set({ stopOn: false })}>×</button> : undefined}>
                    <span class="ct-rule" tabIndex={0} data-tip={stopRuleTip()}>
                      rule
                    </span>
                  </Show>
                }
                sub={entry() !== null && t().stopLoss !== null ? `${distanceText(entry(), t().stopLoss)} · ₹${inr(Math.abs(entry()! - t().stopLoss!))}/sh` : ''}
              >
                <Stepper label="Stop-loss" value={t().stopLoss} step={tick()} parse={(s) => parseLevel(s, { entry: entry(), below: side() === 'buy', tick: tick() })} hint="A price, or % from the entry (1.5%)" onChange={(v) => typed('stopLoss', v)} />
              </Row>
            </Show>
          </Show>

          <Row
            label={side() === 'buy' && rules() ? 'Size' : 'Quantity'}
            field="qty"
            error={err('qty')}
            tag={
              <Show when={side() === 'buy' && rules()}>
                <Seg label="Size in" class="ct-units" items={UNITS.map((u) => ({ id: u.id, label: u.label, tip: u.tip }))} value={unit()} onPick={(u) => setUnit(u)} />
              </Show>
            }
            subTip={sizing().capped ? `Capped by the largest position (${rules()?.maxNotionalPct ?? 50}% of capital)` : undefined}
            sub={
              <Show when={side() === 'sell' && t().broker === 'paper' && facts()} fallback={
                <>
                  <Show when={unit() !== 'qty'}>
                    <b>{t().qty ?? 0} shares</b>
                    {' · '}
                  </Show>
                  {riskRs() !== null ? `₹${inr(riskRs(), 0)} risk${unit() === 'qty' && riskPct() !== null ? ` · ${riskPct()!.toFixed(2)}%` : ''}` : side() === 'buy' && !t().stopOn ? 'no stop: not sized by risk' : `value ₹${inr(notional(), 0)}`}
                  {sizing().capped ? ' · capped' : ''}
                </>
              }>
                {(f) => (
                  <span data-tip={f().managed ? 'The managed position is exited from Positions' : 'Paper sells close what is held'}>
                    Sellable {f().sellable.cnc} CNC · {f().sellable.intraday} MIS · {f().sellable.mtf} MTF
                  </span>
                )}
              </Show>
            }
          >
            <Show
              when={unit() === 'qty'}
              fallback={
                <Stepper
                  label={unit() === 'pct' ? 'Risk, percent of capital' : 'Risk, rupees'}
                  value={sizeValue(unit() as 'pct' | 'rs')}
                  step={SIZE_STEP[unit()]}
                  digits={unit() === 'pct' ? 2 : 0}
                  onChange={(v) => setSizeText((x) => ({ ...x, [unit()]: v }))}
                />
              }
            >
              <Stepper label="Quantity" value={t().qty} step={1} whole onChange={(v) => set({ qty: v === null ? null : Math.max(0, Math.round(v)) })} />
            </Show>
          </Row>

          <Show when={bracketable() && !compact() && !paperCnc()}>
            <Show
              when={t().targetOn}
              fallback={
                <Row label="Target" field="target" tag={<RChips on={false} />}>
                  <button class="ct-add" onClick={() => (setTargetR(2), set({ targetOn: true }))} data-tip="An optional target, at 2R: it exits the whole position">
                    + Add target
                  </button>
                </Row>
              }
            >
              <Row
                label="Target"
                field="target"
                error={err('target')}
                tag={
                  <>
                    <RChips on />
                    <button class="ct-x-mini" aria-label="Remove the target" data-tip="No target" onClick={() => set({ targetOn: false })}>
                      ×
                    </button>
                  </>
                }
                aux={t().qty ? `Exits all ${t().qty} sh at target` : 'Exits the whole position'}
                sub={reward() ? <span class="ct-reward">{`+₹${inr(reward()!.rs, 0)}${reward()!.r !== null ? ` · ${reward()!.r!.toFixed(1)}R` : ''}`}</span> : distanceText(entry(), t().target)}
                subTip={`${distanceText(entry(), t().target)} from the entry. The target closes 100% of the position.`}
              >
                <Stepper label="Target" value={t().target} step={tick()} parse={(s) => parseLevel(s, { entry: entry(), below: side() !== 'buy', tick: tick(), risk: rr().risk })} hint="A price, % from the entry (3%) or R (2r)" onChange={(v) => typed('target', v)} />
              </Row>
            </Show>
          </Show>
        </div>

        <Show when={!compact()}>
          <button class="ct-adv" aria-expanded={advanced()} onClick={() => setAdvanced(!advanced())}>
            <span class="ct-adv-word">
              <span aria-hidden="true">{advanced() ? '▾' : '▸'}</span> Advanced
            </span>
            <span class="ct-adv-what">
              {(() => {
                const on = [...(t().validity === 'ioc' ? ['IOC'] : []), ...(t().disclosedQty ? [`disclosed ${t().disclosedQty}`] : []), ...(t().amo ? ['AMO'] : [])];
                return [...(on.length ? on : ['validity, disclosed qty, AMO, tag']), ...(t().broker !== 'paper' ? [`${caps().label}’s own`] : [])].join(' · ');
              })()}
            </span>
          </button>
          <Show when={advanced()}>
            <div class="ct-advbox" data-field="advanced">
              <Row label="Validity" field="validity" error={err('validity')}>
                <Seg
                  label="Validity"
                  items={[
                    { id: 'day', label: 'Day', tip: 'Works until the day’s close' },
                    { id: 'ioc', label: 'IOC', disabled: needsTrigger(t().type), tip: 'Immediate or cancel: what does not fill at once is cancelled (market and limit orders)' },
                  ]}
                  value={t().validity}
                  onPick={(v) => set({ validity: v as 'day' | 'ioc' })}
                />
              </Row>
              <Row label="Disclosed qty" field="advanced" error={err('advanced')}>
                <Stepper label="Disclosed qty" value={t().disclosedQty} step={1} whole tip={`Shown in the book; at least ${caps().minDisclosedPct}% of the qty${t().broker === 'paper' ? ' (the paper broker has no book: checked only)' : ''}`} onChange={(v) => set({ disclosedQty: v || null })} />
              </Row>
              <label class="ct-check" data-tip={caps().amo ? 'After-market order: sent at the next open' : 'The paper broker takes orders in the session only'}>
                <input type="checkbox" checked={t().amo} disabled={!caps().amo} onChange={(e) => set({ amo: e.currentTarget.checked })} />
                <span>After-market order (AMO)</span>
              </label>
              <p class="ct-note">
                Tag <code>{t().tag}</code>: one per ticket, so a double click places one order.
              </p>
              <Show when={t().broker === 'dhan'}>
                <div class="ct-extras">
                  <span class="ct-extras-head">Dhan only</span>
                  <Row label="AMO time">
                    <select class="ct-select" aria-label="AMO time" value={t().extras.dhan.amoTime ?? 'OPEN'} disabled={!t().amo} onChange={(e) => set({ extras: { ...t().extras, dhan: { ...t().extras.dhan, amoTime: e.currentTarget.value as 'OPEN' } } })}>
                      <option value="PRE_OPEN">Pre-open</option>
                      <option value="OPEN">At the open</option>
                      <option value="OPEN_30">30 min after</option>
                      <option value="OPEN_60">60 min after</option>
                    </select>
                  </Row>
                  <Row label="Trailing jump ₹">
                    <Stepper label="Trailing jump ₹ (super order)" value={t().extras.dhan.trailingJump ?? null} step={tick()} onChange={(v) => set({ extras: { ...t().extras, dhan: { ...t().extras.dhan, trailingJump: v ?? undefined } } })} />
                  </Row>
                </div>
              </Show>
              <Show when={t().broker === 'zerodha'}>
                <div class="ct-extras">
                  <span class="ct-extras-head">Zerodha only</span>
                  <Row label="Iceberg legs">
                    <Stepper label="Iceberg legs" value={t().extras.kite.icebergLegs ?? null} step={1} whole onChange={(v) => set({ extras: { ...t().extras, kite: { ...t().extras.kite, icebergLegs: v || undefined } } })} />
                  </Row>
                  <Row label="TTL minutes">
                    <Stepper label="TTL minutes" value={t().extras.kite.validityTtl ?? null} step={1} whole onChange={(v) => set({ extras: { ...t().extras, kite: { ...t().extras.kite, validityTtl: v || undefined } } })} />
                  </Row>
                  <Row label="Market protection %">
                    <Stepper label="Market protection %" value={t().extras.kite.marketProtection ?? null} step={1} whole tip="-1: automatic" onChange={(v) => set({ extras: { ...t().extras, kite: { ...t().extras.kite, marketProtection: v ?? undefined } } })} />
                  </Row>
                </div>
              </Show>
            </div>
          </Show>
        </Show>
      </fieldset>

      <footer class="ct-foot">
        <Show when={problem()}>{(p) => <p class="ct-error">{p()}</p>}</Show>
        <Show when={!caps().enabled}>
          <p class="ct-info">{caps().why}</p>
        </Show>
        <For each={(shown().general ?? []).filter((p) => p !== caps().why)}>{(p) => <p class="ct-error">{p}</p>}</For>
        <Show
          when={stage() === 'review'}
          fallback={
            <>
              <div class="ct-sum">
                <p class="ct-sum-main num">
                  <Show when={riskRs() !== null || side() === 'buy'} fallback={
                    <span data-tip="The order’s value: price × quantity">
                      <span class="ct-k">Value</span> <b>₹{inr(notional(), 0)}</b>
                    </span>
                  }>
                    <span data-tip={`Lost if the stop-loss is hit${riskPct() !== null ? `: ${riskPct()!.toFixed(2)}% of capital` : ''}`}>
                      <span class="ct-k">Risk</span> <b>{riskRs() !== null ? `₹${inr(riskRs(), 0)}` : '–'}</b>
                    </span>
                  </Show>
                  <Show when={reward()}>
                    {(w) => (
                      <span data-tip="Made if the target is hit: the whole quantity exits there">
                        <span class="ct-k"> → Reward</span> <b>₹{inr(w().rs, 0)}</b>
                      </span>
                    )}
                  </Show>
                  <span class="ct-rr" data-tip="Risk : reward, to the target">
                    {rr().rr !== null ? `1 : ${rr().rr!.toFixed(1)}` : riskPct() !== null ? `${riskPct()!.toFixed(2)}% of capital` : ''}
                  </span>
                </p>
                <p class="ct-sum-more num">
                  <span data-tip={`${t().product === 'intraday' ? `Intraday at ${facts()?.misLeverage ?? 5}×` : t().product === 'mtf' ? `MTF at ${mtf().leverage ?? 4}×` : 'Delivery: paid in full'} · value ₹${inr(notional(), 0)}`}>
                    Margin ₹{inr(margin(), 0)}
                  </span>
                  <Show when={!compact()}>
                    <span data-tip="The paper account’s money free for new orders"> · free {risk()?.paper ? `₹${inr(risk()!.paper!.available, 0)}` : '–'}</span>
                    <span data-tip={`This order: brokerage ₹${inr(charges().brokerage)}, STT ₹${inr(charges().stt)}, exchange ₹${inr(charges().exchange)}, GST ₹${inr(charges().gst)}, stamp ₹${inr(charges().stamp)} (the journal's estimate)`}> · fees ₹{inr(charges().total, 0)}</span>
                  </Show>
                </p>
              </div>
              <button class="ct-go" classList={{ sell: side() === 'sell' }} disabled={!caps().enabled || busy()} onClick={review} data-tip="Review, then place (Enter, Enter)">
                <span class="ct-go-what">{goLabel(t(), symbol()).replace(' · ', '\u00a0· ')}</span>
                <Show when={caps().enabled && t().broker === 'paper'}>
                  <span class="ct-paper">paper</span>
                </Show>
              </button>
            </>
          }
        >
          <div class="ct-review" role="group" aria-label="Review the order">
            <p class="ct-review-head">Review · paper, no real order</p>
            <p class="ct-review-what">{summary(t(), symbol(), last())}</p>
            <p class="ct-review-figs num">
              {riskRs() !== null ? `Risk ₹${inr(riskRs(), 0)}${riskPct() !== null ? ` (${riskPct()!.toFixed(2)}%)` : ''}` : ''}
              {reward() ? ` → reward ₹${inr(reward()!.rs, 0)}` : ''}
              {rr().rr !== null ? ` · 1:${rr().rr!.toFixed(1)}` : ''}
              {riskRs() !== null ? ' · ' : ''}margin ₹{inr(margin(), 0)} · charges ≈ ₹{inr(charges().total)}
            </p>
            <Show when={sendError()}>{(e) => <p class="ct-error">{e()}</p>}</Show>
            <div class="ct-review-acts">
              <button class="ct-back" onClick={back}>
                Edit <kbd>Esc</kbd>
              </button>
              <button class="ct-go ct-place" classList={{ sell: side() === 'sell' }} disabled={busy()} onClick={() => void place()}>
                {busy() ? 'Placing…' : `Place paper ${side()}`} <kbd>Enter</kbd>
              </button>
            </div>
          </div>
        </Show>
      </footer>
    </aside>
  );
}

const POS_KEY = 'tradoor:ticket-pos';
function readPos(): { x: number; y: number } | null {
  try {
    const p = JSON.parse(localStorage.getItem(POS_KEY) ?? 'null');
    return p && Number.isFinite(p.x) && Number.isFinite(p.y) ? { x: p.x, y: p.y } : null;
  } catch {
    return null;
  }
}
function writePos(p: { x: number; y: number } | null) {
  try {
    if (p) localStorage.setItem(POS_KEY, JSON.stringify(p));
    else localStorage.removeItem(POS_KEY);
  } catch {
    /* private mode */
  }
}

const pctText = (p: number): string => (Math.abs(p) < 0.005 ? '0.00%' : `${p > 0 ? '+' : '−'}${Math.abs(p).toFixed(2)}%`);
const distanceText = (entry: number | null, level: number | null): string => (entry !== null && level !== null && entry > 0 ? pctText(((level - entry) / entry) * 100) : '');

function Err(props: { text: string | null }) {
  return (
    <Show when={props.text}>
      <p class="ct-err" role="alert">
        {props.text}
      </p>
    </Show>
  );
}

/**
 * One decision: its label (with a small control beside it: rule, units, R) on
 * the left, its value on the right; under them, a quiet note left and the
 * value's meaning right; its problem under that.
 */
function Row(props: { label: string; field?: Field; tag?: JSX.Element; aux?: JSX.Element; sub?: JSX.Element; subTip?: string; error?: string | null; children: JSX.Element }) {
  return (
    <div class="ct-row" classList={{ bad: !!props.error }} data-field={props.field}>
      <div class="ct-line">
        <span class="ct-lab">{props.label}</span>
        {props.tag}
        <span class="ct-val">{props.children}</span>
      </div>
      <Show when={props.sub || props.aux}>
        <div class="ct-line2">
          <span class="ct-aux">{props.aux}</span>
          <span class="ct-sub num" data-tip={props.subTip}>
            {props.sub}
          </span>
        </div>
      </Show>
      <Err text={props.error ?? null} />
    </div>
  );
}

/** A secondary choice as quiet text with a caret (a native select: one tab stop, ↑ / ↓ or a click to change). */
function Pick<T extends string>(props: { label: string; field?: Field; class?: string; warn?: boolean; items: { id: T; label: string; tip?: string; disabled?: boolean }[]; value: T; onPick(v: T): void }) {
  return (
    <span class={`ct-pick ${props.class ?? ''}`} classList={{ warn: !!props.warn }} data-field={props.field} data-tip={props.items.find((i) => i.id === props.value)?.tip}>
      <select aria-label={props.label} value={props.value} onChange={(e) => props.onPick(e.currentTarget.value as T)}>
        <For each={props.items}>
          {(it) => (
            <option value={it.id} disabled={it.disabled} selected={it.id === props.value}>
              {it.label}
            </option>
          )}
        </For>
      </select>
    </span>
  );
}

/** A small segmented choice: one tab stop, ← / → to move. */
function Seg<T extends string>(props: { label: string; field?: Field; class?: string; items: { id: T; label: string; tip?: string; disabled?: boolean }[]; value: T; onPick(v: T): void }) {
  const move = (e: KeyboardEvent, i: number) => {
    if (e.key !== 'ArrowLeft' && e.key !== 'ArrowRight') return;
    e.preventDefault();
    const list = props.items;
    for (let k = 1; k <= list.length; k++) {
      const j = (i + (e.key === 'ArrowRight' ? k : -k) + list.length) % list.length;
      const it = list[j];
      if (!it || it.disabled) continue;
      props.onPick(it.id);
      ((e.currentTarget as HTMLElement).parentElement?.children[j] as HTMLElement | undefined)?.focus();
      return;
    }
  };
  return (
    <div class={`ct-seg ${props.class ?? ''}`} role="radiogroup" aria-label={props.label} data-field={props.field}>
      <For each={props.items}>
        {(it, i) => (
          <button role="radio" aria-checked={props.value === it.id} tabIndex={props.value === it.id ? 0 : -1} classList={{ on: props.value === it.id }} disabled={it.disabled} data-tip={it.tip} onClick={() => props.onPick(it.id)} onKeyDown={(e) => move(e, i())}>
            {it.label}
          </button>
        )}
      </For>
    </div>
  );
}

/** A number, borderless, with ▴ / ▾ beside it on hover or focus; ↑ / ↓ step too (Shift: ten); typed, read on Enter or leaving. */
function Stepper(props: { label: string; value: number | null; step: number; whole?: boolean; digits?: number; tip?: string; hint?: string; parse?(s: string): number | null; onChange(v: number | null): void }) {
  const step = (by: number) => props.onChange(stepValue(props.value, by, props.step, props.whole));
  const shown = () => (props.value === null ? '' : props.whole ? props.value.toLocaleString('en-IN') : inr(props.value, props.digits ?? 2));
  const commit = (el: HTMLInputElement) => {
    if (el.value === shown()) return;
    const v = props.parse ? props.parse(el.value) : num(el.value.replace(/[,₹\s]/g, ''));
    props.onChange(v);
    el.value = shown();
  };
  return (
    <div class="ct-stepper" data-tip={props.tip}>
      <input
        class="ct-in num"
        inputMode="decimal"
        aria-label={props.label}
        title={props.hint}
        value={shown()}
        onFocus={(e) => e.currentTarget.select()}
        onChange={(e) => commit(e.currentTarget)}
        onKeyDown={(e) => {
          if (e.key === 'Enter') commit(e.currentTarget);
          const act = keyAction({ key: e.key, shift: e.shiftKey, alt: e.altKey, ctrl: e.ctrlKey || e.metaKey, numeric: true }, 'edit');
          if (act?.do === 'step') {
            e.preventDefault();
            e.stopPropagation();
            step(act.by);
          }
        }}
      />
      <span class="ct-steps">
        <button type="button" tabIndex={-1} aria-label={`${props.label}: more`} onClick={() => step(1)}>
          ▴
        </button>
        <button type="button" tabIndex={-1} aria-label={`${props.label}: less`} onClick={() => step(-1)}>
          ▾
        </button>
      </span>
    </div>
  );
}
