#!/usr/bin/env node
/**
 * Responsive audit: every panel at a range of panel sizes, and the whole app
 * at common screens, checked for content that spills out of its box, text cut
 * without an ellipsis, siblings drawn over each other, card grids with unequal
 * columns and controls too small to hit. Screenshots of each case go beside
 * the report so a person can look, not only read numbers.
 *
 * Not run in CI. Against a built app served by `vite preview`:
 *
 *   cd web && deno task build && npx vite preview --port 4173 &
 *   NODE_PATH=$(npm root -g) node scripts/responsive-audit.mjs --out /tmp/audit
 *
 * Options: --base URL (default http://127.0.0.1:4173), --out DIR,
 * --only stock360,watchlist (panel ids or variant names), --no-shots,
 * --no-app (panels only), --no-panels (whole-app screens and dialogs only),
 * --font inter (the terminal in another font, an id of src/lib/fonts.ts),
 * --jobs N (pages at once, default 4), --screens 1280x800,mobile-390x844 (the whole app's screens).
 * The report is DIR/report.json and DIR/report.txt; exit code 1 when issues remain.
 * All `/api` calls are answered by scripts/audit-mocks.mjs.
 */
import { createRequire } from 'node:module';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { drawingTextTab, drawingWords, mockRoutes, MOCK_STOCK } from './audit-mocks.mjs';

const require = createRequire(import.meta.url);
let chromium;
try {
  ({ chromium } = require('playwright'));
} catch {
  console.error('playwright is not installed: npm i -g playwright (or set NODE_PATH to where it is)');
  process.exit(2);
}

const args = process.argv.slice(2);
const opt = (name, fallback) => {
  const i = args.indexOf(`--${name}`);
  return i >= 0 ? args[i + 1] : fallback;
};
const BASE = opt('base', 'http://127.0.0.1:4173/');
const OUT = opt('out', '/tmp/responsive-audit');
const FONT = opt('font', '');
const ONLY = opt('only', '')
  .split(',')
  .filter(Boolean);
const SHOTS = !args.includes('--no-shots');
mkdirSync(OUT, { recursive: true });

const WIDTHS = [260, 340, 480, 640, 900, 1280];
const HEIGHTS = [300, 700];
const LONG_WATCHLIST = ['#Indices with a long section name', 'index:NIFTY_MIDCAP_SELECT_NSEI', 'index:NIFTY_50_NSEI', 'index:SENSEX', '#Capital goods', MOCK_STOCK, 'index:RELIANCE_NS', 'index:BAJAJ_AUTO_NS', 'index:M_M_NS', 'index:SAILIFE_NS', 'index:KAYNES_NS', 'index:JYOTICNC_NS'];

/** Flags, colour names and a note for the watchlist's variants: the workspace's own (lib/watch-store). */
const WL_FLAGS = { 'index:RELIANCE_NS': 'red', [MOCK_STOCK]: 'red', 'index:KAYNES_NS': 'green', 'index:SENSEX': 'blue' };
const WL_DOC = { watch: { lists: [], flags: {}, names: { red: 'PDH tomorrow', green: 'In trade with a long name' }, notes: { 'index:RELIANCE_NS': 'Break of 1,450 on volume; results Friday' } } };

/** Every panel type, and the variants of it that lay out differently. */
const PANELS = [
  ['chart', { type: 'chart' }],
  // Bodies as wide as their volume: the same header, its style named Volume candles.
  ['chart-volcandles', { type: 'chart', volCandles: true }],
  ['chart-bars', { type: 'chart', bars: true, barVol: true }],
  ['chart-rs', { type: 'chart', studies: 'fx-tradoor.rsindex:1:2' }],
  // The price pane maximized over RSI and MACD: its Restore button shown at the pane's top right, their values in the main legend.
  ['chart-panemax', { type: 'chart', studies: 'rsi:14,macd:12:26:9', legendShut: false, paneMax: 'price' }],
  ['chart-pine', { type: 'chart', studies: 'fx-tradoor.emaribbon,fx-tradoor.dpz,fx-tradoor.rsiribbon,fx-tradoor.trendstrength' }],
  ['chart-expmove', { type: 'chart', studies: 'fx-tradoor.expmove', legendShut: false }],
  // An index's chart with the info box turned on: Smoothness alone.
  ['chart-index-info', { type: 'chart', market: 'index:NIFTY_BANK_NSEI', link: null, infoShut: false }],
  ['pulse', { type: 'pulse' }],
  ['stock360', { type: 'stock360' }],
  ['watchlist', { type: 'watchlist', markets: LONG_WATCHLIST }],
  // Grouped by flag with the filter's chips (renamed colours) and a note; one plain list sorted by a column.
  ['watchlist-flags', { type: 'watchlist', markets: LONG_WATCHLIST, flags: WL_FLAGS, view: 'flag', filter: ['red', 'green', 'none'], _doc: WL_DOC }],
  ['watchlist-sorted', { type: 'watchlist', markets: LONG_WATCHLIST, flags: WL_FLAGS, view: 'flat', sort: { col: 'sym', dir: -1 }, _doc: WL_DOC }],
  ['screener', { type: 'screener', exchange: 'nse', screen: 'minervini' }],
  ['screener-picks', { type: 'screener', exchange: 'nse', screen: 'top-picks' }],
  ['screener-noquality', { type: 'screener', exchange: 'nse', screen: 'empty' }],
  ['breadth', { type: 'breadth', exchange: 'nse' }],
  ['regime', { type: 'regime' }],
  // The owner signed in: the figures worked out live, `Live 11:42` with its dot, today's row, the early hint.
  ['breadth-live', { type: 'breadth', exchange: 'nse', _signedIn: true }],
  ['screener-live', { type: 'screener', exchange: 'nse', screen: 'minervini', _signedIn: true }],
  ['regime-live', { type: 'regime', _signedIn: true }],
  ['sectors-live', { type: 'sectors', _signedIn: true }],
  ['pulse-live', { type: 'pulse', _signedIn: true }],
  ['sectors', { type: 'sectors' }],
  ['sectors-rotation', { type: 'sectors', rotation: true }],
  ['holdings-dhan', { type: 'holdings', source: 'dhan' }],
  ['holdings-csv', { type: 'holdings', source: 'csv' }],
  ['holdings-both', { type: 'holdings', source: 'both', view: 'gains' }],
  ['holdings-reconcile', { type: 'holdings', source: 'both', view: 'reconcile' }],
  ['holdings-analytics', { type: 'holdings', source: 'csv', view: 'analytics' }],
  ['holdings-since', { type: 'holdings', source: 'csv', view: 'analytics', _prefs: { 'trade-analytics-view': 'since', 'trade-analytics-since': '2026-11-01' } }],
  ['holdings-after', { type: 'holdings', source: 'csv', view: 'analytics', _prefs: { 'trade-analytics-view': 'after' } }],
  // His buys with other exits, and weekly RSI on every stock: both of its tables of figures.
  ['holdings-exits', { type: 'holdings', source: 'csv', view: 'analytics', _prefs: { 'trade-analytics-view': 'exits' } }],
  ['holdings-exits-real', { type: 'holdings', source: 'csv', view: 'analytics', _prefs: { 'trade-analytics-view': 'exits', 'trade-analytics-exit-money': 'real', 'trade-analytics-build-on': 'all', 'trade-analytics-build-held': 'held12' } }],
  ['account-holdings', { type: 'account', tab: 'holdings' }],
  ['account-orders', { type: 'account', tab: 'orders' }],
  ['account-trades', { type: 'account', tab: 'trades' }],
  ['account-funds', { type: 'account', tab: 'funds' }],
  ['tradeplan', { type: 'tradeplan' }],
  ['journal', { type: 'journal' }],
  ['edgelab', { type: 'edgelab', tab: 'run' }],
  ['edgelab-results', { type: 'edgelab', tab: 'results' }],
  ['edgelab-momentum', { type: 'edgelab', tab: 'results', runId: '20261217-071500-c3d4e5' }],
  ['edgelab-tracking', { type: 'edgelab', tab: 'tracking' }],
  ['edgelab-parts', { type: 'edgelab', tab: 'results', runId: '20261225-211500-d4e5f6' }],
  ['edgelab-my-entry', { type: 'edgelab', tab: 'results', runId: '20261225-191500-c1d2e3' }],
  ['winnerstudy', { type: 'winnerstudy', market: 'index:CO16_NS' }],
  ['winnerstudy-eye', { type: 'winnerstudy', market: 'index:CO16_NS', ws: { mode: 'eye' } }],
  ['edgelab-winners', { type: 'edgelab', tab: 'results', runId: '20261225-221500-e5f6a7' }],
  ['edgelab-coverage', { type: 'edgelab', tab: 'coverage' }],
  ['filings', { type: 'filings', scope: 'all' }],
  ['filings-stock', { type: 'filings', scope: 'stock' }],
  ['financials-quarters', { type: 'financials' }],
  ['financials-profit-loss', { type: 'financials', view: 'profit-loss' }],
  ['financials-balance-sheet', { type: 'financials', view: 'balance-sheet' }],
  ['financials-cash-flow', { type: 'financials', view: 'cash-flow' }],
  ['financials-ratios', { type: 'financials', view: 'ratios' }],
  ['financials-shareholding', { type: 'financials', view: 'shareholding' }],
  ['seasonality', { type: 'seasonality', view: 'month' }],
  ['seasonality-values', { type: 'seasonality', view: 'month', ssn: { values: 'on', stats: ['avg', 'median', 'win', 'best', 'worst', 'std'], bench: true } }],
  ['seasonality-quarter', { type: 'seasonality', view: 'quarter', ssn: { span: 'all' } }],
  ['seasonality-year', { type: 'seasonality', view: 'year', ssn: { span: 'all', bench: true } }],
  ['alerts', { type: 'alerts' }],
  ['econ', { type: 'econ' }],
  ['tpo', { type: 'tpo' }],
  ['values', { type: 'values' }],
  ['dom', { type: 'dom' }],
  ['tape', { type: 'tape' }],
  ['positions', { type: 'positions' }],
  ['trade', { type: 'trade' }],
  ['liqmap', { type: 'liqmap' }],
  ['liquidations', { type: 'liquidations' }],
  ['flow', { type: 'flow' }],
  ['signals', { type: 'signals' }],
];

