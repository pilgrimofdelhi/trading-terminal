/**
 * Setup quality (bins/server quality.rs, crates/quality; the server owner's
 * alone): for each of today's screener hits, how often setups like it worked
 * in the past, as one calibrated percentage, with its reasons in plain words.
 * "Worked" means it reached +2× a normal day's move (ATR) before falling 1×,
 * within 10 sessions of buying at the next open.
 *
 * Read by the Screener's Quality column, Stock 360's "Setup quality" line,
 * the Screener's CSV export and Edge Lab's Quality filter view; all of them
 * load on first use, and so does this. Plain words first: the maths stays
 * behind "How this works".
 */
import { authHeaders } from './owner';

export interface QualityRow {
  /** Calibrated, percent: the past hit rate of setups like this one. */
  q: number;
  /** The reasons as one line, and each reason for and against, strongest first. */
  line: string;
  reasons: string[];
  against: string[];
  rank: number;
}

export type Verdict = 'lift' | 'no-lift' | 'too-few' | 'training';

export interface QualityHead {
  /** The close scored (UTC midnight ms of the IST date). */
  day: number | null;
  /** Whether the out-of-sample check found that Quality helps: shown only then. */
  lift: boolean;
  verdict: Verdict;
  headline: string;
  /** Percent of all past setups that worked. */
  baseRate: number | null;
  trainedAt: number | null;
}

export interface ScreenQuality extends QualityHead {
  rows: Record<string, QualityRow>;
}

export interface MarketQuality extends QualityHead {
  best: QualityRow;
  screens: (QualityRow & { screen: string; name?: string })[];
}

export interface Cell {
  n: number;
  hit: number;
  ret: number;
  r: number | null;
}

export interface QualityReport {
  verdict: Verdict;
  headline: string;
  note: string;
  from: number | null;
  to: number | null;
  events: number;
  scored: number;
  baseRate: number;
  auc: number | null;
  folds: { from: number; to: number; train: number; test: number; purged: number; auc: number | null; topHit: number; allHit: number }[];
  reliability: { n: number; predicted: number; actual: number }[];
  lift: (Cell & { label: string })[];
  thresholds: number[];
  /** `sure`, per threshold: +1 clearly better than the rest of the screen's setups, −1 clearly worse, 0 could be chance (allowing for every cell compared). */
  filter: { screen: string; name: string; all: Cell; by: Cell[]; sure?: number[] }[];
  /** The z a cell's gap had to pass (Bonferroni over the table). */
  filterZ?: number | null;
  importance: [string, number][];
  trainedAt: number;
}

const FRESH_MS = 10 * 60_000;
const held = new Map<string, { at: number; answer: Promise<unknown> }>();

const num = (v: unknown): v is number => typeof v === 'number' && Number.isFinite(v);

function cached<T>(key: string, url: string, check: (v: unknown) => T | null, fetcher: typeof fetch): Promise<T | null> {
  const got = held.get(key);
  if (got && Date.now() - got.at < FRESH_MS) return got.answer as Promise<T | null>;
  const answer = fetcher(url, { headers: authHeaders() })
    .then(async (res) => (res.ok ? check(await res.json()) : null))
    .catch(() => null);
  held.set(key, { at: Date.now(), answer });
  return answer;
}

const isHead = (v: unknown): v is QualityHead => !!v && typeof v === 'object' && typeof (v as QualityHead).lift === 'boolean' && typeof (v as QualityHead).headline === 'string';

/** A screen's rows by market; `null` for none (signed out, not the owner, the server without it). */
export function qualityOfScreen(screen: string, fetcher: typeof fetch = fetch): Promise<ScreenQuality | null> {
  return cached(`s:${screen}`, `/api/quality?screen=${encodeURIComponent(screen)}`, (v) => (isHead(v) && v && typeof (v as ScreenQuality).rows === 'object' ? (v as ScreenQuality) : null), fetcher);
}

/** One stock's quality on each screen it is on today; `null` when it is on none. */
export function qualityOfMarket(market: string, fetcher: typeof fetch = fetch): Promise<MarketQuality | null> {
  return cached(`m:${market}`, `/api/quality?market=${encodeURIComponent(market)}`, (v) => (isHead(v) && num((v as MarketQuality).best?.q) ? (v as MarketQuality) : null), fetcher);
}

/** The out-of-sample check. */
export function qualityReport(fetcher: typeof fetch = fetch): Promise<QualityReport | null> {
  return cached('report', '/api/quality/report', (v) => (v && typeof v === 'object' && Array.isArray((v as QualityReport).lift) ? (v as QualityReport) : null), fetcher);
}

/** Forgets what was read (tests; a refresh). */
export function forgetQuality(): void {
  held.clear();
}

