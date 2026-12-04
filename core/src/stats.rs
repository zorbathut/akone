//! Statistics of the collection or of one deck, Anki's set of graphs in Shuhari's terms (`session::Session::stats`). Nothing here writes anything.
//!
//! **Two steps.** Every review and showing of the log and every Anki row of the import in force is classified once per import and reading of the log, with every card's state and memory (`StatsTable`, which the session keeps); then each call reduces the table to the figures for one scope, one calendar and one moment (`stats_reduce`). The core reduces to per-day maps, fine-grained histograms and fixed windows; picking ranges, coarsening bins and cumulative lines are the front end's.
//!
//! **Kinds of review.** A Shuhari review is classified by the history rule (`history::HistoryCard::steps`), never by why it was picked: `Learn` in its run's first day; `Relearn` after a lapse in Shuhari until it is recalled again, the recall included (the lapsing review itself is a review, and a failed one); otherwise `Early` if its card was picked as not yet due (`study::study_reason_early`; a record that states no reason is not early), else `Young` or `Mature` by the time since the review before it in its run, under or at least `STATS_MATURE_MS`, so that a reset starts the card young again. An Anki row keeps Anki's own labels, as Anki's graphs show them: its revlog type, Review rows young or mature by `lastIvl` (negative, in seconds, is young), every Filtered row (Anki's "filtered" bucket, cramming or not) `Early`; Manual and Rescheduled rows, and rows without a grade, are no reviews. Rows dropped as conflicts are left out, and so are rows that vanished from Anki, as in the model's inputs (`card_history`).
//!
//! **Study time** is a Shuhari showing's (`study::StudyShowing`: question shown to its end, less focus lapses, capped) and an Anki row's `time`. A showing that is no review (an abandonment reported shown, or a review the history leaves out) counts in time only, under the kind its card's phase gave it then: that of the card's next review taken in, or of where its history now stands. Showings and reviews a script drove are left out of every figure (they still take their place in their card's history, as everywhere). Showings come from each card's inputs (`card_history::CardInputs::showings`), so the few of a card id that is not an Anki card's, from another writer, are left out. A review is placed at its end, by the core's clock, as its study is (`study::StudyShowing::review_end_ms`); an Anki row at its id.
//!
//! **Days** are local days from midnight, by the `StatsCalendar` the caller passes; nothing here reads a time zone but `StatsCalendarLocal`, which only the `local-calendar` feature builds. The windows are spans of whole days, so a change of offset never moves a boundary. Today has both the local day and the rolling 24 hours Home and the intake count (`study::study_window`, as `study::StudyLog::milliseconds` under `StudyCounted::All`: Shuhari's showings only, reviews counted whether or not their card's history could be built).
//!
//! **Answers.** The grade in force after corrections (`history::shuhari_in_force`), a stuck press as its own button and a guess counted on the button pressed. A review passed when the model counts it recalled (`history::HistoryInForce::model_grade`: a guess or a stuck press is a failure); an Anki row when its button was above Again. True retention counts Anki rows by Anki's rule (Review rows or `lastIvl` of a day or more, no cramming) and Shuhari reviews that are `Young` or `Mature`.
//!
//! **The model's figures** are a snapshot under the model in use and the recall threshold in force, over the cards with a memory (eligible, with an open run). Interval: from the last review to the threshold crossing. Stability: to 90% recall (`STATS_STABILITY_RECALL`). A scheduled card is mature when it still recalls at 90% `STATS_MATURE_MS` after its last review (`stats_memory_mature`), young otherwise. Future due: each scheduled card by the local day of its crossing, already below the threshold apart by the day it fell; cards learning or returning from a lapse, on the scheduler's own timers, are counted as returning soon, undated.
//!
//! **Cards over time** (`Stats::maturity`): how many of the scope's cards were learning, relearning, young and mature at the end of each local day, by the card counts' rule applied to each card's history replayed under the model in use (Anki's era too: Anki's intervals are not read). After each review a card is learning in its run's first day and relearning while returning from a lapse in Shuhari (`history::HistoryStep::phase_after`), else mature or young by its state after that review (`stats_memory_mature`); it is out before its first review, from a reset on, and while its state is not finite. A card moves at the review's answer time. The cards are every card the scope holds now, each by its own history, the inactive ones (suspended, still in Anki, those Shuhari can't show) included: for the active cards the last day is the card counts' learning, relearning, young and mature, and the inactive ones are counted on top. No removal of a card is recorded, so a card no longer in the collection is in no day's count. Each refit moves the past.
//!
//! **Scope.** The collection: every review of the log and every Anki row, cards no longer in the collection included. A deck: the cards whose home deck in the import in force is the deck or one under it by name (`A` holds `A::B`, never `AB`), with all their history.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::anki_read::{AnkiCard, AnkiDeck};
use crate::card_browse::{CardBrowseState, CardBrowseStatus};
use crate::card_history::CollectionInputs;
use crate::deck_handover::ConflictKind;
use crate::history::{
    ANKI_KIND_FILTERED, ANKI_KIND_LEARNING, ANKI_KIND_RELEARNING, ANKI_KIND_REVIEW, Grade,
    HistoryCard, HistoryInForce, HistoryPhase, HistoryStep, shuhari_in_force,
};
use crate::model::{MODEL_DAY_MS, Model, ModelCrossing, ModelError, ModelState};
use crate::study::study_window;
use crate::{Error, ErrorUser};

/// A review is mature from this gap since the one before it in its run, and a scheduled card from this time to 90% recall: Anki's 21 days.
pub const STATS_MATURE_MS: i64 = 21 * MODEL_DAY_MS;

/// The recall a card's stability is the time to, from its last review.
pub const STATS_STABILITY_RECALL: f32 = 0.9;

/// Whether a card is mature under `model`: its memory `state` after its last review still recalls at `STATS_STABILITY_RECALL` or more `STATS_MATURE_MS` after that review. One evaluation of the recall curve, which falls with time, so it says what a crossing of 90% recall later than 21 days on says (`Model::crossing_time`) without the search. The one test, for the card counts and the cards over time.
pub fn stats_memory_mature(model: &Model, state: &ModelState) -> bool {
    model.recall(state, STATS_MATURE_MS as u64) >= STATS_STABILITY_RECALL
}

const HOUR_MS: i64 = 3_600_000;

/// The lengths of the spans of days the figures are taken over, today included: the windows (`StatsWindows`) and true retention (`StatsRetention`) share them.
pub const STATS_DAYS_WEEK: i32 = 7;
pub const STATS_DAYS_MONTH: i32 = 30;
pub const STATS_DAYS_QUARTER: i32 = 90;
pub const STATS_DAYS_YEAR: i32 = 365;

/// What the figures are taken over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatsScope {
    Collection,
    /// The deck and every deck under it, by their names in the import in force.
    Deck {
        deck_id: i64,
    },
}

/// Local days and hours, as the device's time zone has them.
pub trait StatsCalendar {
    /// The local day of the moment `time_ms`, counted from 1970-01-01 as day 0.
    fn day(&self, time_ms: i64) -> i32;
    /// The local hour of the moment `time_ms`, 0 to 23.
    fn hour(&self, time_ms: i64) -> u8;
}

