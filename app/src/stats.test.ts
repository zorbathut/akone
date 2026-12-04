import { describe, expect, it } from "vitest";
import type { Stats, StatsRequest } from "./generated/ipc";
import { ErrorCommand } from "./ipc";
import {
  STATS_BINS_MAX,
  STATS_KINDS,
  type StatsView,
  statsAxis,
  statsBarsEmpty,
  statsBins,
  statsBinWidth,
  statsButtonBars,
  statsCalendarCells,
  statsCalendarLevel,
  statsCalendarYears,
  statsCapEnd,
  statsCardsTotal,
  statsCheck,
  statsControllerCreate,
  statsCumulative,
  statsDayBins,
  statsDayDate,
  statsDayOf,
  statsDayPoints,
  statsDayShortText,
  statsDayText,
  statsDifficultyBars,
  statsDueBars,
  statsDurationBars,
  statsHourBars,
  statsKeyStep,
  statsKindsSummed,
  statsMaturityBars,
  statsMaturityOn,
  statsPassedOf,
  statsPassedText,
  statsPercentText,
  statsQuantile,
  statsRangeSpan,
  statsReviewsBars,
  statsReviewsSummary,
  statsRollingText,
  statsShares,
  statsSourcesSummed,
  statsStartedBars,
  statsTickPlaces,
  statsToday,
  statsWeekday,
} from "./stats";
import { STATS_TODAY, statsFixture, statsKindsFixture, statsModelFixture } from "./test-support/stats";

describe("ranges", () => {
  it("take the core's window for a range, and for all of history start at the earliest day", () => {
    const stats = statsFixture();
    expect(statsRangeSpan(stats.windows.month.span, STATS_TODAY, 100)).toEqual({ first: STATS_TODAY - 29, end: STATS_TODAY + 1 });
    expect(statsRangeSpan(stats.windows.all.span, STATS_TODAY, 100)).toEqual({ first: 100, end: STATS_TODAY + 1 });
    expect(statsRangeSpan(stats.windows.all.span, STATS_TODAY, undefined)).toEqual({ first: STATS_TODAY, end: STATS_TODAY + 1 });
  });
});

describe("coarsening", () => {
  it("never makes more than the most bars, and leaves a span that fits as single units", () => {
    for (const span of [1, 30, 69, 70, 71, 90, 365, 3_000, 20_000]) {
      const width = statsBinWidth(span);
      const bins = statsBins([], 0, span, width, 1, "end");
      expect(bins.length).toBeLessThanOrEqual(STATS_BINS_MAX);
      expect(bins.length * width).toBeGreaterThanOrEqual(span);
    }
    expect(statsBinWidth(70)).toBe(1);
    expect(statsBinWidth(71)).toBe(2);
  });

  it("sums every point inside the span into one bin each, the last bin ending at the end when aligned there", () => {
    const points = [
      { key: 5, values: [1, 10] },
      { key: 6, values: [2, 20] },
      { key: 9, values: [4, 40] },
      { key: 4, values: [100, 100] },
      { key: 10, values: [100, 100] },
    ];
    const bins = statsBins(points, 5, 10, 2, 2, "end");
    expect(bins.at(-1)?.end).toBe(10);
    expect(bins.map((bin) => bin.values)).toEqual([
      [1, 10],
      [2, 20],
      [4, 40],
    ]);
    expect(bins.reduce((sum, bin) => sum + (bin.values[0] ?? 0), 0)).toBe(7);
  });

  it("starts the first bin at the start when aligned there", () => {
    const bins = statsBins([{ key: 99, values: [3] }], 10, 100, 5, 1, "start");
    expect(bins[0]?.start).toBe(10);
    expect(bins).toHaveLength(18);
    expect(bins.at(-1)?.values).toEqual([3]);
  });
});

