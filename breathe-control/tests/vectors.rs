use breathe_control::{clamp_to_warmup, decide_with, update_peak, BandConfig, BandLaw, Decision};
use std::fmt::Write as _;
use std::path::Path;

const FILE: &str = "vectors/band.tsv";
const HEAD: &str = "grow_above\tshrink_below\tsetpoint\tgrow_factor\tshrink_factor\tfloor\tceiling\trequest_floor\twarmup\tprior_peak\tdecay\tused\tlimit\tobserved_for\tpeak\tdecision\tfrom\tto\n";

fn named(d: Decision) -> (&'static str, u64, u64) {
    match d {
        Decision::Hold => ("hold", 0, 0),
        Decision::Grow { from, to } => ("grow", from, to),
        Decision::Shrink { from, to } => ("shrink", from, to),
        Decision::AtCeiling { current } => ("at_ceiling", current, current),
        Decision::NoSafeShrink { current } => ("no_safe_shrink", current, current),
        Decision::Warmup { current, .. } => ("warmup", current, current),
        other => panic!("the band law alone never answers {other:?}"),
    }
}

fn written() -> String {
    const MI: u64 = 1 << 20;
    let sizes = [
        (64 * MI, 1024 * MI, 0),
        (64 * MI, 1024 * MI, 128 * MI),
        (10, 2000, 50),
    ];
    let bands = [(0.85, 0.70, 0.80, 1.25, 0.90), (0.9, 0.0, 0.8, 1.5, 0.5)];
    let mut out = String::from(HEAD);
    for (floor, ceiling, request) in sizes {
        for (grow_above, shrink_below, setpoint, grow_factor, shrink_factor) in bands {
            let cfg = BandConfig {
                grow_above,
                shrink_below,
                setpoint,
                grow_factor,
                shrink_factor,
                floor_bytes: floor,
                ceiling_bytes: ceiling,
                request_floor_bytes: request,
                ..BandConfig::default()
            };
            cfg.validate().expect("a band of the vectors is valid");
            for limit in [0, floor - 1, floor, floor * 2 + 1, ceiling / 2, ceiling, ceiling + 1] {
                for share in [0_u64, 1, 30, 69, 70, 71, 80, 85, 86, 99, 130] {
                    let used = limit * share / 100;
                    for (prior, decay) in [(0, 0.0), (limit, 0.98)] {
                        for observed in [0, 599, 600] {
                            let peak = update_peak(prior, used, decay);
                            let d = clamp_to_warmup(
                                decide_with(&BandLaw, used, peak, limit, &cfg),
                                observed,
                                cfg.warmup_seconds,
                            );
                            let (name, from, to) = named(d);
                            writeln!(out, "{grow_above}\t{shrink_below}\t{setpoint}\t{grow_factor}\t{shrink_factor}\t{floor}\t{ceiling}\t{request}\t{}\t{prior}\t{decay}\t{used}\t{limit}\t{observed}\t{peak}\t{name}\t{from}\t{to}", cfg.warmup_seconds).expect("a String takes every line");
                        }
                    }
                }
            }
        }
    }
    out
}

#[test]
fn the_vectors_say_what_the_band_law_decides() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join(FILE);
    let now = written();
    if std::env::var_os("UPDATE_VECTORS").is_some() {
        std::fs::write(&file, &now).expect("the vectors are written");
    }
    let held = std::fs::read_to_string(&file).expect("the vectors are in the repository");
    assert!(
        held == now,
        "{FILE} is not what the band law decides; run again with UPDATE_VECTORS=1 after a change that was meant"
    );
}

#[test]
fn the_vectors_reach_every_answer_of_the_law() {
    let all = written();
    for name in ["hold", "grow", "shrink", "at_ceiling", "no_safe_shrink", "warmup"] {
        assert!(
            all.lines().any(|l| l.split('\t').nth(15) == Some(name)),
            "no vector answers {name}"
        );
    }
}