/// A calendar at one fixed offset from UTC, with no daylight saving.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StatsCalendarFixed {
    pub offset_ms: i64,
}

impl StatsCalendar for StatsCalendarFixed {
    fn day(&self, time_ms: i64) -> i32 {
        let day = time_ms
            .saturating_add(self.offset_ms)
            .div_euclid(MODEL_DAY_MS);
        i32::try_from(day).unwrap_or(if day < 0 { i32::MIN } else { i32::MAX })
    }

    fn hour(&self, time_ms: i64) -> u8 {
        (time_ms
            .saturating_add(self.offset_ms)
            .rem_euclid(MODEL_DAY_MS)
            / HOUR_MS) as u8
    }
}

/// Local days and hours by this device's time zone and its daylight-saving rules, as `chrono::Local` has them (the `local-calendar` feature).
#[cfg(feature = "local-calendar")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StatsCalendarLocal;

#[cfg(feature = "local-calendar")]
impl StatsCalendarLocal {
    fn local(time_ms: i64) -> Option<chrono::DateTime<chrono::Local>> {
        chrono::DateTime::from_timestamp_millis(time_ms)
            .map(|time| time.with_timezone(&chrono::Local))
    }
}

#[cfg(feature = "local-calendar")]
impl StatsCalendar for StatsCalendarLocal {
    fn day(&self, time_ms: i64) -> i32 {
        match StatsCalendarLocal::local(time_ms) {
            Some(time) => {
                let days = time
                    .date_naive()
                    .signed_duration_since(chrono::NaiveDate::default())
                    .num_days();
                i32::try_from(days).unwrap_or(if days < 0 { i32::MIN } else { i32::MAX })
            }
            // Beyond chrono's range of some 262,000 years: before or after every day.
            None if time_ms < 0 => i32::MIN,
            None => i32::MAX,
        }
    }

    fn hour(&self, time_ms: i64) -> u8 {
        use chrono::Timelike as _;
        // Beyond chrono's range, as `day` places it: no hour of any day, so midnight's.
        StatsCalendarLocal::local(time_ms).map_or(0, |time| time.hour() as u8)
    }
}

/// Where a review came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatsSource {
    Anki,
    Shuhari,
}

/// What kind of review it was (see the module documentation).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatsKind {
    Learn,
    Relearn,
    Young,
    Mature,
    Early,
}

/// Reviews and their study time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StatsAmount {
    pub reviews: u64,
    pub study_ms: i64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StatsKinds {
    pub learn: StatsAmount,
    pub relearn: StatsAmount,
    pub young: StatsAmount,
    pub mature: StatsAmount,
    pub early: StatsAmount,
}

impl StatsKinds {
    fn of_mut(&mut self, kind: StatsKind) -> &mut StatsAmount {
        match kind {
            StatsKind::Learn => &mut self.learn,
            StatsKind::Relearn => &mut self.relearn,
            StatsKind::Young => &mut self.young,
            StatsKind::Mature => &mut self.mature,
            StatsKind::Early => &mut self.early,
        }
    }
}

/// One local day's reviews, by source and kind.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StatsDay {
    pub anki: StatsKinds,
    pub shuhari: StatsKinds,
}

impl StatsDay {
    fn of_mut(&mut self, source: StatsSource) -> &mut StatsKinds {
        match source {
            StatsSource::Anki => &mut self.anki,
            StatsSource::Shuhari => &mut self.shuhari,
        }
    }
}

/// The last 24 hours as Home and the intake count them: Shuhari's showings ending in `(now − 24 h, now + 24 h]`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StatsRolling {
    pub reviews: u64,
    pub study_ms: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StatsToday {
    /// Today's local day; its reviews by kind are `Stats::days`'s entry for it.
    pub day: i32,
    pub rolling: StatsRolling,
}

/// The cards of the scope by their state for browsing (`card_browse::CardBrowseState`), scheduled cards split young and mature (`stats_memory_mature`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StatsCardCounts {
    pub new: u64,
    pub learning: u64,
    pub relearning: u64,
    /// Scheduled, and not mature (`stats_memory_mature`).
    pub young: u64,
    pub mature: u64,
    pub reset: u64,
    pub unscheduled: u64,
    pub suspended: u64,
    pub anki: u64,
    pub unsupported: u64,
}

impl StatsCardCounts {
    pub fn total(&self) -> u64 {
        let StatsCardCounts {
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
        } = *self;
        new + learning
            + relearning
            + young
            + mature
            + reset
            + unscheduled
            + suspended
            + anki
            + unsupported
    }
}

/// Cards by whole days from their last review, and those beyond the model's horizon.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StatsDurations {
    /// Day `d` holds `[d, d + 1)` days.
    pub days: BTreeMap<i64, u64>,
    pub beyond: u64,
}

impl StatsDurations {
    fn add(&mut self, crossing: ModelCrossing) {
        match crossing {
            ModelCrossing::AlreadyBelow => *self.days.entry(0).or_default() += 1,
            ModelCrossing::At { elapsed_ms } => {
                *self
                    .days
                    .entry((elapsed_ms / MODEL_DAY_MS as u64) as i64)
                    .or_default() += 1;
            }
            ModelCrossing::NotWithin { .. } => self.beyond += 1,
        }
    }
}

/// When the scheduled cards come due, by local day.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StatsDue {
    /// Below the threshold already, by the day recall fell below it.
    pub backlog: BTreeMap<i32, u64>,
    /// Still above, by the day it falls below.
    pub ahead: BTreeMap<i32, u64>,
    /// Above it for the model's whole horizon.
    pub later: u64,
    /// Learning, or returning from a lapse: on the scheduler's own timers, undated.
    pub returning: u64,
}

/// What the model in use says of the scope's cards with a memory.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StatsModel {
    /// The cards these figures are over: those with a memory.
    pub cards: u64,
    /// From the last review to the crossing of the recall threshold.
    pub intervals: StatsDurations,
    /// From the last review to 90% recall.
    pub stability: StatsDurations,
    /// By tenths: key `k` holds `[k / 10, (k + 1) / 10)`, 10 to 99 (10.0 in 99).
    pub difficulty: BTreeMap<i32, u64>,
    /// Recall now, by percent: key `k` holds `[k %, (k + 1) %)`, 0 to 99 (100% in 99).
    pub retrievability: BTreeMap<i32, u64>,
    /// The sum of recall now: the cards known, of which the average is this over `cards`.
    pub recall_sum: f64,
    pub due: StatsDue,
}

/// A span of local days, `[first, end)`; None at an end for no bound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StatsSpan {
    pub first: Option<i32>,
    pub end: Option<i32>,
}

impl StatsSpan {
    pub const ALL: StatsSpan = StatsSpan {
        first: None,
        end: None,
    };

    /// The `days` days up to today, today included.
    fn back(today: i32, days: i32) -> StatsSpan {
        StatsSpan {
            first: Some(today.saturating_sub(days - 1)),
            end: Some(today.saturating_add(1)),
        }
    }

    pub fn holds(&self, day: i32) -> bool {
        self.first.is_none_or(|first| day >= first) && self.end.is_none_or(|end| day < end)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StatsHour {
    pub reviews: u64,
    pub passed: u64,
}

/// A button's presses, and how many of them were marked as a guess.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StatsPresses {
    pub pressed: u64,
    pub guessed: u64,
}

/// The answers in force, by button.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StatsButtons {
    pub again: StatsPresses,
    pub hard: StatsPresses,
    pub good: StatsPresses,
    pub easy: StatsPresses,
    pub stuck: StatsPresses,
}

