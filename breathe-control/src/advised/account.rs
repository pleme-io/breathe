use super::{Facts, Leavings, Mode, Rule, Seat, Side, Trust, Weight, Worst, Worth, cost, sleep_after};

/// One recorded gap with what was known and said about it. Advice that was refused or
/// came to nothing has no `said` and still has its price.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Turn {
    pub gap: u64,
    /// When defaults and history alone would have slept.
    pub alone: u64,
    /// What the guards of the leavings were given.
    pub facts: Facts,
    pub said: Option<Side>,
    /// How many ticks into the gap the advice was there.
    pub told_at: u64,
    /// Billionths of the currency.
    pub paid: u64,
    pub evidence: String,
    /// The cost that was measured, when this work was picked to run as alone.
    pub practised: Option<u64>,
}

/// Whether piece of work number `n` runs as alone, to keep the floor practised: a fixed
/// share, scattered so that it does not beat in time with the work (`SplitMix64`).
#[must_use]
pub fn practised(n: u64, share_milli: u32) -> bool {
    let mut z = n.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    (z ^ (z >> 31)) % 1000 < u64::from(share_milli)
}

/// What one decision saved against the same decision one layer below.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sample {
    /// Billionths of the currency; below zero when it did harm.
    pub saved: i128,
    pub paid: u64,
    /// Samples with the same evidence are one witness, however many there are.
    pub evidence: String,
}

/// The gain of one window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct Gain {
    pub saved: i128,
    pub paid: i128,
    /// How many independent witnesses the lower bound rests on.
    pub witnesses: usize,
    /// `saved - paid` with luck taken out; nothing where that cannot be said.
    pub lower: Option<i128>,
}

impl Gain {
    /// A gain read back from where it was stored. New ones come from [`gain`] only.
    #[must_use]
    pub fn recorded(saved: i128, paid: i128, witnesses: usize, lower: Option<i128>) -> Gain {
        Gain { saved, paid, witnesses, lower }
    }

    #[must_use]
    pub fn net(&self) -> i128 {
        self.saved - self.paid
    }

    /// Above price and luck.
    #[must_use]
    pub fn proven(&self) -> bool {
        self.lower.is_some_and(|lower| lower > 0)
    }
}

/// What one gap costs on each of the three lines, in ticks awake.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Played {
    pub alone: u128,
    pub away: u128,
    pub present: u128,
}

/// Plays one recorded gap three times: with defaults only, with the leaving that
/// decided there, and with the advice on top at this trust. Exact where acting does not
/// change when the next work comes.
#[must_use]
pub fn replay(rule: Rule, turn: &Turn, left: Option<u64>, trust: Weight) -> Played {
    let choose = |mode, said| rule.choose(mode, turn.alone, left, trust, said).after;
    let away = choose(Mode::Away, None);
    let present = if turn.told_at > away {
        away
    } else {
        choose(Mode::Advised, turn.said).max(turn.told_at)
    };
    let costs = |after| cost(turn.gap, rule.break_even, after);
    Played { alone: costs(choose(Mode::Alone, None)), away: costs(away), present: costs(present) }
}

/// The width of the range in which one saving can lie, in ticks, when the moment of
/// sleep moves from somewhere in `from` to somewhere in `to` (first, last).
#[must_use]
pub fn saving_range(break_even: u64, from: (u64, u64), to: (u64, u64)) -> u128 {
    let most = break_even.max(from.1.saturating_sub(to.0));
    let least = break_even.max(to.1.saturating_sub(from.0));
    u128::from(most) + u128::from(least)
}

/// Halvings of chance to spread over `tries` looks: the smallest `n` with `2^n >= tries`.
fn halvings(tries: u32) -> u32 {
    tries.max(1).next_power_of_two().ilog2()
}

/// `ln 2` in millionths, rounded up.
const LN_2: i128 = 693_148;

/// Adds the samples up. The lower bound is the empirical Bernstein bound (Maurer and
/// Pontil 2009) on the savings of `witnesses` independent groups, each group being all
/// samples with one evidence; the price is known and is subtracted whole. It is above
/// the true gain with a chance of at most 1 in `2^luck_bits` over all `tries` looks at
/// the same window, **if** the groups are independent and alike. Whole numbers only,
/// each rounding against the gain, so that every language finds the same bound.
#[must_use]
pub fn gain(samples: &[Sample], range: u128, luck_bits: u32, tries: u32) -> Gain {
    let saved = samples.iter().map(|s| s.saved).fold(0, i128::saturating_add);
    let paid = samples.iter().map(|s| i128::from(s.paid)).sum();
    let mut groups = std::collections::BTreeMap::<&str, (i128, i128)>::new();
    for sample in samples {
        let group = groups.entry(&sample.evidence).or_default();
        *group = (group.0.saturating_add(sample.saved), group.1 + 1);
    }
    let lower = slack(groups.values(), range, luck_bits, tries)
        .and_then(|slack| saved.checked_sub(slack)?.checked_sub(paid));
    Gain { saved, paid, witnesses: groups.len(), lower }
}

