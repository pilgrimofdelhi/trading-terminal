#!/usr/bin/env node
/**
 * Smoke test: every panel type (and the variants that take another code path)
 * opened alone in a workspace with the audit's mock server answers, then
 * closed; fails on an uncaught exception or a console error the app wrote
 * itself. A missing mock (a 404 the panel shows as its own error) and a
 * WebSocket the sandbox cannot reach are network noise, not failures.
 *
 * Not run in CI. Against a built app served by `vite preview`:
 *
 *   cd web && deno task build && npx vite preview --port 4173 &
 *   NODE_PATH=$(npm root -g) node scripts/smoke-panels.mjs
 *
 * Options: --base URL (default http://127.0.0.1:4173/), --only screener,pulse,
 * --wait MS (time each panel is left open, default 2500). Exit code 1 on any failure.
 */
import { createRequire } from 'node:module';
import { mockRoutes, MOCK_STOCK } from './audit-mocks.mjs';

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
const WAIT = Number(opt('wait', '2500'));
const ONLY = opt('only', '').split(',').filter(Boolean);
const STACKS = args.includes('--stacks');

/** Every panel type of workspace/model PANEL_TYPES, plus variants with code paths of their own. */
const PANELS = [
  ['chart', { type: 'chart' }],
  ['pulse', { type: 'pulse' }],
  ['stock360', { type: 'stock360' }],
  ['stock360-index', { type: 'stock360', market: 'index:NIFTY_50_NSEI' }],
  ['watchlist', { type: 'watchlist', markets: ['#Indices', 'index:NIFTY_50_NSEI', MOCK_STOCK, 'index:RELIANCE_NS'] }],
  ['watchlist-empty', { type: 'watchlist', markets: [] }],
  ['screener', { type: 'screener', exchange: 'nse', screen: 'minervini' }],
  ['screener-picks', { type: 'screener', exchange: 'nse', screen: 'top-picks' }],
  ['screener-bse', { type: 'screener', exchange: 'bse', screen: 'nope' }],
  ['breadth', { type: 'breadth', exchange: 'nse' }],
  ['breadth-bse', { type: 'breadth', exchange: 'bse' }],
  ['regime', { type: 'regime' }],
  ['sectors', { type: 'sectors' }],
  ['sectors-industry', { type: 'sectors', view: 'industry', chosen: 'nope' }],
  ['sectors-rotation', { type: 'sectors', rotation: true }],
  ['sectors-season', { type: 'sectors', season: true }],
  ['sectors-season-months', { type: 'sectors', season: true, ss: { src: 'theme', unit: 'month', hidden: { theme: ['PSU'] }, sort: { col: 2, dir: 'desc' } } }],
  ['sectors-season-quarter-year', { type: 'sectors', season: true, ss: { src: 'industry', unit: 'quarter', year: 2025 } }],
  ['holdings', { type: 'holdings' }],
  ['account', { type: 'account' }],
  ['tradeplan', { type: 'tradeplan' }],
  ['journal', { type: 'journal' }],
  ['edgelab', { type: 'edgelab' }],
  ['edgelab-matrix', { type: 'edgelab', tab: 'results', runId: '20261217-061500-b2c3d4' }],
  ['edgelab-momentum', { type: 'edgelab', tab: 'results', runId: '20261217-071500-c3d4e5' }],
  ['edgelab-plans', { type: 'edgelab', tab: 'results', runId: '20261223-181500-e5f6a7' }],
  ['edgelab-my-exit', { type: 'edgelab', tab: 'results', runId: '20261225-101500-a7b8c9' }],
  ['edgelab-tracking', { type: 'edgelab', tab: 'tracking' }],
  ['edgelab-parts', { type: 'edgelab', tab: 'results', runId: '20261225-211500-d4e5f6' }],
  ['edgelab-my-entry', { type: 'edgelab', tab: 'results', runId: '20261225-191500-c1d2e3' }],
  ['edgelab-pairs', { type: 'edgelab', tab: 'today' }],
  ['filings', { type: 'filings', scope: 'all' }],
  ['filings-stock', { type: 'filings', scope: 'stock' }],
  ['financials', { type: 'financials' }],
  ['financials-ratios', { type: 'financials', view: 'ratios' }],
  ['financials-index', { type: 'financials', market: 'index:NIFTY_50_NSEI' }],
  ['seasonality', { type: 'seasonality', view: 'month' }],
  ['seasonality-year', { type: 'seasonality', view: 'year', ssn: { span: 'all', bench: true } }],
  ['tpo', { type: 'tpo' }],
  ['values', { type: 'values' }],
  ['dom', { type: 'dom' }],
  ['tape', { type: 'tape' }],
  ['trade', { type: 'trade' }],
  ['positions', { type: 'positions' }],
  ['liquidations', { type: 'liquidations' }],
  ['liqmap', { type: 'liqmap' }],
  ['flow', { type: 'flow' }],
  ['signals', { type: 'signals' }],
  ['alerts', { type: 'alerts' }],
  ['econ', { type: 'econ' }],
];