/** A stored workspace holding just this panel (and what `_doc` adds to the workspace; `_signedIn` is the browser's, below). */
function workspaceWith({ _doc, _signedIn, _prefs, ...panel }) {
  return {
    ..._doc,
    v: 1,
    name: 'Audit',
    savedAt: Date.now() + 86_400_000,
    root: { kind: 'tabs', id: 'tabs-audit', panels: ['p-audit'], active: 'p-audit' },
    panels: { 'p-audit': { link: 'green', market: MOCK_STOCK, timeframe: '1d', ...(panel.type === 'chart' ? { buySell: true } : {}), ...panel } },
    links: { green: { market: MOCK_STOCK, timeframe: '1d' } },
    ownTimeframes: true,
    ...(FONT ? { theme: { 'ui.font': FONT } } : {}),
  };
}

/**
 * Runs in the page: what is wrong with the layout under `root`.
 * Kinds: spill (content wider than a box that neither clips nor is the full
 * width of a sideways scroller), clipped (cut by overflow hidden with no
 * ellipsis, or a wrapping row held to one line's height), outside (beyond the
 * root with nothing between to scroll or clip it), overlap (flex/grid siblings
 * drawn over each other), unequal (an auto-fit card grid whose columns
 * differ), tiny (a control under 10 px either way). Sideways scrollers met on
 * the way are listed apart, as intended.
 */
