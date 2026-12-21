/**
 * Once a workspace (`WorkspaceDoc.migrations`): Pocket Pivot Volume's studies as saved before its marks
 * were settings of their own, in its Style tab (crates/frost-script/sources/ppv.frost, lib/study-marks).
 * "Highest-volume marks: Off" is now each of HVE, IPO, HVY and HVQ turned off ("Latest only" left), and
 * "Mark lowest of quarter (Q) and year (Y)" off the year's mark off as well as the quarter's (whose
 * setting stands in the tick's place, and reads a 0 there as off by itself). Nothing else of a study
 * changes; one saved since reads no 2 and no 0 there, so it is left as it is.
 * Loaded once, by the first page that finds a workspace without it.
 */
import type { Panel, WorkspaceDoc } from './model';
import { renameOwner } from '../lib/study-style';
import type { StudyDefinition } from '../engine/protocol';

export const PPV_MIGRATION = 'ppv-marks-1';
const KIND = 'fx-tradoor.ppv';
/** The settings' places: the quarter's mark (once the Q and Y tick), the highest-volume choice, then the marks added last. */
const [LOW_Q, HV_MODE] = [5, 6];
const HV_MARKS = ['hveInk', 'ipoInk', 'hvyInk', 'hvqInk'];
const LOW_Y = 'lowYInk';

/** A study's id as it reads now, from the script's settings (`names` in order, `defaults` theirs). */
export function migratePpvStudy(id: string, names: readonly string[], defaults: readonly number[]): string {
  const [kind, ...params] = id.split(':');
  if (kind !== KIND) return id;
  const off = params[HV_MODE] === '2';
  const qyOff = params[LOW_Q] === '0';
  if (!off && !qyOff) return id;
  const at = (name: string) => names.indexOf(name);
  const set = (name: string) => {
    const i = at(name);
    if (i < 0) return;
    // Every setting before it written out: its default where the id stopped short.
    for (let k = params.length; k < i; k++) params[k] = String(defaults[k]);
    params[i] = String(-defaults[i]! - 1);
  };
  if (off) {
    params[HV_MODE] = '0';
    for (const name of HV_MARKS) set(name);
  }
  if (qyOff) {
    params[LOW_Q] = String(-defaults[LOW_Q]! - 1);
    set(LOW_Y);
  }
  return [kind, ...params].join(':');
}

const list = (ids: string, move: (id: string) => string): string => ids && ids.split(',').map(move).join(',');

/** Every chart's studies, in every layout and desktop, as `migratePpvStudy` reads them; their styles kept with them. */
export function migratePpv(d: WorkspaceDoc, names: readonly string[], defaults: readonly number[]): void {
  const done = (d.migrations ??= []);
  if (done.includes(PPV_MIGRATION)) return;
  const move = (id: string) => migratePpvStudy(id, names, defaults);
  const seen = new Set<Panel>();
  for (const panels of [d.panels, ...d.desktops.map((k) => k.panels)])
    for (const p of Object.values(panels ?? {})) {
      if (seen.has(p) || p.type !== 'chart') continue;
      seen.add(p);
      for (const id of p.studies.split(',')) {
        const now = move(id);
        if (now !== id) p.studyStyles = renameOwner(p.studyStyles, id, now);
      }
      p.studies = list(p.studies, move);
      p.hidden = list(p.hidden, move);
      p.removed = list(p.removed, move);
    }
  done.push(PPV_MIGRATION);
}

/** Whether any chart of the workspace has the study at all: none, nothing to read the script for. */
export function hasPpv(d: WorkspaceDoc): boolean {
  return [d.panels, ...d.desktops.map((k) => k.panels)].some((panels) => Object.values(panels ?? {}).some((p) => p.type === 'chart' && [p.studies, p.hidden, p.removed].some((ids) => ids?.split(',').some((id) => id.split(':')[0] === KIND))));
}

/** Run once: done at once where no chart has the study, else once the script's settings are `read` (lib/formulas, in the formula worker). */
export async function migrateWhenRead(d: WorkspaceDoc, update: (change: (d: WorkspaceDoc) => void) => void, read: (kind: string) => Promise<StudyDefinition | null>): Promise<void> {
  if (!hasPpv(d)) return update((w) => void (w.migrations ??= []).push(PPV_MIGRATION));
  const def = await read(KIND);
  if (!def || !def.params.some((p) => p.name === LOW_Y)) return;
  const [names, defaults] = [def.params.map((p) => p.name), def.params.map((p) => p.default)];
  update((w) => migratePpv(w, names, defaults));
}
