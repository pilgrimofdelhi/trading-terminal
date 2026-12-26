/**
 * The indicators: a search, and down the side what to look through — Stonky's
 * built-ins, whole or by what they are for, the starred, the last added and what
 * is on this chart; the Community's public Frost Scripts under their authors'
 * usernames; and the reader's own. A search looks through all of it, and each
 * side says how many it has. A click adds one with its usual settings and leaves
 * the list open for the next; one already on the chart opens its settings. A
 * study's identity is its parameters, so another of the same takes other ones.
 */
import { createEffect, createMemo, createResource, createSignal, For, onMount, Show } from 'solid-js';
import { setOverlay, setStudyEditing } from '../app/ui';
import { studyCatalog } from '../engine/client';
import { api, errorText } from '../lib/api';
import { favourites, loadFavourites, toggleFavourite } from '../lib/favourites';
import { community, communityError, formulaDefinition, formulas, isFormulaKind, isOurs, kindOf, loadCommunity, setEditing } from '../lib/formulas';
import { Icon, type IconName } from '../lib/icons';
import { session } from '../lib/owner';
import { readPref, recentOf, usedNow, writePref } from '../lib/prefs';
import { anotherId, CATEGORIES, type Category, entries, instanceLabel, savedDefault, searchEntries, startingStyles, startingValues, studyId, type Entry } from '../lib/study-schema';
import { BUILT_IN, builtIn } from '../lib/formula-sources';
import { INFO_BOX, infoSet, infoShown, splitList, withLayer, type StudyStyles } from '../lib/study-style';
import { toast } from '../lib/toasts';
import type { ChartPanelState } from '../workspace/model';
import { stockExchange } from '../lib/markets';
import { doc, marketOf, patchPanel } from '../workspace/store';
import { tl, tlf } from '../lib/i18n';
import { Dialog, SearchHead } from './Dialog';
import { SideTabs } from './SettingsShell';

/** What the engine keeps of a chart's list (`parse_studies`). */
const MOST_STUDIES = 12;

type Tab = 'built-in' | 'favourites' | 'recent' | 'chart' | 'community' | 'mine' | Category;
const LABELS: Partial<Record<Tab, string>> = { 'built-in': 'All', favourites: 'Favourites', recent: 'Recent', chart: 'On chart', community: 'Community', mine: 'My scripts' };
const ICONS: Record<Tab, IconName> = {
  'built-in': 'indicators',
  favourites: 'star',
  recent: 'reset',
  chart: 'check',
  'Frost Script': 'ice',
  'Trend and averages': 'trendline',
  VWAP: 'avwap',
  Momentum: 'linechart',
  Volatility: 'channel',
  'Levels and structure': 'horizontal',
  'Flow and positioning': 'footprint',
  'Time and cycles': 'calendar',
  'Built in': 'candles',
  community: 'ice',
  mine: 'user',
};
const RECENT = 'recentIndicators';
/** A row: an entry, with its author's username for one from the Community, or whether one's own is public. */
type Listed = Entry & { by?: string; tag?: 'public' | 'private' };

/** The stock's info box, listed as the built-in layers are: one to a chart, added, hidden and taken off. */
const INFO_ENTRY: Listed = (() => {
  const layer = {
    id: INFO_BOX,
    name: 'Info box',
    short: 'Info box',
    category: 'Built in' as const,
    keywords: 'stock facts circuit rs rvol relative volume delivery adr atr smoothness smooth choppy choppiness 52 week market cap sector pe promoters results mtf',
    about: 'The stock’s facts in a box on the chart: market cap, circuit band, RS rating, relative volume, delivery, ADR, ATR, Smoothness (does this timeframe grind or whip up and down), 52-week range, trend, P/E, results and sector. For NSE and BSE stocks; on an index or a coin, once turned on, Smoothness alone. Its settings choose the rows.',
    candles: false,
    inputs: [],
    plots: [],
  };
  return { ...layer, where: 'on price', layer };
})();

