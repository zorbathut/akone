//! Statistics (`stats`, `Session::stats`): each review's kind by the history rule and Anki's labels, answers in force, local days, the rolling 24 hours, scope, card counts, the model's figures, true retention, and that nothing is written.

mod support;

use std::path::{Path, PathBuf};

use shuhari_core::anki_read::{AnkiDeck, AnkiDeckKind};
use shuhari_core::card_browse::CardBrowseState;
use shuhari_core::event::{EventRevealButton, EventSchedulerReason, card_id_anki_parse};
use shuhari_core::history::{Grade, HistoryAnkiRow, HistoryCard, HistoryPhase};
use shuhari_core::model::{MODEL_DEFAULT_PARAMETERS, Model, ModelCrossing, ModelState};
use shuhari_core::scheduler::SCHEDULER_LAPSE_RETURN_MS;
use shuhari_core::session::{Session, SessionNext};
use shuhari_core::settings::SettingsChange;
use shuhari_core::stats::{
    STATS_MATURE_MS, STATS_STABILITY_RECALL, Stats, StatsButtons, StatsCalendar,
    StatsCalendarFixed, StatsKinds, StatsMaturity, StatsPassed, StatsScope, StatsSource,
    stats_memory_mature,
};
use shuhari_core::store::{AnkiImportReplace, StoreOpenMode};
use shuhari_core::study::{StudyCounted, StudyLog};
use shuhari_core::template::MediaBase;
use support::{
    AnkiFixture, DAY_MS, FIXTURE_CARD_FILTERED, FIXTURE_DECK_TURKISH, REVIEW_CARD_LEARNED,
    REVIEW_CARD_NEW_EARLY, REVIEW_LEARNED_FIRST_MS, SESSION_MEDIA_BASE, SessionScene, card_turkish,
    early_sitting, early_sitting_fixture, early_sitting_prepare, note_basic, revlog_kind,
    store_open_mode, tree_state,
};

const MINUTE_MS: i64 = 60_000;
const HOUR_MS: i64 = 60 * MINUTE_MS;
/// The card the review deck's standard part has rows of, since deleted.
const CARD_DELETED: i64 = 1_710_000_000_099;
/// The Default deck's card, which stays in Anki.
const CARD_DEFAULT_DECK: i64 = 1_710_000_000_002;
/// Three hours east of UTC, as the fake clocks' own offset.
const CALENDAR: StatsCalendarFixed = StatsCalendarFixed {
    offset_ms: 3 * HOUR_MS,
};

/// The moment local midnight starts `day` under `CALENDAR`.
fn midnight(day: i32) -> i64 {
    i64::from(day) * DAY_MS - CALENDAR.offset_ms
}

fn stats_all(session: &mut Session) -> Stats {
    session.stats(StatsScope::Collection, &CALENDAR).unwrap()
}

fn kinds(stats: &Stats, source: StatsSource) -> StatsKinds {
    kinds_where(stats, source, |_| true)
}

/// `kinds` over the days `on` holds.
fn kinds_where(stats: &Stats, source: StatsSource, on: impl Fn(i32) -> bool) -> StatsKinds {
    let mut total = StatsKinds::default();
    for day in stats
        .days
        .iter()
        .filter(|(day, _)| on(**day))
        .map(|(_, day)| day)
    {
        let kinds = match source {
            StatsSource::Anki => day.anki,
            StatsSource::Shuhari => day.shuhari,
        };
        for (sum, add) in [
            (&mut total.learn, kinds.learn),
            (&mut total.relearn, kinds.relearn),
            (&mut total.young, kinds.young),
            (&mut total.mature, kinds.mature),
            (&mut total.early, kinds.early),
        ] {
            sum.reviews += add.reviews;
            sum.study_ms += add.study_ms;
        }
    }
    total
}

/// Reviews by kind: learn, relearn, young, mature, early.
fn counts(kinds: StatsKinds) -> [u64; 5] {
    [
        kinds.learn.reviews,
        kinds.relearn.reviews,
        kinds.young.reviews,
        kinds.mature.reviews,
        kinds.early.reviews,
    ]
}

/// Puts up `next`, reports it shown, waits `think_ms` and grades it; its card id and review event id.
fn answer(
    scene: &SessionScene,
    session: &mut Session,
    next: SessionNext,
    grade: Grade,
    guessed: bool,
) -> (i64, String) {
    let SessionNext::Presented(presented) = next else {
        panic!("a card is up: {next:?}")
    };
    session.review_shown(1).unwrap();
    scene.clock.advance(5_000);
    session
        .review_reveal(EventRevealButton::Show, 2, vec![])
        .unwrap();
    session
        .review_grade(grade, guessed, 3, 4, vec![], Vec::new())
        .unwrap();
    (
        card_id_anki_parse(&presented.card_id).unwrap(),
        session.review_last().unwrap().to_string(),
    )
}

/// A stuck press on `next`, moved on from.
fn stuck(scene: &SessionScene, session: &mut Session, next: SessionNext) -> String {
    let SessionNext::Presented(_) = next else {
        panic!("a card is up: {next:?}")
    };
    session.review_shown(1).unwrap();
    scene.clock.advance(5_000);
    session
        .review_reveal(EventRevealButton::Stuck, 2, vec![])
        .unwrap();
    session.review_continue(3, 4, vec![], Vec::new()).unwrap();
    session.review_last().unwrap().to_string()
}

/// The review deck with only the learned card and one new card in the Turkish deck, and on the deleted card, besides its Review row: a Review row of a mature interval, a cramming row, a filtered review that reschedules, a Manual row and a Rescheduled row.
fn one_learned_fixture() -> AnkiFixture {
    let mut fixture = AnkiFixture::review_deck();
    fixture.cards.retain(|card| {
        card.did != FIXTURE_DECK_TURKISH
            || [REVIEW_CARD_LEARNED, REVIEW_CARD_NEW_EARLY].contains(&card.id)
    });
    let mut mature = revlog_kind(1_720_000_100_000, CARD_DELETED, 3, 1);
    mature.last_ivl = 30;
    let mut cram = revlog_kind(1_720_000_200_000, CARD_DELETED, 3, 3);
    cram.factor = 0;
    let filtered = revlog_kind(1_720_000_300_000, CARD_DELETED, 1, 3);
    let manual = revlog_kind(1_720_000_400_000, CARD_DELETED, 3, 4);
    let rescheduled = revlog_kind(1_720_000_500_000, CARD_DELETED, 0, 5);
    fixture
        .revlog
        .extend([mature, cram, filtered, manual, rescheduled]);
    fixture.revlog.sort_by_key(|row| row.id);
    fixture
}

/// A session on `scene` with no new cards by themselves.
fn session_quiet(scene: &SessionScene) -> Session {
    let mut session = scene.session();
    session
        .settings_set(&SettingsChange {
            daily_target_minutes: Some(0.0),
            ..Default::default()
        })
        .unwrap();
    session
}

