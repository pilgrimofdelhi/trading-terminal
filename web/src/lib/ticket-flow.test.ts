/// <reference lib="deno.ns" />
/// <reference lib="dom" />
import { assert, assertEquals } from 'jsr:@std/assert@1';
import { instrumentOf, orderOf, orderProblems, ticketLines } from './order-model.ts';
import { ruleStop } from './trade.ts';
import { clampToWindow, FIELD_ORDER, goLabel, keyAction, openTicket, parseLevel, problemField, problemsByField, reviewTag, rewardOf, rTarget, ruleStopOf, sizeOf, stepValue } from './ticket-flow.ts';

const RULES = { minStopPct: 1, atrStopMult: 0.5 };
const M = 'index:RELIANCE_NS';

Deno.test('fields run as a trader decides: side, type, entry, stop, quantity, target', () => {
  const at = (f: (typeof FIELD_ORDER)[number]) => FIELD_ORDER.indexOf(f);
  assert(at('side') < at('type') && at('type') < at('price') && at('price') < at('stopLoss') && at('stopLoss') < at('qty') && at('qty') < at('target'), FIELD_ORDER.join());
  assert(at('trigger') < at('price'), 'a stop-limit’s trigger before its limit');
  assert(at('target') < at('advanced') && at('advanced') < at('general'));
});

Deno.test('the rulebook’s stop: the farthest of the closest %, ½ ATR and today’s low', () => {
  // 1% = 990, ½ × 30 ATR = 985, today's low 992: the ATR is farthest.
  assertEquals(ruleStopOf('buy', 1000, RULES, 992, 30), { price: 985, by: 'atr' });
  // Today's low lower still.
  assertEquals(ruleStopOf('buy', 1000, RULES, 970.03, 30), { price: 970, by: 'dayLow' });
  // Neither known: the closest %.
  assertEquals(ruleStopOf('buy', 1000, RULES, null, null), { price: 990, by: 'pct' });
  // A day low above the entry (the price fell under it) is no stop.
  assertEquals(ruleStopOf('buy', 1000, RULES, 1010, null)?.by, 'pct');
  // A sell's stop above it.
  assertEquals(ruleStopOf('sell', 1000, RULES, null, 30), { price: 1015, by: 'atr' });
  assertEquals(ruleStopOf('buy', null, RULES, null, null), null);
  // As trade.ts ruleStop, which the automatic tickets use.
  for (const [e, low, atr] of [[1531.15, 1490, 42], [250.4, null, 3.1], [88.05, 87, null]] as const) assertEquals(ruleStopOf('buy', e, RULES, low, atr, 0.05)?.price, ruleStop(RULES, e, low, atr, 0.05), `${e}`);
});

Deno.test('the ticket opens with the rule stop, its target off at 2R', () => {
  const { t, stopBy } = openTicket({ side: 'buy' }, 1000, 0.05, RULES, { dayLow: 975, atrDaily: 20 }, 1);
  assertEquals([t.type, t.price, t.product, t.stopOn, t.stopLoss, stopBy, t.targetOn, t.target], ['limit', 1000, 'intraday', true, 975, 'dayLow', false, 1050]);
  // Only what is on goes on the chart and in the order.
  assertEquals(ticketLines(t, 1000).map((l) => l.field), ['price', 'stopLoss']);
  assertEquals(orderOf(t, instrumentOf(M)).bracket, { stopLoss: 975 });
  // Without the rules or the day: 1% under.
  assertEquals(openTicket({ side: 'buy' }, 1000, 0.05, null, null, 1).t.stopLoss, 990);
  // A sell (closing what is held): no stop, no target.
  const s = openTicket({ side: 'sell' }, 1000, 0.05, RULES, null, 1);
  assertEquals([s.t.stopOn, s.t.targetOn, s.stopBy, s.t.product], [false, false, null, 'delivery']);
  // From the chart's menu: a buy stop at a price, its stop from that entry.
  assertEquals(openTicket({ side: 'buy', type: 'stop', price: 1010 }, 1000, 0.05, RULES, null, 1).t.stopLoss, 999.9);
});

Deno.test('targets at R multiples', () => {
  assertEquals(rTarget('buy', 100, 98, 2), 104);
  assertEquals(rTarget('buy', 100, 98, 1.5), 103);
  assertEquals(rTarget('sell', 100, 102, 3), 94);
  assertEquals(rTarget('buy', 100, 101, 2), null, 'a stop on the wrong side');
});

