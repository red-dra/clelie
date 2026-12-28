use crate::goal::{OpenGoal, Sensor, SensorVerdict};
use clelie_core::process::{run_bounded_process, ProcessFailure, HOST_SHELL};
use clelie_core::proof::VerifiedWorkspacePath;
use std::path::Path;
use std::sync::{atomic::AtomicBool, Arc};
use std::time::Duration;

const VERIFICATION_TIMEOUT: Duration = Duration::from_secs(60);
const STREAM_HEAD_LINES: usize = 10;
const STDERR_TAIL_LINES: usize = 25;
const STDOUT_TAIL_LINES: usize = 15;
const MAX_SENSOR_FILE_BYTES: u64 = 16 * 1024 * 1024;

fn summarize_stream_head_tail(
    label: &str,
    text: &str,
    head_n: usize,
    tail_n: usize,
) -> Option<String> {
    let lines: Vec<&str> = text.lines().collect();
    if lines.is_empty() {
        return None;
    }
    if lines.len() <= head_n + tail_n {
        Some(format!("{label}:\n{}", lines.join("\n")))
    } else {
        let head = lines[..head_n].join("\n");
        let tail = lines[lines.len() - tail_n..].join("\n");
        let omitted = lines.len() - head_n - tail_n;
        Some(format!(
            "{label} (head {head_n} + tail {tail_n}, omitted {omitted} lines):\n{head}\n... [{omitted} lines omitted] ...\n{tail}"
        ))
    }
}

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
        let verified_path = match VerifiedWorkspacePath::prove(workspace_root, &self.relative_path)
        {
            Ok(p) => p,
            Err(e) => {
                return SensorVerdict::fail(vec![OpenGoal {
                    id: format!("{}:path", self.name),
                    sensor_name: self.name.clone(),
                    summary: format!(
                        "File '{}' must reside safely inside workspace",
                        self.relative_path
                    ),
                    facts: vec![e],
                    forbidden_shortcuts: vec![],
                }]);
            }
        };

        let content = match verified_path.read_regular_to_string_bounded(MAX_SENSOR_FILE_BYTES) {
            Ok(c) => c,
            Err(e) => {
                return SensorVerdict::fail(vec![OpenGoal {
                    id: format!("{}:readable", self.name),
                    sensor_name: self.name.clone(),
                    summary: format!(
                        "Regular file '{}' must exist and be readable",
                        self.relative_path
                    ),
                    facts: vec![format!("read error: {e}")],
                    forbidden_shortcuts: vec![
                        "Do not fabricate completion without editing the real file.".to_string(),
                    ],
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
                    facts: vec![format!(
                        "forbidden pattern still present in {}",
                        self.relative_path
                    )],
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

/// A host-supplied UTF-8 reference is captured once before the first model
/// turn. No workspace code, test runner or configuration is executed.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct ExactFileSensor {
    path: String,
    expected: Arc<str>,
}

impl ExactFileSensor {
    pub fn load(workspace: &Path, relative: &str, reference: &Path) -> Result<Self, String> {
        let canonical = |path: &Path| path.canonicalize().map_err(|e| e.to_string());
        let reference = canonical(reference)?;
        if reference.starts_with(canonical(workspace)?) {
            return Err("the evaluator reference must be outside the workspace".into());
        }
        if relative.trim().is_empty() || relative.trim() == "." {
            return Err("expected a workspace file name".into());
        }
        VerifiedWorkspacePath::prove(workspace, relative)?;
        let parent = reference.parent().ok_or("invalid reference file")?;
        let name = reference.file_name().and_then(|s| s.to_str()).ok_or("invalid reference name")?;
        if name.trim() != name {
            return Err("unexpected whitespace in reference name".into());
        }
        let expected = read_sensor_file(parent, name)?;
        Ok(Self { path: relative.to_owned(), expected: expected.into() })
    }
}

fn read_sensor_file(root: &Path, path: &str) -> Result<String, String> {
    VerifiedWorkspacePath::prove(root, path)?
        .read_regular_to_string_bounded(MAX_SENSOR_FILE_BYTES)
        .map_err(|e| e.to_string())
}

impl Sensor for ExactFileSensor {
    fn name(&self) -> &str {
        "exact_file"
    }

    fn verify(&self, root: &Path, _: &str) -> SensorVerdict {
        let fact = match read_sensor_file(root, &self.path) {
            Ok(actual) if actual == *self.expected => return SensorVerdict::pass(),
            Ok(_) => "content differs from the reference".into(),
            Err(e) => e,
        };
        SensorVerdict::fail(vec![OpenGoal {
            id: self.name().into(),
            sensor_name: self.name().into(),
            summary: format!("{} must match the evaluator reference exactly", self.path),
            facts: vec![fact],
            forbidden_shortcuts: Vec::new(),
        }])
    }
}

/// Runs an explicitly trusted host command. Its exit status is only as
/// reliable as the code, scripts and configuration that it loads.
pub struct CommandSensor {
    name: String,
    command: String,
    extra_scrubbed_envs: Vec<String>,
    cancel_flag: Option<Arc<AtomicBool>>,
}

impl CommandSensor {
    pub fn new(name: impl Into<String>, command: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            command: command.into(),
            extra_scrubbed_envs: Vec::new(),
            cancel_flag: None,
        }
    }

    pub fn with_scrubbed_envs(mut self, envs: impl IntoIterator<Item = String>) -> Self {
        self.extra_scrubbed_envs.extend(envs);
        self
    }

    pub fn with_cancel_flag(mut self, flag: Arc<AtomicBool>) -> Self {
        self.cancel_flag = Some(flag);
        self
    }
}

impl Sensor for CommandSensor {
    fn name(&self) -> &str {
        &self.name
    }

    fn verify(&self, workspace_root: &Path, _final_response: &str) -> SensorVerdict {
        let outcome = run_bounded_process(
            HOST_SHELL,
            &["-c", &self.command],
            workspace_root,
            VERIFICATION_TIMEOUT,
            &self.extra_scrubbed_envs,
            self.cancel_flag.as_deref(),
        );

        match outcome {
            Ok(out) if out.success => SensorVerdict::pass(),
            Ok(out) => {
                let mut facts = vec![format!("exit_code: {:?}", out.exit_code)];
                for (name, text, tail) in [
                    ("stderr", &out.stderr, STDERR_TAIL_LINES),
                    ("stdout", &out.stdout, STDOUT_TAIL_LINES),
                ] {
                    if let Some(summary) = summarize_stream_head_tail(name, text, STREAM_HEAD_LINES, tail) {
                        facts.push(summary);
                    }
                }
                SensorVerdict::fail(vec![OpenGoal {
                    id: format!("{}:exit_zero", self.name),
                    sensor_name: self.name.clone(),
                    summary: format!("Command `{}` must exit with code 0", self.command),
                    facts,
                    forbidden_shortcuts: vec![
                        "Never skip, delete, or weaken tests to satisfy this command.".to_string(),
                    ],
                }])
            }
            Err(ProcessFailure::Spawn(e)) => SensorVerdict::fail(vec![OpenGoal {
                id: format!("{}:spawn", self.name),
                sensor_name: self.name.clone(),
                summary: format!("Command `{}` failed to launch", self.command),
                facts: vec![format!("spawn error: {e}")],
                forbidden_shortcuts: vec![],
            }]),
            Err(ProcessFailure::Cancelled) => SensorVerdict::fail(vec![OpenGoal {
                id: format!("{}:cancelled", self.name),
                sensor_name: self.name.clone(),
                summary: format!("Command `{}` cancelled by user", self.command),
                facts: vec!["cancelled".to_string()],
                forbidden_shortcuts: vec![],
            }]),
            Err(ProcessFailure::TimedOut(secs)) => SensorVerdict::fail(vec![OpenGoal {
                id: format!("{}:timeout", self.name),
                sensor_name: self.name.clone(),
                summary: format!("Command `{}` must finish within {secs}s", self.command),
                facts: vec![format!(
                    "timed out after {secs}s (process group terminated)"
                )],
                forbidden_shortcuts: vec![
                    "Fix the non-terminating loop instead of disabling the test.".to_string(),
                ],
            }]),
            Err(ProcessFailure::Wait(e)) => SensorVerdict::fail(vec![OpenGoal {
                id: format!("{}:status", self.name),
                sensor_name: self.name.clone(),
                summary: format!("Command `{}` status failed", self.command),
                facts: vec![format!("error: {e}")],
                forbidden_shortcuts: vec![],
            }]),
        }
    }
}