describe("cumulative sums and quantiles", () => {
  it("run to the total", () => {
    expect(statsCumulative([1, 0, 2, 3])).toEqual([1, 1, 3, 6]);
  });

  it("find the key at which a share of the cards is reached", () => {
    const tallies = [
      { key: 1, cards: 5 },
      { key: 3, cards: 4 },
      { key: 40, cards: 1 },
    ];
    expect(statsQuantile(tallies, 0.5)).toBe(1);
    expect(statsQuantile(tallies, 0.9)).toBe(3);
    expect(statsQuantile(tallies, 0.95)).toBe(40);
    expect(statsQuantile([], 0.5)).toBeUndefined();
    expect(statsCapEnd(tallies, "half")).toBe(2);
    expect(statsCapEnd(tallies, "most")).toBe(41);
    expect(statsCapEnd(tallies, "all")).toBe(41);
    expect(statsCapEnd(tallies, "month")).toBe(31);
  });
});

describe("the axis", () => {
  it("reaches the largest value with round ticks from 0", () => {
    for (const [max, fractional] of [
      [1, false],
      [2, false],
      [3, false],
      [7, false],
      [47, false],
      [1234, false],
      [0.4, true],
      [13, true],
    ] as const) {
      const axis = statsAxis(max, fractional);
      expect(axis.top).toBeGreaterThanOrEqual(max);
      expect(axis.ticks[0]).toBe(0);
      expect(axis.ticks.at(-1)).toBeCloseTo(axis.top);
      expect(axis.ticks.length).toBeLessThanOrEqual(6);
      expect(axis.ticks.every((tick) => String(tick).length <= 6)).toBe(true);
      if (!fractional) {
        expect(axis.ticks.every(Number.isInteger)).toBe(true);
      }
    }
  });
});

describe("the calendar", () => {
  it("knows 1970-01-01 as a Thursday and puts Monday first", () => {
    expect(statsWeekday(0)).toBe(3);
    expect(statsWeekday(4)).toBe(0);
    expect(statsWeekday(-1)).toBe(2);
    expect(statsDayDate(STATS_TODAY)).toEqual({ year: 2026, month: 11, date: 4 });
    expect(statsDayOf(2026, 11, 4)).toBe(STATS_TODAY);
  });

  it("lays a year out a column per week, each day once, Mondays at the top of a new column", () => {
    const values = new Map([[statsDayOf(2026, 0, 5), 3]]);
    const cells = statsCalendarCells(2026, values);
    expect(cells).toHaveLength(365);
    // 2026-01-01 was a Thursday: the first column starts on the Monday before.
    expect(cells[0]).toEqual({ day: statsDayOf(2026, 0, 1), week: 0, weekday: 3, value: 0 });
    const monday = cells.find((cell) => cell.day === statsDayOf(2026, 0, 5));
    expect(monday).toEqual({ day: statsDayOf(2026, 0, 5), week: 1, weekday: 0, value: 3 });
    for (const [index, cell] of cells.entries()) {
      const next = cells[index + 1];
      if (next !== undefined) {
        expect(next.week).toBe(cell.weekday === 6 ? cell.week + 1 : cell.week);
      }
    }
    expect(statsCalendarCells(2024, new Map())).toHaveLength(366);
  });

  it("shades every day with a review and the busiest darkest", () => {
    expect(statsCalendarLevel(0, 10, 4)).toBe(0);
    expect(statsCalendarLevel(1, 1000, 4)).toBe(1);
    expect(statsCalendarLevel(10, 10, 4)).toBe(4);
    expect(statsCalendarLevel(6, 10, 4)).toBeGreaterThan(statsCalendarLevel(4, 10, 4));
  });

  it("writes days as distinct dates", () => {
    expect(statsDayText(STATS_TODAY)).not.toBe(statsDayText(STATS_TODAY - 1));
    expect(statsDayText(STATS_TODAY)).toContain("2026");
  });
});

describe("tick labels", () => {
  it("are clamped inside the chart by their width and dropped where they would reach the one before", () => {
    // Four 4-character labels (28 px at 7 px a character), bars 20 px apart from x 10, in a chart 80 px wide.
    const places = statsTickPlaces(["aaaa", "bbbb", "cccc", "dddd"], [10, 30, 50, 70], 80, 4, 7, 6);
    // The first is pushed right to sit inside; the second would reach it; the third fits; the fourth, pushed left to fit, reaches the third.
    expect(places).toEqual([14, undefined, 50, undefined]);
    // Only the labels `statsTicksShown` picks are tried, and an empty one never is.
    expect(statsTickPlaces(["a", "", "c"], [10, 50, 90], 200, 1, 7, 6)).toEqual([10, undefined, undefined]);
  });
});

