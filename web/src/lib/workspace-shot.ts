import { setPicturing } from '../app/ui';
import { call } from '../engine/client';
import { errorText } from './api';
import { heatShots } from './heat-shots';
import { canWrite, finished, type FrameJob, frameHint, keep, openFrame } from './frame-out';
import { tl, tlf } from './i18n';
import { groundOf, type Head, headOf, paintHead } from './picture-head';
import { dismiss, notice, toast } from './toasts';
import { shotScale, workspaceBand } from './workspace-band';

/**
 * A picture of the whole workspace (what lies between the top bar and the status
 * bar), sharp: the page's elements are drawn again, in a copy, a few times
 * larger than on screen — 4K across, never under twice the page's pixels. The
 * charts and heatmaps are drawn by workers, where the page cannot read them, so
 * each chart's engine draws it again at the size the picture needs, and that
 * goes into the copy in place of the chart's canvases, under its legend,
 * buttons and logo, which the copy has as on screen. What is only for working
 * with is left out: over each chart stands its name and timeframe in place of
 * its toolbar and legend, the drawing tools and the row under it are bare, and
 * cut off where they are the picture's edge.
 *
 * Where that cannot be done the notice offers the browser's own tab capture
 * instead (it asks which tab to share, and gives the screen's pixels only).
 */
export async function shootWorkspace(): Promise<void> {
  const making = notice({ tone: 'info', title: tl('Making the picture…') }, 60_000);
  await saved(taken(), making);
}

const OF = { kind: 'workspace', symbol: '', detail: '' } as const;

/** The workspace's picture, in the frame kept where one is on; `again` opens the Frame window with the same picture. */
function taken(): { shot: Promise<Shot>; again(): void } {
  const job: FrameJob = { of: OF, picture: drawWorkspace(), name: fileName() };
  return { shot: job.picture.then((c) => finished(c, OF)), again: () => openFrame(job) };
}

/** The Frame window at once, the picture in it when it is made. */
export function frameWorkspace(): void {
  openFrame({ of: OF, picture: drawWorkspace(), name: fileName() });
}

/**
 * The same picture to the clipboard. Called straight from a click: Safari and
 * Chrome allow the write only then, so it is given the promise of the picture
 * (lib/capture does the same). Refused, the file is saved instead.
 */
export async function copyWorkspace(): Promise<void> {
  if (!canWrite()) return shootWorkspace();
  const making = notice({ tone: 'info', title: tl('Making the picture…') }, 60_000);
  const got = taken();
  try {
    await navigator.clipboard.write([new ClipboardItem({ 'image/png': got.shot.then((s) => s.blob) })]);
  } catch {
    return saved(got, making);
  }
  dismiss(making);
  const { width, height } = await got.shot;
  toast({ tone: 'info', title: tl('Workspace picture copied'), body: `${tlf('{0} × {1} pixels: paste it anywhere', width, height)}. ${tl(frameHint())}`, action: got.again }, 8_000);
}

/** The picture saved as a file and said so, or why there is none. */
async function saved({ shot, again }: ReturnType<typeof taken>, making: number): Promise<void> {
  try {
    const { blob, width, height } = await shot;
    keep(blob, fileName());
    toast({ tone: 'info', title: tl('Workspace picture saved'), body: `${tlf('{0} × {1} pixels', width, height)}. ${tl(frameHint())}`, action: again }, 8_000);
  } catch (e) {
    console.error('workspace picture failed', e);
    toast({
      tone: 'warn',
      title: tl('Workspace picture not made'),
      body: tlf('{0}. Click here to capture the tab instead (the browser asks which to share).', errorText(e)),
      action: () => void captureTab().catch((err) => err?.name !== 'NotAllowedError' && toast({ tone: 'warn', title: tl('Workspace picture not saved'), body: errorText(err) })),
    }, 20_000);
  } finally {
    dismiss(making);
  }
}

interface Shot {
  blob: Blob;
  width: number;
  height: number;
}

