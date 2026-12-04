<script lang="ts">
// What every chart of Statistics shares: the plot is one control (a button with nothing of a button's look) whose marks carry `data-hit`; a mouse shows a mark's tooltip on hover, a tap (touch or pen) toggles it, the arrow keys step through the marks and Escape puts the tooltip away before it leaves the screen. The tooltip is announced as it changes, and kept inside the chart.
import type { Snippet } from "svelte";
import { statsHit, statsKeyStep, statsTooltipLeft } from "./stats";

let {
  title,
  name,
  keys,
  rowStep,
  active = $bindable(),
  width = $bindable(0),
  tooltip,
  children,
}: {
  /** What the chart is, for a screen reader. */
  title: string;
  /** For the self-drive: `data-chart`. */
  name: string;
  /** Every mark's `data-hit`, in the order the arrow keys step through them. */
  keys: readonly string[];
  /** How many marks ↑ and ↓ move (a week in the calendar); without it they are left to scroll the page. */
  rowStep?: number;
  active?: string;
  width?: number;
  /** The active mark's tooltip: its lines, the x it is centred over, and how far down the chart it sits. */
  tooltip: { readonly lines: readonly string[]; readonly centre: number; readonly top: number } | undefined;
  children: Snippet;
} = $props();

let pointer = $state("mouse");
let tooltipWidth = $state(0);

// A mark's tooltip goes when the marks change (another range, measure, year or scope): the mark it was for is gone.
$effect.pre(() => {
  void keys;
  active = undefined;
});

function over(event: PointerEvent): void {
  pointer = event.pointerType;
  if (pointer === "mouse") {
    active = statsHit(event);
  }
}

function tapped(event: MouseEvent): void {
  if (pointer !== "mouse") {
    const hit = statsHit(event);
    active = active === hit ? undefined : hit;
  }
}

function leave(event: PointerEvent): void {
  if (event.pointerType === "mouse") {
    active = undefined;
  }
}

function keyed(event: KeyboardEvent): void {
  if (event.key === "Escape" && active !== undefined) {
    // The tooltip goes first; the next Escape leaves the screen.
    event.preventDefault();
    event.stopPropagation();
    active = undefined;
    return;
  }
  const at = active === undefined ? -1 : keys.indexOf(active);
  const next = statsKeyStep(event.key, at < 0 ? undefined : at, keys.length, rowStep);
  if (next !== undefined) {
    event.preventDefault();
    active = keys[next];
  }
}
</script>

<div class="plot-box" data-chart={name} bind:clientWidth={width}>
  <button type="button" class="plot" aria-label={title} onpointerleave={leave} onpointerover={over} onpointerdown={(event) => (pointer = event.pointerType)} onclick={tapped} onkeydown={keyed}>
    {@render children()}
  </button>
  <div
    class="tooltip"
    class:shown={tooltip !== undefined}
    style:left="{tooltip === undefined ? 0 : statsTooltipLeft(tooltip.centre, tooltipWidth, width)}px"
    style:top="{tooltip?.top ?? 0}px"
    bind:clientWidth={tooltipWidth}
    role="status"
    aria-live="polite"
    data-chart-tooltip={tooltip === undefined ? undefined : ""}
  >
    {#if tooltip !== undefined}
      {#each tooltip.lines as text, index (index)}
        <div>{text}</div>
      {/each}
    {/if}
  </div>
</div>

<style>
  .plot-box {
    position: relative;
    width: 100%;
  }
  .plot {
    display: block;
    width: 100%;
    padding: 0;
    border: none;
    border-radius: 0;
    background: none;
    color: inherit;
    cursor: default;
    min-height: 0;
  }
  .plot:focus-visible {
    outline: 2px solid var(--accent);
  }
  .plot :global(svg) {
    display: block;
    touch-action: pan-y;
  }
  .tooltip {
    position: absolute;
    transform: translateX(-50%);
    box-sizing: border-box;
    max-width: 100%;
    width: max-content;
    padding: 0.35em 0.6em;
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--panel);
    font-size: 0.85em;
    pointer-events: none;
    z-index: 1;
  }
  .tooltip:not(.shown) {
    visibility: hidden;
  }
</style>
