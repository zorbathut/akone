<script lang="ts" module>
/** One share of the bar: its name, how much of the whole it is, and its colour, a CSS colour. */
export type ShareBarPart = { readonly key: string; readonly name: string; readonly value: number; readonly color: string };
</script>

<script lang="ts">
import { statsPercentText } from "./stats";
import StatsPlot from "./stats-plot.svelte";

let { title, parts }: { title: string; parts: readonly ShareBarPart[] } = $props();

let width = $state(0);
let active = $state<string | undefined>(undefined);

const HEIGHT = 26;
const total = $derived(parts.reduce((sum, part) => sum + part.value, 0));
const placed = $derived.by(() => {
  let x = 0;
  return parts
    .filter((part) => part.value > 0)
    .map((part) => {
      const w = total === 0 ? 0 : (part.value / total) * width;
      const at = { ...part, x, w };
      x += w;
      return at;
    });
});
const keys = $derived(placed.map((part) => part.key));
const tooltip = $derived.by(() => {
  const part = placed.find((entry) => entry.key === active);
  if (part === undefined) {
    return undefined;
  }
  return { lines: [`${part.name}: ${part.value} (${statsPercentText(part.value, total)})`], centre: part.x + part.w / 2, top: HEIGHT + 4 };
});
</script>

<StatsPlot {title} name="card-counts" {keys} {tooltip} bind:active bind:width>
  {#if width > 0}
    <svg {width} height={HEIGHT} aria-hidden="true">
      {#each placed as part (part.key)}
        <rect x={part.x} y={0} width={part.w} height={HEIGHT} fill={part.color} class:dim={active !== undefined && active !== part.key} data-hit={part.key} />
      {/each}
    </svg>
  {/if}
</StatsPlot>

<style>
  rect {
    stroke: var(--bg);
    stroke-width: 1;
  }
  .dim {
    opacity: 0.55;
  }
</style>
