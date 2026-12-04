<script lang="ts">
import type { AppModel } from "./app-model.svelte";
import type { Stats, StatsPassed } from "./generated/ipc";
import { cardsText, homePageEscapeLeaves } from "./home-model";
import {
  type ChartSeries,
  STATS_BAND_SERIES,
  STATS_BUTTON_SERIES,
  STATS_CAP_LABELS,
  STATS_CAPS,
  STATS_COLORS,
  STATS_KIND_LABELS,
  STATS_KINDS,
  STATS_RANGE_LABELS,
  STATS_RANGES,
  STATS_SHARE_LABELS,
  type StatsCap,
  type StatsMeasure,
  type StatsRange,
  type StatsShareKey,
  type StatsView,
  statsButtonBars,
  statsCalendarCells,
  statsCalendarValues,
  statsCalendarYears,
  statsCardsTotal,
  statsDayText,
  statsDifficultyBars,
  statsDueBars,
  statsDurationBars,
  statsDurationText,
  statsHourBars,
  statsMaturityBars,
  statsPassedOf,
  statsPassedText,
  statsPercentText,
  statsPredictedText,
  statsRetrievabilityBars,
  statsReviewsBars,
  statsReviewsSummary,
  statsReviewsText,
  statsRollingText,
  statsShares,
  statsStartedBars,
  statsToday,
} from "./stats";
import StatsCalendar from "./stats-calendar.svelte";
import StatsChart from "./stats-chart.svelte";
import StatsChoices from "./stats-choices.svelte";
import StatsShareBar from "./stats-share-bar.svelte";

let { app, view }: { app: AppModel; view: StatsView } = $props();

const data = $derived(view.data);
/** The figures on screen: those loaded, or while another scope loads, those before. */
const stats = $derived<Stats | undefined>(data.kind === "ready" ? data.stats : data.kind === "loading" ? data.shown : undefined);
const decks = $derived(
  (app.model.status?.decks ?? [])
    .filter((deck) => !deck.filtered)
    .map((deck) => ({ id: deck.deck_id, name: deck.name }))
    .sort((a, b) => a.name.localeCompare(b.name)),
);

// What each chart shows: reset each time the screen opens.
let dueRange = $state<StatsRange>("month");
let dueBacklog = $state(false);
/** The year the calendar shows when stepped to one; undefined opens on the latest year with a review. */
let calendarYear = $state<number | undefined>(undefined);
let reviewsRange = $state<StatsRange>("month");
let reviewsMeasure = $state<StatsMeasure>("count");
let separateInactive = $state(false);
let intervalsCap = $state<StatsCap>("most");
let stabilityCap = $state<StatsCap>("most");
let hoursRange = $state<StatsRange>("month");
let buttonsRange = $state<StatsRange>("month");
let startedRange = $state<StatsRange>("month");
let maturityRange = $state<StatsRange>("year");

// Another scope's figures: the calendar's year is the one that depends on what is there, so it opens again on the latest with a review.
$effect.pre(() => {
  void view.deckId;
  calendarYear = undefined;
});

const KIND_SERIES: readonly ChartSeries[] = STATS_KINDS.map((kind) => ({ name: STATS_KIND_LABELS[kind], color: STATS_COLORS[kind] }));
const CARDS_SERIES: readonly ChartSeries[] = [{ name: "Cards", color: STATS_COLORS.plain }];
const REVIEWS_SERIES: readonly ChartSeries[] = [{ name: "Reviews", color: STATS_COLORS.plain }];
const SHARE_COLORS: Readonly<Record<StatsShareKey, string>> = {
  ...STATS_COLORS,
  learning: STATS_COLORS.learn,
  relearning: STATS_COLORS.relearn,
};
const STATS_MEASURES: readonly StatsMeasure[] = ["count", "time"];
const STATS_MEASURE_LABELS: Readonly<Record<StatsMeasure, string>> = { count: "Count", time: "Time" };
const DURATIONS = [
  ["intervals", "Intervals", "From the last review until recall falls below the threshold."],
  ["stability", "Stability", "From the last review until recall falls to 90%."],
] as const;
const RETENTION_ROWS = [
  ["today", "Today"],
  ["yesterday", "Yesterday"],
  ["week", "Last week"],
  ["month", "Last month"],
  ["year", "Last year"],
  ["all", "All"],
] as const;

