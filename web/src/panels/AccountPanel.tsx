/**
 * The owner's Dhan account at a glance, read-only (lib/account): today's
 * positions with live P&L, holdings, orders, trades and funds. No buttons that
 * trade: orders come later. Prices follow the live feed (lib/day-feed) where it
 * is newer than the server's last sync with Dhan.
 */
import { createEffect, createMemo, createSignal, For, type JSX, onCleanup, Show } from 'solid-js';
import { createStore } from 'solid-js/store';
import { Tabs } from '../components/controls';
import {
  accountState,
  accountSyncing,
  ago,
  type AccountOrder,
  type AccountTrade,
  clockOf,
  grouped2,
  type HoldingRow,
  type Live,
  liveHolding,
  livePosition,
  liveTotals,
  newestFirst,
  noticeOf,
  orderState,
  percent,
  productBadge,
  refreshAccount,
  rupees,
  sortPositions,
  tone,
  watchAccount,
} from '../lib/account';
import { watchDay } from '../lib/day-feed';
import { MarketLogo } from '../lib/exchanges';
import { Icon } from '../lib/icons';
import { tl } from '../lib/i18n';
import type { AccountPanelState } from '../workspace/model';
import { marketOf, patchPanel, setLinkMarket, setPanelMarket, targetChart } from '../workspace/store';

type Tab = AccountPanelState['tab'];
type HoldKey = 'symbol' | 'qty' | 'avgCost' | 'last' | 'value' | 'pnl' | 'pnlPct' | 'dayChange';

