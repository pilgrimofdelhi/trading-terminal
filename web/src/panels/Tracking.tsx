/**
 * Edge Lab → Tracking: the owner's main setup followed on paper, on days to
 * come. Start with the rules in plain words; then what it holds, what comes
 * tomorrow, what it sold and why, and its line beside the others'. The server
 * writes a day each evening; nothing here buys, sells or advises. Words and
 * shapes: lib/tracking.
 */
import { ask } from '../lib/ask';
import { createEffect, createSignal, For, on, onCleanup, onMount, Show } from 'solid-js';
import { tl, tlf } from '../lib/i18n';
import { dayWords } from '../lib/studies';
import { type Loaded, nextLoad, troubleOfLoad, valueOf } from '../lib/trade';
import { signedPct } from '../lib/trade-analytics';
import { type DoneRow, facts, headline, needWords, type NextRow, noteWords, type OpenRow, pathsOf, PLACES, rs, RULES, type Track, trackApi, type Tracks, WHY } from '../lib/tracking';
import { trackFileName, trackText } from '../lib/tracking-export';
import { everyVisible } from '../lib/visible-poll';
import { say } from './exit-test-bits';
import { type Col, Fold, saveText, Table } from './study-bits';

const W = 800;
const H = 180;
const price = (v: number) => v.toLocaleString('en-IN', { minimumFractionDigits: 2, maximumFractionDigits: 2 });
const withId = <T extends { symbol: string }>(l: readonly T[], day: (r: T) => string) => l.map((r) => ({ ...r, id: `${r.symbol} ${day(r)}` }));

type Open = OpenRow & { id: string };
const held = (own: boolean): readonly Col<Open>[] => [
  { name: 'Bought', tip: 'The day it was bought, at the open', text: (r) => dayWords(r.bought) },
  { name: 'Paid', tip: 'The opening price plus slippage', text: (r) => price(r.paid) },
  { name: 'Now', tip: 'The latest close', text: (r) => price(r.now) },
  { name: 'Result', tip: 'Profit or loss since the buy, after charges', text: (r) => signedPct(r.ret), sign: (r) => r.ret },
  { name: 'Gain', tip: 'Profit or loss for the account, in rupees', text: (r) => rs(r.gain), sign: (r) => r.gain },
  { name: 'Worth', tip: 'The current value of this position in the account', text: (r) => rs(r.worth) },
  own
    ? { name: 'Sold at', tip: 'Your 5% stop, which triggers if price touches it during the day. A close below the 50-day average also sells.', text: (r) => (r.due ? tl('The next open') : price(r.level)) }
    : { name: 'Sold at', tip: 'Sells at the next open after a close at or below this price. It is 15% below the buy price or 20% below the highest close since the buy.', text: (r) => (r.due ? tl('The next open') : price(r.level)) },
];
const DONE: readonly Col<DoneRow & { id: string }>[] = [
  { name: 'Bought', tip: 'The day it was bought', text: (r) => dayWords(r.bought) },
  { name: 'Sold', tip: 'The day it was sold', text: (r) => dayWords(r.sold) },
  { name: 'Result', tip: 'The result after costs', text: (r) => signedPct(r.ret), sign: (r) => r.ret },
  { name: 'Over NIFTY', tip: 'The result minus NIFTY 50’s over the same days', text: (r) => signedPct(r.over), sign: (r) => r.over },
  { name: 'Gain', tip: 'Profit or loss for the account, in rupees', text: (r) => rs(r.gain), sign: (r) => r.gain },
  { name: 'Why', tip: 'What triggered the sale', text: (r) => tl(WHY[r.why]) },
];
const NEXT: readonly Col<NextRow & { id: string }>[] = [
  { name: 'Seen', tip: 'The day whose close gave the signal', text: (r) => dayWords(r.seen) },
  { name: 'The account', tip: 'Whether the account has room for it. When there are more signals than places, a fixed order based on the stock’s name and the day decides.', text: (r) => tl(PLACES[r.place]) },
];
const LINES = [
  ['main', 'l0', 'Your setup'],
  ['own', 'l1', 'Your own plan, 5% stop'],
  ['middle', 'l2', 'Drawn by chance: the middle, and nine in ten'],
  ['nifty50', 'bench', 'NIFTY 50'],
  ['nifty500', 'tk-500', 'NIFTY 500'],
] as const;

