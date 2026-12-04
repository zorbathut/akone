// The Statistics screen's controller and the reductions its charts draw from. The core reduces the history to per-day maps, fine histograms and fixed windows (`shuhari_core::stats`); this picks the ranges, coarsens to at most `STATS_BINS_MAX` bars, adds cumulative lines and places the calendar. Days are local days counted from 1970-01-01 (day 0, a Thursday), as the core gives them; nothing here reads the clock or the time zone, so the arithmetic holds across daylight saving.

import type {
  Stats,
  StatsCardCounts,
  StatsDay,
  StatsDurations,
  StatsKinds,
  StatsMaturity,
  StatsPassed,
  StatsRequest,
  StatsRetentionWindow,
  StatsSpan,
  StatsTally,
} from "./generated/ipc";
import { cardsText, latestOnly } from "./home-model";
import { ErrorBoundary, errorText } from "./ipc";

/** The most bars a chart draws: longer ranges are coarsened into bins of several days. */
export const STATS_BINS_MAX = 70;

const DAY_MS = 86_400_000;

/** A time range of a chart over days: the last month, three months, year, or all of history. */
export type StatsRange = "month" | "quarter" | "year" | "all";

export const STATS_RANGES: readonly StatsRange[] = ["month", "quarter", "year", "all"];

export const STATS_RANGE_LABELS: Readonly<Record<StatsRange, string>> = { month: "1 month", quarter: "3 months", year: "1 year", all: "All" };

/** How far a histogram of durations reaches: a month, the half of the cards with the shortest, 95% of them, or all. */
export type StatsCap = "month" | "half" | "most" | "all";

export const STATS_CAPS: readonly StatsCap[] = ["month", "half", "most", "all"];

export const STATS_CAP_LABELS: Readonly<Record<StatsCap, string>> = { month: "1 month", half: "50%", most: "95%", all: "All" };

function unreachable(value: never): never {
  throw new Error(`unhandled case ${JSON.stringify(value)}`);
}

/** The days a chart over past days covers under a range, `[first, end)`: the core's window for it (`Stats::windows`), or for all of history from the earliest day given (today's when none) to today. */
export function statsRangeSpan(span: StatsSpan, today: number, earliest: number | undefined): { readonly first: number; readonly end: number } {
  const end = span.end ?? today + 1;
  const first = span.first ?? Math.min(earliest ?? end - 1, end - 1);
  return { first, end };
}

/** The width of a bin that puts `span` units into at most `binsMax` bins. */
export function statsBinWidth(span: number, binsMax: number = STATS_BINS_MAX): number {
  return Math.max(1, Math.ceil(span / binsMax));
}

/** One bar: the units `[start, end)` it covers and the sum of each series over them. */
export type StatsBin = { readonly start: number; readonly end: number; readonly values: readonly number[] };

/** One key's values, a value for each series. */
export type StatsPoint = { readonly key: number; readonly values: readonly number[] };

/**
 * Sums `points` into bins of `width` over `[start, end)`, `series` values each; points outside are left out. Aligned at `end` (a range of days, so that the last bin ends today) or at `start` (a histogram, so that bins start at round numbers); the bin at the other end may then reach past the range.
 */
export function statsBins(points: readonly StatsPoint[], start: number, end: number, width: number, series: number, align: "start" | "end"): StatsBin[] {
  if (end <= start) {
    return [];
  }
  const count = Math.ceil((end - start) / width);
  const origin = align === "start" ? start : end - count * width;
  const bins = Array.from({ length: count }, (_, index) => ({
    start: origin + index * width,
    end: origin + (index + 1) * width,
    values: new Array<number>(series).fill(0),
  }));
  for (const point of points) {
    if (point.key < start || point.key >= end) {
      continue;
    }
    const bin = bins[Math.floor((point.key - origin) / width)];
    if (bin === undefined) {
      throw new Error(`key ${point.key} falls in no bin of [${start}, ${end})`);
    }
    point.values.forEach((value, index) => {
      bin.values[index] = (bin.values[index] ?? 0) + value;
    });
  }
  return bins;
}

/** The running sums of `values`. */
export function statsCumulative(values: readonly number[]): number[] {
  let sum = 0;
  return values.map((value) => {
    sum += value;
    return sum;
  });
}

/** The smallest key at or below which at least the share `q` of the cards fall; undefined with no cards. */
export function statsQuantile(tallies: readonly StatsTally[], q: number): number | undefined {
  const total = tallies.reduce((sum, tally) => sum + tally.cards, 0);
  if (total === 0) {
    return undefined;
  }
  let sum = 0;
  for (const tally of tallies) {
    sum += tally.cards;
    if (sum >= q * total) {
      return tally.key;
    }
  }
  return tallies[tallies.length - 1]?.key;
}

/** The end, exclusive, of the keys a histogram of whole days shows under `cap`: at least one day. */
export function statsCapEnd(tallies: readonly StatsTally[], cap: StatsCap): number {
  const last = tallies[tallies.length - 1]?.key ?? 0;
  switch (cap) {
    case "month":
      return 31;
    case "half":
      return (statsQuantile(tallies, 0.5) ?? 0) + 1;
    case "most":
      return (statsQuantile(tallies, 0.95) ?? 0) + 1;
    case "all":
      return last + 1;
    default:
      return unreachable(cap);
  }
}

