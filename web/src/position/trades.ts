/**
 * A trade with a stop and a target, and what a list of them adds up to — the
 * figures of rsalianto's journal (components/apps/trading-journal/types.ts).
 * Once the chart-drawn journal's; now the Training view's statistics and the
 * drawn position's legs (legs.ts) read them. The journal itself is the
 * automatic trade journal (lib/trade-journal, panels/TradeJournalPanel).
 */

export type Side = 'long' | 'short';
export type Status = 'planned' | 'open' | 'win' | 'loss' | 'closed' | 'breakeven' | 'cancelled';

/** Part taken off on the way to the target, part cut on the way to the stop, or more added. */
export type LegKind = 'take' | 'cut' | 'add';

/** A level drawn with a position: its price and the share of the entry's size it moves (half is 0.5). */
export interface Leg {
  kind: LegKind;
  price: number;
  share: number;
}

/** Coins into or out of a trade: at its entry, a leg, the stop, the target, or by hand. */
export interface Fill {
  kind: 'entry' | 'add' | 'take' | 'cut' | 'stop' | 'target' | 'hand';
  price: number;
  qty: number;
  at: number;
  /** The leg it filled, by its place in `legs`. */
  leg?: number;
}

export interface Trade {
  id: number;
  /** The position drawing it follows; null once that is deleted, or for one added by hand. */
  drawingId: number | null;
  /** Whether the server reads this market's minutes, so price can decide the trade. */
  tracked: boolean;
  market: string;
  side: Side;
  timeframe: string;
  startAt: number;
  entry: number;
  stop: number;
  target: number;
  /** What the position risks, in the quote. */
  risk: number;
  /** The coins its entry buys. */
  qty: number;
  /** Its margin is what those coins are worth at the entry, over this. */
  leverage: number;
  /** Synced from a trading account, `venue:network`; what the exchange filled, with no stop or target of its own. */
  synced?: string | null;
  status: Status;
  openedAt: number | null;
  closedAt: number | null;
  exit: number | null;
  fees: number;
  /** Price decides the status; false once one was set by hand. */
  auto: boolean;
  strategy: string;
  notes: string;
  createdAt: number;
  updatedAt: number;
  legs: Leg[];
  /** What price, or the hand, has filled so far; empty for a trade that kept none. */
  fills: Fill[];
}

// ---------------------------------------------------------------- one trade

const DONE: ReadonlySet<Status> = new Set(['win', 'loss', 'closed', 'breakeven']);
/** Played out, with an exit to weigh it by. */
export const isClosed = (t: Trade): boolean => DONE.has(t.status) && t.exit !== null;
const way = (t: Pick<Trade, 'side'>): number => (t.side === 'long' ? 1 : -1);

/** A trade's coins in and out: what is held, at what average entry, and what those out made. */
export interface Book {
  bought: number;
  sold: number;
  held: number;
  avgEntry: number;
  /** What the coins out made against the average entry. */
  realized: number;
}

export function book(t: Pick<Trade, 'side' | 'fills'>): Book {
  let bought = 0;
  let cost = 0;
  let sold = 0;
  let proceeds = 0;
  for (const f of t.fills) {
    if (f.kind === 'entry' || f.kind === 'add') {
      bought += f.qty;
      cost += f.price * f.qty;
    } else {
      sold += f.qty;
      proceeds += f.price * f.qty;
    }
  }
  const avgEntry = bought > 0 ? cost / bought : 0;
  return { bought, sold, held: Math.max(0, bought - sold), avgEntry, realized: (proceeds - avgEntry * sold) * (t.side === 'long' ? 1 : -1) };
}

/** What the trade made, in the quote, fees off; null until it is closed. From its fills, or a
 *  trade that kept none, from its exit. */
export function pnl(t: Trade): number | null {
  if (!isClosed(t)) return null;
  if (t.fills.some((f) => f.kind !== 'entry' && f.kind !== 'add')) return book(t).realized - t.fees;
  return (t.exit! - t.entry) * way(t) * t.qty - t.fees;
}

/** How a trade stands, for its colour: won, lost, even, or still to play out. */
export type Outcome = 'win' | 'loss' | 'even' | 'open' | 'planned' | 'cancelled';