Deno.test('size: % of capital or ₹ at risk to shares, capped by the largest position; shares as typed', () => {
  const o = { side: 'buy' as const, entry: 100, stop: 98, capital: 10_00_000, maxNotionalPct: 50 };
  assertEquals(sizeOf('pct', 0.5, o), { qty: 2500, riskRs: 5000, capped: false, full: 2500 });
  assertEquals(sizeOf('rs', 3000, o), { qty: 1500, riskRs: 3000, capped: false, full: 1500 });
  assertEquals(sizeOf('qty', 120, o), { qty: 120, riskRs: 240, capped: false, full: 120 });
  const capped = sizeOf('pct', 0.5, { ...o, stop: 99.9 });
  assertEquals([capped.qty, Math.round(capped.riskRs!), capped.capped], [5000, 500, true]);
  assertEquals(sizeOf('pct', 0.5, { ...o, stop: 101 }).qty, 0, 'a stop above a buy sizes nothing');
  assertEquals(sizeOf('qty', 7, { ...o, stop: null }), { qty: 7, riskRs: null, capped: false, full: 7 });
});

Deno.test('typing a stop or a target: a price, a percent, R multiples', () => {
  const o = { entry: 1000, below: true, tick: 0.05 };
  assertEquals(parseLevel('1,512.33', o), 1512.35);
  assertEquals(parseLevel('1.5%', o), 985);
  assertEquals(parseLevel('2%', { ...o, below: false }), 1020);
  assertEquals(parseLevel('2R', { ...o, below: false, risk: 15 }), 1030);
  assertEquals(parseLevel('2r', { ...o, below: false }), null, 'R needs a stop');
  assertEquals(parseLevel('abc', o), null);
  assertEquals(parseLevel('', o), null);
});

Deno.test('keys: Enter reviews then places, Esc steps back then closes, arrows step', () => {
  assertEquals(keyAction({ key: 'Enter' }, 'edit'), { do: 'review' });
  assertEquals(keyAction({ key: 'Enter' }, 'review'), { do: 'place' });
  assertEquals(keyAction({ key: 'Enter', inButton: true }, 'edit'), null, 'a button’s Enter is its own');
  assertEquals(keyAction({ key: 'Escape' }, 'review'), { do: 'back' });
  assertEquals(keyAction({ key: 'Escape' }, 'edit'), { do: 'close' });
  assertEquals(keyAction({ key: 'ArrowUp', numeric: true }, 'edit'), { do: 'step', by: 1 });
  assertEquals(keyAction({ key: 'ArrowDown', numeric: true, shift: true }, 'edit'), { do: 'step', by: -10 });
  assertEquals(keyAction({ key: 'ArrowUp' }, 'edit'), null, 'not in a number box');
  assertEquals(keyAction({ key: 'ArrowUp', numeric: true }, 'review'), null);
  assertEquals(keyAction({ key: 'Enter', ctrl: true }, 'edit'), null);
  assertEquals([stepValue(1531.15, 1, 0.05), stepValue(1531.15, -10, 0.05), stepValue(0.05, -1, 0.05), stepValue(3, -5, 1, true), stepValue(0.5, 1, 0.05)], [1531.2, 1530.65, null, 0, 0.55]);
});

Deno.test('each problem under its own field, in the fields’ order', () => {
  const words: [string, string][] = [
    ['Quantity must be a whole number, at least 1', 'qty'],
    ['Enter a limit price', 'price'],
    ['Price must be a multiple of the tick (0.05)', 'price'],
    ['Trigger is outside today’s circuit (900 – 1100)', 'trigger'],
    ['A buy stop triggers above the last price: use a limit below it', 'trigger'],
    ['A buy stop-limit’s price must be at or above its trigger', 'price'],
    ['The stop-loss must be below the entry', 'stopLoss'],
    ['A stop-loss is required for an intraday or MTF buy', 'stopLoss'],
    ['The target must be above the entry', 'target'],
    ['Not on the MTF list: buy it as Delivery or Intraday', 'product'],
    ['A delivery buy is unmanaged on paper: a stop-loss or target needs Intraday or MTF', 'product'],
    ['IOC is for market and limit orders', 'validity'],
    ['Disclosed quantity must be at least 30% of the order’s', 'advanced'],
    ['After-market orders are placed outside market hours', 'advanced'],
    ['The tag must be at most 20 letters, digits, - or _', 'advanced'],
    ['Live orders arrive with the cloud server (Phase E): Dhan’s order APIs need a whitelisted static IP.', 'general'],
  ];
  for (const [p, f] of words) assertEquals(problemField(p), f, p);
  // A real order's problems: a stop above the entry, no quantity.
  const { t } = openTicket({ side: 'buy' }, 1000, 0.05, RULES, null, 1);
  const got = problemsByField(orderProblems(orderOf({ ...t, stopLoss: 1010, qty: null }, instrumentOf(M)), { last: 1000, mtf: false, open: true }));
  assertEquals(got.first, 'stopLoss');
  assertEquals(Object.keys(got.by).sort(), ['qty', 'stopLoss']);
});