fn root_up(square: u128) -> u128 {
    let root = square.isqrt();
    root + u128::from(root * root < square)
}

fn slack<'a>(
    groups: impl ExactSizeIterator<Item = &'a (i128, i128)> + Clone,
    range: u128,
    luck_bits: u32,
    tries: u32,
) -> Option<i128> {
    const MILLION: i128 = 1_000_000;
    let up = |value: i128, by: i128| value.checked_add(by - 1).map(|sum| sum / by);
    let count = i128::try_from(groups.len()).ok()?;
    if count < 2 {
        return None;
    }
    let largest = groups.clone().map(|group| group.1).max()?;
    let (mut sum, mut squares) = (0_i128, 0_i128);
    for (saved, _) in groups {
        sum = sum.checked_add(*saved)?;
        squares = squares.checked_add(saved.checked_mul(*saved)?)?;
    }
    let log = LN_2 * i128::from(luck_bits + 1 + halvings(tries));
    let scatter = count.checked_mul(squares)?.checked_sub(sum.checked_mul(sum)?)?;
    let square = up(up(scatter, count - 1)?.checked_mul(2 * log)?, MILLION)?.unsigned_abs();
    let root = i128::try_from(root_up(square)).ok()?;
    let width = i128::try_from(range).ok()?.checked_mul(largest)?;
    let edge = width.checked_mul(7 * log)?.checked_mul(count)?;
    root.checked_add(up(edge, 3 * (count - 1) * MILLION)?)
}

/// What is declared about a use. Nobody declares a weight.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Policy {
    /// Never worse than this against a perfect oracle, at full trust.
    pub worst: Worst,
    /// Steps from no trust to full trust.
    pub rungs: u32,
    /// The accepted chance that luck alone passes a window: 1 in `2^luck_bits`.
    pub luck_bits: u32,
    /// Windows without asking after a use did not pay; doubles each time in a row.
    pub away: u32,
    pub longest_away: u32,
    /// How many paid windows in a row may prove nothing before the visit ends. Without
    /// it a use that is never proven would stay in the shadow for ever, and cost.
    pub patience: u32,
    /// The share of work, in thousandths, that runs as alone.
    pub practice_milli: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stand {
    /// Scored and not yet proven, for so many paid windows in a row.
    Shadow { unproven: u32 },
    Earned { rung: u32 },
    Away { windows: u32 },
}

impl Stand {
    pub const SHADOW: Stand = Stand::Shadow { unproven: 0 };
}

/// The account of one use of one adviser.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Account {
    policy: Policy,
    stand: Stand,
    next_away: u32,
}

/// What the work of a window cost on each line, in billionths: with defaults only, with
/// what was left, and as it was lived, with the calls apart. Work that was practised is
/// in none of the three: it is the `floor`, measured and scaled to the same amount.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Lines {
    pub alone: i128,
    pub away: i128,
    pub present: i128,
    pub paid: i128,
    pub floor: Option<i128>,
}

impl Lines {
    /// What the visit was worth in this window, its price taken off.
    #[must_use]
    pub fn visit(&self) -> i128 {
        self.away - self.present - self.paid
    }

    /// What earlier visits are still worth: the number that should grow. Below zero
    /// what was left hurts.
    #[must_use]
    pub fn inheritance(&self) -> i128 {
        self.alone - self.away
    }
}

/// What a window said of one leaving.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Judged {
    pub name: String,
    pub gain: Gain,
    pub worth: Worth,
}

/// What closing a window did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Closed {
    pub before: Stand,
    pub after: Stand,
    pub lines: Lines,
    /// The gain of advice over what was left, at the trust that decided; nothing for a
    /// window that was not judged.
    pub visit: Option<Gain>,
    /// Each leaving against defaults, also those set aside, in the order they stand now.
    pub leavings: Vec<Judged>,
    /// One that held just stopped: a reason to ask for a visit.
    pub invite: bool,
}

impl Account {
    #[must_use]
    pub fn new(policy: Policy) -> Option<Account> {
        let sound = policy.rungs > 0
            && (1..=64).contains(&policy.luck_bits)
            && 0 < policy.away
            && policy.away <= policy.longest_away
            && policy.patience > 0
            && policy.practice_milli <= 1000;
        sound.then_some(Account { policy, stand: Stand::SHADOW, next_away: policy.away })
    }

    #[must_use]
    pub fn stand(&self) -> Stand {
        self.stand
    }

