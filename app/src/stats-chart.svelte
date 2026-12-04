<script lang="ts">
import { type ChartBar, type ChartSeries, statsAxis, statsBarsEmpty, statsCumulative, statsPercentText, statsTicksShown } from "./stats";
import StatsPlot from "./stats-plot.svelte";

let {
  name,
  title,
  bars,
  series,
  cumulative,
  fractional = false,
  valueText = (value: number) => String(value),
}: {
  /** For the self-drive: `data-chart`. */
  name: string;
  /** The chart's heading, for a screen reader. */
  title: string;
  bars: readonly ChartBar[];
  series: readonly ChartSeries[];
  /** A line of the running total across the whole height, as a share of the total (`share`) or a count (`count`) in each tooltip; none when absent. */
  cumulative?: "share" | "count";
  /** Values need not be whole, so neither need the axis's steps (minutes, say). */
  fractional?: boolean;
  valueText?: (value: number) => string;
} = $props();

const HEIGHT = 170;
const LEFT = 44;
const RIGHT = 8;
const TOP = 8;
const BOTTOM = 22;
/** The least room a tick label is given, so that labels never overlap. */
const TICK_ROOM = 64;

let width = $state(0);
let active = $state<string | undefined>(undefined);

const totals = $derived(bars.map((bar) => bar.segments.reduce((sum, value) => sum + value, 0)));
const axis = $derived(statsAxis(Math.max(0, ...totals), fractional));
const plotWidth = $derived(Math.max(0, width - LEFT - RIGHT));
const plotHeight = HEIGHT - TOP - BOTTOM;
const step = $derived(bars.length === 0 ? 0 : plotWidth / bars.length);
const gap = $derived(Math.min(2, step * 0.2));
const ticksShown = $derived(statsTicksShown(bars.map((bar) => bar.tick), Math.floor(plotWidth / TICK_ROOM)));
const grand = $derived(totals.reduce((sum, value) => sum + value, 0));
const running = $derived(statsCumulative(totals));
const keys = $derived(bars.map((_, index) => String(index)));

function y(value: number): number {
  return TOP + plotHeight - (value / axis.top) * plotHeight;
}

/** A tick label under its bar, or near an end of the axis flush with that end, so that it is never cut off. */
function tickPlace(centre: number): { readonly x: number; readonly anchor: "start" | "middle" | "end" } {
  if (centre < LEFT + TICK_ROOM / 3) {
    return { x: Math.max(0, centre - step / 2), anchor: "start" };
  }
  if (centre > width - RIGHT - TICK_ROOM / 3) {
    return { x: Math.min(width, centre + step / 2), anchor: "end" };
  }
  return { x: centre, anchor: "middle" };
}

/** Each segment's rectangle, bottom up. */
function stacks(bar: ChartBar): { readonly series: number; readonly y: number; readonly height: number }[] {
  let base = 0;
  const rects: { series: number; y: number; height: number }[] = [];
  bar.segments.forEach((value, index) => {
    if (value > 0) {
      rects.push({ series: index, y: y(base + value), height: y(base) - y(base + value) });
    }
    base += value;
  });
  return rects;
}

const line = $derived(
  cumulative !== undefined && grand > 0
    ? running.map((sum, index) => `${index === 0 ? "M" : "L"}${(LEFT + (index + 1) * step).toFixed(1)},${(TOP + plotHeight - (sum / grand) * plotHeight).toFixed(1)}`).join(" ")
    : "",
);

const tooltip = $derived.by(() => {
  const index = active === undefined ? undefined : Number(active);
  const bar = index === undefined ? undefined : bars[index];
  if (index === undefined || bar === undefined) {
    return undefined;
  }
  const lines = [...bar.tooltip];
  const sum = running[index] ?? 0;
  if (cumulative === "share" && grand > 0) {
    lines.push(`Cumulative: ${statsPercentText(sum, grand)}`);
  } else if (cumulative === "count") {
    lines.push(`Running total: ${valueText(sum)}`);
  }
  return { lines, centre: LEFT + (index + 0.5) * step, top: 0 };
});
</script>

{#if series.length > 1}
  <ul class="legend">
    {#each series as entry (entry.name)}
      <li><span class="swatch" style:background={entry.color}></span>{entry.name}</li>
    {/each}
  </ul>
{/if}
{#if statsBarsEmpty(bars)}
  <p class="muted" data-chart={name} data-chart-empty>Nothing to show here.</p>
{:else}
  <StatsPlot {title} {name} {keys} {tooltip} bind:active bind:width>
    {#if width > 0}
      <svg {width} height={HEIGHT} aria-hidden="true">
        {#each axis.ticks as tick (tick)}
          <line class="grid" x1={LEFT} x2={width - RIGHT} y1={y(tick)} y2={y(tick)} />
          <text class="label" x={LEFT - 6} y={y(tick)} text-anchor="end" dominant-baseline="middle">{valueText(tick)}</text>
        {/each}
        <line class="axis" x1={LEFT} x2={width - RIGHT} y1={TOP + plotHeight} y2={TOP + plotHeight} />
        {#each bars as bar, index (index)}
          {#each stacks(bar) as rect (rect.series)}
            <rect
              x={LEFT + index * step + gap / 2}
              y={rect.y}
              width={Math.max(0.5, step - gap)}
              height={rect.height}
              fill={series[rect.series]?.color}
              class:dim={active !== undefined && active !== String(index)}
            />
          {/each}
          {#if ticksShown[index]}
            {@const place = tickPlace(LEFT + (index + 0.5) * step)}
            <text class="label" x={place.x} y={HEIGHT - 6} text-anchor={place.anchor}>{bar.tick}</text>
          {/if}
        {/each}
        {#if line !== ""}
          <path class="cumulative" d={line} />
        {/if}
        {#each bars as _, index (index)}
          <rect class="hit" x={LEFT + index * step} y={TOP} width={step} height={plotHeight} data-hit={String(index)} />
        {/each}
      </svg>
    {/if}
  </StatsPlot>
{/if}

<style>
  .legend {
    display: flex;
    flex-wrap: wrap;
    gap: 0.2em 1em;
    list-style: none;
    margin: 0 0 0.3em;
    padding: 0;
    font-size: 0.85em;
    color: var(--muted);
  }
  .swatch {
    display: inline-block;
    width: 0.8em;
    height: 0.8em;
    border-radius: 2px;
    margin-right: 0.35em;
    vertical-align: -0.05em;
  }
  .grid {
    stroke: var(--chart-grid);
    stroke-width: 1;
  }
  .axis {
    stroke: var(--chart-axis);
    stroke-width: 1;
  }
  .label {
    fill: var(--muted);
    font-size: 11px;
    font-variant-numeric: tabular-nums;
  }
  .dim {
    opacity: 0.55;
  }
  .cumulative {
    fill: none;
    stroke: var(--series-line);
    stroke-width: 2;
    stroke-dasharray: 4 3;
    pointer-events: none;
  }
  .hit {
    fill: transparent;
  }
</style>
