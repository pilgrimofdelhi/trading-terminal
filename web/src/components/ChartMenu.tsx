/**
 * A chart's right-click menus: the chart's own (with a paper order at the price
 * under the pointer on a stock, and a TPO profile's edits on one), its price
 * scale's, a drawing's and an alert line's. What each row does is the chart's
 * (panels/ChartPanel); here is only how they are laid out.
 */
import { createSignal, For, Show } from 'solid-js';
import type { TpoHover } from '../engine/protocol';
import { setOverlay, toolKey } from '../app/ui';
import { errorText, type Drawing } from '../lib/api';
import { deleteAlert, digitsFor } from '../lib/alerts';
import type { OrderMove } from '../lib/drawing-order';
import type { Style } from '../lib/drawing-style';
import { formatPrice } from '../lib/format';
import { tl, tlf } from '../lib/i18n';
import type { IconName } from '../lib/icons';
import { namesOnly, withNamesOnly } from '../lib/legend-names';
import { onTick } from '../lib/order-model';
import { formatClock } from '../lib/timezone';
import { toast } from '../lib/toasts';
import type { ChartPanelState } from '../workspace/model';
import { doc, patchPanel } from '../workspace/store';
import { Menu, MenuGroup, MenuItem } from './Menu';
import { ScaleMenu } from './ScaleMenu';

type Side = 'buy' | 'sell';
export interface ChartMenuAt {
  x: number;
  y: number;
  /** On the price scale. */
  axis?: boolean;
  /** The TPO profile it was opened on. */
  tpo?: TpoHover;
  /** The bar with no footprint it may fill. */
  fill?: number;
  /** The price it was opened at, on a stock that can be traded on paper. */
  trade?: number;
}

/** A paper order at that price. */
const ORDERS: [Side, 'limit' | 'stop', string, IconName, 'bull' | 'bear'][] = [
  ['buy', 'limit', 'Buy limit at', 'markup', 'bull'],
  ['sell', 'limit', 'Sell limit at', 'markdown', 'bear'],
  ['buy', 'stop', 'Buy stop at', 'forecast', 'bull'],
];
const rupees = (v: number) => v.toLocaleString('en-IN', { minimumFractionDigits: 2, maximumFractionDigits: 2 });