    #[must_use]
    pub fn trust(&self) -> Trust {
        match self.stand {
            Stand::Shadow { .. } => Trust::Unearned,
            Stand::Earned { .. } => Trust::Earned,
            Stand::Away { .. } => Trust::Lost,
        }
    }

    /// How far advice may go now, as a worst case: 2 without trust, the declared one at
    /// the top rung.
    #[must_use]
    pub fn allowed(&self) -> Worst {
        match self.stand {
            Stand::Earned { rung } => self.allowed_at(rung),
            Stand::Shadow { .. } | Stand::Away { .. } => Worst::ALONE,
        }
    }

    fn allowed_at(&self, rung: u32) -> Worst {
        let room = self.policy.worst.milli() - Worst::ALONE.milli();
        let part = room * u64::from(rung.min(self.policy.rungs)) / u64::from(self.policy.rungs);
        Worst::from_milli(Worst::ALONE.milli() + part).unwrap_or(Worst::ALONE)
    }

    /// Closes a window of the sleep question at `now`: judges each leaving against
    /// defaults, and the advice against what was left. The window is played with the
    /// leavings as they stood when it began.
    pub fn close(
        &mut self,
        turns: &[Turn],
        break_even: u64,
        nano_per_tick: u64,
        leavings: &mut Leavings<u64>,
        now: u64,
    ) -> Closed {
        let Policy { luck_bits, rungs, worst, .. } = self.policy;
        let rule = Rule { break_even, worst };
        let nano = |ticks: u128| {
            i128::try_from(ticks.saturating_mul(u128::from(nano_per_tick))).unwrap_or(i128::MAX)
        };
        let wide = |from, to| {
            saving_range(break_even, from, to).saturating_mul(u128::from(nano_per_tick))
        };
        let picks: Vec<Served> = turns
            .iter()
            .filter(|turn| turn.practised.is_none())
            .map(|turn| {
                let picked = leavings.pick(&turn.facts);
                Served {
                    turn,
                    by: picked.leaving.map(|one| (one.tag().name.clone(), one.value())),
                    passed_over: picked.passed_over.iter().map(ToString::to_string).collect(),
                }
            })
            .collect();
        let played = |trust: Weight| {
            picks.iter().map(move |served| {
                (served.turn, replay(rule, served.turn, served.left(), trust))
            })
        };

        let earned = matches!(self.stand, Stand::Earned { .. });
        let mut lines = Lines {
            paid: turns.iter().map(|turn| i128::from(turn.paid)).sum(),
            floor: floor(turns, picks.len(), nano),
            ..Lines::default()
        };
        for (_, played) in played(self.allowed().weight()) {
            let present = if earned { played.present } else { played.away };
            lines.alone = lines.alone.saturating_add(nano(played.alone));
            lines.away = lines.away.saturating_add(nano(played.away));
            lines.present = lines.present.saturating_add(nano(present));
        }

        let invite = leavings.close(now, |one| {
            let name = one.tag().name.as_str();
            let held = rule.within(one.value());
            let served: Vec<&Turn> = picks
                .iter()
                .map(|served| served.turn)
                .filter(|turn| one.applies(&turn.facts))
                .collect();
            let samples: Vec<Sample> = served
                .iter()
                .enumerate()
                .map(|(i, turn)| {
                    let played = replay(rule, turn, Some(held), Weight::ALONE);
                    Sample {
                        saved: nano(played.alone) - nano(played.away),
                        paid: 0,
                        evidence: i.to_string(),
                    }
                })
                .collect();
            let from = span(served.iter().map(|turn| rule.within(turn.alone)), break_even);
            let count = |is: &dyn Fn(&Served) -> bool| {
                picks.iter().filter(|served| is(served)).count() as u64
            };
            Seat {
                used: count(&|served| served.by.as_ref().is_some_and(|by| by.0 == name)),
                passed_over: count(&|served| served.passed_over.iter().any(|one| one == name)),
                gain: gain(&samples, wide(from, (held, held)), luck_bits, 1),
            }
        });

        let base = span(
            picks.iter().map(|served| rule.within(served.left().unwrap_or(served.turn.alone))),
            break_even,
        );
        let asked = picks.iter().any(|served| served.turn.said.is_some() || served.turn.paid > 0);
        let (before, visit) = self.step(asked, invite, |allowed| {
            let trust = allowed.weight();
            let samples: Vec<Sample> = played(trust)
                .map(|(turn, played)| Sample {
                    saved: nano(played.away) - nano(played.present),
                    paid: turn.paid,
                    evidence: turn.evidence.clone(),
                })
                .collect();
            let to = (
                base.0.min(sleep_after(break_even, trust, Some(Side::Long))),
                base.1.max(sleep_after(break_even, trust, Some(Side::Short))),
            );
            gain(&samples, wide(base, to), luck_bits, rungs)
        });
        let leavings = leavings
            .all()
            .iter()
            .map(|one| Judged {
                name: one.tag().name.clone(),
                gain: *one.gains().1,
                worth: one.worth(),
            })
            .collect();
        Closed { before, after: self.stand, lines, visit, leavings, invite }
    }