/// The answers grouped as Anki groups them: learning (Learn and Relearn, and Anki's Filtered rows), young and mature (a Shuhari early review by its gap).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StatsButtonGroups {
    pub learn: StatsButtons,
    pub young: StatsButtons,
    pub mature: StatsButtons,
}

/// The hourly breakdown and the answer buttons over one span of days.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StatsWindow {
    pub span: StatsSpan,
    /// By local hour: every review but early ones (and Anki's Filtered rows, as Anki leaves them out), and how many passed.
    pub hours: [StatsHour; 24],
    pub buttons: StatsButtonGroups,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StatsPassed {
    pub passed: u64,
    pub failed: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StatsRetained {
    pub young: StatsPassed,
    pub mature: StatsPassed,
}

/// True retention over one span of days.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StatsRetentionWindow {
    pub span: StatsSpan,
    pub anki: StatsRetained,
    pub shuhari: StatsRetained,
    /// Of the Shuhari reviews counted, those whose record states the recall predicted when the card was picked, and the sum of it.
    pub predicted_reviews: u64,
    pub predicted_sum: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StatsRetention {
    pub today: StatsRetentionWindow,
    pub yesterday: StatsRetentionWindow,
    pub week: StatsRetentionWindow,
    pub month: StatsRetentionWindow,
    pub year: StatsRetentionWindow,
    pub all: StatsRetentionWindow,
}

/// The hours and answer buttons over the last 30, 90 and 365 days, today included, and all history.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StatsWindows {
    pub month: StatsWindow,
    pub quarter: StatsWindow,
    pub year: StatsWindow,
    pub all: StatsWindow,
}

/// Where a card stood, as the cards over time count it (`Stats::maturity`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatsBand {
    /// In its run's first day.
    Learning,
    /// Returning from a lapse in Shuhari.
    Relearning,
    Young,
    /// `stats_memory_mature`.
    Mature,
}

/// The scope's cards in each band at the end of a local day.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StatsMaturity {
    pub learning: u64,
    pub relearning: u64,
    pub young: u64,
    pub mature: u64,
}

impl StatsMaturity {
    fn of_mut(&mut self, band: StatsBand) -> &mut u64 {
        match band {
            StatsBand::Learning => &mut self.learning,
            StatsBand::Relearning => &mut self.relearning,
            StatsBand::Young => &mut self.young,
            StatsBand::Mature => &mut self.mature,
        }
    }
}

/// The statistics of one scope as of one moment.
#[derive(Clone, Debug, PartialEq)]
pub struct Stats {
    pub today: StatsToday,
    /// Per local day with any review or study time.
    pub days: BTreeMap<i32, StatsDay>,
    pub card_counts: StatsCardCounts,
    /// None with no model in use.
    pub model: Option<StatsModel>,
    pub windows: StatsWindows,
    pub retention: StatsRetention,
    /// Cards by the local day of their first review ever, Anki's included.
    pub started: BTreeMap<i32, u64>,
    /// The scope's cards learning, relearning, young and mature at the end of each local day on which those counts changed, the days between holding the day before's (none before the first); a change after now (a clock stepped back) counts today. Every card the scope holds now, inactive ones included, with its whole history replayed under the model in use (see the module documentation). None with no model in use.
    pub maturity: Option<BTreeMap<i32, StatsMaturity>>,
    /// Cards of the scope whose history cannot be built (status and Browse say why), of the import in force or not: their Shuhari showings count only in the rolling 24 hours, and their Anki rows by Anki's labels as any.
    pub cards_unusable: u64,
}

/// A card's memory as the figures read it, worked out with the table.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct StatsMemory {
    pub state: ModelState,
    pub last_review_ms: i64,
    /// Of the recall threshold in force.
    pub crossing: ModelCrossing,
    /// Of `STATS_STABILITY_RECALL`.
    pub stability: ModelCrossing,
    /// `stats_memory_mature`.
    pub mature: bool,
    /// Learning, or returning from a lapse.
    pub returning: bool,
}

/// A card of the import in force as the figures read it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct StatsCard {
    pub deck_id: i64,
    pub state: CardBrowseState,
    pub memory: Option<StatsMemory>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StatsButton {
    Again,
    Hard,
    Good,
    Easy,
    Stuck,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StatsGroup {
    Learn,
    Young,
    Mature,
}

/// What an answered review counts as beyond its kind.
#[derive(Clone, Copy, Debug, PartialEq)]
struct StatsAnswer {
    button: StatsButton,
    guessed: bool,
    group: StatsGroup,
    passed: bool,
    /// Counted in true retention, as mature or not.
    retention: Option<bool>,
    predicted_recall: Option<f32>,
}

/// One review or showing.
#[derive(Clone, Copy, Debug, PartialEq)]
struct StatsEntry {
    card_id: i64,
    time_ms: i64,
    source: StatsSource,
    /// A Shuhari review, whether or not it could be classified; never an abandonment.
    review: bool,
    /// None for a showing whose card's history cannot say: it counts only in the rolling 24 hours.
    kind: Option<StatsKind>,
    study_ms: i64,
    /// None for a showing that is no review, and for a review the history did not take in.
    answer: Option<StatsAnswer>,
}

/// A card's move from one band to another, or into or out of the cards over time (None).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct StatsBandChange {
    card_id: i64,
    time_ms: i64,
    from: Option<StatsBand>,
    to: Option<StatsBand>,
}

/// Everything the figures are reduced from that depends on neither the scope, the calendar nor the moment, for one import and one state of the log (its highest `seq`, `store::Store::log_seq`).
pub(crate) struct StatsTable {
    pub import_event_id: String,
    pub log_seq: i64,
    entries: Vec<StatsEntry>,
    /// By card id, in order, so that the sums of figures in floating point come out the same each time.
    cards: BTreeMap<i64, StatsCard>,
    decks: Vec<AnkiDeck>,
    /// Cards whose history cannot be built.
    unusable: HashSet<i64>,
    /// Every move of a card of the import in force between bands, under the model in use; None with none in use.
    bands: Option<Vec<StatsBandChange>>,
}

fn stats_mature(previous_ms: Option<i64>, at_ms: i64) -> bool {
    previous_ms.is_some_and(|previous_ms| at_ms.saturating_sub(previous_ms) >= STATS_MATURE_MS)
}

fn stats_kind(phase: HistoryPhase, previous_ms: Option<i64>, at_ms: i64, early: bool) -> StatsKind {
    match phase {
        HistoryPhase::FirstDay => StatsKind::Learn,
        HistoryPhase::LapseReturn => StatsKind::Relearn,
        HistoryPhase::Review if early => StatsKind::Early,
        HistoryPhase::Review if stats_mature(previous_ms, at_ms) => StatsKind::Mature,
        HistoryPhase::Review => StatsKind::Young,
    }
}