/// When the card is due, as Browse has it.
fn due_at(session: &mut Session, card_id: i64) -> i64 {
    session
        .browse_card(card_id)
        .unwrap()
        .prediction
        .unwrap()
        .due_at_ms
        .unwrap()
}

/// The learned card, long overdue, failed (a mature review that lapses), its return passed (relearning), passed again when due under three weeks later (young) and three weeks or more after that (mature); the new card shown (learning). Anki's rows keep their labels: Manual and Rescheduled rows count nowhere, cramming and a filtered review that reschedules are early.
#[test]
fn each_review_lands_in_the_kind_its_history_or_its_anki_label_gives() {
    let scene = SessionScene::with_fixture(&one_learned_fixture());
    let mut session = session_quiet(&scene);
    let next = session.review_next().unwrap();
    assert_eq!(
        answer(&scene, &mut session, next, Grade::Again, false).0,
        REVIEW_CARD_LEARNED
    );
    scene.clock.advance(SCHEDULER_LAPSE_RETURN_MS + MINUTE_MS);
    let next = session.review_next().unwrap();
    assert_eq!(
        answer(&scene, &mut session, next, Grade::Good, false).0,
        REVIEW_CARD_LEARNED
    );
    let returned_ms = scene.clock.peek();
    let due = due_at(&mut session, REVIEW_CARD_LEARNED);
    assert!(
        due - returned_ms < 21 * DAY_MS,
        "due {due}, returned {returned_ms}"
    );
    scene.clock.set(due + MINUTE_MS);
    let next = session.review_next().unwrap();
    assert_eq!(
        answer(&scene, &mut session, next, Grade::Good, false).0,
        REVIEW_CARD_LEARNED
    );
    let young_ms = scene.clock.peek();
    scene
        .clock
        .set(due_at(&mut session, REVIEW_CARD_LEARNED).max(young_ms + 21 * DAY_MS) + MINUTE_MS);
    let next = session.review_next().unwrap();
    assert_eq!(
        answer(&scene, &mut session, next, Grade::Good, false).0,
        REVIEW_CARD_LEARNED
    );
    let next = session.review_new().unwrap();
    assert_eq!(
        answer(&scene, &mut session, next, Grade::Again, false).0,
        REVIEW_CARD_NEW_EARLY
    );
    let stats = stats_all(&mut session);
    assert_eq!(counts(kinds(&stats, StatsSource::Shuhari)), [1, 1, 1, 2, 0]);
    // The review deck's rows: two Learning rows; Review rows of the Default card (2), the cloze card (2), the learned card and the deleted card, all of an interval of a day; and the deleted card's rows added here.
    assert_eq!(counts(kinds(&stats, StatsSource::Anki)), [2, 0, 6, 1, 2]);
    let shuhari = kinds(&stats, StatsSource::Shuhari);
    assert!(shuhari.learn.study_ms > 0 && shuhari.mature.study_ms > 0);
    // An Anki row's time is its own `time`.
    assert_eq!(kinds(&stats, StatsSource::Anki).mature.study_ms, 4_321);
    // Every card's first review ever: the new card's today, every other card's in Anki.
    // Every Anki card's first row is on one day of 2024.
    assert_eq!(
        stats.started,
        std::collections::BTreeMap::from([
            (CALENDAR.day(REVIEW_LEARNED_FIRST_MS), 5),
            (stats.today.day, 1)
        ])
    );
    assert_eq!(stats.cards_unusable, 0);
}

/// Cards picked not yet due are early; a review proper of a record that states no reason (written before reasons existed) is not.
#[test]
fn a_card_picked_not_yet_due_is_early_and_an_old_record_without_a_reason_is_not() {
    let scene = SessionScene::with_fixture(&early_sitting_fixture());
    let mut session = scene.session();
    let prepared_from_ms = scene.clock.peek();
    early_sitting_prepare(&scene, &mut session);
    // The cards' reviews before the sitting were made from `prepared_from_ms` on; the sitting starts here.
    let early_gap_ms = scene.clock.peek() - prepared_from_ms;
    // The sitting's room is set for the fixed charge of a first day.
    session.intake_cost_set(shuhari_core::scheduler::SchedulerIntakeCost::Fixed);
    let reasons = early_sitting(&scene, &mut session);
    let early = reasons
        .iter()
        .filter(|reason| {
            matches!(
                reason,
                EventSchedulerReason::Early
                    | EventSchedulerReason::EarlyGuessable
                    | EventSchedulerReason::EarlyUnestimated
                    | EventSchedulerReason::Ahead
            )
        })
        .count() as u64;
    assert!(early > 0, "{reasons:?}");
    let stats = stats_all(&mut session);
    let shuhari = kinds(&stats, StatsSource::Shuhari);
    assert_eq!(shuhari.early.reviews, early);
    // Early reviews are left out of true retention and of the hours, and stay on their buttons.
    let all = stats.retention.all.shuhari;
    assert_eq!(
        all.young.passed + all.young.failed + all.mature.passed + all.mature.failed,
        shuhari.young.reviews + shuhari.mature.reviews
    );
    let window = &stats.windows.all;
    let hours: u64 = window.hours.iter().map(|hour| hour.reviews).sum();
    let anki = kinds(&stats, StatsSource::Anki);
    let all_reviews: u64 = counts(shuhari).iter().sum::<u64>() + counts(anki).iter().sum::<u64>();
    assert_eq!(
        hours,
        all_reviews - shuhari.early.reviews - anki.early.reviews
    );
    let buttons = window.buttons;
    let pressed: u64 = [buttons.learn, buttons.young, buttons.mature]
        .iter()
        .map(|group| {
            group.again.pressed
                + group.hard.pressed
                + group.good.pressed
                + group.easy.pressed
                + group.stuck.pressed
        })
        .sum();
    assert_eq!(pressed, all_reviews);
    // An early review is grouped by its gap since its card's review before the sitting.
    let span = stats.windows.month.span;
    let shuhari = kinds_where(&stats, StatsSource::Shuhari, |day| span.holds(day));
    assert_eq!(shuhari.early.reviews, early);
    let month = stats.windows.month.buttons;
    let presses = |group: StatsButtons| {
        group.again.pressed
            + group.hard.pressed
            + group.good.pressed
            + group.easy.pressed
            + group.stuck.pressed
    };
    let (early_young, early_mature) = if early_gap_ms >= 21 * DAY_MS {
        (0, shuhari.early.reviews)
    } else {
        (shuhari.early.reviews, 0)
    };
    assert_eq!(presses(month.young), shuhari.young.reviews + early_young);
    assert_eq!(presses(month.mature), shuhari.mature.reviews + early_mature);
    assert_eq!(
        presses(month.learn),
        shuhari.learn.reviews + shuhari.relearn.reviews
    );

    let root = tempfile::tempdir().unwrap();
    let mut session = fixture_session(&root, "store-v1-session");
    let shuhari = kinds(&stats_all(&mut session), StatsSource::Shuhari);
    assert_eq!(shuhari.early.reviews, 0);
    assert!(
        shuhari.young.reviews + shuhari.mature.reviews > 0,
        "{shuhari:?}"
    );
}