    /// One window of any question that can be played again at a given worst case, with
    /// the gain of advice over what was left. Answers the stand before, and the gain
    /// that decided.
    ///
    /// Up is slow and needs proof: one rung, when the next one pays beyond luck and
    /// pays more than this one. Down is fast and needs none: a window without gain ends
    /// the visit, a gain that luck could explain halves the rung. `invite` shortens the
    /// time away.
    pub fn step(
        &mut self,
        asked: bool,
        invite: bool,
        at: impl Fn(Worst) -> Gain,
    ) -> (Stand, Option<Gain>) {
        let before = self.stand;
        let mut judged = None;
        self.stand = match before {
            Stand::Away { windows } if windows > 1 && !invite => {
                Stand::Away { windows: windows - 1 }
            }
            Stand::Away { .. } => Stand::SHADOW,
            stand if !asked => stand,
            Stand::Shadow { unproven } => {
                let all: Vec<Gain> =
                    (1..=self.policy.rungs).map(|rung| at(self.allowed_at(rung))).collect();
                let first = (1..).zip(&all).find(|(_, gain)| gain.proven());
                judged = first.map(|(_, gain)| *gain).or(all.last().copied());
                match first {
                    Some((rung, _)) => Stand::Earned { rung },
                    None if all.iter().any(|gain| gain.net() > 0) => {
                        let paid = all.iter().any(|gain| gain.paid > 0);
                        match unproven + u32::from(paid) {
                            unproven if unproven >= self.policy.patience => self.leave(),
                            unproven => Stand::Shadow { unproven },
                        }
                    }
                    None => self.leave(),
                }
            }
            Stand::Earned { rung } => {
                let now = at(self.allowed_at(rung));
                judged = Some(now);
                if now.net() <= 0 {
                    self.leave()
                } else if !now.proven() {
                    if rung > 1 { Stand::Earned { rung: rung / 2 } } else { Stand::SHADOW }
                } else {
                    self.next_away = self.policy.away;
                    let next = at(self.allowed_at(rung + 1));
                    if next.proven() && next.net() > now.net() {
                        Stand::Earned { rung: rung + 1 }
                    } else {
                        before
                    }
                }
            }
        };
        (before, judged)
    }

    fn leave(&mut self) -> Stand {
        let windows = self.next_away;
        self.next_away = windows.saturating_mul(2).min(self.policy.longest_away);
        Stand::Away { windows }
    }
}

struct Served<'a> {
    turn: &'a Turn,
    by: Option<(String, u64)>,
    passed_over: Vec<String>,
}

impl Served<'_> {
    fn left(&self) -> Option<u64> {
        self.by.as_ref().map(|by| by.1)
    }
}

fn span(moments: impl Iterator<Item = u64> + Clone, other: u64) -> (u64, u64) {
    (moments.clone().min().unwrap_or(other), moments.max().unwrap_or(other))
}

/// The measured cost of the practised work, scaled to `others` pieces.
fn floor(turns: &[Turn], others: usize, nano: impl Fn(u128) -> i128) -> Option<i128> {
    let lived: Vec<u64> = turns.iter().filter_map(|turn| turn.practised).collect();
    let count = i128::try_from(lived.len()).ok().filter(|count| *count > 0)?;
    let sum = nano(lived.iter().copied().map(u128::from).sum());
    Some(sum.saturating_mul(i128::try_from(others).ok()?) / count)
}

#[cfg(test)]
mod tests {
    use super::super::leaving::leaving;
    use super::super::{Sign, When, best_cost};
    use super::*;

    const B: u64 = 300;
    const POLICY: Policy = Policy {
        worst: match Worst::from_milli(3000) {
            Some(worst) => worst,
            None => Worst::ALONE,
        },
        rungs: 4,
        luck_bits: 5,
        away: 2,
        longest_away: 8,
        patience: 3,
        practice_milli: 50,
    };

    fn flipped(side: Side) -> Side {
        if side == Side::Long { Side::Short } else { Side::Long }
    }

    fn plain(gap: u64) -> Turn {
        Turn {
            gap,
            alone: B,
            facts: Facts::new(),
            said: None,
            told_at: 0,
            paid: 0,
            evidence: "e".into(),
            practised: None,
        }
    }

    fn none() -> Leavings<u64> {
        Leavings::new(3, 1).unwrap()
    }