function inspect(rootSel) {
  const root = document.querySelector(rootSel);
  if (!root) return { issues: [{ kind: 'missing', sig: rootSel }], scrollers: [] };
  const R = root.getBoundingClientRect();
  const sig = (el) => {
    const parts = [];
    let e = el;
    for (let i = 0; i < 3 && e && e !== root; i++) {
      parts.unshift(e.tagName.toLowerCase() + [...e.classList].filter((c) => !/^(on|active|bull|bear|up|down|dim|num)$/.test(c)).slice(0, 2).map((c) => `.${c}`).join(''));
      e = e.parentElement;
    }
    return parts.join(' > ');
  };
  const text = (el) => (el.textContent || '').trim().replace(/\s+/g, ' ').slice(0, 60);
  const shown = new Map();
  const isShown = (el) => {
    if (shown.has(el)) return shown.get(el);
    const cs = getComputedStyle(el);
    const r = el.getBoundingClientRect();
    const v = cs.display !== 'none' && cs.visibility !== 'hidden' && Number(cs.opacity) > 0 && r.width > 0 && r.height > 0;
    shown.set(el, v);
    return v;
  };
  // Auto-fit/auto-fill card grids, from the style sheets.
  const autoGrids = [];
  const walk = (rules) => {
    for (const rule of rules) {
      if (rule.cssRules) walk(rule.cssRules);
      if (rule.style && /repeat\(\s*auto-(fit|fill)/.test(rule.style.gridTemplateColumns || '')) autoGrids.push(rule.selectorText);
    }
  };
  for (const s of document.styleSheets) {
    try {
      walk(s.cssRules);
    } catch {
      // A sheet from elsewhere.
    }
  }
  const raw = [];
  const scrollers = [];
  // Meant to reach past their box: a drawer's resize grip straddles its edge, the drawing rail's
  // "more" corner and the alerts count sit over their button's edge; the watchlist's and Market
  // Pulse's tags hide one that does not fit whole on a second line, by design.
  const INTENDED = '.sdr-grip, .rail .rgroup, .alerts-btn, .wl-marks, .pl-tags';
  const els = [...root.querySelectorAll('*')].filter((el) => !(el.closest('svg') && el.tagName.toLowerCase() !== 'svg') && el.tagName !== 'CANVAS' && !el.matches(INTENDED) && isShown(el));
  const clipsX = (el) => {
    const o = getComputedStyle(el).overflowX;
    return o !== 'visible';
  };
  for (const el of els) {
    const cs = getComputedStyle(el);
    if (cs.display === 'inline' || cs.display === 'contents') continue;
    const over = el.scrollWidth - el.clientWidth;
    if (over > 1 && el.clientWidth > 0) {
      const ox = cs.overflowX;
      if (ox === 'visible') {
        // Content a scroller around it scrolls to is fine when the box is the scroller's whole width
        // (a wide table under a sideways scroller); a narrower box spilling sits over its neighbours.
        let a = el.parentElement;
        while (a && a !== root && getComputedStyle(a).overflowX === 'visible') a = a.parentElement;
        const ao = a && a !== root ? getComputedStyle(a).overflowX : 'visible';
        const full = a && a !== root && el.getBoundingClientRect().width >= a.clientWidth - 24;
        if ((ao === 'auto' || ao === 'scroll') && full) scrollers.push(sig(a));
        else raw.push({ kind: 'spill', el, px: over });
      }
      else if (ox === 'hidden' || ox === 'clip') {
        if (cs.textOverflow !== 'ellipsis' && over > 2) raw.push({ kind: 'clipped', el, px: over });
      } else scrollers.push(sig(el));
    }
    // A wrapping row held to a fixed height hides its second line.
    if (cs.flexWrap === 'wrap' && /hidden|clip/.test(cs.overflowY) && el.scrollHeight > el.clientHeight + 2) raw.push({ kind: 'clipped', el, px: el.scrollHeight - el.clientHeight });
    const r = el.getBoundingClientRect();
    if (r.right > R.right + 1 || r.left < R.left - 1) {
      let a = el.parentElement;
      let held = false;
      while (a && a !== root) {
        if (clipsX(a)) {
          held = true;
          break;
        }
        a = a.parentElement;
      }
      const pos = cs.position;
      if (!held && pos !== 'fixed') raw.push({ kind: 'outside', el, px: Math.round(Math.max(r.right - R.right, R.left - r.left)) });
    }
    if (/^(BUTTON|INPUT|SELECT|A)$/.test(el.tagName) && cs.position !== 'absolute' && (r.width < 10 || r.height < 10) && el.type !== 'checkbox' && el.type !== 'radio' && el.type !== 'range' && el.type !== 'color') raw.push({ kind: 'tiny', el, px: Math.round(Math.min(r.width, r.height)) });
    if (/flex|grid/.test(cs.display)) {
      const kids = [...el.children].filter((k) => isShown(k) && !/absolute|fixed/.test(getComputedStyle(k).position)).slice(0, 60);
      const rects = kids.map((k) => k.getBoundingClientRect());
      for (let i = 0; i < kids.length; i++)
        for (let j = i + 1; j < kids.length; j++) {
          const a = rects[i];
          const b = rects[j];
          const w = Math.min(a.right, b.right) - Math.max(a.left, b.left);
          const h = Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top);
          // A coloured text's field lies over the same words in their colours on purpose (ColouredText).
          if (kids[j].matches('textarea') && kids[i].matches('.mk-words, .mk-held')) continue;
          if (w > 2 && h > 2) raw.push({ kind: 'overlap', el: kids[j], px: Math.round(Math.min(w, h)), with: sig(kids[i]) });
        }
    }
  }
  for (const sel of autoGrids) {
    let found;
    try {
      found = root.querySelectorAll(sel);
    } catch {
      continue;
    }
    for (const g of found) {
      if (!isShown(g)) continue;
      // Tracks auto-fit collapsed (0px) are no column.
      const cols = getComputedStyle(g).gridTemplateColumns.split(' ').map(parseFloat).filter((n) => Number.isFinite(n) && n > 0);
      if (cols.length > 1 && Math.max(...cols) - Math.min(...cols) > 2) raw.push({ kind: 'unequal', el: g, px: Math.round(Math.max(...cols) - Math.min(...cols)), cols: cols.map(Math.round).join(' ') });
    }
  }
  // A spill counts once, at the innermost box it shows in.
  const spills = raw.filter((x) => x.kind === 'spill');
  const keep = raw.filter((x) => x.kind !== 'spill' || !spills.some((y) => y !== x && x.el.contains(y.el)));
  return {
    issues: keep.map((x) => ({ kind: x.kind, sig: sig(x.el), px: x.px, text: text(x.el), extra: x.with ?? x.cols ?? '' })),
    scrollers: [...new Set(scrollers)],
  };
}

const report = { panels: {}, app: {} };
const allIssues = [];
const record = (where, got, size) => {
  const slot = (report.panels[where] ??= { issues: {}, scrollers: [] });
  for (const i of got.issues) {
    const key = `${i.kind} ${i.sig}`;
    (slot.issues[key] ??= { ...i, sizes: [] }).sizes.push(size);
  }
  for (const s of got.scrollers) if (!slot.scrollers.includes(s)) slot.scrollers.push(s);
};

async function newPage(browser, viewport, extra = {}) {
  const context = await browser.newContext({ viewport, deviceScaleFactor: 1, ...extra });
  await mockRoutes(context, BASE);
  await context.addInitScript(() => {
    if (sessionStorage.getItem('audit-seeded')) return;
    sessionStorage.setItem('audit-seeded', '1');
    localStorage.clear();
    localStorage.setItem('tradoor:holdings', JSON.stringify([{ instrument: 'MACPOWER', qty: 12_345, avg: 1_234.56 }, { instrument: 'RELIANCE', qty: 10, avg: 1_400 }, { instrument: 'SAILIFE', qty: 50, avg: 812.3 }]));
  });
  const page = await context.newPage();
  page.on('pageerror', (e) => console.log('  page error:', e.message));
  return { context, page };
}

/** Quiet the page: no hover tooltips, no floating favourites bar (it sits over any panel by design). */
async function settle(page) {
  await page.addStyleTag({ content: '.favbar { display: none !important; }' });
  await page.mouse.move(viewportOf(page).width - 1, viewportOf(page).height - 1);
}
const viewportOf = (page) => page.viewportSize() ?? { width: 1500, height: 1000 };

async function auditPanel(browser, name, panel) {
  const { context, page } = await newPage(browser, { width: 1500, height: 1000 });
  await context.addInitScript(([doc, signedIn, prefs]) => {
    if (sessionStorage.getItem('audit-doc')) return;
    sessionStorage.setItem('audit-doc', '1');
    localStorage.setItem('tradoor:workspace', JSON.stringify(doc));
    if (signedIn) localStorage.setItem('tradoor:session', '5'.repeat(64));
    for (const [k, v] of Object.entries(prefs)) localStorage.setItem(`tradoor:${k}`, v);
  }, [workspaceWith(panel), !!panel._signedIn, panel._prefs ?? {}]);
  await page.goto(BASE, { waitUntil: 'load' });
  await page.waitForSelector('.tabs .panelbody', { timeout: 15_000 });
  await page.waitForTimeout(2500);
  await settle(page);
  for (const h of HEIGHTS)
    for (const w of WIDTHS) {
      await page.addStyleTag({ content: `.wsroot { flex: 0 0 auto !important; width: ${w}px !important; height: ${h}px !important; }` });
      await page.waitForTimeout(300);
      const size = `${w}x${h}`;
      record(name, await page.evaluate(inspect, '.tabs .panelbody'), size);
      if (SHOTS) {
        const box = await page.locator('.wsroot').boundingBox();
        if (box) await page.screenshot({ path: join(OUT, `${name}-${size}.png`), clip: box });
      }
    }
  await context.close();
}

