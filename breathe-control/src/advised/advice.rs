/// The closed list of questions advice may answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Question {
    /// How many ticks until the next work comes.
    NextGap,
    /// How much of a resource will be used.
    NextDemand,
}

/// The one question an advice answers, and for which workload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct About {
    pub question: Question,
    pub subject: String,
}

/// The value, in the type the algorithm already uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Said {
    Gap(u64),
    Demand(u64),
}

impl Said {
    fn answers(self, question: Question) -> bool {
        matches!(
            (self, question),
            (Said::Gap(_), Question::NextGap) | (Said::Demand(_), Question::NextDemand)
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    History,
    Model,
    Person,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Adviser {
    pub kind: Kind,
    pub version: String,
}

/// What an adviser sent, not yet believed. Becomes [`Advice`] only through
/// [`Expected::admit`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Claim {
    pub about: About,
    pub value: Said,
    /// What the adviser says of itself, in thousandths. Recorded; no decision reads it.
    pub sure_milli: u32,
    pub made: u64,
    /// The last tick at which the advice still exists.
    pub until: u64,
    pub by: Adviser,
    /// Price in billionths of the account's currency.
    pub paid: u64,
    /// What it was made from. Advice with the same evidence counts as one witness.
    pub evidence: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// It could not be read at all. Said by whoever decodes, never by [`Expected::admit`].
    Shape,
    WrongType,
    SureOutOfRange,
    EndsBeforeMade,
    LivesTooLong,
    NoVersion,
    NoEvidence,
}

/// Why there is no advice. Every reason is counted by [`Reasons`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoAdvice {
    Silent,
    Malformed(Fault),
    Foreign,
    Future,
    Old,
}

/// Advice that was checked. Its fields cannot be built or changed from outside.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Advice(Claim);

impl Advice {
    #[must_use]
    pub fn claim(&self) -> &Claim {
        &self.0
    }

    #[must_use]
    pub fn gap(&self) -> Option<u64> {
        match self.0.value {
            Said::Gap(ticks) => Some(ticks),
            Said::Demand(_) => None,
        }
    }

    #[must_use]
    pub fn demand(&self) -> Option<u64> {
        match self.0.value {
            Said::Demand(amount) => Some(amount),
            Said::Gap(_) => None,
        }
    }
}

/// What the algorithm asked, whom it listens to, and how long advice may live.
#[derive(Debug, Clone)]
pub struct Expected {
    pub about: About,
    pub advisers: Vec<Adviser>,
    pub longest_life: u64,
}

impl Expected {
    /// The one door from a claim to advice, judged at `now`.
    ///
    /// # Errors
    ///
    /// The first reason that applies, in the order silent, malformed, foreign,
    /// future, old.
    pub fn admit(&self, claim: Option<&Claim>, now: u64) -> Result<Advice, NoAdvice> {
        let claim = claim.ok_or(NoAdvice::Silent)?;
        if let Some(fault) = self.fault(claim) {
            return Err(NoAdvice::Malformed(fault));
        }
        if claim.about != self.about || !self.advisers.contains(&claim.by) {
            return Err(NoAdvice::Foreign);
        }
        if claim.made > now {
            return Err(NoAdvice::Future);
        }
        if claim.until < now {
            return Err(NoAdvice::Old);
        }
        Ok(Advice(claim.clone()))
    }

    fn fault(&self, claim: &Claim) -> Option<Fault> {
        if !claim.value.answers(claim.about.question) {
            Some(Fault::WrongType)
        } else if claim.sure_milli > 1000 {
            Some(Fault::SureOutOfRange)
        } else if claim.until < claim.made {
            Some(Fault::EndsBeforeMade)
        } else if claim.until - claim.made > self.longest_life {
            Some(Fault::LivesTooLong)
        } else if claim.by.version.is_empty() {
            Some(Fault::NoVersion)
        } else if claim.evidence.is_empty() {
            Some(Fault::NoEvidence)
        } else {
            None
        }
    }
}

/// How often each reason was the answer.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Reasons {
    pub silent: u64,
    pub malformed: u64,
    pub foreign: u64,
    pub future: u64,
    pub old: u64,
}

