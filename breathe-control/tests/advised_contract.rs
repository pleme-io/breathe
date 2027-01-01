#![allow(clippy::large_enum_variant, clippy::needless_pass_by_value, clippy::too_many_lines)]
#![allow(clippy::unnecessary_wraps)]

use breathe_control::advised::{
    About, Account, Added, Adviser, Age, Budget, Choice, Claim, Expected, Facts, Fault, Gain,
    History, Kind, Leaving, Leavings, Mode, Mute, NoAdvice, Policy, Presence, Question, Rule, Said,
    Sample, Seat, Seen, Shape, Side, Sign, Stand, Tag, Trust, Turn, Waiting, When, Window, Worst,
    best_cost, cost, gain, mode, patient, practised, saving_range,
};
use std::fmt::Debug;
use std::path::Path;

fn held_to(rule: &str, note: &str, cases: &[String]) {
    let file = format!("contract/advised/vectors/{rule}.json");
    let now = format!(
        "{{\n  \"contract\": \"advised\",\n  \"revision\": \"1.1\",\n  \"kind\": {rule:?},\n  \"note\": {note:?},\n  \"cases\": [\n    {}\n  ]\n}}\n",
        cases.join(",\n    ")
    );
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(&file);
    if std::env::var_os("UPDATE_VECTORS").is_some() {
        std::fs::write(&path, &now).expect("the vectors are written");
    }
    let held = std::fs::read_to_string(&path).expect("the vectors are in the repository");
    assert!(
        held == now,
        "{file} is not what the code decides; run again with UPDATE_VECTORS=1 after a change that was meant"
    );
}

fn object<const N: usize>(fields: [(&str, Option<String>); N]) -> String {
    let fields: Vec<String> = fields
        .into_iter()
        .filter_map(|(name, value)| value.map(|value| format!("{name:?}: {value}")))
        .collect();
    format!("{{{}}}", fields.join(", "))
}

fn list(items: impl IntoIterator<Item = String>) -> String {
    format!("[{}]", items.into_iter().collect::<Vec<_>>().join(", "))
}

fn num(value: impl ToString) -> Option<String> {
    Some(value.to_string())
}

fn text(value: &str) -> Option<String> {
    Some(format!("{value:?}"))
}

fn word(name: impl Debug) -> Option<String> {
    let mut out = String::new();
    for letter in format!("{name:?}").chars() {
        if letter.is_uppercase() && !out.is_empty() {
            out.push('-');
        }
        out.extend(letter.to_lowercase());
    }
    text(&out)
}

fn about(about: &About) -> Option<String> {
    Some(object([("question", word(about.question)), ("subject", text(&about.subject))]))
}

fn adviser(by: &Adviser) -> String {
    object([("kind", word(by.kind)), ("version", text(&by.version))])
}

fn claim(claim: &Claim) -> String {
    let value = match claim.value {
        Said::Gap(ticks) => object([("gap_ms", num(ticks))]),
        Said::Demand(amount) => object([("demand", num(amount))]),
    };
    object([
        ("about", about(&claim.about)),
        ("value", Some(value)),
        ("sure_milli", num(claim.sure_milli)),
        ("made_ms", num(claim.made)),
        ("until_ms", num(claim.until)),
        ("by", Some(adviser(&claim.by))),
        ("paid_nano", num(claim.paid)),
        ("evidence", text(&claim.evidence)),
    ])
}

fn no_advice(why: NoAdvice) -> String {
    let (why, fault) = match why {
        NoAdvice::Silent => ("silent", None),
        NoAdvice::Malformed(fault) => (
            "malformed",
            Some(match fault {
                Fault::Shape => "shape",
                Fault::WrongType => "value",
                Fault::SureOutOfRange => "sure",
                Fault::EndsBeforeMade => "ends-before-made",
                Fault::LivesTooLong => "lives-too-long",
                Fault::NoVersion => "no-version",
                Fault::NoEvidence => "no-evidence",
            }),
        ),
        NoAdvice::Foreign => ("foreign", None),
        NoAdvice::Future => ("future", None),
        NoAdvice::Old => ("old", None),
    };
    object([("why", text(why)), ("fault", fault.and_then(text))])
}