/// A script's reviews count nowhere, not even in time; an abandoned showing counts in time and not as a review.
#[test]
fn a_script_s_review_counts_nowhere_and_an_abandoned_showing_only_in_time() {
    let scene = SessionScene::with_fixture(&one_learned_fixture());
    let mut session = session_quiet(&scene);
    let before = stats_all(&mut session);
    session.scripted_set(true);
    let next = session.review_next().unwrap();
    answer(&scene, &mut session, next, Grade::Good, false);
    session.scripted_set(false);
    let scripted = stats_all(&mut session);
    assert_eq!(scripted.days, before.days);
    assert_eq!(scripted.today.rolling, before.today.rolling);
    let SessionNext::Presented(_) = session.review_new().unwrap() else {
        panic!("a new card is up")
    };
    session.review_shown(1).unwrap();
    scene.clock.advance(7_000);
    session.review_abandon(None, vec![], Vec::new()).unwrap();
    let stats = stats_all(&mut session);
    let shuhari = kinds(&stats, StatsSource::Shuhari);
    assert_eq!(counts(shuhari), [0; 5]);
    // A new card being shown is learning.
    assert!(shuhari.learn.study_ms >= 7_000, "{shuhari:?}");
    assert_eq!(stats.today.rolling.reviews, 0);
    assert_eq!(stats.today.rolling.study_ms, shuhari.learn.study_ms);
}

/// A correction changes the button and the pass of the review it names, without adding one; a guess counts on the button pressed and as a failure; a stuck press is its own button and a failure.
#[test]
fn corrections_guesses_and_stuck_presses_count_on_their_button_and_as_failures() {
    let scene = SessionScene::with_fixture(&one_learned_fixture());
    let mut session = session_quiet(&scene);
    let next = session.review_next().unwrap();
    let (_, review_id) = answer(&scene, &mut session, next, Grade::Good, false);
    let graded = stats_all(&mut session);
    let buttons = graded.windows.month.buttons.mature;
    assert_eq!((buttons.good.pressed, buttons.again.pressed), (1, 0));
    assert_eq!(
        graded.retention.all.shuhari.mature,
        StatsPassed {
            passed: 1,
            failed: 0
        }
    );
    session
        .review_correct(&review_id, Some(Grade::Hard), None)
        .unwrap();
    let corrected = stats_all(&mut session);
    let buttons = corrected.windows.month.buttons.mature;
    assert_eq!((buttons.good.pressed, buttons.hard.pressed), (0, 1));
    assert_eq!(
        counts(kinds(&corrected, StatsSource::Shuhari)),
        counts(kinds(&graded, StatsSource::Shuhari))
    );
    session
        .review_correct(&review_id, None, Some(true))
        .unwrap();
    let guessed = stats_all(&mut session);
    let buttons = guessed.windows.month.buttons.mature;
    assert_eq!((buttons.hard.pressed, buttons.hard.guessed), (1, 1));
    assert_eq!(
        guessed.retention.all.shuhari.mature,
        StatsPassed {
            passed: 0,
            failed: 1
        }
    );
    let hour = usize::from(CALENDAR.hour(scene.clock.peek()));
    assert_eq!(guessed.windows.month.hours[hour].reviews, 1);
    assert_eq!(guessed.windows.month.hours[hour].passed, 0);
    // The record states the recall predicted for it, in the retention's mean.
    assert_eq!(guessed.retention.all.predicted_reviews, 1);
    assert!(guessed.retention.all.predicted_sum > 0.0);

    let next = session.review_new().unwrap();
    stuck(&scene, &mut session, next);
    let pressed = stats_all(&mut session);
    assert_eq!(pressed.windows.month.buttons.learn.stuck.pressed, 1);
    assert_eq!(kinds(&pressed, StatsSource::Shuhari).learn.reviews, 1);

    // A stuck press on a card due is a failed review.
    let scene = SessionScene::with_fixture(&AnkiFixture::review_deck_wide(4));
    let mut session = session_quiet(&scene);
    let next = session.review_next().unwrap();
    stuck(&scene, &mut session, next);
    let due = stats_all(&mut session);
    assert_eq!(due.windows.month.buttons.mature.stuck.pressed, 1);
    assert_eq!(
        due.retention.today.shuhari.mature,
        StatsPassed {
            passed: 0,
            failed: 1
        }
    );
    let hour = usize::from(CALENDAR.hour(scene.clock.peek()));
    assert_eq!(
        (
            due.windows.month.hours[hour].reviews,
            due.windows.month.hours[hour].passed
        ),
        (1, 0)
    );
}

/// Reviews either side of local midnight fall on two days, and the windows and true retention turn there: today, yesterday and the last week.
#[test]
fn days_and_windows_turn_at_local_midnight() {
    let scene = SessionScene::with_fixture(&AnkiFixture::review_deck_wide(4));
    let mut session = session_quiet(&scene);
    let day = CALENDAR.day(scene.clock.peek()) + 1;
    scene.clock.set(midnight(day) - 30_000);
    let next = session.review_next().unwrap();
    answer(&scene, &mut session, next, Grade::Good, false);
    assert!(scene.clock.peek() < midnight(day));
    scene.clock.set(midnight(day) + 1_000);
    let next = session.review_next().unwrap();
    answer(&scene, &mut session, next, Grade::Again, false);
    let stats = stats_all(&mut session);
    assert_eq!(stats.today.day, day);
    let shuhari = |day: i32| {
        let kinds = stats.days[&day].shuhari;
        counts(kinds).iter().sum::<u64>()
    };
    assert_eq!((shuhari(day - 1), shuhari(day)), (1, 1));
    let retained = |passed: StatsPassed| (passed.passed, passed.failed);
    assert_eq!(retained(stats.retention.today.shuhari.mature), (0, 1));
    assert_eq!(retained(stats.retention.yesterday.shuhari.mature), (1, 0));
    assert_eq!(retained(stats.retention.week.shuhari.mature), (1, 1));
    assert_eq!(stats.windows.month.hours[0].reviews, 1);
    assert_eq!(stats.windows.month.hours[23].reviews, 1);
    // The Anki rows of 2024 are in all of history only.
    assert_eq!(stats.retention.year.anki, Default::default());
    assert!(stats.retention.all.anki.young.passed > 0);
}

/// A calendar whose offset steps forward an hour at a moment, as daylight saving does: each review is placed by the day and hour it gives.
struct CalendarSaving {
    switch_ms: i64,
}