describe("the arrow keys", () => {
  it("step through a chart's marks without leaving them, starting at an end, and leave other keys alone", () => {
    expect(statsKeyStep("ArrowRight", undefined, 5, undefined)).toBe(0);
    expect(statsKeyStep("ArrowLeft", undefined, 5, undefined)).toBe(4);
    expect(statsKeyStep("ArrowRight", 2, 5, undefined)).toBe(3);
    expect(statsKeyStep("ArrowRight", 4, 5, undefined)).toBe(4);
    expect(statsKeyStep("Escape", 2, 5, undefined)).toBeUndefined();
    expect(statsKeyStep("ArrowRight", undefined, 0, undefined)).toBeUndefined();
  });

  it("leave up and down to the page unless they move by rows, as in the calendar by weeks", () => {
    expect(statsKeyStep("ArrowDown", 2, 5, undefined)).toBeUndefined();
    expect(statsKeyStep("ArrowUp", 2, 5, undefined)).toBeUndefined();
    expect(statsKeyStep("ArrowDown", 2, 30, 7)).toBe(9);
    expect(statsKeyStep("ArrowUp", 9, 30, 7)).toBe(2);
    expect(statsKeyStep("ArrowUp", 3, 30, 7)).toBe(3);
    expect(statsKeyStep("ArrowDown", 28, 30, 7)).toBe(28);
  });
});

describe("percentages", () => {
  it("read alike for equal shares and differently for different ones, with a sentinel for none", () => {
    expect(statsPercentText(1, 2)).toBe(statsPercentText(5, 10));
    expect(statsPercentText(1, 3)).not.toBe(statsPercentText(2, 3));
    expect(statsPercentText(0, 0)).toBe("–");
    expect(statsPercentText(0, 4)).not.toBe(statsPercentText(0, 0));
  });
});

describe("reviews by kind", () => {
  it("keep Anki's and Shuhari's apart, and sum them by kind", () => {
    const points = statsDayPoints(
      [
        {
          day: 3,
          anki: statsKindsFixture({ young: { reviews: 2, study_ms: 20 } }),
          shuhari: statsKindsFixture({ young: { reviews: 1, study_ms: 10 }, early: { reviews: 4, study_ms: 40 } }),
        },
      ],
      "count",
    );
    const values = points[0]?.values ?? [];
    expect(values).toHaveLength(2 * STATS_KINDS.length);
    expect(statsKindsSummed(values)).toEqual([0, 0, 3, 0, 4]);
    expect(statsSourcesSummed(values)).toEqual({ anki: 2, shuhari: 5 });
    const time = statsDayPoints([{ day: 3, anki: statsKindsFixture(), shuhari: statsKindsFixture({ learn: { reviews: 1, study_ms: 70 } }) }], "time");
    expect(statsKindsSummed(time[0]?.values ?? [])).toEqual([70, 0, 0, 0, 0]);
  });
});

describe("card counts", () => {
  it("hold every card whether the inactive ones are apart or as one", () => {
    const counts = { new: 1, learning: 2, relearning: 3, young: 4, mature: 5, reset: 6, unscheduled: 7, suspended: 8, anki: 9, unsupported: 10 };
    const sum = (separate: boolean) => statsShares(counts, separate).reduce((total, share) => total + share.cards, 0);
    expect(sum(true)).toBe(55);
    expect(sum(false)).toBe(55);
    expect(statsCardsTotal(counts)).toBe(55);
    expect(statsShares(counts, false).length).toBeLessThan(statsShares(counts, true).length);
  });
});