/** Above the average setup by 5 points or more: good; under it by 5: weak; else about average. */
export function toneOf(q: number, base: number | null): 'good' | 'mid' | 'weak' {
  const b = base ?? 30;
  return q >= b + 5 ? 'good' : q <= b - 5 ? 'weak' : 'mid';
}

export const pct = (v: number): string => `${Math.round(v)}%`;

/** The tooltip on a Quality figure. */
export function tipOf(q: number, base: number | null): string {
  const avg = base == null ? '' : ` The average setup did so ${pct(base)} of the time.`;
  return `In the past, setups like this reached +2× a normal move before −1× about ${pct(q)} of the time.${avg}`;
}

/** The bar's width: the figure on a 0–80% scale (no setup type comes near 100%). */
/**
 * A "Quality ≥ X" cell's verdict from the server's test (+1 clearly better than the screen's other setups, −1 clearly
 * worse, 0 could be luck, allowing for every cell compared). Never worked out here from the raw figures: a cell merely
 * above the screen's average is not coloured. An older report without the test: 0 (plain).
 */
export const sureOf = (f: { sure?: number[] }, i: number): number => {
  const v = f.sure?.[i];
  return v === 1 || v === -1 ? v : 0;
};

export const barWidth = (q: number): number => Math.max(2, Math.min(100, (q / 80) * 100));

/** Shown: a proven edge, or (the owner's choice) one the check did not prove, with a warning. */
export const qualityShown = (head: QualityHead | null): boolean => !!head && (head.lift || head.verdict === 'no-lift');

/** Shown though the check found no edge: every figure carries this warning. */
export const unproven = (head: QualityHead | null): boolean => !!head && !head.lift && head.verdict === 'no-lift';

export const UNPROVEN = 'Not proven: in past years these scores did not pick better setups than chance. A rough guide only.';

/** Why the column is not there (or, shown unproven, the warning), or null when it is shown proven. */
export function hiddenNote(head: QualityHead | null): string | null {
  if (!head || head.lift) return null;
  if (head.verdict === 'no-lift') return UNPROVEN;
  if (head.verdict === 'training') return 'Setup quality is being worked out (it reads every list since 2020): it shows here once checked.';
  if (head.verdict === 'too-few') return 'Setup quality is hidden: not enough history yet to judge setups.';
  return 'Setup quality is hidden: in past years it did not pick better setups than chance, so it would mislead.';
}

/** The CSV's Quality column: each market's figure, for the markets with one. */
export function csvQuality(head: ScreenQuality | null): Record<string, number> | undefined {
  if (!head || !qualityShown(head)) return undefined;
  const out: Record<string, number> = {};
  for (const [m, r] of Object.entries(head.rows)) if (num(r.q)) out[m] = r.q;
  return out;
}

/** "Strong RS (92), 3 pocket pivots in 20 days" — what held it back, as one line. */
export const againstLine = (r: QualityRow): string => r.against.join(', ');

/** Stock 360's Setup quality in one tooltip: what the figure means, the reasons, what holds it back, and its screens. */
export function wholeTip(g: MarketQuality): string {
  const more = g.screens.length - 4;
  return [
    unproven(g) ? UNPROVEN : '',
    tipOf(g.best.q, g.baseRate),
    `Why: ${g.best.line || 'no single reason stands out'}.`,
    g.best.against.length ? `Held back by: ${againstLine(g.best)}.` : '',
    g.screens.length > 1 ? `On ${g.screens.length} screens: ${g.screens.slice(0, 4).map((s) => `${s.name ?? s.screen} ${pct(s.q)}`).join(', ')}${more > 0 ? ` and ${more} more` : ''}.` : '',
    'More under “How this works” in the Screener.',
  ].filter(Boolean).join('\n');
}

/** The plain account under "How this works". */
export const HOW =
  'Every day since 2020 the server looked at every stock on your buying screens and noted what happened next if you had bought it at the next morning’s open: did it rise by twice its normal daily move (ATR) before it fell by one, within two weeks? Then it learned which things about a setup went with success — relative strength, pocket pivots (big-volume up days), a tight base, distance from the high, growth, the industry, the market’s mood, how wild the stock is — and gives today’s setups the hit rate that similar past setups had. It is checked honestly: each year is judged by a model that never saw it, and when that check finds no real edge, Quality is hidden.';

/** The technical account, for those who want it. */
export const TECH =
  'Labels: triple barrier from the next open (+2 ATR / −1 ATR / 10 sessions; a day that spans both counts as a loss). Model: gradient-boosted trees (150 trees, depth 3), samples weighted by label uniqueness, validated by purged and embargoed walk-forward folds, calibrated by isotonic regression on out-of-fold predictions. Reasons come from per-feature contributions along each tree’s path.';
