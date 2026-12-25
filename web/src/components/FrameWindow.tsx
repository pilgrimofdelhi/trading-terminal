/**
 * The Frame window: a picture of a chart or of the workspace on a background,
 * seen as it will be, then copied or saved. What is chosen here is kept
 * (lib/frame) and goes round every picture the camera buttons take from then on,
 * until "No frame". Loaded, and put on the page, the first time it is opened.
 */
import { createEffect, createMemo, createSignal, For, type JSX, onCleanup, onMount, Show, untrack } from 'solid-js';
import { render } from 'solid-js/web';
import { ColorField } from './ColorField';
import { Dialog } from './Dialog';
import { errorText } from '../lib/api';
import { choice, chartColours, compose, forgetImage, image, layoutOf, loadImage, png, resetChoice, setChoice, sheet, takeImage } from '../lib/frame';
import { BACKGROUNDS, FAMILIES, paint } from '../lib/frame-backgrounds';
import { PAD_MAX, type FrameChoice, SHAPES, titleOf, WORDS_MAX } from '../lib/frame-layout';
import { canWrite, type FrameJob, keep } from '../lib/frame-out';
import { Icon } from '../lib/icons';
import { tl, tlf } from '../lib/i18n';
import { handle, setHandle } from '../lib/sheet-identity';
import { toast } from '../lib/toasts';
import './settings-look.css';
import './frame-window.css';

let shut: (() => void) | null = null;

export function openFrameWindow(job: FrameJob): void {
  shut?.();
  const host = document.createElement('div');
  const back = document.activeElement;
  document.body.append(host);
  const dispose = render(() => <FrameWindow {...job} onClose={() => shut?.()} />, host);
  shut = () => {
    shut = null;
    dispose();
    host.remove();
    if (back instanceof HTMLElement && back.isConnected) back.focus({ preventScroll: true });
  };
}

/** A tile's size, in CSS pixels: it is drawn at twice that. */
const TILE = { w: 96, h: 60 };
/** The preview is drawn from a copy this wide at most, or every move of a slider would draw a 4K picture. */
const PREVIEW_WIDE = 1600;

