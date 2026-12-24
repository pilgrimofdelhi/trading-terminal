import { render } from 'solid-js/web';
import { App } from './app/App';
import { send, warmEngine } from './engine/client';
import { loadOtherStreams } from './engine/streams';
import './styles.css';
import { installTooltips } from './lib/tooltip';
import { startLang } from './lib/i18n';
import { collectDiscord, LOCAL_SIGN_IN } from './lib/owner';

// Development only: `__tradoorSend({ t: 'loseGpu', id: 'chart-0', ms: 1500 })` in the console.
if (import.meta.env.DEV) (globalThis as { __tradoorSend?: typeof send }).__tradoorSend = send;

start();

function start(): void {
  // The language first: its words load while the page does.
  startLang();
  installTooltips();
  // A server in local mode turned this browser away: its sign-in loads only then.
  addEventListener(LOCAL_SIGN_IN, () => void import('./components/LocalSignIn').then((m) => m.signInLocally()), { once: true });
  render(() => <App />, document.getElementById('root')!);
  void collectDiscord();

  // What every first screen needs, begun before the layout has loaded to ask for
  // it — once the page is up, so a failure here costs the head start and not the
  // page: a broken lazy import once threw here and left every new visitor blank.
  for (const warm of [warmEngine, loadOtherStreams]) {
    try {
      warm();
    } catch (e) {
      console.warn('tradoor: could not start early', e);
    }
  }
}
