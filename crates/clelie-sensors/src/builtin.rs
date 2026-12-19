use crate::goal::{OpenGoal, Sensor, SensorVerdict};
use std::fs;
use std::path::Path;
use std::process::Command;

/// Verifies a workspace file satisfies a deterministic substring/invariant contract.
pub struct FileContainsSensor {
    name: String,
    relative_path: String,
    must_contain: String,
    must_not_contain: Option<String>,
}

impl FileContainsSensor {
    pub fn new(
        name: impl Into<String>,
        relative_path: impl Into<String>,
        must_contain: impl Into<String>,
        must_not_contain: Option<String>,
    ) -> Self {
        Self {
            name: name.into(),
            relative_path: relative_path.into(),
            must_contain: must_contain.into(),
            must_not_contain,
        }
    }
}

impl Sensor for FileContainsSensor {
    fn name(&self) -> &str {
        &self.name
    }

    fn verify(&self, workspace_root: &Path, _final_response: &str) -> SensorVerdict {
        let path = workspace_root.join(&self.relative_path);
        let content = match fs::read_to_string(&path) {
            Ok(c) => c,
            Err(e) => {
                return SensorVerdict::fail(vec![OpenGoal {
                    id: format!("{}:readable", self.name),
                    sensor_name: self.name.clone(),
                    summary: format!("File '{}' must exist and be readable", self.relative_path),
                    facts: vec![format!("read error: {e}")],
                    forbidden_shortcuts: vec!["Do not fabricate completion without editing the real file.".to_string()],
                }]);
            }
        };

        let mut goals = Vec::new();
        if !content.contains(&self.must_contain) {
            goals.push(OpenGoal {
                id: format!("{}:must_contain", self.name),
                sensor_name: self.name.clone(),
                summary: format!(
                    "File '{}' must satisfy contract substring `{}`",
                    self.relative_path, self.must_contain
                ),
                facts: vec![format!("current file length: {} bytes", content.len())],
                forbidden_shortcuts: vec![
                    "Do not weaken or bypass the contract; update the implementation.".to_string(),
                ],
            });
        }
        if let Some(forbidden) = &self.must_not_contain {
            if content.contains(forbidden) {
                goals.push(OpenGoal {
                    id: format!("{}:must_not_contain", self.name),
                    sensor_name: self.name.clone(),
                    summary: format!(
                        "File '{}' must not contain buggy pattern `{}`",
                        self.relative_path, forbidden
                    ),
                    facts: vec![format!("forbidden pattern still present in {}", self.relative_path)],
                    forbidden_shortcuts: vec![
                        "Remove the buggy logic rather than commenting out tests.".to_string(),
                    ],
                });
            }
        }

        if goals.is_empty() {
            SensorVerdict::pass()
        } else {
            SensorVerdict::fail(goals)
        }
    }
}

/// Runs a deterministic shell command (e.g. `cargo test`, `pytest`, `bazel build`) as a sensor gate.
pub struct CommandSensor {
    name: String,
    command: String,
}

impl CommandSensor {
    pub fn new(name: impl Into<String>, command: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            command: command.into(),
        }
    }
}

impl Sensor for CommandSensor {
    fn name(&self) -> &str {
        &self.name
    }

    fn verify(&self, workspace_root: &Path, _final_response: &str) -> SensorVerdict {
        match Command::new("sh")
            .arg("-c")
            .arg(&self.command)
            .current_dir(workspace_root)
            .output()
        {
            Ok(out) if out.status.success() => SensorVerdict::pass(),
            Ok(out) => {
                let stderr = String::from_utf8_lossy(&out.stderr);
                let stdout = String::from_utf8_lossy(&out.stdout);
                let snippet = format!("{stdout}\n{stderr}")
                    .lines()
                    .take(20)
                    .collect::<Vec<_>>()
                    .join("\n");
                SensorVerdict::fail(vec![OpenGoal {
                    id: format!("{}:exit_zero", self.name),
                    sensor_name: self.name.clone(),
                    summary: format!("Command `{}` must exit with code 0", self.command),
                    facts: vec![
                        format!("exit_code: {:?}", out.status.code()),
                        format!("output_head:\n{snippet}"),
                    ],
                    forbidden_shortcuts: vec![
                        "Never skip, delete, or weaken tests to satisfy this command.".to_string(),
                    ],
                }])
            }
            Err(e) => SensorVerdict::fail(vec![OpenGoal {
                id: format!("{}:spawn", self.name),
                sensor_name: self.name.clone(),
                summary: format!("Command `{}` failed to launch", self.command),
                facts: vec![format!("spawn error: {e}")],
                forbidden_shortcuts: vec![],
            }]),
        }
    }
}
