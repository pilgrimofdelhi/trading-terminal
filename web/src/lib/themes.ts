/**
 * Themes: every colour a workspace can override (lib/theme), picked whole in
 * Settings. Stonky is the defaults themselves; the rest follow themes
 * traders share, whose chart colours they keep — background, grid, axis text, crosshair, candles — with a page around
 * the chart to match, light or dark.
 */
import { CHART_THEME, INK_THEME, SCHEME, UI_THEME } from './theme';

export interface ThemePreset {
  id: string;
  name: string;
  /** What it is, for the card. */
  note: string;
  colors: Record<string, string>;
}

/**
 * The candles' parts, the grid and the background's fade, kept with the theme
 * though not colours of the engine's own: each with the value it has unset.
 */
const EXTRAS: Record<string, string> = {
  candleBody: '1', candleSolid: '0', candleBorder: '0', candleWick: '1', candlePrev: '0', borderUp: '', borderDown: '', wickUp: '', wickDown: '',
  lastLine: '1', lastUp: '', lastDown: '',
  grid: '0', gridColor: '', gridAxes: '0', gradient: '0', gradientColor: '',
};

/** Every key a theme sets: picking one clears what another set and it does not. */
export const THEME_KEYS: readonly string[] = [...CHART_THEME.map((t) => t.name), ...INK_THEME, ...UI_THEME.map((t) => t.name), SCHEME.name, ...Object.keys(EXTRAS)];

/** Classic study colours, for the themes that come with them. */
const CLASSIC_STUDIES = { study0: '#2962FF', study1: '#9C27B0', study2: '#FF9800', study3: '#00BCD4', study4: '#E91E63', study5: '#4CAF50' };
const PASTEL_STUDIES = { study0: '#5B7DB1', study1: '#A78BCB', study2: '#E0A458', study3: '#6CB4A8', study4: '#D98BA3', study5: '#8FBF7A' };

