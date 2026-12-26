#!/usr/bin/env node
/**
 * Contrast audit: every panel, drawer, dialog, menu and popover, under every
 * theme the app ships, checked for text a person cannot read. For each visible
 * text node it works out the colour the text is drawn in and the background it
 * is drawn on (walking the boxes behind it, alpha and opacity included, the
 * chart's colour where a canvas is behind), and measures the WCAG contrast
 * ratio — at rest, while hovered, while pressed (:active), and with keyboard
 * focus; picked controls (.on, aria-pressed/selected) are measured as they show.
 *
 * Flags, by kind:
 *   critical    text under 1.5:1 — as good as invisible
 *   text        under 4.5:1 (3:1 for large text: 24px, or 18.66px bold)
 *   icon        an icon-only control under 3:1 (WCAG 1.4.11)
 *   placeholder an empty field's placeholder under 4.5:1
 *   hover-worse hovering made the text lose contrast and drop under the bar
 *   focus-none  keyboard focus changes nothing that shows
 *   focus-low   the focus ring under 3:1 against what is around it
 *   disabled-same a disabled control drawn exactly like an enabled one
 * Disabled controls' own text is exempt (WCAG 1.4.3) and listed apart.
 *
 * Not run in CI. Against a built app served by `vite preview`:
 *
 *   cd web && deno task build && npx vite preview --port 4173 &
 *   NODE_PATH=$(npm root -g) node scripts/contrast-audit.mjs --out /tmp/contrast
 *
 * Options: --base URL (default http://127.0.0.1:4173/), --out DIR,
 * --themes stonky-lime,daylight (theme ids or names; default every theme),
 * --only chart,watchlist,settings (scene names), --no-shots, --no-hover,
 * --no-focus, --jobs N (pages at once, default 3), --shard K/N (only every
 * Nth job from the Kth: run N of these at once, same --out, then --merge),
 * --pictures (no measuring: a picture of each scene, at 2×, in DIR/pictures).
 * A full run (25 themes) takes 20–30 min; split it, e.g.:
 *
 *   for k in 1 2 3; do node scripts/contrast-audit.mjs --out /tmp/contrast --shard $k/3 --jobs 2 & done; wait
 *   node scripts/contrast-audit.mjs --out /tmp/contrast --merge
 *
 * The report is DIR/report.json and DIR/report.txt, screenshots of each
 * failure beside them; exit code 1 when a failure remains.
 * All `/api` calls are answered by scripts/audit-mocks.mjs.
 */
import { createRequire } from 'node:module';
import { mkdirSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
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
const list = (name) => opt(name, '').split(',').map((s) => s.trim()).filter(Boolean);
const BASE = opt('base', 'http://127.0.0.1:4173/');
const OUT = opt('out', '/tmp/contrast-audit');
const ONLY = list('only');
const THEME_PICK = list('themes').map((s) => s.toLowerCase());
const SHOTS = !args.includes('--no-shots');
const HOVER = !args.includes('--no-hover');
const FOCUS = !args.includes('--no-focus');
const JOBS = Number(opt('jobs', '3'));
const [SHARD, SHARDS] = (opt('shard', '1/1')).split('/').map(Number);
const MERGE = args.includes('--merge');
const PICTURES = args.includes('--pictures');
const PART = SHARDS > 1 ? `-s${SHARD}of${SHARDS}` : '';
const VIEW = { width: 1440, height: 900 };
mkdirSync(OUT, { recursive: true });

const WATCHLIST = ['#Indices', 'index:NIFTY_50_NSEI', 'index:SENSEX', '#Capital goods', MOCK_STOCK, 'index:RELIANCE_NS', 'index:BAJAJ_AUTO_NS', 'index:SAILIFE_NS', 'index:KAYNES_NS'];

/** Flags, colour names and a note for the watchlist's scenes: the workspace's own (lib/watch-store). */
const WL_FLAGS = { 'index:RELIANCE_NS': 'red', [MOCK_STOCK]: 'red', 'index:KAYNES_NS': 'green', 'index:SENSEX': 'blue' };
const WL_DOC = { watch: { lists: [], flags: {}, names: { red: 'PDH tomorrow', green: 'In trade' }, notes: { 'index:RELIANCE_NS': 'Break of 1,450 on volume; results Friday', [MOCK_STOCK]: 'Above PDH: hold' } } };
const wl = (more = {}) => ({ type: 'watchlist', markets: WATCHLIST, flags: WL_FLAGS, _doc: WL_DOC, ...more });
/** The catalogue as the server sends it, a few markets: what the import matches against. */
const CATALOG = { updatedAt: 0, venues: [], columns: ['symbol', 'base', 'quote', 'priceDecimals', 'quoteVolume24h', 'lastPrice', 'changePct', 'native', 'name', 'class'], markets: { index: [['RELIANCE_NS', 'RELIANCE', 'INR', 2, null, 1452.3, 0.4, null, 'Reliance Industries', 'stock'], ['M_M_NS', 'M&M', 'INR', 2, null, 3010, 1.1, null, 'Mahindra & Mahindra', 'stock'], ['NIFTY_50_NSEI', 'NIFTY 50', 'INR', 2, null, 24100, 0.2, null, 'NIFTY 50', 'index'], ['SENSEX', 'SENSEX', 'INR', 2, null, 80100, 0.1, null, 'SENSEX', 'index']] } };

/** "My colours" in the colour picker's scenes: light, dark and vivid, against every theme. */
const SAVED_COLOURS = ['#e040fb', '#00e676', '#ff6d00', '#ffffff', '#000000', '#2962ff'];

/** Every panel type, filling the workspace. */
const PANELS = [
  ['chart', { type: 'chart' }],
  ['chart-volcandles', { type: 'chart', volCandles: true }],
  ['chart-bars', { type: 'chart', bars: true, barVol: true }],
  // Relative strength vs index in its pane, as a line and as % performance (lib/rs-index).
  ['chart-rs', { type: 'chart', studies: 'fx-tradoor.rsindex' }],
  // The price pane maximized over RSI and MACD: its Restore button shown at the pane's top right, their values in the main legend.
  ['chart-panemax', { type: 'chart', studies: 'rsi:14,macd:12:26:9', legendShut: false, paneMax: 'price' }],
  ['chart-rs-pct', { type: 'chart', studies: 'fx-tradoor.rsindex:1:2' }],
  // The owner's Pine ports: an overlay with its table and coloured candles, two panes with a table and a label.
  ['chart-emaribbon', { type: 'chart', studies: 'fx-tradoor.emaribbon' }],
  ['chart-dpz', { type: 'chart', studies: 'fx-tradoor.dpz' }],
  ['chart-rsiribbon', { type: 'chart', studies: 'fx-tradoor.rsiribbon' }],
  ['chart-trendstrength', { type: 'chart', studies: 'fx-tradoor.trendstrength' }],
  // The volatility forecast's band on the candles (sources/expmove.frost), the info box's "Exp. move" beside it.
  ['chart-expmove', { type: 'chart', studies: 'fx-tradoor.expmove', legendShut: false }],
  // An index's chart with the info box turned on: Smoothness alone.
  ['chart-index-info', { type: 'chart', market: 'index:NIFTY_BANK_NSEI', link: null, infoShut: false }],
  // Pocket Pivot Volume along the price pane's foot: its labels, Q/Y marks and table in the theme's colours (sources/ppv.frost).
  ['chart-ppv', { type: 'chart', studies: 'fx-tradoor.ppv', legendShut: false }],
  ['pulse', { type: 'pulse' }],
  ['stock360', { type: 'stock360' }],
  ['watchlist', { type: 'watchlist', markets: WATCHLIST }],
  ['screener', { type: 'screener', exchange: 'nse', screen: 'minervini' }],
  // Setup quality hidden (the check found no lift): its note and "How this works" instead of the column.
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
  ['seasonality', { type: 'seasonality' }],
  // Sectors' Seasonality: the rank tints (the accent by fifths), NIFTY 50's row and the legend; months' averages.
  ['sectors-season', { type: 'sectors', season: true }],
  ['sectors-season-months', { type: 'sectors', season: true, ss: { src: 'sector', unit: 'month' } }],
  // Stonky's sectors over every year: before 2018 (Dhan's daily bars) in italics left of a dashed line, the History chooser.
  ['sectors-season-older', { type: 'sectors', season: true, ss: { src: 'sector' } }],
  ['holdings', { type: 'holdings', source: 'both', view: 'gains' }],
  // The tradebook's trades figured: tinted bars, groups too small to judge in grey, a trade held out.
  ['holdings-analytics', { type: 'holdings', source: 'csv', view: 'analytics' }],
  ['holdings-since', { type: 'holdings', source: 'csv', view: 'analytics', _prefs: { 'trade-analytics-view': 'since', 'trade-analytics-since': '2026-11-01' } }],
  ['holdings-after', { type: 'holdings', source: 'csv', view: 'analytics', _prefs: { 'trade-analytics-view': 'after' } }],
  // His buys with other exits, and weekly RSI on every stock: both of its tables of figures.
  ['holdings-exits', { type: 'holdings', source: 'csv', view: 'analytics', _prefs: { 'trade-analytics-view': 'exits' } }],
  ['holdings-exits-real', { type: 'holdings', source: 'csv', view: 'analytics', _prefs: { 'trade-analytics-view': 'exits', 'trade-analytics-exit-money': 'real', 'trade-analytics-build-on': 'all', 'trade-analytics-build-held': 'held12' } }],
  ['account-orders', { type: 'account', tab: 'orders' }],
  ['account-funds', { type: 'account', tab: 'funds' }],
  ['tradeplan', { type: 'tradeplan' }],
  ['journal', { type: 'journal' }],
  ['edgelab', { type: 'edgelab', tab: 'run' }],
  ['edgelab-results', { type: 'edgelab', tab: 'results' }],
  ['edgelab-momentum', { type: 'edgelab', tab: 'results', runId: '20261217-071500-c3d4e5' }],
  ['winnerstudy', { type: 'winnerstudy', market: 'index:CO16_NS' }],
  ['winnerstudy-eye', { type: 'winnerstudy', market: 'index:CO16_NS', ws: { mode: 'eye' } }],
  ['edgelab-winners', { type: 'edgelab', tab: 'results', runId: '20261225-221500-e5f6a7' }],
  ['edgelab-coverage', { type: 'edgelab', tab: 'coverage' }],
  ['filings', { type: 'filings', scope: 'all' }],
  ['financials', { type: 'financials' }],
  ['financials-profit-loss', { type: 'financials', view: 'profit-loss' }],
  ['financials-balance-sheet', { type: 'financials', view: 'balance-sheet' }],
  ['financials-cash-flow', { type: 'financials', view: 'cash-flow' }],
  ['financials-ratios', { type: 'financials', view: 'ratios' }],
  ['financials-shareholding', { type: 'financials', view: 'shareholding' }],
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

function workspaceWith({ _doc, _signedIn, _prefs, ...panel }, theme) {
  return {
    ..._doc,
    v: 1,
    name: 'Audit',
    savedAt: Date.now() + 86_400_000,
    root: { kind: 'tabs', id: 'tabs-audit', panels: ['p-audit'], active: 'p-audit' },
    panels: { 'p-audit': { link: 'green', market: MOCK_STOCK, timeframe: '1d', ...(panel.type === 'chart' ? { buySell: true } : {}), ...panel } },
    links: { green: { market: MOCK_STOCK, timeframe: '1d' } },
    ownTimeframes: true,
    theme,
  };
}

const click = (sel, wait = 1200) => async (page) => {
  await page.locator(sel).first().click({ timeout: 4000 });
  await page.waitForTimeout(wait);
};
const unfold = async (page) => {
  await page.locator('.el-fold').first().waitFor({ timeout: 8000 });
  await page.evaluate(() => document.querySelectorAll('.el-fold').forEach((d) => (d.open = true)));
  await page.waitForTimeout(500);
};
/** Edge Lab's Winners study: a case opened, as it is with a week pointed at, and as a table. */
const winnerStory = async (page) => {
  await page.locator('.wn-cases .pick').first().click({ timeout: 8000 });
  await page.waitForSelector('.wn-strips', { timeout: 6000 });
  await page.locator('.wn-strips').focus();
  for (let i = 0; i < 30; i++) await page.keyboard.press('ArrowRight');
  await page.waitForTimeout(400);
};
const winnerWeeks = async (page) => {
  await winnerStory(page);
  await page.locator('.wn-story button', { hasText: 'Table' }).click();
  await page.waitForTimeout(400);
};
const menuItem = (label) => async (page) => {
  await click('.tsb .layout-at .tsb-btn', 600)(page);
  await page.locator('.tsb-menu button', { hasText: label }).first().click({ timeout: 4000 });
  await page.waitForTimeout(1800);
};

/** The full order ticket from the chart's BUY or SELL button: the quick popover expanded once (remembered). */
/** The Alerts panel in a tab beside the chart, and a new alert begun on it. */
async function alertForm(page) {
  await page.locator('.tabs .tabtools .iconbtn').first().click();
  await page.locator('.tabtools .menu button', { hasText: /^Alerts/ }).click();
  await click('.al-add', 900)(page);
}

/** A horizontal level, a third of the way down the chart; the mocks keep it. */
async function drawLevel(page) {
  const kept = [];
  await page.route('**/api/drawings**', (r) => {
    if (r.request().method() !== 'POST') return r.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify({ count: kept.length, drawings: kept }) });
    kept.push({ ...r.request().postDataJSON(), id: kept.length + 1, createdAt: Date.now() });
    return r.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify({ drawing: kept.at(-1) }) });
  });
  const box = await page.locator('.tabs .panelbody canvas').first().boundingBox();
  await page.keyboard.press('Alt+h');
  await page.mouse.click(box.x + box.width * 0.5, box.y + box.height * 0.3);
  await page.waitForTimeout(800);
}

