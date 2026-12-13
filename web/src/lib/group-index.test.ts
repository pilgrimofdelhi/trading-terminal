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