impl Reasons {
    pub fn count(&mut self, why: NoAdvice) {
        let place = match why {
            NoAdvice::Silent => &mut self.silent,
            NoAdvice::Malformed(_) => &mut self.malformed,
            NoAdvice::Foreign => &mut self.foreign,
            NoAdvice::Future => &mut self.future,
            NoAdvice::Old => &mut self.old,
        };
        *place = place.saturating_add(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn about(subject: &str) -> About {
        About { question: Question::NextGap, subject: subject.into() }
    }

    fn model(version: &str) -> Adviser {
        Adviser { kind: Kind::Model, version: version.into() }
    }

    fn expected() -> Expected {
        Expected { about: about("web"), advisers: vec![model("m1")], longest_life: 100 }
    }

    fn claim() -> Claim {
        Claim {
            about: about("web"),
            value: Said::Gap(540),
            sure_milli: 800,
            made: 1000,
            until: 1100,
            by: model("m1"),
            paid: 7,
            evidence: "sha256:1".into(),
        }
    }

    #[test]
    fn advice_lives_from_made_to_until_and_not_one_tick_more() {
        let seen = [999, 1000, 1100, 1101].map(|now| expected().admit(Some(&claim()), now).err());
        assert_eq!(seen, [Some(NoAdvice::Future), None, None, Some(NoAdvice::Old)]);
        let advice = expected().admit(Some(&claim()), 1000).unwrap();
        assert_eq!((advice.gap(), advice.demand()), (Some(540), None));
        assert_eq!(advice.claim(), &claim());
    }

    #[test]
    fn a_demand_is_read_as_a_demand() {
        let about = About { question: Question::NextDemand, subject: "web".into() };
        let asked = Expected { about: about.clone(), ..expected() };
        let advice = asked
            .admit(Some(&Claim { about, value: Said::Demand(9), ..claim() }), 1000)
            .unwrap();
        assert_eq!((advice.gap(), advice.demand()), (None, Some(9)));
    }

    #[test]
    fn every_fault_has_its_name() {
        let wrong = [
            (Claim { value: Said::Demand(1), ..claim() }, Fault::WrongType),
            (Claim { sure_milli: 1001, ..claim() }, Fault::SureOutOfRange),
            (Claim { until: 999, ..claim() }, Fault::EndsBeforeMade),
            (Claim { until: 1101, ..claim() }, Fault::LivesTooLong),
            (Claim { by: model(""), ..claim() }, Fault::NoVersion),
            (Claim { evidence: String::new(), ..claim() }, Fault::NoEvidence),
        ];
        for (claim, fault) in wrong {
            assert_eq!(expected().admit(Some(&claim), 1000), Err(NoAdvice::Malformed(fault)));
        }
        for sure_milli in [0, 1000] {
            assert!(expected().admit(Some(&Claim { sure_milli, ..claim() }), 1000).is_ok());
        }
        assert!(expected().admit(Some(&Claim { until: 1000, ..claim() }), 1000).is_ok());
    }

    #[test]
    fn another_workload_question_or_adviser_is_foreign() {
        let other = About { question: Question::NextDemand, subject: "web".into() };
        for claim in [
            Claim { about: about("db"), ..claim() },
            Claim { about: other, value: Said::Demand(1), ..claim() },
            Claim { by: model("m2"), ..claim() },
            Claim { by: Adviser { kind: Kind::Person, version: "m1".into() }, ..claim() },
        ] {
            assert_eq!(expected().admit(Some(&claim), 1000), Err(NoAdvice::Foreign));
        }
    }

    #[test]
    fn every_reason_is_counted_in_its_own_place() {
        let mut seen = Reasons::default();
        assert_eq!(expected().admit(None, 0), Err(NoAdvice::Silent));
        for (times, why) in [
            (1, NoAdvice::Silent),
            (2, NoAdvice::Malformed(Fault::NoVersion)),
            (3, NoAdvice::Foreign),
            (4, NoAdvice::Future),
            (5, NoAdvice::Old),
        ] {
            (0..times).for_each(|_| seen.count(why));
        }
        assert_eq!(seen, Reasons { silent: 1, malformed: 2, foreign: 3, future: 4, old: 5 });
    }
}