#[test]
fn advice_passes_one_door() {
    let model = |version: &str| Adviser { kind: Kind::Model, version: version.into() };
    let asks = |question, subject: &str| About { question, subject: subject.into() };
    let gap = asks(Question::NextGap, "web");
    let demand = asks(Question::NextDemand, "web");
    let history = Adviser { kind: Kind::History, version: "histogram-1".into() };
    let asked = |about: &About| Expected {
        about: about.clone(),
        advisers: vec![model("m1"), history.clone()],
        longest_life: 1000,
    };
    let good = Claim {
        about: gap.clone(),
        value: Said::Gap(540_000),
        sure_milli: 800,
        made: 5000,
        until: 6000,
        by: model("m1"),
        paid: 7,
        evidence: "sha256:1".into(),
    };
    let person = Adviser { kind: Kind::Person, version: "m1".into() };
    let wrong_demand = Claim { value: Said::Demand(9), ..good.clone() };
    let typed: Vec<(&str, &About, Option<Claim>, u64)> = vec![
        ("silent", &gap, None, 5000),
        ("first-tick", &gap, Some(good.clone()), 5000),
        ("last-tick", &gap, Some(good.clone()), 6000),
        ("future", &gap, Some(good.clone()), 4999),
        ("old", &gap, Some(good.clone()), 6001),
        ("history-is-an-adviser", &gap, Some(Claim { by: history.clone(), paid: 0, ..good.clone() }), 5000),
        ("demand", &demand, Some(Claim { about: demand.clone(), ..wrong_demand.clone() }), 5000),
        ("wrong-value", &gap, Some(wrong_demand.clone()), 5000),
        ("sure-at-most-1000", &gap, Some(Claim { sure_milli: 1000, ..good.clone() }), 5000),
        ("too-sure", &gap, Some(Claim { sure_milli: 1001, ..good.clone() }), 5000),
        ("ends-before-made", &gap, Some(Claim { until: 4999, ..good.clone() }), 5000),
        ("lives-too-long", &gap, Some(Claim { until: 6001, ..good.clone() }), 5000),
        ("no-version", &gap, Some(Claim { by: model(""), ..good.clone() }), 5000),
        ("no-evidence", &gap, Some(Claim { evidence: String::new(), ..good.clone() }), 5000),
        ("other-workload", &gap, Some(Claim { about: asks(Question::NextGap, "db"), ..good.clone() }), 5000),
        ("other-question", &gap, Some(Claim { about: demand.clone(), ..wrong_demand.clone() }), 5000),
        ("other-version", &gap, Some(Claim { by: model("m2"), ..good.clone() }), 5000),
        ("other-kind", &gap, Some(Claim { by: person, ..good.clone() }), 5000),
        ("malformed-before-foreign", &gap, Some(Claim { by: model(""), until: 0, ..good.clone() }), 5000),
        ("foreign-before-old", &gap, Some(Claim { by: model("m2"), ..good.clone() }), 9000),
    ];
    let case = |id: &str, asked: &Expected, now: u64, advice: String, why: Option<String>| {
        let asked = object([
            ("about", about(&asked.about)),
            ("advisers", Some(list(asked.advisers.iter().map(adviser)))),
            ("longest_life_ms", num(asked.longest_life)),
        ]);
        object([
            ("id", text(id)),
            ("expected", Some(asked)),
            ("now_ms", num(now)),
            ("advice", Some(advice)),
            ("no_advice", why),
        ])
    };
    let mut cases: Vec<String> = typed
        .iter()
        .map(|(id, about, sent, now)| {
            let asked = asked(about);
            let why = asked.admit(sent.as_ref(), *now).err().map(no_advice);
            case(id, &asked, *now, sent.as_ref().map_or("null".into(), claim), why)
        })
        .collect();
    let shape = || Some(no_advice(NoAdvice::Malformed(Fault::Shape)));
    let whole = claim(&good);
    for (id, sent) in [
        ("missing-field", whole.replace(", \"paid_nano\": 7", "")),
        ("unknown-field", whole.replace("\"paid_nano\": 7", "\"paid_nano\": 7, \"note\": \"x\"")),
        ("negative-price", whole.replace("\"paid_nano\": 7", "\"paid_nano\": -7")),
        ("unknown-kind", whole.replace("\"model\"", "\"oracle\"")),
        ("text-for-a-number", whole.replace("540000", "\"540000\"")),
        ("not-an-object", "\"soon\"".into()),
    ] {
        assert_ne!(sent, whole, "{id}");
        cases.push(case(id, &asked(&gap), 5000, sent, shape()));
    }
    for (id, value) in [
        ("no-value", "{}"),
        ("two-values", "{\"gap_ms\": 540000, \"demand\": 9}"),
    ] {
        let sent = whole.replace("{\"gap_ms\": 540000}", value);
        let why = no_advice(NoAdvice::Malformed(Fault::WrongType));
        cases.push(case(id, &asked(&gap), 5000, sent, Some(why)));
    }
    held_to("advice", "Admit advice at now_ms. no_advice is missing when it is admitted.", &cases);
}

#[test]
fn every_input_has_one_mode() {
    let presences = [
        Presence::Off,
        Presence::Absent,
        Presence::Declared,
        Presence::Reachable,
        Presence::Unreachable,
        Presence::Blind,
        Presence::OverBudget,
    ];
    let mut cases = vec![];
    for declared in [false, true] {
        for presence in presences {
            for been_here in [false, true] {
                for trust in [Trust::Unearned, Trust::Earned, Trust::Lost] {
                    for budget in [Budget::Open, Budget::Spent] {
                        for age in [Age::Fresh, Age::Old, Age::Missing] {
                            let seen = Seen { declared, presence, been_here, trust, budget, age };
                            let given = object([
                                ("declared", num(declared)),
                                ("presence", word(presence)),
                                ("been_here", num(been_here)),
                                ("trust", word(trust)),
                                ("budget", word(budget)),
                                ("age", word(age)),
                            ]);
                            cases.push(object([("seen", Some(given)), ("mode", word(mode(seen)))]));
                        }
                    }
                }
            }
        }
    }
    assert_eq!(cases.len(), 504);
    held_to("mode", "Every input there is, each with its one mode.", &cases);
}

