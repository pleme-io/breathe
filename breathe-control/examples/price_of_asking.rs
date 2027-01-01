//! At which price per call does asking about the next gap stop paying, and does it
//! help to ask only when the two answers lead to different decisions?
//!
//! `cargo run --release -p breathe-control --example price_of_asking`
//!
//! Prices are in hundredths of one cold start. The recorded gaps are the seconds
//! between the commits of a public repository; the others are made up, from a fixed seed.
//! An answer is taken to be there at once. `long-only` drops the advice "short".

#![allow(clippy::cast_precision_loss, clippy::cast_possible_truncation, clippy::cast_sign_loss)]

use breathe_control::advised::{
    Account, Adviser, Facts, History, Kind, Leaving, Leavings, Lines, Policy, Rule, Sample, Shape,
    Side, Stand, Tag, Turn, Weight, Worst, best_cost, cost, gain, practised, saving_range,
    sleep_after,
};

const B: u64 = 300;
const MADE: usize = 20_000;
const PAST: usize = 200;
const SHAPE: Shape =
    Shape { bin: 30, bins: 240, low_milli: 250, high_milli: 750, least: 30, memory: 400 };
const WINDOW: usize = 400;
const PRICES: [f64; 6] = [0.0, 5.0, 10.0, 20.0, 30.0, 50.0];

struct Dice(u64);

impl Dice {
    fn roll(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 11) as f64 / (1_u64 << 53) as f64
    }

    fn exponential(&mut self, mean: f64) -> f64 {
        -mean * (1.0 - self.roll()).ln()
    }
}

#[derive(Clone, Copy, PartialEq)]
enum When {
    Never,
    Start,
    Differ,
    Worth,
}

#[derive(Clone, Copy)]
struct How {
    weight: Weight,
    long_only: bool,
}

struct Ran {
    cost: f64,
    calls: f64,
}

fn spent(gap: u64, how: How, said: Option<Side>) -> f64 {
    let said = said.filter(|&side| side == Side::Long || !how.long_only);
    let weight = how.weight;
    cost(gap, B, sleep_after(B, weight, said)) as f64
}

fn worth(past: &[u64], how: How, free: Option<Side>, right: f64) -> f64 {
    let differ = sleep_after(B, how.weight, Some(Side::Long));
    let open: Vec<u64> = past.iter().copied().filter(|&gap| gap > differ).collect();
    if open.is_empty() {
        return 0.0;
    }
    let saved = |gap: u64| {
        let (good, bad) = match Side::of(gap, B) {
            Side::Long => (Side::Long, Side::Short),
            Side::Short => (Side::Short, Side::Long),
        };
        spent(gap, how, free)
            - right * spent(gap, how, Some(good))
            - (1.0 - right) * spent(gap, how, Some(bad))
    };
    open.iter().map(|&gap| saved(gap)).sum::<f64>() / open.len() as f64
}

fn run(gaps: &[u64], how: How, history: bool, when: When, right: f64, price: f64) -> Ran {
    let mut seen = History::new(SHAPE).expect("a sound shape");
    let mut dice = Dice(7);
    let differ = sleep_after(B, how.weight, Some(Side::Long));
    let mut ran = Ran { cost: 0.0, calls: 0.0 };
    for (i, &gap) in gaps.iter().enumerate() {
        let free = if history { seen.next_gap(B).ok().map(|g| Side::of(g, B)) } else { None };
        let hit = dice.roll() < right;
        let asks = match when {
            When::Never => false,
            When::Start => true,
            When::Differ => gap > differ,
            When::Worth => {
                gap > differ
                    && worth(&gaps[i.saturating_sub(PAST)..i], how, free, right) > price
            }
        };
        let told = match (Side::of(gap, B), hit) {
            (Side::Long, true) | (Side::Short, false) => Side::Long,
            _ => Side::Short,
        };
        ran.cost += spent(gap, how, if asks { Some(told) } else { free });
        ran.calls += f64::from(u8::from(asks));
        seen.observe(gap);
    }
    ran
}

