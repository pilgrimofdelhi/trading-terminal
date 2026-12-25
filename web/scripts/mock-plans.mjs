/**
 * A finished swing plans run (`/api/edgelab/runs/{id}`): the server's own answer, word for word, on a market made up
 * there (bins/server edgelab/tests.rs `time_the_swing_plans`, figures cut to two decimals). A test of the server's holds
 * its keys against this file, so the page is never checked on a shape the server does not send.
 */
import { readFileSync } from 'node:fs';

export const MOCK_PLANS = JSON.parse(readFileSync(new URL('./mock-plans.json', import.meta.url), 'utf8'));
/** My exit plan's, made and held the same way. */
export const MOCK_MY_EXIT = JSON.parse(readFileSync(new URL('./mock-my-exit.json', import.meta.url), 'utf8'));
/** And my entry and exit's. */
export const MOCK_MY_ENTRY = JSON.parse(readFileSync(new URL('./mock-my-entry.json', import.meta.url), 'utf8'));
/** A paper track (Edge Lab → Tracking), and the list with it in. */
export const MOCK_TRACK = JSON.parse(readFileSync(new URL('./mock-track.json', import.meta.url), 'utf8'));
export const MOCK_TRACKS = { tracks: [{ id: MOCK_TRACK.id, from: MOCK_TRACK.from, startedAt: MOCK_TRACK.startedAt, endedAt: null, current: true }], need: MOCK_TRACK.need, today: '2026-12-25', prices: MOCK_TRACK.day, working: false, trouble: null };
/** And buying in parts's. */
export const MOCK_PARTS = JSON.parse(readFileSync(new URL('./mock-parts.json', import.meta.url), 'utf8'));