impl CalendarSaving {
    fn offset_ms(&self, time_ms: i64) -> i64 {
        if time_ms < self.switch_ms {
            2 * HOUR_MS
        } else {
            3 * HOUR_MS
        }
    }
}

impl StatsCalendar for CalendarSaving {
    fn day(&self, time_ms: i64) -> i32 {
        StatsCalendarFixed {
            offset_ms: self.offset_ms(time_ms),
        }
        .day(time_ms)
    }

    fn hour(&self, time_ms: i64) -> u8 {
        StatsCalendarFixed {
            offset_ms: self.offset_ms(time_ms),
        }
        .hour(time_ms)
    }
}

#[test]
fn a_review_is_placed_by_the_calendar_s_day_and_hour_across_a_change_of_offset() {
    let scene = SessionScene::with_fixture(&AnkiFixture::review_deck_wide(4));
    let mut session = session_quiet(&scene);
    // 01:00 at +2 is 02:00 at +3, the switch's moment; reviews a little before it and a little after.
    let day = CALENDAR.day(scene.clock.peek()) + 1;
    let switch_ms = i64::from(day) * DAY_MS - HOUR_MS;
    let calendar = CalendarSaving { switch_ms };
    scene.clock.set(switch_ms - 20 * MINUTE_MS);
    let next = session.review_next().unwrap();
    answer(&scene, &mut session, next, Grade::Good, false);
    scene.clock.set(switch_ms + 20 * MINUTE_MS);
    let next = session.review_next().unwrap();
    answer(&scene, &mut session, next, Grade::Good, false);
    let stats = session.stats(StatsScope::Collection, &calendar).unwrap();
    let hours = stats.windows.month.hours;
    assert_eq!(
        (hours[0].reviews, hours[1].reviews, hours[2].reviews),
        (1, 0, 1)
    );
    assert_eq!(counts(stats.days[&day].shuhari).iter().sum::<u64>(), 2);
}

/// The rolling 24 hours are the study Home counts (`StudyLog` under `StudyCounted::All`), reviews and abandonments alike, those of more than a day ago left out.
#[test]
fn the_rolling_day_is_the_study_home_counts() {
    let scene = SessionScene::with_fixture(&AnkiFixture::review_deck_wide(6));
    let mut session = session_quiet(&scene);
    let next = session.review_next().unwrap();
    answer(&scene, &mut session, next, Grade::Good, false);
    scene.clock.advance(DAY_MS + HOUR_MS);
    let next = session.review_next().unwrap();
    answer(&scene, &mut session, next, Grade::Good, false);
    let SessionNext::Presented(_) = session.review_next().unwrap() else {
        panic!("a card is up")
    };
    session.review_shown(1).unwrap();
    scene.clock.advance(9_000);
    session.review_abandon(None, vec![], Vec::new()).unwrap();
    scene.clock.step_set(0);
    let stats = stats_all(&mut session);
    let now_ms = scene.clock.peek();
    let ledger = session.store().ledger().unwrap();
    let study = StudyLog::from_ledger(&ledger).milliseconds(now_ms, StudyCounted::All);
    assert_eq!(stats.today.rolling.study_ms, study);
    assert_eq!(stats.today.rolling.reviews, 1);
    assert!(study > 9_000);
    let shuhari = kinds(&stats, StatsSource::Shuhari);
    assert!(shuhari.young.study_ms + shuhari.mature.study_ms + shuhari.learn.study_ms > study);
}

/// Decks `Langs`, `Langs::Turkish` and `LangsX`, one card each, each reviewed once in Anki; and the Turkish deck handed over.
fn decks_fixture() -> AnkiFixture {
    let mut fixture = AnkiFixture::review_deck();
    for (index, name) in ["Langs", "Langs\u{1f}Turkish", "LangsX"].iter().enumerate() {
        let index = index as i64;
        let deck_id = 1_790_000_000_000 + index;
        fixture.decks.push(AnkiDeck {
            id: deck_id,
            name: name.to_string(),
            mtime_secs: 1_700_000_000,
            usn: 0,
            kind: AnkiDeckKind::Normal,
        });
        let note_id = 1_791_000_000_000 + index;
        fixture.notes.push(note_basic(
            note_id,
            &format!("q{index}"),
            &format!("a{index}"),
        ));
        let mut card = card_turkish(1_792_000_000_000 + index, note_id, None);
        card.did = deck_id;
        fixture.cards.push(card);
        fixture.revlog.push(revlog_kind(
            1_721_000_000_000 + index,
            1_792_000_000_000 + index,
            3,
            0,
        ));
    }
    fixture.revlog.sort_by_key(|row| row.id);
    fixture
}

#[test]
fn a_deck_holds_its_subdecks_by_name_and_the_collection_holds_cards_no_longer_in_it() {
    let scene = SessionScene::with_fixture(&decks_fixture());
    let mut session = session_quiet(&scene);
    let deck = |session: &mut Session, deck_id: i64| {
        session
            .stats(StatsScope::Deck { deck_id }, &CALENDAR)
            .unwrap()
    };
    let langs = deck(&mut session, 1_790_000_000_000);
    assert_eq!(langs.card_counts.total(), 2);
    assert_eq!(kinds(&langs, StatsSource::Anki).learn.reviews, 2);
    assert_eq!(deck(&mut session, 1_790_000_000_001).card_counts.total(), 1);
    assert!(matches!(
        support::error_user(session.stats(StatsScope::Deck { deck_id: 42 }, &CALENDAR)),
        shuhari_core::ErrorUser::DeckUnknown { deck_id: 42 }
    ));
    // The learned card reviewed in Shuhari, then gone from the collection Anki imports next.
    let next = session.review_next().unwrap();
    assert_eq!(
        answer(&scene, &mut session, next, Grade::Good, false).0,
        REVIEW_CARD_LEARNED
    );
    let mut fixture = decks_fixture();
    fixture.cards.retain(|card| card.id != REVIEW_CARD_LEARNED);
    fixture.write(&scene.scene.collection);
    session
        .anki_import(&scene.scene.collection, AnkiImportReplace::IfNoDeckImport)
        .unwrap();
    let collection = stats_all(&mut session);
    let turkish = deck(&mut session, FIXTURE_DECK_TURKISH);
    assert_eq!(
        counts(kinds(&collection, StatsSource::Shuhari))
            .iter()
            .sum::<u64>(),
        1
    );
    assert_eq!(
        counts(kinds(&turkish, StatsSource::Shuhari))
            .iter()
            .sum::<u64>(),
        0
    );
    // Its Anki rows too: the collection has the deleted cards' rows, a deck never.
    assert!(
        counts(kinds(&collection, StatsSource::Anki))
            .iter()
            .sum::<u64>()
            > counts(kinds(&turkish, StatsSource::Anki))
                .iter()
                .sum::<u64>()
                + 3
    );
}

