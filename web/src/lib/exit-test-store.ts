/** The exit test's answers (lib/exit-test, lib/exit-trends), asked of the owner's server once for whoever shows them: its view and the export. */
import { createSignal } from 'solid-js';
import { type Exits, readExits, readStudy, type RsiStudy } from './exit-test';
import { readTrends, type Trends } from './exit-trends';
import { authHeaders } from './owner';
import type { Trade } from './tradebook';

export type Asked<T> = { state: 'none' } | { state: 'loading' } | { state: 'ok'; value: T } | { state: 'failed'; why: string };

async function ask<T>(path: string, read: (raw: unknown) => T | null, fetcher: typeof fetch = fetch): Promise<Asked<T>> {
  try {
    const res = await fetcher(`/api/tradebook/${path}`, { headers: authHeaders() });
    const raw = (await res.json().catch(() => null)) as { error?: string } | null;
    const value = res.ok ? read(raw) : null;
    if (value) return { state: 'ok', value };
    return { state: 'failed', why: raw?.error ?? (res.status === 404 || res.ok ? 'this server has no exit test yet: update Stonky on it' : `the server answered ${res.status}`) };
  } catch {
    return { state: 'failed', why: 'the server did not answer' };
  }
}

const [exits, setExits] = createSignal<Asked<Exits>>({ state: 'none' });
const [study, setStudy] = createSignal<Asked<RsiStudy>>({ state: 'none' });
const [trends, setTrends] = createSignal<Asked<Trends>>({ state: 'none' });
export { exits as exitsAsked, study as studyAsked, trends as trendsAsked };
let askedFor: readonly Trade[] | null = null;

/** All, his own once for each tradebook; what failed again when `fresh`. The server keeps its answers until its days change. */
export async function loadExitTest(trades: readonly Trade[], fresh = false): Promise<void> {
  const again = trades !== askedFor;
  askedFor = trades;
  const go = <T>(now: Asked<T>) => now.state === 'none' || (now.state === 'failed' && fresh);
  await Promise.all([
    (async () => {
      if (!again && !go(exits())) return;
      setExits({ state: 'loading' });
      const got = await ask('exits', readExits);
      // The tradebook changed meanwhile: the later asking's answer is the one.
      if (askedFor === trades) setExits(got);
    })(),
    (async () => {
      if (!go(study())) return;
      setStudy({ state: 'loading' });
      setStudy(await ask('exits/rsi', readStudy));
    })(),
    (async () => {
      if (!go(trends())) return;
      setTrends({ state: 'loading' });
      setTrends(await ask('exits/trends', readTrends));
    })(),
  ]);
}
