/**
 * The Screener's Export: a screen's list as pictures to share (lib/sheet-draw)
 * or as a CSV, in the order and with the filter the panel shows. One request
 * (`/api/screens/export`, the owner's alone) brings every figure; a long list
 * is cut into pages of 25 at most, each its own PNG named for the screen, the
 * day and the page. Loaded with the first export.
 */
import { json } from './api';
import { stockLogoUrl } from './exchanges';
import { avatar, handle } from './sheet-identity';
import { image, inkOf, drawSheet, loadFonts } from './sheet-draw';
import { dateLine, extremeOf, factsOf, fileName, inOrder, paginate, sheetCsv, type SheetAnswer } from './sheet-rows';

export interface ExportAsk {
  exchange: string;
  screen: string;
  /** The markets as the panel shows them: filtered and sorted. Null for the server's whole list, the last close's (the panel's is live, and that is not exported). */
  markets: readonly string[] | null;
  /** Setup quality by market (lib/quality), when the Screener shows it: a column of the CSV alone. */
  quality?: Readonly<Record<string, number>>;
}

/** A file offered to the browser to keep. */
function keep(blob: Blob, name: string): void {
  const url = URL.createObjectURL(blob);
  const link = document.createElement('a');
  link.href = url;
  link.download = name;
  link.click();
  setTimeout(() => URL.revokeObjectURL(url), 30_000);
}

async function answerFor(ask: ExportAsk): Promise<SheetAnswer & { rows: SheetAnswer['rows'] }> {
  const a = await json<SheetAnswer>(`/api/screens/export?exchange=${encodeURIComponent(ask.exchange)}&screen=${encodeURIComponent(ask.screen)}`);
  return { ...a, rows: ask.markets ? inOrder(a.rows, ask.markets) : a.rows };
}

/** The list as a CSV file; how many stocks it holds. */
export async function exportCsv(ask: ExportAsk): Promise<{ files: number; stocks: number }> {
  const a = await answerFor(ask);
  // A byte-order mark, so a spreadsheet reads the names as UTF-8.
  keep(
    new Blob(['\uFEFF', sheetCsv(a.rows, extremeOf(a.screen.id), ask.quality)], {
      type: 'text/csv;charset=utf-8',
    }),
    fileName(a.screen.name, a.asOf, 'csv'),
  );
  return { files: 1, stocks: a.rows.length };
}

/** The list as pictures, a page of 25 at most each; how many files and stocks. */
export async function exportImages(ask: ExportAsk): Promise<{ files: number; stocks: number }> {
  const [a] = await Promise.all([answerFor(ask), loadFonts()]);
  const ext = extremeOf(a.screen.id);
  const pic = avatar();
  const [face, wordmark, ...logos] = await Promise.all([
    pic ? image(pic) : Promise.resolve(null),
    image('/stonky-logo.png'),
    ...a.rows.map((r) => {
      const url = stockLogoUrl(r.market);
      return url ? image(url) : Promise.resolve(null);
    }),
  ]);
  const logoBy = new Map(a.rows.map((r, i) => [r.market, logos[i] ?? null]));
  const pages = paginate(a.rows);
  const facts = factsOf(a.rows, ext);
  const ink = inkOf();
  let first = 1;
  for (const [i, rows] of pages.entries()) {
    const canvas = drawSheet({
      title: a.screen.name,
      date: dateLine(a),
      facts,
      ext,
      all: a.rows,
      rows,
      first,
      page: i + 1,
      pages: pages.length,
      ink,
      avatar: face,
      handle: handle(),
      logos: logoBy,
      wordmark,
    });
    first += rows.length;
    const blob = await new Promise<Blob>((resolve, reject) => canvas.toBlob((b) => (b ? resolve(b) : reject(new Error('the picture was not made'))), 'image/png'));
    keep(blob, fileName(a.screen.name, a.asOf, 'png', i + 1, pages.length));
    // A moment between files: a browser takes several downloads in a row more kindly.
    if (i < pages.length - 1) await new Promise((r) => setTimeout(r, 350));
  }
  return { files: pages.length, stocks: a.rows.length };
}