describe("the charts' bars", () => {
  /** A review a day, Learn from Anki, for `days` days ending today. */
  const daily = (days: number) =>
    Array.from({ length: days }, (_, index) => ({
      day: STATS_TODAY - days + 1 + index,
      anki: statsKindsFixture({ learn: { reviews: 1, study_ms: 60_000 } }),
      shuhari: statsKindsFixture(),
    }));
  const reviewsOf = (bar: { readonly segments: readonly number[] }) => bar.segments.reduce((a, b) => a + b, 0);

  it("of reviews end today, at most the most bars, and never read the oldest as a dip: each bin holds as many days", () => {
    const stats = statsFixture({ days: daily(1_000) });
    // A bounded range's oldest bin takes in the days before the range; all of history's is as wide as the rest (as Anki makes it), reaching before the first review.
    for (const range of ["quarter", "year"] as const) {
      const bars = statsReviewsBars(stats, range, "count");
      expect(bars.length).toBeLessThanOrEqual(STATS_BINS_MAX);
      expect(new Set(bars.map(reviewsOf)).size, range).toBe(1);
    }
    expect(statsReviewsBars(stats, "all", "count").length).toBeLessThanOrEqual(STATS_BINS_MAX);
  });

  it("of days widen the oldest bin back past the span rather than cut it short", () => {
    const bins = statsDayBins([], { first: 0, end: 100 }, 1);
    expect(bins.at(-1)?.end).toBe(100);
    expect(new Set(bins.map((bin) => bin.end - bin.start)).size).toBe(1);
    expect(bins[0]?.start).toBeLessThanOrEqual(0);
  });

  it("of reviews draw time in minutes and tell Anki's from Shuhari's in the tooltip", () => {
    const stats = statsFixture({
      days: [
        {
          day: STATS_TODAY,
          anki: statsKindsFixture({ young: { reviews: 2, study_ms: 120_000 } }),
          shuhari: statsKindsFixture({ young: { reviews: 1, study_ms: 60_000 } }),
        },
      ],
    });
    const count = statsReviewsBars(stats, "month", "count").at(-1);
    const time = statsReviewsBars(stats, "month", "time").at(-1);
    expect(count?.segments).toEqual([0, 0, 3, 0, 0]);
    expect(time?.segments).toEqual([0, 0, 3, 0, 0]);
    expect(count?.tooltip.length).toBeGreaterThan(1);
    expect(count?.tooltip).not.toEqual(time?.tooltip);
  });

  it("of reviews carry the year in their ticks once the range is longer than a year", () => {
    const stats = statsFixture({ days: daily(1_000) });
    const tickYear = (range: "month" | "all") => statsReviewsBars(stats, range, "count").some((bar) => bar.tick.includes("2026") || bar.tick.includes("2024"));
    expect(tickYear("all")).toBe(true);
    expect(tickYear("month")).toBe(false);
  });

  it("summarise the days studied in the range", () => {
    const stats = statsFixture({ days: daily(10) });
    expect(statsReviewsSummary(stats, "month")).not.toBe(statsReviewsSummary(stats, "all"));
    expect(statsReviewsSummary(statsFixture(), "month")).not.toBe("");
  });

  it("of cards started count each card once", () => {
    const stats = statsFixture({
      started: [
        { key: STATS_TODAY - 3, cards: 2 },
        { key: STATS_TODAY, cards: 5 },
      ],
    });
    expect(statsStartedBars(stats, "month").reduce((sum, bar) => sum + reviewsOf(bar), 0)).toBe(7);
  });

  it("of future due run from today for the window's length, with the backlog as one bar first when asked, never past the most bars", () => {
    const model = statsModelFixture({
      cards: 6,
      due: {
        backlog: [{ key: STATS_TODAY - 4, cards: 2 }],
        ahead: [
          { key: STATS_TODAY + 3, cards: 3 },
          { key: STATS_TODAY + 400, cards: 1 },
        ],
        later: 0,
        returning: 0,
      },
    });
    const stats = statsFixture({ model });
    const month = statsDueBars(stats, "month", false);
    expect(month).toHaveLength(30);
    expect(month[3]?.segments).toEqual([3]);
    const backlog = statsDueBars(stats, "month", true);
    expect(backlog[0]?.segments).toEqual([2]);
    expect(backlog.slice(1).map(reviewsOf)).toEqual(month.map(reviewsOf));
    const all = statsDueBars(stats, "all", true);
    expect(all.length).toBeLessThanOrEqual(STATS_BINS_MAX);
    expect(all.slice(1).reduce((sum, bar) => sum + reviewsOf(bar), 0)).toBe(4);
    expect(statsDueBars(statsFixture(), "month", true)).toEqual([]);
  });

  it("of durations show nothing for no cards, rather than one empty day", () => {
    expect(statsDurationBars({ days: [], beyond: 3 }, "all").bars).toEqual([]);
    const shown = statsDurationBars(
      {
        days: [
          { key: 0, cards: 1 },
          { key: 100, cards: 1 },
        ],
        beyond: 0,
      },
      "month",
    );
    expect(shown.past).toBe(1);
    expect(shown.bars.reduce((sum, bar) => sum + reviewsOf(bar), 0)).toBe(1);
  });

  it("of durations, difficulty and recall label the last bin no further than the range", () => {
    const shown = statsDurationBars(
      {
        days: [
          { key: 0, cards: 1 },
          { key: 99, cards: 1 },
        ],
        beyond: 0,
      },
      "all",
    );
    expect(shown.bars.at(-1)?.tooltip[0]).toContain("99");
    expect(shown.bars.at(-1)?.tooltip[0]).not.toContain("100");
    const difficulty = statsDifficultyBars([{ key: 99, cards: 4 }]);
    expect(difficulty).toHaveLength(18);
    expect(difficulty.at(-1)?.segments).toEqual([4]);
    expect(difficulty.at(-1)?.tooltip[0]).toContain("10.0");
    expect(statsDifficultyBars([])).toEqual([]);
  });

  it("of hours are the window's 24, and of buttons each group's five with the guesses on top", () => {
    const stats = statsFixture();
    expect(statsHourBars(stats, "year")).toHaveLength(24);
    const presses = { pressed: 5, guessed: 2 };
    const none = { pressed: 0, guessed: 0 };
    const young = { again: none, hard: none, good: presses, easy: none, stuck: none };
    const window = { ...stats.windows.month, buttons: { ...stats.windows.month.buttons, young } };
    const bars = statsButtonBars(statsFixture({ windows: { ...stats.windows, month: window } }), "month");
    expect(bars).toHaveLength(15);
    expect(bars[7]?.segments).toEqual([0, 3, 0, 2]);
    expect(bars.filter((bar) => bar.tick !== "")).toHaveLength(3);
  });

  it("are empty when every bar is", () => {
    expect(statsBarsEmpty([])).toBe(true);
    expect(statsBarsEmpty(statsHourBars(statsFixture(), "all"))).toBe(true);
    expect(statsBarsEmpty(statsStartedBars(statsFixture({ started: [{ key: STATS_TODAY, cards: 1 }] }), "month"))).toBe(false);
  });
});

