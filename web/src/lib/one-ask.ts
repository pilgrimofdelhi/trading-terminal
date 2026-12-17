/**
 * One question to the server at a time, as a poll wants it, without a stale
 * answer after a change: `ask(false)` (the poll) shares the question on its
 * way; `ask()` (after an order is placed, moved or cancelled) waits for the
 * question on its way — asked before the change — and asks once more after it.
 * Calls while that next one waits share it.
 */
export function oneAsk(run: () => Promise<void>): (fresh?: boolean) => Promise<void> {
  let asking: Promise<void> | null = null;
  let again: Promise<void> | null = null;
  const ask = (fresh = true): Promise<void> => {
    if (asking) {
      if (!fresh) return asking;
      again ??= asking.then(
        () => undefined,
        () => undefined,
      ).then(() => {
        again = null;
        return ask(false);
      });
      return again;
    }
    asking = (async () => {
      try {
        await run();
      } finally {
        asking = null;
      }
    })();
    return asking;
  };
  return ask;
}