/** A round top for an axis at or above `max`, and its ticks from 0: 1, 2 or 5 times a power of ten apart, at most four steps, and whole numbers apart unless `fractional`. */
export function statsAxis(max: number, fractional: boolean): { readonly top: number; readonly ticks: readonly number[] } {
  if (max <= 0) {
    return { top: 1, ticks: [0, 1] };
  }
  const rough = fractional ? max / 4 : Math.max(1, max / 4);
  const power = 10 ** Math.floor(Math.log10(rough));
  const step = [1, 2, 5, 10].map((multiple) => multiple * power).find((candidate) => candidate >= rough) ?? 10 * power;
  const top = Math.ceil(max / step) * step;
  // Each tick as a multiple of the step, rounded to the step's own decimals, so that a step of 0.2 never labels 0.6000000000000001.
  const decimals = Math.max(0, -Math.floor(Math.log10(step)));
  const ticks = Array.from({ length: Math.round(top / step) + 1 }, (_, index) => Number((index * step).toFixed(decimals)));
  return { top: Number(top.toFixed(decimals)), ticks };
}

/** The `data-hit` of the chart mark under a pointer event, if it is over one: the charts find the mark from the event rather than giving every mark handlers of its own. */
export function statsHit(event: Event): string | undefined {
  const target = event.target;
  return target instanceof Element ? (target.closest("[data-hit]")?.getAttribute("data-hit") ?? undefined) : undefined;
}

/** The mark an arrow key moves a chart's tooltip to among `count` marks: the next with →, the one before with ←, from the first or last when none is shown; with `rowStep`, ↓ and ↑ move that many marks (a week in the calendar), staying put at an edge. Undefined for any other key, which the chart leaves to the page (↑ and ↓ scroll it where they move nothing). */
export function statsKeyStep(key: string, active: number | undefined, count: number, rowStep: number | undefined): number | undefined {
  if (count === 0) {
    return undefined;
  }
  const by = (step: number, from: number) => {
    const next = (active ?? from) + (active === undefined ? 0 : step);
    return next < 0 || next >= count ? active : next;
  };
  switch (key) {
    case "ArrowRight":
      return by(1, 0);
    case "ArrowLeft":
      return by(-1, count - 1);
    case "ArrowDown":
      return rowStep === undefined ? undefined : by(rowStep, 0);
    case "ArrowUp":
      return rowStep === undefined ? undefined : by(-rowStep, count - 1);
    default:
      return undefined;
  }
}

/** Which of a chart's tick labels to draw, at most `fit` of them: of the bars with a label, every so many from the first, so that labels never crowd. */
export function statsTicksShown(ticks: readonly string[], fit: number): boolean[] {
  const labelled = ticks.flatMap((tick, index) => (tick === "" ? [] : [index]));
  const every = Math.max(1, Math.ceil(labelled.length / Math.max(1, fit)));
  const shown = new Array<boolean>(ticks.length).fill(false);
  labelled.forEach((index, place) => {
    if (place % every === 0) {
      shown[index] = true;
    }
  });
  return shown;
}

/** A tick label's width in pixels, estimated from its length at `charWidth` pixels a character (the charts' labels are short, in a small tabular font). */
function tickWidth(text: string, charWidth: number): number {
  return text.length * charWidth;
}

/**
 * Where each tick label of a chart `width` wide is centred, or undefined for none: of the labels `statsTicksShown` picks, each centred under its bar (`centres`) but clamped so that the whole label, by its estimated width, lies inside the chart, and dropped when it would then reach a label kept before it, `gap` pixels apart at least.
 */
export function statsTickPlaces(
  ticks: readonly string[],
  centres: readonly number[],
  width: number,
  fit: number,
  charWidth: number,
  gap: number,
): (number | undefined)[] {
  const shown = statsTicksShown(ticks, fit);
  let reached = Number.NEGATIVE_INFINITY;
  return ticks.map((tick, index) => {
    const centre = centres[index];
    if (!shown[index] || centre === undefined) {
      return undefined;
    }
    const half = tickWidth(tick, charWidth) / 2;
    const x = Math.max(half, Math.min(centre, width - half));
    if (x - half < reached + gap) {
      return undefined;
    }
    reached = x + half;
    return x;
  });
}

/** Where a tooltip `tooltipWidth` wide is centred to sit over `centre` yet wholly inside a chart `width` wide (at its left edge when it is wider than the chart). */
export function statsTooltipLeft(centre: number, tooltipWidth: number, width: number): number {
  const half = tooltipWidth / 2;
  return Math.max(half, Math.min(centre, width - half));
}

/** The weekday of a day, Monday 0 to Sunday 6. */
export function statsWeekday(day: number): number {
  // Day 0, 1970-01-01, was a Thursday.
  return (((day + 3) % 7) + 7) % 7;
}

