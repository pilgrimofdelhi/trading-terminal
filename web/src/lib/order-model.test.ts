/// <reference lib="deno.ns" />
/// <reference lib="dom" />
import { assert, assertEquals, assertStringIncludes } from 'jsr:@std/assert@1';
import {
  bookLines,
  CAPS,
  chargesOf,
  entryOf,
  freshTicket,
  instrumentOf,
  isPaperTradable,
  levelAt,
  marginOf,
  newTag,
  onTick,
  orderOf,
  orderProblems,
  qtyForRisk,
  riskReward,
  summary,
  ticketLines,
  type TicketOrder,
  type TicketState,
  toPaper,
  withLine,
  withType,
} from './order-model.ts';
import { parseEntries, parseInstrument, parseOrders, parsePositions, type Position, type WorkingOrder } from './trade.ts';
import { problemField } from './ticket-flow.ts';

const M = 'index:RELIANCE_NS';
const now = { last: 1415, lower: 1273.5, upper: 1556.5, mtf: true, open: true };

const ticket = (patch: Partial<TicketState> = {}): TicketState => ({ ...freshTicket({ side: 'buy', type: 'limit', price: 1412.5 }, 1415, 0.05, 1, 0), qty: 10, tag: 'st-test', ...patch });

const order = (patch: Partial<TicketOrder> = {}): TicketOrder => ({ ...orderOf(ticket(), instrumentOf(M)), ...patch });

Deno.test('only NSE stocks are tradable on paper: not indices, BSE, futures, crypto or ratios', () => {
  for (const m of [M, 'index:M&M_NS', 'index:BAJAJ-AUTO_NS']) assert(isPaperTradable(m), m);
  for (const m of ['index:NIFTY_50_NSEI', 'index:SENSEX', 'index:RELIANCE_BO', 'index:NIFTY_FUT_NSEI', 'binance:BTCUSDT', 'hyperliquid-perp:BTC', 'index:A_NS/index:B_NS']) assert(!isPaperTradable(m), m);
});

Deno.test('a fresh buy ticket: a limit at the price, Intraday, a stop-loss the rules’ way and a 2R target, a tag of its own', () => {
  const t = freshTicket({ side: 'buy' }, 1415.03, 0.05, 1, 1_765_000_000_000);
  assertEquals([t.type, t.price, t.product, t.stopOn, t.stopLoss, t.targetOn, t.target], ['limit', 1415.05, 'intraday', true, 1400.85, true, 1443.4]);
  assert(/^st-[0-9a-z]{12,}$/.test(t.tag), t.tag);
  // A sell (closing what is held): delivery, no bracket.
  const s = freshTicket({ side: 'sell', type: 'stop', price: 1390 }, 1415, 0.05);
  assertEquals([s.type, s.trigger, s.price, s.product, s.stopOn, s.targetOn], ['stop', 1390, null, 'delivery', false, false]);
  // A stop-limit buys a little above its trigger.
  const sl = freshTicket({ side: 'buy', type: 'stopLimit', price: 1420 }, 1415, 0.05);
  assertEquals([sl.trigger, sl.price], [1420, 1421.45]);
  assert(newTag(1, 0.5) !== newTag(1, 0.25));
});

Deno.test('ticks: nearest, up and down, two decimals', () => {
  assertEquals([onTick(1412.52), onTick(1412.52, 0.05, 'up'), onTick(1412.52, 0.05, 'down'), onTick(99.991, 0.01), onTick(1412.55, 0.1, 'down')], [1412.5, 1412.55, 1412.5, 99.99, 1412.5]);
  assertEquals([levelAt(1000, 1, true), levelAt(1000, 2, false)], [990, 1020]);
});

