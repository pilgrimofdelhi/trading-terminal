import { batch, createSignal, onMount } from 'solid-js';
import { wordsLook } from '../lib/drawing-options';
import { defaultStyle, rememberLook, type Style } from '../lib/drawing-style';
import { tl } from '../lib/i18n';
import { type Run, trimmed, withRuns } from '../lib/text-runs';
import { WordsField } from './ColouredText';

/** The text of a note whose anchor is already placed, and its colours: `style` is what it changes of a new drawing's.
 *  Cancelling drops it — a note nobody wrote is not a drawing. */
export function NoteInput(props: { of: string; initial?: string; onSave(label: string, style: Style): void; onClose(): void }) {
  const [text, setText] = createSignal(props.initial ?? '');
  const [runs, setRuns] = createSignal<Run[] | undefined>();
  /** The colour picked for all of it: none, and it is drawn as the last one was. */
  const [ink, setInk] = createSignal<Style>({});
  const look = () => ({ ...defaultStyle(props.of), ...ink() });
  const seen = () => wordsLook(props.of, look());
  let input!: HTMLTextAreaElement;
  onMount(() => {
    input.focus();
    input.setSelectionRange(input.value.length, input.value.length);
  });
  const save = () => {
    const words = trimmed(text(), runs());
    props.onClose();
    if (!words.text) return;
    if (ink().textColor) rememberLook(props.of, look());
    props.onSave(words.text, withRuns(ink(), words.runs));
  };
  return (
    <div class="backdrop" style={{ 'padding-top': '20vh' }} onPointerDown={() => props.onClose()}>
      <form
        class="dialog narrow"
        onPointerDown={(e) => e.stopPropagation()}
        onSubmit={(e) => {
          e.preventDefault();
          save();
        }}
        onKeyDown={(e) => {
          if (e.key === 'Escape') props.onClose();
          // A line break is Shift's: Enter alone in the words saves, as it always did.
          else if (e.key === 'Enter' && e.target === input && !e.shiftKey && !e.isComposing) save();
          else return;
          e.preventDefault();
          e.stopPropagation();
        }}
      >
        <header>
          <span class="title caps">{tl('Note')}</span>
        </header>
        <div class="cw-words">
          <WordsField
            text={text()}
            runs={runs()}
            ink={seen().ink}
            back={seen().back}
            field="q"
            rows={3}
            maxLength={500}
            placeholder={tl('what this bar is about…')}
            hint={tl('Shift + Enter starts a new line.')}
            ref={(el) => (input = el)}
            onEdit={(t, r) =>
              batch(() => {
                setText(t);
                setRuns(r);
              })
            }
            onInk={(textColor) => {
              setInk({ textColor });
              setRuns(undefined);
            }}
          />
        </div>
        <footer>
          <span>{tl('↵ save · esc cancel')}</span>
          <button class="btn" type="submit" disabled={text().trim() === ''}>
            {tl('Save')}
          </button>
        </footer>
      </form>
    </div>
  );
}