function capSet(key: "intervals" | "stability", cap: StatsCap): void {
  if (key === "intervals") {
    intervalsCap = cap;
  } else {
    stabilityCap = cap;
  }
}

function report(error: unknown): void {
  console.error(error);
}

function back(): void {
  app.statsController()?.back();
}

/** Escape goes back to Home, as on Home's pages: not from inside a field (the scope picker), where Escape is the field's own. A chart with a tooltip up takes Escape first. */
function keyDown(event: KeyboardEvent): void {
  if (event.key === "Escape" && homePageEscapeLeaves(event.target instanceof HTMLElement ? event.target.tagName : undefined)) {
    event.preventDefault();
    back();
  }
}

function scopeChanged(select: HTMLSelectElement): void {
  // The picker lets go of the focus once a scope is chosen, so that Escape goes back again.
  select.blur();
  app
    .statsController()
    ?.scopeChoose(select.value === "" ? undefined : Number(select.value))
    .catch(report);
}

function retry(): void {
  app.statsController()?.retry().catch(report);
}

const today = $derived(stats === undefined ? undefined : statsToday(stats));
const rolling = $derived(stats === undefined ? undefined : statsRollingText(stats, view.deckId !== undefined));
const shares = $derived(stats === undefined ? [] : statsShares(stats.card_counts, separateInactive));
const total = $derived(stats === undefined ? 0 : statsCardsTotal(stats.card_counts));
const years = $derived(stats === undefined ? undefined : statsCalendarYears(stats));
const shownYear = $derived(years === undefined ? undefined : (calendarYear ?? years.opening));
</script>

<svelte:window onkeydown={keyDown} />