/// An Anki row as a review, by Anki's labels; None for a row that is no review.
fn anki_entry(
    kind: i64,
    ease: i64,
    factor: i64,
    last_ivl: i64,
) -> Option<(StatsKind, StatsAnswer)> {
    let grade = Grade::from_rating(ease)?;
    let mature = last_ivl >= 21;
    let (kind, group) = match kind {
        ANKI_KIND_LEARNING => (StatsKind::Learn, StatsGroup::Learn),
        ANKI_KIND_RELEARNING => (StatsKind::Relearn, StatsGroup::Learn),
        ANKI_KIND_REVIEW if mature => (StatsKind::Mature, StatsGroup::Mature),
        ANKI_KIND_REVIEW => (StatsKind::Young, StatsGroup::Young),
        ANKI_KIND_FILTERED => (StatsKind::Early, StatsGroup::Learn),
        _ => return None,
    };
    let cram = kind == StatsKind::Early && factor == 0;
    // Anki's true retention: Review rows and rows of cards with an interval of a day or more (negative is seconds), cramming left out.
    let retained = !cram && (group != StatsGroup::Learn || last_ivl >= 1 || last_ivl <= -86_400);
    Some((
        kind,
        StatsAnswer {
            button: StatsButton::of_grade(Some(grade)),
            guessed: false,
            group,
            passed: grade != Grade::Again,
            retention: retained.then_some(mature),
            predicted_recall: None,
        },
    ))
}

impl StatsButton {
    fn of_grade(grade: Option<Grade>) -> StatsButton {
        match grade {
            Some(Grade::Again) => StatsButton::Again,
            Some(Grade::Hard) => StatsButton::Hard,
            Some(Grade::Good) => StatsButton::Good,
            Some(Grade::Easy) => StatsButton::Easy,
            None => StatsButton::Stuck,
        }
    }
}

/// What one card's history says of its Shuhari showings.
struct ShuhariCard {
    /// The steps of its Shuhari reviews (`HistoryCard::steps`), each with its place, in fold order.
    steps: Vec<(i64, HistoryStep)>,
    /// Where the card stands now, as a step would have it.
    now: (HistoryPhase, Option<i64>),
}

impl ShuhariCard {
    fn of(history: &HistoryCard) -> ShuhariCard {
        ShuhariCard {
            steps: history
                .steps()
                .iter()
                .filter_map(|step| Some((step.place?, *step)))
                .collect(),
            now: (
                history.phase_now(),
                history.current().map(|run| run.last_review_ms()),
            ),
        }
    }

    /// The phase of a showing at the place `place` in the fold that the history did not take in: that of the card's next review taken in, or of where it stands now.
    fn phase_at(&self, place: i64) -> (HistoryPhase, Option<i64>) {
        let next = self.steps.partition_point(|(at, _)| *at < place);
        self.steps
            .get(next)
            .map_or(self.now, |(_, step)| (step.phase, step.previous_ms))
    }
}

/// A card's memory as the live state holds it, for `stats_cards`.
pub(crate) struct StatsLive {
    pub state: ModelState,
    pub last_review_ms: i64,
    /// Of the recall threshold in force.
    pub crossing: ModelCrossing,
    /// Learning, or returning from a lapse.
    pub returning: bool,
}

/// Every card of the import in force as the figures read it: its home deck, its state for browsing from `statuses`, and its memory from `memory`, with its stability under `model`.
pub(crate) fn stats_cards(
    cards: &[AnkiCard],
    statuses: &HashMap<i64, CardBrowseStatus>,
    model: Option<&Model>,
    memory: impl Fn(i64) -> Option<StatsLive>,
) -> Result<BTreeMap<i64, StatsCard>, Error> {
    cards
        .iter()
        .map(|card| {
            let status = statuses.get(&card.id).ok_or_else(|| {
                Error::Internal(format!("card {} has no browsing state", card.id))
            })?;
            let memory = model.zip(memory(card.id)).map(|(model, live)| StatsMemory {
                stability: model.crossing_time(&live.state, STATS_STABILITY_RECALL),
                mature: stats_memory_mature(model, &live.state),
                state: live.state,
                last_review_ms: live.last_review_ms,
                crossing: live.crossing,
                returning: live.returning,
            });
            Ok((
                card.id,
                StatsCard {
                    deck_id: card.deck_home(),
                    state: status.state,
                    memory,
                },
            ))
        })
        .collect()
}

/// Every move of a card between bands, from its history replayed under `model`, appended to `changes`: at each review the band it left the card in (`StatsBand`: by where it then stood, `HistoryStep::phase_after`, and otherwise by its state after it, `Model::states`), out at each reset (`HistoryInstance::closed_at`). A state that is not finite takes the card out until a later one is, as the live state leaves out a card whose state is not.
fn stats_bands(
    card_id: i64,
    history: &HistoryCard,
    model: &Model,
    changes: &mut Vec<StatsBandChange>,
) -> Result<(), Error> {
    let mut band = None;
    let mut to = |time_ms: i64, to: Option<StatsBand>| {
        if to != band {
            changes.push(StatsBandChange {
                card_id,
                time_ms,
                from: band,
                to,
            });
            band = to;
        }
    };
    let runs = history.instances();
    let states: Vec<Vec<Result<ModelState, ModelError>>> =
        runs.iter().map(|run| model.states(run.run())).collect();
    // The runs before `next_run` are behind: each was out from its close, which comes after its last review and before the next run's first.
    let mut next_run = 0;
    for step in history.steps().iter().map(Some).chain([None]) {
        let until = step.map_or(runs.len(), |step| step.run);
        while next_run < until {
            if let Some(closed) = runs[next_run].closed_at() {
                to(closed.time_ms, None);
            }
            next_run += 1;
        }
        let Some(step) = step else {
            break;
        };
        let state = states
            .get(step.run)
            .and_then(|states| states.get(step.index))
            .ok_or_else(|| {
                Error::Internal(format!(
                    "card {card_id}: its history's review at {} is review {} of run {}, which the run does not hold",
                    step.time_ms, step.index, step.run
                ))
            })?;
        let band = match (state, step.phase_after) {
            (Err(_), _) => None,
            (Ok(_), HistoryPhase::FirstDay) => Some(StatsBand::Learning),
            (Ok(_), HistoryPhase::LapseReturn) => Some(StatsBand::Relearning),
            (Ok(state), HistoryPhase::Review) if stats_memory_mature(model, state) => {
                Some(StatsBand::Mature)
            }
            (Ok(_), HistoryPhase::Review) => Some(StatsBand::Young),
        };
        to(step.time_ms, band);
    }
    Ok(())
}

/// A review the history took in, as an answer of `kind`.
fn shuhari_answer(
    kind: StatsKind,
    step: &HistoryStep,
    time_ms: i64,
    in_force: HistoryInForce,
    predicted_recall: Option<f32>,
) -> StatsAnswer {
    let group = match kind {
        StatsKind::Learn | StatsKind::Relearn => StatsGroup::Learn,
        StatsKind::Young | StatsKind::Mature | StatsKind::Early => {
            if stats_mature(step.previous_ms, time_ms) {
                StatsGroup::Mature
            } else {
                StatsGroup::Young
            }
        }
    };
    StatsAnswer {
        button: StatsButton::of_grade(in_force.grade),
        guessed: in_force.grade.is_some() && in_force.guessed,
        group,
        passed: in_force.model_grade() != Grade::Again,
        retention: matches!(kind, StatsKind::Young | StatsKind::Mature)
            .then_some(kind == StatsKind::Mature),
        predicted_recall,
    }
}