/// The card counts are Browse's states tallied, scheduled cards split young and mature, over the collection and over a deck, a card whose deck is missing included.
#[test]
fn the_card_counts_are_browse_s_states_tallied() {
    let mut fixture = decks_fixture();
    fixture
        .notes
        .push(note_basic(1_705_000_000_030, "yetim", "orphan"));
    let mut orphan = card_turkish(1_710_000_000_030, 1_705_000_000_030, Some(30));
    orphan.did = 1_700_000_000_999;
    fixture.cards.push(orphan);
    let scene = SessionScene::with_fixture(&fixture);
    let mut session = session_quiet(&scene);
    let next = session.review_new().unwrap();
    answer(&scene, &mut session, next, Grade::Again, false);
    let rows = session.browse_search("", 1_000).unwrap().rows;
    for (scope, deck) in [
        (StatsScope::Collection, None),
        (
            StatsScope::Deck {
                deck_id: FIXTURE_DECK_TURKISH,
            },
            Some("a languages::Türkçe"),
        ),
    ] {
        let mut tally = std::collections::BTreeMap::new();
        for row in rows
            .iter()
            .filter(|row| deck.is_none_or(|deck| row.deck == deck))
        {
            let state = match row.status.state {
                CardBrowseState::Scheduled { .. } => CardBrowseState::Scheduled { due_at_ms: None },
                state => state,
            };
            *tally.entry(format!("{state:?}")).or_insert(0_u64) += 1;
        }
        let counts = session.stats(scope, &CALENDAR).unwrap().card_counts;
        let of = |state: CardBrowseState| tally.get(&format!("{state:?}")).copied().unwrap_or(0);
        assert_eq!(
            [
                counts.new,
                counts.learning,
                counts.relearning,
                counts.young + counts.mature,
                counts.reset,
                counts.unscheduled,
                counts.suspended,
                counts.anki,
                counts.unsupported
            ],
            [
                of(CardBrowseState::New),
                of(CardBrowseState::Learning),
                of(CardBrowseState::Relearning),
                of(CardBrowseState::Scheduled { due_at_ms: None }),
                of(CardBrowseState::Reset),
                of(CardBrowseState::Unscheduled),
                of(CardBrowseState::Suspended),
                of(CardBrowseState::Anki),
                of(CardBrowseState::Unsupported),
            ],
            "{scope:?}"
        );
        assert_eq!(counts.total(), tally.values().sum::<u64>());
        assert_eq!(counts.learning, 1);
    }
}

/// The model's figures: stability is the interval at a threshold of 90%; recall's sum is the model's recall of each card now; an overdue card is backlog by the day it crossed, one due in three days is three days ahead, a learning card returns soon; with no model there are none, and the history still counts.
#[test]
fn the_model_s_figures_follow_the_model_in_use() {
    let scene = SessionScene::with_fixture(&AnkiFixture::review_deck_wide(4));
    let mut session = session_quiet(&scene);
    scene.clock.step_set(0);
    let stats = stats_all(&mut session);
    let model = stats.model.as_ref().unwrap();
    // The learned card, the suspended one and the wide deck's four: those with a memory.
    assert_eq!(model.cards, 5);
    assert_eq!(model.due.backlog.values().sum::<u64>(), 5);
    let due = due_at(&mut session, REVIEW_CARD_LEARNED);
    assert!(model.due.backlog.contains_key(&CALENDAR.day(due)));
    let mut recall_sum = 0.0;
    for row in session.browse_search("", 1_000).unwrap().rows {
        if let Some(prediction) = session.browse_card(row.card_id).unwrap().prediction {
            recall_sum += f64::from(prediction.recall_now);
        }
    }
    assert!(
        (model.recall_sum - recall_sum).abs() < 1e-9,
        "{} {recall_sum}",
        model.recall_sum
    );
    assert_eq!(model.retrievability.values().sum::<u64>(), 5);
    assert_ne!(model.intervals, model.stability);
    session
        .settings_set(&SettingsChange {
            recall_threshold: Some(0.9),
            ..Default::default()
        })
        .unwrap();
    let at_90 = stats_all(&mut session);
    let at_90 = at_90.model.as_ref().unwrap();
    assert_eq!(at_90.intervals, at_90.stability);
    assert_eq!(at_90.stability, model.stability);

    // A card passed: due ahead, three days on from a moment three days before it.
    scene.clock.step_set(1_000);
    let next = session.review_next().unwrap();
    let (card_id, _) = answer(&scene, &mut session, next, Grade::Good, false);
    let due = due_at(&mut session, card_id);
    scene.clock.set(due - 3 * DAY_MS);
    scene.clock.step_set(0);
    let ahead = stats_all(&mut session);
    let ahead_model = ahead.model.as_ref().unwrap();
    assert_eq!(ahead_model.due.ahead.get(&(ahead.today.day + 3)), Some(&1));
    // A new card failed is learning: on the scheduler's timers, undated.
    scene.clock.step_set(1_000);
    let next = session.review_new().unwrap();
    answer(&scene, &mut session, next, Grade::Again, false);
    let learning = stats_all(&mut session);
    assert_eq!(learning.model.as_ref().unwrap().due.returning, 1);
    assert_eq!(learning.model.as_ref().unwrap().cards, 6);

    let scene = SessionScene::with_fixture(&AnkiFixture::review_deck_wide(4));
    let mut session = scene.session_bare();
    session
        .anki_import(&scene.scene.collection, AnkiImportReplace::IfNoDeckImport)
        .unwrap();
    session.deck_handover(FIXTURE_DECK_TURKISH).unwrap();
    let bare = stats_all(&mut session);
    assert_eq!(bare.model, None);
    assert_eq!(bare.maturity, None);
    assert!(counts(kinds(&bare, StatsSource::Anki)).iter().sum::<u64>() > 0);
    assert!(bare.card_counts.unscheduled > 0);
}

/// Stability and the interval are the model's own crossings of each card's state.
#[test]
fn stability_is_the_time_to_ninety_percent_recall() {
    let model = Model::new(&MODEL_DEFAULT_PARAMETERS).unwrap();
    let scene = SessionScene::with_fixture(&AnkiFixture::review_deck());
    let mut session = session_quiet(&scene);
    let stats = stats_all(&mut session);
    let stability = &stats.model.as_ref().unwrap().stability;
    // The learned card's history: passed on a Learning row, and again three days later.
    let card = HistoryCard::from_reviews(
        &[
            HistoryAnkiRow {
                time_ms: 0,
                kind: 0,
                ease: 3,
                factor: 2500,
                ivl: 3,
                taken_ms: 0,
            },
            HistoryAnkiRow {
                time_ms: 3 * DAY_MS,
                kind: 1,
                ease: 3,
                factor: 2500,
                ivl: 3,
                taken_ms: 0,
            },
        ],
        &[],
        &[],
    )
    .unwrap();
    let state = model.state(card.current().unwrap().run()).unwrap();
    let shuhari_core::model::ModelCrossing::At { elapsed_ms } = model.crossing_time(&state, 0.9)
    else {
        panic!("crosses")
    };
    assert!(
        stability
            .days
            .contains_key(&((elapsed_ms / DAY_MS as u64) as i64)),
        "{stability:?}"
    );
}

