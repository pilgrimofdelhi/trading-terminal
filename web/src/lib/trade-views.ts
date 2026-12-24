/**
 * Two more looks at the tradebook's trades (lib/trade-analytics has the first and says what a trade is): how those
 * started since a date stand, the shares still held at their latest close beside what was booked and never mixed with
 * it, and what stocks did after they were sold. Pure; the closes and NIFTY 50's are the server's (lib/trade-context).
 */
import { ENOUGH, inPeriod, likelyMeanBy, mean, sum, type Kind, type OpenRound, type Period, type Round, type Rounds, type Sold } from './trade-analytics';
import { daysBetween, type Fall, FRESH, niftyOf, type Context } from './trade-context';

// ---------------------------------------------------------------- shares still held

/** Why a position is worth nothing that can be said: no prices here, none since it was bought, none lately, or the price does not tell. */
export type NoWorth = 'none' | 'before' | 'old' | 'doubt';

export interface Holding extends OpenRound {
  /** Calendar days since the first buy. */
  days: number;
  /** At the stock's latest close, before charges; all null where `why` says. */
  worth: number | null;
  gain: number | null;
  pct: number | null;
  why: NoWorth | null;
}

/** The latest day any stock here has a close of. */
export const latestDay = (context: Context | null): string | null => Object.values(context?.stocks ?? {}).reduce<string | null>((a, s) => (s.last && (!a || s.last[0] > a) ? s.last[0] : a), null);

/** The positions still open, valued; cash parked in funds left out. */
export function holdingsOf(rounds: Rounds, context: Context | null, today: string): Holding[] {
  const latest = latestDay(context);
  return rounds.open
    .filter((o) => !o.parked)
    .map((o) => {
      const last = context?.stocks[o.key]?.last;
      const why: NoWorth | null = o.doubt ? 'doubt' : !last ? 'none' : last[0] < o.entry ? 'before' : daysBetween(last[0], latest!) > FRESH ? 'old' : null;
      const worth = why ? null : o.qty * last![1];
      return { ...o, nifty: why ? null : o.nifty, days: daysBetween(o.entry, today), worth, gain: worth === null ? null : worth - o.cost, pct: worth === null || !(o.cost > 0) ? null : ((worth - o.cost) / o.cost) * 100, why };
    });
}

/** Open and this far under what was paid, or further, in percent. */
export const WELL_UNDER = -10;

/** The holdings well under their cost: the oldest first, of one day the largest loss. */
export const wellUnder = (list: readonly Holding[]): Holding[] => list.filter((h) => h.pct !== null && h.pct <= WELL_UNDER).sort((a, b) => (a.entry < b.entry ? -1 : a.entry > b.entry ? 1 : a.gain! - b.gain!));

// ---------------------------------------------------------------- against the market

export interface Against {
  /** Those with NIFTY's result for their days; `without` have none. */
  trades: number;
  without: number;
  avg: number | null;
  nifty: number | null;
  /** How many did better than NIFTY. */
  beat: number;
}

export function againstOf(list: readonly { pct: number | null; nifty: number | null }[]): Against {
  const known = list.filter((x): x is { pct: number; nifty: number } => x.pct !== null && x.nifty !== null);
  return { trades: known.length, without: list.length - known.length, avg: mean(known.map((x) => x.pct)), nifty: mean(known.map((x) => x.nifty)), beat: known.filter((x) => x.pct > x.nifty).length };
}

// ---------------------------------------------------------------- since a date

/** Fewer closed trades than this, and a stretch of trading is not judged. */
export const JUDGED = 30;

export interface Since {
  /** Closed trades and parts sold of those first bought on or after the date. */
  closed: Round[];
  /** Positions still open of the same; none for intraday trades alone. */
  open: Holding[];
  booked: number;
  /** Of those with a price; `unpriced` have none. */
  openGain: number;
  openCost: number;
  unpriced: number;
  /** Begun before the date and added to on or after it: they belong to their first buy, and are not here. */
  earlier: number;
}

