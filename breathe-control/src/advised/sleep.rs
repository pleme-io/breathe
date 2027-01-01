use super::{Mode, Source};

/// The declared worst case against a perfect oracle, in thousandths: 3000 is "never
/// more than 3 times". 2000 is the algorithm alone; nothing below it can be promised.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Worst(u64);

impl Worst {
    pub const ALONE: Worst = Worst(2000);
    const LARGEST: u64 = 1_000_000;

    #[must_use]
    pub const fn from_milli(milli: u64) -> Option<Worst> {
        if milli < Self::ALONE.0 || milli > Self::LARGEST { None } else { Some(Worst(milli)) }
    }

    #[must_use]
    pub fn milli(self) -> u64 {
        self.0
    }

    /// The only way to a [`Weight`]: `worst = 1 + 1/w`, so `w = 1 / (worst - 1)`.
    #[must_use]
    pub fn weight(self) -> Weight {
        Weight { inverse_milli: self.0 - 1000 }
    }
}

/// `w` in `(0, 1]`, kept as the exact fraction `1000 / inverse_milli`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Weight {
    inverse_milli: u64,
}

impl Weight {
    pub const ALONE: Weight = Weight { inverse_milli: 1000 };

    /// `1/w` in thousandths.
    #[must_use]
    pub fn inverse_milli(self) -> u64 {
        self.inverse_milli
    }
}

/// On which side of the break-even time a gap lies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Long,
    Short,
}

impl Side {
    #[must_use]
    pub fn of(gap: u64, break_even: u64) -> Side {
        if gap >= break_even { Side::Long } else { Side::Short }
    }
}

fn whole(value: u128) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}

/// After how many idle ticks to sleep: `floor(w*b)` when the gap is said to be long,
/// `floor(b/w)` when short, `b` when nobody says anything.
///
/// Right advice "short" never saves: below `b` the rule alone is already the best. It
/// pays only where it is wrong by little, and costs most where it is wrong by much. A
/// caller that drops it (`said.filter(|s| *s == Side::Long)`) keeps both bounds.
#[must_use]
pub fn sleep_after(break_even: u64, weight: Weight, said: Option<Side>) -> u64 {
    let b = u128::from(break_even);
    let inverse = u128::from(weight.inverse_milli);
    match said {
        None => break_even,
        Some(Side::Long) => whole(b * 1000 / inverse),
        Some(Side::Short) => whole(b * inverse / 1000),
    }
}

/// The sleep question of one workload: what a cold start is worth in ticks awake, and
/// the declared worst case. Every moment it chooses, whoever moved it, lies inside
/// `floor(w*b) ..= floor(b/w)` of that worst case, and this alone gives the bound
/// `1 + 1/w`, also when advice comes late or changes during the gap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rule {
    pub break_even: u64,
    pub worst: Worst,
}

/// When to sleep, and what decided it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Choice {
    pub after: u64,
    pub from: Source,
}

impl Rule {
    #[must_use]
    pub fn earliest(&self) -> u64 {
        sleep_after(self.break_even, self.worst.weight(), Some(Side::Long))
    }

    #[must_use]
    pub fn latest(&self) -> u64 {
        sleep_after(self.break_even, self.worst.weight(), Some(Side::Short))
    }

    /// The nearest moment inside the limits.
    #[must_use]
    pub fn within(&self, after: u64) -> u64 {
        after.clamp(self.earliest(), self.latest())
    }

    /// Chooses from three layers. `alone` is what defaults and history say, mostly
    /// `break_even`; `left` is a number an earlier visit tuned, heard in every mode but
    /// [`Mode::Alone`]; `said` is live advice, heard only in [`Mode::Advised`] and only
    /// as far as `trust` goes. Advice "long" never makes it sleep later, "short" never
    /// earlier.
    #[must_use]
    pub fn choose(
        &self,
        mode: Mode,
        alone: u64,
        left: Option<u64>,
        trust: Weight,
        said: Option<Side>,
    ) -> Choice {
        let base = match (mode, left) {
            (Mode::Alone, _) | (_, None) => {
                Choice { after: self.within(alone), from: Source::Alone }
            }
            (_, Some(left)) => Choice { after: self.within(left), from: Source::Left },
        };
        let (Mode::Advised, Some(side)) = (mode, said) else {
            return base;
        };
        let asked = self.within(sleep_after(self.break_even, trust, said));
        let after = match side {
            Side::Long => base.after.min(asked),
            Side::Short => base.after.max(asked),
        };
        if after == base.after { base } else { Choice { after, from: Source::Advice } }
    }
}

/// The cost of a gap, in ticks awake. Work that comes at or before `after` finds the
/// machine awake and costs the gap; later work costs the time awake and one cold
/// start, worth `break_even` ticks.
#[must_use]
pub fn cost(gap: u64, break_even: u64, after: u64) -> u128 {
    if gap <= after {
        u128::from(gap)
    } else {
        u128::from(after) + u128::from(break_even)
    }
}

