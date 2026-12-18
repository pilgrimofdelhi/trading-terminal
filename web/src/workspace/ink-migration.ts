/**
 * Once a workspace (`WorkspaceDoc.migrations`): the built-in Pine ports' studies
 * as saved before their colours were the theme's (lib/inks) and their custom
 * timeframes any of TradingView's. A colour setting left at its old default
 * value takes the theme colour that replaced it, and so follows the theme from
 * then on; one the reader changed stays theirs. A D/W/M choice becomes the same
 * timeframe; Trend Strength loses its Dark/Light setting, now the theme's.
 * Loaded once, by the first page that finds a workspace without it.
 */
import type { Panel, WorkspaceDoc } from './model';
import { renameOwner } from '../lib/study-style';

export const INKS_MIGRATION = 'indicator-inks-1';

/** A theme colour as a script holds it: crates/core studies `theme_ink`. */
const ink = (id: number, alpha = 255): number => 0x1_0000 + id * 256 + alpha;
const [UP, NEUTRAL, FORE, HIGH, LOW] = [1, 18, 24, 25, 26];
const BULL = (k: number) => 9 + k;
const BEAR = (k: number) => 13 + k;
const LINE = (k: number) => 18 + k;
const [D, W, M] = [1_000_001, 2_000_001, 3_000_001];

/** By script: [setting's place, its old default, the theme colour now]. */
const COLOURS: Record<string, readonly (readonly [number, number, number])[]> = {
  emaribbon: [[14, 0xff9800ff, ink(LINE(1))], [15, 0x4caf50ff, ink(LINE(2))], [16, 0x00bcd4ff, ink(LINE(3))], [17, 0x2962ffff, ink(LINE(4))], [18, 0xff, ink(LINE(5))], [19, 0x2166f0ff, ink(BULL(2))], [20, 0xf23645ff, ink(BEAR(2))], [21, 0x787b86ff, ink(NEUTRAL)]],
  dpz: [[3, 0xff, ink(FORE)], [5, 0xff, ink(FORE)], [8, 0xff0303ff, ink(BEAR(2))], [10, 0x2962ffff, ink(BULL(2))]],
  rsiribbon: [[10, 0x0066ffff, ink(BULL(2))], [11, 0xff5252ff, ink(BEAR(2))], [12, 0x1848ccff, ink(BULL(3))], [13, 0xf23645ff, ink(BEAR(3))], [14, 0x5491ffff, ink(BULL(1))], [15, 0xba1c1cff, ink(BEAR(1))], [16, 0x787b86ff, ink(NEUTRAL)], [17, 0x1848ccff, ink(BULL(3))], [18, 0xf23645ff, ink(BEAR(3))], [19, 0xff, ink(FORE)], [21, 0xffb406ff, ink(HIGH)], [22, 0xda1ee7ff, ink(LOW)]],
  trendstrength: [[6, 0xffb406ff, ink(HIGH)], [7, 0xda1ee7ff, ink(LOW)]],
  delivery: [[3, 0x26a69ac8, ink(UP, 199)], [4, 0x787b8696, ink(NEUTRAL, 150)], [5, 0xffa726ff, ink(LINE(1))]],
};

/** By script: the place of its old D/W/M choice, and each choice's timeframe now. */
const TIMEFRAMES: Record<string, readonly [number, readonly number[]]> = {
  emaribbon: [1, [D, W, M]],
  dpz: [0, [0, D, W, M]],
  rsiribbon: [27, [0, D, W, M]],
};

/** A study's id as it reads now: `fx-tradoor.emaribbon:1:0:…`. Any other is left as it is. */
export function migrateStudy(id: string): string {
  const [kind, ...params] = id.split(':');
  const name = kind!.startsWith('fx-tradoor.') ? kind!.slice(11) : '';
  if (!(name in COLOURS) || params.length === 0) return id;
  if (name === 'trendstrength') params.shift();
  const tf = TIMEFRAMES[name];
  if (tf && params[tf[0]] !== undefined) params[tf[0]] = String(tf[1][Number(params[tf[0]])] ?? 0);
  for (const [at, old, now] of COLOURS[name]!) if (params[at] !== undefined && Number(params[at]) === old) params[at] = String(now);
  return [kind, ...params].join(':');
}

const list = (ids: string): string => ids && ids.split(',').map(migrateStudy).join(',');

/** Every chart's studies, in every layout and desktop, as `migrateStudy` reads them; their styles kept with them. */
export function migrateInks(d: WorkspaceDoc): void {
  const done = (d.migrations ??= []);
  if (done.includes(INKS_MIGRATION)) return;
  const seen = new Set<Panel>();
  for (const panels of [d.panels, ...d.desktops.map((k) => k.panels)])
    for (const p of Object.values(panels ?? {})) {
      if (seen.has(p) || p.type !== 'chart') continue;
      seen.add(p);
      for (const id of p.studies.split(',')) {
        const now = migrateStudy(id);
        if (now !== id) p.studyStyles = renameOwner(p.studyStyles, id, now);
      }
      p.studies = list(p.studies);
      p.hidden = list(p.hidden);
      p.removed = list(p.removed);
    }
  done.push(INKS_MIGRATION);
}