describe("today and the calendar's years", () => {
  it("sum both sources since midnight and the reviews when due that passed", () => {
    const stats = statsFixture({
      days: [
        {
          day: STATS_TODAY,
          anki: statsKindsFixture({ learn: { reviews: 1, study_ms: 1_000 } }),
          shuhari: statsKindsFixture({ early: { reviews: 2, study_ms: 2_000 } }),
        },
      ],
    });
    const today = statsToday(stats);
    expect(today.reviews).toBe(3);
    expect(today.ms).toBe(3_000);
    expect(statsToday(statsFixture()).reviews).toBe(0);
    expect(statsPassedOf({ passed: 1, failed: 2 }, { passed: 3, failed: 0 })).toEqual({ passed: 4, failed: 2 });
    expect(statsPassedText({ passed: 0, failed: 0 })).toBe("–");
  });

  it("word the last 24 hours apart for a deck and the collection", () => {
    const stats = statsFixture();
    expect(statsRollingText(stats, true).what).not.toBe(statsRollingText(stats, false).what);
    expect(statsRollingText(stats, true).amount).toBe(statsRollingText(stats, false).amount);
  });

  it("open on the latest year with a review, from the first with one to today's", () => {
    const old = statsDayOf(2023, 5, 1);
    const last = statsDayOf(2025, 2, 1);
    const stats = statsFixture({
      days: [old, last].map((day) => ({ day, anki: statsKindsFixture({ learn: { reviews: 1, study_ms: 0 } }), shuhari: statsKindsFixture() })),
    });
    expect(statsCalendarYears(stats)).toEqual({ first: 2023, last: 2026, opening: 2025 });
    expect(statsCalendarYears(statsFixture())).toEqual({ first: 2026, last: 2026, opening: 2026 });
  });
});

