/**
 * "Reset paper account": the paper account starts again with a new capital,
 * asked first (lib/trade `resetQuestion`). Shown in the Trade Plan panel's bar
 * and in Settings → Trading rules after a changed capital is saved. While
 * paper positions are open the question becomes "Close positions and reset".
 * Lazy chunks only, like the rest of the paper-trading UI.
 */
import { createSignal, Show } from 'solid-js';
import { resetPaper, resetQuestion } from '../lib/trade';
import { Confirm } from './OrderTicket';

export function PaperResetButton(props: { capital: number; flat: boolean; class?: string; label?: string; disabled?: boolean; onDone?(capital: number): void }) {
  const [open, setOpen] = createSignal(false);
  // The server said positions are open, whatever the figures here said.
  const [mustClose, setMustClose] = createSignal(false);
  const [busy, setBusy] = createSignal(false);
  const [error, setError] = createSignal<string | null>(null);
  const q = () => resetQuestion(props.capital, props.flat && !mustClose());
  const start = () => {
    setMustClose(false);
    setError(null);
    setOpen(true);
  };
  const yes = async () => {
    const force = q().force;
    setBusy(true);
    const got = await resetPaper({ capital: props.capital, force });
    setBusy(false);
    if (got.ok) {
      setOpen(false);
      props.onDone?.(got.value.capital);
    } else if (got.trouble.status === 409 && !force) setMustClose(true);
    else setError(got.trouble.text);
  };
  return (
    <>
      <button class={props.class ?? 'tp-btn'} disabled={props.disabled} onClick={start} data-tip="Start the paper account again with the capital set in your trading rules">
        {props.label ?? 'Reset paper account'}
      </button>
      <Show when={open()}>
        <Confirm
          title={q().title}
          body={
            <>
              <p>
                <b>{q().text}</b>
              </p>
              <p class="dim">{q().note}</p>
            </>
          }
          yes={q().yes}
          danger={q().force}
          busy={busy()}
          error={error()}
          onYes={() => void yes()}
          onClose={() => setOpen(false)}
        />
      </Show>
    </>
  );
}
