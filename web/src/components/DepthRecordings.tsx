/**
 * Settings → Broker (Dhan): the NSE order book recordings (bins/server
 * depth.rs). The trade plan's stocks' 20-level depth, and the 200 levels of a
 * chart's heatmap while it is open, are kept on the server for replay; here
 * the owner sees the disk they take, how many days are kept, and can delete
 * them all now.
 */
import { ask } from '../lib/ask';
import { createSignal, For, Show } from 'solid-js';
import { json } from '../lib/api';
import { tl, tlf } from '../lib/i18n';

interface Recordings {
  usage: { bytes: number; files: number; markets: number; oldest: string | null; newest: string | null };
  retentionDays: number;
}

const DAYS = [7, 14, 30, 60, 90] as const;

/** `12.4 MB`. */
export const sizeText = (bytes: number): string => (bytes >= 1e9 ? `${(bytes / 1e9).toFixed(2)} GB` : bytes >= 1e6 ? `${(bytes / 1e6).toFixed(1)} MB` : `${Math.round(bytes / 1e3)} KB`);
/** `20261214` → `14 Dec 2026`. */
export const dayText = (d: string | null): string => {
  const m = /^(\d{4})(\d{2})(\d{2})$/.exec(d ?? '');
  return m ? new Date(Date.UTC(+m[1]!, +m[2]! - 1, +m[3]!)).toLocaleDateString('en-IN', { day: 'numeric', month: 'short', year: 'numeric', timeZone: 'UTC' }) : '';
};

export function DepthRecordings() {
  const [rec, setRec] = createSignal<Recordings | null>(null);
  const [note, setNote] = createSignal<string | null>(null);
  const load = () =>
    json<Recordings>('/api/depth/recordings')
      .then((r) => (setRec(r), setNote(null)))
      .catch((e: Error) => setNote(e.message));
  void load();
  const keep = (days: number) =>
    json<{ freed: number }>('/api/depth/recordings', { method: 'PUT', body: { retentionDays: days } })
      .then((r) => (setNote(r.freed > 0 ? tlf('{0} older than that deleted.', sizeText(r.freed)) : null), load()))
      .catch((e: Error) => setNote(e.message));
  const remove = async () => {
    if (!(await ask(tl('Delete every NSE order book recording on the server? Replays of past days will be gone; today’s recording carries on from now.'), tl('Delete'), true))) return;
    void json<{ freed: number }>('/api/depth/recordings', { method: 'DELETE' })
      .then((r) => (setNote(tlf('{0} deleted.', sizeText(r.freed))), load()))
      .catch((e: Error) => setNote(e.message));
  };
  return (
    <>
      <h3>{tl('Order book recordings')}</h3>
      <p class="note">{tl('In market hours the server records the depth of the Trade Plan’s stocks (20 levels a side) and of any stock whose heatmap is open (200 levels), so the heatmap can be scrolled back on them. Kept on your server only; recordings older than the days below are deleted each day.')}</p>
      <div class="set-row">
        <span class="label">{tl('Disk used')}</span>
        <div class="grow">
          <Show when={rec()} fallback={<span class="dim">{note() ?? '…'}</span>}>
            {(r) => (
              <span class="num">
                {sizeText(r().usage.bytes)}
                <span class="dim">
                  {' · '}
                  {tlf('{0} stocks, {1} days', r().usage.markets, r().usage.files)}
                  <Show when={r().usage.oldest}> · {dayText(r().usage.oldest)} – {dayText(r().usage.newest)}</Show>
                </span>
              </span>
            )}
          </Show>
        </div>
      </div>
      <Show when={rec()}>
        {(r) => (
          <>
            <div class="set-row">
              <span class="label">{tl('Keep')}</span>
              <div class="grow">
                <select class="box wide" onChange={(e) => void keep(Number(e.currentTarget.value))}>
                  <For each={[...new Set([...DAYS, r().retentionDays])].sort((a, b) => a - b)}>
                    {(d) => (
                      <option value={d} selected={r().retentionDays === d}>
                        {tlf('The last {0} days', d)}
                      </option>
                    )}
                  </For>
                </select>
              </div>
            </div>
            <div class="set-row">
              <span class="label" />
              <div class="grow set-actions">
                <button class="btn danger" disabled={r().usage.files === 0} onClick={remove}>
                  {tl('Delete recordings now')}
                </button>
                <Show when={note()}>{(n) => <span class="dim">{n()}</span>}</Show>
              </div>
            </div>
          </>
        )}
      </Show>
    </>
  );
}
