/** Holdings' checklist: which stocks have no stop, closed under theirs, or have too much of the account at risk to it. Pure. */
import type { Position } from './holdings';

export type CheckId = 'none' | 'under' | 'risk';
export const RISK_USUAL = 1;

/** `under`: whether a market's last close was at or under its stop; null where only the price here can say. */
export function checksOf(rows: readonly Position[], under: (market: string) => boolean | null, account: number, percent: number): Record<CheckId, string[]> {
  const names = (keep: (r: Position) => boolean) => rows.filter(keep).map((r) => r.market);
  return {
    none: names((r) => !r.planned),
    under: names((r) => r.planned && r.stop !== null && (under(r.market) ?? (r.health !== null && r.health.close <= r.stop))),
    // A stop of his own alone: one of the rule's is no stop he has set, and is counted above.
    risk: names((r) => r.planned && account > 0 && (r.risk / account) * 100 > percent + 1e-9),
  };
}