/** The workspace drawn again larger, with its size in pixels. */
async function drawWorkspace(): Promise<HTMLCanvasElement> {
  const root = document.querySelector<HTMLElement>('.shell > main') ?? document.querySelector<HTMLElement>('main');
  if (!root) throw new Error(tl('no workspace on this page'));
  const r = root.getBoundingClientRect();
  if (!(r.width > 0 && r.height > 0)) throw new Error(tl('the workspace has no size'));
  // What is cut off is not counted in how wide the picture is.
  const { left, bottom } = bareEdges(root);
  const scale = shotScale(r.width - left, r.height - bottom);

  // Each chart seen, drawn again by its engine at the picture's size; its heatmap as it stands.
  const charts = new Map<string, Promise<string[]>>();
  const heads = new Map<string, Head>();
  // Asked for in the order sent: each chart is drawn without what is not for pictures, and has it back at once.
  setPicturing(true);
  for (const box of root.querySelectorAll<HTMLElement>('.canvasbox[data-slot]')) {
    const b = box.getBoundingClientRect();
    if (!(b.width > 0 && b.height > 0) || box.getClientRects().length === 0) continue;
    const heats = [...box.querySelectorAll<HTMLCanvasElement>('canvas[data-offscreen]')].map((c) => heatShots.get(c)).filter((f) => !!f);
    const slot = box.dataset.slot!;
    charts.set(slot, Promise.all([
      ...heats.map((f) => f().catch(() => null)),
      call('capture', { id: slot, wide: Math.round(b.width * scale), mark: false }).then(async (s) => {
        const head = await headOf(slot, groundOf(s.picture));
        if (head) heads.set(slot, head);
        return s.picture;
      }),
    ]).then((pictures) => Promise.all(pictures.filter((p) => p !== null).map(dataUrl))));
  }
  setPicturing(false);
  const pictures = new Map<string, string[]>();
  for (const [slot, p] of charts) pictures.set(slot, await p);

  const { domToCanvas } = await import('modern-screenshot');
  const lines = oneLiners(root);
  const covers = headsOver(root, heads, scale);
  const copy = await domToCanvas(root, {
    scale,
    backgroundColor: backgroundOf(root),
    // What a worker draws cannot be read: those canvases are left out and their pictures put in.
    // Markup's handles are for working with, not for the picture; its marks are in it.
    filter: (node) => !(node instanceof HTMLCanvasElement && node.dataset.offscreen !== undefined) && !(node instanceof Element && (node.hasAttribute('data-noshot') || node.matches(TOOLS) || !!node.parentElement?.matches(BARE))),
    features: { restoreScrollPosition: true },
    onCloneEachNode: (node) => {
      if (!(node instanceof HTMLElement)) return;
      // A tick is a property, which the copy's markup does not carry: written as its attribute.
      if (node instanceof HTMLInputElement && (node.type === 'checkbox' || node.type === 'radio')) node.toggleAttribute('checked', node.checked);
      // No scrollbars: a box a pixel short in the copy would show some it does not have on the page.
      if (/auto|scroll/.test(`${node.style.overflow} ${node.style.overflowX} ${node.style.overflowY}`)) node.style.setProperty('scrollbar-width', 'none');
      if (node.dataset.oneline === 'flex') node.style.setProperty('flex-wrap', 'nowrap');
      if (node.dataset.oneline === 'text') node.style.setProperty('white-space', 'nowrap');
      const ground = node.dataset.ground;
      if (ground) {
        node.style.setProperty('background', ground);
        node.style.setProperty('border-color', 'transparent');
      }
      for (const { src, at } of covers.get(node.dataset.heads ?? '') ?? []) {
        const img = document.createElement('img');
        img.src = src;
        img.setAttribute('style', `position:absolute;${at};z-index:4;display:block`);
        node.append(img);
      }
      if (node.dataset.slot === undefined) return;
      const urls = pictures.get(node.dataset.slot);
      if (!urls) return;
      node.prepend(...urls.map((src) => {
        const img = document.createElement('img');
        img.src = src;
        img.setAttribute('style', 'position:absolute;left:0;top:0;width:100%;height:100%;display:block;pointer-events:none');
        return img;
      }));
    },
  }).finally(() => {
    for (const el of lines) delete el.dataset.oneline;
    for (const el of root.querySelectorAll<HTMLElement>('[data-ground], [data-heads]')) {
      delete el.dataset.ground;
      delete el.dataset.heads;
    }
  });
  if (!left && !bottom) return copy;
  const cut = document.createElement('canvas');
  [cut.width, cut.height] = [copy.width - Math.round(left * scale), copy.height - Math.round(bottom * scale)];
  cut.getContext('2d')!.drawImage(copy, -Math.round(left * scale), 0);
  return cut;
}