    fn left(value: u64, saved: i128) -> Leavings<u64> {
        let mut kept = none();
        kept.add(leaving("tuned", value, saved));
        kept
    }

    fn turns(count: u64, paid: u64, says: impl Fn(u64, Side) -> Option<Side>) -> Vec<Turn> {
        (0..count)
            .map(|i| {
                let gap = if i % 2 == 0 { 30 + i % 7 } else { 2000 + i % 11 };
                Turn {
                    said: says(i, Side::of(gap, B)),
                    paid,
                    evidence: format!("e{i}"),
                    ..plain(gap)
                }
            })
            .collect()
    }

    fn right(count: u64, paid: u64) -> Vec<Turn> {
        turns(count, paid, |_, right| Some(right))
    }

    fn wrong(count: u64) -> Vec<Turn> {
        turns(count, 0, |_, right| Some(flipped(right)))
    }

    fn silent(count: u64) -> Vec<Turn> {
        turns(count, 0, |_, _| None)
    }

    fn run(account: &mut Account, windows: u32, turns: &[Turn]) -> Vec<Stand> {
        (0..windows).map(|_| account.close(turns, B, 1, &mut none(), 0).after).collect()
    }

    #[test]
    fn a_right_friend_rises_one_rung_a_window_and_stays_under_the_declared_worst() {
        let mut account = Account::new(POLICY).unwrap();
        assert_eq!((account.trust(), account.allowed()), (Trust::Unearned, Worst::ALONE));
        let rung = |rung| Stand::Earned { rung };
        assert_eq!(
            run(&mut account, 5, &right(400, 0)),
            [rung(1), rung(2), rung(3), rung(4), rung(4)]
        );
        assert_eq!((account.trust(), account.allowed()), (Trust::Earned, POLICY.worst));
    }

    #[test]
    fn trust_gained_over_four_windows_is_lost_in_one() {
        let mut account = Account::new(POLICY).unwrap();
        run(&mut account, 4, &right(400, 0));
        let closed = account.close(&wrong(400), B, 1, &mut none(), 0);
        assert_eq!(closed.before, Stand::Earned { rung: 4 });
        assert_eq!(closed.after, Stand::Away { windows: 2 });
        assert!(closed.visit.unwrap().net() < 0 && closed.lines.visit() < 0);
        assert_eq!((account.trust(), account.allowed()), (Trust::Lost, Worst::ALONE));
    }

    #[test]
    fn a_use_that_does_not_pay_stays_away_longer_each_time_and_looks_again() {
        let mut account = Account::new(POLICY).unwrap();
        let mut times = vec![];
        for _ in 0..40 {
            let closed = account.close(&wrong(400), B, 1, &mut none(), 0);
            if let (Stand::SHADOW, Stand::Away { windows }) = (closed.before, closed.after) {
                times.push(windows);
            }
            assert_eq!(account.allowed(), Worst::ALONE);
            assert_eq!(closed.lines.visit(), 0);
        }
        assert_eq!(times[..4], [2, 4, 8, 8]);
        while account.stand() != Stand::SHADOW {
            account.close(&wrong(400), B, 1, &mut none(), 0);
        }
        run(&mut account, 2, &right(400, 0));
        assert_eq!(account.close(&wrong(400), B, 1, &mut none(), 0).after, Stand::Away { windows: 2 });
    }

    #[test]
    fn the_price_alone_ends_the_visit_of_a_right_friend() {
        let mut cheap = Account::new(POLICY).unwrap();
        let mut dear = Account::new(POLICY).unwrap();
        run(&mut cheap, 6, &right(400, 20));
        run(&mut dear, 1, &right(400, 80));
        assert_eq!(cheap.trust(), Trust::Earned);
        assert_eq!(dear.trust(), Trust::Lost);
    }

    #[test]
    fn the_first_rung_is_the_lowest_that_pays_its_price() {
        let mut account = Account::new(POLICY).unwrap();
        let closed = account.close(&right(4000, 50), B, 1, &mut none(), 0);
        assert_eq!(closed.after, Stand::Earned { rung: 3 });
        assert!(closed.visit.unwrap().proven());
        assert_eq!(closed.lines.visit(), -50 * 4000);
    }

    #[test]
    fn a_gain_that_luck_could_explain_earns_nothing_and_halves_what_was_earned() {
        let few = right(20, 0);
        let mut account = Account::new(POLICY).unwrap();
        assert_eq!(account.close(&few, B, 1, &mut none(), 0).after, Stand::SHADOW);
        run(&mut account, 4, &right(400, 0));
        assert_eq!(
            run(&mut account, 3, &few),
            [Stand::Earned { rung: 2 }, Stand::Earned { rung: 1 }, Stand::SHADOW]
        );
    }