function FrameWindow(props: FrameJob & { onClose(): void }) {
  const [picture, setPicture] = createSignal<HTMLCanvasElement | null>(null);
  const [trouble, setTrouble] = createSignal('');
  const [busy, setBusy] = createSignal(false);
  const [problem, setProblem] = createSignal('');
  let gone = false;
  onCleanup(() => (gone = true));
  props.picture.then((p) => !gone && setPicture(p), (e) => !gone && setTrouble(errorText(e)));
  void loadImage();
  let file!: HTMLInputElement;
  let view!: HTMLDivElement;

  /** The picture small enough to draw at every move, and by how much. */
  const small = createMemo(() => {
    const p = picture();
    if (!p) return null;
    const k = Math.min(1, PREVIEW_WIDE / Math.max(p.width, p.height));
    const copy = sheet(p.width * k, p.height * k);
    const ctx = copy.getContext('2d');
    if (!ctx) return null;
    ctx.imageSmoothingQuality = 'high';
    ctx.drawImage(p, 0, 0, copy.width, copy.height);
    return copy;
  });
  // A button just greyed out or gone gives the focus up to the page: the keys are still this window's, not the chart's beneath.
  const stray = (e: KeyboardEvent) => {
    if (e.target !== document.body || document.querySelector('.cpop')) return;
    e.stopPropagation();
    if (e.key === 'Escape') props.onClose();
  };
  addEventListener('keydown', stray, true);
  onCleanup(() => removeEventListener('keydown', stray, true));
  const [room, setRoom] = createSignal({ w: 0, h: 0 });
  onMount(() => {
    const watch = new ResizeObserver(() => setRoom({ w: view.clientWidth, h: view.clientHeight }));
    watch.observe(view);
    onCleanup(() => watch.disconnect());
  });
  const layout = createMemo(() => (picture() ? layoutOf(picture()!, choice(), props.of) : null));
  /** The size it comes out at. */
  const size = () => {
    const [l, p] = [layout(), picture()];
    if (!p || !l) return null;
    return choice().on ? { w: Math.round(l.width * l.scale), h: Math.round(l.height * l.scale), less: l.scale < 1 } : { w: p.width, h: p.height, less: false };
  };
  let shown!: HTMLCanvasElement;
  let frame = 0;
  createEffect(() => {
    const [p, r, c, l] = [small(), room(), choice(), layout()];
    void image();
    void handle();
    if (!p || !l || !(r.w > 0 && r.h > 0)) return;
    cancelAnimationFrame(frame);
    frame = requestAnimationFrame(() => {
      const whole = c.on ? l : { width: picture()!.width, height: picture()!.height };
      const fit = Math.min(r.w / whole.width, r.h / whole.height);
      const k = Math.min(1, fit * Math.min(2, devicePixelRatio || 1));
      const from = c.on ? compose(p, c, props.of, k / l.scale, l).canvas : p;
      [shown.width, shown.height] = [Math.round(whole.width * k), Math.round(whole.height * k)];
      Object.assign(shown.style, { width: `${Math.floor(whole.width * fit)}px`, height: `${Math.floor(whole.height * fit)}px` });
      const ctx = shown.getContext('2d');
      if (!ctx) return;
      ctx.imageSmoothingQuality = 'high';
      ctx.drawImage(from, 0, 0, shown.width, shown.height);
    });
  });
  onCleanup(() => cancelAnimationFrame(frame));

  /** The whole picture as it is chosen now, at its full size. */
  const made = async (): Promise<Blob> => {
    const p = await props.picture;
    const c = choice();
    if (c.on && c.bg === 'image') await loadImage();
    return png(c.on ? compose(p, c, props.of).canvas : p);
  };
  const said = (title: string) => {
    const s = size();
    toast({ tone: 'info', title, body: s ? tlf('{0} × {1} pixels', s.w, s.h) : undefined }, 5_000);
  };
  const failed = (e: unknown) => toast({ tone: 'warn', title: 'Picture not made', body: errorText(e) });
  const download = async () => {
    if (busy()) return;
    setBusy(true);
    await made().then((blob) => (keep(blob, props.name), said('Picture saved')), failed).finally(() => setBusy(false));
  };
  /** The write is begun in the click, with the promise of the picture: Safari and Chrome allow it only then. */
  const copy = () => {
    if (busy()) return;
    if (!canWrite()) return void download();
    setBusy(true);
    const blob = made();
    navigator.clipboard
      .write([new ClipboardItem({ 'image/png': blob })])
      .then(() => said('Picture copied'), () => blob.then((b) => (keep(b, props.name), said('Not copied: saved as a file instead')), failed))
      .finally(() => setBusy(false));
  };

  const use = (bg: string) => setChoice({ on: true, bg });
  const take = async (f: File | undefined) => {
    file.value = '';
    if (!f) return;
    setProblem('');
    try {
      const kept = await takeImage(f);
      use('image');
      if (!kept) setProblem(tl('This browser would not keep it: it is here until the page is closed.'));
    } catch (e) {
      setProblem(errorText(e));
    }
  };

  /** A background in small. */
  const Swatch = (p: { id: string }) => {
    let canvas!: HTMLCanvasElement;
    createEffect(() => {
      const from = p.id === 'chart' ? small() : null;
      const [plain, own] = [p.id === 'plain' ? choice().plain : '#000000', p.id === 'image' ? image() : null];
      const ctx = canvas.getContext('2d');
      if (ctx) paint(ctx, canvas.width, canvas.height, p.id, { plain, image: own, chart: from ? chartColours(from) : ['#e8ebee', '#22a06b', '#e5484d'] });
    });
    return <canvas ref={canvas} width={TILE.w * 2} height={TILE.h * 2} aria-hidden="true" />;
  };
  /** The group open: that of the background chosen, as the window opens. */
  const YOURS = 'Your own';
  const [group, setGroup] = createSignal<string | null>(untrack(() => (!choice().on ? null : (BACKGROUNDS.find((b) => b.id === choice().bg)?.family ?? YOURS))));
  const Tile = (p: { id: string; label: string }) => {
    const on = () => choice().on && choice().bg === p.id;
    return (
      <button class="fr-tile" classList={{ on: on() }} aria-pressed={on()} data-bg={p.id} onClick={() => use(p.id)}>
        <Swatch id={p.id} />
        <span>{tl(p.label)}</span>
      </button>
    );
  };
  /** A group of the library: its name, a few of it in small and the one chosen; open, its tiles. One open at a time. */
  const Group = (p: { id: string; list: readonly { id: string; label: string }[]; children: JSX.Element }) => {
    const open = () => group() === p.id;
    const mine = () => (choice().on ? p.list.find((b) => b.id === choice().bg) : undefined);
    return (
      <section class="fr-group" classList={{ open: open() }}>
        <button class="fr-head" aria-expanded={open()} data-group={p.id} onClick={() => setGroup(open() ? null : p.id)}>
          <Icon name="chevron" size={14} />
          <b>{tl(p.id)}</b>
          <span class="dim">{mine() ? tl(mine()!.label) : p.list.length}</span>
          <span class="spacer" />
          <For each={p.list.slice(0, 4)}>{(b) => <Swatch id={b.id} />}</For>
        </button>
        <Show when={open()}>{p.children}</Show>
      </section>
    );
  };
  const Slide = (p: { k: 'pad' | 'padY' | 'radius' | 'shadow'; label: string; tip: string; max: number }) => (
    <div class="set-row cs-row">
      <span class="label" data-tip={tl(p.tip)}>
        {tl(p.label)}
      </span>
      <div class="grow set-inline">
        <input type="range" min={0} max={p.max} step={p.max === PAD_MAX ? 0.5 : 5} value={choice()[p.k]} aria-label={tl(p.label)} onInput={(e) => setChoice({ [p.k]: Number(e.currentTarget.value) })} />
        <span class="num dim fr-num">{Math.round((choice()[p.k] / p.max) * 100)}</span>
      </div>
    </div>
  );
  const Flip = (p: { k: 'bar' | 'title' | 'name'; label: string; tip: string }) => (
    <label class="cs-show" data-tip={tl(p.tip)}>
      <span class="set-check">
        <input type="checkbox" role="switch" checked={choice()[p.k]} onChange={() => setChoice({ [p.k]: !choice()[p.k] } as Partial<FrameChoice>)} />
        <span>{tl(p.label)}</span>
      </span>
    </label>
  );
  const chart = () => props.of.kind === 'chart';
  const words = () => (chart() ? (choice().chartFor === props.of.symbol ? choice().chartWords : '') : choice().workspaceWords);

  return (
    <Dialog class="cs-dialog fr-dialog" title={tl('Frame a picture')} cross onClose={() => props.onClose()} onKey={(e) => e.stopPropagation()}>
      <div class="fr-main" role="dialog" aria-label={tl('Frame a picture')}>
        <div class="fr-view" ref={view}>
          <canvas ref={shown} hidden={!picture()} role="img" aria-label={tl('The picture as it will be')} />
          <Show when={!picture()}>
            <p class={trouble() ? 'warn' : 'dim'} role="status">
              {trouble() ? tlf('The picture could not be made: {0}', trouble()) : tl('Making the picture…')}
            </p>
          </Show>
        </div>
        <div class="set-body cs-body fr-side">
          <h3 class="set-sub">{tl('Background')}</h3>
          <button class="fr-none" classList={{ on: !choice().on }} aria-pressed={!choice().on} onClick={() => setChoice({ on: false })}>
            <b>{tl('No frame')}</b>
            <span class="dim">{tl('the picture alone')}</span>
          </button>
          <For each={FAMILIES}>
            {(f) => {
              const list = BACKGROUNDS.filter((b) => b.family === f);
              return (
                <Group id={f} list={list}>
                  <div class="fr-tiles" role="group" aria-label={tl(f)}>
                    <For each={list}>{(b) => <Tile id={b.id} label={b.label} />}</For>
                  </div>
                </Group>
              );
            }}
          </For>
          <Group id={YOURS} list={[{ id: 'plain', label: 'One colour' }, ...(image() ? [{ id: 'image', label: 'My image' }] : [])]}>
          <div class="fr-tiles" role="group" aria-label={tl(YOURS)}>
            <Tile id="plain" label="One colour" />
            <Show when={image()}>
              <Tile id="image" label="My image" />
            </Show>
          </div>
          <div class="fr-own">
            <ColorField alpha={false} title={tl('Background colour')} value={choice().plain} onChange={(v) => setChoice({ on: true, bg: 'plain', plain: v.slice(0, 7) })} />
            <input ref={file} type="file" accept="image/*" hidden aria-label={tl('Background image')} onChange={(e) => void take(e.currentTarget.files?.[0])} />
            <button class="btn" data-tip="Kept in this browser only, never sent anywhere. Up to 20 MB" onClick={() => file.click()}>
              {image() ? tl('Another image…') : tl('My image…')}
            </button>
            <Show when={image()}>
              <button class="btn" onClick={() => void forgetImage()}>
                {tl('Forget it')}
              </button>
            </Show>
          </div>
          </Group>
          <Show when={problem()}>
            <p class="warn" role="alert">
              {tl(problem())}
            </p>
          </Show>

          <fieldset class="fr-more" disabled={!choice().on} aria-label={tl('The frame')}>
            <h3 class="set-sub">{tl('Shape')}</h3>
            <div class="seg-mini fr-shapes" role="group" aria-label={tl('Shape')}>
              <For each={SHAPES}>
                {(s) => (
                  <button classList={{ on: choice().shape === s.id }} aria-pressed={choice().shape === s.id} data-tip={tl(s.tip)} onClick={() => setChoice({ shape: s.id })}>
                    {tl(s.label)}
                  </button>
                )}
              </For>
            </div>
            <h3 class="set-sub">{tl('Padding')}</h3>
            <Slide k="padY" label="Top and bottom" tip="How much background shows over and under the picture. In a fixed shape the sides may grow with it, to keep the shape" max={PAD_MAX} />
            <Slide k="pad" label="Left and right" tip="How much background shows at the picture's sides. In a fixed shape the top and bottom may grow with it, to keep the shape" max={PAD_MAX} />
            <h3 class="set-sub">{tl('Card')}</h3>
            <Slide k="radius" label="Corners" tip="How round the picture's corners are" max={100} />
            <Slide k="shadow" label="Shadow" tip="How far the picture stands off its background" max={100} />
            <Flip k="bar" label="Window bar" tip="A bar with three round buttons over the picture, as a window on a Mac has" />
            <h3 class="set-sub">{tl('Words')}</h3>
            <Flip k="title" label="Title" tip="Over the picture: the symbol, timeframe and exchange of a chart, or your own words" />
            <Show when={choice().title}>
              <input
                class="box fr-words"
                maxLength={WORDS_MAX}
                aria-label={tl('Your own words')}
                placeholder={chart() ? `${props.of.symbol} ${props.of.detail}` : tl('Your own words')}
                value={words()}
                onInput={(e) => setChoice(chart() ? { chartWords: e.currentTarget.value, chartFor: props.of.symbol } : { workspaceWords: e.currentTarget.value })}
              />
              <p class="fr-note dim">{chart() ? tlf('Left empty: the symbol. Your words stay with {0}; another stock’s picture has its own symbol.', props.of.symbol) : titleOf(choice(), props.of) ? tl('Kept for the next picture of the workspace.') : tl('Write something, or there is no title.')}</p>
            </Show>
            <Flip k="name" label="Your name" tip="Under the picture: your name or handle, the same one the Screener's pictures have" />
            <Show when={choice().name}>
              <input class="box fr-words" maxLength={40} aria-label={tl('Your name')} placeholder="@yourname" value={handle()} onChange={(e) => setHandle(e.currentTarget.value)} />
            </Show>
          </fieldset>
        </div>
      </div>
      <footer class="fr-foot">
        <span class="fr-size dim">
          <Show when={size()}>{(s) => <>{tlf('{0} × {1} pixels', s().w, s().h)}{s().less ? `. ${tl('Made smaller: the whole would be past what a browser can draw.')}` : ''}</>}</Show>
          <span>{choice().on ? tl('Your camera buttons use this frame from now on.') : tl('Your camera buttons take the picture alone.')}</span>
        </span>
        <button class="btn" data-tip="The frame as it came: your words, name and image stay" disabled={!choice().on} onClick={resetChoice}>
          {tl('Reset')}
        </button>
        <button class="btn" disabled={!picture()} aria-busy={busy()} onClick={() => void download()}>
          <Icon name="download" size={13} /> {tl('Download')}
        </button>
        <button class="btn primary" disabled={!picture()} aria-busy={busy()} onClick={copy}>
          <Icon name="copy" size={13} /> {tl('Copy')}
        </button>
      </footer>
    </Dialog>
  );
}