fn sleep_rule(rule: Rule) -> Option<String> {
    let worst = num(rule.worst.milli());
    Some(object([("break_even_ms", num(rule.break_even)), ("worst_milli", worst)]))
}

fn declared(milli: u64) -> Worst {
    Worst::from_milli(milli).expect("a declared worst case")
}

#[test]
fn sleep_is_chosen_inside_its_limits() {
    let mut cases = vec![];
    for (worst, allowed) in [(2000, 2000), (3000, 2000), (3000, 2250), (3000, 3000), (3333, 3333)] {
        for break_even in [0, 7, 300_000] {
            let rule = Rule { break_even, worst: declared(worst) };
            for mode in [Mode::Alone, Mode::Shadow, Mode::Advised, Mode::Away, Mode::Blind] {
                for (alone, left) in [
                    (break_even, None),
                    (5 * break_even, None),
                    (break_even, Some(0)),
                    (break_even, Some(break_even * 2 / 3)),
                    (break_even, Some(1 << 53)),
                ] {
                    for said in [None, Some(Side::Long), Some(Side::Short)] {
                        let Choice { after, from } =
                            rule.choose(mode, alone, left, declared(allowed).weight(), said);
                        let asked = object([
                            ("rule", sleep_rule(rule)),
                            ("mode", word(mode)),
                            ("alone_ms", num(alone)),
                            ("left_ms", left.and_then(num)),
                            ("allowed_milli", num(allowed)),
                            ("said", said.and_then(word)),
                        ]);
                        let choice = object([("after_ms", num(after)), ("from", word(from))]);
                        cases.push(object([("question", Some(asked)), ("choice", Some(choice))]));
                    }
                }
            }
        }
    }
    let note = "Choose when to sleep. Shadow, away and blind choose alike; alone does not hear left_ms.";
    held_to("sleep", note, &cases);
}

#[test]
fn a_gap_has_a_cost_and_a_bound() {
    let mut cases = vec![];
    for worst in [2000, 2500, 3000, 3333] {
        for break_even in [0, 1, 7, 300_000] {
            let rule = Rule { break_even, worst: declared(worst) };
            let weight = rule.worst.weight();
            for said in [None, Some(Side::Long), Some(Side::Short)] {
                let after = rule.choose(Mode::Advised, break_even, None, weight, said).after;
                for gap in [0, 1, break_even, break_even + 1, after, after + 1, 20 * break_even] {
                    let (paid, best) = (cost(gap, break_even, after), best_cost(gap, break_even));
                    assert!(paid * 1000 <= u128::from(worst) * best);
                    cases.push(object([
                        ("rule", sleep_rule(rule)),
                        ("said", said.and_then(word)),
                        ("gap_ms", num(gap)),
                        ("after_ms", num(after)),
                        ("cost_ms", num(paid)),
                        ("best_ms", num(best)),
                    ]));
                }
            }
        }
    }
    let note = "Mode advised, nothing left, allowed = worst. cost_ms * 1000 <= worst_milli * best_ms in every case.";
    held_to("cost", note, &cases);
}

#[test]
fn history_speaks_or_says_why_not() {
    let shape =
        Shape { bin: 10, bins: 100, low_milli: 100, high_milli: 900, least: 10, memory: 1000 };
    let halves = Shape { low_milli: 250, high_milli: 750, least: 4, memory: 12, ..shape };
    let cases: Vec<String> = [
        ("nobody-yet", shape, vec![], 300),
        ("too-few", shape, vec![(600, 9)], 300),
        ("all-long", shape, vec![(605, 10)], 300),
        ("all-short", shape, vec![(25, 10)], 300),
        ("two-kinds", shape, vec![(25, 10), (600, 10)], 300),
        ("at-break-even", shape, vec![(300, 10)], 300),
        ("just-under", shape, vec![(299, 10)], 300),
        ("bin-holds-break-even", shape, vec![(295, 10)], 299),
        ("one-odd-of-ten-stays", shape, vec![(5, 1), (605, 9)], 300),
        ("one-odd-of-eleven-falls-out", shape, vec![(5, 1), (605, 10)], 300),
        ("beyond-the-last-bin", shape, vec![(1_000_000, 10)], 300),
        ("beyond-the-last-bin-and-break-even", shape, vec![(1_000_000, 10)], 2000),
        ("old-days-fade", halves, vec![(25, 11), (600, 9)], 300),
        ("old-days-not-yet", halves, vec![(25, 11), (600, 2)], 300),
    ]
    .into_iter()
    .map(|(id, shape, seen, break_even)| {
        let mut history = History::new(shape).expect("a sound shape");
        for &(gap, times) in &seen {
            (0..times).for_each(|_| history.observe(gap));
        }
        let (gap, mute) = match history.next_gap(break_even) {
            Ok(gap) => (num(gap), None),
            Err(Mute::TooFew) => (None, text("too-few")),
            Err(Mute::TooWide) => (None, text("too-wide")),
        };
        let window = history.window().ok().map(|Window { low, high }| {
            object([("low_ms", num(low)), ("high_ms", high.and_then(num))])
        });
        let shape = object([
            ("bin_ms", num(shape.bin)),
            ("bins", num(shape.bins)),
            ("low_milli", num(shape.low_milli)),
            ("high_milli", num(shape.high_milli)),
            ("least", num(shape.least)),
            ("memory", num(shape.memory)),
        ]);
        object([
            ("id", text(id)),
            ("shape", Some(shape)),
            ("gaps", Some(list(seen.iter().map(|(gap, times)| format!("[{gap}, {times}]"))))),
            ("break_even_ms", num(break_even)),
            ("answer", Some(object([("gap_ms", gap), ("mute", mute), ("window", window)]))),
        ])
    })
    .collect();
    held_to("history", "gaps are [gap_ms, how many times in a row], in order.", &cases);
}

