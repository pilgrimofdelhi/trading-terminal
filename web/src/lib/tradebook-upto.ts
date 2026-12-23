/** Whether the tradebook kept may be missing trades made since its last day: pure, for components/TradebookUpTo. */
import { istDay, tradingDay } from './screen-export';

/** Minutes into India's day at which the market shuts: 15:30. */
const SHUT = 930;

/** Whether a trading day has closed since `last` (`YYYY-MM-DD`), at `now` (epoch ms). */
export function closedSince(last: string, now: number): boolean {
  const today = istDay(now);
  const minutes = ((now + 330 * 60_000) / 60_000) % 1440;
  for (let d = Date.parse(`${last}T00:00:00Z`) / 86_400_000 + 1; d <= today; d += 1) if (tradingDay(d) && (d < today || minutes >= SHUT)) return true;
  return false;
}
