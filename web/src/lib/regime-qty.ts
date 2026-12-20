/**
 * The market regime's sizing sum, alone (no Solid, no fetch): lib/trade, lib/ticket-flow and lib/regime share it.
 * The server's `regime_qty` (crates/engine sizing.rs) is the same sum, tested on the same vectors
 * (crates/engine/src/regime-vectors.json).
 */

/** A quantity scaled by the regime: ⌊qty × multiplier⌋ (held to 0–1; not a number: unscaled), never below one share nor above what it was. */
export function scaledQty(qty: number, multiplier: number): number {
  if (!(qty > 0)) return 0;
  if (!Number.isFinite(multiplier)) return qty;
  return Math.min(qty, Math.max(1, Math.floor(qty * Math.min(1, Math.max(0, multiplier)) + 1e-9)));
}

/** The risk's shares after the regime: scaled only by a multiplier under 1 (null: none in force, or the switch off). */
export const regimeQty = (qty: number, multiplier: number | null | undefined): number => (multiplier != null && multiplier < 1 ? scaledQty(qty, multiplier) : qty);

/** The rupees at risk a percent of capital puts up, the shares that risk buys and the notional cap, in the server's order: the regime scales the risk's shares, then the cap binds. */
export function riskShares(budget: number, perShare: number, entry: number, maxNotional: number | null, multiplier: number | null | undefined): { qty: number; full: number; capped: boolean } {
  if (!(budget > 0) || !(perShare > 0) || !(entry > 0)) return { qty: 0, full: 0, capped: false };
  const byRisk = Math.floor(budget / perShare + 1e-9);
  const scaled = regimeQty(byRisk, multiplier);
  const byNotional = maxNotional !== null && maxNotional > 0 ? Math.floor(maxNotional / entry + 1e-9) : Number.POSITIVE_INFINITY;
  return { qty: Math.max(0, Math.min(scaled, byNotional)), full: Math.max(0, Math.min(byRisk, byNotional)), capped: byNotional < scaled };
}