/** `--screens 1280x800,1366x768,mobile-390x844` checks those screens instead (a `mobile-` one as a phone). */
const SCREENS = opt('screens', '')
  ? opt('screens', '')
      .split(',')
      .map((s) => {
        const [w, h] = s.replace(/^mobile-/, '').split('x').map(Number);
        return [s, { width: w, height: h }, ...(s.startsWith('mobile-') ? [{ isMobile: true, hasTouch: true }] : [])];
      })
  : [
      ['1024x700', { width: 1024, height: 700 }],
      ['1440x900', { width: 1440, height: 900 }],
      ['1920x1080', { width: 1920, height: 1080 }],
      ['mobile-390x844', { width: 390, height: 844 }, { isMobile: true, hasTouch: true }],
    ];

/**
 * What is opened over the workspace: [name, root selector, how to open it].
 * Each is checked at every screen above (the phone only where it has the way in).
 */
const click = (sel) => async (page) => {
  await page.locator(sel).first().click({ timeout: 4000 });
  await page.waitForTimeout(1500);
};
/** The full order ticket from the chart's BUY button: the quick popover expanded once (remembered). */
const fullTicket = () => async (page) => {
  await page.evaluate(() => localStorage.setItem('tradoor:ticket-full', '1'));
  await click('.chartcol .ct-q-buy')(page);
};
/** Two groups, the lower one short (a fifth of the workspace): where the add-panel menu has least room. */
const SHORT_GROUP = {
  ...workspaceWith({ type: 'chart' }),
  root: { kind: 'split', id: 'split-audit', dir: 'column', sizes: [0.8, 0.2], children: [{ kind: 'tabs', id: 'tabs-audit', panels: ['p-audit'], active: 'p-audit' }, { kind: 'tabs', id: 'tabs-low', panels: ['p-low'], active: 'p-low' }] },
  panels: { 'p-audit': { link: 'green', market: MOCK_STOCK, timeframe: '1d', type: 'chart' }, 'p-low': { link: 'green', market: MOCK_STOCK, timeframe: '1d', type: 'watchlist', markets: LONG_WATCHLIST } },
};

/** A chart with the watchlist beside it. */
const WL_BESIDE = {
  ...workspaceWith({ type: 'chart', _doc: WL_DOC }),
  root: { kind: 'split', id: 'split-audit', dir: 'row', sizes: [0.7, 0.3], children: [{ kind: 'tabs', id: 'tabs-audit', panels: ['p-audit'], active: 'p-audit' }, { kind: 'tabs', id: 'tabs-wl', panels: ['p-wl'], active: 'p-wl' }] },
  panels: { 'p-audit': { link: 'green', market: MOCK_STOCK, timeframe: '1d', type: 'chart' }, 'p-wl': { link: 'green', market: MOCK_STOCK, timeframe: '1d', type: 'watchlist', markets: LONG_WATCHLIST, flags: WL_FLAGS } },
};

