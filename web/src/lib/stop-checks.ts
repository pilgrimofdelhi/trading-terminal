/** Holdings' checklist: which stocks have no stop, closed under theirs, have too much of the account at risk to it, or a stop that is not working. Pure. */
import type { Position } from './holdings';

export type CheckId = 'none' | 'under' | 'risk' | 'look';
/** What keeps a trailing stop from working: its shares were sold, its price is odd, its closes do not come. */
export type Trouble = 'asleep' | 'hold' | 'late';
export const RISK_USUAL = 1;

/** `trouble`: what is wrong with a market's own stop, if anything. `under`: whether a market's last close was at or under its stop; null where only the price here can say. */
export function checksOf(rows: readonly Position[], under: (market: string) => boolean | null, account: number, percent: number, trouble: (market: string) => Trouble | null = () => null): Record<CheckId, string[]> {
  const names = (keep: (r: Position) => boolean) => rows.filter(keep).map((r) => r.market);
  return {
    // One asleep was set: it is told apart.
    none: names((r) => !r.planned && trouble(r.market) !== 'asleep'),
    look: names((r) => trouble(r.market) !== null),
    under: names((r) => r.planned && r.stop !== null && (under(r.market) ?? (r.health !== null && r.health.close <= r.stop))),
    // A stop of his own alone: one of the rule's is no stop he has set, and is counted above.
    risk: names((r) => r.planned && account > 0 && (r.risk / account) * 100 > percent + 1e-9),
  };
}
