/**
 * Paper orders and positions on the charts, and the open ticket's lines
 * (docs/brokers/order-fields.md). On a stock's chart:
 *
 * - the ticket's entry (limit, trigger), stop-loss and target while it is
 *   open, dashed, each dragged to set its field (lib/order-model `withLine`:
 *   the entry carries the bracket with it);
 * - each working paper order at its price, with its side, qty and type; a
 *   drag moves it (`/orders/{id}/modify`), its × cancels it;
 * - each open paper position at its average with its P&L, its stop and its
 *   target, which a drag moves (`/positions/{id}/stop`, `/target`); with an
 *   exit plan, a line per target (sold, selling, or left with its reward) and
 *   its stop named a trail once it trails;
 * - the ticket's exit plan, a dashed line per target (`TP1 50% +₹2,400`),
 *   dragged to set its price.
 *
 * The chart takes the shapes from app/ui `paperShapes` (ids −5,000,000 down);
 * this module is loaded with the first tradable chart's buy/sell buttons.
 * Paper only: nothing here reaches a real broker.
 */
import { createEffect, createRoot, createSignal, untrack } from 'solid-js';
import { paperShapes, setPaperShapes, type ShownTrades } from '../app/ui';
import { toast } from '../lib/toasts';
import { bookLines, type BookLine, type LineField, type TicketLine } from '../lib/order-model';
import { api, type BreakoutEntry, type LadderEntry, type Position, type Trouble, type WorkingOrder } from '../lib/trade';
import { everyVisible } from '../lib/visible-poll';
import { sessionAt } from '../lib/market-clock';
import { oneAsk } from '../lib/one-ask';

type Shape = ShownTrades['parts'][number];

/** A line of the open ticket: its own fields', or an exit plan's target (`tp1`…), dragged to set it. */
export type DraftLine = Omit<TicketLine, 'field'> & { field: LineField | `tp${number}` | 'level' | 'ladderStart' | 'ladderFrom' | 'ladderTo' | `rung${number}`; fixed?: boolean };

/** The open ticket of a chart, by the chart's id: its market, lines, and what a dragged line does. */
export interface TicketDraft {
  market: string;
  lines: DraftLine[];
  move(field: DraftLine['field'], price: number): void;
}

const [drafts, setDrafts] = createSignal<Record<string, TicketDraft>>({});
const [orders, setOrders] = createSignal<WorkingOrder[]>([]);
const [positions, setPositions] = createSignal<Position[]>([]);
const [entries, setEntries] = createSignal<{ breakouts: BreakoutEntry[]; ladders: LadderEntry[] }>({ breakouts: [], ladders: [] });
const [trouble, setTrouble] = createSignal<Trouble | null>(null);
export { orders as paperOrders, positions as paperPositions, trouble as paperTrouble };

/** A chart's ticket lines; null takes them away. */
export function setTicketDraft(key: string, d: TicketDraft | null): void {
  const all = { ...untrack(drafts) };
  if (d) all[key] = d;
  else if (key in all) delete all[key];
  else return;
  setDrafts(all);
}

/**
 * Ask the paper broker now (at most one question at a time). After a change
 * (`fresh`, the default: an order placed, moved or cancelled) a question already
 * on its way was asked before the change, so one more follows it; the poll
 * (`fresh` false) is content with the one on its way (lib/one-ask).
 */
export const refreshBook: (fresh?: boolean) => Promise<void> = oneAsk(async () => {
  const [o, p, e] = await Promise.all([api.orders(), api.positions(), api.entries()]);
  if (o.ok) setOrders(o.value);
  if (p.ok) setPositions(p.value);
  // An older server has no entries: nothing drawn for them.
  if (e.ok) setEntries(e.value);
  setTrouble(!o.ok ? o.trouble : !p.ok ? p.trouble : null);
});