const SCENES = [
  ['workspace', 'body', async () => {}],
  ['broker-popover', '.bk-pop', click('.bk-btn')],
  ['more-menu', '.tsb-menu', click('.tsb .layout-at .tsb-btn')],
  ['command-palette', '.dialog', async (page) => {
    await page.keyboard.press('/');
    await page.waitForTimeout(800);
  }],
  ...['NSE Paper', 'Account', 'Journal', 'Screener', 'Pulse'].map((label) => [`drawer-${label.toLowerCase().replace(/ /g, '-')}`, '.sdr', click(`.tsb-btn[aria-label="${label}"]`)]),
  ...['Stock 360', 'Financials', 'Seasonality', 'Holdings', 'Sectors', 'Market Breadth', 'Announcements'].map((label) => [`drawer-${label.toLowerCase().replace(/ /g, '-')}`, '.sdr', async (page) => {
    await click('.tsb .layout-at .tsb-btn')(page);
    await page.locator('.tsb-menu button', { hasText: label }).first().click({ timeout: 4000 });
    await page.waitForTimeout(2000);
  }]),
  ['order-ticket', '.dialog', async (page) => {
    await click('.tsb-btn[aria-label="NSE Paper"]')(page);
    await page.locator('.sdr .tp-btn', { hasText: /order/i }).first().click({ timeout: 4000 });
    await page.waitForTimeout(1200);
  }],
  ['symbol-search', '.dialog.ss', async (page) => {
    await page.keyboard.press('Control+k');
    await page.waitForTimeout(500);
    await page.keyboard.press('Enter');
    await page.waitForTimeout(900);
  }],
  ['indicators', '.dialog.picker', async (page) => {
    await page.keyboard.press('/');
    await page.waitForTimeout(900);
  }, { doc: workspaceWith({ type: 'chart' }) }],
  ['chart-menu', '.menu.at-point', async (page) => {
    const box = await page.locator('.chartcol .canvasbox').first().boundingBox();
    await page.mouse.click(box.x + box.width / 3, box.y + box.height / 2, { button: 'right' });
    await page.waitForTimeout(500);
  }, { doc: workspaceWith({ type: 'chart' }) }],
  ['settings', '.dialog.settings', click('.item.icon[data-tip="Settings and colours"]')],
  // The Screener's Export menu, under its button, on the screen whatever its width.
  // Smoothness's filter, and the Screener with its six months' column.
  ['smoothness-menu', '.sm-menu', click('.tabs .panelbody .sm-btn'), { doc: workspaceWith({ type: 'screener', exchange: 'nse', screen: 'minervini' }) }],
  ['screener-export-menu', '.sc-exp-menu', click('.tabs .panelbody .sc-exp'), { doc: workspaceWith({ type: 'screener', exchange: 'nse', screen: 'minervini' }) }],
  // Holdings → Analytics' Export dialog.
  ['analytics-export', '.ta-exp', click('.tabs .panelbody .ta-export'), { doc: workspaceWith({ type: 'holdings', source: 'csv', view: 'analytics' }) }],
  // Crypto Paper (the training view) over the workspace, from its top-bar button.
  ['paper-trading', '.journal.training', click('button.item:has-text("Crypto Paper")')],
  // A trade's details over the journal in its drawer: the mini chart above its figures, never over them.
  ['journal-detail', '.jr-drawer', async (page) => {
    await click('.tsb-btn[aria-label="Journal"]')(page);
    await page.locator('.sdr .jr-trades tr.pick').first().click({ timeout: 4000 });
    await page.waitForTimeout(1500);
  }, { doc: workspaceWith({ type: 'chart' }), check: chartClearOfFigures }],
  // The add-panel menu of a short group at the bottom: over the page, every module reachable by scrolling it.
  // The watchlist's list picker and its import dialog, the watchlist beside a chart.
  ['watchlist-lists', '.wl-lists', click('.wl-listbtn'), { doc: WL_BESIDE }],
  ['watchlist-import', '.dialog.wl-io', async (page) => {
    await click('.wl-listbtn')(page);
    await page.locator('.wl-lists button', { hasText: 'Import' }).first().click({ timeout: 4000 });
    await page.waitForTimeout(800);
    await page.locator('.wl-iotext').fill('###Breakouts,NSE:RELIANCE,NSE:M&M,NASDAQ:AAPL,NSE:SOMEVERYLONGUNKNOWNTICKER\n###Indices,NSE:NIFTY,BSE:SENSEX');
    await page.waitForTimeout(300);
  }, { doc: WL_BESIDE }],
  // A chart's own settings, from the gear by the A and L buttons, every tab; and the chart's right-click menu that opens them too.
  ['chart-settings', '.dialog.cs-dialog', click('.chartcol .cs-gear'), { doc: workspaceWith({ type: 'chart' }) }],
  // My position on a stock the mock tradebook holds: its strip and the two boxes from it.
  ['my-position-stop', '.mypos-box', async (page) => {
    await click('.mypos .mypos-b')(page);
    await page.locator('.mypos-picks .mypos-b').nth(1).click();
  }, { doc: workspaceWith({ type: 'chart', market: 'index:KAYNES_NS', link: null }) }],
  ['my-position-add', '.mypos-box', async (page) => {
    await page.locator('.mypos .mypos-b').nth(1).click({ timeout: 6000 });
    await page.locator('.mypos-box input').first().fill('10');
  }, { doc: workspaceWith({ type: 'chart', market: 'index:KAYNES_NS', link: null }) }],
  // The Market Regime panel with "How this works" open: its check and the model's tables.
  ['regime-how', '.rg', click('.rg-how > summary'), { doc: workspaceWith({ type: 'regime' }) }],
  // Setup quality: Edge Lab's Quality filter view; Stock 360's line with its tooltip open.
  ['edgelab-parts-open', '.sp', async (page) => {
    await page.locator('.el-fold').first().waitFor({ timeout: 8000 });
    await page.evaluate(() => document.querySelectorAll('.el-fold').forEach((d) => (d.open = true)));
    await page.waitForTimeout(500);
  }, { doc: workspaceWith({ type: 'edgelab', tab: 'results', runId: '20261225-211500-d4e5f6' }) }],
  ['winnerstudy-export', '.wsx', click('.ws-head .el-btn'), { doc: workspaceWith({ type: 'winnerstudy', market: 'index:CO16_NS' }) }],
  ['winnerstudy-settings', '.cs-dialog', async (page) => { await click('.ws-pop > button')(page); await page.locator('.ws-show button', { hasText: 'All settings' }).click(); await page.waitForTimeout(1200); }, { doc: workspaceWith({ type: 'winnerstudy', market: 'index:CO16_NS' }) }],
  ['edgelab-winners-story', '.wn-strips', async (page) => {
    await page.locator('.wn-cases .pick').first().click({ timeout: 6000 });
    await page.waitForSelector('.wn-strips', { timeout: 6000 });
  }, { doc: workspaceWith({ type: 'edgelab', tab: 'results', runId: '20261225-221500-e5f6a7' }) }],
  ['edgelab-quality', '.q-filter', click('.el-qswitch button:nth-child(2)'), { doc: workspaceWith({ type: 'edgelab', tab: 'results' }) }],
  ['stock360-quality', '.q-360', click('.q-360 .q-info'), { doc: workspaceWith({ type: 'stock360' }) }],
  // Markup's toolbar with a rectangle's controls, the most it shows; a phone opens it from its menu.
  ['markup', '.mk-bar', async (page) => {
    if (await page.locator('.topbar').isVisible()) await page.locator('.topbar [data-tip^="Mark up"]').click({ timeout: 4000 });
    else {
      await page.locator('.burger').first().click({ timeout: 4000 });
      await page.locator('.mdrawer button', { hasText: 'Mark up' }).click({ timeout: 4000 });
    }
    await page.waitForSelector('.mk-bar', { timeout: 6000 });
    await page.keyboard.press('r');
    await page.waitForTimeout(400);
  }],
  // The trailing kind of stop in the box, and Holdings' stops with the list for every stock without one.
  ['trailing-stop', '.mypos-box', async (page) => {
    await click('.mypos .mypos-b')(page);
    await page.locator('.mypos-kind button').nth(1).click();
    await page.waitForTimeout(1500);
  }, { doc: workspaceWith({ type: 'chart', market: 'index:KAYNES_NS', link: null }) }],
  ['holdings-stops', '.st', async (page) => {
    // A stock the mock tradebook holds, so that the list has a row.
    await page.evaluate((h) => localStorage.setItem('tradoor:holdings', h), JSON.stringify([{ instrument: 'KAYNES', qty: 25, avg: 5_800, isin: 'INE000K01010' }, { instrument: 'RELIANCE', qty: 10, avg: 1_400 }]));
    await page.reload({ waitUntil: 'load' });
    await click('.st-all')(page);
    await page.waitForTimeout(2500);
  }, { doc: workspaceWith({ type: 'holdings', source: 'csv', view: 'holdings' }) }],
  // The Frame window over a chart, every part of a frame on.
  ['frame-window', '.fr-dialog', async (page) => {
    await click('.chartcol [data-tip^="Frame a picture of this chart"]')(page);
    await page.waitForTimeout(1500);
    await page.locator('.fr-head').first().click({ timeout: 6000 });
    await page.locator('.fr-tile').first().click({ timeout: 6000 });
    for (const label of ['Title', 'Your name']) await page.locator('.fr-side .cs-show', { hasText: label }).click();
  }],
  // The colour picker over a chart's settings, a colour being added to My colours: on the screen, never off its side.
  ['colour-picker', '.cpop', async (page) => {
    await click('.chartcol .cs-gear')(page);
    await page.locator('.cs-dialog .set-nav button', { hasText: 'Candles' }).click();
    await page.locator('.cs-dialog button.swatchbtn').first().click({ timeout: 4000 });
    await page.waitForSelector('.cpop .cp-sw', { timeout: 4000 });
    await page.locator('.cpop .cp-add').click();
    await page.waitForTimeout(400);
  }, { doc: workspaceWith({ type: 'chart', _doc: { colours: ['#e040fb', '#00e676', '#ff6d00', '#ffffff', '#000000', '#2962ff', '#f23645', '#089981', '#ffeb3b', '#9c27b0', '#00bcd4'] } }), check: pickerOnScreen }],
  // An indicator's settings, the window with the most in it: its Inputs, then its Style.
  ['study-inputs', '.ind-settings', async (page) => {
    await page.locator('.chartcol .legend .layer', { hasText: 'Pocket Pivot Volume' }).first().locator('button[aria-label="Settings"]').click({ timeout: 6000, force: true });
    await page.waitForSelector('.ind-settings .drow', { timeout: 6000 });
    await page.waitForTimeout(400);
  }, { doc: workspaceWith({ type: 'chart', legendShut: false, studies: 'fx-tradoor.ppv' }) }],
  ['study-style', '.ind-settings', async (page) => {
    await page.locator('.chartcol .legend .layer', { hasText: 'Pocket Pivot Volume' }).first().locator('button[aria-label="Settings"]').click({ timeout: 6000, force: true });
    await page.waitForSelector('.ind-settings .drow', { timeout: 6000 });
    await page.locator('.ind-settings [role=tab]', { hasText: 'Style' }).click();
    await page.waitForTimeout(400);
  }, { doc: workspaceWith({ type: 'chart', legendShut: false, studies: 'fx-tradoor.ppv' }) }],
  // The info box's fields from the gear on its legend row: a floating window on a phone too.
  ['infobox-settings', '.info-settings', async (page) => {
    await page.waitForSelector('.chartcol .stock-info', { timeout: 8000 });
    await page.locator('.chartcol .legend .layer', { hasText: 'Info box' }).first().locator('button[aria-label="Settings"]').click({ timeout: 4000, force: true });
    await page.waitForSelector('.info-settings', { timeout: 4000 });
    await page.waitForTimeout(600);
  }, { doc: workspaceWith({ type: 'chart', legendShut: false, _doc: { infoBox: { hidden: ['sector', 'RVol', 'ATR'], order: ['RS', 'M.Cap'] } } }) }],
  ['chart-menu', '.chartcol .menu', async (page) => {
    const box = await page.locator('.chartcol canvas').first().boundingBox();
    await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2, { button: 'right' });
    await page.waitForTimeout(800);
  }, { doc: workspaceWith({ type: 'chart' }) }],
  // A drawing's settings on the Text tab: colour, size, Bold and Italic, its text and the two alignment lists.
  ['drawing-text', '.dsettings', drawingTextTab, { doc: workspaceWith({ type: 'chart' }) }],
  ['text-new', '.ct', drawingWords(false, true), { doc: workspaceWith({ type: 'chart' }) }],
  ['text-note', '.ct', drawingWords(false), { doc: workspaceWith({ type: 'chart' }) }],
  ['text-settings', '.dsettings', drawingWords(true), { doc: workspaceWith({ type: 'chart' }) }],
  // The chart's style menu, Volume candles among the styles.
  ['chart-style-menu', '.chartcol .type-menu', click('.chartcol .chart-type'), { doc: workspaceWith({ type: 'chart', bars: true, barVol: true }) }],
  // The paper order ticket over a stock's chart (trade/ChartTrade, docs/design/order-ticket.md): the full ticket from
  // its BUY button (once "Expand" was chosen), its lines on the chart with the working orders' and the position's,
  // its review in place, a SELL from the chart's menu, Advanced with Dhan's fields, a target in R, the exit plan, the
  // quick order popover the buttons open first, and the ticket dragged off its dock.
  ['chart-ticket', '.ct-dock', fullTicket(), { doc: workspaceWith({ type: 'chart' }) }],
  ['chart-ticket-lines', '.chartcol', fullTicket(), { doc: workspaceWith({ type: 'chart' }) }],
  // Its volatility line (trade/VolHint) with "How this works" open.
  ['chart-ticket-vol', '.ct-dock', async (page) => {
    await fullTicket()(page);
    await page.locator('.ct-dock .ct-vol-how summary').click({ timeout: 4000 });
    await page.waitForTimeout(500);
  }, { doc: workspaceWith({ type: 'chart' }) }],
  ['chart-ticket-review', '.ct-dock', async (page) => {
    await fullTicket()(page);
    await page.locator('.ct-dock [data-field="target"] .ct-add').first().click({ timeout: 4000 });
    await page.locator('.ct-dock .ct-go').click({ timeout: 4000 });
    await page.waitForTimeout(600);
  }, { doc: workspaceWith({ type: 'chart' }) }],
  // The plan's sliders (v8): the stop in normal days' moves, a target at 2R, the quantity nudged.
  ['chart-ticket-sliders', '.ct-dock', async (page) => {
    await fullTicket()(page);
    await page.locator('.ct-dock .ct-sl-units button', { hasText: '× move' }).click({ timeout: 4000 });
    await page.locator('.ct-dock [data-field="target"] .ct-add').click({ timeout: 4000 });
    await page.locator('.ct-dock [data-field="qty"] .ct-pm').last().click({ timeout: 4000 });
    await page.waitForTimeout(300);
  }, { doc: workspaceWith({ type: 'chart' }) }],
  // Sized at 2% of capital, held back by the largest position: the cap's note in the Quantity card (v7).
  ['chart-ticket-capped', '.ct-dock', async (page) => {
    await fullTicket()(page);
    const risk = page.locator('.ct-dock [aria-label="Risk, percent of capital"]');
    await risk.fill('2', { timeout: 4000 });
    await risk.press('Tab');
    await page.waitForSelector('.ct-dock .ct-cap', { timeout: 4000 });
  }, { doc: workspaceWith({ type: 'chart' }) }],
  ['chart-ticket-menu', '.ct-dock', async (page) => {
    const box = await page.locator('.chartcol canvas').first().boundingBox();
    await page.mouse.click(box.x + box.width / 3, box.y + box.height / 2, { button: 'right' });
    await page.waitForTimeout(800);
    await page.locator('.menu.at-point button', { hasText: 'Sell limit at' }).first().click({ timeout: 4000 });
    await page.waitForTimeout(1200);
  }, { doc: workspaceWith({ type: 'chart' }) }],
  ['chart-ticket-advanced', '.ct-dock', async (page) => {
    await fullTicket()(page);
    await page.locator('.ct-dock .ct-broker select').selectOption('dhan', { timeout: 4000 });
    await page.locator('.ct-dock .ct-adv').click();
    await page.waitForTimeout(400);
  }, { doc: workspaceWith({ type: 'chart' }) }],
  // The exit area opened on Thirds: the presets, the targets' table, breakeven and the trail (docs/design/exit-plans.md).
  ['chart-ticket-exit', '.ct-dock', async (page) => {
    await fullTicket()(page);
    await page.locator('.ct-dock .ct-exit-toggle').first().click({ timeout: 4000 });
    await page.locator('.ct-dock .ct-presets button', { hasText: 'Thirds' }).click({ timeout: 4000 });
    await page.locator('.ct-dock .ct-opt-time input[type=checkbox]').check({ timeout: 4000 });
    await page.waitForTimeout(400);
  }, { doc: workspaceWith({ type: 'chart' }) }],
  // The entries (docs/design/entries.md): a breakout on a 5-min close kept until cancelled (MTF), and a ladder, its
  // rungs on the chart; the ladder in the quick popover too.
  ['chart-ticket-breakout', '.ct-dock', async (page) => {
    await fullTicket()(page);
    await page.locator('.ct-dock .ct-types select').selectOption('breakout', { timeout: 4000 });
    await page.locator('.ct-dock .ct-on button', { hasText: '5-min close' }).click({ timeout: 4000 });
    await page.locator('.ct-dock .ct-pick select[aria-label=Product]').selectOption('mtf', { timeout: 4000 });
    await page.waitForTimeout(400);
  }, { doc: workspaceWith({ type: 'chart' }) }],
  ['chart-ticket-ladder', '.chartcol', async (page) => {
    await fullTicket()(page);
    await page.locator('.ct-dock .ct-types select').selectOption('ladder', { timeout: 4000 });
    await page.waitForTimeout(600);
  }, { doc: workspaceWith({ type: 'chart' }) }],
  ['chart-ticket-ladder-quick', '.ct-dock', async (page) => {
    await click('.chartcol .ct-q-buy')(page);
    await page.locator('.ct-dock .ct-types select').selectOption('ladder', { timeout: 4000 });
    await page.waitForTimeout(400);
  }, { doc: workspaceWith({ type: 'chart' }) }],
  // A gap ladder of 20 rungs with Same qty off (the rung list), Advanced open: the body scrolls inside the ticket, the
  // header and the footer stay in view (ticketScrolls); docked, and in the quick popover.
  ['chart-ticket-ladder-list', '.ct-dock', async (page) => {
    await fullTicket()(page);
    await ladderList(page);
    await page.locator('.ct-dock .ct-adv').click({ timeout: 4000 });
    await page.waitForTimeout(400);
  }, { doc: workspaceWith({ type: 'chart' }), check: ticketScrolls }],
  ['chart-ticket-ladder-list-quick', '.ct-dock', async (page) => {
    await click('.chartcol .ct-q-buy')(page);
    await ladderList(page);
  }, { doc: workspaceWith({ type: 'chart' }), check: ticketScrolls }],
  ['chart-ticket-quick', '.ct-dock', click('.chartcol .ct-q-buy'), { doc: workspaceWith({ type: 'chart' }) }],
  // The ladder with a target per rung, reviewed: the order preview card (the review) scrolled into view, the header and
  // the footer's Place in the window (ticketScrolls).
  ['chart-ticket-ladder-review', '.ct-dock', async (page) => {
    await fullTicket()(page);
    await page.locator('.ct-dock .ct-types select').selectOption('ladder', { timeout: 4000 });
    await page.locator('.ct-dock .ct-modes select').last().selectOption('pct', { timeout: 4000 });
    await page.locator('.ct-dock .ct-go').click({ timeout: 4000 });
    await page.waitForTimeout(600);
  }, { doc: workspaceWith({ type: 'chart' }), check: ticketScrolls }],
  // The ticket in a chart narrower than its two columns (a chart beside a watchlist): one column, the preview and the
  // summary under the cards; under 520 px the narrow sheet.
  ['chart-ticket-one-column', '.ct-dock', fullTicket(), { doc: WL_BESIDE, check: ticketScrolls }],
  ['chart-ticket-floating', '.ct-dock', async (page) => {
    await fullTicket()(page);
    const h = await page.locator('.ct-dock .ct-head').boundingBox();
    await page.mouse.move(h.x + 120, h.y + 12);
    await page.mouse.down();
    await page.mouse.move(h.x - 260, h.y + 50, { steps: 8 });
    await page.mouse.up();
    await page.waitForTimeout(400);
  }, { doc: workspaceWith({ type: 'chart' }) }],
  ['add-menu-short', '.tabtools .menu', async (page) => {
    await page.locator('.tabs').last().locator('.tabtools .iconbtn').first().click({ timeout: 4000 });
    await page.waitForTimeout(400);
  }, { doc: SHORT_GROUP, check: addMenuReach }],
];

