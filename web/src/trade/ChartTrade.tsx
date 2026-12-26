/**
 * Trading from the chart, TradingView's way (docs/brokers/order-fields.md):
 *
 * - `QuickTrade`: SELL and BUY at the chart's top left, under the symbol, with
 *   the bid and ask (the spread between) where the server streams NSE's book,
 *   else the last price. Either opens the quick order popover (its price the ask or the bid), or the
 *   full ticket once "Expand" was chosen. Shift+S / Shift+B open the full ticket.
 * - `TicketDock`: the order ticket (docs/design/order-ticket.md, v6: the
 *   owner's mockup), docked over the chart's right side or dragged anywhere by
 *   its header. The side and the broker, product and type pills; numbered cards
 *   in the order a trader decides (entry, a ladder's rungs, the bracket: the
 *   rulebook's stop and an optional target in R or an exit plan (lib/exit-plan),
 *   the quantity, sized by risk or by shares); beside them the ladder's or the
 *   position's preview and the trade's figures; Advanced (validity, disclosed,
 *   AMO, tag, the broker's own) and the order preview under them; Reset and a
 *   Buy/Sell button that says the whole order; Enter reviews it in the order
 *   preview, Enter again places. Its behaviour is lib/ticket-flow. Its entry,
 *   stop-loss and target are lines on the chart, dragged to set them
 *   (trade/paper-lines). From the BUY/SELL buttons it opens small, as a quick
 *   order popover, until expanded.
 * - `PaperLineX`: the × on a working paper order's line, to cancel it.
 *
 * PAPER only: every order goes to `/api/trade/orders`, the paper broker.
 * Loaded with the first NSE stock chart that shows the buttons.
 */
import { createEffect, createMemo, createResource, createSignal, For, type JSX, on, onCleanup, onMount, Show, untrack } from 'solid-js';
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
  newTag,
  toPaper,
  withLine,
  withType,
} from '../lib/order-model';
import { catalog } from '../lib/api';
import { api, type InstrumentFacts, istDate, type ManualOrder, mayHavePlaced, type Risk, type TradeSettings } from '../lib/trade';
import { clampToWindow, type Field, goLabel, keyAction, openTicket, parseLevel, PRODUCT_CHIPS, problemsByField, R_PRESETS, reviewTag, rewardOf, rTarget, ruleStopOf, SIZE_STEP, sizeOf, type SizeUnit, type Stage, stepValue, type StopBy } from '../lib/ticket-flow';
import { ALL_AT_TARGET, addRow, atText, draftOfPreset, draftProblem, type ExitDraft, exitWords, fallbackPresets, isPlainTarget, MAX_TARGETS, parseAt, type PresetInfo, ruleTrail, specOf, type TrailKind, trailWords, tranchesOf } from '../lib/exit-plan';
import {
  breakoutLimit,
  bufferOf,
  draftLadder,
  type EntryDraft,
  entryGoLabel,
  entryProblem,
  entrySentence,
  entrySpecOf,
  type EntryMode,
  exitsOf,
  gapOf,
  gapQty,
  type GapUnit,
  isExits,
  isLadder,
  type LadderInput,
  ladderAround,
  ladderLine,
  levelAbove,
  type LevelMode,
  MAX_RUNGS,
  MIN_RUNGS,
  rangeQty,
  rewardEach,
  riskEach,
  type RungEdit,
  rungStop,
  rungTarget,
  SINGLE,
  stopLevelOf,
  targetLevelOf,
} from '../lib/ladder';
import { cancelLine, type DraftLine, refreshBook, setTicketDraft, watchBook } from './paper-lines';
import VolHint from './VolHint';
import Slider, { SplitBar } from './Slider';
import { stopVerdict, volOf } from '../lib/vol';
import { multText, NAME, regimeReport, sizingMult, sizingRegime } from '../lib/regime';
import {
  effectiveRisk,
  fromUnit,
  parseRisk,
  parseStop,
  parseTargetR,
  priceRange,
  priceText,
  priceTicks,
  R_RANGE,
  R_TICKS,
  RISK_TICKS,
  riskRange,
  riskText,
  rOf,
  sharePcts,
  stopAt,
  stopDistance,
  stopRange,
  stopText,
  stopTicks,
  type StopUnit,
  targetText,
  TILT_RANGE,
  tiltWords,
  toUnit,
  vsLastWords,
} from '../lib/ticket-sliders';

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
  const quote = useQuote(() => props.market);
  const bid = () => quote()?.bid ?? props.last;
  const ask = () => quote()?.ask ?? props.last;
  const spread = () => {
    const q = quote();
    return q ? q.ask - q.bid : null;
  };
  return (
    <div class="ct-quick" onPointerDown={(e) => e.stopPropagation()} onDblClick={(e) => e.stopPropagation()}>
      <button class="ct-q ct-q-sell" data-tip={`Open a paper order ticket to sell ${symbolOfMarket(props.market)} (Shift+S)`} aria-label="Sell" onClick={() => props.onOpen('sell', bid())}>
        <span class="ct-q-word">SELL</span>
        <span class="num">{inr(bid())}</span>
      </button>
      <Show when={spread() !== null}>
        <span class="ct-q-spread num" data-tip="Spread between the best bid and best ask in NSE’s order book">
          {inr(spread())}
        </span>
      </Show>
      <button class="ct-q ct-q-buy" data-tip={`Open a paper order ticket to buy ${symbolOfMarket(props.market)} (Shift+B)`} aria-label="Buy" onClick={() => props.onOpen('buy', ask())}>
        <span class="ct-q-word">BUY</span>
        <span class="num">{inr(ask())}</span>
      </button>
    </div>
  );
}

// ---------------------------------------------------------------- the × on an order line

/** What a line's × cancels: the order, one rung of a ladder, a breakout, or an older ladder's unfilled rungs. */
const xWords = (s: Record<string, string | number | boolean>): string =>
  s.pkind !== 'entry'
    ? /^Leg \d+ · buy /.test(String(s.tip ?? '')) ? `${s.tip}. Click × to cancel this leg only. Other legs and their stops stay in place.` : 'Cancel this paper order'
    : String(s.eid).startsWith('b') ? 'Cancel this paper breakout' : 'Cancel the ladder’s unfilled legs. Shares already bought keep their stop.';

/** A working paper order's ×, beside its line's label at the right; a line with only a tip (a ladder's stop orders) shows an ⓘ with it. */
export function PaperLineX(props: { style: Record<string, string | number | boolean>; label: string | null; y: number; right: number; onEnter(): void; onLeave(): void }) {
  return (
    <div class="ct-x" style={{ top: `${props.y + 3}px`, right: `${props.right}px` }} onPointerEnter={props.onEnter} onPointerLeave={props.onLeave} onPointerDown={(e) => e.stopPropagation()} onDblClick={(e) => e.stopPropagation()}>
      {props.style.cancel ? (
        <button aria-label={xWords(props.style)} data-tip={`${xWords(props.style)}${props.style.oid ? `${xWords(props.style).endsWith('.') ? '' : '.'} Drag its line to change the price.` : ''}`} onClick={() => void cancelLine(props.style, props.label)}>
          ×
        </button>
      ) : (
        <span class="ct-x-tip" role="note" aria-label={String(props.style.tip)} data-tip={String(props.style.tip)}>
          ⓘ
        </span>
      )}
    </div>
  );
}

// ---------------------------------------------------------------- the ticket

