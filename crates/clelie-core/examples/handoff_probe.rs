//! Offline comparison only. Compile the same source as the live projection
//! without exposing policy selection to a provider or adding a runtime switch.
#[path = "../src/handoff.rs"]
mod handoff;
use std::io::BufRead;

fn main() {
    for line in std::io::stdin().lock().lines() {
        let row: serde_json::Value = serde_json::from_str(&line.unwrap()).unwrap();
        let text = row["note"].as_str().unwrap();
        let limit = row["limit"].as_u64().unwrap() as usize;
        let baseline = text.chars().take(limit).collect::<String>();
        let cases = [
            (
                "structured",
                handoff::project::<true, false, false>(text, limit),
            ),
            (
                "neural",
                handoff::project::<false, true, false>(text, limit),
            ),
            (
                "shuffled",
                handoff::project::<true, true, true>(text, limit),
            ),
            ("hybrid", handoff::compact(text, limit)),
        ];
        let mut out = serde_json::json!({"baseline": baseline});
        for (key, result) in cases {
            out[key] = result.as_deref().unwrap_or(&baseline).into();
        }
        println!("{out}");
    }
}
