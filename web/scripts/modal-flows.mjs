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

async function open(browser, options = {}, look = {}, more = {}, before = async () => {}) {
  const context = await browser.newContext({ viewport: { width: 1360, height: 860 }, ...options });
  await mockRoutes(context, BASE);
  await context.route('**/api/catalog', (r) => r.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(CATALOG) }));
  // Notifications set up, one chat linked: every row of it is there to find.
  const says = (path, body) => context.route(`**${path}`, (r) => r.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(body) }));
  await says('/api/telegram', { enabled: true, bot: 'a_bot', chats: [{ chatId: 1, name: 'Reader', linkedAt: 0, offsetMinutes: 0, zone: 'UTC', muted: false }] });
  await says('/api/telegram/*', { code: 'x', url: 'https://t.me/a_bot', goodForMs: 9e5 });
  await says('/api/push', { enabled: true, devices: [] });
  await says('/api/discord', { enabled: true, users: [] });
  await before(context, says);
  const doc = { ...DOC, ...more.doc, panels: { p: { ...DOC.panels.p, ...look } } };
  await context.addInitScript(([d, prefs]) => sessionStorage.s || ((sessionStorage.s = 1), localStorage.setItem('tradoor:workspace', JSON.stringify(d)), Object.entries(prefs).forEach(([k, v]) => localStorage.setItem(`tradoor:${k}`, v))), [doc, more.prefs ?? {}]);
  const page = await context.newPage();
  const errors = [];
  page.on('pageerror', (e) => errors.push(e.message));
  await page.goto(BASE);
  await page.waitForSelector('.tabs .panelbody');
  await page.waitForTimeout(3500);
  const box = await page.locator('.chartcol .canvasbox').first().boundingBox({ timeout: 500 }).catch(() => null);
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
  check('menu: reset first, then paper orders, the chart’s settings last', /^Reset chart view/.test(rows[0]) && /^Buy limit at [\d,.]+\s+paper/.test(rows[1]) && /^Sell limit/.test(rows[2]) && /^Buy stop/.test(rows[3]) && /^Chart settings/.test(rows.at(-1)), rows.join(' | ').replaceAll('\n', ' '));
  check('menu: nothing picked as it opens', (await focus()) === 'Chart');
  await page.keyboard.press('ArrowDown');
  check('menu: Down goes to the first row', /^Reset chart view/.test(await focus()));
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
  // Enter only goes there: what it lands on (a chat's Mute, Turn on for this device) is not pressed.
  const sent = [];
  // Opening Notifications asks for a link code by itself.
  const heard = (r) => r.method() !== 'GET' && !/workspace|presence|telegram\/link$/.test(r.url()) && sent.push(`${r.method()} ${new URL(r.url()).pathname}`);
  page.on('request', heard);
  const pressed = [];
  for (const label of all.values()) {
    const words = label.replace(/\s+(Account|Notifications|Broker \(Dhan\)|Trading rules|General|Themes|Layouts|Export|Advanced)$/, '');
    await find.fill(words);
    await page.evaluate(() => (window.clicks = 0, window.hearing ??= (addEventListener('click', () => window.clicks++, true), 1)));
    await page.keyboard.down('Enter');
    await page.waitForTimeout(60);
    await page.keyboard.down('Enter');
    await page.keyboard.up('Enter');
    if (await page.evaluate(() => window.clicks)) pressed.push(words);
  }
  page.off('request', heard);
  check('settings: Enter in the search presses nothing and sends nothing', pressed.length === 0 && sent.length === 0, [...pressed, ...sent].join(' | '));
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

/**
 * Every question that stands before something is deleted, forgotten or replaced: nothing is done until it is answered;
 * the button that does nothing has the focus; Enter there, Escape, the cross and a press outside all do nothing; no
 * other key reaches the page; the other button does it, once.
 */
