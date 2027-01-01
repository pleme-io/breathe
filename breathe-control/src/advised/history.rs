use super::{About, Adviser, Claim, Kind, Said};

/// The size of a [`History`] and when it speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shape {
    /// Ticks for each bin.
    pub bin: u64,
    /// Bins; a longer gap is only known to be longer than all of them.
    pub bins: usize,
    /// The window's lower and upper share of all gaps, in thousandths.
    pub low_milli: u32,
    pub high_milli: u32,
    /// Silent below this many gaps.
    pub least: u64,
    /// At this many gaps all counts are halved, so old days fade.
    pub memory: u64,
}

/// Why history says nothing. The algorithm then uses its break-even rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mute {
    TooFew,
    TooWide,
}

/// The range that holds the gaps between the two shares; no `high` means longer than
/// the histogram can tell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Window {
    pub low: u64,
    pub high: Option<u64>,
}

/// An adviser without a model: a histogram of the gaps seen so far.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct History {
    shape: Shape,
    counts: Vec<u64>,
    total: u64,
}

impl History {
    #[must_use]
    pub fn new(shape: Shape) -> Option<History> {
        let sound = shape.bin > 0
            && shape.bins > 0
            && 0 < shape.low_milli
            && shape.low_milli <= shape.high_milli
            && shape.high_milli <= 1000
            && shape.least > 0
            && shape.memory > shape.least;
        sound.then(|| History { shape, counts: vec![0; shape.bins + 1], total: 0 })
    }

    pub fn observe(&mut self, gap: u64) {
        let bin = usize::try_from(gap / self.shape.bin).unwrap_or(usize::MAX);
        self.counts[bin.min(self.shape.bins)] += 1;
        self.total += 1;
        if self.total >= self.shape.memory {
            self.counts.iter_mut().for_each(|count| *count /= 2);
            self.total = self.counts.iter().sum();
        }
    }

    fn bin_at(&self, share_milli: u32) -> usize {
        let wanted = u128::from(share_milli) * u128::from(self.total);
        let mut seen = 0_u128;
        self.counts
            .iter()
            .position(|&count| {
                seen += u128::from(count) * 1000;
                seen >= wanted
            })
            .unwrap_or(self.shape.bins)
    }

    /// # Errors
    ///
    /// [`Mute::TooFew`] below the declared number of gaps.
    pub fn window(&self) -> Result<Window, Mute> {
        if self.total < self.shape.least {
            return Err(Mute::TooFew);
        }
        let edge = |bin: usize| (bin as u64).saturating_mul(self.shape.bin);
        let high = self.bin_at(self.shape.high_milli);
        Ok(Window {
            low: edge(self.bin_at(self.shape.low_milli)),
            high: (high < self.shape.bins).then(|| edge(high + 1) - 1),
        })
    }

    /// The next gap, when the whole window lies on one side of the break-even time.
    ///
    /// # Errors
    ///
    /// [`Mute::TooWide`] when the window holds the break-even time, so that the
    /// pattern does not decide the question.
    pub fn next_gap(&self, break_even: u64) -> Result<u64, Mute> {
        match self.window()? {
            Window { low, .. } if low >= break_even => Ok(low),
            Window { high: Some(high), .. } if high < break_even => Ok(high),
            _ => Err(Mute::TooWide),
        }
    }

