// Screenshots of the Trade Plan and Trade Journal panels during a replay
// (docs/phase-c/replay.md), the browser's clock set to the replay's.
//
//   node scripts/replay/shots.mjs BASE_URL OUT_DIR NAME VIRTUAL_MS [plan|ticket|journal|journal-detail[:TEXT]|journal-tab:NAME]
//
// `journal-detail:TEXT` opens the first trade whose row has TEXT (default
// MIS→MTF); `journal-tab:NAME` picks a breakdown tab (Calendar, Product, Rules…).
//
// Needs Playwright (global `playwright` with Chrome). Signs in as local
// mode's owner from this machine, as a browser here would.
import { createRequire } from 'node:module';
import { execSync } from 'node:child_process';

const require = createRequire(import.meta.url);
let playwright;
try {
  playwright = require('playwright');
} catch {
  const root = execSync('npm root -g').toString().trim();
  playwright = require(`${root}/playwright`);
}

const [base, out, name, virt, what = 'plan'] = process.argv.slice(2);
const browser = await playwright.chromium.launch({ channel: 'chrome', headless: true });
try {
  const page = await browser.newPage({ viewport: { width: 1600, height: 1000 } });
  await page.clock.setFixedTime(new Date(Number(virt)));
  await page.goto(base, { waitUntil: 'domcontentloaded' });
  await page.waitForTimeout(2500);
  const open = async (label) => {
    const btn = page.locator('button.tsb-btn', { hasText: label }).first();
    await btn.click();
    await page.waitForTimeout(2500);
  };
  if (what === 'plan' || what === 'ticket') {
    await open('Plan');
  } else {
    await open('Journal');
    if (what.startsWith('journal-detail')) {
      const text = what.split(':')[1] || 'MIS→MTF';
      const row = page.locator('tr.pick', { hasText: text }).first();
      if (await row.count()) {
        await row.click();
        await page.waitForTimeout(2500);
      }
    } else if (what.startsWith('journal-tab:')) {
      const name = what.slice('journal-tab:'.length);
      const tab = page.getByRole('tab', { name, exact: true }).first();
      if (await tab.count()) {
        await tab.scrollIntoViewIfNeeded();
        await tab.click();
        await page.waitForTimeout(1500);
      }
    }
  }
  await page.screenshot({ path: `${out}/${name}.png` });
  console.log(`${out}/${name}.png`);
} finally {
  await browser.close();
}
