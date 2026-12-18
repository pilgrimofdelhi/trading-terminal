import { assertEquals } from 'jsr:@std/assert';
import { tfCode, tfText, TIMEFRAMES } from './frost-timeframe.ts';

Deno.test('a timeframe setting reads as Pine and the chart write one (crates/frost-script timeframe.rs)', () => {
  for (const [t, want] of [['', ''], ['Chart', ''], ['1', '1m'], ['45', '45m'], ['60', '1h'], ['1H', '1h'], ['240', '4h'], ['4h', '4h'], ['45m', '45m'], ['D', 'D'], ['1D', 'D'], ['2D', '2D'], ['1440', 'D'], ['W', 'W'], ['M', 'M'], ['3M', '3M'], ['12M', '12M']] as const) {
    const c = tfCode(t);
    assertEquals(c === null ? null : tfText(c), want, t);
  }
  for (const t of ['0', 'x', '1y', 'D1', '1000000']) assertEquals(tfCode(t), null, t);
  assertEquals(TIMEFRAMES.map(([, c]) => tfText(c)), ['', '1m', '3m', '5m', '10m', '15m', '30m', '45m', '1h', '2h', '3h', '4h', 'D', 'W', 'M']);
});
