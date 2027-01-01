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
    passed: bool,
    open_goals: Vec<OpenGoal>,
}

impl SensorVerdict {
    pub fn pass() -> Self {
        Self {
            passed: true,
            open_goals: Vec::new(),
        }
    }

    pub fn fail(mut open_goals: Vec<OpenGoal>) -> Self {
        if open_goals.is_empty() {
            open_goals.push(OpenGoal {
                id: "unspecified_failure".to_string(),
                sensor_name: "sensor".to_string(),
                summary: "Verification failed without explicit goal details.".to_string(),
                facts: Vec::new(),
                forbidden_shortcuts: Vec::new(),
            });
        }
        Self {
            passed: false,
            open_goals,
        }
    }

    pub fn passed(&self) -> bool {
        self.passed && self.open_goals.is_empty()
    }

    pub fn open_goals(&self) -> &[OpenGoal] {
        &self.open_goals
    }

    /// Formats open goals into a compact, high-signal feedback block for the model.
    pub fn format_open_goals(&self) -> String {
        if self.passed() {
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
    guidance: Option<&'static str>,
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
            guidance: None,
        }
    }

    /// Host instructions for the presenter and contributors. These are
    /// guidance only. Passing still requires a real sensor.
    pub fn with_guidance(mut self, text: &'static str) -> Self {
        self.guidance = Some(text);
        self
    }

    pub fn guidance(&self) -> Option<&'static str> {
        self.guidance
    }

    pub fn is_empty(&self) -> bool {
        self.sensors.is_empty()
    }

    pub fn add<S: Sensor + 'static>(mut self, sensor: S) -> Self {
        self.sensors.push(Box::new(sensor));
        self
    }

    /// Returns a zero-cost [`ProvedGate`] witness ONLY if at least one deterministic sensor is
    /// configured AND every sensor passed with 0 open goals (forbidding vacuous 0-sensor proofs).
    pub fn prove(
        &self,
        workspace_root: &Path,
        final_response: &str,
    ) -> Result<ProvedGate, SensorVerdict> {
        if self.sensors.is_empty() {
            return Err(SensorVerdict::fail(vec![OpenGoal {
                id: "no_sensors_configured".to_string(),
                sensor_name: "sensor_suite".to_string(),
                summary: "Cannot mint ProvedGate without at least one deterministic sensor."
                    .to_string(),
                facts: Vec::new(),
                forbidden_shortcuts: Vec::new(),
            }]));
        }
        let verdict = self.verify_all(workspace_root, final_response);
        if verdict.passed() {
            Ok(ProvedGate(()))
        } else {
            Err(verdict)
        }
    }

    pub fn verify_all(&self, workspace_root: &Path, final_response: &str) -> SensorVerdict {
        let mut all_passed = true;
        let mut all_goals = Vec::new();
        for sensor in &self.sensors {
            let verdict = sensor.verify(workspace_root, final_response);
            if !verdict.passed() {
                all_passed = false;
                if verdict.open_goals.is_empty() {
                    all_goals.push(OpenGoal {
                        id: format!("{}:failed", sensor.name()),
                        sensor_name: sensor.name().to_string(),
                        summary: format!("Sensor '{}' reported failure", sensor.name()),
                        facts: Vec::new(),
                        forbidden_shortcuts: Vec::new(),
                    });
                } else {
                    all_goals.extend(verdict.open_goals);
                }
            }
        }
        if all_passed && all_goals.is_empty() {
            SensorVerdict::pass()
        } else {
            SensorVerdict::fail(all_goals)
        }
    }
}
