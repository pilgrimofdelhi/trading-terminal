/**
 * Company logos for Indian stocks, copied into the site before it is built:
 * assets/company-logos/NSE/NSE-M&M.png (an SVG, whatever its name) becomes
 * public/logos/nse/M_M.svg, named as the stock's symbol is (`index:M_M_NS`),
 * so the page asks for a stock's logo by its symbol alone (lib/exchanges,
 * MarketLogo). A checkout without the folder builds with no logos.
 */
const FROM = new URL('../assets/company-logos/NSE/', import.meta.url);
const TO = new URL('./public/logos/nse/', import.meta.url);

await Deno.mkdir(TO, { recursive: true });
let copied = 0;
try {
  for await (const entry of Deno.readDir(FROM)) {
    const m = /^NSE-(.+)\.(png|svg)$/i.exec(entry.name);
    if (!entry.isFile || !m) continue;
    const bytes = await Deno.readFile(new URL(encodeURIComponent(entry.name), FROM));
    // Only an SVG is served as one: a real PNG under the name is left out.
    if (!new TextDecoder().decode(bytes.subarray(0, 200)).includes('<svg')) continue;
    const symbol = m[1]!.toUpperCase().replace(/[^A-Z0-9]/g, '_');
    await Deno.writeFile(new URL(`${symbol}.svg`, TO), bytes);
    copied++;
  }
} catch (e) {
  if (!(e instanceof Deno.errors.NotFound)) throw e;
}
console.log(`logos: ${copied} company logos in public/logos/nse`);