async function question(page, name, press, did, says) {
  const box = page.locator('.dialog.ask:not([data-leaving] *)');
  const asked = async () => {
    await press();
    await box.waitFor({ timeout: 5000 });
  };
  const before = await did();
  const same = async () => (await page.waitForTimeout(250), (await did()) === before && (await box.count()) === 0);
  await asked();
  const words = `${await box.locator('.title').innerText()} ${await box.locator('.ask-body').innerText()}`.trim();
  const safe = await page.evaluate(() => document.activeElement?.textContent?.trim());
  const nothing = (await did()) === before;
  await page.keyboard.press('Enter');
  const enter = await same();
  await asked();
  await page.keyboard.press('Escape');
  const escape = await same();
  await asked();
  await page.mouse.click(6, 700);
  const outside = await same();
  await asked();
  await page.keyboard.type('x5');
  const kept = (await box.count()) === 1 && (await page.locator('.dialog').count()) - (await page.locator('.dialog.ask').count()) <= 1 && (await page.locator('.dialog.ss, .dialog.jump').count()) === 0 && (await did()) === before;
  await box.locator('.x').click();
  const cross = await same();
  await asked();
  await box.locator('.ask-foot button').nth(1).click();
  await page.waitForTimeout(700);
  const after = await did();
  check(`asks: ${name}`, says.test(words) && safe === 'Cancel' && nothing && enter && escape && outside && kept && cross && after !== before, JSON.stringify({ words, safe, nothing, enter, escape, outside, kept, cross, done: after !== before }));
}