/** The date of a day. */
export function statsDayDate(day: number): { readonly year: number; readonly month: number; readonly date: number } {
  const time = new Date(day * DAY_MS);
  return { year: time.getUTCFullYear(), month: time.getUTCMonth(), date: time.getUTCDate() };
}

/** The day of a date (`month` from 0). */
export function statsDayOf(year: number, month: number, date: number): number {
  return Math.round(Date.UTC(year, month, date) / DAY_MS);
}

/** A day as the user's locale writes a date. */
export function statsDayText(day: number): string {
  return new Date(day * DAY_MS).toLocaleDateString(undefined, { timeZone: "UTC", year: "numeric", month: "short", day: "numeric" });
}

/** A day as a short date, for an axis: the month and day, and the year with `withYear` (a range of more than a year). */
export function statsDayShortText(day: number, withYear: boolean): string {
  return new Date(day * DAY_MS).toLocaleDateString(
    undefined,
    withYear ? { timeZone: "UTC", year: "numeric", month: "short" } : { timeZone: "UTC", month: "short", day: "numeric" },
  );
}

/** One square of the calendar: its day, its column (the week, Monday first) and row (the weekday), and its value. */
export type StatsCalendarCell = { readonly day: number; readonly week: number; readonly weekday: number; readonly value: number };

/** The calendar of `year`, a column per week starting Monday, each day of the year with its value from `values` (0 when absent). */
export function statsCalendarCells(year: number, values: ReadonlyMap<number, number>): StatsCalendarCell[] {
  const first = statsDayOf(year, 0, 1);
  const end = statsDayOf(year + 1, 0, 1);
  const weekStart = first - statsWeekday(first);
  const cells: StatsCalendarCell[] = [];
  for (let day = first; day < end; day += 1) {
    cells.push({ day, week: Math.floor((day - weekStart) / 7), weekday: statsWeekday(day), value: values.get(day) ?? 0 });
  }
  return cells;
}

/** How dark a calendar square is, 0 (nothing) to `levels`: by the value's share of the most in a day, so that the busiest day is the darkest and any review shows. */
export function statsCalendarLevel(value: number, max: number, levels: number): number {
  if (value <= 0 || max <= 0) {
    return 0;
  }
  return Math.min(levels, Math.max(1, Math.ceil((value / max) * levels)));
}

/** `part` of `whole` as a percentage with one decimal; a dash when `whole` is 0. */
export function statsPercentText(part: number, whole: number): string {
  if (whole === 0) {
    return "–";
  }
  return `${((part / whole) * 100).toFixed(1)}%`;
}

/** Milliseconds as minutes, or hours past two hours, with a unit. */
export function statsDurationText(ms: number): string {
  const minutes = ms / 60_000;
  if (minutes >= 120) {
    return `${(minutes / 60).toFixed(1)} h`;
  }
  return `${minutes.toFixed(minutes >= 10 ? 0 : 1)} min`;
}

/** A number of days as a short duration: days, then months, then years. */
export function statsDaysText(days: number): string {
  if (days < 31) {
    return `${days} d`;
  }
  if (days < 365) {
    return `${(days / 30.44).toFixed(1)} mo`;
  }
  return `${(days / 365.25).toFixed(1)} y`;
}

/** The kinds of review, in the order the charts stack them. */
export const STATS_KINDS = ["learn", "relearn", "young", "mature", "early"] as const;

export type StatsKind = (typeof STATS_KINDS)[number];

/** The colour of each kind of review and each state of a card, the same in every chart and used for nothing else: a learning card's colour is that of learn reviews, a mature card's that of mature reviews. The fixed order of the series slots is checked for colour-blind separation in each chart's stacking order (`app.css`). */
export const STATS_COLORS = {
  learn: "var(--series-1)",
  relearn: "var(--series-2)",
  young: "var(--series-3)",
  mature: "var(--series-4)",
  early: "var(--series-5)",
  new: "var(--series-6)",
  reset: "var(--series-7)",
  unscheduled: "var(--series-grey-1)",
  suspended: "var(--series-grey-2)",
  inactive: "var(--series-grey-3)",
  anki: "var(--series-grey-4)",
  unsupported: "var(--series-grey-5)",
  guessed: "var(--series-guessed)",
  /** A chart of one series (cards, reviews), which is none of these. */
  plain: "var(--series-plain)",
} as const;

export const STATS_KIND_LABELS: Readonly<Record<StatsKind, string>> = { learn: "Learn", relearn: "Relearn", young: "Young", mature: "Mature", early: "Early" };

/** Reviews or their study time. */
export type StatsMeasure = "count" | "time";

/** A day's reviews (or minutes) as points: each kind from Anki, then each from Shuhari, in `STATS_KINDS` order. */
export function statsDayPoints(days: readonly StatsDay[], measure: StatsMeasure): StatsPoint[] {
  const of = (kinds: StatsKinds) => STATS_KINDS.map((kind) => (measure === "count" ? kinds[kind].reviews : kinds[kind].study_ms));
  return days.map((day) => ({ key: day.day, values: [...of(day.anki), ...of(day.shuhari)] }));
}

