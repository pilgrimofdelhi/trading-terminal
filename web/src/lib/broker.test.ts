/// <reference lib="deno.ns" />
/// <reference lib="dom" />
import { assert, assertEquals } from 'jsr:@std/assert@1';
import { backfillText, type Backfill, type Broker, cleanToken, etaText, feedText, hoursLeft, jwtExpiry, leftText, lightOf, needsToken, type NseSession, pasteOpen, tokenLine, renewText, saveError, sessionText, setToken, tokenProblem, untilText } from './broker.ts';

const H = 3_600_000;
// Monday 14 Dec 2026, 11:00 IST.
const NOW = Date.UTC(2026, 11, 14, 5, 30);

function jwt(expSec: number): string {
  const b64 = (s: string) => btoa(s).replace(/=+$/, '').replace(/\+/g, '-').replace(/\//g, '_');
  return `${b64('{"alg":"HS512","typ":"JWT"}')}.${b64(`{"iss":"dhan","exp":${expSec},"dhanClientId":"1100"}`)}.c2lnbmF0dXJlLXNpZ25hdHVyZQ`;
}

function dhan(over: Partial<Broker> = {}): Broker {
  return {
    id: 'dhan',
    name: 'Dhan',
    configured: true,
    token: { valid: true, expiresAt: NOW + 8 * H },
    tokenSource: 'saved',
    feed: { state: 'live', subscribed: 812 },
    live: true,
    subscribed: 812,
    wanted: 812,
    max: 1000,
    backfill: null,
    ...over,
  };
}

Deno.test('a pasted token is cleaned of spaces, quotes, line breaks and Bearer', () => {
  const t = jwt(NOW / 1000 + 3600);
  assertEquals(cleanToken(t), t);
  assertEquals(cleanToken(`  ${t}\n`), t);
  assertEquals(cleanToken(`"${t}"`), t);
  assertEquals(cleanToken(`'${t}',`), t);
  assertEquals(cleanToken(`Bearer ${t}`), t);
  assertEquals(cleanToken(`bearer   "${t}"`), t);
  assertEquals(cleanToken(`access-token: ${t}`), t);
  assertEquals(cleanToken(`${t.slice(0, 30)}\n${t.slice(30, 60)} \r\n${t.slice(60)}`), t);
  assertEquals(cleanToken('   '), '');
});

Deno.test('a cleaned token is checked before it is sent', () => {
  assertEquals(tokenProblem(''), 'Paste the token first.');
  assert(tokenProblem('hello world')?.includes('does not look like'));
  assert(tokenProblem('a.b.c')?.includes('does not look like'));
  const live = jwt(NOW / 1000 + 20 * 3600);
  assertEquals(jwtExpiry(live), NOW + 20 * H);
  assertEquals(tokenProblem(live, NOW), null);
  assert(tokenProblem(jwt(NOW / 1000 - 60), NOW)?.includes('already expired'));
  // A token whose expiry cannot be read is left to the server.
  const opaque = 'x'.repeat(30) + '.' + '!!!!' + '.' + 'y'.repeat(20);
  assertEquals(jwtExpiry(opaque), null);
  assertEquals(tokenProblem(opaque, NOW), null);
});

Deno.test('hours left and its words', () => {
  assertEquals(hoursLeft(NOW + 5 * H, NOW), 5);
  assertEquals(hoursLeft(null, NOW), null);
  assertEquals(hoursLeft(NOW - H, NOW), -1);
  assertEquals(leftText(5 * H + 59 * 60_000), '5h left');
  assertEquals(leftText(2 * H), '2h left');
  assertEquals(leftText(H + 20 * 60_000), '1h 20m left');
  assertEquals(leftText(45 * 60_000 + 30_000), '45 min left');
  assertEquals(leftText(20_000), '1 min left');
  assertEquals(leftText(0), 'expired');
  assertEquals(leftText(-H), 'expired');
});

Deno.test('the token line names its expiry in the reader’s zone', () => {
  // 15 Dec 2026 14:11 UTC = 19:41 IST.
  const at = Date.UTC(2026, 11, 15, 14, 11);
  const now = at - 5 * H - 10 * 60_000;
  assertEquals(untilText({ valid: true, expiresAt: at }, now, 330), 'valid until 15 Dec 19:41 · 5h left');
  assertEquals(untilText({ valid: true, expiresAt: at }, now, 0), 'valid until 15 Dec 14:11 · 5h left');
  assertEquals(untilText({ valid: true, expiresAt: at }, at + 1, 330), 'expired 15 Dec 19:41');
  assertEquals(untilText({ valid: false, expiresAt: at }, now, 330), 'expired 15 Dec 19:41');
  assertEquals(untilText({ valid: false, expiresAt: null }, now, 330), 'no token yet');
  assertEquals(untilText({ valid: true, expiresAt: null }, now, 330), 'valid (expiry not known)');
});

Deno.test('the dot: live, connecting, idle, down, expired, and hidden with no broker', () => {
  assertEquals(lightOf(null, NOW), null);
  assertEquals(lightOf({ id: 'dhan', name: 'Dhan', configured: false }, NOW), null);

  const live = lightOf(dhan(), NOW)!;
  assertEquals([live.tone, live.label, live.remind], ['bull', 'Dhan live', false]);
  assert(live.tip.includes('812 stocks') && live.tip.includes('1,000'), live.tip);

  const connecting = lightOf(dhan({ feed: { state: 'connecting' } }), NOW)!;
  assertEquals([connecting.tone, connecting.label], ['warn', 'Dhan connecting']);
  assertEquals(lightOf(dhan({ feed: null }), NOW)!.label, 'Dhan connecting');

  const idle = lightOf(dhan({ feed: { state: 'idle' } }), NOW)!;
  assertEquals([idle.tone, idle.label, idle.note], ['warn', 'Dhan idle', 'market closed']);

  const down = lightOf(dhan({ feed: { state: 'down', reason: 'socket closed', retryInMs: 4500 } }), NOW)!;
  assertEquals([down.tone, down.label], ['bear', 'Dhan down: socket closed']);
  assert(down.tip.includes('5 s'), down.tip);

  for (const b of [dhan({ token: { valid: false, expiresAt: NOW - H } }), dhan({ token: { valid: true, expiresAt: NOW - 1 } }), dhan({ feed: { state: 'authExpired' } })]) {
    const l = lightOf(b, NOW)!;
    assertEquals([l.tone, l.label, l.remind], ['bear', 'Dhan token expired', true]);
  }
  assertEquals(lightOf(dhan({ token: { valid: false, expiresAt: null }, tokenSource: 'none', feed: null }), NOW)!.label, 'Dhan needs a token');
});

Deno.test('the reminder shows under two hours left, and on an expired token', () => {
  assertEquals(needsToken(dhan({ token: { valid: true, expiresAt: NOW + 2 * H + 1 } }), NOW), false);
  assertEquals(needsToken(dhan({ token: { valid: true, expiresAt: NOW + 2 * H - 1 } }), NOW), true);
  assertEquals(needsToken(dhan({ token: { valid: false, expiresAt: null } }), NOW), true);
  assertEquals(needsToken({ id: 'dhan', name: 'Dhan', configured: false }, NOW), false);
  const l = lightOf(dhan({ token: { valid: true, expiresAt: NOW + 90 * 60_000 } }), NOW)!;
  assertEquals([l.tone, l.remind], ['bull', true]);
  assert(l.tip.includes('1h 30m left'), l.tip);
});

Deno.test('anyone but the owner sees the feed alone, never a token nudge', () => {
  const pub: Broker = { id: 'dhan', name: 'Dhan', configured: true, owner: false, caps: { liveTicks: true }, feed: { state: 'live' }, live: true };
  assertEquals(needsToken(pub, NOW), false);
  const l = lightOf(pub, NOW)!;
  assertEquals([l.tone, l.label, l.remind], ['bull', 'Dhan live', false]);
  assertEquals(lightOf({ ...pub, feed: { state: 'idle' } }, NOW)!.label, 'Dhan idle');
  const refused = lightOf({ ...pub, feed: { state: 'authExpired' } }, NOW)!;
  assertEquals([refused.tone, refused.remind], ['bear', false]);
  assert(refused.tip.includes('owner'), refused.tip);
});

Deno.test('the feed line', () => {
  assertEquals(feedText(dhan()), 'Live · 812 stocks streaming (up to 1,000)');
  assertEquals(feedText(dhan({ feed: null })), 'Starting…');
  assertEquals(feedText(dhan({ feed: { state: 'down', reason: 'DNS', retryInMs: 10_000 } })), 'Down: DNS · retrying in 10 s');
  assert(feedText(dhan({ feed: { state: 'authExpired' } })).includes('Paste a new one'));
});

function nse(over: Partial<NseSession>): NseSession {
  return { state: 'open', phase: 'open', date: '2026-12-14', ist: '11:00', tradingDay: true, openMs: Date.UTC(2026, 11, 14, 3, 45), closeMs: Date.UTC(2026, 11, 14, 10, 0), nextOpenMs: null, nextCloseMs: null, next: '', ...over };
}

Deno.test('the market line, in Mumbai’s time', () => {
  assertEquals(sessionText(null, NOW), '…');
  assertEquals(sessionText(nse({}), NOW), 'Market open · closes 15:30');
  assertEquals(sessionText(nse({ state: 'pre-open' }), NOW), 'Pre-open · opens 09:15');
  // Monday 16:00 IST: closed, opens Tuesday.
  const evening = Date.UTC(2026, 11, 14, 10, 30);
  const tue = Date.UTC(2026, 11, 15, 3, 45);
  assertEquals(sessionText(nse({ state: 'closed', nextOpenMs: tue }), evening), 'Closed · opens Tue 09:15 (in 17h 15m)');
  // Before the open, the same day.
  const early = Date.UTC(2026, 11, 14, 2, 0);
  assertEquals(sessionText(nse({ state: 'closed', nextOpenMs: Date.UTC(2026, 11, 14, 3, 45) }), early), 'Closed · opens today 09:15 (in 1h 45m)');
  const xmas = Date.UTC(2026, 11, 25, 6, 0);
  assertEquals(sessionText(nse({ state: 'closed', holiday: 'Christmas', nextOpenMs: Date.UTC(2026, 11, 28, 3, 45) }), xmas), 'Closed (Christmas) · opens Mon 09:15 (in 2d 21h)');
});

function fill(over: Partial<Backfill>): Backfill {
  return { running: false, phase: 'idle', done: 0, total: 0, current: null, errors: 0, skipped: 0, queued: 0, lastRun: null, nextRun: null, etaSec: null, ...over };
}

Deno.test('the history download: progress, waiting, and up to date', () => {
  assertEquals(backfillText(null), null);
  assertEquals(backfillText(fill({ running: true, phase: 'running', done: 312, total: 1540, etaSec: 1500 })), { text: 'Downloading intraday history · 312/1,540 · ~25 min left', part: 312 / 1540 });
  assertEquals(backfillText(fill({ running: true, phase: 'running', done: 45210, total: 110000, etaSec: 9 * 3600, stage: '5m', year: 2019 }))!.text, 'Downloading full history: 5-min 2019 · 45,210/110,000 · ~9h 00m left');
  assertEquals(backfillText(fill({ running: true, phase: 'running', done: 12, total: 3000, stage: 'daily', etaSec: null }))!.text, 'Downloading full history: daily bars before 2018 · 12/3,000');
  assert(backfillText(fill({ phase: 'daily-limit' }))!.text.includes('used up'));
  assertEquals(backfillText(fill({ running: true, phase: 'running', done: 0, total: 0 })), { text: 'Downloading intraday history', part: null });
  assertEquals(backfillText(fill({})), { text: 'History up to date', part: null });
  assertEquals(backfillText(fill({ queued: 2 }))!.text, 'History up to date · 2 charts waiting');
  assert(backfillText(fill({ phase: 'waiting-for-token' }))!.text.includes('waiting for a new token'));
  // 17:42 IST = 12:12 UTC.
  const at = (h: number, m: number) => Date.UTC(2026, 11, 14, h, m);
  assertEquals(backfillText(fill({ phase: 'waiting-for-day', nextCheck: at(12, 12), checkEveryMin: 5, nextRun: at(13, 0) }))!.text, "History download: waiting for Dhan to publish the last session's bars — checking every 5 minutes (next check 17:42)");
  assertEquals(backfillText(fill({ phase: 'waiting-for-day', nextRun: at(13, 0) }))!.text, "History download: waiting for Dhan to publish the last session's bars — trying again at 18:30");
  assert(!backfillText(fill({ phase: 'waiting-for-day' }))!.text.includes('in an hour'));
  assert(backfillText(fill({ phase: 'market-hours' }))!.text.includes('after the market closes'));
  assertEquals(backfillText(fill({ phase: 'failing', lastError: 'broker error 400 DH-910: Something went wrong' }))!.text, 'History download paused: Dhan refuses requests (400 DH-910: Something went wrong), trying again in 15 min');
  assertEquals(backfillText(fill({ resting: 12 }))!.text, 'History download: 12 markets to ask again later');
  assertEquals(etaText(30), 'under a minute left');
  assertEquals(etaText(4200), '~1h 10m left');
});

Deno.test('a refused save is said plainly', () => {
  assert(saveError(401, 'sign in to set a broker\'s token').startsWith('Sign in first'));
  assert(saveError(400, 'token expired').includes('already expired'));
  assert(saveError(0, '').includes('not reachable'));
  assert(saveError(404, '').includes('.env'));
  assert(saveError(403, 'only this server\'s owner may set a broker\'s token').includes('owner'));
});

Deno.test('setToken sends the cleaned token to the server alone, and keeps it nowhere', async () => {
  const token = jwt(Math.floor(Date.now() / 1000) + 20 * 3600);
  const calls: { url: string; method: string; body: unknown; headers: Record<string, string> }[] = [];
  const real = globalThis.fetch;
  let answer = new Response(JSON.stringify({ valid: true, expiresAt: 1797300000000 }), { status: 200 });
  globalThis.fetch = ((url: string, init?: RequestInit) => {
    calls.push({ url: String(url), method: init?.method ?? 'GET', body: init?.body, headers: (init?.headers ?? {}) as Record<string, string> });
    if (init?.method === 'PUT') return Promise.resolve(answer);
    return Promise.resolve(new Response(JSON.stringify({ brokers: [] }), { status: 200 }));
  }) as typeof fetch;
  try {
    const ok = await setToken(`Bearer "${token}"\n`);
    assertEquals(ok, { ok: true, expiresAt: 1797300000000 });
    const put = calls.find((c) => c.method === 'PUT')!;
    assertEquals([put.url, put.body, put.headers['content-type']], ['/api/broker/dhan/token', token, 'text/plain']);
    assert('x-tradoor-session' in put.headers || 'x-tradoor-owner' in put.headers);
    // Nothing of it in the browser's storage.
    for (let i = 0; i < localStorage.length; i++) assert(!localStorage.getItem(localStorage.key(i)!)?.includes(token.slice(-20)));

    answer = new Response(JSON.stringify({ error: 'sign in to set a broker\'s token' }), { status: 401 });
    const out = await setToken(token);
    assert(!out.ok && out.message.startsWith('Sign in first'));

    // Junk never leaves the page.
    const before = calls.length;
    const junk = await setToken('not a token');
    assert(!junk.ok && junk.message.includes('does not look like'));
    assertEquals(calls.length, before);
  } finally {
    globalThis.fetch = real;
  }
});

Deno.test('the renewal line says on, renewed, or failed, in plain words', () => {
  const IST = 330;
  // Renewed at 18:40 IST today (13:10 UTC); now 19:00 IST.
  const now = Date.UTC(2026, 11, 14, 13, 30);
  const ok = Date.UTC(2026, 11, 14, 13, 10);
  const base = { enabled: true, lastAttempt: ok, lastOk: ok, lastError: null, nextAttempt: ok + 21 * H };
  assertEquals(renewText(base, now, IST), { text: 'Auto-renew: on · renewed today 18:40', failed: false });
  assertEquals(renewText({ ...base, lastOk: ok - 24 * H }, now, IST)?.text, 'Auto-renew: on · renewed 13 Dec 18:40');
  assertEquals(renewText({ ...base, lastError: 'Dhan refused to renew this token', nextAttempt: null }, now, IST), { text: 'Auto-renew failed: Dhan refused to renew this token — paste a new token', failed: true });
  // Not yet renewed: when it will be.
  assertEquals(renewText({ ...base, lastAttempt: null, lastOk: null, nextAttempt: now + 2 * H }, now, IST)?.text, 'Auto-renew: on · renews today 21:00');
  assertEquals(renewText({ ...base, lastOk: null, nextAttempt: null }, now, IST)?.text, 'Auto-renew: on');
  assertEquals(renewText({ ...base, enabled: false }, now, IST), { text: 'Auto-renew: off · paste a new token each day', failed: false });
  // A server that does not renew says nothing of it.
  assertEquals(renewText(undefined, now, IST), null);
  assertEquals(renewText(dhan().renew, now, IST), null);
});

Deno.test('the token says whether Dhan takes it, and the paste box opens only when needed', () => {
  const exp = NOW + 20 * H;
  const t = { valid: true, expiresAt: exp };
  const ok = dhan({ token: t, tokenCheck: { state: 'ok', at: NOW - 2 * 60_000, error: null } });
  assertEquals(tokenLine(ok, NOW, 330), { tone: 'bull', text: 'Token ✓ working · valid until 15 Dec 07:00 · 20h left (checked 2 min ago)' });
  assertEquals(pasteOpen(ok, NOW), false, 'behind Replace token');
  const checking = dhan({ token: t, tokenCheck: { state: 'checking', at: null, error: null } });
  assertEquals(tokenLine(checking, NOW, 330).text, 'Token saved, checking with Dhan… · valid until 15 Dec 07:00 · 20h left');
  assertEquals(tokenLine(dhan({ token: t, tokenCheck: { state: 'checking', at: null, error: 'Dhan could not be reached' } }), NOW, 330).tone, 'warn');
  const rejected = dhan({ token: t, tokenCheck: { state: 'rejected', at: NOW, error: 'Dhan rejected this token (Invalid Token)' } });
  assertEquals(tokenLine(rejected, NOW, 330), { tone: 'bear', text: 'Dhan rejected this token (Invalid Token): paste a new one' });
  assertEquals(pasteOpen(rejected, NOW), true);
  assertEquals(lightOf(rejected, NOW)!.label, 'Dhan token rejected');
  assertEquals(tokenLine(dhan({ token: { valid: false, expiresAt: null }, tokenCheck: { state: 'none', at: null, error: null } }), NOW, 330).text, 'No token: paste one below');
  assertEquals(pasteOpen(dhan({ token: { valid: false, expiresAt: null } }), NOW), true);
  // The feed refused an older token; Dhan takes the one pasted since: working, not "expired".
  const pasted = dhan({ token: t, feed: { state: 'authExpired' }, tokenCheck: { state: 'ok', at: NOW, error: null } });
  assertEquals(lightOf(pasted, NOW)!.label === 'Dhan token expired', false);
  assertEquals(pasteOpen(pasted, NOW), false);
  // Running out soon: open again, the line amber.
  const soon = dhan({ token: { valid: true, expiresAt: NOW + H }, tokenCheck: { state: 'ok', at: NOW, error: null } });
  assertEquals([tokenLine(soon, NOW, 330).tone, pasteOpen(soon, NOW)], ['warn', true]);
});