fn gained(gain: &Gain) -> String {
    object([
        ("saved_nano", num(gain.saved)),
        ("paid_nano", num(gain.paid)),
        ("witnesses", num(gain.witnesses)),
        ("lower_nano", gain.lower.and_then(num)),
    ])
}

fn sample(sample: &Sample) -> String {
    object([
        ("saved_nano", num(sample.saved)),
        ("paid_nano", num(sample.paid)),
        ("evidence", text(&sample.evidence)),
    ])
}

fn samples(count: i128, sources: i128, saved: impl Fn(i128) -> i128, paid: u64) -> Vec<Sample> {
    (0..count)
        .map(|i| Sample { saved: saved(i), paid, evidence: format!("e{}", i % sources) })
        .collect()
}

#[test]
fn a_gain_is_counted_without_luck() {
    let wave = |unit: i128| move |i: i128| unit * ((i * 7) % 11 - 3);
    let cases: Vec<String> = [
        ("nobody", vec![], 600, 5, 1),
        ("one-witness", samples(1, 1, wave(9), 0), 600, 5, 1),
        ("one-source-many-places", samples(10, 1, wave(9), 0), 600, 5, 1),
        ("two-witnesses", samples(2, 2, wave(9), 0), 600, 5, 1),
        ("no-scatter", samples(20, 20, |_| 50, 0), 60, 5, 1),
        ("scatter", samples(40, 40, wave(1000), 3), 11_000, 5, 1),
        ("the-same-from-eight-sources", samples(40, 8, wave(1000), 3), 11_000, 5, 1),
        ("four-tries", samples(40, 40, wave(1000), 3), 11_000, 5, 4),
        ("five-tries-count-as-eight", samples(40, 40, wave(1000), 3), 11_000, 5, 5),
        ("less-luck", samples(40, 40, wave(1000), 3), 11_000, 10, 1),
        ("large", samples(40, 40, wave(2_000_000_000_003), 999), 22_000_000_000_033, 5, 4),
        ("harm", samples(20, 20, |i| -i, 1), 20, 5, 1),
    ]
    .into_iter()
    .map(|(id, samples, range, luck_bits, tries)| {
        object([
            ("id", text(id)),
            ("samples", Some(list(samples.iter().map(sample)))),
            ("range_nano", num(range)),
            ("luck_bits", num(luck_bits)),
            ("tries", num(tries)),
            ("gain", Some(gained(&gain(&samples, range, luck_bits, tries)))),
        ])
    })
    .collect();
    held_to("gain", "lower_nano is missing when it cannot be said; then nothing is proven.", &cases);
}

#[test]
fn a_saving_has_a_range() {
    let cases: Vec<String> = [
        (300, (300, 300), (150, 600)),
        (300, (300, 300), (300, 300)),
        (300, (150, 300), (150, 600)),
        (300, (700, 900), (100, 2000)),
        (0, (0, 0), (0, 0)),
    ]
    .into_iter()
    .map(|(break_even, from, to)| {
        let pair = |pair: (u64, u64)| Some(format!("[{}, {}]", pair.0, pair.1));
        object([
            ("break_even_ms", num(break_even)),
            ("from_ms", pair(from)),
            ("to_ms", pair(to)),
            ("range_ms", num(saving_range(break_even, from, to))),
        ])
    })
    .collect();
    held_to("range", "from_ms and to_ms are [first, last] moment of sleep.", &cases);
}

const POLICY: Policy =
    Policy { worst: Worst::ALONE, rungs: 4, luck_bits: 5, away: 2, longest_away: 8, patience: 3, practice_milli: 50 };

fn stand(stand: Stand) -> Option<String> {
    Some(match stand {
        Stand::Shadow { unproven } => object([("name", text("shadow")), ("unproven", num(unproven))]),
        Stand::Earned { rung } => object([("name", text("earned")), ("rung", num(rung))]),
        Stand::Away { windows } => object([("name", text("away")), ("windows", num(windows))]),
    })
}