fn tuned(gaps: &[u64], rule: Rule) -> u64 {
    let total = |after: u64| gaps.iter().map(|&gap| cost(gap, B, after)).sum::<u128>();
    (rule.earliest()..=rule.latest()).step_by(10).min_by_key(|&after| total(after)).unwrap_or(B)
}

/// The first half is the visit that leaves a number; an eighth of the work proves it;
/// the rest is lived with it and without it.
fn inheritance(kind: &str, first: &[u64], later: &[u64]) {
    let worst = Worst::from_milli(3000).expect("a declared worst case");
    let rule = Rule { break_even: B, worst };
    let policy =
        Policy { worst, rungs: 4, luck_bits: 5, away: 1, longest_away: 8, patience: 3, practice_milli: 50 };
    let number = tuned(first, rule);
    let (check, rest) = later.split_at(later.len() / 4);
    let samples: Vec<Sample> = check
        .iter()
        .enumerate()
        .map(|(i, &gap)| Sample {
            saved: cost(gap, B, B) as i128 - cost(gap, B, number) as i128,
            paid: 0,
            evidence: i.to_string(),
        })
        .collect();
    let proof = gain(&samples, saving_range(B, (B, B), (number, number)), 5, 1);
    let tag = Tag {
        name: "tuned".into(),
        sentence: "Sleep after this time.".into(),
        by: Adviser { kind: Kind::Model, version: "made-up".into() },
        evidence: vec!["first half".into()],
        guard: vec![],
        learned: 0,
    };
    for percent in [0, 10, 20] {
        for (with_left, both) in [(false, false), (false, true), (true, false), (true, true)] {
            let mut kept = Leavings::new(1, 100).expect("a sound cap");
            if let Some(leaving) = Leaving::earned(number, tag.clone(), &proof).filter(|_| with_left) {
                kept.add(leaving);
            }
            let mut account = Account::new(policy).expect("a sound policy");
            let mut dice = Dice(7);
            let (mut stands, mut sum, mut floor, mut n) = (String::new(), Lines::default(), 0, 0);
            for gaps in rest.chunks_exact(WINDOW.min(rest.len() / 4)) {
                let asks = !matches!(account.stand(), Stand::Away { .. });
                let turns: Vec<Turn> = gaps
                    .iter()
                    .map(|&gap| {
                        n += 1;
                        let practised = practised(n, policy.practice_milli);
                        let asked = asks && !practised && gap > rule.earliest();
                        let hit = dice.roll() < 0.9;
                        let long = (Side::of(gap, B) == Side::Long) == hit;
                        Turn {
                            gap,
                            alone: B,
                            facts: Facts::new(),
                            said: match (asked, long) {
                                (true, true) => Some(Side::Long),
                                (true, false) if both => Some(Side::Short),
                                _ => None,
                            },
                            told_at: rule.earliest(),
                            paid: if asked { percent * B / 100 } else { 0 },
                            evidence: n.to_string(),
                            practised: practised.then(|| cost(gap, B, B) as u64),
                        }
                    })
                    .collect();
                let closed = account.close(&turns, B, 1, &mut kept, n);
                stands.push(match closed.before {
                    Stand::Shadow { .. } => 's',
                    Stand::Away { .. } => '-',
                    Stand::Earned { rung } => char::from_digit(rung, 10).unwrap_or('+'),
                });
                if closed.invite {
                    stands.push('!');
                }
                floor += closed.lines.floor.unwrap_or(0);
                sum = Lines {
                    alone: sum.alone + closed.lines.alone,
                    away: sum.away + closed.lines.away,
                    present: sum.present + closed.lines.present,
                    paid: sum.paid + closed.lines.paid,
                    floor: None,
                };
            }
            let share = |part: i128| 100.0 * part as f64 / sum.alone as f64;
            println!(
                "{kind}\t{percent}\t{}\t{}\t{:.1}\t{:.1}\t{:.1}\t{}",
                if both { "both" } else { "long-only" },
                kept.all().first().map_or("-".into(), |left| left.value().to_string()),
                share(sum.inheritance()),
                share(sum.visit()),
                share(floor),
                stands.chars().take(36).collect::<String>(),
            );
        }
    }
}

