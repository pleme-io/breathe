use super::{Advice, Leaving, Mode, Source};
use crate::{BandConfig, ControlLaw, Proposal};

/// How far above the seat of the present use advice, or what it left, may reserve, in
/// thousandths: 2000 is "at most twice". Size has no theorem here, so this declared
/// limit and the safety gate stand in its place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reach(u64);

impl Reach {
    /// From 1000, which moves nothing, to 100 000.
    #[must_use]
    pub fn from_milli(milli: u64) -> Option<Reach> {
        (1000..=100_000).contains(&milli).then_some(Reach(milli))
    }
}

/// **Advised** — wraps any law and lets it grow earlier: by a demand that an earlier
/// visit left as this workload's default ([`super::Leavings::pick`] chooses it), and by
/// live advice on top of it. Its target is
/// never below the inner law's and never above the larger of the inner target and
/// `reach` times the seat of the present use. Like every law it ends in
/// [`crate::safety_clamp`], so floor and ceiling hold.
///
/// Live advice moves it only in [`Mode::Advised`]; what was left, in every mode but
/// [`Mode::Alone`]. With nothing left it is the inner law bit for bit in the other four.
///
/// The promise is for one decision from the same limit. Over many ticks the two laws
/// stand at different limits, and there the inner law may be the larger one for a while.
#[derive(Debug, Clone, Copy)]
pub struct Advised<L> {
    inner: L,
    mode: Mode,
    left: Option<u64>,
    demand: Option<u64>,
    reach: Reach,
}

#[derive(Clone, Copy)]
struct Tick<'a> {
    working_set: u64,
    current_limit: u64,
    cfg: &'a BandConfig,
}

impl<L: ControlLaw> Advised<L> {
    #[must_use]
    pub fn new(
        inner: L,
        mode: Mode,
        left: Option<&Leaving<u64>>,
        advice: Option<&Advice>,
        reach: Reach,
    ) -> Advised<L> {
        let left = left.filter(|left| left.active()).map(Leaving::value);
        Advised { inner, mode, left, demand: advice.and_then(Advice::demand), reach }
    }

    /// The decision and who made it, for the record.
    #[must_use]
    pub fn told(
        &self,
        working_set: u64,
        current_limit: u64,
        cfg: &BandConfig,
        rate: i64,
    ) -> (Proposal, Source) {
        let inner = self.inner.propose_with_rate(working_set, current_limit, cfg, rate);
        self.layered(inner, self.mode, Tick { working_set, current_limit, cfg })
    }

    /// What the advice would make of this decision if it were trusted: the record a
    /// shadow keeps. Nothing when it would change nothing.
    #[must_use]
    pub fn would(
        &self,
        working_set: u64,
        current_limit: u64,
        cfg: &BandConfig,
        rate: i64,
    ) -> Option<Proposal> {
        let inner = self.inner.propose_with_rate(working_set, current_limit, cfg, rate);
        let tick = Tick { working_set, current_limit, cfg };
        match self.layered(inner, Mode::Advised, tick) {
            (proposal, Source::Advice) => Some(proposal),
            (_, Source::Alone | Source::Left) => None,
        }
    }

    fn layered(&self, inner: Proposal, mode: Mode, tick: Tick) -> (Proposal, Source) {
        let left = self.left.filter(|_| mode != Mode::Alone);
        let demand = self.demand.filter(|_| mode == Mode::Advised);
        [(left, Source::Left), (demand, Source::Advice)].into_iter().fold(
            (inner, Source::Alone),
            |below, (demand, source)| {
                demand
                    .and_then(|demand| self.raised(below.0, demand, tick))
                    .map_or(below, |proposal| (proposal, source))
            },
        )
    }

    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )]
    fn raised(&self, below: Proposal, demand: u64, tick: Tick) -> Option<Proposal> {
        let Tick { working_set, current_limit, cfg } = tick;
        let furthest = u128::from(working_set) * u128::from(self.reach.0) / 1000;
        let demand = demand.min(u64::try_from(furthest).unwrap_or(u64::MAX));
        let held = match below {
            Proposal::Target(target) => target,
            Proposal::Hold => current_limit,
        };
        let seat = (demand as f64 / cfg.setpoint).ceil() as u64;
        let wanted = if demand as f64 / current_limit as f64 > cfg.grow_above {
            seat
        } else {
            seat.min(current_limit)
        };
        (wanted > held).then_some(Proposal::Target(wanted))
    }
}