export function ChartMenu(props: {
  at: ChartMenuAt;
  panel: ChartPanelState;
  market: string;
  auto: boolean;
  autoScale(): void;
  resetView(): void;
  order(side: Side, type: 'limit' | 'stop'): void;
  tpoEdit(change: 'toggleExpanded' | 'mergeLeft' | 'mergeRight' | 'splitProfile', h: TpoHover): void;
  fill(time: number): void;
  /** Whether the zoom now can be made the default, whether one is; and setting it, or none. */
  view: { now: boolean; kept: boolean; keep(on: boolean): void };
  /** His trades and position, where the market has them: shown or not. */
  own?: { trades: boolean; mine: boolean; flip(key: 'trades' | 'mine'): void };
  settings(tab?: 'scales'): void;
  /** Drawing is off: the server is out of reach. */
  offline: boolean;
  level(): void;
  paste?: () => void;
  onClose(): void;
}) {
  const at = props.at; // where it opened; what it offers there follows the chart
  const names = () => namesOnly(doc.theme, props.panel.chartTheme);
  return (
    <Menu x={at.x} y={at.y} label={at.axis ? tl('Price scale') : tl('Chart')} onClose={() => props.onClose()}>
      <Show when={!at.axis} fallback={<ScaleMenu panel={props.panel} auto={props.auto} autoScale={() => props.autoScale()} pick={(p) => patchPanel(props.panel.id, p)} settings={() => props.settings('scales')} />}>
        <MenuGroup>
          <MenuItem icon="reset" label={tl('Reset chart view')} keys="Alt+R" pick={() => props.resetView()} />
        </MenuGroup>
        <Show when={props.at.trade}>
          {(price) => (
            <MenuGroup>
              <For each={ORDERS}>{([side, type, words, icon, tone]) => <MenuItem icon={icon} tone={tone} label={`${words} ${rupees(onTick(price()))}`} tag="paper" pick={() => props.order(side, type)} />}</For>
            </MenuGroup>
          )}
        </Show>
        <Show when={at.tpo}>{(h) => <Profile h={h()} panel={props.panel} market={props.market} edit={(c) => props.tpoEdit(c, h())} resetView={() => props.resetView()} />}</Show>
        <MenuGroup title={tl('View')}>
          <Show when={!props.auto}>
            <MenuItem icon="scales" label={tl('Auto-scale price')} note={tl('follow the bars')} pick={() => props.autoScale()} />
          </Show>
          <MenuItem icon="pin" label={tl('Set zoom and offset as default')} tip="Save this zoom and offset as your default. Double-click the time axis to return to it." disabled={!props.view.now} pick={() => (props.view.keep(true), toast({ tone: 'info', title: tl('Default view set'), body: tl('Double-click the time axis to go back to it') }, 3_000))} />
          <Show when={props.view.kept}>
            <MenuItem icon="eraser" label={tl('Clear default view')} pick={() => props.view.keep(false)} />
          </Show>
          <MenuItem icon="linechart" label={tl('Logarithmic price scale')} keys="Alt+L" on={props.panel.log} pick={() => patchPanel(props.panel.id, { log: !props.panel.log, pct: undefined })} />
        </MenuGroup>
        <MenuGroup title={tl('On this chart')}>
          <MenuItem icon="section" label={tl('Indicator values')} tip="Show each indicator's settings and values after its name in the legend. When off, only the name shows." on={!names()} pick={() => patchPanel(props.panel.id, { chartTheme: withNamesOnly(doc.theme, props.panel.chartTheme, !names()) })} />
          <Show when={props.own}>
            {(own) => (
              <>
                <MenuItem icon="trades" label={tl('My trades')} tip="Show your buys and sells on the candles. Find more options in Chart settings → My trades." on={own().trades} pick={() => own().flip('trades')} />
                <MenuItem icon="user" label={tl('My position')} tip="For stocks you hold, show your average price, planned stop and position size" on={own().mine} pick={() => own().flip('mine')} />
              </>
            )}
          </Show>
        </MenuGroup>
        <MenuGroup>
          <Show when={at.fill}>{(time) => <MenuItem icon="footprint" label={tl('Fill footprint')} value={formatClock(time()).slice(0, 5)} pick={() => props.fill(time())} />}</Show>
          <MenuItem icon="indicators" label={tl('Add indicator…')} keys="/" pick={() => setOverlay({ kind: 'indicators', panelId: props.panel.id })} />
          <MenuItem icon="horizontal" label={tl('Draw a level')} keys={toolKey('horizontal')} disabled={props.offline} pick={() => props.level()} />
          <Show when={props.paste}>
            <MenuItem icon="clipboard" label={tl('Paste drawing')} keys="Ctrl+V" disabled={props.offline} pick={() => props.paste!()} />
          </Show>
        </MenuGroup>
        <MenuGroup>
          <MenuItem icon="settings" label={tl('Chart settings…')} pick={() => props.settings()} />
        </MenuGroup>
      </Show>
    </Menu>
  );
}