export function Tracking() {
  const [list, setList] = createSignal<Loaded<Tracks>>({ kind: 'loading' });
  const [id, setId] = createSignal<string | null>(null);
  const [track, setTrack] = createSignal<Loaded<Track>>({ kind: 'loading' });
  const [note, setNote] = createSignal<string | null>(null);
  const [busy, setBusy] = createSignal(false);
  const tracks = () => valueOf(list());
  const active = () => tracks()?.tracks.find((t) => t.endedAt === null) ?? null;
  let asked = 0;
  async function load() {
    const got = await trackApi.list();
    setList((x) => nextLoad(x, got));
    if (got.ok && !got.value.tracks.some((t) => t.id === id())) setId((got.value.tracks.find((t) => t.endedAt === null) ?? got.value.tracks[0])?.id ?? null);
    const which = id();
    const n = ++asked;
    if (!which) return;
    const one = await trackApi.get(which);
    if (n === asked && which === id()) setTrack((x) => nextLoad(x, one));
  }
  onMount(() => void load());
  createEffect(on(id, () => (setTrack({ kind: 'loading' }), void load()), { defer: true }));
  onCleanup(everyVisible(() => void load(), 60_000));

  async function act(what: () => Promise<{ ok: true; value: unknown } | { ok: false; trouble: { text: string } }>) {
    if (busy()) return;
    setNote(null);
    setBusy(true);
    const got = await what().finally(() => setBusy(false));
    if (!got.ok) return setNote(got.trouble.text);
    if (typeof got.value === 'string') setId(got.value);
    await load();
  }
  const end = async () => {
    const t = active();
    if (t && (await ask(tl('End this track? It cannot go on again; it stays here to be read.'), tl('End it'), true))) void act(() => trackApi.end(t.id));
  };

  return (
    <div class="el-results sp tk">
      <Show when={troubleOfLoad(list()) ?? troubleOfLoad(track())}>{(t) => <div class="el-trouble">{t().text}</div>}</Show>
      <Show when={note()}>{(n) => <div class="el-note">{n()}</div>}</Show>
      <Show when={tracks()}>
        {(l) => (
          <>
            <Show when={l().trouble}>{(t) => <div class="el-warn">{tlf('The last evening could not be written: {0}. It is tried again by itself.', t())}</div>}</Show>
            <Show when={!active()}>
              <section class="el-box sp-run tk-start" aria-label={tl('Start tracking')}>
                <h3>{tl('A fair test of your setup: on days to come')}</h3>
                <p class="sp-note">{tl('The studies have looked at the same past years three times. This one follows fixed rules from today on, on paper. It places no order and touches neither your broker nor your paper account.')}</p>
                <ul class="sp-notes">
                  <For each={RULES}>{(r) => <li>{tl(r)}</li>}</For>
                </ul>
                <p class="sp-note tk-need">
                  <b>{tl('How long')}.</b> {say(needWords(l().need))}
                </p>
                <p class="sp-note">
                  <b>{tl('One computer')}.</b> {tl('Each computer with Stonky keeps a track of its own, and two begun on different days will differ. Choose one, the one that is on most evenings, and start it there only. Days it is off are caught up when it is on again, and marked.')}
                </p>
                <div class="el-row">
                  <button class="el-btn primary sp-mine tk-go" disabled={busy()} onClick={() => void act(() => trackApi.start(false))}>
                    {tl(busy() ? 'Starting…' : 'Start tracking today')}
                  </button>
                  <span class="el-dim">{tlf('The first signals are those of the close of {0}.', dayWords(l().today))}</span>
                </div>
              </section>
            </Show>
            <Show when={id() ? valueOf(track()) : null} fallback={<Show when={id() && !troubleOfLoad(track())}><div class="el-empty">{tl('Reading the track…')}</div></Show>}>
              {(t) => (
                <>
                  <div class="el-head">
                    <b>{tl('Paper tracking')}</b>
                    <span class="el-dim">
                      {t().day ? tlf('from {0}, written to {1}', dayWords(t().from), dayWords(t().day!)) : tlf('from {0}', dayWords(t().from))}
                      {t().endedAt ? ` · ${tl('ended')}` : l().working ? ` · ${tl('writing the day…')}` : ''}
                    </span>
                    <span class="grow" />
                    <Show when={l().tracks.length > 1}>
                      <select class="el-sel" aria-label={tl('Track')} value={id() ?? ''} onChange={(e) => setId(e.currentTarget.value)}>
                        <For each={l().tracks}>{(x) => <option value={x.id}>{x.from ? tlf(x.endedAt === null ? 'From {0}, going on' : 'From {0}, ended', dayWords(x.from)) : x.id}</option>}</For>
                      </select>
                    </Show>
                    <button class="el-btn" data-tip="Save this whole track to your computer as one file" onClick={() => saveText(trackFileName(t()), (made, version) => trackText(t(), made, version))}>
                      {tl('Export')}
                    </button>
                    <Show when={!t().endedAt}>
                      <button class="el-btn" disabled={busy()} data-tip="End this track for good. To follow other rules, start a new one afterwards." onClick={end}>
                        {tl('End')}
                      </button>
                    </Show>
                  </div>
                  <Show when={!t().current}>
                    <div class="el-warn">{tl('This track was begun with the rules of an earlier Stonky. It can be read and does not go on: end it and begin a new one.')}</div>
                  </Show>
                  <section class="el-verdict sp-head warn" aria-label={tl('In short')}>
                    <p class="sp-first">{say(headline(t()))}</p>
                    <ul class="sp-said">
                      <For each={facts(t())}>{(f) => <li>{say(f)}</li>}</For>
                    </ul>
                  </section>
                  <Show when={t().lines.length}>
                    <Chart t={t()} />
                  </Show>
                  <Fold title="Held now" open>
                    <Show when={t().open.length} fallback={<p class="sp-note">{tl('Nothing yet.')}</p>}>
                      <Table class="tk-open" first="Stock" rows={withId(t().open, (r) => r.bought)} name={(r) => r.id.split(' ')[0]!} cols={held(false)} />
                    </Show>
                  </Fold>
                  <Fold title="Tomorrow" open>
                    <p class="sp-note">{tl('A list on paper: what the rules will do at the next open. Not advice to buy.')}</p>
                    <Show when={t().tomorrow.length} fallback={<p class="sp-note">{tl('No signal is waiting.')}</p>}>
                      <Table class="tk-next" first="Stock" rows={withId(t().tomorrow, (r) => r.seen)} name={(r) => r.id.split(' ')[0]!} cols={NEXT} />
                    </Show>
                  </Fold>
                  <Fold title="Sold" open>
                    <Show when={t().sold.length} fallback={<p class="sp-note">{tl('Nothing yet.')}</p>}>
                      <Table class="tk-sold" first="Stock" rows={withId(t().sold, (r) => r.bought)} name={(r) => r.id.split(' ')[0]!} cols={DONE} />
                    </Show>
                  </Fold>
                  <Fold title="Your own plan beside it">
                    <p class="sp-note">{tlf('The same signals with your 5% stop, the targets at 40% and 50% and the 50-day average; a fifth of the account in each, so about five at a time. {0} sold so far.', t().ownSold)}</p>
                    <Show when={t().own.length}>
                      <Table class="tk-own" first="Stock" rows={withId(t().own, (r) => r.bought)} name={(r) => r.id.split(' ')[0]!} cols={held(true)} />
                    </Show>
                  </Fold>
                  <Show when={t().notes.length}>
                    <Fold title="Notes">
                      <ul class="sp-notes">
                        <For each={t().notes}>{(n) => <li>{say(noteWords(n))}</li>}</For>
                      </ul>
                    </Fold>
                  </Show>
                  <Fold title="The rules, and how long it needs">
                    <ul class="sp-notes">
                      <For each={RULES}>{(r) => <li>{tl(r)}</li>}</For>
                      <li>{say(needWords(t().need))}</li>
                      <li>{tl('The question is asked of every signal, whether the account had a place for it or not, against the trades of five of the lists drawn the same evenings. It is asked once, when the time is over.')}</li>
                    </ul>
                  </Fold>
                </>
              )}
            </Show>
          </>
        )}
      </Show>
    </div>
  );
}

function Chart(props: { t: Track }) {
  const p = () => pathsOf(props.t.lines, props.t.capital, W, H);
  return (
    <div class="el-chart">
      <div class="el-chart-head">
        <span>{tlf('What {0} became, at each close', rs(props.t.capital))}</span>
        <span class="el-dim">
          {rs(p().lo)} – {rs(p().hi)}
        </span>
      </div>
      <svg viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none" class="el-svg" role="img" aria-label={tl('Your setup’s account beside your own plan, the lists drawn by chance and NIFTY')}>
        <path d={p().band} class="tk-band" />
        <For each={LINES}>{([k, c]) => <path d={p()[k]} class={`el-line ${c}`} />}</For>
      </svg>
      <div class="el-legend-row">
        <For each={LINES}>
          {([, c, name]) => (
            <span>
              <i class={`el-sw2 ${c}`} />
              {tl(name)}
            </span>
          )}
        </For>
      </div>
    </div>
  );
}

export default Tracking;