/** An alert on the chart's stock in sight, and a right-click on its line. */
async function alertMenu(page) {
  const box = await page.locator('.tabs .panelbody canvas').first().boundingBox();
  await page.route('**/api/alerts', (r) => {
    if (r.request().method() !== 'POST') return r.fallback();
    const alert = { message: null, active: true, triggeredAt: null, triggerPrice: null, style: {}, repeat: false, armed: true, startPrice: null, ...r.request().postDataJSON(), id: 901, createdAt: Date.now() };
    return r.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify({ alert }) });
  });
  const [x, y] = [box.x + box.width * 0.4, box.y + box.height * 0.35];
  await page.mouse.move(x, y);
  await page.waitForTimeout(400);
  await page.keyboard.press('Alt+a');
  await page.waitForTimeout(900);
  // The Alerts panel has opened beside the chart, which is narrower and scaled again: its line is looked for.
  const now = await page.locator('.chartcol .canvasbox canvas').first().boundingBox();
  for (let at = 40; at < now.height * 0.7; at += 3) {
    await page.mouse.move(now.x + 100, now.y + at);
    await page.waitForTimeout(25);
    if (await page.locator('.alert-label').count()) break;
  }
  await page.waitForTimeout(200);
  await page.mouse.down({ button: 'right' });
  await page.mouse.up({ button: 'right' });
  await page.waitForTimeout(500);
  if (!/Line style/.test(await page.locator('.menu').first().innerText())) throw new Error('the menu is not the alert’s');
}

async function fullTicket(page, side) {
  await page.evaluate(() => localStorage.setItem('tradoor:ticket-full', '1'));
  await click(`.tabs .panelbody .ct-q-${side}`, 1500)(page);
}

/**
 * What is opened over the workspace: [name, root selector, panel under it (null: the default layout), how to open it].
 * `settings` is audited section by section.
 */
/** A stop planned for the mock tradebook's KAYNES, as this browser keeps one. */
const MY_STOP = JSON.stringify({ INE000K01: { price: 5_400, on: '2026-12-01', how: 'price', symbol: 'KAYNES', isin: 'INE000K01010', alert: null, now: 5_400 } });

