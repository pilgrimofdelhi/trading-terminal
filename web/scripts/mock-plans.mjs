/**
 * Edge Lab's finished studies (`/api/edgelab/runs/{id}`) and a paper track: the server's own answers, word for word, on a
 * market made up there (bins/server edgelab/tests.rs `time_the_studies`, tests/tracking.rs `time_the_tracking`, figures
 * cut to two decimals). Tests of the server's hold their keys against these files, so the page is never checked on a shape
 * the server does not send.
 */
import { readFileSync } from 'node:fs';

const read = (name) => JSON.parse(readFileSync(new URL(`./${name}.json`, import.meta.url), 'utf8'));
export const MOCK_MY_ENTRY = read('mock-my-entry');
export const MOCK_PARTS = read('mock-parts');
export const MOCK_WINNERS = read('mock-winners');
/** Three of its cases drawn, by their place in its list. */
export const MOCK_WINNER_STORIES = read('mock-winner-stories');
/** A paper track (Edge Lab → Tracking), and the list with it in. */
export const MOCK_TRACK = read('mock-track');
export const MOCK_TRACKS = { tracks: [{ id: MOCK_TRACK.id, from: MOCK_TRACK.from, startedAt: MOCK_TRACK.startedAt, endedAt: null, current: true }], need: MOCK_TRACK.need, today: '2026-12-25', prices: MOCK_TRACK.day, working: false, trouble: null };
