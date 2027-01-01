/// What a presence probe says, in the words of the model socket's `ModelPresence`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Presence {
    Off,
    Absent,
    /// Named in the configuration, never seen to answer. A caller that trusts that
    /// (a gate row with `trust: declared`) passes [`Presence::Reachable`].
    Declared,
    Reachable,
    Unreachable,
    Blind,
    OverBudget,
}

/// What the account says of this use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trust {
    Unearned,
    Earned,
    Lost,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Budget {
    Open,
    Spent,
}

/// The advice in hand at the moment of this decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Age {
    Fresh,
    Old,
    Missing,
}

/// Everything the mode depends on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Seen {
    pub declared: bool,
    pub presence: Presence,
    /// A model has worked here before. Trust that was ever judged says the same.
    pub been_here: bool,
    pub trust: Trust,
    pub budget: Budget,
    pub age: Age,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Mode {
    /// No model ever worked here: the algorithm with its defaults and history.
    Alone,
    /// A model is there and has earned nothing yet: its advice is scored, and moves
    /// nothing.
    Shadow,
    /// Advice moves the decision as far as its trust allows.
    Advised,
    /// A model has been here and is not visiting, for whatever reason: the algorithm
    /// with what was left. Not a fault, and not [`Mode::Alone`].
    Away,
    /// Nobody can tell whether a model is there. Decides as [`Mode::Away`].
    Blind,
}

/// Where a decision came from. Each record carries it, so that advice and what was
/// left are never added up as one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Alone,
    Left,
    Advice,
}

/// The mode of one decision. Total: every input has exactly one mode, and only
/// [`Mode::Advised`] lets live advice move anything. Work picked by
/// [`super::practised`] is decided in [`Mode::Alone`] whatever this says.
#[must_use]
pub fn mode(seen: Seen) -> Mode {
    let not_visiting = if seen.been_here || seen.trust != Trust::Unearned {
        Mode::Away
    } else {
        Mode::Alone
    };
    if !seen.declared {
        return not_visiting;
    }
    match seen.presence {
        Presence::Declared | Presence::Blind => Mode::Blind,
        Presence::Off | Presence::Absent | Presence::Unreachable | Presence::OverBudget => {
            not_visiting
        }
        Presence::Reachable => match (seen.budget, seen.age, seen.trust) {
            (Budget::Spent, _, _) | (_, Age::Old | Age::Missing, _) | (_, _, Trust::Lost) => {
                not_visiting
            }
            (Budget::Open, Age::Fresh, Trust::Unearned) => Mode::Shadow,
            (Budget::Open, Age::Fresh, Trust::Earned) => Mode::Advised,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BEST: Seen = Seen {
        declared: true,
        presence: Presence::Reachable,
        been_here: true,
        trust: Trust::Earned,
        budget: Budget::Open,
        age: Age::Fresh,
    };
    const NEW: Seen = Seen { been_here: false, trust: Trust::Unearned, ..BEST };
    const NOT_THERE: [Presence; 4] =
        [Presence::Off, Presence::Absent, Presence::Unreachable, Presence::OverBudget];

    fn every_input(mut check: impl FnMut(Seen)) {
        for declared in [false, true] {
            for presence in NOT_THERE
                .into_iter()
                .chain([Presence::Declared, Presence::Reachable, Presence::Blind])
            {
                for been_here in [false, true] {
                    for trust in [Trust::Unearned, Trust::Earned, Trust::Lost] {
                        for budget in [Budget::Open, Budget::Spent] {
                            for age in [Age::Fresh, Age::Old, Age::Missing] {
                                check(Seen { declared, presence, been_here, trust, budget, age });
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn every_pair_of_neighbours_is_one_step_apart() {
        let shadow = Seen { trust: Trust::Unearned, ..BEST };
        let away = Seen { trust: Trust::Lost, ..BEST };
        let gone = Seen { declared: false, ..NEW };
        let blind = |from| Seen { presence: Presence::Blind, ..from };
        let pairs = [
            (shadow, BEST, Mode::Shadow, Mode::Advised),
            (BEST, away, Mode::Advised, Mode::Away),
            (shadow, away, Mode::Shadow, Mode::Away),
            (BEST, blind(BEST), Mode::Advised, Mode::Blind),
            (shadow, blind(shadow), Mode::Shadow, Mode::Blind),
            (away, blind(away), Mode::Away, Mode::Blind),
            (NEW, gone, Mode::Shadow, Mode::Alone),
            (blind(NEW), Seen { presence: Presence::Absent, ..NEW }, Mode::Blind, Mode::Alone),
            (gone, Seen { been_here: true, ..gone }, Mode::Alone, Mode::Away),
        ];
        for (left, right, left_mode, right_mode) in pairs {
            assert_eq!((mode(left), mode(right)), (left_mode, right_mode));
        }
    }

    #[test]
    fn each_single_loss_ends_the_visit_and_the_reason_makes_no_difference() {
        let losses = |from: Seen| {
            NOT_THERE
                .map(|presence| Seen { presence, ..from })
                .into_iter()
                .chain([
                    Seen { declared: false, ..from },
                    Seen { budget: Budget::Spent, ..from },
                    Seen { age: Age::Old, ..from },
                    Seen { age: Age::Missing, ..from },
                ])
                .collect::<Vec<_>>()
        };
        assert!(losses(BEST).into_iter().all(|seen| mode(seen) == Mode::Away));
        assert!(losses(NEW).into_iter().all(|seen| mode(seen) == Mode::Alone));
        for presence in [Presence::Declared, Presence::Blind] {
            assert_eq!(mode(Seen { presence, ..BEST }), Mode::Blind);
        }
    }

    #[test]
    fn a_house_where_a_model_worked_is_never_alone_again() {
        every_input(|seen| {
            let been = seen.been_here || seen.trust != Trust::Unearned;
            assert!(!(been && mode(seen) == Mode::Alone), "{seen:?}");
            assert!(been || !matches!(mode(seen), Mode::Away | Mode::Advised), "{seen:?}");
            if mode(seen) == Mode::Advised {
                assert_eq!(mode(Seen { declared: false, ..seen }), Mode::Away);
            }
        });
    }
}
