/** A timeframe typed on the keyboard, as TradingView reads one: `15` is minutes, `4h`, `1D`, `1W`; a bare letter is one of it. */
export function readInterval(text: string): { count: number; unit: string; timeframe: string } | null {
  const m = /^(\d{0,6})\s*([smhdwSHDWM]?)$/.exec(text.trim());
  if (!m || (!m[1] && !m[2])) return null;
  let count = m[1] ? Number(m[1]) : 1;
  // `m` is minutes and `M` months, as the menu writes them.
  let unit = m[2] === 'M' ? 'M' : m[2]!.toLowerCase() || 'm';
  if (count < 1) return null;
  // 60 is an hour and 1440 a day: each has one spelling.
  if (unit === 's' && count % 60 === 0) [count, unit] = [count / 60, 'm'];
  if (unit === 'm' && count % 60 === 0) [count, unit] = [count / 60, 'h'];
  if (unit === 'h' && count % 24 === 0) [count, unit] = [count / 24, 'd'];
  return { count, unit, timeframe: `${count}${unit}` };
}
