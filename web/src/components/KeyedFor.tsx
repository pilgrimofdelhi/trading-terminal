/**
 * `For` over rows that are read again and again: each row's elements are kept
 * by its key, and only the figures that changed are redrawn. With plain `For`
 * a refreshed list is all new objects, so every row is taken down and built
 * again: the one under the pointer loses its tip, the logos blink.
 */
import { type Accessor, createMemo, For, type JSX } from 'solid-js';

export function KeyedFor<T>(props: { each: readonly T[]; by: (row: T) => string | number; fallback?: JSX.Element; children: (row: Accessor<T>) => JSX.Element }) {
  const byKey = createMemo(() => {
    const out = new Map<string | number, T>();
    for (const r of props.each) {
      let key = props.by(r);
      // Two rows of one key are both shown.
      for (let n = 2; out.has(key); n++) key = `${props.by(r)}#${n}`;
      out.set(key, r);
    }
    return out;
  });
  const keys = createMemo(() => [...byKey().keys()]);
  return (
    <For each={keys()} fallback={props.fallback}>
      {(key) => {
        // A row on its way out keeps what it last showed.
        const row = createMemo<T>((was) => byKey().get(key) ?? was, byKey().get(key)!);
        return props.children(row);
      }}
    </For>
  );
}