/** For working with, not for looking at: left out of a picture. */
const TOOLS = '.tabtools, .tab:not(.active), .tab .close, .tab .linkbtn, .chartcol .legend, .pane-tools, .favbar, .dtoolbar, .si-head button';
/** What stays as a bare strip of the chart's own ground, for nothing beside it to move. */
const BARE = '.rail, .rangebar';

/**
 * Each chart's head as a picture over its toolbar, and over its panel's tabs where they are right above it: by
 * the panel's own number, which is written on it. The rails and rows left bare are told the ground they are on.
 */
function headsOver(root: HTMLElement, heads: Map<string, Head>, scale: number): Map<string, { src: string; at: string }[]> {
  const out = new Map<string, { src: string; at: string }[]>();
  for (const col of root.querySelectorAll<HTMLElement>('.chartcol')) {
    const box = col.querySelector<HTMLElement>('.canvasbox[data-slot]');
    const head = heads.get(box?.dataset.slot ?? '');
    const [tabs, bar] = [col.closest<HTMLElement>('.tabs'), col.querySelector<HTMLElement>(':scope > .toolbar')];
    if (!box || !head || !tabs || !bar) continue;
    for (const el of col.querySelectorAll<HTMLElement>(BARE)) el.dataset.ground = head.back;
    const [t, c, b] = [tabs.getBoundingClientRect(), col.getBoundingClientRect(), bar.getBoundingClientRect()];
    const strip = tabs.querySelector('.tabstrip')?.getBoundingClientRect();
    const top = strip && c.top - strip.bottom < 3 ? strip.top : b.top;
    const [w, h] = [c.width, b.bottom - top];
    const canvas = document.createElement('canvas');
    [canvas.width, canvas.height] = [Math.ceil(w * scale), Math.ceil(h * scale)];
    const g = canvas.getContext('2d')!;
    g.scale(scale, scale);
    paintHead(g, head, 0, 0, w, h, box.getBoundingClientRect().left - c.left + 14);
    const id = (tabs.dataset.heads ??= String(out.size + 1));
    // From inside its border, which is where a place in it is counted from.
    const [x, y] = [c.left - t.left - tabs.clientLeft, top - t.top - tabs.clientTop];
    out.set(id, [...(out.get(id) ?? []), { src: canvas.toDataURL(), at: `left:${x}px;top:${y}px;width:${w}px;height:${h}px` }]);
  }
  // Tools shared by several charts, at the workspace's side.
  const any = [...heads.values()][0];
  for (const el of root.querySelectorAll<HTMLElement>('.workspace > .rail')) if (any) el.dataset.ground = any.back;
  return out;
}

/** How much of the picture's left and foot is nothing but bare strips, which are cut off: none where a mark or another panel is in them. */
function bareEdges(root: HTMLElement): { left: number; bottom: number } {
  const r = root.getBoundingClientRect();
  const seen = (sel: string) => [...root.querySelectorAll(sel)].map((el) => el.getBoundingClientRect()).filter((b) => b.width > 0 && b.height > 0);
  const things = [...seen('.canvasbox'), ...seen('.tabs:not(:has(.chartcol))'), ...seen('.mk-art [data-mark]')];
  const left = Math.max(0, ...seen('.rail').filter((b) => b.left - r.left < 8).map((b) => b.right - r.left));
  const bottom = Math.max(0, ...seen('.rangebar').filter((b) => r.bottom - b.bottom < 8).map((b) => r.bottom - b.top));
  return {
    left: things.every((b) => b.left - r.left > left - 2) ? left : 0,
    bottom: things.every((b) => r.bottom - b.bottom > bottom - 2) ? bottom : 0,
  };
}

/**
 * What stands on one line on the page, marked to stay on it in the copy: letters drawn larger are a hair wider
 * or narrower, and a figure that just fitted would go on to a second line, over the row under it.
 */