impl<L: ControlLaw> ControlLaw for Advised<L> {
    fn propose(&self, working_set: u64, current_limit: u64, cfg: &BandConfig) -> Proposal {
        let inner = self.inner.propose(working_set, current_limit, cfg);
        self.layered(inner, self.mode, Tick { working_set, current_limit, cfg }).0
    }

    fn propose_with_rate(
        &self,
        working_set: u64,
        current_limit: u64,
        cfg: &BandConfig,
        rate: i64,
    ) -> Proposal {
        self.told(working_set, current_limit, cfg, rate).0
    }
}

#[cfg(test)]
pub(crate) fn told<L: ControlLaw>(
    inner: L,
    mode: Mode,
    left: Option<u64>,
    demand: u64,
    reach_milli: u64,
) -> Advised<L> {
    let reach = Reach::from_milli(reach_milli).unwrap();
    Advised { inner, mode, left, demand: Some(demand), reach }
}

#[cfg(test)]
mod tests {
    use super::super::leaving::leaving;
    use super::super::{About, Adviser, Claim, Expected, Gain, Kind, Leavings, Question, Said, Seat};
    use super::*;
    use crate::{
        BandLaw, Decision, PercentileBand, PredictiveGrow, ProportionalLaw, SharedBudget,
        decide_with, decide_with_rate, safe_min,
    };

    const QUIET: [Mode; 4] = [Mode::Alone, Mode::Shadow, Mode::Away, Mode::Blind];

    fn cfg() -> BandConfig {
        BandConfig { floor_bytes: 100, ceiling_bytes: 10_000, ..BandConfig::default() }
    }

    fn lands(decision: Decision, limit: u64) -> u64 {
        match decision {
            Decision::Grow { to, .. } | Decision::Shrink { to, .. } => to,
            _ => limit,
        }
    }

    fn grid(mut check: impl FnMut(u64, u64, i64, u64, u64)) {
        for used in [0, 1, 70, 400, 700, 790, 850, 851, 990, 3000, 9000, 20_000] {
            for limit in [100, 101, 500, 1000, 1001, 4000, 9999, 10_000] {
                for rate in [-50, 0, 50] {
                    for demand in [0, 1, 800, 851, 2000, 9000, u64::MAX] {
                        for reach in [1000, 1500, 3000, 100_000] {
                            check(used, limit, rate, demand, reach);
                        }
                    }
                }
            }
        }
    }

    fn holds_over<L: ControlLaw + Copy>(law: L) {
        let c = cfg();
        grid(|used, limit, rate, demand, reach| {
            let both = |law: &dyn Fn(Option<i64>) -> Proposal| (law(None), law(Some(rate)));
            let plain = both(&|rate| match rate {
                None => law.propose(used, limit, &c),
                Some(rate) => law.propose_with_rate(used, limit, &c, rate),
            });
            let seen = |mode, left| {
                let law = told(law, mode, left, demand, reach);
                both(&|rate| match rate {
                    None => law.propose(used, limit, &c),
                    Some(rate) => law.propose_with_rate(used, limit, &c, rate),
                })
            };
            let land = |law: &dyn Fn() -> Decision| lands(law(), limit);
            let without = land(&|| decide_with_rate(&law, used, used, limit, &c, rate));
            let seat = u128::from(safe_min(used, used, &c)) * u128::from(reach) / 1000 + 1;
            for mode in QUIET {
                assert_eq!(seen(mode, None), plain, "{mode:?}");
            }
            for left in [None, Some(0), Some(1100), Some(u64::MAX)] {
                assert_eq!(seen(Mode::Alone, left), plain);
                assert_eq!(seen(Mode::Away, left), seen(Mode::Shadow, left));
                assert_eq!(seen(Mode::Away, left), seen(Mode::Blind, left));
                let silent = Advised { demand: None, ..told(law, Mode::Advised, left, 0, reach) };
                assert_eq!(silent.propose_with_rate(used, limit, &c, rate), seen(Mode::Away, left).1);
                let at = |mode| {
                    let law = told(law, mode, left, demand, reach);
                    land(&|| decide_with_rate(&law, used, used, limit, &c, rate))
                };
                let (away, present) = (at(Mode::Away), at(Mode::Advised));
                assert!(without <= away && away <= present, "{without} {away} {present}");
                assert!(present <= c.ceiling_bytes);
                assert!(u128::from(present) <= u128::from(without).max(seat), "beyond its reach");
            }
        });
    }

