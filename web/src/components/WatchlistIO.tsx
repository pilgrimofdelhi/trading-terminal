/**
 * A watchlist in and out (lib/watch-io): pasted or read from a file —
 * TradingView's lists, a CSV of ours or a broker's, a plain list of tickers —
 * into the list a panel shows or a new one; and out as TradingView's text,
 * copied or saved, or as CSV. Every symbol is matched against the catalogue
 * before anything changes, and what did not match is listed.
 */
import { createMemo, createSignal, For, Show } from 'solid-js';
import { catalog } from '../lib/api';
import { tl, tlf } from '../lib/i18n';
import { symbolOf } from '../lib/markets';
import { toast } from '../lib/toasts';
import { addList } from '../lib/watch-ops';
import { makeResolver, mergeItems, parseWatchText, resolveEntries, toCsv, toTradingView } from '../lib/watch-io';
import { LIST_ITEMS_MAX } from '../lib/watch-store';
import { isSection } from '../lib/watchlist';
import type { WatchlistPanelState } from '../workspace/model';
import { doc, patchPanel, patchWatch } from '../workspace/store';
import { itemsOf, listOf } from '../workspace/watch';
import { listName } from '../workspace/watch-marks';
import { Dialog } from './Dialog';

const slug = (s: string) => s.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '') || 'watchlist';

function download(name: string, text: string, type: string): void {
  const url = URL.createObjectURL(new Blob([text], { type }));
  const a = document.createElement('a');
  a.href = url;
  a.download = name;
  a.click();
  setTimeout(() => URL.revokeObjectURL(url), 1_000);
}

export default function WatchlistIO(props: { mode: 'import' | 'export'; panel: WatchlistPanelState; onClose(): void }) {
  const [mode, setMode] = createSignal(props.mode);
  return (
    <Dialog
      class="wl-io"
      title={tl('Watchlist')}
      head={
        <div class="seg wl-iotabs" role="tablist">
          <button class="tb" role="tab" aria-selected={mode() === 'import'} classList={{ on: mode() === 'import' }} onClick={() => setMode('import')}>
            {tl('Import')}
          </button>
          <button class="tb" role="tab" aria-selected={mode() === 'export'} classList={{ on: mode() === 'export' }} onClick={() => setMode('export')}>
            {tl('Export')}
          </button>
        </div>
      }
      onKey={(e) => e.stopPropagation()}
      onClose={props.onClose}
    >
      <Show when={mode() === 'import'} fallback={<Export panel={props.panel} />}>
        <Import panel={props.panel} onDone={props.onClose} />
      </Show>
    </Dialog>
  );
}

