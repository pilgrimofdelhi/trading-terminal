/**
 * Chart settings → Trends: what the trends layer (lib/trend-layer) shows on a
 * stock's chart, and the colour, width and line of each part. The same on an
 * ordinary chart and in the Winner Study.
 */
import './trend-layer.css';
import { For, type JSX, Show } from 'solid-js';
import { ColorField } from './ColorField';
import { NumField } from './controls';
import { tl, tlf } from '../lib/i18n';
import { stockExchange } from '../lib/markets';
import { idle, LIMIT, REST, styleOf, TREND_GROUPS, trendColour, TRENDS_ON, WORDS } from '../lib/trend-options';

const STYLES = [['0', 'Solid'], ['1', 'Dashed'], ['2', 'Dotted']] as const;

export default function TrendsSettings(props: {
  market: string;
  get(k: string): string;
  set(k: string, v: string | null): void;
  Row(p: { label: string; tip?: string; children: JSX.Element }): JSX.Element;
  Group(p: { label: string; tip?: string; on: boolean; flip(): void; children: JSX.Element }): JSX.Element;
}) {
  const Row = props.Row;
  const Group = props.Group;
  const on = (k: string) => props.get(k) === '1';
  const flip = (k: string) => props.set(k, on(k) ? '0' : '1');
  // One it is not set to reads as unset, for the theme's colour to show.
  const look = new Proxy({} as Record<string, string | undefined>, { get: (_, k) => props.get(String(k)) || undefined });
  const Num = (p: { k: string; low: number; high: number; label: string; unit: string }) => (
    <>
      <NumField class="box num" label={p.label} value={Number(props.get(p.k))} onValue={(v) => v >= p.low && v <= p.high && props.set(p.k, String(v))} />
      <span class="dim">{tl(p.unit)}</span>
    </>
  );
  return (
    <>
      <Show when={!stockExchange(props.market) && !/^index:EYE_/.test(props.market)}>
        <p class="trs-note dim">{tl('Trends are drawn on NSE and BSE stocks’ charts.')}</p>
      </Show>
      <Group label="Trends over the 30-week average" tip="Marks where each trend in this stock started and ended, for as far back as your data goes" on={on(TRENDS_ON)} flip={() => flip(TRENDS_ON)}>
        <Row label="A trend is a rise of" tip="The gain a move needs to count as a trend. Anything that ends sooner is a false start">
          <Num k={LIMIT} low={1} high={200} label="A trend is a rise of" unit="% or more" />
        </Row>
        <Row label="A rest is" tip="How long a pause must last, with no new weekly closing high, before it is marked">
          <Num k={REST} low={2} high={52} label="A rest is" unit="weeks or more without a new high" />
        </Row>
        <Row label="Words" tip="Adds names and figures to the marks, such as Start 2, Top and rest 13 wks, −7%">
          <label class="set-check">
            <input type="checkbox" checked={on(WORDS)} onChange={() => flip(WORDS)} />
            <span>{tl('Write what each mark is')}</span>
          </label>
        </Row>
        <For each={TREND_GROUPS}>
          {(g) => (
            <>
              <h3 class="set-sub">{tl(g.name)}</h3>
              <For each={g.items}>
                {(i) => {
                  const shut = () => idle(look, i);
                  return (
                    <Row label={i.name} tip={i.tip}>
                      <label class="set-check">
                        <input type="checkbox" aria-label={tl(i.name)} disabled={shut()} checked={on(i.key)} onChange={() => flip(i.key)} />
                      </label>
                      <Show when={i.styles}>
                        {(styles) => (
                          <select class="box trd-style" aria-label={tlf('{0}: style', tl(i.name))} disabled={!on(i.key)} onChange={(e) => props.set(`${i.key}V`, e.currentTarget.value)}>
                            <For each={styles()}>{([v, name, tip]) => <option value={v} title={tl(tip)} selected={styleOf(look, i.key) === v}>{tl(name)}</option>}</For>
                          </select>
                        )}
                      </Show>
                      <Show when={i.ink}>
                        <ColorField title={tlf('{0} colour', tl(i.name))} disabled={shut() || !on(i.key)} value={trendColour(look, i, props.get)} onChange={(v) => props.set(`${i.key}C`, v)} />
                      </Show>
                      <Show when={i.width !== undefined}>
                        <select class="box trd-pick" aria-label={tlf('{0}: width', tl(i.name))} disabled={shut() || !on(i.key)} onChange={(e) => props.set(`${i.key}W`, e.currentTarget.value)}>
                          <For each={['1', '2', '3', '4']}>{(w) => <option value={w} selected={props.get(`${i.key}W`) === w}>{`${w} px`}</option>}</For>
                        </select>
                      </Show>
                      <Show when={i.line !== undefined}>
                        <select class="box trd-pick" aria-label={tlf('{0}: line', tl(i.name))} disabled={shut() || !on(i.key)} onChange={(e) => props.set(`${i.key}S`, e.currentTarget.value)}>
                          <For each={STYLES}>{([v, label]) => <option value={v} selected={props.get(`${i.key}S`) === v}>{tl(label)}</option>}</For>
                        </select>
                      </Show>
                      <Show when={props.get(`${i.key}C`)}>
                        <button class="btn" data-tip="Go back to the theme colour" onClick={() => props.set(`${i.key}C`, null)}>
                          {tl('Theme’s')}
                        </button>
                      </Show>
                    </Row>
                  );
                }}
              </For>
            </>
          )}
        </For>
      </Group>
    </>
  );
}