{#snippet toggle(name: string, label: string, value: boolean, set: (next: boolean) => void)}
  <button type="button" class="choice" aria-pressed={value} data-action={name} onclick={() => set(!value)}>{label}</button>
{/snippet}

{#snippet passedCell(count: StatsPassed)}
  <td class="number">{statsPassedText(count)}{#if count.passed + count.failed > 0}<span class="count">{count.passed + count.failed}</span>{/if}</td>
{/snippet}

{#snippet modelNote(stats: Stats)}
  {#if stats.model === undefined}
    <p class="muted" data-stats-no-model>No model is in use, so there are no predictions.</p>
  {:else}
    <p class="muted">The model's predictions under the current recall threshold, for {stats.model.cards} of {cardsText(statsCardsTotal(stats.card_counts))}.</p>
  {/if}
{/snippet}

<main class="stats" data-stats={data.kind} data-stats-scope={view.deckId ?? "collection"}>
  <header>
    <button type="button" data-action="stats-back" onclick={back}>← Back</button>
    <h1>Statistics</h1>
    <select aria-label="Scope" data-field="stats-scope" value={view.deckId === undefined ? "" : String(view.deckId)} onchange={(event) => scopeChanged(event.currentTarget)}>
      <option value="">Whole collection</option>
      {#each decks as deck (deck.id)}
        <option value={String(deck.id)}>{deck.name}</option>
      {/each}
    </select>
  </header>

  <div class="body" class:stale={data.kind === "loading"} data-stats-body>
    {#if data.kind === "failed"}
      <p class="error" data-stats-failed>{data.message}</p>
      <p><button type="button" data-action="stats-retry" onclick={retry}>Try again</button></p>
    {:else if stats === undefined}
      <p class="muted">Loading…</p>
    {:else}
      {#if stats.cards_unusable > 0}
        <p class="muted">{cardsText(stats.cards_unusable)} with a history that can't be used: their Shuhari reviews count only in the last 24 hours.</p>
      {/if}

      <section data-section="today">
        <h2>Today</h2>
        {#if today !== undefined}
        <div class="today">
          <div>
            <h3>Last 24 hours</h3>
            <p data-stats-rolling>{rolling?.amount}</p>
            <p class="muted">{rolling?.what}</p>
          </div>
          <div>
            <h3>{statsDayText(stats.today.day)}, since midnight</h3>
            <p data-stats-today>{statsReviewsText(today.reviews)} in {statsDurationText(today.ms)}</p>
            <p class="muted">{STATS_KINDS.map((kind, index) => `${STATS_KIND_LABELS[kind]} ${today.kinds[index] ?? 0}`).join(" · ")}</p>
            <p class="muted">Passed, of {today.passed.passed + today.passed.failed} reviews when due: {statsPassedText(today.passed)}</p>
          </div>
        </div>
        {/if}
      </section>

      <section data-section="future-due">
        <h2>Future due</h2>
        {@render modelNote(stats)}
        {#if stats.model !== undefined}
          <div class="controls">
            <StatsChoices name="due-range" options={STATS_RANGES} labels={STATS_RANGE_LABELS} value={dueRange} onChoose={(next) => (dueRange = next)} />
            {@render toggle("due-backlog", "Backlog", dueBacklog, (next) => (dueBacklog = next))}
          </div>
          <StatsChart name="future-due" title="Future due" bars={statsDueBars(stats, dueRange, dueBacklog)} series={CARDS_SERIES} cumulative="count" />
          <p class="muted">
            Returning soon (learning, or after a lapse): {stats.model.due.returning}. Later than the model looks ahead: {stats.model.due.later}. Overdue: {stats.model.due.backlog.reduce((sum, tally) => sum + tally.cards, 0)}.
          </p>
        {/if}
      </section>

      <section data-section="calendar">
        <h2>Calendar</h2>
        {#if years !== undefined && shownYear !== undefined}
          <div class="controls">
            <button type="button" aria-label="The year before" data-action="calendar-previous" disabled={shownYear <= years.first} onclick={() => (calendarYear = shownYear - 1)}>‹</button>
            <span data-stats-year>{shownYear}</span>
            <button type="button" aria-label="The year after" data-action="calendar-next" disabled={shownYear >= years.last} onclick={() => (calendarYear = shownYear + 1)}>›</button>
          </div>
          <StatsCalendar title="Calendar of reviews, {shownYear}" cells={statsCalendarCells(shownYear, statsCalendarValues(stats))} unit={statsReviewsText} />
        {/if}
      </section>

      <section data-section="reviews">
        <h2>Reviews</h2>
        <div class="controls">
          <StatsChoices name="reviews-range" options={STATS_RANGES} labels={STATS_RANGE_LABELS} value={reviewsRange} onChoose={(next) => (reviewsRange = next)} />
          <StatsChoices name="reviews-measure" options={STATS_MEASURES} labels={STATS_MEASURE_LABELS} value={reviewsMeasure} onChoose={(next) => (reviewsMeasure = next)} />
        </div>
        <StatsChart name="reviews" title="Reviews" bars={statsReviewsBars(stats, reviewsRange, reviewsMeasure)} series={KIND_SERIES} cumulative="share" fractional={reviewsMeasure === "time"} valueText={reviewsMeasure === "count" ? String : (minutes) => `${minutes} min`} />
        <p class="muted">{statsReviewsSummary(stats, reviewsRange)} Anki's reviews and Shuhari's are summed; each bar's details tell them apart.</p>
      </section>

      <section data-section="card-counts">
        <h2>Card counts</h2>
        <div class="controls">
          {@render toggle("separate-inactive", "Separate inactive", separateInactive, (next) => (separateInactive = next))}
        </div>
        <StatsShareBar title="Card counts" parts={shares.map((share) => ({ key: share.key, name: STATS_SHARE_LABELS[share.key], value: share.cards, color: SHARE_COLORS[share.key] }))} />
        <table class="counts">
          <tbody>
            {#each shares as share (share.key)}
              <tr>
                <td><span class="swatch" style:background={SHARE_COLORS[share.key]}></span>{STATS_SHARE_LABELS[share.key]}</td>
                <td class="number">{share.cards}</td>
                <td class="number">{statsPercentText(share.cards, total)}</td>
              </tr>
            {/each}
            <tr class="total">
              <td>Total</td>
              <td class="number">{total}</td>
              <td></td>
            </tr>
          </tbody>
        </table>
        <p class="muted">
          {#if stats.model === undefined}
            No model is in use, so no card is split young or mature.
          {:else}
            Young and mature are the model's prediction: mature when recall stays above 90% for 21 days or more.
          {/if}
        </p>
      </section>

      <section data-section="cards-over-time">
        <h2>Cards over time</h2>
        {#if stats.maturity === undefined}
          <p class="muted" data-stats-no-model>No model is in use, so no card is counted learning, relearning, young or mature.</p>
        {:else}
          <div class="controls">
            <StatsChoices name="maturity-range" options={STATS_RANGES} labels={STATS_RANGE_LABELS} value={maturityRange} onChoose={(next) => (maturityRange = next)} />
          </div>
          <StatsChart name="cards-over-time" title="Cards over time" bars={statsMaturityBars(stats, maturityRange)} series={STATS_BAND_SERIES} />
          <p class="muted">
            Every card {view.deckId === undefined ? "in the collection" : "in this deck"} now at the end of each day, as the current model replays its history, by the rules of Card counts. Inactive cards (suspended, still in Anki, can't be shown) are counted too, so today's bar can hold more than Card counts' learning, relearning, young and mature. Anki's years are replayed too, so a refit redraws the past; cards since removed are not counted.
          </p>
        {/if}
      </section>

      {#each DURATIONS as [key, title, what] (key)}
        <section data-section={key}>
          <h2>{title}</h2>
          {@render modelNote(stats)}
          {#if stats.model !== undefined}
            {@const durations = key === "intervals" ? stats.model.intervals : stats.model.stability}
            {@const cap = key === "intervals" ? intervalsCap : stabilityCap}
            {@const shown = statsDurationBars(durations, cap)}
            <div class="controls">
              <StatsChoices name={`${key}-cap`} options={STATS_CAPS} labels={STATS_CAP_LABELS} value={cap} onChoose={(next) => capSet(key, next)} />
            </div>
            <StatsChart name={key} {title} bars={shown.bars} series={CARDS_SERIES} cumulative="share" />
            <p class="muted">{what} {shown.past > 0 ? `${cardsText(shown.past)} past the range shown. ` : ""}{durations.beyond > 0 ? `${cardsText(durations.beyond)} beyond what the model looks ahead.` : ""}</p>
          {/if}
        </section>
      {/each}

      <section data-section="difficulty">
        <h2>Difficulty</h2>
        {@render modelNote(stats)}
        {#if stats.model !== undefined}
          <StatsChart name="difficulty" title="Difficulty" bars={statsDifficultyBars(stats.model.difficulty)} series={CARDS_SERIES} />
          <p class="muted">From 1 (easiest) to 10 (hardest), as the model has each card now.</p>
        {/if}
      </section>

      <section data-section="retrievability">
        <h2>Retrievability</h2>
        {@render modelNote(stats)}
        {#if stats.model !== undefined}
          <StatsChart name="retrievability" title="Retrievability" bars={statsRetrievabilityBars(stats.model.retrievability)} series={CARDS_SERIES} />
          <p data-stats-recall>
            Average: {statsPercentText(stats.model.recall_sum, stats.model.cards)}. Cards known: {stats.model.recall_sum.toFixed(0)} of {stats.model.cards}.
          </p>
          <p class="muted">The chance of recalling each card now.</p>
        {/if}
      </section>

      <section data-section="retention">
        <h2>True retention</h2>
        <p class="muted">Reviews of cards when due, past their first day: passed as a share of all, the number of reviews under it. A guess or "I'm stuck" counts as failed.</p>
        <div class="tables">
          <table class="retention">
            <thead>
              <tr><th>Shuhari</th><th class="number">Young</th><th class="number">Mature</th><th class="number">Total</th><th class="number">Predicted</th></tr>
            </thead>
            <tbody>
              {#each RETENTION_ROWS as [key, label] (key)}
                {@const window = stats.retention[key]}
                <tr>
                  <td>{label}</td>
                  {@render passedCell(window.shuhari.young)}
                  {@render passedCell(window.shuhari.mature)}
                  {@render passedCell(statsPassedOf(window.shuhari.young, window.shuhari.mature))}
                  <td class="number">{statsPredictedText(window)}</td>
                </tr>
              {/each}
            </tbody>
          </table>
          <table class="retention">
            <thead>
              <tr><th>Anki</th><th class="number">Young</th><th class="number">Mature</th><th class="number">Total</th></tr>
            </thead>
            <tbody>
              {#each RETENTION_ROWS as [key, label] (key)}
                {@const window = stats.retention[key]}
                <tr>
                  <td>{label}</td>
                  {@render passedCell(window.anki.young)}
                  {@render passedCell(window.anki.mature)}
                  {@render passedCell(statsPassedOf(window.anki.young, window.anki.mature))}
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
        <p class="muted">Predicted: the recall the model gave each Shuhari review's card when it was picked, on average, beside the share that passed.</p>
      </section>

      <section data-section="hours">
        <h2>Hourly breakdown</h2>
        <div class="controls">
          <StatsChoices name="hours-range" options={STATS_RANGES} labels={STATS_RANGE_LABELS} value={hoursRange} onChoose={(next) => (hoursRange = next)} />
        </div>
        <StatsChart name="hours" title="Hourly breakdown" bars={statsHourBars(stats, hoursRange)} series={REVIEWS_SERIES} />
        <p class="muted">Reviews by the hour they were answered in, early reviews left out; each bar's details give the share passed.</p>
      </section>

      <section data-section="buttons">
        <h2>Answer buttons</h2>
        <div class="controls">
          <StatsChoices name="buttons-range" options={STATS_RANGES} labels={STATS_RANGE_LABELS} value={buttonsRange} onChoose={(next) => (buttonsRange = next)} />
        </div>
        <StatsChart name="buttons" title="Answer buttons" bars={statsButtonBars(stats, buttonsRange)} series={STATS_BUTTON_SERIES} />
        <p class="muted">Again, Hard, Good, Easy and Stuck, left to right in each group, as answered after any correction; the dark top of a bar is the presses marked as a guess.</p>
      </section>

      <section data-section="started">
        <h2>Started</h2>
        <div class="controls">
          <StatsChoices name="started-range" options={STATS_RANGES} labels={STATS_RANGE_LABELS} value={startedRange} onChoose={(next) => (startedRange = next)} />
        </div>
        <StatsChart name="started" title="Started" bars={statsStartedBars(stats, startedRange)} series={CARDS_SERIES} cumulative="share" />
        <p class="muted">Cards by the day of their first review ever, in Anki or Shuhari.</p>
      </section>
    {/if}
  </div>
</main>

<style>
  .stats {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-height: 0;
  }
  header {
    flex: none;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.5em 1em;
    padding: 0.6em 1em;
    border-bottom: 1px solid var(--border);
  }
  h1 {
    font-size: 1.2em;
    margin: 0;
  }
  select {
    font: inherit;
    min-width: 0;
    max-width: 100%;
    padding: 0.3em 0.4em;
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--bg);
    color: var(--fg);
  }
  .body {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 0 1em 2em;
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(100%, 30em), 1fr));
    gap: 0 2em;
    align-content: start;
  }
  .body.stale {
    opacity: 0.6;
  }
  section {
    min-width: 0;
  }
  h2 {
    font-size: 1.1em;
    margin: 1.2em 0 0.4em;
  }
  h3 {
    font-size: 0.95em;
    margin: 0 0 0.2em;
  }
  p {
    margin: 0.3em 0;
  }
  .body > p {
    grid-column: 1 / -1;
  }
  .today {
    display: flex;
    flex-wrap: wrap;
    gap: 0.6em 2em;
  }
  .controls {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.4em 0.8em;
    margin: 0 0 0.4em;
  }
  .number {
    text-align: right;
    font-variant-numeric: tabular-nums;
  }
  .counts {
    margin-top: 0.5em;
  }
  .total td {
    border-top: 1px solid var(--border);
  }
  .swatch {
    display: inline-block;
    width: 0.8em;
    height: 0.8em;
    border-radius: 2px;
    margin-right: 0.4em;
    vertical-align: -0.05em;
  }
  .tables {
    display: flex;
    flex-direction: column;
    gap: 0.8em;
    overflow-x: auto;
  }
  .retention th {
    font-weight: 600;
  }
  .retention td,
  .retention th {
    white-space: nowrap;
    padding-right: 0.8em;
  }
  .count {
    display: block;
    font-size: 0.8em;
    color: var(--muted);
  }
  .error {
    color: var(--error-fg);
  }
</style>