/** Each kind with its two sources summed, from the values `statsDayPoints` gives. */
export function statsKindsSummed(values: readonly number[]): number[] {
  return STATS_KINDS.map((_, index) => (values[index] ?? 0) + (values[index + STATS_KINDS.length] ?? 0));
}

/** The sum of the Anki values and of the Shuhari ones, from the values `statsDayPoints` gives. */
export function statsSourcesSummed(values: readonly number[]): { readonly anki: number; readonly shuhari: number } {
  const sum = (from: number) => values.slice(from, from + STATS_KINDS.length).reduce((total, value) => total + value, 0);
  return { anki: sum(0), shuhari: sum(STATS_KINDS.length) };
}

/** A tally as points of one series. */
export function statsTallyPoints(tallies: readonly StatsTally[]): StatsPoint[] {
  return tallies.map((tally) => ({ key: tally.key, values: [tally.cards] }));
}

/** A category of the card counts. */
export type StatsShareKey = keyof StatsCardCounts | "inactive";

export type StatsShare = { readonly key: StatsShareKey; readonly cards: number };

const STATS_SHARES_ACTIVE: readonly (keyof StatsCardCounts)[] = ["new", "learning", "relearning", "young", "mature", "reset", "unscheduled"];
const STATS_SHARES_INACTIVE: readonly (keyof StatsCardCounts)[] = ["suspended", "anki", "unsupported"];

export const STATS_SHARE_LABELS: Readonly<Record<StatsShareKey, string>> = {
  new: "New",
  learning: "Learning",
  relearning: "Relearning",
  young: "Young",
  mature: "Mature",
  reset: "Reset",
  unscheduled: "Reviewed, not scheduled",
  suspended: "Suspended",
  anki: "In Anki",
  unsupported: "Can't be shown",
  inactive: "Inactive",
};

/** The card counts as the share bar and table list them: the cards Shuhari can schedule, then those it does not (suspended, still in Anki, can't be shown), each apart (`separateInactive`) or as one. */
export function statsShares(counts: StatsCardCounts, separateInactive: boolean): StatsShare[] {
  const active = STATS_SHARES_ACTIVE.map((key) => ({ key, cards: counts[key] }));
  if (separateInactive) {
    return [...active, ...STATS_SHARES_INACTIVE.map((key) => ({ key, cards: counts[key] }))];
  }
  return [...active, { key: "inactive", cards: STATS_SHARES_INACTIVE.reduce((sum, key) => sum + counts[key], 0) }];
}

/** Every card of the scope. */
export function statsCardsTotal(counts: StatsCardCounts): number {
  return statsShares(counts, true).reduce((sum, share) => sum + share.cards, 0);
}

// What the charts draw

/** One bar: a value for each series, stacked in the series' order, the tick under it ("" for none) and the lines its tooltip shows. */
export type ChartBar = { readonly segments: readonly number[]; readonly tick: string; readonly tooltip: readonly string[] };

/** A series: its name in the legend and its colour, a CSS colour (`STATS_COLORS`). */
export type ChartSeries = { readonly name: string; readonly color: string };

/** Whether bars hold anything to draw: none, or all of them empty, is nothing. */
export function statsBarsEmpty(bars: readonly ChartBar[]): boolean {
  return bars.every((bar) => bar.segments.every((value) => value === 0));
}

/** A tick label of a day over a span of days: with the year once the span is longer than a year. */
function dayTick(day: number, spanDays: number): string {
  return statsDayShortText(day, spanDays > 370);
}

/** The days `[start, end)` as a date or a span of dates. */
export function statsDaysSpanText(start: number, end: number): string {
  return end - start <= 1 ? statsDayText(start) : `${statsDayShortText(start, false)} – ${statsDayText(end - 1)}`;
}

/**
 * Points over the days `span` covers, in at most `STATS_BINS_MAX` bins ending today. The oldest bin is as wide as the others, reaching before the span (more days of a bounded range, days before the first of all history), so that it never reads as a dip for holding fewer days.
 */
export function statsDayBins(points: readonly StatsPoint[], span: { readonly first: number; readonly end: number }, series: number): StatsBin[] {
  const width = statsBinWidth(span.end - span.first);
  const count = Math.ceil((span.end - span.first) / width);
  return statsBins(points, span.end - count * width, span.end, width, series, "end");
}

/** The first day of the reviews, or undefined for none. */
function daysEarliest(stats: Stats): number | undefined {
  return stats.days[0]?.day;
}

