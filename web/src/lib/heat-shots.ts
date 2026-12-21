/**
 * The order book heatmaps' pictures, for the workspace's picture: each heatmap's
 * canvas is drawn by its worker, where the page cannot read it, so the heatmap
 * puts here how to ask its worker for a copy (null where it has none yet).
 */
export const heatShots = new WeakMap<HTMLCanvasElement, () => Promise<ImageBitmap | null>>();