/// From a session opened afresh on the store, statistics change no file of the store.
#[test]
fn statistics_write_nothing() {
    let scene = SessionScene::with_fixture(&one_learned_fixture());
    {
        let mut session = session_quiet(&scene);
        let next = session.review_next().unwrap();
        answer(&scene, &mut session, next, Grade::Good, false);
    }
    let mut session = scene.session_bare();
    let events = session.store().events().unwrap().len();
    let before = tree_state(&scene.scene.data);
    stats_all(&mut session);
    session
        .stats(
            StatsScope::Deck {
                deck_id: FIXTURE_DECK_TURKISH,
            },
            &CALENDAR,
        )
        .unwrap();
    assert_eq!(session.store().events().unwrap().len(), events);
    assert_eq!(tree_state(&scene.scene.data), before);
}

#[test]
fn with_no_import_there_is_nothing_to_count() {
    let scene = SessionScene::new();
    let mut session = scene.session_bare();
    let stats = stats_all(&mut session);
    assert!(stats.days.is_empty());
    assert_eq!(stats.card_counts.total(), 0);
    assert_eq!(stats.model, None);
    assert!(matches!(
        support::error_user(session.stats(
            StatsScope::Deck {
                deck_id: FIXTURE_DECK_TURKISH
            },
            &CALENDAR
        )),
        shuhari_core::ErrorUser::DeckUnknown { .. }
    ));
}

