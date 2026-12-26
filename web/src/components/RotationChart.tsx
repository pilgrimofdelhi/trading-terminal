/**
 * Sector rotation: each group's index against NIFTY 50 (lib/rotation), its
 * last six weeks as a trail ending in a dot, on four quarters: Leading top
 * right, Weakening bottom right, Lagging bottom left, Improving top left.
 * Groups move round them clockwise. A dot clicked charts its index.
 */
import { createMemo, createResource, createSignal, For, Show } from 'solid-js';
import { groupIndexOf } from '../lib/markets';
import { average, quadrant, rotation, type Quadrant, type RotationPoint } from '../lib/rotation';
import { tl } from '../lib/i18n';

const COLOUR: Record<Quadrant, string> = { Leading: '#26c281', Weakening: '#f0b429', Lagging: '#ef5350', Improving: '#4c8dff' };

async function closes(symbol: string): Promise<[number, number][]> {
  const res = await fetch(`/api/index/candles?symbol=${symbol}&interval=1d&limit=260`);
  const rows = (await res.json()) as number[][] | { error?: string };
  return Array.isArray(rows) ? rows.map((r) => [r[0]!, r[4]!] as [number, number]) : [];
}

export function RotationChart(props: { kind: 'sector' | 'theme'; names: string[]; onOpen(market: string): void }) {
  // Against the groups' own average (who leads whom) or NIFTY 50 (who beats the market).
  const [bench, setBench] = createSignal<'groups' | 'nifty'>('groups');
  const [series] = createResource(
    () => ({ kind: props.kind, names: props.names }),
    async ({ kind, names }) => {
      const [nifty, ...each] = await Promise.all([closes('NIFTY_50_NSEI'), ...names.map((name) => closes(groupIndexOf(kind, name).slice(6)).catch(() => [] as [number, number][]))]);
      return { nifty: nifty!, groups: names.map((name, i) => ({ name, market: groupIndexOf(kind, name), rows: each[i]! })).filter((g) => g.rows.length > 0) };
    },
  );
  const paths = createMemo(() => {
    const s = series();
    if (!s) return undefined;
    const against = bench() === 'nifty' ? s.nifty : average(s.groups.map((g) => g.rows));
    return s.groups.map((g) => ({ name: g.name, market: g.market, path: rotation(g.rows, against) })).filter((g) => g.path.length > 0);
  });
  const W = 900;
  const H = 420;
  const PAD = 28;
  // The axes span what the paths reach, at least ±2 around 100, centred on 100.
  const span = createMemo(() => {
    const all = (paths() ?? []).flatMap((g) => g.path);
    const dx = Math.max(2, ...all.map((p) => Math.abs(p.ratio - 100))) * 1.1;
    const dy = Math.max(1, ...all.map((p) => Math.abs(p.momentum - 100))) * 1.1;
    return { dx, dy };
  });
  const x = (v: number) => PAD + ((v - 100 + span().dx) / (2 * span().dx)) * (W - 2 * PAD);
  const y = (v: number) => H - PAD - ((v - 100 + span().dy) / (2 * span().dy)) * (H - 2 * PAD);
  const line = (path: RotationPoint[]) => path.map((p) => `${x(p.ratio).toFixed(1)},${y(p.momentum).toFixed(1)}`).join(' ');
  const [hover, setHover] = createSignal<string | null>(null);
  // Labels that would sit on one another are left to the dot's tooltip: the group furthest out keeps its own.
  const labelled = createMemo(() => {
    const placed: { x: number; y: number; w: number }[] = [];
    const keep = new Set<string>();
    const ends = (paths() ?? []).map((g) => ({ name: g.name, p: g.path[g.path.length - 1]! })).sort((a, b) => Math.hypot(b.p.ratio - 100, b.p.momentum - 100) - Math.hypot(a.p.ratio - 100, a.p.momentum - 100));
    for (const e of ends) {
      const at = { x: x(e.p.ratio) + 6, y: y(e.p.momentum) + 3, w: e.name.length * 6.6 };
      if (placed.some((o) => at.x < o.x + o.w && o.x < at.x + at.w && Math.abs(at.y - o.y) < 12)) continue;
      placed.push(at);
      keep.add(e.name);
    }
    return keep;
  });
  return (
    <div class="rrg">
      <div class="rrg-bench">
        <span class="dim">{tl('Against')}</span>
        <button class="tb" classList={{ on: bench() === 'groups' }} data-tip="Compare each group with the average of all groups shown, to see which lead and which lag regardless of the overall market" onClick={() => setBench('groups')}>
          {props.kind === 'theme' ? tl('All themes') : tl('All sectors')}
        </button>
        <button class="tb" classList={{ on: bench() === 'nifty' }} data-tip="Compare each group with NIFTY 50. Groups are equal-weighted and lean toward mid and small caps, so when those lag NIFTY, every group shifts left." onClick={() => setBench('nifty')}>
          NIFTY 50
        </button>
      </div>
      <Show when={!series.loading} fallback={<div class="empty">{tl('Reading each index against NIFTY…')}</div>}>
        <Show when={(paths() ?? []).length} fallback={<div class="empty warn">{tl('No index history yet: the server builds the sector and theme indices with the stocks.')}</div>}>
          <svg viewBox={`0 0 ${W} ${H}`} class="rrg-svg">
            <rect x={W / 2} y={PAD} width={W / 2 - PAD} height={H / 2 - PAD} fill="#26c28114" />
            <rect x={W / 2} y={H / 2} width={W / 2 - PAD} height={H / 2 - PAD} fill="#f0b42914" />
            <rect x={PAD} y={H / 2} width={W / 2 - PAD} height={H / 2 - PAD} fill="#ef535014" />
            <rect x={PAD} y={PAD} width={W / 2 - PAD} height={H / 2 - PAD} fill="#4c8dff14" />
            <line x1={W / 2} y1={PAD} x2={W / 2} y2={H - PAD} class="rrg-axis" />
            <line x1={PAD} y1={H / 2} x2={W - PAD} y2={H / 2} class="rrg-axis" />
            <text x={W - PAD - 4} y={PAD + 12} text-anchor="end" fill={COLOUR.Leading} class="rrg-q">{tl('Leading')}</text>
            <text x={W - PAD - 4} y={H - PAD - 6} text-anchor="end" fill={COLOUR.Weakening} class="rrg-q">{tl('Weakening')}</text>
            <text x={PAD + 4} y={H - PAD - 6} fill={COLOUR.Lagging} class="rrg-q">{tl('Lagging')}</text>
            <text x={PAD + 4} y={PAD + 12} fill={COLOUR.Improving} class="rrg-q">{tl('Improving')}</text>
            <text x={W / 2} y={H - 8} text-anchor="middle" class="rrg-lab">{tl('RS-Ratio: stronger than NIFTY →')}</text>
            <text x={10} y={H / 2} text-anchor="middle" class="rrg-lab" transform={`rotate(-90 10 ${H / 2})`}>{tl('RS-Momentum: gaining →')}</text>
            <For each={paths() ?? []}>
              {(g) => {
                const end = () => g.path[g.path.length - 1]!;
                const c = () => COLOUR[quadrant(end())];
                return (
                  <g class="rrg-g" classList={{ dim: hover() !== null && hover() !== g.name, on: hover() === g.name }} onMouseEnter={() => setHover(g.name)} onMouseLeave={() => setHover(null)} onClick={() => props.onOpen(g.market)}>
                    <title>{`${g.name}: ${quadrant(end())} · RS-Ratio ${end().ratio.toFixed(1)} · RS-Momentum ${end().momentum.toFixed(1)} · click to chart`}</title>
                    <polyline points={line(g.path)} fill="none" stroke={c()} class="rrg-trail" />
                    <For each={g.path.slice(0, -1)}>{(p) => <circle cx={x(p.ratio)} cy={y(p.momentum)} r="1.8" fill={c()} class="rrg-step" />}</For>
                    <circle cx={x(end().ratio)} cy={y(end().momentum)} r="4.5" fill={c()} />
                    <Show when={labelled().has(g.name) || hover() === g.name}>
                      <text x={x(end().ratio) + 6} y={y(end().momentum) + 3} class="rrg-name">{g.name}</text>
                    </Show>
                  </g>
                );
              }}
            </For>
          </svg>
          <p class="rrg-note dim">{tl('Weekly, last 5 weeks as a trail; each group’s equal-weight index against the benchmark chosen above, read against its own last quarter. Hover a dot to follow its path; a hidden name shows on hover. Groups usually turn clockwise: Improving → Leading → Weakening → Lagging. Click a dot to chart it.')}</p>
        </Show>
      </Show>
    </div>
  );
}
