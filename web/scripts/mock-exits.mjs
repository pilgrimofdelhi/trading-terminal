/**
 * Invented answers of the exit test (`/api/tradebook/exits`, `/exits/rsi` and `/exits/trends`), for the audits and trade-flows: 48 made-up
 * positions whose results under each rule add up to the rules' own figures, one rule clearly better, one clearly worse, the
 * rest within luck; a made-up weekly RSI study with every verdict in it, and made-up uptrends and ways to build a position.
 */
const DAY = 86_400_000;
const dayOf = (t) => new Date(t).toISOString().slice(0, 10);
const NAMES = ['ZENFORGE', 'KAVERITEK', 'ARUNDIA', 'NILGIRIPOW', 'MALABARFIN', 'TEESTACHEM', 'GODAWIRE', 'SARASRAIL', 'KAYNES', 'SINKWELL', 'NEWLEAF', 'BONUSCO'];
const RULES = ['yours', 'held', 'stop8', 'stop10', 'stop15', 'stop20', 'trail20', 'avg50', 'avg50stop15', 'rsi2', 'rsi3'];
const mean = (xs) => (xs.length ? xs.reduce((a, x) => a + x, 0) / xs.length : null);
const middle = (xs) => [...xs].sort((a, b) => a - b).reduce((a, x, i, l) => a + (i === l.length >> 1 || i === (l.length - 1) >> 1 ? x : 0), 0) / (xs.length % 2 ? 1 : 2);

