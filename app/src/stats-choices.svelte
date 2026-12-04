<script lang="ts" generics="T extends string">
// A row of buttons choosing one of `options`, the chosen one pressed: a chart's range, or what it measures.
let { name, options, labels, value, onChoose }: { name: string; options: readonly T[]; labels: Readonly<Record<T, string>>; value: T; onChoose: (next: T) => void } = $props();
</script>

<div class="choices">
  {#each options as option (option)}
    <button type="button" class="choice" aria-pressed={value === option} data-action="{name}:{option}" onclick={() => onChoose(option)}>{labels[option]}</button>
  {/each}
</div>