export function AccountPanel(props: { panel: AccountPanelState }) {
  onCleanup(watchAccount());
  const [now, setNow] = createSignal(Date.now());
  const clock = setInterval(() => setNow(Date.now()), 1_000);
  onCleanup(() => clearInterval(clock));

  const account = () => {
    const s = accountState();
    return s.kind === 'ok' ? s.account : s.kind === 'error' ? (s.account ?? null) : null;
  };
  const tab = () => props.panel.tab;

  // Live last prices: open positions always, holdings while their tab shows.
  const [lives, setLives] = createStore<Record<string, Live>>({});
  const subs = new Map<string, () => void>();
  createEffect(() => {
    const a = account();
    const want = new Set<string>();
    for (const p of a?.positions ?? []) if (p.market && p.netQty !== 0) want.add(p.market);
    if (tab() === 'holdings') for (const h of a?.holdings ?? []) if (h.market) want.add(h.market);
    for (const [m, off] of subs)
      if (!want.has(m)) {
        off();
        subs.delete(m);
      }
    for (const m of want) if (!subs.has(m)) subs.set(m, watchDay(m, (d) => setLives(m, { price: d.close, at: Date.now() })));
  });
  onCleanup(() => {
    for (const off of subs.values()) off();
    subs.clear();
  });

  const positions = createMemo(() => {
    const a = account();
    return a ? sortPositions(a.positions.map((p) => livePosition(p, p.market ? lives[p.market] : undefined, a.asOf))) : [];
  });
  const holdings = createMemo(() => {
    const a = account();
    return a ? a.holdings.map((h) => liveHolding(h, h.market ? lives[h.market] : undefined, a.asOf)) : [];
  });
  const totals = createMemo(() => {
    const a = account();
    return a ? liveTotals(positions(), holdings(), a.totals) : null;
  });
  const orders = createMemo(() => newestFirst(account()?.orders ?? []));
  const trades = createMemo(() => newestFirst(account()?.trades ?? []));
  const openCount = () => positions().filter((p) => p.side !== 'closed').length;

  const open = (market: string | null) => {
    if (!market) return;
    if (props.panel.link) return setLinkMarket(props.panel.link, market);
    const chart = targetChart();
    if (chart) setPanelMarket(chart.id, market);
  };

  const trouble = () => {
    const s = accountState();
    return s.kind === 'error' ? s.trouble : null;
  };
  const notice = () => {
    const a = account();
    const t = trouble();
    if (a && t) return { tone: 'warn' as const, text: `${t.text} Showing figures from ${ago(now() - a.asOf)}.` };
    return a ? noticeOf(a, now()) : null;
  };

  return (
    <div class="panelcol acct">
      <div class="toolbar acct-bar">
        <span class="acct-src">
          <b>Dhan</b>
          <Show when={account()} fallback={<span class="dim"> · {accountState().kind === 'loading' ? tl('loading…') : tl('not connected')}</span>}>
            {(a) => (
              <span classList={{ dim: !notice(), warn: notice()?.tone === 'warn', bear: notice()?.tone === 'bear' }} data-tip={a().asOf ? new Date(a().asOf).toLocaleString('en-IN') : undefined}>
                {' · '}
                {tl('synced')} {a().asOf ? ago(now() - a().asOf) : '–'}
                <Show when={notice()}> ⚠</Show>
              </span>
            )}
          </Show>
        </span>
        <span class="spacer" />
        <span class="acct-ro" data-tip="This panel only shows your account. It cannot place, change or exit orders.">
          {tl('Read-only')}
        </span>
        <button class="iconbtn acct-refresh" classList={{ spin: accountSyncing() }} data-tip="Update these figures from Dhan now" aria-label={tl('Sync with Dhan now')} disabled={accountSyncing()} onClick={() => void refreshAccount()}>
          <Icon name="reset" size={13} />
        </button>
      </div>
      <Show when={notice()}>{(n) => <div class={`acct-notice ${n().tone}`}>{n().text}</div>}</Show>
      <Show
        when={account()}
        fallback={
          <div class="empty acct-empty">
            <Show when={trouble()} fallback={<p>{tl('Loading your Dhan account…')}</p>}>
              {(t) => (
                <>
                  <p>{t().text}</p>
                  <p>
                    <button class="tb" onClick={() => void refreshAccount()}>
                      {tl('Try again')}
                    </button>
                  </p>
                </>
              )}
            </Show>
          </div>
        }
      >
        <Tabs
          class="acct-tabs"
          items={[
            { id: 'positions', label: <>{tl('Positions')} <i class="acct-count">{openCount()}</i></>, tip: 'Today’s positions, both intraday and carried forward' },
            { id: 'holdings', label: <>{tl('Holdings')} <i class="acct-count">{holdings().length}</i></>, tip: 'Shares held in your demat account' },
            { id: 'orders', label: <>{tl('Orders')} <i class="acct-count">{orders().length}</i></>, tip: 'Today’s orders, newest first' },
            { id: 'trades', label: <>{tl('Trades')} <i class="acct-count">{trades().length}</i></>, tip: 'Orders filled today' },
            { id: 'funds', label: tl('Funds'), tip: 'Your available margin, used margin and collateral' },
          ]}
          value={tab()}
          onChange={(t: Tab) => patchPanel(props.panel.id, { tab: t })}
        />
        <div class="acct-body">
          <Show when={tab() === 'positions'}>
            <Show when={positions().length} fallback={<Empty text="No open positions today." />}>
              <Cards
                items={[
                  ['P&L today', rupees(totals()!.positionsPnl, 2, true), tone(totals()!.positionsPnl), 'Realised and unrealised together'],
                  ['Unrealised', rupees(totals()!.unrealised, 2, true), tone(totals()!.unrealised), 'On what is still open, at the live price'],
                  ['Realised', rupees(totals()!.realised, 2, true), tone(totals()!.realised), 'Booked today on what was closed'],
                ]}
              />
              <div class="acct-scroll">
                <div class="acct-table acct-pos">
                  <div class="acct-row acct-head">
                    <span>{tl('Symbol')}</span>
                    <span>{tl('Product')}</span>
                    <span>{tl('Side')}</span>
                    <span class="r">{tl('Qty')}</span>
                    <span class="r">{tl('Avg')}</span>
                    <span class="r">LTP</span>
                    <span class="r">{tl('P&L')}</span>
                    <span class="r">%</span>
                    <span class="r">{tl('Realised')}</span>
                  </div>
                  <For each={positions()}>
                    {(p) => (
                      <div class="acct-row" classList={{ closed: p.side === 'closed', active: !!p.market && marketOf(props.panel) === p.market }} onClick={() => open(p.market)} data-tip={`${p.exchange} · bought ${p.buyQty} at ${grouped2(p.buyAvg)} · sold ${p.sellQty} at ${grouped2(p.sellAvg)}${p.carryForward ? ' · carried forward' : ''}`}>
                        <Sym market={p.market} symbol={p.symbol} />
                        <span>
                          <span class="acct-badge">{productBadge(p.product)}</span>
                        </span>
                        <span class={`acct-side ${p.side}`}>{p.side === 'long' ? tl('Long') : p.side === 'short' ? tl('Short') : tl('Closed')}</span>
                        <span class="num r">{p.netQty}</span>
                        <span class="num r">{grouped2(p.avgPrice)}</span>
                        <span class="num r" classList={{ 'acct-live': p.live }} data-tip={p.live ? 'Live price' : 'Price at the last sync'}>
                          {grouped2(p.last)}
                        </span>
                        <span class={`num r ${tone(p.pnl)}`}>{rupees(p.pnl, 2, true)}</span>
                        <span class={`num r ${tone(p.pnlPct)}`}>{percent(p.pnlPct)}</span>
                        <span class={`num r ${tone(p.realised)}`}>{rupees(p.realised, 2, true)}</span>
                      </div>
                    )}
                  </For>
                  <div class="acct-row acct-total">
                    <span>{tl('Total')}</span>
                    <span />
                    <span />
                    <span />
                    <span />
                    <span />
                    <span class={`num r ${tone(totals()!.positionsPnl)}`}>{rupees(totals()!.positionsPnl, 2, true)}</span>
                    <span />
                    <span class={`num r ${tone(totals()!.realised)}`}>{rupees(totals()!.realised, 2, true)}</span>
                  </div>
                </div>
              </div>
            </Show>
          </Show>
          <Show when={tab() === 'holdings'}>
            <Holdings rows={holdings()} totals={totals()!} open={open} active={marketOf(props.panel)} />
          </Show>
          <Show when={tab() === 'orders'}>
            <Orders rows={orders()} open={open} />
          </Show>
          <Show when={tab() === 'trades'}>
            <Trades rows={trades()} open={open} />
          </Show>
          <Show when={tab() === 'funds'}>
            <Show when={account()!.funds} fallback={<Empty text="Dhan did not send your funds this time. They will show at the next sync." />}>
              {(f) => (
                <div class="acct-funds">
                  <Fund label="Available" value={f().available} tip="Funds available for new trades" big />
                  <Fund label="Used" value={f().used} tip="Margin blocked by today's positions and open orders" />
                  <Fund label="Collateral" value={f().collateral} tip="Margin you get from pledged shares" />
                  <Fund label="Withdrawable" value={f().withdrawable} tip="Cash you can withdraw to your bank" />
                  <Fund label="Start of day" value={f().sodLimit} tip="Your trading limit at the start of the day" />
                  <Show when={f().receivable}>
                    <Fund label="Receivable" value={f().receivable} tip="Money from sales that have not settled yet" />
                  </Show>
                  <Show when={f().blockedPayout}>
                    <Fund label="Blocked payout" value={f().blockedPayout} tip="Money set aside for a withdrawal you requested" />
                  </Show>
                </div>
              )}
            </Show>
          </Show>
        </div>
      </Show>
    </div>
  );
}