/** Reviews (or their study time, drawn in minutes so that the axis falls on round minutes) per bar by kind, Anki's and Shuhari's summed and told apart in the tooltip. */
export function statsReviewsBars(stats: Stats, range: StatsRange, measure: StatsMeasure): ChartBar[] {
  const amount = (value: number) => (measure === "count" ? String(value) : statsDurationText(value));
  const drawn = (value: number) => (measure === "count" ? value : value / 60_000);
  const span = statsRangeSpan(stats.windows[range].span, stats.today.day, daysEarliest(stats));
  return statsDayBins(statsDayPoints(stats.days, measure), span, 2 * STATS_KINDS.length).map((bin) => {
    const sources = statsSourcesSummed(bin.values);
    const lines = [statsDaysSpanText(bin.start, bin.end)];
    STATS_KINDS.forEach((kind, index) => {
      const anki = bin.values[index] ?? 0;
      const shuhari = bin.values[index + STATS_KINDS.length] ?? 0;
      if (anki + shuhari > 0) {
        lines.push(`${STATS_KIND_LABELS[kind]}: ${amount(anki + shuhari)} (Anki ${amount(anki)}, Shuhari ${amount(shuhari)})`);
      }
    });
    lines.push(`Total: ${amount(sources.anki + sources.shuhari)}`);
    return { segments: statsKindsSummed(bin.values).map(drawn), tick: dayTick(bin.start, span.end - span.first), tooltip: lines };
  });
}

/** A count of reviews, singular for one. */
export function statsReviewsText(reviews: number): string {
  return `${reviews} ${reviews === 1 ? "review" : "reviews"}`;
}

/** The line under the reviews: the days studied in the range, the reviews and their time, and the reviews a day studied. */
export function statsReviewsSummary(stats: Stats, range: StatsRange): string {
  const span = statsRangeSpan(stats.windows[range].span, stats.today.day, daysEarliest(stats));
  const inRange = stats.days.filter((day) => day.day >= span.first && day.day < span.end);
  const sum = (measure: StatsMeasure) => statsDayPoints(inRange, measure).reduce((total, point) => total + point.values.reduce((a, b) => a + b, 0), 0);
  const reviews = sum("count");
  const studied = inRange.filter((day) => STATS_KINDS.some((kind) => day.anki[kind].reviews + day.shuhari[kind].reviews > 0)).length;
  const days = span.end - span.first;
  return `Days studied: ${studied} of ${days} (${statsPercentText(studied, days)}). ${statsReviewsText(reviews)} in ${statsDurationText(sum("time"))}${studied > 0 ? `, ${(reviews / studied).toFixed(1)} a day studied` : ""}.`;
}

/** Cards by the day of their first review. */
export function statsStartedBars(stats: Stats, range: StatsRange): ChartBar[] {
  const span = statsRangeSpan(stats.windows[range].span, stats.today.day, stats.started[0]?.key);
  return statsDayBins(statsTallyPoints(stats.started), span, 1).map((bin) => ({
    segments: bin.values,
    tick: dayTick(bin.start, span.end - span.first),
    tooltip: [statsDaysSpanText(bin.start, bin.end), `Started: ${cardsText(bin.values[0] ?? 0)}`],
  }));
}

/** The bands of cards over time, in the order the chart stacks them, each in the colour of its card counts' state. */
export const STATS_BANDS = ["learning", "relearning", "young", "mature"] as const;

export type StatsBand = (typeof STATS_BANDS)[number];

export const STATS_BAND_LABELS: Readonly<Record<StatsBand, string>> = { learning: "Learning", relearning: "Relearning", young: "Young", mature: "Mature" };

export const STATS_BAND_SERIES: readonly ChartSeries[] = [
  { name: STATS_BAND_LABELS.learning, color: STATS_COLORS.learn },
  { name: STATS_BAND_LABELS.relearning, color: STATS_COLORS.relearn },
  { name: STATS_BAND_LABELS.young, color: STATS_COLORS.young },
  { name: STATS_BAND_LABELS.mature, color: STATS_COLORS.mature },
];

/** The cards in each band at the end of `day`: the latest entry on or before it, the counts carried across the days between; none before the first. `maturity` is sorted by day. */
export function statsMaturityOn(maturity: readonly StatsMaturity[], day: number): readonly number[] {
  let low = 0;
  let high = maturity.length;
  // The first entry after `day`.
  while (low < high) {
    const middle = Math.floor((low + high) / 2);
    if ((maturity[middle]?.day ?? day) <= day) {
      low = middle + 1;
    } else {
      high = middle;
    }
  }
  const entry = maturity[low - 1];
  return entry === undefined ? STATS_BANDS.map(() => 0) : STATS_BANDS.map((band) => entry[band]);
}

/**
 * The cards learning, relearning, young and mature over the days the range covers, in at most `STATS_BINS_MAX` bars ending today, as `statsDayBins` places them, each labelled by its first day as the other charts over days are; a bar of several days shows the counts at the end of its last day, not a sum, as its tooltip says. Empty with no model.
 */
export function statsMaturityBars(stats: Stats, range: StatsRange): ChartBar[] {
  const maturity = stats.maturity;
  if (maturity === undefined) {
    return [];
  }
  const span = statsRangeSpan(stats.windows[range].span, stats.today.day, maturity[0]?.day);
  return statsDayBins([], span, 0).map((bin) => {
    const last = bin.end - 1;
    const counts = statsMaturityOn(maturity, last);
    return {
      segments: counts,
      tick: dayTick(bin.start, span.end - span.first),
      tooltip: [
        `End of ${statsDayText(last)}`,
        ...STATS_BANDS.map((band, index) => `${STATS_BAND_LABELS[band]}: ${counts[index] ?? 0}`),
        `Total: ${cardsText(counts.reduce((sum, value) => sum + value, 0))}`,
      ],
    };
  });
}