    #[test]
    fn over_every_law_advice_only_raises_and_only_when_advised() {
        holds_over(BandLaw);
        holds_over(ProportionalLaw { gain: 1.0 });
        holds_over(PercentileBand);
        holds_over(PredictiveGrow { inner: BandLaw, lookahead_secs: 60.0 });
        holds_over(SharedBudget { inner: BandLaw, available_headroom: 50 });
    }

    #[test]
    fn it_grows_before_the_work_is_there() {
        let law = told(BandLaw, Mode::Advised, None, 1200, 2000);
        assert_eq!(BandLaw.propose(800, 1000, &cfg()), Proposal::Hold);
        assert_eq!(law.propose(800, 1000, &cfg()), Proposal::Target(1500));
        assert_eq!(law.propose_with_rate(800, 1000, &cfg(), 0), Proposal::Target(1500));
    }

    #[test]
    fn inside_the_band_it_does_not_write() {
        assert_eq!(told(BandLaw, Mode::Advised, None, 850, 2000).propose(800, 1000, &cfg()), Proposal::Hold);
        assert_eq!(
            told(BandLaw, Mode::Advised, None, 851, 2000).propose(800, 1000, &cfg()),
            Proposal::Target(1064)
        );
    }

    #[test]
    fn room_made_by_advice_is_not_taken_back_on_the_next_tick() {
        let law = told(BandLaw, Mode::Advised, None, 1200, 2000);
        assert_eq!(BandLaw.propose(800, 1500, &cfg()), Proposal::Target(1350));
        assert_eq!(decide_with(&law, 800, 800, 1500, &cfg()), Decision::Hold);
        assert_eq!(law.propose(800, 3000, &cfg()), BandLaw.propose(800, 3000, &cfg()));
        assert_eq!(law.propose(800, 1600, &cfg()), Proposal::Target(1500));
    }

    #[test]
    fn a_shadow_says_what_it_would_do_and_does_not_do_it() {
        let law = told(BandLaw, Mode::Shadow, None, 1200, 2000);
        assert_eq!(law.would(800, 1000, &cfg(), 0), Some(Proposal::Target(1500)));
        assert_eq!(law.propose(800, 1000, &cfg()), Proposal::Hold);
        assert_eq!(told(BandLaw, Mode::Shadow, None, 1, 2000).would(800, 1000, &cfg(), 0), None);
    }

    #[test]
    fn a_tuned_default_stays_when_the_advice_has_ended() {
        let mut kept = Leavings::new(1, 1).unwrap();
        kept.add(leaving("mornings", 1100, 100));
        let reach = Reach::from_milli(2000).unwrap();
        let at = |mode, kept: &Leavings<u64>| {
            let left = kept.all().first();
            Advised::new(BandLaw, mode, left, None, reach).told(800, 1000, &cfg(), 0)
        };
        assert_eq!(at(Mode::Away, &kept), (Proposal::Target(1375), Source::Left));
        assert_eq!(at(Mode::Advised, &kept), at(Mode::Away, &kept));
        assert_eq!(at(Mode::Alone, &kept), (Proposal::Hold, Source::Alone));
        let harm = Gain { saved: -1, paid: 0, witnesses: 9, lower: None };
        kept.close(0, |_| Seat { used: 1, passed_over: 0, gain: harm });
        assert_eq!(at(Mode::Away, &kept), (Proposal::Hold, Source::Alone));
    }