const issue = (kind, sig, px, text = '') => ({ kind, sig, px: Math.round(px), text, extra: '' });

/** The colour picker: wholly in the window, every swatch at least 16 px and none cut off, nothing scrolled sideways. */
async function pickerOnScreen(page) {
  return page.evaluate(() => {
    const out = [];
    const box = document.querySelector('.cpop');
    if (!box) return [{ kind: 'missing', sig: '.cpop', px: 0, text: '', extra: '' }];
    const r = box.getBoundingClientRect();
    const vw = document.documentElement.clientWidth;
    const off = Math.max(0 - r.left, r.right - vw, 0 - r.top, r.bottom - innerHeight);
    if (off > 0.5) out.push({ kind: 'offscreen', sig: '.cpop', px: Math.round(off), text: '', extra: '' });
    if (box.scrollWidth > box.clientWidth + 1) out.push({ kind: 'overflow-x', sig: '.cpop', px: box.scrollWidth - box.clientWidth, text: '', extra: '' });
    for (const b of box.querySelectorAll('.cp-sw')) {
      const q = b.getBoundingClientRect();
      if (q.width < 16) out.push({ kind: 'small', sig: '.cp-sw', px: Math.round(q.width), text: b.getAttribute('aria-label') ?? '', extra: '' });
      if (q.right > r.right + 0.5 || q.left < r.left - 0.5) out.push({ kind: 'clipped', sig: '.cp-sw', px: 0, text: b.getAttribute('aria-label') ?? '', extra: '' });
    }
    return out;
  });
}

