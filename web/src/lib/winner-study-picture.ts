/** The chart's picture with the facts and the table under it, in the chart's own ground and letters: before any frame goes round it. */
import { contrast, parseColour, readable } from './contrast';

export interface PictureCard {
  title: string;
  rows: readonly (readonly [string, string])[];
}
export interface PictureTable {
  title: string;
  head: readonly string[];
  rows: readonly (readonly string[])[];
}

export interface StripName {
  /** Where its pane begins, CSS pixels under the picture's top. */
  top: number;
  text: string;
  /** Its lines, in their colours. */
  lines: readonly (readonly [string, string])[];
}

/** `px`: how many of the picture's pixels make one of the page's. A chart's picture has no legend: `names` says what each strip is. */
export function withFacts(chart: HTMLCanvasElement, px: number, names: readonly StripName[], cards: readonly PictureCard[], table: PictureTable | null): HTMLCanvasElement {
  const [r, g, b] = chart.getContext('2d')!.getImageData(1, 1, 1, 1).data;
  const back = `rgb(${r}, ${g}, ${b})`;
  const on = parseColour(back)!;
  const ink = contrast([0, 0, 0], on) > contrast([255, 255, 255], on) ? '19, 23, 34' : '230, 230, 230';
  const family = getComputedStyle(document.body).fontFamily || 'sans-serif';
  const w = chart.width / px;
  const [pad, line, gap] = [16, 21, 26];
  const measure = document.createElement('canvas').getContext('2d')!;
  const font = (size: number, weight = 400) => `${weight} ${size}px ${family}`;

  // Cards side by side, as many as have room.
  const across = Math.max(1, Math.min(cards.length, Math.floor((w - pad) / 290)));
  const cardW = (w - pad * 2 - gap * (across - 1)) / across;
  const down: number[] = [];
  cards.forEach((c, i) => { const k = Math.floor(i / across); down[k] = Math.max(down[k] ?? 0, 30 + c.rows.length * line); });
  const cardsH = down.reduce((s, h) => s + h + 14, 0);

  // A table wider than the picture is written smaller, not cut.
  let size = 12.5;
  let widths: number[] = [];
  if (table) {
    for (; ; size -= 0.5) {
      measure.font = font(size, 600);
      widths = table.head.map((h, k) => Math.max(measure.measureText(h).width, ...table.rows.map((row) => measure.measureText(row[k] ?? '').width)) + 18);
      if (size <= 6 || widths.reduce((s, x) => s + x, 0) <= w - pad * 2) break;
    }
    const spare = (w - pad * 2 - widths.reduce((s, x) => s + x, 0)) / widths.length;
    if (spare > 0) widths = widths.map((x) => x + Math.min(spare, 40));
  }
  const rowH = size * 1.75;
  const tableH = table ? 32 + rowH * (table.rows.length + 1) + 16 : 0;

  const out = document.createElement('canvas');
  out.width = chart.width;
  out.height = chart.height + (cards.length || table ? Math.round((pad + cardsH + tableH) * px) : 0);
  const c = out.getContext('2d');
  if (!c) throw new Error('this browser will not draw the picture');
  c.fillStyle = back;
  c.fillRect(0, 0, out.width, out.height);
  c.drawImage(chart, 0, 0);
  c.scale(px, px);
  c.textBaseline = 'middle';
  const text = (s: string, x: number, y: number, { size = 12.5, weight = 400, faint = false, right = false, most = Infinity } = {}) => {
    c.font = font(size, weight);
    c.fillStyle = `rgba(${ink}, ${faint ? 0.72 : 1})`;
    c.textAlign = right ? 'right' : 'left';
    let t = s;
    while (t.length > 2 && c.measureText(t).width > most) t = `${t.slice(0, -2).trimEnd()}…`;
    c.fillText(t, x, y);
  };
  const rule = (x: number, y: number, wide: number) => {
    c.fillStyle = `rgba(${ink}, 0.14)`;
    c.fillRect(x, y, wide, 1);
  };
  for (const n of names) {
    let x = 12;
    c.font = font(11.5);
    const wide = c.measureText(n.text).width + n.lines.reduce((s, l) => s + c.measureText(l[0]).width + 10, 0);
    c.globalAlpha = 0.8;
    c.fillStyle = back;
    c.fillRect(x - 4, n.top + 3, wide + 10, 18);
    c.globalAlpha = 1;
    text(n.text, x, n.top + 12, { size: 11.5 });
    x += c.measureText(n.text).width + 10;
    for (const [name, colour] of n.lines) {
      c.fillStyle = readable(colour.slice(0, 7), [on], contrast([0, 0, 0], on) > contrast([255, 255, 255], on) ? [0, 0, 0] : [255, 255, 255]);
      c.fillText(name, x, n.top + 12);
      x += c.measureText(name).width + 10;
    }
  }
  if (!cards.length && !table) return out;
  let y = chart.height / px + pad;
  cards.forEach((card, i) => {
    const [col, row] = [i % across, Math.floor(i / across)];
    const [x, top] = [pad + col * (cardW + gap), y + down.slice(0, row).reduce((s, h) => s + h + 14, 0)];
    text(card.title, x, top + 8, { size: 14, weight: 700, most: cardW });
    card.rows.forEach(([name, value], k) => {
      const at = top + 34 + k * line;
      c.font = font(12.5);
      const room = cardW - c.measureText(value).width - 12;
      text(name, x, at, { faint: true, most: room });
      text(value, x + cardW, at, { right: true });
      rule(x, at + line / 2, cardW);
    });
  });
  y += cardsH;
  if (table) {
    text(table.title, pad, y + 8, { size: 14, weight: 700 });
    y += 32;
    [table.head, ...table.rows].forEach((row, k) => {
      let x = pad;
      row.forEach((cell, i) => {
        text(cell, i ? x + widths[i]! - 9 : x, y + rowH / 2, { size, right: i > 0, faint: k === 0, weight: i === 0 ? 600 : 400 });
        x += widths[i]!;
      });
      rule(pad, y + rowH, x - pad);
      y += rowH;
    });
  }
  return out;
}