/** How often: 3 s while NSE trades, 30 s when not, 5 minutes for a browser the server will not answer. */
const every = (): number => {
  const t = trouble();
  if (t && (t.kind === 'signed-out' || t.kind === 'not-owner' || t.kind === 'not-found')) return 5 * 60_000;
  return sessionAt(Date.now()).state === 'open' ? 3_000 : 30_000;
};

let users = 0;
let stopPoll: (() => void) | null = null;
let built = false;

/** Keep the book fresh while a tradable chart shows; returns the release. */
export function watchBook(): () => void {
  build();
  if (users++ === 0) {
    let last = 0;
    void refreshBook(false).then(() => (last = Date.now()));
    stopPoll = everyVisible(() => {
      if (Date.now() - last < every() - 300) return;
      last = Date.now();
      void refreshBook(false);
    }, 1_000);
  }
  let done = false;
  return () => {
    if (done) return;
    done = true;
    if (--users === 0) {
      stopPoll?.();
      stopPoll = null;
    }
  };
}

const css = (name: string, fallback: string) => getComputedStyle(document.documentElement).getPropertyValue(name).trim() || fallback;

const priced = (v: number) => v.toLocaleString('en-IN', { minimumFractionDigits: 2, maximumFractionDigits: 2 });

/**
 * A level across the chart, named and priced: at its right end by the price
 * axis, or at its left (`left`) where the open ticket covers the right.
 */
const level = (at: number, label: string, color: string, dash: 'solid' | 'dashed' | 'dotted', back: string, width: number, left: boolean): Shape => ({
  kind: 'horizontal',
  points: [{ time: Date.now(), price: at }],
  // No name (a ladder's rungs between its ends): the line alone, no price beside it either.
  label: !label ? null : left ? `${label}  ${priced(at)}` : label,
  style: { color, width, dash, textColor: color, priceLabels: !left && !!label, labelRight: !left, ...(back ? { textBg: back } : {}) },
});

/** A short level from a time on (an independent ladder rung's stop or target, from its fill), named at its start. */
const short = (from: number, at: number, label: string, color: string, dash: 'solid' | 'dashed' | 'dotted', back: string): Shape => ({
  kind: 'ray',
  points: [{ time: from, price: at }],
  label,
  style: { color, width: 1, dash, textColor: color, priceLabels: false, ...(back ? { textBg: back } : {}) },
});

/** The shapes of every market with a ticket, an order or a position. */
function shapesOf(): Record<string, Shape[]> {
  const out: Record<string, Shape[]> = {};
  const bull = css('--bull', '#089981');
  const bear = css('--bear', '#f23645');
  const accent = css('--primary', '#2962ff');
  const page = css('--bg', '');
  const back = /^#[0-9a-f]{6}$/i.test(page) ? `${page}d9` : '';
  const tone: Record<BookLine['tone'], string> = { buy: bull, sell: bear, sl: bear, tp: bull, 'pos-up': bull, 'pos-down': bear };
  const ticketOn = new Set(Object.values(drafts()).map((d) => d.market));
  const markets = new Set([...orders().map((o) => o.market), ...positions().filter((p) => p.status === 'open').map((p) => p.market), ...entries().breakouts.filter((b) => b.status === 'armed').map((b) => b.market), ...entries().ladders.filter((l) => l.working).map((l) => l.market)]);
  for (const m of markets) {
    for (const l of bookLines(m, orders(), positions(), entries())) {
      const s = l.from !== undefined ? short(l.from, l.price, l.label, tone[l.tone], l.dash, back) : level(l.price, l.label, tone[l.tone], l.dash, back, l.tone.startsWith('pos') && l.dash === 'solid' ? 1.5 : 1, ticketOn.has(m));
      const act = l.act;
      if (act) {
        const live: Record<string, string | number> = { live: 'paper', pkind: act.kind };
        if (act.kind === 'order') Object.assign(live, { oid: act.id, field: act.field, cancel: act.cancel ? 1 : 0 });
        else if (act.kind === 'entry') Object.assign(live, { eid: act.id, field: act.field, cancel: 1, ...(act.orderId ? { oid: act.orderId } : {}) });
        else live.pid = act.positionId;
        Object.assign(s.style, live);
      }
      // A ladder's stop line: its orders, rung by rung, when pointed at.
      if (l.tip) Object.assign(s.style, { tip: l.tip });
      (out[m] ??= []).push(s);
    }
  }
  // The open tickets' lines, over the rest: nothing of them is placed yet.
  const draftTone = { buy: accent, sell: accent, sl: bear, tp: bull };
  for (const [key, d] of Object.entries(drafts())) {
    for (const l of d.lines) {
      const s = level(l.price, l.label, draftTone[l.tone], 'dashed', back, l.fixed ? 1 : 1.5, true);
      // A ladder's inner rungs follow its ends: drawn, not dragged.
      if (!l.fixed) Object.assign(s.style, { live: 'paper', pkind: 'draft', draft: key, field: l.field });
      (out[d.market] ??= []).push(s);
    }
  }
  return out;
}