export function sinceOf(rounds: Rounds, holdings: readonly Holding[], since: string, kind: Kind): Since {
  const ofKind = rounds.closed.filter((r) => kind === 'both' || r.kind === kind);
  const held = kind === 'intraday' ? [] : holdings;
  const closed = ofKind.filter((r) => r.entry >= since);
  const open = held.filter((h) => h.entry >= since);
  const priced = open.filter((h) => h.gain !== null);
  const before = [...ofKind, ...held].filter((x) => x.entry < since && x.added >= since);
  return { closed, open, booked: sum(closed.map((r) => r.net)), openGain: sum(priced.map((h) => h.gain!)), openCost: sum(priced.map((h) => h.cost)), unpriced: open.length - priced.length, earlier: new Set(before.map((x) => `${x.key}|${x.entry}`)).size };
}

/** A date as kept or typed, where it is one. */
export const dateOr = (s: string | null, or: string): string => (s && /^\d{4}-\d{2}-\d{2}$/.test(s) && !Number.isNaN(Date.parse(s)) ? s : or);

// ---------------------------------------------------------------- after a sale

/** Trading days after the sale, or its stock's latest close. */
export type Horizon = 'd21' | 'd63' | 'd126' | 'd252' | 'now';
export const HORIZONS: readonly Horizon[] = ['d21', 'd63', 'd126', 'd252', 'now'];
/** Those as calendar days: how long a stretch of the market each sale of a span saw. */
const STRETCH: Record<Exclude<Horizon, 'now'>, number> = { d21: 365.25 / 12, d63: 365.25 / 4, d126: 365.25 / 2, d252: 365.25 };
/** What stands in the way of a figure: the day has not come, no price then, or a fall after the sale nothing explains. */
export type NoAfter = 'yet' | 'none' | 'jump';

export interface Then {
  /** From the sale's price, in percent. */
  pct: number;
  /** NIFTY 50's over the same days, where it has both. */
  nifty: number | null;
  /** The highest close up to then, from the sale's price: hindsight. */
  high: number | null;
  /** Calendar days since the sale. */
  days: number;
}

export interface Aftermath extends Sold {
  then: Record<Horizon, Then | NoAfter>;
  /** Its falls to the latest close; null wherever that has no figure. */
  fall: Fall | null;
}

/** Each sale of the period with what the stock did next. */
export function aftermathOf(sales: readonly Sold[], context: Context | null, period: Period, today: string): Aftermath[] {
  const nifty = niftyOf(context);
  return sales
    .filter((s) => inPeriod(s.date, period, today))
    .map((s) => {
      const jumps = (context?.stocks[s.key]?.events ?? []).filter(([day, , kind]) => kind === 'jump' && day > s.date).map(([day]) => day);
      const at = (h: Horizon): Then | NoAfter => {
        const later = s.after?.[h];
        if (!later) return s.after ? 'yet' : 'none';
        const [day, close, high] = later;
        if (close === null || !(s.price > 0)) return 'none';
        if (jumps.some((j) => j <= day)) return 'jump';
        const from = (v: number) => (v / s.price - 1) * 100;
        const [was, is] = [nifty(s.date), nifty(day)];
        return { pct: from(close), nifty: was && is ? (is / was - 1) * 100 : null, high: high === null ? null : from(high), days: daysBetween(s.date, day) };
      };
      const then = Object.fromEntries(HORIZONS.map((h) => [h, at(h)])) as Aftermath['then'];
      return { ...s, then, fall: (typeof then.now === 'object' && s.after?.fall) || null };
    });
}

/** Sales needed before their figures are read as more than a few cases, and the different days they must have been made on. */
export const SALES = 2 * ENOUGH;
export const SALE_DAYS = ENOUGH;
/** Separate stretches of the market, each as long as the span, sales must be spread over before a gap to NIFTY is set against chance. */
export const STRETCHES = 8;