Deno.test('the place button says the whole order', () => {
  const t = { side: 'buy' as const, qty: 120, type: 'limit' as const, price: 1283.7, trigger: null, broker: 'paper' as const };
  assertEquals(goLabel(t, 'RELIANCE'), 'Buy 120 RELIANCE · ₹1,283.70 limit');
  assertEquals(goLabel({ ...t, side: 'sell', type: 'market' }, 'RELIANCE'), 'Sell 120 RELIANCE · market');
  assertEquals(goLabel({ ...t, type: 'stop', trigger: 1280 }, 'RELIANCE'), 'Buy 120 RELIANCE · stop ₹1,280.00');
  assertEquals(goLabel({ ...t, type: 'stopLimit', trigger: 1280, price: 1281.3 }, 'RELIANCE'), 'Buy 120 RELIANCE · stop ₹1,280.00 → ₹1,281.30');
  assertEquals(goLabel({ ...t, broker: 'dhan' }, 'RELIANCE'), 'Dhan: live orders arrive in Phase E');
});

Deno.test('a dragged ticket stays in the window', () => {
  const win = { width: 1024, height: 700 };
  assertEquals(clampToWindow({ x: 400.4, y: 120.6 }, 300, 150, win), { x: 400, y: 121 });
  assertEquals(clampToWindow({ x: -50, y: -10 }, 300, 150, win), { x: 0, y: 0 });
  assertEquals(clampToWindow({ x: 900, y: 690 }, 300, 150, win), { x: 724, y: 550 });
  // A window narrower than the ticket: its left edge at 0.
  assertEquals(clampToWindow({ x: 100, y: 0 }, 300, 150, { width: 250, height: 700 }), { x: 0, y: 0 });
});

Deno.test('the target’s reward: the whole quantity at the target, and its R', () => {
  // A buy: 72 shares from 2,582.50, stop 2,513.50 (69/sh), target 2,789.50 (207/sh = 3R).
  assertEquals(rewardOf('buy', 2582.5, 2513.5, 2789.5, 72), { rs: 14904, r: 3 });
  // A sell mirrors it.
  assertEquals(rewardOf('sell', 100, 102, 94, 10), { rs: 60, r: 3 });
  // No stop: rupees without an R.
  assertEquals(rewardOf('buy', 100, null, 110, 5), { rs: 50, r: null });
  // No target, no quantity, or a target on the wrong side: nothing.
  assertEquals(rewardOf('buy', 100, 95, null, 5), null);
  assertEquals(rewardOf('buy', 100, 95, 110, 0), null);
  assertEquals(rewardOf('buy', 100, 95, 98, 5), null);
});

Deno.test('one tag per order reviewed: the same order keeps it, a changed one gets a new one (audit)', () => {
  let n = 0;
  const fresh = () => `st-new${++n}`;
  const a = reviewTag(null, '{"qty":10}', 'st-ticket', fresh);
  assertEquals(a, { key: '{"qty":10}', tag: 'st-ticket' });
  assertEquals(reviewTag(a, '{"qty":10}', 'st-ticket', fresh), a);
  const b = reviewTag(a, '{"qty":12}', 'st-ticket', fresh);
  assertEquals(b, { key: '{"qty":12}', tag: 'st-new1' });
  // Back to the first order: a new tag still (the first may have been placed under the old one).
  assertEquals(reviewTag(b, '{"qty":10}', 'st-new1', fresh).tag, 'st-new2');
});

Deno.test('a send with no answer keeps its tag for the next order, changed or not: placed already, the server answers that one (sanity)', () => {
  let n = 0;
  const fresh = () => `st-new${++n}`;
  const a = reviewTag(null, '{"qty":10,"stop":95}', 'st-ticket', fresh);
  // Timed out; back to edit, the stop followed the price: still the same tag, so the server cannot place it twice.
  const b = reviewTag(a, '{"qty":10,"stop":96}', 'st-ticket', fresh, true);
  assertEquals(b, { key: '{"qty":10,"stop":96}', tag: 'st-ticket' });
  // Once answered, a change gets a new tag again.
  assertEquals(reviewTag(b, '{"qty":11,"stop":96}', 'st-ticket', fresh).tag, 'st-new1');
});
