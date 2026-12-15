/// <reference lib="deno.ns" />
/** Uncaught errors told to the reader, and the ones that are not. */
import { assert, assertFalse } from 'jsr:@std/assert@1';
import { quietError } from './errors.ts';

const origin = 'https://stonky.example';

Deno.test("the browser's ResizeObserver notices are not errors of the page's", () => {
  assert(quietError('ResizeObserver loop completed with undelivered notifications.', `${origin}/assets/index.js`, origin, new Set()));
  assert(quietError('ResizeObserver loop limit exceeded', '', origin, new Set()));
});

Deno.test("other sites' scripts and errors already told stay quiet; the page's own are told", () => {
  assert(quietError('Script error.', '', origin, new Set()));
  assert(quietError('boom', 'https://ads.example/x.js', origin, new Set()));
  assert(quietError('boom', `${origin}/a.js`, origin, new Set(['boom'])));
  assertFalse(quietError('boom', `${origin}/a.js`, origin, new Set()));
  assertFalse(quietError("Cannot read properties of undefined (reading 'x')", undefined, origin, new Set()));
});
