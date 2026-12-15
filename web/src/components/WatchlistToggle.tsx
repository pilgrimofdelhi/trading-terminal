/**
 * The chart header's star and flag (components/WatchlistStar), loaded with the
 * first chart rather than with the page.
 */
import { lazy } from 'solid-js';

export const WatchlistToggle = lazy(() => import('./WatchlistStar'));