fn leaving(name: &str, value: u64, saved: i128, guard: &[(&str, When, i64)]) -> Leaving<u64> {
    let tag = Tag {
        name: name.into(),
        sentence: "Sleep at this moment.".into(),
        by: Adviser { kind: Kind::Model, version: "m1".into() },
        evidence: vec!["sha256:1".into(), "sha256:2".into()],
        guard: guard
            .iter()
            .map(|&(fact, when, than)| Sign { fact: fact.into(), when, than })
            .collect(),
        learned: 1000,
    };
    let proof = gain(&samples(400, 400, |_| saved, 0), 1, 5, 1);
    Leaving::earned(value, tag, &proof).expect("a proven gain")
}

fn left(one: &Leaving<u64>) -> String {
    let (tag, (used, passed_over, last_used)) = (one.tag(), one.uses());
    let guard = tag.guard.iter().map(|sign| {
        object([("fact", text(&sign.fact)), ("when", word(sign.when)), ("than", num(sign.than))])
    });
    let evidence = tag.evidence.iter().map(|case| format!("{case:?}"));
    object([
        ("name", text(&tag.name)),
        ("sentence", text(&tag.sentence)),
        ("tuned", Some(object([("after_ms", num(one.value()))]))),
        ("by", Some(adviser(&tag.by))),
        ("evidence", Some(list(evidence))),
        ("guard", Some(list(guard))),
        ("learned_ms", num(tag.learned)),
        ("kept_for", Some(gained(one.gains().0))),
        ("latest", Some(gained(one.gains().1))),
        ("used", num(used)),
        ("passed_over", num(passed_over)),
        ("last_used_ms", last_used.and_then(num)),
        ("worth", word(one.worth())),
    ])
}

fn all_left(kept: &Leavings<u64>, cap: usize, least_uses: u64) -> String {
    object([
        ("kind", text("sleep-after")),
        ("cap", num(cap)),
        ("least_uses", num(least_uses)),
        ("all", Some(list(kept.all().iter().map(left)))),
    ])
}

fn known(facts: &Facts) -> Option<String> {
    let facts: Vec<String> = facts.iter().map(|(name, fact)| format!("{name:?}: {fact}")).collect();
    Some(format!("{{{}}}", facts.join(", ")))
}

fn facts<const N: usize>(known: [(&str, i64); N]) -> Facts {
    known.into_iter().map(|(name, fact)| (name.into(), fact)).collect()
}

fn turn(gap: u64, said: Option<Side>, paid: u64) -> Turn {
    Turn {
        gap,
        alone: 300,
        facts: Facts::new(),
        said,
        told_at: 0,
        paid,
        evidence: format!("g{gap}"),
        practised: None,
    }
}

fn turned(turn: &Turn) -> String {
    object([
        ("gap_ms", num(turn.gap)),
        ("alone_ms", num(turn.alone)),
        ("facts", known(&turn.facts)),
        ("said", turn.said.and_then(word)),
        ("told_at_ms", num(turn.told_at)),
        ("paid_nano", num(turn.paid)),
        ("evidence", text(&turn.evidence)),
        ("practised_ms", turn.practised.and_then(num)),
    ])
}

struct Run {
    id: &'static str,
    policy: Policy,
    cap: usize,
    least_uses: u64,
    left: Vec<Leaving<u64>>,
    windows: Vec<(Vec<Turn>, u32)>,
}

