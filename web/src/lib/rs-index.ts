/**
 * The Relative strength vs index indicator (crates/frost-script/sources/rsindex.frost,
 * lib/formula-sources `tradoor.rsindex`): what its legend row offers and shows.
 * Its first two settings are the index and the chart type, as places in their choices.
 */
export const RS_KIND = 'fx-tradoor.rsindex';

/** Its Index setting's choices, in the script's order: what the legend row's first list offers. */
export const RS_INDICES = ['NIFTY 50', 'NIFTY Smallcap 100', 'NIFTY Midcap 150', 'NIFTY 500', 'Sector'] as const;
/** Its Chart type setting's, as the legend row names them. */
export const RS_TYPES = ['Ratio line', 'Ratio candles', '% performance'] as const;

/** The lines each chart type draws: the legend row gives their figures alone. */
const SHOWN: readonly (readonly string[])[] = [['RS'], ['RS candles'], ['Stock %', 'Index %']];

export const isRs = (id: string): boolean => id.split(':')[0] === RS_KIND;

/** The index and chart type of one on a chart, by their places. */
export function rsChoice(id: string): { index: number; type: number } {
  const [, index, type] = id.split(':').map(Number);
  const place = (v: number | undefined, n: number) => (Number.isInteger(v) && v! >= 0 && v! < n ? v! : 0);
  return { index: place(index, RS_INDICES.length), type: place(type, RS_TYPES.length) };
}

/** Lines of Stonky's own scripts with no figure of their own in the legend: levels, and the RSI Ribbon's area (RSI 2 again), as TradingView's legend leaves them. */
const UNSHOWN: Record<string, readonly string[]> = { 'fx-tradoor.rsiribbon': ['RSI 2 area', 'Zero', 'Neutral upper', 'Neutral lower', 'Overbought', 'Oversold'] };

/** Whether a study's line has its figure in the legend: this indicator's, only its chart type's lines. */
export const legendShows = (id: string, label: string): boolean => (isRs(id) ? SHOWN[rsChoice(id).type]!.includes(label) : !UNSHOWN[id.split(':')[0]!]?.includes(label));