Deno.test('the ticket maps to the paper broker’s body', () => {
  assertEquals(toPaper(order()), { market: M, side: 'buy', qty: 10, kind: 'limit', product: 'intraday', price: 1412.5, stop: 1398.35, target: 1440.75, tag: 'st-test' });
  const o: TicketOrder = { ...order(), type: 'stopLimit', trigger: 1420, price: 1421, product: 'mtf', validity: 'day', disclosedQty: 5 };
  assertEquals(toPaper(o), { market: M, side: 'buy', qty: 10, kind: 'sl', product: 'mtf', price: 1421, trigger: 1420, stop: 1398.35, target: 1440.75, disclosedQty: 5, tag: 'st-test' });
  const sell: TicketOrder = { ...order(), side: 'sell', type: 'market', product: 'delivery', bracket: undefined, validity: 'ioc' };
  assertEquals(toPaper(sell), { market: M, side: 'sell', qty: 10, kind: 'market', product: 'cnc', validity: 'ioc', tag: 'st-test' });
  assertEquals(toPaper({ ...sell, type: 'stop', trigger: 1390 }).kind, 'slm');
});

Deno.test('checks per broker: paper rules, ticks, circuit, sides, IOC, disclosed, AMO, MTF, tags', () => {
  assertEquals(orderProblems(order(), now), []);
  const has = (o: TicketOrder, text: string, n: typeof now = now) => assert(orderProblems(o, n).some((p) => p.includes(text)), `${text} in ${JSON.stringify(orderProblems(o, n))}`);
  has({ ...order(), price: 1412.52 }, 'tick');
  has({ ...order(), price: 1600 }, 'circuit');
  has({ ...order(), qty: 0 }, 'at least 1');
  has({ ...order(), bracket: undefined }, 'stop-loss is required');
  has({ ...order(), bracket: { stopLoss: 1420, target: 1400 } }, 'below the entry');
  has({ ...order(), bracket: { stopLoss: 1400, target: 1400 } }, 'target must be above');
  has({ ...order(), type: 'stop', trigger: 1410 }, 'above the last price');
  has({ ...order(), side: 'sell', type: 'stop', trigger: 1420, bracket: undefined, product: 'delivery' }, 'below the last price');
  has({ ...order(), type: 'stopLimit', trigger: 1420, price: 1419 }, 'at or above its trigger');
  has({ ...order(), type: 'stop', trigger: 1420, validity: 'ioc' }, 'IOC');
  has({ ...order(), disclosedQty: 20 }, 'more than');
  has({ ...order(), amo: true }, 'no after-market');
  has({ ...order(), product: 'mtf' }, 'MTF list', { ...now, mtf: false });
  has({ ...order(), product: 'delivery' }, 'unmanaged on paper');
  has({ ...order(), side: 'sell', product: 'delivery' }, 'no stop-loss or target on a sell');
  has({ ...order(), tag: 'has spaces' }, 'tag');
  // Dhan and Zerodha: their own rules, and not yet.
  const dhan: TicketOrder = { ...order(), broker: 'dhan', qty: 100, disclosedQty: 20 };
  has(dhan, 'Phase E');
  has(dhan, '30%');
  assert(!orderProblems({ ...dhan, broker: 'zerodha' }, now).some((p) => p.includes('%')), 'Kite takes 10%');
  has({ ...order(), broker: 'zerodha', tag: 'a-tag-longer-than-twenty' }, 'at most 20');
  assert(!orderProblems({ ...order(), broker: 'dhan', amo: true }, { ...now, open: false }).some((p) => p.includes('after-market')));
  has({ ...order(), broker: 'dhan', amo: true }, 'outside market hours');
  assertEquals(CAPS.paper.enabled && !CAPS.dhan.enabled && !CAPS.zerodha.enabled, true);
});

