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
 *   R, or an exit plan beside it (targets in tranches, breakeven, a trail, a
 *   time exit: lib/exit-plan), Advanced (validity, disclosed, AMO, tag, the broker's own); the figures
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
  newTag,
  toPaper,
  withLine,
  withType,
} from '../lib/order-model';
import { api, type InstrumentFacts, istDate, type ManualOrder, type Risk, type TradeSettings } from '../lib/trade';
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
  SINGLE,
  stopLevelOf,
  targetLevelOf,
} from '../lib/ladder';
import { cancelLine, type DraftLine, refreshBook, setTicketDraft, watchBook } from './paper-lines';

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

/** What a line's × cancels: the order, one rung of a ladder, a breakout, or an older ladder's unfilled rungs. */
const xWords = (s: Record<string, string | number | boolean>): string =>
  s.pkind !== 'entry'
    ? /^Rung \d+ · buy /.test(String(s.tip ?? '')) ? `${s.tip}: × cancels this rung only (the other rungs and their stops stay)` : 'Cancel this paper order'
    : String(s.eid).startsWith('b') ? 'Cancel this paper breakout' : 'Cancel the ladder’s unfilled rungs (the shares bought keep their stop)';

/** A working paper order's ×, beside its line's label at the right; a line with only a tip (a ladder's stop orders) shows an ⓘ with it. */
export function PaperLineX(props: { style: Record<string, string | number | boolean>; label: string | null; y: number; right: number; onEnter(): void; onLeave(): void }) {
  return (
    <div class="ct-x" style={{ top: `${props.y + 3}px`, right: `${props.right}px` }} onPointerEnter={props.onEnter} onPointerLeave={props.onLeave} onPointerDown={(e) => e.stopPropagation()} onDblClick={(e) => e.stopPropagation()}>
      {props.style.cancel ? (
        <button aria-label={xWords(props.style)} data-tip={`${xWords(props.style)}${props.style.oid ? ' (drag its line to move it)' : ''}`} onClick={() => void cancelLine(props.style, props.label)}>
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
/** The entries beside the order types, in the type's select (paper buys). */
const ENTRIES: { id: EntryMode; label: string; tip: string }[] = [
  { id: 'breakout', label: 'Breakout', tip: 'Breakout: buys when the price crosses a level — on touch, or on a 5-min close above it' },
  { id: 'ladder', label: 'Ladder', tip: 'Ladder: limit buys a gap apart going down, each its own trade with its own stop' },
];
const BREAKOUT_ON: { id: 'touch' | 'close5m'; label: string; tip: string }[] = [
  { id: 'touch', label: 'On touch', tip: 'A stop-limit at the broker: it buys as the price trades through the level' },
  { id: 'close5m', label: '5-min close', tip: 'Stonky waits for a completed 5-minute bar closing above the level, then places a limit' },
];
const VALIDITIES: { id: 'day' | 'gtc'; label: string; tip: string }[] = [
  { id: 'day', label: 'Today', tip: 'Waits until the day’s end' },
  { id: 'gtc', label: 'Until cancelled', tip: 'Placed again each session until it buys or you cancel it' },
];
const LAD_INPUTS: { id: LadderInput; label: string; tip: string }[] = [
  { id: 'gap', label: 'Gap', tip: 'A start price, a gap between rungs and a count: rungs going down from the start' },
  { id: 'range', label: 'Range', tip: 'Two prices and a count: rungs evenly spaced between them' },
];
const GAP_UNITS: { id: GapUnit; label: string; tip: string }[] = [
  { id: 'pct', label: '%', tip: 'The gap as a percent of the start price' },
  { id: 'rs', label: '₹', tip: 'The gap in rupees' },
];
const STOP_MODES: { id: LevelMode; label: string; tip: string }[] = [
  { id: 'pct', label: '%', tip: 'Each rung’s stop a percent below its own buy' },
  { id: 'rs', label: '₹', tip: 'Each rung’s stop rupees below its own buy' },
  { id: 'same', label: 'Same', tip: 'One stop price for every rung' },
];
const TARGET_MODES: { id: LevelMode | 'none'; label: string; tip: string }[] = [
  { id: 'none', label: 'None', tip: 'No target: each rung exits on its stop, your exit or the square-off' },
  { id: 'pct', label: '%', tip: 'Each rung’s target a percent above its own buy: it sells that rung’s shares' },
  { id: 'rs', label: '₹', tip: 'Each rung’s target rupees above its own buy' },
  { id: 'same', label: 'Same', tip: 'One target price for every rung' },
];
const DISTS: { id: 'equal' | 'weighted'; label: string; tip: string }[] = [
  { id: 'equal', label: 'Equal', tip: 'The same shares at every rung' },
  { id: 'weighted', label: 'More lower', tip: 'More shares at the lower (better) prices' },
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
    const u = unit();
    const x = t();
    if (mode() === 'ladder' && u !== 'qty') {
      // Every rung filled and stopped out at its own stop loses at most the risk asked.
      const budget = u === 'pct' ? (capital() * sizeValue('pct')) / 100 : sizeValue('rs');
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
      return { qty, riskRs: null, capped: maxQty !== undefined && qty >= maxQty - lot };
    }
    return sizeOf(u, u === 'qty' ? x.qty : sizeValue(u), { side: x.side, entry: entry(), stop: x.stopOn ? x.stopLoss : null, capital: capital(), maxNotionalPct: rules()?.maxNotionalPct });
  });
  createEffect(() => {
    if (stage() === 'review' || unit() === 'qty') return;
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
        lines.unshift({ field: end ?? `rung${i + 1}`, price: r.price, label: named ? `${i === 0 ? `Ladder · R1` : `R${i + 1}`}${r.qty ? ` · buy ${r.qty}` : ''}` : '', tone: 'buy', fixed: !end });
        // The top's and the bottom's stop and target only: the rest lie between, every one in the rows' notes.
        const e = i === 0 || i === rungs.length - 1 ? ex?.[i] : undefined;
        if (e) lines.push({ field: `rung${i + 1}`, price: e.stop, label: `R${i + 1} stop`, tone: 'sl', fixed: true });
        if (e?.target != null) lines.push({ field: `rung${i + 1}`, price: e.target, label: `R${i + 1} target`, tone: 'tp', fixed: true });
      });
    }
    // An exit plan's targets, a dashed line each: TP1 50% +₹2,400.
    if (planned()) for (const tr of tranches()) lines.push({ field: `tp${tr.n}`, price: tr.price, label: `TP${tr.n} ${Math.round(tr.pct)}% +₹${inr(tr.reward, 0)}`, tone: 'tp' });
    setTicketDraft(props.chartId, {
      market: props.market,
      lines,
      move: (field, price) => {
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
    tagFor = reviewTag(tagFor, key, untrack(t).tag, newTag);
    const tag = tagFor.tag;
    body.tag = tag;
    setFrozen({ body, words: reviewWords() + exitSentence() });
    setStage('review');
    if (tag !== untrack(t).tag) set({ tag });
    queueMicrotask(() => root?.querySelector<HTMLElement>('.ct-place')?.focus());
  };
  const back = () => {
    setStage('edit');
    setSendError(null);
    queueMicrotask(focusEntry);
  };
  /** The body for `/api/trade/orders`: the order, a breakout's or ladder's entry, the exit plan. */
  const bodyOf = (): ManualOrder => {
    const body = toPaper(order());
    const how = entrySpecOf(ed(), tick(), instrument().lot);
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
    if (!got.ok) return setSendError(got.trouble.text);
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
    const sl = t().stopLoss !== null ? ` At the broker it is a stop-limit, its limit ${rules()?.slLimitGapPct ?? 0.5}% lower (₹${inr(onTick(t().stopLoss! * (1 - (rules()?.slLimitGapPct ?? 0.5) / 100), tick(), 'down'))}).` : '';
    return `The rulebook’s stop: the farthest of today’s low, ${r.minStopPct}% and ${r.atrStopMult} × daily ATR — here ${words}${day() ? '' : ' (today’s low and ATR come from Trade Plan; this stock is not on it)'}. It follows the entry until you move it.${sl}`;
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
      <button class="ct-exit-toggle" aria-expanded={exitOpen()} aria-controls="ct-exitbox" data-tip="Exit plan: all at the target, Thirds, the Rulebook, or your own targets; breakeven, a trail, a time exit" onClick={() => setExitOpen(!exitOpen())}>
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
    { id: 'emaAtr', label: 'EMA − ATR', tip: 'Trail: the 5-min EMA less k × ATR(14), the rulebook’s trail', step: 0.1 },
    { id: 'atr', label: 'ATR', tip: 'Trail: the best 5-min bar less k × ATR(14)', step: 0.1 },
    { id: 'pct', label: '%', tip: 'Trail: a percent under the best price since it started', step: 0.1 },
    { id: 'points', label: '₹', tip: 'Trail: rupees under the best price since it started', step: 0.5 },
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
                <th scope="col" data-tip="A price, an R multiple of the stop’s distance (1.5r) or a move (4%)">At</th>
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
                        title={trOf(i()) ? `₹${inr(trOf(i())!.price)}` : 'Merged into the target before: too few shares'}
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
            <label class="ct-check" data-tip="When the first target sells, the stop goes to the entry">
              <input type="checkbox" checked={exit().breakeven} onChange={(e) => editExit({ breakeven: e.currentTarget.checked })} />
              <span>Breakeven after TP1</span>
            </label>
          </Show>
          <div class="ct-opt ct-opt-trail">
            <label class="ct-check" data-tip={planned() && exit().rows.length ? 'The stop follows the price up once the first target sells' : 'The stop follows the price up from the fill'}>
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
            <label class="ct-check" data-tip={`Everything out at this time${t().product === 'intraday' ? `, before the ${rules()?.squareOff ?? '15:15'} square-off` : ''}`}>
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
  /** Same qty off: each rung's price and shares, typed; its stop and risk beside them. Every input greyed so it reads as editable. */
  const RungList = () => {
    const level = () => stopLevelOf(ed());
    const cell = (i: number, key: 'price' | 'qty', fallback: number | null) => (
      <input
        class="ct-tp-in"
        classList={{ 'ct-rl-qty': key === 'qty', edited: ed().edits[i]?.[key] !== undefined }}
        inputMode={key === 'qty' ? 'numeric' : 'decimal'}
        aria-label={`Rung ${i + 1}: ${key === 'qty' ? 'shares' : 'limit price'}`}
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
    return (
      <table class="ct-tps ct-rl num" aria-label="The rungs: price and shares each">
        <thead>
          <tr>
            <th scope="col" aria-label="Rung" />
            <th scope="col">Price</th>
            <th scope="col">Qty</th>
            <th scope="col" data-tip="Its own stop, from its own buy">Stop</th>
            <th scope="col">Risk</th>
          </tr>
        </thead>
        <tbody>
          <For each={gapPrices()}>
            {(p, i) => {
              const price = () => ed().edits[i()]?.price ?? p;
              const qty = () => ed().edits[i()]?.qty ?? ed().rungQty ?? 0;
              const stop = () => (level() ? rungStop(price(), level()!, tick()) : null);
              return (
                <tr>
                  <th scope="row">R{i() + 1}</th>
                  <td>{cell(i(), 'price', p)}</td>
                  <td>{cell(i(), 'qty', ed().rungQty)}</td>
                  <td class="ct-rl-dim">{stop() !== null ? inr(stop()) : '–'}</td>
                  <td class="ct-rl-dim">{stop() !== null && qty() > 0 ? `₹${inr((price() - stop()!) * qty(), 0)}` : '–'}</td>
                </tr>
              );
            }}
          </For>
        </tbody>
      </table>
    );
  };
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

      {/* A div, not a fieldset: a fieldset's own content box never shrinks to a height it is not given (the quick
          popover's and the floating ticket's come from a max-height), so its overflow clipped and could not scroll. */}
      <div class="ct-body" inert={stage() === 'review'}>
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
              items={[
                ...TYPES.map((k) => ({ id: k.id as OrderType | EntryMode, label: k.label, tip: `${k.label}: ${k.tip}${t().broker !== 'paper' ? ` · ${BROKER_WORDS[t().broker as 'dhan' | 'zerodha'].type[k.id]}` : ''}` })),
                ...(entryable() ? ENTRIES.map((k) => ({ ...k, group: 'Entries' })) : []),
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

        <div class="ct-grid">
          <Show when={mode() === 'breakout'}>
            <Row
              label="Breakout at"
              field="price"
              error={err('price')}
              aux={<Seg label="Buys on" class="ct-on" items={BREAKOUT_ON} value={ed().on} onPick={(v) => editEd({ on: v })} />}
              sub={vsLast(ed().level)}
            >
              <Stepper label="Breakout level" value={ed().level} step={tick()} onChange={(v) => editEd({ level: v })} />
            </Row>
            <Row
              label="Buffer"
              aux={
                <Show when={t().product !== 'intraday'} fallback={<span class="ct-note-inline">today</span>}>
                  <Pick label="Breakout validity" class="ct-validity" items={VALIDITIES} value={ed().validity} onPick={(v) => editEd({ validity: v })} />
                </Show>
              }
              sub={breakoutLimit(ed(), tick()) !== null ? `buys up to ₹${inr(breakoutLimit(ed(), tick()))}` : ''}
              subTip="The most the buy pays: the level and the buffer. Sized by risk on this price."
            >
              <Stepper label="Buffer, rupees over the level" value={bufferOf(ed(), tick())} step={tick()} tip="Rupees over the level the limit may pay (default: 3 ticks or 0.1%)" onChange={(v) => editEd({ buffer: v ?? 0 })} />
            </Row>
          </Show>
          <Show when={mode() === 'ladder'}>
            <Show
              when={ed().input === 'gap'}
              fallback={
                <>
                  <Row label="From" field="price" error={err('price')} tag={<Seg label="Rungs by" class="ct-lin" items={LAD_INPUTS} value={ed().input} onPick={pickInput} />} sub={vsLast(ladTop())}>
                    <Stepper label="Ladder top: the first buy" value={ladTop()} step={tick()} onChange={(v) => editEd({ from: v, to: ladBottom() })} />
                  </Row>
                  <Row label="To" sub={vsLast(ladBottom())}>
                    <Stepper label="Ladder bottom: the last buy" value={ladBottom()} step={tick()} onChange={(v) => editEd({ from: ladTop(), to: v })} />
                  </Row>
                </>
              }
            >
              <Row label="Start" field="price" error={err('price')} tag={<Seg label="Rungs by" class="ct-lin" items={LAD_INPUTS} value={ed().input} onPick={pickInput} />} sub={vsLast(ed().start)}>
                <Stepper label="Ladder start: the top buy" value={ed().start} step={tick()} onChange={(v) => editEd({ start: v })} />
              </Row>
              <Row label="Gap" tag={<Seg label="Gap in" class="ct-units" items={GAP_UNITS} value={ed().gapUnit} onPick={(u) => editEd({ gapUnit: u, gap: u === 'pct' ? 0.1 : Math.max(tick(), onTick((ed().start ?? 100) * 0.001, tick())) })} />} sub={ed().gapUnit === 'pct' && ed().start ? `≈ ₹${inr((ed().start! * ed().gap) / 100)} between rungs` : ''}>
                <Stepper label={ed().gapUnit === 'pct' ? 'Gap between rungs, percent' : 'Gap between rungs, rupees'} value={ed().gap} step={ed().gapUnit === 'pct' ? 0.05 : tick()} digits={ed().gapUnit === 'pct' ? 2 : 2} onChange={(v) => v !== null && v > 0 && editEd({ gap: v })} />
              </Row>
            </Show>
            <Row
              label="Rungs"
              tag={
                <Show when={ed().input === 'range'} fallback={
                  <label class="ct-check ct-same" data-tip="On: one quantity for every rung. Off: each rung’s price and shares in a list">
                    <input type="checkbox" checked={ed().sameQty} onChange={(e) => pickSame(e.currentTarget.checked)} />
                    <span>Same qty</span>
                  </label>
                }>
                  <Seg label="Shares per rung" class="ct-dist" items={DISTS} value={ed().dist} onPick={(v) => editEd({ dist: v })} />
                </Show>
              }
              sub={lad() ? <span class="ct-ladder-what">{ladderLine(lad()!, ed(), ladExits())}</span> : ''}
              subTip={lad() ? lad()!.rungs.map((r, i) => `R${i + 1} ${r.qty} @ ₹${inr(r.price)}${ladExits()?.[i] ? ` · stop ₹${inr(ladExits()![i]!.stop)}` : ''}`).join('\n') : undefined}
            >
              <span class="ct-rungs">
                <Stepper label="Rungs" value={ed().rungs} step={1} whole onChange={(v) => v !== null && editEd({ rungs: Math.min(MAX_RUNGS, Math.max(MIN_RUNGS, Math.round(v))) })} />
              </span>
            </Row>
            <Show when={lad()?.warnings.length}>
              <p class="ct-warn">{lad()!.warnings.join(' · ')}</p>
            </Show>
          </Show>
          <Show when={mode() === 'single' && t().type === 'market'}>
            <Row label="Price" field="price" sub={`≈ ₹${inr(last())}`}>
              <span class="ct-market" data-tip="A market order fills at the best price now">
                Market
              </span>
            </Row>
          </Show>
          <Show when={mode() === 'single' && needsTrigger(t().type)}>
            <Row label="Trigger" field="trigger" error={err('trigger')} sub={vsLast(t().trigger)}>
              <Stepper label="Trigger" value={t().trigger} step={tick()} onChange={(v) => set({ trigger: v })} />
            </Row>
          </Show>
          <Show when={mode() === 'single' && needsPrice(t().type)}>
            <Row label={t().type === 'limit' ? 'Limit price' : 'Then limit at'} field="price" error={err('price')} sub={vsLast(t().price)}>
              <Stepper label={t().type === 'limit' ? 'Limit price' : 'Limit price after the trigger'} value={t().price} step={tick()} onChange={(v) => set({ price: v })} />
            </Row>
          </Show>

          <Show when={mode() === 'ladder'}>
            <Row
              label="Stop per rung"
              field="stopLoss"
              error={err('stopLoss')}
              tag={<Seg label="Each rung’s stop" class="ct-modes" items={STOP_MODES} value={ed().stopMode} onPick={(m) => editEd({ stopMode: m, stopValue: m === 'same' ? (ladBottom() !== null ? onTick(ladBottom()! * 0.99, tick(), 'down') : null) : m === 'pct' ? (rules()?.minStopPct ?? 1) : Math.max(tick(), onTick((ladTop() ?? 100) * 0.01, tick())) })} />}
              sub={[ed().stopMode === 'pct' ? `${ed().stopValue ?? '–'}% under each buy` : ed().stopMode === 'rs' ? `₹${inr(ed().stopValue)} under each buy` : 'one price for all', ladSpan('stop')].filter(Boolean).join(' · ')}
              subTip="Each rung’s stop goes in when that rung fills, for its shares only, figured from its own limit price"
            >
              <Stepper label={ed().stopMode === 'pct' ? 'Stop, percent below each rung’s buy' : ed().stopMode === 'rs' ? 'Stop, rupees below each rung’s buy' : 'Stop price for every rung'} value={ed().stopValue} step={ed().stopMode === 'pct' ? 0.1 : tick()} onChange={(v) => editEd({ stopValue: v })} />
            </Row>
          </Show>
          <Show when={bracketable() && mode() !== 'ladder'}>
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
            label={gapIn() ? (ed().sameQty ? (unit() === 'qty' ? 'Qty per rung' : 'Size per rung') : 'Quantity') : side() === 'buy' && rules() ? 'Size' : 'Quantity'}
            field="qty"
            error={err('qty')}
            tag={
              <Show when={side() === 'buy' && rules() && !(gapIn() && !ed().sameQty)}>
                <Seg label="Size in" class="ct-units" items={UNITS.map((u) => ({ id: u.id, label: u.label, tip: u.tip }))} value={unit()} onPick={(u) => setUnit(u)} />
              </Show>
            }
            subTip={sizing().capped ? `Capped by the largest position (${rules()?.maxNotionalPct ?? 50}% of capital)` : undefined}
            sub={
              <Show when={side() === 'sell' && t().broker === 'paper' && facts()} fallback={
                <>
                  <Show when={gapIn()} fallback={
                    <Show when={unit() !== 'qty'}>
                      <b>{t().qty ?? 0} shares</b>
                      {' · '}
                    </Show>
                  }>
                    <b>{ed().sameQty ? `${ed().rungQty ?? 0} × ${lad()?.rungs.length ?? ed().rungs} = ` : ''}{(t().qty ?? 0).toLocaleString('en-IN')} sh</b>
                    {' · '}
                  </Show>
                  {riskRs() !== null ? `₹${inr(riskRs(), 0)} risk${mode() === 'ladder' ? ' if all fill' : ''}${unit() === 'qty' && riskPct() !== null ? ` · ${riskPct()!.toFixed(2)}%` : ''}` : side() === 'buy' && !t().stopOn ? 'no stop: not sized by risk' : `value ₹${inr(notional(), 0)}`}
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
              <Show when={gapIn()} fallback={<Stepper label="Quantity" value={t().qty} step={1} whole onChange={(v) => set({ qty: v === null ? null : Math.max(0, Math.round(v)) })} />}>
                <Show when={ed().sameQty} fallback={<span class="ct-market num" data-tip="The rungs’ shares, from the list below">{(t().qty ?? 0).toLocaleString('en-IN')}</span>}>
                  <Stepper label="Shares per rung" value={ed().rungQty} step={instrument().lot} whole onChange={(v) => editEd({ rungQty: v === null ? null : Math.max(0, Math.round(v)) })} />
                </Show>
              </Show>
            </Show>
          </Row>
          <Show when={gapIn() && !ed().sameQty}>
            <RungList />
          </Show>

          <Show when={bracketable() && !compact() && !paperCnc()}>
            <Show when={mode() === 'ladder'}>
              <Row
                label="Target per rung"
                field="target"
                error={err('target')}
                tag={<Seg label="Each rung’s target" class="ct-modes" items={TARGET_MODES} value={ed().targetMode} onPick={(m) => editEd({ targetMode: m, targetValue: m === 'none' ? null : m === 'same' ? (ladTop() !== null ? onTick(ladTop()! * 1.02, tick(), 'up') : null) : m === 'pct' ? 2 : Math.max(tick(), onTick((ladTop() ?? 100) * 0.02, tick())) })} />}
                sub={reward() ? <span class="ct-reward">{`${ed().targetMode === 'pct' ? `${ed().targetValue}% over each buy · ` : ed().targetMode === 'rs' ? `₹${inr(ed().targetValue)} over each buy · ` : ''}${ladSpan('target')} · +₹${inr(reward()!.rs, 0)}${reward()!.r !== null ? ` · ${reward()!.r!.toFixed(1)}R` : ''}`}</span> : ed().targetMode === 'none' ? 'each rung exits on its stop, your exit or 15:15' : ''}
                subTip="A rung’s target sells that rung’s shares only, and takes its stop with it"
              >
                <Show when={ed().targetMode !== 'none'} fallback={<span class="ct-market">None</span>}>
                  <Stepper label={ed().targetMode === 'pct' ? 'Target, percent above each rung’s buy' : ed().targetMode === 'rs' ? 'Target, rupees above each rung’s buy' : 'Target price for every rung'} value={ed().targetValue} step={ed().targetMode === 'pct' ? 0.1 : tick()} onChange={(v) => editEd({ targetValue: v })} />
                </Show>
              </Row>
            </Show>
            <Show when={mode() !== 'ladder'}>
            <Show
              when={!planned()}
              fallback={
                // An exit plan: what it folds to, its total if every target is hit, and who sells what.
                <Row
                  label="Exit"
                  field="target"
                  aux={words().hint}
                  sub={reward() ? <span class="ct-reward">{`+₹${inr(reward()!.rs, 0)} max${reward()!.r !== null ? ` · ${reward()!.r!.toFixed(1)}R` : ''}`}</span> : ''}
                  subTip="Made if every target is hit (the trailed rest not counted), and that over the risk"
                >
                  <span class="ct-exit-what">
                    <ExitToggle text={words().line} />
                  </span>
                </Row>
              }
            >
              <Show
                when={t().targetOn}
                fallback={
                  <Row label="Target" field="target" tag={<RChips on={false} />} aux={exitable() ? <ExitToggle text={exit().trail || exit().timeAt ? words().line.replace('All at target', 'No target') : 'Only the stop'} /> : undefined}>
                    <button class="ct-add" onClick={() => (setTargetR(2), set({ targetOn: true }))} data-tip="An optional target, at 2R: it sells all the shares there">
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
                  aux={<ExitToggle text={exitable() && !isPlainTarget(exit()) ? `${words().hint} · ${words().line.replace('All at target · ', '')}` : words().hint} />}
                  sub={reward() ? <span class="ct-reward">{`+₹${inr(reward()!.rs, 0)}${reward()!.r !== null ? ` · ${reward()!.r!.toFixed(1)}R` : ''}`}</span> : distanceText(entry(), t().target)}
                  subTip={`Target ${t().target !== null ? `₹${inr(t().target)}` : ''} · 100% · ${distanceText(entry(), t().target)} from the entry. It sells all the shares held.`}
                >
                  <Stepper label="Target" value={t().target} step={tick()} parse={(s) => parseLevel(s, { entry: entry(), below: side() !== 'buy', tick: tick(), risk: rr().risk })} hint="A price, % from the entry (3%) or R (2r)" onChange={(v) => typed('target', v)} />
                </Row>
              </Show>
            </Show>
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
      </div>

      <footer class="ct-foot">
        <Show when={problem()}>{(p) => <p class="ct-error">{p()}</p>}</Show>
        <Show when={!caps().enabled}>
          <p class="ct-info">{caps().why}</p>
        </Show>
        <For each={(shown().general ?? []).filter((p) => p !== caps().why)}>{(p) => <p class="ct-error">{p}</p>}</For>
        <Show when={stage() === 'edit' && sendError()}>{(e) => <p class="ct-error">{e()}</p>}</Show>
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
                      <span data-tip={planned() ? 'Made if every target is hit (the trailed rest not counted)' : 'Made if the target is hit: all the shares are sold there'}>
                        <span class="ct-k"> → Reward</span> <b>₹{inr(w().rs, 0)}</b>
                        <Show when={planned() && tranches().length > 1}>
                          <span class="ct-k ct-if"> max</span>
                        </Show>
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
                <span class="ct-go-what">{(mode() === 'single' ? goLabel(t(), symbol()) : entryGoLabel(ed(), t().qty ?? 0, symbol(), lad())).replace(' · ', '\u00a0· ')}</span>
                <Show when={caps().enabled && t().broker === 'paper'}>
                  <span class="ct-paper">paper</span>
                </Show>
              </button>
            </>
          }
        >
          <div class="ct-review" role="group" aria-label="Review the order">
            <p class="ct-review-head">Review · paper, no real order</p>
            <p class="ct-review-what">{frozen()?.words ?? reviewWords() + exitSentence()}</p>
            <p class="ct-review-figs num">
              {riskRs() !== null ? `Risk ₹${inr(riskRs(), 0)}${riskPct() !== null ? ` (${riskPct()!.toFixed(2)}%)` : ''}` : ''}
              {reward() ? ` → reward ₹${inr(reward()!.rs, 0)}${planned() && tranches().length > 1 ? ' if all targets hit' : ''}` : ''}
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
function Pick<T extends string>(props: { label: string; field?: Field; class?: string; warn?: boolean; items: { id: T; label: string; tip?: string; disabled?: boolean; group?: string }[]; value: T; onPick(v: T): void }) {
  const opt = (it: { id: T; label: string; disabled?: boolean }) => (
    <option value={it.id} disabled={it.disabled} selected={it.id === props.value}>
      {it.label}
    </option>
  );
  const groups = () => [...new Set(props.items.flatMap((i) => (i.group ? [i.group] : [])))];
  return (
    <span class={`ct-pick ${props.class ?? ''}`} classList={{ warn: !!props.warn }} data-field={props.field} data-tip={props.items.find((i) => i.id === props.value)?.tip}>
      <select aria-label={props.label} value={props.value} onChange={(e) => props.onPick(e.currentTarget.value as T)}>
        <For each={props.items.filter((i) => !i.group)}>{opt}</For>
        <For each={groups()}>{(g) => <optgroup label={g}>{<For each={props.items.filter((i) => i.group === g)}>{opt}</For>}</optgroup>}</For>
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