fn runs() -> Vec<Run> {
    let (long, short) = (Some(Side::Long), Some(Side::Short));
    let right = |paid| vec![turn(30, short, paid), turn(2000, long, paid)];
    let wrong = vec![turn(30, long, 0), turn(2000, short, 0)];
    let silent = vec![turn(30, None, 0), turn(2000, None, 0)];
    let late = vec![
        Turn { told_at: 200, ..turn(2000, long, 1) },
        Turn { told_at: 301, ..turn(2001, long, 1) },
    ];
    let changed = vec![turn(250, None, 0), turn(251, None, 0)];
    let history = vec![turn(30, None, 0), Turn { alone: 280, ..turn(2000, long, 0) }];
    let busy = |line, turn| Turn { facts: facts([("line", line)]), ..turn };
    let mixed = vec![
        busy(1, turn(250, None, 0)),
        busy(9, turn(2000, None, 0)),
        busy(9, turn(2001, None, 0)),
        busy(9, turn(2002, None, 0)),
        turn(2003, None, 0),
    ];
    let practice = vec![
        turn(30, short, 0),
        turn(2000, long, 0),
        Turn { practised: Some(600), ..turn(2001, None, 0) },
        Turn { practised: Some(41), ..turn(40, None, 0) },
    ];
    let times = |times: u32, window: &Vec<Turn>| vec![(window.clone(), 200_u32); times as usize];
    let whole = Policy { worst: declared(3000), ..POLICY };
    let plain = |id, windows| Run { id, policy: whole, cap: 2, least_uses: 1, left: vec![], windows };
    let tuned = |value, saved| vec![leaving("tuned", value, saved, &[])];
    let with = |id, left, windows| Run { left, ..plain(id, windows) };
    vec![
        plain("rises-one-rung-a-window", times(6, &right(0))),
        plain("loses-all-in-one-window", [times(4, &right(0)), times(4, &wrong)].concat()),
        plain("looks-again-ever-later", times(20, &wrong)),
        plain("price-below-gain", times(6, &right(40))),
        plain("price-above-gain", times(3, &right(160))),
        plain("first-rung-that-pays", vec![(right(100), 2000), (right(100), 2000)]),
        plain("luck-halves", [times(4, &right(0)), vec![(right(0), 10); 4]].concat()),
        plain("a-paid-shadow-that-proves-nothing-ends", vec![(right(1), 10); 6]),
        plain("a-free-shadow-may-stay", vec![(right(0), 10); 4]),
        plain("silence-judges-nobody", times(2, &silent)),
        plain("late-advice", times(3, &late)),
        Run { policy: POLICY, ..plain("no-room-to-trust", times(2, &right(0))) },
        plain("history-below-advice", times(3, &history)),
        plain("practised-work-is-the-floor", times(3, &practice)),
        with("left-beside-a-visit", tuned(250, 50), times(6, &right(3))),
        with("left-makes-the-visit-needless", tuned(150, 150), times(2, &right(20))),
        with("left-outside-its-limits", tuned(7, 150), times(2, &silent)),
        with("left-fades", tuned(200, 201), times(2, &silent)),
        Run {
            policy: Policy { away: 8, ..whole },
            ..with(
                "away-falls-below-alone-and-is-repaired",
                tuned(200, 100),
                [times(1, &wrong), times(1, &silent), times(2, &changed), times(1, &silent)].concat(),
            )
        },
        Run {
            least_uses: 1000,
            ..with("a-young-one-is-not-judged-too-early", tuned(200, 100), times(4, &changed))
        },
        with(
            "only-the-one-that-hurts-is-dropped",
            vec![
                leaving("quiet-line", 160, 150, &[("line", When::Above, 3)]),
                leaving("long-line", 200, 100, &[("line", When::Below, 2)]),
            ],
            times(2, &mixed),
        ),
    ]
}

#[test]
fn an_account_keeps_or_sends_away() {
    let cases: Vec<String> = runs()
        .into_iter()
        .map(|Run { id, policy, cap, least_uses, left, windows }| {
            let mut account = Account::new(policy).expect("a sound policy");
            let mut kept = Leavings::new(cap, least_uses).expect("a sound cap");
            for one in left {
                assert_eq!(kept.add(one), Added::Room);
            }
            let given = all_left(&kept, cap, least_uses);
            let windows: Vec<String> = windows
                .iter()
                .zip(1_u64..)
                .map(|((turns, copies), window)| {
                    let all: Vec<Turn> = (0..*copies)
                        .flat_map(|copy| {
                            turns.iter().map(move |turn| Turn {
                                evidence: format!("{}#{copy}", turn.evidence),
                                ..turn.clone()
                            })
                        })
                        .collect();
                    let now = 10_000 * window;
                    let closed = account.close(&all, 300, 2, &mut kept, now);
                    let lines = object([
                        ("alone_nano", num(closed.lines.alone)),
                        ("away_nano", num(closed.lines.away)),
                        ("present_nano", num(closed.lines.present)),
                        ("paid_nano", num(closed.lines.paid)),
                        ("floor_nano", closed.lines.floor.and_then(num)),
                    ]);
                    let judged = closed.leavings.iter().map(|one| {
                        object([
                            ("name", text(&one.name)),
                            ("gain", Some(gained(&one.gain))),
                            ("worth", word(one.worth)),
                        ])
                    });
                    let answer = object([
                        ("before", stand(closed.before)),
                        ("after", stand(closed.after)),
                        ("lines", Some(lines)),
                        ("visit", closed.visit.as_ref().map(gained)),
                        ("leavings", Some(list(judged))),
                        ("invite", num(closed.invite)),
                    ]);
                    let uses = kept.all().iter().map(|one| {
                        let (used, passed_over, _) = one.uses();
                        format!("[{used}, {passed_over}]")
                    });
                    object([
                        ("now_ms", num(now)),
                        ("turns", Some(list(turns.iter().map(turned)))),
                        ("copies", num(copies)),
                        ("closed", Some(answer)),
                        ("allowed_milli", num(account.allowed().milli())),
                        ("trust", word(account.trust())),
                        ("uses", Some(list(uses))),
                    ])
                })
                .collect();
            let policy = object([
                ("worst_milli", num(policy.worst.milli())),
                ("rungs", num(policy.rungs)),
                ("luck_bits", num(policy.luck_bits)),
                ("away_windows", num(policy.away)),
                ("longest_away_windows", num(policy.longest_away)),
                ("patience_windows", num(policy.patience)),
                ("practice_milli", num(policy.practice_milli)),
            ]);
            object([
                ("id", text(id)),
                ("policy", Some(policy)),
                ("break_even_ms", num(300)),
                ("nano_per_ms", num(2)),
                ("leavings", Some(given)),
                ("windows", Some(format!("[\n      {}\n    ]", windows.join(",\n      ")))),
            ])
        })
        .collect();
    let note = "One account through its windows, from stand shadow. Each window holds its turns copied `copies` times in order; copy k (from 0) of a turn has the evidence <evidence>#k. allowed_milli, trust and uses ([used, passed_over] of each leaving, in the order of closed.leavings) are read after the window.";
    held_to("account", note, &cases);
}

