/**
 * The chart's info box settings, from the gear on its legend row: a box per
 * field, in the box's order, the rows moved up and down. One choice for every
 * chart, kept with the workspace (lib/info-fields). Each change shows at once;
 * Ok, or a press anywhere outside, keeps them; Cancel puts back what was there when it opened. Loaded on first use.
 */
import { For, onMount, Show, untrack } from 'solid-js';
import { Portal } from 'solid-js/web';
import { defaultInfoPrefs, INFO_PLACES, isShown, type InfoPlace, type InfoPrefs } from '../lib/info-fields';
import { allOff, FIELDS, HEAD, isDefault, moveField, rowOrder, setShown, settingsOrder, showAll } from '../lib/info-field-edits';
import { floatWindow } from '../lib/float-window';
import { tl, tlf } from '../lib/i18n';
import { doc, setInfoBox } from '../workspace/store';
import { Icon } from '../lib/icons';

const ABOUT = Object.fromEntries(FIELDS.map(([k, name, tip]) => [k, [name, tip] as const]));

const WIDTH = 330;

export default function InfoBoxSettings(props: { anchor: HTMLElement; onClose(): void }) {
  const prefs = (): InfoPrefs => doc.infoBox ?? defaultInfoPrefs();
  const opened = untrack((): InfoPrefs => ({ hidden: [...prefs().hidden], order: [...prefs().order], at: prefs().at }));
  const start = untrack(() => {
    const r = props.anchor.getBoundingClientRect();
    // Beside the box, not over it: each change shows in it at once.
    const info = props.anchor.querySelector('.stock-info')?.getBoundingClientRect();
    return { left: (info && info.left - WIDTH - 12 > r.left ? info.left - 4 : r.right) - WIDTH - 8, top: r.top + 34 };
  });
  const cancel = () => {
    setInfoBox(opened);
    props.onClose();
  };
  const rows = () => rowOrder(prefs());
  let box!: HTMLDivElement;
  const win = floatWindow({ width: WIDTH, start, box: () => box, keep: () => props.onClose() });
  onMount(() => {
    // The dialog keeps the keyboard: a letter typed here must not open the symbol search.
    box.addEventListener('keydown', (e) => {
      e.stopPropagation();
      if (e.key === 'Escape') cancel();
    });
    box.querySelector<HTMLInputElement>('input')?.focus({ preventScroll: true });
  });

  return (
    <Portal>
      <div
        ref={box}
        class="dsettings study-settings info-settings"
        role="dialog"
        aria-label={tl('Info box settings')}
        tabIndex={-1}
        style={win.style()}
        onPointerDown={(e) => e.stopPropagation()}
        onWheel={(e) => e.stopPropagation()}
      >
        <header onPointerDown={win.drag}>
          <span class="title">{tl('Info box')}</span>
          <span class="spacer" />
          <button class="x" data-tip="Cancel (esc)" aria-label={tl('Cancel')} onClick={cancel}>
            ✕
          </button>
        </header>
        <div class="dbody">
          <label class="dplot info-at" data-tip="Where on the price pane it stands, on every chart">
            <span class="dplot-name">{tl('Position')}</span>
            <span class="spacer" />
            <select class="box" aria-label={tl('Position')} onChange={(e) => setInfoBox({ ...prefs(), at: e.currentTarget.value === 'tr' ? undefined : (e.currentTarget.value as InfoPlace) })}>
              <For each={INFO_PLACES}>{(p) => <option value={p.value} selected={(prefs().at ?? 'tr') === p.value}>{tl(p.label)}</option>}</For>
            </select>
          </label>
          <p class="dnote">{tl('The fields every chart’s info box shows. A field with nothing known for a stock is left out anyway.')}</p>
          <For each={settingsOrder(prefs())}>
            {(key) => {
              const [name, tip] = ABOUT[key] ?? [key, ''];
              const head = HEAD.includes(key);
              const i = () => rows().indexOf(key);
              return (
                <div class="dplot" data-field={key}>
                  <label class="dcheck dplot-name" data-tip={tip}>
                    <input type="checkbox" checked={isShown(prefs(), key)} onChange={(e) => setInfoBox(setShown(prefs(), key, e.currentTarget.checked))} />
                    {tl(name)}
                    <Show when={head}>
                      <span class="dim">{tl('header')}</span>
                    </Show>
                  </label>
                  <span class="spacer" />
                  <Show when={!head}>
                    <button class="iconbtn up" disabled={i() <= 0} data-tip="Move up" aria-label={tlf('Move {0} up', tl(name))} onClick={() => setInfoBox(moveField(prefs(), key, -1))}>
                      <Icon name="chevron" size={12} />
                    </button>
                    <button class="iconbtn" disabled={i() >= rows().length - 1} data-tip="Move down" aria-label={tlf('Move {0} down', tl(name))} onClick={() => setInfoBox(moveField(prefs(), key, 1))}>
                      <Icon name="chevron" size={12} />
                    </button>
                  </Show>
                </div>
              );
            }}
          </For>
          <Show when={allOff(prefs())}>
            <p class="dnote warn">{tl('Every field is off: the box hides itself until one is back on.')}</p>
          </Show>
        </div>
        <footer>
          <button class="dbtn" disabled={!prefs().hidden.length} data-tip="Every field on, in the order set here" onClick={() => setInfoBox(showAll(prefs()))}>
            {tl('Show all')}
          </button>
          <button class="dbtn" disabled={isDefault(prefs())} data-tip="Every field on, in the box’s own order" onClick={() => setInfoBox({ ...defaultInfoPrefs(), at: prefs().at })}>
            {tl('Reset to default')}
          </button>
          {/* Together, on the right: on a narrow screen they wrap as a pair. */}
          <span class="is-end">
            <button class="dbtn" onClick={cancel}>
              {tl('Cancel')}
            </button>
            <button class="dbtn primary" onClick={() => props.onClose()}>
              {tl('Ok')}
            </button>
          </span>
        </footer>
      </div>
    </Portal>
  );
}