const SCENES = [
  ['workspace', 'body', null, async () => {}],
  ['broker-popover', '.bk-pop', null, click('.bk-btn')],
  ['more-menu', '.tsb-menu', null, click('.tsb .layout-at .tsb-btn')],
  ['command-palette', '.dialog', null, async (page) => {
    await page.keyboard.press('/');
    await page.waitForTimeout(800);
  }],
  ...['NSE Paper', 'Account', 'Journal', 'Screener', 'Pulse'].map((label) => [`drawer-${label.toLowerCase().replace(/ /g, '-')}`, '.sdr', { type: 'chart' }, click(`.tsb-btn[aria-label="${label}"]`, 2000)]),
  ...['Stock 360', 'Financials', 'Holdings', 'Sectors'].map((label) => [`drawer-${label.toLowerCase().replace(/ /g, '-')}`, '.sdr', { type: 'chart' }, menuItem(label)]),
  ['order-ticket', '.dialog', { type: 'chart' }, async (page) => {
    await click('.tsb-btn[aria-label="NSE Paper"]')(page);
    await page.locator('.sdr .tp-btn', { hasText: /order/i }).first().click({ timeout: 4000 });
    await page.waitForTimeout(1200);
  }],
  ['chart-menu', '.menu', { type: 'chart' }, async (page) => {
    const box = await page.locator('.tabs .panelbody canvas').first().boundingBox();
    await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2, { button: 'right' });
    await page.waitForTimeout(600);
  }],
  ['chart-style-menu', '.type-menu', { type: 'chart', bars: true, barVol: true }, click('.chart-type')],
  // An indicator's settings: its Inputs, then its Style.
  ['study-inputs', '.ind-settings', { type: 'chart', legendShut: false, studies: 'fx-tradoor.ppv' }, async (page) => {
    await page.locator('.chartcol .legend .layer', { hasText: 'Pocket Pivot Volume' }).first().locator('button[aria-label="Settings"]').click({ timeout: 6000, force: true });
    await page.waitForSelector('.ind-settings .drow', { timeout: 6000 });
    await page.waitForTimeout(400);
  }],
  ['study-style', '.ind-settings', { type: 'chart', legendShut: false, studies: 'fx-tradoor.ppv' }, async (page) => {
    await page.locator('.chartcol .legend .layer', { hasText: 'Pocket Pivot Volume' }).first().locator('button[aria-label="Settings"]').click({ timeout: 6000, force: true });
    await page.waitForSelector('.ind-settings .drow', { timeout: 6000 });
    await page.locator('.ind-settings [role=tab]', { hasText: 'Style' }).click();
    await page.waitForTimeout(400);
  }],
  // A drawing's settings on the Text tab: colour, size, Bold and Italic, its text and the two alignment lists.
  ['drawing-text', '.dsettings', { type: 'chart' }, drawingTextTab],
  // A Text's words as they are typed, some in a colour of their own, and its settings.
  ['text-new', '.ct', { type: 'chart' }, drawingWords(false, true)],
  ['text-note', '.ct', { type: 'chart' }, drawingWords(false)],
  ['text-settings', '.dsettings', { type: 'chart' }, drawingWords(true)],
  // Markup's toolbar (markup/Markup): a rectangle's colour, thickness and inside; then a text's size and label, picked.
  ['markup', '.mk-bar', { type: 'chart' }, async (page) => {
    await click('.topbar [data-tip^="Mark up"]', 600)(page);
    await page.keyboard.press('r');
    await page.mouse.move(500, 500);
    await page.mouse.down();
    await page.mouse.move(700, 600, { steps: 4 });
    await page.mouse.up();
    await page.locator('.mk-bar [data-tip^="Tinted"]').click();
  }],
  ['markup-text', '.mk-bar', { type: 'chart' }, async (page) => {
    await click('.topbar [data-tip^="Mark up"]', 600)(page);
    await page.keyboard.press('t');
    await page.mouse.click(500, 500);
    await page.keyboard.type('Base');
    await page.keyboard.press('Escape');
    await page.locator('.mk-bar button', { hasText: 'Label' }).click();
    await page.mouse.move(2, 2);
  }],
  // Trading from a stock's chart on paper (trade/ChartTrade, docs/design/order-ticket.md v6): the BUY/SELL buttons, the
  // quick order popover, the full ticket's cards (a sell's too, with its broker's own fields under Advanced), its review
  // in the order preview card, a target in R.
  ['chart-trade-buttons', '.ct-quick', { type: 'chart' }, async (page) => {
    await page.waitForSelector('.ct-quick', { timeout: 6000 });
  }],
  ['chart-ticket-quick', '.ct-dock', { type: 'chart' }, click('.tabs .panelbody .ct-q-buy', 1500)],
  ['chart-ticket', '.ct-dock', { type: 'chart' }, async (page) => {
    await fullTicket(page, 'buy');
    await page.locator('.ct-dock [data-field="target"] .ct-add').first().click({ timeout: 4000 });
    await page.waitForTimeout(300);
  }],
  // The ticket's volatility line under the stop (trade/VolHint): a normal day's move, the stop against it, "Suggest
  // stop", and "How this works" opened with its check.
  ['chart-ticket-vol', '.ct-dock', { type: 'chart' }, async (page) => {
    await fullTicket(page, 'buy');
    await page.locator('.ct-dock .ct-vol-how summary').click({ timeout: 4000 });
    await page.locator('.ct-dock .ct-vol-how summary').scrollIntoViewIfNeeded();
    await page.waitForTimeout(500);
  }],
  ['chart-ticket-sell', '.ct-dock', { type: 'chart' }, async (page) => {
    await fullTicket(page, 'sell');
    await page.locator('.ct-dock .ct-broker select').first().selectOption('dhan', { timeout: 4000 });
    await page.locator('.ct-dock .ct-adv').click();
    await page.waitForTimeout(400);
  }],
  ['chart-ticket-review', '.ct-dock', { type: 'chart' }, async (page) => {
    await fullTicket(page, 'buy');
    await page.locator('.ct-dock .ct-go').click({ timeout: 4000 });
    await page.waitForTimeout(600);
  }],
  // Its exit area opened on Thirds (docs/design/exit-plans.md): the presets, the targets' table, breakeven and the trail;
  // then a custom plan with a time exit.
  ['chart-ticket-exit', '.ct-dock', { type: 'chart' }, async (page) => {
    await fullTicket(page, 'buy');
    await page.locator('.ct-dock .ct-exit-toggle').first().click({ timeout: 4000 });
    await page.locator('.ct-dock .ct-presets button', { hasText: 'Thirds' }).click({ timeout: 4000 });
    await page.waitForTimeout(400);
  }],
  ['chart-ticket-exit-custom', '.ct-dock', { type: 'chart' }, async (page) => {
    await fullTicket(page, 'buy');
    await page.locator('.ct-dock .ct-exit-toggle').first().click({ timeout: 4000 });
    await page.locator('.ct-dock .ct-presets button', { hasText: 'Custom' }).click({ timeout: 4000 });
    await page.locator('.ct-dock .ct-tp-add').click({ timeout: 4000 });
    await page.locator('.ct-dock .ct-opt-time input[type=checkbox]').check({ timeout: 4000 });
    await page.waitForTimeout(400);
  }],
  // Its entries (docs/design/entries.md): a breakout on a 5-min close for MTF (how long it waits), a ladder weighted lower.
  ['chart-ticket-breakout', '.ct-dock', { type: 'chart' }, async (page) => {
    await fullTicket(page, 'buy');
    await page.locator('.ct-dock .ct-types select').selectOption('breakout', { timeout: 4000 });
    await page.locator('.ct-dock .ct-on button', { hasText: '5-min close' }).click({ timeout: 4000 });
    await page.locator('.ct-dock .ct-pick select[aria-label=Product]').selectOption('mtf', { timeout: 4000 });
    await page.waitForTimeout(400);
  }],
  ['chart-ticket-ladder', '.ct-dock', { type: 'chart' }, async (page) => {
    await fullTicket(page, 'buy');
    await page.locator('.ct-dock .ct-types select').selectOption('ladder', { timeout: 4000 });
    await page.locator('.ct-dock .ct-lin button', { hasText: 'Range' }).click({ timeout: 4000 });
    await page.locator('.ct-dock [data-field="split"] input[type=range]').focus({ timeout: 4000 });
    await page.keyboard.press('End');
    await page.waitForTimeout(400);
  }],
  // The gap input (the default): Same qty off, its rung list's grey fields (one left empty: its placeholder), a target per rung.
  ['chart-ticket-ladder-gap', '.ct-dock', { type: 'chart' }, async (page) => {
    await fullTicket(page, 'buy');
    await page.locator('.ct-dock .ct-types select').selectOption('ladder', { timeout: 4000 });
    await page.locator('.ct-dock .ct-modes select').last().selectOption('pct', { timeout: 4000 });
    await page.locator('.ct-dock .ct-same input').uncheck({ timeout: 4000 });
    await page.waitForTimeout(400);
  }],
  // The same ladder with Same qty on, a target per rung (the preview table's Stop and Target columns), then reviewed:
  // the order preview card becomes the review, the footer Edit and Place.
  ['chart-ticket-ladder-review', '.ct-dock', { type: 'chart' }, async (page) => {
    await fullTicket(page, 'buy');
    await page.locator('.ct-dock .ct-types select').selectOption('ladder', { timeout: 4000 });
    await page.locator('.ct-dock .ct-modes select').last().selectOption('pct', { timeout: 4000 });
    await page.locator('.ct-dock .ct-go').click({ timeout: 4000 });
    await page.waitForTimeout(600);
  }],
  // The plan's sliders (v8): the stop in normal days' moves (its noise zone, ticks, verdict), a target at 2R, the
  // market regime's scaling said with its why, the quantity nudged (risk now, Size by risk again), the risk focused.
  ['chart-ticket-sliders', '.ct-dock', { type: 'chart' }, async (page) => {
    await fullTicket(page, 'buy');
    await page.locator('.ct-dock .ct-sl-units button', { hasText: '× move' }).click({ timeout: 4000 });
    await page.locator('.ct-dock [data-field="target"] .ct-add').click({ timeout: 4000 });
    await page.locator('.ct-dock [data-field="qty"] .ct-pm').last().click({ timeout: 4000 });
    await page.locator('.ct-dock [data-field="risk"] input[type=range]').focus();
    await page.waitForTimeout(300);
  }],
  // Sized at 2% of capital, held back by Trade Plan's largest position: the cap's note in warning ink (v7).
  ['chart-ticket-capped', '.ct-dock', { type: 'chart' }, async (page) => {
    await fullTicket(page, 'buy');
    const risk = page.locator('.ct-dock [aria-label="Risk, percent of capital"]');
    await risk.fill('2', { timeout: 4000 });
    await risk.press('Tab');
    await page.waitForSelector('.ct-dock .ct-cap', { timeout: 4000 });
  }],
  ['watchlist-menu', '.menu', { type: 'watchlist', markets: WATCHLIST }, async (page) => {
    await page.locator('.wl-row').nth(1).click({ button: 'right', timeout: 4000 });
    await page.waitForTimeout(600);
  }],
  // The watchlist grouped by flag (renamed colours, notes); filtered and sorted with the chips shown; rows picked.
  ['watchlist-byflag', '.tabs .panelbody', wl({ view: 'flag' }), async (page) => {
    await page.waitForSelector('.wl-fgroup', { timeout: 6000 });
  }],
  ['watchlist-filter', '.tabs .panelbody', wl({ filter: ['red', 'none'], sort: { col: 'sym', dir: 1 } }), async (page) => {
    await page.waitForSelector('.wl-chips', { timeout: 6000 });
  }],
  ['watchlist-picked', '.tabs .panelbody', wl(), async (page) => {
    await page.locator('.wl-row').nth(1).click({ timeout: 4000 });
    await page.locator('.wl-row').nth(3).click({ modifiers: ['Shift'] });
    await page.mouse.move(2, 2);
    await page.waitForTimeout(300);
  }],
  ['watchlist-note', '.wl-notebox', wl(), async (page) => {
    await page.locator('.wl-row').nth(4).click({ timeout: 4000 });
    await page.keyboard.press('n');
    await page.waitForTimeout(400);
  }],
  // The same box from the row's menu, Add a note…: the menu closes, and the box opens where it was (a page error once).
  ['watchlist-note-menu', '.wl-notebox', wl(), async (page) => {
    await page.locator('.wl-row').nth(5).click({ button: 'right', timeout: 4000 });
    await page.locator('.wl-menu button', { hasText: 'note' }).first().click();
    await page.waitForTimeout(400);
  }],
  ['watchlist-lists', '.wl-lists', wl(), click('.wl-listbtn', 600)],
  ['watchlist-names', '.wl-names', wl({ filter: ['red'] }), click('.wl-namesbtn', 600)],
  ['watchlist-import', '.dialog.wl-io', wl(), async (page) => {
    await page.route('**/api/catalog*', (r) => r.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(CATALOG) }));
    await click('.wl-listbtn', 400)(page);
    await page.locator('.wl-lists button', { hasText: 'Import' }).first().click({ timeout: 4000 });
    await page.waitForTimeout(800);
    await page.locator('.wl-iotext').fill('###Breakouts,NSE:RELIANCE,NSE:M&M,NASDAQ:AAPL\n###Indices,NSE:NIFTY,BSE:SENSEX');
    await page.waitForTimeout(800);
  }],
  ['watchlist-export', '.dialog.wl-io', wl(), async (page) => {
    await click('.wl-listbtn', 400)(page);
    await page.locator('.wl-lists button', { hasText: 'Export' }).first().click({ timeout: 4000 });
    await page.waitForTimeout(800);
  }],
  // A symbol's flag in the chart's header, its colours picked from.
  // Crypto Paper (the training view) over the workspace, from its top-bar button.
  ['paper-trading', '.journal.training', null, click('button.item:has-text("Crypto Paper")', 2500)],
  // Setup quality: Edge Lab's Quality filter view, and Stock 360's line with its tooltip open.
  // Each study's results, every table unfolded.
  ['edgelab-tracking-open', '.tk .el-chart', { type: 'edgelab', tab: 'tracking' }, unfold],
  ['edgelab-parts-open', '.sp', { type: 'edgelab', tab: 'results', runId: '20261225-211500-d4e5f6' }, unfold],
  ['edgelab-my-entry-open', '.sp', { type: 'edgelab', tab: 'results', runId: '20261225-191500-c1d2e3' }, unfold],
  ['edgelab-winners-open', '.wn', { type: 'edgelab', tab: 'results', runId: '20261225-221500-e5f6a7' }, unfold],
  ['winnerstudy-export', '.wsx', { type: 'winnerstudy', market: 'index:CO16_NS' }, click('.ws-head .el-btn', 800)],
  ['winnerstudy-settings', '.cs-dialog', { type: 'winnerstudy', market: 'index:CO16_NS' }, async (page) => { await click('.ws-pop > button', 200)(page); await page.locator('.ws-show button', { hasText: 'All settings' }).click(); await page.waitForTimeout(1200); }],
  ['winnerstudy-show', '.ws-show', { type: 'winnerstudy', market: 'index:CO16_NS' }, click('.ws-pop > button', 300)],
  ['winnerstudy-more', '.ws-more[open]', { type: 'winnerstudy', market: 'index:CO16_NS' }, click('.ws-more summary', 500)],
  ['edgelab-winners-story', '.wn-strips', { type: 'edgelab', tab: 'results', runId: '20261225-221500-e5f6a7' }, winnerStory],
  ['edgelab-winners-weeks', '.wn-weeks', { type: 'edgelab', tab: 'results', runId: '20261225-221500-e5f6a7' }, winnerWeeks],
  ['edgelab-quality', '.q-filter', { type: 'edgelab', tab: 'results' }, click('.el-qswitch button:nth-child(2)', 1800)],
  ['stock360-quality', '.q-360', { type: 'stock360' }, click('.q-360 .q-info', 600)],
  // Holdings → Analytics' Export: what the file holds, over the panel.
  ['analytics-export', '.ta-exp', { type: 'holdings', source: 'csv', view: 'analytics' }, click('.tabs .panelbody .ta-export', 1500)],
  // The Screener's Export menu: a picture or a CSV of the list.
  ['smoothness-menu', '.sm-menu', { type: 'screener', exchange: 'nse', screen: 'minervini' }, click('.tabs .panelbody .sm-btn', 600)],
  ['screener-export-menu', '.sc-exp-menu', { type: 'screener', exchange: 'nse', screen: 'minervini' }, click('.tabs .panelbody .sc-exp', 600)],
  ['chart-flag', '.wl-fm-menu', { type: 'chart', _doc: { watch: { ...WL_DOC.watch, flags: { [MOCK_STOCK]: 'red' } } } }, click('.tabs .panelbody .wl-fm', 600)],
  ['symbol-search', '.dialog', { type: 'chart' }, async (page) => {
    await page.locator('.tabs .panelbody .sym-btn, .tabs .panelbody .symbol').first().click({ timeout: 4000 });
    await page.waitForTimeout(1000);
  }],
  // The indicators: the list, and a search with its counts down the side.
  ['indicators', '.dialog.picker', { type: 'chart', studies: 'rsi:14' }, async (page) => {
    await page.keyboard.press('/');
    await page.waitForSelector('.picker .ind', { timeout: 6000 });
    await page.waitForTimeout(400);
  }],
  ['indicators-search', '.dialog.picker', { type: 'chart', studies: 'rsi:14' }, async (page) => {
    await page.keyboard.press('/');
    await page.waitForSelector('.picker .ind', { timeout: 6000 });
    await page.keyboard.type('volume');
    await page.waitForTimeout(400);
  }],
  // Settings' search, and the price scale's menu.
  ['settings-search', '.dialog.settings', null, async (page) => {
    await click('.item.icon[data-tip="Settings and colours"]')(page);
    await page.locator('.settings .cs-find').fill('size');
    await page.waitForTimeout(300);
  }],
  ['scale-menu', '.menu', { type: 'chart' }, async (page) => {
    const box = await page.locator('.tabs .panelbody canvas').first().boundingBox();
    await page.mouse.click(box.x + box.width - 15, box.y + box.height / 3, { button: 'right' });
    await page.waitForTimeout(600);
  }],
  // The menus and lists that drop from a button, and the other windows over the workspace.
  ['timeframe-menu', '.tf-menu', { type: 'chart' }, click('.chartcol .toolbar .tf-more', 500)],
  ['layouts-menu', '.layouts-menu', { type: 'chart' }, async (page) => {
    await page.keyboard.press('.');
    await page.waitForTimeout(500);
  }],
  ['drawing-menu', '.menu', { type: 'chart' }, async (page) => {
    await drawLevel(page);
    const box = await page.locator('.tabs .panelbody canvas').first().boundingBox();
    await page.mouse.click(box.x + box.width * 0.3, box.y + box.height * 0.3, { button: 'right' });
    await page.waitForTimeout(500);
  }],
  ['drawing-toolbar', '.dtoolbar', { type: 'chart' }, async (page) => {
    await drawLevel(page);
    const box = await page.locator('.tabs .panelbody canvas').first().boundingBox();
    await page.mouse.click(box.x + box.width * 0.3, box.y + box.height * 0.3);
    await page.waitForTimeout(500);
    await page.locator('.dtoolbar .dstyles button').first().click({ timeout: 4000 });
    await page.waitForTimeout(400);
  }],
  // An alert's line on the chart, and a TPO profile: each has a menu of its own.
  ['alert-line-menu', '.menu', { type: 'chart' }, async (page) => {
    await alertMenu(page);
  }],
  ['tpo-profile-menu', '.menu', { type: 'chart', timeframe: '30m', tpo: '1d' }, async (page) => {
    await page.waitForTimeout(1500);
    const box = await page.locator('.tabs .panelbody canvas').first().boundingBox();
    await page.mouse.move(box.x + box.width * 0.5, box.y + box.height * 0.45);
    await page.waitForTimeout(500);
    await page.mouse.click(box.x + box.width * 0.5, box.y + box.height * 0.45, { button: 'right' });
    await page.waitForTimeout(500);
    if (!/Merge right/.test(await page.locator('.menu').first().innerText())) throw new Error('the menu has no profile in it');
  }],
  ['tpo-menu', '.menu', { type: 'chart', timeframe: '30m', tpo: '1d' }, click('.chartcol .toolbar [data-tip="TPO quick settings"]', 500)],
  ['rail-list', '.rflyout', { type: 'chart' }, async (page) => {
    await page.locator('.rail .rgroup').first().locator('button').first().click({ button: 'right', timeout: 4000 });
    await page.waitForTimeout(400);
  }],
  ['object-tree', '.layers', { type: 'chart' }, async (page) => {
    await drawLevel(page);
    await page.locator('.rail button:has(.count), .rail button[aria-label*="bject tree"]').first().click({ timeout: 4000 });
    await page.waitForTimeout(500);
  }],
  ['messenger', '.msgr', { type: 'chart' }, click('.statusbar .msgr-btn', 700)],
  ['desktop-menu', '.menu, .desktop-menu', { type: 'chart' }, async (page) => {
    await page.locator('.desktops button').first().click({ button: 'right', timeout: 4000 });
    await page.waitForTimeout(400);
  }],
  ['help', '.dialog.hk', { type: 'chart' }, async (page) => {
    await page.keyboard.press('?');
    await page.waitForTimeout(700);
  }],
  ['go-to-date', '.dialog.jump', { type: 'chart' }, async (page) => {
    await page.keyboard.press('Alt+g');
    await page.waitForTimeout(700);
  }],
  ['script-editor', '.dialog.fx', { type: 'chart' }, async (page) => {
    await page.keyboard.press('/');
    await page.locator('.picker .fx-write').click({ timeout: 6000 });
    await page.waitForTimeout(1200);
  }],
  ['alerts-menu', '.al-more .menu', { type: 'alerts' }, click('.al-more .iconbtn', 400)],
  ['alert-form', '.al-form', { type: 'chart' }, alertForm],
  ['alert-form-rule', '.al-form', { type: 'chart' }, async (page) => {
    await alertForm(page);
    await page.locator('.al-kind button').nth(1).click();
    await page.waitForTimeout(700);
  }],
  ['dom-options', '.dom-menu', { type: 'dom', market: 'binance-perp:BTCUSDT', link: null }, click('[data-tip^="Columns, and when the volume"]', 400)],
  ['tape-venues', '.tp-menu', { type: 'tape', market: 'binance-perp:BTCUSDT', link: null }, click('.flowpanel .toolbar .tb', 400)],
  ['watchlist-setup', '.wl-setup', wl(), async (page) => {
    await page.locator('.wl-row').nth(1).click({ button: 'right', timeout: 4000 });
    await page.locator('.wl-menu button', { hasText: 'Columns and rows' }).click();
    await page.waitForTimeout(400);
  }],
  // A question before something is deleted (components/Ask).
  ['ask', '.dialog.ask', { type: 'alerts' }, async (page) => {
    await click('.al-more .iconbtn', 400)(page);
    await page.locator('.al-more .menu button', { hasText: 'Delete all alerts' }).click();
    await page.waitForTimeout(500);
  }],
  ['tooltip', '.tip.show', { type: 'chart' }, async (page) => {
    await page.locator('.rangebar .tb.scale-al, .rangebar .tb').first().hover({ timeout: 4000 });
    await page.waitForTimeout(1500);
  }],
  ['toast', '.toasts', { type: 'chart' }, async (page) => {
    // A notice of each tone, drawn in the toasts' own markup.
    await page.evaluate(() => {
      const box = document.querySelector('.toasts');
      for (const [tone, title, body, way] of [['alert', 'MACPOWER crossed 2,480.40', 'Price alert · 15 Dec 11:32', 'bull'], ['info', 'Copied 14 tickers', 'Paste them into the Trade Plan', ''], ['warn', 'Dhan session expired', 'Sign in again to place orders', 'bear']]) {
        const t = document.createElement('div');
        t.className = `toast ${tone}`;
        t.innerHTML = `<span class="icon"><svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor"><circle cx="12" cy="12" r="9"/></svg></span><span class="text"><b>${way ? `<span class="${way}">${way === 'bull' ? '▲' : '▼'} </span>` : ''}${title}</b><span>${body}</span></span><button class="x" aria-label="Dismiss"><svg width="10" height="10" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4"><path d="M6 6l12 12M18 6L6 18"/></svg></button>`;
        box?.append(t);
      }
    });
    await page.waitForTimeout(200);
  }],
  // The order book heatmap's bar, its settings, and its lens and book ladder: the two need a live book the mocks do not
  // stream, so they are drawn in their own markup (components/Heatmap.tsx), a cell of each part of a bright ramp.
  ['heatmap', '.heatbar, .heat-lens', { type: 'chart', heat: true }, async (page) => {
    await page.waitForSelector('.heatbar', { timeout: 6000 });
    await page.evaluate(() => {
      const box = document.querySelector('.tabs .panelbody .canvasbox') ?? document.querySelector('.tabs .panelbody');
      const ramp = [[68, 1, 84, 0.25], [59, 82, 139, 0.55], [33, 145, 140, 0.8], [94, 201, 98, 0.95], [253, 231, 37, 1]];
      const cells = ramp.map(([r, g, b, a], i) => `<span class="heat-cell tinted${i > 2 ? ' lit' : ''}" style="--cell: rgb(${r},${g},${b}); --cell-a: ${a}">${[120, 450, '1.2K', '3.4K', '12K'][i]}</span>`).join('');
      const lens = document.createElement('div');
      lens.className = 'heat-lens';
      lens.style.cssText = 'left: 40px; top: 60px; width: 244px';
      lens.innerHTML = `<div class="heat-lens-head"><b>11:32:05</b><span class="dim">2,480.00 – 2,480.50 · 5 s a column</span></div><div class="heat-grid" style="grid-template-columns: auto repeat(5, 1fr)"><span></span>${['11:31:45', '11:31:50', '11:31:55', '11:32:00', '11:32:05'].map((t, i) => `<span class="dim${i === 2 ? ' mid' : ''}">${t.slice(0, 8)}</span>`).join('')}<span class="dim price">2,480.50</span>${cells}<span class="dim price">2,480.00</span><span class="heat-cell">·</span>${cells.replace('heat-cell tinted', 'heat-cell tinted mid')}</div><div class="heat-lens-foot"><span class="dim">Bids</span><b class="up">1.2K</b><span class="dim">Asks</span><b class="down">3.4K</b></div>`;
      const ladder = document.createElement('div');
      ladder.className = 'heat-lens heat-ladder pinned';
      ladder.style.cssText = 'left: 320px; top: 40px; width: 236px';
      ladder.innerHTML = `<div class="heat-lens-head heat-head"><b>Book · 20 levels</b><span class="dim">11:32:05</span><button class="iconbtn heat-x" aria-label="Close"><svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M6 6l12 12M18 6L6 18"/></svg></button></div><div class="heat-ladder-grid"><span class="dim">Qty</span><span class="dim">Bid</span><span class="dim">Ask</span><span class="dim">Qty</span>${[0, 1, 2].map((i) => `<span>${1200 - i * 300}</span><span class="up">${(2480 - i * 0.5).toFixed(2)}</span><span class="down">${(2480.5 + i * 0.5).toFixed(2)}</span><span>${2400 + i * 500}</span>`).join('')}</div><div class="heat-lens-foot heat-ladder-foot"><span class="dim">Spread</span><b>0.50 · mid 2,480.25</b><span class="dim">NSE total</span><b><span class="up">4.1L</span> · <span class="down">6.3L</span> (39% · 61%)</b></div>`;
      box?.append(lens, ladder);
    });
    await page.waitForTimeout(200);
  }],
  // The watchlist with a row picked and prices flashing up and down, as ticks draw them.
  ['watchlist-flash', '.tabs .panelbody', { type: 'watchlist', markets: WATCHLIST }, async (page) => {
    await page.waitForSelector('.wl-row', { timeout: 6000 });
    await page.evaluate(() => {
      const rows = [...document.querySelectorAll('.wl-row')];
      rows[1]?.classList.add('active');
      rows.forEach((r, i) => r.querySelector('.last')?.classList.add(i % 2 ? 'up' : 'down'));
    });
    await page.waitForTimeout(200);
  }],
  // The Market Regime panel with "How this works" open: its check and the model's tables.
  ['regime-how', '.rg', { type: 'regime' }, click('.rg-how > summary', 600)],
  ['journal-detail', '.jr-drawer', { type: 'chart' }, async (page) => {
    await click('.tsb-btn[aria-label="Journal"]', 2000)(page);
    await page.locator('.sdr .jr-trades tr.pick').first().click({ timeout: 4000 });
    await page.waitForTimeout(1500);
  }],
  ['add-menu', '.tabtools .menu', { type: 'chart' }, click('.tabs .tabtools .iconbtn', 600)],
  ['heat-menu', '.heatmenu', { type: 'chart', heat: true }, click('.statusbar .heat-btn', 800)],
  ['settings', '.dialog.settings', null, click('.item.icon[data-tip="Settings and colours"]')],
  // A chart's own settings, from the gear by the A and L buttons: tab by tab, as Settings.
  ['chart-settings', '.dialog.cs-dialog', { type: 'chart' }, click('.chartcol .cs-gear', 1200)],
  // My position on a stock the mock tradebook holds: its strip and the two boxes from it, a stop kept in the browser.
  ['my-position-stop', '.mypos', { type: 'chart', market: 'index:KAYNES_NS', link: null, _prefs: { 'my-stops': MY_STOP } }, click('.mypos .mypos-b', 700)],
  ['my-position-add', '.mypos', { type: 'chart', market: 'index:KAYNES_NS', link: null, _prefs: { 'my-stops': MY_STOP } }, async (page) => {
    await page.locator('.mypos .mypos-b').nth(1).click({ timeout: 6000 });
    await page.locator('.mypos-box input').first().fill('10');
    await page.waitForTimeout(400);
  }],
  // The trailing kind of stop in the box, and Holdings' stops with the list for every stock without one.
  ['trailing-stop', '.mypos', { type: 'chart', market: 'index:KAYNES_NS', link: null }, async (page) => {
    await page.locator('.mypos .mypos-b').first().click({ timeout: 6000 });
    await page.locator('.mypos-kind button').nth(1).click();
    await page.waitForTimeout(1500);
  }],
  ['holdings-stops', '.st', { type: 'holdings', source: 'csv', view: 'holdings', _prefs: { holdings: JSON.stringify([{ instrument: 'KAYNES', qty: 25, avg: 5_800, isin: 'INE000K01010' }, { instrument: 'RELIANCE', qty: 10, avg: 1_400 }]) } }, click('.st-all', 2500)],
  // The Frame window with a frame on and its words, and with none (the rest greyed).
  ['frame-window', '.fr-dialog', { type: 'chart', _prefs: { frame: JSON.stringify({ on: true, bg: 'aurora', title: true, name: true, bar: true }) } }, click('.chartcol [data-tip^="Frame a picture of this chart"]', 2500)],
  ['frame-none', '.fr-dialog', { type: 'chart' }, click('.chartcol [data-tip^="Frame a picture of this chart"]', 2500)],
  // The colour picker (components/ColorPopover) over a chart's settings: the palette, My colours with a colour
  // being added, the colour in use outlined; then an indicator's line colour, which keeps an opacity.
  ['colour-picker', '.cpop', { type: 'chart', _doc: { colours: SAVED_COLOURS } }, async (page) => {
    await click('.chartcol .cs-gear', 1200)(page);
    await page.locator('.cs-dialog .set-nav button', { hasText: 'Candles' }).click();
    await page.locator('.cs-dialog button.swatchbtn[aria-label^="Up candles"]').click({ timeout: 4000 });
    await page.waitForSelector('.cpop .cp-sw', { timeout: 4000 });
    await page.locator('.cpop .cp-add').click();
    await page.waitForTimeout(400);
  }],
  ['colour-picker-opacity', '.cpop', { type: 'chart', _doc: { colours: SAVED_COLOURS } }, async (page) => {
    await page.locator('.chartcol .btns button[aria-label="Settings"]').first().click({ timeout: 4000, force: true });
    await page.waitForTimeout(1200);
    await page.locator('.study-settings button', { hasText: 'Style' }).first().click({ timeout: 4000 });
    await page.waitForTimeout(400);
    await page.locator('.study-settings button.swatchbtn').first().click({ timeout: 4000 });
    await page.waitForSelector('.cpop .cp-opacity', { timeout: 4000 });
    await page.waitForTimeout(400);
  }],
  // Pocket Pivot Volume's Style tab: its marks (each shape in its colour, its name) and bar colours, under Marks and Colours.
  ['ppv-style', '.study-settings', { type: 'chart', studies: 'fx-tradoor.ppv', legendShut: false }, async (page) => {
    await page.locator('.chartcol .legend .layer', { hasText: 'Pocket Pivot Volume' }).first().locator('button[aria-label="Settings"]').click({ timeout: 4000, force: true });
    await page.waitForTimeout(1200);
    await page.locator('.study-settings button', { hasText: 'Style' }).first().click({ timeout: 4000 });
    await page.waitForSelector('.study-settings .dmark', { timeout: 4000 });
    await page.waitForTimeout(400);
  }],
  // The info box's fields (components/InfoBoxSettings) from the gear on its legend row, with three of them off
  // and a row moved: the settings, and the box shrunk beside them.
  ['infobox-settings', '.info-settings, .chartcol .stock-info', { type: 'chart', legendShut: false, _doc: { infoBox: { hidden: ['sector', 'RVol', 'ATR'], order: ['RS', 'M.Cap'] } } }, async (page) => {
    await page.waitForSelector('.chartcol .stock-info', { timeout: 8000 });
    await page.locator('.chartcol .legend .layer', { hasText: 'Info box' }).first().locator('button[aria-label="Settings"]').click({ timeout: 4000, force: true });
    await page.waitForSelector('.info-settings', { timeout: 4000 });
    await page.waitForTimeout(600);
  }],
  ['mobile', 'body', { type: 'chart' }, async () => {}, { viewport: { width: 390, height: 844 }, isMobile: true, hasTouch: true }],
  // The rail with the measure armed (its button picked, the steps over the chart), then a measure dragged out,
  // read on the chart's colour; its box and label are the engine's, checked in themes.test.ts.
  ['measure', '.rail, .tabs .panelbody .hint', { type: 'chart' }, async (page) => {
    await page.keyboard.press('Alt+m');
    await page.waitForTimeout(400);
    const box = await page.locator('.tabs .panelbody canvas').first().boundingBox();
    await page.mouse.move(box.x + box.width * 0.35, box.y + box.height * 0.6);
    await page.mouse.down();
    await page.mouse.move(box.x + box.width * 0.6, box.y + box.height * 0.3, { steps: 8 });
    await page.mouse.up();
    await page.waitForTimeout(400);
    await page.keyboard.press('Alt+m');
    await page.waitForTimeout(400);
  }],
  // The seasonality's info button: its words in the tooltip on hover, and under the toolbar when tapped.
  ['seasonality-how-tip', '.tip.show', { type: 'seasonality' }, async (page) => {
    await page.locator('.ssn-how').first().hover({ timeout: 4000 });
    await page.waitForTimeout(1500);
  }],
  ['seasonality-how', '.tabs .panelbody', { type: 'seasonality' }, click('.ssn-how', 600)],
  // Sectors' Seasonality: a cell clicked lists its stocks beside the table; the rows' chooser open.
  ['sectors-season-stocks', '.tabs .panelbody', { type: 'sectors', season: true, ss: { src: 'theme' } }, async (page) => {
    await page.locator('.sse-grid tbody tr:not(.sse-ref)').nth(1).locator('td').nth(4).click({ timeout: 6000 });
    await page.waitForSelector('.sse-drawer .sse-srow:not(.sse-shead)', { timeout: 6000 });
    await page.waitForTimeout(400);
  }],
  ['sectors-season-choose', '.tabs .panelbody', { type: 'sectors', season: true }, click('.sse-bar button.tb:last-child', 600)],
];

