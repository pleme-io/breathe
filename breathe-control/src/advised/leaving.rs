use std::cmp::Ordering;
use std::collections::BTreeMap;

use super::{Adviser, Gain};

/// What is known at the moment of a decision, by name.
pub type Facts = BTreeMap<String, i64>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum When {
    Below,
    Above,
}

/// A sign that a leaving does not apply: this fact is below or above this number. A
/// fact nobody knows is such a sign as well.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sign {
    pub fact: String,
    pub when: When,
    pub than: i64,
}

impl Sign {
    fn shows(&self, facts: &Facts) -> bool {
        facts.get(&self.fact).is_none_or(|fact| match self.when {
            When::Below => *fact < self.than,
            When::Above => *fact > self.than,
        })
    }
}

/// How a leaving does today against the day it was kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Worth {
    Holds,
    /// Saves less than half of what it did.
    Fading,
    /// Set aside, because it saved nothing or a better one took its place. It is not
    /// used, and it is still looked at in each window, for nothing.
    Aside,
}

/// What a visit says about the thing it leaves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tag {
    pub name: String,
    pub sentence: String,
    pub by: Adviser,
    /// The cases it was made from.
    pub evidence: Vec<String>,
    pub guard: Vec<Sign>,
    pub learned: u64,
}

/// Something a visit left behind that works without it: here a tuned number. It is
/// made only from a proven gain, it is used only where its guard lets it, and it widens
/// no limit: whoever uses it puts it inside the same limits as everything else.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Leaving<T> {
    value: T,
    tag: Tag,
    kept_for: Gain,
    latest: Gain,
    used: u64,
    passed_over: u64,
    last_used: Option<u64>,
    worth: Worth,
}

fn each(gain: &Gain, other: &Gain) -> i128 {
    gain.saved.saturating_mul(i128::try_from(other.witnesses).unwrap_or(i128::MAX))
}

fn better(one: &Gain, other: &Gain) -> Ordering {
    each(one, other).cmp(&each(other, one))
}

impl<T: Copy> Leaving<T> {
    /// Keeps a value when its gain, measured on work it was not made from, is proven,
    /// and when it says its name, its sentence and its cases.
    #[must_use]
    pub fn earned(value: T, tag: Tag, gain: &Gain) -> Option<Leaving<T>> {
        let told = !tag.name.is_empty() && !tag.sentence.is_empty() && !tag.evidence.is_empty();
        (gain.proven() && told).then(|| Leaving {
            value,
            tag,
            kept_for: *gain,
            latest: *gain,
            used: 0,
            passed_over: 0,
            last_used: None,
            worth: Worth::Holds,
        })
    }

    #[must_use]
    pub fn value(&self) -> T {
        self.value
    }

    #[must_use]
    pub fn tag(&self) -> &Tag {
        &self.tag
    }

    #[must_use]
    pub fn worth(&self) -> Worth {
        self.worth
    }

    #[must_use]
    pub fn active(&self) -> bool {
        self.worth != Worth::Aside
    }

    /// The gain it was kept for, and that of the last window that looked at it.
    #[must_use]
    pub fn gains(&self) -> (&Gain, &Gain) {
        (&self.kept_for, &self.latest)
    }

    /// How often it decided, how often its guard let it pass, and when it last decided.
    #[must_use]
    pub fn uses(&self) -> (u64, u64, Option<u64>) {
        (self.used, self.passed_over, self.last_used)
    }

    #[must_use]
    pub fn age(&self, now: u64) -> u64 {
        now.saturating_sub(self.tag.learned)
    }

    /// No sign of its guard shows.
    #[must_use]
    pub fn applies(&self, facts: &Facts) -> bool {
        !self.tag.guard.iter().any(|sign| sign.shows(facts))
    }
}

/// Which leaving decides here, and which ones let it pass.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picked<'a, T> {
    pub leaving: Option<&'a Leaving<T>>,
    pub passed_over: Vec<&'a str>,
}

