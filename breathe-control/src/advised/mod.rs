//! Advice beside an algorithm that is complete without it
//! (the rules in words: `contract/advised/README.md`).
//!
//! The algorithm holds the limits. Advice may move a decision inside them, so may what
//! earlier advice left behind, and each decision says which of the three it came from.
//! No advice is a mode with a name, not a failure. What was left can hurt as well as
//! help: it is measured against the algorithm alone, and set aside when it does. Time and money are whole numbers the caller passes in: nothing here reads
//! a clock, a file or a network.

mod account;
mod advice;
mod history;
mod law;
mod leaving;
mod mode;
mod order;
mod sleep;

pub use account::{
    Account, Closed, Gain, Judged, Lines, Played, Policy, Sample, Stand, Turn, gain, practised,
    replay, saving_range,
};
pub use advice::{About, Advice, Adviser, Claim, Expected, Fault, Kind, NoAdvice, Question, Reasons, Said};
pub use history::{History, Mute, Shape, Window};
pub use law::{Advised, Reach};
#[cfg(test)]
pub(crate) use law::told;
pub use leaving::{Added, Facts, Leaving, Leavings, Picked, Seat, Sign, Tag, When, Worth};
pub use mode::{Age, Budget, Mode, Presence, Seen, Source, Trust, mode};
pub use order::{Waiting, patient};
pub use sleep::{Choice, Rule, Side, Weight, Worst, best_cost, cost, sleep_after};
