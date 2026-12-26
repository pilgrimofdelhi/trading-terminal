#!/usr/bin/env node
/**
 * Trading flows, end to end in a browser against the mock server answers of
 * scripts/audit-mocks.mjs: what the order tickets send, and how often.
 *
 * - The chart's ticket: Enter reviews, Enter places — once, however fast the
 *   keys come; Esc does not leave the review while the order is on its way; a
 *   retry after a server error sends the same tag (the server places it once);
 *   after no answer in 30 s, the next order sent keeps the tag even if changed.
 * - The chart ticket's sliders: the risk dragged sizes the shares, the stop at 1.5 normal moves, the target at
 *   2R, the keys step them, and the order placed through the review carries what they set.
 * - The manual ticket (Trade Plan → + New order): a double click places once;
 *   a retry keeps its tag; a sell carries no stop left from the buy.
 * - Edge Lab: a double click on Run starts one run; a run is deleted on the
 *   second click of its ×, not the first.
 * - The chart's 360 button shows Stock 360: from a maximized chart, with a
 *   section drawer open, and once one exists (linked or not), never a second.
 * - The financial tables' heatmap: cells shaded with a reason; "Colour cells"
 *   off clears them, and stays off after a reload.
 * - The colour picker's My colours: a colour saved from a chart's settings goes
 *   on the candles' body, is sent with the workspace, and is still there after
 *   a reload, in every picker; Delete removes it.
 * - Pane maximize: RSI added from the picker, the price pane maximized leaves
 *   RSI no height (its value read in the main legend); Escape restores; the
 *   state survives a reload; a new indicator pane added meanwhile restores.
 *
 * - Pane resize: three panes and a volume band; each line dragged slowly stays under the
 *   pointer and moves only its two panes, flicked past the next it stops there and comes back
 *   with the pointer, the price pane keeps its least height, row-resize cursor, kept on reload.
 *
 * - The chart legend holds still: with five indicators on, the pointer run
 *   along a legend row's name (the crosshair moving bar to bar under it) and
 *   then across the bars, the rows keep their boxes, the buttons stay put, and
 *   only the figures' text changes (no rows or spans built again).
 *
 * - Pocket Pivot Volume on the NSE stock's daily chart: along the price pane's
 *   foot (no pane of its own), its legend row with the price pane's, the
 *   chart's own volume not drawn under it as well (back in "Own pane"), no
 *   page errors (--ppv-shot FILE keeps a picture). A day of 30 × the usual
 *   volume in view: the usual bar a third of its pane or more, the bars on the
 *   pane's foot; its Bull Snort and HVE marks under the candles on the price
 *   chart, none in its pane, the pointer on one showing its words.
 *
 * - Plot types: RSI Ribbon's RSI 1 set to Columns on its Style tab changes its pane and is kept after a
 *   reload, its fills off leave its lines; Trend Strength's areas as lines; Pocket Pivot Volume's bars as a line.
 *
 * - Pocket Pivot Volume's Style tab: its seven marks, each its shape and name (HVE, IPO, HVY, HVQ, Bull
 *   Snort, the quarter's and year's lowest), and its five bar colours; Bull Snort's colour changed there
 *   changes its square under the candles; HVQ turned off takes its triangle away; both kept after a reload.
 *
 * - Winner Study: every trend of a stock in the table and on the app's own chart, a row's zoom, switches and limits kept,
 *   tags and notes, any stock searched for, the picture and the data; without a study run; on an ordinary chart, and in a
 *   replay. Train my eye: nothing on the page or sent to it tells the stock or what came (--wstudy-shot DIR).
 *
 * - Settings windows: at 700 px and 1500 px, dragged both ways at one height, its header kept on screen; a press on
 *   the chart closes and keeps, and draws nothing; Esc undoes; the colour picker's presses do not close it; the
 *   controls stand in one column; an indicator's values off, and all of them, still so after a reload.
 *
 * - The info box's fields: its legend row's gear opens a box per field; RVol
 *   and Sector turned off leave the box and the rest stay; kept after a
 *   reload; Reset to default brings them back; every field off hides the box.
 * - Drawing text: a horizontal ray's text set to "Previous ATH", Top + Right,
 *   Bold, is saved so and drawn over the ray at the right edge; a Text
 *   drawing is picked by its words and dragged ~100px (its anchor moves),
 *   and once locked it stays put.
 * - Brush smooth: a stroke dragged with the pointer jittering ±2px is drawn without kinks, as thick all along,
 *   no gaps, and saved thinned (fewer points); `--brush-shot FILE` keeps a scribble (curve, zig-zag with an
 *   arrow, a highlighter crossing itself).
 * - Draw on panes: a trend line and a horizontal line in RSI Ribbon's, Trend Strength's and RSI's panes, saved
 *   with the pane's key, still there after a reload, dragged on the pane's values; a position in a pane says why not.
 * - Markup: every tool draws over a chart and a table, a mark moved, sized, restyled and undone, the chart beneath
 *   still and no key heard by the page; the saved, camera's and copied pictures have the marks where they were and
 *   no toolbar; Done, a reload, a resized window, Start fresh and Esc (--markup-shot DIR keeps the pictures).
 * - Markup words: words and lines selected in a text take colours of their own (swatches and the picker), kept
 *   through typing, a reload and into the saved picture; the whole text coloured is one colour again.
 * - Drawing text colours: a Text of three lines, two of them and one word in colours of their own (swatches and the
 *   picker), saved with it and drawn so; they follow an edit, undo and redo, a reload, a paste, a side dragged in and into
 *   the picture; a template has none; with nothing selected a colour is the whole text's (--colours-shot DIR).
 * - Type on chart: a Text typed where it was put, no dialog: lines, a double click back into it, Esc, Ctrl + Enter or a
 *   click outside to finish, none made with no words and an old one emptied as it was, one undo a time, a word in a
 *   swatch's colour, no key heard by the chart; typed, wrapped, zoomed and finished its words stand on the same pixels
 *   (the field's own within one); in RSI's pane; locked not at all; kept through a new timeframe and its panel closed
 *   (--type-shot DIR keeps the pictures).
 * - Text wrap: a Text drawing with a long sentence, its right side dragged in,
 *   saved so (wrap, wrapW); drawn narrower and in several lines (a pixel diff
 *   against the chart without it), and dragged by a word on its second line; a
 *   corner makes its letters larger, undone in one step.
 *
 * - Terminal font: Settings → Themes → Font; a sans changes the page's and the chart's text, prices stay in
 *   columns, a reload keeps it, and Monospace again gives the chart back to the pixel.
 *
 * - Scale risk by market regime: the switch is the server's (`regimeScale` in
 *   /api/trade/settings). A switch this browser kept on before is moved there
 *   once and the local copy cleared; turned off and on in the Regime panel, it
 *   is written to the server and still so after a reload; the panel says it
 *   applies to Auto mode's own orders too.
 *
 * - Smoothness: the info box's row after ATR, of the days or of the chart's own bars at another timeframe; the
 *   Screener's column and its sort, "Hide choppy stocks" and a least number, kept over a reload and shared with
 *   Market Pulse; an index's chart has none until it is turned on (--smooth-shot DIR keeps pictures).
 *
 * - The Screener's Export: a picture (2×, the theme's colours, named for the
 *   screen and day), its strongest 1M cell tinted with up's colour, and a CSV of
 *   the list as shown; a long list in pages.
 *
 * - Sectors → Seasonality: years, months (the average of all years and one
 *   year's) and quarters; a row hidden leaves the table and the ranks and is
 *   kept with the layout; a name lists its stocks, a stock clicked turns the
 *   linked chart to it; a cell lists them over its period; Esc closes.
 *
 * - Live market: signed in, Breadth and Screener are asked with `live=1` and say `Live 11:29`; a minute later the
 *   figures move while the scroll, the open screen, its sort and the rows themselves stay; an early screen says it may
 *   drop out; two panels share one request; a refused token gives the close and why; after the close `close pending`;
 *   the Regime panel says sizing uses the last close; signed out, the addresses and the note are as they were.
 *
 * - Trade marks: Chart settings → My trades reads two tradebooks and a holdings file at once, a line each; Buy and Sell on
 *   MACPOWER's candles without a reload, none on another stock, on its BSE chart too; off in the settings or the
 *   right-click menu, kept after a reload; paper outlined; in the saved picture; signed out, from the browser
 *   (--trades-shot DIR keeps pictures).
 *
 * - My position: a stock held with Zerodha and Dhan has its average drawn, 100 shares counted once; a stop set by dragging
 *   it, by percent and by typing, kept after a reload, its alert moved and deleted with it; adding worked out, nothing
 *   sent; each switch; no amounts when hidden; none of it in a saved picture until asked for; gone when sold; signed out,
 *   from the browser; no order ever sent (--mine-shot DIR).
 *
 * - Trailing stop: 15% under his average, then 20% under the highest close, in the stop's box and on the chart; under
 *   water said; the average followed; Holdings' checks and all at once, undone; signed out (--trail-shot DIR).
 *
 * - Frames: a chart's picture and the workspace's on a background: twenty of them, words that read, shapes, the chart's own
 *   pixels, copy begun in the click, his own image in this browser alone, Reset, none (--frames-shot DIR).
 *
 * - Chart settings: every switch of Show turned, seen on the chart, kept after a reload and turned back to the very same
 *   picture; every search result's row there; the dialog one size; the keyboard; the resets; links (--settings-shot DIR).
 *
 * - Favourites bar: over a chart; gone while a section is open or a tab with no chart is shown, and back after.
 *
 * - Split alerts: an Indian stock's price alerts on a split's ex-date, in a page open since the day before: the first price
 *   of the new shares fires nothing, the alert says what it was set at, a true cross of the carried level is told.
 * - My entry and exit: its button, one post, its progress; done, the answer first with the counts, the tables by setup
 *   and way in read against the run's own figures; the days a price tore apart named; the file saved (--my-entry-shot DIR).
 *
 * - Buying in parts: its button, one post, its progress; done, the question first, the ten plans against the run's own figures,
 *   the accounts at 1% and at the same worst fall, the file saved (--parts-shot DIR).
 *
 * - Winners study: its button, one post, its progress; done, the scoreboard, the traits, the stages, the market and the
 *   checklist against the run's own figures; the list filtered and sorted; a story opened, read week by week, as a table and
 *   on the chart, and back to where the list was; a story the server cannot give; the file saved (--winners-shot DIR).
 *
 * - Tracking: the rules and how long it needs before Start, one post, begun with nothing yet, the first positions after an
 *   evening, never a verdict before its time, the file saved, ended and still read (--tracking-shot DIR).
 *
 * - Exit test: Holdings → Analytics → Exit test: asked for only when opened, his rules' figures against the mock's own
 *   positions, both readings, a rule's positions, the verdicts in words; the weekly RSI table over each span, an episode
 *   opened on a weekly chart; the ways to build a position on both sets of days, how long uptrends last by both of its
 *   ends; the choices kept; a server that fails or is too old said, and tried again (--exits-shot DIR).
 *
 * - Plan day: a shortlist pasted in the evening is the next session's and there in the morning; the last list
 *   can be used again (--plan-shot FILE).
 *
 * - Tradebook analytics: Holdings → Analytics' figures against the same worked out from the mock's rows; its filters kept
 *   on reload; groups under 10 trades marked; the trade list sorted, a stock clicked and one opened by the keyboard on the
 *   linked chart; what is left out said; the trades started since a day, booked and open apart, and what stocks did after
 *   each sale, against the mock's own; the export read back against the cards, with amounts and without; the server failing, a tradebook in the browser and none at all, each in words
 *   (--analytics-shot DIR keeps pictures).
 *
 * - Keep strongest: forty stocks for the next session ranked; nothing is benched until the click, then the
 *   strongest stay with their modes and the rest go to the bench, dimmed and counted; sorted by strength, one
 *   brought back and one benched by hand, a stock pasted afterwards trades, Keep all undoes it, a list used again
 *   comes whole, and a day later the bench is as it was left (--keep-shot DIR).
 *
 * - Realised gains: Holdings → Realised with a split and a bonus, a sale of many lots one row that opens to them, how far
 *   the tradebook goes with a button to add to it, and the server failing said and tried again.
 *
 * Not run in CI. Against a built app served by `vite preview`:
 *
 *   cd web && deno task build && npx vite preview --port 4173 &
 *   NODE_PATH=$(npm root -g) node scripts/trade-flows.mjs
 *
 * Exit code 1 when a flow fails.
 */
import { createRequire } from 'node:module';
import { readFileSync } from 'node:fs';
import { MOCK_TRADEBOOK } from './mock-tradebook.mjs';
import { MOCK_MY_ENTRY, MOCK_PARTS, MOCK_TRACK, MOCK_TRACKS, MOCK_WINNER_STORIES, MOCK_WINNERS } from './mock-plans.mjs';
import { MOCK_EXITS, MOCK_TRENDS, MOCK_WEEKLY_RSI } from './mock-exits.mjs';
import { MOCK_WSTUDY, WS_EYE, WS_OTHER, WS_STOCK, wsAnswer } from './mock-winner-study.mjs';
import { answer as mockAnswer, exportAnswer, mockRoutes, MOCK_NOW, MOCK_STOCK, withLive } from './audit-mocks.mjs';

const require = createRequire(import.meta.url);
let chromium;
try {
  ({ chromium } = require('playwright'));
} catch {
  console.error('playwright is not installed: npm i -g playwright (or set NODE_PATH to where it is)');
  process.exit(2);
}

const args = process.argv.slice(2);
const BASE = (() => {
  const i = args.indexOf('--base');
  return i >= 0 ? args[i + 1] : 'http://127.0.0.1:4173/';
})();

const workspace = (panel) => ({
  v: 1,
  name: 'Flows',
  savedAt: Date.now() + 86_400_000,
  root: { kind: 'tabs', id: 'tabs-flow', panels: ['p-flow'], active: 'p-flow' },
  panels: { 'p-flow': { link: 'green', market: MOCK_STOCK, timeframe: '1d', ...(panel.type === 'chart' ? { buySell: true } : {}), ...panel } },
  links: { green: { market: MOCK_STOCK, timeframe: '1d' } },
  ownTimeframes: true,
});

const CATALOG = {
  updatedAt: 0,
  venues: [],
  columns: ['symbol', 'base', 'quote', 'priceDecimals', 'quoteVolume24h', 'lastPrice', 'changePct', 'native', 'name', 'class'],
  markets: { index: [['MACPOWER_NS', 'MACPOWER', 'INR', 2, 1e7, 2480.4, 1.2, null, 'Macpower CNC Machines', 'stock']] },
};

const failures = [];
const check = (name, ok, detail = '') => {
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${name}${detail ? ` — ${detail}` : ''}`);
  if (!ok) failures.push(name);
};
/** The app's own question (components/Ask) answered, yes or no: what it said. */
async function answered(page, yes) {
  const box = page.locator('.dialog.ask:not([data-leaving] *)');
  await box.waitFor({ timeout: 5000 });
  const said = `${await box.locator('.title').innerText()} ${await box.locator('.ask-body').innerText()}`;
  await box.locator('.ask-foot button').nth(yes ? 1 : 0).click();
  return said;
}
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/**
 * A page on `panel`, every `/api` answered by the mocks, and `posts` answered
 * by `answer(path, body, n)` (n: how many times that path was posted) with
 * each body kept in `sent[path]`.
 */
async function open(browser, panel, answer, extraInit, before) {
  const context = await browser.newContext({ viewport: { width: 1500, height: 1000 }, acceptDownloads: true });
  await mockRoutes(context, BASE);
  const sent = {};
  // Registered last, asked first.
  await context.route('**/api/**', async (route) => {
    const req = route.request();
    const path = new URL(req.url()).pathname;
    // The catalogue: one NSE stock, for the manual ticket's search.
    if (path === '/api/catalog') return route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(CATALOG) });
    if (req.method() === 'GET' || path === '/api/trade/exit-plan/check') return route.fallback();
    const body = req.postDataJSON?.() ?? null;
    (sent[path] ??= []).push(body);
    const a = await answer(path, body, sent[path].length);
    if (!a) return route.fallback();
    return route.fulfill({ status: a.status ?? 200, contentType: 'application/json', body: JSON.stringify(a.body ?? {}) });
  });
  await context.addInitScript(
    ([doc, extra]) => {
      if (sessionStorage.getItem('flow-seeded')) return;
      sessionStorage.setItem('flow-seeded', '1');
      localStorage.clear();
      localStorage.setItem('tradoor:workspace', JSON.stringify(doc));
      for (const [k, v] of Object.entries(extra ?? {})) localStorage.setItem(k, v);
    },
    [workspace(panel), extraInit ?? {}],
  );
  await before?.(context);
  const page = await context.newPage();
  const errors = [];
  page.on('pageerror', (e) => errors.push(e.message));
  await page.goto(BASE, { waitUntil: 'load' });
  await page.waitForSelector('.tabs .panelbody', { timeout: 15_000 });
  await page.waitForTimeout(1500);
  return { context, page, sent, errors };
}

const PLACED = { orderId: 'PAPER-77', status: 'open', positionId: 'p77', message: null, warnings: [] };

async function chartTicket(browser) {
  // The place answer waits a moment, as a real server can: keys pressed meanwhile must not place again.
  let fail = true;
  const { context, page, sent, errors } = await open(
    browser,
    { type: 'chart' },
    async (path, _b, n) => {
      if (path !== '/api/trade/orders') return null;
      await sleep(800);
      // The first answer a server error; the retry placed.
      if (fail && n === 1) return { status: 500, body: { error: 'boom' } };
      return { body: PLACED };
    },
    { 'tradoor:ticket-full': '1' },
  );
  await page.locator('.chartcol .ct-q-buy').first().click({ timeout: 6000 });
  await page.waitForSelector('.ct-dock', { timeout: 6000 });
  await page.waitForTimeout(800);
  await page.locator('.ct-dock .ct-go').click({ timeout: 4000 });
  await page.waitForSelector('.ct-dock.review', { timeout: 4000 });
  check('chart ticket: the review shows after Review', true);
  // Enter three times at once: one order on its way.
  await page.keyboard.press('Enter');
  await page.keyboard.press('Enter');
  await page.keyboard.press('Enter');
  // Esc while it is on its way: the review stays (its answer decides).
  await page.keyboard.press('Escape');
  check('chart ticket: Esc while placing keeps the review', await page.locator('.ct-dock.review').count() === 1);
  await page.waitForTimeout(1200);
  check('chart ticket: three Enters place once', (sent['/api/trade/orders'] ?? []).length === 1, `${(sent['/api/trade/orders'] ?? []).length} posts`);
  const err = await page.locator('.ct-dock .ct-preview .ct-error').textContent().catch(() => null);
  check('chart ticket: a server error is shown in the review', !!err && /problem/.test(err), err ?? 'nothing shown');
  // Retry: the same tag.
  fail = false;
  await page.locator('.ct-dock .ct-place').click({ timeout: 4000 });
  await page.waitForTimeout(1300);
  const bodies = sent['/api/trade/orders'] ?? [];
  check('chart ticket: the retry sends the same tag', bodies.length === 2 && !!bodies[0]?.tag && bodies[0].tag === bodies[1].tag, bodies.map((b) => b?.tag).join(' / '));
  check('chart ticket: closed once placed', (await page.locator('.ct-dock').count()) === 0);
  check('chart ticket: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();
}

/**
 * No answer in 30 s (WT-23): the review says it may have gone through and stays; back to edit, the order
 * changed (the quantity), reviewed and placed again: the same tag, so a first order that did go through is
 * answered (repeat), never placed twice.
 */
async function chartTicketTimeout(browser) {
  const { context, page, sent, errors } = await open(
    browser,
    { type: 'chart' },
    async (path, _b, n) => {
      if (path !== '/api/trade/orders') return null;
      // The first never answered (the browser gives up at 30 s); the second the earlier order, as the server does.
      if (n === 1) await sleep(40_000);
      return { body: { ...PLACED, repeat: true } };
    },
    { 'tradoor:ticket-full': '1' },
  );
  await page.locator('.chartcol .ct-q-buy').first().click({ timeout: 6000 });
  await page.waitForSelector('.ct-dock', { timeout: 6000 });
  await page.waitForTimeout(800);
  await page.locator('.ct-dock .ct-go').click({ timeout: 4000 });
  await page.waitForSelector('.ct-dock.review', { timeout: 4000 });
  await page.keyboard.press('Enter');
  await page.waitForSelector('.ct-dock .ct-preview .ct-error', { timeout: 35_000 });
  const err = await page.locator('.ct-dock .ct-preview .ct-error').textContent();
  check('chart ticket timeout: says it may have gone through', /may or may not/.test(err ?? ''), err ?? '');
  check('chart ticket timeout: the review stays, Place usable', (await page.locator('.ct-dock.review').count()) === 1 && (await page.locator('.ct-dock .ct-place').isEnabled()));
  // Back to edit, a different quantity, reviewed and placed.
  await page.keyboard.press('Escape');
  await page.waitForTimeout(300);
  const qty = page.locator('.ct-dock [data-field="qty"] input').first();
  const was = Number(await qty.inputValue());
  await qty.fill(String((was || 1) + 1));
  await page.locator('.ct-dock .ct-go').click({ timeout: 4000 });
  await page.waitForSelector('.ct-dock.review', { timeout: 4000 });
  await page.locator('.ct-dock .ct-place').click({ timeout: 4000 });
  await page.waitForTimeout(800);
  const bodies = sent['/api/trade/orders'] ?? [];
  check('chart ticket timeout: the next order after no answer keeps the tag', bodies.length === 2 && !!bodies[0]?.tag && bodies[0].tag === bodies[1].tag && bodies[0].qty !== bodies[1].qty, bodies.map((b) => `${b?.qty}@${b?.tag}`).join(' / '));
  check('chart ticket timeout: the earlier order is said to be the one placed', (await page.locator('.toast', { hasText: 'Already placed' }).count()) > 0);
  check('chart ticket timeout: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();
}

/** The favourite tools' bar is there for a chart alone: not over a section, nor with no chart on screen. */
async function favouritesBar(browser) {
  const both = workspace({ type: 'chart' });
  both.root = { kind: 'tabs', id: 'tabs-flow', panels: ['p-flow', 'p-hold'], active: 'p-flow' };
  both.panels['p-hold'] = { type: 'holdings', link: 'green', market: MOCK_STOCK, timeframe: '1d' };
  const { context, page, errors } = await open(browser, { type: 'chart' }, async () => null, { 'tradoor:workspace': JSON.stringify(both) });
  const shown = () => page.locator('.favbar').count();
  check('favourites bar: over a chart', (await shown()) === 1);
  await page.locator('.tsb-btn').first().click();
  await page.waitForSelector('.sdr', { timeout: 6000 });
  check('favourites bar: gone while a section is open', (await shown()) === 0);
  await page.keyboard.press('Escape');
  await page.waitForTimeout(500);
  check('favourites bar: back when it closes', (await shown()) === 1);
  await page.locator('.tablist > *', { hasText: 'Holdings' }).first().click();
  // The chart has read the tradebook by now: Holdings opens with it already in.
  check('favourites bar: Holdings opens beside a chart that read the tradebook first', await page.waitForSelector('.panelcol.hd', { timeout: 6000 }).then(() => true, () => false), (await page.locator('.panelbody').first().innerText()).slice(0, 80));
  check('favourites bar: gone on a tab with no chart', (await shown()) === 0);
  for (const view of ['Realised', 'Analytics', 'Reconcile']) {
    await page.locator('.hd .toolbar button, .hd [role=radio]', { hasText: view }).first().click();
    await page.waitForTimeout(700);
    check(`favourites bar: ${view} opens too`, !/hit an error/.test(await page.locator('.panelbody').first().innerText()));
  }
  check('favourites bar: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();
}

/** A shortlist pasted in the evening is the next session's, and there in the morning; the day before's can be used again. */
async function planDay(browser) {
  const kept = { '2026-12-21': ['OLDCO_NS', 'MACPOWER_NS'] };
  const row = (sym) => ({ market: `index:${sym}`, symbol: sym.replace('_NS', ''), mode: 'inherit', product: 'auto', mtf: { eligible: true, leverage: 4 }, state: { pdh: null, ltp: null, distPct: null, rvol: null, dayLow: null, atrDaily: null, status: 'waiting', reason: null, entries: 0 } });
  const at = async (ist, step) => {
    const { context, page, errors } = await open(browser, { type: 'tradeplan' }, async () => null, undefined, async (ctx) => {
      await ctx.clock.setFixedTime(new Date(`${ist}:00+05:30`));
      await ctx.route('**/api/trade/plan**', async (route) => {
        const req = route.request();
        let date = new URL(req.url()).searchParams.get('date');
        if (req.method() === 'PUT') {
          const b = req.postDataJSON();
          date = b.date;
          kept[date] = b.items.map((i) => i.market.replace('index:', ''));
        }
        return route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify({ date, items: (kept[date] ?? []).map(row) }) });
      });
    });
    await step(page);
    check(`plan day: no page errors (${ist})`, errors.length === 0, errors.join(' | '));
    await context.close();
  };
  const day = (page) => page.locator('.tp-sec-head [role=radio][aria-checked=true]').textContent();
  const names = (page) => page.locator('.tp-list .tp-sym').allTextContents();
  await at('2026-12-22T21:00', async (page) => {
    check('plan day: in the evening the next session is shown', (await day(page)) === 'Tomorrow · Wed 23 Dec', await day(page));
    await page.locator('.tp-btn', { hasText: 'Paste shortlist' }).click();
    await page.locator('.tp-paste textarea').fill('MACPOWER');
    await page.locator('.tp-paste .tp-primary').click();
    await page.waitForSelector('.tp-list .tp-sym', { timeout: 4000 });
    check('plan day: it is saved for that session', kept['2026-12-23']?.join() === 'MACPOWER_NS' && !kept['2026-12-22'], JSON.stringify(kept));
    const i = args.indexOf('--plan-shot');
    if (i >= 0) await page.screenshot({ path: args[i + 1] });
    await page.locator('.tp-sec-head [role=radio]', { hasText: 'Today' }).click();
    await page.waitForSelector('.tp-btn:has-text("Use the list of")', { timeout: 4000 });
    check("plan day: today's list is its own, and offers the last one", (await names(page)).length === 0 && (await page.locator('.tp-btn', { hasText: 'Use the list of' }).textContent()).includes('Mon 21 Dec (2 stocks)'));
    await page.locator('.tp-btn', { hasText: 'Use the list of' }).click();
    await page.waitForSelector('.tp-list .tp-sym', { timeout: 4000 });
    check('plan day: the last list is used again', (await names(page)).map((n) => n.trim()).join() === 'OLDCO,MACPOWER' && kept['2026-12-23'].length === 1, (await names(page)).join());
  });
  await at('2026-12-23T08:45', async (page) => {
    check('plan day: in the morning the list made in the evening is there', (await day(page)) === 'Today · Wed 23 Dec' && (await names(page)).map((n) => n.trim()).join() === 'MACPOWER', `${await day(page)}: ${(await names(page)).join()}`);
  });
}

/** "Keep strongest": only on the click, the rest benched and not lost, the bench kept with the day's list. */
async function keepStrongest(browser) {
  const names = Array.from({ length: 40 }, (_, i) => `STK${String(i + 1).padStart(2, '0')}_NS`);
  const entry = (sym, i) => ({ market: `index:${sym}`, mode: i % 5 === 0 ? 'auto' : 'inherit', product: i % 7 === 0 ? 'swing' : 'auto', benched: false });
  const kept = { '2026-12-23': names.map(entry) };
  const puts = [];
  let asked = 0;
  // STK02 the strongest, then STK03 and on; STK01 has too little history.
  const place = (m) => (m.includes('STK01') ? 0 : Number(/\d+/.exec(m)?.[0] ?? 90) - 1);
  const strength = (date) => {
    const list = (kept[date] ?? []).map((i) => i.market);
    const ranked = list.filter(place).sort((a, b) => place(a) - place(b));
    return { date, asOf: '2026-12-22', expected: '2026-12-22', ranked: ranked.length, rows: list.map((market) => (place(market) ? { market, order: ranked.indexOf(market) + 1, score: 100 - ranked.indexOf(market) * 2.5, ranks: [90, 80, 70], returns: [3.1, 8.2, 24.5], atrs: place(market) === 1 ? 8.1 : 2, stretched: place(market) === 1 } : { market, order: list.length, unranked: 'Too little history: traded on 30 of the last 64 trading days' })) };
  };
  const row = (i) => ({ ...i, symbol: i.market.replace('index:', '').replace('_NS', ''), mtf: { eligible: true, leverage: 4 }, state: { pdh: null, ltp: null, distPct: null, rvol: null, dayLow: null, atrDaily: null, status: 'waiting', reason: null, entries: 0 } });
  const at = async (ist, step) => {
    const { context, page, errors } = await open(browser, { type: 'tradeplan' }, async () => null, undefined, async (ctx) => {
      await ctx.clock.setFixedTime(new Date(`${ist}:00+05:30`));
      const json = (route, body) => route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(body) });
      await ctx.route('**/api/trade/strength**', (route) => (asked++, json(route, strength(new URL(route.request().url()).searchParams.get('date')))));
      await ctx.route('**/api/trade/plan**', (route) => {
        const req = route.request();
        let date = new URL(req.url()).searchParams.get('date');
        if (req.method() === 'PUT') {
          const b = req.postDataJSON();
          puts.push(b);
          date = b.date;
          kept[date] = b.items;
        }
        return json(route, { date, items: (kept[date] ?? []).map(row) });
      });
    });
    await page.waitForSelector('.tp-sec-head', { timeout: 6000 });
    await step(page);
    check(`keep strongest: no page errors (${ist})`, errors.length === 0, errors.join(' | '));
    await context.close();
  };
  const list = (page, sel = '.tp-list .tp-row:not(.tp-head)') => page.locator(`${sel} .tp-sym`).allTextContents().then((t) => t.map((n) => n.trim()));
  const benched = () => kept['2026-12-23'].filter((i) => i.benched).length;
  const shot = async (page, name) => {
    const i = args.indexOf('--keep-shot');
    if (i >= 0) await page.screenshot({ path: `${args[i + 1]}/${name}.png` });
  };
  await at('2026-12-22T21:00', async (page) => {
    await page.waitForSelector('.tp-list .tp-far', { timeout: 6000 });
    check('keep strongest: ranked in one request, nothing benched by itself', asked === 1 && puts.length === 0 && (await page.locator('.tp-benched').count()) === 0, `${asked} asked, ${puts.length} saved`);
    check('keep strongest: says which close', (await page.locator('.tp-keep').textContent()).includes('close of Tue 22 Dec'));
    await page.locator('.tp-keep-n').fill('12');
    await page.locator('.tp-keep-n').press('Enter');
    await page.waitForSelector('.tp-benched', { timeout: 4000 });
    const on = kept['2026-12-23'].filter((i) => !i.benched).map((i) => i.market.slice(6, 11));
    check('keep strongest: the twelve strongest stay, the rest benched in one save', puts.length === 1 && on.join() === names.slice(1, 13).map((n) => n.slice(0, 5)).join() && benched() === 28, `${puts.length} saves: ${on.join()}`);
    check('keep strongest: modes and products as they were', JSON.stringify(kept['2026-12-23'].map(({ benched: _, ...i }) => i)) === JSON.stringify(names.map(entry).map(({ benched: _, ...i }) => i)));
    check('keep strongest: counted and said', /40 · 12 trading · 28 on the bench/.test(await page.locator('.tp-sec-head h3', { hasText: 'Shortlist' }).innerText()) && (await page.locator('.tp-said').textContent()).includes('Kept the strongest 12 of 40; 28 on the bench. 1 has no rank'), await page.locator('.tp-said').textContent());
    check('keep strongest: the benched are still there, under the rest', (await list(page)).length === 40 && (await page.locator('.tp-benched').count()) === 28);
    await page.locator('.tp-sort').click();
    await page.waitForTimeout(150);
    const by = await list(page);
    check('keep strongest: sorted strongest first, no rank last', by[0] === 'STK02' && by[12] === 'STK14' && by[39] === 'STK01', by.join());
    await shot(page, 'kept');
    // One brought back by hand, one benched.
    await page.locator('.tp-row', { hasText: 'STK40' }).locator('.tp-bench').click();
    await page.waitForFunction(() => document.querySelectorAll('.tp-benched').length === 27);
    await page.locator('.tp-row', { hasText: 'STK02' }).locator('.tp-bench').click();
    await page.waitForFunction(() => document.querySelectorAll('.tp-benched').length === 28);
    const of = (s) => kept['2026-12-23'].find((i) => i.market.includes(s));
    check('keep strongest: brought back and benched by hand', of('STK40').benched === false && of('STK02').benched === true);
    // A stock pasted afterwards trades; pasted again, a benched one stays.
    await page.locator('.tp-btn', { hasText: 'Paste shortlist' }).click();
    await page.locator('.tp-paste textarea').fill('MACPOWER');
    await page.locator('.tp-paste .tp-primary').click();
    await page.waitForSelector('.tp-list .tp-row:has-text("MACPOWER")', { timeout: 4000 });
    check('keep strongest: a stock pasted afterwards is not benched', of('MACPOWER').benched === false && benched() === 28);
  });
  await at('2026-12-23T08:45', async (page) => {
    await page.waitForSelector('.tp-benched', { timeout: 6000 });
    check('keep strongest: in the morning the bench is as it was left', (await page.locator('.tp-benched').count()) === 28);
    await page.locator('.tp-keep button', { hasText: 'Keep all' }).click();
    await page.waitForFunction(() => !document.querySelector('.tp-benched'));
    check('keep strongest: Keep all brings everyone back', benched() === 0 && kept['2026-12-23'].length === 41);
    kept['2026-12-23'][3].benched = true;
    await page.locator('.tp-sec-head [role=radio]', { hasText: 'Tomorrow' }).click();
    await page.locator('.tp-btn', { hasText: 'Use the list of' }).click();
    await page.waitForSelector('.tp-list .tp-sym', { timeout: 4000 });
    check('keep strongest: a list used again comes whole', kept['2026-12-24'].length === 41 && kept['2026-12-24'].every((i) => i.benched === false));
  });
}

/** Holdings → Analytics → Exit test, beside a linked chart, on the invented answers of mock-exits.mjs. */
async function exitTest(browser) {
  const dir = args.includes('--exits-shot') ? args[args.indexOf('--exits-shot') + 1] : null;
  const PANEL = { type: 'holdings', source: 'csv', view: 'analytics' };
  const both = workspace(PANEL);
  both.root = { kind: 'split', id: 's-flow', dir: 'row', sizes: [0.72, 0.28], children: [both.root, { kind: 'tabs', id: 'tabs-chart', panels: ['p-chart'], active: 'p-chart' }] };
  both.panels['p-chart'] = { ...CHART, link: 'green', market: MOCK_STOCK, timeframe: '1d' };
  const asked = { exits: 0, rsi: 0, trends: 0 };
  let broken = true;
  const { context, page, errors } = await open(browser, PANEL, async () => null, { 'tradoor:workspace': JSON.stringify(both) }, async (ctx) => {
    await ctx.route('**/api/tradebook/exits**', (route) => {
      const url = route.request().url();
      const rsi = url.endsWith('/rsi');
      const trends = url.endsWith('/trends');
      asked[rsi ? 'rsi' : trends ? 'trends' : 'exits'] += 1;
      if (rsi && broken) return route.fulfill({ status: 500, contentType: 'application/json', body: JSON.stringify({ error: 'the test could not be worked out' }) });
      return route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(rsi ? MOCK_WEEKLY_RSI : trends ? MOCK_TRENDS : MOCK_EXITS) });
    });
  });
  await page.waitForSelector('.ta-cards', { timeout: 10_000 });
  check('exit test: nothing asked for before it is opened', asked.exits + asked.rsi + asked.trends === 0);
  await page.locator('.ta button', { hasText: 'Exit test' }).click();
  await page.waitForSelector('.ta-exits', { timeout: 10_000 });
  const rows = (sel) => page.locator(`${sel} tbody tr`).evaluateAll((l) => l.map((r) => [...r.children].map((c) => c.textContent.trim())));
  const signed = (v) => `${v > 0 ? '+' : '−'}${Math.abs(v).toFixed(1)}%`;
  const digits = (s) => Number(s.replace(/[^0-9]/g, '')) * (/[−-]/.test(s) ? -1 : 1);
  let t = await rows('.ta-exits');
  const { rules, outcomes } = MOCK_EXITS.net;
  check('exit test: every rule in its fixed order, his own first', t.length === 11 && t[0][0] === 'What you did' && t[2][0] === '8% stop loss' && t[10][0] === 'Weekly RSI at 80 a third time', t.map((r) => r[0]).join(' | '));
  const avg = (k) => outcomes.reduce((a, o) => a + o[k].pct, 0) / outcomes.length;
  check('exit test: the averages are the positions’ own', t.every((r, k) => r[1] === signed(avg(k))), t.map((r) => r[1]).join(' '));
  check('exit test: verdicts in words, no crown for luck', t[4].at(-1) === 'Clearly better' && t[3].at(-1) === 'Could be luck' && t[1].at(-1) === 'Too few to judge' && /15% stop loss: clearly better/.test(await page.locator('.ta-exit-said').innerText()) && !/best rule/i.test(await page.locator('.ta').innerText()));
  check('exit test: what each stop shook out', t[2][8] === `${rules[2].shaken} of ${rules[2].byStop}` && t[1][8] === '–' && /Shaken out: .*8% stop loss: \d+ of \d+/.test(await page.locator('.ta-exit-said').innerText()), t[2][8]);
  if (dir) await page.screenshot({ path: `${dir}/exits.png` });
  await page.locator('.ta button', { hasText: 'Your real money' }).click();
  t = await rows('.ta-exits');
  const total = (k) => outcomes.reduce((a, o) => a + o[k].rs, 0);
  check('exit test: the rupees add up, later buys told', t.every((r, k) => Math.abs(digits(r[1]) - total(k)) <= 1) && t[0][4] === '–' && / in 6$/.test(t[2][4]), t.map((r) => `${r[1]} ${r[4]}`).join(' | '));
  await page.locator('.ta-since select').selectOption('avg50');
  const list = await rows('.ta-replayed');
  check('exit test: position by position under the rule picked', list.length === outcomes.length && list.some((r) => /under the 50-day average/.test(r[6])) && list.some((r) => r[6] === 'at the next open'), `${list.length} rows`);
  // The second half failed on its own; tried again it comes.
  check('exit test: a failure is said beside what is there', /could not be worked out/.test(await page.locator('.ta-rsi').innerText()));
  broken = false;
  await page.locator('.ta-rsi .jr-btn').click();
  await page.waitForSelector('.ta-weekly', { timeout: 6000 });
  check('exit test: tried again, only what failed is asked for', asked.exits === 1 && asked.rsi === 2 && asked.trends === 1, JSON.stringify(asked));
  let w = await rows('.ta-weekly');
  check('exit test: what followed over 8 weeks to begin with', w.length === 6 && w[1][1] === String(MOCK_WEEKLY_RSI.groups.second[1].n) && w[1][2] === signed(MOCK_WEEKLY_RSI.groups.second[1].avg), w[1].join(' '));
  await page.locator('.ta-rsi button', { hasText: '26 weeks' }).click();
  w = await rows('.ta-weekly');
  const stall = await rows('.ta-stall');
  check('exit test: and over 26, the tests with it', w[1][1] === String(MOCK_WEEKLY_RSI.groups.second[3].n) && stall.length === 9 && stall[1].at(-1) === 'Clearly worse' && stall[8].at(-1) === 'not judged', stall.map((r) => r.at(-1)).join(' | '));
  check('exit test: the caveats are there', /Only companies listed today/.test(await page.locator('.ta-rsi').innerText()) && /not a promise/.test(await page.locator('.ta-exit-said').innerText()));
  if (dir) await page.locator('.ta-rsi').scrollIntoViewIfNeeded().then(() => page.screenshot({ path: `${dir}/weekly.png` }));
  // Ways to build a position: on his own first buys, then on every uptrend's start.
  const plans = MOCK_EXITS.build.readings;
  let b = await rows('.ta-ways');
  check('exit test: five ways in, one buy first', b.length === 5 && b[0][0] === 'All on day one' && b.every((r, k) => r[1] === signed(plans[0].plans[k].ret)) && b[0].at(-1) === '–', b.map((r) => r.join(' ')).join(' | '));
  check('exit test: lower risk and lower return said plainly', /Lower return than all on day one, clearly/.test(await page.locator('.ta-build-said').innerText()) && /both the lower risk and the lower return/.test(await page.locator('.ta-build-said').innerText()));
  await page.locator('.ta-build button', { hasText: 'Held 12 months' }).click();
  check('exit test: too few of his own for twelve months, said', /can be told from another/.test(await page.locator('.ta-build-said').innerText()));
  await page.locator('.ta-build button', { hasText: 'Every uptrend start' }).click();
  b = await rows('.ta-ways');
  check('exit test: the same on every start', b[1][1] === signed(MOCK_TRENDS.build.readings[2].plans[1].ret) && /Clearly lower/.test(b[1].join(' ')), b[1].join(' '));
  if (dir) await page.locator('.ta-build').scrollIntoViewIfNeeded().then(() => page.locator('.ta-build').screenshot({ path: `${dir}/build.png` }));
  let l = await rows('.ta-lasted');
  check('exit test: how long trends ran, by the rise before', l.length === 5 && l[0][1] === '6412' && l[0][4] === '39%' && /does not hold|not settled/.test(await page.locator('.ta-trend-said').innerText()), l[0].join(' '));
  await page.locator('.ta-trends button', { hasText: 'Until 30% off its high' }).click();
  l = await rows('.ta-lasted');
  const [cut, begun] = [await rows('.ta-stops'), await rows('.ta-begun')];
  check('exit test: and by the other end; stops and years with it', l[0][4] === '44%' && cut.length === 8 && cut[0][1] === '52%' && begun.length === 8 && begun[7][3] === '–', `${l[0].join(' ')} | ${cut[0].join(' ')} | ${begun[7].join(' ')}`);
  if (dir) await page.locator('.ta-trends').screenshot({ path: `${dir}/trends.png` });
  await page.locator('.ta-episodes .jr-sym', { hasText: 'KAYNES' }).click();
  await page.waitForTimeout(700);
  const chart = await page.evaluate(() => {
    const w = JSON.parse(localStorage.getItem('tradoor:workspace'));
    return [w.links.green.market, w.panels['p-chart'].timeframe];
  });
  check('exit test: an episode opens on the linked chart, a week a bar', chart.join() === 'index:KAYNES_NS,1w', chart.join());
  await page.reload({ waitUntil: 'load' });
  await page.waitForSelector('.ta-exits', { timeout: 10_000 });
  check('exit test: the view and its choices kept after a reload', (await page.locator('.ta-exits th').nth(1).textContent()) === 'Result' && (await page.locator('.ta-since select').inputValue()) === 'avg50' && (await rows('.ta-ways'))[1][1] === b[1][1] && (await rows('.ta-lasted'))[0][4] === '44%');
  check('exit test: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();
  // A server from before it.
  const old = await open(browser, PANEL, async () => null, { 'tradoor:trade-analytics-view': 'exits' }, (ctx) => ctx.route('**/api/tradebook/exits**', (route) => route.fulfill({ status: 404, contentType: 'text/plain', body: '' })));
  await old.page.waitForSelector('.ta-trouble', { timeout: 10_000 });
  check('exit test: an older server is said to be one', /update Stonky/.test(await old.page.locator('.ta').innerText()));
  await old.context.close();
}

async function manualTicket(browser) {
  const { context, page, sent, errors } = await open(browser, { type: 'tradeplan' }, async (path, _b, n) => {
    if (path !== '/api/trade/orders') return null;
    await sleep(600);
    return n === 1 ? { status: 502, body: { error: 'bad gateway' } } : { body: PLACED };
  });
  await page.locator('.tp-btn', { hasText: '+ New order' }).click({ timeout: 6000 });
  await page.waitForSelector('.tk-manual', { timeout: 4000 });
  const box = page.locator('.tk-manual .tk-search input');
  await box.fill('MACPOWER');
  await box.press('Enter');
  const field = (label) => page.locator('.tk-manual .tk-field', { hasText: label }).locator('input');
  await field('Limit price').fill('2400');
  await field('Stop').fill('2350');
  await field('Quantity').fill('10');
  await page.waitForTimeout(300);
  // Two clicks at once.
  const go = page.locator('.tk-manual .tk-actions button').last();
  await go.click();
  await go.click({ force: true }).catch(() => undefined);
  await page.waitForTimeout(1000);
  const said = await page.locator('.tk-manual .tk-error').textContent().catch(() => null);
  check('manual ticket: a double click sends once', (sent['/api/trade/orders'] ?? []).length === 1, `${(sent['/api/trade/orders'] ?? []).length} posts${said ? `, shown: ${said}` : ''}`);
  await go.click();
  await page.waitForTimeout(1000);
  const bodies = sent['/api/trade/orders'] ?? [];
  check('manual ticket: the retry keeps its tag', bodies.length === 2 && !!bodies[0]?.tag && bodies[0].tag === bodies[1].tag, bodies.map((b) => b?.tag).join(' / '));
  check('manual ticket: a buy carries its stop', typeof bodies[0]?.stop === 'number');
  // A sell after a buy: no stop sent.
  await page.locator('.tp-btn', { hasText: '+ New order' }).click({ timeout: 6000 });
  await page.waitForSelector('.tk-manual', { timeout: 4000 });
  await page.locator('.tk-manual .tk-search input').fill('MACPOWER');
  await page.locator('.tk-manual .tk-search input').press('Enter');
  await field('Limit price').fill('2400');
  await field('Stop').fill('2350');
  await field('Quantity').fill('10');
  await page.waitForTimeout(300);
  await page.locator('.tk-manual .tk-seg button', { hasText: 'Sell' }).click();
  await page.locator('.tk-manual .tk-actions button').last().click();
  await page.waitForTimeout(1000);
  const sell = (sent['/api/trade/orders'] ?? []).at(-1);
  check('manual ticket: a sell carries no stop', sell?.side === 'sell' && sell.stop === undefined, JSON.stringify(sell));
  check('manual ticket: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();
}

/** Edge Lab's Run tab with the momentum portfolio: one run a double click, its results, a run deleted by a second click. */
async function edgeLab(browser) {
  const { context, page, sent, errors } = await open(browser, { type: 'edgelab', tab: 'run' }, async (path) => {
    if (path === '/api/edgelab/runs') {
      await sleep(700);
      return { body: { id: '20261217-071500-c3d4e5' } };
    }
    return null;
  });
  const box = page.locator('.sp-run[data-mode=momentum]');
  await box.waitFor({ timeout: 6000 });
  check('edge lab: four tests, in their order', (await page.locator('.el-run .primary').allTextContents()).join(' | ') === 'Test buying in parts | Test my entry and exit | Run the winners study | Run the portfolio');
  await box.locator('input[placeholder="10000000"]').fill('2500000');
  const run = box.locator('.primary');
  await run.click();
  await run.click({ force: true }).catch(() => undefined);
  await page.waitForSelector('.el-mom', { timeout: 6000 });
  const posts = sent['/api/edgelab/runs'] ?? [];
  check('edge lab: a double click starts one run, with what was typed', posts.length === 1 && posts[0].mode === 'momentum' && posts[0].momentum.topN === 25 && posts[0].settings.capital === 2_500_000, JSON.stringify(posts));
  // The run came back done at once: its results opened.
  check('edge lab: the portfolios against NIFTY', (await page.locator('.el-mom .el-compare thead th').count()) === 6 && (await page.locator('.el-mom .el-svg path').count()) === 5);
  await page.locator('.el-tabs button', { hasText: 'Run' }).click();
  const x = page.locator('.el-run .el-x').first();
  await x.click();
  await page.waitForTimeout(300);
  const deletes = () => Object.entries(sent).filter(([p]) => p.startsWith('/api/edgelab/runs/') && !p.endsWith('/cancel')).length;
  check('edge lab: the first click of × does not delete', deletes() === 0 && (await x.textContent())?.includes('Delete?'));
  await x.click();
  await page.waitForTimeout(500);
  check('edge lab: the second click deletes', deletes() === 1);
  check('edge lab: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();
}

/** Edge Lab's My entry and exit, from its button to the saved file, on the server's own answer (mock-my-entry.json). */
async function myEntryAndExit(browser) {
  const dir = args.includes('--my-entry-shot') ? args[args.indexOf('--my-entry-shot') + 1] : null;
  const plan = MOCK_MY_ENTRY.result.entryPlan;
  let state = 'none';
  const posts = [];
  const { context, page, errors } = await open(browser, { type: 'edgelab', tab: 'run' }, async () => null, {}, async (ctx) => {
    await ctx.route('**/api/edgelab/runs**', async (route) => {
      const [url, method] = [new URL(route.request().url()).pathname, route.request().method()];
      const json = (body, status = 200) => route.fulfill({ status, contentType: 'application/json', body: JSON.stringify(body) });
      if (method === 'POST') return posts.push(JSON.parse(route.request().postData())), (state = 'running'), json({ id: MOCK_MY_ENTRY.id }, 202);
      const { result, config, ...meta } = MOCK_MY_ENTRY;
      const now = { ...meta, status: state };
      if (url.endsWith('/runs')) return json({ runs: state === 'none' ? [] : [now] });
      return json(state === 'done' ? MOCK_MY_ENTRY : { ...now, config, result: null, progress: { phase: 'mysetups', done: 575, total: 2300, day: null, trades: 0 } });
    });
  });
  const go = page.locator('.sp-run[data-mode=entryPlan] .primary');
  await go.waitFor({ timeout: 8000 });
  if (dir) await page.screenshot({ path: `${dir}/run.png` });
  check('my entry: its button', (await go.textContent()) === 'Test my entry and exit');
  await go.click();
  await page.waitForSelector('.el-progress', { timeout: 6000 });
  check('my entry: one post, its progress in words', posts.length === 1 && posts[0].mode === 'entryPlan' && (await page.locator('.el-progress').innerText()).includes('Buying and selling them your way: 575 of 2300 stocks'), JSON.stringify(posts));
  state = 'done';
  await page.waitForSelector('.sp-first', { timeout: 8000 });
  const said = await page.locator('.sp-said').innerText();
  const main = plan.setups[0];
  check('my entry: the question first, then what was tested', /random day/.test(await page.locator('.sp-first').innerText()) && said.includes('not your trades and not a sample') && said.includes(`${main.signals.toLocaleString('en-IN')} times in ${main.stocks.toLocaleString('en-IN')} stocks`) && /third test on the same years/.test(said) && !/undefined|NaN|\{\d/.test(said), said.slice(0, 300));
  await page.evaluate(() => document.querySelectorAll('.el-fold').forEach((d) => (d.open = true)));
  const rows = (sel) => page.locator(`${sel} tbody tr`).evaluateAll((l) => l.map((r) => [...r.children].map((c) => c.textContent.trim())));
  const signed = (v) => (Math.abs(v) < 0.05 ? v.toFixed(1).replace('-', '') : `${v > 0 ? '+' : '−'}${Math.abs(v).toFixed(1)}`);
  const of = (setup, trigger) => plan.rows.filter((r) => r.setup === setup && r.trigger === trigger);
  const same = (t, l) => t.length === 7 && t.every((r, i) => r[1] === l[i].trades.toLocaleString('en-IN') && r[5] === `${signed(l[i].all.ret)}%` && r.at(l[i].trigger === 'breakout' ? 7 : 6) === `${signed(l[i].random.ret)}%`);
  let t = await rows('.xe-results');
  check('my entry: the main setup at the next open, beside a random day', same(t, of('main', 'inside')), t.map((r) => r.slice(0, 7).join(' ')).join(' | '));
  const fold = page.locator('.el-fold', { has: page.locator('.xe-results') });
  await fold.locator('button', { hasText: 'Breakout' }).click();
  check('my entry: on a breakout', same(await rows('.xe-results'), of('main', 'breakout')));
  await fold.locator('select').selectOption('tight');
  t = await rows('.xe-results');
  check('my entry: another setup, not judged against NIFTY', same(t, of('tight', 'breakout')) && t[0][9] === '–', t[0].join(' '));
  t = await rows('.xe-counts');
  check('my entry: signals, stocks and trades of every setup', t.length === 5 && t[0][1] === main.signals.toLocaleString('en-IN') && t[0][3] === main.inside.toLocaleString('en-IN'), t.map((r) => r.join(' ')).join(' | '));
  t = await rows('.xe-accounts');
  const account = plan.accounts.find((a) => a.trigger === 'breakout' && a.exit === 'day5' && a.risk === 1);
  check('my entry: the main setup as an account, whatever setup is shown', t.length === 7 + plan.indices.length && t[2][1] === `${signed(account.later.aYear[1])}%`, t[2].join(' '));
  t = await rows('.xp-torn');
  check('my entry: the days a price tore apart, by name', t.length === plan.torn.length && t.length > 0 && t[0][0] === plan.torn[0].symbol && t[0][1] === plan.torn[0].day, t[0]?.join(' '));
  if (dir) await page.locator('.sp').screenshot({ path: `${dir}/tables.png` });
  const [file] = await Promise.all([page.waitForEvent('download', { timeout: 6000 }), page.locator('.sp .el-btn', { hasText: 'Export' }).click()]);
  const text = await file.createReadStream().then(async (s) => { let out = ''; for await (const c of s) out += c; return out; });
  check('my entry: the file', file.suggestedFilename() === `stonky-my-entry-and-exit-${plan.to}.md` && ['setups', 'results', 'endings', 'before_after', 'accounts', 'indices', 'torn_prices'].every((n) => text.includes(`csv ${n}\n`)), file.suggestedFilename());
  check('my entry: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();
}

/** Edge Lab's Buying in parts, from its button to the saved file, on the server's own answer (mock-parts.json). */
async function buyingInParts(browser) {
  const dir = args.includes('--parts-shot') ? args[args.indexOf('--parts-shot') + 1] : null;
  const plan = MOCK_PARTS.result.parts;
  let state = 'none';
  const posts = [];
  const { context, page, errors } = await open(browser, { type: 'edgelab', tab: 'run' }, async () => null, {}, async (ctx) => {
    await ctx.route('**/api/edgelab/runs**', async (route) => {
      const [url, method] = [new URL(route.request().url()).pathname, route.request().method()];
      const json = (body, status = 200) => route.fulfill({ status, contentType: 'application/json', body: JSON.stringify(body) });
      if (method === 'POST') return posts.push(JSON.parse(route.request().postData())), (state = 'running'), json({ id: MOCK_PARTS.id }, 202);
      const { result, config, ...meta } = MOCK_PARTS;
      const now = { ...meta, status: state };
      if (url.endsWith('/runs')) return json({ runs: state === 'none' ? [] : [now] });
      return json(state === 'done' ? MOCK_PARTS : { ...now, config, result: null, progress: { phase: 'parts', done: 575, total: 2300, day: null, trades: 0 } });
    });
  });
  const go = page.locator('.sp-run[data-mode=parts] .primary');
  await go.waitFor({ timeout: 8000 });
  if (dir) await page.screenshot({ path: `${dir}/run.png` });
  check('parts: its button is the first', (await page.locator('.sp-run .primary').first().textContent()) === 'Test buying in parts');
  await go.click();
  await page.waitForSelector('.el-progress', { timeout: 6000 });
  check('parts: one post, its progress in words', posts.length === 1 && posts[0].mode === 'parts' && (await page.locator('.el-progress').innerText()).includes('Buying and selling them in ten ways: 575 of 2300 stocks'), JSON.stringify(posts));
  state = 'done';
  await page.waitForSelector('.sp-first', { timeout: 8000 });
  const [first, said, head] = [await page.locator('.sp-first').innerText(), await page.locator('.sp-said').innerText(), await page.locator('.sp .el-head').innerText()];
  check('parts: the question first, then the 50% rally, and the fourth look at the top', /buying in parts with a 7% stop on the whole/.test(first) && said.startsWith('Is a 50% rally normal.') && head.includes('the fourth look at these years') && /fourth test on the same years/.test(said) && !/undefined|NaN|\{\d/.test(first + said), first);
  await page.evaluate(() => document.querySelectorAll('.el-fold').forEach((d) => (d.open = true)));
  const rows = (sel) => page.locator(`${sel} tbody tr`).evaluateAll((l) => l.map((r) => [...r.children].map((c) => c.textContent.trim())));
  const inR = (v) => `${Math.abs(v) < 0.005 ? '' : v < 0 ? '−' : '+'}${Math.abs(v).toFixed(2)}R`;
  const signed = (v) => (Math.abs(v) < 0.05 ? v.toFixed(1).replace('-', '') : `${v > 0 ? '+' : '−'}${Math.abs(v).toFixed(1)}`);
  let t = await rows('.pt-results');
  check('parts: the ten plans in R, one buy held against nothing', t.length === 10 && t.every((r, i) => r[2] === inR(plan.rows[i].all.r) && r[5] === `${signed(plan.rows[i].all.ret)}%`) && t[1][0] === 'One buy, 15% stop' && t[1][7] === '–' && t[0][7] !== '–', t[0].join(' '));
  t = await rows('.pt-far');
  check('parts: how much was bought and how far it went', t.length === 10 && t[0][1] === plan.rows[0].parts.slice(0, 3).map((v) => `${Math.round(v)}%`).join(' · ') && t[1][1] === '100%' && t[1][4] === '–', t[0].join(' '));
  t = await rows('.pt-rally');
  check('parts: how often +50% came first', t.length === 2 && t[0][2] === plan.rallies[0].leftOut.toLocaleString('en-IN') && t[0][3] === `${Math.round(plan.rallies[0].share[0])}%`, t.map((r) => r.join(' ')).join(' | '));
  t = await rows('.pt-accounts');
  check('parts: as accounts, with NIFTY under them', t.length === 10 + plan.indices.length && t[0][1] === `${signed(plan.accounts[0].whole.aYear[1])}%`, t[0].join(' '));
  const got = (a) => [a.short, a.firstBought, a.laterBought].map((v) => (v === null ? '–' : `${Math.round(v)}%`)).join(' ');
  check('parts: the plan whole or not at all, and what was bought', t.slice(0, 10).every((r, i) => r.slice(9, 12).join(' ') === got(plan.accounts[i])) && t[0][10] === '100%' && t[0][11] === '100%' && t[1][11] === '–', t[0].join(' '));
  await page.locator('.sp button', { hasText: 'Money not set aside' }).click();
  t = await rows('.pt-accounts');
  check('parts: and with no money set aside', t.length === 10 + plan.indices.length && t.slice(0, 10).every((r, i) => r[1] === `${signed(plan.loose[i].whole.aYear[1])}%` && r.slice(9, 12).join(' ') === got(plan.loose[i])), t[0].join(' '));
  await page.locator('.sp button', { hasText: 'Same worst fall' }).click();
  t = await rows('.pt-accounts');
  const equal = plan.equal.find((e) => e.by === 'fall');
  check('parts: and at the same worst fall, three of them', t.length === 3 + plan.indices.length && t.slice(0, 3).every((r, i) => r[1] === `${signed(equal.accounts[i].whole.aYear[1])}%` && r[5] === `${equal.accounts[i].risk.toFixed(2)}%`), t[0].join(' '));
  if (dir) await page.locator('.sp').screenshot({ path: `${dir}/tables.png` });
  const [file] = await Promise.all([page.waitForEvent('download', { timeout: 6000 }), page.locator('.sp .el-btn', { hasText: 'Export' }).click()]);
  const text = await file.createReadStream().then(async (s) => { let out = ''; for await (const c of s) out += c; return out; });
  check('parts: the file', file.suggestedFilename() === `stonky-buying-in-parts-${plan.to}.md` && ['results', 'parts', 'rallies', 'before_after', 'accounts', 'accounts_money_not_set_aside', 'equal_fall', 'equal_invested', 'indices'].every((n) => text.includes(`csv ${n}\n`)) && text.includes('The fourth look at the same years'), file.suggestedFilename());
  check('parts: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();
}

/** Edge Lab's Winners study, from its button to a story and the saved file, on the server's own answer (mock-winners.json). */
async function winnersStudy(browser) {
  const dir = args.includes('--winners-shot') ? args[args.indexOf('--winners-shot') + 1] : null;
  const w = MOCK_WINNERS.result.winners;
  let state = 'none';
  let broken = false;
  const posts = [];
  const stories = [];
  const { context, page, errors } = await open(browser, { type: 'edgelab', tab: 'run' }, async () => null, {}, async (ctx) => {
    await ctx.route('**/api/edgelab/runs**', async (route) => {
      const [url, method] = [new URL(route.request().url()).pathname, route.request().method()];
      const json = (body, status = 200) => route.fulfill({ status, contentType: 'application/json', body: JSON.stringify(body) });
      if (method === 'POST') return posts.push(JSON.parse(route.request().postData())), (state = 'running'), json({ id: MOCK_WINNERS.id }, 202);
      if (url.includes('/stories/')) {
        const n = Number(url.split('/').at(-1));
        stories.push(n);
        return broken ? json({ error: 'no such story' }, 404) : json(MOCK_WINNER_STORIES[n] ?? Object.values(MOCK_WINNER_STORIES)[0]);
      }
      const { result, config, ...meta } = MOCK_WINNERS;
      const now = { ...meta, status: state };
      if (url.endsWith('/runs')) return json({ runs: state === 'none' ? [] : [now] });
      return json(state === 'done' ? MOCK_WINNERS : { ...now, config, result: null, progress: { phase: 'winfind', done: 575, total: 2300, day: null } });
    });
  });
  const go = page.locator('.sp-run[data-mode=winners] .primary');
  await go.waitFor({ timeout: 8000 });
  check('winners: its button', (await go.textContent()) === 'Run the winners study' && (await page.locator('.sp-run[data-mode=winners] button').count()) === 1);
  if (dir) await page.screenshot({ path: `${dir}/run.png` });
  await go.click();
  await page.waitForSelector('.el-progress', { timeout: 6000 });
  check('winners: one post, its progress in words', posts.length === 1 && posts[0].mode === 'winners' && (await page.locator('.el-progress').innerText()).includes('Following every rise over the 30-week average: 575 of 2300 stocks'), JSON.stringify(posts));
  state = 'done';
  await page.waitForSelector('.wn-tiles', { timeout: 8000 });
  const pct = (v) => `${Math.abs(v) < 0.5 ? 0 : v.toFixed(0)}%`.replace('-', '−');
  const tiles = await page.locator('.wn-tile b').allTextContents();
  const [all, s] = [w.cases.length, w.score];
  check('winners: the scoreboard', tiles.join('|') === [all.toLocaleString('en-IN'), ...s.reached.map((n) => pct((n / all) * 100)), `${Math.round(s.weeks)} weeks`, pct(-s.back)].join('|'), tiles.join(' '));
  const body = await page.locator('.wn').innerText();
  check('winners: what it says is whole, and says how often these years were read', /fifth study of the same years/.test(body) && /restate/.test(body) && /compares survivors/.test(body) && /pure chance about three points in ten/.test(body) && !/undefined|NaN|\{\d/.test(body));
  const rows = (sel) => page.locator(`${sel} tbody tr`).evaluateAll((l) => l.map((r) => [...r.children].map((c) => c.textContent.trim())));
  const words = { strong: '●●●Strong', some: '●●○Some', none: '○○○No real gap', few: 'Too few', built: 'Built in' };
  let t = (await rows('.wn-traits')).filter((r) => r.length > 1);
  check('winners: every trait with its counts and its word', t.length === 31 && t.every((r, i) => r[4].startsWith(words[w.traits[i].apart.verdict]) && r[0].endsWith(`${w.traits[i].known[0].toLocaleString('en-IN')} winners, ${w.traits[i].known[1].toLocaleString('en-IN')} failures`)), t[10]?.join(' '));
  const missing = w.traits.findIndex((x) => x.winners === null);
  check('winners: nothing known is a dash, not a nought', missing < 0 || t[missing][1] === '–', t[missing]?.join(' '));
  await page.locator('.wn button', { hasText: 'Figures' }).click();
  t = (await rows('.wn-traits')).filter((r) => r.length > 1);
  check('winners: and how sure each is', t.every((r, i) => r.length === 8 && r[3] === (w.traits[i].apart.pairs === null ? '–' : w.traits[i].apart.pairs.toFixed(0))), t[10]?.join(' '));
  await page.locator('.wn button', { hasText: 'Picture' }).click();
  t = await rows('.wn-stages');
  const stage = (id) => w.stages.find((x) => x.id === id);
  check('winners: the journey, the quarters apart from the years', t[0].slice(1).join() === stage('above20').at.map(pct).join() && t.some((r) => r[0].startsWith('Profit growth (YoY), by the quarter')) && t.some((r) => r[0].startsWith('Profit growth, by the full year')), t[0].join(' '));
  check('winners: what came before a top', (await rows('.wn-signs')).length === 11);
  const bars = await page.locator('.wn-bar b').allTextContents();
  check('winners: by market', bars.join() === w.byMarket.map((p) => { const [n, won] = [p.before.n + p.after.n, p.before.won + p.after.won]; return n ? pct((won / n) * 100) : '–'; }).join(), bars.join(' '));
  check('winners: the checklist, or that there is none', (await page.locator('.wn-checks li').count()) === w.checks.length && (await page.locator('.wn-none').count()) === (w.checks.length ? 0 : 1));
  // The panel scrolls: a window as tall as all of it for a picture.
  const picture = async (name) => {
    if (!dir) return;
    await page.setViewportSize({ width: 1100, height: Math.min(9000, (await page.locator('.wn').evaluate((el) => el.scrollHeight)) + 260) });
    await page.waitForTimeout(400);
    await page.locator('.wn').screenshot({ path: `${dir}/${name}.png` });
    await page.setViewportSize({ width: 1500, height: 1000 });
    await page.waitForTimeout(200);
  };
  await picture('overview');
  // The list: winners by their rise, then another order and other filters.
  const best = w.cases.map((c, n) => ({ c, n })).filter((x) => x.c.outcome === 'winner').sort((a, b) => b.c.rise - a.c.rise);
  t = await rows('.wn-cases');
  check('winners: the list begins with the largest rise', t.length === Math.min(100, best.length) && t[0][0].startsWith(best[0].c.symbol) && t[0][2] === `+${pct(best[0].c.rise)}`, t[0].join(' '));
  await page.locator('.wn-list select').first().selectOption('failure');
  await page.locator('.wn-cases thead button', { hasText: 'Stock' }).click();
  t = await rows('.wn-cases');
  const failures = w.cases.filter((c) => c.outcome === 'failure').map((c) => c.symbol).sort();
  check('winners: filtered and by name', t[0][0].startsWith(failures[0]) && (await page.locator('.wn-list .el-row .el-dim').first().textContent()) === `${failures.length.toLocaleString('en-IN')} of ${all.toLocaleString('en-IN')}`, t[0].join(' '));
  await page.locator('.wn-find').fill('no such stock');
  check('winners: none said so', (await page.locator('.wn-list .el-empty').count()) === 1);
  await page.locator('.wn-find').fill('');
  await page.locator('.wn-list select').first().selectOption('winner');
  await page.locator('.wn-cases thead button', { hasText: 'Rise' }).click();
  // A story: asked for when it is opened.
  const story = MOCK_WINNER_STORIES[best[0].n];
  await page.locator('.wn-cases .pick').first().click();
  await page.waitForSelector('.wn-strips', { timeout: 6000 });
  check('winners: one story asked for, the one clicked', stories.join() === String(best[0].n) && (await page.locator('.wn-story .wn-title').textContent()).endsWith(best[0].c.symbol));
  const marks = await page.locator('.wn-tag').allTextContents();
  check('winners: a candle a week, its marks', (await page.locator('.wn-svg').first().locator('g.up, g.down').count()) === story.days.length && marks.join() === ['START', 'SETUP', 'TOP', 'END'].filter((_, k) => story.marks[k] !== null).join(), marks.join(' '));
  check('winners: a dot over each week with a pocket pivot', (await page.locator('.wn-svg circle').count()) === story.pivots.filter(Boolean).length);
  check('winners: whose rule a pocket pivot is', /by the Screener’s rule/.test(await page.locator('.wn-strips').innerText()));
  const box = await page.locator('.wn-svg').first().boundingBox();
  const at = 30;
  await page.mouse.move(box.x + 46 + ((box.width - 52) / story.days.length) * (at + 0.5), box.y + 150);
  const read = await page.locator('.wn-read').innerText();
  check('winners: a week pointed at is read on every strip', /^Week to /.test(read) && /close/.test(read) && /volume/.test(read) && /stocks above 20-day/.test(read) && (await page.locator('.wn-at').count()) === (await page.locator('.wn-svg').count()), read);
  await picture('story');
  await page.locator('.wn-story button', { hasText: 'Table' }).click();
  t = await rows('.wn-weeks');
  check('winners: the same as a table, blank where nothing is known', t.length === story.days.length && t[0].length === 16 && t.every((r, i) => (story.average[i] === null) === (r[6] === '')) && !/undefined|NaN/.test(t.flat().join()), t[0].join(' '));
  await picture('story-table');
  if (best[0].c.market) {
    await page.locator('.wn-story button', { hasText: 'Open the chart' }).click();
    const linked = await page.evaluate(() => JSON.parse(localStorage.getItem('tradoor:workspace')).links.green.market);
    await page.waitForTimeout(600);
    const later = await page.evaluate(() => JSON.parse(localStorage.getItem('tradoor:workspace')).links.green.market);
    check('winners: its button turns the linked chart to it', [linked, later].includes(`index:${best[0].c.market}`), later);
  }
  await page.keyboard.press('Escape');
  check('winners: back to the list, on the row left', (await page.locator('.wn-story').count()) === 0 && (await page.evaluate(() => document.activeElement?.closest('[data-case]')?.getAttribute('data-case'))) === String(best[0].n));
  broken = true;
  await page.locator('.wn-cases .pick').nth(1).click();
  await page.waitForSelector('.wn-story .el-trouble', { timeout: 6000 });
  check('winners: a story that cannot be had is said, with another try', (await page.locator('.wn-story .el-trouble button').count()) === 1);
  await page.locator('.wn-story button', { hasText: 'Back to the study' }).click();
  const [file] = await Promise.all([page.waitForEvent('download', { timeout: 6000 }), page.locator('.wn .el-btn', { hasText: 'Export' }).click()]);
  const text = await file.createReadStream().then(async (s) => { let out = ''; for await (const c of s) out += c; return out; });
  check('winners: the file, every setup in it', file.suggestedFilename() === `stonky-winners-study-${w.to}.md` && ['reached', 'traits', 'stages', 'before_the_top', 'by_market', 'by_year', 'by_setup', 'cases'].every((n) => text.includes(`csv ${n}\n`)) && text.split('csv cases\n')[1].split('```')[0].trim().split('\n').length === all + 1 && !/undefined|NaN/.test(text), file.suggestedFilename());
  check('winners: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();
}

/** The Winner Study's own requests answered, its changes kept: `run` false, no study has been run; `slow`: the market's figures not in for the first asks. */
function winnerStudyRoutes({ run = true, slow = 0 } = {}) {
  // `hold`: how long an answer takes, by what its address has in it; `fail`: those that fail; `day`: a replay's.
  const seen = { puts: [], posts: [], gets: [], hold: {}, fail: {}, day: 0, trouble: null };
  const kept = {};
  let [step, waits] = [0, slow];
  const route = (ctx) =>
    ctx.route('**/api/winner-study/**', async (r) => {
      const req = r.request();
      const url = new URL(req.url());
      const path = url.pathname.replace('/api/winner-study', '');
      const send = (body, status = 200) => r.fulfill({ status, contentType: 'application/json', body: JSON.stringify(body) });
      if (req.method() === 'GET') seen.gets.push(path + url.search);
      for (const [k, ms] of Object.entries(seen.hold)) if ((path + url.search).includes(k)) await sleep(ms);
      if (url.searchParams.has('until') && seen.day) await sleep(seen.day);
      for (const [k, on] of Object.entries(seen.fail)) if (on && (path + url.search).includes(k)) return send({ error: 'could not be read' }, 500);
      const note = (kept[url.searchParams.get('market') ?? req.postDataJSON?.()?.market] ??= { tags: [], note: '', trends: {} });
      if (path === '/notes' && req.method() === 'PUT') {
        const b = req.postDataJSON();
        seen.puts.push(b);
        if (b.trend) note.trends[b.trend] = { tags: b.tags, note: b.note };
        else [note.tags, note.note] = [b.tags, b.note];
      }
      if (path === '/notes') return send({ note, tags: ['leader', 'late buy'] });
      if (path === '/cases' && !run) return send({ run: null, cases: [] });
      if (path === '/stock' && waits > 0) return ((waits -= 1), send({ building: true }, 202));
      if (path.startsWith('/train')) {
        if (!run) return send({ none: true });
        if (seen.trouble && path !== '/train/new') return send({ error: seen.trouble }, 404);
        if (req.method() === 'POST') seen.posts.push([path, req.postDataJSON()]);
        if (path === '/train/new') [seen.trouble, step] = [null, 0];
        if (path === '/train/more') step = 1;
        if (path === '/train/answer') return ((step = 2), send(MOCK_WSTUDY.answer));
        return send(MOCK_WSTUDY.train[step].card);
      }
      return send(wsAnswer(url.pathname, url.searchParams));
    });
  return { seen, route };
}
const wsPanel = (page) => page.evaluate(() => Object.values(JSON.parse(localStorage.getItem('tradoor:workspace')).panels)[0].ws ?? null);
/** Two pictures of the chart are the same: `true`. */
const chartPixels = (page) => page.locator('.ws-chart .canvasbox').screenshot();

/** What the page tells the engine, kept in `engineHeard`: a drawing's ids, a page drawing's parts, the reader's own trades, a picture asked for. */
const hearEngine = (ctx) =>
  ctx.addInitScript(() => {
    window.engineHeard = [];
    const post = Worker.prototype.postMessage;
    Worker.prototype.postMessage = function (m, ...rest) {
      const [t, id] = [m?.t, m?.id];
      if (t === 'pageDrawing') window.engineHeard.push({ t, id, n: m.list.length });
      if (t === 'drawings') window.engineHeard.push({ t, id, ids: m.list.map((d) => d.id) });
      if (t === 'trades') window.engineHeard.push({ t, id, n: m.fills.length });
      if (t === 'call' && m.name === 'capture') window.engineHeard.push({ t: 'capture', id: m.args.id });
      return post.call(this, m, ...rest);
    };
  });

/** The Winner Study's pocket pivots, Bull Snorts and loud volume are the Pocket Pivot Volume indicator's: the same bars and no other, by the day and by the week. */
async function winnerPivots(browser) {
  const start = MOCK_WSTUDY.stocks[WS_STOCK].history.trends.filter((t) => t.rise >= 20)[1].start;
  // Of the rest of the layer nothing; each thing looked for in a colour nothing else has.
  const off = Object.fromEntries(['trStart', 'trEnd', 'trFalse', 'trAvg', 'trSetup', 'trTop', 'trRests', 'trRibbon', 'trOver', 'trUnder', 'trBreadth', 'trMovers', 'trGrowth'].map((k) => [k, '0']));
  const ink = { trPivotC: '#ff00ff', inkSignal: '#00ffff', inkSpark: '#ffff00', inkBull2: '#00ff00', inkBear2: '#ff0000' };
  const look = async (timeframe, studies, theme, name) => {
    const ws = { mode: 'trend', market: `index:${WS_STOCK}`, pick: start, list: false, facts: false, table: false, chart: { timeframe, studies, chartTheme: { ...off, ...ink, ...theme } } };
    const { context, page, errors } = await open(browser, { type: 'winnerstudy', link: null, market: `index:${WS_STOCK}`, ws }, async () => null, {}, winnerStudyRoutes({}).route);
    await page.waitForSelector('.ws-chart .legend', { timeout: 15_000 });
    await page.waitForTimeout(3500);
    await page.mouse.move(5, 5);
    await page.waitForTimeout(300);
    const box = await page.locator('.ws-chart .canvasbox').boundingBox();
    const png = (await page.screenshot({ clip: box })).toString('base64');
    const seen = await page.evaluate(async (src) => {
      const img = new Image();
      img.src = `data:image/png;base64,${src}`;
      await img.decode();
      const c = Object.assign(document.createElement('canvas'), { width: img.width, height: img.height }).getContext('2d');
      c.drawImage(img, 0, 0);
      const { data, width, height } = c.getImageData(0, 0, img.width, img.height);
      // The runs of columns with that colour in them, left of the price scale and of the indicator's table.
      // `tall`: so many pixels one over the other, as a bar has and a figure's letters have not.
      const runs = (is, tall = 1) => {
        const out = [];
        let from = -1;
        for (let x = 0; x < width - 220; x += 1) {
          let [any, k] = [false, 0];
          for (let y = 0; y < height && !any; y += 1) any = (k = is(...data.subarray((y * width + x) * 4, (y * width + x) * 4 + 3)) ? k + 1 : 0) >= tall;
          if (any && from < 0) from = x;
          if (!any && from >= 0) out.push([from, x - 1]), (from = -1);
        }
        if (from >= 0) out.push([from, width]);
        return out;
      };
      const [hi, lo] = [(v) => v > 165, (v) => v < 70];
      return { dots: runs((r, g, b) => hi(r) && lo(g) && hi(b)), pivots: runs((r, g, b) => lo(r) && hi(g) && hi(b)), snorts: runs((r, g, b) => r > 200 && g > 200 && b < 60), up: runs((r, g, b) => lo(r) && hi(g) && lo(b), 12), down: runs((r, g, b) => hi(r) && lo(g) && lo(b), 12) };
    }, png);
    if (args.includes('--wstudy-shot')) await page.screenshot({ path: `${args[args.indexOf('--wstudy-shot') + 1]}/${name}-${timeframe}.png` });
    check(`winner pivots: no page errors, ${name}, ${timeframe}`, errors.length === 0, errors.join(' | '));
    await context.close();
    return seen;
  };
  // The invented stock has no Bull Snort: two days are given one, the last of their weeks, the second loud enough for its week; a third is loud alone.
  const bars = MOCK_WSTUDY.stocks[WS_STOCK].bars;
  const was = structuredClone(bars);
  const from = bars.findIndex((b) => b[0] >= Date.parse(`${start}T00:00:00Z`));
  for (const [k, times] of [[5, 6], [12, 6], [25, 40]]) {
    let i = from + k * 5;
    while (new Date(bars[i][0]).getUTCDay() !== 5) i += 1;
    const top = Math.round(Math.max(...bars.slice(i - 5, i + 1).map((b) => b[2])) * 101) / 100;
    [bars[i][2], bars[i][4], bars[i][5]] = [top, top, bars[i][5] * times];
  }
  const within = (a, b) => a.every(([x, y]) => b.some(([p, q]) => p <= y + 1 && q >= x - 1));
  const same = (a, b) => within(a, b) && within(b, a);
  for (const timeframe of ['1d', '1w']) {
    const [theirs, ours] = await Promise.all([
      look(timeframe, 'fx-tradoor.ppv', { trSnort: '0', trLoud: '0' }, 'indicator'),
      look(timeframe, '', { trPivotC: '#00ffff' }, 'layer'),
    ]);
    const both = (k) => `${ours[k].length} of ${theirs[k].length} · ${JSON.stringify(ours[k])} · ${JSON.stringify(theirs[k])}`;
    check(`winner pivots: a dot over each of the indicator’s, ${timeframe}`, theirs.pivots.length > 2 && same(theirs.dots, theirs.pivots) && same(ours.pivots, theirs.pivots), both('pivots'));
    check(`winner pivots: its Bull Snorts, ${timeframe}`, same(ours.snorts, theirs.snorts) && theirs.snorts.length === (timeframe === '1w' ? 1 : 2), both('snorts'));
    check(`winner pivots: its loud volume, up and down, ${timeframe}`, theirs.up.length + theirs.down.length > 2 && same(ours.up, theirs.up) && same(ours.down, theirs.down), `${both('up')} | ${both('down')}`);
  }
  bars.splice(0, bars.length, ...was);
}

/** The strips' styles in colours nothing else has: each draws something, on a light theme; and a picture's head has the chart's ground, not its ribbon's. */
async function winnerStyles(browser) {
  const light = { background: '#ffffff', text: '#131722', bull: '#2962ff', bear: '#f23645' };
  const chart = (more) => ({ mode: 'whole', market: `index:${WS_STOCK}`, pick: null, list: false, facts: false, table: false, chart: { timeframe: '1d', studies: '', chartTheme: { ...light, trGrowth: '0', trMovers: '1', trLoud: '0', trGoodC: '#00c8ff', trPoorC: '#ff00c8', ...more } } });
  const looks = [['score', { trMoversV: 'columns' }], ['heat', { trBreadthV: 'heat', trMoversV: 'heat' }], ['phase', { trBreadthV: 'phase', trMoversV: 'line' }], ['smooth-delta', { trBreadthV: 'heat', trMoversV: 'heatDelta' }], ['all-smooth', { trBreadthV: 'heat', trMoversV: 'heatAll' }]];
  await Promise.all(looks.map(async ([name, more]) => {
    const { context, page, errors } = await open(browser, { type: 'winnerstudy', link: null, market: `index:${WS_STOCK}`, ws: chart(more) }, async () => null, {}, winnerStudyRoutes({}).route);
    await page.waitForSelector('.ws-chart .pane-legend', { timeout: 15_000 });
    await page.waitForTimeout(3500);
    await page.mouse.move(5, 5);
    const box = await page.locator('.ws-chart .canvasbox').boundingBox();
    const tops = await page.locator('.ws-chart .pane-legend').evaluateAll((l) => l.map((e) => e.getBoundingClientRect().top));
    const count = async (y, h) => page.evaluate(async (src) => {
      const img = new Image();
      img.src = `data:image/png;base64,${src}`;
      await img.decode();
      const c = Object.assign(document.createElement('canvas'), { width: img.width, height: img.height }).getContext('2d');
      c.drawImage(img, 0, 0);
      const { data } = c.getImageData(0, 0, img.width, img.height);
      let [good, poor] = [0, 0];
      for (let i = 0; i < data.length; i += 4) {
        if (data[i] < 160 && data[i + 1] > 180 && data[i + 2] > 240) good += 1;
        if (data[i] > 240 && data[i + 1] < 160 && data[i + 2] > 180) poor += 1;
      }
      return [good, poor];
    }, (await page.screenshot({ clip: { x: box.x, y, width: box.width - 80, height: h } })).toString('base64'));
    const [breadth, movers] = [await count(tops[0], 145), await count(tops[1], 130)];
    check(`winner styles: ${name}, both colours in both strips`, tops.length === 2 && [...breadth, ...movers].every((v) => v > 100), JSON.stringify({ breadth, movers }));
    if (args.includes('--wstudy-shot')) await page.screenshot({ path: `${args[args.indexOf('--wstudy-shot') + 1]}/look-${name}.png` });
    if (name === 'score') {
      await page.locator('.ws-head .ws-chip', { hasText: 'Export' }).or(page.getByRole('button', { name: 'Export', exact: true })).first().click();
      await page.waitForSelector('.ws-export');
      const [file] = await Promise.all([page.waitForEvent('download', { timeout: 15_000 }), page.locator('.ws-export button', { hasText: /Save|Download/ }).first().click()]);
      const png = readFileSync(await file.path()).toString('base64');
      const head = await page.evaluate(async (src) => {
        const img = new Image();
        img.src = `data:image/png;base64,${src}`;
        await img.decode();
        const c = Object.assign(document.createElement('canvas'), { width: img.width, height: 200 }).getContext('2d');
        c.drawImage(img, 0, 0);
        return [...c.getImageData(Math.round(img.width / 2), 12, 1, 1).data.subarray(0, 3)];
      }, png);
      check('winner styles: a picture’s head is on the chart’s ground, not the ribbon’s', head.every((v) => v > 250), head.join());
    }
    check(`winner styles: ${name}, no page errors`, errors.length === 0, errors.join(' | '));
    await context.close();
  }));
}

/** Indicators on the study's chart are the ordinary chart's: the same figures, a pane each beside its own strips, after their settings change too; and a fill turned off is gone. */
async function winnerIndicators(browser) {
  const ALL = ['fx-tradoor.emaribbon,ema:50,bb:20,rsi:14,macd', 'fx-tradoor.rsiribbon,fx-tradoor.trendstrength,atr:14,fx-tradoor.ppv', 'stochrsi,supertrend,ema:21'];
  const both = async (studies, timeframe, act) => Promise.all([false, true].map(async (study) => {
    const chart = { timeframe, studies, hidden: 'ribbon,ema200,liquidations,@info', removed: 'ribbon,ema200,liquidations,@info' };
    const at = `index:${WS_STOCK}`;
    const { context, page, errors } = await open(browser, study ? { type: 'winnerstudy', link: null, market: at, ws: { mode: 'whole', market: at, list: false, facts: false, table: false, chart } } : { type: 'chart', link: null, market: at, buySell: false, ...chart }, async () => null, {}, winnerStudyRoutes({}).route);
    await page.waitForSelector(study ? '.ws-chart .pane-legend' : '.chartcol .legend .layer', { timeout: 15_000 });
    // Every indicator there, its figures in: the bars and the scripts' module come when they come.
    await page.waitForFunction((n) => { const rows = [...document.querySelectorAll('.chartcol .legend .layer')].map((e) => e.innerText).filter((t) => !/^\s*(Volume|Trends|Market breadth|Sales and profit)/.test(t)); return rows.length >= n && rows.every((t) => /\d\.\d/.test(t)); }, studies.split(',').length, { timeout: 25_000 }).catch(() => undefined);
    await page.waitForTimeout(800);
    await page.mouse.move(4, 4);
    const read = async () => {
      const rows = await page.locator('.chartcol .legend .layer').allInnerTexts();
      return rows.map((r) => r.replace(/\s+/g, ' ').trim()).filter((r) => !/^(Volume|Trends|Market breadth|Sales and profit)/.test(r)).sort();
    };
    const tops = async () => page.locator('.chartcol .pane-legend').evaluateAll((l) => l.map((e) => Math.round(e.getBoundingClientRect().top)));
    const out = act ? await act(page, read, tops) : { rows: await read() };
    if (args.includes('--wstudy-shot')) await page.screenshot({ path: `${args[args.indexOf('--wstudy-shot') + 1]}/ind-${study ? 'study' : 'main'}-${studies.length}-${timeframe}.png` });
    out.errors = errors;
    await context.close();
    return out;
  }));
  const runs = [];
  for (const s of ALL) for (const tf of ['1d', '1w']) runs.push([s, tf, await both(s, tf)]);
  for (const [s, tf, [main, study]] of runs) check(`study indicators: as on the chart, ${tf}, ${s.split(',')[0]} and more`, main.rows.length >= 3 && JSON.stringify(main.rows) === JSON.stringify(study.rows) && !main.errors.length && !study.errors.length, `${JSON.stringify(study.rows)} · ${JSON.stringify(main.rows)}`);
  // The EMA Ribbon worked out on weeks; RSI's length changed, twice; then the ribbon's fill off.
  const act = async (page, read, tops) => {
    const box = page.locator('.ind-settings');
    const settings = async (name) => {
      await page.locator('.chartcol .legend .layer', { hasText: name }).first().locator('button[aria-label="Settings"]').click({ timeout: 6000, force: true });
      await box.locator('.drow').first().waitFor({ timeout: 6000 });
    };
    const ok = async () => (await box.locator('button', { hasText: /^Ok$/ }).click(), await page.waitForTimeout(700));
    await settings('EMA Ribbon');
    await box.locator('input[type=checkbox]').first().check();
    await box.locator('select').first().selectOption('2000001');
    await page.waitForTimeout(1500);
    const weekly = (await read()).find((r) => /^EMA Ribbon/.test(r));
    await ok();
    for (const len of ['21', '9']) {
      await settings('RSI Ribbon');
      await box.locator('input:not([type=checkbox])').first().fill(len);
      await page.keyboard.press('Tab');
      await page.waitForTimeout(900);
      await ok();
    }
    const at = await tops();
    return { weekly, panes: at.length, apart: new Set(at).size, rows: await read() };
  };
  const [main, study] = await both('fx-tradoor.emaribbon,fx-tradoor.rsiribbon', '1d', act);
  check('study indicators: the ribbon on weeks, as on the chart', /· W/.test(study.weekly) && study.weekly === main.weekly, `${study.weekly} · ${main.weekly}`);
  check('study indicators: after new settings each has a pane of its own still', study.panes === main.panes + 2 && study.apart === study.panes && JSON.stringify(study.rows) === JSON.stringify(main.rows), JSON.stringify([study, main]));
}

/** The Winner Study in a link group: a stock clicked in the Screener is studied, one picked in the study goes to the group's chart, and unlinked neither. */
async function winnerLinked(browser) {
  const doc = workspace({ type: 'chart' });
  const at = `index:${WS_STOCK}`;
  doc.links.green = { market: at, timeframe: '1d' };
  doc.root = { kind: 'split', id: 's', dir: 'row', sizes: [0.25, 0.25, 0.5], children: ['p-flow', 'p-scr', 'p-ws'].map((p) => ({ kind: 'tabs', id: `t-${p}`, panels: [p], active: p })) };
  doc.panels['p-flow'] = { ...doc.panels['p-flow'], link: 'green', market: at, timeframe: '1d' };
  doc.panels['p-scr'] = { id: 'p-scr', type: 'screener', exchange: 'nse', screen: 'minervini', link: 'green', market: at, timeframe: '1d' };
  // Kept on another stock, as it was before it was linked.
  doc.panels['p-ws'] = { id: 'p-ws', type: 'winnerstudy', link: 'green', market: at, timeframe: '1d', ws: { mode: 'whole', market: `index:${WS_OTHER}`, pick: null, list: true, facts: false, table: true, chart: {} } };
  const { context, page, errors } = await open(browser, { type: 'chart' }, async () => null, { 'tradoor:workspace': JSON.stringify(doc) }, winnerStudyRoutes({}).route);
  await page.waitForSelector('.ws .ws-name', { timeout: 15_000 });
  await page.waitForSelector('.sc-row', { timeout: 15_000 });
  await page.waitForTimeout(1200);
  const study = async () => (await page.locator('.ws-name b').innerText()).trim();
  const main = async () => (await page.locator('.chartcol .toolbar .symbol').first().innerText()).trim();
  const name = (m) => m.replace(/^index:|_(NS|BO)$/g, '');
  check('winner linked: opens on its group’s stock', (await study()) === name(at), await study());
  const row = page.locator('.sc-row').nth(1);
  const ticker = (await row.locator('.sym, b').first().innerText()).trim();
  await row.click();
  await page.waitForTimeout(900);
  check('winner linked: a stock clicked in the Screener is studied, and on the chart', (await study()) === ticker && (await main()).includes(ticker), `${ticker}: ${await study()} · ${await main()}`);
  await page.locator('.ws-steps button').nth(1).click();
  await page.waitForTimeout(900);
  const next = await study();
  check('winner linked: one picked in the study goes to the chart', next !== ticker && (await main()).includes(next), `${next} · ${await main()}`);
  await row.click();
  await page.waitForTimeout(900);
  check('winner linked: the same row clicked again brings it back', (await study()) === ticker, await study());
  // Out of the group: through its colours to none.
  for (let k = 0; k < 8 && (await page.locator('.tabs', { has: page.locator('.ws') }).locator('.linkbtn.linked').count()); k += 1) await page.locator('.tabs', { has: page.locator('.ws') }).locator('.linkbtn').click();
  await page.waitForTimeout(500);
  const alone = await study();
  await page.locator('.sc-row').nth(3).click();
  await page.waitForTimeout(900);
  check('winner linked: unlinked, it stays where it is', (await study()) === alone && !(await main()).includes(alone), `${alone} · ${await study()} · ${await main()}`);
  check('winner linked: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();
}

/** The Winner Study: the list, a stock searched by hand, the table's zoom, what is switched off, notes, and what goes out (--wstudy-shot DIR). */
async function winnerStudy(browser) {
  const dir = args.includes('--wstudy-shot') ? args[args.indexOf('--wstudy-shot') + 1] : null;
  const picture = async (page, name) => dir && page.screenshot({ path: `${dir}/${name}.png` });
  const { seen, route } = winnerStudyRoutes({ slow: 1 });
  const { context, page, errors } = await open(browser, { type: 'winnerstudy', link: null, market: `index:${WS_STOCK}` }, async () => null, {}, route);
  await page.waitForSelector('.ws-trends tbody tr', { timeout: 15_000 });
  await page.waitForTimeout(1500);
  const h = MOCK_WSTUDY.stocks[WS_STOCK].history;
  const real = h.trends.filter((t) => t.rise >= 20).length;
  const falses = h.trends.filter((t) => t.rise < 20 && t.ended !== 'open').length;
  const facts = async () => Object.fromEntries((await page.locator('.ws-side .ws-card').first().locator('.ws-facts > div').allInnerTexts()).map((t) => t.split('\n').map((x) => x.trim()).filter(Boolean)));
  const f = await facts();
  check('winner study: asked again while the server works out the day, then every trend there is', (await page.locator('.ws-trends tbody tr').count()) === h.trends.length && seen.gets.filter((g) => g.startsWith('/stock')).length === 2);
  check('winner study: how the stock behaves', Number(f[`Trends since ${h.from.slice(0, 4)}`]?.match(/^\d+/)?.[0]) === real && f['False starts'] === String(falses), JSON.stringify(f));
  const listed = new Set(MOCK_WSTUDY.cases.cases.filter((c) => c.outcome === 'winner' || c.outcome === 'failure').map((c) => c.market));
  check('winner study: the list has each stock of the study once', (await page.locator('.ws-list li').count()) === Math.min(100, listed.size), `${listed.size}`);
  check('winner study: the chart is the app’s own, its trends in its legend', (await page.locator('.ws-chart .toolbar .tb').count()) > 10 && /Trends/.test(await page.locator('.ws-chart .legend').first().innerText()) && (await page.locator('.ws-chart .pane-legend').count()) === 2);
  // No way to an order from it, on paper either: not by its menu, nor by the keys.
  const area = await page.locator('.ws-chart .canvasbox').boundingBox();
  await page.mouse.click(area.x + area.width / 2, area.y + 120, { button: 'right' });
  await page.waitForTimeout(400);
  const menu = await page.locator('.menu').allInnerTexts();
  await page.keyboard.press('Escape');
  await page.keyboard.press('Shift+B');
  await page.waitForTimeout(400);
  check('winner study: no order can be placed from its chart', menu.length > 0 && !/\b(buy|sell)\b/i.test(menu.join(' ')) && (await page.locator('.ct-dock, .ct-q-buy').count()) === 0, menu.join(' ').slice(0, 200));
  await page.keyboard.press('Escape');
  const table = await page.locator('.ws-table .el-scroll').evaluate((e) => [e.scrollWidth, e.clientWidth]);
  check('winner study: every column of the table in sight', table[0] <= table[1] + 1, table.join(' of '));
  check('winner study: no filter’s words are cut', await page.locator('.ws-list select').evaluateAll((l) => l.every((e) => { const c = document.createElement('canvas').getContext('2d'); c.font = getComputedStyle(e).font; return c.measureText(e.selectedOptions[0].text).width <= e.clientWidth - 24; })));
  await picture(page, 'whole-history');
  // The bar between the chart and the table: dragged, by the keys, kept over a reload, put back by a double-click; on a narrow page too.
  const tall = async () => [(await page.locator('.ws-chart').boundingBox()).height, (await page.locator('.ws-table').boundingBox()).height].map(Math.round);
  const drag = async (by) => {
    await page.locator('.ws-split').scrollIntoViewIfNeeded();
    const b = await page.locator('.ws-split').boundingBox();
    await page.mouse.move(b.x + b.width / 2, b.y + 4);
    await page.mouse.down();
    await page.mouse.move(b.x + b.width / 2, b.y + 4 + by, { steps: 5 });
    await page.mouse.up();
    await page.waitForTimeout(150);
  };
  const near = (a, b) => Math.abs(a - b) <= 2;
  const main = page.locator('.ws-main');
  const room = () => main.evaluate((e) => e.clientHeight);
  const t0 = await tall();
  await drag(60);
  const t1 = await tall();
  check('winner study: dragged down, a taller chart, the table whole', near(t1[0], t0[0] + 60) && near(t1[1], t0[1]), `${t0} → ${t1}`);
  await drag(-900);
  const t2 = await tall();
  await main.evaluate((e) => (e.scrollTop = 0));
  await drag(900);
  const t3 = await tall();
  check('winner study: neither is dragged away', near(t2[0], 200) && near(t3[0], (await room()) - 90), `${t2} · ${t3} of ${await room()}`);
  await picture(page, 'taller-chart');
  // As tall as it goes, a wheel over what is left under it still brings the whole table.
  await main.evaluate((e) => (e.scrollTop = 0));
  const pg = await main.boundingBox();
  await page.mouse.move(pg.x + pg.width / 2, pg.y + pg.height - 12);
  for (let k = 0; k < 12; k += 1) await page.mouse.wheel(0, 200);
  await page.waitForTimeout(300);
  const last = await page.locator('.ws-trends tbody tr').last().boundingBox();
  check('winner study: and scrolled down to its last row', last.y > pg.y && last.y + last.height <= pg.y + pg.height + 1, `${last.y + last.height} of ${pg.y + pg.height}`);
  await picture(page, 'scrolled');
  await page.locator('.ws-split').press('ArrowUp');
  const t4 = await tall();
  check('winner study: the arrows move it', near(t4[0], t3[0] - 24), `${t4}`);
  await page.reload();
  await page.waitForSelector('.ws-trends tbody tr', { timeout: 15_000 });
  await page.waitForTimeout(1000);
  const t5 = await tall();
  check('winner study: kept over a reload', near(t5[0], t4[0]), `${t5}`);
  await page.locator('.ws-split').dblclick();
  check('winner study: a double-click puts it back', near((await tall())[0], t0[0]), `${await tall()}`);
  const was = page.viewportSize();
  await page.setViewportSize({ width: 800, height: was.height });
  await page.waitForTimeout(400);
  const n0 = await tall();
  await drag(60);
  const n1 = await tall();
  check('winner study: on a narrow page the chart grows', near(n1[0], n0[0] + 60) && near(n1[1], n0[1]), `${n0} → ${n1}`);
  await page.locator('.ws-split').dblclick();
  await page.setViewportSize(was);
  await page.waitForTimeout(400);
  // One trend: its row clicked zooms the chart to it, and its setup is beside it.
  const before = await chartPixels(page);
  const best = [...h.trends].filter((t) => t.setup && t.rise >= 20).sort((a, b) => b.rise - a.rise)[0];
  await page.locator(`.ws-trends tr[data-start="${best.start}"]`).click();
  await page.waitForTimeout(700);
  check('winner study: a row clicked zooms the chart to its trend', !(await chartPixels(page)).equals(before) && (await page.locator('.ws-head [role=radio][aria-checked=true]').first().innerText()) === 'One trend');
  check('winner study: with the figures of its setup’s day', (await page.locator('.ws-side .ws-card').nth(1).innerText()).includes('On the day of the setup'));
  await picture(page, 'one-trend');
  // Switches: off, the strip leaves the chart, and stays off after a reload.
  check('winner study: one Show button in place of a row of them', (await page.locator('.ws-head .ws-chip').allInnerTexts()).map((t) => t.replace('▾', '').trim()).join() === 'Show,List,Facts,Table');
  await page.locator('.ws-pop > button').click();
  await picture(page, 'show-menu');
  check('winner study: its menu has a tick a part', (await page.locator('.ws-show [role=menuitemcheckbox][aria-checked=true]').count()) === 7 && (await page.locator('.ws-show [role=menuitemcheckbox]').count()) === 8);
  // The breadth's and the movers' styles: one picked is drawn, its strip on with it.
  const strip = () => page.locator('.ws-chart .pane-legend').allInnerTexts();
  const names = { 'Heat rows, daily': 'Stocks up and down 4%, heat', 'Heat rows, smooth delta': 'heat, smooth delta', 'Heat rows, all smooth': 'heat, 10-day averages', 'Heat rows': 'Stocks above their average, heat', 'Market phase': 'Market phase', 'Three lines': 'Stocks above their average, %', 'One score': 'Market breadth score', 'Delta, columns': 'Up 4% less down 4%, by the day', 'Delta, line': 'Up 4% less down 4%, 10-day average', Columns: 'Sales and profit growth vs a year ago' };
  const lost = [];
  for (const [row, styles] of [['Market breadth', ['Heat rows', 'Market phase', 'Three lines', 'One score']], ['4% movers', ['Heat rows, daily', 'Heat rows, smooth delta', 'Heat rows, all smooth', 'Delta, columns', 'Delta, line']], ['Sales and profit growth', ['Columns', 'Heat rows']]]) {
    await page.locator('.ws-show [aria-expanded=false]', { hasText: row }).click();
    for (const style of styles) {
      await page.locator('.ws-show [role=menuitemradio]', { hasText: style }).click();
      await page.waitForTimeout(500);
      if (!(await strip()).some((t) => t.includes(style === 'Heat rows' && row !== 'Market breadth' ? 'Sales and profit growth vs a year ago' : names[style]))) lost.push(`${style}: ${(await strip()).join(' / ')}`);
      if (dir) {
        await page.locator('.ws-chart').screenshot({ path: `${dir}/style-${`${row} ${style}`.replace(/[ ,%]+/g, '-')}.png` });
      }
    }
  }
  // Off again, as it came.
  await page.locator('.ws-show [role=menuitemcheckbox]', { hasText: '4% movers' }).click();
  check('winner study: each style of the breadth and the movers is drawn by its name', lost.length === 0, lost.join(' | '));
  await page.locator('.ws-show [role=menuitemcheckbox]', { hasText: 'growth' }).click();
  await page.waitForTimeout(500);
  check('winner study: a strip switched off leaves the chart', (await page.locator('.ws-chart .pane-legend').count()) === 1);
  await page.locator('.ws-show button', { hasText: 'All settings' }).click();
  await page.waitForSelector('.cs-dialog', { timeout: 6000 });
  check('winner study: its settings are the chart’s own', (await page.locator('.cs-dialog .set-nav button.on').innerText()).trim() === 'Trends' && (await page.locator('.cs-dialog [data-row="Start line"] .swatchbtn').count()) === 1 && (await page.locator('.ws-show:not([data-leaving])').count()) === 0);
  const row = await page.locator('.cs-dialog [data-row="Start line"]').evaluate((e) => [...e.querySelectorAll('.label, input, .swatchbtn, select')].map((x) => { const b = x.getBoundingClientRect(); return Math.round(b.top + b.height / 2); }));
  check('winner study: a part’s name, switch, colour, width and line on one row', row.length === 5 && Math.max(...row) - Math.min(...row) <= 3, row.join(' '));
  await picture(page, 'settings');
  const limit = page.locator('.cs-dialog [data-row="A trend is a rise of"] input');
  await limit.fill('5');
  await page.locator('.cs-dialog [data-row="Start line"] select').last().selectOption('1');
  await page.keyboard.press('Escape');
  await page.waitForTimeout(700);
  const now = await facts();
  check('winner study: a lower limit makes trends of false starts', Number(now[`Trends since ${h.from.slice(0, 4)}`]?.match(/^\d+/)?.[0]) === h.trends.filter((t) => t.rise >= 5).length, JSON.stringify(now));
  // Tags and notes: of the stock and of the trend, sent once each.
  await page.locator('.ws-mine .ws-chip', { hasText: 'leader' }).click();
  await page.locator('.ws-mine .seg-mini button').nth(1).click();
  await page.locator('.ws-mine textarea').fill('Bought late, sold early.');
  await page.waitForTimeout(1100);
  check('winner study: tags on the stock, notes on the trend', JSON.stringify(seen.puts) === JSON.stringify([{ market: `index:${WS_STOCK}`, trend: null, tags: ['leader'], note: '' }, { market: `index:${WS_STOCK}`, trend: best.start, tags: [], note: 'Bought late, sold early.' }]), JSON.stringify(seen.puts));
  await page.waitForTimeout(600);
  const kept = await wsPanel(page);
  check('winner study: all of it is kept with the panel', kept?.pick === best.start && kept.chart.chartTheme.trGrowth === '0' && kept.chart.chartTheme.trLimit === '5' && kept.chart.chartTheme.trStartS === '1', JSON.stringify(kept?.chart?.chartTheme));
  await page.reload({ waitUntil: 'load' });
  await page.waitForSelector('.ws-trends tbody tr', { timeout: 15_000 });
  await page.waitForTimeout(1200);
  check('winner study: and there after a reload', (await page.locator('.ws-chart .pane-legend').count()) === 1 && (await page.locator(`.ws-trends tr.on[data-start="${best.start}"]`).count()) === 1);
  // Notes slow to come, or not to be read: nothing of one stock goes to another, and what is there is not written over.
  const notes = page.locator('.ws-mine');
  const puts = seen.puts.length;
  seen.hold['/notes'] = 1500;
  await page.locator('.ws-list li button', { hasText: WS_OTHER.replace('_NS', '') }).first().click();
  await page.waitForTimeout(400);
  check('winner study: while another stock’s notes come, none can be written and none are shown', (await notes.locator('fieldset:disabled').count()) === 1 && (await notes.locator('.ws-chip.on').count()) === 0 && (await notes.locator('textarea').inputValue()) === '');
  await notes.locator('.ws-chip').first().click({ force: true, timeout: 500 }).catch(() => undefined);
  await page.waitForTimeout(2200);
  check('winner study: a click meanwhile saves nothing', seen.puts.length === puts, JSON.stringify(seen.puts.slice(puts)));
  seen.hold = {};
  await notes.locator('.ws-chip', { hasText: 'late buy' }).click();
  await page.waitForTimeout(300);
  check('winner study: then its own are written, and no other’s', JSON.stringify(seen.puts.slice(puts)) === JSON.stringify([{ market: `index:${WS_OTHER}`, trend: null, tags: ['late buy'], note: '' }]), JSON.stringify(seen.puts.slice(puts)));
  seen.fail['/notes'] = true;
  await page.locator('.ws-list li button').nth(3).click();
  await page.waitForTimeout(900);
  check('winner study: notes that cannot be read cannot be written over, with another try', (await notes.locator('fieldset:disabled').count()) === 1 && /could not be read/.test(await notes.innerText()) && (await notes.locator('.el-btn', { hasText: 'Try again' }).count()) === 1);
  seen.fail = {};
  await notes.locator('.el-btn', { hasText: 'Try again' }).click();
  await page.waitForTimeout(500);
  check('winner study: and can once they are', (await notes.locator('fieldset:disabled').count()) === 0 && seen.puts.length === puts + 1);
  // In a replay the facts and the table would tell what came after.
  await page.locator('.ws-pop > button').click();
  await page.locator('.ws-show button', { hasText: 'Replay' }).click();
  await page.waitForTimeout(300);
  const area2 = await page.locator('.ws-chart .canvasbox').boundingBox();
  await page.mouse.click(area2.x + area2.width * 0.5, area2.y + 150);
  await page.waitForTimeout(1200);
  const inReplay = (await page.locator('.ws-chart .replay-bar').count()) === 1;
  check('winner study: in a replay the facts and the table are put away, and it says why', inReplay && (await page.locator('.ws-trends').count()) === 0 && (await page.locator('.ws-side .ws-facts').count()) === 0 && /A replay is on/.test(await page.locator('.ws-main').innerText()) && (await page.locator('.ws-head .el-btn', { hasText: 'Export' }).isDisabled()));
  await picture(page, 'replay');
  await page.reload({ waitUntil: 'load' });
  await page.waitForSelector('.ws-trends tbody tr', { timeout: 15_000 });
  await page.waitForTimeout(1200);
  // The next stock of the list, and one searched for by hand.
  await page.locator('.ws-steps button').nth(1).click();
  await page.waitForTimeout(800);
  check('winner study: Next opens the list’s first stock from one the filter does not have, or the one after', (await page.locator('.ws-list li .cur').count()) === 1);
  // Typed, as on any chart: there is no button for it.
  await page.mouse.move(5, 500);
  await page.keyboard.type('MACPOWER');
  await page.waitForTimeout(700);
  await page.keyboard.press('Enter');
  await page.waitForTimeout(1500);
  check('winner study: any stock searched for is studied the same', seen.gets.at(-1).includes('MACPOWER') || seen.gets.some((g) => g.startsWith('/stock?market=index%3AMACPOWER_NS')), seen.gets.slice(-3).join(' '));
  check('winner study: no trend of the stock before stays picked', (await wsPanel(page)).pick !== best.start);
  // Out: the picture with what is ticked, the data, and notes only where asked.
  await page.locator('.ws-list li button', { hasText: WS_OTHER.replace('_NS', '') }).first().click();
  await page.waitForTimeout(1500);
  await page.locator('.ws-head .el-btn', { hasText: 'Export' }).click();
  await page.waitForSelector('.wsx', { timeout: 6000 });
  const download = async (label) => {
    const [d] = await Promise.all([page.waitForEvent('download', { timeout: 25_000 }), page.locator('.wsx button', { hasText: label }).click()]);
    const parts = [];
    for await (const c of await d.createReadStream()) parts.push(c);
    return { name: d.suggestedFilename(), body: Buffer.concat(parts) };
  };
  const size = (b) => [b.readUInt32BE(16), b.readUInt32BE(20)];
  const full = await download('Save picture');
  await page.waitForTimeout(500);
  check('winner study: one picture saved, one notice', (await page.locator('.toast', { hasText: 'Picture saved' }).count()) === 1);
  await page.locator('.wsx label', { hasText: 'Facts' }).click();
  await page.locator('.wsx label', { hasText: 'Table of trends' }).click();
  const bare = await download('Save picture');
  check('winner study: the picture has the facts and table under the chart, or not', full.name.endsWith('.png') && size(full.body)[0] === size(bare.body)[0] && size(full.body)[1] > size(bare.body)[1] * 1.3, `${size(full.body)} ${size(bare.body)}`);
  if (dir) (await import('node:fs')).writeFileSync(`${dir}/export.png`, full.body);
  const md = (await download('Markdown')).body.toString();
  await page.locator('.wsx label', { hasText: 'My tags and notes too' }).click();
  const mine = (await download('Markdown')).body.toString();
  check('winner study: the data has every trend, his notes only when ticked', md.includes('```csv trends') && md.includes('```csv setups') && !md.includes('My notes') && mine.includes('## My notes') && mine.includes('late buy') && !/undefined|NaN/.test(md));
  const csv = (await download('CSV')).body.toString().trim().split('\n');
  check('winner study: and as a CSV', csv.length === MOCK_WSTUDY.stocks[WS_OTHER].history.trends.length + 1, `${csv.length}`);
  await picture(page, 'export');
  await page.locator('.wsx label', { hasText: 'Facts' }).click();
  await page.locator('.wsx label', { hasText: 'Table of trends' }).click();
  await page.locator('.wsx button', { hasText: 'Frame' }).click();
  await page.waitForSelector('.dialog canvas', { timeout: 20_000 }).then(() => page.waitForTimeout(1500));
  check('winner study: the frame window takes the same picture', (await page.locator('.wsx').count()) === 0 && (await page.locator('.dialog canvas').count()) > 0);
  await picture(page, 'framed');
  check('winner study: no order was sent', !seen.posts.length);
  check('winner study: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();

  // Over the workspace, a name typed is for its stock, not for the chart behind it.
  const typed = await open(browser, { type: 'chart', link: null, market: `index:${WS_STOCK}` }, async () => null, {}, winnerStudyRoutes().route);
  await typed.page.locator('button[aria-label="More sections"]').click();
  await typed.page.locator('.tsb-menu button', { hasText: 'Deep Dive' }).click();
  await typed.page.waitForSelector('.sdr .ws-chart .pane-legend', { timeout: 15_000 });
  // The favourite tools are there for its chart, and draw on it; none in "Train my eye".
  check('winner study: the favourites bar is over it', (await typed.page.locator('.favbar').count()) === 1);
  await typed.page.locator('.favbar button').nth(1).click();
  const plot = await typed.page.locator('.sdr .ws-chart .canvasbox').boundingBox();
  await typed.page.mouse.click(plot.x + plot.width * 0.4, plot.y + 160);
  await typed.page.waitForTimeout(700);
  const drew = typed.sent['/api/drawings'] ?? [];
  check('winner study: and draws there', drew.length === 1 && drew[0].kind === 'horizontal' && (await typed.page.locator('.favbar button.on').count()) === 0, JSON.stringify(drew).slice(0, 200));
  await typed.page.keyboard.press('Delete');
  if (dir) await typed.page.screenshot({ path: `${dir}/favourites.png` });
  await typed.page.locator('.sdr .ws-head button', { hasText: 'Train my eye' }).click();
  await typed.page.waitForTimeout(500);
  check('winner study: no favourites bar in Train my eye', (await typed.page.locator('.favbar').count()) === 0);
  await typed.page.locator('.sdr .ws-head button', { hasText: 'Whole history' }).click();
  await typed.page.waitForSelector('.sdr .ws-chart .pane-legend', { timeout: 15_000 });
  await typed.page.keyboard.type('MACPOWER');
  await typed.page.waitForTimeout(900);
  await typed.page.keyboard.press('Enter');
  await typed.page.waitForTimeout(1500);
  const behind = await typed.page.evaluate(() => Object.values(JSON.parse(localStorage.getItem('tradoor:workspace') ?? '{}').panels ?? {}).find((p) => p.type === 'chart')?.market);
  check('winner study: a stock typed over the workspace is its own', (await typed.page.locator('.sdr .ws-name').innerText()).includes('MACPOWER') && (behind === undefined || behind === `index:${WS_STOCK}`), `${await typed.page.locator('.sdr .ws-name').innerText()} · ${behind}`);
  await typed.context.close();

  // From the More menu, in the drawer; then pinned, with its trends drawn as before.
  const fromMenu = winnerStudyRoutes();
  const m = await open(browser, { type: 'chart', link: null, market: `index:${WS_STOCK}` }, async () => null, {}, fromMenu.route);
  await m.page.locator('button[aria-label="More sections"]').click();
  await m.page.locator('.tsb-menu button', { hasText: 'Deep Dive' }).click();
  await m.page.waitForSelector('.sdr .ws-chart .pane-legend', { timeout: 15_000 });
  check('winner study: from the More menu, on the stock of the chart in use', (await m.page.locator('.sdr .ws-name').innerText()).includes(WS_STOCK.replace('_NS', '')));
  await m.page.locator('.sdr button', { hasText: 'Pin' }).click();
  const pinned = await m.page.waitForSelector('.panelbody .ws-chart .pane-legend', { timeout: 10_000 }).then(() => true, () => false);
  check('winner study: pinned into the layout, its trends drawn there too', pinned && (await m.page.locator('.sdr').count()) === 0);
  check('winner study: from the menu, no page errors', m.errors.length === 0, m.errors.join(' | '));
  await m.context.close();

  // Beside an ordinary chart of a stock he holds on paper and has traded: none of it on the study's chart, or in its picture.
  const own = winnerStudyRoutes();
  const o = await open(browser, { type: 'chart', link: null, market: MOCK_STOCK }, async () => null, {}, async (ctx) => {
    await own.route(ctx);
    await hearEngine(ctx);
    const trades = MOCK_TRADEBOOK.trades.slice(0, 6).map((t) => ['MACPOWER', ...t.slice(1)]);
    await ctx.route('**/api/tradebook', (r) => r.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify({ trades, total: trades.length, first: trades[0][2], last: trades.at(-1)[2], years: [], trouble: null }) }));
    await ctx.addInitScript((market) => {
      const doc = JSON.parse(localStorage.getItem('tradoor:workspace') ?? 'null');
      if (!doc || doc.panels.study) return;
      doc.panels.study = { id: 'study', type: 'winnerstudy', link: null, market, timeframe: '1d', ws: { market, chart: { chartTheme: { trades: '1', mine: '1' } } } };
      doc.root = { kind: 'split', id: 's', dir: 'row', sizes: [0.4, 0.6], children: [doc.root, { kind: 'tabs', id: 't2', panels: ['study'], active: 'study' }] };
      localStorage.setItem('tradoor:workspace', JSON.stringify(doc));
    }, MOCK_STOCK);
  });
  await o.page.waitForSelector('.ws-chart .canvasbox[data-slot]', { timeout: 15_000 });
  await o.page.waitForTimeout(3500);
  await o.page.locator('.ws-head .el-btn', { hasText: 'Export' }).click();
  await Promise.all([o.page.waitForEvent('download', { timeout: 25_000 }), o.page.locator('.wsx button', { hasText: 'Save picture' }).click()]);
  const [heard, slot] = await o.page.evaluate(() => [window.engineHeard, document.querySelector('.ws-chart .canvasbox').dataset.slot]);
  const ids = (study) => heard.filter((m) => m.t === 'drawings' && (m.id === slot) === study).flatMap((m) => m.ids);
  const paper = (l) => l.filter((id) => id <= -2_000_000 && id > -6_000_000);
  check('winner study: his paper position and orders are on the ordinary chart, and never on the study’s', paper(ids(false)).length > 0 && paper(ids(true)).length === 0, `${paper(ids(false)).length} ${paper(ids(true)).length}`);
  const shot = heard.findIndex((m) => m.t === 'capture' && m.id === slot);
  const marks = heard.slice(0, shot).filter((m) => m.t === 'trades' && m.id === slot).map((m) => m.n);
  const held = heard.slice(0, shot).filter((m) => m.t === 'drawings' && m.id === slot).at(-1).ids.filter((id) => id <= -6_000_000);
  check('winner study: his own trades, switched on there, are on the screen and not in the picture', shot > 0 && Math.max(...marks) > 0 && marks.at(-1) === 0 && held.length === 0 && heard.slice(shot).filter((m) => m.t === 'trades' && m.id === slot).at(-1)?.n > 0, marks.join());
  check('winner study: beside another chart, no page errors', o.errors.length === 0, o.errors.join(' | '));
  await o.context.close();

  // No study run yet: the list says how to get one, and the stock is studied all the same.
  const none = winnerStudyRoutes({ run: false });
  const b = await open(browser, { type: 'winnerstudy', link: null, market: `index:${WS_STOCK}` }, async () => null, {}, none.route);
  await b.page.waitForSelector('.ws-trends tbody tr', { timeout: 15_000 });
  check('winner study: without a run, how to get the list, and all the rest', /Run the winners study/i.test(await b.page.locator('.ws-list').innerText()) && (await b.page.locator('.ws-list select').count()) === 0);
  await b.page.locator('.ws-head [role=radio]', { hasText: 'Train my eye' }).click();
  await b.page.waitForTimeout(800);
  check('train my eye: without a run it says so', /Run it once: Edge Lab/.test(await b.page.locator('.ws-eye').innerText()));
  check('winner study: without a run, no page errors', b.errors.length === 0, b.errors.join(' | '));
  await b.context.close();

  // An ordinary chart has none of it until it is switched on in its settings.
  const plain = winnerStudyRoutes();
  const c = await open(browser, { type: 'chart', link: null, market: `index:${WS_STOCK}` }, async () => null, {}, async (ctx) => { await plain.route(ctx); await hearEngine(ctx); });
  await c.page.waitForTimeout(1000);
  check('winner study: an ordinary chart asks for nothing', plain.seen.gets.length === 0 && !/Trends/.test(await c.page.locator('.legend').first().innerText()));
  await c.page.locator('.chartcol .cs-gear').click();
  await c.page.waitForSelector('.cs-dialog', { timeout: 6000 });
  await c.page.locator('.cs-dialog [data-show="Trends"] input').click();
  await c.page.keyboard.press('Escape');
  await c.page.waitForTimeout(1200);
  check('winner study: switched on, the same trends are drawn on it', plain.seen.gets.some((g) => g.startsWith('/stock')) && /Trends/.test(await c.page.locator('.legend').first().innerText()));
  await picture(c.page, 'ordinary-chart');
  // A replay knows only what was known on its bar: the server is asked for that day.
  const box = await c.page.locator('.canvasbox').first().boundingBox();
  const drawn = () => c.page.evaluate(() => window.engineHeard.filter((m) => m.t === 'pageDrawing').at(-1)?.n);
  plain.seen.day = 900;
  await c.page.locator('button', { hasText: 'Replay' }).first().click();
  await c.page.waitForTimeout(400);
  const allKnown = await drawn();
  await c.page.mouse.click(box.x + box.width * 0.4, box.y + box.height * 0.3);
  await c.page.waitForTimeout(400);
  check('winner study: what was drawn with all known is gone before the replay’s own comes', allKnown > 0 && (await drawn()) === 0, `${allKnown}`);
  await c.page.waitForTimeout(1500);
  check('winner study: then the replay’s own', (await drawn()) > 0);
  const since = plain.seen.gets.filter((g) => g.includes('until=')).length;
  await c.page.locator('.replay-bar button[aria-label="Play"]').first().click();
  await c.page.waitForTimeout(4500);
  const played = plain.seen.gets.filter((g) => g.includes('until=')).slice(since);
  check('winner study: playing, answers keep coming in, one at a time', played.length >= 2 && played.length <= 7 && (await drawn()) > 0 && played.every((g, i) => !i || g > played[i - 1]), `${played.length}`);
  plain.seen.day = 0;
  const asked = plain.seen.gets.filter((g) => g.startsWith('/stock')).at(-1);
  check('winner study: in a replay only what was known by then is asked for', /until=\d{4}-\d{2}-\d{2}/.test(asked ?? ''), asked);
  check('winner study: on an ordinary chart, no page errors', c.errors.length === 0, c.errors.join(' | '));
  await c.context.close();
}

/** Train my eye: nothing on the page or sent to it says which stock it is or what came, until he has answered. */
async function trainMyEye(browser) {
  const dir = args.includes('--wstudy-shot') ? args[args.indexOf('--wstudy-shot') + 1] : null;
  const { seen, route } = winnerStudyRoutes();
  const { context, page, errors } = await open(browser, { type: 'winnerstudy', link: null, market: `index:${WS_STOCK}`, ws: { mode: 'eye' } }, async () => null, {}, route);
  const got = [];
  page.on('response', async (r) => /\/api\//.test(r.url()) && got.push([r.url(), await r.text().catch(() => '')]));
  await page.reload({ waitUntil: 'load' });
  await page.waitForSelector('.ws-ask', { timeout: 15_000 });
  await page.waitForTimeout(2000);
  const name = WS_EYE.replace('_NS', '');
  const [one, two] = MOCK_WSTUDY.train;
  const last = one.bars.at(-1)[0];
  /** The name anywhere on the page: its text, its tips and labels, or the tab. */
  const said = () => page.evaluate((n) => { const re = new RegExp(`\\b${n}\\b`); return re.test(document.title) || re.test(document.querySelector('.ws').innerText) || [...document.querySelectorAll('.ws *')].some((e) => [...e.attributes].some((a) => re.test(a.value))); }, name);
  const bars = () => got.filter(([u]) => u.includes('/api/index/candles') && u.includes('EYE_')).flatMap(([, t]) => JSON.parse(t));
  const told = () => got.filter(([u, t]) => (u.includes('winner-study') || u.includes('EYE_')) && !u.includes('/cases') && !u.includes(`market=index%3A${WS_STOCK}`) && new RegExp(`"${name}(_NS)?"|"outcome"`).test(t)).map(([u]) => u);
  check('train my eye: the chart is there, without its name', /466|\d+ bars/.test(await page.locator('.ws-eye').innerText()) && !(await said()));
  check('train my eye: no bar after the day was given to the page', bars().length > 100 && bars().every((b) => b[0] <= last), `${bars().length} bars`);
  check('train my eye: nothing sent says which stock or what came', told().length === 0, told().join(' '));
  check('train my eye: no 360, watchlist star, events or search on it', (await page.locator('.ws-eye .toolbar:visible').count()) === 0 && (await page.locator('.ws-eye .rail:visible').count()) === 0 && !got.some(([u]) => /chart-events|stock-info|tradebook|holdings/.test(u) && u.includes('EYE_')));
  // Letters typed over it must not open a search that names stocks.
  check('train my eye: the set’s mix in plain words', new RegExp(`About ${one.card.score.mix} in 100`).test(await page.locator('.ws-eye').innerText()));
  if (dir) await page.screenshot({ path: `${dir}/train-my-eye.png` });
  await page.locator('.ws-ask button', { hasText: '+1 week' }).click();
  await page.waitForTimeout(1800);
  check('train my eye: a week more, and no further', bars().some((b) => b[0] > last) && bars().every((b) => b[0] <= two.bars.at(-1)[0]) && !(await said()) && /What you know a week after/.test(await page.locator('.ws-side').innerText()));
  await page.locator('.ws-tags .ws-chip', { hasText: 'tight base' }).click();
  await page.locator('.ws-ask button', { hasText: 'Buy' }).click();
  await page.waitForSelector('.ws-was', { timeout: 6000 });
  await page.waitForTimeout(1800);
  check('train my eye: one answer sent, with its reason', JSON.stringify(seen.posts.filter(([p]) => p === '/train/answer')) === JSON.stringify([['/train/answer', { symbol: two.card.symbol, said: 'buy', reasons: ['tight base'] }]]), JSON.stringify(seen.posts));
  const was = await page.locator('.ws-was').innerText();
  check('train my eye: then the name, the date and what happened', was.includes(name) && /You read it (right|wrong)/.test(was) && (await said()), was);
  if (dir) await page.screenshot({ path: `${dir}/train-answer.png` });
  await page.locator('.ws-side button', { hasText: 'Next chart' }).click();
  await page.waitForSelector('.ws-ask', { timeout: 6000 });
  await page.waitForTimeout(1200);
  check('train my eye: the next one is hidden again', !(await said()));
  // The study it is from deleted, say: a new set can always be begun.
  seen.trouble = 'the study this chart is from is gone: begin a new set';
  await page.locator('.ws-ask button', { hasText: 'Skip' }).click();
  await page.waitForSelector('.ws-eye .el-trouble', { timeout: 6000 });
  await page.locator('.ws-eye .el-trouble button', { hasText: 'Begin a new set' }).click();
  await page.waitForTimeout(1200);
  check('train my eye: out of any trouble by a new set', seen.posts.some(([p]) => p === '/train/new') && (await page.locator('.ws-eye .el-trouble').count()) === 0 && (await page.locator('.ws-ask').count()) === 1);
  check('train my eye: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();
}

/** Edge Lab's Tracking, from the rules before Start to its first positions and its end, on the server's own shapes. */
async function tracking(browser) {
  const dir = args.includes('--tracking-shot') ? args[args.indexOf('--tracking-shot') + 1] : null;
  const calls = [];
  let state = 'none';
  const empty = { ...MOCK_TRACK, day: null, sessions: 0, late: 0, months: 0, open: [], own: [], tomorrow: [], sold: [], ownSold: 0, passed: [0, 0], lines: [], notes: [], from: '2026-12-25', every: { signals: 0, bought: 0, closed: 0, ret: null, drawn: 0, drawnRet: null } };
  const { context, page, errors } = await open(browser, { type: 'edgelab', tab: 'run' }, async () => null, {}, async (ctx) => {
    await ctx.route('**/api/edgelab/tracks**', async (route) => {
      const [url, method] = [new URL(route.request().url()).pathname, route.request().method()];
      const json = (body, status = 200) => route.fulfill({ status, contentType: 'application/json', body: JSON.stringify(body) });
      if (method === 'POST') {
        calls.push([url.replace('/api/edgelab', ''), route.request().postData()]);
        state = url.endsWith('/end') ? 'ended' : 'begun';
        return url.endsWith('/end') ? route.fulfill({ status: 204 }) : json({ id: MOCK_TRACK.id }, 201);
      }
      const endedAt = state === 'ended' ? MOCK_TRACK.startedAt + 9e9 : null;
      if (url.endsWith('/tracks')) return json({ ...MOCK_TRACKS, tracks: state === 'none' ? [] : MOCK_TRACKS.tracks.map((t) => ({ ...t, endedAt })) });
      return json({ ...(state === 'begun' ? empty : MOCK_TRACK), endedAt });
    });
  });
  await page.locator('.el-tabs button', { hasText: 'Tracking' }).click();
  await page.waitForSelector('.tk-start', { timeout: 8000 });
  const before = await page.locator('.tk-start').innerText();
  check('tracking: the rules, how long and one computer, before Start', /15% under the price paid/.test(before) && /It will say nothing before 4½ years/.test(before) && /Choose one/.test(before) && /places no order/.test(before) && before.includes('close of 25 Dec 2026') && !/undefined|NaN|\{\d/.test(before), before.slice(0, 400));
  if (dir) await page.screenshot({ path: `${dir}/start.png` });
  await page.locator('.tk-go').click();
  await page.waitForSelector('.sp-first', { timeout: 8000 });
  check('tracking: one post, and begun with nothing yet', JSON.stringify(calls) === JSON.stringify([['/tracks', '{"replace":false}']]) && (await page.locator('.sp-first').innerText()).startsWith('Begun. The first signals are read from the close of 25 Dec 2026') && (await page.locator('.tk-start').count()) === 0, JSON.stringify(calls));
  // An evening later: the page asks again when it is looked at again.
  state = 'going';
  await page.evaluate(() => document.dispatchEvent(new Event('visibilitychange')));
  await page.waitForSelector('.tk-open tbody tr', { timeout: 8000 });
  const first = await page.locator('.sp-first').innerText();
  check('tracking: too early to tell, in months and trades', first === `Too early to tell: ${Math.floor(MOCK_TRACK.months)} of ${MOCK_TRACK.need.months} months, ${MOCK_TRACK.every.closed.toLocaleString('en-IN')} of ${MOCK_TRACK.need.trades.toLocaleString('en-IN')} signals bought and sold again.`, first);
  await page.evaluate(() => document.querySelectorAll('.el-fold').forEach((d) => (d.open = true)));
  const rows = (sel) => page.locator(`${sel} tbody tr`).evaluateAll((l) => l.map((r) => [...r.children].map((c) => c.textContent.trim())));
  const rupees = (v) => v.toLocaleString('en-IN', { minimumFractionDigits: 2, maximumFractionDigits: 2 });
  let t = await rows('.tk-open');
  check('tracking: what it holds, paid, now and where it would be sold', t.length === MOCK_TRACK.open.length && t.every((r, i) => r[0] === MOCK_TRACK.open[i].symbol && r[2] === rupees(MOCK_TRACK.open[i].paid) && r[7] === (MOCK_TRACK.open[i].due ? 'The next open' : rupees(MOCK_TRACK.open[i].level))), t[0]?.join(' '));
  t = await rows('.tk-next');
  check('tracking: tomorrow, a list on paper', t.length === MOCK_TRACK.tomorrow.length && t[0][2] === 'Bought at the next open, on paper' && (await page.locator('.tk').innerText()).includes('Not advice to buy'), t[0]?.join(' '));
  t = await rows('.tk-sold');
  check('tracking: what was sold, and why', t.length === MOCK_TRACK.sold.length && t.every((r) => r[6].length > 10), t[0]?.join(' '));
  check('tracking: five lines and the lists\u2019 spread', (await page.locator('.tk .el-svg path').count()) === 6 && (await page.locator('.tk .el-legend-row span').count()) === 5);
  if (dir) await page.locator('.tk').screenshot({ path: `${dir}/going.png` });
  const [file] = await Promise.all([page.waitForEvent('download', { timeout: 6000 }), page.locator('.tk .el-btn', { hasText: 'Export' }).click()]);
  const text = await file.createReadStream().then(async (s) => { let out = ''; for await (const c of s) out += c; return out; });
  check('tracking: the file', file.suggestedFilename() === `stonky-tracking-${MOCK_TRACK.day}.md` && ['open', 'own_plan_open', 'tomorrow', 'sold', 'days'].every((n) => text.includes(`csv ${n}\n`)), file.suggestedFilename());
  await page.locator('.tk .el-head .el-btn', { hasText: 'End' }).click();
  await answered(page, true);
  await page.waitForSelector('.tk-start', { timeout: 8000 });
  check('tracking: ended, still read, and another may begin', calls.at(-1)[0] === `/tracks/${MOCK_TRACK.id}/end` && (await page.locator('.tk .el-head').innerText()).includes('ended') && (await page.locator('.tk-open tbody tr').count()) > 0);
  check('tracking: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();
}

/** A layout of `panels` side by side, each its own group; the first is `p0`. */
const layout = (...panels) => ({
  ...workspace({}),
  root: { kind: 'split', id: 'split-flow', dir: 'row', sizes: panels.map(() => 1 / panels.length), children: panels.map((_, i) => ({ kind: 'tabs', id: `tabs-${i}`, panels: [`p${i}`], active: `p${i}` })) },
  panels: Object.fromEntries(panels.map((p, i) => [`p${i}`, { id: `p${i}`, link: 'green', market: MOCK_STOCK, timeframe: '1d', ...p }])),
});

const CHART = { type: 'chart', studies: '', hidden: '', removed: '', studyStyles: {}, log: false, paneWeights: '', tpo: '', footprint: false, legendShut: true };
const WATCH = { type: 'watchlist', markets: [], collapsed: [], flags: {} };

async function stock360Button(browser) {
  {
    // Setup quality: one line, everything about it in the tooltip of the (i) beside it, at a press too.
    const { context, page } = await open(browser, { type: 'stock360' }, async () => null);
    await page.waitForSelector('.q-360', { timeout: 10_000 });
    const box = await page.locator('.q-360').boundingBox();
    check('360: Setup quality takes one line', box.height < 34, JSON.stringify(box));
    await page.locator('.q-info').click();
    const tip = await page.locator('.tip.show').innerText().catch(() => '');
    check('360: its (i) tells the rest', /of the time/.test(tip) && /Why: /.test(tip) && /Listed on 3 screens: /.test(tip), tip);
    if (args.includes('--quality-shot')) await page.screenshot({ path: args[args.indexOf('--quality-shot') + 1] });
    await context.close();
  }
  const shown = async (page) => {
    const tabs = page.locator('.tabs .tab').filter({ hasText: 'Stock 360' });
    const n = await tabs.count();
    const visible = n ? await page.locator('.tabs:has(.tab:has-text("Stock 360")) .panelbody').first().isVisible() : false;
    return { n, visible, title: n ? (await tabs.first().textContent())?.trim() : '' };
  };
  const button = (page) => page.locator('.tabs').first().locator('button.tb', { hasText: /^360$/ });
  {
    // The chart maximized: the Stock 360 opened beside it must not stay behind it.
    const { context, page, errors } = await open(browser, {}, async () => null, { 'tradoor:workspace': JSON.stringify(layout(CHART, WATCH)) });
    await page.locator('button.maxbtn').first().click();
    await page.waitForTimeout(300);
    check('360: the chart is maximized first', (await page.locator('.tabs.maximized').count()) === 1);
    await button(page).click();
    await page.waitForTimeout(800);
    let s = await shown(page);
    check('360: from a maximized chart, Stock 360 opens and shows', s.n === 1 && s.visible, JSON.stringify(s));
    await button(page).click();
    await page.waitForTimeout(500);
    s = await shown(page);
    check('360: again, the same Stock 360 (no second one)', s.n === 1 && s.visible, JSON.stringify(s));
    await page.locator('button.maxbtn').first().click();
    await page.waitForTimeout(300);
    await button(page).click();
    await page.waitForTimeout(500);
    s = await shown(page);
    check('360: one already open behind a maximized chart comes forward', s.n === 1 && s.visible && (await page.locator('.tabs.maximized').count()) === 0, JSON.stringify(s));
    // A section drawer over the right of the workspace would cover it.
    await page.locator('.tsb-btn').first().click();
    await page.waitForTimeout(800);
    const drawer = await page.locator('.sdr').count();
    await button(page).click();
    await page.waitForTimeout(500);
    s = await shown(page);
    check('360: an open section drawer closes so Stock 360 shows', drawer === 1 && (await page.locator('.sdr').count()) === 0 && s.visible, `drawer before ${drawer}`);
    check('360: no page errors', errors.length === 0, errors.join(' | '));
    await context.close();
  }
  {
    // A chart on no link and a Stock 360 on no link on another stock: that one turns to this stock.
    const doc = layout({ ...CHART, link: null }, { type: 'stock360', link: null, market: 'index:RELIANCE_NS' });
    const { context, page, errors } = await open(browser, {}, async () => null, { 'tradoor:workspace': JSON.stringify(doc) });
    await button(page).click();
    await page.waitForTimeout(800);
    const s = await shown(page);
    check('360: an unlinked Stock 360 is reused and turned to this stock', s.n === 1 && s.visible && /MACPOWER/.test(s.title ?? ''), JSON.stringify(s));
    check('360 (unlinked): no page errors', errors.length === 0, errors.join(' | '));
    await context.close();
  }
}

async function finHeat(browser) {
  const { context, page, errors } = await open(browser, { type: 'financials', view: 'quarters' }, async () => null);
  await page.locator('.fin-table').waitFor({ timeout: 8000 });
  const shaded = () => page.locator('.fin-table td[style*="background"]').count();
  const n = await shaded();
  const tip = await page.locator('.fin-table td[style*="background"]').first().getAttribute('data-tip');
  check('financials: cells shaded, each with its reason', n > 10 && /: (good|bad|slightly|usually)/.test(tip ?? ''), `${n} shaded · ${tip}`);
  await page.locator('.fh-switch input').click();
  await page.waitForTimeout(300);
  check('financials: "Colour cells" off clears them', (await shaded()) === 0);
  await page.reload();
  await page.locator('.fin-table').waitFor({ timeout: 8000 });
  await page.waitForTimeout(500);
  check('financials: the switch is remembered', (await shaded()) === 0 && !(await page.locator('.fh-switch input').isChecked()));
  check('financials: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();
}

/**
 * The colour picker's "My colours" (components/ColorPopover): from a chart's
 * settings, + and a hex saves a colour and puts it on the up candles' body; the
 * workspace sent to the server carries it; after a reload the swatch is still
 * there and applies; Delete on it removes it.
 */
async function savedColours(browser) {
  const PICK = '#7b1fa3';
  const { context, page, sent, errors } = await open(browser, { type: 'chart' }, async () => null);
  const settings = async () => {
    await page.locator('.chartcol .cs-gear').first().click({ timeout: 6000 });
    await page.waitForSelector('.dialog.cs-dialog', { timeout: 4000 });
  };
  const upBody = () => page.locator('.cs-dialog button.swatchbtn[aria-label^="Up candles"]');
  await settings();
  await page.locator('.cs-dialog .set-nav button', { hasText: 'Candles' }).click();
  await upBody().click();
  await page.waitForSelector('.cpop .cp-sw', { timeout: 4000 });
  check('colours: the picker has the palette, outlined colour and My colours', (await page.locator('.cpop .cp-palette .cp-sw').count()) === 80 && (await page.locator('.cpop .cp-cap').innerText()).toLowerCase().includes('my colours'));
  await page.locator('.cpop .cp-add').click();
  await page.locator('.cpop .cp-hex').fill(PICK);
  await page.locator('.cpop .cp-hex').press('Enter');
  await page.waitForTimeout(300);
  const mine = () => page.locator(`.cpop .cp-mine .cp-sw[data-saved="${PICK}"]`);
  check('colours: + and a hex saves the colour to My colours', (await mine().count()) === 1);
  check('colours: and puts it on the up candles\' body', ((await upBody().getAttribute('aria-label')) ?? '').includes(PICK), await upBody().getAttribute('aria-label'));
  check('colours: the saved swatch is outlined as the colour in use', await mine().evaluate((b) => b.classList.contains('cur') && b.getAttribute('aria-current') === 'true'));
  // Escape closes the picker alone, the focus back on its swatch; a second closes the dialog.
  await page.keyboard.press('Escape');
  await page.waitForTimeout(200);
  check('colours: Escape closes the picker, not the dialog', (await page.locator('.cpop').count()) === 0 && (await page.locator('.dialog.cs-dialog').count()) === 1);
  check('colours: and hands the focus back to the swatch', await page.evaluate(() => document.activeElement?.getAttribute('aria-label')?.startsWith('Up candles') ?? false));
  await page.keyboard.press('Escape');
  await page.waitForTimeout(1500);
  const puts = sent['/api/workspaces/default'] ?? [];
  check('colours: the workspace sent to the server carries them', puts.some((b) => b?.doc?.colours?.includes(PICK)), `${puts.length} saves`);
  await page.reload();
  await page.waitForSelector('.tabs .panelbody', { timeout: 15_000 });
  await page.waitForTimeout(1200);
  await settings();
  await page.locator('.cs-dialog .set-nav button', { hasText: 'Candles' }).click();
  check('colours: after a reload the candles keep it', ((await upBody().getAttribute('aria-label')) ?? '').includes(PICK));
  // The down candles' picker shows the same saved colour: one list for every picker.
  await page.locator('.cs-dialog button.swatchbtn[aria-label^="Down candles"]').click();
  await page.waitForSelector('.cpop .cp-sw', { timeout: 4000 });
  check('colours: after a reload the swatch is still there, in another picker', (await mine().count()) === 1);
  await mine().click();
  await page.waitForTimeout(200);
  const down = await page.locator('.cs-dialog button.swatchbtn[aria-label^="Down candles"]').getAttribute('aria-label');
  check('colours: clicking it applies it', (down ?? '').includes(PICK), down);
  await mine().focus();
  await page.keyboard.press('Delete');
  await page.waitForTimeout(200);
  check('colours: Delete on a saved swatch removes it', (await mine().count()) === 0);
  check('colours: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();
}

/**
 * The price pane maximized (ChartPanel's `.price-tools`): the other panes take no
 * height and their studies' values move to the main legend; Escape on the chart
 * restores; the state is saved with the layout; a pane added restores them all.
 */
async function paneMaximize(browser) {
  const { context, page, errors } = await open(browser, { ...CHART, legendShut: false }, async () => null);
  const addIndicator = async (name) => {
    await page.locator('.chartcol button.tb', { hasText: 'Indicators' }).first().click({ timeout: 6000 });
    await page.locator('.picker input.q').fill(name);
    await page.waitForTimeout(400);
    await page.locator('.picker .ind').first().click();
    await page.keyboard.press('Escape');
    await page.waitForTimeout(1200);
  };
  const state = () =>
    page.evaluate(() => {
      const tops = [...document.querySelectorAll('.pane-legend')].map((e) => e.textContent ?? '');
      const main = document.querySelector('.chartcol .legend:not(.pane-legend)')?.textContent ?? '';
      const btn = document.querySelector('.price-tools button');
      const doc = JSON.parse(localStorage.getItem('tradoor:workspace') ?? '{}');
      return { paneLegends: tops.length, rsiInMain: /RSI/.test(main), pressed: btn?.getAttribute('aria-pressed'), label: btn?.getAttribute('aria-label'), paneMax: Object.values(doc.panels ?? {})[0]?.paneMax ?? null };
    });
  await addIndicator('RSI');
  let s = await state();
  check('panes: RSI added opens a pane of its own, the price pane gets its button', s.paneLegends === 1 && s.pressed === 'false' && s.label === 'Maximize pane', JSON.stringify(s));
  // Its pane's own height, read from the engine's layout: the RSI legend's top inside the chart.
  const rsiTop = () => page.locator('.pane-legend').first().evaluate((e) => e.getBoundingClientRect().top).catch(() => null);
  const before = await rsiTop();
  await page.locator('.canvasbox').first().hover();
  await page.locator('.price-tools button').click();
  await page.waitForTimeout(600);
  s = await state();
  check('panes: the price pane maximized hides the RSI pane (no legend, no height)', s.paneLegends === 0 && s.pressed === 'true' && s.label === 'Restore panes', JSON.stringify(s));
  check('panes: the hidden RSI still runs, its value in the main legend', s.rsiInMain);
  check('panes: the maximize is saved with the layout', s.paneMax === 'price', JSON.stringify(s));
  // Escape on the focused chart, nothing selected and no menu open: restored.
  await page.locator('.canvasbox').first().click({ position: { x: 300, y: 300 } });
  await page.keyboard.press('Escape');
  await page.waitForTimeout(600);
  s = await state();
  const after = await rsiTop();
  check('panes: Escape restores the panes, RSI back at its height', s.paneLegends === 1 && s.pressed === 'false' && s.paneMax === null && before !== null && Math.abs((after ?? 0) - before) < 2, `${JSON.stringify(s)} top ${before} → ${after}`);
  // Maximized again, then a reload: still maximized.
  await page.locator('.canvasbox').first().hover();
  await page.locator('.price-tools button').click();
  await page.waitForTimeout(1500);
  await page.reload();
  await page.waitForSelector('.tabs .panelbody', { timeout: 15_000 });
  await page.waitForTimeout(2000);
  s = await state();
  check('panes: after a reload the price pane is still maximized', s.paneLegends === 0 && s.pressed === 'true' && s.paneMax === 'price', JSON.stringify(s));
  // A new indicator pane while maximized: every pane comes back, so it is not added unseen.
  await addIndicator('MACD');
  s = await state();
  check('panes: adding a pane while maximized restores the panes', s.paneLegends === 2 && s.pressed === 'false' && s.paneMax === null, JSON.stringify(s));
  check('panes: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();
}

/**
 * Pane resize (owner, 2026-12-21: "when I try to resize the indicator panes it starts glitching"):
 * three panes of their own and Pocket Pivot Volume along the price pane's foot. Each line dragged
 * slowly stays under the pointer and only its two panes change; flicked past the next line it stops
 * there and comes back with the pointer; the price pane keeps its least height; the cursor is
 * row-resize on a line; a resize stays after the release and after a reload; no page errors.
 */
async function paneResize(browser) {
  const studies = ['fx-tradoor.rsindex', 'fx-tradoor.rsiribbon', 'fx-tradoor.trendstrength', ppvWith({ showOn: 0 })].join(',');
  const { context, page, errors } = await open(browser, { ...CHART, studies, legendShut: false }, async () => null);
  await page.waitForTimeout(2000);
  const box = await page.locator('.chartcol .canvasbox').first().boundingBox();
  // Each lower pane's top inside the chart, from its legend (3 px under it).
  const tops = () => page.evaluate(() => [...document.querySelectorAll('.chartcol .pane-legend')].map((e) => Number.parseFloat(e.style.top) - 3));
  const start = await tops();
  check('pane resize: three panes of their own', start.length === 3, JSON.stringify(start));
  if (start.length !== 3) return context.close();
  const x = box.x + box.width / 2;
  await page.mouse.move(x, box.y + start[1]);
  await page.waitForTimeout(100);
  const cursor = await page.locator('.chartcol .canvasbox').first().evaluate((e) => getComputedStyle(e).cursor);
  check('pane resize: the cursor on a line is row-resize', cursor === 'row-resize', cursor);
  // Slowly up 40 and back down 20: the line under the pointer, the other panes still.
  await page.mouse.down();
  let off = 0;
  let others = true;
  let lastLine = start[1];
  let monotonic = true;
  let prev = 0;
  for (const d of [...Array.from({ length: 20 }, (_, k) => -(k + 1) * 2), ...Array.from({ length: 10 }, (_, k) => -40 + (k + 1) * 2)]) {
    await page.mouse.move(x, box.y + start[1] + d);
    // The line is drawn by the worker a frame or two after the move: read it once it has caught up (or 300 ms).
    let now = await tops();
    for (let t = 0; t < 10 && now[1] !== start[1] + d; t++) {
      await page.waitForTimeout(30);
      now = await tops();
    }
    off = Math.max(off, Math.abs(now[1] - (start[1] + d)));
    others &&= now[0] === start[0] && now[2] === start[2];
    // Each step the way the pointer went: up while it goes up, then down.
    if (now[1] - lastLine !== 0 && Math.sign(now[1] - lastLine) !== Math.sign(d - prev)) monotonic = false;
    lastLine = now[1];
    prev = d;
  }
  await page.mouse.up();
  await page.waitForTimeout(400);
  check('pane resize: a line dragged slowly stays under the pointer', off <= 1, `${off}px off`);
  check('pane resize: only the two panes either side change', others);
  check('pane resize: the line moves with the pointer, never against it', monotonic);
  // Flicked past the next line and back: it stops at the next pane's least height and returns under the pointer.
  const before = await tops();
  await page.mouse.move(x, box.y + before[1]);
  await page.mouse.down();
  await page.mouse.move(x, box.y + before[1] - 400);
  await page.waitForTimeout(60);
  const stopped = await tops();
  await page.mouse.move(x, box.y + before[1] - 200);
  await page.mouse.move(x, box.y + before[1] - 15);
  await page.waitForTimeout(60);
  const back = await tops();
  await page.mouse.up();
  await page.waitForTimeout(400);
  check('pane resize: flicked past the next line, it stops at that pane\'s least height', Math.abs(stopped[1] - stopped[0] - 40) <= 1, JSON.stringify(stopped));
  check('pane resize: and comes back under the pointer', Math.abs(back[1] - (before[1] - 15)) <= 1 && back[0] === before[0] && back[2] === before[2], `${JSON.stringify(before)} → ${JSON.stringify(back)}`);
  // The price pane's line far up: the candles keep their least height.
  const p = await tops();
  await page.mouse.move(x, box.y + p[0]);
  await page.mouse.down();
  await page.mouse.move(x, box.y - 300, { steps: 4 });
  await page.waitForTimeout(60);
  const floor = await tops();
  await page.mouse.move(x, box.y + p[0] - 50, { steps: 4 });
  await page.mouse.up();
  await page.waitForTimeout(600);
  const priceDone = await tops();
  check('pane resize: the price pane never goes under its least height', floor[0] >= 39, JSON.stringify(floor));
  check('pane resize: the price pane\'s line comes back with the pointer', Math.abs(priceDone[0] - (p[0] - 50)) <= 1 && priceDone[1] === p[1], `${JSON.stringify(p)} → ${JSON.stringify(priceDone)}`);
  const saved = await page.evaluate(() => Object.values(JSON.parse(localStorage.getItem('tradoor:workspace') ?? '{}').panels ?? {})[0]?.paneWeights ?? '');
  check('pane resize: the heights are saved with the layout', /price:/.test(saved), saved);
  await page.reload();
  await page.waitForSelector('.tabs .panelbody', { timeout: 15_000 });
  await page.waitForTimeout(2500);
  const reloaded = await tops();
  check('pane resize: after a reload the panes stand where they were left', reloaded.length === 3 && reloaded.every((t, i) => Math.abs(t - priceDone[i]) <= 1), `${JSON.stringify(priceDone)} → ${JSON.stringify(reloaded)}`);
  check('pane resize: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();
}

/**
 * The usual height of the bars in the chart's last pane, as a share of the pane: in each pixel column the
 * longest unbroken run of other than the background (a bar; a grid line is one pixel, the gaps between
 * bars none), the median of the columns with one. Clear of the legend at the left and the table and axis at
 * the right.
 */
async function barShare(page) {
  const box = await page.locator('.chartcol .canvasbox').first().boundingBox();
  const top = await page.locator('.chartcol .pane-legend').last().evaluate((e) => e.getBoundingClientRect().top - 3);
  const bottom = box.y + box.height - 22;
  const clip = { x: box.x + 380, y: top + 1, width: box.width - 380 - 260, height: bottom - top - 2 };
  const png = await page.screenshot({ clip });
  const runs = await page.evaluate(async (b64) => {
    const img = new Image();
    img.src = `data:image/png;base64,${b64}`;
    await img.decode();
    const c = document.createElement('canvas');
    c.width = img.width;
    c.height = img.height;
    const g = c.getContext('2d');
    g.drawImage(img, 0, 0);
    const { data, width, height } = g.getImageData(0, 0, img.width, img.height);
    const at = (x, y) => (y * width + x) * 4;
    // The commonest colour of the top rows: over the bars, where a foot's pixel may be in one.
    const seen = new Map();
    for (let y = 0; y < 6; y++) for (let x = 0; x < width; x++) { const i = at(x, y); const k = data[i] * 65536 + data[i + 1] * 256 + data[i + 2]; seen.set(k, [(seen.get(k)?.[0] ?? 0) + 1, i]); }
    const bg = [...seen.values()].sort((a, b) => b[0] - a[0])[0][1];
    const out = [];
    const gaps = [];
    for (let x = 0; x < width; x++) {
      let best = 0;
      let run = 0;
      for (let y = 0; y < height; y++) {
        const i = at(x, y);
        const d = Math.abs(data[i] - data[bg]) + Math.abs(data[i + 1] - data[bg + 1]) + Math.abs(data[i + 2] - data[bg + 2]);
        run = d > 24 ? run + 1 : 0;
        best = Math.max(best, run);
      }
      if (best >= 3) out.push(best);
      // The lowest bar pixel: how far over the pane's foot the bars stand.
      for (let y = height - 1; y >= 0; y--) {
        const i = at(x, y);
        if (best >= 3 && Math.abs(data[i] - data[bg]) + Math.abs(data[i + 1] - data[bg + 1]) + Math.abs(data[i + 2] - data[bg + 2]) > 24) {
          gaps.push(height - 1 - y);
          break;
        }
      }
    }
    gaps.sort((a, b) => a - b);
    return { runs: out.sort((a, b) => a - b), foot: gaps[Math.floor(gaps.length / 2)] ?? -1 };
  }, png.toString('base64'));
  const median = runs.runs[Math.floor(runs.runs.length / 2)] ?? 0;
  return { share: +(median / (bottom - top)).toFixed(3), median, pane: Math.round(bottom - top), columns: runs.runs.length, foot: runs.foot };
}

/**
 * Where Pocket Pivot Volume's Bull Snort squares (the theme's spark, #b04dff) and HVE diamonds (its climax
 * high, #ffb406) are painted: how many pixels of each over the price pane and in the script's own pane (the
 * last), whether they stand under the low of the candles above them (no candle colour between them and the
 * pane's foot is not asked: the column over the mark up to it holds a candle), and a square's middle.
 */
async function markPlaces(page) {
  const box = await page.locator('.chartcol .canvasbox').first().boundingBox();
  // With no pane of its own (on the price chart), all of the chart is the price pane's.
  const paneTop = (await page.locator('.chartcol .pane-legend').count()) ? await page.locator('.chartcol .pane-legend').last().evaluate((e) => e.getBoundingClientRect().top - 3) : box.y + box.height;
  const clip = { x: box.x, y: box.y, width: box.width - 80, height: box.height - 22 };
  const png = await page.screenshot({ clip });
  const found = await page.evaluate(async ([b64, split]) => {
    const img = new Image();
    img.src = `data:image/png;base64,${b64}`;
    await img.decode();
    const c = document.createElement('canvas');
    c.width = img.width;
    c.height = img.height;
    const g = c.getContext('2d');
    g.drawImage(img, 0, 0);
    const { data, width, height } = g.getImageData(0, 0, img.width, img.height);
    const near = (i, rgb) => Math.abs(data[i] - (rgb >> 16)) + Math.abs(data[i + 1] - ((rgb >> 8) & 255)) + Math.abs(data[i + 2] - (rgb & 255)) < 16;
    const out = { snort: { price: 0, pane: 0, xs: [], ys: [] }, hve: { price: 0, pane: 0, xs: [], ys: [] } };
    for (let y = 0; y < height; y++) {
      for (let x = 0; x < width; x++) {
        const i = (y * width + x) * 4;
        for (const [k, rgb] of [['snort', 0xb04dff], ['hve', 0xffb406]]) {
          if (!near(i, rgb)) continue;
          const m = out[k];
          if (y < split) {
            m.price++;
            m.xs.push(x);
            m.ys.push(y);
          } else m.pane++;
        }
      }
    }
    // Over the square's top, up its column: background, then a candle (its body or wick).
    const s = out.snort;
    let under = false;
    if (s.price > 0) {
      const x = Math.round(s.xs.reduce((a, b) => a + b, 0) / s.xs.length);
      const top = Math.min(...s.ys);
      const bg = (5 * width + 5) * 4;
      const ground = (y) => {
        const i = (y * width + x) * 4;
        return Math.abs(data[i] - data[bg]) + Math.abs(data[i + 1] - data[bg + 1]) + Math.abs(data[i + 2] - data[bg + 2]) <= 60;
      };
      // Its own soft edge (a pixel) aside, two pixels of background over it, then the candle it is under.
      let y = top - 2;
      const clear = ground(y) && ground(y - 1);
      while (y > 0 && ground(y)) y--;
      under = clear && y > 0;
    }
    const at = s.price > 0 ? { x: s.xs.reduce((a, b) => a + b, 0) / s.xs.length, y: s.ys.reduce((a, b) => a + b, 0) / s.ys.length } : null;
    return { snort: { price: out.snort.price, pane: out.snort.pane }, hve: { price: out.hve.price, pane: out.hve.pane }, under, at };
  }, [png.toString('base64'), paneTop - box.y]);
  if (found.at) found.at = { x: found.at.x + box.x, y: found.at.y + box.y };
  return found;
}

/**
 * Pocket Pivot Volume (sources/ppv.frost) on the NSE stock's daily chart: where it starts, in a pane
 * of its own (owner, 2026-12-21), the chart's own volume bars still drawn. With "Show on" (its last
 * setting) at "Price chart (bottom)": no pane of its own, its legend row with the price pane's, the
 * average's figure in it, and the chart's own volume not drawn as well (hiding the Volume layer changes
 * no pixel). No page errors. `--ppv-shot FILE` keeps a picture of it on the price chart,
 * `--ppv-own-shot FILE` in its own pane. Tall spikes: with a day of 30 × the usual volume in view the usual
 * bar stands a third of its pane or more (clipped, the default), and under half that shown whole; the bars
 * stand on the pane's foot. Its marks: the spike day's Bull Snort square and HVE diamond under the candles
 * on the price chart, none in its own pane, and the pointer on the square shows its words.
 */
// Pocket Pivot Volume's settings as the page saves them, each at its default but those named: "Show on" at Price chart.
const inputs = readFileSync(new URL('../../crates/frost-script/sources/ppv.frost', import.meta.url), 'utf8')
  .split('\n')
  .filter((l) => l.startsWith('input '))
  .map((l) => {
    const name = l.slice(6, l.indexOf('=')).trim();
    const v = l.slice(l.indexOf('=') + 1).trim();
    const quoted = [...v.matchAll(/"([^"]*)"/g)].map((m) => m[1]);
    if (v.startsWith('"')) return [name, quoted.slice(1, -1).indexOf(quoted[0])];
    // A mark or a bar colour (the Style tab's): 1 reads as on, in its own colour.
    if (/^(mark|color)\(/.test(v)) return [name, 1];
    return [name, v.startsWith('true') ? 1 : v.startsWith('false') ? 0 : Number.parseFloat(v)];
  });
const ppvWith = (set) => ['fx-tradoor.ppv', ...inputs.map(([n, v]) => set[n] ?? v)].join(':');

async function pocketPivots(browser) {
  const BAND = ppvWith({ showOn: 0 });
  const shot = async (panel) => {
    const { context, page, errors } = await open(browser, { ...CHART, legendShut: false, ...panel }, async () => null);
    await page.waitForTimeout(2500);
    const box = await page.locator('.chartcol .canvasbox').first().boundingBox();
    await page.mouse.move(5, 5);
    await page.waitForTimeout(300);
    // The price pane's foot, where the chart's own volume stands: over the next pane's top, or the time axis.
    const paneTop = await page.locator('.chartcol .pane-legend').first().evaluate((e) => e.getBoundingClientRect().top - 3).catch(() => box.y + box.height - 30);
    const clip = { x: box.x + 60, y: paneTop - 110, width: box.width - 200, height: 106 };
    return { context, page, errors, picture: await page.screenshot({ clip }) };
  };
  // Where it starts: a pane of its own, the chart's own volume drawn (hiding it shows).
  const own = await shot({ studies: 'fx-tradoor.ppv' });
  const ownPanes = await own.page.locator('.chartcol .pane-legend').count();
  check('pocket pivots: in a pane of its own to start with', ownPanes === 1, String(ownPanes));
  check('pocket pivots: no page errors in its own pane', own.errors.length === 0, own.errors.join(' | '));
  // Tall spikes (owner, 2026-12-21: zoomed out, one day of 1.1 Cr left every other bar a 1-3 px sliver):
  // with a day of 30 × the usual volume in view (the mocks'), the usual bar still stands a quarter of
  // the pane or more; shown whole, it would not.
  const ownShot = args.includes('--ppv-own-shot') ? args[args.indexOf('--ppv-own-shot') + 1] : null;
  if (ownShot) await own.page.screenshot({ path: ownShot });
  const clipped = await barShare(own.page);
  check('pocket pivots: a 30 × spike in view, the usual bar a third of the pane or more', clipped.share >= 0.33, JSON.stringify(clipped));
  // The bars stand on the pane's foot (owner, 2026-12-21: "anchor the volume columns at the bottom"), as the
  // chart's own volume does: no strip under them.
  check('pocket pivots: the bars stand on the pane\'s foot', clipped.foot >= 0 && clipped.foot <= 2, JSON.stringify(clipped));
  // Its marks (owner, 2026-12-21: "plot them below the candles"): the mock's spike day is a Bull Snort and an
  // HVE, a purple square and an amber diamond under its candle on the price chart, none in its own pane;
  // the pointer on one says what it is.
  const marks = await markPlaces(own.page);
  check('pocket pivots: the Bull Snort square under the candles on the price chart', marks.snort.price > 0 && marks.snort.pane === 0, JSON.stringify(marks));
  check('pocket pivots: the HVE diamond there too, none in its own pane', marks.hve.price > 0 && marks.hve.pane === 0, JSON.stringify(marks));
  check('pocket pivots: the square clear of what is over it', marks.under, JSON.stringify(marks));
  if (marks.at) {
    const near = { x: marks.at.x - 120, y: marks.at.y - 40, width: 360, height: 80 };
    const quiet = await own.page.screenshot({ clip: near });
    await own.page.mouse.move(marks.at.x, marks.at.y);
    await own.page.waitForTimeout(400);
    const pointed = await own.page.screenshot({ clip: near });
    check('pocket pivots: the pointer on the square says what it is', Buffer.compare(quiet, pointed) !== 0);
    const hoverShot = args.includes('--ppv-hover-shot') ? args[args.indexOf('--ppv-hover-shot') + 1] : null;
    if (hoverShot) await own.page.screenshot({ path: hoverShot, clip: { x: marks.at.x - 200, y: marks.at.y - 80, width: 400, height: 160 } });
    await own.page.mouse.move(5, 5);
  }
  await own.context.close();
  const whole = await shot({ studies: ppvWith({ spikes: 1 }) });
  const shown = await barShare(whole.page);
  check('pocket pivots: "Show whole", the spike sets the scale (the check above can fail)', shown.share < clipped.share / 2, JSON.stringify(shown));
  check('pocket pivots: "Show whole", the bars on the pane\'s foot too', shown.foot >= 0 && shown.foot <= 2, JSON.stringify(shown));
  await whole.context.close();
  const ownHidden = await shot({ studies: 'fx-tradoor.ppv', hidden: 'volume' });
  await ownHidden.context.close();
  check('pocket pivots: in its own pane, the chart\'s own volume is drawn', Buffer.compare(own.picture, ownHidden.picture) !== 0);
  // On the price chart's foot when asked.
  const band = await shot({ studies: BAND });
  const { page, errors } = band;
  const rows = await page.evaluate(() => ({
    main: [...document.querySelectorAll('.chartcol .legend:not(.pane-legend) .layer')].map((r) => r.textContent ?? ''),
    panes: [...document.querySelectorAll('.chartcol .pane-legend')].map((r) => r.textContent ?? ''),
  }));
  const row = rows.main.find((t) => /Pocket Pivot Volume/.test(t)) ?? '';
  check('pocket pivots: on the price chart, its legend row with the price pane\'s', row !== '', JSON.stringify(rows).slice(0, 200));
  check('pocket pivots: on the price chart, no pane of its own', rows.panes.length === 0, JSON.stringify(rows.panes).slice(0, 200));
  check('pocket pivots: the average\'s figure in it', /Volume MA/.test(row) || /\d/.test(row), row.slice(0, 120));
  const file = args.includes('--ppv-shot') ? args[args.indexOf('--ppv-shot') + 1] : null;
  if (file) await page.screenshot({ path: file });
  const bandMarks = await markPlaces(page);
  check('pocket pivots: on the price chart, its marks under the candles still', bandMarks.snort.price > 0 && bandMarks.hve.price > 0, JSON.stringify(bandMarks));
  check('pocket pivots: no page errors on the price chart', errors.length === 0, errors.join(' | '));
  await band.context.close();
  const hidden = await shot({ studies: BAND, hidden: 'volume' });
  await hidden.context.close();
  check('pocket pivots: on the price chart, the chart\'s own volume is not drawn under it as well', Buffer.compare(band.picture, hidden.picture) === 0);
}

/** Pixels of each colour (`#rrggbb`) over the price pane, nearly matched. */
async function pricePixels(page, colours) {
  const box = await page.locator('.chartcol .canvasbox').first().boundingBox();
  const paneTop = (await page.locator('.chartcol .pane-legend').count()) ? await page.locator('.chartcol .pane-legend').last().evaluate((e) => e.getBoundingClientRect().top - 3) : box.y + box.height;
  // The settings dialog, where open, out of the picture: its swatches are the colours looked for.
  await page.evaluate(() => document.querySelectorAll('.study-settings, .cpop').forEach((e) => (e.style.visibility = 'hidden')));
  const png = await page.screenshot({ clip: { x: box.x, y: box.y, width: box.width - 80, height: paneTop - box.y } });
  await page.evaluate(() => document.querySelectorAll('.study-settings, .cpop').forEach((e) => (e.style.visibility = '')));
  return page.evaluate(async ([b64, list]) => {
    const img = new Image();
    img.src = `data:image/png;base64,${b64}`;
    await img.decode();
    const c = document.createElement('canvas');
    [c.width, c.height] = [img.width, img.height];
    const g = c.getContext('2d');
    g.drawImage(img, 0, 0);
    const { data } = g.getImageData(0, 0, img.width, img.height);
    return list.map((hex) => {
      const rgb = parseInt(hex.slice(1), 16);
      let n = 0;
      for (let i = 0; i < data.length; i += 4) if (Math.abs(data[i] - (rgb >> 16)) + Math.abs(data[i + 1] - ((rgb >> 8) & 255)) + Math.abs(data[i + 2] - (rgb & 255)) < 16) n++;
      return n;
    });
  }, [png.toString('base64'), colours]);
}

/**
 * Pocket Pivot Volume's Style tab (owner, 2026-12-21: "I cannot understand which shape means what, because it's not shown in
 * the indicator settings"): each mark's shape, in its colour, and its name, with a tick and a colour, as TradingView's Style
 * tab; the five bar colours under them. Bull Snort given a colour of one's own there is drawn so under the candles, HVQ turned
 * off is gone, and both stay so after a reload. No mark rows in the Inputs tab. `--ppv-style-shot FILE` keeps a picture.
 */
async function ppvStyleTab(browser) {
  const PICK = '#00e676';
  const SNORT = '#b04dff';
  const { context, page, errors } = await open(browser, { ...CHART, studies: 'fx-tradoor.ppv', legendShut: false }, async () => null);
  await page.waitForTimeout(1500);
  const openStyle = async () => {
    await page.locator('.chartcol .legend .layer', { hasText: 'Pocket Pivot Volume' }).first().locator('button[aria-label="Settings"]').click({ timeout: 6000, force: true });
    await page.waitForSelector('.study-settings', { timeout: 6000 });
    await page.waitForTimeout(400);
    await page.locator('.study-settings [role=tab], .study-settings button', { hasText: /^Style$/ }).first().click({ timeout: 4000 });
    await page.waitForSelector('.study-settings .dmark', { timeout: 6000 });
  };
  const close = async () => {
    await page.locator('.study-settings button.primary', { hasText: 'Ok' }).click();
    await page.waitForTimeout(1500);
  };
  const row = (name) => page.locator(`.study-settings .dmark[data-mark="${name}"]`);
  await openStyle();
  const rows = await page.locator('.study-settings .dmark').evaluateAll((els) => els.map((e) => ({ name: e.dataset.mark, shape: e.dataset.shape ?? '', text: (e.querySelector('.dplot-name')?.textContent ?? '').trim(), on: e.querySelector('input[type=checkbox]')?.checked, colour: e.querySelector('.dshape')?.getAttribute('fill') })));
  const marks = rows.filter((r) => r.shape !== '');
  check('ppv style: seven marks, each its shape and name', marks.length === 7 && JSON.stringify(marks.map((r) => r.shape)) === JSON.stringify(['◆', '●', '▲', '▲', '■', '▼', '■']) && /HVE: highest volume ever/.test(marks[0].text) && /Bull Snort/.test(marks[4].text), JSON.stringify(marks.map((r) => `${r.shape} ${r.text}`)));
  check('ppv style: the five bar colours after them', rows.length === 12 && rows.slice(7).every((r) => r.shape === ''), JSON.stringify(rows.slice(7).map((r) => r.text)));
  check('ppv style: each in its own colour, on to start with', rows.every((r) => r.on) && new Set(marks.map((r) => r.colour)).size >= 5, JSON.stringify(rows.map((r) => r.colour)));
  const shot = args.includes('--ppv-style-shot') ? args[args.indexOf('--ppv-style-shot') + 1] : null;
  if (shot) await page.locator('.study-settings').screenshot({ path: shot });
  const [before] = await pricePixels(page, [SNORT]);
  // Bull Snort: a colour of one's own.
  await row('snortInk').locator('button.swatchbtn').click();
  await page.waitForSelector('.cpop .cp-sw', { timeout: 4000 });
  await page.locator('.cpop .cp-add').click();
  await page.locator('.cpop .cp-hex').fill(PICK);
  await page.locator('.cpop .cp-hex').press('Enter');
  await page.keyboard.press('Escape');
  await page.waitForTimeout(1500);
  const [snortAfter, picked] = await pricePixels(page, [SNORT, PICK]);
  check('ppv style: Bull Snort\'s new colour is drawn under the candles, its purple gone', before > 0 && snortAfter === 0 && picked > 0, JSON.stringify({ before, snortAfter, picked }));
  check('ppv style: its row offers the theme colour back', (await row('snortInk').locator('button', { hasText: '↺' }).count()) === 1);
  // HVQ: a colour of its own to find it by, then off.
  const HVQ = '#ff1493';
  await row('hvqInk').locator('button.swatchbtn').click();
  await page.waitForSelector('.cpop .cp-sw', { timeout: 4000 });
  await page.locator('.cpop .cp-add').click();
  await page.locator('.cpop .cp-hex').fill(HVQ);
  await page.locator('.cpop .cp-hex').press('Enter');
  await page.keyboard.press('Escape');
  await page.waitForTimeout(1500);
  const [hvqOn] = await pricePixels(page, [HVQ]);
  await row('hvqInk').locator('input[type=checkbox]').uncheck();
  await page.waitForTimeout(1500);
  const [hvqOff] = await pricePixels(page, [HVQ]);
  check('ppv style: HVQ turned off, its triangles are gone', hvqOn > 0 && hvqOff === 0, JSON.stringify({ hvqOn, hvqOff }));
  // The Inputs tab no longer has the old ticks.
  await page.locator('.study-settings button', { hasText: /^Inputs$/ }).first().click();
  await page.waitForTimeout(300);
  const inputs = (await page.locator('.study-settings .dbody').textContent()) ?? '';
  check('ppv style: no mark ticks left in Inputs', !/Bull Snort square|Mark lowest of quarter/.test(inputs) && !/HVE: highest volume ever/.test(inputs), inputs.slice(0, 200));
  await close();
  await page.reload();
  await page.waitForSelector('.tabs .panelbody', { timeout: 15_000 });
  await page.waitForTimeout(3000);
  const [snortKept, pickKept, hvqKept] = await pricePixels(page, [SNORT, PICK, HVQ]);
  check('ppv style: after a reload Bull Snort keeps its colour and HVQ stays off', snortKept === 0 && pickKept > 0 && hvqKept === 0, JSON.stringify({ snortKept, pickKept, hvqKept }));
  await openStyle();
  check('ppv style: after a reload the Style tab says so', !(await row('hvqInk').locator('input[type=checkbox]').isChecked()) && (await row('snortInk').locator('button', { hasText: '↺' }).count()) === 1);
  check('ppv style: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();
}

/**
 * The legend under the pointer (owner, 2026-12-19: "hovering the indicator names … the whole container keeps on
 * flickering"): figures that changed width moved the row's buttons and hover box out from under the pointer, and
 * the OHLC figures were built again with each bar. One pass along the row to let each figure reach its widest,
 * then the same pass again: every row's box the same throughout, and no element added or taken away.
 */
async function legendSteady(browser) {
  const studies = 'fx-tradoor.emaribbon,fx-tradoor.rsiribbon,fx-tradoor.trendstrength,fx-tradoor.rsindex';
  const { context, page, errors } = await open(browser, { ...CHART, studies, legendShut: false }, async () => null);
  await page.waitForTimeout(1500);
  const row = await page.evaluate(() => {
    const r = [...document.querySelectorAll('.chartcol .legend .layer')].find((x) => /RSI Ribbon/.test(x.textContent ?? ''));
    return r?.querySelector('.name')?.getBoundingClientRect().toJSON() ?? null;
  });
  const canvas = await page.locator('.canvasbox').first().boundingBox();
  check('legend: RSI Ribbon has a row', !!row && !!canvas);
  if (!row || !canvas) return context.close();
  const sweep = async (watch) => {
    const boxes = new Set();
    const pass = [...Array.from({ length: 24 }, (_, k) => [row.x + 2 + k * 3, row.y + row.height / 2]), ...Array.from({ length: 30 }, (_, k) => [canvas.x + 250 + k * 14, canvas.y + 330])];
    for (const [x, y] of pass) {
      await page.mouse.move(x, y);
      await page.waitForTimeout(25);
      if (watch) boxes.add(await page.evaluate(() => [...document.querySelectorAll('.chartcol .legend .layer, .chartcol .legend .line')].map((r) => { const b = r.getBoundingClientRect(); return `${Math.round(b.x)},${Math.round(b.y)},${Math.round(b.width)},${Math.round(b.height)}`; }).join('|')));
    }
    return boxes;
  };
  await sweep(false);
  await page.evaluate(() => {
    window.__churn = 0;
    const mo = new MutationObserver((ms) => { for (const m of ms) window.__churn += m.addedNodes.length + m.removedNodes.length; });
    for (const l of document.querySelectorAll('.chartcol .legend')) mo.observe(l, { childList: true, subtree: true });
  });
  const boxes = await sweep(true);
  const last = [...(await sweep(true))].at(-1);
  const churn = await page.evaluate(() => window.__churn);
  const values = await page.evaluate(() => [...document.querySelectorAll('.chartcol .legend .val')].map((v) => v.textContent).join(' '));
  check('legend: the figures follow the crosshair', /\d/.test(values), values.slice(0, 80));
  // A row may still widen for a figure longer than any before (a busy machine skips bars in the first passes),
  // never narrow, move or go back: the layouts in the order first seen, each no narrower than the last.
  const seen = [...boxes].map((b) => b.split('|').map((r) => r.split(',').map(Number)));
  const moved = seen.slice(1).flatMap((l, k) => l.flatMap((b, r) => { const a = seen[k][r]; return a && b[0] === a[0] && b[1] === a[1] && b[3] === a[3] && b[2] >= a[2] ? [] : [`${r}: ${a} → ${b}`]; }));
  check('legend: and settles, the last pass no narrower', !!last && last.split('|').every((r, k) => Number(r.split(',')[2]) >= seen.at(-1)[k][2]));
  check('legend: every row keeps its box as the crosshair moves, under the pointer too', moved.length === 0, `${boxes.size} layouts ${moved.slice(0, 6).join('; ')}`);
  check('legend: only text changes, no elements built again', churn <= 4, `${churn} nodes added or removed`);
  check('legend: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();
}

/**
 * The Screener's Export menu: a picture of the list, at twice its size, in the
 * theme's colours and named for the screen and day; the CSV, the same rows in
 * the same order with plain numbers; a list of 30 in two pictures.
 */
async function screenerExport(browser) {
  const { context, page, errors } = await open(browser, { type: 'screener', exchange: 'nse', screen: 'minervini' }, async () => null, { 'tradoor:export-handle': 'tradingwick_' });
  const take = async (item, count = 1) => {
    const files = [];
    const got = new Promise((resolve) => {
      page.on('download', function on(d) {
        files.push(d);
        if (files.length === count) {
          page.off('download', on);
          resolve();
        }
      });
    });
    await page.locator('.sc-exp').click({ timeout: 4000 });
    await page.locator('.sc-exp-menu button', { hasText: item }).click({ timeout: 4000 });
    await Promise.race([got, sleep(20_000)]);
    return Promise.all(files.map(async (d) => ({ name: d.suggestedFilename(), bytes: readFileSync(await d.path()) })));
  };
  // What the picture is: its size, and its colours at the corner and on the rule under the title.
  const look = (bytes) =>
    page.evaluate(async (b64) => {
      const img = new Image();
      img.src = `data:image/png;base64,${b64}`;
      await img.decode();
      const c = document.createElement('canvas');
      [c.width, c.height] = [img.width, img.height];
      const ctx = c.getContext('2d');
      ctx.drawImage(img, 0, 0);
      const px = (x, y) => [...ctx.getImageData(x, y, 1, 1).data.slice(0, 3)].join(',');
      const probe = document.createElement('span');
      document.body.append(probe);
      const css = (v) => {
        probe.style.color = `var(${v})`;
        const k = document.createElement('canvas').getContext('2d');
        k.fillStyle = getComputedStyle(probe).color;
        k.fillRect(0, 0, 1, 1);
        return [...k.getImageData(0, 0, 1, 1).data.slice(0, 3)].join(',');
      };
      // The 2px rule under the title spans the content: found down the column 200px in.
      let rule = null;
      for (let y = 240; y < 400 && rule === null; y++) if (px(200, y) === css('--text')) rule = y;
      return { w: img.width, h: img.height, corner: px(4, 4), surface: css('--surface'), rule };
    }, bytes.toString('base64'));
  // One stock's month made strong (+24.5%: past the 20% that tints fully), for its cell's tint to be found.
  const strong = exportAnswer(mockAnswer('/api/screens', new URLSearchParams()), 'minervini');
  strong.rows[6].ret1m = 24.5;
  await context.route('**/api/screens/export?**', (route) => route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(strong) }));
  const [png] = await take('Picture');
  check('export: a picture named for the screen and the day', /^minervini-trend-template-with-a-long-screen-name-2026-12-15\.png$/.test(png?.name ?? ''), png?.name);
  check('export: a PNG', png?.bytes.subarray(1, 4).toString() === 'PNG');
  const l = await look(png.bytes);
  check('export: drawn at 2× (1268 CSS pixels across) with 14 rows', l.w === 2536 && l.h > 1500 && l.h < 2000, JSON.stringify(l));
  check('export: the theme’s surface, the rule in its text colour', l.corner === l.surface && l.rule !== null, JSON.stringify(l));
  const [csv] = await take('CSV');
  const text = csv?.bytes.toString('utf8').replace(/^\uFEFF/, '') ?? '';
  const lines = text.trim().split('\r\n');
  // The strongest month in the list: its 1M cell tinted with up's colour, t = 1M / 20, 6% + t × 26% into the surface.
  const rows = lines.slice(1).map((x) => Number(x.split(',')[7]));
  const k = rows.indexOf(Math.max(...rows));
  const share = 6 + Math.min(1, rows[k] / 20) * 26;
  const tinted = await page.evaluate(
    async ([b64, row, pct]) => {
      const img = new Image();
      img.src = `data:image/png;base64,${b64}`;
      await img.decode();
      const c = document.createElement('canvas');
      [c.width, c.height] = [img.width, img.height];
      const ctx = c.getContext('2d');
      ctx.drawImage(img, 0, 0);
      const probe = document.createElement('span');
      document.body.append(probe);
      const css = (v) => {
        probe.style.color = v;
        const p = document.createElement('canvas').getContext('2d');
        p.fillStyle = getComputedStyle(probe).color;
        p.fillRect(0, 0, 1, 1);
        return [...p.getImageData(0, 0, 1, 1).data.slice(0, 3)];
      };
      const want = css(`color-mix(in oklab, var(--bull) ${pct}%, var(--surface))`);
      const surface = css('var(--surface)');
      // The row's band, a few pixels under its top (the table's rows start 225 CSS pixels down, 45 apart), across the picture.
      const y = Math.round((225.1 + 45 * row + 4) * 2);
      const line = ctx.getImageData(0, y, img.width, 1).data;
      let run = 0;
      let best = 0;
      for (let x = 0; x < img.width; x++) {
        const px = [line[x * 4], line[x * 4 + 1], line[x * 4 + 2]];
        run = px.every((v, i) => Math.abs(v - want[i]) <= 2) ? run + 1 : 0;
        best = Math.max(best, run);
      }
      return { want, surface, best };
    },
    [png.bytes.toString('base64'), k, share],
  );
  check('export: the strongest month’s 1M cell tinted with up’s colour (Stonky dark)', rows[k] >= 20 && tinted.best >= 80 && tinted.want[1] > tinted.surface[1] + 20, JSON.stringify({ oneMonth: rows[k], row: k, ...tinted }));

  check('export: a CSV named for the screen and the day', /^minervini-trend-template-with-a-long-screen-name-2026-12-15\.csv$/.test(csv?.name ?? ''), csv?.name);
  check('export: the CSV holds a head and the 14 rows, in the panel’s order', lines.length === 15 && lines[0].startsWith('#,Stock,Symbol,Price,Market cap (Rs cr),From ATH %') && lines[1].startsWith('1,Macpower CNC Machines,MACPOWER,1234.5,'), `${lines.length} ${lines[1]}`);
  check('export: the CSV’s numbers plain, the names with commas quoted', !/\d,\d\d,\d\d\d\.\d/.test(lines.slice(1).map((x) => x.split(',').slice(3, 5).join(';')).join('\n')) && lines.some((x) => x.includes('Mahindra & Mahindra')), lines[2]);
  // A list of 30: two pictures of 15.
  const base = mockAnswer('/api/screens', new URLSearchParams());
  const hits = Array.from({ length: 30 }, (_, i) => ({ ...base.screens[1].hits[i % 14], market: `index:S${i}_NS`, ticker: `S${i}` }));
  const big = { ...base, screens: [{ id: 'high52', group: 'Classic', name: '52-week high', about: 'At a new 52-week high', hits }] };
  await context.route('**/api/screens?**', (route) => route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(big) }));
  await context.route('**/api/screens/export?**', (route) => route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(exportAnswer(big, 'high52')) }));
  await page.locator('.sc .toolbar .iconbtn[data-tip="Refresh these figures"]').click();
  await page.waitForTimeout(1200);
  const pages = await take('Picture', 2);
  check('export: 30 stocks in two pictures, named by page', pages.map((p) => p.name).join(' ') === '52-week-high-2026-12-15-1-of-2.png 52-week-high-2026-12-15-2-of-2.png', pages.map((p) => p.name).join(' '));
  const sizes = await Promise.all(pages.map((p) => look(p.bytes)));
  check('export: each page the same width, 15 rows high', sizes.every((s) => s.w === 2536 && Math.abs(s.h - sizes[0].h) < 2), JSON.stringify(sizes));
  check('export: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();
}

/**
 * The info box's fields (components/InfoBoxSettings): from the gear on its
 * legend row, RVol and Sector turned off leave the box, the other rows stay,
 * the choice goes to the server with the workspace and is there after a
 * reload; Reset to default brings them back; every field off hides the box and
 * the legend row says so.
 */
async function infoBoxFields(browser) {
  const { context, page, sent, errors } = await open(browser, { ...CHART, legendShut: false }, async () => null);
  const infoRow = () => page.locator('.chartcol .legend .layer', { hasText: 'Info box' }).first();
  const rowsNow = () => page.evaluate(() => [...document.querySelectorAll('.chartcol .stock-info .si-row > span:first-child')].map((s) => s.textContent));
  const sectorNow = () => page.evaluate(() => document.querySelector('.chartcol .stock-info .si-class')?.textContent ?? null);
  const gear = async () => {
    await infoRow().hover();
    await infoRow().locator('button[aria-label="Settings"]').click({ timeout: 6000 });
    await page.waitForSelector('.info-settings', { timeout: 6000 });
  };
  const field = (key) => page.locator(`.info-settings .dplot[data-field="${key}"] input[type="checkbox"]`);
  await page.waitForSelector('.chartcol .stock-info .si-row', { timeout: 10_000 });
  const before = await rowsNow();
  const sectorBefore = await sectorNow();
  check('info box: shows RVol and the sector to begin with', before.includes('RVol') && !!sectorBefore && sectorBefore !== '—', `${before.join(', ')} · ${sectorBefore}`);
  await gear();
  // Its place: each one inside the price pane, clear of the legend, on its own side; kept over a reload below.
  const spot = () => page.evaluate(() => {
    const r = (q) => document.querySelector(q).getBoundingClientRect();
    const [i, c, l] = [r('.chartcol .stock-info'), r('.chartcol .canvasbox'), r('.chartcol .legend')];
    return { left: i.left - c.left, right: c.right - i.right, top: i.top - c.top, bottom: c.bottom - i.bottom, h: i.height, underLegend: i.top >= l.bottom - 2 };
  });
  const shotDir = args.includes('--info-shot') ? args[args.indexOf('--info-shot') + 1] : null;
  const seen = {};
  for (const at of ['tl', 'ml', 'bl', 'mr', 'br', 'tr']) {
    await page.locator('.info-settings .info-at select').selectOption(at);
    await page.waitForTimeout(350);
    seen[at] = await spot();
    if (shotDir) await page.screenshot({ path: `${shotDir}/info-${at}.png` });
  }
  const inside = Object.values(seen).every((s) => s.left >= 0 && s.right >= 0 && s.top >= 0 && s.bottom >= 20);
  const sides = ['tl', 'ml', 'bl'].every((k) => seen[k].left < 40) && ['tr', 'mr', 'br'].every((k) => seen[k].left > seen.tl.left + 200);
  check('info box: six places, each inside the chart and on its side', inside && sides && seen.tl.underLegend && seen.br.top >= seen.mr.top && seen.mr.top >= seen.tr.top && seen.bl.bottom < seen.tl.bottom + 1, JSON.stringify(seen));
  await page.locator('.info-settings .info-at select').selectOption('br');
  const listed = await page.locator('.info-settings .dplot[data-field]').count();
  check('info box: the settings list a box per field, every one ticked', listed === 22 && (await page.locator('.info-settings .dplot input:checked').count()) === 22, `${listed}`);
  check('info box: each field says what it is', (await page.locator('.info-settings .dplot label[data-tip]').count()) === 22);
  await field('RVol').uncheck();
  // By keyboard: the focus on Sector's box, Space unticks it.
  await field('sector').focus();
  await page.keyboard.press('Space');
  await page.waitForTimeout(300);
  const after = await rowsNow();
  check('info box: RVol leaves the box, the other rows stay', !after.includes('RVol') && after.length === before.length - 1 && before.filter((l) => l !== 'RVol').every((l, i) => after[i] === l), after.join(', '));
  check('info box: the sector line is left empty', (await sectorNow()) === '');
  await page.locator('.info-settings footer .dbtn.primary').click();
  await page.waitForTimeout(1500);
  const puts = sent['/api/workspaces/default'] ?? [];
  check('info box: the choice goes with the workspace', puts.some((b) => ['RVol', 'sector'].every((k) => b?.doc?.infoBox?.hidden?.includes(k))), `${puts.length} saves`);
  await page.reload();
  await page.waitForSelector('.chartcol .stock-info .si-row', { timeout: 15_000 });
  await page.waitForTimeout(1200);
  check('info box: its place kept over a reload', (await page.locator('.chartcol .stock-info').getAttribute('data-at')) === 'br' && puts.some((b) => b?.doc?.infoBox?.at === 'br'));
  const reloaded = await rowsNow();
  check('info box: after a reload RVol and the sector are still off', !reloaded.includes('RVol') && reloaded.length === after.length && (await sectorNow()) === '', reloaded.join(', '));
  await gear();
  check('info box: and their boxes still unticked', !(await field('RVol').isChecked()) && !(await field('sector').isChecked()) && (await field('RS').isChecked()));
  // A row moved up: the box follows.
  await page.locator('.info-settings .dplot[data-field="ATR"] button.up').click();
  await page.waitForTimeout(200);
  const moved = await rowsNow();
  check('info box: a row moved up moves in the box', moved.indexOf('ATR') === moved.indexOf('ADR') - 1, moved.join(', '));
  await page.locator('.info-settings footer .dbtn', { hasText: 'Reset to default' }).click();
  await page.waitForTimeout(300);
  check('info box: Reset to default brings them back, in the box’s own order', JSON.stringify(await rowsNow()) === JSON.stringify(before) && (await sectorNow()) === sectorBefore, (await rowsNow()).join(', '));
  // Every field off: no box, and the legend row says why.
  for (const box of await page.locator('.info-settings .dplot input[type="checkbox"]').all()) await box.uncheck();
  await page.waitForTimeout(300);
  check('info box: every field off hides the box', (await page.locator('.chartcol .stock-info').count()) === 0);
  check('info box: and its legend row says “(no fields)”', /\(no fields\)/.test(await infoRow().innerText()), await infoRow().innerText());
  // Escape is Cancel: back to the choice the settings opened with (RVol and Sector off), the reset undone too.
  await page.keyboard.press('Escape');
  await page.waitForTimeout(300);
  check('info box: Escape cancels, back to the choice it opened with', (await page.locator('.info-settings').count()) === 0 && JSON.stringify(await rowsNow()) === JSON.stringify(reloaded) && (await sectorNow()) === '', (await rowsNow()).join(', '));
  // Stock 360 follows the same choice: RVol and the sector off there too, and its Fields… opens the same settings.
  await page.locator('.tabs').first().locator('button.tb', { hasText: /^360$/ }).click();
  await page.waitForSelector('.s360 .s3-fact', { timeout: 10_000 });
  await page.waitForTimeout(800);
  const s360Facts = () => page.evaluate(() => [...document.querySelectorAll('.s360 .s3-fact > span:first-child')].map((s) => s.textContent));
  const s360Sector = () => page.evaluate(() => document.querySelector('.s360 .s3-title > .dim')?.textContent ?? '');
  let facts360 = await s360Facts();
  check('info box: Stock 360 leaves RVol out too, the other facts stay', !facts360.includes('RVol') && facts360.includes('RS') && facts360.includes('ATR'), facts360.join(', '));
  check('info box: and its sector line', !(await s360Sector()).includes('·'), await s360Sector());
  await page.locator('.s360 button.s3-fields').click();
  await page.waitForSelector('.info-settings', { timeout: 6000 });
  check('info box: Stock 360’s Fields… opens the same settings, RVol unticked', !(await field('RVol').isChecked()) && (await field('RS').isChecked()));
  await field('RVol').check();
  await page.waitForTimeout(300);
  facts360 = await s360Facts();
  check('info box: RVol ticked there comes back in Stock 360 and in the chart’s box', facts360.includes('RVol') && (await rowsNow()).includes('RVol'), facts360.join(', '));
  await page.keyboard.press('Escape');
  await page.waitForTimeout(300);
  check('info box: Escape there cancels in both', !(await s360Facts()).includes('RVol') && !(await rowsNow()).includes('RVol'));
  check('info box: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();
}

/**
 * An indicator's settings window while its boxes are ticked: watched at every
 * frame, it goes from how it was to how it is, never through a frame with
 * fewer rows than both, and no row is taken off and put back.
 */
async function settingsSteady(browser) {
  const win = '.study-settings';
  const lists = [
    'fx-tradoor.emaribbon,fx-tradoor.ppv',
    'fx-tradoor.trendstrength,fx-tradoor.dpz,fx-tradoor.rsiribbon,rsi:14',
    'supertrend:10:3,ichimoku:9:26:52,bb:20:2,keylevels,vwap,macd:12:26:9',
  ];
  const run = async (studies) => {
    const { context, page, errors } = await open(browser, { ...CHART, studies, legendShut: false }, async () => null);
    await page.waitForTimeout(1500);
    await page.evaluate(() => {
      window.watchWindow = (sel) => {
        const box = document.querySelector(sel);
        const seen = [];
        let gone = 0;
        const mark = () => {
          const r = box.getBoundingClientRect();
          seen.push({ rows: box.querySelectorAll('.dbody input, .dbody select, .dbody .dhead').length, h: Math.round(r.height), y: box.querySelector('.dbody').scrollTop, on: box.isConnected, fade: getComputedStyle(box).opacity });
        };
        const o = new MutationObserver((l) => {
          for (const m of l) for (const n of m.removedNodes) if (n.nodeType === 1 && (n.matches('.drow, .dplot, .dplot-group, .dhead, .dcheck, .dbits') || n.querySelector('.drow, .dplot'))) gone++;
        });
        o.observe(box, { childList: true, subtree: true });
        let on = true;
        const tick = () => { if (on) { mark(); requestAnimationFrame(tick); } };
        tick();
        window.watched = () => { on = false; o.disconnect(); mark(); return { seen, gone }; };
      };
    });
    const names = await page.locator('.chartcol .legend .layer:has(button[aria-label="Settings"])').evaluateAll((l) => l.map((e) => e.textContent.trim().slice(0, 24)));
    let ticked = 0;
    const bad = [];
    for (let k = 0; k < names.length; k++) {
      await page.locator('.chartcol .legend .layer:has(button[aria-label="Settings"])').nth(k).locator('button[aria-label="Settings"]').click({ timeout: 6000 });
      await page.waitForSelector(`${win} .dbody`);
      await page.waitForTimeout(300);
      for (const tab of ['Inputs', 'Style']) {
        const t = page.locator(`${win} [role=tab]`, { hasText: tab });
        if (!(await t.count())) continue;
        await t.click();
        await page.waitForTimeout(100);
        const boxes = page.locator(`${win} .dbody input[type=checkbox]:not(:disabled)`);
        const n = await boxes.count();
        for (let i = 0; i < n; i++) {
          await boxes.nth(i).scrollIntoViewIfNeeded();
          for (let turn = 0; turn < 2; turn++) {
            await page.evaluate((q) => window.watchWindow(q), win);
            await boxes.nth(i).click();
            await page.waitForTimeout(180);
            const { seen, gone } = await page.evaluate(() => window.watched());
            const [a, b] = [seen[0], seen.at(-1)];
            const least = (f) => Math.min(...seen.map((s) => s[f]));
            ticked++;
            if (gone > Math.max(0, a.rows - b.rows) || least('rows') < Math.min(a.rows, b.rows) || least('h') < Math.min(a.h, b.h) - 1 || a.y !== b.y || seen.some((s) => !s.on || s.fade !== '1'))
              bad.push(`${names[k]} ${tab} ${i}: rows ${a.rows}>${least('rows')}>${b.rows}, height ${a.h}>${least('h')}>${b.h}, gone ${gone}, scroll ${a.y}>${b.y}`);
          }
        }
      }
      await page.locator(`${win} footer .dbtn.primary`).click();
      await page.waitForTimeout(150);
    }
    check(`settings steady: ${names.length} indicators, a box ticked ${ticked} times, no flicker`, names.length >= 5 && ticked > 40 && bad.length === 0, bad.slice(0, 40).join(' | ') || names.join(', '));
    check('settings steady: no page errors', errors.length === 0, errors.join(' | '));
    await context.close();
  };
  await Promise.all(lists.map(run));
}


/**
 * The indicator settings window (owner, 2026-12-22: "we need to be able to freely drag and move the modal", "click anywhere
 * on the workspace and the modal closes itself", values after the indicator names on and off), with a mouse at 700 px and
 * 1500 px and a finger on a phone.
 */
async function settingsWindows(browser) {
  const win = '.study-settings';
  for (const width of [1500, 700]) {
    const at = `settings window ${width}`;
    const store = drawingStore();
    const { context, page, errors } = await open(browser, { ...CHART, studies: 'fx-tradoor.emaribbon,rsi:14', legendShut: false }, async (path, body) => store.answer(path, body), undefined, store.before);
    await page.setViewportSize({ width, height: 900 });
    await page.waitForTimeout(1500);
    const row = (name) => page.locator('.chartcol .legend .layer', { hasText: name }).first();
    const gear = async (name) => {
      await row(name).locator('button[aria-label="Settings"]').click({ timeout: 6000 });
      await page.waitForSelector(`${win} .dbody .drow`, { timeout: 6000 });
      await page.waitForTimeout(300);
    };
    const tab = (name) => page.locator(`${win} [role=tab]`, { hasText: name }).click();
    const rect = () => page.locator(win).evaluate((e) => e.getBoundingClientRect().toJSON());
    const open_ = () => page.locator(win).count();
    const panel = () => page.evaluate(() => JSON.parse(localStorage.getItem('tradoor:workspace') ?? '{}').panels?.['p-flow'] ?? {});
    // The window is over part of the chart: a press on bare chart, at the left under the legend.
    const chart = await page.locator('.chartcol .canvasbox').first().boundingBox();
    const bare = async () => {
      const r = await rect();
      return r.left > chart.x + 60 ? [chart.x + 30, chart.y + chart.height * 0.6] : [chart.x + chart.width / 2, r.top > 460 ? r.top - 30 : r.bottom + 15];
    };
    const drag = async (dx, dy) => {
      const r = await rect();
      const [x, y] = [r.left + 150, r.top + 20];
      await page.mouse.move(x, y);
      await page.mouse.down();
      await page.mouse.move(x + dx / 2, y + dy / 2, { steps: 4 });
      await page.mouse.move(x + dx, y + dy, { steps: 4 });
      await page.mouse.up();
      return rect();
    };

    await gear('EMA Ribbon');
    // One grid: every control's left edge, each tab.
    const edges = (sel) => page.evaluate((q) => [...document.querySelectorAll(q)].map((e) => { const r = e.getBoundingClientRect(); return [r.left, r.width, r.height].map((v) => Math.round(v * 10) / 10); }), sel);
    const spread = (list, i) => Math.max(...list.map((v) => v[i])) - Math.min(...list.map((v) => v[i]));
    const fields = await edges(`${win} .dctl > .dinput`);
    const controls = await edges(`${win} .dctl > :first-child`);
    check(`${at}: Inputs — controls start in one column`, controls.length > 5 && spread(controls, 0) <= 1, JSON.stringify([controls.length, spread(controls, 0)]));
    check(`${at}: Inputs — fields of one width and height`, spread(fields, 1) <= 1 && spread(fields, 2) <= 1, JSON.stringify(fields[0]));
    check(`${at}: Inputs — under headings`, (await page.locator(`${win} .dhead`).allTextContents()).join() === 'Timeframe,EMA lengths,Smoothing,Visibility,Colours');
    const inputEdge = controls[0][0];
    await tab('Style');
    const picks = await edges(`${win} .dpicks > :first-child`);
    check(`${at}: Style — controls start in the same column`, picks.length > 5 && spread(picks, 0) <= 1 && Math.abs(picks[0][0] - inputEdge) <= 1, JSON.stringify([picks.length, picks[0]?.[0], inputEdge]));
    const one = await page.locator(`${win} .dplot-group[data-plot="p0"]`).evaluate((e) => ({ h: e.offsetHeight, tops: new Set([...e.querySelectorAll('.dpicks > *')].map((x) => Math.round(x.getBoundingClientRect().top))).size, n: e.querySelectorAll('.dpicks > *').length }));
    check(`${at}: Style — a plot's colour, thickness, line style and type on one line`, one.n === 4 && one.tops === 1 && one.h < 40, JSON.stringify(one));
    const wide = await page.locator(`${win} .dbody`).evaluate((e) => e.scrollWidth - e.clientWidth);
    check(`${at}: nothing wider than the window`, wide <= 0, `${wide}`);

    // Dragged: both axes, one height.
    const r0 = await rect();
    const r1 = await drag(-90, 110);
    const r2 = await drag(-60, -160);
    check(`${at}: dragged both ways`, Math.abs(r1.left - r0.left + 90) <= 1 && Math.abs(r1.top - r0.top - 110) <= 1 && Math.abs(r2.left - r1.left + 60) <= 1 && Math.abs(r2.top - Math.max(0, r1.top - 160)) <= 1, JSON.stringify([r0, r1, r2].map((r) => [r.left, r.top])));
    check(`${at}: as tall wherever it stands`, r0.height === r1.height && r1.height === r2.height, `${r0.height} ${r1.height} ${r2.height}`);
    const low = await drag(width, 900);
    check(`${at}: its header kept in reach`, low.top <= 860 && low.left <= width - 80, JSON.stringify([low.left, low.top]));
    await page.setViewportSize({ width: width - 60, height: 700 });
    await page.waitForTimeout(300);
    const small = await rect();
    check(`${at}: and after the browser's window shrinks`, small.top <= 660 && small.right <= width - 60, JSON.stringify([small.left, small.top]));
    await page.setViewportSize({ width, height: 900 });
    await page.keyboard.press('Escape');
    check(`${at}: Esc closes it`, (await open_()) === 0);

    // The colour picker's own presses leave it open; a press outside keeps the colour, and does nothing else.
    await gear('EMA Ribbon');
    await tab('Style');
    await page.locator(`${win} .dplot-group[data-plot="p0"] button.swatchbtn`).click();
    await page.waitForSelector('.cpop .cp-sw');
    await page.locator('.cpop .cp-sw[data-i="10"]').click();
    await page.waitForTimeout(200);
    check(`${at}: a press in the colour picker leaves it open`, (await open_()) === 1);
    await page.keyboard.press('Escape');
    await page.keyboard.press('Escape');
    check(`${at}: Esc undoes the colour`, (await open_()) === 0 && !Object.keys((await panel()).studyStyles ?? {}).some((k) => k.endsWith('/p0')));
    await gear('EMA Ribbon');
    await tab('Style');
    await page.locator(`${win} .dplot-group[data-plot="p0"] select.dwidth`).selectOption('3');
    // With the horizontal line armed, the press would draw one.
    await page.evaluate(() => document.activeElement?.blur());
    await page.keyboard.press('Alt+KeyH');
    const [bx, by] = await bare();
    await page.mouse.move(bx, by);
    await page.mouse.down();
    await page.mouse.move(bx + 12, by - 40, { steps: 5 });
    await page.mouse.up();
    await page.waitForTimeout(1200);
    const kept = Object.entries((await panel()).studyStyles ?? {}).find(([k]) => k.endsWith('/p0'));
    check(`${at}: a press on the chart closes it and keeps the change`, (await open_()) === 0 && kept?.[1] === ',3,', JSON.stringify(kept));
    check(`${at}: that press draws nothing`, store.list.length === 0, JSON.stringify(store.list));
    await page.mouse.click(bx, by);
    await page.waitForTimeout(700);
    check(`${at}: the next one does (the tool was armed)`, store.list.length === 1, JSON.stringify(store.list.map((d) => d.kind)));

    // Typed and left with a press outside: kept too.
    await gear('RSI 14');
    await page.locator(`${win} .drow input.num`).first().fill('21');
    const viewBefore = JSON.stringify((await panel()).view ?? null);
    const [px, py] = await bare();
    await page.mouse.move(px, py);
    await page.mouse.down();
    await page.mouse.move(px + 40, py - 30, { steps: 5 });
    await page.mouse.up();
    await page.waitForTimeout(1200);
    check(`${at}: a length typed is kept by a press outside`, (await open_()) === 0 && ((await panel()).studies ?? '').includes('rsi:21'), (await panel()).studies);
    check(`${at}: dragging on from that press does not move the chart`, JSON.stringify((await panel()).view ?? null) === viewBefore, viewBefore);

    // Values after the names: one indicator's, then every one's.
    const vals = (name) => row(name).locator('.val').count();
    check(`${at}: values shown to start with`, (await vals('EMA Ribbon')) > 0 && (await vals('RSI')) > 0);
    await gear('EMA Ribbon');
    await tab('Style');
    await page.locator(`${win} input[aria-label="Values in status line"]`).uncheck();
    await page.mouse.click(...(await bare()));
    await page.waitForTimeout(600);
    const width0 = await row('EMA Ribbon').evaluate((e) => e.offsetWidth);
    await row('EMA Ribbon').hover();
    await page.waitForTimeout(300);
    check(`${at}: EMA Ribbon's values off, RSI's stay, hovering brings none back`, (await vals('EMA Ribbon')) === 0 && (await vals('RSI')) > 0 && (await row('EMA Ribbon').evaluate((e) => e.offsetWidth)) === width0);
    // RSI's length after its name.
    await gear('RSI 21');
    await tab('Style');
    await page.locator(`${win} input[aria-label="Inputs in status line"]`).uncheck();
    await page.locator(`${win} footer .primary`).click();
    check(`${at}: RSI's name without its length`, (await row('RSI').locator('.name').innerText()).trim() === 'RSI');
    const menu = async (label) => {
      await page.mouse.click(chart.x + 60, chart.y + chart.height * 0.5, { button: 'right' });
      await page.locator('.menu button', { hasText: label }).click({ timeout: 4000 });
      await page.waitForTimeout(1200);
    };
    await menu('Indicator values');
    check(`${at}: the chart's menu hides every indicator's values`, (await page.locator('.chartcol .legend .layer .val').count()) === 0 && (await page.locator('.chartcol .legend .ohlc').innerText()).length > 5);
    await page.reload();
    // (At 700 px the page comes back as a phone's, without the tabs.)
    await page.waitForSelector('.chartcol .legend .layer', { timeout: 15_000 });
    await page.waitForTimeout(3000);
    check(`${at}: still hidden after a reload`, (await row('EMA Ribbon').count()) === 1 && (await page.locator('.chartcol .legend .layer .val').count()) === 0);
    await menu('Indicator values');
    check(`${at}: shown again, but for the one turned off by itself`, (await vals('RSI')) > 0 && (await vals('EMA Ribbon')) === 0);
    check(`${at}: no page errors`, errors.length === 0, errors.join(' | '));
    await context.close();
  }
  // A drawing's settings: the same window. A press outside saves it.
  {
    const store = drawingStore();
    const { context, page, sent, errors } = await open(browser, { type: 'chart' }, async (path, body) => store.answer(path, body), undefined, store.before);
    const box = await page.locator('.chartcol .canvasbox').first().boundingBox();
    const [x, y] = [box.x + box.width * 0.3, box.y + box.height * 0.6];
    await page.mouse.click(box.x + 30, box.y + box.height - 60);
    await page.keyboard.press('Alt+KeyJ');
    await page.mouse.click(x, y);
    await page.waitForTimeout(600);
    const settings = async () => {
      await page.mouse.dblclick(x + 120, y);
      await page.waitForSelector('.dsettings', { timeout: 4000 });
      // Come in, and still.
      await page.waitForTimeout(200);
    };
    await settings();
    const head = page.locator('.dsettings > header');
    const a = await head.boundingBox();
    await page.mouse.move(a.x + 60, a.y + 10);
    await page.mouse.down();
    await page.mouse.move(a.x - 40, a.y + 210, { steps: 6 });
    await page.mouse.up();
    const b = await head.boundingBox();
    check('settings window: a drawing’s dragged both ways', Math.abs(b.x - a.x + 100) <= 1 && Math.abs(b.y - a.y - 200) <= 1, JSON.stringify([a, b]));
    await page.locator('.dsettings [role="tab"]', { hasText: 'Text' }).click();
    await page.locator('.dsettings textarea').fill('Kept');
    await page.mouse.click(box.x + 60, box.y + box.height * 0.8);
    await page.waitForTimeout(700);
    check('settings window: a drawing’s closed and saved by a press outside', (await page.locator('.dsettings').count()) === 0 && store.list[0]?.label === 'Kept', JSON.stringify(store.list[0]?.label));
    const saves = () => sent[`/api/drawings/${store.list[0].id}`]?.length ?? 0;
    const n = saves();
    await settings();
    await page.mouse.click(box.x + 60, box.y + box.height * 0.8);
    await page.waitForTimeout(500);
    check('settings window: with nothing changed, nothing saved', (await page.locator('.dsettings').count()) === 0 && saves() === n && store.list.length === 1, `${n} ${saves()}`);
    check('settings window: no page errors with a drawing’s', errors.length === 0, errors.join(' | '));
    await context.close();
  }
  // A phone: a finger drags it both ways, and a tap on the chart closes it.
  {
    const context = await browser.newContext({ viewport: { width: 390, height: 800 }, hasTouch: true, isMobile: true });
    await mockRoutes(context, BASE);
    await context.addInitScript((d) => localStorage.setItem('tradoor:workspace', JSON.stringify(d)), workspace({ ...CHART, legendShut: false, studies: 'rsi:14' }));
    const page = await context.newPage();
    await page.goto(BASE);
    await page.waitForSelector('.chartcol .legend .layer', { timeout: 15_000 });
    await page.waitForTimeout(2000);
    await page.locator('.chartcol .legend .layer', { hasText: 'Vol' }).first().locator('button[aria-label="Settings"]').tap();
    await page.waitForSelector(win);
    await page.waitForTimeout(500);
    const box = () => page.locator(`${win} > header`).boundingBox();
    const a = await box();
    const cdp = await context.newCDPSession(page);
    const touch = (type, x, y) => cdp.send('Input.dispatchTouchEvent', { type, touchPoints: type === 'touchEnd' ? [] : [{ x, y }] });
    await touch('touchStart', a.x + 60, a.y + 15);
    for (let i = 1; i <= 6; i++) await touch('touchMove', a.x + 60 - i * 5, a.y + 15 - i * 20);
    await touch('touchEnd');
    const b = await box();
    check('settings window: a finger drags it both ways', Math.abs(b.x - a.x + 30) <= 2 && Math.abs(b.y - a.y + 120) <= 2, JSON.stringify([a, b]));
    await page.touchscreen.tap(100, Math.max(60, b.y - 60));
    await page.waitForTimeout(400);
    check('settings window: a tap outside closes it', (await page.locator(win).count()) === 0);
    await context.close();
  }
}

/** A note picked and double-clicked (owner, 2026-12-25): its strip and its settings beside it, its words ready to be typed. */
async function noteSettings(browser) {
  const dir = args.includes('--note-shot') ? args[args.indexOf('--note-shot') + 1] : null;
  const store = drawingStore();
  const { context, page, errors } = await open(browser, { ...CHART }, async (path, body) => store.answer(path, body), undefined, store.before);
  const box = await page.locator('.chartcol .canvasbox').first().boundingBox();
  const strip = page.locator('.dtoolbar');
  const panel = page.locator('.dsettings');
  for (const [name, fx, fy] of [['middle', 0.35, 0.6], ['right', 0.86, 0.75], ['top', 0.5, 0.06]]) {
    const [x, y] = [box.x + box.width * fx, box.y + box.height * fy];
    await page.keyboard.press('Alt+KeyN');
    await page.mouse.click(x, y);
    await page.locator('textarea.ct-type').waitFor({ timeout: 4000 });
    await page.keyboard.type('Breaking out');
    await page.keyboard.press('Escape');
    await page.waitForTimeout(700);
    await page.mouse.click(x + 25, y - 8);
    await strip.waitFor({ timeout: 4000 });
    await page.waitForTimeout(250);
    const s = await strip.boundingBox();
    const off = Math.max(0, y - 20 - (s.y + s.height), s.y - y);
    check(`note settings: ${name}: its strip is beside it, whole`, off < 45 && Math.abs(s.x + s.width / 2 - (x + 40)) < 190 && s.x >= box.x && s.x + s.width <= box.x + box.width && s.y >= box.y, JSON.stringify({ s, x, y }));
    if (dir) await page.screenshot({ path: `${dir}/note-${name}-strip.png` });
    await page.mouse.dblclick(x + 25, y - 8);
    await panel.waitFor({ timeout: 4000 });
    await page.waitForTimeout(250);
    const p = await panel.boundingBox();
    const apart = p.x > x ? p.x - x : x - (p.x + p.width);
    check(`note settings: ${name}: a double click opens its settings beside it`, apart >= 0 && apart < 220 && (await page.locator('textarea.ct-type').count()) === 0, JSON.stringify({ p, x, y }));
    check(`note settings: ${name}: the caret is in its words`, await panel.locator('textarea').first().evaluate((el) => el === document.activeElement && el.selectionStart === el.value.length && el.value === 'Breaking out'));
    if (dir) await page.screenshot({ path: `${dir}/note-${name}.png` });
    await page.keyboard.type(' now');
    await panel.locator('footer .dbtn.primary').click();
    await page.waitForTimeout(500);
  }
  check('note settings: what was typed there is kept', store.list.every((d) => d.label === 'Breaking out now'), JSON.stringify(store.list.map((d) => d.label)));
  check('note settings: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();
}

/** Market Breadth's charts (owner, 2026-12-25): six, even; pointed at, the day and its figures on all; dragged, back in time. */
async function breadthCharts(browser) {
  const dir = args.includes('--breadth-shot') ? args[args.indexOf('--breadth-shot') + 1] : null;
  // 300 made-up sessions, so that there is a past to go back to.
  const wave = (i, mid, by, slow) => Math.round(mid + by * Math.sin(i / slow) + (by / 4) * Math.sin(i * 2.3));
  const today = Math.floor(MOCK_NOW / 86_400_000);
  const days = Array.from({ length: 420 }, (_, k) => today - 419 + k).filter((d) => ![2, 3].includes(d % 7)).map((day, i) => {
    const advancing = wave(i, 950, 420, 4);
    return { day, stocks: 1900, advancing, declining: 1900 - advancing, up4: 60, down4: 40, up25q: 90, down25q: 60, up13x34: 80, down13x34: 70, above20: wave(i, 950, 600, 9), of20: 1900, above50: wave(i, 900, 500, 17), of50: 1880, above200: wave(i, 880, 350, 40), of200: 1800, highs: Math.max(0, wave(i, 45, 50, 11)), lows: Math.max(0, wave(i, 30, 45, 13)), near_high: wave(i, 600, 260, 21), near_low: wave(i + 30, 560, 250, 21), of52: 1700 };
  });
  const { context, page, errors } = await open(browser, { type: 'breadth', exchange: 'nse' }, async () => null, {}, async (c) => {
    await c.route('**/api/breadth**', (route) => route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify({ exchange: 'NSE', days }) }));
  });
  await page.locator('.bc-card').first().waitFor({ timeout: 10_000 });
  const across = async (width) => {
    await page.locator('.bc-wrap').evaluate((e, w) => (e.style.width = w), width);
    await page.waitForTimeout(250);
    const at = await page.locator('.bc-card').evaluateAll((l) => l.map((e) => Math.round(e.getBoundingClientRect().top)));
    return [at.length, new Set(at).size];
  };
  const rows = [await across('1300px'), await across('800px'), await across('380px')];
  await across('');
  check('breadth: six charts, in even rows at every width', JSON.stringify(rows) === '[[6,1],[6,2],[6,3]]', JSON.stringify(rows));
  await page.setViewportSize({ width: 900, height: 800 });
  const plots = page.locator('.bc-plot');
  const heads = () => page.locator('.bc-head b').allInnerTexts();
  const newest = await heads();
  const b = await plots.nth(0).boundingBox();
  await page.mouse.move(b.x + b.width * 0.3, b.y + b.height / 2);
  await page.waitForTimeout(150);
  const then = await heads();
  const dates = await page.locator('.bc-date').allInnerTexts();
  check('breadth: pointed at, all six say the same day and its figures', dates.length === 6 && new Set(dates).size === 1 && /\d/.test(dates[0]) && then.filter((v, i) => v !== newest[i]).length >= 4, JSON.stringify({ dates, newest, then }));
  check('breadth: a crosshair, as on the chart', (await plots.nth(0).evaluate((e) => getComputedStyle(e).cursor)) === 'crosshair');
  if (dir) await page.screenshot({ path: `${dir}/breadth-hover.png` });
  await page.mouse.down();
  await page.mouse.move(b.x + b.width * 0.8, b.y + b.height / 2, { steps: 6 });
  const held = await plots.nth(0).evaluate((e) => getComputedStyle(e).cursor);
  await page.mouse.up();
  const button = page.locator('.bc-back');
  const can = (await button.count()) === 1;
  check('breadth: dragged, it goes back in time, with a way back', can && held === 'grabbing', `${can} ${held}`);
  if (dir) await page.screenshot({ path: `${dir}/breadth-back.png` });
  if (can) await button.click();
  await page.mouse.move(5, 790);
  await page.waitForTimeout(200);
  check('breadth: and back to the newest day', JSON.stringify(await heads()) === JSON.stringify(newest) && (await button.count()) === 0);
  check('breadth: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();
}

/** The rail (owner, 2026-12-25: "more UI/UX friendly, clear icons"): its lists, the one bin, and nothing cut off in a low window. */
async function railFlow(browser) {
  const dir = args.includes('--rail-shot') ? args[args.indexOf('--rail-shot') + 1] : null;
  const store = drawingStore();
  const { context, page, errors } = await open(browser, { ...CHART }, async (path, body) => store.answer(path, body), undefined, store.before);
  const box = await page.locator('.chartcol .canvasbox').first().boundingBox();
  // Shut, a list's picture fades a moment, its keys and clicks gone already: `:not([data-leaving])` is one still open.
  const list = page.locator('.rflyout:not([data-leaving])');
  await page.waitForTimeout(1200);
  await page.locator('[aria-label="Every tool in Fibonacci, Gann and pitchforks"]').click();
  await list.waitFor({ timeout: 4000 });
  check('rail: fib, Gann and pitchforks in one list', (await list.locator('.cap').allInnerTexts()).join().toLowerCase() === 'fibonacci,gann,pitchforks' && (await list.locator('.rrow').count()) === 11);
  await page.keyboard.press('Escape');
  await page.mouse.click(box.x + 60, box.y + box.height - 90);
  check('rail: closed by a press elsewhere', (await list.count()) === 0);
  // A right click on a tool opens its list too.
  await page.locator('.rail .rgroup').first().locator('button').first().click({ button: 'right' });
  await list.waitFor({ timeout: 4000 });
  await list.locator('.rrow > button:first-child', { hasText: /^Horizontal level/ }).click();
  await page.mouse.click(box.x + 300, box.y + 300);
  await page.waitForTimeout(600);
  await page.keyboard.press('Alt+KeyT');
  await page.mouse.click(box.x + 200, box.y + 500);
  await page.mouse.click(box.x + 420, box.y + 420);
  await page.waitForTimeout(700);
  check('rail: two drawn, counted on the object tree', store.list.length === 2 && (await page.locator('.rail .count').innerText()) === '2', `${store.list.length}`);
  const bin = page.locator('.rail .rgroup').last().locator('button').first();
  if ((await page.locator('.dtoolbar').count()) === 0) await page.mouse.click(box.x + 310, box.y + 460);
  await page.waitForTimeout(400);
  await bin.click();
  await page.waitForTimeout(600);
  const left = () => page.locator('.rail .count').innerText();
  check('rail: the bin deletes the one picked', (await left()) === '1' && (await list.count()) === 0, await left());
  await bin.click();
  await list.waitFor({ timeout: 4000 });
  check('rail: with none picked it asks, and deletes nothing yet', (await left()) === '1' && (await list.locator('button').first().isDisabled()));
  if (dir) await page.screenshot({ path: `${dir}/rail-bin.png` });
  await list.locator('button', { hasText: 'Remove all 1' }).click();
  await page.waitForTimeout(900);
  const ask = page.locator('.dialog button', { hasText: /remove|delete|clear/i });
  if (await ask.count()) await ask.first().click();
  await page.waitForTimeout(500);
  check('rail: all removed', (await page.locator('.rail .count').count()) === 0);
  await page.setViewportSize({ width: 1300, height: 800 });
  await page.waitForTimeout(400);
  const fits = await page.evaluate(() => [document.querySelector('.rail').scrollHeight, document.querySelector('.rail').clientHeight]);
  check('rail: all of it seen in a window 800 high', fits[0] <= fits[1] + 2, fits.join());
  check('rail: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();
}

/** The drawings a flow's server keeps: listed, created and changed as the server does. */
function drawingStore() {
  const list = [];
  return {
    list,
    before: (context) =>
      context.route('**/api/drawings?**', (route) =>
        route.request().method() === 'GET' ? route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify({ count: list.length, drawings: list }) }) : route.fallback(),
      ),
    answer: (path, body) => {
      if (path === '/api/drawings') {
        const d = { id: list.length + 1, market: MOCK_STOCK, timeframe: '1d', label: null, style: {}, createdAt: Date.now(), ...body };
        list.push(d);
        return { body: { drawing: d } };
      }
      const m = /^\/api\/drawings\/(\d+)$/.exec(path);
      const d = m && list.find((x) => x.id === Number(m[1]));
      if (!d) return null;
      Object.assign(d, body?.points ? { points: body.points } : {}, body && 'label' in body ? { label: body.label } : {}, body?.style ? { style: body.style } : {});
      return { body: { drawing: d } };
    },
  };
}

// ---------------------------------------------------------------- arrows, and the BUY and SELL buttons

async function arrowTools(browser) {
  const dir = args.includes('--arrows-shot') ? args[args.indexOf('--arrows-shot') + 1] : null;
  const store = drawingStore();
  // A chart as a new one is: nothing said of the buttons.
  const { context, page, errors } = await open(browser, { ...CHART, buySell: undefined }, async (path, body) => store.answer(path, body), undefined, store.before);
  const box = await page.locator('.chartcol .canvasbox').first().boundingBox();
  await page.waitForTimeout(800);
  check('arrows: no BUY and SELL buttons until asked for', (await page.locator('.ct-quick').count()) === 0);
  const pick = async (name) => {
    await page.locator('[aria-label="Every tool in Arrows"]').click();
    await page.locator('.rflyout .rrow > button:first-child', { hasText: new RegExp(`^${name}`) }).first().click();
  };
  const drag = async (x0, y0, x1, y1) => {
    await page.mouse.move(box.x + x0, box.y + y0);
    await page.mouse.down();
    await page.mouse.move(box.x + x1, box.y + y1, { steps: 10 });
    await page.mouse.up();
    await page.waitForTimeout(700);
  };
  await pick('Arrow marker');
  await drag(120, 760, 560, 480);
  const marker = store.list.find((d) => d.kind === 'marker');
  check('arrows: the arrow marker is dragged from its tail to its tip', marker?.points.length === 2 && marker.points[1].price > marker.points[0].price, JSON.stringify(marker));
  await page.mouse.click(box.x + 440, box.y + 575);
  await page.waitForTimeout(500);
  check('arrows: its strip has no thickness: its length sets it', (await page.locator('.dtoolbar').count()) === 1 && (await page.locator('.dtoolbar select').count()) === 0);
  // Written on: a double click on its body, off its middle line.
  await page.mouse.dblclick(box.x + 440, box.y + 575);
  await page.waitForSelector('.dsettings textarea', { timeout: 4000 });
  await page.locator('.dsettings textarea').fill('Breakout zone');
  await page.locator('.dsettings footer .dbtn.primary').click();
  await page.waitForTimeout(700);
  const written = store.list.find((d) => d.kind === 'marker');
  check('arrows: a double click on it opens where its words are typed', written?.label === 'Breakout zone', JSON.stringify(written?.label));
  check('arrows: written on, its strip has the words’ colour too', (await page.locator('.dtoolbar [aria-label^="Text colour"], .dtoolbar [data-tip^="Text colour"]').count()) > 0);
  // A thin one, as a trendline, its head where the drag ends: leftwards too.
  await pick('Arrow');
  await drag(900, 300, 620, 420);
  const thin = store.list.find((d) => d.kind === 'trendline');
  check('arrows: the arrow is a trendline with a head at its end', thin?.style.rightArrow === true && !thin.style.leftArrow && thin.points[1].time < thin.points[0].time, JSON.stringify(thin));
  // A short marker, see-through.
  await pick('Arrow marker');
  await drag(700, 700, 800, 640);
  const short = store.list.filter((d) => d.kind === 'marker')[1];
  if (short) Object.assign(short.style, { color: '#ffffff40', textColor: '#ffffff' }), (short.label = 'Watch');
  await page.mouse.click(box.x + 30, box.y + box.height - 60);
  if (dir) await page.screenshot({ path: `${dir}/arrows.png` });
  // The full ticket by its key all the same; and the buttons when asked for.
  await page.keyboard.press('Shift+B');
  await page.waitForTimeout(1200);
  check('arrows: Shift+B still opens the ticket', (await page.locator('.ct-dock').count()) === 1);
  await page.keyboard.press('Escape');
  await page.waitForTimeout(300);
  await page.locator('.chartcol .cs-gear').click();
  await page.locator('.cs-dialog .cs-show', { hasText: 'Buy/sell buttons' }).locator('input').click();
  await page.locator('.cs-dialog button', { hasText: /^Close$/ }).first().click();
  await page.waitForTimeout(1200);
  check('arrows: Show buy/sell buttons brings them', (await page.locator('.ct-quick').count()) === 1);
  // Loaded again, its colours as set above.
  await page.reload({ waitUntil: 'load' });
  await page.waitForSelector('.canvasbox[data-slot]', { timeout: 15_000 });
  await page.waitForTimeout(1800);
  if (dir) await page.screenshot({ path: `${dir}/arrows-again.png` });
  check('arrows: the buttons asked for are there after a reload', (await page.locator('.ct-quick').count()) === 1);
  check('arrows: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();
}


async function drawingText(browser) {
  const store = drawingStore();
  const { context, page, sent, errors } = await open(browser, { type: 'chart' }, async (path, body) => store.answer(path, body), undefined, store.before);
  const box = await page.locator('.chartcol .canvasbox').first().boundingBox();
  const away = () => page.mouse.move(box.x + box.width / 2, box.y - 40);
  // Nothing chosen, the pointer off the chart: only the text differs between two.
  const shot = async () => {
    await page.mouse.click(box.x + 30, box.y + box.height - 60);
    await away();
    await page.waitForTimeout(400);
    return page.locator('.chartcol .canvasbox').first().screenshot();
  };
  // A horizontal ray (Alt+J) a third of the way in, under the info box.
  const [x0, y0] = [box.x + box.width * 0.3, box.y + box.height * 0.55];
  await page.mouse.click(box.x + 30, box.y + box.height - 60);
  await page.keyboard.press('Alt+KeyJ');
  await page.mouse.click(x0, y0);
  await page.waitForTimeout(600);
  const ray = store.list.find((d) => d.kind === 'ray');
  check('drawing text: a horizontal ray drawn and saved', !!ray, JSON.stringify(sent['/api/drawings'] ?? []));
  const before = await shot();
  // Its settings by a double click on it; the Text tab: text, Top, Right, Bold.
  await page.mouse.dblclick(x0 + 120, y0);
  await page.waitForSelector('.dsettings', { timeout: 4000 });
  await page.locator('.dsettings .tabs button, .dsettings [role="tab"]', { hasText: 'Text' }).first().click();
  const tab = page.locator('.dsettings');
  check('drawing text: the Text tab has B and I toggles and two alignment lists', (await tab.locator('button[aria-pressed]').count()) === 2 && (await tab.locator('select[aria-label="Vertical alignment"], select[aria-label="Horizontal alignment"]').count()) === 2);
  await tab.locator('textarea').fill('Previous ATH');
  await tab.locator('select[aria-label="Vertical alignment"]').selectOption('top');
  await tab.locator('select[aria-label="Horizontal alignment"]').selectOption('right');
  await tab.locator('button[aria-label="Bold"]').click();
  check('drawing text: Bold reads as pressed', (await tab.locator('button[aria-label="Bold"]').getAttribute('aria-pressed')) === 'true');
  await tab.locator('footer .dbtn.primary').click();
  await page.waitForTimeout(800);
  const saved = store.list.find((d) => d.kind === 'ray');
  check(
    'drawing text: saved with its text, Top, Right and Bold',
    saved?.label === 'Previous ATH' && saved.style.textV === 'top' && saved.style.textH === 'right' && saved.style.bold === true,
    JSON.stringify({ label: saved?.label, style: saved?.style }),
  );
  // Where it is drawn: what changed on the chart, over the ray, by the right edge.
  const after = await shot();
  const at = await page.evaluate(
    async ([a, b, line, from]) => {
      const load = async (b64) => {
        const img = new Image();
        img.src = `data:image/png;base64,${b64}`;
        await img.decode();
        const c = document.createElement('canvas');
        [c.width, c.height] = [img.width, img.height];
        const k = c.getContext('2d');
        k.drawImage(img, 0, 0);
        return k.getImageData(0, 0, img.width, img.height);
      };
      const [p, q] = [await load(a), await load(b)];
      let [l, t, r, bt] = [Infinity, Infinity, -1, -1];
      for (let y = Math.max(0, line - 40); y < Math.min(p.height, line + 40); y++)
        for (let x = 0; x < p.width; x++) {
          const i = (y * p.width + x) * 4;
          if (Math.abs(p.data[i] - q.data[i]) + Math.abs(p.data[i + 1] - q.data[i + 1]) + Math.abs(p.data[i + 2] - q.data[i + 2]) > 60) [l, t, r, bt] = [Math.min(l, x), Math.min(t, y), Math.max(r, x), Math.max(bt, y)];
        }
      return { l, t, r, b: bt, w: p.width, from };
    },
    [before.toString('base64'), after.toString('base64'), Math.round(y0 - box.y), Math.round(x0 - box.x)],
  );
  check('drawing text: drawn over the ray (its bottom above the line)', at.b >= 0 && at.b <= Math.round(y0 - box.y) && at.t > Math.round(y0 - box.y) - 30, JSON.stringify(at));
  check('drawing text: at the right, by the price scale, not by the ray’s start', at.l > at.from + 150 && at.r > at.w * 0.75 && at.r - at.l > 60, JSON.stringify(at));

  // A Text drawing (Alt+N): typed, then picked by its words and dragged ~100px.
  const [tx, ty] = [box.x + box.width * 0.25, box.y + box.height * 0.65];
  await page.keyboard.press('Escape');
  await page.keyboard.press('Alt+KeyN');
  await page.mouse.click(tx, ty);
  await typeNote(page, 'Breakout zone here');
  const note = store.list.find((d) => d.kind === 'text');
  check('drawing text: a Text drawing placed', !!note && note.label === 'Breakout zone here', JSON.stringify(note));
  const anchor = note && { ...note.points[0] };
  // Its words run right of the anchor: picked well past it, then dragged.
  const [wx, wy] = [tx + 90, ty - 9];
  await page.mouse.click(wx, wy);
  await page.waitForTimeout(300);
  const drag = async () => {
    await page.mouse.move(wx, wy);
    await page.mouse.down();
    for (let i = 1; i <= 10; i++) await page.mouse.move(wx + i * 10, wy + i * 2);
    await page.mouse.up();
    await page.waitForTimeout(700);
  };
  await drag();
  const moved = store.list.find((d) => d.kind === 'text');
  check('drawing text: dragged by its words, its anchor moves right', !!moved && moved.points[0].time > anchor.time, JSON.stringify({ was: anchor, now: moved?.points[0] }));
  // Taken by its own point, under the strongest magnet: it goes up as far as the pointer does, not back onto a candle, and down again.
  await page.keyboard.press('Alt+Shift+KeyG');
  await page.keyboard.press('Alt+Shift+KeyG');
  const strong = await page.evaluate(() => localStorage.getItem('tradoor:magnet'));
  const price = () => store.list.find((d) => d.kind === 'text').points[0].price;
  const lift = async (y0, y1) => {
    await page.mouse.move(tx + 100, y0);
    await page.mouse.down();
    await page.mouse.move(tx + 100, y1, { steps: 12 });
    await page.mouse.up();
    await page.waitForTimeout(700);
    return price();
  };
  const from = price();
  const y0t = ty + 20;
  const [half, full] = [await lift(y0t, y0t - 60), await lift(y0t - 60, y0t - 120)];
  const home = await lift(y0t - 120, y0t);
  check('drawing text: under a strong magnet it still goes where it is dragged', strong === 'strong' && half > from && Math.abs((full - from) / (half - from) - 2) < 0.05 && Math.abs(home - from) < Math.abs(half - from) * 0.05, JSON.stringify({ strong, from, half, full, home }));
  await page.keyboard.press('Alt+Shift+KeyG');
  // Locked from its toolbar: a drag leaves it where it is.
  const lock = page.locator('.chartcol button.lock[aria-pressed]').first();
  await page.mouse.click(wx + 100, wy + 20);
  await page.waitForTimeout(300);
  await lock.click({ timeout: 3000 });
  await page.waitForTimeout(600);
  const held = { ...store.list.find((d) => d.kind === 'text').points[0] };
  check('drawing text: locked from its toolbar', store.list.find((d) => d.kind === 'text').style.locked === true);
  const [lx, ly] = [wx + 100, wy + 20];
  await page.mouse.move(lx, ly);
  await page.mouse.down();
  for (let i = 1; i <= 10; i++) await page.mouse.move(lx + i * 10, ly);
  await page.mouse.up();
  await page.waitForTimeout(700);
  const still = store.list.find((d) => d.kind === 'text').points[0];
  check('drawing text: a locked text stays put', still.time === held.time && still.price === held.price, JSON.stringify({ held, still }));
  check('drawing text: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();
}

/** Where two pictures of a chart differ, its price axis left out (while NSE is open its countdown ticks): the box around it, and its rows of text (runs of differing rows). */
async function differ(page, a, b) {
  return page.evaluate(
    async ([a, b]) => {
      const load = async (b64) => {
        const img = new Image();
        img.src = `data:image/png;base64,${b64}`;
        await img.decode();
        const c = document.createElement('canvas');
        [c.width, c.height] = [img.width, img.height];
        const k = c.getContext('2d');
        k.drawImage(img, 0, 0);
        return k.getImageData(0, 0, img.width, img.height);
      };
      const [p, q] = [await load(a), await load(b)];
      let [l, t, r, bt] = [Infinity, Infinity, -1, -1];
      const rows = [];
      for (let y = 0; y < p.height; y++) {
        let [rl, rr] = [Infinity, -1];
        // Not the price axis: the time to the close ticks there while NSE is open.
        for (let x = 0; x < p.width - 90; x++) {
          const i = (y * p.width + x) * 4;
          if (Math.abs(p.data[i] - q.data[i]) + Math.abs(p.data[i + 1] - q.data[i + 1]) + Math.abs(p.data[i + 2] - q.data[i + 2]) > 60) [rl, rr] = [Math.min(rl, x), Math.max(rr, x)];
        }
        if (rr < 0) continue;
        [l, t, r, bt] = [Math.min(l, rl), Math.min(t, y), Math.max(r, rr), Math.max(bt, y)];
        const last = rows[rows.length - 1];
        if (last && y - last.b <= 2) Object.assign(last, { b: y, l: Math.min(last.l, rl), r: Math.max(last.r, rr) });
        else rows.push({ t: y, b: y, l: rl, r: rr });
      }
      return { l, t, r, b: bt, w: r - l, h: bt - t, rows };
    },
    [a.toString('base64'), b.toString('base64')],
  );
}

/** Words typed on the chart where a note was just put (components/ChartTyping), and finished. */
async function typeNote(page, words) {
  await page.waitForSelector('textarea.ct-type', { timeout: 4000 });
  await page.keyboard.insertText(words);
  await page.keyboard.press('Escape');
  await page.waitForTimeout(700);
}
/** The settings of the drawing selected: its toolbar's gear. */
async function gear(page) {
  await page.locator('.dtoolbar button[data-tip^="Settings"]').click({ timeout: 4000 });
  await page.waitForSelector('.dsettings', { timeout: 4000 });
}

/** Pictures are for somebody else (owner, 2026-12-25, sample A): each chart's name and timeframe over it, none of its tools; nothing moves on the page or under a mark. */
async function cleanPictures(browser) {
  const dir = args.includes('--clean-shot') ? args[args.indexOf('--clean-shot') + 1] : null;
  const look = args.includes('--clean-theme') ? JSON.parse(readFileSync(args[args.indexOf('--clean-theme') + 1], 'utf8')) : {};
  const mk = (id, type, more = {}) => [id, { link: null, market: MOCK_STOCK, timeframe: '1d', type, ...more }];
  const tabs = (id, ...panels) => ({ kind: 'tabs', id, panels, active: panels[0] });
  const split = (id, dir_, sizes, ...children) => ({ kind: 'split', id, dir: dir_, sizes, children });
  const docOf = (root, ...panels) => ({ ...workspace({ type: 'chart' }), theme: look, root, panels: Object.fromEntries(panels) });
  const beside = docOf(split('s1', 'row', [0.74, 0.26], tabs('t1', 'c', 'w'), tabs('t2', 'f')), mk('c', 'chart'), mk('w', 'watchlist'), mk('f', 'financials'));
  const two = docOf(split('s1', 'row', [0.5, 0.5], tabs('t1', 'c'), tabs('t2', 'd')), mk('c', 'chart'), mk('d', 'chart', { timeframe: '1w' }));
  const start = async (doc) => {
    const o = await open(browser, { type: 'chart' }, async () => null, { 'tradoor:workspace': JSON.stringify(doc) });
    await o.page.waitForTimeout(1500);
    return o;
  };
  const saved = async (page, sel, name) => {
    const [d] = await Promise.all([page.waitForEvent('download', { timeout: 60_000 }), page.locator(sel).first().click()]);
    const file = await d.path();
    if (dir) await d.saveAs(`${dir}/${name}.png`);
    return file;
  };
  const size = (file) => { const b = readFileSync(file); return [b.readUInt32BE(16), b.readUInt32BE(20)]; };
  const SAVE = '.topbar [data-tip^="Save a sharp picture"]';
  {
    const { context, page, errors } = await start(beside);
    const at = () => page.evaluate(() => JSON.stringify([...document.querySelectorAll('.tabs, .toolbar, .canvasbox, .rail, .rangebar, .legend')].map((e) => { const r = e.getBoundingClientRect(); return [r.x, r.y, r.width, r.height]; })));
    const was = await at();
    const main = await page.evaluate(() => { const r = document.querySelector('.shell > main').getBoundingClientRect(); const c = document.querySelector('.canvasbox').getBoundingClientRect(); return { w: r.width, h: r.height, left: c.left - r.left }; });
    const [w, h] = size(await saved(page, SAVE, 'beside'));
    const k = h / main.h;
    check('clean pictures: the tools at the left are cut off, the rest to scale, 4K across', main.left > 30 && w >= 3830 && Math.abs(w / k - (main.w - main.left)) < 4, JSON.stringify({ w, h, main }));
    check('clean pictures: nothing on the page moves or keeps a mark of it', (await at()) === was && (await page.locator('[data-ground], [data-heads], [data-oneline]').count()) === 0);
    // A chart alone: its head over it.
    const box = await page.locator('.canvasbox').first().boundingBox();
    const [cw, ch] = size(await saved(page, '.chartcol [data-tip^="Download a 4K picture"]', 'chart'));
    check('clean pictures: a chart alone has its name over it', cw === 3840 && Math.abs((ch / cw) * box.width - box.height - 44) < 2, JSON.stringify({ cw, ch, box }));
    // Marked: one written over the tools keeps them in the picture, bare.
    await page.keyboard.press('Alt+Shift+D');
    await page.waitForSelector('.mk-layer', { timeout: 6000 });
    await page.keyboard.press('t');
    await page.mouse.click(12, 500);
    await page.keyboard.type('Breakout soon');
    await page.keyboard.press('Escape');
    await page.keyboard.press('a');
    await page.mouse.click(300, 600);
    await page.mouse.move(500, 400, { steps: 3 });
    await page.mouse.click(500, 400);
    const [mw, mh] = size(await saved(page, '.mk-bar [data-tip^="Save the workspace"]', 'marked'));
    check('clean pictures: nothing cut off a mark', Math.abs(mw / mh - main.w / main.h) < 0.01, JSON.stringify({ mw, mh }));
    check('clean pictures: no page errors', errors.length === 0, errors.join(' | '));
    await context.close();
  }
  {
    const { context, page, errors } = await start(two);
    const main = await page.evaluate(() => { const r = document.querySelector('.shell > main').getBoundingClientRect(); return { w: r.width, h: r.height, rail: document.querySelector('.rail').getBoundingClientRect().right - r.left, bar: r.bottom - document.querySelector('.rangebar').getBoundingClientRect().top }; });
    const [w, h] = size(await saved(page, SAVE, 'two'));
    const k = w / (main.w - main.rail);
    check('clean pictures: two charts, the shared tools and the rows under them cut off', Math.abs(h / k - (main.h - main.bar)) < 4, JSON.stringify({ w, h, main }));
    check('clean pictures: no page errors with two', errors.length === 0, errors.join(' | '));
    await context.close();
  }
}

/** Where `rgb` is in a picture: a box a row of text. */
async function inkRows(page, png, rgb) {
  return page.evaluate(
    async ([png, rgb]) => {
      const img = new Image();
      img.src = `data:image/png;base64,${png}`;
      await img.decode();
      const c = document.createElement('canvas');
      [c.width, c.height] = [img.width, img.height];
      const g = c.getContext('2d');
      g.drawImage(img, 0, 0);
      const d = g.getImageData(0, 0, c.width, c.height).data;
      const rows = [];
      let last = null;
      for (let y = 0; y < c.height; y++) {
        let [l, r] = [Infinity, -1];
        for (let x = 0; x < c.width; x++) {
          const i = (y * c.width + x) * 4;
          if (Math.abs(d[i] - rgb[0]) + Math.abs(d[i + 1] - rgb[1]) + Math.abs(d[i + 2] - rgb[2]) < 120) [l, r] = [Math.min(l, x), Math.max(r, x)];
        }
        if (r < 0) last = null;
        else if (last) Object.assign(last, { b: y, l: Math.min(last.l, l), r: Math.max(last.r, r) });
        else rows.push((last = { t: y, b: y, l, r }));
      }
      return rows;
    },
    [png.toString('base64'), rgb],
  );
}

/** A text on the chart in each font there is for words (owner, 2026-12-25): Jost to begin with, drawn as wide as the page has it. */
async function noteFonts(browser) {
  const dir = args.includes('--note-shot') ? args[args.indexOf('--note-shot') + 1] : null;
  const store = drawingStore();
  const { context, page, errors } = await open(browser, { ...CHART }, async (path, body) => store.answer(path, body), undefined, store.before);
  const box = await page.locator('.chartcol .canvasbox').first().boundingBox();
  const [x, y] = [box.x + box.width * 0.3, box.y + box.height * 0.8];
  const words = 'Buy at ₹1,425 & wait';
  await page.keyboard.press('Alt+KeyN');
  await page.mouse.click(x, y);
  await page.locator('textarea.ct-type').waitFor({ timeout: 4000 });
  const typing = await page.locator('textarea.ct-type').evaluate((e) => getComputedStyle(e).fontFamily);
  await typeNote(page, words);
  await page.mouse.dblclick(x + 25, y - 8);
  await page.waitForSelector('.dsettings', { timeout: 4000 });
  const font = page.locator('.dsettings .dfont');
  check('note fonts: a new text is typed and kept in Jost', typing.startsWith('WordsJost') && (await font.inputValue()) === 'jost', `${typing} ${await font.inputValue()}`);
  await page.locator('.dsettings select.dinput.narrow').first().selectOption('28');
  const ids = await font.locator('option').evaluateAll((l) => l.map((o) => o.value));
  const head = await page.locator('.dsettings .dhead, .dsettings header').first().boundingBox();
  await page.mouse.move(head.x + 40, head.y + 8);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width - 380, box.y + 40, { steps: 4 });
  await page.mouse.up();
  const got = {};
  for (const id of ids) {
    await font.selectOption(id);
    // Its file comes, and the chart is drawn again.
    await page.waitForTimeout(1200);
    const clip = { x: x - 30, y: y - 60, width: 520, height: 80 };
    const png = (await page.screenshot({ clip })).toString('base64');
    if (dir) await page.screenshot({ path: `${dir}/note-font-${id || 'own'}.png`, clip });
    // The words' own blue: between the frame's handles, which are white.
    const rows = await inkRows(page, png, [41, 98, 255]);
    const wide = rows.length ? Math.max(...rows.map((r) => r.r)) - Math.min(...rows.map((r) => r.l)) : 0;
    const page_ = await page.evaluate(async ([stack, words]) => {
      if (!stack) return 0;
      await document.fonts.load(`28px ${stack}`, 'a₹');
      const g = document.createElement('canvas').getContext('2d');
      g.font = `28px ${stack}`;
      return g.measureText(words).width;
    }, [await font.evaluate((e) => e.style.fontFamily), words]);
    got[id || 'own'] = [Math.round(wide), Math.round(page_)];
  }
  check('note fonts: six, each drawn as wide as its letters are', ids.length === 6 && Object.entries(got).every(([id, [w, p]]) => id === 'own' || Math.abs(w - p) <= 5) && new Set(Object.values(got).map(([w]) => w)).size === 6, JSON.stringify(got));
  check('note fonts: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();
}

/** Words typed on the chart itself: new and old, in lines and colours, wrapped, in a lower pane; what finishes them, and what must not happen meanwhile. */
async function typeOnChart(browser) {
  const dir = args.includes('--type-shot') ? args[args.indexOf('--type-shot') + 1] : null;
  const INK = '#ff00ff';
  const store = drawingStore();
  const wait = { ms: 0 };
  const { context, page, sent, errors } = await open(
    browser,
    { type: 'chart' },
    async (path, body) => {
      if (wait.ms) await sleep(wait.ms);
      return store.answer(path, body);
    },
    { 'tradoor:drawingLastLook': JSON.stringify({ text: { textColor: INK, textSize: 14 } }) },
    store.before,
  );
  const canvas = page.locator('.chartcol .canvasbox').first();
  const box = await canvas.boundingBox();
  const [tx, ty] = [box.x + box.width * 0.2, box.y + box.height * 0.62];
  const field = page.locator('textarea.ct-type');
  const typing = async () => (await field.count()) === 1 && field.evaluate((el) => el === document.activeElement);
  const put = async (x = tx, y = ty) => {
    await page.keyboard.press('Alt+KeyN');
    await page.mouse.click(x, y);
    await field.waitFor({ timeout: 4000 });
    await page.waitForTimeout(150);
  };
  const again = async (x = tx + 30, y = ty - 9) => {
    // Picked, then Enter: a double click is its settings (below).
    await page.mouse.click(x, y);
    await page.waitForTimeout(350);
    await page.keyboard.press('Enter');
    await field.waitFor({ timeout: 4000 });
    await page.waitForTimeout(200);
  };
  const outside = async () => {
    await page.mouse.click(box.x + 40, box.y + box.height * 0.5);
    await page.waitForTimeout(500);
  };
  const patches = (id) => (sent[`/api/drawings/${id}`] ?? []).length;
  const snap = async (name) => dir && (await page.screenshot({ path: `${dir}/${name}.png` }));
  const area = { x: box.x + 10, y: ty - 170, width: box.width * 0.6, height: 230 };
  const rgb = INK.match(/\w\w/g).map((v) => parseInt(v, 16));
  /** The words as the field lays them out alone, as the chart has them while they are typed, and as it draws them after. */
  const compare = async (finish) => {
    await page.mouse.move(box.x + box.width / 2, box.y - 40);
    const style = await page.addStyleTag({ content: '.ct-bar { visibility: hidden } .ct-words { outline: 0 !important } textarea.ct-type { caret-color: transparent !important }' });
    await page.waitForTimeout(250);
    const during = await inkRows(page, await page.screenshot({ clip: area }), rgb);
    const own = await page.addStyleTag({ content: `textarea.ct-type { color: ${INK} !important } .canvasbox canvas { visibility: hidden }` });
    const alone = await inkRows(page, await page.screenshot({ clip: area }), rgb);
    for (const tag of [style, own]) await tag.evaluate((el) => el.remove());
    await finish();
    await outside();
    await page.mouse.move(box.x + box.width / 2, box.y - 40);
    await page.waitForTimeout(400);
    const after = await inkRows(page, await page.screenshot({ clip: area }), rgb);
    const off = (a) => (a.length === after.length && a.length > 0 ? Math.max(...a.map((r, i) => Math.max(...['l', 't', 'r', 'b'].map((k) => Math.abs(r[k] - after[i][k]))))) : Infinity);
    return { lines: after.length, drawn: off(during), field: off(alone) };
  };

  // Put down and left: nothing. Only blanks: nothing.
  await put();
  check('type on chart: a click puts the caret on the chart, no dialog', (await typing()) && (await page.locator('.dialog').count()) === 0);
  await snap('empty');
  await page.keyboard.press('Escape');
  await page.waitForTimeout(400);
  const none = (await field.count()) === 0;
  await put();
  await page.keyboard.type('  ');
  await page.keyboard.press('Enter');
  await outside();
  check('type on chart: with no words nothing is made', none && (await field.count()) === 0 && store.list.length === 0 && !sent['/api/drawings'], JSON.stringify(store.list));

  // Two lines, with keys that are the chart's elsewhere: letters, digits, /, ?, Delete, arrows, Ctrl + C, V, D, K, Z.
  await put();
  await page.keyboard.type('Sales up 45% /?x');
  await page.keyboard.press('ArrowLeft');
  await page.keyboard.press('Delete');
  await page.keyboard.press('Shift+ArrowLeft');
  await page.keyboard.press('Shift+ArrowLeft');
  await page.keyboard.press('Control+c');
  await page.keyboard.press('End');
  await page.keyboard.press('Control+v');
  await page.keyboard.press('Control+z');
  for (const k of ['Control+d', 'Control+k', 'Alt+Digit2']) await page.keyboard.press(k);
  await page.keyboard.press('Enter');
  await page.keyboard.type('Wait for a base');
  await page.waitForTimeout(200);
  check('type on chart: every key is the text’s, none the chart’s', (await typing()) && (await field.inputValue()) === 'Sales up 45% /?\nWait for a base' && (await page.locator('.dialog, .menu').count()) === 0 && (await page.locator('.ct').count()) === 1, JSON.stringify(await field.inputValue()));
  await snap('typing');
  // Finished by a press outside.
  const two = await compare(outside);
  const made = structuredClone(store.list);
  check('type on chart: a click outside keeps the words as one drawing', made.length === 1 && made[0].label === 'Sales up 45% /?\nWait for a base' && sent['/api/drawings'].length === 1, JSON.stringify(made));
  check('type on chart: finished, the words stand where they were typed', two.lines === 2 && two.drawn === 0 && two.field <= 1, JSON.stringify(two));
  await snap('finished');
  await page.keyboard.press('Control+z');
  await page.waitForTimeout(500);
  const gone = await inkRows(page, await page.screenshot({ clip: area }), rgb);
  await page.keyboard.press('Control+Shift+z');
  await page.waitForTimeout(600);
  check('type on chart: one undo takes it off, one redo brings it back', gone.length === 0 && (await inkRows(page, await page.screenshot({ clip: area }), rgb)).length === 2);
  store.list.splice(0, store.list.length - 1);
  const note = () => store.list.at(-1);
  const id = note().id;

  // A double click: the caret after its words. Esc keeps what is typed, one step to undo.
  await again();
  check('type on chart: a double click puts the caret after its words', (await typing()) && (await field.evaluate((el) => el.selectionStart === el.value.length && el.value)) === 'Sales up 45% /?\nWait for a base' && (await page.locator('.dsettings').count()) === 0);
  await page.keyboard.type(' first');
  await page.keyboard.press('Control+Home');
  await page.keyboard.type('Now: ');
  const edit = await compare(() => page.keyboard.press('Escape'));
  check('type on chart: Esc keeps the words, saved once', note().label === 'Now: Sales up 45% /?\nWait for a base first' && patches(id) === 1 && note().points[0].price === made[0].points[0].price, JSON.stringify([note(), patches(id)]));
  check('type on chart: edited, the words stay where they were typed', edit.lines === 2 && edit.drawn === 0 && edit.field <= 1, JSON.stringify(edit));
  await page.keyboard.press('Control+z');
  await page.waitForTimeout(500);
  const back = note().label;
  await page.keyboard.press('Control+Shift+z');
  await page.waitForTimeout(500);
  check('type on chart: one undo gives the old words back', back === 'Sales up 45% /?\nWait for a base' && note().label.startsWith('Now: '), back);
  // Nothing changed, and emptied: as it was, nothing sent.
  const saves = patches(id);
  await again();
  await page.keyboard.press('Control+Enter');
  await page.waitForTimeout(300);
  await outside();
  await again();
  await page.keyboard.press('Control+a');
  await page.keyboard.press('Backspace');
  await outside();
  check('type on chart: emptied, an old one keeps its words', (await field.count()) === 0 && note().label.startsWith('Now: ') && patches(id) === saves && (await inkRows(page, await page.screenshot({ clip: area }), rgb)).length === 2, String(patches(id) - saves));

  // A word in a colour, and typing after it goes on.
  await again();
  await page.keyboard.press('Control+Home');
  await page.keyboard.press('Control+Shift+ArrowRight');
  await page.waitForTimeout(80);
  const [, , green] = await page.locator('.ct .mk-sw').evaluateAll((all) => all.map((e) => e.getAttribute('aria-label')));
  await page.locator('.ct .mk-sw').nth(2).click();
  await page.waitForTimeout(150);
  await snap('coloured');
  const still = await typing();
  await page.keyboard.press('Control+Home');
  await page.keyboard.type('₹ ');
  await page.keyboard.press('Control+Enter');
  await page.waitForTimeout(500);
  const run = /^(\d+)-(\d+):(.*)$/.exec(note().style.textRuns ?? '');
  check('type on chart: a word takes a swatch’s colour and keeps it', still && note().label.startsWith('₹ Now: ') && run?.[3] === green && note().label.slice(run[1], run[2]).trim().startsWith('Now'), JSON.stringify([note().label, note().style]));
  // Its settings are the gear's.
  await gear(page);
  check('type on chart: the gear opens its settings', (await page.locator('.dsettings textarea').inputValue()).startsWith('₹ Now'));
  await page.keyboard.press('Escape');
  await outside();

  // Wrapped, bold and larger: broken in the field where the chart breaks it, zoomed meanwhile.
  Object.assign(note(), { label: 'Breakout above', style: { textColor: INK, textSize: 17, bold: true, wrap: true, wrapW: 190 } });
  await page.reload({ waitUntil: 'load' });
  await page.waitForSelector('.canvasbox[data-slot]', { timeout: 15_000 });
  await page.waitForTimeout(1500);
  await again();
  await page.keyboard.type(' the prior swing-high on  volume, risk-reward 1-2 and -5% at most');
  const was = await field.boundingBox();
  await page.mouse.move(tx + 60, ty - 20);
  await page.mouse.wheel(0, 120);
  await page.waitForTimeout(400);
  const zoomed = await field.boundingBox();
  const wrapped = await compare(() => page.keyboard.press('Escape'));
  check('type on chart: a zoom takes the caret along with the words', Math.abs(zoomed.x - was.x) > 5 && wrapped.field <= 1, JSON.stringify([was, zoomed]));
  check('type on chart: wrapped where the chart wraps it', wrapped.lines >= 4 && wrapped.drawn === 0 && wrapped.field <= 1, JSON.stringify(wrapped));

  // Locked: not typed in.
  note().style = { ...note().style, locked: true };
  await page.reload({ waitUntil: 'load' });
  await page.waitForSelector('.canvasbox[data-slot]', { timeout: 15_000 });
  await page.waitForTimeout(1500);
  await page.mouse.dblclick(zoomed.x + 20, zoomed.y + 10);
  await page.waitForTimeout(500);
  check('type on chart: a locked one is not typed in', (await field.count()) === 0);
  // As on the bare chart, that filled it with its pane: back.
  await page.keyboard.press('Escape');
  await page.waitForTimeout(500);
  store.list.length = 0;

  // In a lower pane, kept with it.
  await page.reload({ waitUntil: 'load' });
  await page.waitForSelector('.canvasbox[data-slot]', { timeout: 15_000 });
  await page.waitForTimeout(1500);
  const low = box.y + box.height * 0.86;
  await snap('pane');
  await put(tx, low);
  await page.keyboard.type('Oversold');
  await outside();
  await again(tx + 30, low - 9);
  await page.keyboard.type(' here');
  await page.keyboard.press('Escape');
  await page.waitForTimeout(500);
  check('type on chart: in an indicator’s pane too', note()?.label === 'Oversold here' && !!note().style.pane, JSON.stringify(note()));

  // The timeframe changed under it, with no press or key: finished, on the market it was typed on. The server slow to answer.
  wait.ms = 800;
  await put(tx, ty - 120);
  await page.keyboard.type('Kept');
  await page.locator('.chartcol button', { hasText: /^W$/ }).first().evaluate((el) => el.click());
  await page.waitForTimeout(2000);
  check('type on chart: a new timeframe finishes it, its words kept', (await field.count()) === 0 && note().label === 'Kept' && note().market === MOCK_STOCK, JSON.stringify(note()));
  // The whole panel closed under it.
  await put(tx, ty - 60);
  const deletes = Object.values(sent).flat().filter((b) => b === null).length;
  await page.keyboard.type('Closed over');
  await page.locator('.tabs .tab .close, .tabs .tab button[aria-label^="Close"]').first().evaluate((el) => el.click());
  await page.waitForTimeout(2000);
  check('type on chart: its panel closed, its words kept', note().label === 'Closed over' && Object.values(sent).flat().filter((b) => b === null).length === deletes, JSON.stringify(store.list.map((d) => d.label)));
  check('type on chart: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();
}

/** A chart's Text with words in colours of their own: typed, kept, edited, wrapped and pictured with them. */
async function drawingTextColours(browser) {
  const dir = args.includes('--colours-shot') ? args[args.indexOf('--colours-shot') + 1] : null;
  const theme = args.includes('--colours-theme') ? args[args.indexOf('--colours-theme') + 1] : null;
  const store = drawingStore();
  const { context, page, errors } = await open(browser, { type: 'chart' }, async (path, body) => store.answer(path, body), undefined, store.before);
  const snap = async (name) => dir && page.screenshot({ path: `${dir}/${theme ? `${theme.toLowerCase().replace(/\W+/g, '-')}-` : ''}${name}.png` });
  if (theme) {
    await page.locator('.item.icon[data-tip="Settings and colours"]').click();
    await page.waitForSelector('.dialog.settings');
    await page.locator('.dialog.settings button', { hasText: 'Themes' }).first().click();
    await page.locator('.dialog.settings button', { hasText: theme }).first().click();
    await page.keyboard.press('Escape');
    await page.waitForTimeout(500);
  }
  const canvas = page.locator('.chartcol .canvasbox').first();
  const box = await canvas.boundingBox();
  const [tx, ty] = [box.x + box.width * 0.2, box.y + box.height * 0.69];
  const note = () => store.list.find((d) => d.kind === 'text');
  /** The words of the last text kept, cut as its runs have them. */
  const kept = (d = note()) => (d?.style.textRuns ?? '').split('|').filter(Boolean).map((r) => (([, a, b, c]) => [d.label.slice(a, b), c])(/^(\d+)-(\d+):(.*)$/.exec(r)));
  const is = (got, want) => JSON.stringify(got) === JSON.stringify(want);
  // What is typed, in its colours; what is selected in it.
  const field = (dialog) => page.locator(`${dialog} textarea`);
  const typed = (dialog) => page.locator(`${dialog} .mk-words`).first().locator('span').evaluateAll((all) => all.map((e) => [e.textContent, e.style.color]));
  const picked = (dialog) => field(dialog).evaluate((el) => el.value.slice(el.selectionStart, el.selectionEnd));
  const rgb = (hex) => hex.match(/\w\w/g).map((v) => parseInt(v, 16));
  const css = (hex) => `rgb(${rgb(hex).join(', ')})`;
  const clear = async () => {
    await page.mouse.click(box.x + 30, box.y + box.height - 60);
    await page.mouse.move(box.x + box.width / 2, box.y - 40);
    await page.waitForTimeout(400);
  };
  /** Where each colour is on the chart, over and right of the anchor: its box there, none where it is not. */
  const seen = async (...hexes) => {
    await clear();
    const png = (await canvas.screenshot()).toString('base64');
    const area = [tx - box.x, ty - box.y - 160, 360, 175].map(Math.round);
    return page.evaluate(
      async ([png, [x0, y0, w, h], colours]) => {
        const img = new Image();
        img.src = `data:image/png;base64,${png}`;
        await img.decode();
        const c = document.createElement('canvas');
        [c.width, c.height] = [img.width, img.height];
        const g = c.getContext('2d');
        g.drawImage(img, 0, 0);
        const d = g.getImageData(x0, y0, w, h).data;
        return colours.map((rgb) => {
          let [l, t, r, b, n] = [Infinity, Infinity, -1, -1, 0];
          for (let i = 0; i < d.length; i += 4)
            if (Math.abs(d[i] - rgb[0]) + Math.abs(d[i + 1] - rgb[1]) + Math.abs(d[i + 2] - rgb[2]) < 90) {
              const [x, y] = [(i / 4) % w, Math.floor(i / 4 / w)];
              [l, t, r, b, n] = [Math.min(l, x), Math.min(t, y), Math.max(r, x), Math.max(b, y), n + 1];
            }
          return n > 8 ? { l, t, r, b, n } : null;
        });
      },
      [png, area, hexes.map(rgb)],
    );
  };

  await page.keyboard.press('Alt+KeyN');
  await page.mouse.click(tx, ty);
  await page.waitForSelector('textarea.ct-type', { timeout: 4000 });
  await page.keyboard.type('Sales up 40%');
  await page.keyboard.press('Enter');
  await page.keyboard.type('Debt is rising');
  await page.keyboard.press('Enter');
  await page.keyboard.type('Wait for a base');
  const swatch = (dialog, i) => page.locator(`${dialog} .mk-sw`).nth(i);
  const [, amber, green, blue] = await page.locator('.ct .mk-sw').evaluateAll((all) => all.map((e) => e.getAttribute('aria-label')));
  // The first line by the keyboard, the second dragged over, one word by a double click.
  await page.keyboard.press('Control+Home');
  await page.keyboard.press('Shift+End');
  await page.waitForTimeout(80);
  await swatch('.ct', 2).click();
  check('drawing text colours: a line selected takes a swatch, still selected and typed in', (await picked('.ct')) === 'Sales up 40%' && (await swatch('.ct', 2).getAttribute('aria-pressed')) === 'true' && is((await typed('.ct'))[0], ['Sales up 40%', css(green)]), JSON.stringify(await typed('.ct')));
  const f = await field('.ct').boundingBox();
  const line = await field('.ct').evaluate((el) => parseFloat(getComputedStyle(el).lineHeight));
  await page.mouse.move(f.x + 1, f.y + line * 1.5);
  await page.mouse.down();
  await page.mouse.move(f.x + 200, f.y + line * 1.5, { steps: 6 });
  await page.mouse.up();
  await page.waitForTimeout(80);
  const dragged = await picked('.ct');
  await swatch('.ct', 3).click();
  await page.mouse.dblclick(f.x + 8, f.y + line * 2.5);
  await page.waitForTimeout(80);
  const word = (await picked('.ct')).trim();
  await page.locator('.ct .swatchbtn').click();
  await page.waitForSelector('.cpop');
  await page.waitForTimeout(200);
  check('drawing text colours: the word stays marked while the picker has the keys', (await page.locator('.ct .mk-held mark').textContent()).trim() === 'Wait');
  await page.locator('.cpop .cp-add').click();
  await page.locator('.cpop .cp-hex').fill('#ff00aa');
  await page.locator('.cpop .cp-hex').press('Enter');
  await page.waitForTimeout(150);
  await snap('note-picker');
  await page.keyboard.press('Escape');
  await page.waitForTimeout(150);
  check('drawing text colours: a line dragged over, a word from the picker, the keys back in the text', dragged === 'Debt is rising' && word === 'Wait' && (await field('.ct').evaluate((el) => el === document.activeElement)), JSON.stringify({ dragged, word }));
  await snap('note');
  await page.keyboard.press('Control+Enter');
  await page.waitForTimeout(700);
  const [pink, first] = ['#ff00aa', [['Sales up 40%', green], ['Debt is rising', blue], ['Wait', '#ff00aa']]];
  check('drawing text colours: saved with the drawing', note()?.label === 'Sales up 40%\nDebt is rising\nWait for a base' && is(kept(), first), JSON.stringify(note()));
  // On the chart: a line each, one under the other from the same left, the word where its line begins.
  const on = await seen(green, blue, pink);
  check('drawing text colours: drawn in their colours, each on its line', on.every(Boolean) && on[0].b < on[1].t + 3 && on[1].b < on[2].t + 5 && Math.abs(on[0].l - on[1].l) <= 2 && Math.abs(on[1].l - on[2].l) <= 2 && on[2].r - on[2].l < 45, JSON.stringify(on));
  await snap('chart');

  // Its settings: edited, the colours follow the letters.
  const settings = async () => {
    await clear();
    await page.mouse.click(tx + 40, ty - 8);
    await gear(page);
  };
  await settings();
  check('drawing text colours: its settings show them', is((await typed('.dsettings')).filter(([, c]) => c), first.map(([w, c]) => [w, css(c)])), JSON.stringify(await typed('.dsettings')));
  await field('.dsettings').click();
  await page.keyboard.press('Control+Home');
  await page.keyboard.type('₹5 🚀: ');
  await snap('settings');
  await page.locator('.dsettings footer .dbtn.primary').click();
  await page.waitForTimeout(600);
  check('drawing text colours: they follow an edit, ₹ and emoji before them', note().label.startsWith('₹5 🚀: Sales') && is(kept(), first), JSON.stringify([note().label, note().style.textRuns]));
  await snap('edited');
  await clear();
  await page.keyboard.press('Control+z');
  await page.waitForTimeout(500);
  const undone = [note().label, kept()];
  await page.keyboard.press('Control+Shift+z');
  await page.waitForTimeout(500);
  check('drawing text colours: undone and done again together with the words', undone[0].startsWith('Sales') && is(undone[1], first) && note().label.startsWith('₹5') && is(kept(), first), JSON.stringify([undone, note()]));
  // Copied and pasted.
  await page.mouse.click(tx + 40, ty - 8);
  await page.waitForTimeout(300);
  await page.keyboard.press('Control+c');
  await page.keyboard.press('Control+v');
  await page.waitForTimeout(600);
  const copy = store.list.filter((d) => d.kind === 'text')[1];
  check('drawing text colours: a copy has them', is(kept(copy), first), JSON.stringify(copy));
  store.list.splice(store.list.indexOf(copy), 1);

  await page.reload({ waitUntil: 'load' });
  await page.waitForSelector('.canvasbox[data-slot]', { timeout: 15_000 });
  await page.waitForTimeout(1500);
  check('drawing text colours: kept through a reload', (await seen(green, blue, pink)).every(Boolean));

  // Its right side dragged in to 100 px: the words go on more lines, in the same colours. Kept as a template, without them.
  const middle = ty - 25;
  await page.mouse.click(tx + 20, middle);
  await page.waitForTimeout(300);
  let side = tx + 60;
  for (; side < tx + 420; side += 4) {
    await page.mouse.move(side, middle);
    await page.waitForTimeout(40);
    if ((await page.evaluate(([x, y]) => getComputedStyle(document.elementFromPoint(x, y)).cursor, [side, middle])) === 'ew-resize') break;
  }
  await page.mouse.down();
  await page.mouse.move(tx + 105, middle, { steps: 8 });
  await page.mouse.up();
  await page.waitForTimeout(500);
  await settings();
  await page.locator('.dsettings .dtemplate > .dbtn').click();
  await page.locator('.dsettings .menu button', { hasText: 'Save as default' }).click();
  await page.locator('.dsettings footer .dbtn.primary').click();
  await page.waitForTimeout(600);
  // At that width the first line breaks, in its colour, and the two under it, which fit, stand a line lower.
  const narrow = await seen(green, blue, pink);
  check('drawing text colours: wrapped, in the same colours', is(kept(), first) && narrow.every(Boolean) && narrow[0].b - narrow[0].t > on[0].b - on[0].t + 10 && narrow[1].t > on[1].b && narrow[2].t > on[2].b && narrow.every((c) => c.r < 112), JSON.stringify({ on, narrow }));
  await snap('wrapped');
  const template = await page.evaluate(() => [localStorage.getItem('tradoor:drawingTemplates'), localStorage.getItem('tradoor:drawingLastLook')]);
  check('drawing text colours: a template and the next text have none of them', template[0].includes('"wrap":true') && !template.join('').includes('textRuns'), JSON.stringify(template));

  // The picture.
  const [d] = await Promise.all([page.waitForEvent('download', { timeout: 60_000 }), page.locator('.chartcol button[data-tip^="Download a 4K picture"]').first().click()]);
  if (dir) await d.saveAs(`${dir}/picture.png`);
  const { shares, width, height } = await sharesIn(page, await d.path(), [green, blue, pink].map((hex) => ({ x: 0.15, y: 0.4, w: 0.35, h: 0.45, rgb: rgb(hex) })));
  check('drawing text colours: the picture has them', shares[1] > 0.0005 && shares[2] > 0.0001, JSON.stringify({ shares, width, height }));

  // Nothing selected: the whole text, and its words' own colours go.
  await settings();
  await swatch('.dsettings', 1).click();
  await page.locator('.dsettings footer .dbtn.primary').click();
  await page.waitForTimeout(600);
  check('drawing text colours: with nothing selected the whole text takes one colour', note().style.textColor === amber && !('textRuns' in note().style), JSON.stringify(note().style));
  await clear();
  await page.keyboard.press('Control+z');
  await page.waitForTimeout(500);
  check('drawing text colours: undo brings the words’ back', is(kept(), first), JSON.stringify(note().style));
  check('drawing text colours: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();
}

async function textWrap(browser) {
  const store = drawingStore();
  const { context, page, errors } = await open(browser, { type: 'chart' }, async (path, body) => store.answer(path, body), undefined, store.before);
  const canvas = page.locator('.chartcol .canvasbox').first();
  const box = await canvas.boundingBox();
  const shot = async () => {
    await page.mouse.click(box.x + 30, box.y + box.height - 60);
    await page.mouse.move(box.x + box.width / 2, box.y - 40);
    await page.waitForTimeout(400);
    return canvas.screenshot();
  };
  const bare = await shot();
  // A Text drawing (Alt+N) with a long sentence, low on the left.
  const [tx, ty] = [box.x + box.width * 0.2, box.y + box.height * 0.7];
  const words = 'Breakout above the prior swing high on rising volume, watch for a retest';
  await page.keyboard.press('Alt+KeyN');
  await page.mouse.click(tx, ty);
  await typeNote(page, words);
  check('text wrap: a Text drawing placed', store.list.some((d) => d.kind === 'text' && d.label === words), JSON.stringify(store.list));
  const one = await differ(page, bare, await shot());
  check('text wrap: unwrapped, one long line', one.rows.length === 1 && one.w > 300, JSON.stringify({ ...one, rows: one.rows.length }));
  // Picked by a click on its words, its right side is dragged in to some 170px: no figure typed.
  const mid = box.y + (one.t + one.b) / 2;
  await page.mouse.click(box.x + one.l + 60, mid);
  await page.waitForTimeout(300);
  const drag = async (x0, y0, x1, y1) => {
    await page.mouse.move(x0, y0);
    await page.mouse.down();
    await page.mouse.move(x1, y1, { steps: 10 });
    await page.mouse.up();
    await page.waitForTimeout(700);
  };
  const cursorAt = async (x, y) => {
    await page.mouse.move(x, y);
    await page.waitForTimeout(150);
    return page.evaluate(([x, y]) => getComputedStyle(document.elementFromPoint(x, y)).cursor, [x, y]);
  };
  const side = box.x + one.r + 6;
  check('text wrap: the pointer over its side says it can be pulled', (await cursorAt(side, mid)) === 'ew-resize');
  await drag(side, mid, side - (one.w - 160), mid);
  const saved = store.list.find((d) => d.kind === 'text');
  check('text wrap: its side dragged, it is saved as wide as that', saved?.style.wrap === true && Math.abs(Number(saved?.style.wrapW) - 160) < 14 && saved.points.length === 1, JSON.stringify(saved?.style));
  if (args.includes('--wrap-shot')) await page.screenshot({ path: args[args.indexOf('--wrap-shot') + 1] });
  const many = await differ(page, bare, await shot());
  check('text wrap: drawn narrower than unwrapped, no wider than it was dragged', many.w < one.w && many.w <= 176, JSON.stringify({ one: one.w, many: many.w }));
  check('text wrap: drawn taller, in several lines', many.h > one.h * 2 && many.rows.length >= 3, JSON.stringify({ one: one.h, many: many.h, rows: many.rows }));
  // Picked and dragged by a word on its second line, well over the one line it was.
  const line = many.rows[1];
  const [wx, wy] = [box.x + (line.l + line.r) / 2, box.y + (line.t + line.b) / 2];
  const anchor = { ...saved.points[0] };
  await page.mouse.click(wx, wy);
  await page.waitForTimeout(300);
  await page.mouse.move(wx, wy);
  await page.mouse.down();
  for (let i = 1; i <= 10; i++) await page.mouse.move(wx + i * 10, wy - i * 3);
  await page.mouse.up();
  await page.waitForTimeout(700);
  const moved = store.list.find((d) => d.kind === 'text').points[0];
  check('text wrap: dragged by a word on its second line, its anchor moves right', moved.time > anchor.time, JSON.stringify({ was: anchor, now: moved }));
  // Its lower right corner out: larger letters. Undone in one step.
  const now = await differ(page, bare, await shot());
  await page.mouse.click(box.x + now.l + 20, box.y + (now.rows[0].t + now.rows[0].b) / 2);
  await page.waitForTimeout(300);
  const picked = structuredClone(store.list.find((d) => d.kind === 'text'));
  const right = box.x + now.l + Number(picked.style.wrapW) + 5;
  await drag(right, box.y + now.b + 5, right + 80, box.y + now.b + 45);
  const large = { ...store.list.find((d) => d.kind === 'text').style };
  check('text wrap: a corner dragged out makes its letters larger, its lines as many', Number(large.textSize) > 15 && Number(large.wrapW) > Number(picked.style.wrapW), JSON.stringify([picked.style, large]));
  if (args.includes('--wrap-shot')) await page.screenshot({ path: args[args.indexOf('--wrap-shot') + 1].replace('.png', '-large.png') });
  await page.keyboard.press('Control+KeyZ');
  await page.waitForTimeout(600);
  check('text wrap: undone in one step', Number(store.list.find((d) => d.kind === 'text').style.textSize) === Number(picked.style.textSize));
  // Its settings: no width in pixels, and a way back to one line.
  const again = await differ(page, bare, await shot());
  await page.mouse.click(box.x + again.l + 20, box.y + (again.rows[0].t + again.rows[0].b) / 2);
  await gear(page);
  check('text wrap: its settings ask for no pixels', (await page.locator('.dsettings input[aria-label="Wrap width"], .dsettings input[aria-label="Wrap text"]').count()) === 0);
  await page.locator('.dsettings button', { hasText: 'Back to one line' }).click();
  await page.locator('.dsettings footer .dbtn.primary').click();
  await page.waitForTimeout(700);
  check('text wrap: back to one line', (await differ(page, bare, await shot())).rows.length === 1);
  check('text wrap: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();
}

/** Line ends: a brush stroke (Alt+B) dragged across, its settings opened by a double click: both
 *  ends offered; the right end set to an arrow is saved and drawn as a head at the stroke's end. */
async function brushArrows(browser) {
  const store = drawingStore();
  const { context, page, errors } = await open(browser, { type: 'chart' }, async (path, body) => store.answer(path, body), undefined, store.before);
  const canvas = page.locator('.chartcol .canvasbox').first();
  const box = await canvas.boundingBox();
  const shot = async () => {
    await page.mouse.click(box.x + 30, box.y + box.height - 60);
    await page.mouse.move(box.x + box.width / 2, box.y - 40);
    await page.waitForTimeout(400);
    return canvas.screenshot();
  };
  const [x0, y0] = [box.x + box.width * 0.2, box.y + box.height * 0.5];
  await page.mouse.click(box.x + 30, box.y + box.height - 60);
  await page.keyboard.press('Alt+KeyB');
  await page.mouse.move(x0, y0);
  await page.mouse.down();
  for (let i = 1; i <= 20; i++) await page.mouse.move(x0 + i * 10, y0 - i * 2);
  await page.mouse.up();
  await page.waitForTimeout(700);
  check('brush arrows: a brush stroke drawn and saved', store.list.some((d) => d.kind === 'brush'), JSON.stringify(store.list.map((d) => d.kind)));
  const plain = await shot();
  await page.mouse.dblclick(x0 + 100, y0 - 20);
  await page.waitForSelector('.dsettings', { timeout: 4000 });
  const ends = page.locator('.dsettings button[data-tip^="Left end"], .dsettings button[data-tip^="Right end"]');
  check('brush arrows: both ends offered', (await ends.count()) === 2);
  const smooth = page.locator('.dsettings label.dcheck', { hasText: 'Smooth' }).locator('input');
  check('brush arrows: "Smooth" offered, on by default', (await smooth.count()) === 1 && (await smooth.isChecked()));
  await page.locator('.dsettings button[data-tip^="Right end"]').click();
  await page.locator('.dsettings footer .dbtn.primary').click();
  await page.waitForTimeout(800);
  const saved = store.list.find((d) => d.kind === 'brush');
  check('brush arrows: saved with an arrow at its right end only', saved?.style.rightArrow === true && !saved?.style.leftArrow, JSON.stringify(saved?.style));
  const head = await differ(page, plain, await shot());
  const [ex, ey] = [x0 + 200 - box.x, y0 - 40 - box.y];
  check('brush arrows: a head drawn at the stroke\u2019s end, nowhere else', head.w > 0 && head.w < 40 && Math.abs((head.l + head.r) / 2 - ex) < 20 && Math.abs((head.t + head.b) / 2 - ey) < 20, JSON.stringify({ head, ex, ey }));
  check('brush arrows: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();
}

/** A freehand stroke drawn with a shaky hand comes out smooth: a wave dragged with the pointer
 *  jittering ±2px, its middle runs without kinks (column to column), it is as thick all along,
 *  with no gaps; saved with fewer points than the pointer gave. A scribble (a slow curve, a
 *  zig-zag ending in an arrow, a highlighter crossing itself) kept with `--brush-shot FILE`. */
async function brushSmooth(browser) {
  const store = drawingStore();
  const { context, page, errors } = await open(browser, { type: 'chart' }, async (path, body) => store.answer(path, body), undefined, store.before);
  const canvas = page.locator('.chartcol .canvasbox').first();
  const box = await canvas.boundingBox();
  const away = async () => {
    await page.mouse.click(box.x + 30, box.y + box.height - 60);
    await page.mouse.move(box.x + box.width / 2, box.y - 40);
    await page.waitForTimeout(400);
  };
  let seed = 7;
  const jitter = () => ((seed = (seed * 1103515245 + 12345) % 2147483648) / 2147483648 - 0.5) * 4;
  /** One stroke with the brush through `pts` (page pixels). */
  const stroke = async (pts) => {
    await page.mouse.click(box.x + 30, box.y + box.height - 60);
    await page.keyboard.press('Alt+KeyB');
    await page.mouse.move(pts[0][0], pts[0][1]);
    await page.mouse.down();
    for (const [x, y] of pts.slice(1)) await page.mouse.move(x, y);
    await page.mouse.up();
    await page.waitForTimeout(500);
  };
  await away();
  const blank = await canvas.screenshot();
  // The wave: 320px across, 4px a move, the pointer ±2px off it every time.
  const [wx, wy] = [box.x + box.width * 0.12, box.y + box.height * 0.3];
  const wave = Array.from({ length: 81 }, (_, i) => [wx + i * 4, wy + 18 * Math.sin(i / 10) + jitter()]);
  await stroke(wave);
  await away();
  const drawn = await canvas.screenshot();
  const runs = await page.evaluate(
    async ([a, b, left, right, top, bottom]) => {
      const load = async (b64) => {
        const img = new Image();
        img.src = `data:image/png;base64,${b64}`;
        await img.decode();
        const c = document.createElement('canvas');
        [c.width, c.height] = [img.width, img.height];
        const k = c.getContext('2d');
        k.drawImage(img, 0, 0);
        return k.getImageData(0, 0, img.width, img.height);
      };
      const [p, q] = [await load(a), await load(b)];
      const out = [];
      // The page is at one pixel a CSS pixel.
      for (let px = Math.round(left); px <= Math.round(right); px++) {
        let [lo, hi, w] = [Infinity, -1, 0];
        for (let y = Math.round(top); y <= Math.round(bottom); y++) {
          const i = (y * p.width + px) * 4;
          const d = Math.abs(p.data[i] - q.data[i]) + Math.abs(p.data[i + 1] - q.data[i + 1]) + Math.abs(p.data[i + 2] - q.data[i + 2]);
          if (d > 90) [lo, hi, w] = [Math.min(lo, y), Math.max(hi, y), w + 1];
        }
        out.push(hi < 0 ? null : { mid: (lo + hi) / 2, w });
      }
      return out;
    },
    [blank.toString('base64'), drawn.toString('base64'), wx - box.x + 12, wx - box.x + 308, wy - box.y - 40, wy - box.y + 40],
  );
  const gaps = runs.filter((r) => !r).length;
  const kink = Math.max(...runs.slice(2).map((r, i) => (r && runs[i] && runs[i + 1] ? Math.abs(r.mid - 2 * runs[i + 1].mid + runs[i].mid) : 0)));
  const ws = runs.filter(Boolean).map((r) => r.w);
  check('brush smooth: a shaky stroke drawn and saved', store.list.some((d) => d.kind === 'brush'), JSON.stringify(store.list.map((d) => d.kind)));
  check('brush smooth: no gaps along it', gaps === 0, `${gaps} empty columns of ${runs.length}`);
  check('brush smooth: its middle runs without kinks', kink <= 1.5, `largest bend column to column ${kink}px`);
  check('brush smooth: as thick all along', Math.max(...ws) - Math.min(...ws) <= 3, JSON.stringify({ min: Math.min(...ws), max: Math.max(...ws) }));
  const saved = store.list.find((d) => d.kind === 'brush');
  check('brush smooth: saved with fewer points than the pointer gave', saved && saved.points.length < wave.length, `${saved?.points.length} of ${wave.length}`);

  // The scribble: a slow curve under it, a zig-zag ending in an arrow, a highlighter crossing itself.
  const [cx, cy] = [box.x + box.width * 0.12, box.y + box.height * 0.6];
  await stroke(Array.from({ length: 90 }, (_, i) => [cx + i * 4, cy - 40 + 0.0025 * (i * 4 - 180) ** 2 + jitter() / 2]));
  const [zx, zy] = [box.x + box.width * 0.5, box.y + box.height * 0.45];
  const corners = [[0, 0], [30, 60], [60, 10], [90, 70], [120, 5], [150, 65], [190, -60]];
  const zig = [];
  for (let k = 1; k < corners.length; k++) {
    const [a, b] = [corners[k - 1], corners[k]];
    for (let t = 0; t < 1; t += 0.12) zig.push([zx + a[0] + (b[0] - a[0]) * t + jitter() / 3, zy + a[1] + (b[1] - a[1]) * t + jitter() / 3]);
  }
  zig.push([zx + 190, zy - 60]);
  await stroke(zig);
  const [hx, hy] = [box.x + box.width * 0.42, box.y + box.height * 0.16];
  await stroke(Array.from({ length: 70 }, (_, i) => [hx + i * 4, hy + 30 * Math.sin(i / 5)]).concat(Array.from({ length: 30 }, (_, i) => [hx + 276 - i * 8, hy + 10])));
  // Over a bare stretch: right 200px, then back 140px over itself (its first 60px once).
  const [dx, dy] = [box.x + box.width * 0.16, box.y + box.height * 0.1];
  await stroke(Array.from({ length: 51 }, (_, i) => [dx + i * 4, dy]).concat(Array.from({ length: 35 }, (_, i) => [dx + 196 - i * 4, dy])));
  const brushes = store.list.filter((d) => d.kind === 'brush');
  if (brushes.length >= 5) {
    brushes[2].style = { ...brushes[2].style, rightArrow: true };
    brushes[3].style = { ...brushes[3].style, color: '#ffeb3b59', width: 8, rightArrow: true, tool: 'highlighter' };
    brushes[4].style = { ...brushes[4].style, color: '#ffeb3b59', width: 8, tool: 'highlighter' };
    await page.reload();
    await page.waitForSelector('.tabs .panelbody', { timeout: 15_000 });
    await page.waitForTimeout(3000);
  }
  await away();
  const pic = await canvas.screenshot();
  const [twice, once, bare] = await page.evaluate(
    async ([b64, pts]) => {
      const img = new Image();
      img.src = `data:image/png;base64,${b64}`;
      await img.decode();
      const c = document.createElement('canvas');
      [c.width, c.height] = [img.width, img.height];
      const k = c.getContext('2d');
      k.drawImage(img, 0, 0);
      return pts.map(([x, y]) => [...k.getImageData(Math.round(x), Math.round(y), 1, 1).data.slice(0, 3)]);
    },
    [pic.toString('base64'), [[dx - box.x + 130, dy - box.y], [dx - box.x + 30, dy - box.y], [dx - box.x + 100, dy - box.y + 15]]],
  );
  const apart = (p, q) => Math.max(...p.map((v, i) => Math.abs(v - q[i])));
  check('brush smooth: a highlighter is no darker where it goes over itself', apart(once, bare) > 20 && apart(twice, once) <= 4, JSON.stringify({ twice, once, bare }));
  const file = args.includes('--brush-shot') ? args[args.indexOf('--brush-shot') + 1] : null;
  if (file) await canvas.screenshot({ path: file });
  check('brush smooth: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();
}

/**
 * The ticket's sliders (v8, docs/design/order-ticket.md): the risk slider dragged sizes the shares; the stop's unit
 * switched to "× move" and set to 1.5 (σ 2.14 % from the mocks) puts the stop 1.5 normal moves under the entry; the
 * target at 2R by the keys shows its price; Shift+arrow steps the risk five; placed through the review on paper, the
 * order sent carries those shares, that stop and that target.
 */
async function ticketSliders(browser) {
  const { context, page, sent, errors } = await open(browser, { type: 'chart' }, async (path) => (path === '/api/trade/orders' ? { body: PLACED } : null), { 'tradoor:ticket-full': '1' });
  await page.locator('.chartcol .ct-q-buy').first().click({ timeout: 6000 });
  await page.waitForSelector('.ct-dock .ct-plan', { timeout: 6000 });
  await page.waitForTimeout(900);
  const dock = page.locator('.ct-dock');
  const qtyNow = async () => Number((await dock.locator('.ct-qty-n').textContent()).replace(/[^\d]/g, ''));
  const boxOf = (f) => dock.locator(`[data-field="${f}"] .ct-sl-box input`);
  const before = await qtyNow();
  // Drag the risk slider's thumb to about 1 %.
  const risk = dock.locator('[data-field="risk"] input[type=range]');
  const rb = await risk.boundingBox();
  const at = (pct) => rb.x + 9 + ((rb.width - 18) * (pct - 0.1)) / 1.9;
  await page.mouse.move(at(0.5), rb.y + rb.height / 2);
  await page.mouse.down();
  await page.mouse.move(at(1.0), rb.y + rb.height / 2, { steps: 8 });
  await page.mouse.up();
  await page.waitForTimeout(300);
  const riskBox = Number(await boxOf('risk').inputValue());
  check('ticket sliders: the risk slider dragged to about 1%', riskBox > 0.8 && riskBox < 1.2, `${riskBox}%`);
  check('ticket sliders: the shares follow the risk', (await qtyNow()) > before, `${before} → ${await qtyNow()}`);
  // Keyboard: Home, two steps, Shift+→ (five): 0.10 + 0.10 + 0.25 = 0.45 %; Shift+← back five.
  await risk.focus();
  await page.keyboard.press('Home');
  await page.keyboard.press('ArrowRight');
  await page.keyboard.press('ArrowRight');
  await page.keyboard.press('Shift+ArrowRight');
  await page.keyboard.press('Shift+ArrowRight');
  await page.keyboard.press('Shift+ArrowLeft');
  check('ticket sliders: keys step the risk (arrows one, Shift five)', (await boxOf('risk').inputValue()) === '0.45', await boxOf('risk').inputValue());
  check('ticket sliders: the risk says itself in words', /^Risk 0\.45 percent, ₹/.test((await risk.getAttribute('aria-valuetext')) ?? ''), await risk.getAttribute('aria-valuetext'));
  // The stop in normal days' moves, 1.5 typed in its box.
  await dock.locator('.ct-sl-units button', { hasText: '× move' }).click();
  await boxOf('stopLoss').fill('1.5');
  await boxOf('stopLoss').press('Tab');
  await page.waitForTimeout(300);
  const entry = Number((await boxOf('price').inputValue()).replace(/,/g, ''));
  const wantStop = Math.floor((entry * (1 - (1.5 * 2.14) / 100)) / 0.05 + 1e-9) * 0.05;
  const stopText = await dock.locator('[data-field="stopLoss"] .ct-sl-out').textContent();
  const shownStop = Number(/at ₹([\d,.]+)/.exec(stopText)?.[1].replace(/,/g, ''));
  check('ticket sliders: the stop at 1.5 normal moves', Math.abs(shownStop - wantStop) < 0.001 && (await boxOf('stopLoss').inputValue()).startsWith('1.5'), `₹${shownStop}, want ₹${wantStop.toFixed(2)} · box ${await boxOf('stopLoss').inputValue()}`);
  check('ticket sliders: the verdict beside it', /1\.5× a normal day’s move: reasonable/.test(stopText), stopText);
  // The target at 2R from the keys: Home (0.5R) and fifteen steps of 0.1.
  await dock.locator('[data-field="target"] .ct-add').click();
  const tr = dock.locator('[data-field="target"] input[type=range]');
  await tr.focus();
  await page.keyboard.press('Home');
  for (let i = 0; i < 15; i++) await page.keyboard.press('ArrowRight');
  await page.waitForTimeout(200);
  const wantTarget = Math.ceil((entry + 2 * (entry - shownStop)) / 0.05 - 1e-9) * 0.05;
  const tText = await dock.locator('[data-field="target"] .ct-sl-out').textContent();
  const shownTarget = Number(/at ₹([\d,.]+)/.exec(tText)?.[1].replace(/,/g, ''));
  check('ticket sliders: the target at 2R shows its price', (await boxOf('target').inputValue()) === '2.0' && Math.abs(shownTarget - wantTarget) < 0.001, `box ${await boxOf('target').inputValue()} · ₹${shownTarget}, want ₹${wantTarget.toFixed(2)}`);
  // A mistyped risk never sizes up: 5000 (no ₹) is a percent over the 2% most, refused with words; the risk stays.
  const qtyHeld = await qtyNow();
  await boxOf('risk').fill('5000');
  await boxOf('risk').press('Enter');
  await page.waitForTimeout(250);
  const riskSaid = (await dock.locator('[data-field="risk"] .ct-sl-said').textContent().catch(() => '')) ?? '';
  check('ticket sliders: Enter on a refused figure stays in the ticket (no review)', (await page.locator('.ct-dock.review').count()) === 0);
  check('ticket sliders: 5000 in the risk box refused, said why', (await boxOf('risk').inputValue()) === '0.45' && /over the 2% most/.test(riskSaid) && (await qtyNow()) === qtyHeld, `box ${await boxOf('risk').inputValue()} · “${riskSaid}” · ${await qtyNow()} shares`);
  // A stop typed past the slider's end is not read as a far-off price (it was: 9 in the × box put the stop at ₹9).
  const stopHeld = (await dock.locator('[data-field="stopLoss"] .ct-sl-out').textContent()) ?? '';
  await boxOf('stopLoss').fill('₹9');
  await boxOf('stopLoss').press('Enter');
  await page.waitForTimeout(250);
  const stopSaid = (await dock.locator('[data-field="stopLoss"] .ct-sl-said').textContent().catch(() => '')) ?? '';
  check('ticket sliders: a stop ₹9 (far under the entry) refused, the stop kept', /at most 30% away/.test(stopSaid) && ((await dock.locator('[data-field="stopLoss"] .ct-sl-out').textContent()) ?? '') === stopHeld, `“${stopSaid}”`);
  // Its slider moved: the words go.
  await risk.focus();
  await page.keyboard.press('ArrowRight');
  await page.keyboard.press('ArrowLeft');
  await page.waitForTimeout(150);
  check('ticket sliders: the refusal’s words go once the risk slider moves', (await dock.locator('[data-field="risk"] .ct-sl-said').count()) === 0);
  const qty = await qtyNow();
  const wantQty = Math.floor((10_00_000 * 0.0045) / (entry - shownStop) + 1e-9);
  check('ticket sliders: the shares from 0.45% and that stop', qty === wantQty, `${qty}, want ${wantQty}`);
  // Through the review on paper.
  await dock.locator('.ct-go').click();
  await page.waitForSelector('.ct-dock.review', { timeout: 4000 });
  await dock.locator('.ct-place').click();
  await page.waitForTimeout(800);
  const body = (sent['/api/trade/orders'] ?? [])[0];
  check('ticket sliders: one order sent', (sent['/api/trade/orders'] ?? []).length === 1);
  check('ticket sliders: the order sent is the plan', !!body && body.side === 'buy' && body.kind === 'limit' && body.qty === qty && Math.abs(body.stop - shownStop) < 0.001 && Math.abs(body.target - shownTarget) < 0.001 && Math.abs(body.price - entry) < 0.001 && /^st-/.test(body.tag ?? ''), JSON.stringify(body));
  check('ticket sliders: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();
}

/**
 * Smoothness (lib/smoothness): the info box's row after ATR, on the daily chart the server's own figure, on every
 * other timeframe the chart's own bars' (lib/smooth-bars), at a bar replay's cursor what it was then; the Screener's
 * column, sorted; "Hide choppy stocks", off to begin with, then choppy, falling and hard-to-trade stocks gone and
 * counted, one too new to judge kept, the choice there after a reload and in Market Pulse; a least number.
 */
async function smoothnessFlow(browser) {
  const shotDir = args.includes('--smooth-shot') ? args[args.indexOf('--smooth-shot') + 1] : null;
  const box = await open(browser, CHART, async () => null);
  await box.page.waitForSelector('.chartcol .stock-info .si-row', { timeout: 10_000 });
  const facts = () => box.page.evaluate(() => [...document.querySelectorAll('.chartcol .stock-info .si-row')].map((r) => [r.children[0].textContent, r.children[1].textContent, r.getAttribute('data-tip')]));
  const smooth = async () => (await facts()).find((f) => f[0] === 'Smoothness') ?? [];
  const rows = await facts();
  const at = rows.findIndex((f) => f[0] === 'Smoothness');
  const TEXT = /^(Very smooth|Smooth|Average|Choppy|Very choppy|Hard to trade)(, \w+)? · \d+ · /;
  check('smoothness: the info box has it after ATR, the server’s daily figure', at > 0 && rows[at - 1][0] === 'ATR' && rows[at][1] === 'Very smooth · 88 · D', rows.map((f) => f.slice(0, 2).join(' ')).join(' | '));
  check('smoothness: the move, its swings and the parts on hover', /Up 84% since its low on .*1 swing against the move.*Straightness 94.*Swings 79.*Depth 88.*250 bars/.test(rows[at]?.[2] ?? ''), rows[at]?.[2]);
  if (shotDir) {
    await box.page.locator('.stock-info .si-row', { hasText: 'Smoothness' }).hover();
    await box.page.waitForTimeout(900);
    await box.page.screenshot({ path: `${shotDir}/info-box-mock.png` });
  }
  for (const [tf, label] of [['1w', 'W'], ['5m', '5m']]) {
    await box.page.locator('.chartcol .stock-info').first().waitFor();
    await box.page.locator('.chartcol .tf-fav, .tf-fav', { hasText: new RegExp(`^${label}$`) }).first().click();
    await box.page.waitForFunction((l) => [...document.querySelectorAll('.chartcol .stock-info .si-row')].some((r) => r.children[0].textContent === 'Smoothness' && r.children[1].textContent.endsWith(` · ${l}`)), label, { timeout: 10_000 }).catch(() => undefined);
    const [, value = '', tip = ''] = await smooth();
    check(`smoothness: on the ${tf} chart, of its own bars`, (TEXT.test(value) || value.startsWith('— · too few bars')) && value.endsWith(` · ${label}`) && tip.includes(tf === '1w' ? 'weekly chart' : '5m chart'), `${value} · ${tip.slice(0, 260)}`);
  }
  // Back on the days, a bar replay: the figure of the bars before its cursor, not the server's of today; stepped, never of a day after.
  await box.page.locator('.tf-fav', { hasText: /^D$/ }).first().click();
  await box.page.waitForFunction(() => document.querySelector('.chartcol .stock-info')?.textContent.includes('88 · D'), null, { timeout: 10_000 }).catch(() => undefined);
  await box.page.locator('.replay-btn').first().click();
  const canvas = await box.page.locator('.chartcol .canvasbox').first().boundingBox();
  await box.page.mouse.click(canvas.x + canvas.width * 0.45, canvas.y + canvas.height * 0.6);
  await box.page.waitForFunction(() => { const t = document.querySelector('.chartcol .stock-info')?.textContent ?? ''; return / · D/.test(t) && !t.includes('88 · D'); }, null, { timeout: 10_000 }).catch(() => undefined);
  const [, then = ''] = await smooth();
  check('smoothness: in a replay, what it was at its bar', TEXT.test(then) && then !== 'Very smooth · 88 · D', then);
  await box.page.locator('.replay-btn').first().click();
  await box.page.waitForFunction(() => document.querySelector('.chartcol .stock-info')?.textContent.includes('88 · D'), null, { timeout: 10_000 }).catch(() => undefined);
  check('smoothness: out of it, the server’s again', (await smooth())[1] === 'Very smooth · 88 · D', (await smooth())[1]);
  check('smoothness: no page errors on the chart', box.errors.length === 0, box.errors.join(' | '));
  await box.context.close();

  // An index: no box until it is turned on in Chart settings, then that row alone, no header; put away by its ✕.
  const index = await open(browser, { ...CHART, market: 'index:NIFTY_50_NSEI', link: null }, async () => null);
  await index.page.waitForTimeout(2500);
  const box0 = index.page.locator('.chartcol .stock-info');
  check('smoothness: an index’s chart has no box, nor a row for one, until asked', (await box0.count()) === 0 && !(await index.page.locator('.chartcol').first().innerText()).includes('Info box'));
  await index.page.locator('.chartcol .toolbar button, .toolbar button', { hasText: 'Indicators' }).first().click();
  await index.page.keyboard.type('info box');
  await index.page.waitForTimeout(500);
  await index.page.keyboard.press('Enter');
  await index.page.keyboard.press('Escape');
  await index.page.waitForSelector('.chartcol .stock-info.bare .si-row', { timeout: 10_000 }).catch(() => undefined);
  const alone = await index.page.evaluate(() => [...document.querySelectorAll('.chartcol .stock-info.bare .si-row')].map((r) => r.textContent));
  check('smoothness: an index’s chart has that row alone', alone.length === 1 && /^Smoothness.* · D$/.test(alone[0]), alone.join(' | '));
  if (shotDir) await index.page.screenshot({ path: `${shotDir}/index-mock.png` });
  await index.page.reload();
  await index.page.waitForSelector('.chartcol .stock-info.bare .si-row', { timeout: 15_000 }).catch(() => undefined);
  check('smoothness: still on after a reload', (await box0.count()) === 1);
  await box0.locator('button').click();
  await index.page.waitForTimeout(300);
  check('smoothness: its ✕ puts it away, a stock’s box untouched', (await box0.count()) === 0 && !JSON.stringify(index.sent['/api/workspaces/default'] ?? []).includes('"infoShut":true'));
  await index.context.close();

  const { context, page, errors } = await open(browser, { type: 'screener', exchange: 'nse', screen: 'minervini' }, async () => null);
  await page.waitForSelector('.sc-row', { timeout: 10_000 });
  const column = (n) => page.evaluate((k) => [...document.querySelectorAll('.sc-row')].map((r) => r.children[k].textContent), n);
  const all = await column(5);
  check('smoothness: a figure a row, ↓ after one that fell, – for one too new', all.length === 14 && all.includes('88') && all.includes('67↓') && all.includes('–'), all.join(' '));
  await page.locator('.sc-head .sc-sort', { hasText: 'Smooth' }).click();
  const sorted = (await column(5)).map((v) => (v === '–' ? -1 : parseInt(v, 10)));
  check('smoothness: sorts, the smoothest first', sorted.every((v, i) => !i || v <= sorted[i - 1]), sorted.join(' '));
  const btn = page.locator('.sc .sm-btn');
  await btn.click();
  if (shotDir) await page.screenshot({ path: `${shotDir}/screener-mock.png` });
  await page.locator('.sm-menu').getByRole('menuitemcheckbox', { name: 'Hide choppy stocks' }).click();
  const kept = await column(5);
  check('smoothness: hidden, the choppy, the falling and the hard to trade; the rest and the new stay', kept.join(' ') === '88 88 48 48 – –' && /^8 choppy hidden/.test(await btn.innerText()), `${kept.join(' ')} · ${await btn.innerText()}`);
  await page.locator('.sm-menu').getByLabel('Smoothness at least').fill('60');
  await page.keyboard.press('Tab');
  check('smoothness: at least 60', (await column(5)).join(' ') === '88 88', (await column(5)).join(' '));
  await page.reload();
  await page.waitForSelector('.sc-row', { timeout: 15_000 });
  check('smoothness: kept over a reload', (await column(5)).join(' ') === '88 88', (await column(5)).join(' '));
  await page.locator('.sc .sm-btn').click();
  await page.locator('.sm-menu button', { hasText: 'Show every stock' }).click();
  await page.keyboard.press('Escape');
  check('smoothness: every stock back', (await page.locator('.sc-row').count()) === 14 && (await page.locator('.sm-menu').count()) === 0);
  check('smoothness: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();

  const pulse = await open(browser, { type: 'pulse' }, async () => null, { 'tradoor:smooth-filter': '{"hide":true}' });
  await pulse.page.waitForSelector('.pl-wide .pl-score', { timeout: 10_000 });
  check('smoothness: Market Pulse’s Top Picks hide them too', (await pulse.page.locator('.pl-wide .pl-score').count()) === 4 && /^4 choppy hidden/.test(await pulse.page.locator('.pl-wide .sm-btn').innerText()), await pulse.page.locator('.pl-wide').innerText());
  await pulse.context.close();
}

/**
 * Screener Quality, switching screens (night audit NW-2): while the next screen's Quality is read, the last screen's
 * figures (kept by market) must not show against it, nor go into its CSV. Top Picks' Quality is read at once; the
 * Minervini screen's is held 2.5 s and then says Quality did not help there: during the wait no Quality cell shows,
 * and after it the column stays away.
 */
async function screenerQualitySwitch(browser) {
  const { context, page, errors } = await open(browser, { type: 'screener', exchange: 'nse', screen: 'top-picks' }, async () => null, {}, async (ctx) => {
    await ctx.route('**/api/quality?screen=minervini*', async (route) => {
      await sleep(2500);
      return route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify({ day: 0, lift: false, verdict: 'no-lift', headline: 'No reliable edge found.', baseRate: 27.8, trainedAt: 0, rows: {} }) });
    });
  });
  await page.waitForSelector('.sc-list .q-cell', { timeout: 6000 });
  check('screener quality: Top Picks shows its Quality column', (await page.locator('.sc-list .q-cell').count()) > 0);
  await page.locator('select.sc-pick').first().selectOption('minervini');
  await page.waitForTimeout(800);
  const during = await page.locator('.sc-list .q-cell').count();
  const rows = await page.locator('.sc-list .sc-row, .sc-list [class*="sc-hit"]').count();
  check('screener quality: no figure from the last screen while the next is read', during === 0, `${during} Quality cells on Minervini before its answer (${rows} rows)`);
  await page.waitForTimeout(2500);
  // No proven edge: the column stays (the owner's choice) under a "Not proven" warning, with no figure carried over.
  check('screener quality: an unproven screen says so', (await page.locator('.sc-qnote').innerText().catch(() => '')).includes('Not proven'));
  check('screener quality: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();
}

/**
 * The ticket's number boxes while typing (night audit NW-1): a figure half typed is not overwritten by the live one.
 * The stop's unit kept as "× move" and the forecast held 2.5 s: the stop box shows % until it comes, then × moves.
 * A figure typed in the box meanwhile stays as typed; the slider's own figure shows again once the box is left.
 */
async function ticketBoxTyping(browser) {
  const { context, page, errors } = await open(browser, { type: 'chart' }, async () => null, { 'tradoor:ticket-full': '1', 'stonky.stopUnit': 'sigma' }, async (ctx) => {
    await ctx.route('**/api/vol?market=*', async (route) => {
      await sleep(3000);
      return route.fallback();
    });
  });
  await page.locator('.chartcol .ct-q-buy').first().click({ timeout: 6000 });
  await page.waitForSelector('.ct-dock .ct-plan', { timeout: 6000 });
  const box = page.locator('.ct-dock [data-field="stopLoss"] .ct-sl-box input');
  const post = page.locator('.ct-dock [data-field="stopLoss"] .ct-sl-box .ct-post');
  const before = await post.textContent();
  await box.click();
  await page.keyboard.press('Control+a');
  await page.keyboard.type('1.2');
  await page.waitForTimeout(3500);
  const after = await post.textContent();
  check('ticket box typing: the stop box changed unit meanwhile (the test’s premise)', before === '%' && after === '×', `${before} → ${after}`);
  check('ticket box typing: the figure half typed is kept', (await box.inputValue()) === '1.2', await box.inputValue());
  await page.locator('.ct-dock [data-field="risk"] .ct-sl-lab').click();
  const shown = await box.inputValue();
  check('ticket box typing: once left, the box shows the stop', shown !== '' && /^\d+\.\d\d$/.test(shown), shown);
  check('ticket box typing: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();
}

/** Scale risk by market regime: the server's switch, the browser's old copy moved there once, kept across reloads. */
/** Sectors → Seasonality: views switch, a row hidden leaves the ranks, a name lists its stocks, a stock opens on the chart. */
async function sectorSeason(browser) {
  const doc = layout(CHART, { type: 'sectors', view: 'sector', metric: 'change', chosen: '' });
  const { context, page, errors } = await open(browser, {}, async () => null, { 'tradoor:workspace': JSON.stringify(doc) });
  await page.locator('button.tb', { hasText: /^Seasonality$/ }).click();
  await page.waitForSelector('.sse-grid tbody tr', { timeout: 8000 });
  const heads = async () => (await page.locator('.sse-grid thead th').allTextContents()).map((t) => t.replace(/[▲▼]/g, '').trim());
  let h = await heads();
  check('sector season: years, oldest first, this year YTD', /^Price return/.test(h[0]) && h[1] === '2016' && /YTD$/.test(h.at(-1)), h.join(' '));
  const n0 = await page.locator('.sse-grid tbody tr:not(.sse-ref)').count();
  check('sector season: NIFTY 50 underneath for reference', (await page.locator('.sse-ref').textContent())?.includes('Nifty 50'));
  // To the owner, the years before NSE's own files (2018) from Dhan's daily bars: a dashed line before 2018.
  const divAt = (await page.locator('.sse-grid thead th.sse-div').allTextContents()).map((t) => t.trim());
  check('sector season: a dashed line where NSE’s own files start', divAt.length === 1 && divAt[0] === '2018' && /Dhan’s daily bars/.test((await page.locator('.sse-legend').textContent()) ?? ''), divAt.join(' '));
  await page.locator('.sse-bar button.tb', { hasText: /^Months$/ }).click();
  await page.waitForTimeout(300);
  h = await heads();
  check('sector season: months, the average of all years first', h.slice(1, 13).join(' ') === 'Jan Feb Mar Apr May Jun Jul Aug Sep Oct Nov Dec' && (await page.locator('.sse-sel').inputValue()) === 'avg', h.join(' '));
  const tip = (await page.locator('.sse-grid tbody tr:not(.sse-ref)').first().locator('td').nth(2).getAttribute('data-tip')) ?? '';
  check('sector season: an average says how often it was up and its rank', /Up in \d+ of \d+ years/.test(tip) && /of \d+ shown/.test(tip), tip.replace(/\n/g, ' · '));
  // December, running: its figure so far beside its average, in no other month; the tip in plain words.
  const firstRow = page.locator('.sse-grid tbody tr:not(.sse-ref)').first();
  const decTip = (await firstRow.locator('td').nth(11).getAttribute('data-tip')) ?? '';
  const nows = await page.locator('.sse-grid tbody tr:not(.sse-ref)').first().locator('.sse-now').count();
  check('sector season: December so far beside its average, not in it', nows === 1 && (await firstRow.locator('td').nth(11).locator('.sse-now').count()) === 1 && /so far this December \(to 15 Dec\)\. The December average is [+−]\d/.test(decTip) && /up in \d+ of \d+ years/.test(decTip) && /without the current one until it ends/.test(decTip), decTip.replace(/\n/g, ' · '));
  await page.locator('.sse-sel').selectOption('2025');
  await page.waitForTimeout(300);
  h = await heads();
  check('sector season: a year’s months and its total', h.at(-1) === 'Year' && h.length === 14, h.join(' '));
  await page.locator('.sse-bar button.tb', { hasText: /^Quarters$/ }).click();
  await page.waitForTimeout(300);
  h = await heads();
  check('sector season: quarters', h.slice(1, 5).join(' ') === 'Q1 Q2 Q3 Q4', h.join(' '));
  await page.locator('.sse-bar button.tb', { hasText: /^Years$/ }).click();
  // Hide the first row: one fewer, and the ranks count one fewer.
  const first = (await page.locator('.sse-grid tbody tr:not(.sse-ref) .sse-n').first().textContent())?.trim();
  const countOf = async () => Number(/of (\d+) shown/.exec((await page.locator('.sse-grid tbody tr:not(.sse-ref)').nth(1).locator('td').nth(3).getAttribute('data-tip')) ?? '')?.[1]);
  const before = await countOf();
  await page.locator('button', { hasText: /Choose rows/ }).click();
  await page.locator('.sse-check', { hasText: first }).locator('input').uncheck();
  await page.keyboard.press('Escape');
  await page.waitForTimeout(300);
  const n1 = await page.locator('.sse-grid tbody tr:not(.sse-ref)').count();
  check('sector season: a hidden row leaves the table and the ranks', n1 === n0 - 1 && (await countOf()) === before - 1 && (await page.locator('.sse-choose').count()) === 0, `${n0}→${n1}, ranked ${before}→${await countOf()}`);
  const stored = await page.evaluate(() => JSON.stringify(Object.values(JSON.parse(localStorage.getItem('tradoor:workspace') ?? '{}').panels ?? {}).find((p) => p.type === 'sectors')?.ss ?? null));
  check('sector season: the hidden row kept with the layout', stored.includes(first), stored);
  // A name clicked: its stocks, this year so far; a stock clicked: the chart turns to it.
  const name = (await page.locator('.sse-grid tbody tr:not(.sse-ref) .sse-n').first().textContent())?.trim() ?? '';
  await page.locator('.sse-grid tbody tr:not(.sse-ref) .sse-n').first().click();
  await page.waitForSelector('.sse-drawer .sse-srow:not(.sse-shead)', { timeout: 8000 });
  const title = (await page.locator('.sse-dtitle').textContent()) ?? '';
  const rows = await page.locator('.sse-drawer .sse-srow:not(.sse-shead)').count();
  check('sector season: a name lists its stocks, this year so far', rows > 0 && title.includes(name) && /so far/.test(title), `${rows} · ${title}`);
  const stock = (await page.locator('.sse-drawer .sse-srow:not(.sse-shead) .name').first().textContent())?.trim();
  await page.locator('.sse-drawer .sse-srow:not(.sse-shead)').first().click();
  await page.waitForTimeout(800);
  const chartTab = (await page.locator('.tabs').first().locator('.tab').first().textContent()) ?? '';
  check('sector season: a stock clicked opens on the linked chart', !!stock && chartTab.includes(stock), `${stock} · ${chartTab}`);
  // A cell clicked: its period; Esc closes the list.
  await page.locator('.sse-grid tbody tr:not(.sse-ref)').first().locator('td').nth(2).click();
  await page.waitForTimeout(300);
  check('sector season: a cell lists the stocks over its period', /2018/.test((await page.locator('.sse-dtitle').textContent()) ?? ''));
  await page.keyboard.press('Escape');
  await page.waitForTimeout(300);
  check('sector season: Esc closes the list', (await page.locator('.sse-drawer').count()) === 0);
  // The keyboard: one cell in the Tab order (the last clicked, 2018's), the arrows move it, Enter opens its stocks.
  const tabbable = await page.locator('.sse-grid td[tabindex="0"]').count();
  await page.locator('.sse-grid td[tabindex="0"]').focus();
  await page.keyboard.press('ArrowRight');
  await page.keyboard.press('ArrowRight');
  await page.keyboard.press('ArrowDown');
  const focused = await page.evaluate(() => document.activeElement?.getAttribute('data-at') ?? '');
  const label = await page.evaluate(() => document.activeElement?.getAttribute('aria-label') ?? '');
  await page.keyboard.press('Enter');
  await page.waitForTimeout(300);
  check('sector season: cells by keyboard (arrows, Enter)', tabbable === 1 && focused === '1:4' && /2020/.test(label) && /2020/.test((await page.locator('.sse-dtitle').textContent()) ?? ''), `${tabbable} · ${focused} · ${label}`);
  await page.keyboard.press('Escape');
  // A year's column sorted is kept as that year, not as a place.
  await page.locator('.sse-grid thead th button', { hasText: /^2020/ }).click();
  await page.waitForTimeout(600);
  const sorted = await page.evaluate(() => JSON.stringify(Object.values(JSON.parse(localStorage.getItem('tradoor:workspace') ?? '{}').panels ?? {}).find((p) => p.type === 'sectors')?.ss?.sort ?? null));
  check('sector season: a year’s sort kept as the year', sorted === '{"col":"y2020","dir":"desc"}', sorted);
  // Stonky's sectors: worked back before 2018 from today's members, in italics, said so; "From 2018" leaves those years out.
  await page.locator('.sse-bar button.tb', { hasText: /^Sectors$/ }).click();
  await page.waitForTimeout(400);
  h = await heads();
  const italic = await page.locator('.sse-grid tbody tr:not(.sse-ref)').first().locator('td').first().evaluate((el) => [getComputedStyle(el).fontStyle, el.className]);
  const legend = (await page.locator('.sse-legend').textContent()) ?? '';
  check('sector season: groups before 2018 in italics, from today’s members', h[1] === '2012' && italic[0] === 'italic' && /today’s listed members only/.test(legend), `${h[1]} · ${italic.join(' ')} · ${legend.slice(-160)}`);
  await page.locator('.sse-bar button.tb', { hasText: /^From 2018$/ }).click();
  await page.waitForTimeout(400);
  h = await heads();
  const keptFrom = await page.evaluate(() => JSON.stringify(Object.values(JSON.parse(localStorage.getItem('tradoor:workspace') ?? '{}').panels ?? {}).find((p) => p.type === 'sectors')?.ss?.from ?? null));
  check('sector season: “From 2018” starts at NSE’s own files, kept', h[1] === '2018' && (await page.locator('.sse-grid .sse-div, .sse-grid .sse-old').count()) === 0 && keptFrom === '"nse"', `${h[1]} · ${keptFrom}`);
  await page.locator('.sse-bar button.tb', { hasText: /^All years$/ }).click();
  await page.waitForTimeout(300);
  check('sector season: All years again', (await heads())[1] === '2012');
  check('sector season: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();
}

/** Sectors → Seasonality when the server is slow or fails: the table stays while a list is read, a failed list says so, Refresh asks again. */
async function sectorSeasonTrouble(browser) {
  const doc = layout(CHART, { type: 'sectors', view: 'sector', metric: 'change', chosen: '', season: true });
  let asked = 0;
  let fail = true;
  let release = () => {};
  const { context, page, errors } = await open(browser, {}, async () => null, { 'tradoor:workspace': JSON.stringify(doc) }, async (ctx) => {
    await ctx.route('**/api/sector-seasonality?*', async (route) => {
      asked++;
      return route.fallback();
    });
    await ctx.route('**/api/sector-seasonality/stocks?*', async (route) => {
      if (fail) return route.fulfill({ status: 500, contentType: 'application/json', body: '{"error":"the disk is busy"}' });
      await new Promise((r) => (release = r));
      return route.fallback();
    });
  });
  await page.waitForSelector('.sse-grid tbody tr', { timeout: 8000 });
  await page.locator('.sse-grid tbody tr:not(.sse-ref) .sse-n').first().click();
  await page.waitForTimeout(800);
  const said = (await page.locator('.sse-drawer').textContent().catch(() => '')) ?? '';
  check('sector season: a list that failed says so, the panel still there', /Stocks not loaded/.test(said) && (await page.locator('.panel-error').count()) === 0 && (await page.locator('.sse-grid').isVisible()), said.slice(0, 120));
  await page.keyboard.press('Escape');
  fail = false;
  await page.locator('.sse-grid tbody tr:not(.sse-ref) .sse-n').nth(1).click();
  await page.waitForTimeout(500);
  const reading = (await page.locator('.sse-drawer').textContent().catch(() => '')) ?? '';
  check('sector season: the table stays while a list is read', (await page.locator('.sse-grid').isVisible()) && /Reading its stocks/.test(reading), reading.slice(0, 120));
  release();
  await page.waitForTimeout(500);
  const before = asked;
  await page.locator('.sx .toolbar button[data-tip="Refresh these figures"]').click();
  await page.waitForTimeout(800);
  check('sector season: Refresh asks the server again', asked > before && (await page.locator('.sse-grid tbody tr').count()) > 0, `${before} → ${asked}`);
  check('sector season trouble: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();
}

async function regimeSwitch(browser) {
  let server = false;
  let refuse = false;
  const puts = [];
  const { context, page, errors } = await open(browser, { type: 'regime' }, async () => null, { 'tradoor:regimeScale': '1' }, async (ctx) => {
    await ctx.route('**/api/trade/settings', async (route) => {
      const req = route.request();
      if (req.method() === 'PUT') {
        const body = req.postDataJSON();
        puts.push(body);
        if (refuse) return route.fulfill({ status: 500, contentType: 'application/json', body: '{"error":"busy"}' });
        if (typeof body?.regimeScale === 'boolean') server = body.regimeScale;
      }
      return route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify({ capital: 10_00_000, mode: 'confirm', paper: true, regimeScale: server }) });
    });
  });
  const box = page.locator('.rg-scale input[type=checkbox]');
  await box.waitFor({ timeout: 8000 });
  await page.waitForTimeout(600);
  const local = () => page.evaluate(() => localStorage.getItem('tradoor:regimeScale'));
  check('regime switch: the browser’s old “on” moved to the server once', puts.length === 1 && puts[0].regimeScale === true && server === true, JSON.stringify(puts));
  check('regime switch: the local copy cleared', (await local()) === null, String(await local()));
  check('regime switch: shown on', await box.isChecked());
  const words = (await page.locator('.rg-scale .rg-dim').textContent()) ?? '';
  check('regime switch: says it applies to Auto mode too', /Auto mode places by itself/.test(words) && !/not scaled/.test(words), words.slice(0, 160));
  await page.reload({ waitUntil: 'load' });
  await box.waitFor({ timeout: 8000 });
  await page.waitForTimeout(600);
  check('regime switch: still on after a reload, from the server', (await box.isChecked()) && puts.length === 1, `${await box.isChecked()} · ${puts.length} writes`);
  await box.click();
  await page.waitForTimeout(500);
  check('regime switch: turned off, written to the server', server === false && puts.at(-1)?.regimeScale === false, JSON.stringify(puts.at(-1)));
  await page.reload({ waitUntil: 'load' });
  await box.waitFor({ timeout: 8000 });
  await page.waitForTimeout(600);
  check('regime switch: still off after a reload', !(await box.isChecked()) && (await local()) === null);
  await box.click();
  await page.waitForTimeout(500);
  check('regime switch: on again, written', server === true && (await box.isChecked()));
  // The server refuses a change: the switch goes back to what it holds, and says so.
  refuse = true;
  await box.click();
  await page.waitForTimeout(500);
  const alert = ((await page.locator('.rg-scale [role=alert]').textContent().catch(() => '')) ?? '').trim();
  check('regime switch: a refused change is put back, said so', server === true && (await box.isChecked()) && /did not take/.test(alert), `${await box.isChecked()} · ${alert}`);
  check('regime switch: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();
}

/** The newest indicator pane, as a picture: from its legend's top to the time axis. */
async function paneShot(page, path) {
  const box = await page.locator('.chartcol .canvasbox').first().boundingBox();
  const top = await page.locator('.chartcol .pane-legend').last().evaluate((e) => e.getBoundingClientRect().top - 3);
  await page.evaluate(() => document.querySelectorAll('.study-settings, .cpop').forEach((e) => (e.style.visibility = 'hidden')));
  const png = await page.screenshot({ clip: { x: box.x, y: top, width: box.width, height: box.y + box.height - 22 - top }, ...(path ? { path } : {}) });
  await page.evaluate(() => document.querySelectorAll('.study-settings, .cpop').forEach((e) => (e.style.visibility = '')));
  return png;
}

/**
 * Plot types (owner, 2026-12-21: "Add different visualization options like Line, Area, Columns, Histogram for indicators
 * just like TradingView"): each plot's row on the Style tab has a Plot type, its own chosen to start with. RSI Ribbon's RSI 1
 * set to Columns changes its pane, is kept with the layout and is still Columns after a reload; its fills turned off leave
 * its lines; Trend Strength's areas as lines; Pocket Pivot Volume's bars as a line. `--plot-shots DIR` keeps pictures.
 */
async function plotTypes(browser) {
  const dir = args.includes('--plot-shots') ? args[args.indexOf('--plot-shots') + 1] : null;
  const shotPath = (name) => (dir ? `${dir}/${name}.png` : undefined);
  const settle = (page) => page.waitForTimeout(1500);
  const openStyle = async (page, name) => {
    await page.locator('.chartcol .legend .layer', { hasText: name }).first().locator('button[aria-label="Settings"]').click({ timeout: 6000, force: true });
    await page.waitForSelector('.study-settings', { timeout: 6000 });
    await page.waitForTimeout(400);
    await page.locator('.study-settings [role=tab], .study-settings button', { hasText: /^Style$/ }).first().click({ timeout: 4000 });
    await page.waitForSelector('.study-settings .dplot-group', { timeout: 6000 });
  };
  const ok = async (page) => {
    await page.locator('.study-settings button.primary', { hasText: 'Ok' }).click();
    await settle(page);
  };
  const typeOf = (page, key) => page.locator(`.study-settings .dplot-group[data-plot="${key}"] select.dtype`);
  const stored = (page) => page.evaluate(() => JSON.parse(localStorage.getItem('tradoor:workspace') ?? '{}').panels?.['p-flow']?.studyStyles ?? {});

  // RSI Ribbon: RSI 1 as Columns.
  {
    const { context, page, errors } = await open(browser, { ...CHART, studies: 'fx-tradoor.rsiribbon', legendShut: false }, async () => null);
    await settle(page);
    await page.mouse.move(5, 5);
    const before = await paneShot(page, shotPath('rsi-ribbon-own'));
    await openStyle(page, 'RSI Ribbon');
    const types = await page.locator('.study-settings select.dtype').evaluateAll((els) => els.map((e) => ({ plot: e.closest('.dplot-group')?.dataset.plot, value: e.value, own: e.selectedOptions[0]?.textContent ?? '' })));
    check('plot types: RSI Ribbon\'s plots each offer a type, its own chosen', types.length >= 4 && types.every((t) => /its own/.test(t.own)), JSON.stringify(types));
    const area = types.find((t) => t.plot === 'p3');
    check('plot types: RSI 2 area starts as an area', area?.value === '6', JSON.stringify(area));
    const fills = await page.locator('.study-settings .dplot-group[data-plot^="f"]').evaluateAll((els) => els.map((e) => e.textContent?.trim() ?? ''));
    check('plot types: RSI Ribbon\'s fills each a row', fills.length === 3 && fills.some((t) => /RSI 1 to RSI 2/.test(t)), JSON.stringify(fills));
    await typeOf(page, 'p0').selectOption('7');
    await settle(page);
    await page.mouse.move(5, 5);
    const columns = await paneShot(page, shotPath('rsi-ribbon-rsi1-columns'));
    if (dir) await page.locator('.study-settings').screenshot({ path: shotPath('rsi-ribbon-style-tab') });
    check('plot types: RSI 1 as Columns changes the pane', Buffer.compare(before, columns) !== 0);
    const key = Object.keys(await stored(page)).find((k) => k.endsWith('/p0'));
    check('plot types: kept with the layout', key !== undefined && (await stored(page))[key].endsWith(',7'), JSON.stringify(await stored(page)));
    // Its fills off: its lines alone.
    for (const k of ['f0', 'f1', 'f2']) await page.locator(`.study-settings .dplot-group[data-plot="${k}"] input[type=checkbox]`).uncheck();
    await settle(page);
    await page.mouse.move(5, 5);
    const bare = await paneShot(page, shotPath('rsi-ribbon-fills-off'));
    check('plot types: RSI Ribbon\'s fills off change the pane', Buffer.compare(columns, bare) !== 0);
    await ok(page);
    await page.reload();
    await page.waitForSelector('.tabs .panelbody', { timeout: 15_000 });
    await page.waitForTimeout(3000);
    await openStyle(page, 'RSI Ribbon');
    check('plot types: after a reload RSI 1 is still Columns', (await typeOf(page, 'p0').inputValue()) === '7');
    check('plot types: after a reload its fills are still off', !(await page.locator('.study-settings .dplot-group[data-plot="f1"] input[type=checkbox]').isChecked()));
    // Defaults puts it back as it was.
    await page.locator('.study-settings button', { hasText: /^Defaults/ }).click();
    await page.locator('.study-settings [role=menuitem]', { hasText: 'Reset settings' }).click();
    await settle(page);
    check('plot types: Reset settings brings its own type back', (await typeOf(page, 'p0').inputValue()) === '2' && Object.keys(await stored(page)).every((k) => !k.endsWith('/p0')), JSON.stringify(await stored(page)));
    check('plot types: no page errors with RSI Ribbon', errors.length === 0, errors.join(' | '));
    await context.close();
  }
  // Trend Strength: its four areas as lines.
  {
    const { context, page, errors } = await open(browser, { ...CHART, studies: 'fx-tradoor.trendstrength', legendShut: false }, async () => null);
    await settle(page);
    await page.mouse.move(5, 5);
    const before = await paneShot(page, shotPath('trend-strength-own'));
    await openStyle(page, 'Trend Strength');
    for (const k of ['p0', 'p1', 'p2', 'p3']) await typeOf(page, k).selectOption('1');
    await settle(page);
    await page.mouse.move(5, 5);
    const lines = await paneShot(page, shotPath('trend-strength-lines'));
    check('plot types: Trend Strength\'s areas as lines change the pane', Buffer.compare(before, lines) !== 0);
    await typeOf(page, 'p0').selectOption('7');
    await settle(page);
    await page.mouse.move(5, 5);
    await paneShot(page, shotPath('trend-strength-ema1-columns'));
    check('plot types: no page errors with Trend Strength', errors.length === 0, errors.join(' | '));
    await context.close();
  }
  // The chart's own volume: as a line, in its up and down colours.
  {
    const { context, page, errors } = await open(browser, { ...CHART, legendShut: false }, async () => null);
    await settle(page);
    await page.mouse.move(5, 5);
    const box = await page.locator('.chartcol .canvasbox').first().boundingBox();
    const foot = { x: box.x, y: box.y + box.height - 22 - 150, width: box.width - 80, height: 150 };
    const before = await page.screenshot({ clip: foot });
    await openStyle(page, 'Vol');
    const own = await typeOf(page, 'bars').inputValue();
    const offered = await typeOf(page, 'bars').locator('option').evaluateAll((els) => els.map((e) => e.value));
    check('plot types: the chart\'s volume starts as Columns, no breaks to offer', own === '7' && !offered.includes('2'), JSON.stringify({ own, offered }));
    await typeOf(page, 'bars').selectOption('1');
    await settle(page);
    await page.evaluate(() => document.querySelectorAll('.study-settings').forEach((e) => (e.style.visibility = 'hidden')));
    await page.mouse.move(5, 5);
    const line = await page.screenshot({ clip: foot, ...(dir ? { path: shotPath('volume-line') } : {}) });
    check('plot types: the chart\'s volume as a line changes the foot of the price pane', Buffer.compare(before, line) !== 0);
    await page.evaluate(() => document.querySelectorAll('.study-settings').forEach((e) => (e.style.visibility = '')));
    await typeOf(page, 'bars').selectOption('12');
    await settle(page);
    await page.evaluate(() => document.querySelectorAll('.study-settings').forEach((e) => (e.style.visibility = 'hidden')));
    await page.mouse.move(5, 5);
    const byVolume = await page.screenshot({ clip: foot, ...(dir ? { path: shotPath('volume-by-volume') } : {}) });
    check('plot types: and as columns by volume, unlike its plain columns or the line', Buffer.compare(before, byVolume) !== 0 && Buffer.compare(line, byVolume) !== 0);
    check('plot types: no page errors with the chart\'s volume', errors.length === 0, errors.join(' | '));
    await context.close();
  }
  // Pocket Pivot Volume: its bars as a line, then an area.
  {
    const { context, page, errors } = await open(browser, { ...CHART, studies: 'fx-tradoor.ppv', legendShut: false }, async () => null);
    await page.waitForTimeout(2500);
    await page.mouse.move(5, 5);
    const bars = await barShare(page);
    await paneShot(page, shotPath('ppv-own'));
    await openStyle(page, 'Pocket Pivot Volume');
    const own = await typeOf(page, 'p0').inputValue();
    check('plot types: Pocket Pivot Volume\'s bars start as Columns', own === '7', own);
    await typeOf(page, 'p0').selectOption('1');
    await settle(page);
    await page.mouse.move(5, 5);
    const line = await barShare(page);
    await paneShot(page, shotPath('ppv-line'));
    check('plot types: Pocket Pivot Volume as a line has no tall bars', line.median < bars.median / 2, JSON.stringify({ bars, line }));
    await typeOf(page, 'p0').selectOption('5');
    await settle(page);
    await page.mouse.move(5, 5);
    await paneShot(page, shotPath('ppv-area'));
    check('plot types: no page errors with Pocket Pivot Volume', errors.length === 0, errors.join(' | '));
    await context.close();
  }
}

/**
 * The bars trimmed (owner, 2026-12-22): the chart's toolbar without its exchange words, Info, Heatmap, Replay
 * and Backtest; those three in the bar at the foot, working the chart in use; the info box taken off and added
 * from the indicators; each bar put away by its eye, back by the page's edge or Alt+Shift+H, kept over a reload.
 */
async function quietBars(browser) {
  const { context, page, errors } = await open(browser, { ...CHART, legendShut: false }, async () => null);
  const dir = args.includes('--quiet-shot') ? args[args.indexOf('--quiet-shot') + 1] : null;
  const shot = (name) => (dir ? page.screenshot({ path: `${dir}/quiet-${name}.png` }) : null);
  await page.waitForSelector('.chartcol .stock-info', { timeout: 10_000 });
  await page.waitForTimeout(1500);
  const words = await page.locator('.chartcol > .toolbar').first().innerText();
  check('quiet bars: the toolbar without what moved', !/\b(EQ|NSE|Info|Heatmap|Replay|Backtest|Candles)\b/.test(words) && !/Stock alone/.test(words), words.replace(/\s+/g, ' '));
  check('quiet bars: the company logo stays', (await page.locator('.chartcol > .toolbar .venue').count()) === 1);
  check('quiet bars: Stock, short', (await page.locator('.chartcol .vs-nifty option').first().textContent()) === 'Stock');
  check('quiet bars: the chart type’s tip names it', /^Candles/.test((await page.locator('.chart-type').first().getAttribute('data-tip')) ?? ''));
  await shot('start');
  // The three at the foot.
  const foot = page.locator('.statusbar .chart-tools');
  await foot.locator('.tester-btn').click();
  await page.waitForSelector('.chartcol .bt', { timeout: 8000 });
  check('quiet bars: Backtest opens the tester, and reads as on', (await foot.locator('.tester-btn.on').count()) === 1);
  await foot.locator('.tester-btn').click();
  await page.waitForTimeout(300);
  check('quiet bars: and shuts it', (await page.locator('.chartcol .bt').count()) === 0);
  await foot.locator('.replay-btn').click();
  await page.waitForTimeout(300);
  check('quiet bars: Replay starts', (await foot.locator('.replay-btn.on').count()) === 1);
  await foot.locator('.replay-btn').click();
  await page.waitForTimeout(300);
  check('quiet bars: and ends', (await foot.locator('.replay-btn.on').count()) === 0);
  await foot.locator('.heat-btn').click();
  await page.waitForTimeout(600);
  const lit = (await foot.locator('.heat-btn.on').count()) === 1;
  await foot.locator('.heat-btn').click();
  await page.waitForSelector('.heatmenu', { timeout: 5000 });
  const menu = await page.locator('.heatmenu').boundingBox();
  const btn = await foot.locator('.heat-btn').boundingBox();
  check('quiet bars: Heatmap turns on, then opens its settings above itself, whole', lit && menu.y >= 0 && menu.y + menu.height <= btn.y, JSON.stringify([menu, btn]));
  await shot('heat');
  await page.keyboard.press('Escape');
  // The info box off, and back from the indicators.
  const row = page.locator('.chartcol .legend .layer', { hasText: 'Info box' });
  await row.hover();
  await row.locator('button').last().click();
  await page.waitForTimeout(300);
  check('quiet bars: the info box taken off, its row with it', (await row.count()) === 0 && (await page.locator('.stock-info').count()) === 0);
  await page.locator('.chartcol > .toolbar button[aria-label="Add an indicator"]').click();
  await page.waitForSelector('.ind', { timeout: 6000 });
  await page.keyboard.type('info box');
  await page.waitForTimeout(400);
  check('quiet bars: listed among the indicators', (await page.locator('.ind .iname').first().textContent()) === 'Info box');
  await shot('picker');
  await page.keyboard.press('Enter');
  await page.waitForTimeout(400);
  check('quiet bars: Enter adds it back', (await page.locator('.stock-info').count()) === 1);
  await page.keyboard.press('Escape');
  await page.keyboard.press('Escape');
  await page.waitForTimeout(300);
  // Each bar away by its eye.
  const main = () => page.locator('.shell > main').boundingBox();
  const seen = async (bar) => Number(await page.locator(`.show-bar.${bar}`).evaluate((e) => getComputedStyle(e).opacity)) > 0.9;
  const before = await main();
  await page.locator('.topbar .hide-bar').click();
  await page.locator('.statusbar .hide-bar').click();
  await page.mouse.move(700, 500);
  await page.waitForTimeout(400);
  const all = await main();
  check('quiet bars: the workspace takes the whole page', before.y > 20 && all.y === 0 && all.height === 1000, JSON.stringify([before, all]));
  check('quiet bars: with nothing of the bars showing', !(await seen('top')) && !(await seen('foot')));
  await shot('hidden');
  await page.waitForTimeout(900);
  await page.reload();
  await page.waitForSelector('.tabs .panelbody', { timeout: 15_000 });
  await page.waitForTimeout(800);
  check('quiet bars: still away after a reload', (await main()).height === 1000);
  await page.mouse.move(700, 400);
  await page.mouse.move(700, 3);
  await page.waitForTimeout(300);
  check('quiet bars: the page’s top edge shows its eye alone', (await seen('top')) && !(await seen('foot')));
  await shot('edge');
  await page.locator('.show-bar.top').click();
  await page.mouse.move(700, 400);
  await page.mouse.move(700, 997);
  await page.waitForTimeout(300);
  await page.locator('.show-bar.foot').click();
  await page.waitForTimeout(200);
  check('quiet bars: both back', JSON.stringify(await main()) === JSON.stringify(before));
  await page.mouse.move(700, 500);
  await page.keyboard.press('Alt+Shift+KeyH');
  await page.waitForTimeout(200);
  const keyed = (await main()).height === 1000;
  await page.keyboard.press('Alt+Shift+KeyH');
  await page.waitForTimeout(200);
  check('quiet bars: Alt+Shift+H, away and back', keyed && (await main()).height === before.height);
  // Chart types starred into the toolbar, as timeframes are.
  await page.locator('.chartcol .chart-type').click();
  for (const name of ['Line', 'Candles']) await page.locator('.type-menu .type-row', { hasText: name }).filter({ hasNotText: 'Volume' }).locator('.fav').click();
  const favs = page.locator('.chartcol .type-fav');
  check('starred types: the menu stays, two buttons in the bar in its order', (await page.locator('.type-menu').count()) === 1 && (await favs.evaluateAll((l) => l.map((b) => b.dataset.tip).join())) === 'Candles,Line');
  await shot('stars');
  await page.keyboard.press('Escape');
  await favs.nth(1).click();
  await page.waitForTimeout(1200);
  check('starred types: a click picks it, lit', (await favs.nth(1).getAttribute('aria-pressed')) === 'true' && (await favs.nth(0).getAttribute('aria-pressed')) === 'false');
  await shot('line');
  await page.reload();
  await page.waitForSelector('.chartcol .type-fav', { timeout: 15_000 });
  check('starred types: kept over a reload', (await favs.count()) === 2 && (await favs.nth(1).getAttribute('aria-pressed')) === 'true');
  await page.locator('.chartcol .chart-type').click();
  await page.locator('.type-menu .fav.on').first().click();
  await page.locator('.type-menu .fav.on').first().click();
  check('starred types: and taken out again', (await favs.count()) === 0);
  check('quiet bars: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();
}

/**
 * Bars (owner, 2026-12-22): picked in the chart type menu, which stays open for their two ticks; HLC and
 * Volume bars each change the picture, are kept after a reload, and Candles gives the candles back.
 */
async function barsType(browser) {
  const { context, page, errors } = await open(browser, { ...CHART, hidden: 'volume' }, async () => null);
  await page.waitForTimeout(2000);
  const box = await page.locator('.chartcol .canvasbox').first().boundingBox();
  const dir = args.includes('--bars-shot') ? args[args.indexOf('--bars-shot') + 1] : null;
  const shot = async (name) => { await page.mouse.move(5, 5); await page.waitForTimeout(500); return page.screenshot({ clip: { x: box.x + 10, y: box.y + 260, width: box.width - 480, height: 420 }, ...(dir ? { path: `${dir}/${name}.png` } : {}) }); };
  const menu = page.locator('.type-menu');
  const pick = async (name) => { if (!(await menu.count())) await page.locator('.chartcol .chart-type').first().click(); await menu.locator('button', { hasText: name }).first().click(); };
  const shut = async () => { if (await menu.count()) await page.keyboard.press('Escape'); };
  const candles = await shot('candles');
  await pick('Bars');
  check('bars: the menu stays for their ticks', (await menu.locator('.type-opts input').count()) === 2);
  await shut();
  const ohlc = await shot('ohlc');
  check('bars: drawn unlike candles', Buffer.compare(candles, ohlc) !== 0);
  await page.locator('.chartcol .chart-type').first().click();
  await menu.locator('.type-opts label', { hasText: 'HLC' }).locator('input').check();
  await shut();
  const hlc = await shot('hlc');
  check('bars: HLC leaves the open out', Buffer.compare(ohlc, hlc) !== 0);
  await page.locator('.chartcol .chart-type').first().click();
  await menu.locator('.type-opts label', { hasText: 'Volume bars' }).locator('input').check();
  await shut();
  const vol = await shot('hlc-volume');
  check('bars: thick by volume', Buffer.compare(hlc, vol) !== 0);
  await pick('Candles');
  await shut();
  check('bars: and candles come back as they were', Buffer.compare(candles, await shot('back')) === 0);
  await pick('Bars');
  await shut();
  check('bars: their ticks remembered', Buffer.compare(vol, await shot('again')) === 0);
  await page.waitForTimeout(900);
  await page.reload();
  await page.waitForSelector('.tabs .panelbody', { timeout: 15_000 });
  const kept = await page.evaluate(() => { const p = Object.values(JSON.parse(localStorage.getItem('tradoor:workspace') ?? '{}').panels ?? {})[0] ?? {}; return [p.bars, p.barHlc, p.barVol]; });
  check('bars: kept after a reload', JSON.stringify(kept) === '[true,true,true]', JSON.stringify(kept));
  check('bars: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();
}

/** Volume candles: side by side as they come, over one another where asked (Chart settings), and kept so.
 *  `--volc-shot DIR` keeps pictures. */
async function volumeCandles(browser) {
  const dir = args.includes('--volc-shot') ? args[args.indexOf('--volc-shot') + 1] : null;
  const { context, page, errors } = await open(browser, { ...CHART, volCandles: true, studies: 'fx-tradoor.ppv' }, async () => null);
  await page.waitForTimeout(2000);
  const box = await page.locator('.chartcol .canvasbox').first().boundingBox();
  const shot = async (name) => { await page.mouse.move(5, 5); await page.waitForTimeout(600); return page.screenshot({ clip: { x: box.x + 10, y: box.y + 60, width: box.width - 480, height: box.height - 100 }, ...(dir ? { path: `${dir}/volc-${name}.png` } : {}) }); };
  const dialog = page.locator('.dialog.cs-dialog');
  const seg = (name) => dialog.getByRole('button', { name, exact: true }).or(dialog.getByRole('radio', { name, exact: true })).first();
  const settings = async () => { await page.locator('.chartcol .cs-gear').click(); await dialog.waitFor({ timeout: 6000 }); await page.locator('.cs-dialog .set-nav button', { hasText: 'Candles' }).click(); await page.waitForTimeout(400); };
  const size = dialog.locator('input[aria-label="Candle size"]');
  const beside = await shot('beside');
  await settings();
  if (dir) await page.screenshot({ path: `${dir}/volc-settings.png` });
  check('volume candles: side by side as they come, no size of their own', (await seg('Side by side').count()) === 1 && (await size.count()) === 0 && (await seg('Last 100 bars').count()) === 1);
  await seg('Overlapping').click();
  await page.waitForTimeout(300);
  check('volume candles: overlapping, their size and the visible range are offered', (await size.count()) === 1 && (await seg('Visible range').count()) === 1);
  await dialog.locator('footer button', { hasText: /^Close$/ }).first().click();
  const over = await shot('over');
  check('volume candles: drawn otherwise', Buffer.compare(beside, over) !== 0);
  await page.waitForTimeout(900);
  await page.reload();
  await page.waitForSelector('.tabs .panelbody', { timeout: 15_000 });
  await page.waitForTimeout(2000);
  const kept = await page.evaluate(() => Object.values(JSON.parse(localStorage.getItem('tradoor:workspace')).panels)[0].chartTheme?.volOverlap);
  await settings();
  check('volume candles: overlapping kept after a reload', kept === '1' && (await size.count()) === 1, String(kept));
  await dialog.locator('footer button', { hasText: /^Close$/ }).first().click();
  await shot('reload');
  await settings();
  await seg('Side by side').click();
  await dialog.locator('footer button', { hasText: /^Close$/ }).first().click();
  check('volume candles: and side by side again', Buffer.compare(over, await shot('back')) !== 0);
  check('volume candles: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();
}

/**
 * TradingView's keys and gestures: Cmd or Ctrl + drag copies a drawing (a text, a line, a mark of Markup's) and
 * leaves it, several picked go together as one step to undo, the arrows move what is picked or the chart, a
 * timeframe typed, the scales, a date, the alert, the watchlist, the next chart. `--keys-shot DIR` keeps pictures.
 */
async function tvShortcuts(browser) {
  const dir = args.includes('--keys-shot') ? args[args.indexOf('--keys-shot') + 1] : null;
  const store = drawingStore();
  const { context, page, sent, errors } = await open(browser, { ...CHART }, async (path, body) => (path === '/api/alerts' ? { body: { alert: { id: 'a1', ...body } } } : store.answer(path, body)), undefined, store.before);
  await page.waitForTimeout(1200);
  const canvas = page.locator('.chartcol .canvasbox').first();
  const box = await canvas.boundingBox();
  const state = () => page.evaluate(() => Object.values(JSON.parse(localStorage.getItem('tradoor:workspace')).panels).find((p) => p.type === 'chart'));
  const key = async (k, ms = 500) => { await page.keyboard.press(k); await page.waitForTimeout(ms); };
  const [x, y] = [box.x + box.width * 0.3, box.y + box.height * 0.6];
  const bare = () => page.mouse.click(box.x + 40, box.y + box.height - 60);
  const drag = async (x0, y0, x1, y1, hold) => {
    await page.mouse.move(x0, y0);
    if (hold) await page.keyboard.down(hold);
    await page.mouse.down();
    await page.mouse.move(x1, y1, { steps: 10 });
    await page.mouse.up();
    if (hold) await page.keyboard.up(hold);
    await page.waitForTimeout(700);
  };
  // A text, copied by Cmd + drag; and by Ctrl.
  await key('Alt+KeyN', 200);
  await page.mouse.click(x, y);
  await typeNote(page, 'Breakout zone');
  await bare();
  const text = structuredClone(store.list[0]);
  await drag(x + 40, y - 9, x + 60, y + 90, 'Meta');
  const texts = () => store.list.filter((d) => d.kind === 'text');
  check('tv keys: Cmd + drag makes a second text, the first where it was', texts().length === 2 && JSON.stringify(texts()[0].points) === JSON.stringify(text.points) && texts()[1].label === text.label && texts()[1].points[0].price < text.points[0].price, JSON.stringify(texts()));
  await drag(x + 60, y + 90, x + 60, y + 150, 'Control');
  check('tv keys: Ctrl + drag copies the copy', texts().length === 3 && texts()[2].points[0].price < texts()[1].points[0].price, String(texts().length));
  if (dir) await page.screenshot({ path: `${dir}/copies.png` });
  // A box round two of them, copied together; one undo takes both copies off.
  await bare();
  await drag(x - 60, y + 60, x + 260, y + 175, 'Control');
  if (dir) await page.screenshot({ path: `${dir}/picked.png` });
  await drag(x + 60, y + 90, x + 330, y + 90, 'Meta');
  check('tv keys: two picked by a box are copied together', texts().length === 5, String(texts().length));
  await key('Control+z', 700);
  check('tv keys: one undo takes both copies off', !!sent['/api/drawings/4'] && !!sent['/api/drawings/5'], Object.keys(sent).join(' '));
  // Picked by a click, an arrow moves it, saved once when it rests.
  await bare();
  await page.mouse.click(x + 40, y - 9);
  await page.waitForTimeout(300);
  const saves = (sent['/api/drawings/1'] ?? []).length;
  for (let i = 0; i < 5; i++) await key('ArrowUp', 40);
  await page.waitForTimeout(900);
  check('tv keys: the arrows move what is picked, saved once', store.list[0].points[0].price > text.points[0].price && sent['/api/drawings/1'].length === saves + 1, JSON.stringify([store.list[0].points, sent['/api/drawings/1']?.length, saves]));
  await key('Control+z', 700);
  check('tv keys: and undone in one', Math.abs(store.list[0].points[0].price - text.points[0].price) < 1e-9);
  // Cmd + drag on the bare chart does not pan it, a middle click takes a drawing off.
  await bare();
  await page.mouse.click(x + 40, y - 9, { button: 'middle' });
  await page.waitForTimeout(500);
  check('tv keys: a middle click deletes', sent['/api/drawings/1'].length === saves + 3, String(sent['/api/drawings/1'].length));
  // The chart itself: an arrow scrolls it, the timeframe stays.
  const was = await canvas.screenshot();
  await key('Control+ArrowLeft');
  check('tv keys: Ctrl + ← moves the chart', !was.equals(await canvas.screenshot()));
  await key('ArrowLeft');
  await page.waitForTimeout(600);
  check('tv keys: ← leaves the timeframe', (await state()).timeframe === '1d');
  await key('Shift+ArrowRight', 900);
  check('tv keys: Shift + → is the next timeframe', (await state()).timeframe === '2d', (await state()).timeframe);
  await key('1');
  await page.keyboard.type('D');
  if (dir) await page.screenshot({ path: `${dir}/interval.png` });
  await key('Enter', 900);
  check('tv keys: a timeframe typed', (await state()).timeframe === '1d' && (await page.locator('.dialog').count()) === 0, (await state()).timeframe);
  await key('Alt+KeyL', 900);
  check('tv keys: Alt + L logarithmic', (await state()).log === true);
  await key('Alt+KeyP', 900);
  check('tv keys: Alt + P percent', (await state()).pct === true);
  await key('Alt+KeyP', 900);
  // A date: the chart goes there.
  const now = await canvas.screenshot();
  await key('Alt+KeyG');
  const back = new Date(Date.now() - 150 * 86_400_000).toISOString().slice(0, 10);
  await page.locator('.dialog input[type="date"]').fill(back);
  if (dir) await page.screenshot({ path: `${dir}/date.png` });
  await key('Enter', 700);
  check('tv keys: Alt + G goes to a date', (await page.locator('.dialog').count()) === 0 && !now.equals(await canvas.screenshot()));
  await key('Alt+KeyR');
  await page.mouse.move(x, y - 100);
  await page.waitForTimeout(300);
  await key('Alt+KeyA', 700);
  check('tv keys: Alt + A sets an alert at the pointer', (sent['/api/alerts'] ?? []).length === 1, Object.keys(sent).join(' '));
  await key('Control+Alt+KeyH');
  check('tv keys: Ctrl + Alt + H hides the drawings', await page.evaluate(() => JSON.parse(localStorage.getItem('tradoor:chartView')).hideDrawings));
  await key('Control+Alt+KeyH');
  await key('/');
  check('tv keys: / opens the indicators', (await page.locator('.dialog.picker, .dialog').count()) === 1 && (await page.locator('.dialog input').count()) > 0);
  await key('Escape');
  await key('.');
  check('tv keys: . opens the layouts', (await page.locator('.topbar .menu').count()) === 1);
  await key('.');
  await key('Alt+Shift+KeyR', 200);
  if (dir) await page.screenshot({ path: `${dir}/rect.png` });
  await page.mouse.click(box.x + 80, y + 150);
  await page.mouse.click(box.x + 200, y + 220);
  await page.waitForTimeout(600);
  check('tv keys: Alt + Shift + R draws a rectangle', store.list.at(-1).kind === 'rect', store.list.at(-1).kind);
  // Markup's text: Cmd + drag, whatever the tool.
  await key('Alt+Shift+KeyD', 700);
  await key('t', 200);
  await page.mouse.click(x, y - 250);
  await page.waitForTimeout(300);
  await page.keyboard.type('Watch this');
  await key('Escape', 200);
  await key('p', 200);
  await drag(x + 20, y - 245, x + 60, y - 120, 'Meta');
  const marks = await page.evaluate(() => [...document.querySelectorAll('.mk-art [data-mark="text"]')].map((e) => [e.textContent, Math.round(e.getBoundingClientRect().top)]));
  check('tv keys: Cmd + drag copies a Markup text', marks.length === 2 && marks[0][0] === marks[1][0] && Math.abs(marks[1][1] - marks[0][1] - 125) < 3, JSON.stringify(marks));
  if (dir) await page.screenshot({ path: `${dir}/markup.png` });
  await key('Control+z', 300);
  check('tv keys: and undone', (await page.locator('.mk-art [data-mark="text"]').count()) === 1);
  await key('Alt+Shift+KeyD');
  await key('?');
  await page.waitForSelector('.hk-keys');
  if (dir) await page.screenshot({ path: `${dir}/help.png` });
  check('tv keys: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();
}

/** Two charts and a watchlist: Tab walks the charts, Alt + W keeps a market, Alt + click fills the workspace. */
async function tvLayoutKeys(browser) {
  const { context, page, errors } = await open(browser, { ...CHART }, async () => null, {}, async (ctx) => {
    await ctx.addInitScript((doc) => localStorage.setItem('tradoor:workspace', JSON.stringify(doc)), {
      ...workspace({ type: 'chart' }),
      root: { kind: 'split', id: 'split-k', dir: 'row', sizes: [0.4, 0.4, 0.2], children: ['a', 'b', 'w'].map((p) => ({ kind: 'tabs', id: `tabs-${p}`, panels: [`p-${p}`], active: `p-${p}` })) },
      panels: { 'p-a': { type: 'chart', market: MOCK_STOCK, timeframe: '1d' }, 'p-b': { type: 'chart', market: MOCK_STOCK, timeframe: '1d' }, 'p-w': { type: 'watchlist', market: MOCK_STOCK, markets: [], collapsed: [], flags: {} } },
    });
  });
  await page.waitForTimeout(1500);
  const slot = () => page.evaluate(() => document.querySelector('.statusbar .caps')?.textContent + '|' + [...document.querySelectorAll('.group.focused, .tabs.focused, .panel.focused, [data-focused]')].length);
  const charts = page.locator('.canvasbox[data-slot]');
  const a = await charts.nth(0).boundingBox();
  await page.mouse.click(a.x + 60, a.y + a.height - 80);
  await page.waitForTimeout(200);
  // The key acts on the chart Tab went to: its price scale turns over.
  await page.keyboard.press('Tab');
  await page.keyboard.press('Alt+KeyI');
  await page.waitForTimeout(900);
  const inverted = () => page.evaluate(() => { const p = JSON.parse(localStorage.getItem('tradoor:workspace')).panels; return ['p-a', 'p-b'].map((k) => p[k].invert === true); });
  check('tv layout keys: Tab goes to the next chart', JSON.stringify(await inverted()) === '[false,true]', `${JSON.stringify(await inverted())} ${await slot()}`);
  await page.keyboard.press('Shift+Tab');
  await page.keyboard.press('Alt+KeyI');
  await page.waitForTimeout(900);
  check('tv layout keys: Shift + Tab back', JSON.stringify(await inverted()) === '[true,true]', JSON.stringify(await inverted()));
  await page.keyboard.press('Alt+KeyW');
  await page.waitForTimeout(500);
  check('tv layout keys: Alt + W says the market is in the watchlist', /watchlist/.test((await page.locator('.toasts').textContent()) ?? ''), await page.locator('.toasts').textContent());
  await page.keyboard.down('Alt');
  await page.mouse.click(a.x + 80, a.y + a.height - 80);
  await page.keyboard.up('Alt');
  await page.waitForTimeout(600);
  const wide = await charts.first().boundingBox();
  check('tv layout keys: Alt + click fills the workspace with the chart', wide.width > a.width * 1.8, `${a.width} → ${wide.width}`);
  check('tv layout keys: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();
}

/**
 * A drawing under the pointer (owner, 2026-12-22: "we just hover it and it gets highlighted … single click and
 * move it"): with nothing picked, the pointer on a trend line reads as a move, one press and drag moves it, on a
 * text too, and the same press on bare chart beside it still pans.
 */
async function hoverDrag(browser) {
  const store = drawingStore();
  const { context, page, errors } = await open(browser, { ...CHART }, async (path, body) => store.answer(path, body), undefined, store.before);
  await page.waitForTimeout(1500);
  const canvas = page.locator('.chartcol .canvasbox').first();
  const box = await canvas.boundingBox();
  const [x, y] = [box.x + box.width * 0.35, box.y + box.height * 0.6];
  const cursor = () => canvas.evaluate((e) => getComputedStyle(e).cursor);
  const drop = async () => { await page.mouse.click(box.x + 60, box.y + box.height - 90); await page.waitForTimeout(250); };
  const drag = async (fx, fy, dy) => {
    await page.mouse.move(fx, fy);
    await page.waitForTimeout(150);
    const over = await cursor();
    await page.mouse.down();
    for (let k = 1; k <= 6; k++) await page.mouse.move(fx, fy + (dy * k) / 6);
    await page.mouse.up();
    await page.waitForTimeout(500);
    return over;
  };
  await page.keyboard.press('Alt+KeyT');
  await page.mouse.click(x, y);
  await page.mouse.click(x + 200, y);
  await page.waitForTimeout(600);
  const line = store.list.find((d) => d.kind === 'trendline');
  check('hover drag: a trend line drawn', !!line, JSON.stringify(store.list.map((d) => d.kind)));
  if (!line) return context.close();
  await drop();
  const was = line.points.map((p) => p.price);
  const over = await drag(x + 100, y, 60);
  const now = store.list.find((d) => d.id === line.id).points.map((p) => p.price);
  check('hover drag: the pointer on it reads as a move, nothing picked', over === 'move', over);
  check('hover drag: one press and drag moves it whole', now.every((p, i) => p < was[i]), JSON.stringify({ was, now }));
  await drop();
  // Beside it: the chart pans, the line stays at its prices.
  await drag(x + 100, y + 140, -40);
  check('hover drag: beside it the chart pans', JSON.stringify(store.list.find((d) => d.id === line.id).points.map((p) => p.price)) === JSON.stringify(now));
  check('hover drag: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();
}

/**
 * Drawing on indicator panes (owner, 2026-12-21: "Add the ability to draw using tools on the indicator panes too"): a
 * trend line and a horizontal line drawn in RSI Ribbon's, Trend Strength's and the native RSI's panes show there, are
 * saved with the pane's key (the script's kind, `pct` for RSI), are still there after a reload and drag on the pane's
 * values; a line on the candles is saved as before, with no pane; a long position started in a pane is not drawn and the
 * hint says why. `--panes-shot FILE` keeps a picture.
 */
async function drawOnPanes(browser) {
  const shotFile = args.includes('--panes-shot') ? args[args.indexOf('--panes-shot') + 1] : undefined;
  const store = drawingStore();
  const studies = 'fx-tradoor.rsiribbon,fx-tradoor.trendstrength,rsi:14';
  const { context, page, errors } = await open(browser, { ...CHART, studies, legendShut: false }, async (path, body) => store.answer(path, body), undefined, store.before);
  await page.waitForTimeout(2500);
  const canvas = page.locator('.chartcol .canvasbox').first();
  const box = await canvas.boundingBox();
  // Each lower pane, from its legend's top to the next one's (the last to the time axis), and its name.
  const panes = async () => {
    const rows = await page.evaluate(() => [...document.querySelectorAll('.chartcol .pane-legend')].map((e) => ({ top: Number.parseFloat(e.style.top) - 3, name: e.textContent ?? '' })));
    return rows.map((r, i) => ({ ...r, bottom: rows[i + 1]?.top ?? box.height - 24 }));
  };
  const lower = await panes();
  check('draw on panes: three indicator panes', lower.length === 3, JSON.stringify(lower));
  if (lower.length !== 3) return context.close();
  const want = [
    { find: /RSI Ribbon/, key: 'fx-tradoor.rsiribbon' },
    { find: /Trend Strength/, key: 'fx-tradoor.trendstrength' },
    { find: /^\s*RSI\b(?! Ribbon)/, key: 'pct' },
  ].map((w) => ({ ...w, pane: lower.find((p) => w.find.test(p.name)) }));
  check('draw on panes: each pane found by its legend', want.every((w) => w.pane), JSON.stringify(lower.map((p) => p.name)));
  if (!want.every((w) => w.pane)) return context.close();
  const away = async () => {
    await page.mouse.move(box.x + box.width / 2, box.y - 40);
    await page.waitForTimeout(500);
  };
  const shot = async () => {
    await away();
    return canvas.screenshot();
  };
  // How many pixels differ between two pictures inside a band of rows.
  const changed = (a, b, top, bottom) =>
    page.evaluate(
      async ([a, b, top, bottom]) => {
        const load = async (b64) => {
          const img = new Image();
          img.src = `data:image/png;base64,${b64}`;
          await img.decode();
          const c = document.createElement('canvas');
          [c.width, c.height] = [img.width, img.height];
          const k = c.getContext('2d');
          k.drawImage(img, 0, 0);
          return k.getImageData(0, 0, img.width, img.height);
        };
        const [p, q] = [await load(a), await load(b)];
        const k = p.height / document.querySelector('.chartcol .canvasbox').getBoundingClientRect().height;
        let n = 0;
        for (let y = Math.round(top * k); y < Math.min(p.height, Math.round(bottom * k)); y++)
          for (let x = 0; x < p.width * 0.85; x++) {
            const i = (y * p.width + x) * 4;
            if (Math.abs(p.data[i] - q.data[i]) + Math.abs(p.data[i + 1] - q.data[i + 1]) + Math.abs(p.data[i + 2] - q.data[i + 2]) > 60) n++;
          }
        return n;
      },
      [a.toString('base64'), b.toString('base64'), top, bottom],
    );
  const before = await shot();
  for (const w of want) {
    const { top, bottom } = w.pane;
    const h = bottom - top;
    // A trend line dragged across the pane, then a horizontal line clicked in it.
    await page.keyboard.press('Alt+KeyT');
    const [ax, ay, bx, by] = [box.x + box.width * 0.25, box.y + top + h * 0.75, box.x + box.width * 0.45, box.y + top + h * 0.3];
    await page.mouse.move(ax, ay);
    await page.mouse.down();
    for (let i = 1; i <= 10; i++) await page.mouse.move(ax + ((bx - ax) * i) / 10, ay + ((by - ay) * i) / 10);
    await page.mouse.up();
    await page.waitForTimeout(600);
    await page.keyboard.press('Alt+KeyH');
    await page.mouse.click(box.x + box.width * 0.6, box.y + top + h * 0.5);
    await page.waitForTimeout(600);
    const mine = store.list.filter((d) => d.style.pane === w.key).map((d) => d.kind).sort();
    check(`draw on panes: ${w.key} keeps a trend line and a horizontal line`, mine.join() === 'horizontal,trendline', JSON.stringify(store.list.map((d) => [d.kind, d.style.pane])));
  }
  const after = await shot();
  for (const w of want) check(`draw on panes: drawn in ${w.key}'s pane`, (await changed(before, after, w.pane.top + 4, w.pane.bottom - 4)) > 150);
  // On the candles, as before: no pane.
  await page.keyboard.press('Alt+KeyT');
  const priceBottom = lower.reduce((m, p) => Math.min(m, p.top), box.height);
  await page.mouse.click(box.x + box.width * 0.2, box.y + priceBottom * 0.6);
  await page.mouse.click(box.x + box.width * 0.4, box.y + priceBottom * 0.4);
  await page.waitForTimeout(600);
  const onPrice = store.list.filter((d) => d.kind === 'trendline' && !('pane' in d.style));
  check('draw on panes: a line on the candles is saved with no pane', onPrice.length === 1, JSON.stringify(store.list.map((d) => [d.kind, d.style.pane])));
  // A position started in a pane: nothing drawn, and the hint says it goes on the price pane.
  const count = store.list.length;
  await page.keyboard.press('Alt+KeyU');
  await page.mouse.click(box.x + box.width * 0.5, box.y + want[0].pane.top + 30);
  await page.waitForTimeout(500);
  const hint = await page.locator('.chartcol .hint').first().textContent().catch(() => '');
  check('draw on panes: a position is not drawn in a pane, and the hint says why', store.list.length === count && /price pane/.test(hint ?? ''), JSON.stringify({ hint, n: store.list.length }));
  await page.keyboard.press('Escape');
  // Dragged: the horizontal line in RSI Ribbon's pane, picked and moved down 20 px, moves on its values.
  const ribbon = want[0].pane;
  const line = store.list.find((d) => d.kind === 'horizontal' && d.style.pane === 'fx-tradoor.rsiribbon');
  const was = line.points[0].price;
  const [hx, hy] = [box.x + box.width * 0.3, box.y + ribbon.top + (ribbon.bottom - ribbon.top) * 0.5];
  await page.mouse.click(hx, hy);
  await page.waitForTimeout(300);
  await page.mouse.move(hx, hy);
  await page.mouse.down();
  for (let i = 1; i <= 10; i++) await page.mouse.move(hx, hy + i * 2);
  await page.mouse.up();
  await page.waitForTimeout(700);
  const now = store.list.find((d) => d.id === line.id).points[0].price;
  check('draw on panes: a line in a script pane drags on its values', now < was && was - now < 60, JSON.stringify({ was, now }));
  // After a reload, from the server: each still in its pane.
  await page.reload();
  await page.waitForSelector('.tabs .panelbody', { timeout: 15_000 });
  await page.waitForTimeout(3000);
  const again = await shot();
  for (const w of want) check(`draw on panes: still in ${w.key}'s pane after a reload`, (await changed(before, again, w.pane.top + 4, w.pane.bottom - 4)) > 150);
  if (shotFile) await canvas.screenshot({ path: shotFile });
  check('draw on panes: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();
}

/** The workspace area on the page, and its marks as the layer draws them. */
const markupState = (page) => page.evaluate(() => {
  const box = (el) => {
    const r = el.getBoundingClientRect();
    return { x: r.left, y: r.top, w: r.width, h: r.height };
  };
  return {
    main: box(document.querySelector('.shell > main')),
    marks: [...document.querySelectorAll('.mk-art [data-mark]')].map((el) => ({ kind: el.dataset.mark, ...box(el), words: el.textContent })),
    handles: [...document.querySelectorAll('.mk-ui [data-h]')].map((el) => ({ at: el.dataset.h, ...box(el) })),
    layer: !!document.querySelector('.mk-layer'),
    inert: [...document.querySelectorAll('.shell > main > :not(.mk-layer)')].every((el) => el.inert),
  };
});

/** Of a PNG, how much of each box (fractions of the picture) is close to a colour, and its size. */
const sharesIn = (page, file, boxes) => page.evaluate(async ({ url, boxes }) => {
  const img = new Image();
  img.src = url;
  await img.decode();
  const c = document.createElement('canvas');
  [c.width, c.height] = [img.width, img.height];
  const g = c.getContext('2d');
  g.drawImage(img, 0, 0);
  const shares = boxes.map(({ x, y, w, h, rgb }) => {
    const d = g.getImageData(Math.round(x * img.width), Math.round(y * img.height), Math.max(1, Math.round(w * img.width)), Math.max(1, Math.round(h * img.height))).data;
    let n = 0;
    for (let i = 0; i < d.length; i += 4) if (Math.abs(d[i] - rgb[0]) + Math.abs(d[i + 1] - rgb[1]) + Math.abs(d[i + 2] - rgb[2]) < 60) n += 1;
    return n / (d.length / 4);
  });
  return { width: img.width, height: img.height, shares };
}, { url: `data:image/png;base64,${readFileSync(file).toString('base64')}`, boxes });

/** Markup's text in each of its fonts (owner, 2026-12-25): the frame fits the words, kept through a reload, and so in the picture. */
async function markupFonts(browser) {
  const dir = args.includes('--markup-shot') ? args[args.indexOf('--markup-shot') + 1] : null;
  const { context, page, errors } = await open(browser, { type: 'chart' }, async () => null);
  await page.waitForTimeout(1200);
  const start = async () => {
    await page.keyboard.press('Alt+Shift+D');
    await page.waitForSelector('.mk-layer', { timeout: 6000 });
    await page.waitForTimeout(300);
  };
  await start();
  const { main } = await markupState(page);
  await page.keyboard.press('t');
  check('markup fonts: a new text is in Jost', (await page.locator('.mk-face').innerText()).trim() === 'Jost');
  const sizes = await page.locator('.mk-bar [data-tip$="px high"]').evaluateAll((l) => l.map((e) => `${e.textContent.trim()} ${e.dataset.tip.match(/\d+/)[0]}`));
  check('markup fonts: XS is 12 px and S 14', sizes.slice(0, 2).join() === 'XS 12,S 14', sizes.join());
  await page.locator('.mk-bar .mk-w', { hasText: /^L$/ }).click();
  await page.locator('.mk-face').click();
  const names = await page.locator('.mk-faces button').allInnerTexts();
  const odd = [];
  for (const [i, name] of names.entries()) {
    await page.keyboard.press('t');
    await page.locator('.mk-faces button').nth(i).click();
    await page.mouse.click(main.x + 80, main.y + 90 + i * 62);
    await page.keyboard.type(`${name}: buy at ₹1,425 & wait`);
    await page.waitForTimeout(350);
    const typed = await page.locator('textarea.mk-type').evaluate((e) => [getComputedStyle(e).fontFamily, e.scrollWidth - e.clientWidth]);
    await page.keyboard.press('Escape');
    await page.waitForTimeout(150);
    const look = () => page.evaluate(() => {
      const t = [...document.querySelectorAll('.mk-art [data-mark="text"] text')].at(-1);
      const f = document.querySelector('.mk-ui .mk-frame').getBoundingClientRect();
      return [getComputedStyle(t).fontFamily, Math.round(f.width - 6 - t.getComputedTextLength())];
    });
    // Its file may still be coming: the frame is right once it has.
    let seen = await look();
    for (let n = 0; n < 25 && Math.abs(seen[1]) > 2; n += 1) {
      await page.waitForTimeout(100);
      seen = await look();
    }
    if (typed[0] !== seen[0] || typed[1] > 0 || Math.abs(seen[1]) > 2) odd.push([name, typed, seen]);
  }
  check('markup fonts: in each, typed and drawn alike, the frame as wide as the words', names.length === 6 && odd.length === 0, JSON.stringify(odd));
  const all = () => page.locator('.mk-art [data-mark="text"] text').evaluateAll((l) => l.map((e) => `${getComputedStyle(e).fontFamily} ${Math.round(e.getComputedTextLength())}`));
  const before = await all();
  check('markup fonts: each its own', new Set(before).size === 6, before.join(' | '));
  if (dir) await page.screenshot({ path: `${dir}/fonts-screen.png` });
  if (dir) {
    const [file] = await Promise.all([page.waitForEvent('download', { timeout: 60_000 }), page.locator('.mk-bar [data-tip^="Save the workspace"]').click()]);
    await file.saveAs(`${dir}/fonts-picture.png`);
  }
  await page.waitForTimeout(500);
  await page.reload();
  await page.waitForTimeout(1500);
  await start();
  await page.waitForTimeout(800);
  check('markup fonts: kept through a reload', JSON.stringify(await all()) === JSON.stringify(before), (await all()).join(' | '));
  check('markup fonts: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();
}

/** The part of the workspace a picture shows: less the drawing tools at its left and the row at its foot, where nothing else is in them. */
const pictured = (page, main) => page.evaluate((main) => {
  const seen = (sel) => [...document.querySelectorAll(sel)].map((e) => e.getBoundingClientRect()).filter((b) => b.width > 0 && b.height > 0);
  const things = [...seen('.canvasbox'), ...seen('.tabs:not(:has(.chartcol))'), ...seen('.mk-art [data-mark]')];
  const x = Math.max(main.x, ...seen('.rail').filter((b) => b.left - main.x < 8).map((b) => b.right));
  const foot = main.y + main.h;
  const y = Math.min(foot, ...seen('.rangebar').filter((b) => foot - b.bottom < 8).map((b) => b.top));
  const left = things.every((b) => b.left > x - 2) ? x : main.x;
  const bottom = things.every((b) => b.bottom < y + 2) ? y : foot;
  return { x: left, y: main.y, w: main.x + main.w - left, h: bottom - main.y };
}, main);

/** Markup's palette dragged by its head to the foot of the page, at the left: off the marks. */
const barAside = async (page) => {
  const b = await page.locator('.mk-head').boundingBox();
  if (b.x < 100) return;
  await page.mouse.move(b.x + 60, b.y + b.height / 2);
  await page.mouse.down();
  await page.mouse.move(70, 5_000, { steps: 3 });
  await page.mouse.up();
};

/** Markup's lines and boxes take two clicks, as the chart's tools do, or one drag (owner, 2026-12-25); its words have no edge around them. */
async function markupClicks(browser) {
  const dir = args.includes('--markup-shot') ? args[args.indexOf('--markup-shot') + 1] : null;
  const { context, page, errors } = await open(browser, { type: 'chart' }, async () => null);
  await page.waitForTimeout(1200);
  await page.keyboard.press('Alt+Shift+D');
  await page.waitForSelector('.mk-layer', { timeout: 6000 });
  await page.waitForTimeout(300);
  const { main } = await markupState(page);
  const at = (fx, fy) => [main.x + main.w * fx, main.y + main.h * fy];
  const marks = async (kind) => (await markupState(page)).marks.filter((m) => m.kind === kind);
  const odd = [];
  const tools = [['l', 'line'], ['a', 'arrow'], ['r', 'rect'], ['u', 'round'], ['o', 'ellipse']];
  for (const [i, [key, kind]] of tools.entries()) {
    const [x, y] = at(0.08 + i * 0.16, 0.35);
    await page.keyboard.press(key);
    await page.mouse.click(x, y);
    await page.mouse.move(x + 40, y + 30, { steps: 3 });
    await page.mouse.move(x + 90, y + 60, { steps: 3 });
    const follows = (await marks(kind))[0];
    await page.mouse.click(x + 90, y + 60);
    await page.mouse.move(x + 100, y + 160, { steps: 3 });
    const clicked = await marks(kind);
    // And dragged, as before.
    await page.mouse.move(x, y + 130);
    await page.mouse.down();
    await page.mouse.move(x + 90, y + 190, { steps: 4 });
    await page.mouse.up();
    const both = await marks(kind);
    const wide = (m) => m && m.w > 80 && m.w < 125 && m.h > 50 && m.h < 95;
    if (!(wide(follows) && clicked.length === 1 && wide(clicked[0]) && both.length === 2 && wide(both[1]))) odd.push([kind, follows, clicked, both]);
  }
  check('markup clicks: each line and box by click, move, click, and by a drag', odd.length === 0, JSON.stringify(odd).slice(0, 700));
  const count = async () => (await markupState(page)).marks.length;
  const all = await count();
  await page.keyboard.press('a');
  await page.mouse.click(...at(0.2, 0.85));
  await page.mouse.move(...at(0.4, 0.9), { steps: 3 });
  const begun = await count();
  await page.keyboard.press('Escape');
  check('markup clicks: Esc drops one only begun', begun === all + 1 && (await count()) === all, `${all} ${begun} ${await count()}`);
  await page.mouse.click(...at(0.2, 0.85));
  await page.mouse.move(...at(0.4, 0.9), { steps: 3 });
  await page.keyboard.press('t');
  check('markup clicks: so does taking another tool', (await count()) === all);
  await page.mouse.click(...at(0.45, 0.12));
  await page.keyboard.type('No edge');
  await page.keyboard.press('Escape');
  await page.waitForTimeout(150);
  const words = page.locator('.mk-art [data-mark="text"] text');
  const look = await words.evaluateAll((l) => l.map((e) => { const s = getComputedStyle(e); return [s.stroke, s.textShadow, s.filter]; }));
  check('markup text: plain letters, nothing around them', JSON.stringify(look) === '[["none","none","none"]]', JSON.stringify(look));
  // Three lines, wrapped: each way they can stand, as drawn and as typed.
  await page.locator('.mk-bar [data-tip^="Clear every"]').click();
  await page.keyboard.press('t');
  await page.mouse.click(...at(0.3, 0.3));
  await page.keyboard.type('Wait for a tight base near the 20 day line, then buy');
  await page.keyboard.press('Enter');
  await page.keyboard.type('Stop below');
  await page.keyboard.press('Escape');
  await page.waitForTimeout(100);
  const east = (await markupState(page)).handles.find((h) => h.at === 'e');
  await page.mouse.move(east.x + east.w / 2, east.y + east.h / 2);
  await page.mouse.down();
  await page.mouse.move(at(0.3, 0.3)[0] + 260, east.y, { steps: 5 });
  await page.mouse.up();
  const sides = {};
  for (const [name, tip] of [['left', 'Align left'], ['center', 'Align to the middle'], ['right', 'Align right'], ['justify', 'Justify']]) {
    await page.locator(`.mk-bar [data-tip^="${tip}"]`).click();
    await page.waitForTimeout(80);
    sides[name] = await page.evaluate(() => {
      const f = document.querySelector('.mk-ui .mk-frame').getBoundingClientRect();
      return [...document.querySelectorAll('.mk-art [data-mark="text"] text > tspan')].map((e) => { const r = e.getBoundingClientRect(); return [Math.round(r.left - f.left), Math.round(f.right - r.right)]; });
    });
    if (dir) await page.screenshot({ path: `${dir}/align-${name}.png` });
  }
  const near = (v) => v >= 0 && v <= 7;
  const lines = sides.left.length;
  check('markup text: left, middle, right and justified', lines >= 3 && sides.left.every(([l]) => near(l)) && sides.center.every(([l, r]) => Math.abs(l - r) <= 2) && sides.right.every(([, r]) => near(r)) && sides.justify.slice(0, -2).every(([l, r]) => near(l) && near(r)) && !near(sides.justify.at(-1)[1]), JSON.stringify(sides));
  await page.locator('.mk-bar [data-tip^="Align right"]').click();
  await page.mouse.dblclick(at(0.3, 0.3)[0] + 200, at(0.3, 0.3)[1] + 12);
  await page.waitForTimeout(150);
  check('markup text: and as it is typed', (await page.locator('textarea.mk-type').evaluate((e) => getComputedStyle(e).textAlign).catch(() => 'none')) === 'right');
  await page.keyboard.press('Escape');
  if (dir) await page.screenshot({ path: `${dir}/markup-clicks.png` });
  check('markup clicks: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();
}

/** Markup's pen: 1 px thick, and an arrow at its end that goes on and off, for the next stroke and for one drawn. */
async function markupPen(browser) {
  const dir = args.includes('--markup-shot') ? args[args.indexOf('--markup-shot') + 1] : null;
  const { context, page, errors } = await open(browser, { type: 'chart' }, async () => null);
  await page.waitForTimeout(1200);
  const start = async () => {
    await page.keyboard.press('Alt+Shift+D');
    await page.waitForSelector('.mk-layer', { timeout: 6000 });
    await page.waitForTimeout(300);
  };
  await start();
  const { main } = await markupState(page);
  const stroke = async (fy) => {
    const [x, y] = [main.x + main.w * 0.3, main.y + main.h * fy];
    await page.mouse.move(x, y);
    await page.mouse.down();
    for (let i = 1; i <= 24; i += 1) await page.mouse.move(x + i * 12, y - Math.sin(i / 5) * 40);
    await page.mouse.up();
    await page.waitForTimeout(80);
    return [x + 60, y - Math.sin(1) * 40];
  };
  const drawn = () => page.locator('.mk-art [data-mark="pen"]').evaluateAll((all) => all.map((g) => [g.querySelectorAll('path').length, g.querySelector('path').getAttribute('stroke-width')]));
  const arrow = page.locator('.mk-bar [data-tip^="Arrow at the end"]');
  await page.locator('.mk-bar [data-tip^="1 px"]').click();
  const on = await stroke(0.4);
  check('markup pen: 1 px thick, no arrow to begin with', JSON.stringify(await drawn()) === '[[1,"1"]]', JSON.stringify(await drawn()));
  await arrow.click();
  await stroke(0.55);
  await page.locator('.mk-bar [data-tip^="5 px"]').click();
  await stroke(0.7);
  check('markup pen: switched on, the next strokes end in an arrow', JSON.stringify(await drawn()) === '[[1,"1"],[2,"1"],[2,"5"]]' && (await arrow.getAttribute('aria-pressed')) === 'true', JSON.stringify(await drawn()));
  if (dir) await page.screenshot({ path: `${dir}/pen.png` });
  await page.keyboard.press('v');
  await page.mouse.click(...on);
  await arrow.click();
  const put = (await drawn())[0][0];
  await arrow.click();
  check('markup pen: put on a stroke already drawn, and off it', put === 2 && (await drawn())[0][0] === 1, `${put}`);
  await page.waitForTimeout(600);
  await page.reload();
  await page.waitForTimeout(1500);
  await start();
  check('markup pen: kept through a reload', JSON.stringify(await drawn()) === '[[1,"1"],[2,"1"],[2,"5"]]', JSON.stringify(await drawn()));
  await page.keyboard.press('h');
  check('markup pen: not offered for the highlighter', (await arrow.count()) === 0);
  check('markup pen: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();
}

/** Markup's marks turned by their round handle: boxes, ellipses, text, strokes, a spotlight. */
async function markupTurn(browser) {
  const dir = args.includes('--markup-shot') ? args[args.indexOf('--markup-shot') + 1] : null;
  const { context, page, errors } = await open(browser, { type: 'chart' }, async () => null);
  await page.waitForTimeout(1200);
  const start = async () => {
    await page.keyboard.press('Alt+Shift+D');
    await page.waitForSelector('.mk-layer', { timeout: 6000 });
    await barAside(page);
    await page.waitForTimeout(300);
  };
  await start();
  const { main } = await markupState(page);
  const mid = (b) => [b.x + b.w / 2, b.y + b.h / 2];
  const handle = async (at) => mid((await markupState(page)).handles.find((h) => h.at === at));
  const drag = async (a, b, shift = false) => {
    await page.mouse.move(...a);
    await page.mouse.down();
    if (shift) await page.keyboard.down('Shift');
    await page.mouse.move(...b, { steps: 10 });
    await page.mouse.up();
    if (shift) await page.keyboard.up('Shift');
    await page.waitForTimeout(80);
  };
  const turn = async (deg, shift) => {
    const frame = await page.locator('.mk-ui rect.mk-frame').evaluate((el) => { const r = el.getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2]; });
    const from = await handle('turn');
    const a = Math.atan2(from[1] - frame[1], from[0] - frame[0]) + (deg * Math.PI) / 180;
    const d = Math.hypot(from[0] - frame[0], from[1] - frame[1]) + 30;
    await drag(from, [frame[0] + Math.cos(a) * d, frame[1] + Math.sin(a) * d], shift);
  };
  const degrees = async () => Number((await page.locator('.mk-bar button', { hasText: /^Turn/ }).textContent()).match(/-?\d+/)[0]);
  const last = async () => (await markupState(page)).marks.at(-1);
  const at = (fx, fy) => [main.x + main.w * fx, main.y + main.h * fy];
  let k = 0;
  for (const [key, name] of [['r', 'rectangle'], ['u', 'rounded rectangle'], ['o', 'ellipse'], ['p', 'pen']]) {
    await page.keyboard.press(key);
    const [x, y] = at(0.2 + 0.18 * k++, 0.35);
    await drag([x, y], [x + 160, y + 60]);
    if (key === 'p') {
      await page.keyboard.press('v');
      await page.mouse.click(x + 80, y + 30);
    }
    const was = await last();
    await turn(30, false);
    const now = await last();
    const near = Math.hypot(mid(now)[0] - mid(was)[0], mid(now)[1] - mid(was)[1]);
    check(`markup turn: ${name} turned about its middle`, (await degrees()) === 30 && near < 3 && Math.abs(now.h - was.h) > 15, JSON.stringify({ was, now, deg: await degrees() }));
  }
  // The rectangle again: by its line where it is seen, sized along its sides, 15° steps, straight.
  await page.keyboard.press('v');
  const [x, y] = at(0.2, 0.35);
  await page.mouse.click(x + 80, y + 30);
  const west = await handle('w');
  const east = await handle('e');
  await drag(east, [east[0] + 40 * Math.cos(Math.PI / 6), east[1] + 40 * Math.sin(Math.PI / 6)]);
  const [w2, e2] = [await handle('w'), await handle('e')];
  check('markup turn: a side pulled along itself, the other still', Math.hypot(w2[0] - west[0], w2[1] - west[1]) < 1.5 && Math.abs(Math.hypot(e2[0] - east[0], e2[1] - east[1]) - 40) < 1.5, JSON.stringify({ west, w2, east, e2 }));
  await turn(20, true);
  check('markup turn: Shift goes by 15°', (await degrees()) === 45, `${await degrees()}`);
  await page.keyboard.press('Control+z');
  check('markup turn: undo turns it back', (await degrees()) === 30, `${await degrees()}`);
  await page.mouse.dblclick(...(await handle('turn')));
  const straight = await degrees();
  await page.keyboard.press('Control+z');
  check('markup turn: a double-click stands it straight, undo gives it back', straight === 0 && (await degrees()) === 30, `${straight}`);
  // A text, typed in turned.
  await page.keyboard.press('t');
  await page.mouse.click(...at(0.3, 0.65));
  await page.keyboard.type('Breakout zone');
  await page.keyboard.press('Escape');
  await page.waitForTimeout(100);
  await turn(-40, false);
  const words = await last();
  await page.mouse.dblclick(...mid(words));
  await page.waitForSelector('.mk-type', { timeout: 3000 });
  const field = await page.locator('textarea.mk-type').boundingBox();
  if (dir) await page.screenshot({ path: `${dir}/turn-typing.png` });
  check('markup turn: a turned text is typed in where it stands', field.height > 60 && Math.hypot(field.x + field.width / 2 - mid(words)[0], field.y + field.height / 2 - mid(words)[1]) < 25, JSON.stringify({ field, words }));
  await page.keyboard.type(' now');
  await page.keyboard.press('Escape');
  await page.waitForTimeout(100);
  check('markup turn: and stays turned', (await last()).words === 'Breakout zone now' && (await degrees()) === -40, JSON.stringify(await last()));
  // A spotlight has a hole that turns.
  await page.keyboard.press('s');
  const [sx, sy] = at(0.55, 0.6);
  await drag([sx, sy], [sx + 200, sy + 80]);
  await turn(25, false);
  check('markup turn: a spotlight turns', (await page.locator('#mk-spots rect[transform]').count()) === 1);
  if (dir) await page.screenshot({ path: `${dir}/turn.png` });
  const all = () => page.locator('.mk-art [transform]').evaluateAll((els) => els.map((e) => e.getAttribute('transform').match(/-?[\d.]+/)[0]));
  const before = await all();
  await page.waitForTimeout(600);
  await page.reload();
  await page.waitForTimeout(1500);
  await start();
  check('markup turn: kept through a reload', before.length === 6 && JSON.stringify(await all()) === JSON.stringify(before), JSON.stringify({ before, after: await all() }));
  check('markup turn: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();
}

/** Markup's text: selected words in colours of their own. */
async function markupWords(browser) {
  const dir = args.includes('--markup-shot') ? args[args.indexOf('--markup-shot') + 1] : null;
  const { context, page, errors } = await open(browser, { type: 'chart' }, async () => null);
  await page.waitForTimeout(1200);
  const start = async () => {
    await page.keyboard.press('Alt+Shift+D');
    await page.waitForSelector('.mk-layer', { timeout: 6000 });
    await page.waitForTimeout(300);
  };
  await start();
  const { main } = await markupState(page);
  const [x, y] = [main.x + main.w * 0.3, main.y + main.h * 0.5];
  // What is typed, cut where its colour changes: while typing, and as drawn.
  const typed = () => page.locator('.mk-words').first().locator('span').evaluateAll((all) => all.map((e) => [e.textContent, e.style.color]));
  const drawn = () => page.locator('.mk-art [data-mark="text"] text:last-of-type > tspan').evaluateAll((lines) => lines.map((l) => [...l.children].map((e) => [e.textContent, e.getAttribute('fill')])));
  const picked = () => page.locator('.mk-type:not(.mk-words)').evaluate((el) => el.value.slice(el.selectionStart, el.selectionEnd));
  const rgb = (hex) => `rgb(${hex.match(/\w\w/g).map((v) => parseInt(v, 16)).join(', ')})`;
  await page.keyboard.press('t');
  await page.mouse.click(x, y);
  await page.keyboard.type('Sales up 40%');
  await page.keyboard.press('Enter');
  await page.keyboard.type('Debt is rising');
  await page.keyboard.press('Enter');
  await page.keyboard.type('Wait for a base');
  const swatch = (i) => page.locator('.mk-bar .mk-sw').nth(i);
  const [own, amber, green, blue] = await page.locator('.mk-bar .mk-sw').evaluateAll((all) => all.map((e) => e.getAttribute('aria-label')));
  // The first line by the keyboard: a swatch colours it, and the typing goes on with it still selected.
  await page.keyboard.press('Control+Home');
  await page.keyboard.press('Shift+End');
  await page.waitForTimeout(80);
  await swatch(2).click();
  let t = await typed();
  check('markup words: a line selected takes a swatch, the rest keeps its colour', t[0][0] === 'Sales up 40%' && t[0][1] === rgb(green) && t.length === 2 && t[1][1] === '', JSON.stringify(t));
  check('markup words: still typing, the line still selected, the swatch lit', (await picked()) === 'Sales up 40%' && (await swatch(2).getAttribute('aria-pressed')) === 'true' && (await swatch(0).getAttribute('aria-pressed')) === 'false');
  // The second line dragged over with the mouse.
  const f = await page.locator('.mk-type:not(.mk-words)').boundingBox();
  await page.mouse.move(f.x + 1, f.y + f.height / 2);
  await page.mouse.down();
  await page.mouse.move(f.x + f.width - 2, f.y + f.height / 2, { steps: 6 });
  await page.mouse.up();
  await page.waitForTimeout(80);
  const mouse = await picked();
  await swatch(3).click();
  // One word by a double click, in any colour of the picker.
  await page.mouse.dblclick(f.x + 8, f.y + (f.height * 5) / 6);
  await page.waitForTimeout(80);
  const word = (await picked()).trim();
  await page.locator('.mk-bar .mk-any').click();
  await page.waitForSelector('.cpop');
  await page.waitForTimeout(200);
  await page.locator('.cpop .cp-add').click();
  const hexBox = page.locator('.cpop .cp-hex');
  await hexBox.fill('#ff00aa');
  await hexBox.press('Enter');
  await page.waitForTimeout(150);
  if (dir) await page.screenshot({ path: `${dir}/words-picker.png` });
  if (await page.locator('.cpop').count()) await page.keyboard.press('Escape');
  await page.waitForTimeout(150);
  t = await typed();
  const by = (w) => t.find(([s]) => s.trim() === w)?.[1];
  check('markup words: a line dragged over, and a word from the colour picker', mouse === 'Debt is rising' && word === 'Wait' && by('Debt is rising') === rgb(blue) && by('Wait') === 'rgb(255, 0, 170)', JSON.stringify({ mouse, word, t }));
  // The picker closed, the keys are the text's again: typed before the colours, they move along.
  check('markup words: the keys come back to the text after the picker', (await page.evaluate(() => document.activeElement?.className)) === 'mk-type');
  await page.keyboard.press('Control+Home');
  await page.keyboard.type('Q2: ');
  if (dir) await page.screenshot({ path: `${dir}/words-typing.png` });
  await page.keyboard.press('Escape');
  await page.waitForTimeout(700);
  const all = JSON.stringify(await drawn());
  const want = JSON.stringify([[['Q2: ', null], ['Sales up 40%', green]], [['Debt is rising', blue]], [['Wait', '#ff00aa'], [' for a base', null]]]);
  check('markup words: drawn in their colours, each on its line', all === want, all);
  // The words on screen stand where they stood while typed, and the picture has the colours.
  const mark = (await markupState(page)).marks[0];
  check('markup words: they do not jump when the typing ends', Math.abs(mark.x - f.x) < 4 && Math.abs(mark.h - f.height) < 12, JSON.stringify({ mark, f }));
  const shown = await pictured(page, main);
  const parts = (hex, i) => ({ x: (mark.x - shown.x) / shown.w, y: (mark.y + (mark.h * i) / 3 - shown.y) / shown.h, w: mark.w / shown.w, h: mark.h / 3 / shown.h, rgb: hex.match(/\w\w/g).map((v) => parseInt(v, 16)) });
  const [d] = await Promise.all([page.waitForEvent('download', { timeout: 60_000 }), page.locator('.mk-bar button', { hasText: 'Save picture' }).click()]);
  if (dir) await d.saveAs(`${dir}/words.png`);
  const { shares } = await sharesIn(page, await d.path(), [parts(green, 0), parts(blue, 1), parts('#ff00aa', 2), parts(green, 1)]);
  check('markup words: the saved picture has the colours', shares[0] > 0.03 && shares[1] > 0.03 && shares[2] > 0.01 && shares[3] < 0.005, JSON.stringify(shares));
  await page.locator('.mk-done').click();
  await page.reload({ waitUntil: 'load' });
  await page.waitForSelector('.canvasbox[data-slot]', { timeout: 15_000 });
  await page.waitForTimeout(1200);
  await start();
  check('markup words: kept through a reload', JSON.stringify(await drawn()) === want, JSON.stringify(await drawn()));
  // The top bar's Mark up again puts it away as Done does, a text being typed kept; and once more brings it back.
  const button = page.locator('.topbar [data-tip^="Mark up"]');
  await page.keyboard.press('t');
  await page.mouse.click(main.x + 80, main.y + main.h - 90);
  await page.keyboard.type('note');
  const lit = await button.getAttribute('aria-pressed');
  await button.click();
  await page.waitForTimeout(300);
  const shut = !(await markupState(page)).layer && (await button.getAttribute('aria-pressed')) === 'false';
  await button.click();
  await page.waitForSelector('.mk-layer', { timeout: 6000 });
  await page.waitForTimeout(300);
  const back = (await markupState(page)).marks.map((m) => m.words);
  check('markup words: the Mark up button turns it off and on, what was typed kept', lit === 'true' && shut && back.length === 2 && back[1] === 'note', JSON.stringify({ lit, shut, back }));
  await page.mouse.click(main.x + 90, main.y + main.h - 80);
  await page.keyboard.press('Delete');
  // Selected whole, a swatch colours all of it, one step to undo; on a label the words keep theirs.
  await page.keyboard.press('v');
  const m = (await markupState(page)).marks[0];
  await page.mouse.click(m.x + 20, m.y + m.h / 2);
  await swatch(1).click();
  const one = await page.locator('.mk-art .mk-text').evaluateAll((ts) => ts.map((e) => [e.getAttribute('fill'), e.querySelectorAll('tspan[fill]').length]));
  await page.keyboard.press('Control+z');
  check('markup words: the whole text coloured is one colour, and undo brings the words’ back', JSON.stringify(one) === JSON.stringify([[amber, 0]]) && JSON.stringify(await drawn()) === want, JSON.stringify({ one, own }));
  await page.locator('.mk-bar [data-tip="On a label of its colour"]').click();
  await swatch(5).click();
  check('markup words: on a label the words keep their colours', (await page.locator('.mk-art [data-mark="text"] tspan[fill]').count()) === 3);
  if (dir) await page.screenshot({ path: `${dir}/words-label.png` });
  check('markup words: no page errors', errors.length === 0, errors.slice(0, 2).join(' | '));
  await context.close();
}

/**
 * Markup over a chart and the financial tables: every tool draws, a mark is
 * moved, sized, restyled, undone; the chart beneath neither pans nor hears a
 * key; the saved and copied pictures have the marks where they were on screen
 * and neither toolbar nor handles; Done hides them, Mark up (after a reload
 * too) brings them back; a resized window moves them along. `--markup-shot DIR` keeps the screen and the saved picture.
 */
async function markup(browser) {
  const dir = args.includes('--markup-shot') ? args[args.indexOf('--markup-shot') + 1] : null;
  const { context, page, sent, errors } = await open(browser, { type: 'chart' }, async () => null, {}, async (ctx) => {
    await ctx.grantPermissions(['clipboard-read', 'clipboard-write']);
    await ctx.addInitScript((doc) => {
      if (sessionStorage.getItem('markup-seeded')) return;
      sessionStorage.setItem('markup-seeded', '1');
      localStorage.setItem('tradoor:workspace', JSON.stringify(doc));
      // A trading key bound: it must not fire while marking up.
      localStorage.setItem('tradoor:tradeBinds', JSON.stringify({ 'alt+2': 'buy 1' }));
    }, {
      ...workspace({ type: 'chart' }),
      root: { kind: 'split', id: 'split-mk', dir: 'row', sizes: [0.6, 0.4], children: [{ kind: 'tabs', id: 'tabs-a', panels: ['p-a'], active: 'p-a' }, { kind: 'tabs', id: 'tabs-b', panels: ['p-b'], active: 'p-b' }] },
      panels: { 'p-a': { type: 'chart', link: 'green', market: MOCK_STOCK, timeframe: '1d' }, 'p-b': { type: 'financials', link: 'green', market: MOCK_STOCK, timeframe: '1d' } },
    });
  });
  await page.waitForTimeout(1500);
  const chart = await page.locator('.canvasbox[data-slot]').first().boundingBox();
  // The chart's bars alone: its last price ticks at the right, its legend at the top.
  const plot = { x: chart.x + 20, y: chart.y + chart.height * 0.35, width: chart.width * 0.5, height: chart.height * 0.3 };
  await page.mouse.move(5, 995);
  await page.waitForTimeout(400);
  const before = await page.screenshot({ clip: plot });
  await page.locator('.topbar [data-tip^="Mark up"]').click();
  await page.waitForSelector('.mk-layer', { timeout: 6000 });
    await barAside(page);
  await page.waitForTimeout(300);
  const { main, inert } = await markupState(page);
  check('markup: the panels beneath are held still', inert);
  const layer = await page.locator('.mk-layer').boundingBox();
  check('markup: over the workspace area alone', Math.abs(layer.x - main.x) < 1 && Math.abs(layer.y - main.y) < 1 && Math.abs(layer.height - main.h) < 1 && Math.abs(layer.width - main.w) < 1, JSON.stringify({ layer, main }));
  const drag = async (x0, y0, x1, y1, steps = 8) => {
    await page.mouse.move(x0, y0);
    await page.mouse.down();
    await page.mouse.move(x1, y1, { steps });
    await page.mouse.up();
    await page.waitForTimeout(60);
  };
  const tool = (key) => page.keyboard.press(key);
  const [cx, cy] = [chart.x + 40, chart.y + chart.height * 0.4];

  // The pen: a wave.
  await tool('p');
  await page.mouse.move(cx, cy);
  await page.mouse.down();
  for (let i = 1; i <= 60; i += 1) await page.mouse.move(cx + i * 3, cy + Math.sin(i / 8) * 30 + (i % 2 ? 0.3 : -0.3));
  await page.mouse.up();
  let s = await markupState(page);
  check('markup: the pen draws', s.marks.length === 1 && s.marks[0].kind === 'pen' && s.marks[0].w > 170, JSON.stringify(s.marks));
  const saved = await page.evaluate(async () => (await new Promise((r) => setTimeout(r, 600)), JSON.parse(localStorage.getItem('tradoor:markup'))));
  check('markup: a stroke is kept thinned', Object.values(saved)[0].marks[0].pts.length < 60, `${Object.values(saved)[0].marks[0].pts.length} points`);
  await tool('h');
  await drag(cx, cy + 90, cx + 200, cy + 90);
  await tool('l');
  await page.keyboard.down('Shift');
  await drag(cx, cy + 130, cx + 200, cy + 137);
  await page.keyboard.up('Shift');
  await tool('a');
  await drag(cx + 260, cy + 120, cx + 340, cy + 40);
  await tool('o');
  await page.keyboard.down('Shift');
  await drag(cx + 240, cy - 60, cx + 300, cy - 20);
  await page.keyboard.up('Shift');
  await tool('u');
  await drag(cx + 340, cy - 70, cx + 440, cy - 20);
  const fin = await page.evaluate(() => {
    const r = [...document.querySelectorAll('.tabs')].at(-1).querySelector('table, .panelbody').getBoundingClientRect();
    return { x: r.left, y: r.top, w: r.width, h: r.height };
  });
  const table = { x0: fin.x + 12, y0: fin.y + 120, x1: fin.x + Math.min(fin.w, main.w * 0.38) - 24, y1: fin.y + 200 };
  await tool('r');
  await drag(table.x0, table.y0, table.x1, table.y1);
  await tool('t');
  await page.mouse.click(cx + 20, cy + 170);
  await page.keyboard.type('Breakout base, sales up');
  await page.keyboard.press('Enter');
  await page.keyboard.type('hold');
  await page.keyboard.press('Escape');
  await page.waitForTimeout(100);
  s = await markupState(page);
  const kinds = s.marks.map((m) => m.kind).join(' ');
  check('markup: each tool draws its mark', kinds === 'pen hl line arrow ellipse round rect text', kinds);
  const of = (k) => s.marks.find((m) => m.kind === k);
  check('markup: Shift keeps a line level and an ellipse round', of('line').h < 8 && Math.abs(of('ellipse').w - of('ellipse').h) < 1, JSON.stringify([of('line'), of('ellipse')]));
  check('markup: text typed in place, two lines, letters no shortcut', /Breakout base, sales up/.test(of('text').words) && /hold$/.test(of('text').words) && of('text').h > 40, JSON.stringify(of('text')));
  check('markup: Esc ends the typing, not the mode', s.layer && s.handles.length === 7, `${s.handles.length} handles`);

  // Selected: moved, sized by a corner, coloured, undone and redone.
  await tool('v');
  const at = (k, m = s.marks) => m.find((x) => x.kind === k);
  const r0 = at('rect');
  await drag(r0.x + r0.w / 2, r0.y, r0.x + r0.w / 2 - 10, r0.y + 30);
  s = await markupState(page);
  const r1 = at('rect');
  check('markup: a mark dragged by its line moves', Math.abs(r1.x - r0.x + 10) < 1.5 && Math.abs(r1.y - r0.y - 30) < 1.5 && Math.abs(r1.w - r0.w) < 1, JSON.stringify([r0, r1]));
  const se = s.handles.find((h) => h.at === 'se');
  await drag(se.x + se.w / 2, se.y + se.h / 2, se.x + se.w / 2 - 20, se.y + se.h / 2 + 40);
  s = await markupState(page);
  const r2 = at('rect');
  check('markup: a corner resizes it, the far corner still', Math.abs(r2.x - r1.x) < 1 && Math.abs(r2.w - r1.w + 20) < 1.5 && Math.abs(r2.h - r1.h - 40) < 1.5, JSON.stringify([r1, r2]));
  await page.locator('.mk-bar [data-tip^="Tinted"]').click();
  await page.locator('.mk-bar .mk-sw').nth(1).click();
  const paint = () => page.locator('.mk-art rect[data-mark="rect"]').evaluate((el) => [el.getAttribute('stroke'), el.getAttribute('fill-opacity')].join());
  const painted = await paint();
  await page.keyboard.press('Control+z');
  await page.keyboard.press('Control+z');
  check('markup: colour and tint go on the selected mark, and undo', painted.endsWith(',0.16') && (await paint()) !== painted && (await paint()).endsWith(',1'), `${painted} → ${await paint()}`);
  await page.keyboard.press('Control+z');
  s = await markupState(page);
  check('markup: undo takes the resize back', Math.abs(at('rect').h - r1.h) < 1);
  for (let i = 0; i < 3; i += 1) await page.keyboard.press('Control+Shift+z');
  s = await markupState(page);
  check('markup: redo brings it all again', (await paint()) === painted && Math.abs(at('rect').h - r2.h) < 1);
  await page.keyboard.press('Control+d');
  const doubled = (await markupState(page)).marks.length;
  await page.keyboard.press('Delete');
  check('markup: duplicated, and the copy deleted', doubled === 9 && (await markupState(page)).marks.length === 8);
  // A text pressed twice is typed in again.
  const t0 = at('text');
  await page.mouse.dblclick(t0.x + 30, t0.y + 14);
  await page.waitForTimeout(100);
  await page.keyboard.type(' on');
  await page.mouse.click(main.x + main.w * 0.55, main.y + main.h - 60);
  s = await markupState(page);
  check('markup: a double click types in a text', /hold on$/.test(at('text').words) && s.marks.length === 8, at('text').words);
  await page.locator('.mk-bar [data-tip="On a label of its colour"]').click();

  // The keys stop here: no symbol search, no chart brush, no trading line, no other desktop.
  await page.keyboard.press('Escape');
  for (const k of ['b', 'x', '/', 'Alt+b', 'Alt+2', 'Control+k', 'ArrowDown', 'Shift+B']) await page.keyboard.press(k);
  await page.waitForTimeout(300);
  check('markup: no key reaches the page', (await page.locator('.dialog, .ct-dock').count()) === 0 && Object.keys(sent).every((p) => !p.startsWith('/api/trade')) && (await markupState(page)).marks.length === 8, Object.keys(sent).join(' '));

  // The pictures: at their own scale, the marks where they are on screen, the toolbar and handles nowhere.
  await page.mouse.click(at('ellipse').x + at('ellipse').w / 2, at('ellipse').y + 2);
  s = await markupState(page);
  check('markup: a mark is selected for the picture', s.handles.length === 9 || s.handles.length === 7, `${s.handles.length}`);
  if (dir) await page.screenshot({ path: `${dir}/screen.png` });
  const hex = async (sel, attr) => (await page.locator(sel).first().getAttribute(attr)).match(/\w\w/g).map((v) => parseInt(v, 16));
  const barBox = await page.locator('.mk-bar').boundingBox();
  const primary = await page.evaluate(() => {
    const g = document.createElement('canvas').getContext('2d');
    g.fillStyle = getComputedStyle(document.documentElement).getPropertyValue('--primary').trim();
    return g.fillStyle.match(/\w\w/g).map((v) => parseInt(v, 16));
  });
  const doneBox = await page.locator('.mk-done').boundingBox();
  const shown = await pictured(page, main);
  const frac = (b, rgb) => ({ x: (b.x - shown.x) / shown.w, y: (b.y - shown.y) / shown.h, w: b.w / shown.w, h: b.h / shown.h, rgb });
  const [rect, ell, label] = ['rect', 'ellipse', 'text'].map((k) => at(k));
  const ink = await hex('.mk-art rect[data-mark="rect"]', 'stroke');
  const red = await hex('.mk-art ellipse', 'stroke');
  const words = await hex('.mk-art [data-mark="text"] rect', 'fill');
  const want = [
    // The rectangle's left side and foot; just inside it, not its line.
    frac({ x: rect.x - 1, y: rect.y + 10, w: 2, h: rect.h - 20 }, ink),
    frac({ x: rect.x + 10, y: rect.y + rect.h - 1, w: rect.w - 20, h: 2 }, ink),
    frac({ x: rect.x + 8, y: rect.y + 10, w: 6, h: rect.h - 20 }, ink),
    // The ellipse's top.
    frac({ x: ell.x + ell.w / 2 - 3, y: ell.y - 1, w: 6, h: 2 }, red),
    // The label's foot, under its words.
    frac({ x: label.x + 10, y: label.y + label.h - 3, w: label.w - 20, h: 2 }, words),
    // Where the Done button was: a block of the accent, were the toolbar in it.
    frac({ x: doneBox.x + 1, y: doneBox.y + 2, w: 4, h: doneBox.height - 4 }, primary),
    // The ellipse's corner handles.
    ...s.handles.map((h) => frac({ x: h.x, y: h.y, w: h.w, h: h.h }, primary)),
  ];
  const [download] = await Promise.all([page.waitForEvent('download', { timeout: 60_000 }), page.locator('.mk-bar button', { hasText: 'Save picture' }).click()]);
  const file = await download.path();
  if (dir) await download.saveAs(`${dir}/saved.png`);
  const pic = await sharesIn(page, file, want);
  const [side, foot, within, top, lbl, bar, ...handles] = pic.shares;
  check('markup: the saved picture is 4K of the workspace', pic.width >= 3800 && Math.abs(pic.height / pic.width - shown.h / shown.w) < 0.002, `${pic.width} × ${pic.height}`);
  check('markup: the marks are in it, where they were on screen', side > 0.9 && foot > 0.9 && within < 0.1 && top > 0.5 && lbl > 0.9, JSON.stringify(pic.shares.slice(0, 5)));
  check('markup: the toolbar and the handles are not', bar < 0.2 && handles.every((h) => h < 0.2), JSON.stringify([bar, ...handles]) + JSON.stringify(barBox));
  // The top bar's camera the same.
  const [again] = await Promise.all([page.waitForEvent('download', { timeout: 60_000 }), page.locator('.topbar [data-tip^="Save a sharp picture"]').click()]);
  const cam = await sharesIn(page, await again.path(), want.slice(0, 2));
  check('markup: the camera pictures the marks too', cam.shares.every((v) => v > 0.9), JSON.stringify(cam.shares));
  await page.locator('.mk-bar button', { hasText: 'Copy picture' }).click();
  await page.locator('.toasts', { hasText: 'Workspace picture copied' }).waitFor({ timeout: 60_000 });
  const copied = await page.evaluate(async () => {
    const [item] = await navigator.clipboard.read();
    const b = await createImageBitmap(await item.getType('image/png'));
    return [b.width, b.height];
  });
  check('markup: copied, the same picture', copied[0] === pic.width && copied[1] === pic.height, copied.join(' × '));

  const key = await page.evaluate(() => Object.keys(JSON.parse(localStorage.getItem('tradoor:markup')))[0]);
  check('markup: kept under the desktop and the stock', !!key && key.endsWith(`|${MOCK_STOCK}`), key);

  // Done: put away, the chart as it was; Mark up again after a reload brings them back.
  await page.locator('.mk-done').click();
  await page.waitForTimeout(500);
  check('markup: Done puts the marks away and lets the panels go', !(await markupState(page)).layer && (await page.evaluate(() => [...document.querySelectorAll('main, main *')].every((el) => !el.inert))));
  await page.mouse.move(5, 995);
  await page.waitForTimeout(400);
  const moved = await differ(page, before, await page.screenshot({ clip: plot }));
  check('markup: the chart beneath did not pan', moved.rows.length === 0, JSON.stringify(moved.rows.slice(0, 5)));
  await page.reload({ waitUntil: 'load' });
  await page.waitForSelector('.canvasbox[data-slot]', { timeout: 15_000 });
  await page.waitForTimeout(1500);
  check('markup: after a reload nothing is in the way', !(await markupState(page)).layer);
  await page.keyboard.press('Alt+Shift+D');
  await page.waitForSelector('.mk-layer', { timeout: 6000 });
  await page.waitForTimeout(300);
  let b = await markupState(page);
  const near = (p, q, tol = 1) => Math.abs(p.x - q.x) < tol && Math.abs(p.y - q.y) < tol && Math.abs(p.w - q.w) < tol && Math.abs(p.h - q.h) < tol;
  check('markup: Alt+Shift+D brings them back where they were', b.marks.length === 8 && near(at('rect', b.marks), rect), JSON.stringify([at('rect', b.marks), rect]));
  check('markup: says they are from before', (await page.locator('.mk-found', { hasText: '8 marks kept from' }).count()) === 1);
  // A smaller window: the marks go with the workspace, and come back with it.
  const was = page.viewportSize();
  await page.setViewportSize({ width: 1200, height: 800 });
  await page.waitForTimeout(500);
  b = await markupState(page);
  const small = at('rect', b.marks);
  check('markup: a resized window carries them along', Math.abs((small.x - b.main.x) / b.main.w - (rect.x - main.x) / main.w) < 0.003 && Math.abs(small.w / b.main.w - rect.w / main.w) < 0.005, JSON.stringify(small));
  await page.setViewportSize(was);
  await page.waitForTimeout(500);
  check('markup: and back', near(at('rect', (await markupState(page)).marks), rect));
  await page.locator('.mk-found button').click();
  check('markup: Start fresh clears them', (await markupState(page)).marks.length === 0);
  await page.keyboard.press('Control+z');
  check('markup: and undo brings them back', (await markupState(page)).marks.length === 8);
  // A long note begun near the right edge stays within the picture, and typing it scrolls nothing.
  await tool('t');
  await page.mouse.click(main.x + main.w - 220, main.y + main.h - 120);
  await page.keyboard.type('Strong quarter: sales and profit both up on the year');
  const slid = await page.locator('.mk-layer').evaluate((el) => el.scrollLeft);
  await page.keyboard.press('Escape');
  const long = (await markupState(page)).marks.at(-1);
  check('markup: a long text wraps inside the workspace', slid === 0 && long.kind === 'text' && long.x + long.w <= main.x + main.w && long.h > 40, JSON.stringify({ slid, long }));
  await page.keyboard.press('Delete');
  // The spotlight: all outside its box dimmed, in the picture too, and nothing dimmed inside.
  await tool('s');
  await drag(rect.x + 30, rect.y + 160, rect.x + 230, rect.y + 260);
  const light = async (on) => {
    const [d] = await Promise.all([page.waitForEvent('download', { timeout: 60_000 }), page.locator('.mk-bar button', { hasText: 'Save picture' }).click()]);
    if (dir && on) await d.saveAs(`${dir}/spotlight.png`);
    const bright = (x, y, w, h) => frac({ x, y, w, h }, [230, 230, 230]);
    return (await sharesIn(page, await d.path(), [bright(rect.x + 40, rect.y + 165, 180, 90), bright(rect.x + 260, rect.y + 165, 180, 90)])).shares;
  };
  const lit = await light(true);
  await page.keyboard.press('Delete');
  await page.waitForTimeout(300);
  const plain = await light(false);
  check('markup: the spotlight dims all but its box in the picture', lit[0] > 0.005 && Math.abs(lit[0] - plain[0]) < 0.01 && plain[1] > 0.005 && lit[1] === 0, JSON.stringify({ lit, plain }));
  // Another desktop has none of these marks; back on this one they are as they were.
  await page.locator('.topbar').getByText('+', { exact: true }).first().click();
  await page.waitForTimeout(800);
  const other = await markupState(page);
  await page.locator('.mk-done').click();
  await page.keyboard.press('Alt+1');
  await page.waitForTimeout(800);
  await page.keyboard.press('Alt+Shift+D');
  await page.waitForSelector('.mk-layer', { timeout: 6000 });
  await page.waitForTimeout(300);
  check('markup: each desktop has its own marks', other.layer && other.marks.length === 0 && (await markupState(page)).marks.length === 8, `${other.marks.length}, ${(await markupState(page)).marks.length}`);
  // Another stock on the same chart has its own; each comes back with its stock, and marks of before go to the first one opened.
  const named = await page.locator('.mk-stock').innerText();
  const to = async (word) => {
    await page.locator('.mk-done').click();
    await page.evaluate((market) => {
      const w = JSON.parse(localStorage.getItem('tradoor:workspace'));
      const set = (v) => {
        if (!v || typeof v !== 'object') return;
        for (const k of Object.keys(v)) if (k === 'market' && typeof v[k] === 'string') v[k] = market; else set(v[k]);
      };
      set(w.links), set(w.panels), set(w.desktops);
      w.savedAt = Date.now();
      addEventListener('pagehide', () => localStorage.setItem('tradoor:workspace', JSON.stringify(w)));
    }, word);
    await page.reload({ waitUntil: 'load' });
    await page.waitForSelector('.canvasbox[data-slot]', { timeout: 15_000 });
    await page.waitForTimeout(1200);
    await page.keyboard.press('Alt+Shift+D');
    await page.waitForSelector('.mk-layer', { timeout: 6000 });
    await page.waitForTimeout(300);
    return (await markupState(page)).marks.length;
  };
  const elsewhere = await to('index:RELIANCE_NS');
  const second = await page.locator('.mk-stock').innerText();
  await tool('r');
  await drag(cx, cy, cx + 90, cy + 60);
  const home = await to(MOCK_STOCK);
  const backThere = await to('index:RELIANCE_NS');
  check('markup: each stock has its own marks', named !== second && second === 'RELIANCE' && elsewhere === 0 && home === 8 && backThere === 1, JSON.stringify({ named, second, elsewhere, home, backThere }));
  await page.evaluate(() => {
    const m = JSON.parse(localStorage.getItem('tradoor:markup'));
    const [key] = Object.keys(m).filter((k) => k.includes('RELIANCE'));
    localStorage.setItem('tradoor:markup', JSON.stringify({ [key.split('|')[0]]: Object.values(m).find((v) => v.marks.length === 8) }));
  });
  const adopted = await to(MOCK_STOCK);
  check('markup: marks of before go to the first stock opened alone', adopted === 8 && (await to('index:RELIANCE_NS')) === 0 && (await to(MOCK_STOCK)) === 8, `${adopted}`);
  // Esc: the drag, the selection, the tool, then out.
  await tool('r');
  await page.mouse.move(cx, cy);
  await page.mouse.down();
  await page.mouse.move(cx + 80, cy + 50);
  await page.keyboard.press('Escape');
  await page.mouse.up();
  const dropped = (await markupState(page)).marks.length;
  await drag(cx, cy, cx + 80, cy + 50);
  await page.keyboard.press('Escape');
  const steps = [(await markupState(page)).handles.length === 0];
  await page.keyboard.press('Escape');
  steps.push((await page.locator('.mk-bar [data-tip^="Select"][aria-pressed="true"]').count()) === 1);
  await page.keyboard.press('Escape');
  await page.waitForTimeout(200);
  steps.push(!(await markupState(page)).layer);
  check('markup: Esc drops the drag, the selection, the tool, then leaves', dropped === 8 && steps.every(Boolean), JSON.stringify([dropped, ...steps]));
  // Out of it, the page has its keys again.
  await page.keyboard.press('b');
  await page.waitForTimeout(500);
  check('markup: the page has its keys again', (await page.locator('.dialog input.q').count()) === 1);
  check('markup: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();
}

/**
 * Settings → Themes → Font: each option in its own face, the files fetched only
 * then; Inter picked changes the page and the chart at once, prices of as many
 * figures are as wide as each other, a reload keeps it, fetching only its file;
 * Monospace again gives the chart back to the pixel.
 */
async function terminalFont(browser) {
  const files = [];
  const { context, page, errors } = await open(browser, { ...CHART, legendShut: false, studies: 'fx-tradoor.emaribbon,rsi:14' }, async () => null, undefined, (c) => {
    c.on('request', (r) => { if (r.url().includes('/fonts/ui/')) files.push(r.url().split('/').pop()); });
  });
  await page.waitForTimeout(2000);
  const canvas = page.locator('.chartcol .canvasbox').first();
  // The chart's own pixels alone: the time axis, no page elements over it, no countdown in it.
  const axes = async () => {
    await page.mouse.move(5, 5);
    await page.waitForTimeout(700);
    const box = await canvas.boundingBox();
    return (await page.screenshot({ clip: { x: box.x + 60, y: box.y + box.height - 22, width: box.width - 60, height: 22 } })).toString('base64');
  };
  const family = () => page.evaluate(() => getComputedStyle(document.body).fontFamily);
  const pick = async (id, see) => {
    await page.locator('.item.icon[data-tip="Settings and colours"]').first().click();
    await page.locator('.set-nav button', { hasText: 'Themes' }).first().click();
    await page.waitForSelector('.font-card');
    await page.waitForTimeout(500);
    const seen = await see?.();
    await page.locator(`.font-card[data-font="${id}"]`).click();
    await page.keyboard.press('Escape');
    await page.waitForTimeout(1500);
    return seen;
  };
  const [mono, monoFamily] = [await axes(), await family()];
  check('font: the usual one is monospace, nothing fetched for it', /monospace$/.test(monoFamily) && files.length === 0, `${monoFamily} ${files}`);
  const faces = await pick('inter', () => page.evaluate(() => [...document.querySelectorAll('.font-card')].map((c) => getComputedStyle(c).fontFamily.split(',')[0])));
  check('font: six to pick from, each in its own face', faces.length === 6 && new Set(faces).size === 6, faces.join(' '));
  const inter = await axes();
  check('font: Inter picked, the page and the chart change at once', (await family()).startsWith('StonkyInter') && inter !== mono);
  // Everything drawn in it, but scripts' source; figures of one width, regular and bold.
  const strays = await page.evaluate(() => [...new Set([...document.querySelectorAll('body *')].filter((e) => e.checkVisibility() && [...e.childNodes].some((n) => n.nodeType === 3 && n.data.trim()) && !getComputedStyle(e).fontFamily.startsWith('StonkyInter')).map((e) => `${e.tagName}.${e.className}`))]);
  check('font: no text left in another font', strays.length === 0, strays.slice(0, 5).join(' '));
  const widths = await page.evaluate(() => {
    const e = document.body.appendChild(document.createElement('span'));
    e.style.cssText = 'position:fixed;white-space:nowrap';
    const w = (t, weight) => { e.textContent = t; e.style.fontWeight = weight; return e.getBoundingClientRect().width; };
    const out = [400, 700].map((k) => Math.max(...['1,111.11', '0,808.08', '7,474.94'].map((t) => Math.abs(w(t, k) - w('8,888.88', k)))));
    const real = w('iiii', 400) < w('WWWW', 400) / 2;
    e.remove();
    return { out, real };
  });
  check('font: prices keep their columns, words their own widths', widths.out.every((d) => d < 0.02) && widths.real, JSON.stringify(widths));
  await pick('mono');
  check('font: Monospace again, the page and the chart as they were', (await family()) === monoFamily && (await axes()) === mono);
  await pick('inter');
  files.length = 0;
  await page.reload();
  await page.waitForSelector('.tabs .panelbody', { timeout: 15_000 });
  await page.waitForTimeout(3500);
  check('font: kept after a reload, its own file alone fetched', (await family()).startsWith('StonkyInter') && files.length > 0 && files.every((f) => f === 'Inter.woff2'), files.join());
  // The chart opens a few pixels along by its axis's width: against itself, not the one before.
  const reloaded = await axes();
  await pick('mono');
  check('font: the chart too was in it after the reload', (await axes()) !== reloaded);
  check('font: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();
}

/**
 * The live market figures (lib/live-market): the server's `live=1` answers, mocked, on a page whose clock is a
 * Tuesday's 11:30 in Mumbai and moved on by hand.
 */
async function liveMarket(browser) {
  const server = { state: 'live', open: true, step: 0, asked: [], statusAsks: 0 };
  const before = async (context) => {
    await context.clock.install({ time: MOCK_NOW });
    await context.route('**/api/**', (route) => {
      const url = new URL(route.request().url());
      const say = (body) => route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(body) });
      if (url.pathname === '/api/market-live') {
        server.statusAsks += 1;
        return say({ state: server.state, at: null, next: null, message: null });
      }
      if (!['/api/breadth', '/api/screens', '/api/sectors', '/api/stock-health', '/api/regime'].includes(url.pathname)) return route.fallback();
      server.asked.push({ url: url.pathname + url.search, session: route.request().headers()['x-tradoor-session'] ?? null });
      const body = mockAnswer(url.pathname, new URLSearchParams([...url.searchParams].filter(([k]) => k !== 'live')));
      return say(url.searchParams.get('live') === '1' && server.state === 'live' ? withLive(url.pathname, body, { at: MOCK_NOW + server.step * 60_000 - 30_000, open: server.open, step: server.step }) : body);
    });
  };
  const signedIn = { 'tradoor:session': '5'.repeat(64) };
  const asks = (part) => server.asked.filter((a) => a.url.includes(part)).length;
  const minute = async (page) => {
    server.step += 1;
    await page.clock.runFor(61_000);
    await page.waitForTimeout(500);
  };
  const note = (page) => page.locator('.tabs .panelbody .mkt-note').first();

  // Breadth: today on top, the note, the scroll kept.
  {
    const { context, page, errors } = await open(browser, { type: 'breadth', exchange: 'nse' }, async () => null, signedIn, before);
    check('live market: Breadth asked live, with the session', server.asked.some((a) => a.url === '/api/breadth?exchange=nse&live=1' && a.session) && !server.asked.some((a) => a.url === '/api/breadth?exchange=nse'), server.asked.map((a) => a.url).join(' '));
    check('live market: the note says Live, with a lit dot', /Live 11:29/.test(await note(page).textContent()) && (await page.locator('.mkt-dot:not(.old)').count()) > 0, await note(page).textContent());
    const top = page.locator('.br-table tbody tr').first();
    check('live market: today is the top row', /Today/.test(await top.textContent()), await top.textContent());
    check('live market: the regime pill reads the live regime', /Uptrend/.test((await page.locator('.rg-pill').textContent().catch(() => '')) ?? ''));
    await page.addStyleTag({ content: '.wsroot { flex: 0 0 auto !important; width: 1100px !important; height: 420px !important; }' });
    const list = page.locator('.br-list');
    await list.evaluate((e) => (e.scrollTop = 160));
    await page.evaluate(() => (window.__rows = [...document.querySelectorAll('.br-table tbody tr')]));
    const [was, scroll] = [await top.textContent(), await list.evaluate((e) => e.scrollTop)];
    await minute(page);
    check('live market: a minute later the figures moved', (await top.textContent()) !== was, `${was} → ${await top.textContent()}`);
    check('live market: the scroll and the rows stayed', scroll > 0 && (await list.evaluate((e) => e.scrollTop)) === scroll && (await page.evaluate(() => [...document.querySelectorAll('.br-table tbody tr')].every((r, i) => r === window.__rows[i]))), String(scroll));
    // The token runs out: the close, and why; renewed, live again.
    server.state = 'token-refused';
    await minute(page);
    const said = await note(page).getAttribute('data-tip');
    check('live market: token refused, the close shown and why', /NSE close/.test(await note(page).textContent()) && /Renew it in Settings/.test(said) && (await page.locator('.mkt-dot').count()) === 0, said);
    check('live market: and no row called today', !/Today/.test(await top.textContent()));
    // Starting: the short status is asked, not the figures again and again.
    server.state = 'starting';
    await page.clock.runFor(61_000);
    await page.waitForTimeout(500);
    const [figures, status] = [asks('/api/breadth'), server.statusAsks];
    await page.clock.runFor(20_500);
    await page.waitForTimeout(300);
    server.state = 'live';
    await page.clock.runFor(10_000);
    await page.waitForTimeout(500);
    check('live market: starting, the status each ten seconds, then live at once', server.statusAsks - status >= 2 && asks('/api/breadth') === figures + 1 && /Live/.test(await note(page).textContent()), `${server.statusAsks - status} status, ${asks('/api/breadth') - figures} figures`);
    server.open = false;
    await minute(page);
    check('live market: after the close, waiting for the official one', /close pending/.test(await note(page).textContent()), await note(page).textContent());
    check('live market: no page errors (Breadth)', errors.length === 0, errors.join(' | '));
    await context.close();
    Object.assign(server, { state: 'live', open: true, step: 0 });
  }

  // Screener: the open screen, its sort and the list's place are the person's.
  {
    server.asked.length = 0;
    const { context, page, sent, errors } = await open(browser, { type: 'screener', exchange: 'nse', screen: 'minervini' }, async () => null, signedIn, before);
    await page.addStyleTag({ content: '.wsroot { flex: 0 0 auto !important; width: 1100px !important; height: 330px !important; }' });
    check('live market: an early screen says it may drop out', /May drop out by the close/.test((await page.locator('.mkt-hint').textContent().catch(() => '')) ?? ''));
    await page.locator('.sc-head .sc-sort', { hasText: 'RS' }).click();
    const list = page.locator('.sc-list');
    await list.evaluate((e) => (e.scrollTop = 60));
    const scroll = await list.evaluate((e) => e.scrollTop);
    await page.evaluate(() => (window.__rows = [...document.querySelectorAll('.sc-row')]));
    const was = await page.locator('.sc-row').nth(3).textContent();
    // Emptied at any moment of the refresh, it says so.
    await page.evaluate(() => {
      window.__blank = 0;
      new MutationObserver(() => document.querySelector('.sc-row') || (window.__blank += 1)).observe(document.querySelector('.sc-list'), { childList: true, subtree: true });
    });
    await minute(page);
    const kept = await page.evaluate(() => ({ rows: window.__rows.filter((r) => r.isConnected).length, of: window.__rows.length, blank: window.__blank, picked: document.querySelector('.sc-pick').value, name: document.querySelector('.sc-pick').selectedOptions[0].textContent }));
    check('live market: Screener’s rows kept, the new stock added', kept.rows === kept.of && (await page.locator('.sc-row').count()) === kept.of + 1 && kept.blank === 0, JSON.stringify(kept));
    check('live market: the scroll, the screen and the sort kept', scroll > 0 && (await list.evaluate((e) => e.scrollTop)) >= scroll && kept.picked === 'minervini' && /Minervini/.test(kept.name) && (await page.locator('.sc-sort.on').textContent()) === 'RS', `${scroll} → ${await list.evaluate((e) => e.scrollTop)} ${await page.locator('.sc-sort.on').textContent()}`);
    check('live market: the figures moved', (await page.locator('.sc-list').textContent()).includes('NEWCOMER') && was.length > 0);
    const posts = Object.entries(sent).filter(([p]) => !p.startsWith('/api/workspaces') && p !== '/api/presence');
    check('live market: nothing written from live figures', posts.length === 0, posts.map(([p]) => p).join(' '));
    // The export is the server's, of the last close: its own whole list, not the live one cut to what both hold.
    await page.locator('.sc-exp').click();
    const [file] = await Promise.all([page.waitForEvent('download', { timeout: 8000 }), page.locator('.sc-exp-menu button', { hasText: 'CSV' }).click()]);
    const csv = readFileSync(await file.path(), 'utf8');
    check('live market: the export is the last close’s list, said so', csv.trim().split('\n').length === kept.of + 1 && !csv.includes('NEWCOMER') && /as of the last close/.test(await page.locator('body').textContent()), `${csv.trim().split('\n').length} lines`);
    check('live market: no page errors (Screener)', errors.length === 0, errors.join(' | '));
    await context.close();
    server.step = 0;
  }

  // Sectors with a group open, and the regime.
  {
    server.asked.length = 0;
    const { context, page } = await open(browser, { type: 'sectors' }, async () => null, signedIn, before);
    await page.locator('.sx-tile').nth(1).click();
    const name = await page.locator('.sx-tile.on .sx-name').textContent();
    await minute(page);
    check('live market: Sectors keeps the group open', (await page.locator('.sx-tile.on .sx-name').textContent()) === name && (await page.locator('.sx-row').count()) > 1, name);
    check('live market: Sectors asks once a minute', asks('/api/sectors') === 2 && asks('/api/stock-health') === 2, server.asked.map((a) => a.url).join(' '));
    await context.close();
    server.step = 0;
  }
  {
    const { context, page } = await open(browser, { type: 'regime' }, async () => null, signedIn, before);
    await page.locator('.rg-how > summary').click();
    const words = await page.locator('.rg-scale').textContent();
    check('live market: Regime says sizing uses the last close', /Uptrend/.test(await page.locator('.rg-state').textContent()) && /Sizing uses the last close’s reading/.test(words), words.slice(-140));
    await minute(page);
    check('live market: Regime keeps “How this works” open', await page.locator('.rg-how').evaluate((e) => e.open));
    await context.close();
    server.step = 0;
  }

  // Signed out: the same addresses, no session, the close's note.
  {
    server.asked.length = 0;
    server.statusAsks = 0;
    const { context, page } = await open(browser, { type: 'breadth', exchange: 'nse' }, async () => null, {}, before);
    await minute(page);
    check('live market: signed out, nothing live is asked or said', !server.asked.some((a) => a.url.includes('live') || a.session) && server.statusAsks === 0 && asks('/api/breadth') === 1 && /NSE close/.test(await note(page).textContent()) && (await page.locator('.mkt-dot').count()) === 0, server.asked.map((a) => a.url).join(' '));
    await context.close();
  }
}

// ---------------------------------------------------------------- trade marks

const TM_HEAD = 'symbol,isin,trade_date,exchange,segment,series,trade_type,auction,quantity,price,trade_id,order_id,order_execution_time';
/** An invented tradebook: `[symbol, isin, day, time, side, qty, price, trade, order]` a row. */
const tmCsv = (rows) => [TM_HEAD, ...rows.map(([s, isin, day, time, side, qty, price, id, order]) => `${s},${isin},${day},NSE,EQ,EQ,${side},false,${qty.toFixed(6)},${price.toFixed(6)},${id},${order},${day}T${time}`)].join('\n');
const TM_ISIN = 'INE000M01010';
const TM_YEAR = [
  // Where the daily chart's info box does not cover them.
  ['MACPOWER', TM_ISIN, '2026-06-17', '10:05:00', 'buy', 100, 900, 1, 11],
  ['MACPOWER', TM_ISIN, '2026-06-17', '10:05:02', 'buy', 50, 901, 2, 11],
  ['MACPOWER', TM_ISIN, '2026-07-14', '14:20:00', 'sell', 60, 960, 3, 12],
  ['MACPOWER', TM_ISIN, '2026-08-27', '11:20:00', 'buy', 30, 955, 6, 15],
  ['MACPOWER', TM_ISIN, '2026-09-22', '13:40:00', 'sell', 30, 965, 7, 16],
  ['MACPOWER', TM_ISIN, '2026-12-09', '09:15:00', 'buy', 40, 940, 4, 13],
  ['MACPOWER', TM_ISIN, '2026-12-09', '15:29:59', 'sell', 40, 950, 5, 14],
];

/** A server that keeps a tradebook and a journal, as bins/server does: `state` is what it holds. */
function tradeServer(state = { trades: [], fills: [], status: 200 }) {
  const json = (route, body, status = 200) => route.fulfill({ status, contentType: 'application/json', body: JSON.stringify(body) });
  const facts = () => ({ total: state.trades.length, trouble: null });
  return {
    state,
    before: async (context) => {
      await context.route('**/api/isins', (route) => json(route, { nse: { [TM_ISIN]: 'MACPOWER_NS', INE000R01010: 'RELIANCE_NS' }, bse: { [TM_ISIN]: 'MACPOWER_BO' } }));
      await context.route('**/api/journal/fills**', (route) => (state.status === 200 ? json(route, { fills: new URL(route.request().url()).searchParams.get('market').includes('MACPOWER') ? state.fills : [] }) : json(route, { error: 'sign in' }, state.status)));
      await context.route('**/api/tradebook', (route) => {
        const how = route.request().method();
        if (state.status !== 200) return json(route, { error: 'sign in' }, state.status);
        if (how === 'DELETE') state.trades = [];
        if (how === 'POST') {
          const rows = route.request().postDataJSON().trades;
          const key = (t) => [t[2], t[4], t[5], t[8], t[9]].join('|');
          const have = new Set(state.trades.map(key));
          const fresh = rows.filter((t) => !have.has(key(t)));
          state.trades = [...state.trades, ...fresh];
          return json(route, { read: rows.length, added: fresh.length, already: rows.length - fresh.length, changed: 0, rejected: 0, ...facts() });
        }
        return json(route, { trades: state.trades, ...facts() });
      });
    },
  };
}

/**
 * The reader's own trades on the chart (owner, 2026-12-22: "display buy and sell marks on the chart itself, just like
 * TradingView ... match the symbol from our data"): Chart settings → My trades reads several tradebooks at once, a holdings
 * file among them answered in words; Buy and Sell stand on MACPOWER's candles at once and after a reload; off in the
 * settings and by the right-click menu they are gone, and stay so after a reload; another stock's chart has none; a paper
 * trade is outlined; a new fill shows with no reload; no price is drawn until asked for; signed out they work from the
 * browser; the workspace saved holds no trade; a replay hides what had not been done; the saved picture has them.
 * `--trades-shot DIR` keeps pictures.
 */
async function tradeMarks(browser) {
  const dir = args.includes('--trades-shot') ? args[args.indexOf('--trades-shot') + 1] : null;
  // Colours of their own, so that a mark's pixels are known from the candles'.
  const [BUY, SELL] = ['#00c8ff', '#ff00c8'];
  const server = tradeServer();
  // The clock at 11:30 in India on a trading day, running: the paper book is asked for every 3 s, whenever this is run.
  const { context, page, errors } = await open(browser, { ...CHART, chartTheme: { tradesBuy: BUY, tradesSell: SELL } }, async () => null, undefined, async (c) => {
    await c.addInitScript((now) => {
      const real = Date.now.bind(Date);
      const off = now - real();
      Date.now = () => real() + off;
    }, MOCK_NOW);
    // No ticket waiting for an answer over the chart, as the mocks have at that hour.
    await c.route('**/api/trade/tickets', (route) => route.fulfill({ status: 200, contentType: 'application/json', body: '[]' }));
    await server.before(c);
  });
  const canvas = page.locator('.chartcol .canvasbox').first();
  const ink = async () => {
    await page.mouse.move(5, 5);
    await page.waitForTimeout(500);
    return pricePixels(page, [BUY, SELL]);
  };
  const shot = (name) => (dir ? page.screenshot({ path: `${dir}/flow-${name}.png` }) : null);
  const settings = async () => {
    await page.locator('.chartcol .cs-gear').click();
    await page.locator('.cs-dialog .set-nav button', { hasText: 'My trades' }).click();
    await page.waitForSelector('.cs-dialog .trs', { timeout: 6000 });
  };
  const close = async () => {
    await page.locator('.cs-dialog button', { hasText: /^Close$/ }).first().click();
    await page.waitForTimeout(300);
  };
  const tick = (label) => page.locator('.cs-dialog .set-check', { hasText: label }).locator('input');
  check('trade marks: none before an import', (await ink()).every((n) => n === 0));

  await settings();
  check('trade marks: an empty tradebook says so', /No trades yet/.test(await page.locator('.trs-kept').innerText()));
  const files = [
    { name: 'FY26-27.csv', mimeType: 'text/csv', buffer: Buffer.from(tmCsv(TM_YEAR)) },
    { name: 'holdings.csv', mimeType: 'text/csv', buffer: Buffer.from('"Instrument","Qty.","Avg. cost","LTP"\n"MACPOWER",50,900,960\n') },
    { name: 'FY24-25.csv', mimeType: 'text/csv', buffer: Buffer.from(tmCsv([['OLDMAC', TM_ISIN, '2024-08-05', '11:00:00', 'buy', 10, 400, 1, 1], ['RELIANCE', 'INE000R01010', '2024-08-06', '11:00:00', 'buy', 5, 1300, 2, 2]])) },
  ];
  const picker = page.locator('.trs input[type=file]');
  await picker.setInputFiles(files);
  await page.waitForSelector('.trs-files li:nth-child(3)', { timeout: 6000 });
  const lines = await page.locator('.trs-files li').allInnerTexts();
  check('trade marks: a line a file, the holdings file told from a tradebook', /FY26-27\.csv 7 trades read: 7 new/.test(lines[0]) && /This is the holdings file: it has no buy or sell dates/.test(lines[1]) && /2 trades read: 2 new/.test(lines[2]), lines.join(' ¦ '));
  const kept = `${await page.locator('.trs-kept').innerText()} ${(await page.locator('.trs-years').innerText()).replace(/\s+/g, ' ')}`.replace(/\s+/g, ' ');
  check('trade marks: the total, the last day and every year, one with none named', /9 trades/.test(kept) && /9 Dec 2026/.test(kept) && /FY2026-27 7 FY2025-26 none FY2024-25 2/.test(kept), kept);
  await shot('settings');
  await picker.setInputFiles(files.slice(0, 1));
  await page.waitForFunction(() => document.querySelectorAll('.trs-files li').length === 1, null, { timeout: 6000 });
  check('trade marks: the same file again adds none', /none new, 7 already here/.test(await page.locator('.trs-files').innerText()) && server.state.trades.length === 9, await page.locator('.trs-files').innerText());
  await close();
  const on = await ink();
  check('trade marks: Buy and Sell on the candles, with no reload', on[0] > 300 && on[1] > 300, on.join(' / '));
  await shot('daily');

  // A replay from late July: the June buy and the July sale, neither of the later two.
  await page.locator('button', { hasText: /^\s*Replay\s*$/ }).last().click();
  const plot = await canvas.boundingBox();
  await page.mouse.click(plot.x + 480, plot.y + plot.height * 0.8);
  await page.waitForTimeout(1200);
  const past = await ink();
  await shot('replay');
  check('trade marks: a replay shows only what had been done by then', past[0] > 100 && past[0] < on[0] * 0.75 && past[1] > 100 && past[1] < on[1] * 0.75, `${on.join(' / ')} → ${past.join(' / ')}`);
  await page.locator('button', { hasText: /^\s*Replay\s*$/ }).last().click();
  await page.waitForTimeout(1200);

  // The tag says B or S and no more; a price asked for is written beyond it, the tags as they were.
  const plot2 = await canvas.boundingBox();
  const bars = { x: plot2.x, y: plot2.y + 130, width: plot2.width * 0.7, height: plot2.height * 0.65 };
  const bare = await page.screenshot({ clip: bars });
  await settings();
  await tick('Show price').click();
  await close();
  const priced = await ink();
  const wrote = (await differ(page, bare, await page.screenshot({ clip: bars }))).rows.length;
  check('trade marks: Show price writes it by the tags', priced[0] >= on[0] && wrote >= 3 && wrote <= 8, `${on[0]} → ${priced[0]}, written in ${wrote} places`);
  await settings();
  await tick('Show price').click();
  // Rupees in its place: the same marks, more written by them.
  await tick('Show amount in ₹').click();
  await page.waitForTimeout(700);
  if (dir) await page.screenshot({ path: `${dir}/trades-amount.png` });
  check('trade marks: Show amount is kept with the chart', /"tradesAmount":"1"/.test(await page.evaluate(() => localStorage.getItem('tradoor:workspace'))));
  await tick('Show amount in ₹').click();
  await page.waitForTimeout(700);
  await page.locator('.cs-dialog .cs-group-head', { hasText: 'Buy and sell labels' }).locator('input').click();
  check('trade marks: with the marks off, the rest is greyed', await tick('Real trades').isDisabled());
  await close();
  check('trade marks: off in the settings, gone', (await ink()).every((n) => n === 0));
  await page.waitForTimeout(800);
  await page.reload({ waitUntil: 'load' });
  await page.waitForTimeout(3000);
  check('trade marks: still off after a reload', (await ink()).every((n) => n === 0));
  // The right-click menu's.
  const box = await canvas.boundingBox();
  const menu = async (item) => {
    await page.mouse.click(box.x + 200, box.y + box.height * 0.3, { button: 'right' });
    await page.locator('.menu button', { hasText: item }).click({ timeout: 4000 });
  };
  await menu('My trades');
  const again = await ink();
  check('trade marks: Show my trades in the right-click menu brings them back', again[0] > 300 && again[1] > 300, again.join(' / '));
  await page.waitForTimeout(800);
  await page.reload({ waitUntil: 'load' });
  await page.waitForTimeout(3000);
  const reloaded = await ink();
  check('trade marks: still on after a reload, from the server', reloaded[0] > 300 && (await page.evaluate(() => localStorage.getItem('tradoor:tradebook'))) === null, reloaded.join(' / '));
  const saved = await page.evaluate(() => localStorage.getItem('tradoor:workspace'));
  check('trade marks: the workspace holds the switches, no trade', !/OLDMAC|INE000M|2026-06-17/.test(saved));

  // A paper fill arrives while the chart is open: seen without a reload, outlined.
  await settings();
  await tick('Real trades').click();
  await close();
  check('trade marks: with real trades off and no paper ones, none', (await ink()).every((n) => n === 0));
  server.state.fills = [{ market: 'index:MACPOWER_NS', time: MOCK_NOW - 60 * 86_400_000, side: 'buy', qty: 25, price: 945, order: 'p1', source: 'paper' }];
  // Its position closes: what the page polls says so, and the marks follow.
  await context.route('**/api/trade/positions**', (route) => route.fulfill({ status: 200, contentType: 'application/json', body: '[]' }));
  await page.waitForTimeout(9000);
  const hollow = await ink();
  server.state.fills = [{ ...server.state.fills[0], source: 'dhan' }];
  await settings();
  await tick('Real trades').click();
  await tick('Paper trades').click();
  await close();
  await page.reload({ waitUntil: 'load' });
  await page.waitForTimeout(3000);
  const rest = server.state.trades;
  server.state.trades = [];
  await page.reload({ waitUntil: 'load' });
  await page.waitForTimeout(3000);
  const solid = await ink();
  check('trade marks: a paper trade is outlined, a real one filled', hollow[0] > 5 && solid[0] > 200 && solid[0] > hollow[0] * 3, `paper ${hollow[0]}, real ${solid[0]}`);
  server.state.trades = rest;

  // Another stock's chart has none of them.
  server.state.fills = [];
  check('trade marks: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();
  {
    const other = await open(browser, { ...CHART, link: null, market: 'index:SAILIFE_NS', chartTheme: { tradesBuy: BUY, tradesSell: SELL } }, async () => null, undefined, server.before);
    await other.page.waitForTimeout(1000);
    check('trade marks: another stock has none', (await pricePixels(other.page, [BUY, SELL])).every((n) => n === 0));
    if (dir) await other.page.screenshot({ path: `${dir}/flow-other.png` });
    await other.context.close();
  }
  // BSE's chart of the company: bought on NSE, seen there.
  {
    const bse = await open(browser, { ...CHART, link: null, market: 'index:MACPOWER_BO', chartTheme: { tradesBuy: BUY, tradesSell: SELL } }, async () => null, undefined, server.before);
    await bse.page.waitForTimeout(1000);
    check('trade marks: the company’s BSE chart has them', (await pricePixels(bse.page, [BUY, SELL])).every((n) => n > 300));
    await bse.context.close();
  }
  // Each trade in its own 15-minute bar; the workspace's picture has them.
  {
    const quarter = await open(browser, { ...CHART, timeframe: '15m', chartTheme: { tradesBuy: BUY, tradesSell: SELL } }, async () => null, undefined, server.before);
    await quarter.page.waitForTimeout(1500);
    const seen = await pricePixels(quarter.page, [BUY, SELL]);
    check('trade marks: on 15 minutes too', seen.every((n) => n > 100), seen.join(' / '));
    if (dir) await quarter.page.screenshot({ path: `${dir}/flow-15m.png` });
    const [download] = await Promise.all([quarter.page.waitForEvent('download', { timeout: 60_000 }), quarter.page.locator('.topbar [data-tip^="Save a sharp picture"]').click()]);
    const file = await download.path();
    if (dir) await download.saveAs(`${dir}/flow-saved.png`);
    const rgb = (hex) => hex.match(/\w\w/g).map((v) => parseInt(v, 16));
    const pic = await sharesIn(quarter.page, file, [{ x: 0, y: 0, w: 1, h: 1, rgb: rgb(BUY) }, { x: 0, y: 0, w: 1, h: 1, rgb: rgb(SELL) }]);
    check('trade marks: the saved picture has them', pic.shares.every((v) => v > 0.00005), JSON.stringify(pic.shares));
    await quarter.context.close();
  }
  // Two tabs: a file read in one is on the other's chart with no reload.
  {
    const two = tradeServer();
    const first = await open(browser, { ...CHART, chartTheme: { tradesBuy: BUY, tradesSell: SELL } }, async () => null, undefined, two.before);
    const tab = await first.context.newPage();
    await tab.goto(BASE, { waitUntil: 'load' });
    await tab.waitForTimeout(3000);
    const before = await pricePixels(tab, [BUY, SELL]);
    await first.page.bringToFront();
    await first.page.locator('.chartcol .cs-gear').click();
    await first.page.locator('.cs-dialog .set-nav button', { hasText: 'My trades' }).click();
    await first.page.locator('.trs input[type=file]').setInputFiles(files.slice(0, 1));
    await first.page.waitForSelector('.trs-files li', { timeout: 6000 });
    await tab.bringToFront();
    await tab.waitForTimeout(1500);
    const after = await pricePixels(tab, [BUY, SELL]);
    check('trade marks: an import shows in another tab, with no reload', before.every((n) => n === 0) && after.every((n) => n > 300), `${before.join(' / ')} → ${after.join(' / ')}`);
    await first.context.close();
  }
  // Signed out: this browser keeps the file, and the marks are there after a reload; Forget takes them.
  {
    const mine = await open(browser, { ...CHART, chartTheme: { tradesBuy: BUY, tradesSell: SELL } }, async () => null, undefined, tradeServer({ trades: [], fills: [], status: 401 }).before);
    const p = mine.page;
    await p.locator('.chartcol .cs-gear').click();
    await p.locator('.cs-dialog .set-nav button', { hasText: 'My trades' }).click();
    await p.locator('.trs input[type=file]').setInputFiles(files.slice(0, 1));
    await p.waitForSelector('.trs-files li', { timeout: 6000 });
    await p.reload({ waitUntil: 'load' });
    await p.waitForTimeout(3000);
    check('trade marks: signed out, from this browser after a reload', (await pricePixels(p, [BUY, SELL])).every((n) => n > 300));
    await p.locator('.chartcol .cs-gear').click();
    await p.locator('.cs-dialog .set-nav button', { hasText: 'My trades' }).click();
    await p.locator('.trs button', { hasText: 'Forget' }).click();
    await answered(p, true);
    await p.waitForTimeout(500);
    check('trade marks: Forget, asked first, takes them all', /No trades yet/.test(await p.locator('.trs-kept').innerText()) && (await p.evaluate(() => localStorage.getItem('tradoor:tradebook'))) === null);
    check('trade marks: no page errors signed out', mine.errors.length === 0, mine.errors.join(' | '));
    await mine.context.close();
  }
}

/** Invented: 40 at 1,400 and 60 at 1,450, 20 of the first sold: 80 held, 87,000 + 28,000. With Dhan's 20 at 1,460, 100 at 1,442. */
const MP_TRADES = [
  ['MACPOWER', TM_ISIN, '2026-09-22', '2026-09-22T10:05:00', 'NSE', true, 40, 1400, '1', 'O1'],
  ['MACPOWER', TM_ISIN, '2026-10-14', '2026-10-14T10:05:00', 'NSE', true, 60, 1450, '2', 'O2'],
  ['MACPOWER', TM_ISIN, '2026-11-05', '2026-11-05T10:05:00', 'NSE', false, 20, 1500, '3', 'O3'],
];
const MP_SESSION = { 'tradoor:session': 'a'.repeat(64) };

/** A server that holds stops and alerts, and a Dhan account with one stock, as bins/server does. */
function mineServer({ trades = MP_TRADES, dhan = 20, status = 200 } = {}) {
  const trade = tradeServer({ trades, fills: [], status });
  const state = { stops: {}, puts: [], made: 100, down: false, stand: {}, tells: true, close: null, alerts: [], next: 700, orders: 0, scale: 1, dhan, trade: trade.state };
  const json = (route, body, code = 200) => route.fulfill({ status: code, contentType: 'application/json', body: JSON.stringify(body) });
  return {
    state,
    before: async (c) => {
      await c.addInitScript((now) => {
        const real = Date.now.bind(Date);
        const off = now - real();
        Date.now = () => real() + off;
      }, MOCK_NOW);
      await trade.before(c);
      await c.route('**/api/trade/tickets', (route) => json(route, []));
      await c.route('**/api/trade/positions**', (route) => json(route, []));
      await c.route('**/api/trade/orders**', (route) => (route.request().method() === 'GET' ? json(route, []) : ((state.orders += 1), json(route, {}, 500))));
      await c.route('**/api/tradebook/context', (route) => json(route, { left: 0, last: '2026-12-22', stocks: { INE000M01: { market: 'index:MACPOWER_NS', events: [], days: {} } } }));
      await c.route('**/api/broker/account', (route) => json(route, { broker: 'dhan', asOf: Date.now(), stale: false, error: null, funds: null, positions: [], orders: [], trades: [], totals: { invested: 0, current: 0, holdingsPnl: 0, dayPnl: 0, positionsRealised: 0, positionsUnrealised: 0 }, holdings: state.dhan ? [{ market: 'index:MACPOWER_NS', symbol: 'MACPOWER', isin: TM_ISIN, qty: state.dhan, t1Qty: 0, mtfQty: 0, mtfT1Qty: 0, availableQty: state.dhan, collateralQty: 0, avgCost: 1460, ltp: 1500, value: 30_000, pnl: 800, pnlPct: 2.7, dayChange: 0, dayChangePct: 0 }] : [] }));
      await c.route(/\/api\/stops(\/|$)/, (route) => {
        if (status !== 200) return json(route, { error: 'sign in' }, status);
        const [how, key] = [route.request().method(), decodeURIComponent(new URL(route.request().url()).pathname.split('/')[3] ?? '')];
        const body = how === 'PUT' ? route.request().postDataJSON() : null;
        const [one, sub] = [key, new URL(route.request().url()).pathname.split('/')[4]];
        const put = (k, v) => (state.stops[k] = { ...v, on: '2026-12-15', put: state.scale, made: (state.made += 1) });
        if (how !== 'GET') state.puts.push([how, sub ? `${one}/${sub}` : one, body ?? route.request().postDataJSON()]);
        if (state.down) return json(route, { error: 'the disk is full' }, 500);
        const set = [];
        // What one would be, by a server that knows of a dividend or a demerger since the buy.
        if (how === 'POST' && key === 'preview') {
          state.puts.pop();
          (state.previews ??= []).push(Object.keys(route.request().postDataJSON().stops).length);
          const at = (v) => Math.max(state.stand.avg * (1 - v.trail.first / 100), state.stand.high.price * (1 - v.trail.trail / 100));
          const would = state.stand.scaled ? Object.fromEntries(Object.entries(route.request().postDataJSON().stops).map(([k, v]) => [k, { ...v, now: at(v), trail: { gone: false, sold: null, ...v.trail, ...state.stand } }])) : {};
          return json(route, { tells: true, stops: {}, would });
        }
        if (how === 'PUT' && !key) {
          for (const [k, v] of Object.entries(body.stops)) {
            if (body.onlyNew && state.stops[k]) continue;
            if (v) (put(k, v), set.push(k));
            else delete state.stops[k];
          }
        } else if (how === 'PUT' && key !== 'held') put(key, body);
        else if (how === 'POST' && key === 'undo') {
          for (const [k, m] of Object.entries(route.request().postDataJSON().made)) if (state.stops[k]?.made === m) delete state.stops[k];
        } else if (how === 'POST' && sub === 'checked') state.stand = {};
        if (how === 'DELETE') delete state.stops[key];
        const trail = { gone: false, goneOn: '', checked: '2026-12-14', odd: null, late: null, note: null, waits: false, high: { day: '2026-10-16', price: 1500 }, sold: null };
        return json(route, { tells: state.tells, set, stops: Object.fromEntries(Object.entries(state.stops).map(([k, v]) => [k, { ...v, now: +((v.price * state.scale) / v.put).toFixed(2), moved: false, close: state.close, ...(v.trail && { trail: { ...trail, ...v.trail, ...state.stand } }) }])) });
      });
      await c.route(/\/api\/alerts(\/\d+)?(\?|$)/, (route) => {
        const how = route.request().method();
        const id = Number(new URL(route.request().url()).pathname.split('/')[3]);
        if (how === 'GET') return json(route, { alerts: state.alerts, log: [], account: true });
        if (how === 'POST') {
          const b = route.request().postDataJSON();
          state.alerts.push({ id: (state.next += 1), message: null, active: true, createdAt: Date.now(), triggeredAt: null, startPrice: b.atPrice ?? null, ...b });
          return json(route, { alert: state.alerts.at(-1) });
        }
        if (how === 'DELETE') {
          state.alerts = state.alerts.filter((a) => a.id !== id);
          return json(route, {});
        }
        const a = state.alerts.find((x) => x.id === id);
        Object.assign(a, route.request().postDataJSON());
        return json(route, { alert: a });
      });
    },
  };
}

/** The rows of the price pane a line of `hex` runs along, from the page's top. */
async function lineRows(page, hex) {
  const box = await page.locator('.chartcol .canvasbox').first().boundingBox();
  await page.mouse.move(box.x + 4, box.y + box.height - 4);
  await page.waitForTimeout(350);
  const png = await page.screenshot({ clip: { x: box.x, y: box.y, width: box.width, height: box.height } });
  const rows = await page.evaluate(async ([b64, hex]) => {
    const img = new Image();
    img.src = `data:image/png;base64,${b64}`;
    await img.decode();
    const c = Object.assign(document.createElement('canvas'), { width: img.width, height: img.height });
    const g = c.getContext('2d');
    g.drawImage(img, 0, 0);
    const { data } = g.getImageData(0, 0, img.width, img.height);
    const rgb = parseInt(hex.slice(1), 16);
    const out = [];
    for (let y = 0; y < img.height; y++) {
      const at = [];
      for (let x = 0; x < img.width; x++) {
        const i = (y * img.width + x) * 4;
        if (Math.abs(data[i] - (rgb >> 16)) + Math.abs(data[i + 1] - ((rgb >> 8) & 255)) + Math.abs(data[i + 2] - (rgb & 255)) < 60) at.push(x);
      }
      // Short lines by the axis, their words just over them: the lowest of such rows is the line.
      if (at.length < 36) continue;
      if (out.length && y - out.at(-1).y < 22) out.pop();
      out.push({ y, x: at[0] });
    }
    return out;
  }, [png.toString('base64'), hex]);
  return { rows: rows.map((r) => box.y + r.y), xs: rows.map((r) => box.x + r.x), box };
}

/**
 * "My position" on a chart (owner, 2026-12-24: "Okay agree on holdings chart. Be sure to make everything togglable"):
 * what the usage above says. Every trade is invented.
 */
async function myPosition(browser) {
  const dir = args.includes('--mine-shot') ? args[args.indexOf('--mine-shot') + 1] : null;
  const server = mineServer();
  const { state } = server;
  const { context, page, errors } = await open(browser, { ...CHART }, async () => null, MP_SESSION, server.before);
  const shot = (name, p = page) => (dir ? p.screenshot({ path: `${dir}/mine-${name}.png` }) : null);
  const inks = await page.evaluate(() => ['--info', '--warn', '--muted'].map((v) => getComputedStyle(document.documentElement).getPropertyValue(v).trim()));
  const [AVG, STOP, BUY] = inks;
  const strip = page.locator('.mypos');
  await strip.waitFor({ timeout: 10_000 });
  const said = (await strip.innerText()).replace(/\s+/g, ' ');
  check('my position: both brokers’ shares, once, and the days held', /I hold 100/.test(said) && /Zerodha \+ Dhan/.test(said) && /84 days/.test(said), said);
  const about = await strip.locator('.mypos-say').getAttribute('aria-label');
  check('my position: each broker’s part, and a tradebook that is behind', /Zerodha: 80 shares at ₹1437\.50 · Dhan: 20 shares at ₹1460\.00/.test(about) && /Tradebook up to 5 Nov 2026/.test(about), about);
  const first = await lineRows(page, AVG);
  check('my position: one average line, no stop until he sets one, no buys', first.rows.length === 1 && (await lineRows(page, STOP)).rows.length === 0, JSON.stringify(first.rows));
  await shot('average');

  // Dragged: a first stop, where it is let go. The average stays.
  const drag = async (from, by) => {
    const x = first.xs[0] + 20;
    // Picked first, then dragged, as an order's line is.
    await page.mouse.click(x, from);
    await page.waitForTimeout(400);
    await page.mouse.down();
    for (let k = 1; k <= 6; k++) await page.mouse.move(x, from + (by * k) / 6);
    await page.mouse.up();
    await page.waitForTimeout(900);
  };
  await drag(first.rows[0], 70);
  const dragged = state.stops.INE000M01;
  const avgNow = await lineRows(page, AVG);
  const stopNow = await lineRows(page, STOP);
  check('my position: the average dragged sets a stop there, kept on the server', dragged && dragged.price < 1442 && dragged.price > 1300 && dragged.alert === null, JSON.stringify(state.stops));
  check('my position: the average itself has not moved', avgNow.rows.length === 1 && Math.abs(avgNow.rows[0] - first.rows[0]) < 12, `${first.rows} → ${avgNow.rows}`);
  // The stop's own line, taken hold of at once.
  const cand = first.box.x + first.box.width * 0.4;
  await page.mouse.move(stopNow.xs[0] + 24, stopNow.rows[0]);
  await page.mouse.down();
  for (let k = 1; k <= 6; k++) await page.mouse.move(stopNow.xs[0] + 24, stopNow.rows[0] + 5 * k);
  await page.mouse.up();
  await page.waitForTimeout(900);
  const once = state.stops.INE000M01.price;
  check('my position: the stop dragged without a click first', once < dragged.price, `${dragged.price} → ${once}`);
  check('my position: its lines begin at the last candle, not across the chart', first.xs[0] > cand && stopNow.xs[0] > cand, JSON.stringify([first.xs, stopNow.xs]));
  check('my position: the stop has a line of its own', stopNow.rows.length === 1 && stopNow.rows[0] > avgNow.rows[0], JSON.stringify(stopNow.rows));

  // Picked, with an alert.
  const box = page.locator('.mypos-box:not([data-leaving])');
  const openStop = async () => {
    await strip.locator('button', { hasText: /My stop|Set a stop/ }).click();
    await box.waitFor({ timeout: 4000 });
  };
  await openStop();
  check('my position: the box says it is no order', /This is a plan and an alert, not an order/.test(await box.innerText()));
  await box.locator('button', { hasText: /^10%$/ }).click();
  const out = (await box.locator('.mypos-out').first().innerText()).replace(/\s+/g, ' ');
  // 100 shares, 144.20 each: 14,420.
  check('my position: 10% under the average is worked out', /−₹14,420 against what you paid/.test(out) && /−10\.0% from your average/.test(out), out);
  await shot('stop-box');
  await box.locator('.set-check input').check();
  await box.locator('button', { hasText: /^Keep$/ }).click();
  await page.waitForTimeout(700);
  check('my position: kept with its alert at the same price', state.stops.INE000M01.price === 1297.8 && state.stops.INE000M01.how === '10%' && state.alerts.length === 1 && state.alerts[0].price === 1297.8 && state.stops.INE000M01.alert === state.alerts[0].id, JSON.stringify([state.stops, state.alerts]));
  await page.reload({ waitUntil: 'load' });
  await strip.waitFor({ timeout: 10_000 });
  check('my position: there after a reload, the alert on', /My stop 1297\.80 ?alert on/.test((await strip.innerText()).replace(/\s+/g, ' ')), await strip.innerText());
  // Typed, above the average.
  await openStop();
  await box.locator('input').first().fill('1480');
  check('my position: a stop above the average locks in a gain', /Locks in \+₹3,800/.test(await box.innerText()), await box.locator('.mypos-out').first().innerText());
  await page.keyboard.press('Enter');
  await page.waitForTimeout(700);
  check('my position: its alert moved with it, still one', state.alerts.length === 1 && state.alerts[0].price === 1480 && state.stops.INE000M01.price === 1480, JSON.stringify(state.alerts));
  await shot('stop-above');

  // What adding would do.
  await strip.locator('button', { hasText: 'If I add' }).click();
  await box.waitFor({ timeout: 4000 });
  await box.getByLabel('Shares to add').fill('100');
  await box.getByLabel('At price').fill('1500');
  // 144,200 + 150,000 over 200: 1,471; at 1,480, +1,800.
  const added = (await box.innerText()).replace(/\s+/g, ' ');
  check('my position: adding gives the average, the size and the stop', /₹1471\.00/.test(added) && /200 shares/.test(added) && /\+₹1,800/.test(added), added);
  await box.locator('button', { hasText: 'Rupees' }).click();
  await box.getByLabel('Rupees to add').fill('100000');
  check('my position: rupees buy whole shares', /\+66 for ₹99,000/.test((await box.innerText()).replace(/\s+/g, ' ')), await box.innerText());
  await shot('add-box');
  await page.keyboard.press('Escape');
  check('my position: Escape shuts it, nothing saved', (await box.count()) === 0 && state.stops.INE000M01.price === 1480);

  // The switches.
  const settings = async () => {
    await strip.locator('.mypos-gear').click();
    await page.waitForSelector('.cs-dialog .trs', { timeout: 6000 });
  };
  const tick = (label) => page.locator('.cs-dialog .set-check', { hasText: label }).locator('input');
  const turn = async (...labels) => {
    if (!(await page.locator('.cs-dialog').count())) await settings();
    for (const l of labels) await tick(l).click();
    await page.locator('.cs-dialog button', { hasText: /^Close$/ }).click();
    await page.waitForTimeout(500);
  };
  await turn('Buys still held');
  const buys = await lineRows(page, BUY);
  await shot('buys');
  await turn('My average');
  const noAvg = await lineRows(page, AVG);
  await turn('My stop');
  const noStop = await lineRows(page, STOP);
  check('my position: the average and the stop each has a switch', noAvg.rows.length === 0 && noStop.rows.length === 0, JSON.stringify([buys.rows, noAvg.rows, noStop.rows]));
  await turn('My average', 'My stop', 'Hide amounts');
  const hidden = `${await strip.innerText()} ${await strip.locator('.mypos-say').getAttribute('aria-label')}`;
  check('my position: amounts hidden, no rupees of his and no share count', !/shares|I hold|₹(?!1437|1460)/.test(hidden), hidden);
  await shot('hidden');
  await turn('Hide amounts');

  // Pictures.
  const picture = async (name) => {
    const [download] = await Promise.all([page.waitForEvent('download', { timeout: 60_000 }), page.locator('.topbar [data-tip^="Save a sharp picture"]').click()]);
    if (dir) await download.saveAs(`${dir}/mine-${name}.png`);
    const rgb = (hex) => hex.match(/\w\w/g).map((v) => parseInt(v, 16));
    const { shares } = await sharesIn(page, await download.path(), [{ x: 0, y: 0, w: 1, h: 1, rgb: rgb(AVG) }, { x: 0, y: 0, w: 1, h: 1, rgb: rgb(STOP) }]);
    return shares;
  };
  // The tab captured instead (Markup never opened): the strip is out of that as well.
  const shot2 = (on) => page.evaluate((v) => {
    document.documentElement.toggleAttribute('data-shooting', v);
    return getComputedStyle(document.querySelector('.mypos')).visibility;
  }, on);
  check('my position: hidden while the tab is captured, back after', (await shot2(true)) === 'hidden' && (await shot2(false)) === 'visible');
  const without = await picture('picture-without');
  const back = await lineRows(page, AVG);
  await turn('Draw my lines in pictures');
  const withIt = await picture('picture-with');
  check('my position: not in a saved picture until asked for', withIt[0] > without[0] * 3 && withIt[1] > without[1] && withIt[0] > 0.00005, JSON.stringify({ without, withIt }));
  check('my position: its strip is in no picture, asked for or not', await page.locator('.mypos').evaluate((e) => e.hasAttribute('data-noshot')));
  check('my position: still on the chart after the picture', back.rows.length === 1);

  // The right-click menu's.
  const b = first.box;
  await page.mouse.click(b.x + 200, b.y + b.height * 0.75, { button: 'right' });
  await page.locator('.menu button', { hasText: 'My position' }).click();
  await page.waitForTimeout(500);
  check('my position: hidden from the right-click menu, strip and lines', (await strip.count()) === 0 && (await lineRows(page, AVG)).rows.length === 0);
  await page.mouse.click(b.x + 200, b.y + b.height * 0.75, { button: 'right' });
  await page.locator('.menu button', { hasText: 'My position' }).click();
  await strip.waitFor({ timeout: 4000 });

  // A split's ex-date, 1:5: stop and alert carried by the server, the chart still at yesterday's price.
  state.scale = 0.2;
  state.alerts[0].price = 296;
  await page.reload({ waitUntil: 'load' });
  await strip.waitFor({ timeout: 10_000 });
  await openStop();
  const shown = await box.locator('input').first().inputValue();
  await box.locator('input').first().fill('280');
  await page.keyboard.press('Enter');
  await page.waitForTimeout(700);
  const [kept, rings] = [state.stops.INE000M01, state.alerts[0]];
  check('my position: on an ex-date, typed over the stop shown, in its terms', shown === '296.00' && kept.price === 280 && kept.was === 296, JSON.stringify([shown, kept]));
  check('my position: its alert goes where the server put the stop, scaled no more', state.alerts.length === 1 && rings.price === 280 && rings.now === true && kept.alert === rings.id, JSON.stringify(state.alerts));

  // Cleared, its alert with it.
  await openStop();
  await box.locator('button', { hasText: 'Clear stop' }).click();
  await page.waitForTimeout(700);
  check('my position: cleared, its alert deleted with it', !state.stops.INE000M01 && state.alerts.length === 0 && /Set a stop/.test(await strip.innerText()), JSON.stringify([state.stops, state.alerts]));
  // Sold out: gone.
  state.trade.trades = [...MP_TRADES, ['MACPOWER', TM_ISIN, '2026-12-01', '2026-12-01T10:05:00', 'NSE', false, 80, 1500, '4', 'O4']];
  state.dhan = 0;
  await page.reload({ waitUntil: 'load' });
  await page.waitForTimeout(3500);
  check('my position: nothing held, nothing drawn', (await strip.count()) === 0 && (await lineRows(page, AVG)).rows.length === 0);
  check('my position: no order was ever sent', state.orders === 0);
  const saved = await page.evaluate(() => localStorage.getItem('tradoor:workspace'));
  check('my position: the workspace holds no trade and no stop', !/INE000M|1297\.8|1442/.test(saved));
  check('my position: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();

  // Signed out: the tradebook and the stop from this browser.
  {
    const out = mineServer({ status: 401, dhan: 0 });
    const kept = JSON.stringify({ v: 1, trades: MP_TRADES });
    const mine = await open(browser, { ...CHART }, async () => null, undefined, out.before);
    const p = mine.page;
    await p.locator('.chartcol .cs-gear').click();
    await p.locator('.cs-dialog .set-nav button', { hasText: 'My trades' }).click();
    const csv = tmCsv(MP_TRADES.map((t) => [t[0], t[1], t[2], t[3].slice(11), t[5] ? 'buy' : 'sell', t[6], t[7], t[8], t[9].slice(1)]));
    await p.locator('.trs input[type=file]').setInputFiles([{ name: 'a.csv', mimeType: 'text/csv', buffer: Buffer.from(csv) }]);
    await p.waitForSelector('.trs-files li', { timeout: 6000 });
    await p.locator('.cs-dialog button', { hasText: /^Close$/ }).click();
    await p.locator('.mypos').waitFor({ timeout: 8000 });
    check('my position: signed out, from the tradebook in this browser', /I hold 80/.test(await p.locator('.mypos').innerText()), `${await p.locator('.mypos').innerText()} ${kept.length}`);
    await p.locator('.mypos button', { hasText: 'Set a stop' }).click();
    await p.locator('.mypos-box input').first().fill('1300');
    await p.keyboard.press('Enter');
    await p.waitForTimeout(500);
    await p.reload({ waitUntil: 'load' });
    await p.locator('.mypos').waitFor({ timeout: 8000 });
    check('my position: and its stop kept there', /My stop 1300\.00/.test(await p.locator('.mypos').innerText()), await p.locator('.mypos').innerText());
    check('my position: no page errors signed out', mine.errors.length === 0, mine.errors.join(' | '));
    await mine.context.close();
  }
  // Holdings: his stop in place of the rule's, marked.
  {
    const held = mineServer();
    held.state.stops.INE000M01 = { price: 1300, on: '2026-12-01', how: 'price', symbol: 'MACPOWER', isin: TM_ISIN, alert: null };
    const h = await open(browser, { type: 'holdings', source: 'dhan', view: 'holdings' }, async () => null, MP_SESSION, held.before);
    const mark = h.page.locator('.hd-own').first();
    await mark.waitFor({ timeout: 10_000 }).catch(() => undefined);
    check('my position: Holdings uses his stop, marked as his', /1,?300\.00\s*mine/.test(await mark.innerText().catch(() => '')), await mark.innerText().catch(() => 'none'));
    await shot('holdings', h.page);
    await h.context.close();
  }
}

/**
 * "Apply to all charts" and "Show on: Only this chart" with two charts side by side (owner, 2026-12-25): what is
 * copied, what stays, and back again. Every trade is invented.
 */
async function applyCharts(browser) {
  const dir = args.includes('--apply-shot') ? args[args.indexOf('--apply-shot') + 1] : null;
  const server = mineServer();
  const doc = workspace(CHART);
  const [pid] = Object.keys(doc.panels);
  doc.panels[pid] = { ...doc.panels[pid], studies: 'ema:50,rsi:14', studyStyles: { 'ema:50/line': '#ff8800,3,' }, chartTheme: { bull: '#3366ff' } };
  doc.panels.two = { ...doc.panels[pid], studies: 'ema:20', studyStyles: {}, chartTheme: { bull: '#cc33cc' } };
  doc.root = { kind: 'split', id: 'split-two', dir: 'row', sizes: [0.6, 0.4], children: [{ kind: 'tabs', id: 'tabs-1', panels: [pid], active: pid }, { kind: 'tabs', id: 'tabs-2', panels: ['two'], active: 'two' }] };
  const { context, page, errors } = await open(browser, CHART, async () => null, { ...MP_SESSION, 'tradoor:workspace': JSON.stringify(doc) }, server.before);
  const stored = () => page.evaluate(() => JSON.parse(localStorage.getItem('tradoor:workspace')));
  const strips = () => page.locator('.mypos').count();
  const dialog = page.locator('.dialog.cs-dialog');
  await page.locator('.mypos').first().waitFor({ timeout: 10_000 });
  check('apply charts: both charts show the position to begin with', (await page.locator('.chartcol').count()) === 2 && (await strips()) === 2, `${await strips()}`);
  await page.locator('.chartcol .cs-gear').first().click();
  await dialog.waitFor({ timeout: 6000 });
  await dialog.locator('.set-nav button', { hasText: /^My trades$/ }).click();
  await dialog.locator('button', { hasText: /^Only this chart$/ }).click();
  await page.waitForTimeout(700);
  if (dir) await page.screenshot({ path: `${dir}/apply-only.png` });
  const at = await page.locator('.mypos').first().boundingBox();
  check('apply charts: only this chart: the second one is clear of it', (await strips()) === 1 && at.x < 700, `${await strips()} at ${at.x}`);

  await dialog.locator('button', { hasText: 'Apply to all charts' }).click();
  const box = dialog.locator('.cs-apply');
  await box.waitFor({ timeout: 4000 });
  check('apply charts: said before it is done, the trades left out', /indicators are replaced/.test(await box.innerText()) && !(await box.locator('.set-check', { hasText: 'My trades' }).locator('input').isChecked()));
  if (dir) await page.screenshot({ path: `${dir}/apply-box.png` });
  await box.locator('button', { hasText: /^Apply$/ }).click();
  await page.waitForTimeout(900);
  const done = await stored();
  const [one, two] = [done.panels[pid], done.panels.two];
  check('apply charts: the second chart has its indicators and their colours', two.studies === one.studies && JSON.stringify(two.studyStyles) === JSON.stringify(one.studyStyles) && one.studies === 'ema:50,rsi:14', JSON.stringify([two.studies, two.studyStyles]));
  check('apply charts: and its candle colour', done.theme.bull === '#3366ff' && !two.chartTheme?.bull, JSON.stringify([done.theme.bull, two.chartTheme]));
  check('apply charts: the position still on the first alone', (await strips()) === 1);
  await dialog.locator('button', { hasText: /^Close$/ }).click();
  if (dir) await page.screenshot({ path: `${dir}/apply-done.png` });
  await page.locator('.toast', { hasText: 'Applied to 1 other chart' }).click();
  await page.waitForTimeout(900);
  const back = await stored();
  check('apply charts: undone at a click', back.panels.two.studies === 'ema:20' && back.panels.two.chartTheme.bull === '#cc33cc' && back.theme.bull !== '#3366ff', JSON.stringify(back.panels.two));
  await page.locator('.chartcol .cs-gear').first().click();
  await dialog.locator('.set-nav button', { hasText: /^My trades$/ }).click();
  await dialog.locator('button', { hasText: /^All charts$/ }).click();
  await page.waitForTimeout(700);
  check('apply charts: the position on both again', (await strips()) === 2);
  check('apply charts: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();
}

/**
 * The trailing stop (owner, 2026-12-25: "Build trail & tracking"): 15% under his average first, then 20% under the highest
 * close; set in the stop's box, by hand-worked closes; under water said; its line on the chart, dragged only after a word;
 * an old alert gone with the fixed stop; adding; the average followed; Holdings' checks, each a filter; set on all without
 * one, unticked and undone; signed out, in this browser, with no message and that said. No order (--trail-shot DIR).
 */
async function trailingStop(browser) {
  const dir = args.includes('--trail-shot') ? args[args.indexOf('--trail-shot') + 1] : null;
  const server = mineServer();
  const { state } = server;
  const DAY = 86_400_000;
  // Daily closes of his stock, by hand: from 1,450 up to 1,810 in November, 1,700 the last.
  const closes = (peak = 1810, dip = null) => {
    const rows = [];
    for (let d = Date.UTC(2026, 7, 3); d <= Date.UTC(2026, 11, 14); d += DAY) {
      if ([0, 6].includes(new Date(d).getUTCDay())) continue;
      const day = new Date(d).toISOString().slice(0, 10);
      const c = day === '2026-11-20' ? peak : dip && day === '2026-12-02' ? dip : day < '2026-11-20' ? 1450 : 1700;
      rows.push([d, c, c + 8, c - 8, c, 1_000_000]);
    }
    return rows;
  };
  let bars = closes();
  const before = async (c) => {
    await server.before(c);
    await c.route('**/api/index/candles?**', (route) => {
      const u = new URL(route.request().url()).searchParams;
      return u.get('symbol') === 'MACPOWER_NS' && u.get('interval') === '1d' && u.get('limit') === '2000' ? route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(bars) }) : route.fallback();
    });
  };
  const { context, page, errors } = await open(browser, { ...CHART }, async () => null, MP_SESSION, before);
  const shot = (name, p = page) => (dir ? p.screenshot({ path: `${dir}/trail-${name}.png` }) : null);
  const STOP = await page.evaluate(() => getComputedStyle(document.documentElement).getPropertyValue('--warn').trim());
  const strip = page.locator('.mypos');
  await strip.waitFor({ timeout: 10_000 });
  const box = page.locator('.mypos-box:not([data-leaving])');
  const openStop = async () => {
    await strip.locator('button', { hasText: /My stop|Set a stop/ }).click();
    await box.waitFor({ timeout: 4000 });
  };
  const text = async (l) => (await l.innerText()).replace(/\s+/g, ' ');
  const trailing = () => box.locator('[role=radio]', { hasText: 'Trailing' });
  // A fixed one with an alert first: as it always was, and its alert goes with it.
  await openStop();
  check('trailing stop: the box opens on the fixed kind', (await box.locator('[role=radio]', { hasText: 'Fixed' }).getAttribute('aria-checked')) === 'true' && (await box.locator('.mypos-picks').count()) === 1);
  await box.locator('button', { hasText: /^10%$/ }).click();
  await box.locator('.set-check input').check();
  await box.locator('button', { hasText: /^Keep$/ }).click();
  await page.waitForTimeout(700);
  check('trailing stop: a fixed one is sent as before, with nothing new in it', !('trail' in state.stops.INE000M01) && state.alerts.length === 1, JSON.stringify(state.stops));
  await openStop();
  await trailing().click();
  await box.locator('b', { hasText: 'for the next close' }).waitFor({ timeout: 6000 });
  // 1,442 less 15% is 1,225.70; 1,810 less 20% is 1,448: +600 on 100 shares.
  const said = await text(box);
  check('trailing stop: 20% under the highest close, worked out before it is kept', /₹1448\.00 for the next close: 20% under the highest close, ₹1810\.00 on 20 Nov 26/.test(said) && /Locks in \+₹600 there \(\+0\.4%\)/.test(said), said);
  check('trailing stop: 15 and 20 the usual, and what buying more does', (await box.locator('input').nth(0).inputValue()) === '15' && (await box.locator('input').nth(1).inputValue()) === '20' && /If you buy more, or sell a part, the first stop follows your new average/.test(said) && /not an order/.test(said), said);
  check('trailing stop: not under water, not said so', !/would have sold/.test(said));
  await shot('box');
  await box.locator('input').nth(1).fill('35');
  await page.waitForTimeout(400);
  check('trailing stop: the percent changed, the first stop is the higher', /₹1225\.70 for the next close: 15% under your average/.test(await text(box)), await text(box));
  await box.locator('input').nth(1).fill('200');
  check('trailing stop: nonsense is refused', /Each from 1 to 90 percent/.test(await text(box)) && (await box.locator('button', { hasText: /^Keep$/ }).isDisabled()));
  await box.locator('input').nth(1).fill('20');
  await box.locator('b', { hasText: '1448.00' }).waitFor({ timeout: 6000 });
  await box.locator('button', { hasText: /^Keep$/ }).click();
  await page.waitForTimeout(900);
  const kept = state.stops.INE000M01;
  check('trailing stop: kept with its rule, his average and first buy, the old alert gone', kept.trail.first === 15 && kept.trail.trail === 20 && kept.trail.avg === 1442 && kept.trail.since === '2026-09-22' && kept.price === 1448 && kept.alert === null && state.alerts.length === 0, JSON.stringify([kept, state.alerts]));
  check('trailing stop: the strip says it trails', /My stop 1448\.00 ?trailing/.test(await text(strip)), await text(strip));

  // Its line, and dragging it.
  const line = await lineRows(page, STOP);
  check('trailing stop: one line on the chart', line.rows.length === 1, JSON.stringify(line.rows));
  await page.mouse.move(line.xs[0] + 24, line.rows[0]);
  await page.locator('.ct-x-tip').waitFor({ timeout: 5000 }).catch(() => undefined);
  check('trailing stop: its line’s tip says how it moves', /rises with the highest close/.test((await page.locator('.ct-x-tip').getAttribute('aria-label').catch(() => '')) ?? ''));
  await shot('chart');
  const drag = async (accept) => {
    let asked = '';
    const at = await lineRows(page, STOP);
    await page.mouse.move(at.xs[0] + 24, at.rows[0]);
    await page.mouse.down();
    for (let k = 1; k <= 6; k++) await page.mouse.move(at.xs[0] + 24, at.rows[0] + 6 * k);
    await page.mouse.up();
    asked = await answered(page, accept);
    await page.waitForTimeout(900);
    return asked;
  };
  const asked = await drag(false);
  check('trailing stop: dragged, it asks, and no leaves it trailing', /Make it a fixed stop at ₹/.test(asked) && state.stops.INE000M01.price === 1448 && !!state.stops.INE000M01.trail, asked);
  check('trailing stop: and the line goes back', Math.abs((await lineRows(page, STOP)).rows[0] - line.rows[0]) < 4);

  // Adding: 100 more at 1,500 makes 1,471, 15% under which is no matter past the trail.
  await strip.locator('button', { hasText: 'If I add' }).click();
  await box.getByLabel('Shares to add').fill('100');
  await box.getByLabel('At price').fill('2500');
  check('trailing stop: adding far over moves the first stop past the trail', /At my trail, ₹1675\.35/.test(await text(box)), await text(box));
  await page.keyboard.press('Escape');
  check('trailing stop: yes makes it a fixed one there', /fixed stop/.test(await drag(true)) && !state.stops.INE000M01.trail && state.stops.INE000M01.price < 1448, JSON.stringify(state.stops));

  // Under water: 1,447 on 2 December.
  bars = closes(1810, 1447);
  await page.reload({ waitUntil: 'load' });
  await strip.waitFor({ timeout: 10_000 });
  await openStop();
  await trailing().click();
  await box.locator('.mypos-warn').waitFor({ timeout: 6000 });
  check('trailing stop: under water already is said, with the day and the price', /it would have sold on 2 Dec 26 at ₹1447\.00/.test(await text(box.locator('.mypos-warn'))) && /back over it/.test(await text(box.locator('.mypos-warn'))), await text(box.locator('.mypos-warn')));
  await shot('under-water');
  await box.locator('button', { hasText: /^Keep$/ }).click();
  await page.waitForTimeout(700);

  // More bought, by the tradebook: the server works out his average itself, and no page says a word of it.
  state.trade.trades = [...MP_TRADES, ['MACPOWER', TM_ISIN, '2026-12-01', '2026-12-01T10:05:00', 'NSE', true, 100, 1700, '4', 'O4']];
  state.puts.length = 0;
  await page.reload({ waitUntil: 'load' });
  await strip.waitFor({ timeout: 10_000 });
  await page.waitForTimeout(2500);
  check('trailing stop: the page does not tell the server his average', state.puts.length === 0, JSON.stringify(state.puts));
  // A page behind: what it shows is not what is kept, and that is said.
  state.stand = { avg: 288.4 };
  await openStop();
  await box.locator('b', { hasText: 'for the next close' }).waitFor({ timeout: 6000 });
  await box.locator('button', { hasText: /^Keep$/ }).click();
  await page.waitForTimeout(700);
  const sent = state.puts.find(([h]) => h === 'PUT')?.[2];
  check('trailing stop: his average goes with the day whose shares it is of', /^2026-\d\d-\d\d$/.test(sent?.trail?.terms ?? ''), JSON.stringify(sent));
  check('trailing stop: another average on the server is said', /Your server has your average as ₹288\.40, not the ₹1571\.00/.test(await text(page.locator('.toasts'))), await text(page.locator('.toasts')));

  // Checked up to, and what keeps it from being.
  const stand = async (x) => {
    state.stand = x;
    await page.reload({ waitUntil: 'load' });
    await strip.waitFor({ timeout: 10_000 });
    await openStop();
  };
  await stand({});
  check('trailing stop: checked up to a day', /Checked up to 14 Dec 26\./.test(await text(box)), await text(box));
  await stand({ checked: '2026-12-10', late: 'its prices of 14 Dec 2026 have not come: the last here are of 10 Dec 2026', waits: true });
  check('trailing stop: a check that stopped is said, and why', /Checked up to 10 Dec 26\. Not since: its prices of 14 Dec 2026 have not come/.test(await text(box)) && /A message about it is waiting/.test(await text(box)), await text(box));
  await shot('late');
  // After a large dividend: the server's own average and highest close, and why the level is lower.
  await stand({ scaled: true, avg: 900, high: { day: '2026-10-16', price: 1000 }, note: 'the level is 18% lower for the dividend of 4 Dec 2026, which you were paid' });
  await box.locator('b', { hasText: 'for the next close' }).waitFor({ timeout: 6000 });
  check('trailing stop: a large dividend took the level down, and the box says so', /₹800\.00 for the next close/.test(await text(box)) && /The level is 18% lower for the dividend of 4 Dec 2026/.test(await text(box)) && /A dividend of 5% of the price or more takes it down/.test(await text(box)), await text(box));
  await shot('dividend');
  // A new one on the same shares: the box says what the server would keep, before it is kept, and the word after says why.
  {
    const was = state.stops;
    state.stops = {};
    await page.reload({ waitUntil: 'load' });
    await strip.waitFor({ timeout: 10_000 });
    await openStop();
    await trailing().click();
    await box.locator('b', { hasText: '₹800.00 for the next close' }).waitFor({ timeout: 6000 }).catch(() => {});
    check('trailing stop: a new one is shown lowered for a dividend since the buy', /₹800\.00 for the next close/.test(await text(box)) && /The level is 18% lower for the dividend of 4 Dec 2026/.test(await text(box)), await text(box));
    await shot('dividend-new');
    await box.locator('button', { hasText: /^Keep$/ }).click();
    await page.waitForTimeout(700);
    const said = await text(page.locator('.toasts'));
    check('trailing stop: kept, and that the average counts as less is said', /Kept at ₹800\.00/.test(said) && /Your average counts as ₹900\.00 here, not ₹1571\.00/.test(said) && Object.keys(state.stops).length === 1, said);
    state.stops = was;
  }
  // On hold for an odd price.
  await stand({ odd: { day: '2026-12-09', words: 'it closed 48% lower in a day', asks: true } });
  check('trailing stop: an odd price is asked about, the stop on hold', /Price adjusted or unusual: check this stop\. On 9 Dec 26: it closed 48% lower in a day/.test(await text(box)) && /on hold/.test(await text(strip)) && /you are reminded each week/.test(await text(box)), await text(box));
  await shot('odd');
  await box.locator('button', { hasText: 'It was a split' }).click();
  await page.waitForTimeout(700);
  check('trailing stop: settled as an adjustment, it is at work again', JSON.stringify(state.puts.at(-1)) === '["POST","INE000M01/checked",{"real":false}]' && !/on hold/.test(await text(strip)), JSON.stringify(state.puts.at(-1)));
  await stand({ odd: { day: '2026-12-09', words: 'a demerger', asks: false } });
  check('trailing stop: one the exchange adjusted for is only kept again', (await box.locator('.mypos-odd button').count()) === 1 && /a demerger/.test(await text(box)));
  // Asleep, with something else bought: shown as that.
  await stand({ gone: true, goneOn: '2026-12-10' });
  check('trailing stop: asleep is said, and is not no stop', /My stop: asleep/.test(await text(strip)) && /Asleep since 10 Dec 26: the shares it was for were sold/.test(await text(box)), `${await text(strip)} ${await text(box)}`);
  await shot('asleep');
  // Sold out: offered to be cleared.
  state.trade.trades = [...state.trade.trades, ['MACPOWER', TM_ISIN, '2026-12-10', '2026-12-10T10:05:00', 'NSE', false, 180, 1700, '5', 'O5']];
  state.dhan = 0;
  await page.reload({ waitUntil: 'load' });
  await page.waitForTimeout(4000);
  check('trailing stop: nothing held any more, it is offered to be cleared', /You no longer hold this/.test(await text(strip)), await text(strip));
  check('trailing stop: no order was ever sent', state.orders === 0);
  check('trailing stop: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();

  // Holdings: the checks, the filter, and all at once.
  {
    const h = mineServer();
    bars = closes();
    const p2 = await open(browser, { type: 'holdings', source: 'both', view: 'holdings' }, async () => null, { ...MP_SESSION, 'tradoor:holdings': JSON.stringify([{ instrument: 'RELIANCE', qty: 10, avg: 1_400, isin: 'INE000R01010' }, { instrument: 'SAILIFE', qty: 50, avg: 812.3 }]) }, async (c) => {
      const s2 = server.state;
      await h.before(c);
      h.state.trade.trades = [...MP_TRADES, ['RELIANCE', 'INE000R01010', '2026-10-05', '2026-10-05T10:00:00', 'NSE', true, 10, 1400, '9', 'O9']];
      await c.route('**/api/tradebook/context', (route) => route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify({ left: 0, last: '2026-12-22', stocks: { INE000M01: { market: 'index:MACPOWER_NS', events: [], days: {} }, INE000R01: { market: 'index:RELIANCE_NS', events: [], days: {} } } }) }));
      await c.route('**/api/index/candles?**', (route) => {
        const u = new URL(route.request().url()).searchParams;
        return u.get('interval') === '1d' && u.get('limit') === '2000' ? route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(bars) }) : route.fallback();
      });
      void s2;
    });
    const p = p2.page;
    const check3 = (id) => p.locator(`.st-check[data-check="${id}"]`);
    const count = async (id) => Number(await check3(id).locator('b').innerText());
    await check3('none').waitFor({ timeout: 10_000 });
    await p.waitForTimeout(1500);
    const rows = () => p.locator('.hd-row .name').allInnerTexts();
    check('trailing stop: Holdings counts the stocks with no stop', (await count('none')) === 3 && (await rows()).length === 3, `${await count('none')} of ${await rows()}`);
    const tip = await check3('risk').getAttribute('data-tip');
    check('trailing stop: the account’s size is said, and what it is taken from', /Account size is ₹[\d,]+: the value of these holdings/.test(tip), tip);
    await p.locator('.st-all').click();
    await p.locator('.st-list label.st-row').nth(1).waitFor({ timeout: 10_000 });
    await p.waitForTimeout(600);
    const list = await text(p.locator('.st-list'));
    check('trailing stop: all without one, each level shown before anything is saved', /MACPOWER 1442\.00 1810\.00 1448\.00/.test(list) && /RELIANCE 1400\.00 1810\.00 1448\.00/.test(list) && /Not here: SAILIFE/.test(list) && Object.keys(h.state.stops).length === 0, list);
    check('trailing stop: what all of them would be is asked of the server once', h.state.previews?.join() === '2', `${h.state.previews}`);
    await shot('holdings-all', p);
    await p.locator('.st-list label.st-row', { hasText: 'RELIANCE' }).locator('input').uncheck();
    await p.locator('.st-go .primary').click();
    await p.locator('.st-done', { hasText: 'set on' }).waitFor({ timeout: 5000 });
    check('trailing stop: one unticked is left out, one set', Object.keys(h.state.stops).join() === 'INE000M01' && h.state.stops.INE000M01.trail.avg === 1442 && (await count('none')) === 2, JSON.stringify(h.state.stops));
    check('trailing stop: its row says which stop, and how far', /1448\.00 ?trail/.test(await text(p.locator('.hd-row', { hasText: 'MACPOWER' }))) && /%/.test(await text(p.locator('.hd-row', { hasText: 'MACPOWER' }))), await text(p.locator('.hd-row', { hasText: 'MACPOWER' })));
    await check3('none').click();
    await p.waitForTimeout(300);
    check('trailing stop: a check is a filter', !(await rows()).includes('MACPOWER') && (await rows()).length === 2, (await rows()).join());
    await p.locator('.st-link', { hasText: 'Show all' }).click();
    await shot('holdings', p);
    await p.locator('.st-done .st-link').click();
    await p.waitForTimeout(600);
    check('trailing stop: Undo takes them off', Object.keys(h.state.stops).length === 0 && (await count('none')) === 3 && (await p.locator('.st-done').count()) === 0, JSON.stringify(h.state.stops));
    // One of them set in another tab since the list was made: it stands. Undone, one changed since stands too.
    await p.locator('.st-all').click();
    await p.locator('.st-list label.st-row').nth(1).waitFor({ timeout: 10_000 });
    await p.waitForTimeout(600);
    h.state.stops.INE000R01 = { price: 1200, on: '2026-12-15', how: 'price', symbol: 'RELIANCE', isin: 'INE000R01010', alert: 5, put: 1, made: 3 };
    await p.locator('.st-go .primary').click();
    await p.locator('.st-done', { hasText: 'set on' }).waitFor({ timeout: 5000 });
    check('trailing stop: one set meanwhile in another tab stands', h.state.stops.INE000R01.price === 1200 && !!h.state.stops.INE000M01.trail && /1 had one by now, and kept it/.test(await text(p.locator('.st-done', { hasText: 'set on' }))), await text(p.locator('.st-done', { hasText: 'set on' })));
    h.state.stops.INE000M01 = { price: 1300, on: '2026-12-15', how: 'price', symbol: 'MACPOWER', isin: TM_ISIN, alert: 9, put: 1, made: 999 };
    await p.locator('.st-done .st-link').click();
    await p.waitForTimeout(600);
    check('trailing stop: Undo leaves what was changed since', h.state.stops.INE000M01.price === 1300 && h.state.stops.INE000R01.price === 1200, JSON.stringify(h.state.stops));
    // Not working: asleep is told from none, and what is late is said.
    h.state.stops = { INE000M01: { price: 1448, how: 'trail', symbol: 'MACPOWER', isin: TM_ISIN, alert: null, put: 1, made: 5, trail: { first: 15, trail: 20, avg: 1442, since: '2026-09-22', gone: true, goneOn: '2026-12-10' } }, INE000R01: { price: 1448, how: 'trail', symbol: 'RELIANCE', isin: 'INE000R01010', alert: null, put: 1, made: 6, trail: { first: 15, trail: 20, avg: 1400, since: '2026-10-05', checked: '2026-12-09', late: 'its prices of 14 Dec 2026 have not come: the last here are of 9 Dec 2026' } } };
    await p.reload({ waitUntil: 'load' });
    await check3('look').waitFor({ timeout: 10_000 });
    await p.waitForTimeout(1500);
    check('trailing stop: Holdings tells what is not working, and up to when it was checked', (await count('look')) === 2 && (await count('none')) === 1 && /asleep/.test(await text(p.locator('.hd-row', { hasText: 'MACPOWER' }))) && /late/.test(await text(p.locator('.hd-row', { hasText: 'RELIANCE' }))) && /checked up to 9 Dec 26\. RELIANCE: its prices of 14 Dec 2026 have not come/.test(await text(p.locator('.st-late'))), `${await count('look')} ${await count('none')} ${await text(p.locator('.st'))}`);
    await shot('holdings-look', p);
    // The stops not to be read: nothing is said to have none, and nothing can be set on all.
    h.state.down = true;
    await p.reload({ waitUntil: 'load' });
    await p.locator('.st p', { hasText: 'could not be read' }).waitFor({ timeout: 10_000 });
    check('trailing stop: with the stops not read, no counts and no "all"', !(await check3('none').isVisible()) && (await p.locator('.st-all').count()) === 0);
    h.state.down = false;
    await p.locator('.st .st-link', { hasText: 'Try again' }).click();
    await check3('none').waitFor({ timeout: 6000 });
    h.state.stops = {};
    // Under its stop at the last close, and past the percent.
    h.state.close = { day: '2026-12-14', price: 1700, under: true };
    h.state.stops.INE000M01 = { price: 100, on: '2026-12-01', how: 'price', symbol: 'MACPOWER', isin: TM_ISIN, alert: null, put: 1 };
    await p.reload({ waitUntil: 'load' });
    await check3('none').waitFor({ timeout: 10_000 });
    await p.waitForTimeout(1500);
    check('trailing stop: closed under its stop, and too much at risk', (await count('under')) === 1 && (await count('risk')) === 1, `${await count('under')} ${await count('risk')}`);
    await p.locator('.st-n input').fill('100');
    await p.keyboard.press('Tab');
    check('trailing stop: his own percent', (await count('risk')) === 0 && (await p.evaluate(() => localStorage.getItem('tradoor:stop-risk-pct'))) === '100');
    check('trailing stop: Holdings, no order and no page errors', h.state.orders === 0 && p2.errors.length === 0, p2.errors.join(' | '));
    await p2.context.close();
  }

  // Signed out: in this browser, by its own sums; no message, and that said.
  {
    const out = mineServer({ status: 401, dhan: 0 });
    bars = closes();
    const o = await open(browser, { ...CHART }, async () => null, { 'tradoor:tradebook': JSON.stringify({ v: 1, trades: MP_TRADES }) }, async (c) => {
      await out.before(c);
      await c.route('**/api/index/candles?**', (route) => (new URL(route.request().url()).searchParams.get('limit') === '2000' ? route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(bars) }) : route.fallback()));
    });
    const p = o.page;
    if (!(await p.locator('.mypos').count())) {
      await p.locator('.chartcol .cs-gear').click();
      await p.locator('.cs-dialog .set-nav button', { hasText: 'My trades' }).click();
      const csv = tmCsv(MP_TRADES.map((t) => [t[0], t[1], t[2], t[3].slice(11), t[5] ? 'buy' : 'sell', t[6], t[7], t[8], t[9].slice(1)]));
      await p.locator('.trs input[type=file]').setInputFiles([{ name: 'a.csv', mimeType: 'text/csv', buffer: Buffer.from(csv) }]);
      await p.waitForSelector('.trs-files li', { timeout: 6000 });
      await p.locator('.cs-dialog > header .x').click();
    }
    await p.locator('.mypos').waitFor({ timeout: 8000 });
    await p.locator('.mypos button', { hasText: 'Set a stop' }).click();
    await p.locator('.mypos-box [role=radio]', { hasText: 'Trailing' }).click();
    await p.locator('.mypos-box b', { hasText: 'for the next close' }).waitFor({ timeout: 6000 });
    check('trailing stop: signed out, it says nobody looks', /Kept in this browser only: nobody looks at the close for you, and there is no message/.test(await text(p.locator('.mypos-box'))));
    await p.locator('.mypos-box button', { hasText: /^Keep$/ }).click();
    await p.waitForTimeout(600);
    // A higher close since: 2,000 less 20%.
    bars = closes(2000);
    await p.reload({ waitUntil: 'load' });
    await p.locator('.mypos').waitFor({ timeout: 8000 });
    await p.waitForTimeout(1500);
    check('trailing stop: kept there, and up with a higher close', /My stop 1600\.00 ?trailing/.test(await text(p.locator('.mypos'))), await text(p.locator('.mypos')));
    check('trailing stop: no page errors signed out', o.errors.length === 0, o.errors.join(' | '));
    await o.context.close();
  }
}

/**
 * Chart settings, reorganised (owner, 2026-12-24: "a few settings look mixed now"): what the usage above says.
 */
async function chartSettings(browser) {
  const dir = args.includes('--settings-shot') ? args[args.indexOf('--settings-shot') + 1] : null;
  const server = mineServer();
  server.state.trade.fills = [{ market: 'index:MACPOWER_NS', time: MOCK_NOW - 47 * 86_400_000, side: 'buy', qty: 25, price: 1450, order: 'p1', source: 'paper' }];
  const DAY = 86_400_000;
  const back = (n) => Math.floor((MOCK_NOW - n * DAY) / DAY) * DAY;
  const EVENTS = ['results', 'dividend', 'order', 'deal'].map((kind, i) => ({ at: back(60 + i * 14), kind, title: `A made-up ${kind}`, text: '', link: null }));
  const { context, page, errors } = await open(browser, { ...CHART, legendShut: false, studies: 'rsi:14,ema:50' }, async () => null, MP_SESSION, async (c) => {
    await server.before(c);
    await c.route('**/api/chart-events**', (route) => route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify({ events: EVENTS }) }));
    // A clock that stands still, so that two pictures differ by the switch alone.
    await c.addInitScript((now) => {
      Date.now = () => now;
    }, MOCK_NOW);
  });
  await page.locator('.mypos').waitFor({ timeout: 10_000 });
  await page.waitForTimeout(1500);
  // Shut, its picture fades a moment (lib/leave), its keys and clicks the page's already: not a dialog any more.
  const dialog = page.locator('.dialog.cs-dialog:not([data-leaving] *)');
  const settings = async () => {
    await page.locator('.chartcol .cs-gear').click();
    await dialog.waitFor({ timeout: 6000 });
    await page.waitForTimeout(250);
  };
  const close = async () => {
    await dialog.locator('button', { hasText: /^Close$/ }).click();
    await page.waitForTimeout(150);
  };
  const tab = (name) => dialog.locator('.set-nav button', { hasText: new RegExp(`^${name}$`) }).click();
  /** The chart with the pointer on it, its scales too. */
  const look = async () => {
    const b = await page.locator('.chartcol .canvasbox').first().boundingBox();
    await page.mouse.move(b.x + b.width * 0.55, b.y + b.height * 0.42);
    await page.waitForTimeout(700);
    return page.screenshot({ clip: { x: b.x, y: b.y, width: b.width, height: b.height } });
  };
  /** Pixels that differ. The price scale only where asked for: the engine's own clock counts the bar down there. */
  const same = (a, b, scale = false) => page.evaluate(async ([a, b, scale]) => {
    const read = async (b64) => {
      const img = new Image();
      img.src = `data:image/png;base64,${b64}`;
      await img.decode();
      const c = Object.assign(document.createElement('canvas'), { width: img.width, height: img.height });
      const g = c.getContext('2d');
      g.drawImage(img, 0, 0);
      return g.getImageData(0, 0, img.width - (scale ? 0 : 72), img.height).data;
    };
    const [p, q] = [await read(a), await read(b)];
    let n = 0;
    for (let i = 0; i < p.length; i += 4) if (Math.abs(p[i] - q[i]) + Math.abs(p[i + 1] - q[i + 1]) + Math.abs(p[i + 2] - q[i + 2]) > 30) n++;
    return n;
  }, [a.toString('base64'), b.toString('base64'), scale]);

  await settings();
  const size = JSON.stringify(await dialog.boundingBox());
  const tabs = await dialog.locator('.set-nav button').allInnerTexts();
  check('chart settings: at most eight tabs, Show first', tabs.length <= 8 && tabs[0] === 'Show', tabs.join(', '));
  let steady = true;
  let scope = 0;
  for (const t of tabs) {
    await tab(t);
    steady &&= JSON.stringify(await dialog.boundingBox()) === size;
    scope += await dialog.locator('.cs-foot .cs-scope', { hasText: 'For this chart only' }).count();
    if (dir) await page.screenshot({ path: `${dir}/settings-${t.replace(/\W/g, '')}.png` });
  }
  check('chart settings: one size on every tab, whose settings said on each', steady && scope === tabs.length, `${size} ${scope}`);
  await tab('Show');
  const labels = await dialog.locator('.cs-show').evaluateAll((l) => l.map((e) => e.dataset.show));
  const state = () => page.evaluate(() => JSON.stringify(Object.values(JSON.parse(localStorage.getItem('tradoor:workspace')).panels)[0]));
  await close();
  const untouched = await state();
  check('chart settings: looking at every tab changes nothing', !/chartTheme/.test(untouched), untouched);

  // Every switch: seen on the chart, and back to the same picture.
  let plain = await look();
  const flip = async (label) => {
    await settings();
    await dialog.locator(`.cs-show[data-show="${label}"] input`).click();
    await close();
  };
  // With NSE shut there is no close to count down to: the countdown is rightly not there.
  const ist = new Date(Date.now() + 5.5 * 3_600_000).toISOString();
  const holidays = (await import('node:fs')).readFileSync(new URL('../src/lib/market-clock.ts', import.meta.url), 'utf8');
  const shut = [0, 6].includes(new Date(ist).getUTCDay()) || holidays.includes(`'${ist.slice(0, 10)}'`) || ist.slice(11, 16) < '09:15' || ist.slice(11, 16) >= '15:30';
  for (const label of labels) {
    await flip(label);
    const off = await look();
    await flip(label);
    const again = await look();
    const [moved, left] = [await same(plain, off, /Price tag|Countdown/.test(label)), await same(plain, again)];
    if (dir && left >= 15) for (const [n, png] of [['plain', plain], ['back', again]]) (await import('node:fs')).writeFileSync(`${dir}/${label.replace(/\W/g, '')}-${n}.png`, png);
    check(`chart settings: ${label} is seen on the chart, and back`, (moved > 15 || (label === 'Countdown' && shut)) && (left < 15 || label === 'Info box'), `${moved} pixels, ${left} left`);
    // The info box put back is laid out afresh, its letters a hair different: the next are held against that.
    plain = again;
  }
  // Kept after a reload: all turned at once.
  await settings();
  for (const label of labels) {
    const box = dialog.locator(`.cs-show[data-show="${label}"] input`);
    if (await box.isEnabled()) await box.click();
  }
  const ticks = () => dialog.locator('.cs-show input').evaluateAll((l) => l.map((e) => e.checked).join());
  const turned = await ticks();
  if (dir) await page.screenshot({ path: `${dir}/settings-turned.png` });
  await close();
  await page.waitForTimeout(900);
  await page.reload({ waitUntil: 'load' });
  await page.waitForTimeout(3500);
  await settings();
  check('chart settings: every switch kept after a reload', (await ticks()) === turned && turned.includes('false') && turned.includes('true'), turned);
  // Off: its details dimmed, the switch beside them.
  await tab('My trades');
  check('chart settings: a group whose switch is off is dimmed, its switch beside it', (await dialog.locator('.cs-group[data-row="My position"] fieldset input').first().isDisabled()) && (await dialog.locator('.cs-group[data-row="My position"] .cs-group-head input').isEnabled()));
  await tab('Show');
  await dialog.locator('button', { hasText: 'Reset this tab' }).click();
  // On here from the start, and off on a new chart.
  const wasOff = !(await dialog.locator('.cs-show[data-show="Buy/sell buttons"] input').isChecked());
  await dialog.locator('.cs-show[data-show="Buy/sell buttons"] input').click();
  await close();
  // Laid out afresh by the reload: a line's soft edge can fall a hair elsewhere.
  const reset = await same(plain, await look());
  check('chart settings: Reset this tab on Show brings the chart back', wasOff && reset < 400, `${wasOff}, ${reset} pixels`);

  // Reset of one tab leaves another's.
  await settings();
  await tab('Look');
  await dialog.locator('[data-row="Crosshair"] button', { hasText: 'Solid' }).click();
  await tab('Scales');
  await dialog.locator('[data-row="Side"] button', { hasText: 'Left' }).click();
  await dialog.locator('button', { hasText: 'Reset this tab' }).click();
  await page.waitForTimeout(600);
  const after = await state();
  check('chart settings: resetting Scales leaves Look’s', !/axisLeft/.test(after) && /"crossStyle":"0"/.test(after), after);
  await dialog.locator('button', { hasText: 'Reset all' }).click();
  await answered(page, true);
  await page.waitForTimeout(600);
  check('chart settings: Reset all, asked first, takes the rest', !/chartTheme/.test(await state()), await state());

  // Search: every row it names is there.
  const field = dialog.locator('.cs-find');
  const missing = [];
  let count = 0;
  for (const letter of ['a', 'e', 'i', 'o', 'u']) {
    await field.fill(letter);
    const n = await dialog.locator('.cs-finds button').count();
    count = Math.max(count, n);
    for (let i = 0; i < n; i++) {
      await field.fill(letter);
      const b = dialog.locator('.cs-finds button').nth(i);
      const name = (await b.evaluate((e) => e.firstChild.textContent)).trim();
      await b.click();
      if (!(await dialog.locator(`.cs-tab [data-row="${name}"]`).count())) missing.push(name);
    }
  }
  check('chart settings: everything the search finds is on its tab', missing.length === 0 && count > 25, `${count} found; not there: ${[...new Set(missing)].join(', ')}`);
  await field.fill('status line');
  await page.keyboard.press('Enter');
  check('chart settings: an old name finds it, by Enter', (await dialog.locator('.set-nav .on').innerText()) === 'Labels');
  // The keyboard moves along the tabs.
  await dialog.locator('.set-nav .on').focus();
  await page.keyboard.press('ArrowDown');
  await page.keyboard.press('ArrowDown');
  check('chart settings: the arrows move along the tabs', (await dialog.locator('.set-nav .on').innerText()) === 'My trades' && (await page.evaluate(() => document.activeElement?.textContent)) === 'My trades');
  await page.keyboard.press('Escape');
  check('chart settings: Escape shuts it', (await dialog.count()) === 0);
  // The scale's own menu goes to Scales.
  const b = await page.locator('.chartcol .canvasbox').first().boundingBox();
  await page.mouse.click(b.x + b.width - 20, b.y + b.height * 0.3, { button: 'right' });
  await page.locator('.menu button', { hasText: 'Scale settings' }).click();
  check('chart settings: the scale’s menu opens Scales', (await dialog.locator('.set-nav .on').innerText()) === 'Scales');
  await tab('Labels');
  await dialog.locator('button', { hasText: 'Choose its fields' }).click();
  await page.waitForTimeout(400);
  check('chart settings: the info box’s fields open in place of it', (await page.locator('.info-settings').count()) === 1 && (await dialog.count()) === 0);
  await page.keyboard.press('Escape');
  check('chart settings: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();
}

/**
 * Frames round pictures (owner, 2026-12-25: "all nine, but make it customizable ... 15-20 different styles"): none until
 * one is chosen; the chart's Frame button opens the window; each of the twenty backgrounds is its own and its words read
 * on it; a framed chart is its own pixels to the last one, in the size and background chosen, copied and saved; the
 * camera buttons then use it, the workspace's too; kept after a reload; his own image stays in this browser; Reset; none
 * again. `--frames-shot DIR` keeps the pictures and the window.
 */
async function frames(browser) {
  const dir = args.includes('--frames-shot') ? args[args.indexOf('--frames-shot') + 1] : null;
  const { readFileSync, copyFileSync } = await import('node:fs');
  const server = mineServer();
  const { context, page, errors } = await open(browser, { ...CHART, buySell: undefined }, async () => null, { ...MP_SESSION, 'tradoor:export-handle': '@madeup' }, async (c) => {
    await server.before(c);
    // What is written to the clipboard, and whether it was begun in the click itself.
    await c.addInitScript(() => {
      navigator.clipboard.write = (items) => {
        window.__inClick = !!window.event || navigator.userActivation.isActive;
        window.__given = performance.now();
        return items[0].getType('image/png').then((b) => { window.__copied = b; window.__made = performance.now(); });
      };
    });
  });
  const win = page.locator('.fr-dialog');
  /** A background's tile, its group opened if it is not. */
  const tile = async (id) => {
    const it = win.locator(`.fr-tile[data-bg="${id}"]`);
    for (const h of await win.locator('.fr-head').all()) {
      if (await it.count()) break;
      if ((await h.getAttribute('aria-expanded')) === 'false') await h.click();
    }
    return it;
  };
  const camera = page.locator('.chartcol [data-tip^="Copy a 4K picture"]');
  const opened = async (from = '.chartcol [data-tip^="Frame a picture of this chart"]') => {
    await page.locator(from).first().click();
    await win.waitFor({ timeout: 10_000 });
    await page.locator('.fr-view canvas:not([hidden])').waitFor({ timeout: 40_000 });
    await page.waitForTimeout(500);
  };
  const shut = async () => (await page.keyboard.press('Escape'), page.waitForTimeout(200));
  /** A picture's size, and pixels of it: at shares of its width and height, or whole numbers from a corner. */
  const read = (b64, at) => page.evaluate(async ([b64, at]) => {
    const b = await createImageBitmap(new Blob([Uint8Array.from(atob(b64), (c) => c.charCodeAt(0))]));
    const c = Object.assign(document.createElement('canvas'), { width: b.width, height: b.height });
    const g = c.getContext('2d', { willReadFrequently: true });
    g.drawImage(b, 0, 0);
    return { w: b.width, h: b.height, px: at.map(([x, y]) => [...g.getImageData(x < 1 ? Math.floor(x * b.width) : x, y < 1 ? Math.floor(y * b.height) : y, 1, 1).data].slice(0, 3)) };
  }, [b64, at]);
  const copied = async (press) => {
    await page.evaluate(() => (window.__copied = undefined));
    await press();
    await page.waitForFunction(() => window.__copied, null, { timeout: 60_000 });
    return page.evaluate(async () => {
      const bytes = new Uint8Array(await window.__copied.arrayBuffer());
      let s = '';
      for (let i = 0; i < bytes.length; i += 32_768) s += String.fromCharCode(...bytes.subarray(i, i + 32_768));
      return btoa(s);
    });
  };
  const saved = async (press, name) => {
    const [d] = await Promise.all([page.waitForEvent('download', { timeout: 60_000 }), press()]);
    const path = await d.path();
    if (dir) copyFileSync(path, `${dir}/${name}.png`);
    return { name: d.suggestedFilename(), b64: readFileSync(path).toString('base64') };
  };
  const near = (a, b, by = 12) => a.every((v, i) => Math.abs(v - b[i]) <= by);
  const say = (px) => px.map((p) => p.join(',')).join(' ');

  // None until chosen: the camera's picture is the chart alone.
  const plain = await read(await copied(() => camera.click()), [[2, 2], [0.5, 0.5]]);
  check('frames: none until one is chosen, 4K across', plain.w === 3840, `${plain.w} × ${plain.h}`);
  check('frames: the notice of a copied chart offers one', /put a frame around it/.test(await page.locator('.toast').last().innerText()));
  await page.locator('.toast', { hasText: 'Chart copied' }).last().click();
  await win.waitFor({ timeout: 10_000 });
  check('frames: its click opens the window with No frame chosen', (await win.locator('.fr-none').getAttribute('aria-pressed')) === 'true');
  const same = await read(await copied(() => win.locator('button', { hasText: /^\s*Copy$/ }).click()), [[2, 2]]);
  check('frames: No frame copies the picture as it was', same.w === plain.w && same.h === plain.h);
  await shut();
  await opened();

  // Every background: its own look, and words that read.
  await (await tile('aurora')).click();
  await win.locator('.cs-show', { hasText: 'Title' }).click();
  await win.locator('.cs-show', { hasText: 'Your name' }).click();
  const ids = [];
  const heads = win.locator('.fr-head');
  for (let k = 0; k < (await heads.count()); k++) {
    if ((await heads.nth(k).getAttribute('aria-expanded')) === 'false') await heads.nth(k).click();
    ids.push(...(await win.locator('.fr-tile').evaluateAll((l) => l.map((e) => e.dataset.bg))));
    check(`frames: ${await heads.nth(k).getAttribute('data-group')} open, the others shut`, (await win.locator('.fr-head[aria-expanded="true"]').count()) === 1);
  }
  const looks = new Set();
  const poor = [];
  for (const id of ids) {
    await (await tile(id)).click();
    await page.waitForTimeout(150);
    const got = await page.evaluate(() => {
      const c = document.querySelector('.fr-view canvas');
      const g = c.getContext('2d');
      const lum = (p) => [0.2126, 0.7152, 0.0722].reduce((s, k, i) => s + k * ((v) => (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4))(p[i] / 255), 0);
      // The title's band, as wide as its letters: its darkest and lightest are the ink and what it stands on.
      const band = (y0, y1) => {
        const d = g.getImageData(Math.round(c.width * 0.44), Math.round(c.height * y0), Math.round(c.width * 0.1), Math.max(2, Math.round(c.height * (y1 - y0)))).data;
        const l = [];
        for (let i = 0; i < d.length; i += 4) l.push(lum([d[i], d[i + 1], d[i + 2]]));
        l.sort((a, b) => a - b);
        return (l.at(-3) + 0.05) / (l[2] + 0.05);
      };
      const spot = [[0.02, 0.03], [0.97, 0.04], [0.03, 0.95], [0.96, 0.96], [0.5, 0.985]].map(([x, y]) => [...g.getImageData(Math.floor(x * c.width), Math.floor(y * c.height), 1, 1).data].slice(0, 3).map((v) => v >> 3).join());
      return { title: band(0.06, 0.1), spot: spot.join(' ') };
    });
    looks.add(got.spot);
    if (got.title < 4.4) poor.push(`${id} ${got.title.toFixed(1)}`);
    if (dir) await win.screenshot({ path: `${dir}/window-${id}.png` });
  }
  check('frames: thirty-three backgrounds and a colour of his own, no two alike', ids.length === 34 && looks.size === 34, `${ids.length}, ${looks.size} looks`);
  check('frames: the title reads on every one', poor.length === 0, poor.join(', '));

  // One colour, square: size, corners and the chart's own pixels.
  await (await tile('plain')).click();
  await win.locator('.fr-shapes button', { hasText: '1:1' }).click();
  await win.locator('input[aria-label="Your own words"]').fill('Breaking out');
  await win.locator('.cs-show', { hasText: 'Window bar' }).click();
  const said = (await win.locator('.fr-size').innerText()).match(/(\d+) × (\d+)/);
  const bare = await saved(() => win.locator('button', { hasText: 'Download' }).click(), 'chart-square');
  const square = await read(bare.b64, [[2, 2], [0.99, 0.01], [0.01, 0.99], [0.99, 0.99]]);
  check('frames: a square picture as large as it says, the chart not made smaller', square.w === square.h && square.w === Number(said[1]) && square.w > 3840, `${square.w} × ${square.h}, says ${said?.[0]}`);
  check('frames: the colour chosen in every corner', square.px.every((p) => near(p, [47, 109, 246], 2)), say(square.px));
  const whole = await page.evaluate(async ([a, b]) => {
    const pixels = async (b64) => {
      const m = await createImageBitmap(new Blob([Uint8Array.from(atob(b64), (c) => c.charCodeAt(0))]));
      const c = Object.assign(document.createElement('canvas'), { width: m.width, height: m.height });
      const g = c.getContext('2d', { willReadFrequently: true });
      g.drawImage(m, 0, 0);
      return { w: m.width, h: m.height, g };
    };
    const [p, q] = [await pixels(a), await pixels(b)];
    const x0 = Math.round((q.w - p.w) / 2);
    // Where the card is: down the middle, the row whose strip is the chart's own.
    // Several rows, blank ones among them match anywhere: the whole is compared only where all do.
    const rows = [600, 900, 1100, 1300, 1500].map((y) => [y, p.g.getImageData(400, y, 2600, 1).data]);
    const same = ([y, strip], y0) => {
      const got = q.g.getImageData(x0 + 400, y0 + y, 2600, 1).data;
      let bad = 0;
      for (let i = 0; i < got.length && bad < 8; i++) if (Math.abs(got[i] - strip[i]) > 1) bad++;
      return bad < 8;
    };
    for (let y0 = 0; y0 + 1500 < q.h; y0++) {
      if (!rows.every((row) => same(row, y0))) continue;
      const [m, n] = [p.g.getImageData(80, 200, p.w - 480, p.h - 260).data, q.g.getImageData(x0 + 80, y0 + 200, p.w - 480, p.h - 260).data];
      let off = 0;
      for (let i = 0; i < m.length; i += 4) if (Math.abs(m[i] - n[i]) + Math.abs(m[i + 1] - n[i + 1]) + Math.abs(m[i + 2] - n[i + 2]) > 3) off++;
      if (off < 4000) return { y0, off, fits: y0 + p.h < q.h };
    }
    return null;
  }, [(await saved(async () => { await win.locator('.fr-none').click(); await win.locator('button', { hasText: 'Download' }).click(); }, 'chart-none')).b64, bare.b64]);
  check('frames: the chart in it is the chart, pixel for pixel, nothing cut', !!whole && whole.off === 0 && whole.fits, JSON.stringify(whole));
  await (await tile('plain')).click();
  await shut();
  check('frames: Escape shuts it', (await win.count()) === 0);

  // The camera uses it from then on, a reload between; the write begun in the click.
  await page.reload({ waitUntil: 'load' });
  await page.locator('.mypos').waitFor({ timeout: 10_000 });
  await page.waitForTimeout(1200);
  const after = await read(await copied(() => camera.click()), [[2, 2]]);
  const timing = await page.evaluate(() => ({ inClick: window.__inClick, wait: window.__made - window.__given }));
  check('frames: kept after a reload, the camera’s copy has it', after.w === square.w && after.h === square.h && near(after.px[0], [47, 109, 246], 2), `${after.w} × ${after.h} ${say(after.px)}`);
  check('frames: the copy is begun before the picture is made, as Safari needs', timing.inClick && timing.wait > 20, JSON.stringify(timing));

  // The workspace's: its button, its own words, and the camera.
  await opened('.topbar [data-tip^="Frame a picture of the workspace"]');
  await win.locator('input[aria-label="Your own words"]').fill('My morning');
  await win.locator('.fr-shapes button', { hasText: '16:9' }).click();
  await (await tile('graph')).click();
  await page.waitForTimeout(300);
  if (dir) await win.screenshot({ path: `${dir}/window-workspace.png` });
  const space = await read(await copied(() => win.locator('button', { hasText: /^\s*Copy$/ }).click()), [[3, 3], [0.5, 0.5]]);
  await shut();
  const spaceSaved = await saved(() => page.locator('.topbar [data-tip^="Save a sharp picture"]').click(), 'workspace-wide');
  const space2 = await read(spaceSaved.b64, [[3, 3]]);
  check('frames: the workspace framed, 16:9 and no smaller than it is without', Math.abs(space.w / space.h - 16 / 9) < 0.002 && space.w > 3000 && near(space.px[0], [251, 250, 244], 40), `${space.w} × ${space.h} ${say(space.px)}`);
  check('frames: its camera button saves the same', space2.w === space.w && space2.h === space.h && /^stonky-workspace-/.test(spaceSaved.name), `${space2.w} × ${space2.h} ${spaceSaved.name}`);
  // My position's lines and strip: in neither, as without a frame.
  const rgb = (hex) => hex.match(/\w\w/g).map((v) => parseInt(v, 16));
  const info = await page.evaluate(() => getComputedStyle(document.documentElement).getPropertyValue('--info').trim());
  const { shares } = await page.evaluate(async ([b64, c]) => {
    const m = await createImageBitmap(new Blob([Uint8Array.from(atob(b64), (c) => c.charCodeAt(0))]));
    const k = Object.assign(document.createElement('canvas'), { width: m.width, height: m.height });
    const g = k.getContext('2d');
    g.drawImage(m, 0, 0);
    const d = g.getImageData(0, 0, m.width, m.height).data;
    let n = 0;
    for (let i = 0; i < d.length; i += 4) if (Math.abs(d[i] - c[0]) + Math.abs(d[i + 1] - c[1]) + Math.abs(d[i + 2] - c[2]) < 10) n++;
    return { shares: n / (d.length / 4) };
  }, [spaceSaved.b64, rgb(info)]);
  check('frames: My position is in none of it', shares < 0.0002, String(shares));

  // His own image: kept here, there after a reload, sent nowhere; Reset; none again.
  const asked = [];
  page.on('request', (r) => r.method() !== 'GET' && asked.push(`${r.method()} ${new URL(r.url()).pathname} ${(r.postDataBuffer()?.length ?? 0)}`));
  await opened();
  const red = await page.evaluate(() => {
    const c = Object.assign(document.createElement('canvas'), { width: 3000, height: 1000 });
    const g = c.getContext('2d');
    g.fillStyle = '#c81e1e';
    g.fillRect(0, 0, 3000, 1000);
    return c.toDataURL('image/png').split(',')[1];
  });
  await tile('plain');
  const pick = win.locator('input[aria-label="Background image"]');
  await pick.setInputFiles([{ name: 'notes.txt', mimeType: 'text/plain', buffer: Buffer.from('not a picture') }]);
  await page.waitForTimeout(400);
  check('frames: a file that is no picture is said', /not a picture/.test(await win.locator('[role=alert]').innerText()));
  await pick.setInputFiles([{ name: 'mine.png', mimeType: 'image/png', buffer: Buffer.from(red, 'base64') }]);
  await win.locator('.fr-tile[data-bg="image"].on').waitFor({ timeout: 6000 });
  await shut();
  await page.reload({ waitUntil: 'load' });
  await page.waitForTimeout(3500);
  const own = await read(await copied(() => camera.click()), [[2, 2], [0.99, 0.99]]);
  check('frames: his own image, there after a reload', own.px.every((p) => near(p, [200, 30, 30], 6)), say(own.px));
  check('frames: and sent nowhere', asked.every((a) => Number(a.split(' ')[2]) < 60_000 && !/image|frame|upload/.test(a)), asked.join(' | '));
  await opened();
  await win.locator('button', { hasText: 'Forget it' }).click();
  await win.locator('button', { hasText: 'Reset' }).click();
  await page.waitForTimeout(300);
  check('frames: Reset is the frame as it came', (await (await tile('aurora')).getAttribute('aria-pressed')) === 'true' && (await win.locator('.fr-shapes button', { hasText: 'As it is' }).getAttribute('aria-pressed')) === 'true' && (await win.locator('.fr-tile[data-bg="image"]').count()) === 0);
  await win.locator('.fr-none').click();
  check('frames: with none, the rest is greyed', await win.locator('.fr-shapes button').first().isDisabled());
  await shut();
  const last = await read(await copied(() => camera.click()), [[2, 2]]);
  check('frames: No frame, and the camera’s picture is the chart alone again', last.w === plain.w && last.h === plain.h, `${last.w} × ${last.h}`);
  check('frames: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();
}

/**
 * Holdings → Analytics (owner, 2026-12-23: "Trade analytics from your Zerodha tradebook, such as win rate, average gain
 * against loss, and which setups work for you"), beside a linked chart, on the invented tradebook of mock-tradebook.mjs.
 */
async function tradebookAnalytics(browser) {
  const dir = args.includes('--analytics-shot') ? args[args.indexOf('--analytics-shot') + 1] : null;
  const PANEL = { type: 'holdings', source: 'csv', view: 'analytics' };
  const both = workspace(PANEL);
  both.root = { kind: 'split', id: 's-flow', dir: 'row', sizes: [0.5, 0.5], children: [both.root, { kind: 'tabs', id: 'tabs-chart', panels: ['p-chart'], active: 'p-chart' }] };
  both.panels['p-chart'] = { ...CHART, link: 'green', market: MOCK_STOCK, timeframe: '1d' };
  const { context, page, errors } = await open(browser, PANEL, async () => null, { 'tradoor:workspace': JSON.stringify(both) });
  const card = (label) => page.locator('.ta-cards .jr-card', { has: page.locator('.jr-card-l', { hasText: new RegExp(`^${label}$`) }) }).locator('.jr-card-v').innerText();
  const ready = () => page.waitForSelector('.ta-cards', { timeout: 10_000 });
  await ready();

  // The same figures from the mock's rows, the plainest way: in it no stock is bought again before it is sold.
  const sums = new Map();
  let intraday = 0;
  const days = new Map();
  for (const t of MOCK_TRADEBOOK.trades) days.set(`${t[0]}|${t[2]}`, [...(days.get(`${t[0]}|${t[2]}`) ?? []), t]);
  const done = [];
  for (const [k, rows] of days) {
    const [symbol, date] = k.split('|');
    if (['HALFWAY', 'BONUSCO', 'PARTEDCO', 'OLDGIFT', 'LIQUIDBEES', 'STILLHELD', 'SINKWELL', 'NEWLEAF'].includes(symbol)) continue;
    if (rows.some((t) => t[5]) && rows.some((t) => !t[5])) {
      intraday += 1;
      continue;
    }
    const at = sums.get(symbol) ?? { qty: 0, net: 0, bought: 0, paid: 0, got: 0, buyCharges: 0, sellCharges: 0 };
    sums.set(symbol, at);
    const charges = MOCK_TRADEBOOK.context.stocks[rows[0][1].slice(0, 9)].days[date].charges;
    for (const t of rows) {
      at.qty += t[5] ? t[6] : -t[6];
      at.net += (t[5] ? -1 : 1) * t[6] * t[7];
      if (t[5]) [at.bought, at.paid] = [at.bought + t[6], at.paid + t[6] * t[7]];
      else at.got += t[6] * t[7];
    }
    at.buyCharges += charges[1];
    at.sellCharges += charges[2];
    at.net -= charges[0] + charges[1] + charges[2];
    if (at.qty === 0) {
      done.push(at.net);
      sums.delete(symbol);
    }
  }
  // Of what is still held, the part sold: each was bought at one price, so its shares cost their part of all paid.
  const parts = [...sums.values()].filter((at) => at.got > 0);
  for (const at of parts) done.push(at.got - at.sellCharges - ((at.bought - at.qty) / at.bought) * (at.paid + at.buyCharges));
  // The bonus one: half the 200 sold at 130 for half the 20,000 paid, less 30 and half of 24 of charges.
  done.push(2_958);
  // And the split one: 100 at 440 for 20 at 2,000, less 107.90 of charges.
  done.push(3_892.1);
  const net = done.reduce((a, v) => a + v, 0);
  const wins = done.filter((v) => v > 0).length;
  const got = [await card('Closed trades'), await card('Win rate'), await card('Net result')];
  const digits = (s) => Number(s.replace(/[^0-9]/g, '')) * (/[−-]/.test(s) ? -1 : 1);
  check('tradebook analytics: the count, win rate and net result by hand', Number(got[0]) === done.length && got[1] === `${Math.round((wins / done.length) * 100)}%` && Math.abs(digits(got[2]) - net) <= 1, `${got.join(' · ')} against ${done.length}, ${wins} won, ${net.toFixed(2)}`);
  check('tradebook analytics: the part sold of positions still open is counted, and said', parts.length === 1 && new RegExp(`incl\\. ${parts.length + 1} part sold`).test(await page.locator('.ta-cards').innerText()), `KAYNES ${(done.at(-3) ?? 0).toFixed(2)}`);
  check('tradebook analytics: how far the tradebook goes, and that it is behind', /^Tradebook up to \d+ \w+ 2026/.test(await page.locator('.tb-upto').innerText()));
  const body = await page.locator('.ta').innerText();
  check('tradebook analytics: says the charges are estimated and the setups worked out', /after estimated charges/.test(body) && /does not say why you bought/.test(body));
  check('tradebook analytics: what is left out is said', /5 positions still open/.test(body) && /1 trade held out for you to check/.test(body) && /1 sale left out/.test(body) && /1 trade in a liquid, gilt or bond fund left out/.test(body) && /2 trades were held through a split or bonus/.test(body));
  check('tradebook analytics: what stands out, four lines at most', await page.locator('.ta-found li').count().then((n) => n >= 1 && n <= 4), (await page.locator('.ta-found').innerText()).replaceAll('\n', ' ¦ '));
  const order = await page.locator('.ta-table tbody th > span').allInnerTexts();
  check('tradebook analytics: setups in their rules’ order, each with its rule', order.join('|') === 'Below the 200-day average|Extended|Breakout|Pullback to the 10 or 20-day average|Other' && (await page.locator('.ta-table tbody th small').count()) === 5, order.join(' | '));
  if (dir) await page.screenshot({ path: `${dir}/analytics.png` });

  // The running total read by the keyboard.
  const line = page.locator('.ta-plot svg');
  await line.focus();
  await page.keyboard.press('ArrowLeft');
  check('tradebook analytics: the running total steps with the arrow keys', (await line.getAttribute('aria-valuenow')) === String(done.length - 1), await line.getAttribute('aria-valuetext'));

  const kaynes = page.locator('.ta-trades tbody tr', { hasText: 'part sold' });
  check('tradebook analytics: a part sold is marked in the list, once a stock', (await kaynes.count()) >= 1 && /You sold 5 of 30 shares/.test(await kaynes.locator('.jr-tag').first().getAttribute('data-tip')), await kaynes.first().innerText());
  // The list: by result, the largest first; then a stock with a chart, by the pointer and by the keyboard.
  await page.locator('.ta-trades .ta-sort', { hasText: /^Result/ }).nth(1).click();
  check('tradebook analytics: sorted by result, the largest first', digits(await page.locator('.ta-trades tbody tr td.pos').nth(1).innerText()) === digits(await card('Largest win')), await page.locator('.ta-trades tbody tr').first().innerText());
  const linked = () => page.evaluate(() => JSON.parse(localStorage.getItem('tradoor:workspace')).links.green.market);
  await page.locator('.ta-trades .jr-sym', { hasText: 'KAYNES' }).first().click();
  await page.waitForTimeout(1500);
  check('tradebook analytics: a stock clicked is on the linked chart', (await linked()) === 'index:KAYNES_NS' && /KAYNES/.test(await page.locator('.chartcol').first().innerText()), await linked());

  // Filters: the counts shown are what the filter leaves, and it is kept.
  await page.locator('.ta .seg button, .ta [role=radio], .ta button', { hasText: /^Intraday \(/ }).first().click();
  check('tradebook analytics: intraday apart', Number(await card('Closed trades')) === intraday && (await page.locator('.ta-cards').innerText()).includes('Winners held') === false, `${await card('Closed trades')} of ${intraday}`);
  await page.locator('.ta select').selectOption('FY2024-25');
  const inYear = Number(await card('Closed trades'));
  const dates = await page.locator('.ta-trades tbody tr').count();
  await page.reload({ waitUntil: 'load' });
  await ready();
  check('tradebook analytics: a financial year, both filters kept after a reload', inYear > 0 && inYear < intraday && dates === inYear && Number(await card('Closed trades')) === inYear, `${inYear} trades`);
  check('tradebook analytics: under 20 trades nothing stands out, and it says so', (await page.locator('.ta-found').count()) === 0 && /too few to say what stands out/.test(await page.locator('.ta').innerText()));
  // Its small groups are marked and in no colour.
  await page.locator('.ta-groups [role=tab]', { hasText: 'Sector' }).click();
  const few = page.locator('.ta-table tr.few');
  const small = await few.evaluateAll((rows) => rows.map((r) => [Number(r.querySelector('td').textContent), /too few to judge/.test(r.textContent), r.querySelectorAll('td.pos, td.neg').length]));
  const all = await page.locator('.ta-table tbody tr').evaluateAll((rows) => rows.filter((r) => Number(r.querySelector('td').textContent) < 10).length);
  check('tradebook analytics: groups under 10 trades say so, uncoloured', small.length > 0 && small.length === all && small.every(([n, said, inked]) => n < 10 && said && inked === 0), JSON.stringify(small));
  await page.locator('.ta select').selectOption('all');
  await page.locator('.ta button', { hasText: /^Delivery \(/ }).click();

  // A narrow panel: no line wider than it, and the keyboard opens a chart from it.
  await page.setViewportSize({ width: 800, height: 1000 });
  await page.locator('.ta-out details').evaluateAll((all) => all.forEach((d) => (d.open = true)));
  await page.waitForTimeout(500);
  const wide = await page.locator('.ta-body').evaluate((b) => [b.scrollWidth, b.clientWidth, [...b.querySelectorAll('.jr-scroll, .ta-scroll')].filter((e) => e.scrollWidth > e.clientWidth + 1).length]);
  check('tradebook analytics: a narrow panel scrolls only down', wide[0] <= wide[1] && wide[2] === 0, wide.join(' / '));
  if (dir) await page.screenshot({ path: `${dir}/analytics-narrow.png` });
  await page.locator('.ta-out details').evaluateAll((all) => all.forEach((d) => (d.open = false)));
  await page.locator('.ta-out summary').first().focus();
  await page.keyboard.press('Enter');
  check('tradebook analytics: the open positions open by the keyboard', /STILLHELD/.test(await page.locator('.ta-out details').first().innerText()));
  check('tradebook analytics: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();

  // The export: everything whatever the view and filter, read back against the cards; without amounts, none in it.
  {
    const asks = [];
    const ex = await open(browser, PANEL, async () => null);
    const p = ex.page;
    await p.waitForSelector('.ta-cards', { timeout: 10_000 });
    const shown = (label) => p.locator('.ta-cards .jr-card', { has: p.locator('.jr-card-l', { hasText: new RegExp(`^${label}$`) }) }).locator('.jr-card-v').innerText();
    const cards = [await shown('Closed trades'), await shown('Win rate'), await shown('Net result'), await shown('Losses in a row')];
    // Another view and a filter on: the file is whole all the same.
    await p.locator('.ta select').selectOption('FY2024-25');
    await p.locator('.ta button', { hasText: 'After I sold' }).click();
    await p.waitForSelector('.ta-after');
    p.on('request', (r) => r.url().startsWith('blob:') || asks.push(`${r.method()} ${r.url()} ${(r.postData() ?? '').length}`));
    const save = async (name, amounts) => {
      await p.locator('.ta-export').click();
      await p.waitForSelector('.ta-exp', { timeout: 10_000 });
      check(`analytics export, ${name}: amounts are on to begin with, and nothing is sent`, (await p.locator('.ta-exp input').isChecked()) && /Nothing is sent anywhere/.test(await p.locator('.ta-exp').innerText()));
      if (!amounts) await p.locator('.ta-exp input').uncheck();
      const [file] = await Promise.all([p.waitForEvent('download', { timeout: 10_000 }), p.locator('.ta-exp button', { hasText: 'Download' }).click()]);
      const at = await file.path();
      if (dir) await file.saveAs(`${dir}/${name}-${file.suggestedFilename()}`);
      return { name: file.suggestedFilename(), text: readFileSync(at, 'utf8') };
    };
    const block = (text, name) => {
      const [head, ...rows] = new RegExp(`\\n\`\`\`csv ${name}\\n([\\s\\S]*?)\\n\`\`\``).exec(text)[1].split('\n').map((l) => l.split(','));
      return rows.map((r) => Object.fromEntries(head.map((h, i) => [h, r[i]])));
    };
    const full = await save('full', true);
    const [all] = block(full.text, 'figures');
    check('analytics export: its figures are the cards’, whatever is on screen', /^stonky-analytics-\d{4}-\d\d-\d\d\.md$/.test(full.name) && all.trades === cards[0] && `${Math.round(Number(all.win_rate_pct))}%` === cards[1] && Math.abs(Number(all.net_rs) - digits(cards[2])) <= 1 && all.losing_run === cards[3], `${full.name}, ${full.text.length} bytes: ${[all.trades, all.win_rate_pct, all.net_rs, all.losing_run].join(' · ')} against ${cards.join(' · ')}`);
    const bare = await save('no-amounts', false);
    check('analytics export: without amounts no rupees or shares, and no ids in either', !/_rs\b|`shares|₹|\bRs\b/.test(bare.text) && block(bare.text, 'figures')[0].trades === cards[0] && !/INE\w{9}|https?:/.test(full.text + bare.text) && !block(full.text, 'trades').some((r) => Object.keys(r).some((k) => /\bid\b/.test(k))), `${bare.text.length} bytes`);
    await p.locator('.ta-export').click();
    await p.waitForSelector('.ta-exp');
    await p.keyboard.press('Escape');
    check('analytics export: Escape closes it', (await p.locator('.ta-exp').count()) === 0);
    check('analytics export: nothing was sent', !asks.some((a) => !a.startsWith('GET')), asks.filter((a) => !a.startsWith('GET')).join(' | '));
    check('analytics export: no page errors', ex.errors.length === 0, ex.errors.join(' | '));
    await ex.context.close();
  }

  // The two other views: started since a date, and after each sale.
  {
    const two = await open(browser, PANEL, async () => null, { 'tradoor:workspace': JSON.stringify(both) }, async (c) => {
      await c.addInitScript((now) => {
        const real = Date.now.bind(Date);
        const off = now - real();
        Date.now = () => real() + off;
      }, Date.UTC(2026, 11, 23, 6));
    });
    const p = two.page;
    await p.waitForSelector('.ta-cards', { timeout: 10_000 });
    const value = (label) => p.locator('.ta-cards .jr-card', { has: p.locator('.jr-card-l', { hasText: new RegExp(`^${label}$`) }) }).innerText();
    await p.locator('.ta button', { hasText: 'Since a date' }).click();
    const day = p.locator('.ta-since input');
    check('since a date: two months back to begin with', (await day.inputValue()) === '2026-10-23', await day.inputValue());
    // Nothing of the eight stocks is closed that was bought after 1 November but NILGIRIPOW's, bought on the 2nd.
    await day.fill('2026-11-01');
    await day.dispatchEvent('change');
    const own = MOCK_TRADEBOOK.trades.filter((t) => t[0] === 'NILGIRIPOW' && t[2] >= '2026-11-02');
    const costs = own.map((t) => MOCK_TRADEBOOK.context.stocks[t[1].slice(0, 9)].days[t[2]].charges.reduce((a, c) => a + c, 0));
    const booked = own.reduce((a, t) => a + (t[5] ? -1 : 1) * t[6] * t[7], 0) - [...new Set(own.map((t) => t[2]))].reduce((a, d) => a + costs[own.findIndex((t) => t[2] === d)], 0);
    const [b, o, both2] = [await value('Booked'), await value('Open, not final'), await value('Together')];
    // NEWLEAF: 50 × (690 − 600). STILLHELD has no price: left out and said.
    check('since a date: booked, open and together, apart', Math.abs(digits(b.split('\n')[1]) - booked) <= 1 && /\+₹4,500/.test(o) && /22 Dec 26/.test(o) && Math.abs(digits(both2.split('\n')[1]) - booked - 4500) <= 1 && /without 1 held with no price/.test(both2), [b, o, both2].join(' ¦ ').replaceAll('\n', ' '));
    const text = await p.locator('.ta').innerText();
    check('since a date: too few, begun earlier, and that nothing open is final', /Too few to judge\. 1 closed since then/.test(text) && /That leaves out 1\./.test(text) && /nothing open is final/.test(text));
    const held = await p.locator('.ta-open tbody tr').allInnerTexts();
    check('since a date: what is still open, with no price said', held.length === 2 && held.some((x) => /STILLHELD\s*no price/.test(x) && !/₹0/.test(x)) && held.some((x) => /NEWLEAF/.test(x) && /\+15\.0%/.test(x)), held.join(' ¦ '));
    // 100 at 400 and 20 at 260, at 250: 30,000 for 45,200.
    const under = await p.locator('.ta-under tbody tr').allInnerTexts();
    check('since a date: well under cost whatever the date', under.length === 1 && /SINKWELL/.test(under[0]) && /−33\.6%/.test(under[0]) && /−₹15,200/.test(under[0]), under.join(' ¦ '));
    if (dir) await p.screenshot({ path: `${dir}/since.png` });

    await p.locator('.ta button', { hasText: 'After I sold' }).click();
    await p.waitForSelector('.ta-after');
    // By hand from the mock: each delivery sale day of the eight stocks and the rest, and what stands at each span after it.
    const days = new Map();
    for (const t of MOCK_TRADEBOOK.trades) days.set(`${t[1].slice(0, 9)}|${t[2]}`, [...(days.get(`${t[1].slice(0, 9)}|${t[2]}`) ?? []), t]);
    const SPANS = ['d21', 'd63', 'd126', 'd252', 'now'];
    const [known, yet, none] = [[0, 0, 0, 0, 0], [0, 0, 0, 0, 0], [0, 0, 0, 0, 0]];
    for (const [k, rows] of days) {
      const [key, date] = k.split('|');
      if (['OLDGIFT', 'LIQUIDBEES', 'PARTEDCO'].includes(rows[0][0]) || rows.some((t) => t[5])) continue;
      SPANS.forEach((h, i) => {
        const then = MOCK_TRADEBOOK.context.stocks[key].days[date].after[h];
        (then ? (then[1] === null ? none : known) : yet)[i] += 1;
      });
    }
    const rows = await p.locator('.ta-after tbody tr:not(.ta-side)').evaluateAll((all) => all.map((x) => Number(x.querySelector('td').textContent)));
    const pairs = SPANS.map((_, i) => rows[i] + rows[i + 5]);
    check('after I sold: five spans a side, each with its own sales', rows.length === 10 && pairs.join() === known.join() && known[0] > known[3], `${pairs.join(' / ')} against ${known.join(' / ')}`);
    const said = () => p.locator('.ta-after-said').innerText();
    const flat = (t) => t.replaceAll('\n', ' ¦ ');
    const three = await said();
    check('after I sold: 3 months to begin with, both sides in words, the middle one beside the average', /The winners you sold stood [+−][\d.]+% from your price on average after 3 months \(NIFTY/.test(three) && /The losers you sold/.test(three) && /The middle one/.test(three) && /Added up/.test(three) && /Only in hindsight/.test(three) && !/should/.test(three), flat(three));
    const spanTo = (name) => p.locator('.ta-span button', { hasText: name }).click();
    for (const [i, name] of ['1M', '3M', '6M', '1Y', 'Till today'].entries()) {
      await spanTo(name);
      const notes = await p.locator('.ta-notes').first().innerText();
      check(`after I sold, ${name}: every sale is in a figure or said not to be`, known[i] + yet[i] + none[i] === known[4] + yet[4] + none[4] && (yet[i] ? new RegExp(`Too recent[^:]*: ${yet[i]} sales`).test(notes) : !/Too recent/.test(notes)) && new RegExp(`No price[^:]*: ${none[i]} sales`).test(notes), `${known[i]} known, ${yet[i]} not yet, ${none[i]} no price`);
    }
    const now = await said();
    check('after I sold: till today says its date and the middle age, and claims nothing', /by 22 Dec 26/.test(now) && /middle time since the sale is \d+ days/.test(now) && !/chance/.test(now), flat(now));
    await spanTo('1Y');
    const year = await said();
    check('after I sold: a year needs more separate years than there are', /Too few to judge against chance: these sales fall in \d separate stretches of that length, and 8 are needed/.test(year) && !/more than chance/.test(year), flat(year));
    check('after I sold: the span kept', (await p.evaluate(() => localStorage.getItem('tradoor:trade-analytics-span'))) === 'd252');
    await spanTo('3M');
    const shut = await p.locator('.ta-sales tbody tr').first().innerText();
    check('after I sold: too recent is not yet, not nothing', /not yet/.test(shut), shut);
    await p.locator('.ta-sales .jr-sym', { hasText: 'KAYNES' }).first().click();
    await p.waitForTimeout(1500);
    check('after I sold: a stock clicked is on the linked chart', /KAYNES/.test(await p.locator('.chartcol').first().innerText()));
    await p.locator('.ta-sales .ta-sort', { hasText: /^3M/ }).click();
    const top = await p.locator('.ta-sales tbody tr td:nth-child(6)').evaluateAll((c) => c.slice(0, 3).map((x) => parseFloat(x.textContent)));
    check('after I sold: sorted by what came after, those with none last', top.every((v, i) => v > 0 && (!i || v <= top[i - 1])), top.join(' '));
    if (dir) await p.screenshot({ path: `${dir}/after.png` });
    // The falls: grouped by where each stands today, by hand from the mock; a sale's own in words, opened by the keyboard.
    const stands = { far: [], up: [], down: [] };
    for (const [k, rows] of days) {
      const [key, date] = k.split('|');
      if (['OLDGIFT', 'LIQUIDBEES', 'PARTEDCO'].includes(rows[0][0]) || rows.some((t) => t[5])) continue;
      const after = MOCK_TRADEBOOK.context.stocks[key].days[date].after;
      if (!after.fall) continue;
      const pct = (after.now[1] / (rows.reduce((a, t) => a + t[6] * t[7], 0) / rows.reduce((a, t) => a + t[6], 0)) - 1) * 100;
      stands[pct >= 50 ? 'far' : pct >= 0 ? 'up' : 'down'].push(after.fall.worst);
    }
    const middle = (xs) => ((s) => (s[(s.length - 1) >> 1] + s[s.length >> 1]) / 2)([...xs].sort((a, b) => a - b));
    const want = Object.values(stands).map((xs) => [xs.length, `−${middle(xs).toFixed(1)}%`, `−${Math.max(...xs).toFixed(1)}%`].join(' '));
    const got = await p.locator('.ta-falls tbody tr').evaluateAll((all) => all.map((x) => [...x.querySelectorAll('td')].map((c) => c.textContent).join(' ')));
    check('after I sold: the worst falls by where each stock stands today', got.join() === want.join(), `${got.join(' ¦ ')} against ${want.join(' ¦ ')}`);
    const about = await p.locator('.ta-groups').innerText();
    check('after I sold: the falls are called hindsight, those down beside them', /Of the \d+ sales whose stock stands 50% or more above your price today/.test(about) && /This is hindsight/.test(about) && !/should/.test(about));
    const heads0 = await p.locator('.ta-sales thead').textContent();
    check('after I sold: NIFTY and Highest name their span, Ahead its own', /NIFTY 3M/.test(heads0) && /Highest 3M/.test(heads0) && /Only the Till today row runs to now/.test(await p.locator('.ta-notes').first().innerText()), heads0.replace(/\s+/g, ' '));
    await p.locator('.ta-sales .ta-sort', { hasText: 'Worst fall' }).click();
    const tell = p.locator('.ta-sales .ta-tell').first();
    const deepest = Math.max(...Object.values(stands).flat());
    const before = await p.locator('.chartcol').first().innerText();
    await tell.focus();
    await p.keyboard.press('Enter');
    const told = await p.locator('.ta-told').innerText();
    check('after I sold: the deepest fall first, its dates in words by the keyboard', (await tell.innerText()) === `−${deepest.toFixed(1)}%` && /^Fell [\d.]+% from .+ to .+, (back at that level by|not back at that level yet)/.test(told) && /under your sale price|never closed under/.test(told) && (await p.locator('.chartcol').first().innerText()).split('\n')[0] === before.split('\n')[0], `${await tell.innerText()} ${told}`);
    await p.setViewportSize({ width: 800, height: 1000 });
    await p.waitForTimeout(400);
    const heads = await p.locator('.ta-sales thead th:visible').allInnerTexts();
    check('after I sold: in a narrow panel the span picked, today and the worst fall', heads.map((h) => h.replace(/[ ▾▴]/g, '')).join() === 'Stock,Sold,3M,Today,Worstfall', heads.join());
    for (const name of ['After I sold', 'Since a date']) {
      await p.locator('.ta button', { hasText: name }).click();
      await p.waitForTimeout(300);
      const wide = await p.locator('.ta-body').evaluate((x) => [x.scrollWidth, x.clientWidth, [...x.querySelectorAll('.jr-scroll, .ta-scroll')].filter((e) => e.scrollWidth > e.clientWidth + 1).length]);
      check(`${name.toLowerCase()}: a narrow panel scrolls only down`, wide[0] <= wide[1] && wide[2] === 0, wide.join(' / '));
      const stuck = await p.locator('.ta-body').evaluate(async (b) => {
        const list = [...b.querySelectorAll('.ta-list')].at(-1);
        b.scrollTop = b.scrollHeight;
        await new Promise((r) => setTimeout(r, 200));
        const top = Math.round(list.querySelector('th').getBoundingClientRect().top - b.getBoundingClientRect().top);
        const under = Math.round(list.querySelector('tbody tr').getBoundingClientRect().top - b.getBoundingClientRect().top);
        const at = [top, under, b.scrollTop];
        return at;
      });
      check(`${name.toLowerCase()}: a long list keeps its headings in view`, stuck[1] > 0 || Math.abs(stuck[0]) <= 1, stuck.join(' / '));
    }
    await p.reload({ waitUntil: 'load' });
    await p.waitForSelector('.ta-since', { timeout: 10_000 });
    check('since a date: the view and the day kept after a reload', (await p.locator('.ta-since input').inputValue()) === '2026-11-01');
    check('since a date, after I sold: no page errors', two.errors.length === 0, two.errors.join(' | '));
    await two.context.close();
  }

  // The server cannot read its prices: said, tried again by a button, the figures there before charges.
  let broken = true;
  const failed = await open(browser, PANEL, async () => null, undefined, async (c) => {
    await c.route('**/api/tradebook/context', (route) => (broken ? route.fulfill({ status: 500, contentType: 'application/json', body: '{"error":"the prices could not be read"}' }) : route.fallback()));
  });
  await failed.page.waitForSelector('.ta-trouble', { timeout: 10_000 });
  const said = await failed.page.locator('.ta').innerText();
  check('tradebook analytics: prices not read is said, and nothing guessed', /the prices could not be read/.test(said) && /before brokerage, STT and other charges/.test(said) && (await failed.page.locator('.ta-table').count()) === 0 && /no prices here for the stock/.test(said));
  await failed.page.locator('.ta button', { hasText: 'After I sold' }).click();
  check('after I sold: with no prices, said, and no sale called delisted', /which has not sent it/.test(await failed.page.locator('.ta').innerText()) && (await failed.page.locator('.ta-after').count()) === 0);
  await failed.page.locator('.ta button', { hasText: 'All trades' }).click();
  broken = false;
  await failed.page.locator('.ta-trouble button').click();
  await failed.page.waitForSelector('.ta-table', { timeout: 10_000 });
  check('tradebook analytics: and tried again', (await failed.page.locator('.ta-trouble').count()) === 0 && failed.errors.length === 0, failed.errors.join(' | '));
  await failed.context.close();

  // Signed out: nothing kept says where to add one; a file read in is figured from this browser, the server not asked.
  let asked = 0;
  const mine = await open(browser, PANEL, async () => null, undefined, async (c) => {
    await tradeServer({ trades: [], fills: [], status: 401 }).before(c);
    await c.route('**/api/tradebook/context', (route) => ((asked += 1), route.fulfill({ status: 401, contentType: 'application/json', body: '{"error":"sign in"}' })));
  });
  await mine.page.waitForSelector('.hd-empty button', { timeout: 10_000 });
  check('tradebook analytics: with no tradebook, where to add one', /Console → Reports → Tradebook → Equity/.test(await mine.page.locator('.hd-empty').first().innerText()));
  await mine.page.locator('.hd input[type=file][multiple]').setInputFiles({ name: 'FY26-27.csv', mimeType: 'text/csv', buffer: Buffer.from(tmCsv(TM_YEAR)) });
  // MACPOWER: 150 bought, 60 sold, 30 bought, 30 sold: still open; on 9 December 40 bought and sold, +400.
  await mine.page.waitForSelector('.ta-body', { timeout: 10_000 });
  // First in, first out, all 90 sold are of the first 150, at (100×900 + 50×901) ÷ 150: 60×960 + 30×965 − 90×900.3333 = 5,520.
  const part = await mine.page.locator('.ta').innerText();
  check('tradebook analytics: what was sold of an open position is counted, its rest listed open', /\+₹5,520/.test(part) && /1 won · 0 lost · incl\. 1 part sold/.test(part) && /1 position still open/.test(part));
  await mine.page.locator('.ta button', { hasText: 'Intraday (1)' }).click();
  check('tradebook analytics: no losing trade is an endless profit factor, not an error', /\+₹400/.test(await mine.page.locator('.ta-cards').innerText()) && /∞/.test(await mine.page.locator('.ta-cards').innerText()));
  check('tradebook analytics: a browser’s own tradebook, no server asked', asked === 0 && /kept in this browser only/.test(await mine.page.locator('.ta').innerText()), String(asked));
  check('tradebook analytics: no page errors signed out', mine.errors.length === 0, mine.errors.join(' | '));
  await mine.context.close();
}

/**
 * Holdings → Realised on the invented tradebook of mock-tradebook.mjs: a split and a bonus as the server tells them, a sale
 * of many lots one row, how far the file goes, and in words when there is no telling a split.
 */
async function realisedGains(browser) {
  const PANEL = { type: 'holdings', source: 'csv', view: 'gains' };
  const row = (p, name) => p.locator('.gn-lot', { hasText: name });
  const year = (p, fy) => p.locator('.gn-row', { hasText: fy }).click();
  const { context, page, errors } = await open(browser, PANEL, async () => null, undefined, async (c) => {
    await c.addInitScript((now) => {
      const real = Date.now.bind(Date);
      const off = now - real();
      Date.now = () => real() + off;
    }, Date.UTC(2026, 11, 28, 12));
  });
  await page.waitForSelector('.gn-about', { timeout: 10_000 });
  await page.waitForFunction(() => /adjusted for splits\. Bonus/.test(document.querySelector('.gn-about').textContent), null, { timeout: 10_000 });
  await year(page, 'FY2024-25');
  // 20 at 2,000 are 100 at 400; sold at 440.
  const split = await row(page, 'HALFWAY').innerText();
  check('realised gains: a split is no loss', /100/.test(split) && /400\.00/.test(split) && /₹4,000/.test(split) && !/−/.test(split), split.replaceAll('\n', ' '));
  await year(page, 'FY2025-26');
  // The 100 bought, at all they cost: the bonus shares, still held, cost nothing.
  const sale = await row(page, 'BONUSCO').innerText();
  check('realised gains: after a bonus the shares bought keep their cost, a sale one row', (await row(page, 'BONUSCO').count()) === 1 && /2 lots · 200\.00/.test(sale) && /−₹7,000/.test(sale), sale.replaceAll('\n', ' '));
  const toggle = page.locator('.gn-tog[aria-label^="BONUSCO"]');
  await toggle.focus();
  await page.keyboard.press('Enter');
  const lots = await page.locator('.gn-part').allInnerTexts();
  check('realised gains: opened by the keyboard to its lots', lots.length === 2 && /−₹4,200/.test(lots[0]) && /−₹2,800/.test(lots[1]) && (await toggle.getAttribute('aria-expanded')) === 'true', lots.join(' ¦ ').replaceAll('\n', ' '));
  check('realised gains: a demerger is marked', (await row(page, 'PARTEDCO').locator('.hd-flag').count()) === 1);
  const upto = page.locator('.tb-upto');
  const said = await upto.innerText();
  const [chooser] = await Promise.all([page.waitForEvent('filechooser', { timeout: 5000 }), upto.locator('button').click()]);
  check('realised gains: how far the file goes, behind, and its button opens the picker', /^Tradebook up to 21 Dec 2026/.test(said) && /Trades after that are not here/.test(said) && chooser.isMultiple(), said.replaceAll('\n', ' '));
  check('realised gains: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();

  let broken = true;
  const bare = await open(browser, PANEL, async () => null, undefined, async (c) => {
    await c.route('**/api/tradebook/context', (route) => (broken ? route.fulfill({ status: 500, contentType: 'application/json', body: '{"error":"the prices could not be read"}' }) : route.fallback()));
  });
  await bare.page.waitForSelector('p.gn-sub.warn', { timeout: 10_000 });
  await year(bare.page, 'FY2024-25');
  check('realised gains: with no word of the splits, shown and said', /Not adjusted for splits or bonuses: the prices could not be read/.test(await bare.page.locator('p.gn-sub.warn').innerText()) && /−₹31,200/.test(await row(bare.page, 'HALFWAY').first().innerText()));
  broken = false;
  await bare.page.locator('p.gn-sub.warn button').click();
  await bare.page.waitForSelector('p.gn-sub.warn', { state: 'detached', timeout: 10_000 });
  check('realised gains: tried again, adjusted', /₹4,000/.test(await row(bare.page, 'HALFWAY').innerText()) && bare.errors.length === 0, bare.errors.join(' | '));
  await bare.context.close();
}

/**
 * An Indian stock's price alerts on a split's ex-date, in a page open since the day before: the day's first price, a fifth
 * of the last, fires nothing; the server's no is taken; a true cross is told once the server has it; and the alert says what it was set at.
 */
async function splitAlerts(browser) {
  const DAY = 86_400_000;
  const today = Math.floor((Date.now() + 19_800_000) / DAY);
  const market = `index:${MOCK_STOCK.slice(6)}`;
  const base = { market, message: null, active: true, createdAt: Date.now() - 9 * DAY, triggeredAt: null, triggerPrice: null, style: {}, repeat: false, armed: true };
  const over = { splits: [{ day: today, factor: 0.2, words: '1:5 split' }], terms: today };
  const server = { price: 1_350, split: false, says: 'no', hits: [], edits: [] };
  // The list this page holds is of before the split until it has asked: the worst case.
  const alerts = (carried = server.split) => [
    { ...base, id: 1, condition: 'crossing_down', ...(carried ? { price: 260, startPrice: 270, setAt: 1_300, ...over } : { price: 1_300, startPrice: 1_350 }) },
    { ...base, id: 2, condition: 'less', ...(carried ? { price: 250, startPrice: 270, setAt: 1_250, ...over, note: { kind: 'unclear', words: '1:5 split', day: today, price: 268 } } : { price: 1_250, startPrice: 1_350 }) },
  ];
  const { context, page, errors } = await open(
    browser,
    { type: 'alerts' },
    async (path, body) => {
      const id = Number(/^\/api\/alerts\/(\d+)$/.exec(path)?.[1]);
      if (id && 'price' in body) return server.edits.push(body), { body: { alert: alerts()[id - 1] } };
      if (!id || !body.triggered) return null;
      server.hits.push({ id, ...body.triggered });
      const alert = alerts()[id - 1];
      const t = body.triggered;
      return { body: server.says === 'no' ? { alert, log: null } : { alert: { ...alert, active: false, triggeredAt: Date.now(), triggerPrice: t.value }, log: { id: 1, alertId: id, market, condition: alert.condition, price: alert.price, message: null, time: Date.now(), value: t.value, startPrice: alert.startPrice } } };
    },
    undefined,
    async (c) => {
      await c.route('**/api/alerts', (route) => (route.request().method() === 'GET' ? route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify({ alerts: alerts(server.hits.length > 0), log: [], account: true }) }) : route.fallback()));
      await c.route('**/api/index/latest?**', (route) => {
        const symbols = new URL(route.request().url()).searchParams.get('symbols').split(',');
        const p = server.price;
        return route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(Object.fromEntries(symbols.map((x) => [x, [[(today - (server.split ? 0 : 1)) * DAY, p, p, p, p, 1_000]]]))) });
      });
    },
  );
  const told = () => page.locator('.toasts', { hasText: /Crossing Down|Less Than/ }).count();
  const next = async (price) => {
    server.price = price;
    const asked = page.waitForRequest((r) => r.url().includes('/api/index/latest'), { timeout: 40_000 });
    await asked;
    await page.waitForTimeout(700);
  };
  await page.waitForSelector('.al-row', { timeout: 10_000 });
  await next(1_350);
  // The ex-date: the price is of the new shares, the list still of the old ones. The page would fire; the server knows better.
  server.split = true;
  await next(268);
  check('split alerts: a level of before the split is asked about, and nobody is told', server.hits.length > 0 && server.hits.every((h) => h.level > 1_000) && (await told()) === 0, JSON.stringify(server.hits));
  // Its answer brought the levels carried over.
  const row = await page.locator('.al-row', { hasText: 'Crossing Down' }).innerText();
  check('split alerts: the alert says what it was set at and why', /260/.test(row) && /Adjusted for 1:5 split on \d+ \w+ \d{4}: set at 1,300\.00/.test(row), row.replaceAll('\n', ' '));
  const asked = await page.locator('.al-row', { hasText: 'Less Than' }).innerText();
  check('split alerts: a split that cannot be told is said in the alert', /the first trade, 268\.00, does not settle whether it happened\. Adjusted as listed: check the level/.test(asked), asked.replaceAll('\n', ' '));
  const crossing = page.locator('.al-row', { hasText: 'Crossing Down' });
  await crossing.hover();
  await crossing.getByRole('button', { name: 'Edit' }).click();
  await page.locator('.al-form input[inputmode=decimal]').first().fill('200');
  await page.keyboard.press('Enter');
  await page.waitForTimeout(500);
  check('split alerts: a price typed goes with the one it was typed over', server.edits.length === 1 && server.edits[0].price === 200 && server.edits[0].was === 260, JSON.stringify(server.edits));
  const before = server.hits.length;
  await next(264);
  check('split alerts: nothing fires over the new levels', server.hits.length === before && (await told()) === 0, JSON.stringify(server.hits.slice(before)));
  server.says = 'yes';
  await page.waitForTimeout(10_000);
  await next(259);
  const last = server.hits.at(-1);
  check('split alerts: a true cross of the new level is told', server.hits.length === before + 1 && last.id === 1 && last.level === 260 && last.from === 264 && (await told()) === 1, JSON.stringify(server.hits.slice(before)));
  check('split alerts: no page errors', errors.length === 0, errors.join(' | '));
  if (args.includes('--split-shot')) await page.screenshot({ path: args[args.indexOf('--split-shot') + 1] });
  await context.close();
}

/** `--shard 1/3`: every third flow from the first, to run the set in parts side by side. */
const [PART, PARTS] = (args.includes('--shard') ? args[args.indexOf('--shard') + 1] : '1/1').split('/').map(Number);
let turn = 0;
/** `--only <name>`: the flows whose name holds it. */
const ONLY = args.includes('--only') ? args[args.indexOf('--only') + 1] : null;
const browser = await chromium.launch();
try {
  for (const [name, flow] of [['winner study module', winnerStudy], ['winner pivots', winnerPivots], ['winner styles', winnerStyles], ['winner linked', winnerLinked], ['study indicators', winnerIndicators], ['train my eye', trainMyEye], ['tv shortcuts', tvShortcuts], ['tv layout keys', tvLayoutKeys], ['settings steady', settingsSteady], ['arrow tools', arrowTools], ['tool rail', railFlow], ['note settings', noteSettings], ['clean pictures', cleanPictures], ['note fonts', noteFonts], ['chart ticket', chartTicket], ['chart ticket timeout', chartTicketTimeout], ['ticket sliders', ticketSliders], ['ticket box typing', ticketBoxTyping], ['regime switch', regimeSwitch], ['live market', liveMarket], ['sector season', sectorSeason], ['sector season trouble', sectorSeasonTrouble], ['smoothness', smoothnessFlow], ['screener quality switch', screenerQualitySwitch], ['manual ticket', manualTicket], ['plan day', planDay], ['favourites bar', favouritesBar], ['edge lab', edgeLab], ['stock 360 button', stock360Button], ['financials heatmap', finHeat], ['saved colours', savedColours], ['pane maximize', paneMaximize], ['pane resize', paneResize], ['legend steady', legendSteady], ['pocket pivots', pocketPivots], ['ppv style tab', ppvStyleTab], ['plot types', plotTypes], ['screener export', screenerExport], ['info box fields', infoBoxFields], ['drawing text', drawingText], ['drawing text colours', drawingTextColours], ['text wrap', textWrap], ['brush arrows', brushArrows], ['brush smooth', brushSmooth], ['bars type', barsType], ['volume candles', volumeCandles], ['quiet bars', quietBars], ['hover drag', hoverDrag], ['draw on panes', drawOnPanes], ['markup', markup], ['markup words', markupWords], ['markup turn', markupTurn], ['markup pen', markupPen], ['settings windows', settingsWindows], ['terminal font', terminalFont], ['trade marks', tradeMarks], ['tradebook analytics', tradebookAnalytics], ['keep strongest', keepStrongest], ['exit test', exitTest], ['realised gains', realisedGains], ['type on chart', typeOnChart], ['split alerts', splitAlerts], ['my position', myPosition], ['chart settings', chartSettings], ['apply charts', applyCharts], ['my entry and exit', myEntryAndExit], ['frames', frames], ['tracking', tracking], ['buying in parts', buyingInParts], ['winners study', winnersStudy], ['trailing stop', trailingStop], ['breadth charts', breadthCharts], ['markup clicks', markupClicks], ['markup fonts', markupFonts]]) {
    if (ONLY && !name.includes(ONLY)) continue;
    if (turn++ % PARTS !== PART - 1) continue;
    try {
      await flow(browser);
    } catch (e) {
      check(`${name}: ran`, false, e.message.split('\n')[0]);
    }
  }
} finally {
  await browser.close();
}
console.log(failures.length ? `\n${failures.length} failed` : '\nall flows passed');
process.exit(failures.length ? 1 : 0);