describe("the answer's check", () => {
  it("passes the core's answer and refuses windows not ending today and lists out of order", () => {
    const stats = statsFixture();
    expect(statsCheck(stats)).toBeUndefined();
    expect(statsCheck({ ...stats, windows: { ...stats.windows, month: stats.windows.all } })).toBeDefined();
    expect(statsCheck({ ...stats, windows: { ...stats.windows, all: stats.windows.year } })).toBeDefined();
    expect(
      statsCheck({
        ...stats,
        started: [
          { key: 2, cards: 1 },
          { key: 1, cards: 1 },
        ],
      }),
    ).toBeDefined();
    expect(
      statsCheck({
        ...stats,
        model: statsModelFixture({
          retrievability: [
            { key: 9, cards: 1 },
            { key: 9, cards: 1 },
          ],
        }),
        maturity: [],
      }),
    ).toBeDefined();
  });

  it("wants the cards over time exactly with a model, in order and no later than today", () => {
    const withModel = statsFixture({ model: statsModelFixture(), maturity: [maturityOf(STATS_TODAY - 3, 1, 0, 0), maturityOf(STATS_TODAY, 0, 1, 0)] });
    expect(statsCheck(withModel)).toBeUndefined();
    expect(statsCheck({ ...withModel, maturity: undefined })).toBeDefined();
    expect(statsCheck(statsFixture({ maturity: [] }))).toBeDefined();
    expect(statsCheck({ ...withModel, maturity: [maturityOf(STATS_TODAY, 1, 0, 0), maturityOf(STATS_TODAY - 3, 0, 1, 0)] })).toBeDefined();
    expect(statsCheck({ ...withModel, maturity: [maturityOf(STATS_TODAY + 1, 1, 0, 0)] })).toBeDefined();
  });
});

function maturityOf(day: number, learning: number, young: number, mature: number, relearning = 0) {
  return { day, learning, relearning, young, mature };
}

describe("cards over time", () => {
  const maturity = [
    maturityOf(STATS_TODAY - 200, 5, 0, 0),
    maturityOf(STATS_TODAY - 100, 2, 3, 0),
    maturityOf(STATS_TODAY - 10, 1, 2, 4),
    maturityOf(STATS_TODAY - 9, 1, 1, 5, 2),
  ];

  it("carries each day's counts forward to the next change, with none before the first", () => {
    expect(statsMaturityOn(maturity, STATS_TODAY - 201)).toEqual([0, 0, 0, 0]);
    expect(statsMaturityOn(maturity, STATS_TODAY - 200)).toEqual([5, 0, 0, 0]);
    expect(statsMaturityOn(maturity, STATS_TODAY - 101)).toEqual([5, 0, 0, 0]);
    expect(statsMaturityOn(maturity, STATS_TODAY - 50)).toEqual([2, 0, 3, 0]);
    expect(statsMaturityOn(maturity, STATS_TODAY)).toEqual([1, 2, 1, 5]);
    expect(statsMaturityOn([], STATS_TODAY)).toEqual([0, 0, 0, 0]);
  });

  it("cuts a range with the counts carried in from before it, one bar a day ending today", () => {
    const bars = statsMaturityBars(statsFixture({ model: statsModelFixture(), maturity }), "month");
    expect(bars.length).toBe(30);
    // The first bar is 29 days before today's.
    expect(bars[0]?.segments).toEqual([2, 0, 3, 0]);
    expect(bars[18]?.segments).toEqual([2, 0, 3, 0]);
    expect(bars[19]?.segments).toEqual([1, 0, 2, 4]);
    expect(bars[20]?.segments).toEqual([1, 2, 1, 5]);
    expect(bars[29]?.segments).toEqual([1, 2, 1, 5]);
    // Each bar is labelled by its day, the tooltip by the day it ends.
    expect(bars[29]?.tick).toBe(statsDayShortText(STATS_TODAY, false));
    expect(bars[29]?.tooltip[0]).toContain(statsDayText(STATS_TODAY));
  });

  it("gives each coarsened bar the counts at the end of its last day, not their sum", () => {
    const stats = statsFixture({ model: statsModelFixture(), maturity });
    const bars = statsMaturityBars(stats, "year");
    expect(bars.length).toBeLessThanOrEqual(STATS_BINS_MAX);
    expect(bars[bars.length - 1]?.segments).toEqual([1, 2, 1, 5]);
    // Bins of six days ending today: the one before today's holds the changes of 10 and 9 days ago and ends 6 days ago, so it shows the later; the one before it ends 12 days ago.
    expect(bars[bars.length - 2]?.segments).toEqual([1, 2, 1, 5]);
    expect(bars[bars.length - 3]?.segments).toEqual([2, 0, 3, 0]);
    // A bar of six days is labelled by its first day, its tooltip by its last.
    expect(bars[bars.length - 1]?.tick).toBe(statsDayShortText(STATS_TODAY - 5, false));
    expect(bars[bars.length - 1]?.tooltip[0]).toContain(statsDayText(STATS_TODAY));
    const all = statsMaturityBars(stats, "all");
    expect(all[all.length - 1]?.segments).toEqual([1, 2, 1, 5]);
    // All of history starts at the first change.
    expect(all.some((bar) => bar.segments.join() === "5,0,0,0")).toBe(true);
    expect(statsMaturityBars(statsFixture(), "all")).toEqual([]);
  });
});

