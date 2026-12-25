/**
 * The drawing tools as the rail (panels/DrawingRail) and a phone's sheet
 * (components/DrawingSheet) group them, and which of a group its button shows.
 */

export interface ToolGroup {
  name: string;
  kinds: string[];
  /** Headings inside its list, before the tool named. */
  heads?: Record<string, string>;
  fixed?: boolean;
  /** A line over its button on the rail: another sort of tool begins. */
  gap?: true;
}

/** The tools in groups, for the rail's buttons and a phone's sheet (DrawingSheet).
 *  A group of one is a button of its own on the rail; `fixed`, its button shows
 *  its first tool whenever none of its own is armed, not the one last picked. */
export const GROUPS: ToolGroup[] = [
  { name: 'Lines', kinds: ['trendline', 'trendray', 'infoline', 'extended', 'angle', 'horizontal', 'ray', 'vertical', 'cross', 'channel', 'regression', 'flat', 'disjoint'], fixed: true },
  {
    name: 'Fibonacci, Gann and pitchforks',
    kinds: ['fib', 'fibext', 'fibchannel', 'fibtime', 'fibfan', 'fibcircles', 'gannbox', 'gannfan', 'pitchfork', 'schiff', 'mschiff'],
    heads: { fib: 'Fibonacci', gannbox: 'Gann', pitchfork: 'Pitchforks' },
  },
  { name: 'Long and short position', kinds: ['long', 'short'] },
  { name: 'Measure', kinds: ['ruler'] },
  { name: 'Shapes', gap: true, kinds: ['rect', 'rotrect', 'path', 'disk', 'ellipse', 'triangle', 'arc', 'curve', 'dcurve'] },
  { name: 'Arrows', kinds: ['arrow', 'marker', 'markup', 'markdown'] },
  { name: 'Brushes', kinds: ['brush', 'highlighter'] },
  { name: 'Text and notes', kinds: ['text', 'callout', 'comment', 'pricenote', 'pricelabel', 'signpost', 'pin', 'flag'] },
  {
    name: 'Patterns',
    gap: true,
    kinds: ['xabcd', 'cypher', 'headshoulders', 'abcd', 'tripattern', 'threedrives', 'elliott5', 'elliott3', 'elliotttri', 'elliottwxy', 'elliottwxyxz', 'cyclic', 'timecycles', 'sine'],
    heads: { xabcd: 'Chart patterns', elliott5: 'Elliott waves', cyclic: 'Cycles' },
  },
  { name: 'Volume', kinds: ['avwap', 'vprofile', 'avprofile'] },
  { name: 'Forecasting and ranges', kinds: ['forecast', 'barspattern', 'measure', 'pricerange', 'daterange'] },
];

/** A phone's sheet: the rail's groups, its lone buttons (measure) in one section where the first of them stands. */
export const SHEET_GROUPS: { name: string; kinds: string[] }[] = GROUPS.reduce<{ name: string; kinds: string[] }[]>((out, g) => {
  const last = out[out.length - 1];
  if (g.kinds.length > 1) out.push({ name: g.name, kinds: g.kinds });
  else if (last?.name === 'Measure') last.kinds.push(...g.kinds);
  else out.push({ name: 'Measure', kinds: [...g.kinds] });
  return out;
}, []);

/** The tool a group's button shows: the one armed from it; else its first if
 *  `fixed`, the one last picked from it if not (`picked`), or its first. */
export const shownKind = (g: { kinds: string[]; fixed?: boolean }, armed: string, picked: string | undefined): string => {
  if (g.kinds.includes(armed)) return armed;
  return !g.fixed && picked && g.kinds.includes(picked) ? picked : (g.kinds[0] ?? '');
};