function Import(props: { panel: WatchlistPanelState; onDone(): void }) {
  const [text, setText] = createSignal('');
  const own = () => listOf(props.panel);
  const [into, setInto] = createSignal<'this' | 'new'>(own() ? 'this' : 'new');
  const [name, setName] = createSignal('Imported');
  const [marks, setMarks] = createSignal(true);
  // The catalogue's markets, to match against; read once, outside any Suspense.
  const [known, setKnown] = createSignal<((symbol: string) => string | null) | null>(null);
  const [failed, setFailed] = createSignal(false);
  catalog().then(
    (c) => setKnown(() => makeResolver(c.products.map((p) => ({ market: p.market, name: p.name })))),
    () => setFailed(true),
  );
  const got = createMemo(() => {
    const find = known();
    if (!find || !text().trim()) return null;
    return resolveEntries(parseWatchText(text(), (s) => find(s) !== null), find);
  });
  const read = async (file: File | undefined) => {
    if (!file) return;
    if (file.size > 2_000_000) return toast({ tone: 'warn', title: tl('File too large'), body: tl('A watchlist file is a few kilobytes; this one is over 2 MB.') }, 6000);
    setText(await file.text());
    if (into() === 'new' || !own()) setName(file.name.replace(/\.[a-z]+$/i, '').slice(0, 40) || 'Imported');
  };
  const apply = () => {
    const g = got();
    if (!g || g.matched === 0) return;
    let target: string | null = null;
    let dropped = 0;
    patchWatch((w) => {
      if (into() === 'new' || !own()) {
        target = addList(w, name(), g.items.slice(0, LIST_ITEMS_MAX));
        dropped = Math.max(0, g.items.length - LIST_ITEMS_MAX);
      } else {
        const l = w.lists.find((x) => x.id === own()!.id);
        if (!l) return;
        const merged = mergeItems(l.items, g.items);
        dropped = Math.max(0, merged.length - LIST_ITEMS_MAX);
        l.items = merged.slice(0, LIST_ITEMS_MAX);
        target = l.id;
      }
      if (marks()) {
        Object.assign(w.flags, g.flags);
        Object.assign(w.notes, g.notes);
      }
    });
    if (!target) return toast({ tone: 'warn', title: tl('No room for another list'), body: tl('100 lists at most: delete one first.') }, 6000);
    patchPanel(props.panel.id, { listId: target });
    toast(
      {
        tone: g.unmatched.length || dropped ? 'warn' : 'info',
        title: tlf('{0} symbols imported into {1}', g.matched - dropped, listName(target)),
        body: [g.unmatched.length ? tlf('{0} not found: {1}', g.unmatched.length, g.unmatched.slice(0, 12).join(', ')) : '', dropped ? tlf('{0} did not fit (200 at most)', dropped) : ''].filter(Boolean).join('. ') || tl('Every symbol matched.'),
      },
      9000,
    );
    props.onDone();
  };
  return (
    <div class="wl-iobody">
      <p class="dim">{tl('Paste a TradingView list (###Section and NSE:SYMBOL, by commas or lines), a CSV with a symbol column (ours, Kite’s, Dhan’s), or plain tickers.')}</p>
      <textarea class="wl-iotext" rows={8} placeholder={'###Breakouts,NSE:RELIANCE,NSE:M&M\n###Indices,NSE:NIFTY,BSE:SENSEX'} aria-label={tl('Text to import')} value={text()} onInput={(e) => setText(e.currentTarget.value)} />
      <div class="wl-iorow">
        <label class="tb wl-file">
          {tl('Choose a file…')}
          <input type="file" accept=".txt,.csv,text/plain,text/csv" onChange={(e) => void read(e.currentTarget.files?.[0])} />
        </label>
        <span class="spacer" />
        <label class="wl-radio">
          <input type="radio" name="wl-into" checked={into() === 'this'} disabled={!own()} onChange={() => setInto('this')} />
          {tlf('Into “{0}”', listName(props.panel.listId))}
        </label>
        <label class="wl-radio">
          <input type="radio" name="wl-into" checked={into() === 'new'} onChange={() => setInto('new')} />
          {tl('A new list')}
        </label>
        <Show when={into() === 'new'}>
          <input class="wl-ioname" maxLength={40} value={name()} aria-label={tl('New list name')} onInput={(e) => setName(e.currentTarget.value)} />
        </Show>
      </div>
      <label class="wl-radio">
        <input type="checkbox" checked={marks()} onChange={(e) => setMarks(e.currentTarget.checked)} />
        {tl('Take the flags and notes a CSV has')}
      </label>
      <div class="wl-iostat" role="status">
        <Show when={known()} fallback={<span class="dim">{failed() ? tl('The catalogue did not load: try again in a moment.') : tl('Reading the catalogue…')}</span>}>
          <Show when={got()} fallback={<span class="dim">{tl('Nothing pasted yet.')}</span>}>
            {(g) => (
              <>
                <span>
                  {tlf('{0} symbols matched', g().matched)}
                  <Show when={g().items.some(isSection)}>{tlf(', in {0} sections', g().items.filter(isSection).length)}</Show>
                </span>
                <Show when={g().unmatched.length}>
                  <span class="wl-unmatched">
                    {tlf('{0} not found:', g().unmatched.length)} <For each={g().unmatched.slice(0, 40)}>{(u) => <code>{u}</code>}</For>
                    <Show when={g().unmatched.length > 40}>…</Show>
                  </span>
                </Show>
              </>
            )}
          </Show>
        </Show>
      </div>
      <div class="wl-iorow">
        <span class="spacer" />
        <button class="tb on" disabled={!got()?.matched} onClick={apply}>
          {tl('Import')}
        </button>
      </div>
    </div>
  );
}

function Export(props: { panel: WatchlistPanelState }) {
  const items = () => itemsOf(props.panel);
  const ticker = (m: string) => symbolOf(m);
  const tv = () => toTradingView(items(), ticker);
  const csv = () => toCsv(items(), doc.watch.flags, doc.watch.notes, ticker);
  const file = () => slug(listName(props.panel.listId));
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(tv());
      toast({ tone: 'info', title: tl('Copied for TradingView'), body: tl('In TradingView: the watchlist menu → Import list… takes a file; or paste into a new list.') }, 6000);
    } catch {
      toast({ tone: 'warn', title: tl('Could not copy'), body: tl('The browser did not allow the clipboard.') }, 6000);
    }
  };
  return (
    <div class="wl-iobody">
      <p class="dim">{tlf('“{0}”: {1} symbols. TradingView’s form keeps the sections; the CSV keeps flags and notes too.', listName(props.panel.listId), items().filter((m) => !isSection(m)).length)}</p>
      <textarea class="wl-iotext" rows={8} readOnly aria-label={tl('TradingView text')} value={tv()} />
      <div class="wl-iorow">
        <button class="tb on" onClick={() => void copy()}>
          {tl('Copy TradingView text')}
        </button>
        <button class="tb" onClick={() => download(`${file()}.txt`, tv(), 'text/plain')}>
          {tl('Download .txt')}
        </button>
        <button class="tb" onClick={() => download(`${file()}.csv`, csv(), 'text/csv')}>
          {tl('Download CSV')}
        </button>
      </div>
    </div>
  );
}
