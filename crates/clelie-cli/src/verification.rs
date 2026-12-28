//! One verification policy shared by interactive and one-shot runs.
use super::*;
use clelie_sensors::builtin::ExactFileSensor;

#[derive(clap::Args)]
pub(crate) struct VerificationOptions {
    /// Compare a UTF-8 workspace file to a trusted external reference without executing code.
    #[arg(long, global = true, num_args = 2, value_names = ["WORKSPACE_FILE", "REFERENCE"])]
    verify_file: Vec<String>,
    /// Permit user-configured verification to run host code, including editable project hooks.
    #[arg(long, global = true)]
    allow_host_verifier: bool,
    /// Host shell check. Only use for trusted projects. Its exit code determines success.
    #[arg(long, global = true, requires = "allow_host_verifier", conflicts_with = "verify_file")]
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
            [path, reference] => Some(ExactFileSensor::load(workspace, path, Path::new(reference))
                .map_err(anyhow::Error::msg)?),
            _ => anyhow::bail!("--verify-file requires one workspace file and one reference file"),
        };
        let mut policy = Verification { file, allow_host: self.allow_host_verifier, command: None };
        if let Some(command) = self.verify_cmd {
            anyhow::ensure!(!command.trim().is_empty(), "empty verification command");
            policy.enable_host(&command).map_err(anyhow::Error::msg)?;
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
        if self.file.is_some() { Some("reference") } else { self.command.as_ref().map(|_| "host") }
    }

    pub fn suite(&self, registry: &CardRegistry, cancel: &Arc<AtomicBool>) -> SensorSuite {
        let suite = SensorSuite::new();
        if let Some(file) = &self.file {
            return suite.add(file.clone());
        }
        let Some(cmd) = &self.command else { return suite };
        let credentials = registry.list().into_iter()
            .filter_map(|c| effective_api_key_env(c).map(ToOwned::to_owned));
        suite.add(CommandSensor::new("host_command", cmd)
            .with_scrubbed_envs(credentials)
            .with_cancel_flag(Arc::clone(cancel)))
    }
}