impl StatsTable {
    /// The table with nothing in it, for a store with no import.
    pub fn empty() -> StatsTable {
        StatsTable {
            import_event_id: String::new(),
            log_seq: 0,
            entries: Vec::new(),
            cards: BTreeMap::new(),
            decks: Vec::new(),
            unusable: HashSet::new(),
            bands: None,
        }
    }

    /// Classifies every review and showing of `collected`, read from the log at `log_seq` (see the module documentation), with the import's cards and decks, and replays the history of each of its cards under `model`, the model in use.
    pub fn build(
        import_event_id: String,
        log_seq: i64,
        collected: &CollectionInputs,
        cards: BTreeMap<i64, StatsCard>,
        decks: Vec<AnkiDeck>,
        model: Option<&Model>,
    ) -> Result<StatsTable, Error> {
        let mut entries = Vec::new();
        let dropped: HashSet<i64> = collected
            .conflicts
            .iter()
            .filter(|conflict| conflict.kind == ConflictKind::Dropped)
            .map(|conflict| conflict.row.id)
            .collect();
        for row in &collected.revlog {
            if dropped.contains(&row.id) {
                continue;
            }
            let Some((kind, answer)) = anki_entry(row.kind, row.ease, row.factor, row.last_ivl)
            else {
                continue;
            };
            entries.push(StatsEntry {
                card_id: row.cid,
                time_ms: row.id,
                source: StatsSource::Anki,
                review: false,
                kind: Some(kind),
                study_ms: row.time.max(0),
                answer: Some(answer),
            });
        }
        let mut unusable = HashSet::new();
        let mut bands = model.map(|_| Vec::new());
        for (&card_id, inputs) in &collected.inputs.cards {
            let history = inputs.history(card_id).ok();
            // The cards of the import in force only: no removal of a card is recorded, so one no longer in the collection is left out of its whole history.
            if let (Some(model), Some(bands), Some(history)) = (model, &mut bands, &history)
                && cards.contains_key(&card_id)
            {
                stats_bands(card_id, history, model, bands)?;
            }
            // The same failure makes the history unusable.
            let in_force = shuhari_in_force(&inputs.reviews, &inputs.corrections).ok();
            if history.is_none() {
                // Reported wherever the card's history is used (status, Browse).
                unusable.insert(card_id);
            }
            let card = history.as_ref().map(ShuhariCard::of);
            // The reviews the history took in, by place: the step, the review's time in the history and its grade in force.
            let taken: HashMap<i64, (&HistoryStep, i64, HistoryInForce)> =
                match (&history, &card, in_force) {
                    (Some(_), Some(card), Some(in_force)) => {
                        let steps: HashMap<i64, &HistoryStep> = card
                            .steps
                            .iter()
                            .map(|(place, step)| (*place, step))
                            .collect();
                        inputs
                            .reviews
                            .iter()
                            .zip(in_force)
                            .filter_map(|(review, in_force)| {
                                Some((
                                    review.place,
                                    (*steps.get(&review.place)?, review.time_ms, in_force),
                                ))
                            })
                            .collect()
                    }
                    _ => HashMap::new(),
                };
            for showing in &inputs.showings {
                // A showing a script drove is nobody's study.
                let Some(study_ms) = showing.active_ms else {
                    continue;
                };
                let (kind, answer) = match (taken.get(&showing.place), &card) {
                    (Some(&(step, time_ms, in_force)), _) => {
                        let kind = stats_kind(step.phase, step.previous_ms, time_ms, showing.early);
                        (
                            Some(kind),
                            Some(shuhari_answer(
                                kind,
                                step,
                                time_ms,
                                in_force,
                                showing.predicted_recall,
                            )),
                        )
                    }
                    (None, Some(card)) => {
                        let (phase, previous_ms) = card.phase_at(showing.place);
                        (
                            Some(stats_kind(
                                phase,
                                previous_ms,
                                showing.end_ms,
                                showing.early,
                            )),
                            None,
                        )
                    }
                    (None, None) => (None, None),
                };
                entries.push(StatsEntry {
                    card_id,
                    time_ms: showing.end_ms,
                    source: StatsSource::Shuhari,
                    review: showing.review,
                    kind,
                    study_ms,
                    answer,
                });
            }
        }
        Ok(StatsTable {
            import_event_id,
            log_seq,
            entries,
            cards,
            decks,
            unusable,
            bands,
        })
    }

    /// The cards of `scope`; None for the collection, which is every card and every review.
    fn scope_cards(&self, scope: StatsScope) -> Result<Option<HashSet<i64>>, Error> {
        let StatsScope::Deck { deck_id } = scope else {
            return Ok(None);
        };
        let deck = self
            .decks
            .iter()
            .find(|deck| deck.id == deck_id)
            .ok_or(ErrorUser::DeckUnknown { deck_id })?;
        let decks: HashSet<i64> = self
            .decks
            .iter()
            .filter(|other| deck.holds(other))
            .map(|other| other.id)
            .collect();
        Ok(Some(
            self.cards
                .iter()
                .filter(|(_, card)| decks.contains(&card.deck_id))
                .map(|(card_id, _)| *card_id)
                .collect(),
        ))
    }
}

fn retention_window(span: StatsSpan) -> StatsRetentionWindow {
    StatsRetentionWindow {
        span,
        anki: StatsRetained::default(),
        shuhari: StatsRetained::default(),
        predicted_reviews: 0,
        predicted_sum: 0.0,
    }
}

fn presses_add(window: &mut StatsWindow, answer: &StatsAnswer) {
    let buttons = match answer.group {
        StatsGroup::Learn => &mut window.buttons.learn,
        StatsGroup::Young => &mut window.buttons.young,
        StatsGroup::Mature => &mut window.buttons.mature,
    };
    let presses = match answer.button {
        StatsButton::Again => &mut buttons.again,
        StatsButton::Hard => &mut buttons.hard,
        StatsButton::Good => &mut buttons.good,
        StatsButton::Easy => &mut buttons.easy,
        StatsButton::Stuck => &mut buttons.stuck,
    };
    presses.pressed += 1;
    presses.guessed += u64::from(answer.guessed);
}

fn retained_add(window: &mut StatsRetentionWindow, entry: &StatsEntry, answer: &StatsAnswer) {
    let Some(mature) = answer.retention else {
        return;
    };
    let retained = match entry.source {
        StatsSource::Anki => &mut window.anki,
        StatsSource::Shuhari => &mut window.shuhari,
    };
    let passed = if mature {
        &mut retained.mature
    } else {
        &mut retained.young
    };
    if answer.passed {
        passed.passed += 1;
    } else {
        passed.failed += 1;
    }
    if let Some(recall) = answer.predicted_recall {
        window.predicted_reviews += 1;
        window.predicted_sum += f64::from(recall);
    }
}