async function questions(browser) {
  // Every request but the reads, as sent.
  const sent = [];
  const count = (re) => async () => String(sent.filter((x) => re.test(x)).length);
  const watch = async (context) => {
    await context.route('**/api/**', (r) => {
      const [m, u] = [r.request().method(), new URL(r.request().url())];
      if (m === 'GET') return r.fallback();
      sent.push(`${m} ${u.pathname}${u.search}`);
      return /workspace|presence|push|link/.test(u.pathname) ? r.fallback() : r.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify({ deleted: 1, freed: 1e6 }) });
    });
  };
  const saved = (page, f) => page.evaluate((src) => String(new Function('w', `return ${src}`)(JSON.parse(localStorage.getItem('tradoor:workspace')))), f);

  const a = await open(browser, {}, { type: 'alerts' }, {}, watch);
  const row = (name) => async () => {
    await a.page.locator('.al-more .iconbtn').click();
    await a.page.locator('.al-more .menu:not([data-leaving]) button', { hasText: name }).click();
  };
  await question(a.page, 'every triggered alert deleted', row('Delete all triggered'), count(/^DELETE .*which=stopped/), /^Delete \d+ triggered alerts?\?/);
  await question(a.page, 'the alert log cleared', row('Clear log'), count(/^DELETE .*alerts.log/), /^Clear \d+ log entr/);
  await question(a.page, 'every alert deleted', row('Delete all alerts'), count(/^DELETE .*which=all/), /^Delete all \d+ alerts\?/);
  check('asks: one request each', sent.filter((x) => /^DELETE/.test(x)).length === 3, sent.join(' | '));
  await a.context.close();

  const lists = [{ id: 'one', name: 'Swing', items: ['#Metals', 'index:TATASTEEL_NS', '#Power', 'index:TATAPOWER_NS'] }, { id: 'two', name: 'Later', items: ['index:KAYNES_NS'] }];
  const w = await open(browser, {}, { type: 'watchlist', listId: 'one' }, { doc: { watch: { lists, flags: {}, names: {}, notes: {} } } }, watch);
  // The keys its right-click rows show do those rows.
  const rowMenu = async () => {
    await w.page.getByText('TATAPOWER', { exact: true }).first().click({ button: 'right' });
    await w.page.waitForSelector('.menu.at-point:not([data-leaving])', { timeout: 4000 });
  };
  await rowMenu();
  await w.page.keyboard.press('2');
  await w.page.waitForTimeout(300);
  check('watchlist menu: 2 flags the row', (await saved(w.page, 'Object.values(w.watch.flags).length')) === '1' && (await gone(w.page, '.menu')) === 0);
  await rowMenu();
  await w.page.keyboard.press('0');
  await w.page.waitForTimeout(300);
  check('watchlist menu: 0 takes the flag off', (await saved(w.page, 'Object.values(w.watch.flags).filter(Boolean).length')) === '0');
  await rowMenu();
  await w.page.keyboard.press('n');
  await w.page.waitForTimeout(400);
  const typed = await w.page.evaluate(() => !!document.activeElement?.closest('.wl-note, .notebox, .popover, .wl, .menu, .at-point') && /TEXTAREA|INPUT/.test(document.activeElement.tagName));
  check('watchlist menu: N is the note, not the symbol search', typed && (await w.page.locator('.dialog.ss').count()) === 0, await w.page.evaluate(() => document.activeElement?.outerHTML.slice(0, 200)));
  await w.page.keyboard.press('Escape');
  const items = () => saved(w.page, "w.watch.lists.map((l) => l.name + ':' + l.items.join()).join(' ')");
  await question(w.page, 'a section of a watchlist deleted', async () => {
    await w.page.locator('.wl-list', { hasText: 'Power' }).getByText('Power', { exact: true }).click({ button: 'right' });
    await w.page.locator('.menu.at-point:not([data-leaving]) button', { hasText: 'Remove section' }).click();
  }, items, /^Delete the section “Power” and its 1 symbols\? Their flags/);
  check('asks: that section and no other went', (await items()) === 'Swing:#Metals,index:TATASTEEL_NS Later:index:KAYNES_NS', await items());
  await question(w.page, 'a watchlist deleted', async () => {
    if (!(await w.page.locator('.wl-lists:not([data-leaving])').count())) await w.page.locator('.wl-listbtn').click();
    await w.page.locator('.wl-lists:not([data-leaving]) button', { hasText: /^Delete$/ }).click();
  }, items, /^Delete the list “Swing” and its 1 symbols\?/);
  check('asks: the other list stays', (await items()) === 'Later:index:KAYNES_NS', await items());
  check('questions: no page errors', [...a.errors, ...w.errors].length === 0, [...a.errors, ...w.errors].join(' | '));
  await w.context.close();

  const held = { holdings: JSON.stringify([{ instrument: 'KAYNES', qty: 25, avg: 5800 }]) };
  const h = await open(browser, {}, { type: 'holdings', source: 'csv' }, { prefs: held }, watch);
  await question(h.page, 'the holdings in this browser forgotten', () => h.page.locator('.hd [aria-label="Remove these holdings from this browser"]').click(), () => h.page.evaluate(() => String(localStorage.getItem('tradoor:holdings'))), /^Forget the holdings kept in this browser\?/);
  await h.context.close();
  const t = await open(browser, {}, { type: 'holdings', source: 'csv', view: 'gains' }, { prefs: held }, watch);
  await question(t.page, 'the tradebook forgotten', () => t.page.locator('.hd [aria-label="Delete your imported tradebook"]').click(), count(/^DELETE .*tradebook/), /^Forget all [\d,]+ trades of your tradebook\? You would have to import/);
  await t.context.close();

  // Settings: signed in, two ways in; the order book recordings; the rules auto-trading goes by; what is kept in the browser.
  const account = { telegram: true, discord: true, bot: 'a_bot', account: { name: 'Reader', since: 0, devices: 2, username: 'reader', via: 'telegram', keys: [{ provider: 'telegram', name: 'Reader', since: 0 }, { provider: 'discord', name: 'reader', since: 0 }] } };
  const s = await open(browser, {}, {}, { prefs: { session: '5'.repeat(64) } }, async (c, says) => {
    await says('/api/account', account);
    await says('/api/depth/recordings', { usage: { bytes: 4e8, files: 9, markets: 3, oldest: '20261201', newest: '20261218' }, retentionDays: 30 });
    await watch(c);
  });
  const { page } = s;
  const tab = async (name) => {
    if (!(await page.locator('.dialog.settings').count())) await page.locator('.item.icon[data-tip="Settings and colours"]').first().click();
    await page.locator('.settings .set-nav button', { hasText: name }).first().click();
    await page.waitForTimeout(500);
  };
  await tab('Broker');
  await question(page, 'the order book recordings deleted', () => page.locator('.settings button', { hasText: /^Delete/ }).last().click(), count(/^DELETE .*depth.recordings/), /^Delete every NSE order book recording on the server\? Replays/);
  await tab('Trading rules');
  const risk = page.locator('#tr-riskPct, .tr-row input[type=number]').first();
  await risk.fill('0.9');
  await question(page, 'the trading rules put back, and saved only by Save', () => page.locator('.settings button', { hasText: 'Reset to defaults' }).click(), () => risk.inputValue(), /^Put every rule back to the rulebook’s figures\? Your capital and today’s mode stay\. Nothing is saved until you press Save\./);
  check('asks: no trading rule was sent', !sent.some((x) => /trade.settings/.test(x)), sent.join(' | '));
  await tab('Account');
  await page.locator('.settings button', { hasText: 'Unlink' }).last().click();
  const ask = page.locator('.dialog.ask:not([data-leaving] *)');
  await ask.locator('.ask-foot button').nth(1).click();
  await page.waitForTimeout(300);
  const second = await ask.locator('.title').innerText();
  check('asks: unlinking asks twice, nothing sent between', /^Also stop alerts to this Discord\?/.test(second) && !sent.some((x) => /account.key/.test(x)), second);
  await page.keyboard.press('Escape');
  await page.waitForTimeout(400);
  check('asks: no to the second unlinks and leaves the alerts', sent.filter((x) => /account.key/.test(x)).join() === 'DELETE /api/account/key/discord', sent.join(' | '));
  await question(page, 'signed out everywhere', () => page.locator('.settings button', { hasText: /everywhere|every/i }).first().click(), count(/^(DELETE|POST) .*account.sessions?/), /^Sign out of every browser signed in to this account/);
  await s.context.close();

  const l = await open(browser, {}, {}, {}, watch);
  await question(l.page, 'another layout laid out', async () => {
    if (!(await l.page.locator('.layouts-menu:not([data-leaving])').count())) await l.page.locator('.topbar .layout-at button', { hasText: 'Layouts' }).click();
    await l.page.locator('.layouts-menu:not([data-leaving]) .lo-row', { hasText: 'Classic' }).click();
  }, () => saved(l.page, 'Object.keys(w.panels).length'), /^Lay the workspace out as Classic\? The layout in use is replaced/);
  await l.context.close();
}

