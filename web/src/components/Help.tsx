/**
 * Keyboard and mouse: every shortcut, by section, with a search. Keys show as
 * keycaps (`Ctrl` `S`), alternatives with "or", and what is done with the mouse
 * as a dashed pill of its own, so a key and a click never look alike.
 */
import { createMemo, createSignal, For, Show } from 'solid-js';
import { tl, tlx } from '../lib/i18n';
import { MAC } from '../app/ui';
import { tradeOn } from '../trade/present';
import { Dialog } from './Dialog';
import './help.css';

/** A row: what it does, and how — key combos (any of them), or something done with the mouse. */
interface Row {
  what: string;
  keys?: string[][];
  mouse?: string;
  /** Keys one after another on one modifier: Alt and T, H, J or R. */
  letters?: { mod: string; list: string[] };
}

const k = (...combos: string[]): string[][] => combos.map((c) => c.split(' '));

const SECTIONS: { id: string; title: string; rows: Row[]; trading?: boolean }[] = [
  {
    id: 'workspace',
    title: 'Workspace',
    rows: [
      { what: 'Commands: everything the terminal does, by name', keys: k('Ctrl K') },
      { what: 'This help', keys: k('?') },
      { what: 'Save the workspace now (it also saves itself)', keys: k('Ctrl S') },
      { what: 'Your layouts', keys: k('.') },
      { what: 'Next chart on screen, or the one before', keys: k('Tab', 'Shift Tab') },
      { what: 'Desktop 1 to 10: a layout and colours each, only the one on screen running', keys: k('Alt 1…9', 'Alt 0') },
      { what: 'Trade Plan, Account, Journal, Screener, Market Pulse (top bar): shown where they are, else beside the charts', keys: k('Alt Shift P', 'Alt Shift A', 'Alt Shift J', 'Alt Shift S', 'Alt Shift M') },
      { what: 'Close the drawer a top-bar section opened in', keys: k('Esc') },
      { what: 'Rename a desktop, or close it', mouse: 'double-click or right-click its number' },
      { what: 'Dock a panel: to the centre or an edge of a group', mouse: 'drag a tab' },
      { what: 'Link panels so they share one market', mouse: 'link icon on a tab' },
      { what: 'Close a panel', mouse: 'middle-click its tab' },
    ],
  },
  {
    id: 'chart',
    title: 'Chart',
    rows: [
      { what: 'Search for a symbol', keys: k('a–z') },
      { what: 'Type a timeframe: 15, 4h, 1D, 1W', keys: k('0–9', ',') },
      { what: 'Shorter or longer timeframe', keys: k('Shift ←', 'Shift →') },
      { what: 'Move the chart one bar back or on', keys: k('←', '→') },
      { what: 'Move the chart further', keys: k('Ctrl ←', 'Ctrl →') },
      { what: 'Zoom in or out', keys: k('Ctrl ↑', 'Ctrl ↓') },
      { what: 'Add an indicator', keys: k('/') },
      { what: 'Go to a date', keys: k('Alt G') },
      { what: 'Previous or next market in the watchlist, or the Signal list', keys: k('↑', '↓', 'Space') },
      { what: 'This chart alone over the layout, and back', keys: k('Alt ↵'), mouse: 'Alt + click, or double-click' },
      { what: 'Fold a lower pane shut, or open', mouse: 'Ctrl + double-click it' },
      { what: 'Add this market to your watchlist', keys: k('Alt W') },
      { what: 'Reset the chart view', keys: k('Alt R') },
      { what: 'Price scale upside down, and back', keys: k('Alt I') },
      { what: 'Logarithmic price scale, and back', keys: k('Alt L') },
      { what: 'Percent price scale, and back', keys: k('Alt P') },
      { what: 'Copy a 4K picture of the chart', keys: k('Alt S', 'Alt K') },
      { what: 'Save that picture as a file', keys: k('Alt Shift K') },
      { what: 'Take an indicator off the chart', mouse: 'middle-click its name' },
      { what: 'Zoom time', mouse: 'wheel' },
      { what: 'Zoom time about the pointer', mouse: 'Ctrl + wheel' },
      { what: 'Scroll the chart back or on', mouse: 'Shift + wheel' },
      { what: 'Zoom time on every chart at once', mouse: 'Alt + wheel' },
      { what: 'Back to your default zoom and offset (set in the chart menu)', mouse: 'double-click the time axis' },
      { what: 'Pan time; up or down moves the price', mouse: 'drag' },
      { what: 'Scale the price', mouse: 'wheel or drag the price axis' },
      { what: 'Auto scale that pane again', mouse: 'double-click the price axis' },
      { what: 'Price follows the bars again', mouse: 'AUTO button' },
      { what: 'Chart menu', mouse: 'right-click' },
    ],
  },
  {
    id: 'drawing',
    title: 'Drawing',
    rows: [
      { what: 'Duplicate a drawing, text or mark: the copy comes with the pointer', mouse: 'Ctrl + drag it' },
      { what: 'Pick several drawings, to move, copy or delete together', mouse: 'Ctrl + click each, or Ctrl + drag a box round them' },
      { what: 'Copy the picked drawings, and paste them', keys: k('Ctrl C', 'Ctrl V') },
      { what: 'Move the picked drawing a little', keys: k('←', '→', '↑', '↓') },
      { what: 'Move a drawing straight along or straight up and down', mouse: 'drag it, then hold Shift' },
      { what: 'Trendline, horizontal level, vertical line, cross', letters: { mod: 'Alt', list: ['T', 'H', 'V', 'C'] } },
      { what: 'Horizontal ray, fib, text, measure', letters: { mod: 'Alt', list: ['J', 'F', 'N', 'M'] } },
      { what: 'Long (up), short (down), brush, path', letters: { mod: 'Alt', list: ['U', 'D', 'B', 'O'] } },
      { what: 'Rectangle; parallel channel', keys: k('Alt Shift R', 'Alt Shift C') },
      { what: 'Measure between two points, no tool needed', mouse: 'Shift + click, or Shift + drag' },
      { what: 'Magnet: off, weak, strong', keys: k('Alt Shift G') },
      { what: 'Hold to turn the magnet on, or off when it is on, while placing a point', keys: k('Ctrl') },
      { what: 'Hold for a level or 45° line, a square or a circle', keys: k('Shift') },
      { what: 'Hide the drawings, and show them again', keys: k('Ctrl Alt H') },
      { what: 'Undo the last drawing change', keys: k('Ctrl Z') },
      { what: 'Redo', keys: k('Ctrl Shift Z', 'Ctrl Y') },
      { what: 'Cancel the tool, or deselect', keys: k('Esc') },
      { what: 'Remove what is picked', keys: k('Delete') },
      { what: 'Remove any drawing', mouse: 'middle-click it' },
      { what: 'Finish a path', keys: k('Enter') },
      { what: 'Finish a path', mouse: 'double-click' },
      { what: 'A drawing’s settings: style, text, coordinates, visibility', mouse: 'double-click it' },
      { what: 'Type in a text, a callout, a comment or a signpost (Esc or a click outside finishes; its settings are the gear’s)', mouse: 'double-click it' },
      { what: 'Hide the top and bottom bars for a quiet screen, and show them again', keys: k('Alt Shift H') },
      { what: 'Turn a mark of Mark up: a box, an ellipse, a text or a stroke (Shift: 15° at a time; double-click: straight)', mouse: 'drag its round handle' },
      { what: 'Mark up: draw and write over the whole workspace, for its picture', keys: k('Alt Shift D') },
    ],
  },
  {
    id: 'alerts',
    title: 'Alerts',
    rows: [
      { what: 'A crossing alert at the price under the pointer', keys: k('Alt A'), mouse: 'clock by the price axis' },
      { what: 'An alert’s name, and delete', mouse: 'hover its line' },
      { what: 'Move an alert to another price', mouse: 'drag its line' },
      { what: 'Every alert: restart, edit, delete; the Log lists each trigger', mouse: 'Alerts panel' },
    ],
  },
  {
    id: 'watchlist',
    title: 'Watchlist',
    rows: [
      { what: 'Flag a market, write a note, add a section or a symbol', mouse: 'right-click' },
      { what: 'Flag with the colour used last, or unflag; pick its colour', mouse: 'click left of the symbol; right-click or hold it' },
      { what: 'Move a row; a section moves with its markets (Sections view, unsorted)', mouse: 'drag a row' },
      { what: 'Fold a section shut or open', mouse: 'click it' },
      { what: 'Rename a section', mouse: 'double-click it' },
      { what: 'Pick a list; make, rename, copy, delete, import or export one', mouse: 'the list’s name, top left' },
      { what: 'Sections, grouped by flag, or one flat list; show only some flag colours', mouse: 'icons in the header' },
      { what: 'Name the flag colours (Red = PDH tomorrow); each colour is a list of its own', mouse: 'pencil by the flag filter' },
      { what: 'Sort by a column: largest first, smallest first, your own order', mouse: 'click its head' },
      { what: 'Pick rows: one more, or a run of them', mouse: 'Ctrl-click or Shift-click' },
      { what: 'With the list focused — pick more rows up or down', keys: k('Shift ↑', 'Shift ↓') },
      { what: 'Next or previous market', keys: k('Space', 'Shift Space') },
      { what: 'Open the row in the linked chart', keys: k('↵') },
      { what: 'Flag the picked rows: red, blue, green, orange, purple, cyan, pink; or unflag', keys: k('1…7', '0') },
      { what: 'Flag with the colour used last, or unflag', keys: k('Alt ↵') },
      { what: 'Write a note on the row', keys: k('N') },
      { what: 'Add a symbol (another letter searches for one to add)', keys: k('Ins', 'A') },
      { what: 'Remove the picked rows', keys: k('Delete', 'Backspace') },
      { what: 'Pick every row shown, or none', keys: k('Ctrl A', 'Esc') },
    ],
  },
  {
    id: 'search',
    title: 'Symbol search',
    rows: [
      { what: 'Move through the results', keys: k('↑', '↓') },
      { what: 'Open', keys: k('↵') },
      { what: 'All, perpetuals or spot', keys: k('Tab') },
      { what: 'Filter by exchange and kind', mouse: 'type “bybit btc”' },
      { what: 'Close', keys: k('Esc') },
    ],
  },
  {
    id: 'trading',
    title: 'Trading',
    rows: [
      { what: 'Buy at that price, or sell', mouse: 'click a bid or an ask' },
      { what: 'Cancel your order', mouse: 'click it' },
      { what: 'Move your order', mouse: 'drag it to another row' },
      { what: 'The position’s stop at that price', mouse: 'Shift-click a row' },
      { what: 'The position’s take profit at that price', mouse: 'Ctrl-click a row' },
      { what: 'Paper order ticket on an NSE stock’s chart: buy, sell', keys: k('Shift B', 'Shift S') },
      { what: 'A buy or sell limit, or a buy stop, at that price (paper)', mouse: 'right-click the chart' },
      { what: 'Move a paper order, stop or target; the ticket’s lines too', mouse: 'drag its line' },
      { what: 'Place the order from the open ticket', keys: k('Enter') },
    ],
  },
  {
    id: 'commands',
    title: 'Trading commands',
    trading: true,
    rows: [
      { what: 'At the market; $500 or 25% for a size in money or a share', mouse: 'buy 0.01 btc' },
      { what: 'A post-only limit at the middle of the book', mouse: 'sell $500 eth @mid post' },
      { what: 'With a take profit and a stop from its price', mouse: 'long 25% @-0.5% tp 2% sl 1%' },
      { what: 'Close, cancel, reverse; one coin or all', mouse: 'close btc 50% · cancel all' },
      { what: 'Chase, TWAP, scale, swarm', mouse: 'chase buy $1000 aggr to 0.5%' },
      { what: 'Another account, by its name', mouse: '… on main' },
      { what: 'Name a line, a value, or put it on a key', mouse: 'alias · let · bind alt+b =' },
    ],
  },
];

