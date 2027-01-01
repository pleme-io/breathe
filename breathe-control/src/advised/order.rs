/// A chore that waits: what doing it is worth now and one step later, in billionths.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Waiting {
    pub name: String,
    /// Steps since it was last done.
    pub waited: u64,
    pub worth: i128,
    pub worth_next: i128,
    pub cost: u64,
    /// Its debt is beyond the declared limit: it comes first, whatever its index says.
    pub overdue: bool,
}

impl Waiting {
    /// What doing it now brings, minus what waiting one more step would still add for
    /// each step it has waited. Above zero: waiting longer no longer pays. This is the
    /// Whittle index of work whose worth grows back by itself.
    #[must_use]
    pub fn index(&self) -> i128 {
        let adds = self.worth_next.saturating_sub(self.worth);
        self.worth
            .saturating_sub(i128::from(self.cost))
            .saturating_sub(adds.saturating_mul(i128::from(self.waited)))
    }
}

/// The patient order: the overdue ones, then those whose index is above zero, each part
/// with the highest index first and equal ones by name; at most `room` of them. What is
/// not in it waits, also when there is room.
#[must_use]
pub fn patient(chores: &[Waiting], room: usize) -> Vec<&Waiting> {
    let mut chosen: Vec<&Waiting> =
        chores.iter().filter(|chore| chore.overdue || chore.index() > 0).collect();
    chosen.sort_by(|a, b| {
        b.overdue
            .cmp(&a.overdue)
            .then_with(|| b.index().cmp(&a.index()))
            .then_with(|| a.name.cmp(&b.name))
    });
    chosen.truncate(room);
    chosen
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chore(name: &str, waited: u64, worth: i128, worth_next: i128) -> Waiting {
        Waiting { name: name.into(), waited, worth, worth_next, cost: 10, overdue: false }
    }

    fn names(chosen: &[&Waiting]) -> Vec<String> {
        chosen.iter().map(|chore| chore.name.clone()).collect()
    }

    #[test]
    fn what_still_grows_waits_and_what_has_grown_is_done() {
        assert_eq!(chore("grows", 5, 60, 70).index(), 0);
        assert_eq!(chore("grown", 5, 60, 61).index(), 45);
        assert_eq!(chore("fades", 5, 60, 58).index(), 60);
        let all = [chore("grows", 5, 60, 70), chore("grown", 5, 60, 61), chore("fades", 5, 60, 58)];
        assert_eq!(names(&patient(&all, 9)), ["fades", "grown"]);
        assert_eq!(names(&patient(&all, 1)), ["fades"]);
        assert_eq!(patient(&all, 0), Vec::<&Waiting>::new());
    }

    #[test]
    fn a_debt_beyond_its_limit_comes_first_and_equals_go_by_name() {
        let late = |name, worth| Waiting { overdue: true, ..chore(name, 1, worth, worth) };
        let all = [
            chore("b", 1, 90, 90),
            chore("a", 1, 90, 90),
            late("late", 3),
            late("later", 5),
        ];
        assert_eq!(names(&patient(&all, 9)), ["later", "late", "a", "b"]);
    }

    #[test]
    fn done_by_its_index_a_chore_alone_finds_its_best_period() {
        for (top, speed, cost) in [(100_000, 97, 9_000), (80_000, 90, 20_000), (50_000, 99, 700)] {
            let worth = |steps: u64| (0..steps).fold(top, |left, _| left * speed / 100);
            let gained = |steps: u64| i128::from(top - worth(steps));
            let each = |steps: u64| (gained(steps) - i128::from(cost)) * 1_000_000 / i128::from(steps);
            let waits = (1..400).find(|&waited| {
                let chore = Waiting {
                    name: "c".into(),
                    waited,
                    worth: gained(waited),
                    worth_next: gained(waited + 1),
                    cost,
                    overdue: false,
                };
                chore.index() > 0
            });
            let best = (1..400).map(each).max().unwrap();
            let waits = waits.unwrap();
            assert!(each(waits) * 1000 >= best * 999, "{waits}: {} of {best}", each(waits));
        }
    }
}