    #[test]
    fn a_shadow_that_costs_and_proves_nothing_ends_by_itself() {
        let unproven = |unproven| Stand::Shadow { unproven };
        let mut paid = Account::new(POLICY).unwrap();
        assert_eq!(
            run(&mut paid, 5, &right(20, 1)),
            [unproven(1), unproven(2), Stand::Away { windows: 2 }, Stand::Away { windows: 1 }, unproven(0)]
        );
        let mut free = Account::new(POLICY).unwrap();
        assert_eq!(run(&mut free, 5, &right(20, 0)), [unproven(0); 5]);
        let mut late = Account::new(POLICY).unwrap();
        run(&mut late, 2, &right(20, 1));
        assert_eq!(run(&mut late, 1, &right(400, 1)), [Stand::Earned { rung: 1 }]);
    }

    #[test]
    fn a_silent_window_judges_nobody() {
        let mut account = Account::new(POLICY).unwrap();
        let closed = account.close(&silent(400), B, 1, &mut none(), 0);
        assert_eq!((closed.after, closed.visit), (Stand::SHADOW, None));
        let billed = turns(400, 1, |_, _| None);
        assert_eq!(account.close(&billed, B, 1, &mut none(), 0).after, Stand::Away { windows: 2 });
    }

    #[test]
    fn the_three_lines_are_kept_apart_and_add_up() {
        let mut account = Account::new(POLICY).unwrap();
        run(&mut account, 4, &right(400, 0));
        let closed = account.close(&right(400, 3), B, 2, &mut left(200, 40_000), 0);
        let short: i128 = (0..400).step_by(2).map(|i| 30 + i % 7).sum();
        let line = |after: i128| (short + 200 * (after + 300)) * 2;
        let (alone, away, present) = (line(300), line(200), line(150));
        assert_eq!(closed.lines, Lines { alone, away, present, paid: 1200, floor: None });
        assert_eq!(closed.lines.inheritance(), 200 * 100 * 2);
        assert_eq!(closed.lines.visit(), 200 * 50 * 2 - 1200);
        assert_eq!(closed.leavings[0].gain.saved, 40_000);
        assert_eq!(closed.visit.unwrap().net(), closed.lines.visit());
    }

    #[test]
    fn the_more_was_left_the_less_a_visit_is_worth_until_it_ends_by_itself() {
        let mut account = Account::new(POLICY).unwrap();
        run(&mut account, 4, &right(400, 20));
        let mut kept = left(150, 30_000);
        let closed = account.close(&right(400, 20), B, 1, &mut kept, 0);
        assert_eq!(closed.after, Stand::Away { windows: 2 });
        assert!(closed.lines.inheritance() > 0);
        assert_eq!(kept.all()[0].worth(), Worth::Holds);
    }

    #[test]
    fn going_away_keeps_the_inheritance_and_deleting_it_is_alone() {
        let mut account = Account::new(POLICY).unwrap();
        run(&mut account, 4, &right(400, 0));
        let mut close = |turns: &[Turn], kept: &mut Leavings<u64>| {
            account.close(turns, B, 1, kept, 0).lines
        };
        let present = close(&right(400, 0), &mut left(200, 20_000));
        close(&wrong(400), &mut none());
        let away = close(&silent(400), &mut left(200, 20_000));
        assert_eq!((away.alone, away.away), (present.alone, present.away));
        assert_eq!((away.present, away.visit()), (away.away, 0));
        let nothing = close(&silent(400), &mut none());
        assert_eq!((nothing.away, nothing.present), (nothing.alone, nothing.alone));
    }

    #[test]
    fn away_can_be_worse_than_alone_and_is_repaired_in_one_window() {
        let mut account = Account::new(Policy { away: 8, longest_away: 8, ..POLICY }).unwrap();
        let mut kept = left(200, 20_000);
        account.close(&wrong(400), B, 1, &mut kept, 0);
        let steady = account.close(&silent(400), B, 1, &mut kept, 0);
        assert_eq!((steady.after, steady.invite), (Stand::Away { windows: 7 }, false));
        let changed: Vec<Turn> = (0..400).map(|_| plain(250)).collect();
        let hurt = account.close(&changed, B, 1, &mut kept, 0);
        assert!(hurt.lines.inheritance() < 0);
        assert_eq!((hurt.after, hurt.invite), (Stand::SHADOW, true));
        assert_eq!(hurt.leavings[0].worth, Worth::Aside);
        let repaired = account.close(&changed, B, 1, &mut kept, 0);
        assert_eq!((repaired.lines.inheritance(), repaired.invite), (0, false));
        assert!(repaired.leavings[0].gain.net() < 0);
        account.close(&silent(400), B, 1, &mut kept, 0);
        assert!(kept.all()[0].active());
    }