fn stats_model(
    cards: &[&StatsCard],
    model: &Model,
    now_ms: i64,
    calendar: &dyn StatsCalendar,
) -> StatsModel {
    let mut figures = StatsModel::default();
    for memory in cards.iter().filter_map(|card| card.memory.as_ref()) {
        figures.cards += 1;
        figures.intervals.add(memory.crossing);
        figures.stability.add(memory.stability);
        let tenth = (memory.state.difficulty() * 10.0).floor() as i32;
        *figures.difficulty.entry(tenth.clamp(10, 99)).or_default() += 1;
        // A review after now (a clock stepped back) counts as just made, as the scheduler counts it.
        let elapsed_ms = u64::try_from(now_ms.saturating_sub(memory.last_review_ms)).unwrap_or(0);
        let recall = model.recall(&memory.state, elapsed_ms);
        let percent = (f64::from(recall) * 100.0).floor() as i32;
        // on purpose: the top bin holds 100% too.
        *figures
            .retrievability
            .entry(percent.clamp(0, 99))
            .or_default() += 1;
        figures.recall_sum += f64::from(recall);
        if memory.returning {
            figures.due.returning += 1;
            continue;
        }
        match memory.crossing.moment_ms(memory.last_review_ms) {
            None => figures.due.later += 1,
            Some(at_ms) => {
                let due = if at_ms <= now_ms {
                    &mut figures.due.backlog
                } else {
                    &mut figures.due.ahead
                };
                *due.entry(calendar.day(at_ms)).or_default() += 1;
            }
        }
    }
    figures
}

/// The cards of the scope in each band at the end of each day its counts change, from the moves `in_scope` holds; a move after `today` counts today.
fn stats_maturity(
    changes: &[StatsBandChange],
    in_scope: impl Fn(&i64) -> bool,
    calendar: &dyn StatsCalendar,
    today: i32,
) -> Result<BTreeMap<i32, StatsMaturity>, Error> {
    // Each card's moves in time order, so that none leaves a band before the card is counted in it.
    let mut moves: BTreeMap<i32, Vec<&StatsBandChange>> = BTreeMap::new();
    for change in changes.iter().filter(|change| in_scope(&change.card_id)) {
        moves
            .entry(calendar.day(change.time_ms).min(today))
            .or_default()
            .push(change);
    }
    let mut counts = StatsMaturity::default();
    let mut days = BTreeMap::new();
    for (day, moves) in moves {
        let before = counts;
        for &StatsBandChange {
            card_id,
            time_ms,
            from,
            to,
        } in moves
        {
            if let Some(from) = from {
                let count = counts.of_mut(from);
                *count = count.checked_sub(1).ok_or_else(|| {
                    Error::Internal(format!(
                        "the cards over time: card {card_id} moves out of {from:?} at {time_ms} (day {day}), where no card of the scope is counted"
                    ))
                })?;
            }
            if let Some(to) = to {
                *counts.of_mut(to) += 1;
            }
        }
        if counts != before {
            days.insert(day, counts);
        }
    }
    Ok(days)
}

fn card_counts(cards: &[&StatsCard]) -> StatsCardCounts {
    let mut counts = StatsCardCounts::default();
    for card in cards {
        let count = match card.state {
            CardBrowseState::New => &mut counts.new,
            CardBrowseState::Learning => &mut counts.learning,
            CardBrowseState::Relearning => &mut counts.relearning,
            CardBrowseState::Scheduled { .. } => {
                if card.memory.is_some_and(|memory| memory.mature) {
                    &mut counts.mature
                } else {
                    &mut counts.young
                }
            }
            CardBrowseState::Reset => &mut counts.reset,
            CardBrowseState::Unscheduled => &mut counts.unscheduled,
            CardBrowseState::Suspended => &mut counts.suspended,
            CardBrowseState::Anki => &mut counts.anki,
            CardBrowseState::Unsupported => &mut counts.unsupported,
        };
        *count += 1;
    }
    counts
}