function exits() {
  let h = 777;
  const r = () => (h = (h * 9301 + 49_297) % 233_280) / 233_280;
  const positions = Array.from({ length: 48 }, (_, i) => ({ key: `INE9${10 + i}Z01`, symbol: NAMES[i % NAMES.length], entry: dayOf(Date.UTC(2023, 4, 2) + i * 26 * DAY), price: +(120 + r() * 1500).toFixed(2) }));
  const paid = positions.map(() => 40_000 + Math.round(r() * 160_000));
  // His: small gains and losses, five large winners, four down by over half.
  const his = positions.map((_, i) => (i % 10 === 4 ? 60 + r() * 90 : i % 12 === 7 ? -52 - r() * 30 : (r() - 0.55) * 40));
  const under = (rule, i) => {
    const v = his[i];
    const stop = { stop8: -9, stop10: -11, stop15: -16, stop20: -21, trail20: -19, avg50stop15: -16, rsi2: -16, rsi3: -16 }[rule];
    if (rule === 'yours') return v;
    if (rule === 'held') return v + (r() - 0.5) * 60;
    const early = v > 40 ? v * (rule === 'trail20' ? 0.75 : rule.startsWith('stop') ? 0.95 : 0.45) : v + (r() - 0.45) * 8;
    return stop !== undefined && v < stop ? stop - r() * 2 : early;
  };
  const outcomes = positions.map((p, i) =>
    RULES.map((rule) => {
      const pct = +under(rule, i).toFixed(2);
      const asked = rule === 'avg50' && i === 47;
      // A stop that never came leaves a position held.
      const open = asked || (/^(stop|trail)/.test(rule) ? pct > -8 : i > 41 && (rule === 'yours' || r() < 0.4));
      const days = Math.round(rule === 'held' ? 300 : 12 + r() * 120);
      const later = rule !== 'yours' && rule !== 'held' && i % 8 === 3 ? Math.round(paid[i] * 0.4) : 0;
      const cost = paid[i] - later;
      return { pct, rs: +((cost * pct) / 100).toFixed(2), paid: cost, later, days, nifty: +(days * 0.03).toFixed(2), sold: open || rule === 'held' ? null : dayOf(Date.parse(p.entry) + days * DAY), why: open || rule === 'held' ? null : rule === 'yours' ? 'own' : pct < -10 && rule !== 'avg50' ? (rule === 'trail20' ? 'trail' : 'stop') : rule.startsWith('avg') ? 'average' : rule.startsWith('rsi') ? 'rsi' : 'stop', waited: rule === 'stop10' && i === 7 ? 3 : 0, asked, shaken: /^stop/.test(rule) && pct < -8 && i % 4 === 2 };
    }),
  );
  const top = his.map((_, i) => i).filter((i) => outcomes[i][0].rs > 0).sort((a, b) => outcomes[b][0].rs - outcomes[a][0].rs).slice(0, 5);
  const bad = his.map((_, i) => i).filter((i) => outcomes[i][0].pct <= -50);
  const rules = RULES.map((id, k) => {
    const o = outcomes.map((x) => x[k]);
    const own = outcomes.map((x) => x[0]);
    const part = (keep) => {
      const at = o.map((_, i) => i).filter(keep);
      const avg = mean(at.map((i) => o[i].pct));
      return { n: at.length, avg, gap: avg - mean(at.map((i) => own[i].pct)), rs: at.reduce((a, i) => a + o[i].rs, 0) };
    };
    const order = o.map((_, i) => i).sort((a, b) => o[a].pct - o[b].pct);
    const [wins, losses] = [o.filter((x) => x.pct > 0), o.filter((x) => x.pct <= 0)];
    const gap = mean(o.map((x, i) => x.pct - own[i].pct));
    return {
      id, avg: mean(o.map((x) => x.pct)), median: middle(o.map((x) => x.pct)), won: wins.length, avgGain: mean(wins.map((x) => x.pct)), avgLoss: mean(losses.map((x) => x.pct)), worst: Math.min(...o.map((x) => x.pct)), days: mean(o.map((x) => x.days)),
      nifty: mean(o.map((x) => x.nifty)), ahead: mean(o.map((x) => x.pct - x.nifty)), rs: o.reduce((a, x) => a + x.rs, 0), paid: o.reduce((a, x) => a + x.paid, 0), later: o.reduce((a, x) => a + x.later, 0), laterPositions: o.filter((x) => x.later).length,
      sold: o.filter((x) => x.sold).length, byStop: o.filter((x) => ['stop', 'trail'].includes(x.why)).length, byAverage: o.filter((x) => x.why === 'average').length, byRsi: id === 'rsi2' ? 4 : id === 'rsi3' ? 1 : 0, shaken: /stop|rsi/.test(id) ? o.filter((x) => x.shaken).length : null, waited: o.filter((x) => x.waited).length, waitedSessions: o.reduce((a, x) => a + x.waited, 0), asked: o.filter((x) => x.asked).length,
      topEarly: k ? top.filter((i) => o[i].sold && (!own[i].sold || o[i].sold < own[i].sold)).length : 0, topKept: (top.reduce((a, i) => a + o[i].rs, 0) / top.reduce((a, i) => a + own[i].rs, 0)) * 100, saved: bad.filter((i) => o[i].pct > -50).length, disastersAvg: mean(bad.map((i) => o[i].pct)),
      noLosses: part((i) => !order.slice(0, 3).includes(i)), noGains: part((i) => !order.slice(-3).includes(i)), firstHalf: part((i) => i < 24), secondHalf: part((i) => i >= 24),
      gap: k ? gap : null, ci90: k ? [gap - 4, gap + 4] : null, pValue: k && id !== 'held' ? 0.02 : null, verdict: !k ? '' : id === 'held' ? 'few' : id === 'stop15' ? 'better' : id === 'rsi3' ? 'worse' : 'luck',
    };
  });
  const net = { rules, outcomes, top, disasters: bad.length };
  // Before charges: a little better each.
  const more = (o) => ({ ...o, pct: +(o.pct + 0.3).toFixed(2) });
  const gross = { ...net, outcomes: outcomes.map((x) => x.map(more)), rules: rules.map((x) => ({ ...x, avg: x.avg + 0.3 })) };
  return { asOf: '2026-12-22', from: positions[0].entry, rules: RULES, slippagePct: 0.1, open: 6, stale: 1, left: { parked: 1, action: 1, jump: 0, none: 2, scale: 0 }, positions, net, gross };
}