    #[test]
    fn only_the_leaving_that_hurts_is_dropped() {
        let on = |line: i64| Facts::from([("line".to_string(), line)]);
        let mut kept = left(200, 20_000);
        let mut other = leaving("other", 160, 30_000).tag().clone();
        other.guard = vec![Sign { fact: "line".into(), when: When::Above, than: 3 }];
        let proof = Gain { saved: 30_000, paid: 0, witnesses: 400, lower: Some(1) };
        kept.add(super::super::Leaving::earned(160, other, &proof).unwrap());
        let window: Vec<Turn> = (0..400)
            .map(|i| match i % 5 {
                0 => Turn { facts: on(1), ..plain(250) },
                _ => Turn { facts: on(9), ..plain(2000) },
            })
            .collect();
        let closed = Account::new(POLICY).unwrap().close(&window, B, 1, &mut kept, 7);
        let told: Vec<_> = closed.leavings.iter().map(|one| (&*one.name, one.worth)).collect();
        assert_eq!(told, [("tuned", Worth::Holds), ("other", Worth::Aside)]);
        assert_eq!(kept.all()[0].uses(), (320, 0, Some(7)));
        assert_eq!(kept.all()[1].uses(), (80, 320, Some(7)));
        assert_eq!(kept.all()[1].gains().1.witnesses, 80);
    }

    #[test]
    fn practised_work_is_the_floor_and_is_in_no_other_line() {
        let mut window = silent(8);
        window[0].practised = Some(40);
        window[1].practised = Some(700);
        let mut kept = left(200, 20_000);
        let closed = Account::new(POLICY).unwrap().close(&window, B, 2, &mut kept, 0);
        assert_eq!(closed.lines.floor, Some(740 * 2 * 6 / 2));
        assert_eq!(kept.all()[0].uses().0, 6);
        assert_eq!(closed.lines.inheritance(), 3 * 100 * 2);
        let paid_in_practice = Turn { paid: 5, practised: Some(1), ..plain(30) };
        let closed = Account::new(POLICY).unwrap().close(&[paid_in_practice], B, 2, &mut kept, 0);
        assert_eq!((closed.after, closed.lines.paid), (Stand::SHADOW, 5));
        assert_eq!(closed.lines.floor, Some(0));
    }

    #[test]
    fn a_declared_share_is_practised_and_does_not_beat_in_time() {
        let share = |milli, step: usize| {
            (0..100_000_u64).step_by(step).filter(|n| practised(*n, milli)).count() * step
        };
        assert_eq!((share(0, 1), share(1000, 1)), (0, 100_000));
        for step in [1, 2, 10, 20] {
            assert!((4200..5800).contains(&share(50, step)), "{step}: {}", share(50, step));
        }
    }

    #[test]
    fn ten_places_with_one_source_are_one_witness() {
        let alone: Vec<Sample> = (0..400)
            .map(|i| Sample { saved: 150 * (i % 2), paid: 0, evidence: format!("e{i}") })
            .collect();
        let mut together = alone.clone();
        for (i, sample) in together.iter_mut().enumerate() {
            sample.evidence = format!("e{}", i / 10);
        }
        let judge = |samples: &[Sample]| gain(samples, 600, 5, 1);
        let (many, few) = (judge(&alone), judge(&together));
        assert_eq!((many.witnesses, few.witnesses), (400, 40));
        assert_eq!(many.net(), few.net());
        assert!(many.proven() && few.lower.unwrap() < 0);
        for sample in &mut together {
            sample.evidence = "one".into();
        }
        assert!(judge(&together).lower.is_none());
    }

    #[test]
    #[allow(clippy::cast_precision_loss)]
    fn the_lower_bound_is_the_written_formula_rounded_down() {
        let sample = |saved, evidence: &str| Sample { saved, paid: 1, evidence: evidence.into() };
        for unit in [1, 1000, 1_000_000_007] {
            let samples = [sample(10 * unit, "a"), sample(20 * unit, "b"), sample(60 * unit, "c")];
            let seen = gain(&samples, 100 * unit.unsigned_abs(), 5, 2);
            let log = 2.0_f64.ln() * 7.0;
            let slack = (2.0 * 700.0 * log / 3.0).sqrt() + 7.0 * 100.0 * log / 6.0;
            assert_eq!((seen.saved, seen.paid, seen.net()), (90 * unit, 3, 90 * unit - 3));
            let exact = (90.0 - 3.0 * slack) * unit as f64 - 3.0;
            let lower = seen.lower.unwrap() as f64;
            assert!(lower <= exact && lower > exact - 3.0 - 0.01 * unit as f64, "{lower} {exact}");
        }
        assert_eq!([0, 1, 2, 4, 5, 9, 10].map(root_up), [0, 1, 2, 2, 3, 3, 4]);
        assert_eq!([0, 1, 2, 3, 4, 5, 8, 9].map(halvings), [0, 0, 1, 2, 2, 3, 3, 4]);
    }

