/**
 * A link from someone else's data (an exchange's feed, screener.in, through the server) made safe to put in an
 * `href`: an absolute https address alone, anything else (javascript:, data:, http:, a relative path) dropped. The
 * server checks its own links too (bins/server filings.rs `safe_link`); this is the page's own check.
 */
export function httpsLink(v: unknown): string | null {
  if (typeof v !== 'string' || v.length > 2048) return null;
  try {
    const u = new URL(v.trim());
    return u.protocol === 'https:' && !!u.hostname && !u.username && !u.password ? u.href : null;
  } catch {
    return null;
  }
}
