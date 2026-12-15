/**
 * Which uncaught errors the page does not tell the reader about (App.tsx's
 * `error` listener): another site's script ("Script error.", or its own
 * address), one already told, and the browser's "ResizeObserver loop"
 * notice, which is no error of the page's: a chart or panel resized inside
 * its own resize callback, and the browser delivers the rest next frame.
 * The replay of a paper-trading day showed it as "Something went wrong" over
 * the Trade Journal's trade details.
 */
export function quietError(message: string, filename: string | undefined, origin: string, told: ReadonlySet<string>): boolean {
  return !!(filename && !filename.startsWith(origin)) || /^Script error/.test(message) || /^ResizeObserver loop/.test(message) || told.has(message);
}
