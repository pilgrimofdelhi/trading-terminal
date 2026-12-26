/**
 * Company announcements filed with NSE (bins/server filings.rs): the linked
 * chart's stock's whole list, every company's of the last days, or those of
 * the holdings kept in this browser (lib/holdings), each with its kind (an
 * order won, results, a board meeting…), the company's summary and the filing
 * itself. A company's name opens its chart.
 */
import { httpsLink } from '../lib/safe-link';
import { createMemo, createResource, For, Show } from 'solid-js';
import { Segmented } from '../components/controls';
import { loadHoldings, marketOfHolding } from '../lib/holdings';
import { authHeaders } from '../lib/owner';
import { symbolOf, stockExchange } from '../lib/markets';
import type { FilingsPanelState } from '../workspace/model';
import { marketOf, patchPanel, setLinkMarket, setPanelMarket, targetChart } from '../workspace/store';
import { tl } from '../lib/i18n';

export interface Filing {
  symbol: string;
  /** `NSE` or `BSE`. */
  exchange?: string;
  /** The stock as the page names it, where it is listed here. */
  market?: string | null;
  company: string;
  at: number;
  subject: string;
  text: string;
  link: string | null;
  category: string;
  /** Where it was read when not from the exchange itself: `screener` (screener.in). */
  source?: string;
}

/** Where the server reads announcements from now. */
interface Sources {
  nse_refusing?: boolean;
  bse_refusing?: boolean;
  screener_followed?: number;
  /** The exchanges' RSS feeds look whole: no long error, items on a trading day. */
  nse_rss_ok?: boolean;
  bse_rss_ok?: boolean;
}

export const FILING_KINDS: { id: string; label: string }[] = [
  { id: 'all', label: 'All' },
  { id: 'order', label: 'Orders' },
  { id: 'results', label: 'Results' },
  { id: 'board', label: 'Board' },
  { id: 'dividend', label: 'Dividend' },
  { id: 'bonus', label: 'Bonus/Split' },
  { id: 'rating', label: 'Rating' },
  { id: 'deal', label: 'Deals' },
  { id: 'fundraise', label: 'Fundraise' },
  { id: 'insider', label: 'Insider' },
  { id: 'meeting', label: 'Meetings' },
  { id: 'agm', label: 'AGM' },
  { id: 'other', label: 'Other' },
];
const KIND_NAME = new Map(FILING_KINDS.map((k) => [k.id, k.label]));

/** What an exchange that did not answer said, by the answer it came with: each panel shows its own answer's. */
const notesOf = new WeakMap<Filing[], string[]>();
const sourcesOf = new WeakMap<Filing[], Sources>();

async function ask(url: string): Promise<Filing[]> {
  // As this browser: the owner's list carries screener.in's items and follows the holdings (the server's own rule).
  const res = await fetch(url, { headers: authHeaders() });
  const body = (await res.json()) as { filings?: Filing[]; notes?: string[]; sources?: Sources; error?: string };
  if (!res.ok || !body.filings) throw new Error(body.error || `the server answered ${res.status}`);
  // An exchange's or screener.in's link reaches an href: https alone (lib/safe-link).
  for (const f of body.filings) f.link = httpsLink(f.link);
  notesOf.set(body.filings, body.notes ?? []);
  sourcesOf.set(body.filings, body.sources ?? {});
  return body.filings;
}

/** Which exchanges turn the server away and whether a feed has gaps, in words; null while all is well. */
export function refusingNote(s: Sources | undefined): string | null {
  if (!s) return null;
  const gap = s.nse_rss_ok === false || s.bse_rss_ok === false ? ' An exchange feed is failing or empty today: there may be gaps.' : '';
  if (!s.nse_refusing && !s.bse_refusing) return gap.trim() || null;
  const who = s.nse_refusing && s.bse_refusing ? 'The exchanges are' : s.nse_refusing ? 'NSE is' : 'BSE is';
  return `${who} refusing the server; announcements come from their RSS feeds and screener.in for followed stocks${s.screener_followed ? ` (${s.screener_followed})` : ''}.${gap}`;
}

/** The filing's stock: as the server placed it, else (an NSE filing) by its ticker. */
const marketOfFiling = (f: Filing) => f.market ?? (f.exchange === 'BSE' ? null : marketOfHolding(f.symbol.toUpperCase()));