export function outcome(t: Trade): Outcome {
  if (t.status === 'planned' || t.status === 'open' || t.status === 'cancelled') return t.status;
  const p = pnl(t);
  return t.status === 'breakeven' || p === null || p === 0 ? 'even' : p > 0 ? 'win' : 'loss';
}

/** What it made in units of what it risked. */
export function rMultiple(t: Trade): number | null {
  const p = pnl(t);
  return p === null || !(t.risk > 0) ? null : p / t.risk;
}

/**
 * What a close by hand comes to before it is saved, as bins/server journal will
 * reckon it: at this size, out at `exit` (at the average entry, for break-even),
 * what price took off on the way kept at the new size; with the entry moved, all
 * of it in at the new entry and out at once.
 */
export function closedPnl(t: Pick<Trade, 'side' | 'entry' | 'qty' | 'fills'>, form: { entry: number; qty: number; exit: number | null; fees: number }): number {
  const by = t.qty > 0 ? form.qty / t.qty : 1;
  const kept = form.entry !== t.entry ? [] : t.fills.filter((f) => f.kind !== 'hand' && f.kind !== 'stop' && f.kind !== 'target').map((f) => ({ ...f, qty: f.qty * by }));
  const b = book({ side: t.side, fills: kept.length > 0 ? kept : [{ kind: 'entry', price: form.entry, qty: form.qty, at: 0 }] });
  return b.realized + ((form.exit ?? b.avgEntry) - b.avgEntry) * way(t) * b.held - form.fees;
}

/** What it makes now, at `price`, while open: what was taken off, and what is held. */
export function openPnl(t: Trade, price: number): number {
  if (t.fills.length === 0) return (price - t.entry) * way(t) * t.qty;
  const b = book(t);
  return b.realized + (price - b.avgEntry) * way(t) * b.held;
}

/** When it counts: closed, else opened, else drawn. */
export const when = (t: Trade): number => t.closedAt ?? t.openedAt ?? t.startAt;

// ---------------------------------------------------------------- many trades

export interface Stats {
  total: number;
  closed: number;
  wins: number;
  losses: number;
  breakEven: number;
  open: number;
  planned: number;
  longs: number;
  shorts: number;
  totalPnl: number;
  totalR: number;
  avgR: number;
  winRate: number;
  grossProfit: number;
  grossLoss: number;
  avgWin: number;
  avgLoss: number;
  expectancy: number;
  /** Null while nothing has lost: there is no ratio to speak of. */
  profitFactor: number | null;
  best: number;
  worst: number;
  maxDrawdown: number;
  streak: number;
  streakKind: 'win' | 'loss' | null;
  /** Hours from opened to closed, on average. */
  avgHoldHours: number | null;
}

export function stats(trades: readonly Trade[]): Stats {
  const closed = trades.filter(isClosed);
  const pnls = closed.map((t) => pnl(t)!);
  const wins = pnls.filter((p) => p > 0);
  const losses = pnls.filter((p) => p < 0);
  const rs = closed.map(rMultiple).filter((r): r is number => r !== null);
  const sum = (xs: number[]) => xs.reduce((a, b) => a + b, 0);
  const grossProfit = sum(wins);
  const grossLoss = Math.abs(sum(losses));
  const totalPnl = sum(pnls);
  // The equity curve in the order trades closed: its deepest fall from a high.
  const byClose = [...closed].sort((a, b) => when(a) - when(b));
  let running = 0;
  let peak = 0;
  let maxDrawdown = 0;
  for (const t of byClose) {
    running += pnl(t)!;
    peak = Math.max(peak, running);
    maxDrawdown = Math.max(maxDrawdown, peak - running);
  }
  // The current run of wins or losses, back from the latest close.
  let streak = 0;
  let streakKind: 'win' | 'loss' | null = null;
  for (let i = byClose.length - 1; i >= 0; i--) {
    const p = pnl(byClose[i]!)!;
    const kind = p > 0 ? 'win' : p < 0 ? 'loss' : null;
    if (kind === null || (streakKind !== null && kind !== streakKind)) break;
    streakKind = kind;
    streak++;
  }
  const holds = closed.filter((t) => t.openedAt !== null && t.closedAt !== null).map((t) => (t.closedAt! - t.openedAt!) / 3_600_000);
  return {
    total: trades.length,
    closed: closed.length,
    wins: wins.length,
    losses: losses.length,
    breakEven: closed.length - wins.length - losses.length,
    open: trades.filter((t) => t.status === 'open').length,
    planned: trades.filter((t) => t.status === 'planned').length,
    longs: trades.filter((t) => t.side === 'long').length,
    shorts: trades.filter((t) => t.side === 'short').length,
    totalPnl,
    totalR: sum(rs),
    avgR: rs.length > 0 ? sum(rs) / rs.length : 0,
    winRate: closed.length > 0 ? (wins.length / closed.length) * 100 : 0,
    grossProfit,
    grossLoss,
    avgWin: wins.length > 0 ? grossProfit / wins.length : 0,
    avgLoss: losses.length > 0 ? grossLoss / losses.length : 0,
    expectancy: closed.length > 0 ? totalPnl / closed.length : 0,
    profitFactor: grossLoss > 0 ? grossProfit / grossLoss : null,
    best: pnls.length > 0 ? Math.max(...pnls) : 0,
    worst: pnls.length > 0 ? Math.min(...pnls) : 0,
    maxDrawdown,
    streak,
    streakKind,
    avgHoldHours: holds.length > 0 ? sum(holds) / holds.length : null,
  };
}

