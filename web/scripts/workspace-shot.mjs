#!/usr/bin/env node
/**
 * The workspace picture (the top bar's camera), checked end to end: two charts
 * side by side and a watchlist on a Retina-sized page (deviceScaleFactor 2),
 * under three themes; the camera clicked, the PNG it saves read back and
 * checked to be at least twice the workspace's CSS size, of the workspace
 * alone (no top or status bar), with each chart's area drawn (not blank), and
 * no page error.
 *
 * Not run in CI. Against a built app served by `vite preview`:
 *
 *   cd web && deno task build && npx vite preview --port 4173 &
 *   NODE_PATH=$(npm root -g) node scripts/workspace-shot.mjs --out /tmp/shots
 *
 * Options: --base URL (default http://127.0.0.1:4173/), --out DIR (the PNGs and
 * page screenshots, default ./workspace-shots), --themes Stonky,Daylight, --heat
 * (the first chart's order book heatmap on).
 * Exit code 1 on any failure.
 */
import { createRequire } from 'node:module';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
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
const OUT = opt('out', 'workspace-shots');
const THEMES = opt('themes', 'Stonky,Warm Dark,Daylight').split(',');
mkdirSync(OUT, { recursive: true });

const chart = (market) => ({ type: 'chart', link: null, market, timeframe: '1d' });
const DOC = {
  v: 1,
  name: 'Shot',
  savedAt: Date.now() + 86_400_000,
  root: {
    kind: 'split', id: 'split-shot', dir: 'row', sizes: [0.4, 0.4, 0.2],
    children: [
      { kind: 'tabs', id: 'tabs-a', panels: ['p-a'], active: 'p-a' },
      { kind: 'tabs', id: 'tabs-b', panels: ['p-b'], active: 'p-b' },
      { kind: 'tabs', id: 'tabs-w', panels: ['p-w'], active: 'p-w' },
    ],
  },
  panels: {
    // --heat: the first chart with its order book heatmap on (drawn by a worker of its own).
    'p-a': { ...chart(MOCK_STOCK), ...(args.includes('--heat') ? { heat: true } : {}) },
    'p-b': chart('index:RELIANCE_NS'),
    'p-w': { type: 'watchlist', link: null, markets: ['#Indices', 'index:NIFTY_50_NSEI', MOCK_STOCK, 'index:RELIANCE_NS'] },
  },
  links: {},
  // --font inter: the terminal in another font (an id of src/lib/fonts.ts).
  ...(args.includes('--font') ? { theme: { 'ui.font': opt('font', '') } } : {}),
  ownTimeframes: true,
};

async function pickTheme(page, name) {
  if (name === 'Stonky') return;
  await page.locator('.item.icon[data-tip="Settings and colours"]').first().click({ timeout: 5000 });
  await page.locator('.set-nav button', { hasText: 'Themes' }).first().click();
  await page.locator('.theme-card', { hasText: name }).first().click();
  await page.keyboard.press('Escape');
  await page.waitForTimeout(800);
}

/** The picture's pixels read in the page: its size, and how much each chart's area varies (0 is blank). */
function measure({ url, boxes, scale }) {
  return new Promise((ok, no) => {
    const img = new Image();
    img.onerror = () => no(new Error('the PNG did not load'));
    img.onload = () => {
      const c = document.createElement('canvas');
      [c.width, c.height] = [img.width, img.height];
      const g = c.getContext('2d');
      g.drawImage(img, 0, 0);
      const spread = boxes.map((b) => {
        const d = g.getImageData(Math.round(b.x * scale), Math.round(b.y * scale), Math.max(1, Math.round(b.w * scale)), Math.max(1, Math.round(b.h * scale))).data;
        let [n, sum, sq] = [0, 0, 0];
        for (let i = 0; i < d.length; i += 4 * 7) {
          const v = d[i] * 0.3 + d[i + 1] * 0.59 + d[i + 2] * 0.11;
          n += 1;
          sum += v;
          sq += v * v;
        }
        const mean = sum / n;
        return sq / n - mean * mean;
      });
      ok({ width: img.width, height: img.height, spread });
    };
    img.src = url;
  });
}

