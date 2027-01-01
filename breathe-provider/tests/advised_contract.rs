use breathe_control::advised as rule;
use breathe_provider::advised::{choose, policy, read_advice, sleep_leaving, wire};
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

fn contract() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../breathe-control/contract/advised")
}

fn read(name: &str) -> String {
    std::fs::read_to_string(contract().join(name)).unwrap_or_else(|why| panic!("{name}: {why}"))
}

fn cases(kind: &str) -> Vec<Value> {
    let file: Value = serde_json::from_str(&read(&format!("vectors/{kind}.json"))).unwrap();
    assert_eq!(file["contract"], wire::CONTRACT_NAME);
    assert_eq!(file["revision"], wire::CONTRACT_REVISION);
    assert_eq!(file["kind"], kind);
    let cases = file["cases"].as_array().unwrap().clone();
    assert!(!cases.is_empty());
    cases
}

fn typed<T>(value: &Value, decode: fn(&str) -> Result<T, Vec<String>>) -> T {
    decode(&value.to_string()).unwrap_or_else(|problems| panic!("{problems:?} in {value}"))
}

fn whole(value: &Value) -> u64 {
    value.as_u64().unwrap_or_else(|| panic!("{value} is not a whole number"))
}

#[test]
fn the_hashes_are_those_of_the_files() {
    let mut named = BTreeSet::new();
    for line in read("CONTRACT.b3").lines() {
        let (hash, name) = line.split_once("  ").unwrap();
        assert_eq!(blake3::hash(read(name).as_bytes()).to_string(), hash, "{name}");
        named.insert(name.to_string());
    }
    for entry in std::fs::read_dir(contract().join("vectors")).unwrap() {
        let name = format!("vectors/{}", entry.unwrap().file_name().to_string_lossy());
        assert!(named.contains(&name), "{name} has no hash");
    }
    assert!(named.contains("advised.schema.yaml"));
}

#[test]
fn advice_through_the_wire() {
    for case in cases("advice") {
        let expected: rule::Expected = typed(&case["expected"], wire::decode_expected).into();
        let claim = match &case["advice"] {
            Value::Null => Ok(None),
            sent => read_advice(&sent.to_string()).map(Some),
        };
        let why = claim
            .and_then(|claim| expected.admit(claim.as_ref(), whole(&case["now_ms"])))
            .err()
            .map(wire::NoAdvice::from);
        let wanted = case.get("no_advice").map(|why| typed(why, wire::decode_no_advice));
        assert_eq!(why, wanted, "{}", case["id"]);
    }
}

#[test]
fn modes_through_the_wire() {
    for case in cases("mode") {
        let mode = rule::mode(typed(&case["seen"], wire::decode_seen).into());
        assert_eq!(serde_json::to_value(wire::Mode::from(mode)).unwrap(), case["mode"], "{case}");
    }
}

#[test]
fn sleep_through_the_wire() {
    for case in cases("sleep") {
        let asked = typed(&case["question"], wire::decode_sleep_question);
        assert_eq!(choose(&asked), Some(typed(&case["choice"], wire::decode_sleep_choice)), "{case}");
    }
    let mut asked = typed(&cases("sleep")[0]["question"], wire::decode_sleep_question);
    asked.allowed_milli = 1_000_001;
    assert_eq!(choose(&asked), None);
}

#[test]
fn history_through_the_wire() {
    for case in cases("history") {
        let shape = typed(&case["shape"], wire::decode_shape).into();
        let mut history = rule::History::new(shape).unwrap();
        for pair in case["gaps"].as_array().unwrap() {
            (0..whole(&pair[1])).for_each(|_| history.observe(whole(&pair[0])));
        }
        let answer = history.next_gap(whole(&case["break_even_ms"]));
        let told = typed(&case["answer"], wire::decode_history_answer);
        assert_eq!(answer.ok().map(|gap| i64::try_from(gap).unwrap()), told.gap_ms);
        assert_eq!(answer.err().map(Into::into), told.mute, "{}", case["id"]);
    }
}

#[test]
fn gains_through_the_wire() {
    for case in cases("gain") {
        let samples: Vec<rule::Sample> = case["samples"]
            .as_array()
            .unwrap()
            .iter()
            .map(|sample| typed(sample, wire::decode_sample).into())
            .collect();
        let small = |name: &str| u32::try_from(whole(&case[name])).unwrap();
        let range = whole(&case["range_nano"]).into();
        let gain = rule::gain(&samples, range, small("luck_bits"), small("tries"));
        let wanted = typed(&case["gain"], wire::decode_gain);
        assert_eq!(wire::Gain::from(gain), wanted, "{}", case["id"]);
        assert_eq!(rule::Gain::from(wanted), gain);
    }
}

#[test]
fn accounts_through_the_wire() {
    for case in cases("account") {
        let declared = typed(&case["policy"], wire::decode_policy);
        let mut account = rule::Account::new(policy(&declared).unwrap()).unwrap();
        let given = typed(&case["leavings"], wire::decode_leavings);
        let cap = usize::try_from(given.cap).unwrap();
        let least = u64::try_from(given.least_uses).unwrap();
        let mut kept = rule::Leavings::new(cap, least).unwrap();
        for leaving in given.all {
            assert_eq!(kept.add(sleep_leaving(leaving).unwrap()), rule::Added::Room);
        }
        for window in case["windows"].as_array().unwrap() {
            let turns: Vec<rule::Turn> = (0..whole(&window["copies"]))
                .flat_map(|copy| {
                    window["turns"].as_array().unwrap().iter().map(move |turn| {
                        let turn = typed(turn, wire::decode_turn);
                        let evidence = format!("{}#{copy}", turn.evidence);
                        wire::Turn { evidence, ..turn }.into()
                    })
                })
                .collect();
            let (b, tariff) = (whole(&case["break_even_ms"]), whole(&case["nano_per_ms"]));
            let closed = account.close(&turns, b, tariff, &mut kept, whole(&window["now_ms"]));
            let wanted = typed(&window["closed"], wire::decode_closed);
            assert_eq!(wire::Closed::from(closed), wanted, "{}", case["id"]);
            assert_eq!(account.allowed().milli(), whole(&window["allowed_milli"]));
            let uses: Vec<Value> = kept
                .all()
                .iter()
                .map(|one| serde_json::json!([one.uses().0, one.uses().1]))
                .collect();
            assert_eq!(Value::from(uses), window["uses"]);
        }
    }
}
