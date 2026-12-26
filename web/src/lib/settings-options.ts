/** What Settings has and where, for its search: each by the words on its row or heading (components/Settings goes to
 *  the one that says them), with the others a reader might type. */
import { FIELDS } from './trade';

export interface SettingsOption {
  section: string;
  label: string;
  words?: string;
}

const on = (section: string, list: [label: string, words?: string][]): SettingsOption[] => list.map(([label, words]) => ({ section, label, words }));

export const SETTINGS_OPTIONS: readonly SettingsOption[] = [
  ...on('account', [['Account', 'sign in out login telegram discord user name']]),
  ...on('telegram', [
    ['Telegram', 'phone alerts messages bot'],
    ['Discord', 'alerts messages'],
    ['Browser notifications', 'push alerts device phone'],
    ['Messages stay', 'telegram delete clear old'],
    ['Sounds', 'audio noise volume mute'],
    ['Alerts', 'sound volume'],
    ['Liquidations', 'sound volume'],
    ['Big trades', 'sound volume tape'],
    ['At most', 'sounds a second burst'],
  ]),
  ...on('trading', [['Trading accounts', 'exchange api key connect'], ['MTF list', 'margin funding leverage upload csv']]),
  ...on('broker', [['Broker (Dhan)', 'token connect live data'], ['How to get a new token', 'dhan expired access']]),
  ...on('rules', [['Capital', 'money account size'], ...FIELDS.filter((f) => f.key !== 'capital').map((f): [string, string] => [f.label, `${f.group} rule`]), ['Today’s mode', 'off confirm auto paper']]),
  ...on('general', [
    ['Language', 'english translate'],
    ['Workspace name'],
    ['Time zone', 'clock ist utc hours'],
    ['Mouse wheel zoom', 'scroll smooth steps'],
    ['Page text', 'size font bigger smaller scale'],
    ['Chart text (px)', 'size font bigger smaller'],
    ['Bold', 'heavy text weight'],
    ['Charts', 'chart settings legend watermark grid'],
    ['Footprints in this browser', 'record storage delete'],
    ['Candle history in this browser', 'storage space delete cache'],
  ]),
  ...on('themes', [
    ['Themes', 'colour color dark light white'],
    ['Font', 'typeface letters mono sans'],
    ['Candles and line', 'colour color up down body wick border'],
    ['Indicators', 'colour color palette'],
    ['Indicator colours', 'color palette'],
    ['Page', 'colour color background text border accent'],
  ]),
  ...on('layouts', [['Layouts', 'save open file recommended workspace']]),
  ...on('export', [['Picture', 'photo avatar image'], ['Handle', 'name twitter x']]),
  ...on('advanced', [['Browser id', 'owner device copy'], ['Exchanges', 'list crypto'], ['Start over', 'reset workspace default']]),
];

/** Those that have every word typed: by their own words first. */
export function findSettings(query: string, translate: (s: string) => string, shown: (section: string) => boolean): SettingsOption[] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  if (!words.length) return [];
  const has = (text: string) => words.every((w) => text.toLowerCase().includes(w));
  const all = SETTINGS_OPTIONS.filter((o) => shown(o.section));
  const own = all.filter((o) => has(`${o.label} ${translate(o.label)}`));
  return [...own, ...all.filter((o) => !own.includes(o) && has(`${o.label} ${translate(o.label)} ${o.words ?? ''}`))];
}
