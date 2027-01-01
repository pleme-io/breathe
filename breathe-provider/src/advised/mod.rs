//! The wire side of `breathe_control::advised`: the types of the `advised` contract,
//! rendered by forge-gen from `breathe-control/contract/advised`, and the way between
//! them and the rules. Nothing in the controller uses it yet.

#[allow(clippy::all, clippy::pedantic)]
#[path = "zz_generated.rs"]
pub mod wire;

use breathe_control::advised as rule;

macro_rules! same_words {
    ($($wire:ident = $rule:ident { $($word:ident),+ })+) => {$(
        impl From<wire::$wire> for rule::$rule {
            fn from(word: wire::$wire) -> Self {
                match word { $(wire::$wire::$word => Self::$word),+ }
            }
        }

        impl From<rule::$rule> for wire::$wire {
            fn from(word: rule::$rule) -> Self {
                match word { $(rule::$rule::$word => Self::$word),+ }
            }
        }
    )+};
}

same_words! {
    Question = Question { NextGap, NextDemand }
    AdviserKind = Kind { History, Model, Person }
    Presence = Presence { Off, Absent, Declared, Reachable, Unreachable, Blind, OverBudget }
    Trust = Trust { Unearned, Earned, Lost }
    SeenBudget = Budget { Open, Spent }
    SeenAge = Age { Fresh, Old, Missing }
    Mode = Mode { Alone, Shadow, Advised, Away, Blind }
    Source = Source { Alone, Left, Advice }
    Side = Side { Long, Short }
    SignWhen = When { Below, Above }
    Worth = Worth { Holds, Fading, Aside }
    HistoryAnswerMute = Mute { TooFew, TooWide }
}

/// A number that passed the contract's check is never below zero.
fn whole(value: i64) -> u64 {
    u64::try_from(value).unwrap_or(0)
}

fn small(value: i64) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

fn sent(value: impl TryInto<i64>) -> i64 {
    value.try_into().unwrap_or(i64::MAX)
}

fn signed(value: i128) -> i64 {
    i64::try_from(value).unwrap_or(if value < 0 { i64::MIN } else { i64::MAX })
}

/// Reads advice as it came in. What cannot be read, or does not say exactly one value, is
/// malformed like any other, and is counted like any other.
///
/// # Errors
///
/// [`rule::NoAdvice::Malformed`] with the fault `Shape` or `WrongType`.
pub fn read_advice(text: &str) -> Result<rule::Claim, rule::NoAdvice> {
    let malformed = rule::NoAdvice::Malformed;
    let advice = wire::decode_advice(text).map_err(|_| malformed(rule::Fault::Shape))?;
    let value = match (advice.value.gap_ms, advice.value.demand) {
        (Some(gap), None) => rule::Said::Gap(whole(gap)),
        (None, Some(demand)) => rule::Said::Demand(whole(demand)),
        _ => return Err(malformed(rule::Fault::WrongType)),
    };
    Ok(rule::Claim {
        about: advice.about.into(),
        value,
        sure_milli: small(advice.sure_milli),
        made: whole(advice.made_ms),
        until: whole(advice.until_ms),
        by: advice.by.into(),
        paid: whole(advice.paid_nano),
        evidence: advice.evidence,
    })
}

impl From<wire::About> for rule::About {
    fn from(about: wire::About) -> Self {
        Self { question: about.question.into(), subject: about.subject }
    }
}

impl From<wire::Adviser> for rule::Adviser {
    fn from(by: wire::Adviser) -> Self {
        Self { kind: by.kind.into(), version: by.version }
    }
}

impl From<wire::Expected> for rule::Expected {
    fn from(expected: wire::Expected) -> Self {
        Self {
            about: expected.about.into(),
            advisers: expected.advisers.into_iter().map(Into::into).collect(),
            longest_life: whole(expected.longest_life_ms),
        }
    }
}

impl From<rule::NoAdvice> for wire::NoAdvice {
    fn from(why: rule::NoAdvice) -> Self {
        let (why, fault) = match why {
            rule::NoAdvice::Silent => (wire::NoAdviceWhy::Silent, None),
            rule::NoAdvice::Foreign => (wire::NoAdviceWhy::Foreign, None),
            rule::NoAdvice::Future => (wire::NoAdviceWhy::Future, None),
            rule::NoAdvice::Old => (wire::NoAdviceWhy::Old, None),
            rule::NoAdvice::Malformed(fault) => (
                wire::NoAdviceWhy::Malformed,
                Some(match fault {
                    rule::Fault::Shape => wire::NoAdviceFault::Shape,
                    rule::Fault::WrongType => wire::NoAdviceFault::Value,
                    rule::Fault::SureOutOfRange => wire::NoAdviceFault::Sure,
                    rule::Fault::EndsBeforeMade => wire::NoAdviceFault::EndsBeforeMade,
                    rule::Fault::LivesTooLong => wire::NoAdviceFault::LivesTooLong,
                    rule::Fault::NoVersion => wire::NoAdviceFault::NoVersion,
                    rule::Fault::NoEvidence => wire::NoAdviceFault::NoEvidence,
                }),
            ),
        };
        Self { why, fault }
    }
}

impl From<wire::Seen> for rule::Seen {
    fn from(seen: wire::Seen) -> Self {
        Self {
            declared: seen.declared,
            presence: seen.presence.into(),
            been_here: seen.been_here,
            trust: seen.trust.into(),
            budget: seen.budget.into(),
            age: seen.age.into(),
        }
    }
}