async function noCrypto(browser) {
  const CRYPTO = { ...CATALOG, markets: { ...CATALOG.markets, 'binance-perp': [['BTCUSDT', 'BTC', 'USDT', 1, 9e9, 60000, 1, null, null, null]] } };
  for (const on of [true, false]) {
    const { context, page, errors } = await open(browser, {}, {}, {}, async (c, says) => {
      await says('/api/health', { ok: true, db: true, crypto: on });
      await says('/api/catalog', CRYPTO);
    });
    await page.keyboard.press('b');
    await page.waitForSelector('.dialog.ss .row');
    await page.keyboard.press('Backspace');
    await page.waitForTimeout(300);
    const text = (await page.locator('.dialog.ss').innerText()).replace(/\s+/g, ' ');
    const hint = await page.locator('.ss input.q').getAttribute('placeholder');
    check(`symbols: crypto ${on ? 'on, offered' : 'off, not offered'}`, /RELIANCE, Tata/.test(hint) && [/Crypto/, /Perp/, /Spot/, /tab perp\/spot/, /BTCUSDT/].every((re) => re.test(text) === on), text.slice(0, 260));
    await page.keyboard.type('btc');
    await page.waitForTimeout(300);
    check('symbols: and found by its name either way', /BTC/.test(await page.locator('.ss .row').first().innerText()) && errors.length === 0, errors.join(' | '));
    await context.close();
  }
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
const ONLY = args.includes('--only') ? args[args.indexOf('--only') + 1] : '';
for (const flow of [menus, pickers, settings, questions, noCrypto, still].filter((f) => f.name.includes(ONLY))) await flow(browser).catch((e) => check(`${flow.name}: ran`, false, e.message.split('\n')[0]));
await browser.close();
console.log(failed ? `\n${failed} failed` : '\nall passed');
process.exit(failed ? 1 : 0);
