//! One verification policy shared by interactive and one-shot runs.
use super::*;
use clelie_sensors::builtin::ExactFileSensor;

const PROJECT_CHECK: &str = "node verification/check.mjs";
const PROJECT_GUIDANCE: &str = "For Clelie code changes, read openspec/config.yaml and the relevant openspec/specs first. Create or update the scoped OpenSpec change (proposal, design, delta scenarios and tasks) before editing. Preserve the stated invariants and review the diff against the scenarios. The host checks OpenSpec, Lean and implementation agreement after your reply. Repair counterexamples without weakening tests. Distinguish proven model properties from sampled behavior.";

#[derive(clap::Args)]
pub(crate) struct VerificationOptions {
    /// Compare a UTF-8 workspace file to a trusted external reference without executing code.
    #[arg(long, global = true, num_args = 2, value_names = ["WORKSPACE_FILE", "REFERENCE"])]
    verify_file: Vec<String>,
    /// Trust host verification, including editable hooks. In a linked Clelie
    /// checkout this enables OpenSpec and Lean unless another check is selected.
    #[arg(long, global = true)]
    allow_host_verifier: bool,
    /// Host shell check. Only use for trusted projects. Its exit code determines success.
    #[arg(
        long,
        global = true,
        requires = "allow_host_verifier",
        conflicts_with = "verify_file"
    )]
    verify_cmd: Option<String>,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct Verification {
    file: Option<ExactFileSensor>,
    allow_host: bool,
    command: Option<String>,
}

impl VerificationOptions {
    pub fn prepare(self, workspace: &Path) -> Result<Verification> {
        let file = match self.verify_file.as_slice() {
            [] => None,
            [path, reference] => Some(
                ExactFileSensor::load(workspace, path, Path::new(reference))
                    .map_err(anyhow::Error::msg)?,
            ),
            _ => anyhow::bail!("--verify-file requires one workspace file and one reference file"),
        };
        let mut policy = Verification {
            file,
            allow_host: self.allow_host_verifier,
            command: None,
        };
        if let Some(command) = self.verify_cmd {
            anyhow::ensure!(!command.trim().is_empty(), "empty verification command");
            policy.enable_host(&command).map_err(anyhow::Error::msg)?;
        } else if policy.allow_host && policy.file.is_none() {
            // Never auto-discover hooks in arbitrary workspaces.
            if let Some(root) = explore::linked_checkout() {
                if workspace.canonicalize()? == root.canonicalize()? {
                    policy
                        .enable_host(PROJECT_CHECK)
                        .map_err(anyhow::Error::msg)?;
                }
            }
        }
        Ok(policy)
    }
}

impl Verification {
    pub fn set_host_command(&mut self, input: &str) -> Result<&'static str, &'static str> {
        if self.file.is_some() {
            return Err("The external file check is fixed for this session.");
        }
        match input.trim() {
            "" | "off" => {
                self.command = None;
                Ok("Verification off")
            }
            cmd => self.enable_host(cmd),
        }
    }

    fn enable_host(&mut self, command: &str) -> Result<&'static str, &'static str> {
        if !self.allow_host || self.file.is_some() {
            return Err("Host checks can run editable workspace code. Start with --allow-host-verifier to trust it.");
        }
        self.command = Some(command.to_owned());
        Ok("Host verification enabled. Workspace code can run with your account permissions.")
    }

    pub fn label(&self) -> Option<&'static str> {
        if self.file.is_some() {
            return Some("reference");
        }
        self.command.as_deref().map(|c| {
            if c == PROJECT_CHECK {
                "OpenSpec + Lean"
            } else {
                "host"
            }
        })
    }

    pub fn suite(&self, registry: &CardRegistry, cancel: &Arc<AtomicBool>) -> SensorSuite {
        let suite = SensorSuite::new();
        if let Some(file) = &self.file {
            return suite.add(file.clone());
        }
        let Some(cmd) = &self.command else {
            return suite;
        };
        let suite = if cmd == PROJECT_CHECK {
            suite.with_guidance(PROJECT_GUIDANCE)
        } else {
            suite
        };
        let credentials = registry
            .list()
            .into_iter()
            .filter_map(|c| effective_api_key_env(c).map(ToOwned::to_owned));
        suite.add(
            CommandSensor::new("host_command", cmd)
                .with_scrubbed_envs(credentials)
                .with_cancel_flag(Arc::clone(cancel)),
        )
    }
}

#[test]
fn project_guidance_requires_a_trusted_project_sensor() -> Result<()> {
    let registry = CardRegistry::new();
    let cancel = Arc::new(AtomicBool::new(false));
    let policy = |allow_host_verifier, verify_cmd| {
        VerificationOptions {
            verify_file: vec![],
            allow_host_verifier,
            verify_cmd,
        }
        .prepare(Path::new("."))
    };
    let no_grant = policy(false, None)?;
    assert!(no_grant.suite(&registry, &cancel).is_empty());
    assert!(policy(false, Some(PROJECT_CHECK.into())).is_err());
    let custom = policy(true, Some("true".into()))?;
    assert!(custom.suite(&registry, &cancel).guidance().is_none());
    let mut project = policy(true, Some(PROJECT_CHECK.into()))?;
    let suite = project.suite(&registry, &cancel);
    assert_eq!(suite.guidance(), Some(PROJECT_GUIDANCE));
    assert!(!suite.is_empty());
    project.set_host_command("off").unwrap();
    assert!(project.suite(&registry, &cancel).guidance().is_none());
    Ok(())
}