enum Step {
    Add(Leaving<u64>),
    Pick(Facts),
    Close(Vec<(&'static str, Seat)>),
}

fn stepped(kept: &mut Leavings<u64>, step: Step, now: u64) -> String {
    let asked = match step {
        Step::Add(one) => {
            let given = left(&one);
            let (answer, pushed_out) = match kept.add(one) {
                Added::Room => ("room", None),
                Added::PushedOut(name) => ("pushed-out", text(&name)),
                Added::NameTaken => ("name-taken", None),
                Added::Weaker => ("weaker", None),
                Added::TooEarly => ("too-early", None),
            };
            let added = object([("answer", text(answer)), ("pushed_out", pushed_out)]);
            [("add", Some(given)), ("added", Some(added)), ("", None), ("", None)]
        }
        Step::Pick(facts) => {
            let picked = kept.pick(&facts);
            let passed_over = picked.passed_over.iter().map(|name| format!("{name:?}"));
            let answer = object([
                ("leaving", picked.leaving.and_then(|one| text(&one.tag().name))),
                ("passed_over", Some(list(passed_over))),
            ]);
            [("pick", known(&facts)), ("picked", Some(answer)), ("", None), ("", None)]
        }
        Step::Close(seats) => {
            let given = seats.iter().map(|(name, seat)| {
                object([
                    ("name", text(name)),
                    ("used", num(seat.used)),
                    ("passed_over", num(seat.passed_over)),
                    ("gain", Some(gained(&seat.gain))),
                ])
            });
            let given = list(given);
            let invite = kept.close(now, |one| {
                seats.iter().find(|(name, _)| *name == one.tag().name).expect("a seat for each").1
            });
            [("close", Some(given)), ("now_ms", num(now)), ("invite", num(invite)), ("", None)]
        }
    };
    let all = kept.all().iter().map(|one| {
        let (used, passed_over, last_used) = one.uses();
        object([
            ("name", text(&one.tag().name)),
            ("worth", word(one.worth())),
            ("used", num(used)),
            ("passed_over", num(passed_over)),
            ("last_used_ms", last_used.and_then(num)),
        ])
    });
    let [a, b, c, _] = asked;
    object([a, b, c, ("all", Some(list(all)))])
}

#[test]
fn leavings_are_guarded_capped_and_removed_by_results() {
    let seat = |used, count, saved: i128| Seat {
        used,
        passed_over: 1,
        gain: gain(&samples(count, count, |_| saved, 0), 150, 5, 1),
    };
    let plain = |name, saved| Step::Add(leaving(name, 200, saved, &[]));
    let both = |weak, strong| Step::Close(vec![("weak", weak), ("strong", strong)]);
    let runs: Vec<(&str, usize, u64, Vec<Step>)> = vec![
        (
            "guard-fails-then-the-next-way",
            3,
            1,
            vec![
                Step::Add(leaving("busy", 200, 90, &[("line", When::Below, 5)])),
                Step::Add(leaving("night", 200, 80, &[("hour", When::Above, 6), ("line", When::Above, 9)])),
                Step::Pick(facts([("line", 5), ("hour", 12)])),
                Step::Pick(facts([("line", 4), ("hour", 6)])),
                Step::Pick(facts([("line", 4), ("hour", 7)])),
                Step::Pick(facts([("line", 4)])),
                Step::Pick(facts([])),
            ],
        ),
        (
            "a-good-new-one-pushes-out-the-weakest",
            2,
            10,
            vec![
                plain("weak", 40),
                plain("strong", 80),
                both(seat(10, 400, 40), seat(10, 400, 80)),
                plain("equal", 40),
                plain("weak", 90),
                plain("better", 41),
                Step::Pick(facts([])),
            ],
        ),
        (
            "a-young-one-is-not-judged-too-early",
            2,
            10,
            vec![
                plain("weak", 40),
                plain("strong", 80),
                both(seat(9, 400, -40), seat(9, 400, 80)),
                plain("better", 90),
                both(seat(1, 400, -40), seat(0, 400, 80)),
                plain("better", 90),
            ],
        ),
        (
            "the-result-of-the-last-window-decides-who-is-weakest",
            2,
            1,
            vec![
                plain("weak", 40),
                plain("strong", 80),
                both(seat(5, 400, 60), seat(5, 400, 50)),
                plain("better", 55),
            ],
        ),
        (
            "fades-goes-aside-and-returns-with-proof-and-room",
            1,
            1,
            vec![
                plain("weak", 100),
                Step::Close(vec![("weak", seat(1, 400, 50))]),
                Step::Close(vec![("weak", seat(1, 400, 49))]),
                Step::Close(vec![("weak", seat(1, 400, 0))]),
                Step::Pick(facts([])),
                Step::Close(vec![("weak", seat(0, 3, 100))]),
                Step::Close(vec![("weak", seat(0, 400, 100))]),
                plain("strong", 120),
                both(seat(0, 400, 130), seat(1, 400, 120)),
                both(seat(0, 400, 130), seat(1, 400, -1)),
            ],
        ),
        (
            "nobody-looked-and-age-alone",
            1,
            1,
            vec![
                plain("weak", 100),
                Step::Close(vec![("weak", seat(5, 0, 0))]),
                Step::Close(vec![("weak", seat(0, 7, 60))]),
                Step::Close(vec![("weak", seat(0, 7, 49))]),
            ],
        ),
    ];
    let cases: Vec<String> = runs
        .into_iter()
        .map(|(id, cap, least_uses, steps)| {
            let mut kept = Leavings::new(cap, least_uses).expect("a sound cap");
            let given = all_left(&kept, cap, least_uses);
            let steps: Vec<String> = steps
                .into_iter()
                .zip(1_u64..)
                .map(|(step, n)| stepped(&mut kept, step, n * 1_000_000_000))
                .collect();
            let steps = format!("[\n      {}\n    ]", steps.join(",\n      "));
            object([("id", text(id)), ("leavings", Some(given)), ("steps", Some(steps))])
        })
        .collect();
    let note = "Steps on one empty set of leavings. `all` is the set after the step, in its order. A pick changes nothing: uses are counted when a window is closed.";
    held_to("leavings", note, &cases);
}

#[test]
fn a_gain_that_is_not_proven_leaves_nothing() {
    let cases: Vec<String> = [(400, 100), (5, 1), (400, 0), (400, -3), (1, 1000)]
        .into_iter()
        .map(|(count, saved)| {
            let gain = gain(&samples(count, count, |_| saved, 0), 150, 5, 1);
            let tag = leaving("tuned", 200, 100, &[]).tag().clone();
            let kept = Leaving::earned(200_u64, tag, &gain);
            object([("gain", Some(gained(&gain))), ("kept", num(kept.is_some()))])
        })
        .collect();
    held_to("kept", "Whether a visit may leave something for this gain.", &cases);
}

#[test]
fn a_share_of_work_is_practised() {
    let cases: Vec<String> = [0, 20, 50, 500, 1000]
        .into_iter()
        .map(|share| {
            let first = (0..10_000).filter(|n| practised(*n, share)).take(40);
            object([
                ("practice_milli", num(share)),
                ("first", Some(list(first.map(|n| n.to_string())))),
                ("of_10000", num((0..10_000).filter(|n| practised(*n, share)).count())),
            ])
        })
        .collect();
    let note = "Which pieces of work run as alone: the first (at most 40) numbers n from 0, and how many of 0 to 9999.";
    held_to("practice", note, &cases);
}

#[test]
fn what_still_grows_waits() {
    let chore = |name: &str, waited, worth, worth_next, overdue| Waiting {
        name: name.into(),
        waited,
        worth,
        worth_next,
        cost: 1000,
        overdue,
    };
    let all = vec![
        chore("grown", 9, 9000, 9010, false),
        chore("still-grows", 9, 9000, 9900, false),
        chore("at-zero", 8, 9000, 10_000, false),
        chore("fades", 4, 6000, 5900, false),
        chore("as-good-as-grown", 1, 8910, 8910, false),
        chore("costs-more-than-it-brings", 30, 900, 901, false),
        chore("just-done", 0, 0, 5000, false),
    ];
    let late = vec![
        chore("grown", 9, 9000, 9010, false),
        chore("late", 2, 100, 900, true),
        chore("later", 2, 100, 400, true),
    ];
    let cases: Vec<String> = [(&all, 9), (&all, 2), (&all, 0), (&late, 9), (&late, 1)]
        .into_iter()
        .map(|(chores, room)| {
            let given = chores.iter().map(|chore| {
                object([
                    ("name", text(&chore.name)),
                    ("waited", num(chore.waited)),
                    ("worth_nano", num(chore.worth)),
                    ("worth_next_nano", num(chore.worth_next)),
                    ("cost_nano", num(chore.cost)),
                    ("overdue", num(chore.overdue)),
                ])
            });
            let index = chores.iter().map(|chore| chore.index().to_string());
            let order = patient(chores, room).into_iter().map(|chore| format!("{:?}", chore.name));
            object([
                ("chores", Some(list(given))),
                ("room", num(room)),
                ("index_nano", Some(list(index))),
                ("order", Some(list(order))),
            ])
        })
        .collect();
    held_to("order", "index_nano is in the order of chores; order holds the names to do now.", &cases);
}