/* ------------------------------------------------------------------ in the page */

/**
 * Installed in the page: `window.__ca(rootSel, state, onlySel)` measures every
 * visible text node (and placeholder, and icon-only control) under the root.
 */
function install(chartBg) {
  const cv = document.createElement('canvas');
  cv.width = cv.height = 1;
  const g = cv.getContext('2d', { willReadFrequently: true });
  const cache = new Map();
  const rgba = (css) => {
    if (!css || css === 'transparent' || css === 'none') return [0, 0, 0, 0];
    if (cache.has(css)) return cache.get(css);
    g.clearRect(0, 0, 1, 1);
    g.fillStyle = '#000';
    g.fillStyle = css;
    g.fillRect(0, 0, 1, 1);
    const [r, gg, b, a] = g.getImageData(0, 0, 1, 1).data;
    const out = [r, gg, b, a / 255];
    cache.set(css, out);
    return out;
  };
  const over = (top, under) => {
    const a = top[3];
    return [top[0] * a + under[0] * (1 - a), top[1] * a + under[1] * (1 - a), top[2] * a + under[2] * (1 - a), 1];
  };
  const lum = ([r, g2, b]) => {
    const f = (c) => {
      c /= 255;
      return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
    };
    return 0.2126 * f(r) + 0.7152 * f(g2) + 0.0722 * f(b);
  };
  const ratio = (a, b) => {
    const [x, y] = [lum(a), lum(b)].sort((p, q) => q - p);
    return (x + 0.05) / (y + 0.05);
  };
  const hex = (c) => `#${c.slice(0, 3).map((v) => Math.round(v).toString(16).padStart(2, '0')).join('')}`;
  const opacityOf = (el) => {
    let o = 1;
    for (let e = el; e && e.nodeType === 1; e = e.parentElement) o *= Number(getComputedStyle(e).opacity);
    return o;
  };
  const page = () => {
    const html = rgba(getComputedStyle(document.documentElement).backgroundColor);
    const body = rgba(getComputedStyle(document.body).backgroundColor);
    return over(body, html[3] ? over(html, [255, 255, 255, 1]) : [255, 255, 255, 1]);
  };
  /**
   * What a canvas shows around a point: read from its pixels where it is a 2D canvas the page can read (the most
   * common of five samples, so a line drawn through the point does not count), else the chart's background.
   */
  const canvasColour = (canvas, x, y) => {
    try {
      const ctx = canvas.getContext('2d', { willReadFrequently: true });
      if (ctx) {
        const r = canvas.getBoundingClientRect();
        const sx = canvas.width / r.width;
        const sy = canvas.height / r.height;
        const tally = new Map();
        for (const [dx, dy] of [[0, 0], [-6, -4], [6, -4], [-6, 4], [6, 4]]) {
          const px = Math.min(canvas.width - 1, Math.max(0, Math.round((x + dx - r.left) * sx)));
          const py = Math.min(canvas.height - 1, Math.max(0, Math.round((y + dy - r.top) * sy)));
          const d = ctx.getImageData(px, py, 1, 1).data;
          if (d[3] < 250) continue;
          const k = `${d[0]},${d[1]},${d[2]}`;
          tally.set(k, (tally.get(k) ?? 0) + 1);
        }
        const best = [...tally].sort((a, b) => b[1] - a[1])[0];
        if (best) return [...best[0].split(',').map(Number), 1];
      }
    } catch {
      // Handed to a worker (transferControlToOffscreen) or WebGL: not readable here.
    }
    return rgba(chartBg);
  };
  /** The colour behind a point of `el`: its own and its ancestors' backgrounds, the chart's where a canvas is between (but none within `not`: a tile's own picture is not what its focus ring stands on). */
  const backdrop = (el, x, y, not) => {
    const layers = [];
    let canvasBase = false;
    const stack = document.elementsFromPoint(x, y);
    const canvas = stack.find((e) => e.tagName === 'CANVAS' && !e.contains(el) && !not?.contains(e));
    for (let e = el; e && e.nodeType === 1; e = e.parentElement) {
      const cs = getComputedStyle(e);
      if (canvas && e.contains(canvas) && e !== el) {
        canvasBase = true;
        break;
      }
      // A wash drawn by ::before or ::after over the whole box (the watchlist's flash): over the box's own colour.
      for (const pseudo of ['::after', '::before']) {
        const ps = getComputedStyle(e, pseudo);
        if (ps.content === 'none' || ps.position !== 'absolute' || ps.display === 'none') continue;
        // A small mark (the journal timeline's dot) is not behind the text.
        const pw = parseFloat(ps.width);
        const ph = parseFloat(ps.height);
        if ((pw < e.clientWidth * 0.9) || (ph < e.clientHeight * 0.9)) continue;
        const pc = rgba(ps.backgroundColor);
        const po = Number(ps.opacity) * opacityOf(e);
        if (pc[3] * po > 0.01) layers.push([pc[0], pc[1], pc[2], pc[3] * po]);
      }
      let c = rgba(cs.backgroundColor);
      if (!c[3] && cs.backgroundImage.includes('gradient')) {
        const m = cs.backgroundImage.match(/(rgba?\([^)]*\)|color\([^)]*\)|oklab\([^)]*\)|oklch\([^)]*\)|#[0-9a-f]{3,8})/i);
        if (m) c = rgba(m[1]);
      }
      if (c[3] > 0) {
        const o = opacityOf(e);
        layers.push([c[0], c[1], c[2], c[3] * o]);
        if (c[3] * o >= 0.999) break;
      }
    }
    let base = canvasBase ? canvasColour(canvas, x, y) : page();
    for (const l of layers.reverse()) base = over(l, base);
    return base;
  };
  const sig = (el, root) => {
    const parts = [];
    let e = el;
    for (let i = 0; i < 3 && e && e !== root && e !== document.body; i++) {
      parts.unshift(e.tagName.toLowerCase() + [...e.classList].filter((c) => !/^(bull|bear|up|down|num|r)$/.test(c)).slice(0, 2).map((c) => `.${c}`).join(''));
      e = e.parentElement;
    }
    return parts.join(' > ');
  };
  const shown = (el) => {
    const cs = getComputedStyle(el);
    if (cs.visibility === 'hidden' || cs.display === 'none') return false;
    return opacityOf(el) > 0.08;
  };
  const clippedAway = (el, r) => {
    const cx = (r.left + r.right) / 2;
    const cy = (r.top + r.bottom) / 2;
    if (cx < 0 || cy < 0 || cx > innerWidth || cy > innerHeight) return true;
    for (let a = el.parentElement; a && a !== document.body; a = a.parentElement) {
      const cs = getComputedStyle(a);
      if (cs.overflow !== 'visible') {
        const b = a.getBoundingClientRect();
        if (cx < b.left - 1 || cx > b.right + 1 || cy < b.top - 1 || cy > b.bottom + 1) return true;
      }
    }
    return false;
  };
  const covered = (el, r) => {
    if (getComputedStyle(el).pointerEvents === 'none') return false;
    const cx = (r.left + r.right) / 2;
    const cy = (r.top + r.bottom) / 2;
    const top = document.elementFromPoint(cx, cy);
    if (!top) return true;
    return !(top === el || el.contains(top) || top.contains(el) || getComputedStyle(top).pointerEvents === 'none');
  };
  const stateOf = (el) => {
    if (el.closest(':disabled, [aria-disabled="true"]')) return 'disabled';
    for (let e = el, i = 0; e && i < 4; e = e.parentElement, i++)
      if (e.matches('.on, .active, .sel, .selected, .picked, [aria-pressed="true"], [aria-selected="true"], [aria-checked="true"], [aria-current]:not([aria-current="false"])')) return 'selected';
    return null;
  };
  const tagged = new WeakMap();
  let nextId = 1;
  const idOf = (el) => {
    if (!tagged.has(el)) {
      tagged.set(el, nextId);
      el.setAttribute('data-ca', String(nextId++));
    }
    return tagged.get(el);
  };
  const large = (cs) => {
    const px = parseFloat(cs.fontSize);
    return px >= 24 || (px >= 18.66 && Number(cs.fontWeight) >= 700);
  };

  /** Every text node, placeholder and icon-only control under `rootSel` (or under `only`, an element). */
  window.__ca = (rootSel, state, onlyId) => {
    const roots = onlyId ? [document.querySelector(`[data-ca="${onlyId}"]`)].filter(Boolean) : [...document.querySelectorAll(rootSel)];
    const out = [];
    const seen = new Set();
    for (const root of roots) {
      const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
      for (let n = walker.nextNode(); n; n = walker.nextNode()) {
        const text = n.textContent.trim();
        if (!text || !/[\p{L}\p{N}\p{S}\p{P}]/u.test(text)) continue;
        const el = n.parentElement;
        if (!el || seen.has(el) || el.closest('svg, script, style, noscript, option, [aria-hidden="true"] > title')) continue;
        if (el.closest('select') && el.tagName !== 'SELECT') continue;
        seen.add(el);
        if (!shown(el)) continue;
        const range = document.createRange();
        range.selectNodeContents(n);
        const r = range.getBoundingClientRect();
        if (r.width < 1 || r.height < 1 || clippedAway(el, r) || covered(el, r)) continue;
        const cs = getComputedStyle(el);
        if (cs.color === 'transparent' || parseFloat(cs.fontSize) < 4) continue;
        const bg = backdrop(el, (r.left + r.right) / 2, (r.top + r.bottom) / 2);
        const c = rgba(cs.color);
        const fg = over([c[0], c[1], c[2], c[3] * opacityOf(el)], bg);
        // A gradient fill clipped to the text (background-clip: text) is the text's colour.
        out.push({ id: idOf(el), kind: 'text', sig: sig(el, root), text: text.slice(0, 40), fg: hex(fg), bg: hex(bg), ratio: +ratio(fg, bg).toFixed(2), large: large(cs), st: stateOf(el) ?? state });
      }
      // Fields: what is typed in, and the placeholder of an empty one.
      for (const el of root.querySelectorAll('input:not([type=checkbox]):not([type=radio]):not([type=range]):not([type=color]):not([type=hidden]), select, textarea')) {
        if (!shown(el)) continue;
        const r = el.getBoundingClientRect();
        if (r.width < 4 || r.height < 4 || clippedAway(el, r) || covered(el, r)) continue;
        const bg = backdrop(el, (r.left + r.right) / 2, (r.top + r.bottom) / 2);
        const empty = el.tagName !== 'SELECT' && !el.value;
        if (empty && !el.placeholder) continue;
        const cs = getComputedStyle(el, empty ? '::placeholder' : null);
        const c = rgba(cs.color);
        // Typed in see-through letters over the same words in their colours (ColouredText): those were measured above.
        if (!empty && c[3] === 0 && el.parentElement.querySelector(':scope > .mk-words')) continue;
        const fg = over([c[0], c[1], c[2], c[3] * opacityOf(el)], bg);
        out.push({ id: idOf(el), kind: empty ? 'placeholder' : 'text', sig: sig(el, root), text: (empty ? el.placeholder : el.tagName === 'SELECT' ? el.selectedOptions[0]?.textContent ?? '' : el.value).slice(0, 40), fg: hex(fg), bg: hex(bg), ratio: +ratio(fg, bg).toFixed(2), large: false, st: stateOf(el) ?? state });
      }
      // Controls with only an icon: the icon is all there is to read (3:1).
      for (const el of root.querySelectorAll('button, a, [role=button], [role=tab], [role=menuitem]')) {
        if (el.textContent.trim() || !shown(el)) continue;
        const svg = el.querySelector('svg');
        if (!svg) continue;
        const r = el.getBoundingClientRect();
        if (r.width < 4 || r.height < 4 || clippedAway(el, r) || covered(el, r)) continue;
        const scs = getComputedStyle(svg);
        const paint = [...svg.querySelectorAll('path, circle, rect, line, polyline, polygon')].map((p) => getComputedStyle(p)).find(Boolean);
        const colour = paint && paint.stroke !== 'none' ? paint.stroke : paint?.fill && paint.fill !== 'none' ? paint.fill : scs.color;
        if (/^url/.test(colour)) continue;
        const bg = backdrop(el, (r.left + r.right) / 2, (r.top + r.bottom) / 2);
        const c = rgba(colour);
        const fg = over([c[0], c[1], c[2], c[3] * opacityOf(svg)], bg);
        out.push({ id: idOf(el), kind: 'icon', sig: sig(el, root), text: el.getAttribute('aria-label') || el.getAttribute('data-tip') || '', fg: hex(fg), bg: hex(bg), ratio: +ratio(fg, bg).toFixed(2), large: false, st: stateOf(el) ?? state });
      }
    }
    return out;
  };

  /** What can be hovered under the root, one of each look: [id, x, y, sig]. */
  window.__caHoverables = (rootSel, cap) => {
    const out = [];
    const looks = new Map();
    for (const root of document.querySelectorAll(rootSel))
      for (const el of root.querySelectorAll('button, a[href], [role=button], [role=tab], [role=option], [role=menuitem], [role=row], tbody tr, li, summary, label, select, input, .wl-row, [data-tip], [onclick]')) {
        if (!shown(el)) continue;
        const r = el.getBoundingClientRect();
        if (r.width < 4 || r.height < 4 || clippedAway(el, r) || covered(el, r)) continue;
        const key = `${sig(el, root)}|${stateOf(el) ?? ''}|${el.matches(':disabled')}`;
        const n = looks.get(key) ?? 0;
        if (n >= 2) continue;
        looks.set(key, n + 1);
        out.push([idOf(el), Math.round((r.left + r.right) / 2), Math.round((r.top + r.bottom) / 2), key]);
        if (out.length >= cap) return out;
      }
    return out;
  };

  /** Styles focus would change, of every focusable thing, before any has focus. */
  const FOCUS_PROPS = ['outlineStyle', 'outlineWidth', 'outlineColor', 'boxShadow', 'borderTopColor', 'borderBottomColor', 'backgroundColor', 'color', 'textDecorationLine'];
  const before = new WeakMap();
  window.__caFocusBase = () => {
    // Measured without focus anywhere: a field focused as a dialog opened would otherwise be its own baseline.
    const had = document.activeElement;
    had?.blur?.();
    for (const el of document.querySelectorAll('a[href], button, input, select, textarea, [tabindex]'))
      for (const e of [el, el.parentElement, el.parentElement?.parentElement]) {
        if (!e || before.has(e)) continue;
        const cs = getComputedStyle(e);
        before.set(e, Object.fromEntries(FOCUS_PROPS.map((p) => [p, cs[p]])));
      }
    if (had && had !== document.body) had.focus?.();
  };
  const shadowColour = (v) => v.match(/(rgba?\([^)]*\)|color\([^)]*\)|oklab\([^)]*\)|oklch\([^)]*\))/)?.[1];
  /**
   * How much a box's focus look stands out: the best of its outline (against what is under it), a changed
   * shadow (an inset band against the box's fill, an outer one against what is around), a changed fill
   * and a changed border (each against the colour it had). Null when nothing changed.
   */
  const indicator = (el, cx, cy) => {
    const cs = getComputedStyle(el);
    const was = before.get(el);
    if (!was) return { changed: ['?'], ring: null };
    const now = Object.fromEntries(FOCUS_PROPS.map((p) => [p, cs[p]]));
    const changed = FOCUS_PROPS.filter((p) => was[p] !== now[p]);
    const fill = backdrop(el, cx, cy);
    const around = el.parentElement ? backdrop(el.parentElement, cx, cy, el) : page();
    const scores = [];
    if (cs.outlineStyle !== 'none' && parseFloat(cs.outlineWidth) > 0) {
      // Inside the box (offset below 0): against the box's own colour; outside, against what is around it.
      const under = parseFloat(cs.outlineOffset) + parseFloat(cs.outlineWidth) <= 0 ? fill : around;
      scores.push(ratio(over(rgba(cs.outlineColor), under), under));
    }
    if (changed.includes('boxShadow') && cs.boxShadow !== 'none') {
      const c = shadowColour(cs.boxShadow);
      const under = cs.boxShadow.includes('inset') ? fill : around;
      if (c) scores.push(ratio(over(rgba(c), under), under));
    }
    if (changed.includes('backgroundColor')) scores.push(ratio(over(rgba(cs.backgroundColor), around), over(rgba(was.backgroundColor), around)));
    for (const [p] of [['borderTopColor'], ['borderBottomColor']]) if (changed.includes(p)) scores.push(ratio(over(rgba(cs[p]), around), over(rgba(was[p]), around)));
    if (changed.includes('color') || changed.includes('textDecorationLine')) scores.push(changed.includes('textDecorationLine') ? 3 : ratio(rgba(cs.color), rgba(was.color)));
    return { changed, ring: scores.length ? +Math.max(...scores).toFixed(2) : null };
  };
  /** The focused element: whether focus shows (on it, or on the box around it), and how well. */
  window.__caFocus = () => {
    const el = document.activeElement;
    if (!el || el === document.body || el === document.documentElement) return null;
    const r = el.getBoundingClientRect();
    // Focus a click left behind (a drawer's button) is not keyboard focus: only :focus-visible is judged.
    if (r.width < 2 || r.height < 2 || !shown(el) || !el.matches(':focus-visible')) return { id: idOf(el), skip: true };
    const cx = (r.left + r.right) / 2;
    const cy = (r.top + r.bottom) / 2;
    let best = indicator(el, cx, cy);
    // A field without a frame of its own shows focus on the bar around it.
    for (const a of [el.parentElement, el.parentElement?.parentElement]) {
      if (!a || (best.ring ?? 0) >= 3) break;
      const got = indicator(a, cx, cy);
      if (got.changed.length && got.changed[0] !== '?' && (got.ring ?? 0) > (best.ring ?? 0)) best = { changed: got.changed, ring: got.ring };
    }
    return { id: idOf(el), sig: sig(el, document.body), text: (el.textContent.trim() || el.getAttribute('aria-label') || el.getAttribute('data-tip') || el.placeholder || '').slice(0, 40), changed: best.changed, ring: best.ring };
  };

  /** Disabled controls drawn exactly as an enabled one of the same kind. */
  window.__caDisabled = (rootSel) => {
    const out = [];
    const look = (el) => {
      const cs = getComputedStyle(el);
      return [cs.color, cs.backgroundColor, cs.borderTopColor, String(opacityOf(el)), cs.textDecorationLine].join('|');
    };
    for (const root of document.querySelectorAll(rootSel))
      for (const el of root.querySelectorAll('button:disabled, input:disabled, select:disabled, [aria-disabled="true"]')) {
        if (!shown(el)) continue;
        const cls = [...el.classList].filter((c) => !/^(on|active)$/.test(c)).join('.');
        const twin = [...root.querySelectorAll(`${el.tagName.toLowerCase()}${cls ? `.${cls}` : ''}`)].find((o) => o !== el && !o.matches(':disabled, [aria-disabled="true"]') && shown(o) && stateOf(o) === stateOf(el));
        if (twin && look(twin) === look(el)) out.push({ id: idOf(el), sig: sig(el, root), text: (el.textContent.trim() || el.getAttribute('aria-label') || '').slice(0, 40) });
      }
    return out;
  };
}

