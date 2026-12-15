/** The chart a theme draws, small: its background, a few candles each way, and the page's accent under it. Settings → Themes, and a chart's own settings. */
import { For } from 'solid-js';
import { CHART_THEME, UI_THEME } from '../lib/theme';
import type { ThemePreset } from '../lib/themes';

export function ThemePreview(props: { theme: ThemePreset }) {
  const color = (name: string): string => props.theme.colors[name] ?? [...CHART_THEME, ...UI_THEME].find((t) => t.name === name)?.value ?? '#000000';
  const candles = [6, 10, 7, 13, 9, 15, 12, 18];
  // Outlined candles keep their outline, or white ones vanish on a white chart.
  const outline = (up: boolean) => props.theme.colors.candleBorder === '1' ? `inset 0 0 0 1px ${props.theme.colors[up ? 'borderUp' : 'borderDown'] || color(up ? 'bull' : 'bear')}` : undefined;
  return (
    <span class="theme-preview" style={{ background: color('background'), 'border-color': color('ui.border') }}>
      <For each={candles}>{(h, i) => <i style={{ height: `${h * 3}%`, background: color(i() % 3 === 2 ? 'bear' : 'bull'), 'box-shadow': outline(i() % 3 !== 2) }} />}</For>
      <b style={{ background: color('ui.primary') }} />
    </span>
  );
}
