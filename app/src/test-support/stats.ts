// Test data: the statistics of a scope as the core sends them, with the fields a test cares about overridden.

import type { Stats, StatsButtons, StatsKinds, StatsModel, StatsRetentionWindow, StatsSpan, StatsWindow } from "../generated/ipc";

/** Today in the fixtures: 2026-12-04. */
export const STATS_TODAY = 20_791;

export function statsKindsFixture(overrides: Partial<StatsKinds> = {}): StatsKinds {
  const none = { reviews: 0, study_ms: 0 };
  return { learn: none, relearn: none, young: none, mature: none, early: none, ...overrides };
}

function buttonsNone(): StatsButtons {
  const none = { pressed: 0, guessed: 0 };
  return { again: none, hard: none, good: none, easy: none, stuck: none };
}

function windowOf(span: StatsSpan): StatsWindow {
  return {
    span,
    hours: Array.from({ length: 24 }, () => ({ reviews: 0, passed: 0 })),
    buttons: { learn: buttonsNone(), young: buttonsNone(), mature: buttonsNone() },
  };
}

function retentionOf(span: StatsSpan): StatsRetentionWindow {
  const none = { passed: 0, failed: 0 };
  return { span, anki: { young: none, mature: none }, shuhari: { young: none, mature: none }, predicted_reviews: 0, predicted_sum: 0 };
}

const back = (days: number): StatsSpan => ({ first: STATS_TODAY - days + 1, end: STATS_TODAY + 1 });

/** A scope with nothing in it but the windows and spans the core always sends, and no model. */
export function statsFixture(overrides: Partial<Stats> = {}): Stats {
  return {
    today: { day: STATS_TODAY, rolling: { reviews: 0, study_ms: 0 } },
    days: [],
    card_counts: { new: 0, learning: 0, relearning: 0, young: 0, mature: 0, reset: 0, unscheduled: 0, suspended: 0, anki: 0, unsupported: 0 },
    windows: { month: windowOf(back(30)), quarter: windowOf(back(90)), year: windowOf(back(365)), all: windowOf({}) },
    retention: {
      today: retentionOf(back(1)),
      yesterday: retentionOf({ first: STATS_TODAY - 1, end: STATS_TODAY }),
      week: retentionOf(back(7)),
      month: retentionOf(back(30)),
      year: retentionOf(back(365)),
      all: retentionOf({}),
    },
    started: [],
    cards_unusable: 0,
    ...overrides,
  };
}

/** A model's figures over `cards` cards, every list empty unless overridden. */
export function statsModelFixture(overrides: Partial<StatsModel> = {}): StatsModel {
  const none = { days: [], beyond: 0 };
  return {
    cards: 0,
    intervals: none,
    stability: none,
    difficulty: [],
    retrievability: [],
    recall_sum: 0,
    due: { backlog: [], ahead: [], later: 0, returning: 0 },
    ...overrides,
  };
}