const Empty = (props: { text: string }) => <div class="empty acct-empty">{tl(props.text)}</div>;

function Sym(props: { market: string | null; symbol: string }) {
  return (
    <span class="acct-sym" classList={{ link: !!props.market }} data-tip={props.market ? 'Open this stock on the chart' : undefined}>
      <Show when={props.market}>{(m) => <MarketLogo market={m()} size={13} />}</Show>
      <span class="name">{props.symbol}</span>
    </span>
  );
}

function Cards(props: { items: [label: string, value: string, tone: string, tip: string][] }) {
  return (
    <div class="acct-cards">
      <For each={props.items}>
        {([label, value, t, tip]) => (
          <div data-tip={tip}>
            <span>{tl(label)}</span>
            <b class={`num ${t}`}>{value}</b>
          </div>
        )}
      </For>
    </div>
  );
}

function Fund(props: { label: string; value: number; tip: string; big?: boolean }) {
  return (
    <div class="acct-fund" classList={{ big: props.big }} data-tip={props.tip}>
      <span>{tl(props.label)}</span>
      <b class="num">{rupees(props.value)}</b>
    </div>
  );
}

function Holdings(props: { rows: HoldingRow[]; totals: ReturnType<typeof liveTotals>; open: (m: string | null) => void; active: string }) {
  const [key, setKey] = createSignal<HoldKey>('value');
  const [desc, setDesc] = createSignal(true);
  const sorted = createMemo(() => {
    const k = key();
    const dir = desc() ? -1 : 1;
    return [...props.rows].sort((a, b) => {
      if (k === 'symbol') return dir * a.symbol.localeCompare(b.symbol);
      const [x, y] = [a[k] ?? -Infinity, b[k] ?? -Infinity];
      return dir * (x === y ? 0 : x < y ? -1 : 1);
    });
  });
  const head = (k: HoldKey, label: string, cls = 'r'): JSX.Element => (
    <button
      class={`sc-sort acct-sort ${cls}`}
      classList={{ on: key() === k }}
      onClick={() => {
        if (key() === k) setDesc((d) => !d);
        else {
          setKey(k);
          setDesc(k !== 'symbol');
        }
      }}
    >
      {label}
      <Show when={key() === k}>{desc() ? ' ▾' : ' ▴'}</Show>
    </button>
  );
  return (
    <Show when={props.rows.length} fallback={<Empty text="No holdings in your Dhan account." />}>
      <Cards
        items={[
          ['Invested', rupees(props.totals.invested, 0), '', 'What the holdings cost'],
          ['Current', rupees(props.totals.current, 0), '', 'What they are worth now'],
          ['P&L', `${rupees(props.totals.holdingsPnl, 0, true)} (${percent(props.totals.holdingsPnlPct)})`, tone(props.totals.holdingsPnl), 'Against what they cost'],
          ['Day P&L', rupees(props.totals.holdingsDay, 0, true), tone(props.totals.holdingsDay), 'How much they moved today'],
        ]}
      />
      <div class="acct-scroll">
        <div class="acct-table acct-hold">
          <div class="acct-row acct-head">
            {head('symbol', tl('Symbol'), '')}
            {head('qty', tl('Qty'))}
            {head('avgCost', tl('Avg cost'))}
            {head('last', 'LTP')}
            {head('value', tl('Value'))}
            {head('pnl', tl('P&L'))}
            {head('pnlPct', '%')}
            {head('dayChange', tl('Day'))}
          </div>
          <For each={sorted()}>
            {(h) => (
              <div class="acct-row" classList={{ active: !!h.market && props.active === h.market }} onClick={() => props.open(h.market)} data-tip={`${h.isin} · ${h.availableQty} shares free to sell${h.collateralQty ? ` · ${h.collateralQty} pledged` : ''}`}>
                <span class="acct-sym-cell">
                  <Sym market={h.market} symbol={h.symbol} />
                  <Show when={h.t1Qty > 0}>
                    <span class="acct-badge" data-tip="Bought on the last trading day and not yet in your demat account (T1)">
                      T1 {h.t1Qty}
                    </span>
                  </Show>
                  <Show when={h.mtfQty + h.mtfT1Qty > 0}>
                    <span class="acct-badge warn" data-tip="Bought with margin trading (MTF). You pay interest on these shares.">
                      MTF {h.mtfQty + h.mtfT1Qty}
                    </span>
                  </Show>
                </span>
                <span class="num r">{h.qty}</span>
                <span class="num r">{grouped2(h.avgCost)}</span>
                <span class="num r" classList={{ 'acct-live': h.live }} data-tip={h.live ? 'Live price' : 'Price at the last sync'}>
                  {grouped2(h.last)}
                </span>
                <span class="num r">{rupees(h.value, 0)}</span>
                <span class={`num r ${tone(h.pnl)}`}>{rupees(h.pnl, 0, true)}</span>
                <span class={`num r ${tone(h.pnlPct)}`}>{percent(h.pnlPct)}</span>
                <span class={`num r ${tone(h.dayChange)}`}>{rupees(h.dayChange, 0, true)}</span>
              </div>
            )}
          </For>
        </div>
      </div>
    </Show>
  );
}

