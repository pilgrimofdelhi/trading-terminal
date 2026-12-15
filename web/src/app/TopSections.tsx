/**
 * The top bar's trading group: Plan, Account, Journal, Screener, Pulse and a
 * More menu for the other India sections (app/sections.ts). A click shows the
 * section where the layout already has it, or opens it in the drawer beside
 * the charts (app/SectionDrawer, fetched on first open), which can pin it in.
 * The labels fold to icons when the window is narrow (styles.css, `tsb-`).
 */
import { createSignal, For, Show } from 'solid-js';
import { useDismiss } from '../lib/dismiss';
import { Icon } from '../lib/icons';
import { tl } from '../lib/i18n';
import { activate, PANEL_TITLE, tabsOf, type PanelType } from '../workspace/model';
import { doc, focusPanel, maximized, setMaximized, update } from '../workspace/store';
import { keyText, MORE, routeOf, SECTIONS } from './sections';
import { sectionOpen, setSectionOpen, setTrainingOpen } from './ui';

/** Show a panel that is in the layout: its tab opened, out from behind a maximized group, focused. */
function reveal(id: string): void {
  const tabs = tabsOf(doc.root, id);
  if (!tabs) return;
  if (tabs.active !== id) update((d) => activate(d, tabs.id, id));
  const m = maximized();
  if (m !== null && !tabs.panels.includes(m)) setMaximized(null);
  focusPanel(id);
}

/** A section asked for, by the bar, its key or the More menu: shown where it is, else in the drawer; asked again, the drawer closes. */
export function openSection(type: PanelType): void {
  setTrainingOpen(false);
  if (sectionOpen() === type) return void setSectionOpen(null);
  const route = routeOf(type, doc.panels, doc.root);
  if (route.kind === 'reveal') {
    setSectionOpen(null);
    reveal(route.panelId);
  } else {
    setSectionOpen(type);
  }
}

export function TopSections() {
  const [more, setMore] = createSignal(false);
  useDismiss(more, () => setMore(false));
  const moreOn = () => MORE.includes(sectionOpen() as PanelType);
  return (
    <span class="tsb" role="group" aria-label={tl('Trading')}>
      <For each={SECTIONS}>
        {(s) => (
          <button class="item tsb-btn" classList={{ on: sectionOpen() === s.type }} data-tip={`${tl(s.tip)} (${keyText(s)})`} aria-label={tl(s.label)} onClick={() => openSection(s.type)}>
            <Icon name={s.icon} size={12} />
            <span class="tsb-lbl">{tl(s.label)}</span>
          </button>
        )}
      </For>
      <span class="layout-at">
        <button class="item tsb-btn" classList={{ on: more() || moreOn() }} data-tip="More India sections: breadth, sectors, holdings, Stock 360, financials, seasonality, announcements" aria-label={tl('More sections')} aria-expanded={more()} onPointerDown={(e) => e.stopPropagation()} onClick={() => setMore(!more())}>
          <Icon name="more" size={12} />
          <span class="tsb-lbl">{tl('More')}</span>
        </button>
        <Show when={more()}>
          <div class="menu tsb-menu" onPointerDown={(e) => e.stopPropagation()}>
            <For each={MORE}>
              {(type) => (
                <button
                  classList={{ cur: sectionOpen() === type }}
                  onClick={() => {
                    setMore(false);
                    openSection(type);
                  }}
                >
                  {tl(PANEL_TITLE[type])}
                </button>
              )}
            </For>
          </div>
        </Show>
      </span>
    </span>
  );
}
