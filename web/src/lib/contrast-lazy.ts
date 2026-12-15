/**
 * lib/contrast, loaded after the page: it is not needed for the first paint
 * (styles.css holds Stonky's readable shades), and the app's own script is held
 * to a size. Reading `contrastLib()` in an effect or JSX re-runs it once loaded.
 */
import { createSignal } from 'solid-js';
import type * as Contrast from './contrast';

const [lib, setLib] = createSignal<typeof Contrast | null>(null);
let asked = false;

export function contrastLib(): typeof Contrast | null {
  if (!asked) {
    asked = true;
    void import('./contrast').then(setLib);
  }
  return lib();
}