function oneLiners(root: HTMLElement): HTMLElement[] {
  const out: HTMLElement[] = [];
  const level = (rects: DOMRect[]) => rects.length > 0 && Math.max(...rects.map((r) => r.top)) < Math.min(...rects.map((r) => r.bottom));
  const range = document.createRange();
  for (const el of root.querySelectorAll<HTMLElement>('*')) {
    if (!(el instanceof HTMLElement)) continue;
    const words = [...el.childNodes].some((n) => n.nodeType === Node.TEXT_NODE && n.textContent!.trim() !== '');
    if (!words && el.childElementCount < 2) continue;
    const cs = getComputedStyle(el);
    const flex = cs.display.endsWith('flex') && cs.flexWrap === 'wrap';
    if (!flex && !(words && cs.whiteSpace === 'normal')) continue;
    let rects: DOMRect[];
    if (flex) rects = [...el.children].map((c) => c.getBoundingClientRect());
    else {
      range.selectNodeContents(el);
      rects = [...range.getClientRects()];
    }
    if (!level(rects.filter((r) => r.width > 0 && r.height > 0))) continue;
    el.dataset.oneline = flex ? 'flex' : 'text';
    out.push(el);
  }
  return out;
}

/** The first colour behind `el`, so the picture has no see-through corners. */
function backgroundOf(el: HTMLElement | null): string | undefined {
  for (; el; el = el.parentElement) {
    const c = getComputedStyle(el).backgroundColor;
    if (c && c !== 'transparent' && !/^rgba\(.*,\s*0\)$/.test(c)) return c;
  }
  return undefined;
}

async function dataUrl(picture: ImageBitmap): Promise<string> {
  const canvas = document.createElement('canvas');
  [canvas.width, canvas.height] = [picture.width, picture.height];
  canvas.getContext('2d')!.drawImage(picture, 0, 0);
  picture.close();
  const blob = await new Promise<Blob | null>((ok) => canvas.toBlob(ok, 'image/png'));
  if (!blob) throw new Error(tl('the picture could not be made'));
  return await new Promise((ok, no) => {
    const reader = new FileReader();
    reader.onload = () => ok(reader.result as string);
    reader.onerror = () => no(reader.error);
    reader.readAsDataURL(blob);
  });
}

function fileName(): string {
  const at = new Date();
  const pad = (n: number) => String(n).padStart(2, '0');
  return `stonky-workspace-${at.getFullYear()}${pad(at.getMonth() + 1)}${pad(at.getDate())}-${pad(at.getHours())}${pad(at.getMinutes())}${pad(at.getSeconds())}.png`;
}

/**
 * The browser's own capture of this tab, one frame of it cropped to the
 * workspace: only the screen's CSS pixels (half a Retina screen's), and the
 * browser asks which tab to share, so it is the fallback only. Called from a
 * click, which the browser asks for.
 */
async function captureTab(): Promise<void> {
  if (!navigator.mediaDevices?.getDisplayMedia) throw new Error(tl('this browser cannot capture its tab: use Chrome, Edge or a recent Safari'));
  const stream = await navigator.mediaDevices.getDisplayMedia({
    video: { displaySurface: 'browser', frameRate: 5 },
    audio: false,
    // Chrome: this tab offered first.
    preferCurrentTab: true,
    selfBrowserSurface: 'include',
  } as DisplayMediaStreamOptions);
  try {
    // Markup's toolbar and handles out of the way (markup.css).
    document.documentElement.toggleAttribute('data-shooting', true);
    // The charts' own lines that are not for pictures too: drawn without them for as long as it takes.
    setPicturing(true);
    const video = document.createElement('video');
    video.srcObject = stream;
    video.muted = true;
    await video.play();
    // A frame or two for the picture to settle after the share prompt closes.
    await new Promise((ok) => setTimeout(ok, 350));
    const [w, h] = [video.videoWidth, video.videoHeight];
    if (!w || !h) throw new Error(tl('the capture gave no picture'));
    const { top, bottom } = workspaceBand(window.innerHeight, document.querySelector('.topbar')?.getBoundingClientRect().bottom, document.querySelector('.statusbar')?.getBoundingClientRect().top);
    const k = h / window.innerHeight;
    const [y0, y1] = [Math.round(top * k), Math.round(bottom * k)];
    const canvas = document.createElement('canvas');
    canvas.width = w;
    canvas.height = Math.max(1, y1 - y0);
    canvas.getContext('2d')!.drawImage(video, 0, y0, w, canvas.height, 0, 0, w, canvas.height);
    const { blob, width, height } = await finished(canvas, OF);
    keep(blob, fileName());
    toast({ tone: 'info', title: tl('Workspace picture saved'), body: tlf('{0} × {1} pixels', width, height) }, 5_000);
  } finally {
    document.documentElement.removeAttribute('data-shooting');
    setPicturing(false);
    for (const t of stream.getTracks()) t.stop();
  }
}
