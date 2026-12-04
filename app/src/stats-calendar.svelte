<script lang="ts">
import { type StatsCalendarCell, statsCalendarLevel, statsDayDate, statsDayText } from "./stats";
import StatsPlot from "./stats-plot.svelte";

let { title, cells, unit }: { title: string; cells: readonly StatsCalendarCell[]; unit: (value: number) => string } = $props();

const LEVELS = 5;
const LEFT = 18;
const TOP = 14;
const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const WEEKDAYS: readonly [number, string][] = [
  [0, "M"],
  [2, "W"],
  [4, "F"],
];

let width = $state(0);
let active = $state<string | undefined>(undefined);

const weeks = $derived(Math.max(1, ...cells.map((cell) => cell.week + 1)));
const size = $derived(Math.max(4, Math.min(14, (width - LEFT) / weeks)));
const max = $derived(Math.max(0, ...cells.map((cell) => cell.value)));
/** The week each month starts in, for its label. */
const months = $derived(cells.filter((cell) => statsDayDate(cell.day).date === 1).map((cell) => ({ week: cell.week, month: statsDayDate(cell.day).month })));
const keys = $derived(cells.map((cell) => String(cell.day)));
const tooltip = $derived.by(() => {
  const cell = active === undefined ? undefined : cells.find((entry) => String(entry.day) === active);
  if (cell === undefined) {
    return undefined;
  }
  return { lines: [`${statsDayText(cell.day)}: ${unit(cell.value)}`], centre: LEFT + (cell.week + 0.5) * size, top: TOP + 7 * size + 4 };
});
</script>

<StatsPlot {title} name="calendar" {keys} rowStep={7} {tooltip} bind:active bind:width>
  {#if width > 0}
    <svg width={LEFT + weeks * size} height={TOP + 7 * size} aria-hidden="true">
      {#each months as label (label.month)}
        <text class="label" x={LEFT + label.week * size} y={10}>{MONTHS[label.month]}</text>
      {/each}
      {#each WEEKDAYS as [row, text] (row)}
        <text class="label" x={0} y={TOP + (row + 0.75) * size}>{text}</text>
      {/each}
      {#each cells as cell (cell.day)}
        <rect
          x={LEFT + cell.week * size + 1}
          y={TOP + cell.weekday * size + 1}
          width={size - 2}
          height={size - 2}
          rx={2}
          class="level-{statsCalendarLevel(cell.value, max, LEVELS)}"
          class:active={active === String(cell.day)}
          data-hit={String(cell.day)}
        />
      {/each}
    </svg>
  {/if}
</StatsPlot>

<style>
  .label {
    fill: var(--muted);
    font-size: 10px;
  }
  .active {
    stroke: var(--fg);
    stroke-width: 1.5;
  }
  .level-0 {
    fill: var(--chart-grid);
  }
  .level-1 {
    fill: var(--sequential-1);
  }
  .level-2 {
    fill: var(--sequential-2);
  }
  .level-3 {
    fill: var(--sequential-3);
  }
  .level-4 {
    fill: var(--sequential-4);
  }
  .level-5 {
    fill: var(--sequential-5);
  }
</style>
