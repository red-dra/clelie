use serde::{Deserialize, Serialize};
use std::path::Path;

/// A single structured, unclosed verification goal (inspired by Rattle's `.dev` open-goal output).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenGoal {
    pub id: String,
    pub sensor_name: String,
    pub summary: String,
    pub facts: Vec<String>,
    /// Explicit anti-shortcut constraint (e.g. "Do not delete or weaken existing tests").
    pub forbidden_shortcuts: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SensorVerdict {
    pub passed: bool,
    pub open_goals: Vec<OpenGoal>,
}

impl SensorVerdict {
    pub fn pass() -> Self {
        Self {
            passed: true,
            open_goals: Vec::new(),
        }
    }

    pub fn fail(open_goals: Vec<OpenGoal>) -> Self {
        Self {
            passed: false,
            open_goals,
        }
    }

    /// Formats open goals into a compact, high-signal feedback block for the model.
    pub fn format_open_goals(&self) -> String {
        if self.passed {
            return "All deterministic verification sensors PASSED.".to_string();
        }
        let mut out = String::from("VERIFICATION FAILED — OPEN GOALS REMAINING:\n");
        for g in &self.open_goals {
            out.push_str(&format!("\n[goal: {}] ({})\n", g.id, g.sensor_name));
            out.push_str(&format!("  requirement: {}\n", g.summary));
            for fact in &g.facts {
                out.push_str(&format!("  fact: {fact}\n"));
            }
            for rule in &g.forbidden_shortcuts {
                out.push_str(&format!("  forbidden: {rule}\n"));
            }
        }
        out
    }
}

/// Deterministic verifier checked by the harness after a model claims completion.
pub trait Sensor: Send + Sync {
    fn name(&self) -> &str;
    fn verify(&self, workspace_root: &Path, final_response: &str) -> SensorVerdict;
}

/// Zero-sized compile-time witness proving every deterministic sensor in a suite passed
/// with zero open goals. Private field prevents forging outside [`SensorSuite::prove`].
#[derive(Debug, Clone, Copy)]
pub struct ProvedGate(());

const _: () = {
    assert!(std::mem::size_of::<ProvedGate>() == 0);
};

/// Runs a suite of sensors and aggregates all open goals deterministically.
pub struct SensorSuite {
    sensors: Vec<Box<dyn Sensor>>,
}

impl Default for SensorSuite {
    fn default() -> Self {
        Self::new()
    }
}

impl SensorSuite {
    pub fn new() -> Self {
        Self {
            sensors: Vec::new(),
        }
    }

    pub fn add<S: Sensor + 'static>(mut self, sensor: S) -> Self {
        self.sensors.push(Box::new(sensor));
        self
    }

    /// Returns a zero-cost [`ProvedGate`] witness ONLY if every sensor closes with 0 open goals.
    pub fn prove(&self, workspace_root: &Path, final_response: &str) -> Result<ProvedGate, SensorVerdict> {
        let verdict = self.verify_all(workspace_root, final_response);
        if verdict.passed {
            Ok(ProvedGate(()))
        } else {
            Err(verdict)
        }
    }

    pub fn verify_all(&self, workspace_root: &Path, final_response: &str) -> SensorVerdict {
        let mut all_goals = Vec::new();
        for sensor in &self.sensors {
            let verdict = sensor.verify(workspace_root, final_response);
            if !verdict.passed {
                all_goals.extend(verdict.open_goals);
            }
        }
        if all_goals.is_empty() {
            SensorVerdict::pass()
        } else {
            SensorVerdict::fail(all_goals)
        }
    }
}