/** A TPO profile's own edits, and its prices to copy. */
function Profile(props: { h: TpoHover; panel: ChartPanelState; market: string; edit(change: 'toggleExpanded' | 'mergeLeft' | 'mergeRight' | 'splitProfile'): void; resetView(): void }) {
  const [prices, setPrices] = createSignal(false);
  const said = (v: number) => formatPrice(v, digitsFor(props.market, v));
  return (
    <MenuGroup title={tl('Profile')}>
      <MenuItem icon={props.h.expanded ? 'minimize' : 'maximize'} label={props.h.expanded ? tl('Collapse') : tl('Expand')} note={props.h.expanded ? tl('back to its shape') : tl('a column a bracket')} pick={() => props.edit('toggleExpanded')} />
      <MenuItem label={tl('Merge right')} note="→|" disabled={props.h.next === null} pick={() => props.edit('mergeRight')} />
      <MenuItem label={tl('Merge left')} note="|←" disabled={props.h.prev === null} pick={() => props.edit('mergeLeft')} />
      <MenuItem icon="splitRight" label={tl('Split profile')} note={props.h.merged ? tl('into its sessions') : props.h.splitAt !== null ? tl('at the pointer') : tl('expand it first')} disabled={!props.h.merged && props.h.splitAt === null} pick={() => props.edit('splitProfile')} />
      <MenuItem icon="pricelabel" label={tl('Prices')} open={prices()} pick={() => setPrices((v) => !v)} />
      <Show when={prices()}>
        <For each={props.h.prices}>
          {([name, value]) => <MenuItem sub label={name} tip="Copy it" value={said(value)} pick={() => void navigator.clipboard?.writeText(said(value)).then(() => toast({ tone: 'info', title: tlf('{0} copied', name), body: said(value) }, 2_500))} />}
        </For>
      </Show>
      <MenuItem icon="undo" label={tl('Reset chart')} note={tl('every profile as it was')} pick={() => (patchPanel(props.panel.id, { tpoEdits: '' }), props.resetView())} />
    </MenuGroup>
  );
}

const ORDER_MOVES: [OrderMove, string][] = [
  ['front', 'Bring to front'],
  ['forward', 'Bring forward'],
  ['backward', 'Send backward'],
  ['back', 'Send to back'],
];

/** One drawing's: its settings, copies, order, lock. */
export function DrawingMenu(props: { x: number; y: number; d: Drawing; settings(): void; clone(): void; copy(): void; order(move: OrderMove): void; style(patch: Style): void; hide(): void; remove(): void; onClose(): void }) {
  const [order, setOrder] = createSignal(false);
  return (
    <Menu x={props.x} y={props.y} label={tl('Drawing')} onClose={() => props.onClose()}>
      <MenuGroup>
        <MenuItem icon="settings" label={tl('Settings')} pick={() => props.settings()} />
        <MenuItem icon="copy" label={tl('Clone')} pick={() => props.clone()} />
        <MenuItem icon="clipboard" label={tl('Copy')} keys="Ctrl+C" pick={() => props.copy()} />
        <MenuItem icon="layers" label={tl('Visual order')} open={order()} pick={() => setOrder((v) => !v)} />
        <Show when={order()}>
          <For each={ORDER_MOVES}>{([move, label]) => <MenuItem sub label={tl(label)} pick={() => props.order(move)} />}</For>
        </Show>
      </MenuGroup>
      <MenuGroup>
        <MenuItem icon={props.d.style.locked ? 'unlock' : 'lock'} label={props.d.style.locked ? tl('Unlock') : tl('Lock')} pick={() => props.style({ locked: !props.d.style.locked })} />
        <MenuItem icon="eyeOff" label={tl('Hide')} pick={() => props.hide()} />
        <MenuItem icon="trash" label={tl('Remove')} keys="Del" danger pick={() => props.remove()} />
      </MenuGroup>
    </Menu>
  );
}

/** An alert's line or badge. */
export function AlertMenu(props: { x: number; y: number; id: number; style(): void; onClose(): void }) {
  return (
    <Menu x={props.x} y={props.y} label={tl('Alert')} onClose={() => props.onClose()}>
      <MenuGroup>
        <MenuItem icon="droplet" label={tl('Line style…')} note={tl('colour, opacity, thickness')} pick={() => props.style()} />
      </MenuGroup>
      <MenuGroup>
        <MenuItem icon="trash" label={tl('Delete alert')} danger pick={() => void deleteAlert(props.id).catch((err) => toast({ tone: 'warn', title: 'Alert not deleted', body: errorText(err) }))} />
      </MenuGroup>
    </Menu>
  );
}
