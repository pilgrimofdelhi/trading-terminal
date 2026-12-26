/**
 * The drawer a top-bar section opens in (app/TopSections), over the right of
 * the workspace with the charts still in view to its left: the section's own
 * panel, kept outside the layout (store `detached`) so it remembers where it
 * was until the page closes. Pin puts it in the layout as a panel beside the
 * one in use; Esc or the section's button again closes it. Its width is
 * dragged at its left edge and kept in this browser. Fetched on first open.
 */
import { leaving } from '../lib/leave';
import { createSignal, onCleanup, onMount, Show } from 'solid-js';
import { unwrap } from 'solid-js/store';
import { pointerDrag } from '../lib/drag';
import { Icon } from '../lib/icons';
import { tl } from '../lib/i18n';
import { readPref, writePref } from '../lib/prefs';
import { PanelView } from '../workspace/Layout';
import { addPanel, newPanel, PANEL_TITLE, tabsOf, type Panel, type PanelType } from '../workspace/model';
import { detached, dropDetached, focusedPanel, focusPanel, holdDetached, marketOf, targetChart, timeframeOf, update } from '../workspace/store';
import { defaultDrawerWidth, drawerId, drawerWidth } from './sections';
import { isTypingTarget, overlay } from './ui';
import './section-drawer.css';

const WIDTH_KEY = 'sectionDrawerWidth';
/** The Winner Study has a chart, a list and facts side by side: a width of its own, all there is to begin with. */
const WIDE = 'winnerstudy';

export default function SectionDrawer(props: { type: PanelType; onClose(): void }) {
  const id = drawerId(props.type);
  if (!detached[id]) {
    // Linked as the chart in use is, so a stock picked here opens on it.
    const from = targetChart();
    holdDetached({ ...newPanel(props.type, from ? { link: from.link, market: marketOf(from), timeframe: timeframeOf(from) } : undefined), id });
  }
  const widthKey = props.type === WIDE ? `${WIDTH_KEY}.${WIDE}` : WIDTH_KEY;
  const panel = () => detached[id] as Panel | undefined;
  const [width, setWidth] = createSignal(drawerWidth(Number(readPref(widthKey) ?? (props.type === WIDE ? innerWidth : defaultDrawerWidth(innerWidth))), innerWidth));

  const pin = () => {
    const p = panel();
    if (!p) return;
    const into = { ...structuredClone(unwrap(p)), id: newPanel(props.type).id } as Panel;
    const near = focusedPanel() ?? targetChart();
    update((d) => addPanel(d, into, near ? (tabsOf(d.root, near.id)?.id ?? null) : null, 'right'));
    focusPanel(into.id);
    dropDetached(id);
    props.onClose();
  };

  const startResize = (e: PointerEvent) => {
    e.preventDefault();
    const x0 = e.clientX;
    const w0 = width();
    pointerDrag(
      (m) => setWidth(drawerWidth(w0 + (x0 - m.clientX), innerWidth)),
      () => writePref(widthKey, String(width())),
    );
  };

  onMount(() => {
    // Esc closes it, unless a dialog, a menu or a field has the key, or the panel used it (its own trade drawer).
    const key = (e: KeyboardEvent) => {
      if (e.key !== 'Escape' || e.defaultPrevented || overlay() || isTypingTarget(e.target)) return;
      props.onClose();
    };
    const fit = () => setWidth((w) => drawerWidth(w, innerWidth));
    addEventListener('keydown', key);
    addEventListener('resize', fit);
    onCleanup(() => {
      removeEventListener('keydown', key);
      removeEventListener('resize', fit);
    });
  });

  return (
    <aside class="sdr" ref={(el) => leaving(el)} style={{ width: `${width()}px` }} role="dialog" aria-label={tl(PANEL_TITLE[props.type])}>
      <div class="sdr-grip" role="separator" aria-orientation="vertical" data-tip="Drag to change the width" onPointerDown={startResize} />
      <header class="sdr-head">
        <span class="sdr-title">{tl(PANEL_TITLE[props.type])}</span>
        <span class="grow" />
        <button class="tb" data-tip="Add this section to your layout as a panel, next to the active one" onClick={pin}>
          {tl('Pin to workspace')}
        </button>
        <button class="iconbtn" aria-label={tl('Close')} data-tip="Close (Esc)" onClick={() => props.onClose()}>
          <Icon name="close" size={16} />
        </button>
      </header>
      <div class="sdr-body">
        <Show when={panel()} keyed>
          {(p) => <PanelView panel={p} />}
        </Show>
      </div>
    </aside>
  );
}