/// The figures of `table` for `scope` as of `now_ms`, under `model` when there is one in use.
pub(crate) fn stats_reduce(
    table: &StatsTable,
    scope: StatsScope,
    calendar: &dyn StatsCalendar,
    now_ms: i64,
    model: Option<&Model>,
) -> Result<Stats, Error> {
    let scope_cards = table.scope_cards(scope)?;
    let in_scope = |card_id: &i64| {
        scope_cards
            .as_ref()
            .is_none_or(|cards| cards.contains(card_id))
    };
    let today = calendar.day(now_ms);
    let mut rolling = StatsRolling::default();
    let mut days: BTreeMap<i32, StatsDay> = BTreeMap::new();
    let window = |span: StatsSpan| StatsWindow {
        span,
        hours: [StatsHour::default(); 24],
        buttons: StatsButtonGroups::default(),
    };
    let mut windows = StatsWindows {
        month: window(StatsSpan::back(today, STATS_DAYS_MONTH)),
        quarter: window(StatsSpan::back(today, STATS_DAYS_QUARTER)),
        year: window(StatsSpan::back(today, STATS_DAYS_YEAR)),
        all: window(StatsSpan::ALL),
    };
    let rolling_window = study_window(now_ms);
    let mut retention = StatsRetention {
        today: retention_window(StatsSpan::back(today, 1)),
        yesterday: retention_window(StatsSpan {
            first: Some(today.saturating_sub(1)),
            end: Some(today),
        }),
        week: retention_window(StatsSpan::back(today, STATS_DAYS_WEEK)),
        month: retention_window(StatsSpan::back(today, STATS_DAYS_MONTH)),
        year: retention_window(StatsSpan::back(today, STATS_DAYS_YEAR)),
        all: retention_window(StatsSpan::ALL),
    };
    let mut first_review: HashMap<i64, i64> = HashMap::new();
    for entry in table
        .entries
        .iter()
        .filter(|entry| in_scope(&entry.card_id))
    {
        if entry.source == StatsSource::Shuhari && rolling_window.holds(entry.time_ms) {
            rolling.study_ms = rolling.study_ms.saturating_add(entry.study_ms);
            rolling.reviews += u64::from(entry.review);
        }
        let Some(kind) = entry.kind else {
            continue;
        };
        let day = calendar.day(entry.time_ms);
        let amount = days
            .entry(day)
            .or_default()
            .of_mut(entry.source)
            .of_mut(kind);
        amount.study_ms = amount.study_ms.saturating_add(entry.study_ms);
        let Some(answer) = &entry.answer else {
            continue;
        };
        amount.reviews += 1;
        let first = first_review.entry(entry.card_id).or_insert(entry.time_ms);
        *first = (*first).min(entry.time_ms);
        let hour = usize::from(calendar.hour(entry.time_ms));
        for window in [
            &mut windows.month,
            &mut windows.quarter,
            &mut windows.year,
            &mut windows.all,
        ] {
            if !window.span.holds(day) {
                continue;
            }
            if kind != StatsKind::Early {
                window.hours[hour].reviews += 1;
                window.hours[hour].passed += u64::from(answer.passed);
            }
            presses_add(window, answer);
        }
        for window in [
            &mut retention.today,
            &mut retention.yesterday,
            &mut retention.week,
            &mut retention.month,
            &mut retention.year,
            &mut retention.all,
        ] {
            if window.span.holds(day) {
                retained_add(window, entry, answer);
            }
        }
    }
    let mut started: BTreeMap<i32, u64> = BTreeMap::new();
    for time_ms in first_review.values() {
        *started.entry(calendar.day(*time_ms)).or_default() += 1;
    }
    let cards: Vec<&StatsCard> = table
        .cards
        .iter()
        .filter(|(card_id, _)| in_scope(card_id))
        .map(|(_, card)| card)
        .collect();
    Ok(Stats {
        today: StatsToday {
            day: today,
            rolling,
        },
        days,
        card_counts: card_counts(&cards),
        model: model.map(|model| stats_model(&cards, model, now_ms, calendar)),
        windows,
        retention,
        started,
        maturity: table
            .bands
            .as_ref()
            .map(|changes| stats_maturity(changes, in_scope, calendar, today))
            .transpose()?,
        cards_unusable: table
            .unusable
            .iter()
            .filter(|card_id| in_scope(card_id))
            .count() as u64,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_review_phase_review_is_early_by_its_reason_else_young_or_mature_by_its_gap() {
        let at_ms = 100 * MODEL_DAY_MS;
        let previous = |days: i64| Some(at_ms - days * MODEL_DAY_MS);
        assert_eq!(
            stats_kind(HistoryPhase::Review, previous(21), at_ms, false),
            StatsKind::Mature
        );
        assert_eq!(
            stats_kind(
                HistoryPhase::Review,
                Some(at_ms - STATS_MATURE_MS + 1),
                at_ms,
                false
            ),
            StatsKind::Young
        );
        assert_eq!(
            stats_kind(HistoryPhase::Review, previous(30), at_ms, true),
            StatsKind::Early
        );
        // The history's phase comes first: an early pick in a first day or a lapse return is that.
        assert_eq!(
            stats_kind(HistoryPhase::FirstDay, previous(30), at_ms, true),
            StatsKind::Learn
        );
        assert_eq!(
            stats_kind(HistoryPhase::LapseReturn, previous(30), at_ms, true),
            StatsKind::Relearn
        );
    }

    #[test]
    fn an_anki_row_keeps_anki_s_labels() {
        let kind = |kind: i64, ease: i64, factor: i64, last_ivl: i64| {
            anki_entry(kind, ease, factor, last_ivl)
                .map(|(kind, answer)| (kind, answer.group, answer.retention))
        };
        assert_eq!(
            kind(ANKI_KIND_LEARNING, 3, 2500, -600),
            Some((StatsKind::Learn, StatsGroup::Learn, None))
        );
        assert_eq!(
            kind(ANKI_KIND_RELEARNING, 3, 2500, -600),
            Some((StatsKind::Relearn, StatsGroup::Learn, None))
        );
        // Relearning from a review: its interval was a day or more.
        assert_eq!(
            kind(ANKI_KIND_RELEARNING, 3, 2500, 5),
            Some((StatsKind::Relearn, StatsGroup::Learn, Some(false)))
        );
        assert_eq!(
            kind(ANKI_KIND_REVIEW, 1, 2500, 20),
            Some((StatsKind::Young, StatsGroup::Young, Some(false)))
        );
        assert_eq!(
            kind(ANKI_KIND_REVIEW, 3, 2500, 21),
            Some((StatsKind::Mature, StatsGroup::Mature, Some(true)))
        );
        // A negative interval is in seconds: a day of them counts in true retention, and is young.
        assert_eq!(
            kind(ANKI_KIND_LEARNING, 3, 2500, -86_400),
            Some((StatsKind::Learn, StatsGroup::Learn, Some(false)))
        );
        // Cramming is early and left out of true retention; a rescheduling filtered review is early too, as Anki's filtered bucket.
        assert_eq!(
            kind(ANKI_KIND_FILTERED, 3, 0, 30),
            Some((StatsKind::Early, StatsGroup::Learn, None))
        );
        assert_eq!(
            kind(ANKI_KIND_FILTERED, 3, 2500, 30),
            Some((StatsKind::Early, StatsGroup::Learn, Some(true)))
        );
        assert_eq!(kind(crate::history::ANKI_KIND_MANUAL, 3, 2500, 30), None);
        assert_eq!(
            kind(crate::history::ANKI_KIND_RESCHEDULED, 3, 2500, 30),
            None
        );
        assert_eq!(kind(ANKI_KIND_REVIEW, 0, 2500, 30), None);
    }

    /// Scheduled cards by the day they cross the threshold: already below as backlog by the day it fell, three days on as three days ahead, never within the horizon as later; a learning card returns soon, undated.
    #[test]
    fn the_due_cards_fall_by_their_crossing() {
        let model = Model::new(&crate::model::MODEL_DEFAULT_PARAMETERS).unwrap();
        let calendar = StatsCalendarFixed { offset_ms: 0 };
        let now_ms = 20_000 * MODEL_DAY_MS + 12 * HOUR_MS;
        let state = ModelState::new(10.0, 5.0, 10.0);
        let card = |last_review_ms: i64, crossing: ModelCrossing, returning: bool| StatsCard {
            deck_id: 1,
            state: CardBrowseState::Unscheduled,
            memory: Some(StatsMemory {
                state,
                last_review_ms,
                crossing,
                stability: crossing,
                mature: stats_memory_mature(&model, &state),
                returning,
            }),
        };
        let at = |days: i64| ModelCrossing::At {
            elapsed_ms: (days * MODEL_DAY_MS) as u64,
        };
        let cards = [
            card(now_ms - 10 * MODEL_DAY_MS, at(5), false),
            card(
                now_ms - 10 * MODEL_DAY_MS,
                ModelCrossing::AlreadyBelow,
                false,
            ),
            card(now_ms, at(3), false),
            card(now_ms, ModelCrossing::NotWithin { horizon_ms: 1 }, false),
            card(now_ms, at(3), true),
        ];
        let figures = stats_model(&cards.iter().collect::<Vec<_>>(), &model, now_ms, &calendar);
        assert_eq!(figures.cards, 5);
        assert_eq!(
            figures.due.backlog,
            BTreeMap::from([(19_990, 1), (19_995, 1)])
        );
        assert_eq!(figures.due.ahead, BTreeMap::from([(20_003, 1)]));
        assert_eq!((figures.due.later, figures.due.returning), (1, 1));
        assert_eq!(figures.intervals.beyond, 1);
        assert_eq!(figures.difficulty, BTreeMap::from([(50, 5)]));
    }

    fn row(time_ms: i64, kind: i64, ease: i64, factor: i64) -> crate::history::HistoryAnkiRow {
        crate::history::HistoryAnkiRow {
            time_ms,
            kind,
            ease,
            factor,
            ivl: if kind == ANKI_KIND_LEARNING { -600 } else { 1 },
            taken_ms: 0,
        }
    }

    fn shuhari(place: i64, time_ms: i64, grade: Grade) -> crate::history::HistoryShuhariReview {
        crate::history::HistoryShuhariReview {
            review_id: format!("r{place}"),
            place,
            time_ms,
            response: crate::history::HistoryResponse::Graded(grade),
            guessed: false,
        }
    }

    /// The moves `stats_bands` gives a card of these rows and reviews under the library's defaults, as (time, band moved to).
    fn bands(
        rows: &[crate::history::HistoryAnkiRow],
        reviews: &[crate::history::HistoryShuhariReview],
    ) -> Vec<(i64, Option<StatsBand>)> {
        let model = Model::new(&crate::model::MODEL_DEFAULT_PARAMETERS).unwrap();
        let history = HistoryCard::from_reviews(rows, reviews, &[]).unwrap();
        let mut changes = Vec::new();
        stats_bands(7, &history, &model, &mut changes).unwrap();
        // Each move starts where the one before left the card.
        let mut band = None;
        for change in &changes {
            assert_eq!((change.card_id, change.from), (7, band), "{changes:?}");
            assert_ne!(change.from, change.to);
            band = change.to;
        }
        changes
            .iter()
            .map(|change| (change.time_ms, change.to))
            .collect()
    }

    const DAY: i64 = MODEL_DAY_MS;
    const MINUTE: i64 = 60_000;

    /// A card is learning from its first review through its first day, then young (passed on Hard a day on); a pass that puts it past three weeks makes it mature at once, with no young between; a Shuhari lapse on the card learned in Anki makes it relearning until it is recalled, or until an Anki row comes; a reset takes it out, and a Learning row after it brings it back as learning.
    #[test]
    fn a_card_moves_between_bands_at_its_reviews() {
        use StatsBand::{Learning, Mature, Relearning, Young};
        let learned = [
            row(0, ANKI_KIND_LEARNING, 3, 0),
            row(10 * MINUTE, ANKI_KIND_LEARNING, 3, 0),
            row(DAY, ANKI_KIND_REVIEW, 2, 2500),
        ];
        assert_eq!(
            bands(&learned, &[]),
            [(0, Some(Learning)), (DAY, Some(Young))]
        );
        let mut easy = learned.to_vec();
        easy.push(row(12 * DAY, ANKI_KIND_REVIEW, 4, 2500));
        assert_eq!(
            bands(&easy, &[]),
            [
                (0, Some(Learning)),
                (DAY, Some(Young)),
                (12 * DAY, Some(Mature))
            ]
        );
        // Failed in Shuhari a month on, failed again in the sitting and recalled at its return.
        let lapsed = bands(
            &easy,
            &[
                shuhari(1, 60 * DAY, Grade::Again),
                shuhari(2, 60 * DAY + MINUTE, Grade::Again),
                shuhari(3, 60 * DAY + 20 * MINUTE, Grade::Good),
            ],
        );
        assert_eq!(&lapsed[..3], &bands(&easy, &[])[..]);
        assert_eq!(lapsed[3], (60 * DAY, Some(Relearning)));
        assert_eq!(lapsed[4].0, 60 * DAY + 20 * MINUTE);
        assert!(matches!(lapsed[4].1, Some(Young | Mature)), "{lapsed:?}");
        assert_eq!(lapsed.len(), 5);
        // An Anki row while the lapse return is pending (Anki's own review of a card handed over) ends the return as Anki's rows always do.
        let mut anki_after = easy.to_vec();
        anki_after.push(row(60 * DAY + 2 * MINUTE, ANKI_KIND_REVIEW, 3, 2500));
        let returned = bands(
            &anki_after,
            &[
                shuhari(1, 60 * DAY, Grade::Again),
                shuhari(2, 60 * DAY + MINUTE, Grade::Again),
            ],
        );
        assert_eq!(&returned[..4], &lapsed[..4]);
        assert_eq!(returned[4].0, 60 * DAY + 2 * MINUTE);
        assert!(
            matches!(returned[4].1, Some(Young | Mature)),
            "{returned:?}"
        );
        assert_eq!(returned.len(), 5);
        // A "Forget" row takes it out; a Learning row after it starts it again.
        let mut reset = learned.to_vec();
        reset.push(row(5 * DAY, crate::history::ANKI_KIND_MANUAL, 0, 0));
        reset.push(row(6 * DAY, ANKI_KIND_LEARNING, 3, 0));
        assert_eq!(
            bands(&reset, &[]),
            [
                (0, Some(Learning)),
                (DAY, Some(Young)),
                (5 * DAY, None),
                (6 * DAY, Some(Learning))
            ]
        );
        // A reset never logged: a Learning row after the card's reviews, which closes its run and opens another at the same moment.
        let mut unlogged = learned.to_vec();
        unlogged.push(row(6 * DAY, ANKI_KIND_LEARNING, 3, 0));
        assert_eq!(
            bands(&unlogged, &[]),
            [
                (0, Some(Learning)),
                (DAY, Some(Young)),
                (6 * DAY, None),
                (6 * DAY, Some(Learning))
            ]
        );
        // Cramming and a due date set by hand move nothing.
        let mut quiet = learned.to_vec();
        quiet.push(row(2 * DAY, ANKI_KIND_FILTERED, 1, 0));
        quiet.push(row(3 * DAY, crate::history::ANKI_KIND_MANUAL, 0, 2500));
        assert_eq!(bands(&quiet, &[]), bands(&learned, &[]));
        // Rows before the card's first learning run: out until a run opens.
        assert_eq!(bands(&[row(0, ANKI_KIND_REVIEW, 3, 2500)], &[]), []);
    }

    /// The counts at the end of each day they change: moves summed by the calendar's day, a day whose moves leave the counts as they were left out, and a move after today counted today.
    #[test]
    fn the_counts_change_on_the_days_cards_move() {
        let calendar = StatsCalendarFixed { offset_ms: 0 };
        let change = |card_id: i64,
                      time_ms: i64,
                      from: Option<StatsBand>,
                      to: Option<StatsBand>| StatsBandChange {
            card_id,
            time_ms,
            from,
            to,
        };
        let (learning, young) = (Some(StatsBand::Learning), Some(StatsBand::Young));
        let changes = [
            change(1, 10 * DAY + 1, None, learning),
            change(2, 10 * DAY + 2, None, learning),
            change(1, 12 * DAY, learning, young),
            // In and out again the same day.
            change(3, 13 * DAY, None, learning),
            change(3, 13 * DAY + 5, learning, None),
            // After today.
            change(2, 30 * DAY, learning, young),
        ];
        let counts = |learning: u64, young: u64| StatsMaturity {
            learning,
            young,
            ..StatsMaturity::default()
        };
        assert_eq!(
            stats_maturity(&changes, |_| true, &calendar, 20).unwrap(),
            BTreeMap::from([(10, counts(2, 0)), (12, counts(1, 1)), (20, counts(0, 2))])
        );
        assert_eq!(
            stats_maturity(&changes, |card_id| *card_id == 1, &calendar, 20).unwrap(),
            BTreeMap::from([(10, counts(1, 0)), (12, counts(0, 1))])
        );
        // A move out of a band the card is not counted in is a bug.
        assert!(stats_maturity(&[change(1, 0, young, None)], |_| true, &calendar, 20).is_err());
    }

    #[test]
    fn a_fixed_calendar_turns_its_day_and_hour_at_local_midnight() {
        let calendar = StatsCalendarFixed {
            offset_ms: 3 * HOUR_MS,
        };
        let midnight_ms = 20_000 * MODEL_DAY_MS - 3 * HOUR_MS;
        assert_eq!(calendar.day(midnight_ms - 1), 19_999);
        assert_eq!(calendar.hour(midnight_ms - 1), 23);
        assert_eq!(calendar.day(midnight_ms), 20_000);
        assert_eq!(calendar.hour(midnight_ms), 0);
        // Before 1970.
        assert_eq!(StatsCalendarFixed { offset_ms: 0 }.day(-1), -1);
    }
}