Deno.test('the ticket’s lines on the chart, and a drag back into its fields', () => {
  const t = ticket();
  const lines = ticketLines(t, 1415);
  assertEquals(
    lines.map((l) => [l.field, l.price, l.tone]),
    [
      ['price', 1412.5, 'buy'],
      ['stopLoss', 1398.35, 'sl'],
      ['target', 1440.75, 'tp'],
    ],
  );
  assertStringIncludes(lines[0]!.label, 'Buy limit 10');
  assertStringIncludes(lines[1]!.label, '−₹141.50');
  assertStringIncludes(lines[2]!.label, '+₹282.50');
  // The entry dragged: the bracket moves with it, on the tick.
  const moved = withLine(t, 'price', 1420.02);
  assertEquals([moved.price, moved.stopLoss, moved.target], [1420, 1405.85, 1448.25]);
  // The stop dragged: only it.
  const sl = withLine(t, 'stopLoss', 1401.11);
  assertEquals([sl.price, sl.stopLoss, sl.target], [1412.5, 1401.1, 1440.75]);
  // A stop-limit: the trigger carries its limit and the bracket; the limit alone moves alone.
  const sx = { ...t, type: 'stopLimit' as const, trigger: 1420, price: 1421 };
  const sxm = withLine(sx, 'trigger', 1425);
  assertEquals([sxm.trigger, sxm.price, sxm.stopLoss], [1425, 1426, 1403.35]);
  assertEquals(withLine(sx, 'price', 1422).trigger, 1420);
  // Off: not drawn; market: no entry line.
  assertEquals(ticketLines({ ...t, type: 'market', targetOn: false }, 1415).map((l) => l.field), ['stopLoss']);
  assertEquals(withLine(t, 'price', -3), t, 'nothing below zero');
});

Deno.test('figures: R:R, size by risk, margin, charges, the summary', () => {
  assertEquals(entryOf({ type: 'market' }, 1415), 1415);
  assertEquals(entryOf({ type: 'stop', trigger: 1420 }), 1420);
  const r = riskReward('buy', 100, 98, 106);
  assertEquals([r.risk, r.reward, r.rr], [2, 6, 3]);
  assertEquals(riskReward('sell', 100, 102, 96).rr, 2);
  assertEquals(riskReward('buy', 100, 101, 106).rr, null, 'a stop above a buy is no risk to divide by');
  assertEquals(qtyForRisk({ side: 'buy', entry: 100, stop: 98, capital: 1_000_000, riskRs: 5000, maxNotionalPct: 50 }), { qty: 2500, capped: false });
  assertEquals(qtyForRisk({ side: 'buy', entry: 100, stop: 99.9, capital: 1_000_000, riskRs: 5000, maxNotionalPct: 50 }), { qty: 5000, capped: true });
  assertEquals(qtyForRisk({ side: 'buy', entry: 100, stop: 101, capital: 1_000_000, riskRs: 5000 }).qty, 0);
  assertEquals([marginOf('intraday', 100_000), marginOf('mtf', 100_000, 4.5), marginOf('delivery', 100_000)], [20_000, 100_000 / 4.5, 100_000]);
  // ₹1,00,000 intraday buy: brokerage ₹20 cap, stamp 0.003%, exchange, SEBI, GST.
  const c = chargesOf('buy', 'intraday', 100, 1000);
  assertEquals([c.brokerage, c.stt, c.stamp, c.exchange], [20, 0, 3, 2.97]);
  assertEquals(c.total, Math.round((20 + 2.97 + 0.1 + (20 + 2.97 + 0.1) * 0.18 + 3) * 100) / 100);
  assertEquals(chargesOf('sell', 'delivery', 100, 1000).stt, 100);
  assertEquals(summary(ticket(), 'RELIANCE', 1415), 'Buy 10 RELIANCE limit ₹1,412.50 · Intraday · stop-loss ₹1,398.35 · target ₹1,440.75');
});