/** Cards by the day they come due, from today, for as many days as the range's window spans back (to the last due for all); with `backlog`, a bar of the cards below the threshold already before them. Empty with no model. */
export function statsDueBars(stats: Stats, range: StatsRange, backlog: boolean): ChartBar[] {
  const due = stats.model?.due;
  if (due === undefined) {
    return [];
  }
  const today = stats.today.day;
  const window = stats.windows[range].span;
  const days = window.first !== undefined && window.end !== undefined ? window.end - window.first : (due.ahead[due.ahead.length - 1]?.key ?? today) - today + 1;
  const end = today + Math.max(1, days);
  const bars: ChartBar[] = [];
  if (backlog) {
    const overdue = due.backlog.reduce((sum, tally) => sum + tally.cards, 0);
    const oldest = due.backlog[0]?.key;
    bars.push({
      segments: [overdue],
      tick: "Overdue",
      tooltip: [`Below the threshold already: ${cardsText(overdue)}`, ...(oldest === undefined ? [] : [`The longest since ${statsDayText(oldest)}`])],
    });
  }
  // The backlog's bar counts toward the most bars a chart draws.
  const width = statsBinWidth(end - today, backlog ? STATS_BINS_MAX - 1 : STATS_BINS_MAX);
  for (const bin of statsBins(statsTallyPoints(due.ahead), today, end, width, 1, "start")) {
    bars.push({
      segments: bin.values,
      tick: dayTick(bin.start, end - today),
      tooltip: [statsDaysSpanText(bin.start, Math.min(bin.end, end)), `Due: ${cardsText(bin.values[0] ?? 0)}`],
    });
  }
  return bars;
}

/** Whole days `[start, end)` of a duration as text. */
function durationSpanText(start: number, end: number): string {
  return end - start <= 1 ? `${start} ${start === 1 ? "day" : "days"}` : `${start}–${end - 1} days`;
}

/** A histogram of whole days under a cap, and how many cards fall past it; no bars with no cards. */
export function statsDurationBars(durations: StatsDurations, cap: StatsCap): { readonly bars: readonly ChartBar[]; readonly past: number } {
  if (durations.days.length === 0) {
    return { bars: [], past: 0 };
  }
  const end = statsCapEnd(durations.days, cap);
  const bins = statsBins(statsTallyPoints(durations.days), 0, end, statsBinWidth(end), 1, "start");
  const past = durations.days.filter((tally) => tally.key >= end).reduce((sum, tally) => sum + tally.cards, 0);
  return {
    bars: bins.map((bin) => ({
      segments: bin.values,
      tick: statsDaysText(bin.start),
      tooltip: [durationSpanText(bin.start, Math.min(bin.end, end)), cardsText(bin.values[0] ?? 0)],
    })),
    past,
  };
}

/** A histogram of fixed bins `width` wide over `[start, end)`; no bars with no cards. The last bin's label stops at `end`. */
function tallyBars(
  tallies: readonly StatsTally[],
  start: number,
  end: number,
  width: number,
  label: (start: number, end: number) => string,
  tick: (start: number) => string,
): ChartBar[] {
  if (tallies.length === 0) {
    return [];
  }
  return statsBins(statsTallyPoints(tallies), start, end, width, 1, "start").map((bin) => ({
    segments: bin.values,
    tick: tick(bin.start),
    tooltip: [label(bin.start, Math.min(bin.end, end)), cardsText(bin.values[0] ?? 0)],
  }));
}

/** Difficulty from 1 to 10 in steps of a half (the core gives tenths, 10 to 99, 10.0 in 99). */
export function statsDifficultyBars(tallies: readonly StatsTally[]): ChartBar[] {
  return tallyBars(
    tallies,
    10,
    100,
    5,
    (start, end) => `${(start / 10).toFixed(1)}–${(end / 10).toFixed(1)}`,
    (start) => (start / 10).toFixed(1),
  );
}

/** Recall now in steps of 5% (the core gives percents, 0 to 99, 100% in 99). */
export function statsRetrievabilityBars(tallies: readonly StatsTally[]): ChartBar[] {
  return tallyBars(
    tallies,
    0,
    100,
    5,
    (start, end) => `${start}–${end}%`,
    (start) => `${start}%`,
  );
}

/** Reviews by local hour over the range's window, with the share passed in each tooltip. */
export function statsHourBars(stats: Stats, range: StatsRange): ChartBar[] {
  return stats.windows[range].hours.map((hour, index) => ({
    segments: [hour.reviews],
    tick: `${index}`,
    tooltip: [`${index}:00–${index + 1}:00`, statsReviewsText(hour.reviews), `Passed: ${statsPercentText(hour.passed, hour.reviews)}`],
  }));
}

export const STATS_BUTTONS = ["again", "hard", "good", "easy", "stuck"] as const;
export const STATS_BUTTON_LABELS = { again: "Again", hard: "Hard", good: "Good", easy: "Easy", stuck: "Stuck" } as const;
export const STATS_GROUPS = ["learn", "young", "mature"] as const;
export const STATS_GROUP_LABELS = { learn: "Learning", young: "Young", mature: "Mature" } as const;