/** The journal's trade drawer: its mini chart ends above the figures that follow it. */
async function chartClearOfFigures(page) {
  const [chart, figs] = await Promise.all(['.jr-drawer .jr-chart canvas', '.jr-drawer .jr-figs'].map((s) => page.locator(s).first().boundingBox()));
  if (!chart || !figs) return [issue('missing', 'jr-chart canvas / jr-figs', 0)];
  return chart.y + chart.height > figs.y + 1 ? [issue('overlap', '.jr-chart canvas over .jr-figs', chart.y + chart.height - figs.y)] : [];
}

/**
 * The add-panel menu: inside the window, its last module reachable by scrolling it; closed by Escape, by a click
 * outside it and by the window resizing.
 */
/** The ticket's ladder in the gap input, 20 legs, Same qty off: its leg list. */
async function ladderList(page) {
  await page.locator('.ct-dock .ct-types select').selectOption('ladder', { timeout: 4000 });
  const rungs = page.locator('.ct-dock .ct-rungs input');
  await rungs.fill('20');
  await rungs.press('Tab');
  await page.locator('.ct-dock .ct-same input').uncheck({ timeout: 4000 });
  await page.waitForTimeout(400);
}

/**
 * The order ticket's body scrolls inside it (docs/design/order-ticket.md): scrolled to its end by the wheel over it, the
 * last of it shows, and the header and the footer (the place button) stay in the window throughout.
 */
async function ticketScrolls(page) {
  const out = [];
  const vp = viewportOf(page);
  const body = page.locator('.ct-dock .ct-body');
  const box = await body.boundingBox();
  if (!box) return [issue('missing', '.ct-dock .ct-body', 0)];
  await page.mouse.move(box.x + 40, box.y + Math.min(40, box.height / 2));
  for (let i = 0; i < 15; i++) await page.mouse.wheel(0, 400);
  await page.waitForTimeout(400);
  const m = await body.evaluate((b) => ({ top: b.scrollTop, max: b.scrollHeight - b.clientHeight }));
  if (m.max > 1 && m.top < m.max - 1) out.push(issue('clipped', '.ct-dock .ct-body (does not scroll to its end)', m.max - m.top));
  for (const sel of ['.ct-dock .ct-head', '.ct-dock .ct-go']) {
    const b = await page.locator(sel).first().boundingBox();
    if (!b || b.y < -1 || b.y + b.height > vp.height + 1) out.push(issue('outside', `${sel} (window)`, b ? Math.max(-b.y, b.y + b.height - vp.height) : 0));
  }
  return out;
}