/* ------------------------------------------------------------------ the run */

const report = { themes: {}, findings: [] };
const findings = new Map();
let shotCount = 0;

function bar(f) {
  if (f.kind === 'icon') return 3;
  return f.large ? 3 : 4.5;
}

/** A finding, once per theme/scene/state/look; the first one met keeps its screenshot. */
async function add(page, theme, scene, f, shoot) {
  const key = `${theme}|${scene}|${f.st}|${f.type}|${f.sig}|${f.fg ?? ''}|${f.bg ?? ''}`;
  if (findings.has(key)) {
    findings.get(key).count++;
    return;
  }
  const entry = { theme, scene, ...f, count: 1 };
  findings.set(key, entry);
  if (SHOTS && shoot && f.id) {
    const box = await page.locator(`[data-ca="${f.id}"]`).first().boundingBox().catch(() => null);
    if (box && box.width > 0) {
      const pad = 24;
      const clip = { x: Math.max(0, box.x - pad), y: Math.max(0, box.y - pad), width: Math.min(box.width + pad * 2, 600), height: Math.min(box.height + pad * 2, 200) };
      const vp = page.viewportSize();
      clip.width = Math.min(clip.width, vp.width - clip.x);
      clip.height = Math.min(clip.height, vp.height - clip.y);
      const file = `${theme}-${scene}-${f.st}-${f.type}${PART}-${++shotCount}.png`.replace(/[^\w.@-]+/g, '_');
      // Mark the element with a thin dashed frame outside it, so the shot says which text is meant.
      await page.evaluate((id) => {
        const el = document.querySelector(`[data-ca="${id}"]`);
        if (el) el.style.setProperty('box-shadow', '0 0 0 2px #ff00ff', 'important');
      }, f.id);
      await page.screenshot({ path: join(OUT, file), clip }).catch(() => {});
      await page.evaluate((id) => document.querySelector(`[data-ca="${id}"]`)?.style.removeProperty('box-shadow'), f.id);
      entry.shot = file;
    }
  }
}