export interface Group {
  key: string;
  trades: number;
  wins: number;
  winRate: number;
  pnl: number;
  totalR: number;
}

/** Closed trades by some key of theirs — the pair, the side, the strategy — the most made first. */
export function groupBy(trades: readonly Trade[], key: (t: Trade) => string): Group[] {
  const out = new Map<string, Group>();
  for (const t of trades.filter(isClosed)) {
    const k = key(t) || '—';
    const g = out.get(k) ?? { key: k, trades: 0, wins: 0, winRate: 0, pnl: 0, totalR: 0 };
    g.trades++;
    g.pnl += pnl(t)!;
    g.totalR += rMultiple(t) ?? 0;
    if (pnl(t)! > 0) g.wins++;
    out.set(k, g);
  }
  return [...out.values()].map((g) => ({ ...g, winRate: (g.wins / g.trades) * 100 })).sort((a, b) => b.pnl - a.pnl);
}

/** `2026-10-19` in this browser's own day. */
export function localDay(ms: number): string {
  const d = new Date(ms);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
}

/** The running total of closed trades, in the order they closed. */
export function equityCurve(trades: readonly Trade[]): { at: number; total: number; trade: Trade }[] {
  let total = 0;
  return trades
    .filter(isClosed)
    .sort((a, b) => when(a) - when(b))
    .map((t) => ({ at: when(t), total: (total += pnl(t)!), trade: t }));
}

/** Round figures for an axis from `lo` to `hi`, covering both, about `count` steps apart. */
export function niceTicks(lo: number, hi: number, count = 4): number[] {
  const rough = (hi - lo || Math.abs(hi) || 1) / count;
  const scale = 10 ** Math.floor(Math.log10(rough));
  const step = [1, 2, 2.5, 5, 10].find((m) => m * scale >= rough)! * scale;
  const out: number[] = [];
  for (let i = Math.floor(lo / step); i <= Math.ceil(hi / step); i++) out.push(Number((i * step).toFixed(10)));
  return out;
}

// ---------------------------------------------------------------- words and numbers

/** `+$1,234.50`, `−$12.00`. */
export function money(v: number | null): string {
  if (v === null || !Number.isFinite(v)) return '—';
  const sign = v > 0 ? '+' : v < 0 ? '−' : '';
  return `${sign}$${Math.abs(v).toLocaleString('en-US', { minimumFractionDigits: 2, maximumFractionDigits: 2 })}`;
}

/** `+1.25R`. */
export function rText(v: number | null): string {
  if (v === null || !Number.isFinite(v)) return '—';
  return `${v > 0 ? '+' : v < 0 ? '−' : ''}${Math.abs(v).toFixed(2)}R`;
}

/** `10-19 14:05` in this browser's own time. */
export function stamp(ms: number | null): string {
  if (ms === null) return '—';
  const d = new Date(ms);
  return `${localDay(ms).slice(5)} ${String(d.getHours()).padStart(2, '0')}:${String(d.getMinutes()).padStart(2, '0')}`;
}