async function addMenuReach(page) {
  const out = [];
  const menu = page.locator('.tabtools .menu');
  const vp = viewportOf(page);
  const box = await menu.boundingBox();
  if (!box) return [issue('missing', '.tabtools .menu', 0)];
  if (box.y < -1 || box.y + box.height > vp.height + 1) out.push(issue('outside', '.tabtools .menu (window)', Math.max(-box.y, box.y + box.height - vp.height)));
  await menu.evaluate((m) => (m.scrollTop = m.scrollHeight));
  const last = await menu.locator('button').last().boundingBox();
  if (!last || last.y + last.height > box.y + box.height + 1 || last.y + last.height > vp.height + 1) out.push(issue('clipped', '.tabtools .menu last module', last ? last.y + last.height - Math.min(vp.height, box.y + box.height) : 0));
  const reopen = async () => {
    await page.locator('.tabs').last().locator('.tabtools .iconbtn').first().click();
    await page.waitForTimeout(250);
  };
  const shut = async (how, act) => {
    if (!(await menu.count())) await reopen();
    await act();
    await page.waitForTimeout(250);
    if (await menu.count()) out.push(issue('stays', `.tabtools .menu after ${how}`, 0));
  };
  await shut('Escape', () => page.keyboard.press('Escape'));
  await shut('a click outside', () => page.mouse.click(vp.width / 3, vp.height / 3));
  await shut('a window resize', () => page.setViewportSize({ width: vp.width - 40, height: vp.height - 20 }));
  await page.setViewportSize(vp);
  return out;
}

async function auditScene(browser, screen, viewport, extra, [scene, root, open, more = {}]) {
  const { context, page } = await newPage(browser, viewport, extra);
  // Every section opens as a drawer only when the layout does not hold it: the drawers on a chart alone.
  const doc = more.doc ?? (scene.startsWith('drawer-') || scene === 'order-ticket' ? workspaceWith({ type: 'chart' }) : null);
  if (doc)
    await context.addInitScript((doc) => {
      if (sessionStorage.getItem('audit-doc')) return;
      sessionStorage.setItem('audit-doc', '1');
      localStorage.setItem('tradoor:workspace', JSON.stringify(doc));
    }, doc);
  await page.goto(BASE, { waitUntil: 'load' });
  await page.waitForTimeout(3000);
  // The app's own first workspace, in the font asked for.
  if (FONT && !doc) {
    await page.evaluate((font) => {
      const d = JSON.parse(localStorage.getItem('tradoor:workspace'));
      localStorage.setItem('tradoor:workspace', JSON.stringify({ ...d, savedAt: Date.now() + 86_400_000, theme: { ...d.theme, 'ui.font': font } }));
    }, FONT);
    await page.reload({ waitUntil: 'load' });
    await page.waitForTimeout(3000);
  }
  try {
    await open(page);
  } catch (e) {
    return; // Not on this screen (the phone has no top bar sections, say).
  }
  await settle(page);
  await page.waitForTimeout(300);
  if (!(await page.locator(root).count())) return;
  const name = `${scene}@${screen}`;
  const shoot = async (suffix = '') => {
    if (!SHOTS) return;
    const box = root === 'body' ? null : await page.locator(root).first().boundingBox();
    await page.screenshot({ path: join(OUT, `app-${scene}${suffix}-${screen}.png`), clip: box ? { x: Math.max(0, box.x - 4), y: Math.max(0, box.y - 4), width: Math.min(box.width + 8, viewport.width), height: Math.min(box.height + 8, viewport.height) } : undefined });
  };
  record(name, await page.evaluate(inspect, root), screen);
  await shoot();
  if (more.check) record(name, { issues: await more.check(page), scrollers: [] }, screen);
  // Settings, and a chart's own: every section of it.
  if (scene === 'settings' || scene === 'chart-settings') {
    const n = await page.locator('.set-nav button').count();
    for (let i = 0; i < n; i++) {
      await page.locator('.set-nav button').nth(i).click();
      await page.waitForTimeout(600);
      record(name, await page.evaluate(inspect, root), `${screen}#${i}`);
      await shoot(`-${i}`);
    }
  }
  await context.close();
}

/** A case that could not be checked counts as an issue: a clean report means every case was looked at. */
function fail(where, e) {
  console.log(`${where}: ${e.message.split('\n')[0]}`);
  record(where, { issues: [{ kind: 'error', sig: e.message.split('\n')[0], px: 0, text: '', extra: '' }], scrollers: [] }, '-');
}

/** Runs the jobs `n` at a time. */
async function pool(jobs, n) {
  const queue = [...jobs];
  await Promise.all(Array.from({ length: n }, async () => {
    for (let job = queue.shift(); job; job = queue.shift()) await job();
  }));
}

// The server first: a preview still starting refuses every page.
for (let i = 0; ; i++) {
  try {
    await fetch(BASE);
    break;
  } catch {
    if (i === 30) {
      console.error(`nothing answers at ${BASE}: start \`npx vite preview --port 4173\` first`);
      process.exit(2);
    }
    await new Promise((r) => setTimeout(r, 1000));
  }
}
const browser = await chromium.launch();
const jobs = [];
if (!args.includes('--no-panels'))
  for (const [name, panel] of PANELS) {
    if (ONLY.length && !ONLY.includes(name) && !ONLY.includes(panel.type)) continue;
    jobs.push(async () => {
      await auditPanel(browser, name, panel).catch((e) => fail(name, e));
      console.log(`${name}: ${Object.keys(report.panels[name]?.issues ?? {}).length} issue(s)`);
    });
  }
if (!args.includes('--no-app'))
  for (const [screen, viewport, extra] of SCREENS)
    for (const scene of SCENES) {
      if (ONLY.length && !ONLY.includes(scene[0])) continue;
      jobs.push(async () => {
        await auditScene(browser, screen, viewport, extra, scene).catch((e) => fail(`${scene[0]}@${screen}`, e));
      });
    }
try {
  await pool(jobs, Number(opt('jobs', '4')));
} finally {
  await browser.close();
}

for (const [where, r] of Object.entries(report.panels)) for (const i of Object.values(r.issues)) allIssues.push({ where, ...i });
writeFileSync(join(OUT, 'report.json'), JSON.stringify(report, null, 1));
const lines = allIssues.map((i) => `${i.where.padEnd(30)} ${i.kind.padEnd(8)} ${String(i.px).padStart(4)}px  ${i.sig}  “${i.text}” ${i.extra ? `[${i.extra}]` : ''} @ ${i.sizes.join(' ')}`);
const scrollers = Object.entries(report.panels).flatMap(([w, r]) => r.scrollers.map((s) => `${w.padEnd(30)} ${s}`));
writeFileSync(join(OUT, 'report.txt'), `${lines.join('\n')}\n\nSideways scrollers (intended; check they are tables or strips):\n${scrollers.join('\n')}\n`);
console.log(`\n${allIssues.length} issue(s); report in ${join(OUT, 'report.txt')}`);
process.exit(allIssues.length ? 1 : 0);
