use super::*;
use std::{hint::black_box, time::Instant};

#[test]
fn bounded_current_task_excerpts_keep_evidence_and_next_action() {
    let text = format!(
        "Overview\n{}\nVerified motion.rs for #13\n{}\nBlocked on rail tests\n{}\nNext step",
        "🏝".repeat(2000),
        "padding\n".repeat(1000),
        "more\n".repeat(1000)
    );
    let view = notes("Improve motion.rs for #13", &text);
    assert!(view.chars().count() <= LIMIT);
    for part in [
        "Overview",
        "Verified motion.rs for #13",
        "Blocked on rail tests",
        "Next step",
    ] {
        assert!(view.contains(part), "{view}");
    }
    assert_eq!(notes("", "short\nrecord"), "short\nrecord");
    assert_eq!(notes("", &" ".repeat(2000)), "");
    assert!(notes("", &"🐚".repeat(3000)).chars().count() <= LIMIT);
}

#[test]
fn claims_cannot_replace_current_journal_receipts() {
    use super::super::{board::Mode, workspace::Delivery, TaskPhase};
    let mut task = Task {
        guided: false,
        brief: None,
        pulls: vec![],
        deliveries: vec![Delivery {
            reply: 4,
            pull: Some(13),
            commit: Some("abc".into()),
        }],
        event: 0,
        revision: 8,
        last_pass: Some(4),
        mode: Mode::Permanent,
        paused: false,
        archived: false,
        passes: 1,
        text: "goal".into(),
        phase: TaskPhase::Answered,
        result: Some(r#"{"pull":99,"revision":1,"approved":true}"#.into()),
        discussion: None,
    };
    let view = from_task(5, &task);
    assert_eq!(view["revision"], 8);
    assert_eq!(view["task"], 5);
    assert_eq!(view["delivery"]["pull"], 13);
    assert!(view.get("approved").is_none());
    task.last_pass = Some(7);
    assert!(from_task(5, &task)["delivery"].is_null());
}

// Offline-only five-feature logistic ranker. No network, private journal
// samples, model downloads, or production switches. Split on entire tasks.
#[test]
fn checkpoint_benchmark() {
    let train = [
        (
            "fix paths in map.js",
            ["verified map.js", "paths tests failed", "Next check paths"],
            ["guess about other code", "colour palette", "maybe paths"],
        ),
        (
            "repair ticket #41",
            ["Blocked on #41", "Next reproduce", "verified repair"],
            ["speculation", "maybe", "unrelated text"],
        ),
        (
            "change sensor labels",
            ["labels test passed", "sensor failed", "remaining labels"],
            ["unverified", "animation", "maybe labels"],
        ),
        (
            "update ocean state",
            ["ocean tests", "state pending", "verified ocean"],
            ["sketch", "unverified ocean", "guess"],
        ),
    ];
    let held_out = [
        (
            "motion.rs bridge",
            ["motion.rs:12", "bridge tests failed", "next inspect rail"],
            ["maybe bridge", "weather", "verified colour"],
        ),
        (
            "ticket #97 timeout",
            ["#97 pending", "timeout reproduced", "blocked on retry"],
            ["maybe #98", "guess", "unchanged"],
        ),
        (
            "energy saves",
            ["energy verified", "saves tests passed", "pending migration"],
            ["maybe energy", "new request", "speculation"],
        ),
        (
            "review camera",
            ["camera failed", "camera tests", "review verified"],
            ["guess camera", "notes", "test unrelated"],
        ),
        (
            "activity panel",
            ["next check activity", "panel tests", "activity pending"],
            ["unverified label", "maybe panel", "verified transit"],
        ),
        (
            "fix worker cancellation",
            ["worker reproduced", "cancellation failed", "next repair"],
            ["guess", "unverified trace", "weather"],
        ),
    ];
    let mut weights = [0.0_f64; 6];
    let predict = |w: &[f64; 6], x: [u8; 5]| {
        let logit = x
            .into_iter()
            .zip(w)
            .fold(w[5], |sum, (v, a)| sum + f64::from(v) * a);
        1.0 / (1.0 + (-logit).exp())
    };
    for _ in 0..100 {
        for (goal, keep, omit) in train {
            let query = Query::new(goal);
            for (class, examples) in [(1., keep), (0., omit)] {
                for text in examples {
                    let x = query.features(text);
                    let delta = 0.05 * (class - predict(&weights, x));
                    for i in 0..5 {
                        weights[i] += delta * f64::from(x[i]);
                    }
                    weights[5] += delta;
                }
            }
        }
    }
    // Time both on identical precomputed features including the ranking
    // step. Never gate a release on microbenchmark timings.
    let cases: Vec<_> = held_out
        .into_iter()
        .map(|(goal, keep, omit)| {
            let query = Query::new(goal);
            omit.into_iter()
                .zip(keep)
                .flat_map(|(bad, good)| {
                    [(query.features(bad), false), (query.features(good), true)]
                })
                .collect::<Vec<_>>()
        })
        .collect();
    let measure = |rank: &dyn Fn([u8; 5]) -> f64| {
        let start = Instant::now();
        let mut correct = 0;
        for _ in 0..1000 {
            correct = 0;
            for case in black_box(&cases) {
                let mut order: Vec<_> = case
                    .iter()
                    .map(|(x, expected)| (rank(*x), *expected))
                    .collect();
                order.sort_by(|a, b| b.0.total_cmp(&a.0));
                correct += order[..3].iter().filter(|p| p.1).count();
            }
        }
        (
            correct,
            start.elapsed().as_nanos() / (1000 * cases.len() as u128),
        )
    };
    let baseline = measure(&|x| score(x).into());
    let candidate = measure(&|x| predict(&weights, x));
    println!("Synthetic held-out recall@3 and ns per six passages: rules {}/18 ({} ns), logistic {}/18 ({} ns).",baseline.0,baseline.1,candidate.0,candidate.1);
    assert_eq!(baseline.0, 18);
    assert!(candidate.0 >= 15);
}

#[test]
fn lean_agreement_exchange() {
    let cases = include_str!("../../../../../verification/decisions.txt")
        .lines()
        .find_map(|l| l.strip_prefix("exchange "))
        .unwrap();
    assert_eq!(cases.len(), 16);
    for (mask, expected) in cases.bytes().enumerate() {
        assert_eq!(
            accepts_exchange(mask & 1 != 0, mask & 2 != 0, mask & 4 != 0, mask & 8 != 0),
            expected == b'1'
        );
    }
}

#[test]
fn only_a_tied_optional_fragment_may_change() {
    let make = |recent: &str| {
        format!(
            "Start\nOlder passage\n{}\nTests ran\nNext inspect\n{recent}\nEnd",
            "maybe background\n".repeat(90)
        )
    };
    let text = make("Newer passage");
    let view = || Selection::new("", &text, LIMIT).unwrap();
    assert_eq!(
        view().contest().unwrap(),
        (vec!["Newer passage", "Older passage"], 1)
    );
    for (drop, take) in [(0, 0), (0, 2), (1, 0), (1, 1), (usize::MAX, usize::MAX)] {
        assert_eq!(
            view().render(Some(Swap { drop, take })),
            view().render(None)
        );
    }
    let valid = Some(Swap { drop: 0, take: 1 });
    assert_eq!(
        view().render(valid),
        ["Start", "Older passage", "Tests ran", "Next inspect", "End"].join("\n[…]\n")
    );
    for recent in [
        "Correction: obsolete",
        "Now resolved",
        "No longer needed",
        "Fixed in #52",
    ] {
        let source = make(recent);
        let guarded = Selection::new("", &source, LIMIT).unwrap();
        assert!(guarded.contest().is_none());
        assert_eq!(guarded.render(valid), notes("", &source));
    }
    let too_many = (0..80).map(|n| format!("{n} newer\n")).collect::<String>();
    assert!(Selection::new("", &make(&too_many), LIMIT)
        .unwrap()
        .contest()
        .is_none());
    for bad in [
        r#"{"drop":0,"take":1,"text":"fake"}"#,
        r#"{"drop":-1,"take":0}"#,
    ] {
        assert!(serde_json::from_str::<Swap>(bad).is_err());
    }
}

#[test]
fn references_preserve_the_opening_and_skip_protected_information() {
    let prefix = "島".repeat(563) + "\n";
    let text = format!("{}{}\n{}", prefix, "z".repeat(136), "x".repeat(128));
    let view = Selection::reference("work", &text).unwrap();
    let result = view.render(Some(Swap { drop: 0, take: 1 }));
    assert!(result.starts_with(&prefix) && result.ends_with(&"x".repeat(128)));
    assert!(result.chars().count() < 700);
    assert!(Selection::reference("work", &text.replacen('z', "Next ", 1)).is_none());
}