/** Measured text against the bar: the findings among it. */
async function judge(page, theme, scene, measured, shoot = true) {
  for (const m of measured) {
    if (m.st.startsWith('disabled')) {
      if (m.ratio < 1.5) await add(page, theme, scene, { ...m, type: 'disabled-faint' }, false);
      continue;
    }
    if (m.ratio < 1.5) await add(page, theme, scene, { ...m, type: 'critical' }, shoot);
    else if (m.ratio < bar(m)) await add(page, theme, scene, { ...m, type: m.kind === 'text' ? 'text' : m.kind }, shoot);
  }
}

async function newPage(browser, theme, panel, extra = {}) {
  const context = await browser.newContext({ viewport: VIEW, deviceScaleFactor: PICTURES ? 2 : 1, reducedMotion: 'reduce', ...extra });
  await mockRoutes(context, BASE);
  await context.addInitScript(([doc, signedIn, prefs]) => {
    if (sessionStorage.getItem('audit-seeded')) return;
    sessionStorage.setItem('audit-seeded', '1');
    localStorage.clear();
    localStorage.setItem('tradoor:holdings', JSON.stringify([{ instrument: 'MACPOWER', qty: 12_345, avg: 1_234.56 }, { instrument: 'RELIANCE', qty: 10, avg: 1_400 }, { instrument: 'SAILIFE', qty: 50, avg: 812.3 }]));
    if (doc) localStorage.setItem('tradoor:workspace', JSON.stringify(doc));
    if (signedIn) localStorage.setItem('tradoor:session', '5'.repeat(64));
    for (const [k, v] of Object.entries(prefs)) localStorage.setItem(`tradoor:${k}`, v);
  }, [panel ? workspaceWith(panel, theme.colors) : null, !!panel?._signedIn, panel?._prefs ?? {}]);
  const page = await context.newPage();
  page.on('pageerror', (e) => console.log('  page error:', e.message));
  return { context, page };
}