    /// The same answer as a claim, free of charge.
    ///
    /// # Errors
    ///
    /// As [`History::next_gap`].
    pub fn claim(&self, about: About, break_even: u64, now: u64, life: u64) -> Result<Claim, Mute> {
        let gap = self.next_gap(break_even)?;
        let mark = self.counts.iter().fold(0xcbf2_9ce4_8422_2325_u64, |mark, count| {
            (mark ^ count).wrapping_mul(0x0100_0000_01b3)
        });
        Ok(Claim {
            about,
            value: Said::Gap(gap),
            sure_milli: self.shape.high_milli - self.shape.low_milli,
            made: now,
            until: now.saturating_add(life),
            by: Adviser { kind: Kind::History, version: "histogram-1".into() },
            paid: 0,
            evidence: format!("histogram:{}:{mark:016x}", self.total),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Expected, Question};
    use super::*;

    const SHAPE: Shape =
        Shape { bin: 10, bins: 100, low_milli: 100, high_milli: 900, least: 10, memory: 1000 };

    fn seen(gaps: impl IntoIterator<Item = u64>) -> History {
        let mut history = History::new(SHAPE).unwrap();
        gaps.into_iter().for_each(|gap| history.observe(gap));
        history
    }

    #[test]
    fn history_speaks_only_when_the_window_is_on_one_side() {
        assert_eq!(seen([600; 9]).next_gap(300), Err(Mute::TooFew));
        assert_eq!(seen([605; 10]).next_gap(300), Ok(600));
        assert_eq!(seen([25; 10]).next_gap(300), Ok(29));
        assert_eq!(seen([25, 600].repeat(10)).next_gap(300), Err(Mute::TooWide));
        assert_eq!(seen([300; 10]).next_gap(300), Ok(300));
        assert_eq!(seen([299; 10]).next_gap(300), Ok(299));
        assert_eq!(seen([295; 10]).next_gap(299), Err(Mute::TooWide));
    }

    #[test]
    fn the_window_leaves_out_the_declared_shares() {
        let one_odd = seen((0..10).map(|i| if i == 0 { 5 } else { 605 }));
        assert_eq!(one_odd.window(), Ok(Window { low: 0, high: Some(609) }));
        let less = seen((0..11).map(|i| if i == 0 { 5 } else { 605 }));
        assert_eq!(less.window(), Ok(Window { low: 600, high: Some(609) }));
        let late = seen((0..10).map(|i| if i == 0 { 5000 } else { 25 }));
        assert_eq!(late.window(), Ok(Window { low: 20, high: Some(29) }));
    }

    #[test]
    fn a_gap_beyond_the_histogram_is_long_and_never_short() {
        let far = seen([u64::MAX; 10]);
        assert_eq!(far.window(), Ok(Window { low: 1000, high: None }));
        assert_eq!(far.next_gap(300), Ok(1000));
        assert_eq!(far.next_gap(2000), Err(Mute::TooWide));
        assert_eq!(seen([1000; 10]).window(), Ok(Window { low: 1000, high: None }));
        assert_eq!(seen([999; 10]).window(), Ok(Window { low: 990, high: Some(999) }));
    }

    #[test]
    fn old_days_fade() {
        let mut history = seen([25; 999]);
        assert_eq!(history.total, 999);
        history.observe(25);
        assert_eq!(history.total, 500);
        (0..5000).for_each(|_| history.observe(600));
        assert_eq!(history.next_gap(300), Ok(600));
        assert!(history.total < 1000);
    }

    #[test]
    fn a_shape_that_cannot_work_is_refused() {
        for shape in [
            Shape { bin: 0, ..SHAPE },
            Shape { bins: 0, ..SHAPE },
            Shape { low_milli: 0, ..SHAPE },
            Shape { low_milli: 901, ..SHAPE },
            Shape { high_milli: 1001, ..SHAPE },
            Shape { least: 0, ..SHAPE },
            Shape { memory: 10, ..SHAPE },
        ] {
            assert_eq!(History::new(shape), None, "{shape:?}");
        }
        assert!(History::new(Shape { low_milli: 900, high_milli: 900, ..SHAPE }).is_some());
        assert!(History::new(Shape { high_milli: 1000, memory: 11, ..SHAPE }).is_some());
    }

    #[test]
    fn its_claim_passes_the_same_door_as_any_other() {
        let about = About { question: Question::NextGap, subject: "web".into() };
        let claim = seen([605; 10]).claim(about.clone(), 300, 50, 20).unwrap();
        assert_eq!((claim.paid, claim.made, claim.until), (0, 50, 70));
        assert_eq!(claim.sure_milli, 800);
        assert_ne!(claim.evidence, seen([605; 11]).claim(about.clone(), 300, 50, 20).unwrap().evidence);
        let mut seen_marks = std::collections::BTreeSet::new();
        for gap in (5..1000).step_by(10) {
            let marked = seen([gap; 10]).claim(about.clone(), gap / 10 * 10, 0, 1).unwrap();
            assert!(seen_marks.insert(marked.evidence), "two histories, one mark: {gap}");
        }
        assert_ne!(claim.evidence, seen([705; 10]).claim(about.clone(), 300, 50, 20).unwrap().evidence);
        let asked = Expected { about, advisers: vec![claim.by.clone()], longest_life: 20 };
        assert_eq!(asked.admit(Some(&claim), 60).unwrap().gap(), Some(600));
    }
}