/** The answer buttons' series: each group, then the presses marked as a guess, stacked on top. */
export const STATS_BUTTON_SERIES: readonly ChartSeries[] = [
  ...STATS_GROUPS.map((group) => ({ name: STATS_GROUP_LABELS[group], color: STATS_COLORS[group] })),
  { name: "Of them guessed", color: STATS_COLORS.guessed },
];

/** Each group's five buttons, left to right, the group named under its middle one; a bar is the presses not marked as a guess in the group's series, and those marked on top. */
export function statsButtonBars(stats: Stats, range: StatsRange): ChartBar[] {
  const groups = stats.windows[range].buttons;
  return STATS_GROUPS.flatMap((group, groupIndex) => {
    const presses = groups[group];
    const all = STATS_BUTTONS.reduce((sum, button) => sum + presses[button].pressed, 0);
    return STATS_BUTTONS.map((button) => {
      const { pressed, guessed } = presses[button];
      const segments = STATS_BUTTON_SERIES.map(() => 0);
      segments[groupIndex] = pressed - guessed;
      segments[STATS_GROUPS.length] = guessed;
      return {
        segments,
        tick: button === "good" ? STATS_GROUP_LABELS[group] : "",
        tooltip: [`${STATS_GROUP_LABELS[group]}: ${STATS_BUTTON_LABELS[button]}`, `${pressed} (${statsPercentText(pressed, all)})`, `Guessed: ${guessed}`],
      };
    });
  });
}

/** The sum of passes and failures. */
export function statsPassedOf(...counts: readonly StatsPassed[]): StatsPassed {
  return counts.reduce((sum, count) => ({ passed: sum.passed + count.passed, failed: sum.failed + count.failed }), { passed: 0, failed: 0 });
}

/** The share passed, a dash for none. */
export function statsPassedText(count: StatsPassed): string {
  return statsPercentText(count.passed, count.passed + count.failed);
}

/** The mean recall predicted for a window's Shuhari reviews, a dash for none. */
export function statsPredictedText(window: StatsRetentionWindow): string {
  return window.predicted_reviews === 0 ? "–" : `${((window.predicted_sum / window.predicted_reviews) * 100).toFixed(1)}%`;
}

/** Today since midnight: reviews and time from both sources, reviews by kind, and the reviews when due that passed. */
export function statsToday(stats: Stats): { readonly reviews: number; readonly ms: number; readonly kinds: readonly number[]; readonly passed: StatsPassed } {
  const day = stats.days.find((entry) => entry.day === stats.today.day);
  const kinds = statsKindsSummed(day === undefined ? [] : (statsDayPoints([day], "count")[0]?.values ?? []));
  const times = statsKindsSummed(day === undefined ? [] : (statsDayPoints([day], "time")[0]?.values ?? []));
  const window = stats.retention.today;
  return {
    reviews: kinds.reduce((sum, value) => sum + value, 0),
    ms: times.reduce((sum, value) => sum + value, 0),
    kinds,
    passed: statsPassedOf(window.anki.young, window.anki.mature, window.shuhari.young, window.shuhari.mature),
  };
}

/** The last 24 hours, worded for the scope: for the collection, as Home counts them; for a deck, of its cards. */
export function statsRollingText(stats: Stats, deck: boolean): { readonly amount: string; readonly what: string } {
  return {
    amount: `${statsReviewsText(stats.today.rolling.reviews)} in ${statsDurationText(stats.today.rolling.study_ms)}`,
    what: deck ? "Shuhari's reviews of this deck's cards up to now." : "As Home counts them: Shuhari's reviews up to now.",
  };
}

/** Reviews a day, both sources, for the calendar. */
export function statsCalendarValues(stats: Stats): Map<number, number> {
  return new Map(stats.days.map((day) => [day.day, STATS_KINDS.reduce((sum, kind) => sum + day.anki[kind].reviews + day.shuhari[kind].reviews, 0)]));
}

/** The years the calendar steps through: from the first with a review to today's; it opens on the latest with a review (today's with none). */
export function statsCalendarYears(stats: Stats): { readonly first: number; readonly last: number; readonly opening: number } {
  const last = statsDayDate(stats.today.day).year;
  const firstDay = stats.days[0]?.day;
  const latestDay = stats.days[stats.days.length - 1]?.day;
  return {
    first: firstDay === undefined ? last : Math.min(last, statsDayDate(firstDay).year),
    last,
    opening: latestDay === undefined ? last : Math.min(last, statsDayDate(latestDay).year),
  };
}