const STATE_WORD = { open: 'Open', traded: 'Traded', cancelled: 'Cancelled', rejected: 'Rejected', other: '' } as const;

function Orders(props: { rows: AccountOrder[]; open: (m: string | null) => void }) {
  return (
    <Show when={props.rows.length} fallback={<Empty text="No orders today." />}>
      <div class="acct-scroll">
        <div class="acct-table acct-ord">
          <div class="acct-row acct-head">
            <span>{tl('Time')}</span>
            <span>{tl('Symbol')}</span>
            <span>{tl('Side')}</span>
            <span>{tl('Type')}</span>
            <span class="r">{tl('Filled')}</span>
            <span class="r">{tl('Price')}</span>
            <span>{tl('Status')}</span>
          </div>
          <For each={props.rows}>
            {(o) => {
              const st = orderState(o.status);
              const price = () => (o.type === 'market' || o.type === 'slm' ? (o.avgPrice ? grouped2(o.avgPrice) : tl('Market')) : grouped2(o.avgPrice || o.price));
              return (
                <div class="acct-row" onClick={() => props.open(o.market)} data-tip={`${o.id}${o.tag ? ` · ${o.tag}` : ''} · ${o.validity}`}>
                  <span class="num dim">{clockOf(o.time)}</span>
                  <Sym market={o.market} symbol={o.symbol} />
                  <span class={`acct-side ${o.side}`}>{o.side === 'buy' ? tl('Buy') : tl('Sell')}</span>
                  <span>
                    {o.type.toUpperCase()} <span class="acct-badge">{productBadge(o.product)}</span>
                  </span>
                  <span class="num r">
                    {o.filledQty}/{o.qty}
                  </span>
                  <span class="num r" data-tip={o.triggerPrice ? `Trigger price ${grouped2(o.triggerPrice)}` : undefined}>
                    {price()}
                    <Show when={o.triggerPrice}>
                      <span class="dim"> ⏵{grouped2(o.triggerPrice)}</span>
                    </Show>
                  </span>
                  <span>
                    <span class={`acct-chip ${st}`} data-tip={o.error ?? o.status}>
                      {STATE_WORD[st] ? tl(STATE_WORD[st]) : o.status}
                      <Show when={st === 'rejected' && o.error}> ⓘ</Show>
                    </span>
                  </span>
                </div>
              );
            }}
          </For>
        </div>
      </div>
    </Show>
  );
}