function study() {
  const f = (n, over, k) => ({ n, avg: over + 2.1, median: over + 1.2, over, up: 50 + over * 2, high: 9 + over + k * 4, low: over - 7 - k * 3, yet: 4 + k * 6, gone: k === 3 ? 5 : 0 });
  const group = (n, over, median = true) => [0, 1, 2, 3].map((k) => ({ ...f(n - k * 9, over * (1 + k * 0.4), k), ...(median ? {} : { median: null }) }));
  const SPANS = [4, 8, 13, 26];
  const tests = (n2, n3, judged) => [2, 3].flatMap((nth) => ['strong', 'firsts'].flatMap((against, a) => SPANS.map((weeks, k) => {
    const gap = nth === 2 ? [-1.4, -2.2][a] * (1 + k * 0.3) : [-0.6, 0.9][a];
    return { nth, against, weeks, n: (nth === 2 ? n2 : n3) - k * 9, gap, ci90: [gap - 1.6, gap + 1.6], held: nth === 3 && k > 2 ? null : gap + 0.4, pValue: judged ? 0.01 : null, verdict: !judged || (nth === 3 && k > 2) ? 'few' : gap > 0 ? 'no' : nth === 2 && a === 1 ? 'worse' : 'luck' };
  })));
  return {
    stocks: 2_312, liquid: 1_104, from: '2018-01-01', to: '2026-12-22', weeks: 469, short: false,
    groups: { first: group(1_843, 1.9), second: group(612, -0.4), third: group(148, 0.7), same: group(612, 6.8), strong2: group(612, 1.0, false), strong3: group(148, 1.3, false) },
    tests: tests(612, 148, true), split: '2024-05-06', wider: { second: group(790, -0.2), third: group(260, 0.3) }, widerGaps: tests(790, 260, false),
    path: { firsts: 1_790, seconds: 604, thirds: 146, dipped: 1_502, roseOn: 676, secondHigher: 498, secondWeaker: 371 },
    years: Array.from({ length: 9 }, (_, i) => ({ year: 2018 + i, n: 40 + ((i * 37) % 90), spans: SPANS.map((_w, k) => (i === 8 && k === 3 ? [0, 0, null, null] : [40 + ((i * 37) % 90) - k * 3, ((i * 53) % 9) - 4.5, ((i * 31) % 7) - 2, ((i * 17) % 8) - 2])) })),
    examples: ['KAYNES', 'MACPOWER', 'RELIANCE', 'TCS'].map((s, i) => ({ symbol: `${s}_NS`, first: dayOf(Date.UTC(2026, 8 - i, 4)), firstRsi: 82.4, second: dayOf(Date.UTC(2026, 9 - i, 16)), secondRsi: 80.9, third: i === 2 ? dayOf(Date.UTC(2026, 9 - i, 30)) : null, between: 9.3 - i * 4, after: [2.4, i ? -5.1 : null, i > 1 ? -8.8 : null, null] })),
    verdict: 'partly',
  };
}

/** Ways to build a position: `up` how strongly the stocks rose, which is what one buy gains by. */
function build(cases, up) {
  const base = { stop: [9, 14, 100, 0, 1, 1], held6: [8, 15, 100, 0, 1, 1], held12: [17, 21, 100, 0, 1, 1] };
  const of = { once: [1, 1, 100, 0, 1, 0.24], daily: [0.72, 0.78, 100, 4.2, 40, 0.24], steps: [0.8, 0.74, 74, 6.1, 2.1, 0.18], both: [0.84, 0.87, 100, 2.6, 41, 0.24], above: [0.79, 0.76, 82, 3.4, 29, 0.2] };
  return {
    planned: 100_000,
    cases,
    readings: ['stop', 'held6', 'held12'].map((id, r) => {
      const young = r === 1 ? 5 : 11;
      const [ret, fall] = base[id];
      return {
        id, n: cases - young, young,
        plans: Object.entries(of).map(([plan, [a, b, put, cost, orders, charges]], k) => {
          const [made, fell] = [ret * a * up, fall * b];
          const [gap, fallGap] = [made - ret * up, fell - fall];
          const few = cases < 100 && r === 2;
          return {
            id: plan, ret: made, median: made - 4, won: Math.round((cases - young) * (0.48 + k * 0.01)), onPut: (made / put) * 100, put, cost: cost * up, fall: fell, deepest: fell * 3.1, fallOnPut: (fell / put) * 100, stopped: id === 'stop' ? Math.round((cases - young) * (0.42 - k * 0.02)) : 0, orders, charges,
            gap: k ? gap : null, ci90: k ? [gap - 1.1, gap + 1.1] : null, halves: k ? [gap - 0.3, gap + 0.3] : [null, null], verdict: !k ? '' : few ? 'few' : k === 1 || k === 2 ? 'lower' : 'luck',
            fallGap: k ? fallGap : null, fallCi90: k ? [fallGap - 0.8, fallGap + 0.8] : null, fallVerdict: !k ? '' : few ? 'few' : k === 3 ? 'luck' : 'smaller',
          };
        }),
      };
    }),
  };
}