/// What one window says of one leaving.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Seat {
    pub used: u64,
    pub passed_over: u64,
    /// Over all work its guard lets it do, whether it decided there or not.
    pub gain: Gain,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Added {
    Room,
    PushedOut(String),
    NameTaken,
    /// No better than the weakest of those that may be judged.
    Weaker,
    /// All places are held by leavings too young to be judged.
    TooEarly,
}

/// All leavings of one kind. At most `cap` are active, best result first. None is
/// judged before it decided `least_uses` times; then results count, never age.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Leavings<T> {
    cap: usize,
    least_uses: u64,
    all: Vec<Leaving<T>>,
}

impl<T: Copy> Leavings<T> {
    #[must_use]
    pub fn new(cap: usize, least_uses: u64) -> Option<Leavings<T>> {
        (cap > 0).then_some(Leavings { cap, least_uses, all: vec![] })
    }

    /// Active ones first, each part with the best result first.
    #[must_use]
    pub fn all(&self) -> &[Leaving<T>] {
        &self.all
    }

    fn active(&self) -> usize {
        self.all.iter().filter(|leaving| leaving.active()).count()
    }

    fn sort(&mut self) {
        self.all.sort_by(|a, b| {
            b.active()
                .cmp(&a.active())
                .then_with(|| better(&b.latest, &a.latest))
                .then_with(|| a.tag.learned.cmp(&b.tag.learned))
                .then_with(|| a.tag.name.cmp(&b.tag.name))
        });
    }

    /// The first active leaving whose guard lets it decide. With none, the next way is
    /// the algorithm alone.
    #[must_use]
    pub fn pick(&self, facts: &Facts) -> Picked<'_, T> {
        let mut passed_over = vec![];
        for leaving in self.all.iter().filter(|leaving| leaving.active()) {
            if leaving.applies(facts) {
                return Picked { leaving: Some(leaving), passed_over };
            }
            passed_over.push(leaving.tag.name.as_str());
        }
        Picked { leaving: None, passed_over }
    }

    /// Takes a new one in. When all places are taken it must do better than the weakest
    /// of those old enough to be judged, which is then set aside.
    pub fn add(&mut self, new: Leaving<T>) -> Added {
        if self.all.iter().any(|leaving| leaving.tag.name == new.tag.name) {
            return Added::NameTaken;
        }
        let added = if self.active() < self.cap {
            Added::Room
        } else {
            let least = self.least_uses;
            let weakest =
                self.all.iter_mut().rfind(|leaving| leaving.active() && leaving.used >= least);
            match weakest {
                None => return Added::TooEarly,
                Some(weakest) if better(&new.latest, &weakest.latest) != Ordering::Greater => {
                    return Added::Weaker;
                }
                Some(weakest) => {
                    weakest.worth = Worth::Aside;
                    Added::PushedOut(weakest.tag.name.clone())
                }
            }
        };
        self.all.push(new);
        self.sort();
        added
    }

    /// Closes a window. One that saved nothing is set aside, whoever it is from: what was
    /// left can hurt, and then the algorithm alone is better. One set aside comes back by
    /// a proven gain when there is room. Answers whether one that held no longer does,
    /// which is a reason for a visit.
    pub fn close(&mut self, now: u64, seat: impl Fn(&Leaving<T>) -> Seat) -> bool {
        let mut invite = false;
        for leaving in &mut self.all {
            let Seat { used, passed_over, gain } = seat(leaving);
            leaving.used = leaving.used.saturating_add(used);
            leaving.passed_over = leaving.passed_over.saturating_add(passed_over);
            if used > 0 {
                leaving.last_used = leaving.last_used.max(Some(now));
            }
            if gain.witnesses == 0 {
                continue;
            }
            leaving.latest = gain;
            if leaving.active() && leaving.used >= self.least_uses {
                let before = leaving.worth;
                leaving.worth = if gain.net() <= 0 {
                    Worth::Aside
                } else if each(&gain, &leaving.kept_for).saturating_mul(2)
                    < each(&leaving.kept_for, &gain)
                {
                    Worth::Fading
                } else {
                    Worth::Holds
                };
                invite |= before == Worth::Holds && leaving.worth != Worth::Holds;
            }
        }
        self.sort();
        let active = self.active();
        let back = self.all[active..].iter_mut().filter(|leaving| leaving.latest.proven());
        for leaving in back.take(self.cap - active) {
            leaving.worth = Worth::Holds;
        }
        self.sort();
        invite
    }
}

