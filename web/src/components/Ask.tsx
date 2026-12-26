/** A question before going on (lib/ask): what it is, and two buttons, the one that changes nothing under the keyboard first. */
import { Show } from 'solid-js';
import { tl } from '../lib/i18n';
import type { Question } from '../lib/ask';
import { Dialog } from './Dialog';

export default function Ask(props: { q: Question }) {
  const q = props.q;
  // The question itself is the title, what follows it said under it.
  const cut = /^[^?？]{1,90}[?？]/.exec(q.text)?.[0];
  const rest = (cut ? q.text.slice(cut.length) : q.text).trim();
  let first!: HTMLButtonElement;
  let line: HTMLInputElement | undefined;
  const no = () => q.answer(null);
  const yes = () => q.answer(line ? line.value : '');
  return (
    <Dialog
      class="narrow ask"
      alert
      title={cut ?? (line === undefined && q.field === undefined ? tl('Are you sure?') : q.text)}
      focus={() => (line?.select(), line ?? first)}
      onClose={no}
      onKey={(e) => {
        // Its keys are its own: none reaches the chart under it.
        e.stopPropagation();
        if (e.key !== 'Enter' || e.isComposing || e.target !== line) return;
        e.preventDefault();
        yes();
      }}
    >
      <div class="ask-body">
        <Show when={q.field === undefined ? rest : ''}>{(text) => <p>{text()}</p>}</Show>
        <Show when={q.field !== undefined}>
          <input ref={line} class="box wide" maxLength={120} aria-label={q.text} value={q.field} />
        </Show>
      </div>
      <footer class="ask-foot">
        <button class="btn" ref={first} onClick={no}>
          {tl('Cancel')}
        </button>
        <button class="btn" classList={{ primary: !q.danger, danger: q.danger }} onClick={yes}>
          {q.yes}
        </button>
      </footer>
    </Dialog>
  );
}
