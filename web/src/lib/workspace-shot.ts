import { workspaceBand } from './workspace-band.ts';

/**
 * A picture of the whole workspace, exactly as it is on screen: the charts are
 * drawn by the GPU in a worker, where a copy of the page's elements would come
 * out blank, so the browser's own tab capture is asked for (it asks you once
 * each time; pick this tab), one frame taken, the capture stopped and the
 * frame saved as a PNG.
 */

/** The frame, cropped to the page where the capture is of this tab (its size matches the window's). */
export async function shootWorkspace(): Promise<void> {
  if (!navigator.mediaDevices?.getDisplayMedia) throw new Error('this browser cannot capture its tab: use Chrome, Edge or a recent Safari');
  const stream = await navigator.mediaDevices.getDisplayMedia({
    video: { displaySurface: 'browser', frameRate: 5 },
    audio: false,
    // Chrome: this tab offered first, and the share bar kept off the picture's moment.
    preferCurrentTab: true,
    selfBrowserSurface: 'include',
  } as DisplayMediaStreamOptions);
  try {
    const video = document.createElement('video');
    video.srcObject = stream;
    video.muted = true;
    await video.play();
    // A frame or two for the picture to settle after the share prompt closes.
    await new Promise((ok) => setTimeout(ok, 350));
    const [w, h] = [video.videoWidth, video.videoHeight];
    if (!w || !h) throw new Error('the capture gave no picture');
    // Only the workspace: the top bar (commands, paper trading…) and the status bar
    // (online, commands…) left out.
    const { top, bottom } = workspaceBand(window.innerHeight, document.querySelector('.topbar')?.getBoundingClientRect().bottom, document.querySelector('.statusbar')?.getBoundingClientRect().top);
    const k = h / window.innerHeight;
    const [y0, y1] = [Math.round(top * k), Math.round(bottom * k)];
    const canvas = document.createElement('canvas');
    canvas.width = w;
    canvas.height = Math.max(1, y1 - y0);
    canvas.getContext('2d')!.drawImage(video, 0, y0, w, canvas.height, 0, 0, w, canvas.height);
    const blob = await new Promise<Blob | null>((ok) => canvas.toBlob(ok, 'image/png'));
    if (!blob) throw new Error('the picture could not be made');
    const a = document.createElement('a');
    const at = new Date();
    const pad = (n: number) => String(n).padStart(2, '0');
    a.href = URL.createObjectURL(blob);
    a.download = `stonky-workspace-${at.getFullYear()}${pad(at.getMonth() + 1)}${pad(at.getDate())}-${pad(at.getHours())}${pad(at.getMinutes())}.png`;
    a.click();
    setTimeout(() => URL.revokeObjectURL(a.href), 10_000);
  } finally {
    for (const t of stream.getTracks()) t.stop();
  }
}