    #[test]
    fn each_decision_says_who_made_it() {
        let say = |mode, left, demand| {
            told(BandLaw, mode, left, demand, 2000).told(800, 1000, &cfg(), 0)
        };
        assert_eq!(say(Mode::Advised, Some(1100), 1200), (Proposal::Target(1500), Source::Advice));
        assert_eq!(say(Mode::Advised, Some(1200), 1100), (Proposal::Target(1500), Source::Left));
        assert_eq!(say(Mode::Away, Some(1100), 1200), (Proposal::Target(1375), Source::Left));
        assert_eq!(say(Mode::Advised, None, 1), (Proposal::Hold, Source::Alone));
        let shadow = told(BandLaw, Mode::Shadow, Some(1100), 1200, 2000);
        assert_eq!(shadow.would(800, 1000, &cfg(), 0), Some(Proposal::Target(1500)));
        let weaker = told(BandLaw, Mode::Shadow, Some(1200), 1100, 2000);
        assert_eq!(weaker.would(800, 1000, &cfg(), 0), None);
    }

    #[test]
    fn only_advice_about_demand_is_heard() {
        let heard = |question, value| {
            let about = About { question, subject: "web".into() };
            let by = Adviser { kind: Kind::Model, version: "m1".into() };
            let asked =
                Expected { about: about.clone(), advisers: vec![by.clone()], longest_life: 10 };
            let claim = Claim {
                about,
                value,
                sure_milli: 500,
                made: 0,
                until: 10,
                by,
                paid: 0,
                evidence: "e".into(),
            };
            let advice = asked.admit(Some(&claim), 5).unwrap();
            let reach = Reach::from_milli(2000).unwrap();
            Advised::new(BandLaw, Mode::Advised, None, Some(&advice), reach).propose(800, 1000, &cfg())
        };
        assert_eq!(heard(Question::NextDemand, Said::Demand(1200)), Proposal::Target(1500));
        assert_eq!(heard(Question::NextGap, Said::Gap(1200)), Proposal::Hold);
        let nobody = Advised::new(BandLaw, Mode::Advised, None, None, Reach(2000));
        assert_eq!(nobody.propose(800, 1000, &cfg()), Proposal::Hold);
    }

    #[test]
    fn a_reach_outside_its_range_is_refused() {
        let made = |milli| Reach::from_milli(milli).is_some();
        assert_eq!([999, 1000, 100_000, 100_001].map(made), [false, true, true, false]);
    }

    #[test]
    fn the_largest_number_for_ever_stops_at_the_reach_of_the_present_use() {
        let law = told(BandLaw, Mode::Advised, None, u64::MAX, 2000);
        let mut limit = 1000;
        for _ in 0..50 {
            limit = lands(decide_with(&law, 800, 800, limit, &cfg()), limit);
        }
        assert_eq!(limit, 2000);
    }

    #[test]
    fn flapping_advice_stays_between_the_law_and_the_reach() {
        let mut limit = 1000;
        for tick in 0..200 {
            let demand = if tick % 2 == 0 { u64::MAX } else { 0 };
            let law = told(BandLaw, Mode::Advised, None, demand, 2000);
            limit = lands(decide_with(&law, 800, 800, limit, &cfg()), limit);
            assert!((1000..=2000).contains(&limit));
        }
    }

    #[test]
    fn ten_places_misled_by_one_source_stay_inside_the_shared_room() {
        let (mut limits, room) = ([1000_u64; 10], 1500);
        for _ in 0..20 {
            for place in 0..limits.len() {
                let taken = limits.iter().sum::<u64>() - 10_000;
                let law = SharedBudget {
                    inner: told(BandLaw, Mode::Advised, None, u64::MAX, 3000),
                    available_headroom: room - taken,
                };
                limits[place] = lands(decide_with(&law, 800, 800, limits[place], &cfg()), limits[place]);
            }
        }
        assert_eq!(limits.iter().sum::<u64>(), 11_500);
    }

    #[test]
    fn over_many_ticks_the_plain_law_may_stand_higher_for_a_while() {
        let advised = told(BandLaw, Mode::Advised, None, 900, 2000);
        let next = |law: &dyn Fn(u64) -> Decision, limit| lands(law(limit), limit);
        let with = next(&|l| decide_with(&advised, 840, 840, l, &cfg()), 1000);
        let without = next(&|l| decide_with(&BandLaw, 840, 840, l, &cfg()), 1000);
        assert_eq!((with, without), (1125, 1000));
        let with = next(&|l| decide_with(&advised, 900, 900, l, &cfg()), with);
        let without = next(&|l| decide_with(&BandLaw, 900, 900, l, &cfg()), without);
        assert_eq!((with, without), (1125, 1250));
    }
}
