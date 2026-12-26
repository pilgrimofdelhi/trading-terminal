/** Per-browser conveniences in localStorage. Every access is guarded: storage
 *  throws in private windows and when blocked, and a chart that will not open
 *  because it could not remember something would be a poor trade. */

const PREFIX = 'tradoor:';

export function readPref(key: string): string | null {
  try {
    return localStorage.getItem(PREFIX + key);
  } catch {
    return null;
  }
}

export function writePref(key: string, value: string): void {
  try {
    localStorage.setItem(PREFIX + key, value);
  } catch {
    // Full or blocked: the value still applies to this session.
  }
}

/** Forgets a preference. */
export function clearPref(key: string): void {
  try {
    localStorage.removeItem(PREFIX + key);
  } catch {
    // Blocked: nothing kept to forget.
  }
}

export function readJson(key: string): unknown {
  const raw = readPref(key);
  if (raw === null) return null;
  try {
    return JSON.parse(raw);
  } catch {
    return null;
  }
}

/** What was used last, the latest first, without repeats: ids, this browser's. */
export const recentOf = (key: string): string[] => {
  const v = readJson(key);
  return Array.isArray(v) ? v.filter((x) => typeof x === 'string') : [];
};
export const usedNow = (key: string, id: string, most = 8): void => writePref(key, JSON.stringify([id, ...recentOf(key).filter((x) => x !== id)].slice(0, most)));