const TYPES: { id: OrderType; label: string; tip: string }[] = [
  { id: 'market', label: 'Market', tip: 'Buy or sell now at the best available price' },
  { id: 'limit', label: 'Limit', tip: 'Buy or sell at this price or better' },
  { id: 'stop', label: 'Stop', tip: 'Places a market order once price reaches the trigger (SL-M)' },
  { id: 'stopLimit', label: 'Stop-limit', tip: 'Places a limit order once price reaches the trigger (SL)' },
];
/** Breakout and ladder: order types too, after the four in the one flat list of the type's select (paper buys only). */
const ENTRIES: { id: EntryMode; label: string; tip: string }[] = [
  { id: 'breakout', label: 'Breakout', tip: 'Breakout: buys when price crosses your level, either on touch or on a 5-min close above it' },
  { id: 'ladder', label: 'Ladder', tip: 'Ladder: spreads limit buys at lower and lower prices. Each leg is a separate trade with its own stop.' },
];
const BREAKOUT_ON: { id: 'touch' | 'close5m'; label: string; tip: string }[] = [
  { id: 'touch', label: 'On touch', tip: 'Buys as price trades through the level, using a stop-limit order at the broker' },
  { id: 'close5m', label: '5-min close', tip: 'Waits for a 5-min bar to close above the level, then places a limit order' },
];
const VALIDITIES: { id: 'day' | 'gtc'; label: string; tip: string }[] = [
  { id: 'day', label: 'Today', tip: 'Stays active until the end of the day' },
  { id: 'gtc', label: 'Until cancelled', tip: 'Placed again each session until it fills or you cancel it' },
];
const LAD_INPUTS: { id: LadderInput; label: string; tip: string }[] = [
  { id: 'gap', label: 'Gap', tip: 'Set a start price, the gap between legs and the number of legs. Each leg sits below the one before.' },
  { id: 'range', label: 'Range', tip: 'Set two prices and the number of legs. The legs are spaced evenly between them.' },
];
const GAP_UNITS: { id: GapUnit; label: string; tip: string }[] = [
  { id: 'pct', label: '%', tip: 'Set the gap as a percent of the start price' },
  { id: 'rs', label: '₹', tip: 'Set the gap in rupees' },
];
const STOP_MODES: { id: LevelMode; label: string; tip: string }[] = [
  { id: 'pct', label: '%', tip: 'Set each leg’s stop as a percent below its own buy price' },
  { id: 'rs', label: '₹', tip: 'Set each leg’s stop in rupees below its own buy price' },
  { id: 'same', label: 'Same', tip: 'Use one stop price for every leg' },
];
const TARGET_MODES: { id: LevelMode | 'none'; label: string; tip: string }[] = [
  { id: 'none', label: 'None', tip: 'Set no target. Each leg exits at its stop, when you close it or at the square-off.' },
  { id: 'pct', label: '%', tip: 'Set each leg’s target as a percent above its own buy price. It sells only that leg’s shares.' },
  { id: 'rs', label: '₹', tip: 'Set each leg’s target in rupees above its own buy price' },
  { id: 'same', label: 'Same', tip: 'Use one target price for every leg' },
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
  /** The order as reviewed (its body and sentence), sent as it is by Place. */
  const [frozen, setFrozen] = createSignal<{ body: ManualOrder; words: string } | null>(null);
  /** The tag of the last order content reviewed: the same content keeps it, a change gets a new one. */
  let tagFor: { key: string; tag: string } | null = null;
  /** The last order sent had no answer (it may have been placed): the next one keeps its tag, changed or not. */
  let unsure = false;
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
    // Dragged low, the header and the footer (the summary, the button) stay in view with some of the body to scroll.
    const head = root?.querySelector('.ct-head')?.clientHeight ?? 40;
    const foot = root?.querySelector<HTMLElement>('.ct-foot')?.offsetHeight ?? 120;
    const body = root?.querySelector('.ct-body')?.scrollHeight ?? 200;
    return clampToWindow(p, root?.offsetWidth ?? 300, head + foot + Math.min(body, 160), { width: innerWidth, height: innerHeight });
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
        // "Buy limit at" from the chart's menu is a single order.
        if (props.seed.type) setEd((d) => ({ ...d, mode: 'single' }));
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

  // The entry (docs/design/entries.md): a single order, a breakout at a level or a scale-in ladder; paper buys only.
  const [ed, setEd] = createSignal<EntryDraft>(SINGLE);
  const editEd = (patch: Partial<EntryDraft>) => setEd((d) => ({ ...d, ...patch }));
  const mode = (): EntryMode => ed().mode;
  const entryable = () => t().side === 'buy' && t().broker === 'paper';
  createEffect(() => {
    if (!entryable() && untrack(mode) !== 'single') setEd((d) => ({ ...d, mode: 'single' }));
  });
  const pickEntry = (m: EntryMode) => {
    const l = untrack(last) ?? untrack(t).price;
    const d = untrack(ed);
    if (m === 'breakout' && d.level === null && l) editEd({ mode: m, level: levelAbove(l, untrack(tick)) });
    else if (m === 'ladder' && (d.start === null || d.from === null || d.to === null) && l) {
      // From the price down; each rung's stop the rulebook's closest percent under its own buy.
      const around = ladderAround(l, untrack(tick));
      editEd({ mode: m, ...around, start: around.from, stopValue: d.stopMode === 'pct' ? (untrack(rules)?.minStopPct ?? d.stopValue) : d.stopValue });
    } else editEd({ mode: m });
    if (m !== 'single') set({ validity: 'day' });
  };
  const gapIn = () => mode() === 'ladder' && ed().input === 'gap';
  // The ladder (docs/design/entries.md): its rungs from the gap or the two ends, each rung's own stop and target.
  const ladAny = createMemo(() => (mode() === 'ladder' ? draftLadder(ed(), t().qty ?? 0, instrument().lot, tick()) : null));
  const lad = () => {
    const l = ladAny();
    return l && isLadder(l) ? l : null;
  };
  /** The gap input's prices, even before any shares are typed. */
  const gapPrices = createMemo(() => {
    if (!gapIn()) return [];
    const g = gapOf(ed(), tick());
    return 'prices' in g ? g.prices : [];
  });
  const pickInput = (i: LadderInput) => {
    const d = untrack(ed);
    const [top, bottom] = [untrack(ladTop), untrack(ladBottom)];
    if (i === 'range' && (d.from === null || d.to === null || d.input === 'gap')) editEd({ input: i, from: top, to: bottom ?? d.to });
    else if (i === 'gap') editEd({ input: i, start: top ?? d.start });
    else editEd({ input: i });
  };
  /** Same qty off: the list, each rung's shares typed (from the one quantity); on: one quantity again. */
  const pickSame = (on: boolean) => {
    if (!on && untrack(unit) !== 'qty') setUnit('qty');
    editEd({ sameQty: on, edits: [] });
  };
  const editRung = (i: number, patch: RungEdit) =>
    setEd((d) => {
      const edits = [...d.edits];
      edits[i] = { ...edits[i], ...patch };
      return { ...d, edits };
    });
  const ladTop = () => lad()?.rungs[0]?.price ?? (gapIn() ? (gapPrices()[0] ?? ed().start) : ed().from !== null && ed().to !== null ? onTick(Math.max(ed().from!, ed().to!), tick()) : null);
  const ladBottom = () => lad()?.rungs.at(-1)?.price ?? (gapIn() ? (gapPrices().at(-1) ?? null) : ed().from !== null && ed().to !== null ? onTick(Math.min(ed().from!, ed().to!), tick()) : null);
  const ladExits = createMemo(() => {
    const l = lad();
    const st = stopLevelOf(ed());
    if (!l || !st) return null;
    const e = exitsOf(l, st, targetLevelOf(ed()), tick());
    return isExits(e) ? e : null;
  });
  /** Each rung's stop (or target) at the top and the bottom, for the rows' notes. */
  const ladSpan = (k: 'stop' | 'target'): string => {
    const e = ladExits();
    const a = e?.[0]?.[k];
    const b = e?.at(-1)?.[k];
    return a == null || b == null ? '' : a === b ? `₹${inr(a)} each` : `₹${inr(a)} … ₹${inr(b)}`;
  };
  const ladRisk = () => {
    const l = lad();
    const e = ladExits();
    return l && e ? riskEach(l, e) : null;
  };
  /** The order the entry is: a breakout's stop-limit (touch) or limit (close), a ladder's top rung (its lowest stop, no one target) for the checks. */
  const eff = createMemo((): TicketState => {
    const x = t();
    const d = ed();
    if (d.mode === 'breakout') return d.on === 'touch' ? { ...x, type: 'stopLimit', trigger: d.level, price: breakoutLimit(d, tick()) } : { ...x, type: 'limit', trigger: null, price: breakoutLimit(d, tick()) };
    if (d.mode === 'ladder') {
      const low = ladExits()?.reduce((m, e) => Math.min(m, e.stop), Infinity);
      return { ...x, type: 'limit', trigger: null, price: ladTop(), stopOn: true, stopLoss: low !== undefined && Number.isFinite(low) ? low : null, targetOn: false };
    }
    return x;
  });
  const order = () => orderOf(eff(), instrument());
  const mtf = () => (facts() ? facts()!.mtf : mtfList() ? { eligible: mtfList()!.on, leverage: mtfList()!.leverage } : { eligible: false, leverage: null });
  const now = () => ({ last: last(), lower: circuit()?.lower ?? null, upper: circuit()?.upper ?? null, mtf: mtf().eligible, open: facts()?.open ?? sessionAt(Date.now()).state === 'open' });
  const entry = () => (mode() === 'ladder' ? (lad()?.avg ?? (ladTop() !== null && ladBottom() !== null ? (ladTop()! + ladBottom()!) / 2 : ladTop())) : entryOf(eff(), last()));
  const side = () => t().side;
  const caps = () => CAPS[t().broker];
  /** A stop-loss and a target can be set: a buy, or any order at a broker that takes them on a sell. */
  const bracketable = () => side() === 'buy' || t().broker !== 'paper';
  const stopRequired = () => caps().stopRequired && side() === 'buy' && t().product !== 'delivery';
  const capital = () => rules()?.capital ?? risk()?.capital ?? 0;

  // The stop's normal daily move (lib/vol, the owner's, NSE stocks): the slider's "× move" unit and its noise zone.
  const [vol] = createResource(() => props.market.endsWith('_NS') && props.market, (m) => volOf(m, authHeaders()));
  const sigma = () => vol()?.sigma1 ?? null;
  // "Scale risk by market regime" on: today's multiplier under 1 sizes the risk down (lib/regime, as the Trade Plan's).
  const [regime] = createResource(() => regimeReport());
  /** The server's regime in force (stale or missing: none), with the switch on: what sizes Auto mode and the tickets too. */
  const regimeToday = () => {
    const g = regime();
    return g?.kind === 'ok' ? sizingRegime(g.report) : null;
  };
  const regimeMult = () => {
    const g = regime();
    return g?.kind === 'ok' ? sizingMult(g.report) : null;
  };
  const [regimeWhy, setRegimeWhy] = createSignal(false);
  /** The stop slider's unit, kept in this browser; "× move" only with a forecast. */
  const [stopUnitPick, setStopUnitPick] = createSignal<StopUnit>(readStopUnit());
  const stopUnit = (): StopUnit => (stopUnitPick() === 'sigma' && !sigma() ? 'pct' : stopUnitPick());
  const pickStopUnit = (u: StopUnit) => {
    setStopUnitPick(u);
    try {
      localStorage.setItem(STOP_UNIT_KEY, u);
    } catch {
      /* private mode */
    }
  };
  const paperCnc = () => side() === 'buy' && t().product === 'delivery' && t().broker === 'paper';
  /** Sized by risk can be: a buy, the rules known, and a stop (a ladder's legs each have one) — not a ladder typed leg by leg. */
  const riskable = () => side() === 'buy' && !!rules() && (mode() === 'ladder' ? !(gapIn() && !ed().sameQty) : t().stopOn && !paperCnc());
  /** The size's unit in force: risk while it can be, else the shares typed. */
  const effUnit = (): SizeUnit => (riskable() ? unit() : 'qty');

  // The exit (docs/design/exit-plans.md): all at the target by default; an exit plan picked beside it. Paper buys
  // with a stop only (a managed position); picked in the full ticket, and still sent from the quick one.
  const [presets, setPresets] = createSignal<PresetInfo[]>(fallbackPresets());
  void api.exitPresets().then((r) => r.ok && r.value.length && setPresets(r.value));
  const [exit, setExitDraft] = createSignal<ExitDraft>(ALL_AT_TARGET);
  const [exitOpen, setExitOpen] = createSignal(false);
  /** A named preset edited is a custom plan: the server fills a preset's own figures under what is left out. */
  const editExit = (patch: Partial<ExitDraft>) => setExitDraft((d) => ({ ...d, ...patch, preset: patch.preset ?? (d.preset === 'rulebook' || d.preset === 'thirds' ? 'custom' : d.preset) }));
  // Not a ladder: each rung has its own stop and target, no plan of targets in parts.
  const exitable = () => side() === 'buy' && t().broker === 'paper' && t().product !== 'delivery' && t().stopOn && mode() !== 'ladder';
  const planned = () => exitable() && exit().preset !== 'allAtTarget';
  const exitStop = () => (t().stopOn ? t().stopLoss : null);
  const tranches = createMemo(() => (exitable() ? tranchesOf(exit(), { entry: entry(), stop: exitStop(), qty: t().qty ?? 0, target: t().targetOn ? t().target : null, tick: tick() }) : []));
  const words = createMemo(() => exitWords(exit(), tranches(), t().qty ?? 0));
  const exitProblem = createMemo(() => (exitable() ? draftProblem(exit(), { entry: entry(), stop: exitStop(), tick: tick(), intraday: t().product === 'intraday', squareOff: rules()?.squareOff }) : null));
  const sentPlan = createMemo(() => {
    const spec = exitable() ? specOf(exit()) : null;
    // No target: a trail or a time exit alone is a plan of no targets.
    if (spec?.preset === 'allAtTarget' && !t().targetOn) return { ...spec, preset: 'custom' as const };
    return spec;
  });
  const pickPreset = (id: string) => {
    const p = presets().find((x) => x.id === id);
    if (!p) return;
    setExitDraft((d) => draftOfPreset(p, d, untrack(t).targetOn ? untrack(t).target : null));
    // All at target is the target row's price; a plan's targets replace it.
    if (p.id === 'allAtTarget') set({ targetOn: untrack(t).target !== null });
    else set({ targetOn: false });
  };
  /** The server's word on the plan (its warnings, or why it would refuse), asked a moment after the last change. */
  const [checked, setChecked] = createSignal<{ key: string; warnings: string[]; error: string | null } | null>(null);
  const checkKey = () => {
    const spec = sentPlan();
    const e = entry();
    const st = exitStop();
    const q = t().qty ?? 0;
    if (!spec || exitProblem() || e === null || st === null || !(q > 0)) return null;
    return JSON.stringify({ market: props.market, qty: q, entry: e, stop: st, product: t().product === 'mtf' ? 'mtf' : 'intraday', exitPlan: { ...spec, ...(spec.preset === 'allAtTarget' ? { target: t().target ?? undefined } : {}) } });
  };
  createEffect(() => {
    const key = checkKey();
    if (!key) return;
    const timer = setTimeout(() => {
      void api.checkExitPlan(JSON.parse(key)).then((r) => {
        if (checkKey() !== key) return;
        if (r.ok) setChecked({ key, warnings: r.value.warnings, error: null });
        else if (r.trouble.kind === 'refused') setChecked({ key, warnings: [], error: r.trouble.text.replace(/^The server refused this: /, '') });
      });
    }, 350);
    onCleanup(() => clearTimeout(timer));
  });
  const serverSays = () => {
    const c = checked();
    return c && c.key === checkKey() ? c : null;
  };
  const planError = () => exitProblem() ?? serverSays()?.error ?? null;

  // The rulebook's stop follows the entry until the stop is moved by hand.
  createEffect(() => {
    // Frozen while the review is shown: what is placed is what was reviewed.
    if (stage() === 'review') return;
    const x = t();
    // A ladder's rungs each have their own stop (the ladder's rows).
    if (x.side !== 'buy' || !x.stopOn || stopBy() === null || mode() === 'ladder') return;
    const rs = ruleStopOf('buy', entry(), stopRules(), day()?.dayLow ?? null, day()?.atrDaily ?? null, tick());
    if (!rs) return;
    if (rs.price !== x.stopLoss) set({ stopLoss: rs.price });
    if (rs.by !== untrack(stopBy)) setStopBy(rs.by);
  });
  // A target picked as R follows the entry and the stop until moved by hand.
  createEffect(() => {
    if (stage() === 'review') return;
    const x = t();
    const r = targetR();
    if (!x.targetOn || r === null || mode() === 'ladder') return;
    const at = rTarget(x.side, entry(), x.stopOn ? x.stopLoss : null, r, tick());
    if (at !== null && at !== x.target) set({ target: at });
  });
  // Sized by risk: the shares follow the entry, the stop and the risk typed.
  const sizeValue = (u: 'pct' | 'rs') => sizeText()[u] ?? (u === 'pct' ? (rules()?.riskPct ?? 0.5) : Math.round((capital() * (rules()?.riskPct ?? 0.5)) / 100));
  const sizing = createMemo(() => {
    const u = effUnit();
    const x = t();
    if (mode() === 'ladder' && u !== 'qty') {
      // Every rung filled and stopped out at its own stop loses at most the risk asked (× the regime's, when scaling).
      const budget = (u === 'pct' ? (capital() * sizeValue('pct')) / 100 : sizeValue('rs')) * (regimeMult() ?? 1);
      const top = ladTop();
      const maxNotional = rules()?.maxNotionalPct ? (capital() * rules()!.maxNotionalPct) / 100 : undefined;
      const lot = instrument().lot;
      if (ed().input === 'gap') {
        // The shares per rung (Same qty).
        const qty = gapQty(budget, ed(), { lot, tick: tick(), maxNotional });
        const byRisk = gapQty(budget, ed(), { lot, tick: tick() });
        return { qty, riskRs: null, capped: maxNotional !== undefined && qty < byRisk };
      }
      const maxQty = maxNotional && top ? Math.floor(maxNotional / top) : undefined;
      const qty = rangeQty(budget, ed(), { lot, tick: tick(), maxQty });
      // Held back by the largest position: fewer shares than the risk alone gives.
      return { qty, riskRs: null, capped: maxQty !== undefined && qty < rangeQty(budget, ed(), { lot, tick: tick() }) };
    }
    // The regime scales the risk's shares before the largest-position cap, as the server sizes Auto mode's and the tickets (lib/regime-qty).
    const z = sizeOf(u, u === 'qty' ? x.qty : sizeValue(u), { side: x.side, entry: entry(), stop: x.stopOn ? x.stopLoss : null, capital: capital(), maxNotionalPct: rules()?.maxNotionalPct, multiplier: regimeMult() });
    return u === 'qty' ? z : { ...z, byRisk: z.full };
  });
  createEffect(() => {
    if (stage() === 'review' || effUnit() === 'qty') return;
    const q = sizing().qty || null;
    // A gap ladder sized by risk: the shares per rung (Same qty); the total follows the rungs below.
    if (gapIn()) {
      if (ed().sameQty && q !== untrack(ed).rungQty) editEd({ rungQty: q });
      return;
    }
    if (q !== untrack(t).qty) set({ qty: q });
  });
  // A gap ladder's total is its rungs' shares.
  createEffect(() => {
    if (stage() === 'review' || !gapIn()) return;
    const l = lad();
    const q = l ? l.rungs.reduce((a, r) => a + r.qty, 0) : null;
    if (q !== untrack(t).qty) set({ qty: q });
  });

  // The ticket's lines on the chart, and a drag on them back into the fields.
  createEffect(() => {
    const m = mode();
    const lines: DraftLine[] = m === 'single' ? ticketLines(t(), last()) : m === 'ladder' ? [] : ticketLines(eff(), last()).filter((l) => l.field === 'stopLoss' || l.field === 'target');
    const q = t().qty ?? 0;
    if (m === 'breakout' && ed().level !== null) {
      const lim = breakoutLimit(ed(), tick());
      lines.unshift({ field: 'level', price: ed().level!, label: `Breakout ↑ buy ${q} · ${ed().on === 'touch' ? 'on touch' : 'on a 5-min close'} · up to ${inr(lim)}`, tone: 'buy' });
    }
    if (m === 'ladder') {
      // The rungs: the start (or the two ends) dragged, the ones between follow; each rung's stop and target, quiet.
      const l = lad();
      const gap = ed().input === 'gap';
      const rungs = l ? l.rungs : (gap ? gapPrices() : [ladTop(), ladBottom()].filter((x): x is number => x !== null)).map((price) => ({ price, qty: 0 }));
      const ex = ladExits();
      rungs.forEach((r, i) => {
        const end = i === 0 ? (gap ? 'ladderStart' : 'ladderFrom') : i === rungs.length - 1 && !gap ? 'ladderTo' : null;
        // Named at the top and the bottom only: the rungs between are often a few pixels apart.
        const named = i === 0 || i === rungs.length - 1;
        lines.unshift({ field: end ?? `rung${i + 1}`, price: r.price, label: named ? `${i === 0 ? `Ladder · L1` : `L${i + 1}`}${r.qty ? ` · buy ${r.qty}` : ''}` : '', tone: 'buy', fixed: !end });
        // The top's and the bottom's stop and target only: the rest lie between, every one in the rows' notes.
        const e = i === 0 || i === rungs.length - 1 ? ex?.[i] : undefined;
        if (e) lines.push({ field: `rung${i + 1}`, price: e.stop, label: `L${i + 1} stop`, tone: 'sl', fixed: true });
        if (e?.target != null) lines.push({ field: `rung${i + 1}`, price: e.target, label: `L${i + 1} target`, tone: 'tp', fixed: true });
      });
    }
    // An exit plan's targets, a dashed line each: TP1 50% +₹2,400.
    if (planned()) for (const tr of tranches()) lines.push({ field: `tp${tr.n}`, price: tr.price, label: `TP${tr.n} ${Math.round(tr.pct)}% +₹${inr(tr.reward, 0)}`, tone: 'tp' });
    setTicketDraft(props.chartId, {
      market: props.market,
      lines,
      move: (field, price) => {
        // Not while the order is on its way (as Edit, Esc and Reset): its answer closes the ticket or says what failed.
        if (untrack(busy)) return;
        // A line dragged while the review shows changes the order: back to edit, to be reviewed again (Place sends only what was reviewed).
        if (untrack(stage) === 'review') {
          setStage('edit');
          setSendError(null);
        }
        if (field === 'level') {
          const at = onTick(price, untrack(tick));
          const from = untrack(ed).level;
          editEd({ level: at });
          // The stop and target come along, as with a dragged entry.
          if (from !== null) setT((x) => ({ ...x, stopLoss: x.stopOn && x.stopLoss !== null ? onTick(x.stopLoss + at - from, untrack(tick)) : x.stopLoss, target: x.targetOn && x.target !== null && untrack(targetR) === null ? onTick(x.target + at - from, untrack(tick)) : x.target }));
          return;
        }
        if (field === 'ladderStart') return editEd({ start: onTick(price, untrack(tick)) });
        if (field === 'ladderFrom' || field === 'ladderTo') {
          const at = onTick(price, untrack(tick));
          const [top, bottom] = [untrack(ladTop), untrack(ladBottom)];
          return field === 'ladderFrom' ? editEd({ from: at, to: bottom }) : editEd({ from: top, to: at });
        }
        if (field.startsWith('rung')) return;
        if (field.startsWith('tp')) {
          const row = untrack(tranches)[Number(field.slice(2)) - 1]?.of[0];
          if (row === undefined) return;
          const at = onTick(price, untrack(tick), 'up');
          return editExit({ preset: 'custom', rows: untrack(exit).rows.map((r, i) => (i === row ? { ...r, at: { kind: 'price', value: at } } : r)) });
        }
        if (field === 'stopLoss') setStopBy(null);
        if (field === 'target') setTargetR(null);
        setT((x) => withLine(x, field as 'price' | 'trigger' | 'stopLoss' | 'target', price, untrack(tick)));
      },
    });
  });
  onCleanup(() => setTicketDraft(props.chartId, null));

  const problems = createMemo(() => {
    const m = mode();
    // A breakout's or a ladder's own checks stand for the generated order's trigger and price.
    const base = orderProblems(order(), now()).filter((p) => m === 'single' || !/stop triggers|^Enter a (trigger|limit) price|below the last price/.test(p));
    const x = t();
    const own = entryProblem(ed(), { last: last(), stop: x.stopOn ? x.stopLoss : null, target: x.targetOn ? x.target : null, product: x.product, qty: x.qty ?? 0, lot: instrument().lot, tick: tick(), side: x.side, paper: x.broker === 'paper' });
    return [...base, ...(own ? [own] : [])];
  });
  const shown = createMemo(() => {
    const { by } = problemsByField(problems());
    // A problem whose field is not on the ticket now is shown with the general ones.
    const visible = new Set<Field>(['side', 'product', 'type', 'qty', 'general']);
    if (needsTrigger(t().type) && mode() === 'single') visible.add('trigger');
    if (needsPrice(t().type) || mode() !== 'single') visible.add('price');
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

  /** A ladder's reward: every rung filled and sold at its own target; null without targets. */
  const ladReward = () => {
    const l = lad();
    const e = ladExits();
    return l && e && targetLevelOf(ed()) ? rewardEach(l, e) : null;
  };
  const rr = () => {
    if (mode() === 'ladder') {
      // Per share on average, every rung filled: each at its own stop and target.
      const q = t().qty ?? 0;
      const risk = ladRisk();
      const rw = ladReward();
      return { risk: risk !== null && q > 0 ? risk / q : null, reward: rw !== null && q > 0 ? rw / q : null, rr: risk && rw !== null ? rw / risk : null };
    }
    const base = riskReward(side(), entry(), t().stopOn ? t().stopLoss : null, t().targetOn ? t().target : null);
    // An exit plan's reward: every target hit, in rupees, over the risk.
    const total = planned() ? words().total : null;
    const q = t().qty ?? 0;
    if (total === null || !(q > 0) || base.risk === null || !(base.risk > 0)) return base;
    return { risk: base.risk, reward: total / q, rr: total / (base.risk * q) };
  };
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
    if (!bad && planError()) {
      if (compact()) expand();
      setExitOpen(true);
      queueMicrotask(() => root?.querySelector<HTMLElement>('.ct-exitbox input, .ct-exitbox button')?.focus());
      return;
    }
    if (bad) {
      if (bad === 'advanced' || bad === 'validity') setAdvanced(true);
      if (compact() && !['type', 'trigger', 'price', 'stopLoss', 'qty'].includes(bad)) expand();
      queueMicrotask(() => focusField(bad));
      return;
    }
    setSendError(null);
    // The order as it will be sent, frozen with the review: nothing that follows the price changes it now.
    const body = bodyOf();
    const key = JSON.stringify({ ...body, tag: undefined });
    // One tag per order content: the same order sent again (a double click, a retry) is the one placed; an edited one is new.
    tagFor = reviewTag(tagFor, key, untrack(t).tag, newTag, unsure);
    const tag = tagFor.tag;
    body.tag = tag;
    setFrozen({ body, words: reviewWords() + exitSentence() });
    setStage('review');
    if (tag !== untrack(t).tag) set({ tag });
    queueMicrotask(() => {
      root?.querySelector<HTMLElement>('.ct-place')?.focus();
      // The order preview becomes the review: brought into view in the body.
      root?.querySelector<HTMLElement>('.ct-preview')?.scrollIntoView({ block: 'nearest' });
    });
  };
  const back = () => {
    // Not while the order is on its way: its answer closes the ticket.
    if (busy()) return;
    setStage('edit');
    setSendError(null);
    queueMicrotask(focusEntry);
  };
  /** The body for `/api/trade/orders`: the order, a breakout's or ladder's entry, the exit plan. */
  const bodyOf = (): ManualOrder => {
    const body = toPaper(order());
    // A buy sized by risk with the regime under ×1 (a single order, or a ladder's risk for all legs): the server keeps the regime with the position(s).
    if (body.side === 'buy' && effUnit() !== 'qty' && regimeMult() !== null) body.regimeSized = true;
    const how = entrySpecOf(ed(), tick(), instrument().lot, t().qty ?? 0);
    if (how) {
      // The server makes the breakout's or the ladder's orders from it.
      body.entry = how;
      delete body.validity;
    }
    const spec = sentPlan();
    if (spec) {
      // A plan's targets replace the target; all at target with a trail or time exit keeps it beside the plan.
      if (spec.preset !== 'allAtTarget') delete body.target;
      body.exitPlan = spec;
    }
    return body;
  };
  const place = async () => {
    const f = frozen();
    if (busy() || !f || stage() !== 'review') return;
    // The review's order against the market now: moved so that it no longer holds (a stop now over the price), it goes back to edit.
    const now = problems();
    if (now.length) {
      setStage('edit');
      setSendError(`The market moved since the review: ${now[0]}. Check the ticket and review it again.`);
      return;
    }
    setBusy(true);
    setSendError(null);
    const got = await api.place(f.body);
    setBusy(false);
    if (!got.ok) {
      // No answer: it may have been placed, so the next send keeps this tag (the server answers that one, never a second).
      // A refusal is an answer (nothing placed under the tag).
      unsure = mayHavePlaced(got.trouble);
      setSendError(got.trouble.text);
      // Place was disabled while it went: the keys (Enter again, Esc to edit) back on it.
      queueMicrotask(() => root?.querySelector<HTMLElement>('.ct-place')?.focus());
      return;
    }
    unsure = false;
    const st = got.value.status;
    const what = mode() === 'breakout' ? 'breakout' : mode() === 'ladder' ? 'ladder' : t().side;
    if (got.value.repeat) {
      // The tag was used today: the server answered the order placed then, not this one.
      toast({ tone: 'warn', title: `Already placed: the earlier paper ${what} was returned`, body: [`Nothing new was placed. Earlier: ${got.value.message ?? st}`, ...got.value.warnings].join(' · ') }, 8_000);
    } else {
      const said = [got.value.message ?? f.words, ...got.value.warnings].join(' · ');
      const done = st === 'filled' ? 'filled' : st === 'cancelled' ? 'cancelled' : st === 'armed' ? 'armed' : st === 'partial' ? 'partly placed' : 'placed';
      toast({ tone: st === 'cancelled' || st === 'partial' || got.value.warnings.length ? 'warn' : 'info', title: `Paper ${what} ${done}: ${f.body.qty} ${symbol()}`, body: said }, 6_000);
    }
    void refreshBook();
    props.onClose();
  };
  /** The order in one sentence: the single order's, or the breakout's or ladder's. */
  const reviewWords = (): string => {
    if (mode() === 'single') return summary(t(), symbol(), last());
    const x = t();
    return entrySentence(ed(), { qty: x.qty ?? 0, symbol: symbol(), product: x.product, stop: x.stopOn ? x.stopLoss : null, target: x.targetOn && !planned() ? x.target : null, tick: tick(), l: lad() });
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
  const pickProduct = (p: Product) => {
    if (p === 'intraday' && untrack(ed).validity === 'gtc') editEd({ validity: 'day' });
    setProduct(p);
  };
  const setProduct = (p: Product) =>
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
    const sl = t().stopLoss !== null ? ` At the broker this is a stop-limit order with its limit ${rules()?.slLimitGapPct ?? 0.5}% lower (₹${inr(onTick(t().stopLoss! * (1 - (rules()?.slLimitGapPct ?? 0.5) / 100), tick(), 'down'))}).` : '';
    return `Set by your trading rules: the lowest of today’s low, ${r.minStopPct}% below entry and ${r.atrStopMult} × daily ATR below entry. Here it is ${words}${day() ? '' : ' (today’s low and ATR are not available, as this stock is not in the Trade Plan)'}. It moves with the entry until you change it.${sl}`;
  };

  const reward = () => {
    if (mode() === 'ladder') {
      const rw = ladReward();
      const r = ladRisk();
      return rw !== null && rw > 0 ? { rs: rw, r: r !== null && r > 0 ? rw / r : null } : null;
    }
    if (!planned()) return rewardOf(side(), entry(), t().stopOn ? t().stopLoss : null, t().targetOn ? t().target : null, t().qty);
    const total = words().total;
    const r = riskRs();
    return total !== null && total > 0 ? { rs: total, r: r !== null && r > 0 ? total / r : null } : null;
  };
  /** The exit area's toggle: what it folds to, a caret, and the area below it open or not. */
  const ExitToggle = (p: { text: string }) => (
    <Show when={exitable()} fallback={<span>{p.text}</span>}>
      <button class="ct-exit-toggle" aria-expanded={exitOpen()} aria-controls="ct-exitbox" data-tip="Choose how to exit: everything at the target, Thirds, Rulebook or your own targets. You can add a breakeven stop, a trailing stop or a time exit." onClick={() => setExitOpen(!exitOpen())}>
        <span aria-hidden="true">{exitOpen() ? '▾' : '▸'}</span>
        <span class="ct-exit-text">{p.text}</span>
      </button>
    </Show>
  );
  /** The exit in the review's sentence: each target's shares and price, the rest, breakeven, the trail, the time. */
  const exitSentence = (): string => {
    if (!exitable()) return '';
    const d = exit();
    const extra = [...(d.trail ? [`trail ${trailWords(d.trail)}`] : []), ...(d.timeAt ? [`out at ${d.timeAt}`] : [])];
    if (!planned()) return extra.length ? ` · ${extra.join(' · ')}` : '';
    const rest = (t().qty ?? 0) - tranches().reduce((a, x) => a + x.qty, 0);
    const parts = tranches().map((x) => `TP${x.n} ${x.qty} @ ₹${inr(x.price)}`);
    if (rest > 0) parts.push(`${rest} on the ${d.trail ? 'trail' : 'stop'}`);
    return ` · exits: ${[...parts, ...(d.breakeven ? ['breakeven after TP1'] : []), ...extra].join(', ')}`;
  };
  const TRAIL_KINDS: { id: TrailKind; label: string; tip: string; step: number }[] = [
    { id: 'emaAtr', label: 'EMA − ATR', tip: 'Trail the stop k × ATR(14) below the 5-min EMA, as in your trading rules', step: 0.1 },
    { id: 'atr', label: 'ATR', tip: 'Trail the stop k × ATR(14) below the best 5-min bar', step: 0.1 },
    { id: 'pct', label: '%', tip: 'Trail the stop a set percent below the highest price since the trail started', step: 0.1 },
    { id: 'points', label: '₹', tip: 'Trail the stop a set number of rupees below the highest price since the trail started', step: 0.5 },
  ];
  /** The exit area opened: the presets, a plan's targets as a small table, then breakeven, a trail and a time exit. */
  const ExitBox = () => {
    const about = () => presets().find((p) => p.id === exit().preset)?.about ?? '';
    const rest = () => ({ qty: Math.max(0, (t().qty ?? 0) - tranches().reduce((a, x) => a + x.qty, 0)), pct: Math.max(0, Math.round((100 - exit().rows.reduce((a, r) => a + r.pct, 0)) * 100) / 100) });
    /** A row's tranche (none when merged into the one before for too few shares). */
    const trOf = (i: number) => tranches().find((x) => x.of[0] === i) ?? null;
    const setRow = (i: number, patch: Partial<ExitDraft['rows'][number]>) => editExit({ rows: exit().rows.map((r, k) => (k === i ? { ...r, ...patch } : r)) });
    const trailFor = (kind: TrailKind) => {
      const base = ruleTrail(rules() ?? {});
      if (kind === 'emaAtr') return base;
      if (kind === 'atr') return { kind, value: 2, afterFirstTarget: true };
      if (kind === 'pct') return { kind, value: 1, afterFirstTarget: true };
      return { kind, value: Math.max(tick(), onTick((entry() ?? 100) * 0.01, tick())), afterFirstTarget: true };
    };
    const kindOf = () => TRAIL_KINDS.find((k) => k.id === exit().trail?.kind) ?? TRAIL_KINDS[0]!;
    return (
      <div class="ct-exitbox" id="ct-exitbox" data-field="exit">
        <Seg label="Exit plan" class="ct-presets" items={presets().map((p) => ({ id: p.id, label: p.name, tip: p.about }))} value={exit().preset} onPick={pickPreset} />
        <p class="ct-note">{about()}</p>
        <Show when={planned()}>
          <table class="ct-tps num">
            <thead>
              <tr>
                <th scope="col" aria-label="Target" />
                <th scope="col" data-tip="Enter a price, a multiple of your stop distance (1.5r) or a percent move (4%)">At</th>
                <th scope="col">%</th>
                <th scope="col">Shares</th>
                <th scope="col">Reward</th>
                <th scope="col" aria-label="Remove" />
              </tr>
            </thead>
            <tbody>
              <For each={exit().rows}>
                {(r, i) => (
                  <tr classList={{ merged: !trOf(i()) }}>
                    <th scope="row">TP{i() + 1}</th>
                    <td>
                      <input
                        class="ct-tp-in"
                        inputMode="decimal"
                        aria-label={`Target ${i() + 1}: a price, R (1.5r) or a move (4%)`}
                        title={trOf(i()) ? `₹${inr(trOf(i())!.price)}` : 'Merged with the target before it, because there are too few shares to split'}
                        value={atText(r.at)}
                        onFocus={(e) => e.currentTarget.select()}
                        onChange={(e) => {
                          const a = parseAt(e.currentTarget.value);
                          if (a) setRow(i(), { at: a });
                          e.currentTarget.value = atText(a ?? r.at);
                        }}
                        onKeyDown={(e) => e.key === 'Enter' && e.currentTarget.dispatchEvent(new Event('change'))}
                      />
                    </td>
                    <td>
                      <input
                        class="ct-tp-in ct-tp-pct"
                        inputMode="decimal"
                        aria-label={`Target ${i() + 1}: percent of the position`}
                        value={String(Math.round(r.pct * 10) / 10)}
                        onFocus={(e) => e.currentTarget.select()}
                        onChange={(e) => {
                          const v = Number(e.currentTarget.value.replace(/[%\s]/g, ''));
                          if (v > 0 && v <= 100) setRow(i(), { pct: v });
                          e.currentTarget.value = String(Math.round((v > 0 && v <= 100 ? v : r.pct) * 10) / 10);
                        }}
                        onKeyDown={(e) => e.key === 'Enter' && e.currentTarget.dispatchEvent(new Event('change'))}
                      />
                    </td>
                    <td>{trOf(i()) ? trOf(i())!.qty.toLocaleString('en-IN') : '–'}</td>
                    <td class="ct-reward">{trOf(i()) ? `+₹${inr(trOf(i())!.reward, 0)}` : 'merged'}</td>
                    <td>
                      <button class="ct-x-mini" aria-label={`Remove target ${i() + 1}`} data-tip="Remove this target" onClick={() => editExit({ preset: 'custom', rows: exit().rows.filter((_, k) => k !== i()) })}>
                        ×
                      </button>
                    </td>
                  </tr>
                )}
              </For>
              <Show when={rest().pct > 0 || rest().qty > 0}>
                <tr class="ct-tp-rest">
                  <th scope="row">Rest</th>
                  <td>{exit().trail ? `trail ${trailWords(exit().trail!)}` : 'stop'}</td>
                  <td>{Math.round(rest().pct * 10) / 10}</td>
                  <td>{rest().qty.toLocaleString('en-IN')}</td>
                  <td />
                  <td />
                </tr>
              </Show>
            </tbody>
          </table>
          <Show when={exit().rows.length < MAX_TARGETS}>
            <button
              class="ct-add ct-tp-add"
              onClick={() => {
                const lastP = tranches().at(-1)?.price;
                const e = entry();
                const st = exitStop();
                setExitDraft(addRow(exit(), lastP !== undefined && e !== null && st !== null && e > st ? (lastP - e) / (e - st) : null));
              }}
            >
              + Add target
            </button>
          </Show>
        </Show>
        <div class="ct-opts">
          <Show when={planned()}>
            <label class="ct-check" data-tip="Move the stop to your entry price once the first target sells">
              <input type="checkbox" checked={exit().breakeven} onChange={(e) => editExit({ breakeven: e.currentTarget.checked })} />
              <span>Breakeven after TP1</span>
            </label>
          </Show>
          <div class="ct-opt ct-opt-trail">
            <label class="ct-check" data-tip={planned() && exit().rows.length ? 'Raise the stop as price rises, starting once the first target sells' : 'Raise the stop as price rises, starting from the fill'}>
              <input type="checkbox" checked={!!exit().trail} onChange={(e) => editExit({ trail: e.currentTarget.checked ? trailFor('emaAtr') : null })} />
              <span>Trail</span>
            </label>
            <Show when={exit().trail}>
              {(tr) => (
                <>
                  <Pick label="Trail kind" items={TRAIL_KINDS.map((k) => ({ id: k.id, label: k.label, tip: k.tip }))} value={tr().kind} onPick={(k) => editExit({ trail: trailFor(k) })} />
                  <Stepper label={`Trail: ${kindOf().id === 'pct' ? 'percent' : kindOf().id === 'points' ? 'rupees' : 'ATR multiple'}`} value={tr().value} step={kindOf().step} onChange={(v) => v && v > 0 && editExit({ trail: { ...tr(), value: v } })} />
                </>
              )}
            </Show>
          </div>
          <div class="ct-opt ct-opt-time">
            <label class="ct-check" data-tip={`Sell everything left at this time${t().product === 'intraday' ? `, before the ${rules()?.squareOff ?? '15:15'} square-off` : ''}`}>
              <input type="checkbox" checked={!!exit().timeAt} onChange={(e) => editExit({ timeAt: e.currentTarget.checked ? '15:00' : null })} />
              <span>Time exit</span>
            </label>
            <Show when={exit().timeAt}>
              {(at) => <input class="ct-time num" type="time" aria-label="Time exit (IST)" value={at()} onChange={(e) => e.currentTarget.value && editExit({ timeAt: e.currentTarget.value })} />}
            </Show>
          </div>
        </div>
      </div>
    );
  };
  /** The entry's distance from the last price, under the entry. */
  const vsLast = (v: number | null): string => {
    const l = last();
    if (l === null || v === null || !(l > 0)) return '';
    const p = ((v - l) / l) * 100;
    return Math.abs(p) < 0.005 ? 'at the last price' : `${pctText(p)} vs last`;
  };

  // ------------------------------------------------------------ the plan's rows (v8: sliders, docs/design/order-ticket.md)

  /** A price set around the last price (a limit, a trigger, a breakout's level): a slider ±5 % on the tick, its box. */
  const PriceRow = (p: { label: string; field: 'price' | 'trigger'; value: number | null; upOnly?: boolean; onSet(v: number | null): void }) => {
    const centre = () => last() ?? p.value;
    const range = () => priceRange(centre() ?? 0, tick(), 5, !!p.upOnly, p.value);
    const parse = (s: string) => {
      const n = num(s.replace(/[,₹\s]/g, ''));
      return n !== null && n > 0 ? onTick(n, tick()) : null;
    };
    return (
      <Show
        when={centre()}
        fallback={
          <Row label={p.label} field={p.field} error={err(p.field)}>
            <Stepper pre="₹" label={p.label} value={p.value} step={tick()} onChange={p.onSet} />
          </Row>
        }
      >
        <Slider
          label={p.label}
          tone="entry"
          field={p.field}
          centred={!p.upOnly}
          range={range()}
          value={p.value}
          valueText={p.value !== null ? priceText(p.label, p.value, last()) : `${p.label}: not set`}
          ticks={priceTicks(centre()!, range())}
          onInput={(v) => p.onSet(onTick(v, tick()))}
          box={{ text: p.value === null ? '' : inr(p.value), pre: '₹', label: p.label, hint: 'Enter a price', parse, onTyped: (v) => p.onSet(v) }}
          out={
            <>
              <span>{vsLastWords(p.value, last())}</span>
              <span class="ct-sl-hint">{p.upOnly ? 'it buys once the price is over this' : 'or drag its line on the chart'}</span>
            </>
          }
          error={err(p.field)}
        />
      </Show>
    );
  };

  /** The entry: a market order's price, a limit, a trigger (a stop-limit's limit under it), or a breakout's level. */
  const EntryRows = () => (
    <Show
      when={mode() === 'single'}
      fallback={<PriceRow label="Breakout level" field="price" upOnly value={ed().level} onSet={(v) => editEd({ level: v })} />}
    >
      <Show when={t().type === 'market'}>
        <Row label="Price" field="price" sub={`≈ ₹${inr(last())}`}>
          <span class="ct-market" data-tip="A market order fills at the best available price">
            Market
          </span>
        </Row>
      </Show>
      <Show when={needsTrigger(t().type)}>
        <PriceRow label="Trigger" field="trigger" value={t().trigger} onSet={(v) => set({ trigger: v })} />
      </Show>
      <Show when={t().type === 'limit'}>
        <PriceRow label="Limit price" field="price" value={t().price} onSet={(v) => set({ price: v })} />
      </Show>
      <Show when={t().type === 'stopLimit'}>
        <Row label="Then limit at" field="price" error={err('price')} sub={vsLast(t().price)}>
          <Stepper pre="₹" label="Limit price after the trigger" value={t().price} step={tick()} onChange={(v) => set({ price: v })} />
        </Row>
      </Show>
    </Show>
  );

  /** The risk per trade: a slider of the percent of capital, its rupees live; the regime's scaling said and explained. */
  const RiskRow = () => {
    const range = () => riskRange(rules()?.riskPct);
    const pct = () => sizeValue('pct');
    const rs = () => (capital() * pct()) / 100;
    const eff = () => (regimeMult() !== null ? effectiveRisk(pct(), regimeMult()!) : null);
    const take = (v: number) => {
      setSizeText((x) => ({ ...x, pct: v }));
      setUnit('pct');
    };
    return (
      <Slider
        label={mode() === 'ladder' ? 'Risk, all legs' : 'Risk'}
        tone="risk"
        field="risk"
        range={range()}
        value={pct()}
        valueText={`${riskText(pct(), rs())}${eff() !== null ? `; after the market regime ${Number(eff()!.toFixed(2))} percent` : ''}`}
        ticks={RISK_TICKS.filter((x) => x <= range().max).map((x) => ({ at: x, label: x >= 1 && Number.isInteger(x) ? `${x}%` : String(x) }))}
        onInput={take}
        box={{ text: pct().toFixed(2), post: '%', label: 'Risk, percent of capital', hint: 'Enter a percent of capital (0.5) or an amount in rupees (₹5000)', parse: (s) => parseRisk(s, capital(), range()), onTyped: take }}
        out={
          <Show
            when={eff() !== null}
            fallback={
              <>
                <span>
                  <b>₹{inr(rs(), 0)}</b> of ₹{inr(capital(), 0)} capital
                </span>
                <span>{mode() === 'ladder' ? 'lost if every leg fills and stops out' : 'lost if the stop is hit'}</span>
              </>
            }
          >
            <span>
              <b>
                {Number(pct().toFixed(2))}% {multText(regimeMult()!)} regime = {Number(eff()!.toFixed(2))}%
              </b>{' '}
              · ₹{inr((capital() * eff()!) / 100, 0)}
            </span>
            <button class="ct-link" aria-expanded={regimeWhy()} onClick={() => setRegimeWhy(!regimeWhy())}>
              Why smaller?
            </button>
            <Show when={regimeWhy()}>
              <span class="ct-sl-why">
                “Scale risk by market regime” is on, and today’s market is {NAME[regimeToday()!.state].toLowerCase()}: trades are sized {multText(regimeMult()!)}, as on the Trade Plan and in Auto mode. Turn it off in the Market Regime panel.
              </span>
            </Show>
          </Show>
        }
      />
    );
  };

  /** The stop-loss: a slider of its distance from the entry in %, ₹ or normal days' moves, its price and verdict under it. */
  const StopRow = () => {
    const e = () => entry();
    const u = () => stopUnit();
    const d = () => stopDistance(side(), e(), t().stopLoss);
    const val = () => (e() !== null && d() !== null ? toUnit(d()!, u(), e()!, sigma()) : null);
    const range = () => stopRange(u(), e() ?? 0, sigma(), tick(), val());
    const zone = () => (e() !== null && sigma() ? toUnit((e()! * sigma()!) / 100, u(), e()!, sigma()) : null);
    const verdict = () => {
      const v = vol();
      return v && e() !== null && t().stopLoss !== null ? stopVerdict(e()!, t().stopLoss!, v, side()) : null;
    };
    const units = () => [
      { id: 'pct' as StopUnit, label: '%', tip: 'Set the stop as a percent from the entry' },
      { id: 'rs' as StopUnit, label: '₹', tip: 'Set the stop as rupees per share from the entry' },
      ...(sigma() ? [{ id: 'sigma' as StopUnit, label: '× move', tip: 'Set the stop in normal days’ moves, based on this stock’s volatility forecast. A stop closer than 1× is within normal noise.' }] : []),
    ];
    return (
      <Show
        when={t().stopOn}
        fallback={
          <Row label="Stop-loss" field="stopLoss" sub={paperCnc() ? 'CNC on paper is unmanaged: pick MIS or MTF for a stop' : 'no stop-loss: the size is typed, not set by risk'}>
            <Show when={!paperCnc()} fallback={<span class="ct-box ct-box-static">None</span>}>
              <button class="ct-add" onClick={() => set({ stopOn: true, stopLoss: t().stopLoss ?? ruleStopOf(side(), entry(), stopRules(), null, null, tick())?.price ?? null })}>
                + Add stop
              </button>
            </Show>
          </Row>
        }
      >
        <Slider
          label="Stop-loss"
          tone="stop"
          field="stopLoss"
          range={range()}
          value={val()}
          valueText={val() !== null ? stopText(val()!, u(), t().stopLoss) : t().stopLoss !== null && e() !== null ? `Stop-loss at ${inr(t().stopLoss)} rupees, on the wrong side of the entry` : 'Stop-loss not set'}
          ticks={stopTicks(u(), range())}
          zone={zone()}
          onInput={(v) => {
            const x = e();
            const dist = x !== null ? fromUnit(v, u(), x, sigma()) : null;
            if (x !== null && dist !== null && dist > 0) typed('stopLoss', stopAt(side(), x, dist, tick()));
          }}
          head={<Seg label="Stop distance in" class="ct-sl-units" items={units()} value={u()} onPick={pickStopUnit} />}
          box={{
            text: val() === null ? '' : val()!.toFixed(2),
            pre: u() === 'rs' ? '₹' : undefined,
            post: u() === 'pct' ? '%' : u() === 'sigma' ? '×' : undefined,
            label: u() === 'pct' ? 'Stop, percent from the entry' : u() === 'rs' ? 'Stop, rupees a share from the entry' : 'Stop, normal days’ moves from the entry',
            hint: 'Enter a distance in this unit (2, 2% or 1.5×) or a stop price (₹1462)',
            parse: (s) => parseStop(s, { side: side(), entry: e(), unit: u(), sigmaPct: sigma(), tick: tick(), max: range().max }),
            onTyped: (price) => typed('stopLoss', price),
          }}
          out={
            <>
              <span>
                {t().stopLoss !== null ? (
                  <>
                    at <b>₹{inr(t().stopLoss)}</b>
                    {d() !== null ? ` · ${distanceText(e(), t().stopLoss)} · ₹${inr(d())}/sh` : ''}
                    <Show when={stopBy()} fallback={!stopRequired() ? <button class="ct-x-mini ct-sl-x" aria-label="Remove the stop-loss" data-tip="Remove the stop-loss" onClick={() => set({ stopOn: false })}>×</button> : undefined}>
                      {' '}
                      <span class="ct-rule" tabIndex={0} data-tip={stopRuleTip()}>
                        rule
                      </span>
                    </Show>
                  </>
                ) : (
                  'not set'
                )}
              </span>
              <Show when={verdict()}>{(v) => <span class={`ct-say ct-say-${v().tone}`}>{v().words.replace(/^Your stop is /, '')}</span>}</Show>
            </>
          }
          error={err('stopLoss')}
        />
      </Show>
    );
  };

  /** The target: a slider in R multiples of the stop's distance, its price and rupees under it; or an exit plan's line. */
  const TargetRow = () => {
    const e = () => entry();
    const stop = () => (t().stopOn ? t().stopLoss : null);
    const r = () => targetR() ?? rOf(side(), e(), stop(), t().target);
    return (
      <Show
        when={!planned()}
        fallback={
          <Leg kind="target" label="Exit plan" field="target" help={reward() ? <span class="ct-reward">{`+₹${inr(reward()!.rs, 0)} max${reward()!.r !== null ? ` · ${reward()!.r!.toFixed(1)}R` : ''}`}</span> : words().hint} helpTip="Your profit if every target is hit, and that profit as a multiple of your risk. Shares left on the trail are not counted.">
            <span class="ct-box ct-box-static ct-exit-what">
              <ExitToggle text={words().line} />
            </span>
          </Leg>
        }
      >
        <Show
          when={t().targetOn}
          fallback={
            <Row label="Target" field="target" sub="optional: it sells all the shares there">
              <button class="ct-add" data-tip="Add an optional target at 2R, then drag the slider to adjust it" onClick={() => (setTargetR(2), set({ targetOn: true }))}>
                + Add target
              </button>
            </Row>
          }
        >
          <Slider
            label="Target"
            tone="target"
            field="target"
            range={R_RANGE}
            value={r()}
            valueText={r() !== null ? targetText(r()!, t().target) : 'Target: set the stop first'}
            ticks={R_TICKS.map((x) => ({ at: x, label: `${x}R` }))}
            onInput={(v) => setTargetR(v)}
            head={
              <button class="ct-x-mini" aria-label="Remove the target" data-tip="Remove the target" onClick={() => set({ targetOn: false })}>
                ×
              </button>
            }
            box={{ text: r() === null ? '' : r()!.toFixed(1), post: 'R', label: 'Target, R multiples of the stop’s distance', hint: 'Enter an R-multiple (2 or 2R) or a target price (₹1650)', parse: (s) => parseTargetR(s, { side: side(), entry: e(), stop: stop() }), onTyped: (v) => setTargetR(Math.round(v * 100) / 100) }}
            out={
              <>
                <span>
                  {t().target !== null ? (
                    <>
                      at <b>₹{inr(t().target)}</b> · {distanceText(e(), t().target)}
                    </>
                  ) : (
                    'set the stop first'
                  )}
                </span>
                <Show when={reward()}>{(w) => <span class="ct-reward">+₹{inr(w().rs, 0)}</span>}</Show>
              </>
            }
            error={err('target')}
          />
        </Show>
      </Show>
    );
  };

  /** The shares: worked out from the risk and the stop, a − / + to fine-tune (then the risk it makes); typed otherwise. */
  const QtyRow = () => {
    const lot = () => instrument().lot;
    const byRisk = () => riskable() && effUnit() !== 'qty';
    const nudged = () => riskable() && effUnit() === 'qty';
    const byRiskQty = () => (sizing() as { byRisk?: number }).byRisk;
    const nudge = (v: number | null) => {
      setUnit('qty');
      if (gapIn()) editEd({ rungQty: v === null ? null : Math.max(0, Math.round(v)) });
      else set({ qty: v === null ? null : Math.max(0, Math.round(v)) });
    };
    const big = () => `${(t().qty ?? 0).toLocaleString('en-IN')} shares`;
    /** A gap ladder's shares a leg: "33 a leg × 10" (on average, split off even). */
    const perLeg = () => (gapIn() && ed().sameQty ? `${(ed().rungQty ?? 0).toLocaleString('en-IN')} a leg${ed().tilt ? ' on average' : ''} × ${lad()?.rungs.length ?? ed().rungs} · ` : '');
    const sellable = () => (side() === 'sell' && t().broker === 'paper' ? facts() : null);
    return (
      <div class="ct-qty-row" classList={{ bad: !!err('qty') }} data-field="qty">
        <span class="ct-sl-lab">Quantity</span>
        <b class="ct-qty-n num">{big()}</b>
        <span class="ct-qty-what num">
          <Show
            when={byRisk() || nudged()}
            fallback={
              <Show when={sellable()} fallback={riskRs() !== null ? `₹${inr(riskRs(), 0)} risk${mode() === 'ladder' ? ' if all fill' : ''}${riskPct() !== null ? ` · ${riskPct()!.toFixed(2)}%` : ''}` : side() === 'buy' && !t().stopOn ? 'no stop: not sized by risk' : `value ₹${inr(notional(), 0)}`}>
                {(f) => (
                  <span data-tip={f().managed ? 'Exit this managed position from the Positions table' : 'A paper sell can only close shares you hold'}>
                    Sellable {f().sellable.cnc} CNC · {f().sellable.intraday} MIS · {f().sellable.mtf} MTF
                  </span>
                )}
              </Show>
            }
          >
            <Show
              when={nudged()}
              fallback={
                <>
                  {perLeg()}≈ ₹{inr(notional(), 0)} · set by your risk and stop
                  <Show when={regimeMult() !== null && byRiskQty() !== undefined && byRiskQty() !== t().qty}>{` · regime: ${t().qty ?? 0} of ${byRiskQty()}`}</Show>
                </>
              }
            >
              {perLeg()}Risk now ₹{inr(riskRs(), 0)}
              {riskPct() !== null ? ` (${riskPct()!.toFixed(2)}%)` : ''} ·{' '}
              <button class="ct-link" onClick={() => setUnit('pct')}>
                Size by risk again
              </button>
            </Show>
          </Show>
        </span>
        <Show when={!(gapIn() && !ed().sameQty)} fallback={<span class="ct-box ct-box-static num" data-tip="Total shares across the legs, entered in the Ladder preview">{(t().qty ?? 0).toLocaleString('en-IN')}</span>}>
          <Stepper pm label={gapIn() ? 'Shares per leg' : 'Quantity'} value={gapIn() ? ed().rungQty : t().qty} step={gapIn() ? lot() : Math.max(1, lot())} whole onChange={nudge} />
        </Show>
        <Err text={err('qty')} />
      </div>
    );
  };

  /** Each leg's price, shares and whole percent of the ladder (the percents sum to 100). */
  const splitLegs = (l: { rungs: { price: number; qty: number }[] }) => {
    const p = sharePcts(l.rungs.map((r) => r.qty));
    return l.rungs.map((r, i) => ({ price: r.price, qty: r.qty, pct: p[i]! }));
  };

  // ------------------------------------------------------------ the layout (v8: the plan card, then the order's own cards and the figures)

  /** Each rung's stop: % or ₹ under its own buy, or one price for all. */
  const pickStopMode = (m: LevelMode) => editEd({ stopMode: m, stopValue: m === 'same' ? (ladBottom() !== null ? onTick(ladBottom()! * 0.99, tick(), 'down') : null) : m === 'pct' ? (rules()?.minStopPct ?? 1) : Math.max(tick(), onTick((ladTop() ?? 100) * 0.01, tick())) });
  const pickTargetMode = (m: LevelMode | 'none') => editEd({ targetMode: m, targetValue: m === 'none' ? null : m === 'same' ? (ladTop() !== null ? onTick(ladTop()! * 1.02, tick(), 'up') : null) : m === 'pct' ? 2 : Math.max(tick(), onTick((ladTop() ?? 100) * 0.02, tick())) });
  /** Reset: the ticket as it opened for this side and entry, the exit, the size and Advanced back to their defaults. */
  const reset = () => {
    const m = untrack(mode);
    setEd(SINGLE);
    setExitDraft(ALL_AT_TARGET);
    setExitOpen(false);
    setSizeText({ pct: null, rs: null });
    setAdvanced(false);
    setSendError(null);
    reopen({ side: untrack(side), type: m === 'single' ? untrack(t).type : undefined, price: untrack(last) ?? undefined }, false);
    if (m !== 'single') pickEntry(m);
  };
  /** The pin: docked, it floats the ticket a little in from where it is (then drag it); floating, it docks it back. */
  const pin = () => {
    if (floating()) return moveTo(null);
    const box = root.getBoundingClientRect();
    moveTo({ x: box.left - 24, y: box.top + 24 });
  };
  // The stock's name and the day's change, for the header: the catalogue's (cached), the change from the circuit's close when known.
  const [listed, setListed] = createSignal<{ name: string | null; changePct: number | null } | null>(null);
  void catalog()
    .then((c) => {
      const p = c.byMarket.get(props.market);
      if (p) setListed({ name: p.name ?? null, changePct: p.changePct });
    })
    .catch(() => null);
  const change = () => {
    const l = last();
    const c = circuit()?.close ?? null;
    return l !== null && c !== null && c > 0 ? ((l - c) / c) * 100 : (listed()?.changePct ?? null);
  };
  const productWord = () => ({ intraday: 'Intraday', delivery: 'Delivery', mtf: 'MTF' })[t().product];
  const validityWord = () => (mode() === 'breakout' ? (ed().validity === 'gtc' ? 'Until cancelled' : 'Today') : t().validity === 'ioc' ? 'IOC' : 'Today');
  const rrText = () => (rr().rr !== null ? `1 : ${rr().rr!.toFixed(1)}` : '–');
  const [allRungs, setAllRungs] = createSignal(false);

  /** The ladder's rungs, a row each: its buy, its shares (typed here, and only here, when Same qty is off), its own stop and target. */
  const LadderTable = () => {
    const level = () => stopLevelOf(ed());
    const editable = () => gapIn() && !ed().sameQty;
    // Typing each rung's price and shares takes the room of the target column: each rung's target is in its stop's tip then.
    const tlevel = () => (editable() ? null : targetLevelOf(ed()));
    const tAll = () => targetLevelOf(ed());
    const rows = createMemo(() => {
      // Same qty split off even (the Split slider): each leg's own share, as the ladder makes it.
      if (gapIn()) return gapPrices().map((p, i) => ({ base: p, price: ed().edits[i]?.price ?? p, qty: ed().edits[i]?.qty ?? (ed().sameQty && ed().tilt ? lad()?.rungs[i]?.qty : undefined) ?? ed().rungQty ?? 0 }));
      return (lad()?.rungs ?? []).map((r) => ({ base: r.price, price: r.price, qty: r.qty }));
    });
    const FEW = 10;
    const shownRows = () => (editable() || allRungs() ? rows() : rows().slice(0, FEW));
    const cell = (i: number, key: 'price' | 'qty', fallback: number | null) => (
      <input
        class="ct-tp-in"
        classList={{ 'ct-rl-qty': key === 'qty', edited: ed().edits[i]?.[key] !== undefined }}
        inputMode={key === 'qty' ? 'numeric' : 'decimal'}
        aria-label={`Leg ${i + 1}: ${key === 'qty' ? 'shares' : 'limit price'}`}
        placeholder={key === 'qty' ? 'qty' : ''}
        value={(ed().edits[i]?.[key] ?? fallback) === null ? '' : key === 'qty' ? String(ed().edits[i]?.[key] ?? fallback) : inr(ed().edits[i]?.[key] ?? fallback)}
        onFocus={(e) => e.currentTarget.select()}
        onChange={(e) => {
          const v = num(e.currentTarget.value.replace(/[,₹\s]/g, ''));
          editRung(i, { [key]: v !== null && v > 0 ? (key === 'qty' ? Math.round(v) : onTick(v, tick())) : undefined });
        }}
        onKeyDown={(e) => e.key === 'Enter' && e.currentTarget.dispatchEvent(new Event('change'))}
      />
    );
    const gapLine = () => (ed().input === 'gap' ? (ed().gapUnit === 'pct' ? `${+ed().gap.toFixed(3)}% gap` : `₹${inr(ed().gap)} gap`) : ed().dist === 'weighted' ? 'more lower' : 'equal shares');
    return (
      <Card
        class="ct-lt"
        icon="ladder"
        title="Ladder preview"
        sub={`${rows().length || ed().rungs} orders · ${gapLine()}`}
        aside={
          <Show when={!editable() && rows().length > FEW}>
            <button class="ct-icon ct-lt-all" aria-pressed={allRungs()} aria-label={allRungs() ? 'Show the first ten legs' : 'Show every leg'} data-tip={allRungs() ? 'Show only the first 10 legs' : 'Show every leg'} onClick={() => setAllRungs(!allRungs())}>
              <I n={allRungs() ? 'shrink' : 'expand'} />
            </button>
          </Show>
        }
      >
        <Show when={rows().length} fallback={<p class="ct-note">Set the start, the gap and a quantity to see the legs.</p>}>
          <div class="ct-tblwrap" tabIndex={-1}>
            <table class="ct-tps ct-rl num" aria-label="The legs: each its own limit buy with its own stop and target">
              <thead>
                <tr>
                  <th scope="col">#</th>
                  <th scope="col">Buy price</th>
                  <th scope="col" data-tip={editable() ? 'Enter the number of shares for each leg' : 'Shares in each leg. In a gap ladder, turn off Same quantity per leg to enter them yourself.'}>
                    Qty
                  </th>
                  <th scope="col" data-tip="Each leg’s stop, measured from its own buy price. It is placed when that leg fills and covers only its shares.">
                    Stop
                  </th>
                  <Show when={tlevel()}>
                    <th scope="col" data-tip="Each leg’s target, measured from its own buy price. It sells only that leg’s shares.">
                      Target
                    </th>
                  </Show>
                </tr>
              </thead>
              <tbody>
                <For each={shownRows()}>
                  {(r, i) => {
                    const stop = () => (level() ? rungStop(r.price, level()!, tick()) : null);
                    const tgt = () => (tlevel() ? rungTarget(r.price, tlevel()!, tick()) : null);
                    return (
                      <tr classList={{ first: i() === 0 }}>
                        <th scope="row">{i() + 1}</th>
                        <td>{editable() ? cell(i(), 'price', r.base) : inr(r.price)}</td>
                        <td>{editable() ? cell(i(), 'qty', ed().rungQty) : r.qty ? r.qty.toLocaleString('en-IN') : '–'}</td>
                        <td class="ct-rl-sl" data-tip={stop() !== null && r.qty > 0 ? `You risk ₹${inr((r.price - stop()!) * r.qty, 0)} on this leg${tAll() ? `. Its target is ₹${inr(rungTarget(r.price, tAll()!, tick()))}.` : ''}` : undefined}>
                          {stop() !== null ? inr(stop()) : '–'}
                        </td>
                        <Show when={tlevel()}>
                          <td class="ct-rl-tp">{tgt() !== null ? inr(tgt()) : '–'}</td>
                        </Show>
                      </tr>
                    );
                  }}
                </For>
                <Show when={shownRows().length < rows().length}>
                  <tr class="ct-lt-more">
                    <td colSpan={tlevel() ? 5 : 4}>
                      <button class="ct-link" onClick={() => setAllRungs(true)}>
                        {`+ ${rows().length - shownRows().length} more legs`}
                      </button>
                    </td>
                  </tr>
                </Show>
              </tbody>
            </table>
          </div>
        </Show>
        <Show when={editable()}>
          <p class="ct-note">Same qty is off: type each leg’s shares (and price, if you like) in the table.</p>
        </Show>
      </Card>
    );
  };

  /** A single order's or a breakout's position: the entry, the stop and the target(s), each with its rupees. */
  const PositionCard = () => {
    const q = () => t().qty ?? 0;
    const e = () => entry();
    const row = (label: string, at: number | null, rs: number | null, tone: '' | 'sl' | 'tp') => (
      <tr class={tone ? `ct-pp-${tone}` : ''}>
        <th scope="row">{label}</th>
        <td data-tip={tone ? `${distanceText(e(), at)} from the entry` : undefined}>{at !== null ? `₹${inr(at)}` : '–'}</td>
        <td>{rs !== null ? `${rs >= 0 ? '+' : '−'}₹${inr(Math.abs(rs), 0)}` : ''}</td>
      </tr>
    );
    const sgn = () => (side() === 'buy' ? 1 : -1);
    return (
      <Card class="ct-pp" icon="layers" title="Position preview" sub={`${q().toLocaleString('en-IN')} shares · ${productWord()}`}>
        <table class="ct-tps num" aria-label="The position: entry, stop and targets">
          <tbody>
            {row(mode() === 'breakout' ? 'Buys up to' : t().type === 'market' ? 'Entry ≈' : 'Entry', e(), null, '')}
            <Show when={t().stopOn && t().stopLoss !== null && e() !== null}>{row('Stop-loss', t().stopLoss, (t().stopLoss! - e()!) * q() * sgn(), 'sl')}</Show>
            <Show when={planned()} fallback={<Show when={t().targetOn && t().target !== null && e() !== null}>{row('Target', t().target, (t().target! - e()!) * q() * sgn(), 'tp')}</Show>}>
              <For each={tranches()}>{(tr) => row(`TP${tr.n} · ${tr.qty}`, tr.price, tr.reward, 'tp')}</For>
            </Show>
          </tbody>
        </table>
      </Card>
    );
  };

  /** Risk, reward, R:R, margin and charges: the figures, a row each with its icon. */
  const SummaryCard = () => (
    <Card class="ct-sumcard" icon="bars" title="Trade summary">
      <dl class="ct-sum num">
        <div>
          <dt>
            <I n="layers" /> Total quantity
          </dt>
          <dd>{(t().qty ?? 0).toLocaleString('en-IN')}</dd>
        </div>
        <Show
          when={riskRs() !== null || side() === 'buy'}
          fallback={
            <div data-tip="Total order value: price × quantity">
              <dt>
                <I n="wallet" /> Order value
              </dt>
              <dd>₹{inr(notional(), 0)}</dd>
            </div>
          }
        >
          <div data-tip={`Your loss if ${mode() === 'ladder' ? 'every leg fills and hits its own stop' : 'the stop-loss is hit'}${riskPct() !== null ? `: ${riskPct()!.toFixed(2)}% of capital` : ''}${capNote() ? ' (quantity is capped by your largest position size)' : ''}`}>
            <dt>
              <I n="shield" /> Max risk{riskPct() !== null ? ` (${riskPct()!.toFixed(2)}%)` : ''}
            </dt>
            <dd class="ct-bad">{riskRs() !== null ? `₹${inr(riskRs(), 0)}` : '–'}</dd>
          </div>
        </Show>
        <Show when={bracketable()}>
          <div data-tip={planned() ? 'Your profit if every target is hit. Shares left on the trail are not counted.' : mode() === 'ladder' ? 'Your profit if every leg fills and sells at its own target' : 'Your profit if the target is hit and all shares are sold there'}>
            <dt>
              <I n="target" /> {planned() && tranches().length > 1 ? 'Max reward' : 'Potential reward'}
            </dt>
            <dd class="ct-good">{reward() ? `₹${inr(reward()!.rs, 0)}` : '–'}</dd>
          </div>
          <div data-tip="Your potential loss compared with your potential profit at the target">
            <dt>
              <I n="scale" /> Risk : Reward
            </dt>
            <dd>
              <span class="ct-rr" classList={{ none: rr().rr === null }}>
                {rrText()}
              </span>
            </dd>
          </div>
        </Show>
        <div data-tip={`${t().product === 'intraday' ? `Intraday margin at ${facts()?.misLeverage ?? 5}×` : t().product === 'mtf' ? `MTF margin at ${mtf().leverage ?? 4}×` : 'Delivery, paid in full'} · order value ₹${inr(notional(), 0)} · available in the paper account ${risk()?.paper ? `₹${inr(risk()!.paper!.available, 0)}` : '–'}`}>
          <dt>
            <I n="wallet" /> Est. margin <I n="info" />
          </dt>
          <dd>₹{inr(margin(), 0)}</dd>
        </div>
        <Show when={!compact()}>
          <div data-tip={`Estimated charges for this order: brokerage ₹${inr(charges().brokerage)}, STT ₹${inr(charges().stt)}, exchange ₹${inr(charges().exchange)}, GST ₹${inr(charges().gst)}, stamp duty ₹${inr(charges().stamp)}`}>
            <dt>
              <I n="coins" /> Est. charges <I n="info" />
            </dt>
            <dd>₹{inr(charges().total)}</dd>
          </div>
        </Show>
      </dl>
    </Card>
  );

  /** The order in words with its three figures; in the review, the review itself (frozen: what Place sends). */
  const PreviewCard = () => {
    const sentence = () => (stage() === 'review' ? (frozen()?.words ?? reviewWords() + exitSentence()) : reviewWords() + exitSentence());
    const head = () => sentence().split(' · ')[0] ?? '';
    const rest = () => sentence().split(' · ').slice(1).join(' · ');
    return (
      <section class="ct-preview" classList={{ 'ct-live': stage() === 'review' }} role={stage() === 'review' ? 'group' : undefined} aria-label={stage() === 'review' ? 'Review the order' : 'Order preview'}>
        <header class="ct-card-head">
          <I n="doc" />
          <h3 class="ct-card-title">
            <Show when={stage() === 'review'} fallback={<>Order preview <span class="ct-paperword">(paper)</span></>}>
              <span class="ct-review-head">Review · paper, no real order</span>
            </Show>
          </h3>
          <span class="ct-card-help">
            {productWord()} · {validityWord()}
          </span>
        </header>
        <p class="ct-review-what">
          <b>{head()}</b>
          <Show when={rest()}>
            <span class="ct-review-rest">{rest()}</span>
          </Show>
        </p>
        <div class="ct-stats num">
          <div>
            <I n="shield" />
            <span>
              <small>{riskRs() === null && side() === 'sell' ? 'Value' : 'Risk'}</small>
              <b>
                {riskRs() !== null ? `₹${inr(riskRs(), 0)}` : side() === 'sell' ? `₹${inr(notional(), 0)}` : '–'}
                <Show when={riskPct() !== null}>
                  <small class="ct-stat-pct"> ({riskPct()!.toFixed(2)}%)</small>
                </Show>
              </b>
            </span>
          </div>
          <div>
            <I n="target" />
            <span>
              <small>Reward{planned() && tranches().length > 1 ? ' if all targets hit' : ''}</small>
              <b>{reward() ? `₹${inr(reward()!.rs, 0)}` : '–'}</b>
            </span>
          </div>
          <div>
            <I n="bars" />
            <span>
              <small>R : R</small>
              <b>{rrText()}</b>
            </span>
          </div>
        </div>
        <Show when={stage() === 'review'}>
          <p class="ct-review-figs num">
            Margin ₹{inr(margin(), 0)} · charges ≈ ₹{inr(charges().total)}
          </p>
          <Show when={sendError()}>{(e) => <p class="ct-error">{e()}</p>}</Show>
        </Show>
      </section>
    );
  };

  /** Sized by risk and held back by Trade Plan's largest position (the server holds every order to it too): say so, and
   *  what the risk is now against what was asked. */
  const capNote = () => {
    const u = effUnit();
    if (u === 'qty' || !sizing().capped || side() !== 'buy') return null;
    const pct = rules()?.maxNotionalPct ?? 50;
    const asked = u === 'pct' ? `${sizeValue('pct').toFixed(2)}%` : `₹${inr(sizeValue('rs'), 0)}`;
    const now = riskRs() !== null ? `Risk now ₹${inr(riskRs(), 0)}${riskPct() !== null ? ` (${riskPct()!.toFixed(2)}%)` : ''}, not the ${asked} asked.` : `Less than the ${asked} risk asked.`;
    return `Capped at ${pct}% of capital (₹${inr((capital() * pct) / 100, 0)}): Largest position, in Trade Plan settings. ${now}`;
  };
  return (
    <aside
      ref={root}
      class="ct-dock"
      style={floating() ? { left: `${pos()!.x}px`, top: `${pos()!.y}px`, 'max-height': `${innerHeight - pos()!.y - 8}px` } : compact() ? {} : { right: `${Math.max(0, props.right)}px`, 'max-width': `calc(100% - ${Math.max(0, props.right)}px)` }}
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
          <button class="ct-icon ct-grip" aria-label="Move the ticket: arrow keys, Home docks it back" data-tip="Drag the header to move the ticket. Double-click it to dock the ticket again." onKeyDown={keyMove}>
            ⠿
          </button>
        </Show>
        <span class="ct-logo" aria-hidden="true">
          {symbol().charAt(0)}
        </span>
        <span class="ct-id">
          <b class="ct-sym">
            <Show when={compact()}>
              <span class="ct-sideword">{side() === 'buy' ? 'Buy' : 'Sell'}</span>{' '}
            </Show>
            {symbol()}
          </b>
          <span class="ct-co">
            NSE
            <Show when={listed()?.name}>{(n) => <> · {n()}</>}</Show>
          </span>
        </span>
        <span class="ct-quote">
          <span class="ct-last num" data-tip="Last price">
            ₹{inr(last())}
          </span>
          <Show when={change() !== null}>
            <span class="ct-chg num" classList={{ down: change()! < 0 }} data-tip="Today’s price change">
              {pctText(change()!)}
            </span>
          </Show>
        </span>
        <span class="ct-head-acts">
          <Show
            when={compact()}
            fallback={
              <button class="ct-icon" aria-label="Quick order: the small ticket" data-tip="Switch to the small quick-order ticket beside the BUY and SELL buttons" onClick={shrink}>
                <I n="shrink" />
              </button>
            }
          >
            <button class="ct-icon" aria-label="Expand to the full ticket" data-tip="Open the full ticket with product, target and advanced options. New tickets will then open this way." onClick={expand}>
              <I n="expand" />
            </button>
          </Show>
          <Show when={!(props.narrow && !compact()) && (!compact() || floating())}>
            <button class="ct-icon ct-pin" classList={{ on: !floating() }} aria-label={floating() ? 'Dock the ticket back' : 'Float the ticket'} data-tip={floating() ? 'Dock the ticket to the chart. Double-clicking the header does the same.' : 'Undock the ticket so you can drag it anywhere by its header'} onClick={pin}>
              <I n="pin" />
            </button>
          </Show>
          <button class="ct-icon ct-close" aria-label="Close the order ticket" data-tip="Close (Esc)" onClick={() => props.onClose()}>
            <I n="close" />
          </button>
        </span>
      </header>

      {/* A div, not a fieldset: a fieldset's own content box never shrinks to a height it is not given (the quick
          popover's and the floating ticket's come from a max-height), so its overflow clipped and could not scroll. */}
      <div class="ct-body">
        <div class="ct-bar" inert={stage() === 'review'}>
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
                icon="doc"
                warn={t().broker === 'paper'}
                items={BROKERS.map((b) => ({ id: b.id, label: b.label, tip: b.enabled ? 'Broker: Stonky’s paper broker. No real orders are placed and no money moves.' : `Broker: ${b.why} You can still select it to see its fields.` }))}
                value={t().broker}
                onPick={(b) => set({ broker: b })}
              />
              <Pick
                label="Product"
                field="product"
                icon="box"
                items={PRODUCT_CHIPS.map((p) => ({
                  id: p.id,
                  label: p.id === 'mtf' && mtf().eligible && mtf().leverage ? `MTF ${Math.round(mtf().leverage! * 10) / 10}×` : p.label,
                  disabled: p.id === 'mtf' && !mtf().eligible,
                  tip: p.id === 'mtf' && !mtf().eligible ? 'This stock is not on the MTF list' : `${p.tip}${t().broker !== 'paper' ? ` · ${BROKER_WORDS[t().broker as 'dhan' | 'zerodha'].product[p.id]}` : ''}`,
                }))}
                value={t().product}
                onPick={pickProduct}
              />
            </Show>
            <Pick
              label="Order type"
              field="type"
              class="ct-types"
              icon={mode() === 'ladder' ? 'ladder' : mode() === 'breakout' ? 'zap' : 'list'}
              items={[
                ...TYPES.map((k) => ({ id: k.id as OrderType | EntryMode, label: k.label, tip: `${k.label}: ${k.tip}${t().broker !== 'paper' ? ` · ${BROKER_WORDS[t().broker as 'dhan' | 'zerodha'].type[k.id]}` : ''}` })),
                ...(entryable() ? ENTRIES : []),
              ]}
              value={mode() === 'single' ? t().type : mode()}
              onPick={(ty) => {
                if (ty === 'breakout' || ty === 'ladder') return pickEntry(ty);
                if (mode() !== 'single') editEd({ mode: 'single' });
                setT((x) => withType(x, ty as OrderType, last(), tick()));
              }}
            />
          </div>
        </div>
        <Err text={err('product')} />

        {/* The plan (v8): the entry, the risk, the stop, the target and the shares they make, top to bottom, each a
            slider with its number box (trade/Slider). */}
        <section class="ct-card ct-plan" inert={stage() === 'review'} aria-label="The plan">
          <Show when={mode() !== 'ladder'}>
            <EntryRows />
          </Show>
          <Show when={riskable()}>
            <RiskRow />
          </Show>
          <Show when={bracketable() && mode() !== 'ladder'}>
            <StopRow />
            <Show when={!compact() && !paperCnc()}>
              <TargetRow />
            </Show>
          </Show>
          <QtyRow />
          <Show when={capNote()}>
            {(n) => (
              <p class="ct-cap num" role="status" data-field="cap">
                <I n="info" />
                <span>{n()}</span>
              </p>
            )}
          </Show>
        </section>

        <div class="ct-cols" inert={stage() === 'review'}>
          <div class="ct-main">
            {/* What is particular to the order: a breakout's buys-on and buffer; a ladder's legs, split and per-leg bracket; the
                stop's normal move (VolHint) and the exit plan. */}
            <Show when={mode() === 'breakout'}>
              <Card title="Breakout" help="Buys above the level">
                <Row label="Buys on">
                  <Seg label="Buys on" class="ct-on" items={BREAKOUT_ON} value={ed().on} onPick={(v) => editEd({ on: v })} />
                </Row>
                <Row
                  label="Buffer"
                  aux={
                    <Show when={t().product !== 'intraday'} fallback={<span class="ct-note-inline">Waits: today</span>}>
                      <span class="ct-note-inline">Waits:</span> <Pick label="Breakout validity" class="ct-validity" items={VALIDITIES} value={ed().validity} onPick={(v) => editEd({ validity: v })} />
                    </Show>
                  }
                  sub={breakoutLimit(ed(), tick()) !== null ? `buys up to ₹${inr(breakoutLimit(ed(), tick()))}` : ''}
                  subTip="The most you will pay per share: the level plus the buffer. Your risk-based quantity uses this price."
                >
                  <Stepper pre="₹" label="Buffer, rupees over the level" value={bufferOf(ed(), tick())} step={tick()} tip="How far above the level the limit price may go, in rupees. The default is 3 ticks or 0.1%." onChange={(v) => editEd({ buffer: v ?? 0 })} />
                </Row>
              </Card>
            </Show>

            <Show when={mode() === 'ladder'}>
              <Card title="Ladder" help={ed().input === 'gap' ? 'Space the orders by a fixed gap' : 'Spread the orders between two prices'}>
                <Show
                  when={ed().input === 'gap'}
                  fallback={
                    <>
                      <Row label="From" field="price" error={err('price')} tag={<Seg label="Legs by" class="ct-lin" items={LAD_INPUTS} value={ed().input} onPick={pickInput} />} sub={vsLast(ladTop())}>
                        <Stepper pre="₹" label="Ladder top: the first buy" value={ladTop()} step={tick()} onChange={(v) => editEd({ from: v, to: ladBottom() })} />
                      </Row>
                      <Row label="To" sub={vsLast(ladBottom())}>
                        <Stepper pre="₹" label="Ladder bottom: the last buy" value={ladBottom()} step={tick()} onChange={(v) => editEd({ from: ladTop(), to: v })} />
                      </Row>
                    </>
                  }
                >
                  <Row label="Start" field="price" error={err('price')} tag={<Seg label="Legs by" class="ct-lin" items={LAD_INPUTS} value={ed().input} onPick={pickInput} />} sub={vsLast(ed().start)}>
                    <Stepper pre="₹" label="Ladder start: the top buy" value={ed().start} step={tick()} onChange={(v) => editEd({ start: v })} />
                  </Row>
                  <Row label={compact() ? 'Gap' : 'Gap between legs'} tag={<Seg label="Gap in" class="ct-gapunit" items={GAP_UNITS} value={ed().gapUnit} onPick={(u) => editEd({ gapUnit: u, gap: u === 'pct' ? 0.1 : Math.max(tick(), onTick((ed().start ?? 100) * 0.001, tick())) })} />} sub={ed().gapUnit === 'pct' && ed().start ? `≈ ₹${inr((ed().start! * ed().gap) / 100)} between legs` : ''}>
                    <Stepper
                      short
                      pre={ed().gapUnit === 'rs' ? '₹' : undefined}
                      post={ed().gapUnit === 'pct' ? '%' : undefined}
                      label={ed().gapUnit === 'pct' ? 'Gap between legs, percent' : 'Gap between legs, rupees'}
                      value={ed().gap}
                      step={ed().gapUnit === 'pct' ? 0.05 : tick()}
                      digits={2}
                      onChange={(v) => v !== null && v > 0 && editEd({ gap: v })}
                    />
                  </Row>
                </Show>
                <Row label="Number of legs" subTip={lad() ? ladderLine(lad()!, ed(), ladExits()) : undefined}>
                  <span class="ct-rungs">
                    <Stepper pm label="Legs" value={ed().rungs} step={1} whole onChange={(v) => v !== null && editEd({ rungs: Math.min(MAX_RUNGS, Math.max(MIN_RUNGS, Math.round(v))) })} />
                  </span>
                </Row>
                <Show when={ed().input === 'range' || ed().sameQty}>
                  <Slider
                    label="Split"
                    tone="split"
                    field="split"
                    centred
                    range={TILT_RANGE}
                    value={ed().tilt}
                    valueText={`Split between the legs: ${tiltWords(ed().tilt)}`}
                    ticks={[
                      { at: -1, label: 'Top' },
                      { at: 0, label: 'Even' },
                      { at: 1, label: 'Bottom' },
                    ]}
                    onInput={(v) => editEd({ tilt: Math.abs(v) < 0.05 ? 0 : v })}
                    out={
                      <>
                        <span>{ed().tilt ? `${tiltWords(ed().tilt)[0]!.toUpperCase()}${tiltWords(ed().tilt).slice(1)}` : 'The same shares at every leg'}</span>
                        <Show when={ed().tilt}>
                          <button class="ct-link" onClick={() => editEd({ tilt: 0 })}>
                            Even
                          </button>
                        </Show>
                        <Show when={lad()}>{(l) => <SplitBar legs={splitLegs(l())} money={(v) => inr(v)} />}</Show>
                      </>
                    }
                  />
                </Show>
                <Show when={ed().input === 'gap'}>
                  <div class="ct-same-row">
                    <label class="ct-check ct-same">
                      <input type="checkbox" checked={ed().sameQty} onChange={(e) => pickSame(e.currentTarget.checked)} />
                      <span>Same quantity per leg</span>
                    </label>
                    <span class="ct-info-i" tabIndex={0} role="note" aria-label="On: Quantity is the shares per leg, and the Split slider moves shares between legs. Off: enter each leg’s shares in the Ladder preview." data-tip="When on, Quantity is the shares per leg, typed or sized by risk. The Split slider moves shares between legs, so the figure is then an average. When off, enter each leg’s shares in the Ladder preview.">
                      <I n="info" />
                    </span>
                  </div>
                </Show>
                <Show when={lad()?.warnings.length}>
                  <p class="ct-warn">{lad()!.warnings.join(' · ')}</p>
                </Show>
              </Card>
              <Card title="Bracket (per leg)" help="Each leg its own">
                  <Leg kind="stop" label="Stop-loss" field="stopLoss" error={err('stopLoss')} help={ed().stopMode === 'pct' ? `${ed().stopValue ?? '–'}% under each buy` : ed().stopMode === 'rs' ? `₹${inr(ed().stopValue)} under each buy` : 'one price for every leg'} helpTip={`Each leg gets its own stop when it fills, covering only its shares and measured from its own limit price${ladSpan('stop') ? `: ${ladSpan('stop')}` : ''}. The Ladder preview shows them all.`}>
                    <Stepper
                      pre={ed().stopMode === 'pct' ? undefined : '₹'}
                      label={ed().stopMode === 'pct' ? 'Stop, percent below each leg’s buy' : ed().stopMode === 'rs' ? 'Stop, rupees below each leg’s buy' : 'Stop price for every leg'}
                      value={ed().stopValue}
                      step={ed().stopMode === 'pct' ? 0.1 : tick()}
                      onChange={(v) => editEd({ stopValue: v })}
                      post={<Pick label="Each leg’s stop in" class="ct-modes ct-unit" items={STOP_MODES.map((m) => ({ ...m, label: m.id === 'same' ? 'Price' : m.label }))} value={ed().stopMode} onPick={pickStopMode} />}
                    />
                  </Leg>
                  <Show when={!compact()}>
                    <Leg
                      kind="target"
                      label="Target"
                      field="target"
                      error={err('target')}
                      help={ed().targetMode === 'none' ? 'none: each leg exits on its stop, your exit or 15:15' : <span class="ct-reward">{ed().targetMode === 'pct' ? `${ed().targetValue}% over each buy` : ed().targetMode === 'rs' ? `₹${inr(ed().targetValue)} over each buy` : 'one price for every leg'}</span>}
                      helpTip={`Each leg’s target sells only its own shares and cancels that leg’s stop${ladSpan('target') ? `: ${ladSpan('target')}` : ''}. The Ladder preview shows them all.`}
                    >
                      <Show
                        when={ed().targetMode !== 'none'}
                        fallback={
                          <div class="ct-box">
                            <span class="ct-none">None</span>
                            <Pick label="Each leg’s target in" class="ct-modes ct-unit" items={TARGET_MODES.map((m) => ({ ...m, label: m.id === 'same' ? 'Price' : m.label }))} value={ed().targetMode} onPick={pickTargetMode} />
                          </div>
                        }
                      >
                        <Stepper
                          pre={ed().targetMode === 'pct' ? undefined : '₹'}
                          label={ed().targetMode === 'pct' ? 'Target, percent above each leg’s buy' : ed().targetMode === 'rs' ? 'Target, rupees above each leg’s buy' : 'Target price for every leg'}
                          value={ed().targetValue}
                          step={ed().targetMode === 'pct' ? 0.1 : tick()}
                          onChange={(v) => editEd({ targetValue: v })}
                          post={<Pick label="Each leg’s target in" class="ct-modes ct-unit" items={TARGET_MODES.map((m) => ({ ...m, label: m.id === 'same' ? 'Price' : m.label }))} value={ed().targetMode} onPick={pickTargetMode} />}
                        />
                      </Show>
                    </Leg>
                  </Show>
              </Card>
            </Show>

            <Show when={bracketable() && mode() !== 'ladder'}>
              {/* How far the stock normally moves, and a suggested stop (trade/VolHint): the owner's, NSE stocks. Its verdict is
                  on the stop's slider. */}
              <Show when={t().stopOn && !paperCnc() && props.market.endsWith('_NS')}>
                <VolHint
                  market={props.market}
                  side={side()}
                  entry={entry()}
                  stop={t().stopOn ? t().stopLoss : null}
                  last={last()}
                  tick={tick()}
                  hideVerdict
                  qtyAt={(stop) => (riskable() && effUnit() !== 'qty' ? sizeOf(effUnit(), sizeValue(effUnit() as 'pct' | 'rs'), { side: side(), entry: entry(), stop, capital: capital(), maxNotionalPct: rules()?.maxNotionalPct, multiplier: regimeMult() }).qty || null : null)}
                  onStop={(v) => {
                    if (!t().stopOn) set({ stopOn: true });
                    typed('stopLoss', v);
                  }}
                />
              </Show>
              <Show when={!compact() && !paperCnc()}>
                <Show when={exitable() && !planned()}>
                  <div class="ct-exit-line">
                    <ExitToggle text={t().targetOn ? (isPlainTarget(exit()) ? `Exit: ${words().hint}` : `Exit: ${words().hint} · ${words().line.replace('All at target · ', '')}`) : exit().trail || exit().timeAt ? `Exit: ${words().line.replace('All at target', 'No target')}` : 'Exit plan: only the stop'} />
                  </div>
                </Show>
                <Show when={exitable() && exitOpen()}>
                  <ExitBox />
                </Show>
                <Show when={exitable() && (planError() || serverSays()?.warnings.length)}>
                  <div class="ct-exit-notes" role="status">
                    <Show when={planError()}>{(e) => <p class="ct-err ct-err-left">{e()}</p>}</Show>
                    <For each={planError() ? [] : (serverSays()?.warnings ?? [])}>{(w) => <p class="ct-warn">{w}</p>}</For>
                  </div>
                </Show>
              </Show>
            </Show>
          </div>

          <div class="ct-aside">
            <Show when={mode() === 'ladder'} fallback={<Show when={!compact() && (bracketable() || t().qty)}><PositionCard /></Show>}>
              <LadderTable />
            </Show>
            <SummaryCard />
            {/* Advanced closes the right column, under the figures: the two columns end about level (one column: last). */}
            <Show when={!compact()}>
              <div class="ct-advwrap" inert={stage() === 'review'}>
                <button class="ct-adv" aria-expanded={advanced()} onClick={() => setAdvanced(!advanced())}>
                  <I n="gear" />
                  <span class="ct-adv-word">Advanced</span>
                  <span class="ct-adv-what">
                    {(() => {
                      const on = [...(t().validity === 'ioc' ? ['IOC'] : []), ...(t().disclosedQty ? [`disclosed ${t().disclosedQty}`] : []), ...(t().amo ? ['AMO'] : [])];
                      return [...(on.length ? on : ['Validity, disclosed qty, AMO, tag']), ...(t().broker !== 'paper' ? [`${caps().label}’s own`] : [])].join(' · ');
                    })()}
                  </span>
                  <span class="ct-chev" classList={{ open: advanced() }} aria-hidden="true">
                    <I n="chev" />
                  </span>
                </button>
                <Show when={advanced()}>
                  <div class="ct-advbox" data-field="advanced">
                    <Row label="Validity" field="validity" error={err('validity')}>
                      <Seg
                        label="Validity"
                        items={[
                          { id: 'day', label: 'Day', tip: 'Stays active until the market closes today' },
                          { id: 'ioc', label: 'IOC', disabled: needsTrigger(t().type), tip: 'Immediate or cancel: anything not filled at once is cancelled. For market and limit orders only.' },
                        ]}
                        value={t().validity}
                        onPick={(v) => set({ validity: v as 'day' | 'ioc' })}
                      />
                    </Row>
                    <Row label="Disclosed qty" field="advanced" error={err('advanced')}>
                      <Stepper label="Disclosed qty" value={t().disclosedQty} step={1} whole tip={`How many shares the order book shows, at least ${caps().minDisclosedPct}% of your quantity${t().broker === 'paper' ? '. The paper broker has no order book, so it only checks this minimum.' : ''}`} onChange={(v) => set({ disclosedQty: v || null })} />
                    </Row>
                    <label class="ct-check" data-tip={caps().amo ? 'After-market order: sent when the market next opens' : 'The paper broker accepts orders only during market hours'}>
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
                          <Stepper label="Market protection %" value={t().extras.kite.marketProtection ?? null} step={1} whole tip="Enter -1 to set this automatically" onChange={(v) => set({ extras: { ...t().extras, kite: { ...t().extras.kite, marketProtection: v ?? undefined } } })} />
                        </Row>
                      </div>
                    </Show>
                  </div>
                </Show>
              </div>
            </Show>
          </div>
        </div>

        <Show when={!compact() || stage() === 'review'}>
          <PreviewCard />
        </Show>
      </div>

      <footer class="ct-foot">
        <Show when={problem()}>{(p) => <p class="ct-error">{p()}</p>}</Show>
        <Show when={!caps().enabled}>
          <p class="ct-info">{caps().why}</p>
        </Show>
        <For each={(shown().general ?? []).filter((p) => p !== caps().why)}>{(p) => <p class="ct-error">{p}</p>}</For>
        <Show when={stage() === 'edit' && sendError()}>{(e) => <p class="ct-error">{e()}</p>}</Show>
        <div class="ct-acts" classList={{ review: stage() === 'review' }}>
          <button class="ct-reset" aria-label="Reset the ticket" data-tip="Reset the ticket to how it first opened" disabled={busy()} onClick={reset}>
            <I n="reset" />
            <span class="ct-reset-word">Reset</span>
          </button>
          <Show
            when={stage() === 'review'}
            fallback={
              <button class="ct-go" classList={{ sell: side() === 'sell' }} disabled={!caps().enabled || busy()} onClick={review} data-tip="Review the order before placing it. Press Enter to review, then Enter again to place.">
                <I n="play" />
                <span class="ct-go-what">{(mode() === 'single' ? goLabel(t(), symbol()) : entryGoLabel(ed(), t().qty ?? 0, symbol(), lad())).replace(' · ', ' · ')}</span>
                <Show when={caps().enabled && t().broker === 'paper'}>
                  <span class="ct-paper">paper</span>
                </Show>
                <kbd>Enter</kbd>
              </button>
            }
          >
            <button class="ct-back" disabled={busy()} onClick={back}>
              <I n="pencil" />
              Edit <kbd>Esc</kbd>
            </button>
            <button class="ct-go ct-place" classList={{ sell: side() === 'sell' }} disabled={busy()} onClick={() => void place()}>
              <I n="play" />
              <span class="ct-go-what">{busy() ? 'Placing…' : `Place paper ${side()}`}</span> <kbd>Enter</kbd>
            </button>
          </Show>
        </div>
      </footer>
    </aside>
  );
}

const STOP_UNIT_KEY = 'stonky.stopUnit';
function readStopUnit(): StopUnit {
  try {
    const u = localStorage.getItem(STOP_UNIT_KEY);
    return u === 'rs' || u === 'sigma' ? u : 'pct';
  } catch {
    return 'pct';
  }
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

/** Small line icons on a 24-unit grid in the text's colour (the ticket's own; lib/icons is the app's). */
const ICONS = {
  doc: 'M6 3h8l4 4v14H6zM14 3v4h4M9 12h6M9 16h6',
  box: 'M4 7.5l8-4 8 4v9l-8 4-8-4zM4 7.5l8 4 8-4M12 11.5v9',
  ladder: 'M8 3v18M16 3v18M8 7h8M8 12h8M8 17h8',
  zap: 'M13 3L5 14h6l-1 7 8-11h-6z',
  list: 'M5 7h14M5 12h14M5 17h9',
  pin: 'M9 3h6M10 3v6l-3 4h10l-3-4V3M12 13v8',
  close: 'M6 6l12 12M18 6L6 18',
  expand: 'M14 4h6v6M20 4l-7 7M10 20H4v-6M4 20l7-7',
  shrink: 'M4 14h6v6M10 14l-6 6M20 10h-6V4M14 10l6-6',
  minus: 'M6 12h12',
  plus: 'M12 6v12M6 12h12',
  stop: 'M3.5 12a8.5 8.5 0 1 0 17 0a8.5 8.5 0 1 0-17 0M8 12h8',
  target: 'M3.5 12a8.5 8.5 0 1 0 17 0a8.5 8.5 0 1 0-17 0M8 12a4 4 0 1 0 8 0a4 4 0 1 0-8 0',
  layers: 'M12 4l8 4-8 4-8-4zM4 12l8 4 8-4M4 16l8 4 8-4',
  shield: 'M12 3l7 3v5c0 5-3 8.5-7 10-4-1.5-7-5-7-10V6zM9 12l2 2 4-4',
  scale: 'M12 4v16M8 20h8M5 7h14M5 7l-3 6a3 3 0 0 0 6 0zM19 7l-3 6a3 3 0 0 0 6 0z',
  wallet: 'M4 7h15v12H4zM4 7l11-3v3M15 13h2',
  coins: 'M5 7a7 3 0 1 0 14 0a7 3 0 1 0-14 0M5 7v5c0 1.7 3.1 3 7 3s7-1.3 7-3V7M5 12v5c0 1.7 3.1 3 7 3s7-1.3 7-3v-5',
  bars: 'M6 20v-6M12 20V9M18 20V4',
  gear: 'M9 12a3 3 0 1 0 6 0a3 3 0 1 0-6 0M12 3v3M12 18v3M3 12h3M18 12h3M5.6 5.6l2.1 2.1M16.3 16.3l2.1 2.1M5.6 18.4l2.1-2.1M16.3 7.7l2.1-2.1',
  chev: 'M6 9l6 6 6-6',
  play: 'M8 5l11 7-11 7z',
  pencil: 'M4 20l1-4L16 5l3 3L8 19zM14 7l3 3',
  reset: 'M4.5 12a7.5 7.5 0 1 0 2.2-5.3M4.5 4v4h4',
  info: 'M3.5 12a8.5 8.5 0 1 0 17 0a8.5 8.5 0 1 0-17 0M12 11v5M12 7.5v.5',
} as const;
type IconId = keyof typeof ICONS;
function I(props: { n: IconId }) {
  return (
    <svg class={`ct-ico ct-ico-${props.n}`} viewBox="0 0 24 24" width="16" height="16" fill={props.n === 'play' ? 'currentColor' : 'none'} stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
      <path d={ICONS[props.n]} />
    </svg>
  );
}

function Err(props: { text: string | null }) {
  return (
    <Show when={props.text}>
      <p class="ct-err" role="alert">
        {props.text}
      </p>
    </Show>
  );
}

/** A numbered section (the CSS counts them) or a plain card: an icon, a title, a quiet helper at the right. */
function Card(props: { title: string; sub?: string; help?: string; class?: string; numbered?: boolean; icon?: IconId; aside?: JSX.Element; children: JSX.Element }) {
  return (
    <section class={`ct-card ${props.class ?? ''}`} classList={{ 'ct-step': !!props.numbered }}>
      <header class="ct-card-head">
        <Show when={props.icon}>{(n) => <I n={n()} />}</Show>
        <Show when={props.sub} fallback={<h3 class="ct-card-title">{props.title}</h3>}>
          <span class="ct-card-titles">
            <h3 class="ct-card-title">{props.title}</h3>
            <span class="ct-card-sub">{props.sub}</span>
          </span>
        </Show>
        <Show when={props.help}>
          <span class="ct-card-help">{props.help}</span>
        </Show>
        {props.aside}
      </header>
      {props.children}
    </section>
  );
}

/**
 * One decision: its label (with a small control beside it: rule, units, R) on
 * the left, its value on the right; under them, a quiet note left and the
 * value's meaning right; its problem under that.
 */
function Row(props: { label: string; field?: Field; tip?: string; tag?: JSX.Element; aux?: JSX.Element; sub?: JSX.Element; subTip?: string; error?: string | null; children: JSX.Element }) {
  return (
    <div class="ct-row" classList={{ bad: !!props.error }} data-field={props.field}>
      <div class="ct-line">
        <span class="ct-lab">
          {props.label}
          <Show when={props.tip}>
            {' '}
            <span class="ct-info-i" tabIndex={0} role="note" aria-label={props.tip} data-tip={props.tip}>
              <I n="info" />
            </span>
          </Show>
        </span>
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

/** A bracket leg: its tinted name (red stop-loss, green target), its value box, what it means beside it, its extras under that. */
function Leg(props: { kind: 'stop' | 'target'; label: string; field: Field; help?: JSX.Element; helpTip?: string; extra?: JSX.Element; error?: string | null; children: JSX.Element }) {
  return (
    <div class={`ct-leg ct-leg-${props.kind}`} classList={{ bad: !!props.error }} data-field={props.field}>
      <span class="ct-chip">
        <I n={props.kind} />
        {props.label}
      </span>
      <span class="ct-leg-val">{props.children}</span>
      <span class="ct-leg-help num" data-tip={props.helpTip}>
        {props.help}
        <Show when={props.extra}>
          <span class="ct-leg-extra">{props.extra}</span>
        </Show>
      </span>
      <Err text={props.error ?? null} />
    </div>
  );
}

/** A secondary choice as a pill with an icon and a caret (a native select: one tab stop, ↑ / ↓ or a click to change). */
function Pick<T extends string>(props: { label: string; field?: Field; class?: string; icon?: IconId; warn?: boolean; items: { id: T; label: string; tip?: string; disabled?: boolean }[]; value: T; onPick(v: T): void }) {
  const opt = (it: { id: T; label: string; disabled?: boolean }) => (
    <option value={it.id} disabled={it.disabled} selected={it.id === props.value}>
      {it.label}
    </option>
  );
  return (
    <span class={`ct-pick ${props.class ?? ''}`} classList={{ warn: !!props.warn, iconed: !!props.icon }} data-field={props.field} data-tip={props.items.find((i) => i.id === props.value)?.tip}>
      <Show when={props.icon}>{(n) => <I n={n()} />}</Show>
      <select aria-label={props.label} value={props.value} onChange={(e) => props.onPick(e.currentTarget.value as T)}>
        <For each={props.items}>{opt}</For>
      </select>
    </span>
  );
}

/** A segmented choice: one tab stop, ← / → to move. */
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

/**
 * A number in a grey box: ₹ or a unit beside it, − / + at its ends (`pm`) or ▴ / ▾ on hover or focus; ↑ / ↓ step too
 * (Shift: ten); typed, read on Enter or leaving.
 */
function Stepper(props: { label: string; value: number | null; step: number; whole?: boolean; digits?: number; tip?: string; hint?: string; pre?: string; post?: JSX.Element; pm?: boolean; short?: boolean; parse?(s: string): number | null; onChange(v: number | null): void }) {
  const step = (by: number) => props.onChange(stepValue(props.value, by, props.step, props.whole));
  const shown = () => (props.value === null ? '' : props.whole ? props.value.toLocaleString('en-IN') : inr(props.value, props.digits ?? 2));
  const commit = (el: HTMLInputElement) => {
    if (el.value === shown()) return;
    const v = props.parse ? props.parse(el.value) : num(el.value.replace(/[,₹\s]/g, ''));
    props.onChange(v);
    el.value = shown();
  };
  return (
    <div class="ct-box ct-stepper" classList={{ pm: !!props.pm, short: !!props.short }} data-tip={props.tip}>
      <Show when={props.pm}>
        <button type="button" class="ct-pm" tabIndex={-1} aria-label={`${props.label}: less`} onClick={() => step(-1)}>
          <I n="minus" />
        </button>
      </Show>
      <Show when={props.pre}>
        <span class="ct-pre" aria-hidden="true">
          {props.pre}
        </span>
      </Show>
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
      <Show when={props.post}>
        <span class="ct-post">{props.post}</span>
      </Show>
      <Show
        when={props.pm}
        fallback={
          <span class="ct-steps">
            <button type="button" tabIndex={-1} aria-label={`${props.label}: more`} onClick={() => step(1)}>
              ▴
            </button>
            <button type="button" tabIndex={-1} aria-label={`${props.label}: less`} onClick={() => step(-1)}>
              ▾
            </button>
          </span>
        }
      >
        <button type="button" class="ct-pm" tabIndex={-1} aria-label={`${props.label}: more`} onClick={() => step(1)}>
          <I n="plus" />
        </button>
      </Show>
    </div>
  );
}
