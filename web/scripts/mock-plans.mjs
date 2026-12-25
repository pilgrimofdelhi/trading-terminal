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
