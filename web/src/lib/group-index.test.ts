import { assertEquals } from 'jsr:@std/assert@1';
import { groupIndexOf, isGroupIndex, symbolOf, venueLabel } from './markets.ts';

Deno.test("a sector's or theme's index is named as the server names it, and shown by its name", () => {
  // As bins/server bhavcopy.rs `group_symbol` names them (its test has the same two).
  assertEquals(groupIndexOf('sector', 'Oil, Gas & Consumable Fuels'), 'index:SEC_OIL_GAS_CONSUMABLE_FUELS_SX');
  assertEquals(groupIndexOf('theme', 'Shipbuilding & Maritime'), 'index:TH_SHIPBUILDING_MARITIME_SX');
  assertEquals(symbolOf('index:SEC_CAPITAL_GOODS_SX'), 'CAPITAL GOODS');
  assertEquals([venueLabel('index:SEC_CAPITAL_GOODS_SX'), venueLabel('index:TH_DEFENCE_SX')], ['Sector', 'Theme']);
  assertEquals([isGroupIndex('index:TH_DEFENCE_SX'), isGroupIndex('index:RELIANCE_NS')], [true, false]);
});

Deno.test('an NSE stock shows as its ticker alone, a BSE one with .BO', async () => {
  const { noteTicker } = await import('./markets.ts');
  assertEquals(symbolOf('index:WELSPUNLIV_NS'), 'WELSPUNLIV');
  assertEquals(symbolOf('index:BAJAJ_AUTO_NS'), 'BAJAJ-AUTO');
  noteTicker('M_M_NS', 'M&M');
  assertEquals(symbolOf('index:M_M_NS'), 'M&M');
  assertEquals(symbolOf('index:VEEFIN_BO'), 'VEEFIN.BO');
  assertEquals(symbolOf('index:RELIANCE_NS/index:NIFTY_50_NSEI'), 'RELIANCE/NIFTY 50');
});