    #[test]
    fn a_bound_that_does_not_fit_is_no_proof() {
        let huge = |evidence: &str| Sample { saved: i128::MAX / 2, paid: 0, evidence: evidence.into() };
        assert_eq!(gain(&[huge("a"), huge("b")], 1, 5, 1).lower, None);
        let small = |evidence: &str| Sample { saved: 9, paid: 0, evidence: evidence.into() };
        assert_eq!(gain(&[small("a"), small("b")], u128::MAX, 5, 1).lower, None);
        assert_eq!(gain(&[], 1, 5, 1), Gain { saved: 0, paid: 0, witnesses: 0, lower: None });
    }

    #[test]
    fn luck_alone_passes_less_often_than_declared() {
        let mut state = 1_u64;
        let mut coin = || {
            state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            state >> 63 == 1
        };
        let passed = (0..2000)
            .filter(|_| {
                let samples: Vec<Sample> = (0..400)
                    .map(|i| Sample {
                        saved: if coin() { 100 } else { -100 },
                        paid: 0,
                        evidence: i.to_string(),
                    })
                    .collect();
                gain(&samples, 200, 2, 1).proven()
            })
            .count();
        assert!(passed * 4 <= 2000, "{passed}");
    }

    #[test]
    fn a_saving_never_leaves_its_range() {
        for b in [1_u64, 7, 20] {
            for from in 0..60 {
                for to in 0..60 {
                    let range = i128::try_from(saving_range(b, (from, from), (to, to))).unwrap();
                    let saved = (0..130).map(|gap| {
                        let costs = |after| i128::try_from(cost(gap, b, after)).unwrap();
                        costs(from) - costs(to)
                    });
                    let (least, most) = (saved.clone().min().unwrap(), saved.max().unwrap());
                    assert!(most - least <= range, "{b} {from} {to}");
                }
            }
        }
        assert_eq!(saving_range(300, (300, 300), (150, 600)), 600);
        assert_eq!(saving_range(300, (700, 900), (100, 2000)), 800 + 1300);
    }

    #[test]
    fn played_again_late_advice_and_any_left_number_keep_the_worst_case() {
        for worst in [2000, 2100, 3000, 6000] {
            let rule = Rule { break_even: 40, worst: Worst::from_milli(worst).unwrap() };
            for left in [None, Some(0), Some(30), Some(u64::MAX)] {
                for gap in 0..=300 {
                    for said in [None, Some(Side::Long), Some(Side::Short)] {
                        for told_at in [0, 1, 20, 39, 40, 41, 300] {
                            let turn = Turn { alone: 40, said, told_at, ..plain(gap) };
                            let played = replay(rule, &turn, left, rule.worst.weight());
                            for paid in [played.alone, played.away, played.present] {
                                assert!(paid * 1000 <= u128::from(worst) * best_cost(gap, 40));
                            }
                            let asleep = told_at > rule.within(left.unwrap_or(40));
                            if asleep || said.is_none() {
                                assert_eq!(played.present, played.away);
                            }
                            if left.is_none() {
                                assert_eq!(played.away, played.alone);
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn advice_that_comes_late_is_worth_less_and_after_sleep_nothing() {
        let rule = Rule { break_even: B, worst: POLICY.worst };
        let saved = [0, 150, 151, 299, 300, 301].map(|told_at| {
            let turn = Turn { said: Some(Side::Long), told_at, ..plain(2000) };
            let played = replay(rule, &turn, None, rule.worst.weight());
            played.away - played.present
        });
        assert_eq!(saved, [150, 150, 149, 1, 0, 0]);
        let at_the_tick = Turn { said: Some(Side::Short), told_at: 300, ..plain(500) };
        let played = replay(rule, &at_the_tick, None, rule.worst.weight());
        assert_eq!((played.away, played.present), (600, 500));
    }

    #[test]
    fn a_policy_that_cannot_work_is_refused() {
        for policy in [
            Policy { rungs: 0, ..POLICY },
            Policy { luck_bits: 0, ..POLICY },
            Policy { luck_bits: 65, ..POLICY },
            Policy { away: 0, ..POLICY },
            Policy { away: 9, ..POLICY },
            Policy { practice_milli: 1001, ..POLICY },
            Policy { patience: 0, ..POLICY },
        ] {
            assert_eq!(Account::new(policy), None, "{policy:?}");
        }
        assert!(Account::new(Policy { away: 8, luck_bits: 64, practice_milli: 1000, ..POLICY }).is_some());
    }
}