fn fixture_dir(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// A session on a copy of the frozen store `name` (the store writes backups and the index on open).
fn fixture_session(root: &tempfile::TempDir, name: &str) -> Session {
    let data = root.path().join(name);
    copy_dir(&fixture_dir(name).join("data"), &data);
    let store = store_open_mode(&data, StoreOpenMode::Existing).expect("the fixture loads");
    Session::new(store, MediaBase::new(SESSION_MEDIA_BASE).unwrap())
}

#[test]
fn statistics_load_on_the_frozen_stores() {
    let root = tempfile::tempdir().unwrap();
    for name in ["store-v2-deck1", "store-v1-session15"] {
        let mut session = fixture_session(&root, name);
        let stats = stats_all(&mut session);
        let shuhari = counts(kinds(&stats, StatsSource::Shuhari))
            .iter()
            .sum::<u64>();
        assert!(shuhari > 0, "{name}");
        assert!(stats.model.is_some(), "{name}");
        assert_eq!(stats.cards_unusable, 0, "{name}");
        // Pinned: the young and mature cards of each frozen store.
        let split = (stats.card_counts.young, stats.card_counts.mature);
        assert_eq!(
            split,
            if name == "store-v2-deck1" {
                (0, 1)
            } else {
                (10, 41)
            },
            "{name}"
        );
        let decks = session.store().index().unwrap().decks().unwrap();
        assert!(decks.len() > 1, "{name}");
        let reviews = |stats: &Stats| {
            counts(kinds(stats, StatsSource::Shuhari))
                .iter()
                .sum::<u64>()
                + counts(kinds(stats, StatsSource::Anki)).iter().sum::<u64>()
        };
        // The decks under no other share the collection's cards out between them; each deck holds fewer, with no more reviews.
        let mut top_level = 0;
        for deck in &decks {
            let of_deck = session
                .stats(StatsScope::Deck { deck_id: deck.id }, &CALENDAR)
                .unwrap();
            assert!(
                of_deck.card_counts.total() < stats.card_counts.total(),
                "{name}: {}",
                deck.name
            );
            assert!(
                reviews(&of_deck) <= reviews(&stats),
                "{name}: {}",
                deck.name
            );
            if !decks
                .iter()
                .any(|other| other.id != deck.id && other.holds(deck))
            {
                top_level += of_deck.card_counts.total();
            }
        }
        assert_eq!(top_level, stats.card_counts.total(), "{name}");
    }
}

/// An abandonment between two reviews of a card past its first day takes the phase of the review after it: the learned card, long overdue, taken down, then passed; both a mature review's, by the gap since its Anki review.
#[test]
fn a_showing_between_two_reviews_takes_the_phase_of_the_next() {
    let scene = SessionScene::with_fixture(&one_learned_fixture());
    let mut session = session_quiet(&scene);
    let SessionNext::Presented(_) = session.review_next().unwrap() else {
        panic!("a card is up")
    };
    session.review_shown(1).unwrap();
    scene.clock.advance(7_000);
    session.review_abandon(None, vec![], Vec::new()).unwrap();
    // A card taken down waits out the re-show gap.
    scene.clock.advance(10 * MINUTE_MS);
    let next = session.review_next().unwrap();
    assert_eq!(
        answer(&scene, &mut session, next, Grade::Good, false).0,
        REVIEW_CARD_LEARNED
    );
    let shuhari = kinds(&stats_all(&mut session), StatsSource::Shuhari);
    assert_eq!(counts(shuhari), [0, 0, 0, 1, 0]);
    // The review's own showing is some 5 s: the abandonment's 7 s are the mature review's too.
    assert!(shuhari.mature.study_ms >= 7_000 + 5_000, "{shuhari:?}");
    assert_eq!(shuhari.young.study_ms, 0);
}

/// A card whose history cannot be built (an Anki row with a grade Anki never writes, arrived with a later import) is counted, and its Shuhari review is in the last 24 hours, in nothing else.
#[test]
fn a_card_whose_history_cannot_be_built_counts_only_in_the_last_day() {
    let scene = SessionScene::with_fixture(&one_learned_fixture());
    let mut session = session_quiet(&scene);
    let next = session.review_next().unwrap();
    assert_eq!(
        answer(&scene, &mut session, next, Grade::Good, false).0,
        REVIEW_CARD_LEARNED
    );
    let mut fixture = one_learned_fixture();
    fixture.revlog.push(revlog_kind(
        REVIEW_LEARNED_FIRST_MS + DAY_MS,
        REVIEW_CARD_LEARNED,
        7,
        1,
    ));
    fixture.revlog.sort_by_key(|row| row.id);
    fixture.write(&scene.scene.collection);
    session
        .anki_import(&scene.scene.collection, AnkiImportReplace::IfNoDeckImport)
        .unwrap();
    let stats = stats_all(&mut session);
    assert_eq!(stats.cards_unusable, 1);
    assert_eq!(counts(kinds(&stats, StatsSource::Shuhari)), [0; 5]);
    assert_eq!(stats.today.rolling.reviews, 1);
    assert!(stats.today.rolling.study_ms > 0);
    let turkish = session
        .stats(
            StatsScope::Deck {
                deck_id: FIXTURE_DECK_TURKISH,
            },
            &CALENDAR,
        )
        .unwrap();
    assert_eq!(turkish.cards_unusable, 1);
    assert_eq!(turkish.today.rolling.reviews, 1);
}

/// The statistics' table is worked out once per import and state of the log: kept across scopes and calls, worked out again after a review, a merge of another device's events and a model stored.
#[test]
fn the_table_is_kept_until_the_log_or_the_import_changes() {
    let scene = SessionScene::with_fixture(&one_learned_fixture());
    let mut session = session_quiet(&scene);
    stats_all(&mut session);
    session
        .stats(
            StatsScope::Deck {
                deck_id: FIXTURE_DECK_TURKISH,
            },
            &CALENDAR,
        )
        .unwrap();
    stats_all(&mut session);
    assert_eq!(session.stats_table_builds(), 1);
    let next = session.review_next().unwrap();
    answer(&scene, &mut session, next, Grade::Good, false);
    let reviewed = stats_all(&mut session);
    assert_eq!(session.stats_table_builds(), 2);
    assert_eq!(
        counts(kinds(&reviewed, StatsSource::Shuhari))
            .iter()
            .sum::<u64>(),
        1
    );
    // Another device's settings, merged.
    let root = tempfile::tempdir().unwrap();
    let mut other =
        support::SyncDevice::open(&root.path().join("other"), support::SESSION_START_MS, 11);
    other
        .session
        .settings_set(&SettingsChange {
            daily_target_minutes: Some(3.0),
            ..Default::default()
        })
        .unwrap();
    let mut mailbox = support::Mailbox::new("stats");
    support::mailbox_send(&mut other.session, &mut mailbox, usize::MAX);
    let merged = support::mailbox_receive(&mut session, &mailbox, usize::MAX).unwrap();
    assert_eq!(merged.arrived.len(), 1);
    stats_all(&mut session);
    assert_eq!(session.stats_table_builds(), 3);
    let flat = scene.scene.root.path().join("flat.json");
    support::frozen_write(&flat, &support::FIT_FLAT_PARAMETERS);
    session.model_load_frozen(&flat).unwrap();
    let refitted = stats_all(&mut session);
    stats_all(&mut session);
    assert_eq!(session.stats_table_builds(), 4);
    drop(session);
    // The cards over time are those of the model now in use, as a session opened afresh has them.
    assert_eq!(
        refitted.maturity,
        stats_all(&mut scene.session_bare()).maturity
    );
    assert!(refitted.maturity.is_some());
}

// Cards over time.

/// The cards of a day's counts carried forward: the entry of the day or the latest before it, none before the first.
fn maturity_on(stats: &Stats, day: i32) -> StatsMaturity {
    stats
        .maturity
        .as_ref()
        .unwrap()
        .range(..=day)
        .next_back()
        .map_or_else(StatsMaturity::default, |(_, counts)| *counts)
}

fn maturity_total(counts: StatsMaturity) -> u64 {
    counts.learning + counts.relearning + counts.young + counts.mature
}

/// The one evaluation of maturity says what the bisection's crossing of 90% recall says, under the defaults and two fits, over states either side of three weeks and far from it.
#[test]
fn a_card_is_mature_exactly_when_its_ninety_percent_crossing_is_past_three_weeks() {
    let models = [
        Model::new(&MODEL_DEFAULT_PARAMETERS).unwrap(),
        Model::new(&frozen_c4()).unwrap(),
        Model::new(&support::FIT_FLAT_PARAMETERS).unwrap(),
    ];
    let (mut mature, mut young) = (0, 0);
    for model in &models {
        // From a few minutes to some 30 years, finely enough to cross three weeks at many steps.
        for stability in (0..6_000).map(|step| 0.005 * 1.002f32.powi(step)) {
            for difficulty in [1.0, 5.5, 10.0] {
                for fast in [0.3, 0.8, 1.0] {
                    let state = ModelState::new(stability, difficulty, stability * fast);
                    let crossed = match model.crossing_time(&state, STATS_STABILITY_RECALL) {
                        ModelCrossing::AlreadyBelow => false,
                        ModelCrossing::At { elapsed_ms } => elapsed_ms > STATS_MATURE_MS as u64,
                        ModelCrossing::NotWithin { .. } => true,
                    };
                    assert_eq!(stats_memory_mature(model, &state), crossed, "{state:?}");
                    if crossed {
                        mature += 1;
                    } else {
                        young += 1;
                    }
                }
            }
        }
    }
    // The flat fit's recall levels off below 90% at three weeks, so its states are all young.
    assert!(
        mature > 1_000 && young > 1_000,
        "{mature} mature, {young} young"
    );
}

/// The frozen C4 parameters, from the committed frozen file.
fn frozen_c4() -> Vec<f32> {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../research/frozen/owner-2026-11-10.json");
    let frozen: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    frozen["conditions"]["C4"]["parameters"]
        .as_array()
        .unwrap()
        .iter()
        .map(|value| value.as_f64().unwrap() as f32)
        .collect()
}

/// A card's band now, worked out from its Anki rows alone (a card Shuhari never reviewed): out with no open run, else learning in its first day, else mature or young by its state (Anki's rows never leave a card returning from a lapse).
fn band_of_anki_rows(model: &Model, rows: &[HistoryAnkiRow]) -> Option<&'static str> {
    let card = HistoryCard::from_reviews(rows, &[], &[]).unwrap();
    let run = card.current()?;
    let state = model.state(run.run()).ok()?;
    Some(match card.phase_now() {
        HistoryPhase::FirstDay => "learning",
        HistoryPhase::LapseReturn => "relearning",
        HistoryPhase::Review if stats_memory_mature(model, &state) => "mature",
        HistoryPhase::Review => "young",
    })
}