describe("the controller", () => {
  function controllerScene() {
    const views: StatsView[] = [];
    const calls: StatsRequest[] = [];
    const pending: { resolve: (stats: Stats) => void; reject: (error: unknown) => void }[] = [];
    let left = 0;
    const errors: unknown[] = [];
    const controller = statsControllerCreate({
      load: (request) => {
        calls.push(request);
        return new Promise<Stats>((resolve, reject) => pending.push({ resolve, reject }));
      },
      onChange: (view) => views.push(view),
      onLeave: () => {
        left += 1;
      },
      onError: (error) => errors.push(error),
    });
    return { controller, views, calls, pending, errors, left: () => left, last: () => views.at(-1) };
  }

  it("keeps the figures shown while another scope loads, and drops an answer a later choice overtook", async () => {
    const s = controllerScene();
    const started = s.controller.start();
    s.pending[0]?.resolve(statsFixture({ cards_unusable: 1 }));
    await started;
    expect(s.last()?.data.kind).toBe("ready");
    const first = s.controller.scopeChoose(1);
    expect(s.last()).toEqual({ deckId: 1, data: { kind: "loading", shown: statsFixture({ cards_unusable: 1 }) } });
    const second = s.controller.scopeChoose(2);
    s.pending[2]?.resolve(statsFixture({ cards_unusable: 2 }));
    await second;
    s.pending[1]?.resolve(statsFixture({ cards_unusable: 3 }));
    await first;
    const last = s.last();
    expect(last?.deckId).toBe(2);
    expect(last?.data.kind === "ready" && last.data.stats.cards_unusable).toBe(2);
    expect(s.calls).toEqual([{}, { deck_id: 1 }, { deck_id: 2 }]);
  });

  it("shows figures it cannot draw as a failure, and tries the same scope again on retry", async () => {
    const s = controllerScene();
    const chosen = s.controller.scopeChoose(4);
    s.pending[0]?.resolve(
      statsFixture({
        started: [
          { key: 2, cards: 1 },
          { key: 1, cards: 1 },
        ],
      }),
    );
    await chosen;
    expect(s.last()?.data.kind).toBe("failed");
    expect(s.errors).toHaveLength(1);
    const retried = s.controller.retry();
    s.pending[1]?.resolve(statsFixture());
    await retried;
    expect(s.last()).toEqual({ deckId: 4, data: { kind: "ready", stats: statsFixture() } });
    expect(s.calls).toEqual([{ deck_id: 4 }, { deck_id: 4 }]);
  });

  it("shows a failure and reports it, and leaves once on back, dropping what comes after", async () => {
    const s = controllerScene();
    const started = s.controller.start();
    s.pending[0]?.reject(new ErrorCommand("stats", { kind: "user", code: "deck-unknown", message: "no such deck" }));
    await started;
    expect(s.last()?.data.kind).toBe("failed");
    expect(s.errors).toHaveLength(1);
    const loading = s.controller.scopeChoose(1);
    s.controller.back();
    s.controller.back();
    expect(s.left()).toBe(1);
    const views = s.views.length;
    s.pending[1]?.resolve(statsFixture());
    await loading;
    expect(s.views).toHaveLength(views);
  });
});