/** On a Mac: its own keys' names, on the caps and in what is done with the mouse. */
const cap = (key: string) => (MAC ? ({ Ctrl: '⌘', Alt: '⌥', Shift: '⇧' }[key] ?? key) : key);
const said = (mouse: string) => (MAC ? mouse.replaceAll('Ctrl', 'Cmd').replaceAll('Alt', 'Option') : mouse);

function Keys(props: { row: Row }) {
  return (
    <span class="hk-keys">
      <Show when={props.row.keys}>
        <For each={props.row.keys}>
          {(combo, i) => (
            <>
              <Show when={i() > 0}>
                <span class="hk-or">{tl('or')}</span>
              </Show>
              <span class="hk-combo">
                <For each={combo}>{(key) => <kbd class="hk-cap">{cap(key)}</kbd>}</For>
              </span>
            </>
          )}
        </For>
      </Show>
      <Show when={props.row.letters}>
        {(l) => (
          <span class="hk-combo">
            <kbd class="hk-cap">{cap(l().mod)}</kbd>
            <span class="hk-plus">+</span>
            <For each={l().list}>
              {(c, i) => (
                <>
                  <Show when={i() > 0}>
                    <span class="hk-slash">/</span>
                  </Show>
                  <kbd class="hk-cap">{c}</kbd>
                </>
              )}
            </For>
          </span>
        )}
      </Show>
      <Show when={props.row.mouse}>{(m) => <span class="hk-mouse">{said(tl(m()))}</span>}</Show>
    </span>
  );
}