Deno.test('paper orders and positions as chart lines: cancellable orders, a position’s stop and target dragged', () => {
  const orders: WorkingOrder[] = parseOrders([
    { id: 'P1', market: M, side: 'buy', qty: 10, filledQty: 0, kind: 'limit', price: 1400, trigger: null, product: 'intraday', positionId: 'pos-1', role: 'entry', stop: 1390, target: 1430 },
    { id: 'P2', market: M, side: 'sell', qty: 5, filledQty: 0, kind: 'slm', price: null, trigger: 1380, product: 'cnc', positionId: null, role: null },
    { id: 'P3', market: M, side: 'sell', qty: 7, filledQty: 0, kind: 'sl', price: 1384, trigger: 1385, product: 'intraday', positionId: 'pos-0', role: 'stop' },
    { id: 'P4', market: 'index:OTHER_NS', side: 'buy', qty: 1, kind: 'limit', price: 10 },
  ]);
  assertEquals(orders[1]!.role, null);
  const positions: Position[] = [{ id: 'pos-0', market: M, symbol: 'RELIANCE', product: 'intraday', qty: 7, entry: 1400, initialStop: 1385, stop: 1385, slLimit: 1384, ltp: 1410, pnl: 70, r: 105, rMultiple: 0.67, partialDone: false, trailing: false, carried: false, mae: null, mfe: null, opened: 0, status: 'open', exitReason: null, target: 1450 }];
  const lines = bookLines(M, orders, positions);
  assertEquals(
    lines.map((l) => [l.price, l.tone, l.act?.kind ?? null]),
    [
      [1400, 'buy', 'order'],
      [1390, 'sl', null],
      [1430, 'tp', 'entryTarget'],
      [1380, 'sell', 'order'],
      [1400, 'pos-up', null],
      [1385, 'sl', 'stop'],
      [1450, 'tp', 'target'],
    ],
  );
  assertEquals(lines[3]!.act, { kind: 'order', id: 'P2', field: 'trigger', cancel: true });
  assertStringIncludes(lines[0]!.label, 'Buy limit 10');
  assertStringIncludes(lines[4]!.label, 'Long 7 @ 1,400.00 · +₹70.00 (+0.67R)');
  assertEquals(bookLines('index:NONE_NS', orders, positions), []);
});

Deno.test('a ladder and a breakout on the chart: working rungs, filled ✓, one stop, the armed level', () => {
  const L = '20261215-RELIANCE-5';
  const orders = parseOrders([
    { id: 'R3', market: M, side: 'buy', qty: 10, filledQty: 0, kind: 'limit', price: 1380, product: 'intraday', positionId: L, role: 'entry', stop: 1360, rung: 3, ladderId: L },
    { id: 'B1', market: M, side: 'buy', qty: 5, filledQty: 0, kind: 'sl', price: 1452, trigger: 1450, product: 'intraday', positionId: 'pos-b', role: 'entry', stop: 1430, breakoutId: 'b1' },
  ]);
  assertEquals([orders[0]!.rung, orders[0]!.ladderId, orders[1]!.breakoutId], [3, L, 'b1']);
  const entries = parseEntries({
    breakouts: [{ id: 'b2', market: M, level: 1470, limit: 1472, on: 'close5m', validity: 'day', qty: 8, stop: 1440, status: 'armed' }],
    ladders: [{ id: L, market: M, stop: 1360, working: true, filledQty: 20, plannedQty: 30, rungs: [{ n: 1, price: 1400, qty: 10, status: 'filled', fillPrice: 1400 }, { n: 2, price: 1390, qty: 10, status: 'filled', fillPrice: 1390 }, { n: 3, price: 1380, qty: 10, status: 'working' }] }],
  })!;
  const lines = bookLines(M, orders, [], entries);
  assertEquals(
    lines.map((l) => [l.price, l.dash, l.label]),
    [
      [1380, 'dashed', 'Leg 3/3 · buy 10 · paper'],
      [1400, 'dotted', 'Leg 1/3 ✓ 10 bought'],
      [1390, 'dotted', 'Leg 2/3 ✓ 10 bought'],
      [1360, 'dotted', 'Stop-loss · on the shares filled (20 of 30)'],
      [1470, 'dashed', 'Breakout ↑ buy 8 · on a 5-min close above · paper'],
      [1440, 'dotted', 'Stop-loss 8 (after the fill)'],
      [1450, 'dashed', 'Breakout buy 5 · 1,450.00 → 1,452.00 · paper'],
      [1430, 'dotted', 'Stop-loss 5 (after the fill)'],
    ],
  );
  // A rung's × cancels the ladder's unfilled rungs, its drag moves that rung's order; an armed breakout's × cancels it.
  assertEquals(lines[0]!.act, { kind: 'entry', id: L, orderId: 'R3', field: 'price' });
  assertEquals(lines[4]!.act, { kind: 'entry', id: 'b2', orderId: null, field: 'price' });
  assertEquals(lines[6]!.act, { kind: 'order', id: 'B1', field: 'trigger', cancel: true });
  assertEquals(parseEntries(null), null);
});