export const THEMES: readonly ThemePreset[] = [
  { id: 'tradoor-dark', name: 'Stonky', note: 'The terminal as it comes: Crayons Dark’s greys, lime and red for up and down, the classic chart', colors: {} },
  {
    id: 'stonky-lime',
    name: 'Stonky Lime (classic)',
    note: 'The first look: a lime accent on green-black',
    // The chart as it comes; only the page around it differs from Stonky.
    colors: { ...Object.fromEntries(CHART_THEME.filter((t) => /^#[0-9a-f]{6}$/i.test(t.value)).map((t) => [t.name, t.value])), 'ui.primary': '#aafd35', 'ui.bg': '#070907', 'ui.surface': '#0d100e', 'ui.border': '#232823', 'ui.text': '#dfe6e0' },
  },
  {
    id: 'pure-white',
    name: 'Pure White',
    note: 'White all over: chart, toolbars and panels, thin grey lines between them, vivid green and red',
    colors: {
      background: '#FFFFFF', border: '#E0E3EB', text: '#40444F', crosshair: '#9598A1', labelBackground: '#ECEEF3',
      bull: '#00B15D', bear: '#FF2F41', ribbonFast: '#00B15D', ribbonSlow: '#FF2F41', ema200: '#131722',
      tpo: '#00B15D', tpoOutside: '#C4C8D2', tpoPoc: '#131722',
      drawing: '#2962FF', drawingSelected: '#7FA1FF', ...CLASSIC_STUDIES,
      'ui.primary': '#131722', 'ui.bg': '#FFFFFF', 'ui.surface': '#FFFFFF', 'ui.border': '#E0E3EB', 'ui.text': '#131722', 'ui.bull': '#00B15D', 'ui.bear': '#FF2F41',
      'ui.scheme': 'light', candleSolid: '1',
    },
  },
  {
    id: 'red-blue',
    name: 'Red and Blue',
    note: 'White all over: blue for up, red for down',
    colors: {
      background: '#FFFFFF', border: '#E0E3EB', text: '#40444F', crosshair: '#9598A1', labelBackground: '#ECEEF3',
      bull: '#1F5AFA', bear: '#FF2F41', ribbonFast: '#1F5AFA', ribbonSlow: '#FF2F41', ema200: '#131722',
      tpo: '#1F5AFA', tpoOutside: '#9598A1', tpoPoc: '#131722',
      drawing: '#FF9800', drawingSelected: '#FFC266', study0: '#FF9800', study1: '#9C27B0', study2: '#00A884', study3: '#00BCD4', study4: '#8D6E63', study5: '#4CAF50',
      'ui.primary': '#1F5AFA', 'ui.bg': '#FFFFFF', 'ui.surface': '#FFFFFF', 'ui.border': '#E0E3EB', 'ui.text': '#131722', 'ui.bull': '#1F5AFA', 'ui.bear': '#FF2F41',
      'ui.scheme': 'light', candleSolid: '1',
    },
  },
  {
    id: 'pastel-mint-rose',
    name: 'Pastel Mint and Rose',
    note: 'A white page, mint for up and rose for down, softly outlined',
    colors: {
      background: '#FFFFFF', border: '#E6E9EC', text: '#4B5560', crosshair: '#A3ABB4', labelBackground: '#EEF1F3',
      bull: '#86D3AE', bear: '#F5A3AF', ribbonFast: '#4FAE82', ribbonSlow: '#E07486', ema200: '#26323A',
      tpo: '#4FAE82', tpoOutside: '#A3ABB4', tpoPoc: '#26323A',
      drawing: '#7E9BD6', drawingSelected: '#B4C6EA', ...PASTEL_STUDIES,
      candleBorder: '1', borderUp: '#4FAE82', borderDown: '#E07486', wickUp: '#4FAE82', wickDown: '#E07486', lastUp: '#4FAE82', lastDown: '#E07486',
      'ui.primary': '#2F8F68', 'ui.bg': '#FFFFFF', 'ui.surface': '#FFFFFF', 'ui.border': '#E6E9EC', 'ui.text': '#26323A', 'ui.bull': '#86D3AE', 'ui.bear': '#F5A3AF',
      'ui.scheme': 'light', candleSolid: '1',
    },
  },
  {
    id: 'pastel-sky-peach',
    name: 'Pastel Sky and Peach',
    note: 'A white page, sky blue for up and peach for down, softly outlined',
    colors: {
      background: '#FFFFFF', border: '#E4E9F0', text: '#4A5564', crosshair: '#A1ABBA', labelBackground: '#ECF0F6',
      bull: '#92C0F0', bear: '#F8B48F', ribbonFast: '#5B97D8', ribbonSlow: '#E58A5B', ema200: '#243142',
      tpo: '#5B97D8', tpoOutside: '#A1ABBA', tpoPoc: '#243142',
      drawing: '#A78BCB', drawingSelected: '#CDBBE3', ...PASTEL_STUDIES,
      candleBorder: '1', borderUp: '#5B97D8', borderDown: '#E58A5B', wickUp: '#5B97D8', wickDown: '#E58A5B', lastUp: '#5B97D8', lastDown: '#E58A5B',
      'ui.primary': '#3A78BD', 'ui.bg': '#FFFFFF', 'ui.surface': '#FFFFFF', 'ui.border': '#E4E9F0', 'ui.text': '#243142', 'ui.bull': '#92C0F0', 'ui.bear': '#F8B48F',
      'ui.scheme': 'light', candleSolid: '1',
    },
  },
  {
    id: 'pastel-lavender',
    name: 'Pastel Lavender',
    note: 'A faint lavender page, lilac for up and blush pink for down',
    colors: {
      background: '#FDFBFF', border: '#E6E0F2', text: '#544E66', crosshair: '#A9A1BD', labelBackground: '#EFEAF8',
      bull: '#B3A0EC', bear: '#F6A8C6', ribbonFast: '#8A72D6', ribbonSlow: '#E0709F', ema200: '#2E2742',
      tpo: '#8A72D6', tpoOutside: '#A9A1BD', tpoPoc: '#2E2742',
      drawing: '#6CB4A8', drawingSelected: '#A9D6CE', ...PASTEL_STUDIES,
      candleBorder: '1', borderUp: '#8A72D6', borderDown: '#E0709F', wickUp: '#8A72D6', wickDown: '#E0709F', lastUp: '#8A72D6', lastDown: '#E0709F',
      'ui.primary': '#6D55BE', 'ui.bg': '#FDFBFF', 'ui.surface': '#FDFBFF', 'ui.border': '#E6E0F2', 'ui.text': '#2E2742', 'ui.bull': '#B3A0EC', 'ui.bear': '#F6A8C6',
      'ui.scheme': 'light', candleSolid: '1',
    },
  },
  {
    id: 'pastel-matcha-cream',
    name: 'Pastel Matcha Cream',
    note: 'A warm cream page, matcha green for up and soft coral for down',
    colors: {
      background: '#FFFDF7', border: '#EAE4D6', text: '#575143', crosshair: '#ABA390', labelBackground: '#F4EFE2',
      bull: '#A9CC8E', bear: '#F2A595', ribbonFast: '#76A356', ribbonSlow: '#D97763', ema200: '#332E22',
      tpo: '#76A356', tpoOutside: '#ABA390', tpoPoc: '#332E22',
      drawing: '#5B7DB1', drawingSelected: '#A3B8D8', ...PASTEL_STUDIES,
      candleBorder: '1', borderUp: '#76A356', borderDown: '#D97763', wickUp: '#76A356', wickDown: '#D97763', lastUp: '#76A356', lastDown: '#D97763',
      'ui.primary': '#55803A', 'ui.bg': '#FFFDF7', 'ui.surface': '#FFFDF7', 'ui.border': '#EAE4D6', 'ui.text': '#332E22', 'ui.bull': '#A9CC8E', 'ui.bear': '#F2A595',
      'ui.scheme': 'light', candleSolid: '1',
    },
  },
  {
    id: 'canvas',
    name: 'Canvas',
    note: 'Navy, teal and red',
    colors: {
      background: '#131722', border: '#20242F', text: '#B2B5BE', crosshair: '#9598A1', labelBackground: '#2A2E39',
      bull: '#089981', bear: '#F23645', ribbonFast: '#089981', ribbonSlow: '#F23645', ema200: '#F7A21B',
      tpo: '#2962FF', tpoOutside: '#787B86', tpoPoc: '#D1D4DC',
      drawing: '#2962FF', drawingSelected: '#7FA1FF', ...CLASSIC_STUDIES,
      'ui.primary': '#2962FF', 'ui.bg': '#0F121A', 'ui.surface': '#131722', 'ui.border': '#2A2E39', 'ui.text': '#D1D4DC', 'ui.bull': '#089981', 'ui.bear': '#F23645',
    },
  },
  {
    id: 'crayons-dark',
    name: 'Crayons Dark',
    note: 'Near-black, white and blue-grey candles',
    colors: {
      background: '#0F0F0F', border: '#1E1E1E', text: '#B2B5BE', crosshair: '#9698A1', labelBackground: '#242424',
      bull: '#F7F7F7', bear: '#8396B1', ribbonFast: '#F7F7F7', ribbonSlow: '#8396B1', ema200: '#E0A458',
      tpo: '#8396B1', tpoOutside: '#55585F', tpoPoc: '#F7F7F7',
      drawing: '#A9BCD9', drawingSelected: '#D6E0EE', ...PASTEL_STUDIES,
      'ui.primary': '#F7F7F7', 'ui.bg': '#080808', 'ui.surface': '#0F0F0F', 'ui.border': '#242424', 'ui.text': '#E6E6E6', 'ui.bull': '#F7F7F7', 'ui.bear': '#8396B1',
    },
  },
  {
    id: 'ink-on-paper',
    name: 'Ink on Paper',
    note: 'A white chart, white and black candles, a dark page',
    colors: {
      background: '#FFFFFF', border: '#E0E3EB', text: '#2A2E39', crosshair: '#758696', labelBackground: '#E6E8EE',
      bull: '#FFFFFF', bear: '#000000', ribbonFast: '#4CAF50', ribbonSlow: '#E57373', ema200: '#C62828',
      tpo: '#5F6B7A', tpoOutside: '#C3C8D0', tpoPoc: '#000000',
      drawing: '#2962FF', drawingSelected: '#7FA1FF', ...CLASSIC_STUDIES,
      candleBorder: '1', borderUp: '#000000', borderDown: '#000000', wickUp: '#000000', wickDown: '#000000', lastUp: '#000000', lastDown: '#000000',
      'ui.primary': '#FFFFFF', 'ui.bg': '#0B0B0D', 'ui.surface': '#131316', 'ui.border': '#26262B', 'ui.text': '#E6E6E6', 'ui.bull': '#3FB68B', 'ui.bear': '#F0616D',
    },
  },
  {
    id: 'sketchbook',
    name: 'Sketchbook',
    note: 'All white, green and rose candles outlined in charcoal',
    colors: {
      background: '#FFFFFF', border: '#E6E8EC', text: '#5C606B', crosshair: '#8B8F99', labelBackground: '#ECEEF2',
      bull: '#5DB86A', bear: '#E9A0A6', ribbonFast: '#5DB86A', ribbonSlow: '#D9707B', ema200: '#8B1E2D',
      tpo: '#5DB86A', tpoOutside: '#C9CDD4', tpoPoc: '#1E2026',
      drawing: '#8B1E2D', drawingSelected: '#C46A76', ...CLASSIC_STUDIES,
      candleBorder: '1', borderUp: '#3A3A3A', borderDown: '#3A3A3A', wickUp: '#3A3A3A', wickDown: '#3A3A3A',
      'ui.primary': '#2E9D4A', 'ui.bg': '#F3F4F6', 'ui.surface': '#FFFFFF', 'ui.border': '#E2E4E8', 'ui.text': '#1E2026', 'ui.bull': '#2E9D4A', 'ui.bear': '#D2475A',
      'ui.scheme': 'light',
    },
  },
  {
    id: 'cobalt-night',
    name: 'Cobalt Night',
    note: 'Black, white and blue candles',
    colors: {
      background: '#000000', border: '#1A1A1A', text: '#C9CCD3', crosshair: '#787B86', labelBackground: '#1C1C1C',
      bull: '#FFFFFF', bear: '#4F86F7', ribbonFast: '#FFFFFF', ribbonSlow: '#4F86F7', ema200: '#F23645',
      tpo: '#4F86F7', tpoOutside: '#3A3A3A', tpoPoc: '#FFFFFF',
      drawing: '#FFFFFF', drawingSelected: '#9EC1FF', ...CLASSIC_STUDIES,
      'ui.primary': '#4F86F7', 'ui.bg': '#000000', 'ui.surface': '#0A0A0A', 'ui.border': '#1F1F1F', 'ui.text': '#EDEDED', 'ui.bull': '#FFFFFF', 'ui.bear': '#4F86F7',
    },
  },
  {
    id: 'hyperliquid',
    name: 'Hyperliquid',
    note: "The exchange's app: deep teal, green and pink-red",
    colors: {
      background: '#0F1A1F', border: '#273035', text: '#949E9C', crosshair: '#5E6B6E', labelBackground: '#1B2429',
      bull: '#1FA67D', bear: '#ED7088', ribbonFast: '#1FA67D', ribbonSlow: '#ED7088', ema200: '#F7A21B',
      tpo: '#50D2C1', tpoOutside: '#34444A', tpoPoc: '#F6FEFD',
      drawing: '#50D2C1', drawingSelected: '#97E6DB', ...CLASSIC_STUDIES,
      'ui.primary': '#50D2C1', 'ui.bg': '#0A1317', 'ui.surface': '#0F1A1F', 'ui.border': '#273035', 'ui.text': '#F6FEFD', 'ui.bull': '#1FA67D', 'ui.bear': '#ED7088',
    },
  },
  {
    id: 'binance',
    name: 'Binance',
    note: "The exchange's app: slate, green and red, yellow lines",
    colors: {
      background: '#202630', border: '#333B47', text: '#929AA5', crosshair: '#5E6673', labelBackground: '#333B47',
      bull: '#2EBD85', bear: '#F6465D', ribbonFast: '#2EBD85', ribbonSlow: '#F6465D', ema200: '#8B68C4',
      tpo: '#C99400', tpoOutside: '#4A5260', tpoPoc: '#EAECEF',
      drawing: '#F0B90B', drawingSelected: '#FCD535',
      study0: '#F0B90B', study1: '#E840B5', study2: '#8B68C4', study3: '#2DBCD4', study4: '#F6845D', study5: '#6FD08C',
      grid: '1', gridColor: '#333B47',
      'ui.primary': '#F0B90B', 'ui.bg': '#181A20', 'ui.surface': '#202630', 'ui.border': '#333B47', 'ui.text': '#EAECEF', 'ui.bull': '#2EBD85', 'ui.bear': '#F6465D',
    },
  },
  {
    id: 'bybit',
    name: 'Bybit',
    note: "The exchange's app: black, green and red, a faint grid",
    colors: {
      background: '#000000', border: '#1E1E1E', text: '#9E9E9E', crosshair: '#6B6B6B', labelBackground: '#1E1E1E',
      bull: '#06C167', bear: '#F63649', ribbonFast: '#06C167', ribbonSlow: '#F63649', ema200: '#8A63D2',
      tpo: '#C78500', tpoOutside: '#3A3A3A', tpoPoc: '#EFEFEF',
      drawing: '#F7A600', drawingSelected: '#FFCB66',
      study0: '#E4AF27', study1: '#E05BB0', study2: '#8A63D2', study3: '#43AFC4', study4: '#E5534B', study5: '#7BC96F',
      grid: '1', gridColor: '#1E1E1E',
      'ui.primary': '#F7A600', 'ui.bg': '#000000', 'ui.surface': '#0B0B0D', 'ui.border': '#1E1E1E', 'ui.text': '#EAEAEA', 'ui.bull': '#06C167', 'ui.bear': '#F63649',
    },
  },
  {
    id: 'trade-xyz',
    name: 'trade.xyz',
    note: "The exchange's app: graphite, green and rose",
    colors: {
      background: '#15181E', border: '#22262E', text: '#8F96A3', crosshair: '#5D6470', labelBackground: '#252932',
      bull: '#26C08D', bear: '#EF5671', ribbonFast: '#26C08D', ribbonSlow: '#EF5671', ema200: '#F7A21B',
      tpo: '#26C08D', tpoOutside: '#3A3F49', tpoPoc: '#E8EAED',
      drawing: '#2FD39A', drawingSelected: '#8CE8C6', ...CLASSIC_STUDIES,
      'ui.primary': '#2FD39A', 'ui.bg': '#0F1115', 'ui.surface': '#15181E', 'ui.border': '#252932', 'ui.text': '#E8EAED', 'ui.bull': '#26C08D', 'ui.bear': '#EF5671',
    },
  },
  {
    id: 'warm-dark',
    name: 'Warm Dark',
    note: 'Espresso brown, bright and easy on the eyes: warm off-white text, sage-green and brick candles told apart by lightness too',
    // A dark theme that is not black: the chart a warm charcoal, the panels a step lighter than the page,
    // text near 14:1. Up is a light sage green and down a deeper brick, so they differ in lightness
    // (about 2:1) as well as hue, for red-green colour blindness. Study colours and the climax dots
    // are warm (honey, tangerine, olive, sage, rose, orchid); one muted blue-grey line stays for contrast.
    colors: {
      background: '#1F1A16', border: '#3A3129', text: '#C2B5A3', crosshair: '#8F8273', labelBackground: '#3A3129',
      bull: '#6CC08B', bear: '#C0452E', ribbonFast: '#6CC08B', ribbonSlow: '#C0452E', ema200: '#E8A54B',
      tpo: '#B08A5A', tpoOutside: '#5A4F44', tpoPoc: '#F2E8DA',
      drawing: '#E78AC3', drawingSelected: '#F3C2E0',
      study0: '#E9B44C', study1: '#C98BB9', study2: '#F08A4B', study3: '#7FB7A4', study4: '#E07A8A', study5: '#A9C46C',
      inkLine5: '#F2E8DA', inkFore: '#F2E8DA', inkHigh: '#F2B33D', inkLow: '#D16BA5',
      grid: '1', gridColor: '#29231E',
      'ui.primary': '#E8A54B', 'ui.bg': '#181411', 'ui.surface': '#1F1A16', 'ui.border': '#3A3129', 'ui.text': '#F2E8DA', 'ui.bull': '#6CC08B', 'ui.bear': '#C0452E',
    },
  },
  {
    id: 'daylight',
    name: 'Daylight',
    note: 'All white, green and red candles',
    colors: {
      background: '#FFFFFF', border: '#E3E5EA', text: '#4A4E59', crosshair: '#8B8F99', labelBackground: '#ECEEF2',
      bull: '#2D9C4A', bear: '#E83A3A', ribbonFast: '#2D9C4A', ribbonSlow: '#E83A3A', ema200: '#F7A21B',
      tpo: '#2D9C4A', tpoOutside: '#C4C8CF', tpoPoc: '#131722',
      drawing: '#2962FF', drawingSelected: '#7FA1FF', ...CLASSIC_STUDIES,
      'ui.primary': '#2D9C4A', 'ui.bg': '#F4F5F7', 'ui.surface': '#FFFFFF', 'ui.border': '#E3E5EA', 'ui.text': '#131722', 'ui.bull': '#2D9C4A', 'ui.bear': '#E83A3A',
      'ui.scheme': 'light',
    },
  },
  {
    id: 'market-canvas',
    name: 'Market Canvas',
    note: 'Classic white, green and red candles',
    colors: {
      background: '#FFFFFF', border: '#E1E1E1', text: '#6F7089', crosshair: '#8B8BA7', labelBackground: '#E6E8EE',
      bull: '#079981', bear: '#F23645', ribbonFast: '#079981', ribbonSlow: '#F23645', ema200: '#F7A21B',
      tpo: '#079981', tpoOutside: '#B2B5BE', tpoPoc: '#131722',
      drawing: '#2962FF', drawingSelected: '#7FA1FF', ...CLASSIC_STUDIES,
      'ui.primary': '#079981', 'ui.bg': '#F1F2F5', 'ui.surface': '#FFFFFF', 'ui.border': '#E1E1E1', 'ui.text': '#131722', 'ui.bull': '#079981', 'ui.bear': '#F23645',
      'ui.scheme': 'light',
    },
  },
  {
    id: 'blue-pink',
    name: 'Blue Pink',
    note: 'A MarketSmith-style white chart: blue up bars, pink down bars, a light grid',
    colors: {
      background: '#FFFFFF', border: '#DADDE3', text: '#3C4150', crosshair: '#7A8091', labelBackground: '#E8EBF3',
      bull: '#1C3FD1', bear: '#C2186B', ribbonFast: '#1C3FD1', ribbonSlow: '#C2186B', ema200: '#111111',
      tpo: '#1C3FD1', tpoOutside: '#C4C8D2', tpoPoc: '#131722',
      drawing: '#1C3FD1', drawingSelected: '#7F96EE', ...CLASSIC_STUDIES,
      grid: '1', gridColor: '#ECEEF3',
      'ui.primary': '#1C3FD1', 'ui.bg': '#F3F5FA', 'ui.surface': '#FFFFFF', 'ui.border': '#DADDE3', 'ui.text': '#131722', 'ui.bull': '#1C3FD1', 'ui.bear': '#C2186B',
      'ui.scheme': 'light',
    },
  },
  {
    id: 'crayons-light',
    name: 'Crayons Light',
    note: 'Soft grey, black and blue-grey candles',
    colors: {
      background: '#F7F7F7', border: '#ECEEF2', text: '#787C86', crosshair: '#9698A1', labelBackground: '#E6E8EC',
      bull: '#0F0F0F', bear: '#8396B1', ribbonFast: '#3A3A3A', ribbonSlow: '#8396B1', ema200: '#E0A458',
      tpo: '#8396B1', tpoOutside: '#C4C7CF', tpoPoc: '#0F0F0F',
      drawing: '#5B7DB1', drawingSelected: '#93A9CC', ...PASTEL_STUDIES,
      'ui.primary': '#0F0F0F', 'ui.bg': '#EFEFEF', 'ui.surface': '#F7F7F7', 'ui.border': '#E2E4E8', 'ui.text': '#0F0F0F', 'ui.bull': '#0F0F0F', 'ui.bear': '#8396B1',
      'ui.scheme': 'light',
    },
  },
  {
    id: 'ict-lime-green-black',
    name: 'ICT Lime Green Black',
    note: 'White, lime up and black down candles',
    colors: {
      background: '#FFFFFF', border: '#E0FBF7', text: '#40514E', crosshair: '#9598A1', labelBackground: '#E8F6F3',
      bull: '#2FB417', bear: '#000000', ribbonFast: '#2FB417', ribbonSlow: '#000000', ema200: '#30C5B1',
      tpo: '#2FB417', tpoOutside: '#B9C4C2', tpoPoc: '#1C2826',
      drawing: '#14A38F', drawingSelected: '#7FD9CB', ...CLASSIC_STUDIES,
      'ui.primary': '#299E14', 'ui.bg': '#F4F7F6', 'ui.surface': '#FFFFFF', 'ui.border': '#D9E8E5', 'ui.text': '#1C2826', 'ui.bull': '#2FB417', 'ui.bear': '#E53935',
      'ui.scheme': 'light',
    },
  },
  {
    id: 'powell-trades',
    name: 'Powell Trades',
    note: 'Slate grey, grey and black candles outlined in black',
    colors: {
      background: '#4A4A4A', border: '#5A5A5A', text: '#ECF0F1', crosshair: '#1A1A1A', labelBackground: '#3A3A3A',
      bull: '#808080', bear: '#010101', ribbonFast: '#D9D9D9', ribbonSlow: '#1A1A1A', ema200: '#E05C1A',
      tpo: '#9A9A9A', tpoOutside: '#666666', tpoPoc: '#ECF0F1',
      drawing: '#E05C1A', drawingSelected: '#F0A27A', ...CLASSIC_STUDIES,
      candleBorder: '1', borderUp: '#000000', borderDown: '#000000', wickUp: '#000000', wickDown: '#000000',
      // Grey and black candles have no up and down hue for the indicators: the page's mint and salmon, as ramps.
      inkBull1: '#CDE9D4', inkBull2: '#A3D7B0', inkBull3: '#71C185', inkBull4: '#419556', inkBear1: '#F8CBBF', inkBear2: '#F29E88', inkBear3: '#EB6A47', inkBear4: '#C13A15',
      'ui.primary': '#E05C1A', 'ui.bg': '#3A3A3A', 'ui.surface': '#444444', 'ui.border': '#5A5A5A', 'ui.text': '#ECF0F1', 'ui.bull': '#B8E0C2', 'ui.bear': '#F2A08A',
    },
  },
  {
    id: 'midnight-serenity',
    name: 'Midnight Serenity',
    note: 'Deep indigo, white and amber candles',
    colors: {
      background: '#0A0523', border: '#1E1A40', text: '#9598A1', crosshair: '#9598A1', labelBackground: '#1E1A40',
      bull: '#FFFFFF', bear: '#F57C00', ribbonFast: '#FFFFFF', ribbonSlow: '#F57C00', ema200: '#9C8CFF',
      tpo: '#5B4BC4', tpoOutside: '#423C6B', tpoPoc: '#FFFFFF',
      drawing: '#FFB74D', drawingSelected: '#FFE0B2', ...CLASSIC_STUDIES,
      'ui.primary': '#F57C00', 'ui.bg': '#06031A', 'ui.surface': '#0A0523', 'ui.border': '#1E1A40', 'ui.text': '#D8D6E8', 'ui.bull': '#FFFFFF', 'ui.bear': '#F57C00',
    },
  },
  {
    id: 'salmon-paper',
    name: 'Salmon Paper',
    note: 'Newsprint pink, teal and slate candles, a grid',
    colors: {
      background: '#F2DFCE', border: '#E0C9B6', text: '#66605A', crosshair: '#8A8178', labelBackground: '#E6D1BF',
      bull: '#0D7680', bear: '#43444F', ribbonFast: '#0D7680', ribbonSlow: '#990F3D', ema200: '#990F3D',
      tpo: '#0D7680', tpoOutside: '#C2AD9B', tpoPoc: '#33302E',
      drawing: '#0F5499', drawingSelected: '#6E9BD1', ...CLASSIC_STUDIES,
      grid: '1', gridColor: '#D1BEAE',
      'ui.primary': '#0D7680', 'ui.bg': '#FFF1E5', 'ui.surface': '#F2DFCE', 'ui.border': '#D9C4B1', 'ui.text': '#33302E', 'ui.bull': '#0D7680', 'ui.bear': '#990F3D',
      'ui.scheme': 'light',
    },
  },
  {
    id: 'ict',
    name: 'ICT',
    note: 'Mint, teal and slate candles, a faint grid',
    colors: {
      background: '#E4F9F5', border: '#C9EDE6', text: '#40514E', crosshair: '#9598A1', labelBackground: '#D3F2EC',
      bull: '#11999E', bear: '#40514E', ribbonFast: '#11999E', ribbonSlow: '#40514E', ema200: '#E8833A',
      tpo: '#11999E', tpoOutside: '#A9C9C3', tpoPoc: '#1F2B29',
      drawing: '#E8833A', drawingSelected: '#F2B98C', ...CLASSIC_STUDIES,
      grid: '1', gridColor: '#A6E9DE',
      'ui.primary': '#11999E', 'ui.bg': '#EEFBF8', 'ui.surface': '#E4F9F5', 'ui.border': '#C9E6E0', 'ui.text': '#1F2B29', 'ui.bull': '#11999E', 'ui.bear': '#D9534F',
      'ui.scheme': 'light',
    },
  },
  {
    id: 'midnight-navigator',
    name: 'Midnight Navigator',
    note: 'Charcoal, white and cyan candles, a grid',
    colors: {
      background: '#222831', border: '#393E46', text: '#00ADB5', crosshair: '#9598A1', labelBackground: '#393E46',
      bull: '#EEEEEE', bear: '#00ADB5', ribbonFast: '#EEEEEE', ribbonSlow: '#00ADB5', ema200: '#FFB84C',
      tpo: '#00ADB5', tpoOutside: '#4F5661', tpoPoc: '#EEEEEE',
      drawing: '#FFB84C', drawingSelected: '#FFD99C', ...CLASSIC_STUDIES,
      grid: '1', gridColor: '#393E46',
      'ui.primary': '#00ADB5', 'ui.bg': '#1B2027', 'ui.surface': '#222831', 'ui.border': '#393E46', 'ui.text': '#EEEEEE', 'ui.bull': '#EEEEEE', 'ui.bear': '#00ADB5',
    },
  },
  {
    id: 'dark-violet',
    name: 'Dark Violet',
    note: 'Near-black violet, grey and purple candles',
    colors: {
      background: '#070317', border: '#1A1530', text: '#B2B5BE', crosshair: '#9598A1', labelBackground: '#1E1838',
      bull: '#6C6C7A', bear: '#673AB7', ribbonFast: '#D1D4DC', ribbonSlow: '#673AB7', ema200: '#B39DDB',
      tpo: '#673AB7', tpoOutside: '#3B3552', tpoPoc: '#D1D4DC',
      drawing: '#B39DDB', drawingSelected: '#D7C9F0', ...CLASSIC_STUDIES,
      'ui.primary': '#9575CD', 'ui.bg': '#04020F', 'ui.surface': '#070317', 'ui.border': '#1E1838', 'ui.text': '#D1D4DC', 'ui.bull': '#D1D4DC', 'ui.bear': '#9575CD',
    },
  },
  {
    id: 'neons-default-dark',
    name: 'Neons Default Dark',
    note: 'Near-black, hollow teal and red candles',
    colors: {
      background: '#0F0F0F', border: '#1E1E1E', text: '#B2B5BE', crosshair: '#9698A1', labelBackground: '#242424',
      bull: '#283B39', bear: '#492823', ribbonFast: '#64A39A', ribbonSlow: '#D06153', ema200: '#E0A458',
      tpo: '#64A39A', tpoOutside: '#55585F', tpoPoc: '#E6E6E6',
      drawing: '#A9BCD9', drawingSelected: '#D6E0EE', ...PASTEL_STUDIES,
      candleBorder: '1', borderUp: '#64A39A', borderDown: '#D06153', wickUp: '#64A39A', wickDown: '#D06153',
      'ui.primary': '#64A39A', 'ui.bg': '#080808', 'ui.surface': '#0F0F0F', 'ui.border': '#242424', 'ui.text': '#E6E6E6', 'ui.bull': '#64A39A', 'ui.bear': '#D06153',
    },
  },
  {
    id: 'neons-dark',
    name: 'Neons Dark',
    note: 'Near-black, hollow white and blue-grey candles',
    colors: {
      background: '#0F0F0F', border: '#1E1E1E', text: '#B2B5BE', crosshair: '#9698A1', labelBackground: '#242424',
      bull: '#555555', bear: '#323840', ribbonFast: '#F7F7F7', ribbonSlow: '#8396B1', ema200: '#E0A458',
      tpo: '#8396B1', tpoOutside: '#55585F', tpoPoc: '#F7F7F7',
      drawing: '#A9BCD9', drawingSelected: '#D6E0EE', ...PASTEL_STUDIES,
      candleBorder: '1', borderUp: '#F7F7F7', borderDown: '#8396B1', wickUp: '#F7F7F7', wickDown: '#8396B1',
      'ui.primary': '#F7F7F7', 'ui.bg': '#080808', 'ui.surface': '#0F0F0F', 'ui.border': '#242424', 'ui.text': '#E6E6E6', 'ui.bull': '#F7F7F7', 'ui.bear': '#8396B1',
    },
  },
  {
    id: 'dusty-desert',
    name: 'Dusty Desert',
    note: 'Sand, grey and charcoal candles outlined in black',
    colors: {
      background: '#C2BAAE', border: '#B0A89C', text: '#000000', crosshair: '#6E7078', labelBackground: '#B3AB9F',
      bull: '#B2B5BE', bear: '#434651', ribbonFast: '#EDEFF3', ribbonSlow: '#434651', ema200: '#8C4A2F',
      tpo: '#5E6270', tpoOutside: '#A0988C', tpoPoc: '#111111',
      drawing: '#8C4A2F', drawingSelected: '#B9785C', ...CLASSIC_STUDIES,
      candleBorder: '1', borderUp: '#000000', borderDown: '#000000', wickUp: '#000000', wickDown: '#000000',
      grid: '1', gridColor: '#CEC8C1',
      'ui.primary': '#434651', 'ui.bg': '#D3CCC1', 'ui.surface': '#C2BAAE', 'ui.border': '#A9A093', 'ui.text': '#1A1A1A', 'ui.bull': '#2E6B57', 'ui.bear': '#8C2F2F',
      'ui.scheme': 'light',
    },
  },
  {
    id: 'midnight-calm',
    name: 'Midnight Calm',
    note: 'Deep navy, white and sky-blue candles, a grid',
    colors: {
      background: '#161434', border: '#2A2660', text: '#8B8BA7', crosshair: '#8B8BA7', labelBackground: '#25224F',
      bull: '#FFFFFF', bear: '#5B9CF6', ribbonFast: '#FFFFFF', ribbonSlow: '#5B9CF6', ema200: '#FFB74D',
      tpo: '#5B9CF6', tpoOutside: '#3E3A78', tpoPoc: '#FFFFFF',
      drawing: '#9C8CFF', drawingSelected: '#C9C0FF', ...CLASSIC_STUDIES,
      grid: '1', gridColor: '#221F4A',
      'ui.primary': '#5B9CF6', 'ui.bg': '#100E28', 'ui.surface': '#161434', 'ui.border': '#2A2660', 'ui.text': '#E2E2F0', 'ui.bull': '#FFFFFF', 'ui.bear': '#5B9CF6',
    },
  },
];

/** A key's value where no theme sets it: the engine's colour, or a switch's own. */
export const themeDefault = (key: string): string => CHART_THEME.find((t) => t.name === key)?.value ?? EXTRAS[key] ?? '';

/** The theme `theme` is exactly, or null once a colour of it was changed by hand. */
export function themeOf(theme: Record<string, string>): string | null {
  // A switch set back to its default by hand is as good as unset.
  const value = (colors: Record<string, string>, k: string) => (colors[k] ?? EXTRAS[k] ?? '').toLowerCase();
  const same = (t: ThemePreset) => THEME_KEYS.every((k) => value(theme, k) === value(t.colors, k));
  return THEMES.find(same)?.id ?? null;
}

/** A theme's colours over `theme`, the keys it does not set put back to the defaults; the rest (font, time zone) kept. */
export function withTheme(theme: Record<string, string>, preset: ThemePreset): Record<string, string> {
  const out: Record<string, string> = {};
  for (const [k, v] of Object.entries(theme)) if (!THEME_KEYS.includes(k)) out[k] = v;
  return { ...out, ...preset.colors };
}
