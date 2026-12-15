/**
 * Watchlists in and out as text. In: TradingView's lists (`###Section` headers
 * and `NSE:RELIANCE` symbols, comma or line separated), a CSV with a symbol
 * column (ours: symbol, section, flag, note; a broker's export, Kite's or
 * Dhan's, whose symbol column is found by its name or by what it holds), or a
 * plain list of tickers. Each symbol is matched against the app's catalogue —
 * an NSE stock first, then BSE, then an index by its name or a usual alias —
 * and what does not match is reported, never guessed. Out: TradingView's text
 * and our CSV. Loaded with the import dialog.
 */
import { FLAGS, isSection, sectionName, SECTION_NAME_MAX } from './watchlist';

export interface Entry {
  /** The section it was under, or null. */
  section: string | null;
  /** The symbol as written. */
  symbol: string;
  flag?: string;
  note?: string;
}

// ---------------------------------------------------------------- reading

/** A CSV line's cells: quoted cells may hold commas and doubled quotes. */
export function csvCells(line: string, sep = ','): string[] {
  const out: string[] = [];
  let cur = '';
  let quoted = false;
  for (let i = 0; i < line.length; i += 1) {
    const ch = line[i]!;
    if (quoted) {
      if (ch === '"' && line[i + 1] === '"') {
        cur += '"';
        i += 1;
      } else if (ch === '"') quoted = false;
      else cur += ch;
    } else if (ch === '"' && cur.trim() === '') {
      quoted = true;
      cur = '';
    } else if (ch === sep) {
      out.push(cur.trim());
      cur = '';
    } else cur += ch;
  }
  out.push(cur.trim());
  return out;
}

const SYMBOL_HEADS = ['symbol', 'tradingsymbol', 'trading symbol', 'ticker', 'instrument', 'scrip', 'scrip name', 'stock', 'security', 'name', 'market'];
const head = (cells: readonly string[], names: readonly string[]): number => {
  const low = cells.map((c) => c.toLowerCase().replace(/[^a-z ]+/g, '').trim());
  for (const n of names) {
    const i = low.indexOf(n);
    if (i >= 0) return i;
  }
  return -1;
};

/** Whether the text reads as a CSV with a header: a first line of several cells naming a symbol column. */
function csvHeader(lines: readonly string[]): { sep: string; cells: string[] } | null {
  const first = lines[0] ?? '';
  for (const sep of [',', ';', '\t']) {
    const cells = csvCells(first, sep);
    if (cells.length >= 2 && head(cells, SYMBOL_HEADS) >= 0) return { sep, cells };
  }
  return null;
}

/**
 * The entries a text holds, in order. A CSV takes its symbol, section, flag,
 * note and exchange columns by name (`symbol` or `tradingsymbol`, `exchange`…);
 * with no symbol column named, the column whose cells `looksLike` most does.
 * Anything else is TradingView's form or a plain list.
 */