Deno.test('the instrument facts the ticket asks first', () => {
  const f = parseInstrument({ market: M, tick: 0.1, last: 1415.2, mtf: { eligible: true, leverage: 4.5 }, misLeverage: 5, open: true, sellable: { intraday: 0, cnc: 12, mtf: 0 }, managed: false })!;
  assertEquals([f.tick, f.mtf.leverage, f.sellable.cnc, f.open], [0.1, 4.5, 12, true]);
  assertEquals(parseInstrument({ tick: 0 })!.tick, 0.05);
  assertEquals(parseInstrument(null), null);
});

Deno.test('another order type: a stop where a stop must be, a stop-limit past its trigger, IOC dropped', () => {
  const t = { ...ticket(), validity: 'ioc' as const };
  const stop = withType(t, 'stop', 1415);
  assertEquals([stop.type, stop.trigger, stop.validity], ['stop', 1422.1, 'day']);
  assertEquals(orderProblems(orderOf({ ...stop, stopLoss: 1400, target: 1450 }, instrumentOf(M)), now), []);
  const sl = withType(t, 'stopLimit', 1415);
  assertEquals([sl.trigger, sl.price], [1422.1, 1423.55]);
  const sell = withType({ ...t, side: 'sell' }, 'stop', 1415);
  assertEquals(sell.trigger, 1407.9);
  assertEquals(withType(stop, 'limit', 1415).price, 1412.5, 'the limit it had');
  assertEquals(withType({ ...stop, price: null }, 'limit', 1415).price, 1422.1, 'else the trigger');
  assertEquals(withType(t, 'limit', 1415), t);
});

Deno.test('a position with an exit plan: a line per target with its state, the stop named a trail once it trails', () => {
  const M = 'index:BBB_NS';
  const target = (n: number, price: number, status: 'done' | 'working' | 'waiting' | 'dropped', filled: number) => ({ target: n, of: [n], pct: 33.33, price, qty: 30, filledQty: filled, workingQty: status === 'working' ? 30 : 0, remainingQty: 30 - filled, status, rewardRs: (price - 199) * 30 });
  const plan = { preset: 'thirds' as const, dir: 'long' as const, targets: [target(1, 203.5, 'done', 30), target(2, 208, 'waiting', 0), target(3, 210, 'dropped', 0)], heldQty: 60, trailQty: 30, stop: 201, stopQty: 30, breakevenAfterTp1: true, trail: { kind: 'emaAtr' as const, value: 1, ema: 24, afterFirstTarget: true }, trailActive: true, trailLevel: 201, timeExit: null, deadline: null, barsSeen: 3, warnings: [] };
  const p: Position = { id: 'p1', market: M, symbol: 'BBB', product: 'intraday', qty: 60, entry: 199, initialStop: 196, stop: 201, slLimit: 200, ltp: 205, pnl: 400, r: 270, rMultiple: 1.2, partialDone: true, trailing: true, carried: false, mae: null, mfe: null, opened: 0, status: 'open', exitReason: null, target: null, exitPlan: plan, manual: true };
  const lines = bookLines(M, [], [p]);
  assertEquals(lines.map((l) => [l.price, l.label, l.dash, l.act?.kind ?? null]), [
    [199, 'Long 60 @ 199.00 · +₹400.00 (+1.20R) · paper', 'solid', null],
    [203.5, 'TP1 33% · 30 sold ✓', 'dotted', null],
    [208, 'TP2 33% · 30 left · +₹270.00', 'dashed', null],
    [201, 'Trail stop 30 · +₹60.00', 'dashed', 'stop'],
  ]);
});