/// Answers a sleep question of the wire. Nothing when a worst case is out of range.
#[must_use]
pub fn choose(asked: &wire::SleepQuestion) -> Option<wire::SleepChoice> {
    let worst = rule::Worst::from_milli(whole(asked.rule.worst_milli))?;
    let allowed = rule::Worst::from_milli(whole(asked.allowed_milli))?;
    let choice = rule::Rule { break_even: whole(asked.rule.break_even_ms), worst }.choose(
        asked.mode.into(),
        whole(asked.alone_ms),
        asked.left_ms.map(whole),
        allowed.weight(),
        asked.said.map(Into::into),
    );
    Some(wire::SleepChoice { after_ms: sent(choice.after), from: choice.from.into() })
}

impl From<wire::Shape> for rule::Shape {
    fn from(shape: wire::Shape) -> Self {
        Self {
            bin: whole(shape.bin_ms),
            bins: usize::try_from(shape.bins).unwrap_or(0),
            low_milli: small(shape.low_milli),
            high_milli: small(shape.high_milli),
            least: whole(shape.least),
            memory: whole(shape.memory),
        }
    }
}

impl From<wire::Gain> for rule::Gain {
    fn from(gain: wire::Gain) -> Self {
        Self::recorded(
            gain.saved_nano.into(),
            gain.paid_nano.into(),
            usize::try_from(gain.witnesses).unwrap_or(0),
            gain.lower_nano.map(Into::into),
        )
    }
}

impl From<rule::Gain> for wire::Gain {
    fn from(gain: rule::Gain) -> Self {
        Self {
            saved_nano: signed(gain.saved),
            paid_nano: signed(gain.paid),
            witnesses: sent(gain.witnesses),
            lower_nano: gain.lower.map(signed),
        }
    }
}

impl From<wire::Sample> for rule::Sample {
    fn from(sample: wire::Sample) -> Self {
        Self {
            saved: sample.saved_nano.into(),
            paid: whole(sample.paid_nano),
            evidence: sample.evidence,
        }
    }
}

/// Takes in a new leaving that tunes the moment of sleep. Nothing when its gain is not
/// proven or it tunes something else. Counts and worth start fresh.
#[must_use]
pub fn sleep_leaving(leaving: wire::Leaving) -> Option<rule::Leaving<u64>> {
    let after = leaving.tuned.after_ms.filter(|_| leaving.tuned.demand.is_none())?;
    let tag = rule::Tag {
        name: leaving.name,
        sentence: leaving.sentence,
        by: leaving.by.into(),
        evidence: leaving.evidence,
        guard: leaving
            .guard
            .into_iter()
            .map(|sign| rule::Sign { fact: sign.fact, when: sign.when.into(), than: sign.than })
            .collect(),
        learned: whole(leaving.learned_ms),
    };
    rule::Leaving::earned(whole(after), tag, &leaving.kept_for.into())
}

impl From<wire::Turn> for rule::Turn {
    fn from(turn: wire::Turn) -> Self {
        Self {
            gap: whole(turn.gap_ms),
            alone: whole(turn.alone_ms),
            facts: turn.facts,
            said: turn.said.map(Into::into),
            told_at: whole(turn.told_at_ms),
            paid: whole(turn.paid_nano),
            evidence: turn.evidence,
            practised: turn.practised_ms.map(whole),
        }
    }
}

/// A policy whose worst case is in range. [`rule::Account::new`] checks the rest.
#[must_use]
pub fn policy(policy: &wire::Policy) -> Option<rule::Policy> {
    Some(rule::Policy {
        worst: rule::Worst::from_milli(whole(policy.worst_milli))?,
        rungs: small(policy.rungs),
        luck_bits: small(policy.luck_bits),
        away: small(policy.away_windows),
        longest_away: small(policy.longest_away_windows),
        patience: small(policy.patience_windows),
        practice_milli: small(policy.practice_milli),
    })
}

impl From<rule::Stand> for wire::Stand {
    fn from(stand: rule::Stand) -> Self {
        let named = |name| Self { name, rung: None, windows: None, unproven: None };
        match stand {
            rule::Stand::Shadow { unproven } => {
                Self { unproven: Some(unproven.into()), ..named(wire::StandName::Shadow) }
            }
            rule::Stand::Earned { rung } => {
                Self { rung: Some(rung.into()), ..named(wire::StandName::Earned) }
            }
            rule::Stand::Away { windows } => {
                Self { windows: Some(windows.into()), ..named(wire::StandName::Away) }
            }
        }
    }
}

impl From<rule::Closed> for wire::Closed {
    fn from(closed: rule::Closed) -> Self {
        Self {
            before: closed.before.into(),
            after: closed.after.into(),
            lines: wire::Lines {
                alone_nano: signed(closed.lines.alone),
                away_nano: signed(closed.lines.away),
                present_nano: signed(closed.lines.present),
                paid_nano: signed(closed.lines.paid),
                floor_nano: closed.lines.floor.map(signed),
            },
            visit: closed.visit.map(Into::into),
            leavings: closed
                .leavings
                .into_iter()
                .map(|one| wire::Judged {
                    name: one.name,
                    gain: one.gain.into(),
                    worth: one.worth.into(),
                })
                .collect(),
            invite: closed.invite,
        }
    }
}