const browser = await chromium.launch();
let failed = 0;
for (const theme of THEMES) {
  const context = await browser.newContext({ viewport: { width: 1512, height: 900 }, deviceScaleFactor: 2, acceptDownloads: true });
  await mockRoutes(context, BASE);
  const origin = new URL(BASE).origin.replace(/^http/, 'ws');
  await context.routeWebSocket((url) => !url.href.startsWith(origin), (ws) => ws.close());
  await context.addInitScript((doc) => {
    if (sessionStorage.getItem('shot-seeded')) return;
    sessionStorage.setItem('shot-seeded', '1');
    localStorage.clear();
    localStorage.setItem('tradoor:workspace', JSON.stringify(doc));
  }, DOC);
  const page = await context.newPage();
  const problems = [];
  page.on('pageerror', (e) => problems.push(`uncaught: ${e.message}`));
  const slug = theme.toLowerCase().replace(/\W+/g, '-');
  try {
    await page.goto(BASE, { waitUntil: 'load' });
    await page.waitForSelector('.canvasbox[data-slot]', { timeout: 15_000 });
    await pickTheme(page, theme);
    await page.waitForTimeout(3000);
    await page.mouse.move(5, 895);
    await page.screenshot({ path: join(OUT, `page-${slug}.png`) });
    const layout = await page.evaluate(() => {
      const main = document.querySelector('.shell > main').getBoundingClientRect();
      const top = document.querySelector('.topbar').getBoundingClientRect().bottom;
      const foot = document.querySelector('.statusbar').getBoundingClientRect().top;
      const boxes = [...document.querySelectorAll('.canvasbox[data-slot]')].map((b) => b.getBoundingClientRect()).map((r) => ({ x: r.left - main.left, y: r.top - main.top, w: r.width, h: r.height }));
      return { main: { w: main.width, h: main.height, top: main.top, bottom: main.bottom }, top, foot, boxes };
    });
    const started = Date.now();
    const [download] = await Promise.all([page.waitForEvent('download', { timeout: 60_000 }), page.locator('.topbar [data-tip^="Save a sharp picture"]').click({ timeout: 5000 })]);
    const file = join(OUT, `workspace-${slug}.png`);
    await download.saveAs(file);
    const took = Date.now() - started;
    await page.waitForTimeout(300);
    const saidSaved = await page.locator('.toasts', { hasText: 'Workspace picture saved' }).count();
    const url = `data:image/png;base64,${readFileSync(file).toString('base64')}`;
    const scale = await page.evaluate(async ({ url }) => new Promise((ok) => { const i = new Image(); i.onload = () => ok(i.width); i.src = url; }), { url }) / layout.main.w;
    const m = await page.evaluate(measure, { url, boxes: layout.boxes, scale });
    const line = `${theme}: ${m.width} × ${m.height} px (×${scale.toFixed(2)} of ${layout.main.w} × ${layout.main.h} CSS) in ${took} ms; chart spreads ${m.spread.map((s) => s.toFixed(0)).join(', ')}`;
    console.log(line);
    if (m.width < 2 * layout.main.w || m.height < 2 * layout.main.h - 2) problems.push(`picture smaller than twice the workspace: ${m.width} × ${m.height}`);
    // The workspace alone: its height is main's, which starts under the top bar and ends over the status bar.
    if (Math.abs(m.height / scale - layout.main.h) > 1.5) problems.push(`picture height ${m.height / scale} CSS is not the workspace's ${layout.main.h}`);
    if (layout.main.top < layout.top - 0.5 || layout.main.bottom > layout.foot + 0.5) problems.push('the workspace overlaps a bar');
    if (layout.boxes.length < 2) problems.push(`only ${layout.boxes.length} chart(s) on the page`);
    m.spread.forEach((s, i) => s < 50 && problems.push(`chart ${i + 1}'s area is blank (spread ${s.toFixed(1)})`));
    if (!saidSaved) problems.push('no "Workspace picture saved" notice');
    writeFileSync(join(OUT, `workspace-${slug}.txt`), `${line}\n`);
  } catch (e) {
    problems.push(`shot: ${e.message.split('\n')[0]}`);
  }
  if (problems.length) {
    failed += 1;
    console.log(`FAIL ${theme}`);
    for (const p of [...new Set(problems)]) console.log(`  ${p}`);
  } else console.log(`ok   ${theme}`);
  await context.close();
}
await browser.close();
process.exit(failed ? 1 : 0);
