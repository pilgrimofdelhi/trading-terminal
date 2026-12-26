#!/usr/bin/env node
/**
 * The dialogs and menus, end to end in a browser against scripts/audit-mocks.mjs: a chart's right-click menu by the
 * keys and the pointer, on screen at every corner, its ticks and what they turn; the indicator picker's sides, search
 * and recent; the symbol search from the first key, its recent; Settings' search, every entry of it; the focus kept in
 * a dialog and given back; the exits gone at once for the page; reduced motion.
 *
 *   cd web && deno task build && npx vite preview --port 4173 &
 *   NODE_PATH=$(npm root -g) node scripts/modal-flows.mjs [--base URL]
 */
import { createRequire } from 'node:module';
import { mockRoutes, MOCK_STOCK } from './audit-mocks.mjs';

const { chromium } = createRequire(import.meta.url)('playwright');
const args = process.argv.slice(2);
const BASE = args.includes('--base') ? args[args.indexOf('--base') + 1] : 'http://127.0.0.1:4173/';
let failed = 0;
const check = (name, ok, detail = '') => {
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${name}${detail ? ` — ${detail}` : ''}`);
  if (!ok) failed++;
};
const stock = (symbol, name) => [`${symbol}_NS`, symbol, 'INR', 2, 1e8, 100, 1, null, name, 'stock'];
const CATALOG = { updatedAt: 0, venues: [], columns: ['symbol', 'base', 'quote', 'priceDecimals', 'quoteVolume24h', 'lastPrice', 'changePct', 'native', 'name', 'class'], markets: { index: [stock('MACPOWER', 'Macpower CNC Machines'), stock('TATASTEEL', 'Tata Steel'), stock('TATAPOWER', 'Tata Power'), stock('KAYNES', 'Kaynes Technology')] } };
const DOC = { v: 1, name: 'Flows', savedAt: Date.now() + 86_400_000, root: { kind: 'tabs', id: 't', panels: ['p'], active: 'p' }, panels: { p: { type: 'chart', link: 'green', market: MOCK_STOCK, timeframe: '1d', studies: 'rsi:14', legendShut: false } }, links: { green: { market: MOCK_STOCK, timeframe: '1d' } }, ownTimeframes: true };

async function open(browser, options = {}) {
  const context = await browser.newContext({ viewport: { width: 1360, height: 860 }, ...options });
  await mockRoutes(context, BASE);
  await context.route('**/api/catalog', (r) => r.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(CATALOG) }));
  // Notifications set up, one chat linked: every row of it is there to find.
  const says = (path, body) => context.route(`**${path}`, (r) => r.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(body) }));
  await says('/api/telegram', { enabled: true, bot: 'a_bot', chats: [{ chatId: 1, name: 'Reader', linkedAt: 0, offsetMinutes: 0, zone: 'UTC', muted: false }] });
  await says('/api/telegram/*', { code: 'x', url: 'https://t.me/a_bot', goodForMs: 9e5 });
  await says('/api/push', { enabled: true, devices: [] });
  await says('/api/discord', { enabled: true, users: [] });
  await context.addInitScript((d) => sessionStorage.s || ((sessionStorage.s = 1), localStorage.setItem('tradoor:workspace', JSON.stringify(d))), DOC);
  const page = await context.newPage();
  const errors = [];
  page.on('pageerror', (e) => errors.push(e.message));
  await page.goto(BASE);
  await page.waitForSelector('.chartcol .canvasbox');
  await page.waitForTimeout(3500);
  const box = await page.locator('.chartcol .canvasbox').first().boundingBox();
  const menuAt = async (x, y) => {
    await page.mouse.click(box.x + x, box.y + y, { button: 'right' });
    await page.waitForSelector('.menu.at-point:not([data-leaving])', { timeout: 4000 });
    await page.waitForTimeout(200);
  };
  const panel = () => page.evaluate(() => JSON.parse(localStorage.getItem('tradoor:workspace')).panels.p);
  const focus = () => page.evaluate(() => (document.activeElement?.getAttribute('aria-label') || document.activeElement?.textContent || '').trim().slice(0, 40));
  return { context, page, errors, box, menuAt, panel, focus };
}
const gone = (page, sel) => page.locator(`${sel}:not([data-leaving], [data-leaving] *)`).count();

async function menus(browser) {
  const { context, page, errors, box, menuAt, panel, focus } = await open(browser);
  for (const [name, x, y] of [['top left', 80, 160], ['top right', box.width - 90, 20], ['bottom right', box.width - 90, box.height - 60], ['bottom left', 80, box.height - 60], ['price scale', box.width - 15, box.height - 80]]) {
    await menuAt(x, y);
    const r = await page.locator('.menu.at-point').boundingBox();
    check(`menu: on screen, ${name}`, r.x >= 0 && r.y >= 0 && r.x + r.width <= 1360 && r.y + r.height <= 860, JSON.stringify(r));
    await page.keyboard.press('Escape');
    check(`menu: Escape closes it at once, ${name}`, (await gone(page, '.menu')) === 0);
  }
  await menuAt(300, 200);
  const rows = await page.locator('.menu [role^=menuitem]').allInnerTexts();
  check('menu: paper orders first, the chart’s settings last', /^Buy limit at [\d,.]+\s+paper/.test(rows[0]) && /^Sell limit/.test(rows[1]) && /^Buy stop/.test(rows[2]) && /^Chart settings/.test(rows.at(-1)), rows.join(' | ').replaceAll('\n', ' '));
  check('menu: nothing picked as it opens', (await focus()) === 'Chart');
  await page.keyboard.press('ArrowDown');
  check('menu: Down goes to the first row', /^Buy limit/.test(await focus()));
  await page.keyboard.press('ArrowUp');
  check('menu: Up from it to the last', /^Chart settings/.test(await focus()));
  await page.keyboard.press('Home');
  await page.keyboard.press('End');
  check('menu: End goes to the last', /^Chart settings/.test(await focus()));
  await page.keyboard.press('Enter');
  await page.waitForSelector('.cs-dialog');
  check('menu: Enter opens it', (await gone(page, '.menu')) === 0);
  await page.keyboard.press('Escape');
  const ticked = (name) => page.locator('.menu [role=menuitemcheckbox]', { hasText: name }).getAttribute('aria-checked');
  await page.waitForTimeout(200);
  await menuAt(300, 200);
  const before = await ticked('Logarithmic');
  await page.locator('.menu button', { hasText: 'Logarithmic' }).click();
  await page.waitForTimeout(600);
  check('menu: a tick turned over is the chart’s', before === 'false' && (await panel()).log === true);
  await menuAt(300, 200);
  check('menu: and is ticked', (await ticked('Logarithmic')) === 'true');
  await page.keyboard.press('Alt+KeyL');
  await page.waitForTimeout(600);
  check('menu: a shortcut with it open closes it and still works', (await gone(page, '.menu')) === 0 && !(await panel()).log);
  await menuAt(300, 200);
  await page.keyboard.type('tat', { delay: 0 });
  await page.waitForTimeout(500);
  check('menu: a ticker typed with it open is all in the search', (await page.locator('.dialog.ss input.q').inputValue()).toUpperCase() === 'TAT' && (await gone(page, '.menu')) === 0);
  await page.keyboard.press('Escape');
  check('menus: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();
}

async function pickers(browser) {
  const { context, page, errors, focus } = await open(browser);
  await page.keyboard.press('/');
  await page.waitForSelector('.picker .ind');
  const side = async (name) => {
    await page.locator('.picker .set-nav button', { hasText: name }).click();
    await page.waitForTimeout(150);
    return page.locator('.picker .ind .iname').allInnerTexts();
  };
  const height = async () => (await page.locator('.picker').boundingBox()).height;
  await page.waitForTimeout(400);
  const tall = await height();
  check('indicators: what is on the chart', (await side('On chart')).includes('Relative Strength Index'));
  check('indicators: one kind alone', (await side('Momentum')).includes('MACD') && !(await side('Momentum')).includes('Bollinger Bands') && (await height()) === tall);
  await page.keyboard.type('bollinger');
  await page.waitForTimeout(200);
  check('indicators: a search looks through all of it', (await page.locator('.picker .ind .iname').first().innerText()) === 'Bollinger Bands' && (await height()) === tall, (await page.locator('.picker .ind .iname').allInnerTexts()).slice(0, 4).join() + ' / ' + (await page.locator('.picker input.q').inputValue()));
  await page.keyboard.press('Enter');
  await page.waitForTimeout(500);
  check('indicators: Enter adds it, and the row says so', (await page.locator('.picker .ind').first().locator('.inst').count()) === 1);
  await page.locator('.picker input.q').fill('');
  check('indicators: added, it is the last used', (await side('Recent'))[0] === 'Bollinger Bands');
  await page.locator('.picker .set-nav .on').focus();
  await page.keyboard.press('ArrowUp');
  check('indicators: the arrows move along the sides', /^Favourites/.test(await focus()), await focus());
  await page.keyboard.press('Escape');
  await page.keyboard.type('tata', { delay: 0 });
  await page.waitForTimeout(600);
  check('symbols: typed at once after a dialog, every letter there', (await page.locator('.dialog.ss input.q').inputValue()).toUpperCase() === 'TATA' && (await page.locator('.ss .row').count()) === 2);
  await page.keyboard.press('ArrowDown');
  await page.keyboard.press('Enter');
  await page.waitForTimeout(700);
  check('symbols: Down and Enter open the second', (await gone(page, '.dialog')) === 0 && /TATAPOWER|TATASTEEL/.test(await page.locator('.chartcol .toolbar').first().innerText()));
  await page.keyboard.press('k');
  await page.waitForSelector('.dialog.ss');
  await page.keyboard.press('Backspace');
  await page.waitForTimeout(300);
  check('symbols: with nothing typed, the recent first, the one on screen not', (await page.locator('.ss-head').count()) === 0, 'only the one on screen was opened');
  await page.keyboard.type('kay');
  await page.keyboard.press('Enter');
  await page.waitForTimeout(700);
  await page.keyboard.press('k');
  await page.waitForSelector('.dialog.ss');
  await page.keyboard.press('Backspace');
  await page.waitForTimeout(300);
  check('symbols: the one before it is there', /^RECENT/i.test(await page.locator('.ss-head').first().innerText()) && /TATA/.test(await page.locator('.ss .row').first().innerText()));
  await page.keyboard.press('Escape');
  check('pickers: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();
}

async function settings(browser) {
  const { context, page, errors, focus } = await open(browser);
  const gear = page.locator('.item.icon[data-tip="Settings and colours"]').first();
  await gear.focus();
  await page.keyboard.press('Enter');
  await page.waitForSelector('.dialog.settings');
  for (let i = 0; i < 60; i++) await page.keyboard.press('Tab');
  check('settings: Tab stays inside', await page.evaluate(() => !!document.activeElement.closest('.dialog.settings')));
  const find = page.locator('.settings .cs-find');
  const height = async () => (await page.locator('.dialog.settings').boundingBox()).height;
  await page.waitForTimeout(400);
  const tall = await height();
  const all = new Map();
  for (const c of 'aeiou') {
    await find.fill(c);
    for (const t of await page.locator('.cs-finds button').allInnerTexts()) all.set(t, t.split('\n')[0].trim());
  }
  const lost = [];
  let jumped = false;
  for (const [row, label] of all) {
    const words = label.replace(/\s+(Account|Notifications|Broker \(Dhan\)|Trading rules|General|Themes|Layouts|Export|Advanced)$/, '');
    await find.fill(words);
    const at = (await page.locator('.cs-finds button').allInnerTexts()).indexOf(row);
    await page.locator('.cs-finds button').nth(Math.max(0, at)).click();
    if (!(await page.waitForSelector('.settings .cs-found', { timeout: 2500 }).catch(() => null))) lost.push(row.replaceAll('\n', ' '));
    await page.evaluate(() => document.querySelector('.settings .cs-found')?.classList.remove('cs-found'));
    jumped ||= (await height()) !== tall;
  }
  check(`settings: each of the ${all.size} found goes to its row`, all.size > 30 && lost.length === 0, lost.join(' | '));
  check('settings: one height on every tab', !jumped);
  await page.locator('.settings .set-nav button', { hasText: 'General' }).click();
  await page.keyboard.press('ArrowDown');
  check('settings: the arrows move along the tabs', (await focus()) === 'Themes');
  await find.fill('zoom');
  await page.keyboard.press('Escape');
  check('settings: Escape empties the search first', (await find.inputValue()) === '' && (await gone(page, '.dialog')) === 1);
  await page.keyboard.press('Escape');
  await page.waitForTimeout(50);
  check('settings: then closes, the focus back on its button', (await gone(page, '.dialog')) === 0 && (await gear.evaluate((e) => e === document.activeElement)));
  await page.waitForTimeout(300);
  check('settings: nothing of it left on the page', (await page.locator('.backdrop').count()) === 0);
  check('settings: no page errors', errors.length === 0, errors.join(' | '));
  await context.close();
}

async function still(browser) {
  const { context, page, menuAt } = await open(browser, { reducedMotion: 'reduce' });
  await menuAt(300, 200);
  check('reduced motion: a menu simply there', (await page.locator('.menu').evaluate((e) => getComputedStyle(e).animationName)) === 'none');
  await page.keyboard.press('Escape');
  check('reduced motion: and simply gone', (await page.locator('.menu').count()) === 0);
  await context.close();
}

const browser = await chromium.launch();
for (const flow of [menus, pickers, settings, still]) await flow(browser).catch((e) => check(`${flow.name}: ran`, false, e.message.split('\n')[0]));
await browser.close();
console.log(failed ? `\n${failed} failed` : '\nall passed');
process.exit(failed ? 1 : 0);