export function IndicatorPicker(props: { panel: ChartPanelState; onClose(): void }) {
  const [query, setQuery] = createSignal('');
  const [cur, setCur] = createSignal(0);
  const [defs] = createResource(() => studyCatalog());
  // The whole list, the Community or the reader's own: whichever was last open, in this browser.
  const [tab, setTab] = createSignal<Tab>((['community', 'mine'] as const).find((t) => t === readPref('pickerTab')) ?? 'built-in');
  /** A side picked while a search is on narrows it; a search begun looks through everything. */
  const [narrowed, setNarrowed] = createSignal(false);
  const [recent, setRecent] = createSignal(recentOf(RECENT));
  let input!: HTMLInputElement;
  let list!: HTMLDivElement;
  onMount(() => {
    input.focus();
    void loadFavourites();
    void loadCommunity();
  });
  const choose = (t: Tab) => {
    setTab(t);
    setNarrowed(!!q());
    writePref('pickerTab', t);
    setCur(0);
    list.scrollTop = 0;
    input.focus();
  };

  const active = () => splitList(props.panel.studies);
  const stock = () => stockExchange(marketOf(props.panel)) !== null;
  const hidden = () => [...splitList(props.panel.hidden), ...(infoShown(props.panel, stock()) ? [] : [INFO_BOX])];
  const removed = () => splitList(props.panel.removed);
  const on = (kind: string) => active().filter((id) => id.split(':')[0] === kind);
  /** Stonky's own scripts, listed and starred as the indicators they sit beside: no author's mark, nothing to copy. */
  const ours = Object.entries(BUILT_IN).map(([id, b]): Listed => ({ id: `fx-${id}`, name: b.name, short: b.name, category: b.category ?? 'Flow and positioning', keywords: b.keywords, about: b.about, where: b.where, def: { kind: `fx-${id}`, short: b.name, group: 'formula', params: [] } }));
  const builtins = createMemo(() => [...(defs.state === 'ready' ? entries(defs()!) : []).filter((e) => !(props.panel.tpo && e.layer?.candles)), ...(defs.state === 'ready' ? [INFO_ENTRY, ...ours] : [])]);
  /** The reader's own scripts: added as any indicator is, with the settings they write. */
  const mine = createMemo(() =>
    formulas().map((f): Listed => {
      const kind = kindOf(f);
      // One the moderator removed is listed, to open and delete, and not added.
      const about = f.removed
        ? `${tl('Removed by the moderator')}${f.why ? `: ${f.why}` : ''}.`
        : f.about
          ? `${f.public ? 'Public' : 'Private'}: ${f.about.replace(/\s+/g, ' ')}`
          : tl(f.public ? 'Your Frost Script, public: in the Community under your username. Edit opens it.' : 'Your Frost Script, private: yours alone. Edit opens it.');
      return {
        id: kind,
        name: f.name,
        short: f.name,
        category: 'Frost Script',
        keywords: 'frost script custom own formula code mine',
        about,
        where: f.removed ? 'removed' : '',
        def: f.removed ? undefined : { kind, short: f.name, group: 'price', params: [] },
        tag: f.removed ? undefined : f.public ? 'public' : 'private',
      };
    }),
  );
  const own = createMemo(() => new Set(formulas().map((f) => f.id)));
  /** Everyone's public scripts, by their authors' usernames. */
  const shared = createMemo(() =>
    (community() ?? []).map((s): Listed => {
      const kind = `fx-${s.id}`;
      const about = `@${s.username}: ${s.about.replace(/\s+/g, ' ')}${s.more ? '…' : ''}`;
      return { id: kind, name: s.name, short: s.name, category: 'Frost Script', keywords: `${s.username} @${s.username} frost script community ${s.about}`, about, where: '', def: { kind, short: s.name, group: 'price', params: [] }, by: s.username };
    }),
  );
  const write = (id?: string) => {
    props.onClose();
    setEditing({ id, panelId: props.panel.id });
  };
  /** Someone's public script, as a copy of one's own in the editor: to read, or to change. */
  const copy = async (e: Listed) => {
    try {
      const id = e.id.slice(3);
      const s = id.includes('.') ? builtIn(id) : await api.communityScript(id);
      props.onClose();
      setEditing({ seed: { name: `My ${s.name}`.slice(0, 40), source: s.source }, panelId: props.panel.id });
    } catch (err) {
      toast({ tone: 'warn', title: 'Not opened', body: errorText(err) });
    }
  };

  const q = () => query().trim();
  // Each its own memo, so a star redraws its own section and the list stays where it is scrolled to.
  const filed = createMemo(() =>
    CATEGORIES.filter((c) => c !== 'Frost Script')
      .map((title): { title: string; items: Listed[] } => ({ title, items: builtins().filter((e) => e.category === title) }))
      .filter((s) => s.items.length > 0),
  );
  const starred = createMemo(() => ({ title: 'Favourites', items: favourites().flatMap((id) => builtins().filter((e) => e.id === id)) }));
  const search = createMemo(() => ({ built: searchEntries(builtins(), q()), community: searchEntries(shared(), q()), mine: searchEntries(mine(), q()) }));
  const everything = () => [...builtins(), ...shared(), ...mine().filter((m) => !shared().some((s) => s.id === m.id))];
  const here = (e: Listed) => (e.layer ? !hidden().includes(e.id) && !removed().includes(e.id) : on(e.id).length > 0);
  /** What a side holds, the search's matches of it while one is on. */
  const held = (t: Tab): Listed[] => {
    const s = search();
    const found = (list: Listed[]) => (q() ? searchEntries(list, q()) : list);
    switch (t) {
      case 'built-in':
        return s.built;
      case 'community':
        return s.community;
      case 'mine':
        return s.mine;
      case 'favourites':
        return found(starred().items);
      case 'recent':
        return found(recent().flatMap((id) => everything().find((e) => e.id === id) ?? []));
      case 'chart':
        return found(everything().filter(here));
      default:
        return s.built.filter((e) => e.category === t);
    }
  };
  const SIDES: Tab[] = ['built-in', 'favourites', 'recent', 'chart'];
  const sides = createMemo(() => [
    ...SIDES.map((id) => ({ id, head: undefined as string | undefined })),
    ...filed().map((f, i) => ({ id: f.title as Tab, head: i === 0 ? tl('By kind') : undefined })),
    { id: 'community' as Tab, head: 'Frost Script' },
    { id: 'mine' as Tab, head: undefined },
  ]);
  /** The side showing: all of it while a search looks through everything. */
  const view = (): Tab => (q() && !narrowed() ? 'built-in' : tab());
  /** What shows, in order: a search's matches alone, or the side's sections. */
  const sections = createMemo((): { title: string; items: Listed[]; showcase?: boolean }[] => {
    const t = view();
    if (q() && !narrowed()) {
      const s = search();
      return [
        { title: '', items: s.built },
        { title: 'Community', items: s.community },
        { title: 'My scripts', items: s.mine },
      ].filter((x) => x.items.length);
    }
    if (t === 'built-in' && !q()) return [starred(), ...filed()];
    if (t === 'community' && !q()) return shared().length > 0 ? [{ title: 'The last changed first', items: shared(), showcase: true }] : [];
    const items = held(t);
    return items.length ? [{ title: '', items }] : [];
  });
  const flat = createMemo(() => sections().flatMap((s) => s.items));
  const current = () => flat()[cur()];
  createEffect(() => {
    if (!query().trim()) setNarrowed(false);
    void view();
    setCur(0);
  });
  /** What the footer says with nothing highlighted. */
  const blurb = () =>
    view() === 'community'
      ? 'Frost Scripts their authors made public, under their usernames. Read one’s source before you trade on it.'
      : view() === 'mine'
        ? 'Your own Frost Scripts. Each is private until you make it public in the editor.'
        : defs.loading
          ? 'Loading…'
          : '';

  const settings = (id: string) => {
    props.onClose();
    setStudyEditing({ panelId: props.panel.id, id });
  };
  const used = (id: string) => {
    usedNow(RECENT, id);
    // The list under the pointer keeps its order while it is the one showing.
    if (view() !== 'recent') setRecent(recentOf(RECENT));
  };
  const add = (id: string, studyStyles?: StudyStyles): boolean => {
    if (active().length >= MOST_STUDIES) {
      toast({ tone: 'warn', title: tlf('A chart holds {0} indicators', MOST_STUDIES), body: 'Remove one from the chart’s legend first.' });
      return false;
    }
    patchPanel(props.panel.id, { studies: [...active(), id].join(','), ...(studyStyles && { studyStyles }) });
    used(id.split(':')[0]!);
    return true;
  };
  /** One more on the chart, with what was saved as its default or its usual inputs; `another` beside one there already. */
  const addFresh = async (e: Entry, another: boolean): Promise<string | null> => {
    const saved = e.def && savedDefault(doc.studyDefaults, e.def.kind);
    // A script's inputs are its own to read: the picker's row names none.
    // Another beside it reads them too, to set one otherwise.
    const def = (saved || another) && isFormulaKind(e.def!.kind) ? ((await formulaDefinition(e.def!.kind)) ?? e.def) : e.def;
    if (!def) return null;
    const start = startingValues(def, saved ?? null);
    const id = another ? anotherId(def, active(), start) : studyId(def, start);
    return id && add(id, saved ? startingStyles(props.panel.studyStyles, def.kind, id, saved) : undefined) ? id : null;
  };
  const toggleLayer = (id: string) => id === INFO_BOX ? patchPanel(props.panel.id, infoSet(!infoShown(props.panel, stock()), stock())) : patchPanel(props.panel.id, { hidden: hidden().includes(id) ? hidden().filter((h) => h !== id).join(',') : [...hidden(), id].join(',') });

  /** A click on a row, or Enter on the one highlighted. */
  const pick = (e: Entry | undefined) => {
    if (!e) return;
    if (e.layer) {
      if (removed().includes(e.id)) {
        patchPanel(props.panel.id, { ...withLayer(props.panel, e.id), ...(e.id === INFO_BOX && infoSet(true, stock())) });
        used(e.id);
      }
      else if (hidden().includes(e.id)) toggleLayer(e.id);
      else settings(e.id);
    } else if (on(e.id).length > 0) settings(on(e.id).at(-1)!);
    else if (e.def) void addFresh(e, false);
    input.select();
  };
  const another = (e: Entry) => void addFresh(e, true).then((id) => id && settings(id));
  const move = (by: number) => {
    setCur(Math.max(0, Math.min(flat().length - 1, cur() + by)));
    queueMicrotask(() => list.querySelector('.ind.cur')?.scrollIntoView({ block: 'nearest' }));
  };

  const Row = (p: { entry: Listed; index: number }) => {
    const e = p.entry;
    const shown = () => (e.layer ? !hidden().includes(e.id) : on(e.id).length > 0);
    const starred = () => favourites().includes(e.id);
    return (
      <div class="ind" classList={{ cur: cur() === p.index, on: shown() }} role="option" aria-selected={cur() === p.index} onPointerMove={() => setCur(p.index)} onPointerDown={() => setCur(p.index)} onClick={() => pick(e)}>
        <button
          class="star"
          classList={{ on: starred(), none: isFormulaKind(e.id) && !isOurs(e.id) }}
          disabled={isFormulaKind(e.id) && !isOurs(e.id)}
          aria-pressed={starred()}
          aria-label={starred() ? tlf('Take {0} out of your favourites', e.name) : tlf('Add {0} to your favourites', e.name)}
          data-tip={starred() ? 'In your favourites' : 'Add to your favourites'}
          onClick={(ev) => {
            ev.stopPropagation();
            toggleFavourite(e.id);
            input.focus();
          }}
        >
          <Icon name="star" size={15} fill={starred()} />
        </button>
        <span class="iname">{e.name}</span>
        <Show when={e.by}>
          <span class="iby">{tl('by @')}{e.by}</span>
        </Show>
        <Show when={e.tag}>
          <span class="itag" classList={{ public: e.tag === 'public' }} data-tip={e.tag === 'public' ? 'Listed in the Community' : 'Yours alone: not in the Community'}>
            {e.tag}
          </span>
        </Show>
        <Show when={isFormulaKind(e.id) && own().has(e.id.slice(3))}>
          <button
            class="inst"
            data-tip="Open it in the editor"
            onClick={(ev) => {
              ev.stopPropagation();
              write(e.id.slice(3));
            }}
          >
            {tl('Edit')}
          </button>
        </Show>
        <Show when={e.by && !own().has(e.id.slice(3))}>
          <button
            class="inst"
            data-tip="Open a copy of your own in the editor, to read or change"
            onClick={(ev) => {
              ev.stopPropagation();
              void copy(e);
            }}
          >
            {tl('Copy')}
          </button>
        </Show>
        <Show when={e.short !== e.name}>
          <span class="ishort">{e.short}</span>
        </Show>
        <span class="spacer" />
        {/* A script the moderator removed says so, on the chart or not. */}
        <Show when={!shown() || e.where === 'removed'}>
          <span class="where">{e.layer && !removed().includes(e.id) ? tl('hidden') : e.where}</span>
        </Show>
        <Show
          when={e.layer}
          fallback={
            <For each={on(e.id)}>
              {(id, i) => (
                <button
                  class="inst"
                  data-tip="On this chart: open its settings"
                  onClick={(ev) => {
                    ev.stopPropagation();
                    settings(id);
                  }}
                >
                  <Icon name="check" size={13} stroke={2.4} />
                  {/* Two alike in name are told apart by their place. */}
                  {instanceLabel(id)}
                  {instanceLabel(id) === 'On chart' && on(e.id).length > 1 ? ` ${i() + 1}` : ''}
                  <Icon name="settings" size={13} />
                </button>
              )}
            </For>
          }
        >
          <Show when={shown()}>
            <button
              class="inst"
              data-tip="On this chart: open its settings"
              onClick={(ev) => {
                ev.stopPropagation();
                settings(e.id);
              }}
            >
              <Icon name="check" size={13} stroke={2.4} />
              {tl('On chart')}
              <Icon name="settings" size={13} />
            </button>
          </Show>
        </Show>
        {/* A script's settings are read when it is added: another is offered, and set otherwise then. */}
        <Show when={e.layer ? removed().includes(e.id) : on(e.id).length === 0 || isFormulaKind(e.id) || (e.def && anotherId(e.def, active()))}>
          <button
            class="iadd"
            aria-label={on(e.id).length > 0 ? tlf('Add another {0}', e.short) : `Add ${e.short}`}
            data-tip={on(e.id).length > 0 ? 'Add another, with other settings' : 'Add to the chart'}
            onClick={(ev) => {
              ev.stopPropagation();
              if (on(e.id).length > 0) another(e);
              else pick(e);
            }}
          >
            <Icon name="plus" size={16} />
          </button>
        </Show>
      </div>
    );
  };

  const name = (t: Tab) => tl(t === 'built-in' ? 'Built-in' : (LABELS[t] ?? t));
  /** A side with nothing to show: what it would hold, and where a search matches instead. */
  const Empty = () => {
    const elsewhere = () => (['built-in', 'community', 'mine'] as const).filter((t) => t !== view() && held(t).length > 0);
    const none = () =>
      ({ favourites: 'Star an indicator to keep it here', recent: 'The indicators you add are kept here, the last one first.', chart: 'Nothing on this chart yet.' })[view() as string];
    return (
      <div class="empty ind-empty">
        <Show
          when={q()}
          fallback={
            <Show
              when={view() === 'community'}
              fallback={
                <Show when={!none()} fallback={<p>{tl(none())}</p>}>
                <Show when={session()} fallback={<SignIn text="Sign in with Telegram to write Frost Scripts of your own, and to make them public." />}>
                  <p>{tl('None yet. Write one with New Frost Script below, or open a copy of a built-in’s or a Community script’s.')}</p>
                </Show>
                </Show>
              }
            >
              <Show when={!communityError()} fallback={<p class="warn">{tl('▲ The Community did not load:')} {communityError()}</p>}>
                <p>{community() ? tl('No public scripts yet. Make one of yours public in the editor, and it is listed here under your username.') : tl('Loading the Community…')}</p>
                {/* The showcase is never empty: Stonky's own scripts are there, drawn live. */}
                <a class="ind-hint" href="/community.html" target="_blank" rel="noopener">
                  {tl('The showcase, with Stonky\'s own scripts ↗')}
                </a>
              </Show>
            </Show>
          }
        >
          <p>
            {narrowed() ? `${tl('Nothing in')} ${name(view())} ${tl('matches “')}` : tl('Nothing matches “')}{q()}”.
          </p>
          <For each={elsewhere()}>
            {(t) => (
              <button class="ind-hint" onClick={() => choose(t)}>
                {name(t)} {tl('has')} {held(t).length} →
              </button>
            )}
          </For>
        </Show>
      </div>
    );
  };
  const SignIn = (p: { text: string }) => (
    <>
      <p>{p.text}</p>
      <button
        class="dbtn"
        onClick={() => {
          props.onClose();
          setOverlay({ kind: 'settings' });
        }}
      >
        {tl('Sign in')}
      </button>
    </>
  );

  return (
    <Dialog
      class="picker"
      label={tl('Indicators')}
      head={<SearchHead ref={(el) => (input = el)} value={query()} label={tl('Search indicators')} onInput={setQuery} />}
      focus={false}
      onKey={(e) => {
        if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
          e.preventDefault();
          move(e.key === 'ArrowDown' ? 1 : -1);
        } else if (e.key === 'Enter' && !(e.target as Element).closest('button')) {
          e.preventDefault();
          pick(current());
        }
      }}
      onClose={() => props.onClose()}
    >
      <div class="set">
        <SideTabs label={tl('Which indicators')} items={sides().map((t) => ({ id: t.id, label: tl(LABELS[t.id] ?? t.id), icon: ICONS[t.id], head: t.head, n: q() ? held(t.id).length : t.id === 'chart' ? held('chart').length : undefined }))} value={view()} onChange={choose} />
      <div class="list" ref={list} role="listbox">
        <Show when={view() !== 'built-in' || defs.state !== 'errored'} fallback={<div class="empty warn">▲ {errorText(defs.error)}</div>}>
          <Show when={flat().length > 0 || (!q() && view() === 'built-in')} fallback={<Empty />}>
            <For each={sections()}>
              {(section, s) => (
                <>
                  <Show when={tl(section.title)}>
                    <div class="ind-head">
                      <span>{tl(section.title)}</span>
                      <Show when={section.showcase}>
                        <a class="ind-hint" href="/community.html" target="_blank" rel="noopener" data-tip="Every public script, with its description and source, on a page of its own to share">
                          {tl('The showcase ↗')}
                        </a>
                      </Show>
                      <Show when={section.title === 'Favourites' && !session() && favourites().length > 0}>
                        <button
                          class="ind-hint"
                          data-tip="Without signing in, your favourites stay in this browser. Sign in with Telegram and they follow you to every device"
                          onClick={() => {
                            props.onClose();
                            setOverlay({ kind: 'settings' });
                          }}
                        >
                          {tl('This browser only · sign in to keep them')}
                        </button>
                      </Show>
                    </div>
                  </Show>
                  <Show when={section.title === 'Favourites' && section.items.length === 0}>
                    <div class="ind-none">
                      <Icon name="star" size={11} /> {tl('Star an indicator to keep it here')}
                    </div>
                  </Show>
                  <For each={section.items}>{(entry, i) => <Row entry={entry} index={sections().slice(0, s()).reduce((n, x) => n + x.items.length, 0) + i()} />}</For>
                </>
              )}
            </For>
          </Show>
        </Show>
      </div>
      </div>
      <footer class="ind-about">
        <span>{tl(current()?.about) ?? blurb()}</span>
        <button class="btn fx-write" data-tip="An indicator of your own, in a few lines of Frost Script" onClick={() => write()}>
          <Icon name="ice" size={14} /> {tl('New Frost Script')}
        </button>
      </footer>
    </Dialog>
  );
}
