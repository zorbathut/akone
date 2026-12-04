//! The Statistics screen's command: the core's figures (`shuhari_core::stats`) for one scope under this device's time zone (`StatsCalendarLocal`), as the DTOs the front end reads. Every core type is taken apart field by field here and nowhere else, so that a field the core adds or drops fails to compile in this one place.

use std::collections::BTreeMap;

use shuhari_core::stats as core;
use shuhari_core::stats::{StatsCalendarLocal, StatsScope};

use crate::app_state::AppState;
use crate::dto::{
    ErrorReport, Stats, StatsAmount, StatsButtonGroups, StatsButtons, StatsCardCounts, StatsDay,
    StatsDue, StatsDurations, StatsHour, StatsKinds, StatsMaturity, StatsModel, StatsPassed,
    StatsPresses, StatsRequest, StatsRetained, StatsRetention, StatsRetentionWindow, StatsSpan,
    StatsTally, StatsToday, StatsWindow, StatsWindows,
};

/// The statistics of the collection or of one deck, worked out under the session's lock: the table they are reduced from is kept on the session, so only the first call after an import or a write builds it.
pub fn stats(state: &AppState, request: StatsRequest) -> Result<Stats, ErrorReport> {
    let scope = match request.deck_id {
        None => StatsScope::Collection,
        Some(deck_id) => StatsScope::Deck { deck_id },
    };
    let stats = state.lock()?.session.stats(scope, &StatsCalendarLocal)?;
    Ok(stats_dto(stats))
}

fn tallies<K: Into<i64> + Copy>(map: &BTreeMap<K, u64>) -> Vec<StatsTally> {
    map.iter()
        .map(|(key, cards)| StatsTally {
            key: (*key).into(),
            cards: *cards,
        })
        .collect()
}

fn amount(amount: core::StatsAmount) -> StatsAmount {
    let core::StatsAmount { reviews, study_ms } = amount;
    StatsAmount { reviews, study_ms }
}

fn kinds(kinds: core::StatsKinds) -> StatsKinds {
    let core::StatsKinds {
        learn,
        relearn,
        young,
        mature,
        early,
    } = kinds;
    StatsKinds {
        learn: amount(learn),
        relearn: amount(relearn),
        young: amount(young),
        mature: amount(mature),
        early: amount(early),
    }
}

fn span(span: core::StatsSpan) -> StatsSpan {
    let core::StatsSpan { first, end } = span;
    StatsSpan { first, end }
}

fn durations(durations: core::StatsDurations) -> StatsDurations {
    let core::StatsDurations { days, beyond } = durations;
    StatsDurations {
        days: tallies(&days),
        beyond,
    }
}

fn presses(presses: core::StatsPresses) -> StatsPresses {
    let core::StatsPresses { pressed, guessed } = presses;
    StatsPresses { pressed, guessed }
}

fn buttons(buttons: core::StatsButtons) -> StatsButtons {
    let core::StatsButtons {
        again,
        hard,
        good,
        easy,
        stuck,
    } = buttons;
    StatsButtons {
        again: presses(again),
        hard: presses(hard),
        good: presses(good),
        easy: presses(easy),
        stuck: presses(stuck),
    }
}

fn window(window: core::StatsWindow) -> StatsWindow {
    let core::StatsWindow {
        span: window_span,
        hours,
        buttons: groups,
    } = window;
    let core::StatsButtonGroups {
        learn,
        young,
        mature,
    } = groups;
    StatsWindow {
        span: span(window_span),
        hours: hours
            .into_iter()
            .map(|core::StatsHour { reviews, passed }| StatsHour { reviews, passed })
            .collect(),
        buttons: StatsButtonGroups {
            learn: buttons(learn),
            young: buttons(young),
            mature: buttons(mature),
        },
    }
}

fn passed(passed: core::StatsPassed) -> StatsPassed {
    let core::StatsPassed {
        passed: count,
        failed,
    } = passed;
    StatsPassed {
        passed: count,
        failed,
    }
}

fn retained(retained: core::StatsRetained) -> StatsRetained {
    let core::StatsRetained { young, mature } = retained;
    StatsRetained {
        young: passed(young),
        mature: passed(mature),
    }
}

fn retention_window(window: core::StatsRetentionWindow) -> StatsRetentionWindow {
    let core::StatsRetentionWindow {
        span: window_span,
        anki,
        shuhari,
        predicted_reviews,
        predicted_sum,
    } = window;
    StatsRetentionWindow {
        span: span(window_span),
        anki: retained(anki),
        shuhari: retained(shuhari),
        predicted_reviews,
        predicted_sum,
    }
}

fn model(model: core::StatsModel) -> StatsModel {
    let core::StatsModel {
        cards,
        intervals,
        stability,
        difficulty,
        retrievability,
        recall_sum,
        due,
    } = model;
    let core::StatsDue {
        backlog,
        ahead,
        later,
        returning,
    } = due;
    StatsModel {
        cards,
        intervals: durations(intervals),
        stability: durations(stability),
        difficulty: tallies(&difficulty),
        retrievability: tallies(&retrievability),
        recall_sum,
        due: StatsDue {
            backlog: tallies(&backlog),
            ahead: tallies(&ahead),
            later,
            returning,
        },
    }
}

fn stats_dto(stats: core::Stats) -> Stats {
    let core::Stats {
        today,
        days,
        card_counts,
        model: stats_model,
        windows,
        retention,
        started,
        maturity,
        cards_unusable,
    } = stats;
    let core::StatsToday {
        day: today_day,
        rolling,
    } = today;
    let core::StatsWindows {
        month: month_window,
        quarter: quarter_window,
        year: year_window,
        all: all_window,
    } = windows;
    let core::StatsRolling { reviews, study_ms } = rolling;
    let core::StatsCardCounts {
        new,
        learning,
        relearning,
        young,
        mature,
        reset,
        unscheduled,
        suspended,
        anki,
        unsupported,
    } = card_counts;
    let core::StatsRetention {
        today: retention_today,
        yesterday,
        week,
        month,
        year,
        all,
    } = retention;
    Stats {
        today: StatsToday {
            day: today_day,
            rolling: StatsAmount { reviews, study_ms },
        },
        days: days
            .into_iter()
            .map(|(day, core::StatsDay { anki, shuhari })| StatsDay {
                day,
                anki: kinds(anki),
                shuhari: kinds(shuhari),
            })
            .collect(),
        card_counts: StatsCardCounts {
            new,
            learning,
            relearning,
            young,
            mature,
            reset,
            unscheduled,
            suspended,
            anki,
            unsupported,
        },
        model: stats_model.map(model),
        windows: StatsWindows {
            month: window(month_window),
            quarter: window(quarter_window),
            year: window(year_window),
            all: window(all_window),
        },
        retention: StatsRetention {
            today: retention_window(retention_today),
            yesterday: retention_window(yesterday),
            week: retention_window(week),
            month: retention_window(month),
            year: retention_window(year),
            all: retention_window(all),
        },
        started: tallies(&started),
        maturity: maturity.map(|days| {
            days.into_iter()
                .map(|(day, counts)| {
                    let core::StatsMaturity {
                        learning,
                        relearning,
                        young,
                        mature,
                    } = counts;
                    StatsMaturity {
                        day,
                        learning,
                        relearning,
                        young,
                        mature,
                    }
                })
                .collect()
        }),
        cards_unusable,
    }
}