export function FilingsPanel(props: { panel: FilingsPanelState }) {
  const stock = () => {
    const m = marketOf(props.panel);
    return stockExchange(m) ? m : null;
  };
  const [list] = createResource(
    () => [props.panel.scope, props.panel.scope === 'stock' ? stock() : null] as const,
    ([scope, market]) => {
      if (scope === 'stock') return market ? ask(`/api/filings?market=${encodeURIComponent(market)}`) : Promise.resolve([] as Filing[]);
      if (scope !== 'holdings') return ask('/api/filings?days=7');
      // The holdings are kept in this browser: the server follows them on screener.in while the exchanges refuse it.
      const held = [...new Set(loadHoldings().map((h) => marketOfHolding(h.instrument)))].slice(0, 100);
      return ask(`/api/filings?days=30${held.length ? `&follow=${encodeURIComponent(held.join(','))}` : ''}`);
    },
  );
  const failed = () => (list.error ? String((list.error as Error)?.message ?? list.error) : null);
  const got = () => (list.error ? undefined : list());
  const shown = createMemo(() => {
    let rows = got() ?? [];
    if (props.panel.scope === 'holdings') {
      const held = new Set(loadHoldings().map((h) => marketOfHolding(h.instrument)));
      rows = rows.filter((f) => {
        const m = marketOfFiling(f);
        return m !== null && held.has(m);
      });
    }
    const kind = props.panel.category;
    return kind === 'all' ? rows : rows.filter((f) => f.category === kind);
  });
  const counts = createMemo(() => {
    const out = new Map<string, number>();
    for (const f of got() ?? []) out.set(f.category, (out.get(f.category) ?? 0) + 1);
    return out;
  });
  const when = (at: number) => new Date(at).toLocaleString('en-IN', { day: 'numeric', month: 'short', year: '2-digit', hour: '2-digit', minute: '2-digit', hour12: false, timeZone: 'Asia/Kolkata' });
  const open = (market: string) => {
    if (props.panel.link) return setLinkMarket(props.panel.link, market);
    const chart = targetChart();
    if (chart) setPanelMarket(chart.id, market);
  };

  return (
    <div class="panelcol fl">
      <div class="toolbar">
        <Segmented
          items={[
            { id: 'stock', label: tl('This stock'), tip: 'Show every NSE and BSE announcement for the linked chart’s stock' },
            { id: 'all', label: tl('All stocks'), tip: 'Show every company’s announcements from the last 7 days (5 days on BSE)' },
            { id: 'holdings', label: tl('My holdings'), tip: 'Show the last 30 days of announcements for the stocks in your Holdings panel' },
          ]}
          value={props.panel.scope}
          onChange={(scope) => patchPanel(props.panel.id, { scope })}
        />
        <select
          class="sc-pick fl-pick"
          aria-label={tl('Kind of announcement')}
          data-tip="Choose the type of announcement to show"
          value={props.panel.category}
          onChange={(e) => patchPanel(props.panel.id, { category: e.currentTarget.value })}
        >
          <For each={FILING_KINDS}>
            {(k) => (
              <option value={k.id}>
                {tl(k.label)}
                {k.id !== 'all' && counts().get(k.id) ? ` (${counts().get(k.id)})` : ''}
              </option>
            )}
          </For>
        </select>
        <span class="spacer" />
        {/* Where the announcements come from, on hover only, so a picture of the panel leaves it out. */}
        <Show when={refusingNote(sourcesOf.get(got() ?? []))}>
          {(note) => (
            <span class="fl-src dim" tabindex="0" role="img" aria-label={note()} data-tip={note()}>
              ⓘ
            </span>
          )}
        </Show>
        <Show when={props.panel.scope === 'stock' && stock()}>{(m) => <span class="sc-asof">{symbolOf(m())}</span>}</Show>
      </div>
      <Show when={props.panel.scope === 'stock' && (notesOf.get(got() ?? []) ?? []).length}>
        <p class="sc-about warn">{tl('Showing what the other exchange has:')} {(notesOf.get(got()!) ?? []).join('; ')}</p>
      </Show>
      <div class="sc-list">
        <Show when={!(props.panel.scope === 'stock' && !stock())} fallback={<div class="empty">{tl('Open an NSE or BSE stock on the linked chart to see its announcements.')}</div>}>
          <Show when={!failed()} fallback={<div class="empty warn">{tl('Announcements not loaded:')} {failed()}</div>}>
            <Show when={got()} fallback={<div class="empty">{tl('Reading the announcements')}</div>}>
              <For each={shown()} fallback={<div class="empty">{tl('No announcements of this kind.')}</div>}>
                {(f) => (
                  <article class="fl-item" classList={{ order: f.category === 'order' }}>
                    <header>
                      <span class="num dim">{when(f.at)}</span>
                      <Show when={props.panel.scope !== 'stock'}>
                        <button class="fl-sym" data-tip={f.company} disabled={!marketOfFiling(f)} onClick={() => marketOfFiling(f) && open(marketOfFiling(f)!)}>
                          {marketOfFiling(f) ? symbolOf(marketOfFiling(f)!) : f.company}
                        </button>
                      </Show>
                      <span class={`fl-tag ${f.category}`}>{tl(KIND_NAME.get(f.category) ?? 'Other')}</span>
                      <Show when={f.exchange}>{(x) => <span class="dim fl-exch">{x()}</span>}</Show>
                      <Show when={f.source === 'screener'}>
                        <span class="dim fl-exch" data-tip="From the company’s page on screener.in">screener.in</span>
                      </Show>
                      <Show when={f.link}>
                        {(href) => (
                          <a class="fl-pdf" href={href()} target="_blank" rel="noopener" data-tip="Open the original filing on the exchange’s site">
                            PDF ↗
                          </a>
                        )}
                      </Show>
                    </header>
                    <b class="fl-subject">{f.subject}</b>
                    <Show when={f.text}>
                      <p class="fl-text">{f.text}</p>
                    </Show>
                  </article>
                )}
              </For>
            </Show>
          </Show>
        </Show>
      </div>
    </div>
  );
}