export interface AfterFigures {
  /** Sales whose day has come and that have a price. */
  sales: number;
  /** The different days they were made on. */
  days: number;
  avg: number | null;
  median: number | null;
  /** Of those NIFTY has both days for, NIFTY's average. */
  nifty: number | null;
  rose: number;
  fell: number;
  /**
   * The average gap to NIFTY, in points, and where it could lie: whole stretches of sales as long as the span are drawn
   * together, as sales nearer than that lived through much the same market. Null with too few, and to the latest close,
   * where every sale's stretch is another.
   */
  gap: number | null;
  likely: [number, number] | null;
  stretches: number;
  /** The highest close's average, in hindsight. */
  high: number | null;
  /** The middle one of the calendar days since the sale. */
  age: number | null;
  yet: number;
  none: number;
  jump: number;
  /** What the shares sold were worth later, less what they were sold for. */
  rupees: number;
  /** Too few sales, or days they were made on, to say anything of. */
  few: boolean;
  /** Enough of those, but in too few stretches to tell the gap to NIFTY from chance. */
  thin: boolean;
}

/** Where the stocks sold stand today, against the price they were sold at. */
export const STANDS = ['far', 'up', 'down'] as const;
export type Stand = (typeof STANDS)[number];
/** Up this far or more, in percent, is far. */
export const FAR = 50;

export interface FallFigures {
  sales: number;
  /** The middle one of their worst falls, and the deepest, in percent; null with none. */
  middle: number | null;
  deepest: number | null;
  few: boolean;
}

/** The worst falls on the way to today, by where each stock stands now. */
export function fallsOf(list: readonly Aftermath[]): Record<Stand, FallFigures> {
  const by: Record<Stand, Aftermath[]> = { far: [], up: [], down: [] };
  for (const s of list) {
    if (!s.fall || typeof s.then.now !== 'object') continue;
    by[s.then.now.pct >= FAR ? 'far' : s.then.now.pct >= 0 ? 'up' : 'down'].push(s);
  }
  const of = (l: Aftermath[]): FallFigures => {
    const falls = l.map((s) => s.fall!.worst);
    return { sales: l.length, middle: median(falls), deepest: falls.length ? Math.max(...falls) : null, few: tooFew(l.map((s) => s.date)) };
  };
  return { far: of(by.far), up: of(by.up), down: of(by.down) };
}

/** Whether sales made on these days are too few, or on too few different days. */
const tooFew = (days: readonly string[]) => days.length < SALES || new Set(days).size < SALE_DAYS;

export function median(xs: readonly number[]): number | null {
  const s = [...xs].sort((a, b) => a - b);
  return s.length ? (s[(s.length - 1) >> 1]! + s[s.length >> 1]!) / 2 : null;
}

export function afterFigures(list: readonly Aftermath[], h: Horizon): AfterFigures {
  const known = list.flatMap((s) => {
    const t = s.then[h];
    return typeof t === 'object' ? [{ s, ...t }] : [];
  });
  const paired = known.filter((k) => k.nifty !== null);
  const gaps = paired.map((k) => k.pct - k.nifty!);
  const first = paired.reduce((a, k) => (!a || k.s.date < a ? k.s.date : a), '');
  const stretches = new Map<number, number[]>();
  if (h !== 'now')
    paired.forEach((k, i) => {
      const at = Math.floor(daysBetween(first, k.s.date) / STRETCH[h]);
      stretches.set(at, [...(stretches.get(at) ?? []), gaps[i]!]);
    });
  const days = (of: typeof known) => new Set(of.map((k) => k.s.date)).size;
  const few = tooFew(known.map((k) => k.s.date));
  const thin = h !== 'now' && !few && (tooFew(paired.map((k) => k.s.date)) || stretches.size < STRETCHES);
  const count = (why: NoAfter) => list.filter((s) => s.then[h] === why).length;
  return {
    sales: known.length,
    days: days(known),
    avg: mean(known.map((k) => k.pct)),
    median: median(known.map((k) => k.pct)),
    nifty: mean(paired.map((k) => k.nifty!)),
    rose: known.filter((k) => k.pct > 0).length,
    fell: known.filter((k) => k.pct < 0).length,
    gap: mean(gaps),
    likely: h === 'now' || few || thin ? null : likelyMeanBy([...stretches.values()]),
    stretches: stretches.size,
    high: mean(known.flatMap((k) => (k.high === null ? [] : [k.high]))),
    age: median(known.map((k) => k.days)),
    yet: count('yet'),
    none: count('none'),
    jump: count('jump'),
    rupees: sum(known.map((k) => (k.s.got * k.pct) / 100)),
    few,
    thin,
  };
}
