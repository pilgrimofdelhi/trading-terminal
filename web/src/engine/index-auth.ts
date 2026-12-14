/**
 * The headers the Stonky server knows this browser by (lib/owner `authHeaders`),
 * for its index bars: NSE's bars shorter than a day are served to a signed-in
 * account only (bins/server indices.rs). The engine's worker has no storage of
 * its own to read the session from, so the page sends them once (client.ts).
 */
let held: Record<string, string> = {};

export function setIndexAuth(headers: Record<string, string>): void {
  held = { ...headers };
}

export const indexAuth = (): Record<string, string> => held;
