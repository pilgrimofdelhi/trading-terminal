/// <reference lib="deno.ns" />
import { assertEquals } from 'jsr:@std/assert@1';
import { barStyles, candleStyles, readableOn, volumeCandleStyles } from './theme.ts';

Deno.test('the candles as they always were send nothing; each part changed sends its own entry', () => {
  assertEquals(candleStyles({}), '');
  assertEquals(candleStyles({ candleBody: '0' }), 'price/body=,1,1');
  assertEquals(candleStyles({ candleWick: '0', wickUp: '#00ff00' }), 'price/wickUp=,1,1', 'wicks off, whatever their colour');
  assertEquals(candleStyles({ wickDown: '#ff0000' }), 'price/wickUp=,1;price/wickDown=#ff0000,1', 'an up wick in the body’s colour');
  assertEquals(candleStyles({ candleBorder: '1' }), 'price/borderUp=,1;price/borderDown=,1', 'borders in the body’s colours');
  assertEquals(candleStyles({ candleBorder: '1', borderUp: '#0000ff', candlePrev: '1' }), 'price/borderUp=#0000ff,1;price/borderDown=,1;price/prev=1');
});

Deno.test('the last price: its line off, and its colours the candles’ until set', () => {
  assertEquals(candleStyles({ lastLine: '1', lastUp: '' }), '');
  assertEquals(candleStyles({ lastLine: '0' }), 'price/lastLine=,1,1');
  assertEquals(candleStyles({ lastDown: '#ff00ff' }), 'price/lastUp=,1;price/lastDown=#ff00ff,1');
});

Deno.test('the grid is off unless switched on, in the grid and borders’ colour unless given one', () => {
  assertEquals(candleStyles({ gridColor: '#ff0000' }), '');
  assertEquals(candleStyles({ grid: '1' }), 'chart/grid=,1;chart/gridAxes=0');
  assertEquals(candleStyles({ grid: '1', gridColor: '#334433' }), 'chart/grid=#334433,1;chart/gridAxes=0');
});

Deno.test('the grid one way only, and a background fading to a second colour', () => {
  assertEquals(candleStyles({ grid: '1', gridAxes: '2' }), 'chart/grid=,1;chart/gridAxes=2');
  assertEquals(candleStyles({ grid: '1' }), 'chart/grid=,1;chart/gridAxes=0');
  assertEquals(candleStyles({ gridAxes: '1' }), '', 'no grid, no direction');
  assertEquals(candleStyles({ gradient: '1', gradientColor: '#102030' }), 'chart/gradient=#102030,1');
});

Deno.test('a chart’s own settings: hollow candles, the line’s price, label spacing, the last price’s tag, the countdown and the crosshair', () => {
  assertEquals(candleStyles({ hollow: '1', lineSource: '4' }), 'price/hollow=1;price/lineSource=4');
  assertEquals(candleStyles({ tickGap: '36' }), 'chart/tickGap=36');
  assertEquals(candleStyles({ lastBadge: '0', countdown: '0' }), 'price/lastBadge=,1,1;chart/countdown=,1,1');
  assertEquals(candleStyles({ lastBadge: '1', countdown: '1' }), '', 'on, as they always were');
  assertEquals(candleStyles({ crossStyle: '0' }), 'chart/crosshair=,1,0,0', 'solid');
  assertEquals(candleStyles({ crossWidth: '2' }), 'chart/crosshair=,2,0,1', 'dashed, thicker');
});

Deno.test('a colour reads on a background when their brightness is apart', () => {
  assertEquals(readableOn('#FFFFFF', '#FFFFFF'), false);
  assertEquals(readableOn('#000000', '#FFFFFF'), true);
  assertEquals(readableOn('#a4c588', '#0f0f0f'), true);
  assertEquals(readableOn('#283B39', '#0F0F0F'), false);
});

Deno.test('volume candles: the switch, a rolling reference and the exaggeration, and nothing when drawn otherwise', () => {
  assertEquals(volumeCandleStyles({ volRef: '50', volExag: '150' }, false), '');
  assertEquals(volumeCandleStyles({}, true), 'price/volBody=1');
  assertEquals(volumeCandleStyles({ volRef: '0', volExag: '100' }, true), 'price/volBody=1', 'the visible bars, as is: the defaults');
  assertEquals(volumeCandleStyles({ volRef: '50', volExag: '150' }, true), 'price/volBody=1;price/volRef=50;price/volExag=150');
  assertEquals(volumeCandleStyles({ volOverlap: '1', volRef: '50' }, true), 'price/volBody=1;price/volOverlap=1;price/volRef=50', 'side by side unless asked to overlap');
  assertEquals(volumeCandleStyles({ volOverlap: '0' }, true), 'price/volBody=1');
  assertEquals(volumeCandleStyles({ volSize: '140' }, true), 'price/volBody=1;price/volSize=140');
  assertEquals(volumeCandleStyles({ volRef: 'x', volSize: '900', volExag: '9000' }, true), 'price/volBody=1', 'nothing that is no setting');
  assertEquals(candleStyles({ volRef: '50', volExag: '150' }), '', 'not the candles’ own entries');
});

Deno.test('bars: HLC, and by volume with what volume candles are set to; nothing when drawn otherwise', () => {
  const look = { volRef: '50', volSize: '140', volExag: '100' };
  assertEquals(barStyles(look, false, { hlc: true, vol: true }), '');
  assertEquals(barStyles(look, true, {}), 'price/bars=1');
  assertEquals(barStyles(look, true, { hlc: true }), 'price/bars=1;price/barHlc=1');
  assertEquals(barStyles(look, true, { hlc: true, vol: true }), 'price/bars=1;price/barHlc=1;price/barVol=1;price/volRef=50;price/volSize=140');
});