function trends() {
  const row = (n, running, year, k, gain) => ({ n, running, alive: [Math.min(97, year * 2.1), Math.min(88, year * 1.6), year, year * 0.6, year * 0.36], middle: year > 50 ? null : Math.round(115 + year * 2.4 + k), old: Math.round(n * 0.7), gain, gainAvg: gain + 19, peak: gain + 26, peakAvg: gain + 48, half: 22 + gain, double: 9 + gain / 2 });
  const pulls = (trends, middle, deep, last) => ({ trends, any: middle > 2 ? 98.4 : 61.2, middle, each: middle + 0.7, aYear: middle > 2 ? 5.1 : 4.2, depth: [deep, deep * 1.5, deep * 2.2], days: [18, 66], deepest: deep * 2.4, last });
  const reading = (id, year, verdict) => ({
    id, all: row(6_412, 640, year, 0, 9), long: pulls(2_310, 6, 8.1, 21.4), failed: pulls(3_610, 1, 8.8, 24.9), open: 492,
    stops: [false, true].flatMap((trail) => [8, 10, 15, 20].map((pct, i) => ({ trail, pct, sold: (trail ? 97 : 52) - i * (trail ? 13 : 11), cut: (trail ? 100 : 88) - i * 5, with: -4.2 - i * 1.4, without: -11.8 }))),
    rises: [row(3_100, 300, year + 1, 0, 8), row(1_900, 190, year - 1, 4, 10), row(1_012, 110, year - 3, 9, 9), row(400, 40, year - 9, 14, 3)],
    years: [2019, 2020, 2021, 2022, 2023, 2024, 2025, 2026].map((y, i) => [y, { ...row(500 + i * 80, i > 4 ? (i - 4) * 160 : 0, [31, 66, 44, 40, 61, 27, 25, 0][i], i, [4, 38, 12, 9, 31, -6, -4, 1][i]), ...(i === 7 ? { alive: [70, 48, null, null, null], middle: null } : i === 6 ? { alive: [66, 45, 25, null, null] } : {}) }]),
    year, ci90: [year - 6, year + 6], verdict,
  });
  const rise = (n, avg, median, over, fall, k) => ({ n, avg, median, over, fall, under: 14 + k * 3, gap: k ? over - 6.1 : null, verdict: ['', 'luck', 'luck', 'down'][k], fallGap: k ? fall[0] - 27.1 : null, fallVerdict: ['', 'luck', 'up', 'up'][k] });
  return {
    stocks: 2_312, known: 1_870, starts: 6_412, inside: 388, from: '2019-07-08', to: '2026-12-18',
    readings: [reading('cross', 39, 'fewer'), reading('fall30', 44, 'unclear')],
    rises: [rise(2_700, 18.2, 7.4, 6.1, [27.1, 49.3], 0), rise(1_610, 19.6, 6.8, 7.2, [30.4, 53.1], 1), rise(880, 17.3, 2.9, 5.4, [35.2, 58.8], 2), rise(350, 9.1, -8.2, -2.7, [43.9, 66.5], 3)],
    build: build(6_412, 1),
  };
}

export const MOCK_EXITS = { ...exits(), build: build(48, 0.6) };
export const MOCK_WEEKLY_RSI = study();
export const MOCK_TRENDS = trends();