function workspaceWith(panel) {
  return {
    v: 1,
    name: 'Smoke',
    savedAt: Date.now() + 86_400_000,
    root: { kind: 'tabs', id: 'tabs-smoke', panels: ['p-smoke'], active: 'p-smoke' },
    panels: { 'p-smoke': { link: 'green', market: MOCK_STOCK, timeframe: '1d', ...(panel.type === 'chart' ? { buySell: true } : {}), ...panel } },
    links: { green: { market: MOCK_STOCK, timeframe: '1d' } },
    ownTimeframes: true,
  };
}

/** Console lines that are the sandbox's network, not the app. */
const NOISE = [/Failed to load resource/i, /WebSocket connection to .* failed/i, /net::ERR_/i, /ERR_NAME_NOT_RESOLVED|ERR_CONNECTION|ERR_TUNNEL|ERR_PROXY/i];

async function smoke(browser, name, panel) {
  const context = await browser.newContext({ viewport: { width: 1400, height: 900 } });
  await mockRoutes(context, BASE);
  // Exchanges' sockets are closed here rather than reached (the app's own retry path is what runs).
  const origin = new URL(BASE).origin.replace(/^http/, 'ws');
  await context.routeWebSocket((url) => !url.href.startsWith(origin), (ws) => ws.close());
  await context.addInitScript((doc) => {
    if (sessionStorage.getItem('smoke-seeded')) return;
    sessionStorage.setItem('smoke-seeded', '1');
    localStorage.clear();
    localStorage.setItem('tradoor:workspace', JSON.stringify(doc));
    localStorage.setItem('tradoor:holdings', JSON.stringify([{ instrument: 'RELIANCE', qty: 10, avg: 1_400 }]));
  }, workspaceWith(panel));
  const page = await context.newPage();
  const problems = [];
  page.on('pageerror', (e) => problems.push(`uncaught: ${e.message}${STACKS ? `\n${e.stack}` : ''}`));
  page.on('console', (m) => {
    if (m.type() !== 'error') return;
    const text = m.text();
    if (!NOISE.some((re) => re.test(text))) problems.push(`console.error: ${text.slice(0, 300)}`);
  });
  try {
    await page.goto(BASE, { waitUntil: 'load' });
    await page.waitForSelector('.tabs .panelbody', { timeout: 15_000 });
    await page.waitForTimeout(WAIT);
    // The panel's own error boundary (app/errors) names a crash in the page.
    const crashed = await page.locator('.panelbody .crash, .panelbody .panel-error').count();
    if (crashed) problems.push('the panel showed its crash box');
    // Closed: its cleanup runs; anything it throws there is caught above.
    const close = page.locator('.tabs .tab .close').first();
    if (await close.count()) {
      await close.click({ timeout: 3000 }).catch(() => {});
      await page.waitForTimeout(500);
    }
  } catch (e) {
    problems.push(`smoke: ${e.message.split('\n')[0]}`);
  }
  await context.close();
  return problems;
}

const browser = await chromium.launch();
let failed = 0;
for (const [name, panel] of PANELS) {
  if (ONLY.length && !ONLY.includes(name) && !ONLY.includes(panel.type)) continue;
  const problems = await smoke(browser, name, panel);
  if (problems.length) {
    failed += 1;
    console.log(`FAIL ${name}`);
    for (const p of [...new Set(problems)]) console.log(`  ${p}`);
  } else console.log(`ok   ${name}`);
}
await browser.close();
console.log(failed ? `${failed} panel(s) failed` : 'every panel opened and closed cleanly');
process.exit(failed ? 1 : 0);
