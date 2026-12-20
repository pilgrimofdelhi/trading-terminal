import { assertEquals } from 'jsr:@std/assert';
import { httpsLink } from './safe-link.ts';

Deno.test('a filing link: https alone, nothing that runs or hides', () => {
  assertEquals(httpsLink('https://nsearchives.nseindia.com/corporate/x.pdf'), 'https://nsearchives.nseindia.com/corporate/x.pdf');
  assertEquals(httpsLink(' https://www.bseindia.com/a b.pdf '), 'https://www.bseindia.com/a%20b.pdf');
  for (const bad of ['javascript:alert(1)', ' JavaScript:alert(1)', 'data:text/html,<script>alert(1)</script>', 'http://www.nseindia.com/x.pdf', '/corporate/x.pdf', '//evil.example/x', 'https://user:pw@evil.example/', '', null, 42, `https://x.example/${'a'.repeat(3000)}`]) {
    assertEquals(httpsLink(bad), null, String(bad));
  }
});