Deno.test('a ladder position: one stop line for its rung stops, the orders counted, each rung in the tip', () => {
  const M = 'index:BBB_NS';
  const [p] = parsePositions([
    {
      id: 'L1', market: M, product: 'intraday', qty: 60, entry: 1490, stop: 1470, ltp: 1495, pnl: 300, status: 'open', manual: true,
      stops: [
        { rung: 1, qty: 20, filledQty: 20, heldQty: 20, orderId: 'P4', status: 'open' },
        { rung: 2, qty: 20, filledQty: 20, heldQty: 20, orderId: 'P6', status: 'open' },
        { rung: 3, qty: 20, filledQty: 20, heldQty: 20, orderId: 'P9', status: 'open' },
      ],
    },
  ]);
  const lines = bookLines(M, [], [p!]);
  assertEquals(lines.map((l) => [l.price, l.label, l.act?.kind ?? null]), [
    [1490, 'Long 60 @ 1,490.00 · +₹300.00 · paper', null],
    [1470, 'Stop 60 · 3 orders · −₹1,200.00', 'stop'],
  ]);
  assertEquals(lines[1]!.tip, 'Each filled leg has its own stop order, all at ₹1,470.00: leg 1 · 20 shares, leg 2 · 20 shares, leg 3 · 20 shares');
  // A stop that sold or went (a target took its shares) is not counted.
  const after = { ...p!, qty: 30, stops: [{ ...p!.stops![0]! }, { ...p!.stops![1]!, qty: 10, heldQty: 10 }, { ...p!.stops![2]!, qty: 0, heldQty: 0, status: 'cancelled' as const }] };
  const l2 = bookLines(M, [], [after]).at(-1)!;
  assertEquals([l2.label, l2.tip], ['Stop 30 · 2 orders · −₹600.00', 'Each filled leg has its own stop order, all at ₹1,470.00: leg 1 · 20 shares, leg 2 · 10 shares']);
  // Any other position: as before, no count, no tip.
  const single = bookLines(M, [], [{ ...p!, stops: undefined }]).at(-1)!;
  assertEquals([single.label, single.tip], ['Stop 60 · −₹1,200.00', undefined]);
  // Raised over the entry, the stop locks a gain: said so, not "−₹0.00".
  const raised = bookLines(M, [], [{ ...p!, stops: undefined, stop: 1500 }]).at(-1)!;
  assertEquals(raised.label, 'Stop 60 · +₹600.00');
});