/// The last day's counts are exactly the card counts' learning, relearning, young and mature (the active cards), plus each inactive card (suspended, still in Anki, can't be shown: rows of their own in the card counts) in the band its own history gives, over the collection and over a deck.
#[test]
fn the_last_day_is_the_card_counts_plus_the_inactive_cards_by_their_histories() {
    let mut fixture = AnkiFixture::review_deck_wide(6);
    // The Default deck's card, still in Anki, and the cloze card Shuhari can't show, both learned in Anki before their other rows.
    fixture
        .revlog
        .push(revlog_kind(1_719_000_000_000, CARD_DEFAULT_DECK, 3, 0));
    fixture
        .revlog
        .push(revlog_kind(1_719_000_000_100, FIXTURE_CARD_FILTERED, 3, 0));
    fixture.revlog.sort_by_key(|row| row.id);
    let scene = SessionScene::with_fixture(&fixture);
    let mut session = session_quiet(&scene);
    let next = session.review_next().unwrap();
    answer(&scene, &mut session, next, Grade::Again, false);
    let next = session.review_new().unwrap();
    answer(&scene, &mut session, next, Grade::Good, false);
    let model = Model::new(&MODEL_DEFAULT_PARAMETERS).unwrap();
    let rows = session.browse_search("", 1_000).unwrap().rows;
    for (scope, deck) in [
        (StatsScope::Collection, None),
        (
            StatsScope::Deck {
                deck_id: FIXTURE_DECK_TURKISH,
            },
            Some("a languages::Türkçe"),
        ),
    ] {
        let stats = session.stats(scope, &CALENDAR).unwrap();
        let counts = stats.card_counts;
        let active = StatsMaturity {
            learning: counts.learning,
            relearning: counts.relearning,
            young: counts.young,
            mature: counts.mature,
        };
        let mut inactive = StatsMaturity::default();
        let mut states = Vec::new();
        for row in rows
            .iter()
            .filter(|row| deck.is_none_or(|deck| row.deck == deck))
        {
            if !matches!(
                row.status.state,
                CardBrowseState::Suspended | CardBrowseState::Anki | CardBrowseState::Unsupported
            ) {
                continue;
            }
            let card_rows: Vec<HistoryAnkiRow> = fixture
                .revlog
                .iter()
                .filter(|revlog| revlog.cid == row.card_id)
                .map(|revlog| HistoryAnkiRow {
                    time_ms: revlog.id,
                    kind: revlog.kind,
                    ease: revlog.ease,
                    factor: revlog.factor,
                    ivl: revlog.ivl,
                    taken_ms: revlog.time,
                })
                .collect();
            let count = match band_of_anki_rows(&model, &card_rows) {
                Some("learning") => &mut inactive.learning,
                Some("relearning") => &mut inactive.relearning,
                Some("young") => &mut inactive.young,
                Some(_) => &mut inactive.mature,
                None => continue,
            };
            *count += 1;
            states.push(row.status.state);
        }
        // Each kind of inactive card is counted: the suspended card and the one Shuhari can't show in both scopes, the card still in Anki in the collection's.
        states.sort_by_key(|state| format!("{state:?}"));
        let expected_states = if deck.is_none() {
            vec![
                CardBrowseState::Anki,
                CardBrowseState::Suspended,
                CardBrowseState::Unsupported,
            ]
        } else {
            vec![CardBrowseState::Suspended, CardBrowseState::Unsupported]
        };
        assert_eq!(states, expected_states, "{scope:?}");
        let last = maturity_on(&stats, stats.today.day);
        assert_eq!(
            last,
            StatsMaturity {
                learning: active.learning + inactive.learning,
                relearning: active.relearning + inactive.relearning,
                young: active.young + inactive.young,
                mature: active.mature + inactive.mature,
            },
            "{scope:?}: active {active:?}, inactive {inactive:?}"
        );
        assert!(active.learning > 0 && active.relearning > 0, "{active:?}");
    }
}

/// A new card answered just after local midnight is counted from that day; one answered with the clock stepped back, after now, is counted today.
#[test]
fn a_card_moves_on_the_local_day_of_its_review_and_never_after_today() {
    let scene = SessionScene::with_fixture(&AnkiFixture::review_deck_wide(4));
    let mut session = session_quiet(&scene);
    let day = CALENDAR.day(scene.clock.peek()) + 1;
    scene.clock.set(midnight(day) + 1_000);
    let before = stats_all(&mut session);
    let next = session.review_new().unwrap();
    answer(&scene, &mut session, next, Grade::Good, false);
    let after = stats_all(&mut session);
    assert_eq!(maturity_on(&after, day - 1), maturity_on(&before, day - 1));
    assert_eq!(
        maturity_on(&after, day).learning,
        maturity_on(&before, day).learning + 1
    );
    assert_eq!(
        after.maturity.as_ref().unwrap().keys().next_back(),
        Some(&day)
    );
    // The clock stepped back two days: the review is after now, and counted today.
    scene.clock.set(midnight(day) - 2 * DAY_MS + HOUR_MS);
    let back = stats_all(&mut session);
    assert_eq!(back.today.day, day - 2);
    assert_eq!(maturity_on(&back, day - 2), maturity_on(&after, day));
    assert!(
        back.maturity
            .as_ref()
            .unwrap()
            .keys()
            .all(|key| *key <= day - 2)
    );
}

/// With no model in use there is no line; a card whose history cannot be built, and a card no longer in the collection, are in no day's count.
#[test]
fn the_line_needs_a_model_and_counts_only_usable_cards_still_in_the_collection() {
    let scene = SessionScene::with_fixture(&AnkiFixture::review_deck_wide(4));
    let mut session = scene.session_bare();
    session
        .anki_import(&scene.scene.collection, AnkiImportReplace::IfNoDeckImport)
        .unwrap();
    session.deck_handover(FIXTURE_DECK_TURKISH).unwrap();
    assert_eq!(stats_all(&mut session).maturity, None);
    session.model_load_frozen(&scene.frozen).unwrap();
    let whole = stats_all(&mut session);
    let first_day = CALENDAR.day(REVIEW_LEARNED_FIRST_MS);
    let today = whole.today.day;
    // The learned card's history made unusable by a row with a grade Anki never writes.
    let mut fixture = AnkiFixture::review_deck_wide(4);
    fixture.revlog.push(revlog_kind(
        REVIEW_LEARNED_FIRST_MS + DAY_MS,
        REVIEW_CARD_LEARNED,
        7,
        1,
    ));
    fixture.revlog.sort_by_key(|row| row.id);
    fixture.write(&scene.scene.collection);
    session
        .anki_import(&scene.scene.collection, AnkiImportReplace::IfNoDeckImport)
        .unwrap();
    let unusable = stats_all(&mut session);
    assert_eq!(unusable.cards_unusable, 1);
    assert_eq!(
        maturity_total(maturity_on(&unusable, today)),
        maturity_total(maturity_on(&whole, today)) - 1
    );
    assert_eq!(
        maturity_total(maturity_on(&unusable, first_day)),
        maturity_total(maturity_on(&whole, first_day)) - 1
    );
    // The learned card gone from the collection: out of its whole history too.
    let mut fixture = AnkiFixture::review_deck_wide(4);
    fixture.cards.retain(|card| card.id != REVIEW_CARD_LEARNED);
    fixture.write(&scene.scene.collection);
    session
        .anki_import(&scene.scene.collection, AnkiImportReplace::IfNoDeckImport)
        .unwrap();
    let gone = stats_all(&mut session);
    assert_eq!(
        maturity_on(&gone, first_day),
        maturity_on(&unusable, first_day)
    );
    assert_eq!(maturity_on(&gone, today), maturity_on(&unusable, today));
}
