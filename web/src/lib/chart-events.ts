/** The marks at a chart's foot, by kind, and which the reader wants (Chart settings → Events). Pure. */

/** Each kind as the engine numbers its marks (EVENT_KINDS in crates/render), and the switch it goes by. */
const KINDS: Record<string, [number, string]> = { split: [0, 'evActions'], order: [1, 'evNews'], results: [2, 'evResults'], board: [3, 'evNews'], dividend: [4, 'evActions'], bonus: [5, 'evActions'], deal: [6, 'evDeals'] };

/** One of a kind not known here is drawn as a board meeting's, and goes with the announcements. */
export const eventKind = (kind: string): number => KINDS[kind]?.[0] ?? 3;
/** Whether a kind is shown: `0` turns its group off, and `events` them all. */
export const eventShown = (kind: string, look: Record<string, string | undefined>): boolean => look.events !== '0' && look[KINDS[kind]?.[1] ?? 'evNews'] !== '0';