/** The default layout keeps its own panels; only its theme is set, from Settings, as a person would. */
async function pickTheme(page, theme) {
  if (!Object.keys(theme.colors).length) return;
  await page.locator('.item.icon[data-tip="Settings and colours"]').first().click({ timeout: 5000 });
  await page.locator('.set-nav button', { hasText: 'Themes' }).first().click();
  await page.locator('.theme-card', { hasText: theme.name }).first().click();
  await page.keyboard.press('Escape');
  await page.waitForTimeout(500);
}

async function settle(page, theme) {
  // Transitions finished at once: a colour mid-fade is not what anyone reads.
  await page.addStyleTag({ content: '*, *::before, *::after { transition: none !important; animation: none !important; caret-color: transparent !important; } .favbar { display: none !important; }' });
  const chartBg = theme.colors.background ?? '#0f0f0f';
  await page.evaluate(install, chartBg);
  const vp = page.viewportSize();
  await page.mouse.move(vp.width - 1, vp.height - 1);
}

/** One scene under one theme: at rest, each control hovered and pressed, and every stop of the Tab key. */
async function auditState(page, theme, scene, root) {
  const id = theme.id;
  await judge(page, id, scene, await page.evaluate(([r, s]) => window.__ca(r, s), [root, 'rest']));
  for (const d of await page.evaluate((r) => window.__caDisabled(r), root)) await add(page, id, scene, { ...d, st: 'disabled', type: 'disabled-same' }, true);
  if (HOVER && root !== '.tip.show' && root !== 'body') await hoverPass(page, theme, scene, root);
  else if (HOVER && root === 'body') await hoverPass(page, theme, scene, '.tsb, .tabs .panelbody, .rangebar, .wl-row');
}

async function hoverPass(page, theme, scene, root) {
  const id = theme.id;
  const items = await page.evaluate(([r]) => window.__caHoverables(r, 160), [root]);
  const cdp = await page.context().newCDPSession(page).catch(() => null);
  if (cdp) {
    await cdp.send('DOM.enable');
    await cdp.send('CSS.enable');
  }
  for (const [elId, x, y] of items) {
    const restBefore = await page.evaluate((i) => window.__ca(null, 'rest', i), elId);
    await page.mouse.move(x, y);
    const hovered = await page.evaluate((i) => window.__ca(null, 'hover', i), elId);
    await judge(page, id, scene, hovered.map((h) => ({ ...h, st: h.st === 'hover' ? 'hover' : `${h.st}+hover` })));
    // Hover making a text darker against its background than at rest, and under the bar.
    for (const h of hovered) {
      const r = restBefore.find((b) => b.id === h.id && b.kind === h.kind);
      if (r && h.st !== 'disabled' && h.ratio < r.ratio - 0.5 && h.ratio < bar(h) && r.ratio >= bar(r)) await add(page, id, scene, { ...h, st: 'hover', type: 'hover-worse', was: r.ratio }, true);
    }
    // Pressed: :active forced on the control, the pointer still over it.
    if (cdp) {
      try {
        const { root: doc } = await cdp.send('DOM.getDocument', { depth: 0 });
        const { nodeId } = await cdp.send('DOM.querySelector', { nodeId: doc.nodeId, selector: `[data-ca="${elId}"]` });
        if (nodeId) {
          await cdp.send('CSS.forcePseudoState', { nodeId, forcedPseudoClasses: ['active', 'hover'] });
          const pressed = await page.evaluate((i) => window.__ca(null, 'active', i), elId);
          await judge(page, id, scene, pressed.map((h) => ({ ...h, st: h.st === 'active' ? 'active' : `${h.st}+active` })));
          await cdp.send('CSS.forcePseudoState', { nodeId, forcedPseudoClasses: [] });
        }
      } catch {
        // The control went away when hovered (a menu closing): nothing to press.
      }
    }
  }
  const vp = page.viewportSize();
  await page.mouse.move(vp.width - 1, vp.height - 1);
  await cdp?.detach().catch(() => {});
}

