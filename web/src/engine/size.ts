/**
 * A chart's size as the engine draws it: whole device pixels, told again when
 * the box or the pixels change. A box's CSS size is often no whole number of
 * pixels (at a browser zoom of 110%, a screen's 1.25), and a canvas rounded to
 * one is stretched over it, every line a little soft; and a window moved from a
 * Retina screen to another keeps its CSS size, so nothing says "resized".
 */
export function watchSize(box: HTMLElement, told: (width: number, height: number, dpr: number) => void): () => void {
  let last = '';
  let stopped = false;
  const tell = (px?: ResizeObserverSize) => {
    const dpr = devicePixelRatio;
    const r = box.getBoundingClientRect();
    const near = px && Math.abs(px.inlineSize - r.width * dpr) < 2 && Math.abs(px.blockSize - r.height * dpr) < 2;
    const [w, h] = near ? [px.inlineSize / dpr, px.blockSize / dpr] : [r.width, r.height];
    if (last === (last = `${w} ${h} ${dpr}`)) return;
    told(w, h, dpr);
  };
  const observer = new ResizeObserver((entries) => tell(entries.at(-1)?.devicePixelContentBoxSize?.[0]));
  try {
    observer.observe(box, { box: 'device-pixel-content-box' });
  } catch {
    // Safari: the box in CSS pixels.
    observer.observe(box);
  }
  let off = (): void => {};
  const watchRatio = () => {
    if (stopped) return;
    const media = matchMedia(`(resolution: ${devicePixelRatio}dppx)`);
    const changed = () => {
      off();
      tell();
      watchRatio();
    };
    media.addEventListener('change', changed);
    off = () => media.removeEventListener('change', changed);
  };
  watchRatio();
  return () => {
    stopped = true;
    off();
    observer.disconnect();
  };
}