export function parseWatchText(text: string, looksLike?: (symbol: string) => boolean): Entry[] {
  const lines = text.replace(/^﻿/, '').split(/\r?\n/).filter((l) => l.trim() !== '');
  const csv = csvHeader(lines);
  if (csv) {
    const at = (names: string[]) => head(csv.cells, names);
    let sym = at(['market']);
    if (sym < 0) sym = at(SYMBOL_HEADS);
    // A symbol column named for a name (`Name`) beside one with tickers: the tickers'.
    if (looksLike && sym >= 0) {
      const rows = lines.slice(1, 40).map((l) => csvCells(l, csv.sep));
      const score = (i: number) => rows.filter((r) => r[i] && looksLike(r[i]!)).length;
      let best = sym;
      for (let i = 0; i < csv.cells.length; i += 1) if (score(i) > score(best)) best = i;
      sym = best;
    }
    const [sec, flag, note, exch] = [at(['section', 'group', 'list', 'watchlist']), at(['flag', 'color', 'colour']), at(['note', 'notes', 'comment', 'remarks']), at(['exchange', 'exch', 'segment'])];
    const out: Entry[] = [];
    for (const line of lines.slice(1)) {
      const cells = csvCells(line, csv.sep);
      let symbol = (cells[sym] ?? '').trim();
      if (!symbol) continue;
      const ex = exch >= 0 ? (cells[exch] ?? '').toUpperCase().replace(/_EQ$|EQ$/, '').trim() : '';
      if (ex && !symbol.includes(':') && /^(NSE|BSE)$/.test(ex)) symbol = `${ex}:${symbol}`;
      const f = flag >= 0 ? (cells[flag] ?? '').trim().toLowerCase() : '';
      const n = note >= 0 ? (cells[note] ?? '').trim() : '';
      const s = sec >= 0 ? (cells[sec] ?? '').trim().slice(0, SECTION_NAME_MAX) : '';
      out.push({ section: s || null, symbol, ...(FLAGS.includes(f) ? { flag: f } : {}), ...(n ? { note: n } : {}) });
    }
    return out;
  }
  // TradingView's: `###Section` then symbols, all on one line or one a line, commas between.
  const out: Entry[] = [];
  let section: string | null = null;
  for (const raw of text.split(/[,\r\n\t;]+/)) {
    const t = raw.trim().replace(/^["']+|["']+$/g, '');
    if (!t) continue;
    if (t.startsWith('###')) {
      section = t.replace(/^#+/, '').trim().slice(0, SECTION_NAME_MAX) || null;
      continue;
    }
    out.push({ section, symbol: t });
  }
  return out;
}

// ---------------------------------------------------------------- matching

export interface Known {
  market: string;
  name?: string;
}

const alnum = (s: string) => s.toUpperCase().replace(/[^A-Z0-9]+/g, '');

/** What traders and other apps call India's indices, by our names' letters and digits (`NIFTY50`). */
const INDEX_ALIASES: Record<string, string> = {
  NIFTY: 'NIFTY50',
  NIFTY50: 'NIFTY50',
  CNXNIFTY: 'NIFTY50',
  BANKNIFTY: 'NIFTYBANK',
  NIFTYBANK: 'NIFTYBANK',
  CNXBANK: 'NIFTYBANK',
  FINNIFTY: 'NIFTYFINANCIALSERVICES',
  CNXFINANCE: 'NIFTYFINANCIALSERVICES',
  NIFTYFINSERVICE: 'NIFTYFINANCIALSERVICES',
  INDIAVIX: 'INDIAVIX',
  VIX: 'INDIAVIX',
  CNXIT: 'NIFTYIT',
  CNXAUTO: 'NIFTYAUTO',
  CNXPHARMA: 'NIFTYPHARMA',
  CNXFMCG: 'NIFTYFMCG',
  CNXMETAL: 'NIFTYMETAL',
  CNXREALTY: 'NIFTYREALTY',
  CNXENERGY: 'NIFTYENERGY',
  CNXPSUBANK: 'NIFTYPSUBANK',
  CNXMIDCAP: 'NIFTYMIDCAP100',
  NIFTYMIDCAP: 'NIFTYMIDCAP100',
  CNXSMALLCAP: 'NIFTYSMALLCAP100',
  NIFTYSMLCAP100: 'NIFTYSMALLCAP100',
};
/** Index futures as TradingView writes the front month. */
const FUTURES: Record<string, string> = { 'NIFTY1!': 'index:NIFTY_FUT_NSEI', 'BANKNIFTY1!': 'index:BANKNIFTY_FUT_NSEI', 'SENSEX1!': 'index:SENSEX_FUT_BSEI', 'BANKEX1!': 'index:BANKEX_FUT_BSEI' };
const CRYPTO = ['binance', 'bybit', 'okx', 'bitget', 'kraken', 'gate', 'htx', 'bitfinex', 'bitstamp', 'bingx', 'coinbase', 'kucoin', 'mexc', 'deribit'];

/** A finder from the markets the app knows: a written symbol to its market, or null. */
export function makeResolver(known: readonly Known[]): (symbol: string) => string | null {
  const markets = new Set(known.map((k) => k.market));
  const indices = new Map<string, string>();
  for (const k of known) {
    const m = /^index:(.+?)(_NSEI|_BSEI)?$/.exec(k.market);
    if (!m || /_(NS|BO)$/.test(k.market)) continue;
    for (const key of [alnum(m[1]!), k.name ? alnum(k.name) : '']) if (key && !indices.has(key)) indices.set(key, k.market);
  }
  return (written) => {
    const t = written.trim().replace(/^["']+|["']+$/g, '');
    if (markets.has(t)) return t;
    let up = t.toUpperCase();
    let ex = '';
    const pre = /^([A-Z_]+):(.+)$/.exec(up);
    if (pre) [ex, up] = [pre[1]!, pre[2]!.trim()];
    if (FUTURES[up] && markets.has(FUTURES[up]!)) return FUTURES[up]!;
    const venue = ex.toLowerCase();
    if (CRYPTO.includes(venue)) {
      const perp = /\.P$/.test(up);
      const sym = up.replace(/\.P$/, '').replace(/[^A-Z0-9]/g, '');
      for (const v of perp ? [`${venue}-perp`] : [`${venue}-spot`, `${venue}-perp`]) if (markets.has(`${v}:${sym}`)) return `${v}:${sym}`;
      return null;
    }
    if (/\.(NS|NSE)$/.test(up)) [ex, up] = ['NSE', up.replace(/\.(NS|NSE)$/, '')];
    else if (/\.(BO|BSE)$/.test(up)) [ex, up] = ['BSE', up.replace(/\.(BO|BSE)$/, '')];
    if (/^NSE/.test(ex)) ex = 'NSE';
    else if (/^BSE/.test(ex)) ex = 'BSE';
    up = up.replace(/-(EQ|BE|BZ|SM|ST)$/, '');
    const id = up.replace(/[^A-Z0-9]+/g, '_');
    const order = ex === 'BSE' ? ['_BO', '_NS'] : ex === 'NSE' ? ['_NS'] : ['_NS', '_BO'];
    for (const s of order) if (markets.has(`index:${id}${s}`)) return `index:${id}${s}`;
    const key = alnum(up);
    return indices.get(INDEX_ALIASES[key] ?? key) ?? indices.get(key) ?? null;
  };
}

export interface Imported {
  /** Items for a list: sections and markets, each market once. */
  items: string[];
  flags: Record<string, string>;
  notes: Record<string, string>;
  matched: number;
  unmatched: string[];
}

/** Entries matched to markets, in their sections. A section emptied by unmatched symbols is kept out. */
export function resolveEntries(entries: readonly Entry[], find: (symbol: string) => string | null): Imported {
  const items: string[] = [];
  const flags: Record<string, string> = {};
  const notes: Record<string, string> = {};
  const unmatched: string[] = [];
  const seen = new Set<string>();
  let section: string | null = null;
  let matched = 0;
  for (const e of entries) {
    // A plain list may put a name after the ticker (`RELIANCE Reliance Industries`): the whole, else its first word.
    const m = find(e.symbol) ?? (/\s/.test(e.symbol) ? find(e.symbol.split(/\s+/)[0]!) : null);
    if (!m) {
      if (!unmatched.includes(e.symbol)) unmatched.push(e.symbol);
      continue;
    }
    if (seen.has(m)) continue;
    seen.add(m);
    matched += 1;
    if (e.section && e.section !== section && !items.includes(`#${e.section}`)) items.push(`#${e.section}`);
    if (e.section) section = e.section;
    // Markets after a section that came back go to its end.
    const at = e.section ? sectionEndOf(items, `#${e.section}`) : firstSection(items);
    items.splice(at, 0, m);
    if (e.flag) flags[m] = e.flag;
    if (e.note) notes[m] = e.note;
  }
  return { items, flags, notes, matched, unmatched };
}

const firstSection = (items: readonly string[]) => {
  const i = items.findIndex(isSection);
  return i === -1 ? items.length : i;
};
const sectionEndOf = (items: readonly string[], header: string) => {
  let i = items.indexOf(header) + 1;
  while (i < items.length && !isSection(items[i]!)) i += 1;
  return i;
};

/** Imported items added to a list's: new sections at the end, markets already listed left where they are. */
export function mergeItems(items: readonly string[], add: readonly string[]): string[] {
  const out = [...items];
  let section: string | null = null;
  for (const it of add) {
    if (isSection(it)) {
      section = it;
      if (!out.includes(it)) out.push(it);
      continue;
    }
    if (out.includes(it)) continue;
    out.splice(section ? sectionEndOf(out, section) : firstSection(out), 0, it);
  }
  return out;
}

// ---------------------------------------------------------------- writing

/** TradingView's name for an index, where it is not its own. */
const TV_INDEX: Record<string, string> = {
  NIFTY_50_NSEI: 'NSE:NIFTY',
  NIFTY_BANK_NSEI: 'NSE:BANKNIFTY',
  NIFTY_FINANCIAL_SERVICES_NSEI: 'NSE:CNXFINANCE',
  NIFTY_IT_NSEI: 'NSE:CNXIT',
  NIFTY_AUTO_NSEI: 'NSE:CNXAUTO',
  NIFTY_PHARMA_NSEI: 'NSE:CNXPHARMA',
  NIFTY_FMCG_NSEI: 'NSE:CNXFMCG',
  NIFTY_METAL_NSEI: 'NSE:CNXMETAL',
  NIFTY_REALTY_NSEI: 'NSE:CNXREALTY',
  NIFTY_ENERGY_NSEI: 'NSE:CNXENERGY',
  NIFTY_PSU_BANK_NSEI: 'NSE:CNXPSUBANK',
  NIFTY_MIDCAP_100_NSEI: 'NSE:CNXMIDCAP',
  NIFTY_SMALLCAP_100_NSEI: 'NSE:CNXSMALLCAP',
  INDIA_VIX_NSEI: 'NSE:INDIAVIX',
  NIFTY_FUT_NSEI: 'NSE:NIFTY1!',
  BANKNIFTY_FUT_NSEI: 'NSE:BANKNIFTY1!',
  SENSEX_FUT_BSEI: 'BSE:SENSEX1!',
  BANKEX_FUT_BSEI: 'BSE:BANKEX1!',
  SENSEX: 'BSE:SENSEX',
  BANKEX: 'BSE:BANKEX',
};

/** A market as TradingView writes it: `NSE:M&M`, `BSE:VEEFIN`, `NSE:NIFTY`, `BINANCE:BTCUSDT.P`. `ticker` gives an Indian stock's own. */
export function tvSymbol(market: string, ticker: (market: string) => string): string {
  const [venue = '', symbol = ''] = [market.slice(0, market.indexOf(':')), market.slice(market.indexOf(':') + 1)];
  if (venue === 'index') {
    if (TV_INDEX[symbol]) return TV_INDEX[symbol]!;
    if (symbol.endsWith('_NS')) return `NSE:${ticker(market)}`;
    if (symbol.endsWith('_BO')) return `BSE:${ticker(market)}`;
    if (symbol.endsWith('_NSEI')) return `NSE:${symbol.slice(0, -5).replace(/_/g, '')}`;
    if (symbol.endsWith('_BSEI')) return `BSE:${symbol.slice(0, -5).replace(/_/g, '')}`;
    return symbol;
  }
  const [exchange, kind] = venue.split('-');
  return `${(exchange ?? venue).toUpperCase()}:${symbol}${kind === 'perp' ? '.P' : ''}`;
}

/** A list as TradingView imports it: `###Section` headers and symbols, comma separated. */
export function toTradingView(items: readonly string[], ticker: (market: string) => string): string {
  return items.map((it) => (isSection(it) ? `###${sectionName(it)}` : tvSymbol(it, ticker))).join(',');
}

const csvCell = (s: string) => (/[",\n]/.test(s) ? `"${s.replace(/"/g, '""')}"` : s);

/** A list as CSV: symbol (TradingView's), section, flag, note, and our market for a way back in exactly. */
export function toCsv(items: readonly string[], flags: Record<string, string>, notes: Record<string, string>, ticker: (market: string) => string): string {
  const rows = [['symbol', 'section', 'flag', 'note', 'market']];
  let section = '';
  for (const it of items) {
    if (isSection(it)) {
      section = sectionName(it);
      continue;
    }
    rows.push([tvSymbol(it, ticker), section, flags[it] ?? '', notes[it] ?? '', it]);
  }
  return `${rows.map((r) => r.map(csvCell).join(',')).join('\n')}\n`;
}