async function focusPass(page, theme, scene) {
  await page.evaluate(() => window.__caFocusBase());
  const visited = new Set();
  for (let i = 0; i < 70; i++) {
    // The first stop is where focus already is (a dialog's field), then each press of Tab.
    if (i > 0 || (await page.evaluate(() => document.activeElement === document.body))) await page.keyboard.press('Tab');
    const f = await page.evaluate(() => window.__caFocus());
    if (!f) continue;
    if (visited.has(f.id)) break;
    visited.add(f.id);
    if (f.skip) continue;
    if (!f.changed.length) await add(page, theme.id, scene, { id: f.id, sig: f.sig, text: f.text, st: 'focus', type: 'focus-none' }, true);
    else if (f.ring !== null && f.ring < 3) await add(page, theme.id, scene, { id: f.id, sig: f.sig, text: f.text, st: 'focus', type: 'focus-low', ratio: f.ring }, true);
    // The focused control's own text, as focus draws it.
    const text = await page.evaluate((i) => window.__ca(null, 'focus', i), f.id);
    await judge(page, theme.id, scene, text.map((t) => ({ ...t, st: t.st === 'focus' ? 'focus' : `${t.st}+focus` })));
  }
}

async function auditPanel(browser, theme, name, panel) {
  const { context, page } = await newPage(browser, theme, panel);
  try {
    await page.goto(BASE, { waitUntil: 'load' });
    await page.waitForSelector('.tabs .panelbody', { timeout: 15_000 });
    await page.waitForTimeout(2500);
    await settle(page, theme);
    await auditState(page, theme, name, '.tabs .panelbody, .tsb');
    if (FOCUS) await focusPass(page, theme, name);
  } finally {
    await context.close();
  }
}

async function auditScene(browser, theme, [scene, root, panel, open, extra]) {
  const { context, page } = await newPage(browser, theme, panel ?? null, extra ?? {});
  try {
    await page.goto(BASE, { waitUntil: 'load' });
    await page.waitForTimeout(2500);
    if (!panel) await pickTheme(page, theme);
    await settle(page, theme);
    await open(page);
    await page.addStyleTag({ content: '*, *::before, *::after { transition: none !important; animation: none !important; }' });
    await page.waitForTimeout(300);
    if (!(await page.locator(root).count())) throw new Error(`${root} did not open`);
    if (PICTURES) {
      mkdirSync(join(OUT, 'pictures'), { recursive: true });
      return void (await page.screenshot({ path: join(OUT, 'pictures', `${scene}-${theme.id}.png`) }));
    }
    if (scene === 'settings' || scene === 'chart-settings') {
      const n = await page.locator('.set-nav button').count();
      for (let i = 0; i < n; i++) {
        await page.locator('.set-nav button').nth(i).click();
        await page.waitForTimeout(500);
        const label = (await page.locator('.set-nav button').nth(i).innerText()).trim().toLowerCase().replace(/\W+/g, '-');
        await auditState(page, theme, `${scene}-${label}`, root);
      }
    } else {
      await auditState(page, theme, scene, root);
      if (FOCUS && root !== '.tip.show' && root !== '.toasts') await focusPass(page, theme, scene);
    }
  } finally {
    await context.close();
  }
}

/** The themes the app ships, read from Settings: each card picked, its colours read back from the stored workspace. */
async function discoverThemes(browser) {
  const { context, page } = await newPage(browser, { colors: {} }, null);
  await page.goto(BASE, { waitUntil: 'load' });
  await page.waitForTimeout(2500);
  await page.locator('.item.icon[data-tip="Settings and colours"]').first().click({ timeout: 5000 });
  await page.locator('.set-nav button', { hasText: 'Themes' }).first().click();
  await page.waitForTimeout(400);
  const names = await page.locator('.theme-card .theme-name').allInnerTexts();
  const out = [];
  for (const name of names) {
    await page.locator('.theme-card', { hasText: name }).first().click();
    await page.waitForTimeout(700);
    const colors = await page.evaluate(() => {
      for (let i = 0; i < localStorage.length; i++) {
        const k = localStorage.key(i);
        if (/workspace$/.test(k)) {
          try {
            const w = JSON.parse(localStorage.getItem(k));
            if (w && w.theme) return w.theme;
          } catch {}
        }
      }
      return {};
    });
    out.push({ id: name.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, ''), name, colors: out.length === 0 ? {} : colors });
  }
  await context.close();
  return out;
}

async function pool(jobs, n) {
  const queue = [...jobs];
  await Promise.all(Array.from({ length: n }, async () => {
    for (let job = queue.shift(); job; job = queue.shift()) await job();
  }));
}

/** The browser, launched again when it goes away mid-run (a renderer crash takes every page with it). */
let browser = null;
async function liveBrowser() {
  if (!browser?.isConnected()) browser = await chromium.launch();
  return browser;
}
const gone = (e) => /closed|crashed|disconnected/i.test(e.message);
/** A job, tried again once on a fresh browser when the browser died under it. */
async function attempt(run) {
  try {
    return await run(await liveBrowser());
  } catch (e) {
    if (!gone(e)) throw e;
    await browser?.close().catch(() => {});
    browser = null;
    return run(await liveBrowser());
  }
}

const started = Date.now();
let themes = [];
if (!MERGE) {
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

  themes = await attempt(discoverThemes);
  if (THEME_PICK.length) themes = themes.filter((t) => THEME_PICK.includes(t.id) || THEME_PICK.includes(t.name.toLowerCase()));
  console.log(`${themes.length} theme(s): ${themes.map((t) => t.name).join(', ')}`);

  let jobs = [];
  const fail = (theme, where, e) => {
    console.log(`${theme.id} ${where}: ${e.message.split('\n')[0]}`);
    findings.set(`${theme.id}|${where}|error`, { theme: theme.id, scene: where, type: 'error', st: '-', sig: e.message.split('\n')[0], count: 1 });
  };
  for (const theme of themes) {
    report.themes[theme.id] = theme;
    for (const [name, panel] of PANELS) {
      if (ONLY.length && !ONLY.includes(name) && !ONLY.includes(panel.type)) continue;
      jobs.push(() => attempt((b) => auditPanel(b, theme, name, panel)).catch((e) => fail(theme, name, e)));
    }
    for (const scene of SCENES) {
      if (ONLY.length && !ONLY.includes(scene[0])) continue;
      jobs.push(() => attempt((b) => auditScene(b, theme, scene)).catch((e) => fail(theme, scene[0], e)));
    }
  }
  if (SHARDS > 1) jobs = jobs.filter((_, i) => i % SHARDS === SHARD - 1);
  let done = 0;
  const total = jobs.length;
  try {
    await pool(jobs.map((j) => async () => {
      await j();
      if (++done % 10 === 0) console.log(`${done}/${total} (${Math.round((Date.now() - started) / 1000)}s)`);
    }), JOBS);
  } finally {
    await browser?.close().catch(() => {});
  }
}

/* ------------------------------------------------------------------ the report */

report.findings = [...findings.values()];
if (SHARDS > 1) {
  // A shard's part, for --merge to put together.
  writeFileSync(join(OUT, `report${PART}.json`), JSON.stringify(report));
  console.log(`shard ${SHARD}/${SHARDS}: ${report.findings.length} finding(s) in ${join(OUT, `report${PART}.json`)}; run --merge when every shard is done`);
  process.exit(0);
}
if (MERGE) {
  // Every shard's part in OUT, one finding per theme/scene/state/look as in a single run.
  const merged = new Map();
  for (const f of readdirSync(OUT).filter((n) => /^report-s\d+of\d+\.json$/.test(n))) {
    const part = JSON.parse(readFileSync(join(OUT, f), 'utf8'));
    Object.assign(report.themes, part.themes);
    for (const x of part.findings) {
      const key = `${x.theme}|${x.scene}|${x.st}|${x.type}|${x.sig}|${x.fg ?? ''}|${x.bg ?? ''}`;
      if (merged.has(key)) merged.get(key).count += x.count;
      else merged.set(key, x);
    }
  }
  report.findings = [...merged.values()];
  themes = Object.values(report.themes);
}
const FAIL_TYPES = ['critical', 'text', 'placeholder', 'icon', 'hover-worse', 'focus-none', 'focus-low', 'disabled-same', 'error'];
const counts = {};
for (const f of report.findings) {
  const by = (counts[f.type] ??= { total: 0, state: {}, theme: {} });
  by.total++;
  const st = f.st.replace(/^(selected|disabled)\+/, '$1+');
  by.state[st] = (by.state[st] ?? 0) + 1;
  by.theme[f.theme] = (by.theme[f.theme] ?? 0) + 1;
}
report.counts = counts;
writeFileSync(join(OUT, 'report.json'), JSON.stringify(report, null, 1));
const lines = [];
lines.push(`Contrast audit, ${themes.length} theme(s), ${MERGE ? "merged from shards" : `${Math.round((Date.now() - started) / 1000)}s`}`);
for (const t of FAIL_TYPES.concat(Object.keys(counts).filter((k) => !FAIL_TYPES.includes(k)))) {
  const c = counts[t];
  if (!c) continue;
  lines.push(`\n${t}: ${c.total}`);
  lines.push(`  by state: ${Object.entries(c.state).map(([k, v]) => `${k} ${v}`).join(', ')}`);
  lines.push(`  by theme: ${Object.entries(c.theme).sort((a, b) => b[1] - a[1]).map(([k, v]) => `${k} ${v}`).join(', ')}`);
}
lines.push('\nFindings (worst first):');
const order = (f) => (f.type === 'critical' ? 0 : f.type === 'error' ? 1 : 2) * 100 + (f.ratio ?? 50);
for (const f of report.findings.sort((a, b) => order(a) - order(b)))
  lines.push(`${f.type.padEnd(13)} ${f.theme.padEnd(22)} ${f.scene.padEnd(24)} ${f.st.padEnd(16)} ${f.ratio !== undefined ? String(f.ratio).padStart(5) : '    -'} ${f.fg ?? ''}/${f.bg ?? ''}  ${f.sig}  “${f.text ?? ''}” ×${f.count}${f.was ? ` (was ${f.was})` : ''}${f.shot ? `  [${f.shot}]` : ''}`);
writeFileSync(join(OUT, 'report.txt'), `${lines.join('\n')}\n`);
const failing = report.findings.filter((f) => ['critical', 'text', 'placeholder', 'icon', 'hover-worse', 'focus-none', 'focus-low', 'error'].includes(f.type)).length;
console.log(lines.slice(0, 40).join('\n'));
console.log(`\n${failing} failing finding(s); report in ${join(OUT, 'report.txt')}`);
process.exit(failing ? 1 : 0);