function build(): void {
  if (built) return;
  built = true;
  createRoot(() => {
    let pending: ReturnType<typeof setTimeout> | undefined;
    createEffect(() => {
      const inputs = [drafts(), orders(), positions(), entries()];
      void inputs;
      if (pending) clearTimeout(pending);
      // A drag's moves arrive fast: drawn at most every 60 ms.
      pending = setTimeout(() => {
        pending = undefined;
        setPaperShapes(shapesOf());
      }, 60);
    });
  });
}

type Style = Record<string, string | number | boolean>;

const refused = (what: string, why: string) => toast({ tone: 'warn', title: `${what} not changed`, body: why }, 8_000);

/**
 * A paper line let go at `at`: the ticket's field takes it, or the order or
 * position is changed at the paper broker. The lines are drawn afresh after,
 * so a refusal puts the line back where it was.
 */
export async function dropLine(s: Style | undefined, at: number | undefined): Promise<void> {
  if (!s || s.live !== 'paper' || !(at && at > 0)) return;
  if (s.pkind === 'draft') {
    drafts()[String(s.draft)]?.move(String(s.field) as DraftLine['field'], at);
    return;
  }
  let got: { ok: boolean; trouble?: Trouble } = { ok: true };
  if (s.pkind === 'order' || (s.pkind === 'entry' && s.oid)) {
    const change = s.field === 'trigger' ? { trigger: at } : { price: at };
    got = await api.modifyOrder(String(s.oid), change);
    if (!got.ok) refused('Order', got.trouble!.text);
  } else if (s.pkind === 'stop') {
    got = await api.moveStop(String(s.pid), at);
    if (!got.ok) refused('Stop', got.trouble!.text);
  } else if (s.pkind === 'target' || s.pkind === 'entryTarget') {
    got = await api.setTarget(String(s.pid), at);
    if (!got.ok) refused('Target', got.trouble!.text);
  }
  await refreshBook();
  // Drawn again even when nothing changed, so the line goes back.
  setPaperShapes({ ...paperShapes() });
}

/** The × on an order's line: cancel it at the paper broker. */
export async function cancelLine(s: Style | undefined, label: string | null = null): Promise<void> {
  if (s?.pkind === 'entry' && s.eid) {
    // A breakout stops waiting; a ladder's unfilled rungs go, the shares it bought keep their stop.
    const got = await api.cancelEntry(String(s.eid));
    if (got.ok) toast({ tone: 'info', title: String(s.eid).startsWith('b') ? 'Paper breakout cancelled' : 'Paper ladder cancelled', body: label ?? '' }, 3_000);
    else refused('Entry', got.trouble.text);
    await refreshBook();
    return;
  }
  if (!s || s.pkind !== 'order' || !s.oid) return;
  const got = await api.cancelOrder(String(s.oid));
  if (got.ok) toast({ tone: 'info', title: 'Paper order cancelled', body: label ?? '' }, 3_000);
  else refused('Order', got.trouble.text);
  await refreshBook();
}