/// The cost of an oracle that knows the gap.
#[must_use]
pub fn best_cost(gap: u64, break_even: u64) -> u128 {
    u128::from(gap.min(break_even))
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORST: [u64; 10] = [2000, 2001, 2250, 2500, 2999, 3000, 3333, 4000, 11_000, 1_000_000];

    fn within_right(cost: u128, best: u128, weight: Weight) -> bool {
        let inverse = u128::from(weight.inverse_milli());
        cost * inverse <= (inverse + 1000) * best
    }

    fn within_always(cost: u128, best: u128, weight: Weight) -> bool {
        cost * 1000 <= (1000 + u128::from(weight.inverse_milli())) * best
    }

    #[test]
    fn the_bounds_hold_for_all_gaps_and_all_advice() {
        for worst in WORST {
            let weight = Worst::from_milli(worst).unwrap().weight();
            for b in 0..=60 {
                let long = sleep_after(b, weight, Some(Side::Short));
                for gap in 0..=long.min(70_000) + 2 {
                    let best = best_cost(gap, b);
                    for said in [Side::Long, Side::Short] {
                        let paid = cost(gap, b, sleep_after(b, weight, Some(said)));
                        let at = (worst, b, gap, said);
                        assert!(within_always(paid, best, weight), "{at:?}");
                        if said == Side::of(gap, b) {
                            assert!(within_right(paid, best, weight), "{at:?}");
                        }
                    }
                    assert!(cost(gap, b, sleep_after(b, weight, None)) <= 2 * best);
                }
            }
        }
    }

    #[test]
    fn any_moment_between_the_two_sleeps_keeps_the_worst_case() {
        for worst in WORST {
            let weight = Worst::from_milli(worst).unwrap().weight();
            for b in 0..=30 {
                let first = sleep_after(b, weight, Some(Side::Long));
                let last = sleep_after(b, weight, Some(Side::Short)).min(400);
                for after in first..=last {
                    for gap in 0..=last + 2 {
                        let paid = cost(gap, b, after);
                        assert!(within_always(paid, best_cost(gap, b), weight));
                    }
                }
            }
        }
    }

    #[test]
    fn outside_the_two_sleeps_the_worst_case_breaks() {
        let weight = Worst::from_milli(3000).unwrap().weight();
        assert!(!within_always(cost(49, 100, 48), best_cost(49, 100), weight));
        assert!(!within_always(cost(202, 100, 201), best_cost(202, 100), weight));
    }

    #[test]
    fn right_advice_short_never_saves_and_dropping_it_keeps_both_bounds() {
        for worst in WORST {
            let weight = Worst::from_milli(worst).unwrap().weight();
            for gap in 0..200 {
                let alone = cost(gap, 60, 60);
                if gap < 60 {
                    assert_eq!(cost(gap, 60, sleep_after(60, weight, Some(Side::Short))), alone);
                    assert!(within_right(alone, best_cost(gap, 60), weight));
                }
                assert!(within_always(alone, best_cost(gap, 60), weight));
            }
        }
    }

    #[test]
    fn the_bounds_are_reached() {
        let weight = Worst::from_milli(3000).unwrap().weight();
        assert_eq!(cost(1000, 100, sleep_after(100, weight, Some(Side::Long))), 150);
        assert_eq!(cost(1000, 100, sleep_after(100, weight, Some(Side::Short))), 300);
        assert_eq!(cost(51, 100, sleep_after(100, weight, Some(Side::Long))), 150);
        assert_eq!(cost(1000, 100, sleep_after(100, weight, None)), 200);
    }

    #[test]
    fn the_numbers_of_the_rule() {
        let weight = Worst::from_milli(3000).unwrap().weight();
        let after = |said| sleep_after(300, weight, said);
        assert_eq!((after(Some(Side::Long)), after(None), after(Some(Side::Short))), (150, 300, 600));
        for said in [None, Some(Side::Long), Some(Side::Short)] {
            assert_eq!(sleep_after(300, Weight::ALONE, said), 300);
        }
        assert_eq!(Side::of(299, 300), Side::Short);
        assert_eq!(Side::of(300, 300), Side::Long);
    }

    #[test]
    fn a_worst_case_outside_the_provable_range_is_refused() {
        let made = |milli| Worst::from_milli(milli).map(Worst::milli);
        assert_eq!(made(1999), None);
        assert_eq!(made(2000), Some(2000));
        assert_eq!(made(1_000_000), Some(1_000_000));
        assert_eq!(made(1_000_001), None);
        assert_eq!(Worst::ALONE.weight(), Weight::ALONE);
    }

    #[test]
    fn the_largest_numbers_do_not_overflow() {
        for worst in WORST {
            let weight = Worst::from_milli(worst).unwrap().weight();
            for b in [u64::MAX, u64::MAX - 1, u64::MAX / 2] {
                for gap in [0, 1, b / 2, b - 1, b, u64::MAX] {
                    for said in [Side::Long, Side::Short] {
                        let paid = cost(gap, b, sleep_after(b, weight, Some(said)));
                        assert!(within_always(paid, best_cost(gap, b), weight));
                    }
                }
            }
        }
    }

    fn rule(worst: u64, break_even: u64) -> Rule {
        Rule { break_even, worst: Worst::from_milli(worst).unwrap() }
    }

    fn noise(at: u64, seed: u64) -> u64 {
        (at ^ seed).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 32
    }

    #[test]
    fn flapping_and_late_advice_keep_the_worst_case() {
        for worst in [2000, 2500, 3000, 5000] {
            for b in [1_u64, 7, 40] {
                let rule = rule(worst, b);
                for seed in 0..200 {
                    let left = (seed % 3 == 0).then(|| noise(seed, 1) % 100);
                    let after = (0..=rule.latest())
                        .find(|&idle| {
                            let said = match noise(idle, seed) % 3 {
                                0 => Some(Side::Long),
                                1 => Some(Side::Short),
                                _ => None,
                            };
                            let trust = rule.worst.weight();
                            idle >= rule.choose(Mode::Advised, b, left, trust, said).after
                        })
                        .unwrap();
                    for gap in 0..=after + 2 {
                        let (paid, best) = (cost(gap, b, after), best_cost(gap, b));
                        assert!(within_always(paid, best, rule.worst.weight()));
                    }
                }
            }
        }
    }

    const MODES: [Mode; 5] = [Mode::Alone, Mode::Shadow, Mode::Advised, Mode::Away, Mode::Blind];
    const SAID: [Option<Side>; 3] = [None, Some(Side::Long), Some(Side::Short)];

    #[test]
    fn whoever_decides_the_bounds_hold() {
        for worst in [2000, 2500, 3000, 5000] {
            let rule = rule(worst, 40);
            for trusted in [2000, 2500, 1_000_000] {
                let trust = Worst::from_milli(trusted).unwrap().weight();
                for left in [None, Some(0), Some(33), Some(40), Some(90), Some(u64::MAX)] {
                    for alone in [0, 40, u64::MAX] {
                        for mode in MODES {
                            for said in SAID {
                                let after = rule.choose(mode, alone, left, trust, said).after;
                                for gap in 0..rule.latest() + 2 {
                                    let (paid, best) = (cost(gap, 40, after), best_cost(gap, 40));
                                    assert!(within_always(paid, best, rule.worst.weight()));
                                    let right = said == Some(Side::of(gap, 40));
                                    if mode == Mode::Advised && right && trusted == worst {
                                        assert!(within_right(paid, best, trust));
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_model_that_goes_leaves_what_it_left_and_nothing_left_is_alone() {
        let rule = rule(3000, 300);
        let trust = rule.worst.weight();
        for alone in [300, 200, 450] {
            for said in SAID {
                let choose = |mode, left| rule.choose(mode, alone, left, trust, said);
                for mode in [Mode::Alone, Mode::Shadow, Mode::Away, Mode::Blind] {
                    assert_eq!(choose(mode, None), Choice { after: alone, from: Source::Alone });
                }
                assert_eq!(choose(Mode::Alone, Some(170)), choose(Mode::Alone, None));
                for mode in [Mode::Shadow, Mode::Away, Mode::Blind] {
                    let left = Choice { after: 170, from: Source::Left };
                    assert_eq!(choose(mode, Some(170)), left);
                    assert_eq!(rule.choose(Mode::Advised, alone, Some(170), trust, None), left);
                }
            }
        }
    }

    #[test]
    fn each_choice_says_who_made_it() {
        let rule = rule(3000, 300);
        let full = rule.worst.weight();
        let some = Worst::from_milli(2250).unwrap().weight();
        let choose = |left, trust, said| {
            let choice = rule.choose(Mode::Advised, 300, left, trust, Some(said));
            (choice.after, choice.from)
        };
        assert_eq!(choose(None, full, Side::Long), (150, Source::Advice));
        assert_eq!(choose(None, full, Side::Short), (600, Source::Advice));
        assert_eq!(choose(None, Weight::ALONE, Side::Long), (300, Source::Alone));
        assert_eq!(choose(Some(170), full, Side::Long), (150, Source::Advice));
        assert_eq!(choose(Some(170), some, Side::Long), (170, Source::Left));
        assert_eq!(choose(Some(170), some, Side::Short), (375, Source::Advice));
        assert_eq!(choose(Some(500), some, Side::Short), (500, Source::Left));
        assert_eq!(choose(Some(7), full, Side::Long), (150, Source::Left));
    }
}
