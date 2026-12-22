/**
 * The reader's own trades for the charts, kept fresh: the tradebook
 * (lib/tradebook-store) and Stonky's own fills (`/api/journal/fills`, the
 * owner's alone), as the engine draws them (lib/trade-marks). Loaded with the
 * first Indian stock's chart.
 *
 * Fills are asked for once a company however many charts show it, again a
 * moment after a paper order fills or a position changes, and once a minute
 * while the market trades (a Dhan fill, or paper with the BUY and SELL buttons
 * off). A browser the server refuses is not asked for again.
 */
import { createEffect, createRoot, createSignal, on } from 'solid-js';
import { paperOrders, paperPositions } from '../trade/paper-lines';
import { sessionAt } from './market-clock';
import { stockExchange } from './markets';
import { authHeaders } from './owner';
import { fillsOfJournal, fillsOfTradebook, marksSent, type Fill } from './trade-marks';
import { isins, loadIsins, loadTradebook, tradebook } from './tradebook-store';
import { everyVisible } from './visible-poll';

interface Watched {
  fills(): Fill[];
  users: number;
  stop(): void;
}

const watched = new Map<string, Watched>();
/** Signed out, not the owner, or a server without them: asked no more until the page loads again. */
let refused = false;

/** One company's fills, watched while a chart shows it. */
function watchFills(market: string): Watched {
  const [fills, setFills] = createSignal<Fill[]>([]);
  let [asking, again, asked, gone] = [false, false, 0, false];
  const refresh = async (): Promise<void> => {
    if (refused || gone) return;
    if (asking) {
      again = true;
      return;
    }
    asking = true;
    asked = Date.now();
    try {
      const res = await fetch(`/api/journal/fills?market=${encodeURIComponent([market, ...isins().others(market)].join(','))}`, { headers: authHeaders() });
      if (res.ok) {
        const got = fillsOfJournal(await res.json());
        // For the chart to know them by, where there is no tradebook that asks for it.
        if (got.length) void loadIsins();
        if (JSON.stringify(got) !== JSON.stringify(fills())) setFills(got);
      } else if ([401, 403, 404].includes(res.status)) refused = true;
    } catch {
      // The server is away: what is drawn stays, and it is asked again in a while.
    }
    asking = false;
    if (again) {
      again = false;
      void refresh();
    }
  };
  void refresh();
  const stopPoll = everyVisible(() => {
    if (Date.now() - asked >= (sessionAt(Date.now()).state === 'open' ? 60_000 : 600_000) - 500) void refresh();
  }, 5_000);
  const timers = new Set<ReturnType<typeof setTimeout>>();
  const stopEffects = createRoot((dispose) => {
    // An order filled, or a position opened, sold down or closed: its line is in the journal within a moment.
    const book = () => JSON.stringify([paperPositions().map((p) => [p.id, p.qty]), paperOrders().map((o) => [o.id, o.filledQty])]);
    createEffect(on(book, () => {
      for (const ms of [500, 3_000]) {
        const t = setTimeout(() => (timers.delete(t), void refresh()), ms);
        timers.add(t);
      }
    }, { defer: true }));
    // The list came in: the company's name on the other exchange is known now.
    createEffect(on(isins, (i) => i.others(market).length && void refresh(), { defer: true }));
    return dispose;
  });
  return {
    fills,
    users: 0,
    stop: () => {
      gone = true;
      stopPoll();
      stopEffects();
      timers.forEach(clearTimeout);
    },
  };
}

/** The tradebook read and a stock's fills kept fresh while its chart shows; returns the release. */
export function watchTrades(market: string): () => void {
  if (!stockExchange(market)) return () => undefined;
  void loadTradebook();
  let w = watched.get(market);
  if (!w) {
    watched.set(market, (w = watchFills(market)));
    setCount((n) => n + 1);
  }
  const mine = w;
  mine.users += 1;
  return () => {
    if (--mine.users > 0) return;
    mine.stop();
    watched.delete(market);
  };
}
/** Moves as a stock is first watched, so a chart that read before then reads again. */
const [count, setCount] = createSignal(0);

const imported = createRoot(() => {
  const [fills, setFills] = createSignal<Fill[]>([]);
  createEffect(() => {
    const list = tradebook();
    if (list.length) void loadIsins();
    setFills(fillsOfTradebook(list));
  });
  return fills;
});

/** A chart's marks as the engine takes them: read inside an effect, it runs again as trades come in. */
export function tradesOf(market: string, look: Record<string, string | undefined>, replayAt: number | null): { fills: number[]; style: number[] } {
  count();
  const all = stockExchange(market) ? [...imported(), ...(watched.get(market)?.fills() ?? [])] : [];
  return marksSent(all, market, isins(), look, replayAt);
}