export function Help(props: { onClose(): void }) {
  const [query, setQuery] = createSignal('');
  const [section, setSection] = createSignal('all');
  const sections = () => SECTIONS.filter((s) => !s.trading || tradeOn());
  const shown = createMemo(() => {
    const words = query().trim().toLowerCase().split(/\s+/).filter(Boolean);
    // A search finds a row by its words in English and in the page's language.
    const text = (s: string | undefined) => (s ? `${s} ${tl(s)}` : '');
    return sections()
      .filter((s) => section() === 'all' || s.id === section())
      .map((s) => ({
        ...s,
        rows: words.length ? s.rows.filter((r) => words.every((w) => `${text(s.title)} ${text(r.what)} ${text(r.mouse)} ${said(r.mouse ?? '')} ${(r.keys ?? []).flat().join(' ')} ${r.letters ? r.letters.mod + r.letters.list.join('') : ''}`.toLowerCase().includes(w))) : s.rows,
      }))
      .filter((s) => s.rows.length);
  });
  let input!: HTMLInputElement;
  return (
    <Dialog
      class="hk"
      title={tl('Keyboard & mouse')}
      head={<input ref={input} class="q" placeholder={tl('Find a shortcut: undo, magnet, alert…')} value={query()} onInput={(e) => setQuery(e.currentTarget.value)} />}
      focus={() => input}
      onKey={(e) => {
        if (e.key !== '?' || e.target === input) return;
        e.stopPropagation();
        props.onClose();
      }}
      onClose={() => props.onClose()}
    >
      <nav class="hk-sections" aria-label={tl('Sections')}>
        <button classList={{ on: section() === 'all' }} onClick={() => setSection('all')}>
          {tl('All')}
        </button>
        <For each={sections()}>
          {(s) => (
            <button classList={{ on: section() === s.id }} onClick={() => setSection(s.id)}>
              {tl(s.title)}
            </button>
          )}
        </For>
      </nav>
      <div class="hk-body">
        <div class="hk-cols">
          <For each={shown()} fallback={<p class="empty">{tl('Nothing matches “')}{query()}”</p>}>
            {(s) => (
              <section class="hk-section">
                <h3>{tl(s.title)}</h3>
                <For each={s.rows}>
                  {(r) => (
                    <div class="hk-row">
                      <span class="hk-what">{r.what === 'Open' ? tlx('help', 'Open') : tl(r.what)}</span>
                      <Keys row={r} />
                    </div>
                  )}
                </For>
              </section>
            )}
          </For>
        </div>
        {/* The same words as the README's Disclaimer, shortened. */}
        <Show when={!query().trim()}>
          <section class="hk-note">
            <h3>{tl('Disclaimer')}</h3>
            <p>{tl('Stonky is software: a tool that charts market data and works out technical studies from it. It is not a financial adviser, a broker or an exchange, and it never holds your money. Nothing it shows — charts, indicators, signals, alerts, backtests or shared scripts — is advice to buy or sell.')}</p>
            <p>{tl('Market data comes from the exchanges and can be late, incomplete or wrong. Trading, above all with leverage, can lose all you put in. Every trade is your own decision and your own risk: Stonky and its authors are not liable for any loss.')}</p>
            <h3>{tl('Data')}</h3>
            <p>
              {tl('Hyperliquid minute bars from before December 2026:')}{' '}
              <a href="https://huggingface.co/datasets/Hydromancer/hyperliquid-reservoir" target="_blank" rel="noopener">
                Hydromancer Reservoir
              </a>
              , CC BY 4.0.
            </p>
          </section>
        </Show>
      </div>
      <footer>
        <span>
          <kbd class="hk-cap">{tl('key')}</kbd> {tl('on the keyboard')} · <span class="hk-mouse">{tl('mouse')}</span> {tl('with the pointer')}
        </span>
        <span>
          <kbd class="hk-cap">?</kbd> {tl('opens this anywhere')}
        </span>
      </footer>
    </Dialog>
  );
}
