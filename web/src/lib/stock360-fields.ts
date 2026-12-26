/**
 * Stock 360 (panels/Stock360Panel) follows the chart info box's field choice
 * (lib/info-fields, `doc.infoBox`) wherever it shows the same thing: its Key
 * facts grid takes the box's rows, hidden ones left out and the rest in the
 * order chosen, and the bits of its header that repeat a field go with it.
 * What only Stock 360 shows (the price and RS lines, quarters, results
 * reactions, delivery over three months, sector strength, peers, deals,
 * announcements) stays as it is.
 */
import { defaultInfoPrefs, isShown, type InfoPrefs } from './info-fields';
import { shownFacts } from './stock-info';

/** Which of Stock 360's header pieces show, each by the info box field it repeats. */
export interface Stock360Parts {
  /** The MTF chip by the name. */
  mtf: boolean;
  /** Sector · industry under the name, and the stock's themes (the box shows them on the sector line). */
  sector: boolean;
  /** M.Cap by the price. */
  mcap: boolean;
  /** The circuit band's bar. */
  circuit: boolean;
  /** The 52-week range under the price line: either end on shows it. */
  range52: boolean;
  /** The next results' line. */
  nextResults: boolean;
}

export function stock360Parts(p: InfoPrefs = defaultInfoPrefs()): Stock360Parts {
  const on = (field: string) => isShown(p, field);
  return { mtf: on('mtf'), sector: on('sector'), mcap: on('M.Cap'), circuit: on('Circuit'), range52: on('52w high') || on('52w low'), nextResults: on('Next results') };
}

/** The Key facts grid: the box's rows as the box shows them. */
export const stock360Facts = shownFacts;