#[cfg(test)]
pub(crate) fn leaving(name: &str, value: u64, saved: i128) -> Leaving<u64> {
    let tag = Tag {
        name: name.into(),
        sentence: "sleep earlier".into(),
        by: Adviser { kind: super::Kind::Model, version: "m1".into() },
        evidence: vec!["sha256:1".into()],
        guard: vec![],
        learned: 1000,
    };
    let gain = Gain { saved, paid: 0, witnesses: 400, lower: Some(1) };
    Leaving::earned(value, tag, &gain).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gain(saved: i128, lower: i128) -> Gain {
        Gain { saved, paid: 0, witnesses: 10, lower: Some(lower) }
    }

    fn guarded(name: &str, saved: i128, guard: &[(&str, When, i64)]) -> Leaving<u64> {
        let mut made = leaving(name, 70, saved);
        made.tag.guard = guard
            .iter()
            .map(|&(fact, when, than)| Sign { fact: fact.into(), when, than })
            .collect();
        made
    }

    fn facts(known: &[(&str, i64)]) -> Facts {
        known.iter().map(|&(name, value)| (name.into(), value)).collect()
    }

    fn names(kept: &Leavings<u64>) -> Vec<(&str, Worth)> {
        kept.all().iter().map(|one| (one.tag().name.as_str(), one.worth())).collect()
    }

    fn full(least_uses: u64, used: u64) -> Leavings<u64> {
        let mut kept = Leavings::new(2, least_uses).unwrap();
        assert_eq!(kept.add(leaving("weak", 1, 4000)), Added::Room);
        assert_eq!(kept.add(leaving("strong", 2, 8000)), Added::Room);
        let seat = |one: &Leaving<u64>| Seat { used, passed_over: 0, gain: *one.gains().1 };
        assert!(!kept.close(2000, seat));
        kept
    }

    #[test]
    fn only_a_proven_gain_with_name_sentence_and_cases_is_kept() {
        let good = leaving("a", 70, 100);
        assert_eq!((good.value(), good.worth(), good.active()), (70, Worth::Holds, true));
        assert_eq!((good.age(1500), good.age(3), good.uses()), (500, 0, (0, 0, None)));
        let tag = good.tag().clone();
        assert!(Leaving::earned(70, tag.clone(), &gain(100, 1)).is_some());
        assert!(Leaving::earned(70, tag.clone(), &gain(100, 0)).is_none());
        for tag in [
            Tag { name: String::new(), ..tag.clone() },
            Tag { sentence: String::new(), ..tag.clone() },
            Tag { evidence: vec![], ..tag.clone() },
        ] {
            assert!(Leaving::earned(70, tag, &gain(100, 1)).is_none());
        }
        assert!(Leavings::<u64>::new(0, 1).is_none());
    }

    #[test]
    fn a_guard_lets_it_pass_and_the_next_way_decides() {
        let mut kept = Leavings::new(3, 1).unwrap();
        kept.add(guarded("busy", 9000, &[("line", When::Below, 5)]));
        kept.add(guarded("night", 8000, &[("hour", When::Above, 6), ("line", When::Above, 9)]));
        let pick = |known: &[(&str, i64)]| {
            let facts = facts(known);
            let picked = kept.pick(&facts);
            let name = picked.leaving.map(|one| one.tag().name.clone());
            (name, picked.passed_over.iter().map(ToString::to_string).collect::<Vec<_>>())
        };
        let passed = |names: &[&str]| names.iter().map(ToString::to_string).collect::<Vec<_>>();
        assert_eq!(pick(&[("line", 5), ("hour", 12)]), (Some("busy".into()), passed(&[])));
        assert_eq!(pick(&[("line", 4), ("hour", 6)]), (Some("night".into()), passed(&["busy"])));
        assert_eq!(pick(&[("line", 4), ("hour", 7)]), (None, passed(&["busy", "night"])));
        assert_eq!(pick(&[("line", 4)]), (None, passed(&["busy", "night"])));
        assert_eq!(pick(&[]), (None, passed(&["busy", "night"])));
    }

    #[test]
    fn a_good_new_one_pushes_out_the_weakest() {
        let mut kept = full(10, 10);
        assert_eq!(names(&kept), [("strong", Worth::Holds), ("weak", Worth::Holds)]);
        assert_eq!(kept.add(leaving("equal", 3, 4000)), Added::Weaker);
        assert_eq!(kept.add(leaving("weak", 3, 9000)), Added::NameTaken);
        assert_eq!(kept.add(leaving("better", 3, 4001)), Added::PushedOut("weak".into()));
        let after = [("strong", Worth::Holds), ("better", Worth::Holds), ("weak", Worth::Aside)];
        assert_eq!(names(&kept), after);
    }

    #[test]
    fn a_young_one_is_not_judged_too_early() {
        let mut kept = full(10, 9);
        assert_eq!(kept.add(leaving("better", 3, 9000)), Added::TooEarly);
        let bad = |used| move |_: &Leaving<u64>| Seat { used, passed_over: 0, gain: gain(-5, -9) };
        assert!(!kept.close(3000, bad(0)));
        assert!(names(&kept).iter().all(|one| one.1 == Worth::Holds));
        assert!(kept.close(4000, bad(1)));
        assert!(names(&kept).iter().all(|one| one.1 == Worth::Aside));
        assert_eq!(kept.pick(&Facts::new()).leaving, None);
        assert_eq!(kept.all()[0].uses(), (10, 0, Some(4000)));
    }

    #[test]
    fn it_fades_is_set_aside_and_comes_back_only_with_proof_and_room() {
        let mut kept = Leavings::new(1, 1).unwrap();
        kept.add(leaving("a", 70, 4000));
        let mut step = |gain| {
            let invite = kept.close(0, |_| Seat { used: 1, passed_over: 2, gain });
            (invite, kept.all()[0].worth())
        };
        assert_eq!(step(gain(50, -1)), (false, Worth::Holds));
        assert_eq!(step(gain(49, -1)), (true, Worth::Fading));
        assert_eq!(step(gain(49, -1)), (false, Worth::Fading));
        assert_eq!(step(gain(100, -1)), (false, Worth::Holds));
        assert_eq!(step(gain(0, 0)), (true, Worth::Aside));
        assert_eq!(step(gain(100, 0)), (false, Worth::Aside));
        assert_eq!(step(gain(100, 1)), (false, Worth::Holds));
        assert_eq!(step(Gain { witnesses: 0, ..gain(0, 0) }), (false, Worth::Holds));
        assert_eq!(kept.all()[0].uses(), (8, 16, Some(0)));
        assert_eq!(kept.add(leaving("b", 71, 9000)), Added::PushedOut("a".into()));
        let seat = |_: &Leaving<u64>| Seat { used: 1, passed_over: 0, gain: gain(300, 1) };
        assert!(!kept.close(0, seat));
        assert_eq!(names(&kept), [("b", Worth::Holds), ("a", Worth::Aside)]);
    }

    #[test]
    fn age_alone_changes_nothing() {
        let mut kept = full(1, 1);
        for now in [10_000, u64::MAX] {
            let same = |one: &Leaving<u64>| Seat { used: 0, passed_over: 0, gain: *one.gains().0 };
            assert!(!kept.close(now, same));
        }
        assert_eq!(names(&kept), [("strong", Worth::Holds), ("weak", Worth::Holds)]);
        let mut first = leaving("z-first", 1, 4000);
        first.tag.learned = 999;
        let mut equals = Leavings::new(3, 1).unwrap();
        for one in [leaving("b", 1, 4000), leaving("a", 1, 4000), first] {
            equals.add(one);
        }
        assert_eq!(names(&equals).iter().map(|one| one.0).collect::<Vec<_>>(), ["z-first", "a", "b"]);
    }
}