fn main() {
    let made = |seed: u64, mut next: Box<dyn FnMut(&mut Dice) -> f64>| -> Vec<u64> {
        let mut dice = Dice(seed);
        (0..MADE).map(|_| next(&mut dice).min(1e7) as u64).collect()
    };
    let recorded = include_str!("../vectors/gaps-recorded.txt")
        .lines()
        .map(|line| line.parse().expect("one number on each line"))
        .collect();
    let kinds: [(&str, Vec<u64>); 5] = [
        ("recorded", recorded),
        ("timer", made(1, Box::new(|d| 600.0 * (0.9 + 0.2 * d.roll())))),
        (
            "two-kinds",
            made(2, Box::new(|d| {
                let mean = if d.roll() < 0.7 { 30.0 } else { 3600.0 };
                d.exponential(mean)
            })),
        ),
        ("memoryless", made(3, Box::new(|d| d.exponential(300.0)))),
        ("heavy-tail", made(4, Box::new(|d| 20.0 / (1.0 - d.roll()).powf(1.0 / 1.1)))),
    ];
    let unit = B as f64 / 100.0;
    println!("kind\trule\tworst\tright\talone\thistory\tcalls_start\tcalls_differ\tstops_start\tstops_differ\tnet_per_gap_differ@0/5/10/20/30/50\tnet_per_gap_worth@same\tcalls_worth@same");
    for (kind, gaps) in &kinds {
        let count = gaps.len() as f64;
        let best = gaps.iter().map(|&gap| best_cost(gap, B) as f64).sum::<f64>();
        for (worst, long_only) in
            [(2250, false), (3000, false), (5000, false), (3000, true), (5000, true)]
        {
            let weight = Worst::from_milli(worst).expect("a declared worst case").weight();
            let how = How { weight, long_only };
            let alone = run(gaps, how, false, When::Never, 0.0, 0.0).cost;
            let learned = run(gaps, how, true, When::Never, 0.0, 0.0).cost;
            let history = learned < alone;
            let free = alone.min(learned);
            for right in [1.0, 0.9, 0.7] {
                let start = run(gaps, how, history, When::Start, right, 0.0);
                let differ = run(gaps, how, history, When::Differ, right, 0.0);
                let stops = |ran: &Ran| (free - ran.cost) / ran.calls / unit;
                let net = |ran: &Ran, price: f64| {
                    format!("{:.1}", (free - ran.cost - ran.calls * price * unit) / count / unit)
                };
                let tested =
                    PRICES.map(|price| run(gaps, how, history, When::Worth, right, price * unit));
                let list = |items: Vec<String>| items.join("/");
                println!(
                    "{kind}\t{}\t{}\t{right}\t{:.3}\t{:.3}\t{:.2}\t{:.2}\t{:.1}\t{:.1}\t{}\t{}\t{}",
                    if long_only { "long-only" } else { "both" },
                    worst as f64 / 1000.0,
                    alone / best,
                    learned / best,
                    start.calls / count,
                    differ.calls / count,
                    stops(&start),
                    stops(&differ),
                    list(PRICES.iter().map(|&price| net(&differ, price)).collect()),
                    list(PRICES.iter().zip(&tested).map(|(&p, ran)| net(ran, p)).collect()),
                    list(tested.iter().map(|ran| format!("{:.2}", ran.calls / count)).collect()),
                );
            }
        }
    }
    println!("\nkind\tprice\trule\tleft\tinheritance_percent_of_alone\tvisit_percent_of_alone\tfloor_percent_of_alone\tstands");
    for (kind, gaps) in &kinds {
        let (first, later) = gaps.split_at(gaps.len() / 2);
        inheritance(kind, first, later);
    }
    let (first, later) = kinds[2].1.split_at(MADE / 2);
    let broken: Vec<u64> = later
        .iter()
        .enumerate()
        .map(|(i, &gap)| if i < MADE / 4 { gap } else { 160 + gap % 130 })
        .collect();
    inheritance("breaks", first, &broken);
}
