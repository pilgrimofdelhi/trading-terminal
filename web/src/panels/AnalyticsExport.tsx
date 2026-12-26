/**
 * Holdings → Analytics → Export: what the file holds, whether rupees and share
 * counts go in it, and Download. The file (lib/analytics-export) is made here
 * and saved by the browser; nothing is sent anywhere.
 */
import { createEffect, createSignal, Show } from 'solid-js';
import { Portal } from 'solid-js/web';
import { Dialog } from '../components/Dialog';
import { exportName, exportText } from '../lib/analytics-export';
import { type Asked, exitsAsked, loadExitTest, studyAsked, trendsAsked } from '../lib/exit-test-store';
import { tl, tlf } from '../lib/i18n';
import { contextAsked, loadContext, tradebook, tradebookContext } from '../lib/tradebook-store';

function save(name: string, text: string): void {
  const url = URL.createObjectURL(new Blob([text], { type: 'text/markdown;charset=utf-8' }));
  const a = document.createElement('a');
  a.href = url;
  a.download = name;
  a.click();
  setTimeout(() => URL.revokeObjectURL(url), 30_000);
}

export function AnalyticsExport(props: { since: string; today: string; onClose(): void }) {
  const [amounts, setAmounts] = createSignal(true);
  const [wrong, setWrong] = createSignal(false);
  const state = () => contextAsked().state;
  let go!: HTMLButtonElement;
  // The exit test is in the file whether or not its view was opened: asked for here if not.
  createEffect(() => void (state() !== 'browser' && tradebook().length && loadExitTest(tradebook())));
  const value = <T,>(a: Asked<T>) => (a.state === 'ok' ? a.value : null);
  const tests = () => [exitsAsked(), studyAsked(), trendsAsked()];
  const waiting = () => state() === 'loading' || (state() !== 'browser' && tests().some((t) => t.state === 'loading'));
  const failed = () => tests().find((t): t is { state: 'failed'; why: string } => t.state === 'failed');
  const download = () => {
    const s = state();
    try {
      save(
        exportName(props.today),
        exportText({
          trades: tradebook(),
          context: tradebookContext(),
          without: s === 'browser' || s === 'failed' ? s : null,
          since: props.since,
          today: props.today,
          made: new Date(Date.now() + 19_800_000).toISOString().slice(0, 16).replace('T', ' '),
          version: import.meta.env.VERSION ?? '',
          amounts: amounts(),
          exits: value(exitsAsked()),
          weekly: value(studyAsked()),
          trends: value(trendsAsked()),
          noExits: state() === 'browser' ? 'this tradebook is kept in a browser, and it is worked out on a server' : (failed()?.why ?? null),
        }),
      );
      props.onClose();
    } catch {
      setWrong(true);
    }
  };
  return (
    <Portal>
      <Dialog class="narrow ta-exp" title={tl('Export analytics')} focus={() => go} onClose={() => props.onClose()}>
        <div class="ta-exp-body">
          <p>{tl('One file with everything in Analytics, whatever view or filter is on: the figures, every trade and open position, what came after each sale, your buys with other exits, ways to build a position, the weekly RSI and uptrend tests, your buys and sells added up by day, and what each column means.')}</p>
          <label class="ta-exp-pick">
            <input type="checkbox" checked={amounts()} onChange={(e) => setAmounts(e.currentTarget.checked)} />
            <span>{tl('Include rupee amounts and share counts')}</span>
          </label>
          <p class="dim">
            {amounts()
              ? tl('The file will show how much you traded and made, in rupees.')
              : tl('The file will have percentages and prices only, before charges, and each trade’s size as a share of all you bought. Your amounts cannot be worked out from it.')}
          </p>
          <p class="dim">{tl('It is made in this browser and saved to your computer. Nothing is sent anywhere. It never holds your name, client id, or trade and order ids.')}</p>
          <Show when={state() === 'loading'}>
            <p role="status">{tl('Waiting for the prices around your trades…')}</p>
          </Show>
          <Show when={state() !== 'loading' && waiting()}>
            <p role="status">{tl('Working out the exit test for the file…')}</p>
          </Show>
          <Show when={state() !== 'browser' && failed()}>
            {(f) => (
              <p class="ta-exp-warn" role="alert">
                {tlf('The exit test could not be worked out ({0}): it, or a part of it, will be missing.', tl(f().why))}{' '}
                <button class="dbtn" onClick={() => void loadExitTest(tradebook(), true)}>
                  {tl('Try again')}
                </button>
              </p>
            )}
          </Show>
          <Show when={state() === 'failed' || state() === 'browser'}>
            <p class="ta-exp-warn" role="alert">
              {state() === 'failed' ? tl('The prices around your trades were not read, so setups, splits, NIFTY and what came after each sale will be missing. The file says so.') : tl('This tradebook is kept in this browser only, so setups, splits, NIFTY and what came after each sale will be missing. The file says so.')}{' '}
              <Show when={state() === 'failed'}>
                <button class="dbtn" onClick={() => void loadContext(true)}>
                  {tl('Try again')}
                </button>
              </Show>
            </p>
          </Show>
          <Show when={wrong()}>
            <p class="ta-exp-warn" role="alert">{tl('The file could not be made. Reload the page and try again.')}</p>
          </Show>
          <div class="ta-exp-go">
            <button class="dbtn" onClick={() => props.onClose()}>
              {tl('Cancel')}
            </button>
            <button ref={go} class="dbtn primary" disabled={waiting()} data-tip={tlf('Save the file as {0}', exportName(props.today))} onClick={download}>
              {tl('Download')}
            </button>
          </div>
        </div>
      </Dialog>
    </Portal>
  );
}