Deno.test('a ladder of independent rungs on the chart: calm, each rung its own stop, one summary', () => {
  const M = 'index:BBB_NS';
  const L = '20261216-BBB-7';
  const T0 = 1_781_600_000_000;
  // Rung 1 stopped out, 2 and 3 held with their own stops (3 with a target), 4 and 5 waiting.
  const orders = parseOrders([
    { id: 'P8', market: M, side: 'buy', qty: 10, filledQty: 0, kind: 'limit', price: 196, product: 'intraday', positionId: `${L}-r4`, role: 'entry', stop: 194.05, rung: 4, ladderId: L },
    { id: 'P9', market: M, side: 'buy', qty: 10, filledQty: 0, kind: 'limit', price: 195, product: 'intraday', positionId: `${L}-r5`, role: 'entry', stop: 193.05, rung: 5, ladderId: L },
    { id: 'P6', market: M, side: 'sell', qty: 10, filledQty: 0, kind: 'sl', price: 195, trigger: 196.02, product: 'intraday', positionId: `${L}-r2`, role: 'stop' },
  ]);
  const positions = parsePositions([
    { id: `${L}-r3`, market: M, product: 'intraday', qty: 10, entry: 197, stop: 195.0, target: 201, ltp: 197.5, pnl: 5, status: 'open', manual: true, opened: T0 + 3_000, ladderId: L, rung: 3 },
    { id: `${L}-r2`, market: M, product: 'intraday', qty: 10, entry: 198, stop: 196.0, ltp: 197.5, pnl: -5, status: 'open', manual: true, opened: T0 + 2_000, ladderId: L, rung: 2 },
    { id: `${L}-r1`, market: M, product: 'intraday', qty: 10, entry: 199, stop: 197.0, ltp: 197, pnl: -21, status: 'closed', manual: true, opened: T0 + 1_000, ladderId: L, rung: 1 },
  ]);
  assertEquals([positions[0]!.ladderId, positions[0]!.rung], [L, 3]);
  const entries = parseEntries({
    breakouts: [],
    ladders: [{ id: L, market: M, independent: true, stop: 193.05, working: true, filledQty: 30, plannedQty: 50, openRungs: 2, heldQty: 20, stopsWorking: 2, rungs: [1, 2, 3, 4, 5].map((n) => ({ n, price: 200 - n, qty: 10, status: n <= 3 ? 'filled' : 'working', stop: 0, target: null, positionId: n <= 3 ? `${L}-r${n}` : null })) }],
  })!;
  assertEquals([entries.ladders[0]!.independent, entries.ladders[0]!.stopsWorking, entries.ladders[0]!.rungs[0]!.positionId], [true, 2, `${L}-r1`]);
  const lines = bookLines(M, orders, positions, entries);
  assertEquals(
    lines.map((l) => [l.price, l.dash, l.label, l.act?.kind ?? null, l.from ?? null]),
    [
      [198, 'dotted', 'Ladder 3/5 filled · 2 stops working · L2 ✓ 10 · −₹5.00', null, null],
      [196, 'dashed', 'L2', 'stop', T0 + 2_000],
      [197, 'dotted', '', null, null],
      [195, 'dashed', 'L3', 'stop', T0 + 3_000],
      [201, 'dashed', 'L3', 'target', T0 + 3_000],
      [196, 'dashed', 'L4 · buy 10', 'order', null],
      [195, 'dashed', 'L5 · buy 10', 'order', null],
    ],
  );
  // A waiting rung's × cancels that rung alone; the stops' and the summary's figures are in their tips.
  assertEquals(lines[5]!.act, { kind: 'order', id: 'P8', field: 'price', cancel: true });
  assertEquals(lines[0]!.tip, 'L2 10 @ 198.00 · stop 196.00 · −₹5.00\nL3 10 @ 197.00 · stop 195.00 · target 201.00 · +₹5.00');
  assertEquals(lines[1]!.tip, 'Leg 2’s stop ₹196.00 · 10 shares · −₹20.00. Drag to move it.');
  assertEquals([lines[2]!.tip, lines[5]!.tip], ['L3 10 @ 197.00 · stop 195.00 · target 201.00 · +₹5.00', 'Leg 4 · buy 10 at ₹196.00']);
  // Nothing filled yet: the summary on the top waiting rung.
  const none = bookLines(M, orders, [], { breakouts: [], ladders: [{ ...entries.ladders[0]!, stopsWorking: 0, rungs: entries.ladders[0]!.rungs.map((r) => ({ ...r, status: 'working' as const })) }] });
  assertEquals(none.map((l) => l.label), ['Ladder 0/5 filled · 0 stops working · L4 · buy 10', 'L5 · buy 10']);
});

Deno.test('a buy at or over the market fills at the last price: its stop-loss goes under the last price (audit)', () => {
  const at = (price: number, stopLoss: number, type: TicketOrder['type'] = 'limit') => orderProblems({ ...order(), type, price, bracket: { stopLoss, target: 1500 } }, { ...now, last: 1400 });
  assertEquals(at(1405, 1402), ['The stop-loss (1402.00) must be below the last price (1400.00): a buy at or above the market fills now, at about 1400.00']);
  assertEquals(at(1405, 1398), []);
  // A limit under the market waits for its price: the stop under the limit is enough.
  assertEquals(at(1395, 1390), []);
  assertEquals(problemField(at(1405, 1402)[0]!), 'stopLoss');
});
