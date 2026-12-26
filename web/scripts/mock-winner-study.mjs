/**
 * The Winner Study's answers for the checks in a browser: the server's own, on an invented market
 * (bins/server winner_study/tests.rs `write_the_page_s_answers`, WSTUDY_JSON). No real stock is in it.
 */
import { readFileSync } from 'node:fs';

export const MOCK_WSTUDY = JSON.parse(readFileSync(new URL('./mock-winner-study.json', import.meta.url), 'utf8'));
/** The two stocks with the most to look at, and the one "Train my eye" asks about. */
export const WS_EYE = MOCK_WSTUDY.answer.market.replace('index:', '');
export const [WS_STOCK, WS_OTHER] = Object.keys(MOCK_WSTUDY.stocks).filter((k) => k !== WS_EYE);
const bySymbol = { ...Object.fromEntries(Object.entries(MOCK_WSTUDY.stocks).map(([k, v]) => [k, v.bars])), ...Object.fromEntries(MOCK_WSTUDY.train.map((t) => [t.card.symbol, t.bars])) };

/** An invented stock's bars, daily or by the week; null for any other market. */
export function wsBars(symbol, interval, end, limit) {
  const days = bySymbol[symbol];
  if (!days) return null;
  let rows = days;
  if (interval === '1w') {
    rows = [];
    for (const [t, o, h, l, c, v] of days) {
      const open = Math.floor((t / 86_400_000 + 3) / 7) * 7 * 86_400_000 - 3 * 86_400_000;
      const w = rows.at(-1);
      if (w?.[0] === open) [w[2], w[3], w[4], w[5]] = [Math.max(w[2], h), Math.min(w[3], l), c, w[5] + v];
      else rows.push([open, o, h, l, c, v]);
    }
  }
  return rows.filter((r) => end === null || r[0] <= end).slice(-limit);
}

export function wsAnswer(path, q) {
  switch (path) {
    case '/api/winner-study/stock': {
      const h = (MOCK_WSTUDY.stocks[(q.get('market') ?? '').replace('index:', '')] ?? MOCK_WSTUDY.stocks[WS_STOCK]).history;
      return h;
    }
    case '/api/winner-study/market':
      return MOCK_WSTUDY.market;
    case '/api/winner-study/cases':
      return MOCK_WSTUDY.cases;
    case '/api/winner-study/notes':
      return { note: { tags: ['tight base'], note: 'Slow start, then every rest was shallow.' }, tags: ['tight base', 'leader', 'late buy'] };
    case '/api/winner-study/train/answer':
      return MOCK_WSTUDY.answer;
    case '/api/winner-study/train':
      return MOCK_WSTUDY.train[0].card;
    default:
      return undefined;
  }
}