/** What is wrong with an answer the screen cannot draw from, or undefined: windows not ending today (all of history with no bounds), days or tallies out of order, a window without 24 hours. The schema has already checked its shape. */
export function statsCheck(stats: Stats): string | undefined {
  const today = stats.today.day;
  for (const range of STATS_RANGES) {
    const span = stats.windows[range].span;
    const bounded = span.first !== undefined && span.end !== undefined;
    if (range === "all" ? span.first !== undefined || span.end !== undefined : !bounded || span.end !== today + 1 || (span.first ?? 0) >= (span.end ?? 0)) {
      return `the window for ${range} spans ${JSON.stringify(span)} with today ${today}`;
    }
    if (stats.windows[range].hours.length !== 24) {
      return `the window for ${range} has ${stats.windows[range].hours.length} hours`;
    }
  }
  const sorted = (keys: readonly number[]) => keys.every((key, index) => index === 0 || (keys[index - 1] ?? key) < key);
  const lists: [string, readonly number[]][] = [
    ["days", stats.days.map((day) => day.day)],
    ["started", stats.started.map((tally) => tally.key)],
  ];
  if ((stats.model === undefined) !== (stats.maturity === undefined)) {
    return `the cards over time are ${stats.maturity === undefined ? "absent" : "present"} with ${stats.model === undefined ? "no model" : "a model"}`;
  }
  if (stats.maturity !== undefined) {
    const lastDay = stats.maturity[stats.maturity.length - 1]?.day;
    if (lastDay !== undefined && lastDay > today) {
      return `the cards over time reach day ${lastDay}, after today ${today}`;
    }
    lists.push(["cards over time", stats.maturity.map((entry) => entry.day)]);
  }
  if (stats.model !== undefined) {
    const model = stats.model;
    lists.push(
      ["intervals", model.intervals.days.map((tally) => tally.key)],
      ["stability", model.stability.days.map((tally) => tally.key)],
      ["difficulty", model.difficulty.map((tally) => tally.key)],
      ["retrievability", model.retrievability.map((tally) => tally.key)],
      ["backlog", model.due.backlog.map((tally) => tally.key)],
      ["due", model.due.ahead.map((tally) => tally.key)],
    );
  }
  for (const [name, keys] of lists) {
    if (!sorted(keys)) {
      return `the ${name} are not in order`;
    }
  }
  return undefined;
}

// The controller

/** The figures for the scope chosen; while they load, the figures before stay on screen beside them. */
export type StatsData =
  | { readonly kind: "loading"; readonly shown?: Stats }
  | { readonly kind: "ready"; readonly stats: Stats }
  | { readonly kind: "failed"; readonly message: string };

export type StatsView = {
  /** The deck chosen; undefined for the whole collection. */
  readonly deckId?: number;
  readonly data: StatsData;
};

export type StatsDeps = {
  /** The `stats` command. */
  load(request: StatsRequest): Promise<Stats>;
  onChange(view: StatsView): void;
  /** Back: the screen is done. */
  onLeave(): void;
  /** A failure, after it is on screen; for the log. */
  onError(error: unknown): void;
};

export type StatsController = {
  /** Loads the whole collection's figures. */
  start(): Promise<void>;
  /** Loads the figures of a deck, or of the collection for undefined. */
  scopeChoose(deckId: number | undefined): Promise<void>;
  /** Loads the figures of the scope chosen again (after a failure). */
  retry(): Promise<void>;
  back(): void;
  /** Answers still coming are dropped. */
  destroy(): void;
};

export function statsControllerCreate(deps: StatsDeps): StatsController {
  let view: StatsView = { data: { kind: "loading" } };
  let destroyed = false;
  const loadLatest = latestOnly();

  function set(next: StatsView): void {
    view = next;
    deps.onChange(view);
  }

  function shownOf(data: StatsData): Stats | undefined {
    switch (data.kind) {
      case "ready":
        return data.stats;
      case "loading":
        return data.shown;
      case "failed":
        return undefined;
      default:
        return unreachable(data);
    }
  }

  async function load(deckId: number | undefined): Promise<void> {
    if (destroyed) {
      return;
    }
    const ticket = loadLatest.begin();
    set({ deckId, data: { kind: "loading", shown: shownOf(view.data) } });
    try {
      const stats = await deps.load(deckId === undefined ? {} : { deck_id: deckId });
      // Another scope chosen meanwhile, or the screen left: an expected race, the answer is dropped.
      if (destroyed || !loadLatest.isLatest(ticket)) {
        return;
      }
      // Checked once here, so that the screen draws only from figures it can draw: an answer it cannot is a failure on screen, never a throw while drawing.
      const wrong = statsCheck(stats);
      if (wrong !== undefined) {
        const error = new ErrorBoundary(`stats returned figures the screen cannot draw: ${wrong}`);
        set({ deckId, data: { kind: "failed", message: errorText(error) } });
        deps.onError(error);
        return;
      }
      set({ deckId, data: { kind: "ready", stats } });
    } catch (error) {
      if (destroyed || !loadLatest.isLatest(ticket)) {
        return;
      }
      set({ deckId, data: { kind: "failed", message: errorText(error) } });
      deps.onError(error);
    }
  }

  return {
    start(): Promise<void> {
      return load(undefined);
    },

    scopeChoose: load,

    retry(): Promise<void> {
      return load(view.deckId);
    },

    back(): void {
      if (destroyed) {
        return;
      }
      destroyed = true;
      deps.onLeave();
    },

    destroy(): void {
      destroyed = true;
    },
  };
}
