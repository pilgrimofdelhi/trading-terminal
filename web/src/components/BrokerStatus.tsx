/**
 * The broker's dot in the top bar (green live, amber connecting or idle, red
 * token expired or feed down) and, on a click, what stands behind it: the
 * token's expiry, the feed, NSE's session, the intraday-history download, and
 * a box to paste the day's new token. Settings → Broker shows the same panel.
 * Hidden while no broker is set up on the server. See lib/broker.ts.
 */
import { createSignal, onCleanup, Show } from 'solid-js';
import { setOverlay, setSettingsSection } from '../app/ui';
import { backfillText, broker, feedText, lightOf, loaded, needsToken, now, nse, renewText, sessionText, setToken, tokenExpired, untilText, watchBroker, wall } from '../lib/broker';
import { useDismiss } from '../lib/dismiss';
import { session } from '../lib/owner';
import { offsetMinutes, timeZone } from '../lib/timezone';

/** The top bar's dot and its popover. */
export function BrokerStatus() {
  onCleanup(watchBroker());
  const [open, setOpen] = createSignal(false);
  useDismiss(open, () => setOpen(false));
  const light = () => lightOf(broker(), now());
  return (
    <Show when={light()}>
      {(l) => (
        <span class="bk-at">
          <button class="item bk-btn" classList={{ on: open() }} data-tip={open() ? undefined : l().tip} aria-label={l().label} aria-expanded={open()} onPointerDown={(e) => e.stopPropagation()} onClick={() => setOpen(!open())}>
            <span class={`bk-dot ${l().tone}`} classList={{ pulse: l().tone === 'bull' }} />
            <span class="bk-label">{l().label}</span>
            <Show when={l().note}>
              <span class="bk-note dim">({l().note})</span>
            </Show>
            <Show when={l().remind}>
              <span class="bk-remind" aria-label="Token needs renewing">
                !
              </span>
            </Show>
          </button>
          <Show when={open()}>
            <div class="bk-pop" onPointerDown={(e) => e.stopPropagation()}>
              <BrokerPanel />
              <div class="bk-foot">
                <button
                  class="bk-link"
                  onClick={() => {
                    setOpen(false);
                    setSettingsSection('broker');
                    setOverlay({ kind: 'settings' });
                  }}
                >
                  Help and more in Settings → Broker
                </button>
              </div>
            </div>
          </Show>
        </span>
      )}
    </Show>
  );
}

/** Token, feed, market and history, and the paste box: in the popover and in Settings. */
export function BrokerPanel() {
  onCleanup(watchBroker());
  return (
    <Show when={broker()?.configured ? broker() : null} fallback={<p class="bk-none dim">{loaded() ? 'Dhan is not set up on this server. Add your Dhan Client ID (TRADOOR_DHAN_CLIENT_ID) to the .env file on your Mac and restart Stonky.' : 'Asking the server…'}</p>}>
      {(b) => {
        const expired = () => tokenExpired(b(), now());
        const soon = () => !expired() && needsToken(b(), now());
        const at = () => b().token?.expiresAt;
        const offset = () => offsetMinutes(timeZone(), at() ?? now());
        const history = () => backfillText(b().backfill);
        const renew = () => renewText(b().renew, now(), offsetMinutes(timeZone(), now()));
        return (
          <div class="bk-panel">
            <Show when={b().owner !== false} fallback={<p class="bk-none dim">Only this server’s owner sees the token and can paste a new one.</p>}>
              <div class="bk-row">
                <span class="bk-key">Token</span>
                <span class="bk-val" classList={{ bear: expired(), warn: soon() }}>
                  {untilText(b().token, now(), offset())}
                  <Show when={b().tokenSource === 'env'}>
                    <span class="dim"> · from the .env file</span>
                  </Show>
                  <Show when={renew()}>{(r) => <span class="bk-renew" classList={{ bear: r().failed, dim: !r().failed }}>{r().text}</span>}</Show>
                </span>
              </div>
            </Show>
            <div class="bk-row">
              <span class="bk-key">Live feed</span>
              <span class="bk-val" classList={{ bull: b().feed?.state === 'live', bear: b().feed?.state === 'down' || b().feed?.state === 'authExpired' }}>
                {feedText(b())}
              </span>
            </div>
            <div class="bk-row">
              <span class="bk-key">NSE</span>
              <span class="bk-val">{sessionText(nse(), now())}</span>
            </div>
            <Show when={history()}>
              {(h) => (
                <div class="bk-row">
                  <span class="bk-key">History</span>
                  <span class="bk-val">
                    {h().text}
                    <Show when={h().part !== null}>
                      <span class="bk-bar" role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round((h().part ?? 0) * 100)}>
                        <span style={{ width: `${(h().part ?? 0) * 100}%` }} />
                      </span>
                    </Show>
                  </span>
                </div>
              )}
            </Show>
            <Show when={expired() || soon()}>
              <p class="bk-nudge" classList={{ bear: expired(), warn: soon() }}>
                {expired() ? 'The token has expired: live NSE prices are stopped until you paste a new one below.' : 'The token runs out soon: paste a new one below to keep live prices flowing.'}
              </p>
            </Show>
            <Show when={b().owner !== false}>
              <TokenPaste />
            </Show>
          </div>
        );
      }}
    </Show>
  );
}

/** The paste box. What is typed lives in the box alone, and is cleared once saved. */
function TokenPaste() {
  let box!: HTMLTextAreaElement;
  const [busy, setBusy] = createSignal(false);
  const [filled, setFilled] = createSignal(false);
  const [said, setSaid] = createSignal<{ ok: boolean; text: string } | null>(null);
  const save = async () => {
    if (busy()) return;
    setBusy(true);
    setSaid(null);
    const r = await setToken(box.value);
    setBusy(false);
    if (r.ok) {
      box.value = '';
      setFilled(false);
      const until = r.expiresAt ? wall(r.expiresAt, offsetMinutes(timeZone(), r.expiresAt)) : null;
      setSaid({ ok: true, text: until ? `Token saved (valid until ${until.day} ${until.hm}). The live feed will confirm it at the next connection.` : 'Token saved. The live feed will confirm it at the next connection.' });
    } else setSaid({ ok: false, text: r.message });
  };
  return (
    <div class="bk-paste">
      <label class="bk-key" for="bk-token">
        Paste new token
      </label>
      <textarea
        id="bk-token"
        ref={box}
        class="bk-box"
        rows={3}
        placeholder="Paste today's Dhan access token here"
        autocomplete="off"
        autocapitalize="off"
        spellcheck={false}
        onInput={(e) => {
          setFilled(e.currentTarget.value.trim().length > 0);
          setSaid(null);
        }}
        onKeyDown={(e) => {
          if (e.key === 'Enter' && (e.metaKey || e.ctrlKey)) {
            e.preventDefault();
            void save();
          }
        }}
      />
      <div class="bk-actions">
        <button class="btn" disabled={busy() || !filled()} onClick={() => void save()}>
          {busy() ? 'Saving…' : 'Save token'}
        </button>
        <Show when={!session()}>
          <span class="dim">Sign in first (Settings → Account).</span>
        </Show>
      </div>
      <Show when={said()}>{(s) => <p class={`bk-said ${s().ok ? 'bull' : 'bear'}`}>{s().text}</p>}</Show>
    </div>
  );
}