function Trades(props: { rows: AccountTrade[]; open: (m: string | null) => void }) {
  return (
    <Show when={props.rows.length} fallback={<Empty text="No trades today." />}>
      <div class="acct-scroll">
        <div class="acct-table acct-trd">
          <div class="acct-row acct-head">
            <span>{tl('Time')}</span>
            <span>{tl('Symbol')}</span>
            <span>{tl('Side')}</span>
            <span>{tl('Product')}</span>
            <span class="r">{tl('Qty')}</span>
            <span class="r">{tl('Price')}</span>
            <span class="r">{tl('Value')}</span>
          </div>
          <For each={props.rows}>
            {(t) => (
              <div class="acct-row" onClick={() => props.open(t.market)} data-tip={`${tl('Order')} ${t.orderId}`}>
                <span class="num dim">{clockOf(t.time)}</span>
                <Sym market={t.market} symbol={t.symbol} />
                <span class={`acct-side ${t.side}`}>{t.side === 'buy' ? tl('Buy') : tl('Sell')}</span>
                <span>
                  <span class="acct-badge">{productBadge(t.product)}</span>
                </span>
                <span class="num r">{t.qty}</span>
                <span class="num r">{grouped2(t.price)}</span>
                <span class="num r">{rupees(t.qty * t.price)}</span>
              </div>
            )}
          </For>
        </div>
      </div>
    </Show>
  );
}
